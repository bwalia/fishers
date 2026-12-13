//! Match fees and ticket payments.
//!
//! The webhook is the only unauthenticated route in the API, so it is the only
//! one that must prove who is calling: a signed `Stripe-Signature` header over
//! the exact bytes received. Without it, anyone could mark their own fee paid.

use axum::body::Bytes;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::routing::{get, post};
use axum::{Json, Router};
use fishers_db::repos::{payments as payments_repo, stripe_connect as connect_repo};
use fishers_domain::{CreatePaymentIntentRequest, PaymentIntentResponse, PaymentStatus};
use fishers_payments::WebhookVerification;
use serde::Deserialize;
use tracing::{error, info, warn};
use uuid::Uuid;

use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

/// A club fee is not a house deposit; anything larger is a fat finger.
const MAX_PAYMENT_CENTS: i32 = 100_000;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/payments/config", get(config))
        .route("/payments/intent", post(create_intent))
        .route("/payments/webhook", post(webhook))
        .route("/payments/webhook/clubs/{club_id}", post(club_webhook))
}

/// What the app needs to put a card form on the screen.
///
/// Unauthenticated because it carries nothing private: the publishable key is
/// meant to be read by a browser, and `cards` only says whether this
/// deployment has been configured to take them.
async fn config(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "cards": state.stripe.can_take_cards(),
        "publishable_key": state.stripe.publishable_key,
    }))
}

async fn create_intent(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<CreatePaymentIntentRequest>,
) -> ApiResult<Json<PaymentIntentResponse>> {
    if body.amount_cents <= 0 {
        return Err(ApiError::bad_request("amount_cents must be positive"));
    }
    if body.amount_cents > MAX_PAYMENT_CENTS {
        return Err(ApiError::bad_request("that amount looks like a mistake"));
    }
    if body.event_id.is_none() && body.order_id.is_none() {
        return Err(ApiError::bad_request(
            "a payment must be for a fixture or an order",
        ));
    }

    // Row first, so the intent we create at Stripe can carry our id in its
    // metadata and the webhook always knows what it is settling.
    let payment = payments_repo::create_pending(&state.pool, auth.user_id, &body, None).await?;
    let intent = state
        .stripe
        .create_payment_intent(payment.id, &body)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    payments_repo::attach_intent(&state.pool, payment.id, &intent.intent_id).await?;
    Ok(Json(intent))
}

/// Good if either secret verifies; unconfigured only if neither is set.
fn either(a: WebhookVerification, b: WebhookVerification) -> WebhookVerification {
    match (a, b) {
        (WebhookVerification::Ok, _) | (_, WebhookVerification::Ok) => WebhookVerification::Ok,
        (WebhookVerification::Unconfigured, other) | (other, WebhookVerification::Unconfigured) => other,
        (bad, _) => bad,
    }
}

/// What we read out of a Stripe event. The rest of the payload is ignored.
#[derive(Deserialize)]
struct StripeEvent {
    #[serde(default)]
    id: Option<String>,
    #[serde(rename = "type", default)]
    kind: Option<String>,
    /// The connected account (`acct_…`) the event happened on. Absent for the
    /// platform's own account.
    #[serde(default)]
    account: Option<String>,
    #[serde(default)]
    data: Option<StripeEventData>,
    // The dev-mode shape: `{ "payment_id": …, "status": "succeeded" }`.
    #[serde(default)]
    payment_id: Option<Uuid>,
    #[serde(default)]
    status: Option<String>,
}

#[derive(Deserialize)]
struct StripeEventData {
    #[serde(default)]
    object: Option<StripeObject>,
}

#[derive(Deserialize)]
struct StripeObject {
    #[serde(default)]
    id: Option<String>,
    #[serde(flatten, default)]
    charge: ChargeFields,
    /// On a `checkout.session.*` event `id` is the session (`cs_…`) and this
    /// is the intent it created. On a `payment_intent.*` event `id` is already
    /// the intent and this is absent.
    #[serde(default)]
    payment_intent: Option<String>,
    #[serde(default)]
    metadata: Option<PaymentMetadata>,
}

