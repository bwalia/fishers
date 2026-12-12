#!/usr/bin/env bash
# A club's own restricted Stripe key, kept in Vault
# (docs/CLUB_OWN_STRIPE_KEY_PLAN.md §9).
#
# What this pins shut: anyone but the secretary adding, replacing or removing
# the key; doing it without re-authenticating; unrestricted (sk_), publishable
# (pk_) or live keys on a test ring; the key reaching the database, a reply or
# the API's log; one club's key or webhook settling another club's payment;
# two clubs on one Stripe account; and a key Stripe stops accepting still
# being offered to members.
#
# Needs, all local (nothing reaches Stripe, nothing is charged):
#   docker run -d --name fishers-vault-dev -p 8201:8200 \
#     -e VAULT_DEV_ROOT_TOKEN_ID=dev-root hashicorp/vault:1.17
#   python3 scripts/fake-stripe-own-key.py 12111 &
#   the API with STRIPE_SECRET_KEY unset, STRIPE_API_BASE=http://127.0.0.1:12111,
#     VAULT_ADDR=http://127.0.0.1:8201, VAULT_KV_MOUNT=secret,
#     VAULT_KV_PREFIX=fishers/int, VAULT_TOKEN=<a token with only the
#     fishers-int policy>, STRIPE_WEBHOOK_SECRET=whsec_smoke_platform,
#     and its log going to $SMOKE_API_LOG.
#
#   ./scripts/smoke-club-own-key.sh [http://127.0.0.1:7315]
set -euo pipefail

BASE="${1:-http://127.0.0.1:7315}/api/v1"
export SMOKE_BASE="$BASE"
export SMOKE_PSQL="${SMOKE_PSQL:-docker exec -i fishers-postgres psql -U fishers -d fishers -tA}"
export SMOKE_FAKE_STRIPE="${SMOKE_FAKE_STRIPE:-http://127.0.0.1:12111}"
export SMOKE_VAULT="${SMOKE_VAULT:-http://127.0.0.1:8201}"
export SMOKE_VAULT_ROOT="${SMOKE_VAULT_ROOT:-dev-root}"
export SMOKE_API_LOG="${SMOKE_API_LOG:-}"

curl -sf "${1:-http://127.0.0.1:7315}/health" >/dev/null || {
  echo "no API at ${1:-http://127.0.0.1:7315} — start one first" >&2
  exit 1
}

python3 - <<'PY'
import hashlib, hmac, json, os, secrets, shlex, string, subprocess, time, urllib.request, urllib.error, uuid

BASE = os.environ["SMOKE_BASE"]
PSQL = shlex.split(os.environ["SMOKE_PSQL"])
FAKE = os.environ["SMOKE_FAKE_STRIPE"]
VAULT, ROOT = os.environ["SMOKE_VAULT"], os.environ["SMOKE_VAULT_ROOT"]
LOG = os.environ["SMOKE_API_LOG"]
STAMP = int(time.time())
PLATFORM = "whsec_smoke_platform"
failures = []


def http(method, url, body=None, headers=None, raw=None):
    data = raw if raw is not None else (json.dumps(body).encode() if body is not None else None)
    req = urllib.request.Request(url, data=data, headers={"Content-Type": "application/json", **(headers or {})},
                                 method=method)
    try:
        with urllib.request.urlopen(req) as r:
            out = r.read()
            return r.status, (json.loads(out) if out else None), out
    except urllib.error.HTTPError as e:
        out = e.read()
        try:
            return e.code, json.loads(out), out
        except ValueError:
            return e.code, out.decode()[:200], out


SEEN = []  # every raw reply, to search for the key afterwards


def call(method, path, body=None, token=None, step_up=None, raw=None, headers=None):
    h = dict(headers or {})
    if token:
        h["Authorization"] = "Bearer " + token
    if step_up:
        h["X-Step-Up"] = step_up
    status, js, out = http(method, BASE + path, body, h, raw)
    SEEN.append(out)
    return status, js


