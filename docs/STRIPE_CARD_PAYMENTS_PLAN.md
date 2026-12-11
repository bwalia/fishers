# Card payments with Stripe, end to end: website, iPhone and Android

> **Status: plan, not built.** Written 2026-12-11 for the owner's review. Nothing in here is
> implemented yet. The questions the owner needs to answer are in §11. Work starts only after
> sign-off.

## 1. What we are fixing

Stripe card payments are **mostly built on the server and the website, but switched off
everywhere, and not built in the phone apps at all**. A Gully Cricket player using the app today
cannot pay by card.

| Part | State today | Evidence |
|---|---|---|
| Server | Built, ~95% | `backend/payments/src/lib.rs`: hosted Checkout, idempotency keys, signed webhooks with replay window. `backend/api/src/routes/payments.rs`: webhook settles tickets and entries, deduplicates deliveries, records receipt and card. |
| Website | Built, ~90% | `web/src/components/PayDialog.tsx`: opens Stripe Checkout and hides itself when cards are off. Never tested end to end with real Stripe test keys. |
| iPhone app | Broken, ~10% | `EventTicketsView.swift:56` calls `POST /tickets/{id}/pay` but decodes the reply as a ticket. It throws away the `checkout_url`, so Stripe never opens. It also shows the misleading "Payment opened — your club confirms it once it clears". Tournament entry fees have no pay button. |
| Android app | Not built, 0% | No ticket or tournament screens. No card payment anywhere. |
| Stripe account and keys | Not done | `GET /api/v1/payments/config` returns `{"cards":false}` on www.gullycricket.app and www.fishers.cloud. |

**What card payments cover in this plan:** event tickets (dinner, presentation night) and
tournament entry fees. Those are exactly the two things the server already settles from a Stripe
webhook.

**Not in this plan** (see §10): club session fees, nets, passes and group fees, which stay on bank
transfer by design (`CLUB_PAYMENTS_V2_PLAN.md`), the shop, and Stripe Connect.

## 2. Safety rules for the whole project

Every phase follows these. A reviewer should reject any change that breaks one.

1. **The webhook is the only thing that marks money as paid.** No app, page or "success" redirect
   ever sets a ticket to paid. Coming back from Stripe only makes the app *ask the server again*.
   (This is how the server already works. The plan keeps it that way.)
2. **The amount always comes from the server.** Apps send a ticket or entry id, never a price.
3. **Card details never touch our apps or servers.** Only Stripe's hosted page is used, not an
   embedded card form and not the Stripe mobile SDK. This keeps us at the smallest PCI scope (SAQ A).
4. **One switch turns it all off.** If a ring has no Stripe keys, `/payments/config` says
   `cards:false` and every Pay-by-card button disappears on web, iPhone and Android. Removing the
   keys from the vault and redeploying is the kill switch. No app release is needed.
5. **Test mode first, everywhere.** Int and test rings only ever get `sk_test_` keys. Live keys
   go only into prod, and only after int has passed every check in §9.1.
6. **Each brand has its own Stripe account and keys.** Gully Cricket money never lands in the
   Fishers account. The vault path already carries the brand (`kv/gullycricket/<ring>/config`).
7. **No open redirects.** Where Stripe sends the payer afterwards is decided by the server from
   a fixed allow-list, never copied from what the app asks for.
8. **Old app versions must keep working.** Server changes are additive. An app from before this
   work keeps getting the same JSON fields it gets today.
9. **No secrets in git, logs or app builds.** Keys live in the vault and `.env` only. The
   publishable key is served at runtime by the API, as now.

## 3. How a card payment will work in the app

```
Player taps "Pay £5.00 by card"
  → app: POST /tickets/{id}/pay  { "return_to": "app" }
  → server: opens a Stripe Checkout session (amount from the ticket), returns checkout_url
  → app opens checkout_url in an in-app browser
        iPhone:  ASWebAuthenticationSession (Safari, shares Apple Pay, closes itself on return)
        Android: Chrome Custom Tab
  → player pays on Stripe's page (card, Apple Pay or Google Pay, 3-D Secure)
  → Stripe → https://www.gullycricket.app/pay/return?...   (our page)
  → that page hands back to the app: gullycricket://pay/return?...
  → app closes the browser and re-loads the ticket from the server
        Meanwhile Stripe → POST /api/v1/payments/webhook → ticket marked paid
  → app shows "Paid ✓", or "Waiting for confirmation…" and checks again for up to ~30 s
```

