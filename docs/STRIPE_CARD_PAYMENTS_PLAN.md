# Card payments with Stripe: paid on the website only

> **Status: code built (Phases 2–5), not live.** Written 2026-12-11; implemented on branch
> `feat/payments-on-the-website-only` the same day. Nothing takes real money until the owner
> does Phase 0 (Stripe platform account, Connect, keys and the two webhook endpoints) and
> int passes §10.1. Where §12 is still open, the code follows the recommended answer:
>
> - **Q1:** option A. A club with no connected, chargeable Stripe account shows no card button
>   and the pay routes refuse (`409 club_cards_off`). Without any Stripe key (local, CI) the
>   checkout is a stub and nothing is charged, as before.
> - **Q2:** no platform fee (`application_fee_amount` is not sent).
> - **Q4:** secretary only connects and disconnects; every club member can read the status.
> - **Q5:** bank-transfer screens in the apps are unchanged.
> - **Q6:** plain text in the apps, no link or button.
>
> Also built beyond the plan's letter: the pay routes refuse any request that doesn't name a
> website origin (`409 pay_on_website`), so an app (or an old app build) can't open a checkout;
> the iPhone app's match-fee card button (`POST /payments/intent`) was removed with the ticket
> Pay button; and the website gained **My tickets** (`/tickets`, `GET /me/payments-due`), the
> page the apps' note points to. Tests: `scripts/smoke-stripe-connect.sh` (T17–T23),
> `scripts/smoke-tickets.sh`, `e2e/tests/card-payments.spec.ts`, iOS `PayOnWebsiteTests`,
> Android `ClubAdminTest`.
>
> **Owner decision (2026-12-11): all payments are made on the website, never inside the mobile
> apps.** The apps work like Netflix: they don't take payment, they tell the player to pay on
> the website. This plan is written around that rule.

## TL;DR

- **What:** players pay for **event tickets** and **tournament entry fees** by card (and Apple
  Pay / Google Pay) **on the website only**: www.gullycricket.app.
- **The apps never take payment.** On iPhone and Android, an unpaid ticket or entry shows:
  *"Payments are made on the website. Go to gullycricket.app to pay."* There is no Pay button,
  no Stripe page and no card form in either app.
- **Clubs get paid directly:** a club secretary clicks **"Connect Stripe"** on the website, signs
  up or signs in on Stripe's own page, and from then on that club's card payments go **straight
  into the club's own Stripe account and bank**. Gully Cricket never holds the club's money.
  Connecting is also website only; the apps just show whether the club is connected.
- **How paying works:**
  1. Player opens the ticket or entry on **www.gullycricket.app** and clicks **Pay £5 by card**.
  2. Stripe's own payment page opens.
  3. Player pays with card, Apple Pay or Google Pay.
  4. Stripe tells our server the money arrived, and the server marks the ticket **Paid**.
  5. The website, **and the app the next time it loads**, shows **Paid ✓**.
- **Today:** the server and website are mostly built but switched off. The iPhone app has a
  broken Pay button, which this plan **removes**. Android has no payment code, and none is added.
  "Clubs connect their own Stripe" isn't built at all.
- **Safe by design:**
  - We never see card details.
  - Clubs never paste Stripe passwords or keys into our site.
  - The price always comes from the server.
  - Only Stripe's confirmation can mark something paid.
  - Test mode until everything passes.
  - One switch turns card payments off.
- **Not changing:** club fees, nets and passes stay on bank transfer. The shop stays
  reservations only.
- **Time:** about **5–6 working days**, plus the owner's Stripe setup. Down from 8–9, because the
  apps no longer need a checkout flow.
- **Owner decisions needed:** §12. The biggest one is still what happens for clubs that
  **haven't** connected Stripe.

---

## 1. Where things stand today

| Part | State today | Evidence |
|---|---|---|
| Server | Built, ~95% | `backend/payments/src/lib.rs`: Stripe's hosted checkout page, idempotency keys, signed webhooks with a replay window. `backend/api/src/routes/payments.rs`: the webhook settles tickets and entries, ignores repeat deliveries, records the receipt and card. |
| Website | Built, ~90% | `web/src/components/PayDialog.tsx` opens Stripe's checkout and hides itself when cards are off. Never tested end to end with real Stripe test keys. |
| iPhone app | Has a broken Pay button | `EventTicketsView.swift:56` calls `POST /tickets/{id}/pay`, reads the reply as a ticket, throws away the `checkout_url`, and shows the misleading "Payment opened — your club confirms it once it clears". **This plan removes it** (§8). |
| Android app | No payment code | No ticket or tournament pay screens. Nothing to remove. |
| Club's own Stripe | Not built, 0% | All money would go into one Gully Cricket account today. Nothing lets a club connect its own. |
| Stripe account and keys | Not done | `GET /api/v1/payments/config` returns `{"cards":false}` on www.gullycricket.app and www.fishers.cloud. |