def sql(q):
    return subprocess.run(PSQL, input=q, capture_output=True, text=True, check=True).stdout.strip()


def check(label, got, want):
    ok = got == want
    print(f"{'ok  ' if ok else 'FAIL'} {label}: {got!r}")
    if not ok:
        failures.append(f"{label}: got {got!r}, wanted {want!r}")


def code(js):
    return (js or {}).get("code") if isinstance(js, dict) else None


def key(tag=""):
    body = tag + "".join(secrets.choice(string.ascii_letters + string.digits) for _ in range(32))
    return "rk_test_" + body


def signup(tag):
    _, u = call("POST", "/auth/signup", {
        "name": f"OwnKey {tag}", "email": f"ok{tag}{STAMP}@t.test", "password": "password123"})
    return u["access_token"]


def step_up(token, password="password123"):
    status, js = call("POST", "/auth/step-up", {"password": password}, token)
    return status, (js or {}).get("step_up_token") if isinstance(js, dict) else None


def fake_state():
    return http("GET", FAKE + "/__state")[1]


def vault(method, path):
    return http(method, f"{VAULT}/v1/secret/{path}", headers={"X-Vault-Token": ROOT})


def club(sec_token, tag):
    _, c = call("POST", "/clubs", {"name": f"OwnKey {tag} {STAMP}", "sport_types": ["cricket"]}, sec_token)
    return c["id"]


sec, member, treasurer, captain, outsider, sec_b = (signup(t) for t in ("sec", "mem", "tre", "cap", "out", "secb"))
CID = club(sec, "A")
CID_B = club(sec_b, "B")
call("POST", f"/clubs/{CID}/members", {"identifier": f"okmem{STAMP}@t.test", "role": "member"}, sec)
call("POST", f"/clubs/{CID}/members", {"identifier": f"oktre{STAMP}@t.test", "role": "member"}, sec)
call("POST", f"/clubs/{CID}/members", {"identifier": f"okcap{STAMP}@t.test", "role": "team_captain"}, sec)
sql(f"UPDATE club_members SET is_treasurer = TRUE WHERE club_id = '{CID}' AND user_id = "
    f"(SELECT id FROM users WHERE email = 'oktre{STAMP}@t.test')")

# --- Status -----------------------------------------------------------------
_, s = call("GET", f"/clubs/{CID}/stripe", token=member)
check("a new club takes no cards", (s["mode"], s["cards_enabled"]), ("none", False))
check("and own keys are available here", s["own_key"]["available"], True)
check("starting with no key", s["own_key"]["state"], "not_set")
check("this ring takes test keys", s["own_key"]["takes"], "rk_test_")

# --- Re-authentication ------------------------------------------------------
status, _ = step_up(sec, "wrong-password")
check("a wrong password gets no step-up (403: it must not end the session)", status, 403)
status, SU = step_up(sec)
check("the right one does", (status, bool(SU)), (200, True))
status, _ = call("GET", f"/clubs/{CID}/stripe", token=SU)
check("a step-up token is not an access token", status, 401)

K1 = key()
status, js = call("PUT", f"/clubs/{CID}/stripe/key", {"restricted_key": K1}, sec)
check("the secretary without re-authenticating is refused", (status, code(js)), (403, "step_up_required"))
status, js = call("PUT", f"/clubs/{CID}/stripe/key", {"restricted_key": K1}, sec, step_up=sec)
check("an access token can't stand in for a step-up", (status, code(js)), (403, "step_up_required"))
_, SU_OUT = step_up(outsider)
status, js = call("PUT", f"/clubs/{CID}/stripe/key", {"restricted_key": K1}, sec, step_up=SU_OUT)
check("nor can somebody else's step-up", (status, code(js)), (403, "step_up_required"))