#[derive(Deserialize)]
struct PaymentMetadata {
    #[serde(default)]
    fishers_payment_id: Option<Uuid>,
}

/// The parts of a `charge.*` object worth keeping. Stripe sends a great deal
/// more; this is what a treasurer reconciling a bank statement needs.
#[derive(Deserialize, Default)]
struct ChargeFields {
    #[serde(default)]
    receipt_url: Option<String>,
    #[serde(default)]
    billing_details: Option<BillingDetails>,
    #[serde(default)]
    payment_method_details: Option<PaymentMethodDetails>,
    #[serde(default)]
    failure_message: Option<String>,
}

#[derive(Deserialize, Default)]
struct BillingDetails {
    #[serde(default)]
    email: Option<String>,
}

#[derive(Deserialize, Default)]
struct PaymentMethodDetails {
    /// How the payer paid: `card`, or `link` when they used details saved with
    /// Stripe's Link. A Link payment carries no `card` at all.
    #[serde(rename = "type", default)]
    kind: Option<String>,
    #[serde(default)]
    card: Option<CardDetails>,
}

#[derive(Deserialize, Default)]
struct CardDetails {
    #[serde(default)]
    brand: Option<String>,
    #[serde(default)]
    last4: Option<String>,
}

async fn webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult<Json<serde_json::Value>> {
    let signature = headers
        .get("stripe-signature")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();

    // Three endpoints can sign: the vault's, for the platform account; the
    // connected-accounts one, for tickets and entry fees paid into a club's
    // own Stripe; and the one the admin page made for the Club plan.
    let now = chrono::Utc::now().timestamp();
    let billing = state.billing.snapshot();
    match either(
        either(
            state.stripe.verify_webhook_signature(&body, signature, now),
            state.stripe.verify_connect_webhook_signature(&body, signature, now),
        ),
        billing.stripe.verify_webhook_signature(&body, signature, now),
    ) {
        WebhookVerification::Ok => {}
        WebhookVerification::Unconfigured => {
            // Refusing here is the whole point: an unconfigured webhook secret
            // used to mean "accept anything from anyone".
            warn!("payment webhook refused — STRIPE_WEBHOOK_SECRET is not set");
            return Err(ApiError::unauthorized(
                "webhooks are not configured on this server",
            ));
        }
        WebhookVerification::BadSignature(reason) => {
            warn!(reason, "payment webhook refused");
            return Err(ApiError::unauthorized("invalid webhook signature"));
        }
    }

    let event: StripeEvent = serde_json::from_slice(&body)
        .map_err(|e| ApiError::bad_request(format!("unreadable webhook body: {e}")))?;

    // A club's Club plan subscription. Handled before the delivery is claimed:
    // applying it twice is harmless (the newest event wins), and if storing it
    // fails Stripe must be left to retry rather than told it is done.
    // A club's own subscriptions on its own account are none of ours.
    if event.account.is_none()
        && event.kind.as_deref().is_some_and(|k| k.starts_with("customer.subscription."))
    {
        let raw: serde_json::Value = serde_json::from_slice(&body)
            .map_err(|e| ApiError::bad_request(format!("unreadable webhook body: {e}")))?;
        let Some(u) = fishers_payments::subscription_update(&raw) else {
            // Somebody else's subscription on the same Stripe account.
            return Ok(Json(serde_json::json!({ "received": true, "acted": false })));
        };
        let applied = fishers_db::repos::plans::record_subscription(
            &state.pool,
            u.club_id,
            &u.customer,
            &u.subscription_id,
            &u.status,
            u.interval.as_deref(),
            u.current_period_end,
            u.cancel_at_period_end,
            u.unit_amount,
            u.currency.as_deref(),
            u.event_created,
        )
        .await?;
        info!(club_id = %u.club_id, status = %u.status, applied, "Club plan subscription updated");
        return Ok(Json(serde_json::json!({ "received": true, "acted": applied })));
    }

    // Claim the delivery before acting on it. Stripe retries until it gets a
    // 2xx, so without this a slow first attempt and its retry both settle the
    // same ticket. A delivery with no id at all — only the dev-mode shape has
    // none — cannot be claimed, and is allowed through as before.
    if let Some(delivery) = event.id.as_deref() {
        match payments_repo::claim_webhook_event(&state.pool, delivery, event.kind.as_deref())
            .await
        {
            Ok(true) => {}
            Ok(false) => {
                info!(delivery, "webhook already processed — acknowledging without acting");
                return Ok(Json(
                    serde_json::json!({ "received": true, "acted": false, "duplicate": true }),
                ));
            }
            // A failure here must not make Stripe give up on the delivery.
            Err(error) => warn!(%error, delivery, "could not record a webhook delivery"),
        }
    }

    // A club's connected account changed, or the club took our access away.
    if event.kind.as_deref().is_some_and(|k| k.starts_with("account.")) {
        let raw: serde_json::Value = serde_json::from_slice(&body)
            .map_err(|e| ApiError::bad_request(format!("unreadable webhook body: {e}")))?;
        return account_changed(&state, &raw).await;
    }

    // Either shape can name the payment: our own metadata, or the intent id.
    let payment_id = event.payment_id.or_else(|| {
        event
            .data
            .as_ref()
            .and_then(|d| d.object.as_ref())
            .and_then(|o| o.metadata.as_ref())
            .and_then(|m| m.fishers_payment_id)
    });
    // The intent, wherever this event carries it.
    let object = event.data.as_ref().and_then(|d| d.object.as_ref());
    let intent_id = object
        .and_then(|o| o.payment_intent.clone())
        .or_else(|| object.and_then(|o| o.id.clone()))
        .filter(|id| id.starts_with("pi_"));

    // Money for club A must only ever be settled by club A's account. Every
    // payment records the account it was opened on; an event from any other
    // account, or from the platform for a club's payment, is refused. Without
    // this, a correctly signed event from somebody else's connected account
    // could mark a ticket paid.
    if payment_id.is_some() || intent_id.is_some() {
        if let Some(recorded) =
            connect_repo::account_of_payment(&state.pool, payment_id, intent_id.as_deref()).await?
        {
            if recorded != event.account {
                error!(
                    event_id = ?event.id,
                    from = ?event.account,
                    expected = ?recorded,
                    "refused a payment event from the wrong Stripe account"
                );
                return Ok(Json(serde_json::json!({
                    "received": true, "acted": false, "refused": "wrong_account"
                })));
            }
        }
    }

    apply_payment_event(&state, &event).await
}

