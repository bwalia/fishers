#!/usr/bin/env bash
# Who may change or delete a fixture, and what deleting does.
#
# Whoever set the fixture up, a captain or the club secretary can edit it,
# call it off or delete it. Nobody else can, and the apps are told which of
# those the person looking is, so they show the buttons only to them. Moving a
# fixture keeps its length and tells the players; deleting one tells them it
# is gone. One with money on it is called off instead.
#
#   ./scripts/smoke-fixture-edit.sh [http://127.0.0.1:7312]
set -euo pipefail

ROOT="${1:-http://127.0.0.1:7312}"
export SMOKE_BASE="$ROOT/api/v1"
curl -sf "$ROOT/health" >/dev/null || { echo "no API at $ROOT" >&2; exit 1; }

python3 - <<'PY'
import json, os, time, urllib.error, urllib.request
from datetime import datetime, timedelta, timezone

BASE = os.environ["SMOKE_BASE"]
STAMP = int(time.time())
failures = []


def call(method, path, body=None, token=None):
    req = urllib.request.Request(
        BASE + path,
        data=json.dumps(body).encode() if body is not None else None,
        headers={"Content-Type": "application/json"}, method=method)
    if token:
        req.add_header("Authorization", "Bearer " + token)
    try:
        with urllib.request.urlopen(req) as r:
            raw = r.read()
            return r.status, (json.loads(raw) if raw else None)
    except urllib.error.HTTPError as e:
        raw = e.read()
        try:
            return e.code, json.loads(raw)
        except ValueError:
            return e.code, raw.decode()[:160]


def check(label, got, want):
    ok = got == want
    print(f"{'ok  ' if ok else 'FAIL'} {label}: {got!r}")
    if not ok:
        failures.append(f"{label}: got {got!r}, wanted {want!r}")


def signup(name, tag):
    email = f"fx{tag}{STAMP}@t.test"
    status, u = call("POST", "/auth/signup", {"name": name, "email": email, "password": "password123"})
    assert status == 200, (status, u)
    return u["access_token"], u["user"]["id"], email


def iso(dt):
    return dt.strftime("%Y-%m-%dT%H:%M:%SZ")


def parse(s):
    return datetime.fromisoformat(s.replace("Z", "+00:00"))


def notes(token, kind):
    """The bodies of this person's notifications of one kind."""
    _, page = call("GET", f"/notifications?kind={kind}", token=token)
    return [(n.get("payload") or {}).get("body") or "" for n in (page or {}).get("items", [])]


secretary, _, _ = signup("FX Secretary", "s")
_, club = call("POST", "/clubs", {"name": f"Fixture Edit CC {STAMP}", "sport_types": ["cricket"]}, secretary)
cid = club["id"]

people = {}
for tag, name, role in [("c", "FX Captain", "team_captain"), ("v", "FX Vice", "team_vice_captain"),
                        ("m", "FX Member", "member"), ("k", "FX Keen", "team_captain")]:
    tok, uid, email = signup(name, tag)
    status, _ = call("POST", f"/clubs/{cid}/members", {"identifier": email, "role": role}, secretary)
    assert status == 200, (name, status)
    people[tag] = (tok, uid)
captain, vice, member, keen = (people[k][0] for k in "cvmk")
keen_id = people["k"][1]

elsewhere = signup("FX Other", "o")[0]
_, other = call("POST", "/clubs", {"name": f"Elsewhere CC {STAMP}", "sport_types": ["cricket"]}, elsewhere)

start = (datetime.now(timezone.utc) + timedelta(days=10)).replace(hour=13, minute=0, second=0, microsecond=0)


def fixture(token, title):
    status, e = call("POST", "/events", {
        "club_id": cid, "sport": "cricket", "event_subtype": "league_match", "title": title,
        "start_at": iso(start), "end_at": iso(start + timedelta(hours=5))}, token)
    assert status == 200, (title, status, e)
    return e["id"]


# ── Who sees Edit ─────────────────────────────────────────────────────────────
f1 = fixture(secretary, "FX v Somebody")
for label, tok, edit, squad in [("secretary", secretary, True, True), ("captain", captain, True, True),
                                ("vice captain", vice, False, True), ("member", member, False, False)]:
    _, e = call("GET", f"/events/{f1}", token=tok)
    check(f"{label} can_edit", e.get("can_edit"), edit)
    check(f"{label} can_manage_squad", e.get("can_manage_squad"), squad)

