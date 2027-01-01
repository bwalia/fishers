#!/usr/bin/env bash
# A club's own Stripe account (docs/STRIPE_CARD_PAYMENTS_PLAN.md §4, §10 T17–T24).
#
# What this pins shut: money for club A settled by an event from somebody
# else's Stripe account; anyone who isn't the secretary (treasurer and
# captain included) connecting, re-checking or disconnecting the club's
# account, from the website or an app; a club whose access was revoked still offering cards; and
# the "pay on the website" list the apps send people to.
#
# Needs an API started with known webhook secrets and NO Stripe secret key
# (nothing is ever charged), and psql access to its database to stand in for
# Stripe creating an account:
#
#   STRIPE_SECRET_KEY= STRIPE_WEBHOOK_SECRET=whsec_smoke_platform \
#   STRIPE_CONNECT_WEBHOOK_SECRET=whsec_smoke_connect API_PORT=7314 fishers-api
#   ./scripts/smoke-stripe-connect.sh [http://127.0.0.1:7314]
#
# SMOKE_PSQL overrides how the database is reached (default: the compose
# container).
set -euo pipefail

BASE="${1:-http://127.0.0.1:7314}/api/v1"
export SMOKE_BASE="$BASE"
export SMOKE_PSQL="${SMOKE_PSQL:-docker exec -i fishers-postgres psql -U fishers -d fishers -tA}"

curl -sf "${1:-http://127.0.0.1:7314}/health" >/dev/null || {
  echo "no API at ${1:-http://127.0.0.1:7314} — start one first" >&2
  exit 1
}

python3 - <<'PY'
import hashlib, hmac, json, os, shlex, subprocess, time, urllib.request, urllib.error, uuid

BASE = os.environ["SMOKE_BASE"]
PSQL = shlex.split(os.environ["SMOKE_PSQL"])
STAMP = int(time.time())
PLATFORM, CONNECT = "whsec_smoke_platform", "whsec_smoke_connect"
failures = []


def call(method, path, body=None, token=None, headers=None, raw=None):
    data = raw if raw is not None else (json.dumps(body).encode() if body is not None else None)
    req = urllib.request.Request(BASE + path, data=data,
                                 headers={"Content-Type": "application/json", **(headers or {})},
                                 method=method)
    if token:
        req.add_header("Authorization", "Bearer " + token)
    try:
        with urllib.request.urlopen(req) as r:
            out = r.read()
            return r.status, (json.loads(out) if out else None)
    except urllib.error.HTTPError as e:
        out = e.read()
        try:
            return e.code, json.loads(out)
        except ValueError:
            return e.code, out.decode()[:200]


def sql(q):
    return subprocess.run(PSQL, input=q, capture_output=True, text=True, check=True).stdout.strip()


def webhook(event, secret):
    body = json.dumps(event).encode()
    t = int(time.time())
    sig = hmac.new(secret.encode(), f"{t}.".encode() + body, hashlib.sha256).hexdigest()
    return call("POST", "/payments/webhook", raw=body, headers={"Stripe-Signature": f"t={t},v1={sig}"})


def check(label, got, want):
    ok = got == want
    print(f"{'ok  ' if ok else 'FAIL'} {label}: {got!r}")
    if not ok:
        failures.append(f"{label}: got {got!r}, wanted {want!r}")


def signup(tag):
    _, u = call("POST", "/auth/signup", {
        "name": f"Connect {tag}", "email": f"sc{tag}{STAMP}@t.test", "password": "password123"})
    return u["access_token"]