**In this plan:** card payment for event tickets and tournament entry fees **on the website**,
clubs receiving that money in their own Stripe account, and the apps pointing players to the
website and showing the paid status.

**Not in this plan** (see §11): club session fees, nets, passes and group fees (bank transfer by
design, `CLUB_PAYMENTS_V2_PLAN.md`), the shop, and refunds from inside the app or site.

## 2. Safety rules for the whole project

Every phase follows these. A reviewer should reject any change that breaks one.

1. **Payments happen on the website only.** No iPhone or Android build may open a Stripe
   *payment* page, embed a card form, include the Stripe SDK, call a `/pay` route, or show a Pay
   button. The apps only *read* whether something is paid. **One exception (owner decision
   2026-12-12, §4.6):** the club **secretary** may open Stripe's *account onboarding* page from
   the app, in the system browser, to set up, finish or disconnect the club's own Stripe account.
   That is setting up a merchant, not buying anything; members still never pay in the app.
2. **The webhook is the only thing that marks money as paid.** No page or "success" redirect ever
   sets a ticket to paid. Coming back from Stripe only makes the page *ask the server again*.
3. **The amount always comes from the server.** The website sends a ticket or entry id, never a
   price.
4. **Card details never touch our site or servers.** Only Stripe's hosted page is used. This keeps
   us at the smallest PCI scope (SAQ A).
5. **Clubs never give us their Stripe keys or passwords.** They connect through Stripe's own
   page (Stripe Connect). We store only the club's Stripe account id (`acct_…`), which is not a
   secret. A club can disconnect at any time.
6. **Money goes to the club the payment is for, and only that club.** The server picks the
   Stripe account from the event's or tournament's club. The browser never chooses it.
7. **One switch turns it all off.** With no Stripe keys on a ring, `/payments/config` says
   `cards:false` and the website's card buttons disappear. Removing the keys from the vault and
   redeploying is the kill switch. A single club's card payments also stop the moment it
   disconnects or Stripe disables its account.
8. **Test mode first, everywhere.** Int and test rings only ever get `sk_test_` keys. Live keys
   go only into prod, and only after int passes every check in §10.1.
9. **Each brand has its own Stripe platform account.** Gully Cricket and Fishers never share
   keys. The vault path already carries the brand (`kv/gullycricket/<ring>/config`).
10. **No open redirects.** Where Stripe sends the payer afterwards is decided by the server from
    a fixed allow-list, never copied from the request.
11. **Old app versions keep working.** Server changes are additive.
12. **No secrets in git, logs or app builds.** Keys live in the vault and `.env` only.

## 3. How a card payment works

```
Player, on www.gullycricket.app, clicks "Pay £5.00 by card"
  → website: POST /tickets/{id}/pay
  → server: finds the event's club → its connected Stripe account (acct_…)
            opens a Stripe Checkout session ON THE CLUB'S ACCOUNT (amount from the ticket)
            returns checkout_url
  → browser goes to Stripe's page
  → player pays (card, Apple Pay or Google Pay, 3-D Secure)
  → Stripe → back to the ticket page on www.gullycricket.app
        Meanwhile Stripe → POST /api/v1/payments/webhook → ticket marked paid
  → page shows "Paid ✓", or "Waiting for confirmation…" and checks again for up to ~30 s
  → the money is in the CLUB's Stripe balance and pays out to the club's bank

Later, in the iPhone or Android app:
  → app loads the ticket from the server as usual → shows "Paid ✓"
```

This is the flow the website already has today. The only server change is choosing the club's
Stripe account (§4).

### 3.1 What the apps show instead

On an unpaid ticket or tournament entry, where a Pay button would have been:

> **Payment is on the website**
> Tickets and entry fees are paid on gullycricket.app. Sign in there with the same account and
> pay from *My tickets*. It shows as paid here once it's done.

- Once paid, the app shows **Paid ✓** exactly as it does for any other paid item. It re-loads
  when it comes back to the foreground, so a player who paid in the browser sees it straight away.
- The note is plain text by default: no button, no link that opens a checkout. See §12 Q6 for
  whether to add a link to the website.
- Fishers builds show `fishers.cloud` instead, from brand config.

### 3.2 Apple and Google rules

