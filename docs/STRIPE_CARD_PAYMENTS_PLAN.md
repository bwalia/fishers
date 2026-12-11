# Card payments with Stripe, end to end: website, iPhone and Android

> **Status: plan, not built.** Written 2026-12-11 for the owner's review. Nothing in here is
> implemented yet. Work starts only after sign-off.

## TL;DR

- **What:** players pay for **event tickets** and **tournament entry fees** by card (and Apple
  Pay / Google Pay) in the Gully Cricket **app** and on the **website**.
- **Clubs get paid directly:** a club secretary taps **"Connect Stripe"**, signs up or signs in on
  Stripe's own page, and from then on that club's card payments go **straight into the club's
  own Stripe account and bank**. Gully Cricket never holds the club's money.
- **How paying works:**
  1. Player taps **Pay £5 by card**.
  2. Stripe's own payment page opens inside the app.
  3. Player pays with card, Apple Pay or Google Pay.
  4. Stripe tells our server the money arrived, and the server marks the ticket **Paid**.
  5. Player lands back in the app and sees **Paid ✓**.
- **Today:** the server and website are mostly built but switched off. The iPhone button is
  broken. Android and "clubs connect their own Stripe" aren't built at all.
- **Safe by design:**
  - We never see card details.
  - Clubs never paste Stripe passwords or keys into our app.
  - The price always comes from the server.
  - Only Stripe's confirmation can mark something paid.
  - Test mode until everything passes.
  - One switch turns card payments off everywhere.
- **Not changing:** club fees, nets and passes stay on bank transfer. The shop stays
  reservations only.
- **Time:** about **8–9 working days**, plus the owner's Stripe setup and app store review.
- **Owner decisions needed:** §12. The biggest one is what happens for clubs that **haven't**
  connected Stripe.

---

## 1. Where things stand today

| Part | State today | Evidence |
|---|---|---|
| Server | Built, ~95% | `backend/payments/src/lib.rs`: Stripe's hosted checkout page, idempotency keys, signed webhooks with a replay window. `backend/api/src/routes/payments.rs`: the webhook settles tickets and entries, ignores repeat deliveries, records the receipt and card. |
| Website | Built, ~90% | `web/src/components/PayDialog.tsx` opens Stripe's checkout and hides itself when cards are off. Never tested end to end with real Stripe test keys. |
| iPhone app | Broken, ~10% | `EventTicketsView.swift:56` calls `POST /tickets/{id}/pay` but reads the reply as a ticket. It throws away the `checkout_url`, so Stripe never opens, and it shows the misleading "Payment opened — your club confirms it once it clears". Tournament entry fees have no pay button. |
| Android app | Not built, 0% | No ticket or tournament screens. No card payment anywhere. |
| Club's own Stripe | Not built, 0% | All money would go into one Gully Cricket account today. Nothing lets a club connect its own. |
| Stripe account and keys | Not done | `GET /api/v1/payments/config` returns `{"cards":false}` on www.gullycricket.app and www.fishers.cloud. |

**In this plan:** event tickets and tournament entry fees on web, iPhone and Android, and clubs
receiving that money in their own Stripe account.

**Not in this plan** (see §11): club session fees, nets, passes and group fees (bank transfer by
design, `CLUB_PAYMENTS_V2_PLAN.md`), the shop, and refunds from inside the app.

## 2. Safety rules for the whole project

Every phase follows these. A reviewer should reject any change that breaks one.

1. **The webhook is the only thing that marks money as paid.** No app, page or "success" redirect
   ever sets a ticket to paid. Coming back from Stripe only makes the app *ask the server again*.
2. **The amount always comes from the server.** Apps send a ticket or entry id, never a price.
3. **Card details never touch our apps or servers.** Only Stripe's hosted page is used, not an
   embedded card form or the Stripe mobile SDK. This keeps us at the smallest PCI scope (SAQ A).
