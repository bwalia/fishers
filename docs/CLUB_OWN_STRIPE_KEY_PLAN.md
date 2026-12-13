# Clubs take cards with their own Stripe key

> **Status:** approved by the owner on 2026-12-12 for **development and INT testing only**.
> No merge, no test / acc / prod, no live keys without the owner's separate approval.
> Separate from PR #275 (secretary Connect onboarding in the apps); this branch is stacked on it
> only so INT keeps #275 while both are tested. Accountant reviews VAT and club terms before
> production; that does not block INT.

## 1. Owner decisions (2026-12-12)

| # | Decision |
|---|---|
| D1 | A club's **own restricted Stripe key (`rk_…`) is the default** way to take cards. Unrestricted `sk_` keys are always refused. |
| D2 | **Stripe Connect stays as an optional alternative** (built in `STRIPE_CARD_PAYMENTS_PLAN.md` §4). One mode per club at a time. |
| D3 | Each club's key is stored **separately in Vault**, never in the database, the frontend, the apps or the logs. |
| D4 | **Only the club secretary** adds, replaces or removes the key, and must **re-authenticate** first. Enforced on the server. |
| D5 | **2% commission.** Own-key clubs: a **monthly invoice** from the platform. Connect clubs: an automatic **2% application fee** per payment. |
| D6 | **Commission base:** settled payments minus refunds in the month (rules in §5). |
| D7 | **Unpaid commission:** reminders, a final warning, then card payments **paused after 14 days overdue**. The secretary is told and can **pay or dispute** the invoice. |
| D8 | Strict isolation by **club, brand and environment**. DevOps reviews every Vault change before it is applied. |

## 2. Payment modes

| Mode | Money goes to | Key used | Commission |
|---|---|---|---|
| `own_key` **(default)** | The club's own Stripe account | The club's `rk_` key, read from Vault | Monthly 2% invoice |
| `connect` (optional) | The club's connected account | Platform key + `Stripe-Account: acct_…` | 2% `application_fee_amount` on each payment |
| `none` | Nobody: no card button; bank transfer / in person | — | — |

The mode follows from which account the club has (`stripe_own_account_id` or `stripe_account_id`);
a check constraint allows at most one, so there is no separate mode column to drift. Switching means removing the current mode first, which tells
every officer, as connecting and disconnecting do today. The settings screen offers **"Use the
club's own Stripe key"** first and **"Or connect through Stripe Connect"** second.

## 3. Where things are stored

**Vault, one secret per club** — `<KV_MOUNT>/<brand>/<env>/clubs/<club_id>/stripe` (KV v2):

```json
{ "restricted_key": "rk_test_…", "webhook_secret": "whsec_…", "webhook_endpoint_id": "we_…",
  "set_at": "2026-12-12T18:00:00Z", "set_by": "<user uuid>" }
```

Replacing writes a new version and destroys the old ones; removing deletes every version.

**Database (never a key or a signing secret):** `stripe_own_account_id`
(`acct_…`), `stripe_key_last4`, `stripe_key_livemode`, `stripe_key_status` (`ok` | `invalid`),
`stripe_key_verified_at`, `stripe_key_set_by`. Each payment records `stripe_route`
(`own_key` | `connect`) beside the `stripe_account_id` it already has, and its commission lines
(§5).

## 4. Server

### 4.1 Re-authentication (D4)
`POST /auth/step-up` with the account password returns a **step-up token**: a JWT of its own type
(`typ = "step_up"`), for the same user, valid **10 minutes**. The key routes require it in
`X-Step-Up`. An account with no password (Google, Apple or WhatsApp sign-in) asks for a one-time
code instead (`POST /auth/step-up/code` sends it to the verified email or WhatsApp number; the
same route then takes `{code}`). Five wrong tries lock step-up for 15 minutes.

### 4.2 Key routes (secretary + step-up; 5 saves per club per hour)
| Route | Does |
|---|---|
| `GET /clubs/{id}/stripe` | Status for everyone (existing), now with `mode`, `key_last4`, `key_status`, `commission` (§6). Never a key. |
| `PUT /clubs/{id}/stripe/key` `{restricted_key}` | Validate → create the club's webhook endpoint → **Vault write** → database → audit + tell officers. |
| `DELETE /clubs/{id}/stripe/key` | Delete the webhook endpoint (best effort) → destroy all Vault versions → mode `none` → audit + tell officers. |

