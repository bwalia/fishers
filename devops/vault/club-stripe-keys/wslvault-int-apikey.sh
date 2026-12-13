#!/usr/bin/env bash
# Interim (plan "B"): let the INT API reach clubs' Stripe keys in WSLVault with
# an API key, until Kubernetes auth is enabled on WSLVault (plan "A").
#
# Two tenants:
#   KEYS tenant    — holds only clubs' Stripe keys (e.g. "club-stripe-int").
#                    The cluster's External Secrets token can't reach it.
#   CONFIG tenant  — the one that already holds kv/<brand>/int/config and that
#                    the wslvault-backend ClusterSecretStore reads.
#
# For each brand (gullycricket, fishers) on int only:
#   1. in the KEYS tenant, a policy <brand>-int-club-stripe: read/write on
#      secret/data/<brand>/int/clubs/*/stripe (one segment), delete on its
#      metadata, update on destroy. Nothing else: no list, no config.
#   2. in the KEYS tenant, an API key with only that policy (wslvault's
#      long-lived credential; the API exchanges it hourly for a token).
#   3. checks the key, before anything is handed over: it can write, read and
#      clear a probe under its own clubs; it is refused on the other brand and
#      on prod; and the CONFIG tenant can't see what it wrote.
#   4. in the CONFIG tenant, VAULT_ADDR, VAULT_KV_MOUNT, VAULT_KV_PREFIX and
#      VAULT_API_KEY merged into kv/<brand>/int/config (check-and-set, every
#      other key kept), which the fishers-secrets ExternalSecret already syncs
#      into the API's env.
#
# Needs an admin JWT for each tenant, asked for without echoing if
# WSLVAULT_KEYS_JWT / WSLVAULT_CONFIG_JWT are unset. They must be different
# tenants. Prints statuses only, never a token or key.
#
#   bash devops/vault/club-stripe-keys/wslvault-int-apikey.sh
set -euo pipefail

export WSLVAULT_ADDR="${WSLVAULT_ADDR:-https://vault.workstation.co.uk}"
# The earlier single-tenant name still works for the config tenant.
WSLVAULT_CONFIG_JWT="${WSLVAULT_CONFIG_JWT:-${WSLVAULT_ADMIN_JWT:-}}"
if [ -z "${WSLVAULT_KEYS_JWT:-}" ]; then
  read -rsp "Admin JWT for the CLUB KEYS tenant (e.g. club-stripe-int) (not shown): " WSLVAULT_KEYS_JWT
  echo
fi
if [ -z "${WSLVAULT_CONFIG_JWT:-}" ]; then
  read -rsp "Admin JWT for the INT CONFIG tenant (holds <brand>/int/config) (not shown): " WSLVAULT_CONFIG_JWT
  echo
fi
export WSLVAULT_KEYS_JWT WSLVAULT_CONFIG_JWT
export BRANDS="${BRANDS:-gullycricket fishers}"

python3 -I - <<'PY'
import base64, json, os, sys, time, urllib.request, urllib.error

ADDR = os.environ["WSLVAULT_ADDR"].rstrip("/")
KEYS = os.environ["WSLVAULT_KEYS_JWT"].strip()
CONFIG = os.environ["WSLVAULT_CONFIG_JWT"].strip()
BRANDS = os.environ["BRANDS"].split()
MOUNT = "kv"
PROBE_CLUB = "00000000-0000-0000-0000-000000000000"
ok = True
warned = False


def call(method, path, body=None, token=""):
    req = urllib.request.Request(
        ADDR + path, method=method,
        data=json.dumps(body).encode() if body is not None else None,
        headers={"Content-Type": "application/json",
                 **({"Authorization": "Bearer " + token, "X-Vault-Token": token} if token else {})})
    try:
        with urllib.request.urlopen(req, timeout=30) as r:
            raw = r.read()
            try:
                return r.status, (json.loads(raw) if raw else None)
            except ValueError:
                return r.status, None
    except urllib.error.HTTPError as e:
        raw = e.read()
        try:
            return e.code, json.loads(raw)
        except ValueError:
            return e.code, None
    except (urllib.error.URLError, TimeoutError) as e:
        return 0, {"error": str(e)}


def say(label, good, detail=""):
    global ok
    ok = ok and good
    print(f"{'ok  ' if good else 'FAIL'} {label}{(': ' + detail) if detail else ''}")
    return good


def warn(label, detail=""):
    global warned
    warned = True
    print(f"WARN {label}{(': ' + detail) if detail else ''}")


def errors(js):
    if isinstance(js, dict):
        return str(js.get("errors") or js.get("message") or js.get("error") or "")[:160]
    return ""


def tenant_of(jwt):
    """The tenant a JWT is for, read from its claims (not verified here; the
    server does that). None when it isn't a JWT."""
    parts = jwt.split(".")
    if len(parts) != 3:
        return None
    try:
        claims = json.loads(base64.urlsafe_b64decode(parts[1] + "=" * (-len(parts[1]) % 4)))
    except ValueError:
        return None
    return claims.get("tenant_id")


# --- The two tenants -------------------------------------------------------
print("== tenants")
keys_tenant, config_tenant = tenant_of(KEYS), tenant_of(CONFIG)
say("club keys JWT names a tenant", bool(keys_tenant), keys_tenant or "not a JWT")
say("config JWT names a tenant", bool(config_tenant), config_tenant or "not a JWT")
if keys_tenant and keys_tenant == config_tenant:
    say("the two are different tenants", False,
        "both JWTs are for the same tenant — club keys must live apart from the ring's config")
if not ok:
    print("\nstopped before changing anything — nothing secret was printed")
    sys.exit(1)