sec = signup("sec")
member = signup("mem")
outsider = signup("out")
treasurer = signup("tre")
captain = signup("cap")
_, club = call("POST", "/clubs", {"name": f"Connect CC {STAMP}", "sport_types": ["cricket"]}, sec)
CID = club["id"]
call("POST", f"/clubs/{CID}/members", {"identifier": f"scmem{STAMP}@t.test", "role": "member"}, sec)
call("POST", f"/clubs/{CID}/members", {"identifier": f"sctre{STAMP}@t.test", "role": "member"}, sec)
call("POST", f"/clubs/{CID}/members", {"identifier": f"sccap{STAMP}@t.test", "role": "team_captain"}, sec)
# The treasurer keeps the books but does not choose where the money goes.
sql(f"UPDATE club_members SET is_treasurer = TRUE WHERE club_id = '{CID}' AND user_id = "
    f"(SELECT id FROM users WHERE email = 'sctre{STAMP}@t.test')")

# --- Status: members read it, only the secretary manages it ----------------
status, s = call("GET", f"/clubs/{CID}/stripe", token=member)
check("a member can read the club's card status", status, 200)
check("which starts not connected", s["state"], "not_connected")
check("and a member can't manage it", s["can_manage"], False)
check("nor is a member sent to the club's dashboard", s["dashboard_url"], None)
_, s = call("GET", f"/clubs/{CID}/stripe", token=sec)
check("the secretary can manage it", s["can_manage"], True)
status, _ = call("GET", f"/clubs/{CID}/stripe", token=outsider)
check("somebody outside the club can't read it", status, 403)

status, _ = call("POST", f"/clubs/{CID}/stripe/connect", {"return_to": "http://127.0.0.1:7311"}, member)
check("T19: a member who isn't the secretary can't connect", status, 403)
status, _ = call("POST", f"/clubs/{CID}/stripe/disconnect", {}, member)
check("nor disconnect", status, 403)
status, _ = call("POST", f"/clubs/{CID}/stripe/refresh", {}, member)
check("nor ask Stripe again", status, 403)

# The apps call the same routes as the website (plan §4.6), so the check that
# counts is this one on the server, not which buttons a screen draws.
for who, tok in (("treasurer", treasurer), ("captain", captain), ("outsider", outsider)):
    _, s = call("GET", f"/clubs/{CID}/stripe", token=tok)
    if who != "outsider":
        check(f"a {who} is not offered the buttons", s["can_manage"], False)
    for action, body in (("connect", {}), ("refresh", {}), ("disconnect", {})):
        status, _ = call("POST", f"/clubs/{CID}/stripe/{action}", body, tok)
        check(f"a {who} can't {action} (app or website)", status, 403)

status, _ = call("POST", f"/clubs/{CID}/stripe/connect", {"return_to": "http://127.0.0.1:7311"}, sec)
check("with no Stripe key here, connecting says cards are off", status, 409)
status, _ = call("POST", f"/clubs/{CID}/stripe/connect", {}, sec)
check("so does the app's connect, which names no website", status, 409)
status, s = call("POST", f"/clubs/{CID}/stripe/refresh", {}, sec)
check("the secretary can ask Stripe again", (status, s["can_manage"]), (200, True))

# Stand in for Stripe having opened the club's account.
ACCT, OTHER = f"acct_smoke{STAMP}a", f"acct_smoke{STAMP}b"
sql(f"UPDATE clubs SET stripe_account_id = '{ACCT}', stripe_charges_enabled = TRUE, "
    f"stripe_account_name = 'Connect CC' WHERE id = '{CID}'")
_, s = call("GET", f"/clubs/{CID}/stripe", token=member)
check("T17: a connected account shows as connected", s["state"], "connected")
check("with the name the money goes to", s["account_name"], "Connect CC")

# --- account.updated keeps the flags in step -----------------------------
status, out = webhook({"id": f"evt_{uuid.uuid4().hex}", "type": "account.updated", "account": ACCT,
                       "data": {"object": {"id": ACCT, "charges_enabled": False,
                                           "details_submitted": True}}}, CONNECT)
check("account.updated is accepted on the Connect endpoint", status, 200)
_, s = call("GET", f"/clubs/{CID}/stripe", token=member)
check("T23: Stripe pausing charges shows as needs details", s["state"], "needs_details")
sql(f"UPDATE clubs SET stripe_charges_enabled = TRUE WHERE id = '{CID}'")