**Validation, in order; nothing is stored until all pass:**
1. Shape: `^rk_(test|live)_[A-Za-z0-9]{16,}$`. `sk_` → "Use a restricted key". `pk_` → "That is a publishable key".
2. Ring: int / test / acc take `rk_test_` only; prod takes `rk_live_` only.
3. Stripe, with the key: read the account (`acct_…`; refuse one another club already uses),
   create then expire an unpaid Checkout session (proves it can open checkouts), create the
   webhook endpoint. A missing permission is named in the reply.

**Permissions the club gives the key** (Stripe dashboard): Checkout Sessions **Write**; Webhook
Endpoints **Write**; PaymentIntents, Charges, Refunds, Disputes **Read**; Account **Read**;
everything else **None** (no Payouts, Transfers, Balance, Customers). Confirmed in a sandbox
during the build; the in-app guide lists the final set.

### 4.3 Taking a payment
`card_account()` becomes a choice by mode. Own key: read the key from Vault (kept in memory at
most 5 minutes, dropped at once on replace or remove) and open the checkout with it, no
`Stripe-Account`. Connect: as today plus `application_fee_amount` (§5). Vault unreachable → the
member is told to pay by transfer; never a fallback to another account. Paused for overdue
commission (§6) → no card button, same message.

### 4.4 Webhooks
Own-key clubs: `POST /api/v1/payments/webhook/clubs/{club_id}`, verified with **that club's**
signing secret from Vault. Events: `checkout.session.completed`, `checkout.session.expired`,
`payment_intent.payment_failed`, `charge.refunded`, `charge.dispute.created`,
`charge.dispute.closed`. An event settles only payments of that club, opened on that account
with the own-key route. Connect keeps its endpoint and adds `charge.refunded` and the dispute
events.

### 4.5 Broken or revoked key
Any 401 / 403 from Stripe on the club's key → `stripe_key_status = invalid`, card button hidden,
secretary and officers told, until a working key is saved.

### 4.6 Never leaking a key
The key is wrapped in a type that cannot be printed (`secrecy`), the key route's body is never
logged, Stripe's error text is scrubbed (`rk_…` → `rk_***`) before it is logged or returned, and
replies carry at most the last four characters. A test greps the API's log output in the smoke
run for `rk_test_` and fails if it finds one.

## 5. Commission (D5, D6)

**Rate:** 2%, `COMMISSION_BPS=200` per ring (configurable, so a rate change is not a release).

**Settled payment:** a card payment the signed webhook marked paid (`checkout.session.completed`
with `payment_status = paid`). Counted in the month it settled, by UK time (Europe/London).

| Event | Own key (monthly invoice) | Connect (per payment) |
|---|---|---|
| Payment settles | + amount to the month's base | fee = round(2% × amount) taken by Stripe |
| **Failed, expired, cancelled** payment | Never counted | No fee (nothing charged) |
| **Full refund** | − refunded amount, in the month of the refund | Fee refunded in full |
| **Partial refund** | − refunded amount, in the month of the refund | Fee refunded in proportion (`application_fees/{id}/refunds`) |
| **Dispute opened** | − disputed amount while it is open | Nothing yet |
| **Dispute won** | + amount back, in the month it is won | Nothing |
| **Dispute lost** | Stays out | Fee refunded in proportion |
| Stripe's own processing and dispute fees | The club's; they don't change the base | The club's |

**Taxes:** the base is the amount the member paid (gross, including any VAT the club charges).
Our commission is invoiced **exclusive of VAT**; VAT is added at `COMMISSION_VAT_BPS`, **0 on INT**,
set for production after the accountant's review.

**Rounding:** per payment for Connect (half up, to the penny); per month for own key (sum of the
base, then 2%, half up). A month whose base is negative, or whose commission is under **£1**, is
not invoiced; it carries into the next month.

**Ledger:** every settled payment, refund and dispute change writes a row to
`commission_ledger (club_id, payment_id, kind, amount, currency, month, stripe_object_id)`,
unique on the Stripe object, so a repeated webhook never counts twice. Invoices are built only from
the ledger.

## 6. Monthly invoice and overdue (D5, D7)

**On the 1st, 06:00 UK**, for each own-key club with commission for the previous month: an
invoice on the **platform's** Stripe account, to the club's Stripe customer (the one the Club plan
already uses, or a new one), one line per month, charged automatically to the payment method the
club saved. **Own-key mode needs a saved payment method** (card or Bacs Direct Debit, via a
Stripe-hosted setup page) before it can be switched on.