# --- Only the secretary -----------------------------------------------------
for who, tok in (("member", member), ("treasurer", treasurer), ("captain", captain), ("outsider", outsider)):
    _, su = step_up(tok)
    status, _ = call("PUT", f"/clubs/{CID}/stripe/key", {"restricted_key": K1}, tok, step_up=su)
    check(f"a {who} can't add a key, even re-authenticated", status, 403)
    status, _ = call("DELETE", f"/clubs/{CID}/stripe/key", token=tok, step_up=su)
    check(f"nor remove one", status, 403)
_, su_b = step_up(sec_b)
status, _ = call("PUT", f"/clubs/{CID}/stripe/key", {"restricted_key": K1}, sec_b, step_up=su_b)
check("another club's secretary can't set this club's key", status, 403)

# --- Which keys --------------------------------------------------------------
for label, bad, want in (
    ("an unrestricted sk_test_ key", "sk_test_" + "a" * 32, "unrestricted_key"),
    ("an unrestricted sk_live_ key", "sk_live_" + "a" * 32, "unrestricted_key"),
    ("a publishable key", "pk_test_" + "a" * 32, "publishable_key"),
    ("a live key on a test ring", "rk_live_" + "a" * 32, "wrong_key_mode"),
    ("something that isn't a key", "hello", "not_a_key"),
):
    status, js = call("PUT", f"/clubs/{CID}/stripe/key", {"restricted_key": bad}, sec, step_up=SU)
    check(f"refuses {label}", (status, code(js)), (400, want))
status, js = call("PUT", f"/clubs/{CID}/stripe/key", {"restricted_key": key("Revoked")}, sec, step_up=SU)
check("refuses a key Stripe doesn't accept", (status, code(js)), (400, "stripe_refused_key"))
status, js = call("PUT", f"/clubs/{CID}/stripe/key", {"restricted_key": key("NoCheckout")}, sec, step_up=SU)
check("refuses a key that can't open a checkout", (status, code(js)), (400, "stripe_refused_key"))
check("and nothing was stored for the club", vault("GET", f"data/fishers/int/clubs/{CID}/stripe")[0], 404)

# --- Saving ------------------------------------------------------------------
status, js = call("PUT", f"/clubs/{CID}/stripe/key", {"restricted_key": "  " + K1 + "\n"}, sec, step_up=SU)
check("the secretary saves a restricted test key", (status, js.get("state") if isinstance(js, dict) else js), (200, "ok"))
check("the reply shows only the last four", js.get("key_hint"), f"rk_test_…{K1[-4:]}")
_, s = call("GET", f"/clubs/{CID}/stripe", token=member)
check("the club now takes cards its own way", (s["mode"], s["cards_enabled"]), ("own_key", True))
check("a member isn't shown even the last four", s["own_key"]["key_hint"], None)

_, v, _ = vault("GET", f"data/fishers/int/clubs/{CID}/stripe")
stored = (v or {}).get("data", {}).get("data", {})
check("Vault holds the key at the club's own path", stored.get("restricted_key"), K1)
check("with its webhook secret", stored.get("webhook_secret", "").startswith("whsec_"), True)
fs = fake_state()
ep = fs["endpoints"].get(stored.get("webhook_endpoint_id"), {})
check("the club's webhook points at its own URL", ep.get("url", "").endswith(f"/payments/webhook/clubs/{CID}"), True)
check("and was made with the club's key", ep.get("key_last4"), K1[-4:])
check("the key-check checkout was expired straight away", fs["checkouts"][-1]["id"] in fs["expired"], True)

body = K1[8:]
leaks = sql(
    "SELECT (SELECT COUNT(*) FROM clubs c WHERE row_to_json(c)::text LIKE '%" + body + "%')"
    " + (SELECT COUNT(*) FROM club_payment_audit a WHERE row_to_json(a)::text LIKE '%" + body + "%')"
    " + (SELECT COUNT(*) FROM notifications_log n WHERE row_to_json(n)::text LIKE '%" + body + "%')")
check("the key is nowhere in the database", leaks, "0")
audit = sql(f"SELECT string_agg(action, ',' ORDER BY id) FROM club_payment_audit "
            f"WHERE club_id = '{CID}' AND action LIKE 'stripe_key%'")
