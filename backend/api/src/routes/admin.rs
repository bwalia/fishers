//! The whole system, for whoever runs it.
//!
//! Gated by `require_platform_admin`, which reads `PLATFORM_ADMIN_EMAILS` and
//! insists the address is verified. Refusal is a 404, not a 403: a 403 tells
//! somebody probing that the panel exists and that this account is not on the
//! list. Neither fact is worth anything to a person who should not be here.
//!
//! One brand's deployment is one system. Each has its own database, so there
//! is nothing here that could show another brand's users even by mistake.

use axum::extract::{Path, Query, State};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use fishers_db::repos::admin as admin_repo;
use fishers_domain::{AdminOverview, AdminUserDetail, AdminUserPage};
use serde::Deserialize;
use uuid::Uuid;

use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::rbac::require_platform_admin;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/admin/overview", get(overview))
        .route("/admin/plans", get(plans))
        .route("/admin/billing", get(billing).put(save_billing))
        .route("/admin/billing/codes", get(promo_codes).post(add_promo_code))
        .route("/admin/billing/codes/{id}", delete(end_promo_code))
        .route("/admin/plan-transfers/{id}/received", post(transfer_received))
        .route("/admin/plan-transfers/{id}/not-received", post(transfer_not_received))
        .route("/admin/users", get(users))
        .route("/admin/users/{id}", get(user))
        .route("/admin/clubs", get(clubs))
        .route("/admin/clubs/{id}/delete", post(delete_club))
        .route("/admin/users/{id}/delete", post(delete_user))
        .route("/admin/fixtures", get(fixtures))
}

async fn overview(
    State(state): State<AppState>,
    auth: AuthUser,
) -> ApiResult<Json<AdminOverview>> {
    require_platform_admin(&state, auth.user_id).await?;
    Ok(Json(admin_repo::overview(&state.pool).await?))
}

/// The Club plan across every club: who is free, paying, behind or lapsed,
/// and what it brings in a month at list price.
async fn plans(
    State(state): State<AppState>,
    auth: AuthUser,
) -> ApiResult<Json<serde_json::Value>> {
    require_platform_admin(&state, auth.user_id).await?;
    use fishers_db::repos::plans as plans_repo;
    Ok(Json(serde_json::json!({
        "for_sale": state.billing.snapshot().on_sale(),
        "clubs": plans_repo::stats(&state.pool).await?,
        "monthly_revenue": plans_repo::monthly_revenue(&state.pool).await?,
    })))
}

#[derive(Debug, Deserialize)]
struct Search {
    /// Absent shows the whole table, which is the view somebody wants when
    /// they are not looking for anybody in particular. One character is
    /// rejected: it matches most of the table and is never what was meant.
    q: Option<String>,
    sort: Option<String>,
    page: Option<i64>,
    per_page: Option<i64>,
}

async fn users(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(search): Query<Search>,
) -> ApiResult<Json<AdminUserPage>> {
    require_platform_admin(&state, auth.user_id).await?;
    let query = search.q.unwrap_or_default();
    let query = query.trim();
    if !query.is_empty() && query.chars().count() < 2 {
        return Err(ApiError::bad_request(
            "search for at least two characters — a name, an email or a number",
        ));
    }
    Ok(Json(
        admin_repo::users_page(
            &state.pool,
            (!query.is_empty()).then_some(query),
            search.sort.as_deref().unwrap_or("newest"),
            search.page.unwrap_or(1),
            search.per_page.unwrap_or(50),
        )
        .await?,
    ))
}

#[derive(Debug, Deserialize)]
struct ClubSearch {
    q: Option<String>,
}

/// Every club, for an admin to open and run as its secretary would.
async fn clubs(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(search): Query<ClubSearch>,
) -> ApiResult<Json<Vec<admin_repo::AdminClubRow>>> {
    require_platform_admin(&state, auth.user_id).await?;
    let q = search.q.as_deref().map(str::trim).filter(|q| !q.is_empty());
    Ok(Json(admin_repo::clubs_list(&state.pool, q).await?))
}

#[derive(Debug, Deserialize)]
struct ConfirmName {
    /// The club's name, typed again. A POST with an id alone is one wrong
    /// click away from the wrong club; the name is the check a person makes.
    confirm_name: String,
}

