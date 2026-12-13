# Per-club Stripe keys in Vault

Each club may use its own restricted Stripe key (see `docs/CLUB_OWN_STRIPE_KEY_PLAN.md` §3, §8).
The API stores and reads it itself, at:

```
<KV_MOUNT>/<brand>/<env>/clubs/<club_id>/stripe      (KV v2)
```

Brands `fishers`, `gullycricket`; envs `int`, `test`, `acc`, `prod`; namespace `<brand>-<env>`.

These keys **do not** go through External Secrets: the API logs in to Vault with the Kubernetes
auth method, using a short-lived, audience-bound token of its own ServiceAccount `fishers-api`,
and gets a 15-minute token that can touch only its own brand/env's club keys. No `list`, so
nothing can enumerate clubs.

| File | What |
|---|---|
| `policies/<brand>-<env>-club-stripe.hcl` | 8 policies. `KV_MOUNT` is a placeholder; `apply.sh` substitutes it. |
| `apply.sh` | Writes the policies and the `<brand>-<env>-api` roles. Dry run by default. Does not enable auth methods. |
| `wslvault-int-apikey.sh` | INT only, interim: WSLVault API keys in a **separate club-keys tenant**, settings merged into each ring's config in the config tenant. See below. |

Each policy grants exactly:

| Path | Capabilities | Used for |
|---|---|---|
| `<KV_MOUNT>/data/<brand>/<env>/clubs/+/stripe` | create, read, update | save / read a key |
| `<KV_MOUNT>/metadata/<brand>/<env>/clubs/+/stripe` | delete | remove a club's key (all versions) |
| `<KV_MOUNT>/destroy/<brand>/<env>/clubs/+/stripe` | update | destroy old versions on replace |

Nothing is applied by the application repo. The Helm side is off until a ring sets
`vault.enabled: true` (chart `devops/helm-charts/fishers-api`).

---

## 1. Pre-checks (answer all before applying)

**0. Is the store really HashiCorp Vault?** The `fishers-secrets` chart calls the backend
"WSLVault's Vault-compatible KV v2 API". This design needs real Vault features: ACL policies,
the `kubernetes` auth method, and audit devices. If WSLVault is only KV-compatible, stop here.

```bash
vault status                     # version; must be HashiCorp Vault
vault auth list                  # is a kubernetes/ mount already there? at what path?
vault secrets list -detailed     # find the KV v2 mount (options: version=2)
vault audit list                 # is an audit device already enabled?
```

**1. KV mount used by `wslvault-backend`.** The repo talks about `kv/<brand>/<ring>/config`,
so it is probably `kv`, but confirm from the store itself:

```bash
kubectl get clustersecretstore wslvault-backend -o yaml
#   spec.provider.vault.server   -> VAULT_ADDR as ESO sees it (in- or out-of-cluster?)
#   spec.provider.vault.path     -> the KV mount  => KV_MOUNT
#   spec.provider.vault.version  -> must be v2
#   spec.provider.vault.auth     -> how ESO logs in (token / kubernetes / approle) and its role
#   spec.provider.vault.caBundle / caProvider -> the CA Vault's certificate chains to
```

**2. Vault inside or outside the k3s cluster?** `server` above tells you: `*.svc` /
`*.svc.cluster.local` = in-cluster; an IP/hostname outside = external. This decides §2.

**3. Reachability and CA from an API pod.** From each target namespace:

```bash
kubectl -n fishers-int run vault-probe --rm -it --restart=Never --image=curlimages/curl -- \
  curl -sS --max-time 5 "$VAULT_ADDR/v1/sys/health"
kubectl -n fishers-int get networkpolicy          # any egress restriction?
```

If the certificate is from a private CA, put it in a Secret in **each** ring's namespace and set
`vault.caCertSecret` (key `ca.crt` by default):

```bash
kubectl -n <brand>-<env> create secret generic vault-ca --from-file=ca.crt=./vault-ca.pem
```

For external Vault, also check the reverse: Vault must reach the k3s API server
(`https://<k3s-server>:6443`) for TokenReview.

