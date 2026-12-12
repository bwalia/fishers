#!/usr/bin/env bash
# Interim (plan "B"): let the INT API reach clubs' Stripe keys in WSLVault with
# an API key, until Kubernetes auth is enabled on WSLVault (plan "A").
#
# For each brand (gullycricket, fishers) on int only:
#   1. a policy <brand>-int-club-stripe: read/write on
#      secret/data/<brand>/int/clubs/*/stripe (one segment), delete on its
#      metadata, update on destroy. Nothing else: no list, no config.
#   2. an API key with only that policy (wslvault's long-lived credential; the
#      API exchanges it hourly for a token).
#   3. VAULT_ADDR, VAULT_KV_MOUNT, VAULT_KV_PREFIX and VAULT_API_KEY merged into
#      kv/<brand>/int/config (check-and-set, every other key kept), which the
#      fishers-secrets ExternalSecret already syncs into the API's env.
#   4. checks the key: its own clubs' path is allowed, the ring's config and
#      the other brand are refused.
#
# Needs a JWT for the WSLVault tenant that holds kv/<brand>/int/config (the
# tenant the wslvault-backend store reads), with permission to create policies
# and API keys. Asked for without echoing if WSLVAULT_ADMIN_JWT is unset.
# Prints statuses only, never a token or key.
#
#   bash devops/vault/club-stripe-keys/wslvault-int-apikey.sh
set -euo pipefail

export WSLVAULT_ADDR="${WSLVAULT_ADDR:-https://vault.workstation.co.uk}"
if [ -z "${WSLVAULT_ADMIN_JWT:-}" ]; then
  read -rsp "WSLVault admin JWT for the INT tenant (not shown): " WSLVAULT_ADMIN_JWT
  echo
fi
export WSLVAULT_ADMIN_JWT
export BRANDS="${BRANDS:-gullycricket fishers}"

python3 -I - <<'PY'
import json, os, sys, urllib.request, urllib.error

ADDR = os.environ["WSLVAULT_ADDR"].rstrip("/")
ADMIN = os.environ["WSLVAULT_ADMIN_JWT"].strip()
BRANDS = os.environ["BRANDS"].split()
ok = True


def call(method, path, body=None, token=ADMIN):
    req = urllib.request.Request(
        ADDR + path, method=method,
        data=json.dumps(body).encode() if body is not None else None,
        headers={"Content-Type": "application/json", "Authorization": "Bearer " + token,
                 "X-Vault-Token": token})
    try:
        with urllib.request.urlopen(req, timeout=30) as r:
            raw = r.read()
            return r.status, (json.loads(raw) if raw else None)
    except urllib.error.HTTPError as e:
        raw = e.read()
        try:
            return e.code, json.loads(raw)
        except ValueError:
            return e.code, None


def say(label, good, detail=""):
    global ok
    ok = ok and good
    print(f"{'ok  ' if good else 'FAIL'} {label}{(': ' + detail) if detail else ''}")


def errors(js):
    if isinstance(js, dict):
        return str(js.get("errors") or js.get("message") or js.get("error") or "")[:160]
    return ""


for brand in BRANDS:
    print(f"\n== {brand} / int")
    other = next((b for b in ("gullycricket", "fishers") if b != brand), "fishers")
    name = f"{brand}-int-club-stripe"
    clubs = f"{brand}/int/clubs/*/stripe"

    status, js = call("POST", "/v1/policies", {"name": name, "rules": [
        {"paths": [f"secret/data/{clubs}"], "capabilities": ["read", "write"]},
        {"paths": [f"secret/metadata/{clubs}"], "capabilities": ["delete"]},
        {"paths": [f"secret/destroy/{clubs}"], "capabilities": ["update"]},
    ]})
    say(f"policy {name}", status in (200, 201, 204, 409), f"{status} {errors(js) if status >= 300 else ''}".strip())
    if status >= 300 and status != 409:
        continue

    status, js = call("POST", "/v1/api-keys", {"name": name, "policies": [name], "mfa_required": False})
    key = (js or {}).get("key") if isinstance(js, dict) else None
    say("api key", status in (200, 201) and bool(key), f"{status} {errors(js) if not key else ''}".strip())
    if not key:
        continue

    # Check it before handing it to the API.
    status, js = call("POST", "/v1/auth/api-key", {"api_key": key}, token="")
    token = (js or {}).get("token") if isinstance(js, dict) else None
    say("the key logs in", bool(token), str(status))
    if not token:
        continue
    probe = f"/v1/kv/data/{brand}/int/clubs/00000000-0000-0000-0000-000000000000/stripe"
    s, _ = call("GET", probe, token=token)
    say("it can reach its own clubs' path (404 = allowed, nothing there)", s in (200, 404), str(s))
    s, _ = call("GET", f"/v1/kv/data/{brand}/int/config", token=token)
    say("it can't read the ring's config", s in (403, 401), str(s))
    s, _ = call("GET", f"/v1/kv/data/{other}/int/clubs/00000000-0000-0000-0000-000000000000/stripe", token=token)
    say(f"it can't reach {other}'s clubs", s in (403, 401), str(s))
    s, _ = call("GET", f"/v1/kv/data/{brand}/prod/clubs/00000000-0000-0000-0000-000000000000/stripe", token=token)
    say("it can't reach prod", s in (403, 401), str(s))

    # Merge into the ring's config, keeping every other key.
    status, js = call("GET", f"/v1/kv/data/{brand}/int/config")
    if status != 200:
        say("read the ring's config", False, f"{status} {errors(js)}")
        continue
    data = js["data"]["data"]
    version = js["data"].get("metadata", {}).get("version")
    before = set(data)
    data.update({
        "VAULT_ADDR": ADDR,
        "VAULT_KV_MOUNT": "kv",
        "VAULT_KV_PREFIX": f"{brand}/int",
        "VAULT_API_KEY": key,
    })
    body = {"data": data}
    if version:
        body["options"] = {"cas": version}
    status, js = call("POST", f"/v1/kv/data/{brand}/int/config", body)
    say(f"config updated ({len(before)} keys kept, 4 set)", status in (200, 204), f"{status} {errors(js) if status >= 300 else ''}".strip())
    status, js = call("GET", f"/v1/kv/data/{brand}/int/config")
    kept = status == 200 and before <= set(js["data"]["data"])
    say("every earlier key is still there", kept)

print("\nall good — tell Claude to restart the INT APIs" if ok else "\nsomething failed — nothing secret was printed; share the lines above")
sys.exit(0 if ok else 1)
PY