4. **Clubs never give us their Stripe keys or passwords.** They connect through Stripe's own
   page (Stripe Connect). We store only the club's Stripe account id (`acct_…`), which is not a
   secret. A club can disconnect at any time.
5. **Money goes to the club the payment is for, and only that club.** The server picks the
   Stripe account from the event's or tournament's club. The app or browser never chooses it.
6. **One switch turns it all off.** With no Stripe keys on a ring, `/payments/config` says
   `cards:false` and every card button disappears on web, iPhone and Android. Removing the keys
   from the vault and redeploying is the kill switch. No app release is needed. A single club's
   card payments also stop the moment it disconnects or Stripe disables its account.
7. **Test mode first, everywhere.** Int and test rings only ever get `sk_test_` keys. Live keys
   go only into prod, and only after int passes every check in §10.1.
8. **Each brand has its own Stripe platform account.** Gully Cricket and Fishers never share
   keys. The vault path already carries the brand (`kv/gullycricket/<ring>/config`).
9. **No open redirects.** Where Stripe sends the payer afterwards is decided by the server from
   a fixed allow-list, never copied from what the app asks for.
10. **Old app versions keep working.** Server changes are additive.
11. **No secrets in git, logs or app builds.** Keys live in the vault and `.env` only.

## 3. How a card payment will work in the app

```
Player taps "Pay £5.00 by card"
  → app: POST /tickets/{id}/pay  { "return_to": "app" }
  → server: finds the event's club → its connected Stripe account (acct_…)
            opens a Stripe Checkout session ON THE CLUB'S ACCOUNT (amount from the ticket)
            returns checkout_url
  → app opens checkout_url in an in-app browser
        iPhone:  ASWebAuthenticationSession (Safari, Apple Pay works, closes itself on return)
        Android: Chrome Custom Tab
  → player pays on Stripe's page (card, Apple Pay or Google Pay, 3-D Secure)
  → Stripe → https://www.gullycricket.app/pay/return?...   (our page)
  → that page hands back to the app: gullycricket://pay/return?...
  → app closes the browser and re-loads the ticket from the server
        Meanwhile Stripe → POST /api/v1/payments/webhook → ticket marked paid
  → app shows "Paid ✓", or "Waiting for confirmation…" and checks again for up to ~30 s
  → the money is in the CLUB's Stripe balance and pays out to the club's bank
```

**Why a web page in the middle:** Stripe's `success_url` has to be an `https` address. Our page
then redirects to the app's own link. If that hand-off fails, the player closes the browser
themselves and the app still re-checks the server when it comes back to the foreground. **A
payment is never lost because of a redirect.** The webhook settles it either way.

**Why not the Stripe mobile SDK (PaymentSheet):** it puts a card form inside our app, adds a
native dependency to both apps and both brands, and needs extra Apple Pay merchant setup per
club. The hosted page needs none of that and is the same page the website already uses.

