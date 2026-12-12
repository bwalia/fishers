#!/usr/bin/env bash
# Writes the club-stripe policies and the Kubernetes auth roles that use them.
# Run by DevOps, by hand, with a Vault token allowed to write sys/policy and
# auth/<K8S_AUTH_PATH>/role. It does NOT enable or configure any auth method:
# see README.md for that, and for the checks to do first.
#
#   KV_MOUNT=kv ./apply.sh                    # dry run, every brand and env
#   KV_MOUNT=kv ./apply.sh fishers int        # dry run, one ring
#   KV_MOUNT=kv DRY_RUN=0 ./apply.sh fishers int
#
# Env:
#   KV_MOUNT       required. The KV v2 mount (as used by wslvault-backend).
#   K8S_AUTH_PATH  the Kubernetes auth mount. Default: kubernetes.
#   DRY_RUN        1 (default) prints the commands and rendered policies only.
set -euo pipefail

BRANDS=(fishers gullycricket)
ENVS=(int test acc prod)

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
: "${KV_MOUNT:?set KV_MOUNT to the KV v2 mount name, e.g. KV_MOUNT=kv}"
K8S_AUTH_PATH="${K8S_AUTH_PATH:-kubernetes}"
DRY_RUN="${DRY_RUN:-1}"

# Mount and auth path go into policy paths and API paths: keep them plain.
re='^[A-Za-z0-9_-]+(/[A-Za-z0-9_-]+)*$'
[[ "$KV_MOUNT" =~ $re ]] || { echo "KV_MOUNT '$KV_MOUNT' is not a plain mount path" >&2; exit 2; }
[[ "$K8S_AUTH_PATH" =~ $re ]] || { echo "K8S_AUTH_PATH '$K8S_AUTH_PATH' is not a plain mount path" >&2; exit 2; }

usage() { echo "usage: KV_MOUNT=<mount> [K8S_AUTH_PATH=kubernetes] [DRY_RUN=1|0] $0 [brand [env]]" >&2; exit 2; }
in_list() { local x="$1"; shift; local y; for y in "$@"; do [[ "$x" == "$y" ]] && return 0; done; return 1; }

[[ $# -le 2 ]] || usage
if [[ $# -ge 1 ]]; then
  in_list "$1" "${BRANDS[@]}" || { echo "unknown brand '$1' (known: ${BRANDS[*]})" >&2; exit 2; }
  BRANDS=("$1")
fi
if [[ $# -ge 2 ]]; then
  in_list "$2" "${ENVS[@]}" || { echo "unknown env '$2' (known: ${ENVS[*]})" >&2; exit 2; }
  ENVS=("$2")
fi

if [[ "$DRY_RUN" != 0 ]]; then
  echo "# DRY RUN — nothing is sent to Vault. DRY_RUN=0 to apply."
else
  command -v vault >/dev/null || { echo "vault CLI not found" >&2; exit 1; }
  : "${VAULT_ADDR:?set VAULT_ADDR}"
  vault token lookup >/dev/null || { echo "no valid Vault token (vault login first)" >&2; exit 1; }
  vault read "auth/$K8S_AUTH_PATH/config" >/dev/null \
    || { echo "auth/$K8S_AUTH_PATH is not enabled/configured — see README.md" >&2; exit 1; }
fi

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

run() {
  printf '+'; printf ' %q' "$@"; printf '\n'
  [[ "$DRY_RUN" != 0 ]] || "$@"
}

for brand in "${BRANDS[@]}"; do
  for env in "${ENVS[@]}"; do
    name="$brand-$env-club-stripe"
    src="$here/policies/$name.hcl"
    [[ -f "$src" ]] || { echo "missing $src" >&2; exit 1; }
    out="$tmp/$name.hcl"
    # Only the path stanzas, so the comments stay readable.
    sed "s#^path \"KV_MOUNT/#path \"$KV_MOUNT/#" "$src" > "$out"
    if grep -q '^path "KV_MOUNT/' "$out"; then echo "KV_MOUNT left in $out" >&2; exit 1; fi

    echo "## $brand/$env -> namespace $brand-$env"
    [[ "$DRY_RUN" == 0 ]] || grep '^path ' "$out" | sed 's/^/#   /'
    run vault policy write "$name" "$out"
    run vault write "auth/$K8S_AUTH_PATH/role/$brand-$env-api" \
      bound_service_account_names=fishers-api \
      bound_service_account_namespaces="$brand-$env" \
      audience=vault \
      token_policies="$name" \
      token_ttl=15m \
      token_max_ttl=1h
  done
done