# --- A ticket, paid on the club's account --------------------------------
_, event = call("POST", "/events", {
    "club_id": CID, "sport": "cricket", "event_subtype": "social", "title": f"Quiz {STAMP}",
    "start_at": "2027-01-24T19:00:00Z", "end_at": "2027-01-24T22:00:00Z",
    "ticket_price_cents": 500, "ticket_capacity": 20, "guests_allowed": 0}, sec)
_, ticket = call("POST", f"/events/{event['id']}/tickets", {"guests": 0}, member)

status, due = call("GET", "/me/payments-due", token=member)
mine = [i for i in (due or {}).get("items", []) if i["id"] == ticket["id"]]
check("the website's My tickets lists the unpaid ticket", len(mine), 1)
check("as unpaid", mine[0]["paid"] if mine else None, False)
check("with a link to pay it", mine[0]["path"] if mine else None, f"/events/{event['id']}/tickets")

status, opened = call("POST", f"/tickets/{ticket['id']}/pay", {"return_to": "http://127.0.0.1:7311"}, member)
check("paying on the website opens a payment", status, 200)
PID = opened["payment_id"]
# With a real key the server stamps the club's account; here it stands in.
sql(f"UPDATE payments SET stripe_account_id = '{ACCT}' WHERE id = '{PID}'")

def completed(account, secret):
    e = {"id": f"evt_{uuid.uuid4().hex}", "type": "checkout.session.completed",
         "data": {"object": {"id": f"cs_{uuid.uuid4().hex}", "payment_intent": f"pi_{uuid.uuid4().hex}",
                             "metadata": {"fishers_payment_id": PID}}}}
    if account:
        e["account"] = account
    return webhook(e, secret)

status, out = completed(OTHER, CONNECT)
check("T22: a signed event from another club's account is refused", (out or {}).get("refused"), "wrong_account")
status, out = completed(None, PLATFORM)
check("so is one from the platform's own account", (out or {}).get("refused"), "wrong_account")
_, booking = call("GET", f"/events/{event['id']}/tickets", token=member)
check("and the ticket is still unpaid", booking["tickets"][0]["status"], "reserved")

status, out = completed(ACCT, CONNECT)
check("T18: the club's own account settles it", (out or {}).get("acted"), True)
_, booking = call("GET", f"/events/{event['id']}/tickets", token=member)
check("and the ticket is paid", booking["tickets"][0]["status"], "paid")
_, due = call("GET", "/me/payments-due", token=member)
mine = [i for i in due["items"] if i["id"] == ticket["id"]]
check("My tickets shows it paid", mine[0]["paid"] if mine else None, True)
check("recorded as paid by card", sql(f"SELECT payment_method FROM event_tickets WHERE id = '{ticket['id']}'"),
      "stripe")

# --- A booking marked paid, cancelled, booked again, then paid by card -----
# What happened on INT: the secretary recorded a transfer, the booking was
# cancelled and made again, and the card payment that followed was booked as
# the old transfer, dated the day before and stamped with the secretary.
_, event2 = call("POST", "/events", {
    "club_id": CID, "sport": "cricket", "event_subtype": "social", "title": f"Dinner {STAMP}",
    "start_at": "2027-01-31T19:00:00Z", "end_at": "2027-01-31T22:00:00Z",
    "ticket_price_cents": 2000, "ticket_capacity": 20, "guests_allowed": 2}, sec)
_, t2 = call("POST", f"/events/{event2['id']}/tickets", {"guests": 0}, member)
status, _ = call("POST", f"/tickets/{t2['id']}/mark-paid", {"method": "transfer"}, sec)
check("the secretary records a transfer", status, 200)
status, _ = call("POST", f"/tickets/{t2['id']}/cancel", None, member)
check("the booking is cancelled", status, 200)
sql(f"UPDATE event_tickets SET paid_at = paid_at - INTERVAL '1 day' WHERE id = '{t2['id']}'")
status, again = call("POST", f"/events/{event2['id']}/tickets", {"guests": 2}, member)
check("and made again for three", (status, again.get("status")), (200, "reserved"))
check("which starts with no payment against it",
      sql(f"SELECT COALESCE(payment_method, '-') || ',' || (paid_at IS NULL) || ',' || (paid_by IS NULL) "
          f"FROM event_tickets WHERE id = '{t2['id']}'"), "-,true,true")