| Day after the invoice is due | What happens |
|---|---|
| 0 | Invoice issued and charged. Secretary + treasurer told, with a link to pay. |
| 3, 7 | Reminder (Stripe's own retries also run). |
| 12 | **Final warning**: "Card payments pause in 2 days". |
| 14 | **Paused**: card button hidden, "pay by transfer" shown to members. Officers told. |
| Paid at any point | Un-paused at once (`invoice.paid` webhook). |

**Dispute:** the secretary can open **"Question this invoice"** with a reason. While it is open the
overdue clock stops and nothing is paused. The platform admin page lists open disputes; the admin
**upholds** (clock restarts from where it stopped), **adjusts** (credit note) or **voids** it.
Every step is in the club's audit trail.

Connect clubs need none of this: their fee is taken with each payment.

## 7. Website and apps

Secretary only, same on website, iPhone and Android:
- **Card payments** → **Use the club's own Stripe key** (default) or **Connect through Stripe**.
- Own key: a guide to creating the restricted key (permissions in §4.2), a masked paste field
  (password field; no autocomplete or saving; screenshots blocked on Android; cleared after
  sending), **Save and check**. Re-authentication first. Afterwards `rk_test_…1234`, status,
  **Replace key**, **Remove key**.
- Commission: this month's running total, past invoices, **Pay now**, **Question this invoice**,
  and the pause warning when it applies.

Everyone else sees the status only. Members still pay on the website only.

## 8. Vault and Kubernetes (for DevOps review — nothing applied by this branch)

`devops/vault/club-stripe-keys/` holds the policies, roles and a README with the checks and commands.
The Helm chart gains a dedicated `fishers-api` ServiceAccount (no automount), a projected
`audience: vault` token, and the `VAULT_*` settings, **all off by default** (`vault.enabled: false`):
until DevOps has applied the Vault side and the ring sets `vault.enabled`, own-key mode says
"not available on this site yet" and Connect works as today. Locally and in CI, a Vault dev server
with a token stands in.

## 9. Tests

- **Unit:** key shape and ring rules; log scrubbing; commission maths for every row of §5; rounding
  and carry-forward; overdue schedule.
- **Smoke (local API + Vault dev server + a stand-in Stripe):** non-secretary 403 on every key route;
  no step-up 403; `sk_`/`pk_`/wrong-ring keys refused; save → Vault holds it, database does not, reply
  shows last 4 only; replace destroys old versions; remove deletes all; a club cannot read or use
  another club's key; a webhook signed with club A's secret cannot settle club B's payment; a 401
  from Stripe marks the key invalid; log output never contains `rk_test_`; commission ledger and a
  generated invoice match §5; overdue pause and un-pause.
- **Apps:** buttons for the secretary only, the masked field never persisted, step-up prompt.
- **INT** (after DevOps applies Vault for `fishers-int` and `gullycricket-int`): each brand on its own,
  sandbox `rk_test_` keys, a `4242` payment per mode, the commission invoice in the platform
  sandbox.

## 10. Phases

| Phase | Work | Needs |
|---|---|---|
| 1 | Migrations, Vault client, step-up, key routes, own-key checkout and webhooks, invalid-key handling, smoke tests | — |
| 2 | Commission ledger, Connect 2% fee + fee refunds, monthly invoice job, overdue and dispute flow | Phase 1 |
| 3 | Website, iPhone, Android screens | Phase 1 |
| 4 | Helm chart + `devops/vault/` files for review | — |
| 5 | INT deploy and testing, both brands | DevOps applies §8 on INT |

### 10.1 Phase 1 as built (12 Dec 2026)

- `GET /clubs/{id}/stripe` now also returns `mode` (`own_key` | `connect` | `none`) and an
  `own_key` object: `available`, `state` (`not_set` | `ok` | `invalid`), `account_name`,
  `key_hint` (`rk_test_…1234`, secretary only), `verified_at`, `takes`.
- `STRIPE_CLUB_KEY_MODE` = `test` (default, every ring) or `live`. Live is set only on prod,
  and only with the owner's approval.
- `STRIPE_CLUB_WEBHOOK_BASE` overrides where clubs' webhooks point (default
  `PUBLIC_WEB_BASE` + `/api/v1`).
- Connect refuses to start while a club has its own key (`own_key_in_use`), and saving a key is
  refused while Connect is in use (`connect_in_use`).
- The migration also restores the `reset` channel on `verification_codes`, which
  `20261122000001` dropped: forgotten-password codes could not be stored.
- Tests: `scripts/smoke-club-own-key.sh` (74 checks, against a Vault dev server with the
  fishers-int policy from `devops/vault/` and `scripts/fake-stripe-own-key.py`), plus the
  Connect smoke unchanged (43 checks) with Vault off.
