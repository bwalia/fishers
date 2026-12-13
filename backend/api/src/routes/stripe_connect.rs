//! A club connects its own Stripe account, so card payments for its tickets
//! and entry fees go straight to the club. See
//! `docs/STRIPE_CARD_PAYMENTS_PLAN.md` §4.
//!
//! Only the secretary may connect or disconnect, on the website or in the
//! apps (`docs/STRIPE_CARD_PAYMENTS_PLAN.md` §4.6); every route below checks
//! it here, whatever the screen showed. Other members read the status only.
//!
//! The money is never ours: charges are opened on the club's account. The
//! fraud worth stopping is somebody quietly swapping the club's account for
//! their own, so every connect and disconnect is written to the club's payment
//! audit trail and every officer is told.

use axum::extract::{Path, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use fishers_db::repos::{
    clubs as clubs_repo, stripe_connect as connect_repo, users as users_repo,
};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::rbac::{require_club_member, require_secretary};
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/clubs/{id}/stripe", get(status))
        .route("/clubs/{id}/stripe/connect", post(connect))
        .route("/clubs/{id}/stripe/refresh", post(refresh))
        .route("/clubs/{id}/stripe/disconnect", post(disconnect))
        .route("/me/payments-due", get(payments_due))
}

#[derive(Debug, Default, Deserialize)]
struct ConnectBody {
    /// The website origin the secretary is on — `window.location.origin` —
    /// checked against the ones this deployment serves.
    #[serde(default)]
    return_to: Option<String>,
}

/// What the website and the apps show: connected, needs details, or not.
///
/// Any member may read it. It says whether the club takes cards and the name
/// of the account the money goes to, which is what a member paying would see
/// on Stripe's page anyway.
async fn status(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(club_id): Path<Uuid>,
) -> ApiResult<Json<serde_json::Value>> {
    require_club_member(&state, club_id, auth.user_id).await?;
    let can_manage = require_secretary(&state, club_id, auth.user_id).await.is_ok();
    let club = load(&state, club_id).await?;
    Ok(Json(reply(&state, &club, own_key(&state, club_id).await?.as_ref(), can_manage)))
}

fn reply(
    state: &AppState,
    club: &connect_repo::ClubStripe,
    own: Option<&fishers_db::repos::club_own_key::OwnKey>,
    can_manage: bool,
) -> serde_json::Value {
    let platform_cards = state.stripe.is_configured();
    let own_ok = state.vault.enabled() && own.is_some_and(|k| k.chargeable_account().is_some());
    let connect_ok = platform_cards && club.chargeable_account().is_some();
    json!({
        // How the club takes cards: `own_key` (the default), `connect`, or `none`.
        "mode": if own.is_some_and(|k| k.account_id.is_some()) { "own_key" }
                else if club.stripe_account_id.is_some() { "connect" } else { "none" },
        "own_key": own.map(|k| super::club_stripe_key::own_key_json(state, k, can_manage)),
        "state": club.state(),
        "account_name": club.stripe_account_name,
        "connected_at": club.stripe_connected_at,
        "details_submitted": club.stripe_details_submitted,
        // Whether a member of this club sees a card button right now.
        "cards_enabled": own_ok || connect_ok,
        "platform_cards": platform_cards,
        "can_manage": can_manage,
        // Only the secretary is sent where the club's own dashboard is.
        "dashboard_url": (can_manage && club.stripe_account_id.is_some())
            .then_some("https://dashboard.stripe.com/"),
    })
}