/// Act on a payment event whose source has already been checked: record what
/// a charge was, or move the payment (and the ticket or entry it is for) on.
/// Shared by the platform's endpoint and each club's own.
async fn apply_payment_event(
    state: &AppState,
    event: &StripeEvent,
) -> ApiResult<Json<serde_json::Value>> {
    let payment_id = event.payment_id.or_else(|| {
        event
            .data
            .as_ref()
            .and_then(|d| d.object.as_ref())
            .and_then(|o| o.metadata.as_ref())
            .and_then(|m| m.fishers_payment_id)
    });
    let object = event.data.as_ref().and_then(|d| d.object.as_ref());
    let intent_id = object
        .and_then(|o| o.payment_intent.clone())
        .or_else(|| object.and_then(|o| o.id.clone()))
        .filter(|id| id.starts_with("pi_"));

    // A charge carries what the payment actually was — the receipt, the card,
    // the payer's email — and no status we act on. Recorded and done with.
    if matches!(event.kind.as_deref(), Some("charge.succeeded" | "charge.updated" | "charge.failed")) {
        if let Some(id) = payment_id {
            let detail = charge_detail(object);
            if let Err(error) = payments_repo::record_charge_detail(&state.pool, id, &detail).await {
                warn!(%error, "could not record what a payment was");
            }
        }
        return Ok(Json(
            serde_json::json!({ "received": true, "acted": true, "recorded": "charge" }),
        ));
    }

    let status = match event.kind.as_deref().or(event.status.as_deref()) {
        // A hosted checkout settles on the session as well as the intent, and
        // whichever lands first is the one that counts — the delivery table
        // stops the second one acting twice.
        Some("checkout.session.completed") | Some("checkout.session.async_payment_succeeded")
        | Some("payment_intent.succeeded") | Some("succeeded") => PaymentStatus::Succeeded,
        Some("checkout.session.expired") => PaymentStatus::Cancelled,
        Some("checkout.session.async_payment_failed") => PaymentStatus::Failed,
        Some("payment_intent.payment_failed") | Some("failed") => PaymentStatus::Failed,
        Some("charge.refunded") | Some("refunded") => PaymentStatus::Refunded,
        Some("payment_intent.canceled") | Some("cancelled") => PaymentStatus::Cancelled,
        other => {
            info!(?other, "ignoring webhook event we do not act on");
            return Ok(Json(serde_json::json!({ "received": true, "acted": false })));
        }
    };

    let updated = match (payment_id, intent_id.as_deref()) {
        (Some(id), _) => payments_repo::mark_status(&state.pool, id, status).await.ok(),
        (None, Some(intent)) => payments_repo::mark_status_by_intent(&state.pool, intent, status)
            .await
            .ok()
            .flatten(),
        (None, None) => None,
    };

    let Some(payment) = updated else {
        error!(event_id = ?event.id, "webhook names no payment we know about");
        return Ok(Json(serde_json::json!({ "received": true, "acted": false })));
    };

    if let Some(delivery) = event.id.as_deref() {
        if let Err(error) =
            payments_repo::link_webhook_event(&state.pool, delivery, payment.id).await
        {
            warn!(%error, delivery, "could not link a webhook delivery to its payment");
        }
    }

    // A hosted checkout settles by metadata, so the intent id is learnt here
    // rather than at creation. Recorded so a payment in our database can be
    // found in Stripe's dashboard, and the other way about.
    if let Some(intent) = intent_id.as_deref() {
        if payment.stripe_payment_intent_id.as_deref() != Some(intent) {
            if let Err(error) =
                payments_repo::attach_intent(&state.pool, payment.id, intent).await
            {
                warn!(%error, "could not record the Stripe intent against a payment");
            }
        }
    }

    // A succeeded payment settles whatever it was for, in the same breath. A
    // payment is for one of them, so the other is a no-op rather than a
    // branch nobody maintains.
    if status == PaymentStatus::Succeeded {
        if let Err(error) = payments_repo::mark_settled(&state.pool, payment.id).await {
            warn!(%error, "could not stamp when a payment settled");
        }
        if let Err(error) = payments_repo::settle_ticket_for_payment(&state.pool, payment.id).await
        {
            error!(%error, "could not settle the ticket for a paid payment");
        }
        if let Err(error) = payments_repo::settle_entry_for_payment(&state.pool, payment.id).await {
            error!(%error, "could not settle the tournament entry for a paid payment");
        }
    }

    Ok(Json(
        serde_json::json!({ "received": true, "acted": true, "payment_id": payment.id }),
    ))
}