Tickets to real-world events and tournament entry fees are services used outside the app, so
they must not use in-app purchase (App Store guideline 3.1.3(e), Google Play's real-world goods
rule). Taking payment on the website is allowed, and so is telling the player to pay there.
Keeping every payment out of the apps also means the apps have nothing payment-related for
store review to question.

## 4. Clubs receive payments in their own Stripe account (Stripe Connect)

### 4.1 What the secretary sees (website)

1. **Club settings → Payments → "Receive card payments"** on www.gullycricket.app.
2. Click **Connect Stripe**. Stripe's own page opens. The secretary either signs in to the club's
   **existing** Stripe account or creates a new one. Stripe asks for the club's details, the
   person responsible, and the bank account to pay into. **We never see or store any of it.**
3. Back on the website it shows one of:
   - **"Connected — card payments go to <club's Stripe name>"** (green)
   - **"Stripe needs more details"**, with a button to finish on Stripe's page (amber)
   - **"Not connected"**, with the Connect button (grey)
4. **Disconnect** is one button for the secretary, with a confirm. After that, the club's card
   buttons disappear. Payments already taken stay in the club's Stripe account.
5. Refunds, payouts, receipts and disputes: the club manages these in **its own Stripe
   dashboard**. The website shows a link to it.

**In the apps:** every member sees the same green / amber / grey status. Since 2026-12-12 the
**secretary** also gets Connect / Finish setup / Disconnect there (§4.6); everyone else still
sees it read only.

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
| C7 | `/payments/config` stays the platform switch. A new per-club field `cards_enabled` on the event, ticket and entry replies tells the website whether to show the card button for *that* club. |
| C8 | Optional platform fee (`application_fee_amount`), off by default, set only if the owner decides to take one (§12 Q2). |
| C9 | Tests: wrong-account webhook refused; club A's ticket can never be charged on club B's account; disconnected club → no checkout; non-secretary → 403. |

### 4.5 Website changes

- Club settings "Payments" card with Connect, Finish setup, Disconnect and a link to the Stripe
  dashboard. Strings in `en` and `pa`.

### 4.6 Secretary sets up Stripe from the apps too (owner decision 2026-12-12)

**Requirement:** every club connects its own Stripe account independently; only its secretary
can do it, on the website **or** in the iPhone / Android app. Member card payments stay
website-only.

**Decisions:** mobile onboarding and disconnect approved for the secretary only. Stripe's hosted
onboarding is enough for clubs that already use Stripe (the secretary signs in with their
existing Stripe login and reuses their business details); no OAuth flow. No club-level secret
keys, ever. Platform keys stay in Vault. No production deploy or live mode without the owner.

| # | Change |
|---|---|
| M1 | **Server:** no new routes. `connect`, `refresh` and `disconnect` already check `require_secretary` server-side; the apps call the same routes. |
| M2 | **Server fix:** the account-creation idempotency key was `connect.v2.{club}.{user}`, so a reconnect within Stripe's 24 h idempotency window brought back the account just disconnected. The key now also carries how many times the club has disconnected, so every new connect after a disconnect opens a new account, while a double click still opens one. |
| M3 | **iPhone:** in club admin, when `can_manage` is true: *Connect Stripe* / *Finish setup on Stripe* / *Disconnect* (with a confirm). Connect opens Stripe's page in `SFSafariViewController` (Safari inside the app; no Stripe SDK, the app never sees what is typed); when it closes, or the app comes back to the foreground, the app calls `refresh`. A guard test keeps that Safari view to this one screen. Members keep the read-only status. |
| M4 | **Android:** the same, opening Stripe's page in the system browser (an `ACTION_VIEW` intent, no new dependency), and refreshing on resume. |
| M5 | Return URL stays the website's card-payments page: the app sends no `return_to`, so the server falls back to the brand's own website. No new deep links or return-URL rules. |
| M6 | **Tests:** smoke — member and treasurer get 403 on connect / refresh / disconnect, secretary 200, status `can_manage` false for members; unit test for the reconnect idempotency key; iOS and Android unit tests that the buttons show for the secretary only and per state. |
| M7 | **Rollout:** int for Gully Cricket and Fishers, each tested on its own; then test → acc → prod **only with the owner's approval**. Live mode stays off until the owner says so. |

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
3. Run the website tests in §10.1 for a ticket and a tournament entry fee, on a desktop browser
   and on Safari and Chrome on a phone.
4. Fix anything found, as its own small PR.

**Exit:** every row in §10.1 passes on int, and Stripe shows every webhook delivery as `200`.

## 7. Phase 2 — Website polish (small)