**Apple and Google rules:** tickets to real-world events and tournament entry fees are services
used outside the app, so they *must not* use in-app purchase (App Store guideline 3.1.3(e), and
Google Play's real-world goods rule). Paying through Stripe is allowed.

## 4. Clubs receive payments in their own Stripe account (Stripe Connect)

### 4.1 What the secretary sees

1. **Club settings → Payments → "Receive card payments"** (website first; the apps show the
   status and open the same page).
2. Tap **Connect Stripe**. Stripe's own page opens. The secretary either signs in to the club's
   **existing** Stripe account or creates a new one. Stripe asks for the club's details, the
   person responsible, and the bank account to pay into. **We never see or store any of it.**
3. Back in the app it shows one of:
   - **"Connected — card payments go to <club's Stripe name>"** (green)
   - **"Stripe needs more details"**, with a button to finish on Stripe's page (amber)
   - **"Not connected"**, with the Connect button (grey)
4. **Disconnect** is one button for the secretary, with a confirm. After that, the club's card
   buttons disappear. Payments already taken stay in the club's Stripe account.
5. Refunds, payouts, receipts and disputes: the club manages these in **its own Stripe
   dashboard**. The app shows a link to it.

### 4.2 The type of Stripe connection, and why it's the safe choice

**Standard connected accounts with direct charges.** The club has a full Stripe account of its
own. Payments are made *on the club's account* (merchant of record = the club).

| | Standard + direct charges (proposed) | Express + destination charges (not proposed) |
|---|---|---|
| Who holds the money | The club's own Stripe account, from the first second | Gully Cricket's account first, then moved to the club |
| Who handles refunds and disputes | The club, in its own dashboard | Gully Cricket, and Gully Cricket pays if a club can't |
| Club already has Stripe | Can use it | Must open a new one |
| Regulatory exposure for Gully Cricket | Lowest: we never hold client money | Higher |
| Taking a platform fee | Possible (`application_fee_amount`) | Possible |

### 4.3 Who can do it

- **Connect and disconnect:** the club's **secretary** only, using the existing
  `require_secretary` check (`backend/api/src/rbac.rs:95`). Treasurers can *see* the status;
  connecting stays with the secretary unless the owner decides otherwise (§12).
- Every connect and disconnect is written to the club's audit log, with who did it and when, and
  every club admin gets a notification. Someone quietly swapping the club's account for their
  own is the main fraud to prevent.
- A club can only connect one Stripe account. Changing it means disconnecting first, which
  notifies the committee again.

### 4.4 Server changes

| # | Change |
|---|---|
| C1 | Migration: on `clubs`, add `stripe_account_id`, `stripe_charges_enabled`, `stripe_details_submitted`, `stripe_connected_at`, `stripe_connected_by`. On `payments`, add `stripe_account_id`, so every payment records which account took it. Additive columns, nullable. |
| C2 | `POST /clubs/{id}/stripe/connect` (secretary): creates or links the club's Standard account and returns Stripe's onboarding link (Stripe Account Links, or Connect OAuth for an existing account; final choice after a Stripe test). |
| C3 | `GET /clubs/{id}/stripe` (club admins): status for the screens in §4.1. `POST /clubs/{id}/stripe/disconnect` (secretary). |
| C4 | Ticket and entry pay routes: look up the club, require `stripe_charges_enabled`, and create the Checkout session with the `Stripe-Account: acct_…` header. If the club isn't connected, follow the owner's decision in §12 Q1. |
| C5 | **Connect webhook:** a second endpoint secret `STRIPE_CONNECT_WEBHOOK_SECRET` for events on connected accounts. Same signature checks, same deduplication. The event's `account` must equal the `stripe_account_id` recorded on the payment, or the event is refused and logged. |
| C6 | Handle `account.updated` (keeps `stripe_charges_enabled` true or false) and `account.application.deauthorized` (club disconnected from Stripe's side → mark disconnected, hide card buttons, tell the secretary). |
| C7 | `/payments/config` stays the platform switch. A new per-club field `cards_enabled` on the event, ticket and entry replies tells the apps whether to show the card button for *that* club. |
| C8 | Optional platform fee (`application_fee_amount`), off by default, set only if the owner decides to take one (§12 Q2). |
| C9 | Tests: wrong-account webhook refused; club A's ticket can never be charged on club B's account; disconnected club → no checkout; non-secretary → 403. |

### 4.5 Website and app changes

- **Website:** club settings "Payments" card with Connect, Finish setup, Disconnect and a link to
  the Stripe dashboard. Strings in `en` and `pa`.
- **iPhone and Android:** the same status card in club settings. Connect and Finish setup open
  Stripe's page in the in-app browser, the same way as checkout, and re-check status on return.

## 5. Phase 0 — Stripe platform account and keys (owner, before any code)

| # | Step | Who |
|---|---|---|
| 0.1 | Create a **Gully Cricket** Stripe account (separate from Fishers), business name and statement descriptor "GULLY CRICKET". | Owner |
| 0.2 | Turn on **Stripe Connect** for it, choose **Standard** accounts, fill in the platform profile (what Gully Cricket is, what clubs sell). Set the branding clubs will see on the Connect page. | Owner |
| 0.3 | In **Test mode**, copy the `pk_test_` and `sk_test_` keys and put them in the vault at `kv/gullycricket/int/config` (`STRIPE_SECRET_KEY`, `NEXT_PUBLIC_STRIPE_PUBLISHABLE_KEY`). | Owner or dev |
| 0.4 | Stripe → Developers → Webhooks, in test mode, two endpoints to `https://<gully int host>/api/v1/payments/webhook`: one for **your account**, one for **connected accounts**, with the events in §5.1. Store their secrets as `STRIPE_WEBHOOK_SECRET` and `STRIPE_CONNECT_WEBHOOK_SECRET`. | Owner or dev |
| 0.5 | Turn on Stripe's email alerts for failed webhook deliveries. | Owner |
| 0.6 | Start live-mode business verification and add the payout bank account. This takes days, so start early. Live keys are **not** used until Phase 6. | Owner |

### 5.1 Webhook events to subscribe

Both endpoints: `checkout.session.completed`, `checkout.session.async_payment_succeeded`,
`checkout.session.async_payment_failed`, `checkout.session.expired`,
`payment_intent.succeeded`, `payment_intent.payment_failed`, `payment_intent.canceled`,
`charge.succeeded`, `charge.updated`, `charge.failed`, `charge.refunded`.
Connected-accounts endpoint also: `account.updated`, `account.application.deauthorized`.

## 6. Phase 1 — Prove the server and website on int (no code changes expected)

1. Redeploy gullycricket int so it picks up the vault keys. Check `GET /api/v1/payments/config`
   shows `cards:true`.
2. **Check the edge lets the webhook through.** It's a `POST` with a `Stripe-Signature` header
   and a JSON body, and the edge has refused some bodies before (PR #256). Send a test event from
   the Stripe dashboard and confirm a `401 invalid webhook signature` from our API, not a block
   page from the edge.
3. Run the website tests in §10.1 for a ticket and a tournament entry fee.
4. Fix anything found, as its own small PR.

**Exit:** every row in §10.1 that applies to the website passes on int, and Stripe shows every
webhook delivery as `200`.

## 7. Phase 2 — Send payers back to the app (server + website, small)

| # | Change | File |
|---|---|---|
| 2.1 | `return_to: "app"` accepted on `POST /tickets/{id}/pay` and the entry-fee pay route. The `success_url` and `cancel_url` become `{public_web_base}/pay/return?kind=ticket&id=…&result=paid\|cancelled`. The host is always the server's own `public_web_base()`. Any other `return_to` works exactly as today. | `backend/api/src/routes/tournament.rs` |
| 2.2 | Reply keeps all of today's fields, so old apps are unaffected. | same |
| 2.3 | New web page `/pay/return`: "Returning you to the app…", then redirects to the brand's app link (`gullycricket://pay/return?…`) taken from brand config, never from the query string. If the app doesn't open, a button goes to the ticket or entry page. It never says "paid"; it says "we'll confirm when Stripe tells us". | `web/src/app/pay/return/page.tsx` |
| 2.4 | Unit tests for 2.1; Playwright test for 2.3; strings in `en` and `pa`. | — |

## 8. Phase 3 — iPhone (both brands)

| # | Change |
|---|---|
| 3.1 | Register the brand's link scheme (`gullycricket`, `fishers`) in `ios/project.yml` and `Info.plist`. |
| 3.2 | `FishersAPI.payTicket` and a new `payEntry` read the real reply `{payment_id, checkout_url, …}` and send `return_to: "app"`. |
| 3.3 | A small `CardCheckout` helper opens `checkout_url` in `ASWebAuthenticationSession`. It treats "came back" and "user closed it" the same: go and re-check. |
| 3.4 | After it closes, re-load the ticket or entry. If not paid yet: "Waiting for confirmation…", re-check every 3 s for up to 30 s, then "Stripe hasn't confirmed yet; we'll update this when it does". **Never mark paid locally.** |
| 3.5 | Show the card button only when the platform says `cards:true` **and** the club has `cards_enabled`, and the ticket isn't paid. Remove the misleading "Payment opened" message. |
| 3.6 | Pay button for tournament entry fees. |
| 3.7 | Club settings: the Stripe status card from §4.5. |
| 3.8 | `onOpenURL` handles `…://pay/return` by re-loading the screen it names, never trusting `result=paid`. |

## 9. Phase 4 — Android (both flavours)

| # | Change |
|---|---|
| 4.1 | **Build the missing screens:** an event's tickets (book, guests, cancel, pay), and the tournament entry-fee pay step. This is the largest single item in the plan. |
| 4.2 | Open `checkout_url` in a Chrome Custom Tab (`androidx.browser`). |
| 4.3 | Intent filter for the brand's `…://pay/return` link, set per flavour in `build.gradle.kts` like `appLinkHost`. |
| 4.4 | Same rules as iPhone: re-check on return and in `onResume`, wait up to 30 s, never mark paid locally, hide the button unless both the platform and the club have cards on. |
| 4.5 | Club settings: the Stripe status card from §4.5. |
| 4.6 | Strings in `android/app/src/main/assets/strings/{en,pa}.json`; unit tests for reply decoding and the "show the card button" logic. |

Phase 5 is §4 (club's own Stripe). It is built after Phases 2–4 and tested with **test-mode
connected accounts**, which Stripe lets the platform create without real club details.

## 10. Testing

### 10.1 The test checklist (run on web, iPhone and Android)

| # | Case | Card | Expected |
|---|---|---|---|
| T1 | Success | `4242 4242 4242 4242` | Back in the app, ticket shows **Paid** within a few seconds |
| T2 | Generic decline | `4000 0000 0000 0002` | Stripe shows the error; ticket stays unpaid; can retry |
| T3 | Insufficient funds | `4000 0000 0000 9995` | Same as T2 |
| T4 | 3-D Secure, approved | `4000 0025 0000 3155` | Paid after the bank popup |
| T5 | 3-D Secure, failed | same, press Fail | Unpaid |
| T6 | Payer closes the browser | — | Unpaid; Pay works again; **no second payment** at Stripe |
| T7 | Double tap Pay | — | One Checkout session only |
| T8 | Add a guest after starting payment | — | New amount gets a new session; old one never settles the new amount |
| T9 | Refund from the club's Stripe dashboard | — | Payment shows refunded |
| T10 | Fake webhook with no signature | `curl -X POST …/payments/webhook` | `401` |
| T11 | Webhook delayed | — | "Waiting for confirmation", then Paid once it arrives |
| T12 | Platform keys removed (kill switch) | — | Card button gone everywhere; bank transfer still works |
| T13 | Old app build against new server | — | Nothing breaks |
| T14 | Apple Pay (iPhone) / Google Pay (Android), test mode | — | Paid |
| **Club's own Stripe** | | | |
| T15 | Secretary connects a new test Stripe account | — | Status goes Not connected → Needs details → Connected |
| T16 | Pay for club A's event | `4242…` | Money in **club A's** Stripe test dashboard, not Gully Cricket's, not club B's |
| T17 | A player or captain (not secretary) tries to connect | — | `403` |
| T18 | Secretary disconnects | — | Card button disappears for that club only; committee notified |
| T19 | Club revokes access from Stripe's side | — | App shows Not connected; card button gone |
| T20 | Webhook signed correctly but for a *different* connected account than the payment | — | Refused and logged |
| T21 | Club hasn't finished Stripe's details (`charges_enabled` false) | — | No card button; secretary sees "Finish setup" |
| T22 | Club not connected at all | — | Behaves as the owner decides in §12 Q1 |

### 10.2 Where tests run

1. **Laptop:** `stripe listen --forward-to localhost:8080/api/v1/payments/webhook`
   (add `--forward-connect-to` for connected-account events), plus the Simulator or Android
   emulator against the local stack.
2. **Int ring** with test keys: TestFlight int build and an Android internal-testing build.
3. **Prod:** one real £1 ticket for a real connected club, paid and refunded by the owner
   (Phase 6).

Automated: Rust unit tests for every server change; Playwright for `/pay/return` and the
club Payments card; the existing payment smoke scripts extended for `return_to:"app"` and the
connected-account checks.

## 11. Phase 6 — Going live, rollback and scope

### Rollout, in order

1. One PR per phase (server+web return, iPhone, Android, club Stripe), each reviewed.
2. Int → test → acc with **test** keys. §10.1 passes on each.
3. Owner finishes Stripe live verification and Connect platform approval. Live keys and the two
   **live** webhook endpoints for `https://www.gullycricket.app/api/v1/payments/webhook` go into
   `kv/gullycricket/prod/config`.
4. Prod deploy. One friendly club connects its real Stripe. The owner buys a £1 ticket and
   refunds it. Check the club's dashboard, the app and the treasurer's view.
5. Release the app versions to the stores. Because of rule 6, the apps only show card payment
   where the server and the club are both set up.
6. First two weeks: check Stripe's failed-webhook list daily, and that every Stripe payment has
   a matching paid ticket or entry.
7. Fishers brand: repeat 3–6 with its own platform account, only when the owner wants it.

### Rollback

- **Everything:** remove the platform Stripe keys from the ring's vault path and redeploy. Card
  buttons disappear everywhere within one deploy.
- **One club:** the secretary (or the owner, in the database) disconnects that club.
- Payments already taken stay in the club's Stripe account and can be refunded from there.

### Out of scope (separate decisions)

- Card payments for club fees, nets, passes and group fees (bank transfer by design today).
- Shop checkout.
- Refunds from inside the app (clubs refund in their own Stripe dashboard).
- The Stripe mobile SDK (an embedded card form in the app).

## 12. Questions for the owner

1. **Clubs that haven't connected Stripe:** what happens when their player taps Pay?
   - **A (recommended, safest):** no card button. Those clubs stay on bank transfer until they
     connect. Gully Cricket never holds anyone else's money.
   - **B:** money goes to the Gully Cricket account and you pay the club yourself. This means
     holding club money, with more accounting and regulatory work.
2. **Platform fee:** does Gully Cricket take a cut of each payment? If so, how much?
3. **Stripe's own fee** (~1.5% + 20p for UK cards) comes out of the club's money with direct
   charges. Is that fine, or should the app add it to the price the player pays?
4. **Who can connect Stripe:** secretary only (proposed), or treasurer too?
5. **Android ticket screens (4.1):** build them as part of this, or launch Android card payments
   for tournament entry fees first?
6. **Apple Pay and Google Pay** from day one? (Recommended: yes. No code change needed with
   the hosted page.)
7. **Currency:** GBP only for now?
8. **Stripe account:** a new Gully Cricket platform account in the company's name, separate from
   Fishers?

## 13. Estimate

| Phase | Work | Rough time |
|---|---|---|
| 0 | Stripe platform account, Connect and keys | Owner, ~1 hour (+ live verification days) |
| 1 | Prove server and website on int | ~0.5 day |
| 2 | Return-to-app (server + `/pay/return`) | ~0.5 day |
| 3 | iPhone | ~1 day |
| 4 | Android, including the missing ticket screens | ~1.5–2 days |
| 5 | Clubs connect their own Stripe (server, web, both apps, tests) | ~3–4 days |
| 6 | Rollout and prod check | ~0.5 day + store review |
| | **Total** | **~8–9 working days** plus owner steps and store review |