/// What a `charge.*` event says the payment was.
fn charge_detail(object: Option<&StripeObject>) -> payments_repo::ChargeDetail<'_> {
    let c = object.map(|o| &o.charge);
    payments_repo::ChargeDetail {
        receipt_url: c.and_then(|c| c.receipt_url.as_deref()),
        payer_email: c
            .and_then(|c| c.billing_details.as_ref())
            .and_then(|b| b.email.as_deref()),
        // The card's brand, or failing a card, how they paid (`link`),
        // so a treasurer can still tell what the payment was.
        card_brand: c.and_then(|c| c.payment_method_details.as_ref()).and_then(|d| {
            d.card
                .as_ref()
                .and_then(|card| card.brand.as_deref())
                .or(d.kind.as_deref())
        }),
        card_last4: c
            .and_then(|c| c.payment_method_details.as_ref())
            .and_then(|d| d.card.as_ref())
            .and_then(|card| card.last4.as_deref()),
        failure_reason: c.and_then(|c| c.failure_message.as_deref()),
    }
}

/// `account.updated` keeps a club's flags in step with Stripe;
/// `account.application.deauthorized` means the club revoked our access from
/// Stripe's side, so its card button goes and the committee is told.
async fn account_changed(
    state: &AppState,
    raw: &serde_json::Value,
) -> ApiResult<Json<serde_json::Value>> {
    use fishers_payments::ConnectedAccountChange;
    let Some(change) = fishers_payments::connect::account_change(raw) else {
        return Ok(Json(serde_json::json!({ "received": true, "acted": false })));
    };
    match change {
        ConnectedAccountChange::Updated(a) => {
            let club = connect_repo::update_from_stripe(
                &state.pool,
                &a.id,
                a.charges_enabled,
                a.details_submitted,
                a.name.as_deref(),
            )
            .await?;
            info!(account = %a.id, ?club, charges = a.charges_enabled, "connected account updated");
            Ok(Json(serde_json::json!({ "received": true, "acted": club.is_some() })))
        }
        ConnectedAccountChange::Deauthorized { account } => {
            let Some(club) = connect_repo::club_for_account(&state.pool, &account).await? else {
                return Ok(Json(serde_json::json!({ "received": true, "acted": false })));
            };
            connect_repo::disconnect(&state.pool, club.club_id, None).await?;
            warn!(%account, club_id = %club.club_id, "club disconnected its Stripe account from Stripe's side");
            super::stripe_connect::tell_officers(
                state,
                club.club_id,
                "stripe_disconnected",
                "Card payments: Stripe disconnected",
                "This club's Stripe account was disconnected from Stripe. Card payments are off until one is connected again on the website.",
            )
            .await;
            Ok(Json(serde_json::json!({ "received": true, "acted": true })))
        }
    }
}