| # | Change |
|---|---|
| 2.1 | Make sure every ticket and entry has a direct web page a player can find from *My tickets* after signing in, so "pay on the website" is easy to follow from a phone. |
| 2.2 | After returning from Stripe, the page re-checks the server and shows "Waiting for confirmation…" for up to 30 s. It never says "paid" from the redirect alone. |
| 2.3 | Playwright tests for 2.1–2.2; strings in `en` and `pa`. |

The old Phase 2 (sending payers back into the app with an `…://pay/return` link) is **dropped**:
nobody pays in the app, so nothing needs to return to it.

## 8. Phase 3 — iPhone (both brands): remove payment, point to the website

| # | Change |
|---|---|
| 3.1 | **Remove** the Pay button and its `payTicket` call from `EventTicketsView.swift`, and the misleading "Payment opened" message. Remove `FishersAPI.payTicket` and the payments-intent client if nothing else uses them. |
| 3.2 | Show the §3.1 "Payment is on the website" note on unpaid tickets and tournament entries. Website host comes from brand config. |
| 3.3 | Re-load tickets and entries when the app returns to the foreground, so a payment made in the browser shows as **Paid ✓** straight away. |
| 3.4 | Club settings: read-only Stripe status with "Manage card payments on the website" (§4.1). |
| 3.5 | A unit or UI test that no screen has a Pay action, and the strings in `en` and `pa`. |

## 9. Phase 4 — Android (both flavours): show status, point to the website

| # | Change |
|---|---|
| 4.1 | Where tickets or tournament entries are shown, show **Paid ✓** or the §3.1 note. No Pay button, no Custom Tab, no checkout. |
| 4.2 | Re-load in `onResume` so a payment made in the browser shows straight away. |
| 4.3 | Club settings: read-only Stripe status (§4.1). |
| 4.4 | Strings in `android/app/src/main/assets/strings/{en,pa}.json`. |

The old Android work (building ticket booking and pay screens, Custom Tabs, a pay-return intent
filter) is **dropped**. If the owner wants ticket booking in the Android app later, that's its
own plan, and it still won't take payment.