check("the save is in the club's audit trail", audit, "stripe_key_set")

status, js = call("POST", f"/clubs/{CID}/stripe/connect", {}, sec)
check("Connect is refused while the club has its own key", (status, code(js)), (409, "own_key_in_use"))

# --- One account, one club ----------------------------------------------------
SHARED = key(f"Shared{STAMP}Z")
status, _ = call("PUT", f"/clubs/{CID_B}/stripe/key", {"restricted_key": SHARED}, sec_b, step_up=su_b)
check("club B saves its own key", status, 200)
CID_C = club(sec_b, "C")
status, js = call("PUT", f"/clubs/{CID_C}/stripe/key", {"restricted_key": key(f"Shared{STAMP}Z")}, sec_b, step_up=su_b)
check("a second club can't use the same Stripe account", (status, code(js)), (409, "account_in_use"))

# --- A ticket, paid with the club's own key ---------------------------------
_, event = call("POST", "/events", {
    "club_id": CID, "sport": "cricket", "event_subtype": "social", "title": f"Quiz {STAMP}",
    "start_at": "2027-01-24T19:00:00Z", "end_at": "2027-01-24T22:00:00Z",
    "ticket_price_cents": 500, "ticket_capacity": 20, "guests_allowed": 0}, sec)
_, ticket = call("POST", f"/events/{event['id']}/tickets", {"guests": 0}, member)
status, js = call("POST", f"/tickets/{ticket['id']}/pay", {}, member)
check("the apps still can't pay (website only)", (status, code(js)), (409, "pay_on_website"))
status, opened = call("POST", f"/tickets/{ticket['id']}/pay", {"return_to": "http://127.0.0.1:7311"}, member)
check("paying on the website opens a checkout", (status, bool((opened or {}).get("checkout_url"))), (200, True))
PID = opened["payment_id"]
last = fake_state()["checkouts"][-1]
check("opened with the club's own key", last["key_last4"], K1[-4:])
check("on its own account (no Stripe-Account header)", last["stripe_account_header"], None)
check("for our payment", last["metadata"].get("metadata[fishers_payment_id]"), PID)
route = sql(f"SELECT stripe_route || ' ' || stripe_account_id FROM payments WHERE id = '{PID}'")
check("the payment records the way and account", route.split(" ")[0], "own_key")

secret_a = stored["webhook_secret"]
_, vb, _ = vault("GET", f"data/fishers/int/clubs/{CID_B}/stripe")
secret_b = vb["data"]["data"]["webhook_secret"]


def deliver(club_id, secret, kind="checkout.session.completed", payment=None, extra=None):
    e = {"id": f"evt_{uuid.uuid4().hex}", "type": kind,
         "data": {"object": {"id": f"cs_{uuid.uuid4().hex}", "payment_intent": f"pi_{uuid.uuid4().hex}",
                             "metadata": {"fishers_payment_id": payment or PID}}}}
    e.update(extra or {})
    raw = json.dumps(e).encode()
    t = int(time.time())
    sig = hmac.new(secret.encode(), f"{t}.".encode() + raw, hashlib.sha256).hexdigest()
    path = f"/payments/webhook/clubs/{club_id}" if club_id else "/payments/webhook"
    return call("POST", path, raw=raw, headers={"Stripe-Signature": f"t={t},v1={sig}"})


status, _ = deliver(CID, secret_b)
check("club B's secret can't sign for club A's endpoint", status, 401)
status, out = deliver(CID_B, secret_b)
check("club B's endpoint can't settle club A's payment", (out or {}).get("refused"), "wrong_account")
status, out = deliver(None, PLATFORM)
check("nor can the platform's endpoint", (out or {}).get("refused"), "wrong_account")
status, out = deliver(CID, secret_a, extra={"account": "acct_someone_else"})
check("an event naming a connected account is ignored", (out or {}).get("acted"), False)
_, booking = call("GET", f"/events/{event['id']}/tickets", token=member)
check("so the ticket is still unpaid", booking["tickets"][0]["status"], "reserved")
status, out = deliver(CID, secret_a)
check("club A's own endpoint settles it", (status, (out or {}).get("acted")), (200, True))
_, booking = call("GET", f"/events/{event['id']}/tickets", token=member)
check("and the ticket is paid", booking["tickets"][0]["status"], "paid")

