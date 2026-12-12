//! A club's own restricted Stripe key: the default way a club takes cards.
//! See `docs/CLUB_OWN_STRIPE_KEY_PLAN.md` §4.2.
//!
//! Only the secretary may add, replace or remove it, and only having just
//! re-authenticated (`X-Step-Up`, see `step_up.rs`); both are checked here,
//! whatever a screen showed. The key is checked with Stripe, stored in Vault
//! at the club's own path, and never written to the database, sent back in a
//! reply, or logged. Every change goes to the club's payment audit trail and
//! every officer is told.

use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::routing::put;
use axum::{Json, Router};
use fishers_db::repos::club_own_key as keys_repo;
use fishers_payments::own_key::{self, KeyMode};
use serde::Deserialize;
use serde_json::json;
use tracing::{info, warn};
use uuid::Uuid;

use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::rbac::require_secretary;
use crate::services::vault::ClubSecret;
use crate::state::AppState;

const MAX_SAVES_PER_HOUR: i64 = 5;

pub fn router() -> Router<AppState> {
    Router::new().route("/clubs/{id}/stripe/key", put(save).delete(remove))
}

/// No `Debug`: the key must not be printable even by accident.
#[derive(Deserialize)]
struct SaveBody {
    restricted_key: String,
}

/// Which keys this ring takes. Test keys unless the deployment says live —
/// and only production may (owner: no live keys without separate approval).
pub(crate) fn ring_mode() -> KeyMode {
    match std::env::var("STRIPE_CLUB_KEY_MODE").as_deref().map(str::trim) {
        Ok("live") => KeyMode::Live,
        _ => KeyMode::Test,
    }
}

/// Where Stripe sends a club's own events: this API, on the public web host.
pub(crate) fn webhook_url(club_id: Uuid) -> String {
    let base = std::env::var("STRIPE_CLUB_WEBHOOK_BASE")
        .ok()
        .map(|b| b.trim().trim_end_matches('/').to_string())
        .filter(|b| !b.is_empty())
        .unwrap_or_else(|| format!("{}/api/v1", super::scoreboard_share::public_web_base()));
    format!("{base}/payments/webhook/clubs/{club_id}")
}

fn unavailable() -> ApiError {
    ApiError::unavailable("Using the club's own Stripe key isn't available on this site yet.")
        .with_code("own_key_unavailable")
}

fn refused_by_stripe(e: &own_key::StripeRefused, step: &str) -> ApiError {
    let message = if e.key_is_broken() {
        format!(
            "Stripe didn't accept this key for {step}. Check it has the permissions listed and hasn't been deleted."
        )
    } else if e.status == 0 {
        "We couldn't reach Stripe. Try again in a minute.".to_string()
    } else {
        format!("Stripe refused {step}: {}", e.message)
    };
    ApiError::bad_request(message).with_code("stripe_refused_key")
}