Phase 5 is §4 (club's own Stripe). It is built after Phases 1–4 and tested with **test-mode
connected accounts**, which Stripe lets the platform create without real club details.

## 10. Testing

### 10.1 The test checklist (website: desktop, iPhone Safari, Android Chrome)

| # | Case | Card | Expected |
|---|---|---|---|
| T1 | Success | `4242 4242 4242 4242` | Ticket shows **Paid** within a few seconds |
| T2 | Generic decline | `4000 0000 0000 0002` | Stripe shows the error; ticket stays unpaid; can retry |
| T3 | Insufficient funds | `4000 0000 0000 9995` | Same as T2 |
| T4 | 3-D Secure, approved | `4000 0025 0000 3155` | Paid after the bank popup |
| T5 | 3-D Secure, failed | same, press Fail | Unpaid |
| T6 | Payer closes the Stripe page | — | Unpaid; Pay works again; **no second payment** at Stripe |
| T7 | Double click Pay | — | One Checkout session only |
| T8 | Add a guest after starting payment | — | New amount gets a new session; old one never settles the new amount |
| T9 | Refund from the club's Stripe dashboard | — | Payment shows refunded |
| T10 | Fake webhook with no signature | `curl -X POST …/payments/webhook` | `401` |
| T11 | Webhook delayed | — | "Waiting for confirmation", then Paid once it arrives |
| T12 | Platform keys removed (kill switch) | — | Card button gone; bank transfer still works |
| T13 | Apple Pay (iPhone Safari) / Google Pay (Android Chrome), test mode | — | Paid |
| **Apps** | | | |
| T14 | Unpaid ticket and entry in the iPhone and Android apps | — | "Payment is on the website" note; no Pay button anywhere |
| T15 | Pay on the website, then switch back to the app | — | App shows **Paid ✓** without a manual refresh |
| T16 | Old iPhone build (with the broken Pay button) against the new server | — | Nothing breaks; tapping it takes no money |
| **Club's own Stripe** | | | |
| T17 | Secretary connects a new test Stripe account on the website | — | Status goes Not connected → Needs details → Connected; apps show the same status read only |
| T18 | Pay for club A's event | `4242…` | Money in **club A's** Stripe test dashboard, not Gully Cricket's, not club B's |
| T19 | A player or captain (not secretary) tries to connect | — | `403` |
| T20 | Secretary disconnects | — | Card button disappears for that club only; committee notified |
| T21 | Club revokes access from Stripe's side | — | Shows Not connected; card button gone |
| T22 | Webhook signed correctly but for a *different* connected account than the payment | — | Refused and logged |
| T23 | Club hasn't finished Stripe's details (`charges_enabled` false) | — | No card button; secretary sees "Finish setup" |
| T24 | Club not connected at all | — | Behaves as the owner decides in §12 Q1 |

### 10.2 Where tests run

1. **Laptop:** `stripe listen --forward-to localhost:8080/api/v1/payments/webhook`
   (add `--forward-connect-to` for connected-account events) against the local stack, plus the
   Simulator and Android emulator for T14–T16.
2. **Int ring** with test keys, on desktop and phone browsers, plus the TestFlight int build and
   an Android internal-testing build for the app rows.
3. **Prod:** one real £1 ticket for a real connected club, paid on the website and refunded by
   the owner (Phase 6).

Automated: Rust unit tests for every server change; Playwright for the club Payments card and
the pay/return page; the existing payment smoke scripts extended for the connected-account checks.

## 11. Phase 6 — Going live, rollback and scope

### Rollout, in order

1. One PR per phase (website polish, iPhone, Android, club Stripe), each reviewed.
2. Int → test → acc with **test** keys. §10.1 passes on each.
3. Owner finishes Stripe live verification and Connect platform approval. Live keys and the two
   **live** webhook endpoints for `https://www.gullycricket.app/api/v1/payments/webhook` go into
   `kv/gullycricket/prod/config`.
4. Prod deploy. One friendly club connects its real Stripe. The owner buys a £1 ticket on the
   website and refunds it. Check the club's dashboard, the website, the apps and the treasurer's
   view.
5. Release the app versions with the Pay button removed. They don't need to wait for Stripe: the
   iPhone change can ship first, since it only removes a broken button.
6. First two weeks: check Stripe's failed-webhook list daily, and that every Stripe payment has
   a matching paid ticket or entry.
7. Fishers brand: repeat 3–6 with its own platform account, only when the owner wants it.

### Rollback

- **Everything:** remove the platform Stripe keys from the ring's vault path and redeploy. Card
  buttons disappear within one deploy. No app release is ever needed, since the apps take no
  payment.
- **One club:** the secretary (or the owner, in the database) disconnects that club.
- Payments already taken stay in the club's Stripe account and can be refunded from there.

### Out of scope (separate decisions)

- Any payment inside the iPhone or Android apps (owner decision: website only). The secretary's
  Stripe *account setup* in the apps is in scope (§4.6).
- Card payments for club fees, nets, passes and group fees (bank transfer by design today).
- Shop checkout.
- Refunds from inside the website (clubs refund in their own Stripe dashboard).

## 12. Questions for the owner

1. **Clubs that haven't connected Stripe:** what happens when their player clicks Pay?
   - **A (recommended, safest):** no card button. Those clubs stay on bank transfer until they
     connect. Gully Cricket never holds anyone else's money.
   - **B:** money goes to the Gully Cricket account and you pay the club yourself. This means
     holding club money, with more accounting and regulatory work.
2. **Platform fee:** does Gully Cricket take a cut of each payment? If so, how much?
3. **Stripe's own fee** (~1.5% + 20p for UK cards) comes out of the club's money with direct
   charges. Is that fine, or should the website add it to the price the player pays?
4. **Who can connect Stripe:** secretary only (proposed), or treasurer too?
5. **Bank-transfer flows in the apps:** the apps today show bank details for club fees and let a
   player say "I've paid". No money moves through the app, so this plan leaves them alone. Should
   those move to the website too, so the apps have nothing to do with payment at all?
6. **A link to the website in the "pay on the website" note?** Netflix-style is plain text with no
   link (the default in this plan). Because tickets and entry fees are real-world services, Apple
   and Google also allow a button that opens the ticket page in the phone's browser (not inside
   the app). It's easier for players. Plain text, or a button?
7. **Apple Pay and Google Pay** on the website from day one? (Recommended: yes. No code change
   needed with Stripe's hosted page.)
8. **Currency:** GBP only for now?
9. **Stripe account:** a new Gully Cricket platform account in the company's name, separate from
   Fishers?

## 13. Estimate

| Phase | Work | Rough time |
|---|---|---|
| 0 | Stripe platform account, Connect and keys | Owner, ~1 hour (+ live verification days) |
| 1 | Prove server and website on int | ~0.5 day |
| 2 | Website polish | ~0.5 day |
| 3 | iPhone: remove Pay, add the note and status | ~0.5 day |
| 4 | Android: note and status | ~0.5 day |
| 5 | Clubs connect their own Stripe (server, website, read-only status in apps, tests) | ~2.5–3 days |
| 6 | Rollout and prod check | ~0.5 day + store review |
| | **Total** | **~5–6 working days** plus owner steps and store review |