say("the two are different tenants", True)

for brand in BRANDS:
    print(f"\n== {brand} / int")
    other = next((b for b in ("gullycricket", "fishers") if b != brand), "fishers")
    name = f"{brand}-int-club-stripe"
    clubs = f"{brand}/int/clubs/*/stripe"
    probe = f"{brand}/int/clubs/{PROBE_CLUB}/stripe"

    # The config tenant must really be the ring's: read its config first, so a
    # wrong JWT stops here before a key is made anywhere.
    status, cfg = call("GET", f"/v1/{MOUNT}/data/{brand}/int/config", token=CONFIG)
    if not say("the config tenant holds this ring's config", status == 200, f"{status} {errors(cfg) if status != 200 else ''}".strip()):
        continue

    # 1. Policy, in the keys tenant.
    status, js = call("POST", "/v1/policies", {"name": name, "rules": [
        {"paths": [f"secret/data/{clubs}"], "capabilities": ["read", "write"]},
        {"paths": [f"secret/metadata/{clubs}"], "capabilities": ["delete"]},
        {"paths": [f"secret/destroy/{clubs}"], "capabilities": ["update"]},
    ]}, token=KEYS)
    say(f"policy {name} in the club keys tenant", status in (200, 201, 204, 409),
        f"{status} {'(already there)' if status == 409 else errors(js) if status >= 300 else ''}".strip())
    if status >= 300 and status != 409:
        continue

    # 2. API key, in the keys tenant, with only that policy.
    status, js = call("POST", "/v1/api-keys", {"name": name, "tenant_id": keys_tenant,
                                               "policies": [name], "mfa_required": False}, token=KEYS)
    key = (js or {}).get("key") if isinstance(js, dict) else None
    say("api key in the club keys tenant", status in (200, 201) and bool(key), f"{status} {errors(js) if not key else ''}".strip())
    if not key:
        continue

    # 3. Check it before handing it to the API.
    status, js = call("POST", "/v1/auth/api-key", {"api_key": key})
    token = (js or {}).get("token") if isinstance(js, dict) else None
    say("the key logs in", bool(token), str(status))
    if not token:
        continue
    key_tenant = (js or {}).get("tenant_id")
    if key_tenant:
        say("and lands in the club keys tenant", key_tenant == keys_tenant)

    s, js = call("POST", f"/v1/{MOUNT}/data/{probe}",
                 {"data": {"probe": "wslvault-int-apikey.sh", "at": int(time.time())}}, token=token)
    if not say(f"it can write under its own clubs ({MOUNT} mount works)", s in (200, 204),
               f"{s} {errors(js) if s >= 300 else ''}".strip()):
        if s == 404:
            print(f"     a 404 here usually means the club keys tenant has no '{MOUNT}' mount")
        continue
    s, js = call("GET", f"/v1/{MOUNT}/data/{probe}", token=token)
    say("and read it back", s == 200 and ((js or {}).get("data") or {}).get("data", {}).get("probe") is not None, str(s))

    s, _ = call("GET", f"/v1/{MOUNT}/data/{probe}", token=CONFIG)
    say("the config tenant can't see it (tenants are apart)", s in (401, 403, 404), str(s))
    s, _ = call("GET", f"/v1/{MOUNT}/data/{brand}/int/config", token=token)
    say("the key can't read the ring's config", s in (401, 403, 404), str(s))
    s, _ = call("GET", f"/v1/{MOUNT}/data/{other}/int/clubs/{PROBE_CLUB}/stripe", token=token)
    say(f"it can't reach {other}'s clubs", s in (401, 403), str(s))
    s, _ = call("GET", f"/v1/{MOUNT}/data/{brand}/prod/clubs/{PROBE_CLUB}/stripe", token=token)
    say("it can't reach prod", s in (401, 403), str(s))

    # Removing a club's key needs metadata delete; older WSLVault builds lack it.
    s, _ = call("DELETE", f"/v1/{MOUNT}/metadata/{probe}", token=token)
    if s in (200, 204):
        s2, _ = call("GET", f"/v1/{MOUNT}/data/{probe}", token=token)
        say("it can remove a club's key (probe cleared)", s2 == 404, str(s2))
    else:
        warn("this WSLVault can't delete a secret yet", f"{s}; saving and paying work, "
             "'Remove the key' won't until WSLVault has KV metadata delete. The probe stays at "
             f"{probe} (no club has that id)")

    # 4. Merge into the ring's config, keeping every other key.
    data = cfg["data"]["data"]
    version = cfg["data"].get("metadata", {}).get("version")
    before = set(data)
    data.update({
        "VAULT_ADDR": ADDR,
        "VAULT_KV_MOUNT": MOUNT,
        "VAULT_KV_PREFIX": f"{brand}/int",
        "VAULT_API_KEY": key,
    })
    body = {"data": data}
    if version:
        body["options"] = {"cas": version}
    status, js = call("POST", f"/v1/{MOUNT}/data/{brand}/int/config", body, token=CONFIG)
    say(f"config updated ({len(before)} keys kept, 4 set)", status in (200, 204),
        f"{status} {errors(js) if status >= 300 else ''}".strip())
    status, js = call("GET", f"/v1/{MOUNT}/data/{brand}/int/config", token=CONFIG)
    kept = status == 200 and before <= set(js["data"]["data"])
    say("every earlier key is still there", kept)

if ok:
    print("\nall good" + (" (with warnings above)" if warned else "")
          + " — wait a minute, then tell Claude \"vault done\" to restart the INT APIs")
else:
    print("\nsomething failed — nothing secret was printed; share the lines above")
sys.exit(0 if ok else 1)
PY