status, opened = call("POST", f"/tickets/{t2['id']}/pay", {"return_to": "http://127.0.0.1:7311"}, member)
check("paying for the new booking opens a payment", status, 200)
PID = opened["payment_id"]
sql(f"UPDATE payments SET stripe_account_id = '{ACCT}' WHERE id = '{PID}'")
# Paid with details saved in Link: Stripe's charge carries no `card`.
status, out = webhook({"id": f"evt_{uuid.uuid4().hex}", "type": "charge.succeeded", "account": ACCT,
                       "data": {"object": {"id": f"ch_{uuid.uuid4().hex}", "metadata": {"fishers_payment_id": PID},
                                           "receipt_url": "https://pay.stripe.com/receipts/smoke",
                                           "payment_method_details": {"type": "link", "link": {}}}}},
                      CONNECT)
check("a Link charge is accepted", (out or {}).get("recorded"), "charge")
check("and recorded as Link", sql(f"SELECT card_brand FROM payments WHERE id = '{PID}'"), "link")
status, out = completed(ACCT, CONNECT)
check("the card payment settles it", (out or {}).get("acted"), True)
check("as paid by card, today, by nobody on the committee",
      sql(f"SELECT status || ',' || payment_method || ',' || (paid_at > NOW() - INTERVAL '1 minute') "
          f"|| ',' || (paid_by IS NULL) FROM event_tickets WHERE id = '{t2['id']}'"),
      "paid,stripe,true,true")
status, out = completed(ACCT, CONNECT)
check("a replayed settlement changes nothing",
      sql(f"SELECT payment_method FROM event_tickets WHERE id = '{t2['id']}'"), "stripe")

# --- The club takes our access away from Stripe's side --------------------
status, out = webhook({"id": f"evt_{uuid.uuid4().hex}", "type": "account.application.deauthorized",
                       "account": ACCT, "data": {"object": {"id": "ca_smoke", "object": "application"}}},
                      CONNECT)
check("deauthorisation is accepted", (out or {}).get("acted"), True)
_, s = call("GET", f"/clubs/{CID}/stripe", token=member)
check("T21: a club that revoked access shows not connected", s["state"], "not_connected")
audit = sql(f"SELECT string_agg(action, ',' ORDER BY id) FROM club_payment_audit "
            f"WHERE club_id = '{CID}' AND action LIKE 'stripe_%'")
check("and the disconnect is in the club's audit trail", audit, "stripe_disconnect")
notes = sql(f"SELECT COUNT(*) FROM notifications_log n JOIN users u ON u.id = n.user_id "
            f"WHERE u.email = 'scsec{STAMP}@t.test' AND n.type = 'stripe_disconnected'")
check("and the secretary is told", notes, "1")

# --- The secretary disconnects -------------------------------------------
sql(f"UPDATE clubs SET stripe_account_id = '{ACCT}', stripe_charges_enabled = TRUE WHERE id = '{CID}'")
status, s = call("POST", f"/clubs/{CID}/stripe/disconnect", {}, sec)
check("T20: the secretary can disconnect", (status, s["state"]), (200, "not_connected"))
# Each disconnect counts towards the key the next account is opened with, so
# connecting again opens a new account rather than Stripe replaying the old.
disconnects = sql(f"SELECT COUNT(*) FROM club_payment_audit "
                  f"WHERE club_id = '{CID}' AND action = 'stripe_disconnect'")
check("both disconnects are counted for the next connection", disconnects, "2")

print()
if failures:
    print("FAILURES:")
    for f in failures:
        print(" -", f)
    raise SystemExit(1)
print("all good")
PY