**4. Make sure ESO can never read club keys.** ESO currently reads
`<KV_MOUNT>/<brand>/<env>/config`. Find its policy (from step 1's `auth` → role → policies):

```bash
vault read auth/<eso-auth-path>/role/<eso-role>      # or: vault token lookup <eso-token>
vault policy read <eso-policy>
```

If it grants `<KV_MOUNT>/data/<brand>/*`, `<KV_MOUNT>/data/*` or similar, narrow it to what the
rings use, keeping any other product's paths on the same store (e.g. `<brand>/ios`):

```hcl
path "KV_MOUNT/data/fishers/+/config"      { capabilities = ["read"] }
path "KV_MOUNT/data/gullycricket/+/config" { capabilities = ["read"] }
```

And add a separate deny policy to ESO's role regardless — `deny` in any attached policy wins
(a deny stanza inside the same policy as a broad glob can lose on path priority, so keep it separate):

```hcl
# eso-deny-club-keys
path "KV_MOUNT/data/+/+/clubs/*"     { capabilities = ["deny"] }
path "KV_MOUNT/metadata/+/+/clubs/*" { capabilities = ["deny"] }
```

```bash
sed "s#KV_MOUNT#$KV_MOUNT#" eso-deny-club-keys.hcl | vault policy write eso-deny-club-keys -
# then add eso-deny-club-keys to ESO's role token_policies (keep the existing ones)
```

Check: `vault token capabilities <a-token-with-ESO's-policies> $KV_MOUNT/data/fishers/int/clubs/x/stripe`
→ `deny`, and `.../data/fishers/int/config` → `read`. Force-sync one ring's ExternalSecret
afterwards to prove ESO still works.

---

## 2. Enable and configure Kubernetes auth

Skip the `enable` if `vault auth list` already shows a `kubernetes` mount you intend to reuse;
use a separate path (e.g. `-path=k3s`) if the existing one points at another cluster, and pass
it as `K8S_AUTH_PATH` / `vault.authPath`.

```bash
vault auth enable -path=kubernetes kubernetes
```

**A. Vault runs inside the k3s cluster.** Vault uses its own pod's ServiceAccount token and CA
for TokenReview. Its ServiceAccount must be bound to `system:auth-delegator` (the official Helm
chart does this with `server.authDelegator.enabled=true`).

```bash
vault write auth/kubernetes/config kubernetes_host="https://kubernetes.default.svc:443"
```

**B. Vault runs outside the cluster.** Give it a dedicated token-reviewer ServiceAccount:

```yaml
apiVersion: v1
kind: ServiceAccount
metadata: { name: vault-auth, namespace: kube-system }
---
apiVersion: rbac.authorization.k8s.io/v1
kind: ClusterRoleBinding
metadata: { name: vault-auth-tokenreview }
roleRef: { apiGroup: rbac.authorization.k8s.io, kind: ClusterRole, name: system:auth-delegator }
subjects: [{ kind: ServiceAccount, name: vault-auth, namespace: kube-system }]
---
apiVersion: v1
kind: Secret
metadata:
  name: vault-auth-token
  namespace: kube-system
  annotations: { kubernetes.io/service-account.name: vault-auth }
type: kubernetes.io/service-account-token
```

```bash
kubectl -n kube-system get secret vault-auth-token -o jsonpath='{.data.token}'  | base64 -d > reviewer.jwt
kubectl -n kube-system get secret vault-auth-token -o jsonpath='{.data.ca\.crt}' | base64 -d > k3s-ca.crt
vault write auth/kubernetes/config \
  kubernetes_host="https://<k3s-api-host>:6443" \
  kubernetes_ca_cert=@k3s-ca.crt \
  token_reviewer_jwt=@reviewer.jwt
shred -u reviewer.jwt
```

Do not run external Vault without `token_reviewer_jwt` (client-JWT-as-reviewer): that would
need `system:auth-delegator` on `fishers-api` itself.

The API's token is a projected token with `audience: vault` and 1h expiry; the roles require
that audience. k3s's default issuer is fine: Vault does not validate `iss` unless
`issuer`/`disable_iss_validation=false` is set.

---

## 3. Apply policies and roles

```bash
export VAULT_ADDR=... ; vault login ...          # a token allowed to write sys/policy + auth/<path>/role
KV_MOUNT=kv ./apply.sh                           # dry run: review every command and path
KV_MOUNT=kv DRY_RUN=0 ./apply.sh fishers int     # one ring first, verify (§6), then the rest
KV_MOUNT=kv DRY_RUN=0 ./apply.sh
```

Each role `auth/<K8S_AUTH_PATH>/role/<brand>-<env>-api` binds ServiceAccount `fishers-api` in
namespace `<brand>-<env>` only, `audience=vault`, policy `<brand>-<env>-club-stripe`,
`token_ttl=15m`, `token_max_ttl=1h`. Tokens also get Vault's `default` policy (self lookup/renew).

Then, per ring, in the Helm values (e.g. `values-<env>.yaml` or the deploy's `--set`):

```yaml
vault:
  enabled: true
  addr: https://<vault>:8200
  kvMount: kv                 # = KV_MOUNT
  authPath: kubernetes        # = K8S_AUTH_PATH
  # role / kvPrefix default to <brand>-<env>-api and <brand>/<env>
  caCertSecret: vault-ca      # only for a private CA
```

---

## 4. Audit device

Every login, read, write and destroy of a club key must be on record. If `vault audit list` is
empty, enable one (values are HMAC'd by default; never set `log_raw=true`):

```bash
vault audit enable file file_path=/vault/audit/audit.log     # path on persistent storage
# or, in a container that ships stdout: vault audit enable file file_path=stdout
```

Note: with an audit device enabled, Vault refuses requests if it cannot write the log — give
it space and rotation, or enable two devices.

---

## 5. Human access

- No human/operator policy may match `*/clubs/*`. Check every policy humans hold:
  `vault token capabilities <human-token> $KV_MOUNT/data/fishers/prod/clubs/x/stripe` → `deny`.
  A broad admin policy (`$KV_MOUNT/*`) needs an explicit deny policy like `eso-deny-club-keys`
  attached to those users/groups.
- Clubs set and remove their own keys through the app; DevOps never needs to read one.
- Break-glass only: a root token via `vault operator generate-root` (key-holder quorum), used for
  the incident, recorded in the audit log, revoked immediately (`vault token revoke -self`).

---

## 6. Verify (per ring; shown for fishers-int)

Debug pod with the API's identity and token shape (`fishers-api` SA exists once the chart is
deployed with `vault.enabled: true`):

```bash
kubectl -n fishers-int apply -f - <<'EOF'
apiVersion: v1
kind: Pod
metadata: { name: vault-check }
spec:
  serviceAccountName: fishers-api
  automountServiceAccountToken: false
  restartPolicy: Never
  containers:
    - name: vault
      image: hashicorp/vault:latest
      command: ["sleep", "3600"]
      env: [{ name: VAULT_ADDR, value: "https://<vault>:8200" }]
      volumeMounts: [{ name: vault-token, mountPath: /var/run/secrets/vault, readOnly: true }]
  volumes:
    - name: vault-token
      projected:
        sources:
          - serviceAccountToken: { path: token, audience: vault, expirationSeconds: 3600 }
EOF
kubectl -n fishers-int exec -it vault-check -- sh
```

Inside (add `VAULT_CACERT=...` if a private CA). The Vault CLI has no `-method=kubernetes`
helper; log in through the auth endpoint:

```bash
export VAULT_TOKEN=$(vault write -field=token auth/kubernetes/login role=fishers-int-api jwt=@/var/run/secrets/vault/token)
vault token lookup                                           # policies: default, fishers-int-club-stripe; ttl ~15m

P=fishers/int/clubs/00000000-0000-0000-0000-000000000000/stripe
vault kv put     -mount=kv $P restricted_key=rk_test_dummy   # OK
vault kv put     -mount=kv $P restricted_key=rk_test_dummy2  # OK (version 2)
vault kv get     -mount=kv $P                                # OK
vault kv destroy -mount=kv -versions=1 $P                    # OK
vault kv metadata delete -mount=kv $P                        # OK — leaves nothing behind

# All of these must be "permission denied":
vault kv list -mount=kv fishers/int/clubs
vault kv get  -mount=kv fishers/int/config
vault kv get  -mount=kv fishers/prod/clubs/00000000-0000-0000-0000-000000000000/stripe
vault kv get  -mount=kv gullycricket/int/clubs/00000000-0000-0000-0000-000000000000/stripe
vault kv metadata get -mount=kv $P
```

Also from outside the pod:

```bash
# wrong namespace / wrong audience must fail to log in
vault write auth/kubernetes/login role=fishers-prod-api jwt=@<token from fishers-int>   # denied
kubectl -n fishers-int delete pod vault-check
```

Then confirm in the audit log that the test calls appear, and that ESO still syncs (§1.4).

---

## 7. Rollback

1. Ring by ring: set `vault.enabled: false` and redeploy. The pod loses the ServiceAccount,
   token and `VAULT_*` env; own-key mode reports "not available on this site yet"; Connect is
   unaffected.
2. `vault delete auth/<K8S_AUTH_PATH>/role/<brand>-<env>-api` and
   `vault policy delete <brand>-<env>-club-stripe`.
3. Only if nothing else uses it: `vault auth disable <K8S_AUTH_PATH>`; delete the `vault-auth`
   SA, ClusterRoleBinding and token Secret (external Vault case).
4. Keep `eso-deny-club-keys` and the audit device.
5. Club keys already stored stay in Vault. Delete them only when decommissioning, per club with
   `vault kv metadata delete` (break-glass token), and clear the clubs' `stripe_*` columns.

---

## INT on WSLVault today: a separate tenant for club keys

Until Kubernetes auth is on, INT uses WSLVault API keys, and clubs' keys live in **their own
tenant** (e.g. `club-stripe-int`), not in the tenant that holds `kv/<brand>/int/config`. The
cluster's External Secrets token has admin on the config tenant; it cannot reach another tenant.

1. In the WSLVault console: **Tenants → Bootstrap Tenant + Key**, slug `club-stripe-int`, an
   admin key for setup only. Get an admin JWT for it, and one for the INT config tenant.
2. `bash devops/vault/club-stripe-keys/wslvault-int-apikey.sh` asks for both (hidden). It refuses
   if they are the same tenant, or if the config tenant does not hold `<brand>/int/config`.
3. Per brand it makes the policy and API key in the club-keys tenant, proves the key can write and
   read its own clubs and nothing else (other brand, prod, the ring's config), proves the config
   tenant cannot see what it wrote, then merges `VAULT_ADDR`, `VAULT_KV_MOUNT=kv`,
   `VAULT_KV_PREFIX=<brand>/int` and `VAULT_API_KEY` into the ring's config (check-and-set).
4. `WARN … can't delete a secret yet` means the WSLVault build has no KV metadata delete: saving
   and paying work; "Remove the key" does not until it does.
5. After about a minute (External Secrets refresh), restart `fishers-api` in `<brand>-int`.
   Delete the setup admin key from step 1.