/// A club's own webhook endpoint, made with its own key when the secretary
/// saved it (`docs/CLUB_OWN_STRIPE_KEY_PLAN.md` §4.4).
///
/// Checked with **that club's** signing secret, from Vault, and it settles
/// only payments opened on that club's own account by its own key. A
/// correctly signed event from club A's endpoint can never touch a payment
/// of club B's, nor one taken through Connect or the platform.
async fn club_webhook(
    State(state): State<AppState>,
    axum::extract::Path(club_id): axum::extract::Path<Uuid>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult<Json<serde_json::Value>> {
    use fishers_db::repos::club_own_key as keys_repo;
    let refused = || ApiError::unauthorized("invalid webhook signature");
    let signature = headers
        .get("stripe-signature")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    if !state.vault.enabled() {
        return Err(refused());
    }
    let Some(own) = keys_repo::for_club(&state.pool, club_id).await? else {
        return Err(refused());
    };
    let Some(account) = own.account_id.clone() else {
        // No key any more: whatever this is, it is not ours to act on.
        return Err(refused());
    };
    let secret = state
        .vault
        .read(club_id, &own.fingerprint())
        .await
        .map_err(|e| {
            // Stripe retries: a Vault blip must not lose the event.
            warn!(%club_id, error = %e, "Vault unreadable for a club webhook");
            ApiError::unavailable("try again")
        })?
        .ok_or_else(refused)?;
    let now = chrono::Utc::now().timestamp();
    match fishers_payments::verify_signature(Some(secret.webhook_secret.expose()), &body, signature, now) {
        WebhookVerification::Ok => {}
        _ => {
            warn!(%club_id, "club webhook refused: bad signature");
            return Err(refused());
        }
    }

    let event: StripeEvent = serde_json::from_slice(&body)
        .map_err(|e| ApiError::bad_request(format!("unreadable webhook body: {e}")))?;
    if event.account.is_some() {
        // A club's own endpoint sees only its own account's events.
        return Ok(Json(serde_json::json!({ "received": true, "acted": false })));
    }

    if let Some(delivery) = event.id.as_deref() {
        let claim = format!("club:{club_id}:{delivery}");
        match payments_repo::claim_webhook_event(&state.pool, &claim, event.kind.as_deref()).await {
            Ok(true) => {}
            Ok(false) => {
                return Ok(Json(
                    serde_json::json!({ "received": true, "acted": false, "duplicate": true }),
                ))
            }
            Err(error) => warn!(%error, "could not record a club webhook delivery"),
        }
    }

    let object = event.data.as_ref().and_then(|d| d.object.as_ref());
    let payment_id = event
        .payment_id
        .or_else(|| object.and_then(|o| o.metadata.as_ref()).and_then(|m| m.fishers_payment_id));
    let intent_id = object
        .and_then(|o| o.payment_intent.clone())
        .or_else(|| object.and_then(|o| o.id.clone()))
        .filter(|id| id.starts_with("pi_"));
    if payment_id.is_none() && intent_id.is_none() {
        // The key-check session, a dispute (Phase 2), or a sale the club made
        // some other way on its own account: none of ours.
        return Ok(Json(serde_json::json!({ "received": true, "acted": false })));
    }
    match keys_repo::route_of_payment(&state.pool, payment_id, intent_id.as_deref()).await? {
        Some((Some(recorded), Some(route))) if recorded == account && route == "own_key" => {}
        Some(_) => {
            error!(%club_id, event_id = ?event.id, "refused a club webhook event for a payment that isn't this club's own-key payment");
            return Ok(Json(serde_json::json!({
                "received": true, "acted": false, "refused": "wrong_account"
            })));
        }
        None => return Ok(Json(serde_json::json!({ "received": true, "acted": false }))),
    }
    apply_payment_event(&state, &event).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object(charge: serde_json::Value) -> StripeObject {
        serde_json::from_value(charge).expect("a charge object")
    }

    #[test]
    fn a_card_payment_keeps_its_brand_and_last_four() {
        let o = object(serde_json::json!({
            "id": "ch_1",
            "receipt_url": "https://pay.stripe.com/receipts/x",
            "billing_details": { "email": "payer@example.com" },
            "payment_method_details": { "type": "card", "card": { "brand": "visa", "last4": "4242" } }
        }));
        let d = charge_detail(Some(&o));
        assert_eq!(d.card_brand, Some("visa"));
        assert_eq!(d.card_last4, Some("4242"));
        assert_eq!(d.payer_email, Some("payer@example.com"));
        assert_eq!(d.receipt_url, Some("https://pay.stripe.com/receipts/x"));
    }

    // The shape Stripe sent for the first card payment on INT: paid with
    // details saved in Link, so there is no `card` to read.
    #[test]
    fn a_link_payment_is_recorded_as_link() {
        let o = object(serde_json::json!({
            "id": "ch_2",
            "payment_method_details": { "type": "link", "link": {} }
        }));
        let d = charge_detail(Some(&o));
        assert_eq!(d.card_brand, Some("link"));
        assert_eq!(d.card_last4, None);
    }

    #[test]
    fn a_wallet_card_still_reads_as_the_card() {
        let o = object(serde_json::json!({
            "id": "ch_3",
            "payment_method_details": {
                "type": "card",
                "card": { "brand": "mastercard", "last4": "4444", "wallet": { "type": "apple_pay" } }
            }
        }));
        let d = charge_detail(Some(&o));
        assert_eq!(d.card_brand, Some("mastercard"));
        assert_eq!(d.card_last4, Some("4444"));
    }

    #[test]
    fn no_charge_records_nothing() {
        let d = charge_detail(None);
        assert_eq!(d.card_brand, None);
        assert_eq!(d.receipt_url, None);
    }
}