async fn save(
    State(state): State<AppState>,
    auth: AuthUser,
    headers: HeaderMap,
    Path(club_id): Path<Uuid>,
    Json(body): Json<SaveBody>,
) -> ApiResult<Json<serde_json::Value>> {
    require_secretary(&state, club_id, auth.user_id).await?;
    super::step_up::require(&state, &headers, auth.user_id)?;
    // Parsed before anything else is looked at, so the raw string goes no further.
    let key = own_key::parse_key(&body.restricted_key, ring_mode())
        .map_err(|r| ApiError::bad_request(r.message()).with_code(r.code()))?;
    drop(body);
    if !state.vault.enabled() {
        return Err(unavailable());
    }
    if keys_repo::saves_this_hour(&state.pool, club_id).await? >= MAX_SAVES_PER_HOUR {
        return Err(ApiError::too_many("Too many keys saved this hour. Try again later."));
    }
    let current = keys_repo::for_club(&state.pool, club_id)
        .await?
        .ok_or_else(|| ApiError::not_found("club not found"))?;
    if current.connect_account_id.is_some() {
        return Err(ApiError::conflict(
            "This club takes cards through a connected Stripe account. Disconnect it first, then add the club's own key.",
        )
        .with_code("connect_in_use"));
    }

    // 1. Whose account is it, and is it free?
    let account = state
        .stripe
        .own_account(&key)
        .await
        .map_err(|e| refused_by_stripe(&e, "reading the account"))?;
    if keys_repo::account_taken_elsewhere(&state.pool, &account.id, club_id).await? {
        return Err(ApiError::conflict(
            "That Stripe account already takes another club's payments here. Each club needs its own.",
        )
        .with_code("account_in_use"));
    }
    // 2. Can it open a checkout? (Opened and expired at once; nothing charged.)
    let back = format!("{}/clubs/{club_id}", super::scoreboard_share::public_web_base());
    state
        .stripe
        .own_checkout_check(&key, &back)
        .await
        .map_err(|e| refused_by_stripe(&e, "opening a checkout"))?;
    // 3. Its own webhook endpoint, back to this server.
    let webhook = state
        .stripe
        .own_webhook_create(&key, &webhook_url(club_id), club_id, "Club card payments")
        .await
        .map_err(|e| refused_by_stripe(&e, "making a webhook"))?;

    // The key being replaced, so its webhook can be taken away once the new
    // one is safely stored.
    let previous = match current.account_id {
        Some(_) => state.vault.read(club_id, &current.fingerprint()).await.ok().flatten(),
        None => None,
    };

    let secret = ClubSecret {
        key: key.clone(),
        webhook_secret: webhook.secret,
        webhook_endpoint_id: webhook.id.clone(),
    };
    if let Err(error) = state.vault.write(club_id, &secret, auth.user_id).await {
        warn!(%club_id, %error, "could not store a club's Stripe key in Vault");
        let _ = state.stripe.own_webhook_delete(&key, &webhook.id).await;
        return Err(ApiError::unavailable(
            "We couldn't store the key securely. Nothing was changed; try again in a minute.",
        ));
    }
    let saved = match keys_repo::save(
        &state.pool,
        club_id,
        &account.id,
        account.name.as_deref(),
        &key.last4(),
        key.livemode(),
        auth.user_id,
    )
    .await
    {
        Ok(saved) => saved,
        Err(error) => {
            // Vault has a key the database doesn't know of: take it back out.
            warn!(%club_id, %error, "could not record a club's Stripe key; removing it from Vault");
            let _ = state.vault.delete(club_id).await;
            let _ = state.stripe.own_webhook_delete(&key, &webhook.id).await;
            if let Some(prev) = &previous {
                // Put the previous key back as it was.
                let _ = state.vault.write(club_id, prev, auth.user_id).await;
            }
            return Err(ApiError::internal("could not save the key"));
        }
    };
    if let Some(prev) = previous {
        if prev.webhook_endpoint_id != webhook.id {
            if let Err(e) = state.stripe.own_webhook_delete(&prev.key, &prev.webhook_endpoint_id).await {
                info!(%club_id, error = %e, "the replaced key's webhook could not be removed");
            }
        }
    }
    info!(%club_id, account = %account.id, key = ?key, "a club's own Stripe key was saved");
    super::stripe_connect::tell_officers(
        &state,
        club_id,
        "stripe_key_set",
        "Card payments: club Stripe key changed",
        "A Stripe key was added to take this club's card payments. If this wasn't agreed, remove it in the club's payment settings.",
    )
    .await;
    Ok(Json(own_key_json(&state, &saved, true)))
}