/// Start connecting, or finish a half-done connection. Answers with Stripe's
/// page to send the secretary to.
async fn connect(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(club_id): Path<Uuid>,
    Json(body): Json<ConnectBody>,
) -> ApiResult<Json<serde_json::Value>> {
    require_secretary(&state, club_id, auth.user_id).await?;
    if own_key(&state, club_id).await?.is_some_and(|k| k.account_id.is_some()) {
        return Err(ApiError::conflict(
            "This club takes cards with its own Stripe key. Remove the key first to connect an account instead.",
        )
        .with_code("own_key_in_use"));
    }
    if !state.stripe.is_configured() {
        return Err(ApiError::conflict(
            "Card payments are not switched on for this website yet",
        ));
    }
    let club = load(&state, club_id).await?;

    let account = match club.stripe_account_id.clone() {
        Some(account) => account,
        None => {
            let email = users_repo::find_by_id(&state.pool, auth.user_id)
                .await?
                .and_then(|u| u.email);
            let disconnects = connect_repo::disconnects(&state.pool, club_id).await?;
            let account = state
                .stripe
                .create_connected_account(club_id, auth.user_id, disconnects, email.as_deref())
                .await
                .map_err(|e| ApiError::unavailable(e.to_string()))?;
            if !connect_repo::connect(&state.pool, club_id, &account, auth.user_id).await? {
                return Err(ApiError::conflict(
                    "This club is already connected to a Stripe account. Disconnect it first.",
                ));
            }
            tell_officers(
                &state,
                club_id,
                "stripe_connected",
                "Card payments: Stripe connected",
                "A Stripe account was connected to receive this club's card payments. If this wasn't agreed, disconnect it in the club's payment settings on the website.",
            )
            .await;
            account
        }
    };

    let back = format!(
        "{}/clubs/{club_id}/card-payments",
        super::tournament::return_origin(body.return_to.as_deref())
    );
    let url = state
        .stripe
        .onboarding_link(&account, &format!("{back}?stripe=retry"), &format!("{back}?stripe=return"))
        .await
        .map_err(|e| ApiError::unavailable(e.to_string()))?;
    Ok(Json(json!({ "url": url })))
}

/// Ask Stripe how the account is now. The website calls this when the
/// secretary comes back from Stripe's page, so the status is right before the
/// `account.updated` webhook lands.
async fn refresh(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(club_id): Path<Uuid>,
) -> ApiResult<Json<serde_json::Value>> {
    require_secretary(&state, club_id, auth.user_id).await?;
    let mut club = load(&state, club_id).await?;
    if let (Some(account), true) = (club.stripe_account_id.clone(), state.stripe.is_configured()) {
        let now = state
            .stripe
            .connected_account(&account)
            .await
            .map_err(|e| ApiError::unavailable(e.to_string()))?;
        connect_repo::update_from_stripe(
            &state.pool,
            &now.id,
            now.charges_enabled,
            now.details_submitted,
            now.name.as_deref(),
        )
        .await?;
        club = load(&state, club_id).await?;
    }
    Ok(Json(reply(&state, &club, own_key(&state, club_id).await?.as_ref(), true)))
}

/// Stop taking cards into the club's account. Payments already taken stay in
/// it, and are refunded from the club's own Stripe dashboard.
async fn disconnect(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(club_id): Path<Uuid>,
) -> ApiResult<Json<serde_json::Value>> {
    require_secretary(&state, club_id, auth.user_id).await?;
    if connect_repo::disconnect(&state.pool, club_id, Some(auth.user_id))
        .await?
        .is_some()
    {
        tell_officers(
            &state,
            club_id,
            "stripe_disconnected",
            "Card payments: Stripe disconnected",
            "This club's Stripe account was disconnected. Card payments are off until one is connected again.",
        )
        .await;
    }
    let club = load(&state, club_id).await?;
    Ok(Json(reply(&state, &club, own_key(&state, club_id).await?.as_ref(), true)))
}

/// Tickets and entry fees the caller has to pay, on the website. The apps send
/// people here ("pay from My tickets") rather than taking the money.
async fn payments_due(
    State(state): State<AppState>,
    auth: AuthUser,
) -> ApiResult<Json<serde_json::Value>> {
    let due = connect_repo::payments_due(&state.pool, auth.user_id).await?;
    Ok(Json(json!({ "items": due })))
}

async fn load(state: &AppState, club_id: Uuid) -> ApiResult<connect_repo::ClubStripe> {
    connect_repo::for_club(&state.pool, club_id)
        .await?
        .ok_or_else(|| ApiError::not_found("club not found"))
}

/// Every officer hears about a change to where the club's money goes.
pub(crate) async fn tell_officers(
    state: &AppState,
    club_id: Uuid,
    kind: &str,
    title: &str,
    body: &str,
) {
    let officers = match clubs_repo::officers(&state.pool, club_id).await {
        Ok(officers) => officers,
        Err(error) => {
            tracing::warn!(%error, %club_id, "could not find who to tell about a Stripe change");
            return;
        }
    };
    for officer in officers {
        state
            .notify_text(
                officer,
                kind,
                title,
                body,
                json!({
                    "club_id": club_id,
                    "url": format!("/clubs/{club_id}/card-payments"),
                    "tag": format!("{kind}:{club_id}"),
                }),
            )
            .await;
    }
}

async fn own_key(state: &AppState, club_id: Uuid) -> ApiResult<Option<fishers_db::repos::club_own_key::OwnKey>> {
    Ok(fishers_db::repos::club_own_key::for_club(&state.pool, club_id).await?)
}