**Why a web page in the middle:** Stripe's `success_url` has to be an `https` address. Our page
then redirects to the app's own link. If that hand-off ever fails, the player closes the browser
themselves, and the app still re-checks the server when it comes back to the foreground. **The
payment is never lost because of a redirect.** The webhook settles it either way.

**Why not the Stripe mobile SDK (PaymentSheet):** it puts a card form inside our app, adds a
native dependency to both apps and both brands, and needs extra Apple Pay merchant setup. The
hosted page needs none of that, and it is the same page the website already uses. We could move
to the SDK later if it's wanted.

**Apple and Google rules:** tickets to real-world events and tournament entry fees are services
used outside the app, so they *must not* use in-app purchase (App Store guideline 3.1.3(e), and
Google Play's equivalent physical/real-world goods rule). Paying through Stripe is allowed.

## 4. Phase 0 — Stripe account and keys (owner, before any code)

| # | Step | Who |
|---|---|---|
| 0.1 | Create a **Gully Cricket** Stripe account (separate from Fishers), business name and statement descriptor "GULLY CRICKET". | Owner |
| 0.2 | In **Test mode**, copy the `pk_test_` and `sk_test_` keys. | Owner |
| 0.3 | Put the test keys in the vault at `kv/gullycricket/int/config` (`STRIPE_SECRET_KEY`, `NEXT_PUBLIC_STRIPE_PUBLISHABLE_KEY`). | Owner or dev |
| 0.4 | Stripe → Developers → Webhooks → Add endpoint, in test mode: `https://<gully int host>/api/v1/payments/webhook`, events listed in §4.1. Copy its `whsec_` into the same vault path as `STRIPE_WEBHOOK_SECRET`. | Owner or dev |
| 0.5 | Turn on Stripe's email alerts for failed webhook deliveries. | Owner |
| 0.6 | Start live-mode business verification and add the payout bank account. This takes days, so start early. Live keys are **not** used until Phase 6. | Owner |

### 4.1 Webhook events to subscribe

`checkout.session.completed`, `checkout.session.async_payment_succeeded`,
`checkout.session.async_payment_failed`, `checkout.session.expired`,
`payment_intent.succeeded`, `payment_intent.payment_failed`, `payment_intent.canceled`,
`charge.succeeded`, `charge.updated`, `charge.failed`, `charge.refunded`.

## 5. Phase 1 — Prove the server and website on int (no code changes expected)

Goal: confirm the parts already built really work against Stripe before building on them.

1. Redeploy gullycricket int so it picks up the vault keys. Check `GET /api/v1/payments/config`
   shows `cards:true`.
2. **Check that the edge lets the webhook through.** It's a `POST` with a `Stripe-Signature`
   header and a JSON body. The edge has refused some bodies before (PR #256). Send a test event
   from the Stripe dashboard and confirm a `401 invalid webhook signature` from our API, not a
   block page from the edge.
3. Run the website tests in §9.1 (success, declines, 3-D Secure, abandon, refund, fake webhook)
   for both a ticket and a tournament entry fee.
4. Fix anything found before Phase 2. Anything found here is a bug in already-shipped code and
   gets its own small PR.

**Exit:** every row in §9.1 passes on int, and Stripe's dashboard shows every webhook delivery
as `200`.

## 6. Phase 2 — Server: send payers back to the app (small, additive)

| # | Change | File |
|---|---|---|
| 2.1 | `return_to: "app"` is accepted on `POST /tickets/{id}/pay` and the entry-fee pay route. When it is set, `success_url` and `cancel_url` point to `{public_web_base}/pay/return?kind=ticket&id=…&result=paid|cancelled`. The host is always the server's own `public_web_base()`; nothing from the request goes into the URL except a known enum and our own ids. Any other `return_to` value works exactly as today. | `backend/api/src/routes/tournament.rs` |
| 2.2 | The reply keeps all of today's fields. Additive only, so old apps are unaffected. | same |
| 2.3 | Unit tests: `return_to:"app"` builds the `/pay/return` URL; an unknown value falls back to the website path; no request text appears in the URL. | same, `#[cfg(test)]` |
| 2.4 | Leave `POST /payments/intent` as it is (used by nothing new). Note it as legacy. | — |

## 7. Phase 3 — Website: the hand-back page

| # | Change | File |
|---|---|---|
| 3.1 | New page `/pay/return`. It shows "Payment received, returning you to the app…", then redirects to the brand's app link `gullycricket://pay/return?kind=…&id=…&result=…` (Fishers: `fishers://…`). The app link comes from brand config, never from the query string. | `web/src/app/pay/return/page.tsx` |
| 3.2 | If the app doesn't open (for example, paid on a desktop), show a button to the ticket or entry page on the website instead. It never says "paid"; it says "we'll confirm when Stripe tells us". | same |
| 3.3 | Strings in `en` and `pa`, and pass `scripts/check-translations.py`. | `web/src/lib/i18n/*.ts` |

## 8. Phases 4 and 5 — The apps

### Phase 4 — iPhone (both brands)

| # | Change |
|---|---|
| 4.1 | Register the app link scheme per brand (`gullycricket`, `fishers`) in `ios/project.yml` and `Info.plist`, next to the existing Google scheme. |
| 4.2 | `FishersAPI.payTicket` and a new `payEntry` decode the real reply `{payment_id, checkout_url, amount_cents, currency, already_paid?}` instead of a ticket. They send `return_to: "app"`. |
| 4.3 | A small `CardCheckout` helper opens `checkout_url` in `ASWebAuthenticationSession` with `callbackURLScheme` set to the brand scheme. It treats both "came back" and "user closed it" as "go and re-check". |
| 4.4 | After it closes, re-load the ticket or entry. If it isn't paid yet, show "Waiting for confirmation…" and re-check every 3 s for up to 30 s. After that: "Stripe hasn't confirmed yet; we'll update this when it does." **Never mark paid locally.** |
| 4.5 | Show the Pay-by-card button only when `/payments/config` says `cards:true`, `checkout_url` is not null, and the ticket isn't paid. Remove the "Payment opened — your club confirms it" message. |
| 4.6 | Add the same Pay button for tournament entry fees on the invite or entry screen. |
| 4.7 | `onOpenURL` handles `…://pay/return` by re-loading the screen it names. It doesn't trust `result=paid`; it only re-checks. |
| 4.8 | Simulator UI test using the stub server (no keys → no `checkout_url` → button hidden), plus a manual test on device with test keys (§9.2). |

### Phase 5 — Android (both flavours)

| # | Change |
|---|---|
| 5.1 | **Build the missing screens:** an event's tickets (book, guests, cancel, pay), and the tournament entry-fee pay step. Same API as iPhone and web. This is the largest single item in the plan. |
| 5.2 | Open `checkout_url` in a Chrome Custom Tab (`androidx.browser`). |
| 5.3 | Add an intent filter for the brand scheme `…://pay/return` (set per flavour in `build.gradle.kts`, like `appLinkHost`). |
| 5.4 | Same rules as iPhone: re-check on return and in `onResume`, wait for up to 30 s, never mark paid locally, hide the button when `cards:false`. |
| 5.5 | Strings in `android/app/src/main/assets/strings/{en,pa}.json`. Unit tests for the reply decoding and the "should the Pay button show" logic. |

## 9. Testing

### 9.1 The test checklist (run on web, iPhone and Android)

| # | Case | Card | Expected |
|---|---|---|---|
| T1 | Success | `4242 4242 4242 4242` | Back in the app, ticket shows **Paid** within a few seconds |
| T2 | Generic decline | `4000 0000 0000 0002` | Stripe shows the error; ticket stays unpaid; can retry |
| T3 | Insufficient funds | `4000 0000 0000 9995` | Same as T2 |
| T4 | 3-D Secure, approved | `4000 0025 0000 3155` | Paid after the bank popup |
| T5 | 3-D Secure, failed | same, press Fail | Unpaid |
| T6 | Payer closes the browser | — | Unpaid; Pay works again; **no second payment row** at Stripe |
| T7 | Double tap Pay | — | One Checkout session only (idempotency) |
| T8 | Add a guest after starting payment | — | New amount gets a new session; old one never settles the new amount |
| T9 | Refund from Stripe dashboard | — | Payment shows refunded |
| T10 | Fake webhook with no signature | `curl -X POST …/payments/webhook` | `401` |
| T11 | Webhook delayed (stop `stripe listen` locally, restart later) | — | App shows "Waiting for confirmation"; becomes Paid once it arrives |
| T12 | Keys removed (kill switch) | — | Card button gone on all three clients; bank transfer still works |
| T13 | Old app build against new server | — | Nothing breaks |
| T14 | Apple Pay (iPhone) / Google Pay (Android), test mode | — | Paid |

### 9.2 Where tests run

1. **Laptop:** `stripe listen --forward-to localhost:8080/api/v1/payments/webhook`, plus the
   Simulator or Android emulator against the local stack.
2. **Int ring** with test keys: TestFlight int build and an Android internal-testing build.
3. **Prod:** one real £1 ticket paid and refunded by the owner (Phase 6).

Automated: Rust unit tests for 2.3; a Playwright test for `/pay/return`; the existing payment
smoke scripts extended to call `/tickets/{id}/pay` with `return_to:"app"`.

## 10. Phase 6 — Going live, and what is out of scope

### Rollout, in order

1. PRs merged one phase at a time (server+web, then iPhone, then Android), each reviewed.
2. Int → test → acc deploys with **test** keys. §9.1 passes on each.
3. Owner finishes Stripe live verification. Live keys and a **live** webhook endpoint for
   `https://www.gullycricket.app/api/v1/payments/webhook` go into `kv/gullycricket/prod/config`.
4. Prod deploy. Owner pays a real £1 ticket and refunds it. Check the dashboard, the app and the
   treasurer's view.
5. Release the app versions (iPhone 1.0.4 / Android build) to the stores. Because of rule 4, the
   apps only show card payment where the server has keys.
6. First two weeks: check Stripe's failed-webhook list daily, and that every Stripe payment has
   a matching paid ticket or entry.
7. Fishers brand: repeat steps 3–6 with its own Stripe account, only when the owner wants it.

### Rollback

Remove the Stripe keys from the ring's vault path and redeploy. Card buttons disappear
everywhere within one deploy; payments already taken are untouched in Stripe and can be refunded
from the dashboard.

### Out of scope (separate decisions)

- **Card payments for club fees, nets, passes and group fees.** These are bank transfer by
  design today. Changing that is a product decision.
- **Stripe Connect** (money going to each club instead of to Gully Cricket). Needs a commercial
  and FCA position first (see `TOURNAMENT_ENTRIES.md` §7).
- **Shop checkout.**
- **Refunds from inside the app.** Refunds are done in the Stripe dashboard for now.

## 11. Questions for the owner

1. **Whose Stripe account?** A new Gully Cricket account in your company's name, separate from
   Fishers. Is that right?
2. **Platform fee:** is Gully Cricket taking a cut of tickets or entry fees, or passing the
   full amount on to clubs by hand? (Affects how the treasurer view shows it, and Connect later.)
3. **Who pays Stripe's fee** (~1.5% + 20p for UK cards)? Absorbed, or added on top of the price?
4. **Refunds:** who is allowed to refund, and through what? (Proposed: owner, in the Stripe
   dashboard only.)
5. **Android tickets screens (5.1):** do you want them built as part of this, or should Android
   launch card payments only for tournament entry fees first?
6. **Apple Pay and Google Pay:** turn them on in Stripe from day one? (Recommended: yes, no
   code change needed with the hosted page.)
7. **Currency:** GBP only for now?

## 12. Estimate

| Phase | Work | Rough time |
|---|---|---|
| 0 | Stripe account and keys | Owner, ~30 min (+ live verification days) |
| 1 | Prove server and website on int | ~0.5 day |
| 2 + 3 | Server return-to-app + `/pay/return` page | ~0.5 day |
| 4 | iPhone | ~1 day |
| 5 | Android, including the missing tickets screens | ~1.5–2 days |
| 6 | Rollout and prod check | ~0.5 day + store review |
| | **Total** | **~4–5 working days** plus owner steps and store review |