async fn remove(
    State(state): State<AppState>,
    auth: AuthUser,
    headers: HeaderMap,
    Path(club_id): Path<Uuid>,
) -> ApiResult<Json<serde_json::Value>> {
    require_secretary(&state, club_id, auth.user_id).await?;
    super::step_up::require(&state, &headers, auth.user_id)?;
    let current = keys_repo::for_club(&state.pool, club_id)
        .await?
        .ok_or_else(|| ApiError::not_found("club not found"))?;
    if current.account_id.is_none() {
        return Err(ApiError::conflict("This club has no Stripe key to remove."));
    }
    if state.vault.enabled() {
        if let Ok(Some(secret)) = state.vault.read(club_id, &current.fingerprint()).await {
            if let Err(e) = state.stripe.own_webhook_delete(&secret.key, &secret.webhook_endpoint_id).await {
                info!(%club_id, error = %e, "the removed key's webhook could not be removed");
            }
        }
        state.vault.delete(club_id).await.map_err(|error| {
            warn!(%club_id, %error, "could not delete a club's Stripe key from Vault");
            ApiError::unavailable("We couldn't remove the key from secure storage. Try again in a minute.")
        })?;
    }
    keys_repo::remove(&state.pool, club_id, Some(auth.user_id)).await?;
    super::stripe_connect::tell_officers(
        &state,
        club_id,
        "stripe_key_removed",
        "Card payments: club Stripe key removed",
        "The club's Stripe key was removed. Card payments are off until a key is added or a Stripe account is connected.",
    )
    .await;
    let after = keys_repo::for_club(&state.pool, club_id)
        .await?
        .ok_or_else(|| ApiError::not_found("club not found"))?;
    Ok(Json(own_key_json(&state, &after, true)))
}

/// The own-key part of the club's payment status. Never the key: its last
/// four characters, and only to the secretary.
pub(crate) fn own_key_json(state: &AppState, k: &keys_repo::OwnKey, can_manage: bool) -> serde_json::Value {
    json!({
        "available": state.vault.enabled(),
        "state": k.state(),
        "account_name": k.account_name,
        "key_hint": (can_manage && k.last4.is_some()).then(|| format!(
            "rk_{}_…{}",
            if k.livemode == Some(true) { "live" } else { "test" },
            k.last4.as_deref().unwrap_or("")
        )),
        "verified_at": k.verified_at,
        "takes": match ring_mode() { KeyMode::Test => "rk_test_", KeyMode::Live => "rk_live_" },
    })
}

/// The club's own key, ready to charge with, or `None` if it has none that
/// works here. A key missing from Vault is treated as broken.
pub(crate) async fn chargeable(
    state: &AppState,
    club_id: Uuid,
) -> ApiResult<Option<(String, std::sync::Arc<ClubSecret>)>> {
    if !state.vault.enabled() {
        return Ok(None);
    }
    let Some(k) = keys_repo::for_club(&state.pool, club_id).await? else {
        return Ok(None);
    };
    let Some(account) = k.chargeable_account().map(str::to_string) else {
        return Ok(None);
    };
    match state.vault.read(club_id, &k.fingerprint()).await {
        Ok(Some(secret)) => Ok(Some((account, secret))),
        Ok(None) => {
            warn!(%club_id, "the database names a club key that Vault doesn't hold");
            key_broke(state, club_id).await;
            Ok(None)
        }
        Err(error) => {
            warn!(%club_id, %error, "Vault could not be read for a club's key");
            Err(ApiError::unavailable("Card payments are briefly unavailable. Try again in a minute."))
        }
    }
}

/// Stripe refused the key (or it has gone): cards stop, and the committee is
/// told once.
pub(crate) async fn key_broke(state: &AppState, club_id: Uuid) {
    state.vault.forget(club_id).await;
    match keys_repo::mark_invalid(&state.pool, club_id).await {
        Ok(true) => {
            super::stripe_connect::tell_officers(
                state,
                club_id,
                "stripe_key_invalid",
                "Card payments: the club's Stripe key stopped working",
                "Stripe no longer accepts the club's key — it may have been deleted, rolled or had permissions removed. Card payments are off until the secretary adds a new key.",
            )
            .await;
        }
        Ok(false) => {}
        Err(error) => warn!(%club_id, %error, "could not mark a club's Stripe key invalid"),
    }
}