# --- Replacing the key -------------------------------------------------------
_, v1meta, _ = vault("GET", f"metadata/fishers/int/clubs/{CID}/stripe")
old_endpoint = stored["webhook_endpoint_id"]
K2 = key()
status, js = call("PUT", f"/clubs/{CID}/stripe/key", {"restricted_key": K2}, sec, step_up=SU)
check("the secretary replaces the key", (status, js.get("key_hint")), (200, f"rk_test_…{K2[-4:]}"))
_, v, _ = vault("GET", f"data/fishers/int/clubs/{CID}/stripe")
check("Vault now holds the new key", v["data"]["data"]["restricted_key"], K2)
_, meta, _ = vault("GET", f"metadata/fishers/int/clubs/{CID}/stripe")
versions = meta["data"]["versions"]
check("and the old version is destroyed, not just superseded", versions["1"]["destroyed"], True)
check("the old key's webhook is removed from Stripe", old_endpoint in fake_state()["deleted"], True)
audit = sql(f"SELECT string_agg(action, ',' ORDER BY id) FROM club_payment_audit "
            f"WHERE club_id = '{CID}' AND action LIKE 'stripe_key%'")
check("the replacement is audited", audit, "stripe_key_set,stripe_key_replaced")

# --- Stripe stops accepting the key ------------------------------------------
http("POST", FAKE + "/__revoke", {"last4": K2[-4:]})
_, ticket2 = call("POST", f"/events/{event['id']}/tickets", {"guests": 0}, treasurer)
status, js = call("POST", f"/tickets/{ticket2['id']}/pay", {"return_to": "http://127.0.0.1:7311"}, treasurer)
check("a revoked key stops card payments", (status, code(js)), (409, "club_cards_off"))
_, s = call("GET", f"/clubs/{CID}/stripe", token=sec)
check("the secretary sees the key as not working", (s["own_key"]["state"], s["cards_enabled"]), ("invalid", False))
told = sql(f"SELECT COUNT(*) FROM notifications_log n JOIN users u ON u.id = n.user_id "
           f"WHERE u.email = 'oksec{STAMP}@t.test' AND n.type = 'stripe_key_invalid'")
check("and is told once", told, "1")

# --- Removing it -------------------------------------------------------------
status, js = call("DELETE", f"/clubs/{CID}/stripe/key", token=sec)
check("removing needs a step-up too", (status, code(js)), (403, "step_up_required"))
status, js = call("DELETE", f"/clubs/{CID}/stripe/key", token=sec, step_up=SU)
check("the secretary removes the key", (status, js.get("state")), (200, "not_set"))
check("and it is gone from Vault, every version", vault("GET", f"metadata/fishers/int/clubs/{CID}/stripe")[0], 404)
_, s = call("GET", f"/clubs/{CID}/stripe", token=member)
check("the club takes no cards", (s["mode"], s["cards_enabled"]), ("none", False))
status, _ = deliver(CID, secret_a)
check("its old webhook secret is no longer accepted", status, 401)

# --- Nothing leaked --------------------------------------------------------------
for name, k in (("first", K1), ("second", K2), ("shared", SHARED)):
    b = k[8:].encode()
    check(f"the {name} key is in no API reply", any(b in r for r in SEEN), False)
    if LOG:
        with open(LOG, "rb") as f:
            check(f"the {name} key is not in the API's log", b in f.read(), False)
if LOG:
    with open(LOG, "rb") as f:
        check("no webhook secret is in the API's log", secret_a.encode() in f.read(), False)

print()
if failures:
    print("FAILURES:")
    for f in failures:
        print(" -", f)
    raise SystemExit(1)
print("all good")
PY
