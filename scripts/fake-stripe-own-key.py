#!/usr/bin/env python3
"""A stand-in for the few Stripe calls a club's own restricted key makes.

Used by scripts/smoke-club-own-key.sh with STRIPE_API_BASE pointing here.
Nothing leaves this machine and nothing is charged.

Keys decide what happens, so a test can choose:
  contains "Revoked"     every call is 401 (a deleted or rolled key)
  contains "NoCheckout"  checkout is 403 (missing Checkout Sessions: Write)
  contains "Shared<x>Z"  the account is acct_shared_<x>, the same for every
                         key naming that <x> (one account, two clubs)
  otherwise              the account is acct_fake<hash of key>

GET /__state returns what was made: checkouts (with the key's last 4 only)
and webhook endpoints with their signing secrets, so the smoke can sign events
as the club's own endpoint would. POST /__revoke {"last4": "…"} breaks a key
from then on, as deleting it in Stripe's dashboard would.
"""
import hashlib
import json
import sys
import urllib.parse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

STATE = {"checkouts": [], "expired": [], "endpoints": {}, "deleted": [], "revoked": []}
COUNTER = {"n": 0}


def nxt(prefix):
    COUNTER["n"] += 1
    return f"{prefix}_fake{COUNTER['n']}"


class H(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def reply(self, code, obj):
        body = json.dumps(obj).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def key(self):
        auth = self.headers.get("Authorization", "")
        return auth[7:] if auth.startswith("Bearer ") else ""

    def refused(self, key):
        if "Revoked" in key or key[-4:] in STATE["revoked"]:
            # Stripe quotes the key it was given, partly masked. The API must
            # scrub it before it logs or shows it.
            self.reply(401, {"error": {"message": f"Invalid API Key provided: {key[:12]}****{key[-4:]}"}})
            return True
        return False

    def form(self):
        n = int(self.headers.get("Content-Length") or 0)
        return urllib.parse.parse_qs(self.rfile.read(n).decode()) if n else {}

    def do_GET(self):
        if self.path == "/__state":
            return self.reply(200, STATE)
        key = self.key()
        if self.refused(key):
            return
        if self.path == "/v1/account":
            if "Shared" in key:
                acct = "acct_shared_" + key.split("Shared", 1)[1].split("Z", 1)[0]
            else:
                acct = "acct_fake" + hashlib.sha1(key.encode()).hexdigest()[:10]
            return self.reply(200, {"id": acct, "settings": {"dashboard": {"display_name": "Fake Club Ltd"}}})
        self.reply(404, {"error": {"message": "no such route"}})

    def do_POST(self):
        if self.path == "/__revoke":
            n = int(self.headers.get("Content-Length") or 0)
            STATE["revoked"].append(json.loads(self.rfile.read(n))["last4"])
            return self.reply(200, {})
        key = self.key()
        form = self.form()
        if self.refused(key):
            return
        if self.path == "/v1/checkout/sessions":
            if "NoCheckout" in key:
                return self.reply(403, {"error": {"message": "The provided key does not have the required permissions"}})
            sid = nxt("cs")
            STATE["checkouts"].append({
                "id": sid,
                "key_last4": key[-4:],
                "stripe_account_header": self.headers.get("Stripe-Account"),
                "metadata": {k: v[0] for k, v in form.items() if k.startswith("metadata")},
                "application_fee": form.get("payment_intent_data[application_fee_amount]", [None])[0],
                "amount": form.get("line_items[0][price_data][unit_amount]", [None])[0],
            })
            return self.reply(200, {"id": sid, "url": f"https://checkout.fake/{sid}"})
        if self.path.startswith("/v1/checkout/sessions/") and self.path.endswith("/expire"):
            STATE["expired"].append(self.path.split("/")[4])
            return self.reply(200, {"status": "expired"})
        if self.path == "/v1/webhook_endpoints":
            wid = nxt("we")
            STATE["endpoints"][wid] = {
                "url": form.get("url", [""])[0],
                "events": form.get("enabled_events[]", []),
                "secret": "whsec_" + hashlib.sha1(wid.encode()).hexdigest(),
                "key_last4": key[-4:],
                "club": form.get("metadata[fishers_club_id]", [""])[0],
            }
            return self.reply(200, {"id": wid, "secret": STATE["endpoints"][wid]["secret"]})
        self.reply(404, {"error": {"message": "no such route"}})

    def do_DELETE(self):
        key = self.key()
        if self.refused(key):
            return
        if self.path.startswith("/v1/webhook_endpoints/"):
            wid = self.path.rsplit("/", 1)[1]
            STATE["deleted"].append(wid)
            return self.reply(200, {"id": wid, "deleted": True})
        self.reply(404, {"error": {"message": "no such route"}})


if __name__ == "__main__":
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 12111
    ThreadingHTTPServer(("127.0.0.1", port), H).serve_forever()