# ── Who may change it ─────────────────────────────────────────────────────────
check("member cannot rename it", call("PATCH", f"/events/{f1}", {"title": "Mine now"}, member)[0], 403)
check("vice captain cannot rename it", call("PATCH", f"/events/{f1}", {"title": "Mine now"}, vice)[0], 403)
check("member cannot delete it", call("DELETE", f"/events/{f1}", token=member)[0], 403)
check("member cannot call it off", call("POST", f"/events/{f1}/status", {"status": "postponed"}, member)[0], 403)
check("vice captain can still call it off", call("POST", f"/events/{f1}/status", {"status": "postponed"}, vice)[0], 200)
check("and put it back on", call("POST", f"/events/{f1}/status", {"status": "scheduled"}, vice)[0], 200)

# ── Moving it ─────────────────────────────────────────────────────────────────
call("POST", f"/events/{f1}/rsvp", {"status": "going"}, member)
later = start + timedelta(days=1, hours=1)
status, e = call("PATCH", f"/events/{f1}", {"start_at": iso(later)}, captain)
check("captain moves it", status, 200)
check("the start moved", parse(e["start_at"]), later)
check("the finish moved with it", parse(e["end_at"]), later + timedelta(hours=5))
check("the edit says the captain may still edit", e.get("can_edit"), True)
moved = [b for b in notes(member, "fixture_update") if "has moved" in b]
check("the player coming was told it moved", len(moved), 1)

status, e = call("PATCH", f"/events/{f1}", {"end_at": iso(later - timedelta(hours=1))}, captain)
check("a finish before the start is refused", status, 400)
check("a blank name is refused", call("PATCH", f"/events/{f1}", {"title": "  "}, captain)[0], 400)

_, ground = call("POST", f"/clubs/{cid}/venues", {"name": "The Rec"}, secretary)
_, theirs = call("POST", f"/clubs/{other['id']}/venues", {"name": "Not Ours"}, elsewhere)
status, e = call("PATCH", f"/events/{f1}", {"venue_id": ground["id"]}, captain)
check("a ground of the club's is taken", (status, e.get("venue_id")), (200, ground["id"]))
check("another club's ground is refused",
      call("PATCH", f"/events/{f1}", {"venue_id": theirs["id"]}, captain)[0], 400)
status, e = call("PATCH", f"/events/{f1}", {"venue_id": None}, captain)
check("the ground can be cleared", (status, e.get("venue_id")), (200, None))
status, e = call("PATCH", f"/events/{f1}", {"title": "FX v Somebody Else"}, captain)
check("leaving venue_id out leaves the ground alone", (status, e.get("venue_id")), (200, None))

# ── Whoever set it up keeps it, even after standing down ──────────────────────
f2 = fixture(keen, "Keen's friendly")
check("the secretary stands the captain down",
      call("PATCH", f"/clubs/{cid}/members/{keen_id}", {"role": "member"}, secretary)[0], 200)
_, e = call("GET", f"/events/{f2}", token=keen)
check("the creator can still edit it", e.get("can_edit"), True)
check("the creator can rename it", call("PATCH", f"/events/{f2}", {"title": "Keen's XI"}, keen)[0], 200)
check("the creator can call it off", call("POST", f"/events/{f2}/status", {"status": "postponed"}, keen)[0], 200)
check("but not a fixture somebody else set up", call("PATCH", f"/events/{f1}", {"title": "x"}, keen)[0], 403)
check("the creator can delete it", call("DELETE", f"/events/{f2}", token=keen)[0], 204)
check("and it is gone", call("GET", f"/events/{f2}", token=secretary)[0], 404)

# ── Deleting tells the players ────────────────────────────────────────────────
f3 = fixture(secretary, "FX Doomed")
call("POST", f"/events/{f3}/rsvp", {"status": "maybe"}, member)
check("the secretary deletes it", call("DELETE", f"/events/{f3}", token=secretary)[0], 204)
gone = [b for b in notes(member, "fixture_removed") if "FX Doomed" in b]
check("the player who might have come was told", len(gone), 1)

# ── Money on it: call it off instead ──────────────────────────────────────────
f4 = fixture(secretary, "FX Dinner")
check("tickets go on sale", call("PATCH", f"/events/{f4}", {"ticket_price_cents": 1500}, secretary)[0], 200)
status, ticket = call("POST", f"/events/{f4}/tickets", {"guests": 0}, member)
check("a member books a ticket", status, 200)
check("it is paid at the door",
      call("POST", f"/tickets/{ticket['id']}/mark-paid", {"method": "cash"}, secretary)[0], 200)
status, err = call("DELETE", f"/events/{f4}", token=secretary)
check("a fixture with money on it is not deleted", status, 409)
print("     said:", (err or {}).get("error") if isinstance(err, dict) else err)
check("it is still there", call("GET", f"/events/{f4}", token=secretary)[0], 200)

print()
if failures:
    print(f"{len(failures)} failed:")
    for f in failures:
        print("  -", f)
    raise SystemExit(1)
print("all fixture edit checks passed")
PY