/// Delete a club and everything in it. Permanent.
async fn delete_club(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Uuid>,
    Json(body): Json<ConfirmName>,
) -> ApiResult<axum::http::StatusCode> {
    require_platform_admin(&state, auth.user_id).await?;
    let club = fishers_db::repos::clubs::get_club(&state.pool, id)
        .await?
        .ok_or_else(|| ApiError::not_found("no such club"))?;
    if body.confirm_name.trim() != club.name.trim() {
        return Err(ApiError::bad_request("Type the club's name exactly to delete it"));
    }
    if fishers_db::repos::clubs::club_delete_blocker(&state.pool, id).await?.is_some() {
        return Err(ApiError::conflict(
            "This club is paying for the Club plan through Stripe. Cancel the subscription in Stripe first, then delete the club.",
        ));
    }
    fishers_db::repos::clubs::delete_club(&state.pool, id).await?;
    tracing::warn!(club_id = %id, admin = %auth.user_id, "platform admin deleted a club");
    Ok(axum::http::StatusCode::NO_CONTENT)
}

/// Delete somebody's account, the way they would delete it themselves: who
/// they are is wiped and every session ends, and the matches they played
/// keep their shape with "Deleted member" in their place.
async fn delete_user(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<axum::http::StatusCode> {
    require_platform_admin(&state, auth.user_id).await?;
    if id == auth.user_id {
        return Err(ApiError::bad_request(
            "That's your own account. Delete it from your profile instead.",
        ));
    }
    if !fishers_db::repos::users::delete_account(&state.pool, id).await? {
        return Err(ApiError::not_found("no such person, or already deleted"));
    }
    tracing::warn!(user_id = %id, admin = %auth.user_id, "platform admin deleted an account");
    Ok(axum::http::StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
struct FixtureWhen {
    /// `live`, `upcoming` (the default) or `recent`.
    when: Option<String>,
}

/// Fixtures across every club: what is being played now, what is coming up,
/// what has just been played.
async fn fixtures(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(w): Query<FixtureWhen>,
) -> ApiResult<Json<Vec<admin_repo::AdminFixtureRow>>> {
    require_platform_admin(&state, auth.user_id).await?;
    let when = w.when.as_deref().unwrap_or("upcoming");
    Ok(Json(admin_repo::fixtures_list(&state.pool, when).await?))
}

/// Everything held about one person, in one response.
async fn user(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<AdminUserDetail>> {
    require_platform_admin(&state, auth.user_id).await?;
    admin_repo::user_detail(&state.pool, id)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("no such person"))
}

/// How the Club plan is paid for, as the admin page shows it. Never the key:
/// only its first and last few characters.
async fn billing(State(state): State<AppState>, auth: AuthUser) -> ApiResult<Json<serde_json::Value>> {
    require_platform_admin(&state, auth.user_id).await?;
    Ok(Json(billing_view(&state).await?))
}

async fn billing_view(state: &AppState) -> ApiResult<serde_json::Value> {
    use fishers_db::repos::plans as plans_repo;
    let b = state.billing.snapshot();
    let s = &b.settings;
    let connected = s.key_hint.is_some();
    Ok(serde_json::json!({
        "currency": if s.currency.is_empty() { "gbp" } else { s.currency.as_str() },
        "month_amount": s.price_month_amount,
        "year_amount": s.price_year_amount,
        "stripe": connected.then(|| serde_json::json!({
            "key_hint": s.key_hint,
            "account_name": s.account_name,
            "livemode": s.livemode,
            "charges_enabled": s.charges_enabled,
            // Whether the saved key still opens: it won't after JWT_SECRET
            // rotates with no PAYOUT_DETAILS_KEY, and then it's asked for again.
            "key_usable": b.key_opens,
            "prices": s.price_month_id.is_some() || s.price_year_id.is_some(),
            "billing_page": s.portal_configuration_id.is_some(),
            "webhook": s.webhook_endpoint_id.is_some(),
        })),
        // Set up in the server's own settings rather than here.
        "vault": !connected && state.stripe.sells_club_plan(),
        "problem": s.problem,
        "bank": s.bank_account_name.as_ref().map(|name| serde_json::json!({
            "account_name": name,
            "sort_code": s.bank_sort_code,
            "account_number": s.bank_account_number,
        })),
        "cards": b.stripe.sells_club_plan(),
        "transfer": b.transfer().is_some(),
        "for_sale": b.on_sale(),
        "transfers": plans_repo::pending_transfers(&state.pool).await?,
    }))
}

async fn save_billing(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<crate::services::billing::SaveBilling>,
) -> ApiResult<Json<serde_json::Value>> {
    use crate::services::billing::{save, SaveError};
    require_platform_admin(&state, auth.user_id).await?;
    let web = super::scoreboard_share::public_web_base();
    match save(&state, body, &state.email.brand.name, &web).await {
        Ok(_) => Ok(Json(billing_view(&state).await?)),
        Err(SaveError::Refused(why)) => Err(ApiError::bad_request(why)),
        Err(SaveError::Db(e)) => Err(e.into()),
    }
}

/// The Club plan's Stripe set-up, for the promotion-code calls.
fn stripe_key(state: &AppState) -> ApiResult<(fishers_payments::StripeClient, String)> {
    let stripe = state.billing.snapshot().stripe.clone();
    let key = stripe
        .secret_key
        .clone()
        .ok_or_else(|| ApiError::not_found("Connect Stripe first."))?;
    Ok((stripe, key))
}

fn stripe_said(error: anyhow::Error) -> ApiError {
    ApiError::bad_request(format!("Stripe said: {error}"))
}

async fn promo_codes(State(state): State<AppState>, auth: AuthUser) -> ApiResult<Json<Vec<fishers_payments::PromoCode>>> {
    require_platform_admin(&state, auth.user_id).await?;
    let (stripe, key) = stripe_key(&state)?;
    Ok(Json(stripe.setup(&key).promotion_codes().await.map_err(stripe_said)?))
}

#[derive(Debug, Deserialize)]
struct NewPromoCode {
    code: String,
    percent_off: u32,
    /// `once`, `months` or `forever`.
    duration: String,
    months: Option<u32>,
}

async fn add_promo_code(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<NewPromoCode>,
) -> ApiResult<Json<serde_json::Value>> {
    use fishers_payments::PromoLength;
    require_platform_admin(&state, auth.user_id).await?;
    let code = body.code.trim().to_uppercase();
    if !(3..=20).contains(&code.len()) || !code.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(ApiError::bad_request("A code is 3 to 20 letters and numbers, like FOUNDING50."));
    }
    if !(1..=100).contains(&body.percent_off) {
        return Err(ApiError::bad_request("The discount is between 1% and 100%."));
    }
    let length = match (body.duration.as_str(), body.months) {
        ("once", _) => PromoLength::Once,
        ("forever", _) => PromoLength::Forever,
        ("months", Some(m)) if (1..=36).contains(&m) => PromoLength::Months(m),
        _ => return Err(ApiError::bad_request("Choose how long the discount lasts: 1 to 36 months.")),
    };
    let (stripe, key) = stripe_key(&state)?;
    stripe.setup(&key).create_promotion_code(&code, body.percent_off, length).await.map_err(stripe_said)?;
    Ok(Json(serde_json::json!({ "code": code })))
}

async fn end_promo_code(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    require_platform_admin(&state, auth.user_id).await?;
    if !id.starts_with("promo_") || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err(ApiError::bad_request("not a promotion code"));
    }
    let (stripe, key) = stripe_key(&state)?;
    stripe.setup(&key).deactivate_promotion_code(&id).await.map_err(stripe_said)?;
    Ok(Json(serde_json::json!({ "ended": id })))
}

async fn transfer_received(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<serde_json::Value>> {
    decide(state, auth, id, true).await
}

async fn transfer_not_received(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<serde_json::Value>> {
    decide(state, auth, id, false).await
}

/// Confirm a year's bank transfer arrived, or say it didn't, and tell whoever
/// sent it either way.
async fn decide(state: AppState, auth: AuthUser, id: Uuid, received: bool) -> ApiResult<Json<serde_json::Value>> {
    use fishers_db::repos::plans as plans_repo;
    require_platform_admin(&state, auth.user_id).await?;
    let done = plans_repo::decide_transfer(&state.pool, id, auth.user_id, received)
        .await?
        .ok_or_else(|| ApiError::conflict("That transfer has already been dealt with."))?;
    if let Some(user) = done.claimed_by {
        let (title, body) = match done.covers_until {
            Some(until) => (
                "Club plan paid".to_string(),
                format!(
                    "Thanks — {}'s bank transfer arrived. The Club plan now runs until {}.",
                    done.club_name,
                    until.format("%-d %B %Y")
                ),
            ),
            None => (
                "Club plan payment not found".to_string(),
                format!(
                    "We couldn't find {}'s bank transfer for the Club plan. Check it went with the reference \
                     shown on the club page, then tell us again.",
                    done.club_name
                ),
            ),
        };
        let payload = serde_json::json!({ "url": format!("/clubs/{}#plan", done.club_id), "club_id": done.club_id });
        state.notify_text(user, "plan_transfer", &title, &body, payload).await;
    }
    Ok(Json(serde_json::json!({ "received": received, "covers_until": done.covers_until })))
}
