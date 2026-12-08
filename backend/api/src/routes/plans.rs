//! The Club plan: whether a club has it, and the secretary's way to pay for it.
//!
//! Paying happens on Stripe's pages, never in ours, and only on the web: the
//! apps show what the club has and nothing to buy. A club becomes paid only
//! when Stripe's signed webhook says so (see `payments::webhook`), or when the
//! platform admin confirms a year's bank transfer arrived.

use axum::extract::{Path, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Duration, Utc};
use fishers_db::repos::plans as plans_repo;
use fishers_db::repos::users as users_repo;
use fishers_domain::{club_plan, Permission, PlanFeature, PlanSource, FREE_ASSISTANT_RUNS_A_MONTH};
use fishers_payments::SubscriptionCheckout;
use serde::{Deserialize, Serialize};
use tracing::warn;
use uuid::Uuid;

use super::scoreboard_share::public_web_base;
use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::rbac::{require_club_member, require_secretary};
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/clubs/{id}/plan", get(plan))
        .route("/clubs/{id}/plan/checkout", post(checkout))
        .route("/clubs/{id}/plan/billing", post(billing))
        .route("/clubs/{id}/plan/transfer", post(transfer_sent))
}

#[derive(Serialize)]
struct PlanView {
    /// Whether this ring sells the plan. When it doesn't, nothing is held back
    /// and there is nothing to show.
    for_sale: bool,
    has_plan: bool,
    source: Option<PlanSource>,
    free_until: DateTime<Utc>,
    features: [PlanFeature; 3],
    /// The secretary's: whether they may subscribe, and which prices exist.
    can_manage: bool,
    /// Captains, the treasurer and the owner: told what the club has, and who
    /// to ask, but not offered anything to buy.
    is_officer: bool,
    /// Without the plan: the assistant runs left this month, out of
    /// `free_assistant_runs`. None while the club has the plan.
    assistant_free_left: Option<i64>,
    free_assistant_runs: i64,
    /// Card intervals on sale.
    intervals: Vec<&'static str>,
    /// The prices, in pence, when the admin page set them.
    prices: Prices,
    /// Only for whoever can manage it.
    subscription: Option<SubscriptionView>,
    /// A year paid by bank transfer is what the club has now. Reported to the
    /// apps as a yearly subscription that ends, so apps from before transfers
    /// say "ends on {date}" rather than "doesn't have the plan".
    by_transfer: bool,
    /// The secretary's: how to pay a year by bank transfer, when offered.
    transfer: Option<TransferView>,
}

#[derive(Serialize)]
struct Prices {
    currency: String,
    month: Option<i64>,
    year: Option<i64>,
}

#[derive(Serialize)]
struct TransferView {
    amount: i64,
    currency: String,
    account_name: String,
    sort_code: String,
    account_number: String,
    reference: String,
    /// When the secretary said it was sent, while the admin hasn't confirmed.
    waiting_since: Option<DateTime<Utc>>,
}

#[derive(Serialize)]
struct SubscriptionView {
    status: String,
    interval: Option<String>,
    current_period_end: Option<DateTime<Utc>>,
    cancel_at_period_end: bool,
}

async fn plan(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(club_id): Path<Uuid>,
) -> ApiResult<Json<PlanView>> {
    let role = require_club_member(&state, club_id, auth.user_id).await?;
    let row = load(&state, club_id).await?;
    let billing = state.billing.snapshot();
    let for_sale = billing.on_sale();
    let source = club_plan(Utc::now(), row.plan_free_until, row.plan_paid_until, row.status.as_deref());
    let by_transfer = source == Some(PlanSource::Paid);
    let can_manage = role.can(Permission::ManageMembers);
    let money = fishers_db::repos::accounts::accounts_access(&state.pool, club_id, auth.user_id)
        .await?
        .is_some_and(|(owner, treasurer)| owner || treasurer);
    let has_plan = !for_sale || source.is_some();
    let assistant_free_left = if has_plan {
        None
    } else {
        let used = plans_repo::assistant_runs_this_month(&state.pool, club_id).await?;
        Some((FREE_ASSISTANT_RUNS_A_MONTH - used).max(0))
    };
    let transfer = match (billing.transfer(), can_manage) {
        (Some((amount, bank)), true) => Some(TransferView {
            amount,
            currency: billing.settings.currency.clone(),
            account_name: bank.account_name,
            sort_code: bank.sort_code,
            account_number: bank.account_number,
            reference: plans_repo::transfer_reference(club_id),
            waiting_since: plans_repo::pending_transfer(&state.pool, club_id).await?,
        }),
        _ => None,
    };
    let cards: Vec<&'static str> =
        ["month", "year"].into_iter().filter(|i| billing.stripe.club_price(i).is_some()).collect();
    Ok(Json(PlanView {
        for_sale,
        has_plan,
        source: if by_transfer { Some(PlanSource::Subscription) } else { source },
        free_until: row.plan_free_until,
        features: PlanFeature::ALL,
        can_manage,
        is_officer: can_manage || money || role.is_club_officer(),
        assistant_free_left,
        free_assistant_runs: FREE_ASSISTANT_RUNS_A_MONTH,
        prices: Prices {
            currency: billing.settings.currency.clone(),
            month: billing.settings.price_month_amount.filter(|_| cards.contains(&"month")),
            year: billing.settings.price_year_amount.filter(|_| cards.contains(&"year") || transfer.is_some()),
        },
        intervals: cards,
        subscription: match (&row.status, can_manage) {
            _ if by_transfer && can_manage => Some(SubscriptionView {
                status: "active".into(),
                interval: Some("year".into()),
                current_period_end: row.plan_paid_until,
                cancel_at_period_end: true,
            }),
            (Some(status), true) => Some(SubscriptionView {
                status: status.clone(),
                interval: row.billing_interval.clone(),
                current_period_end: row.current_period_end,
                cancel_at_period_end: row.cancel_at_period_end.unwrap_or(false),
            }),
            _ => None,
        },
        by_transfer,
        transfer,
    }))
}

#[derive(Deserialize)]
struct CheckoutBody {
    /// `month` or `year`.
    interval: String,
}

#[derive(Serialize)]
struct PageUrl {
    url: String,
}

/// Open Stripe's page to subscribe the club. Inside the free period the first
/// charge waits until it ends, so subscribing early costs nothing extra.
async fn checkout(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(club_id): Path<Uuid>,
    Json(body): Json<CheckoutBody>,
) -> ApiResult<Json<PageUrl>> {
    require_secretary(&state, club_id, auth.user_id).await?;
    let billing = state.billing.snapshot();
    let stripe = &billing.stripe;
    if !stripe.sells_club_plan() {
        return Err(ApiError::not_found("the Club plan isn't on sale here yet"));
    }
    let price = stripe
        .club_price(&body.interval)
        .ok_or_else(|| ApiError::bad_request("choose monthly or yearly"))?;
    let row = load(&state, club_id).await?;
    if club_plan(Utc::now(), row.plan_free_until, row.plan_paid_until, row.status.as_deref())
        == Some(PlanSource::Subscription)
    {
        return Err(ApiError::conflict("this club already has the Club plan — change it from billing"));
    }
    // Nothing is charged before the free period or a paid year runs out.
    // Stripe wants a trial to end at least two days out; one ending sooner
    // than that is simply charged from today.
    let covered = row.plan_paid_until.map_or(row.plan_free_until, |p| p.max(row.plan_free_until));
    let trial_end = (covered > Utc::now() + Duration::hours(49)).then(|| covered.timestamp());
    let email = users_repo::find_by_id(&state.pool, auth.user_id).await?.and_then(|u| u.email);
    let back = format!("{}/clubs/{club_id}", public_web_base());
    let url = stripe
        .create_subscription_checkout(&SubscriptionCheckout {
            club_id,
            price,
            customer: row.stripe_customer_id.as_deref(),
            email: email.as_deref(),
            trial_end,
            success_url: &format!("{back}?plan=thanks#plan"),
            cancel_url: &format!("{back}#plan"),
        })
        .await
        .map_err(stripe_down)?;
    Ok(Json(PageUrl { url }))
}

/// Stripe's billing page for a club that has subscribed: card, invoices,
/// monthly or yearly, cancelling.
async fn billing(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(club_id): Path<Uuid>,
) -> ApiResult<Json<PageUrl>> {
    require_secretary(&state, club_id, auth.user_id).await?;
    let customer = load(&state, club_id)
        .await?
        .stripe_customer_id
        .ok_or_else(|| ApiError::not_found("this club hasn't subscribed yet"))?;
    let url = state
        .billing
        .snapshot()
        .stripe
        .create_billing_portal(&customer, &format!("{}/clubs/{club_id}#plan", public_web_base()))
        .await
        .map_err(stripe_down)?;
    Ok(Json(PageUrl { url }))
}

/// The secretary says a year's payment has gone by bank transfer. The admin
/// confirms it arrived; until then the club is told it's waiting.
async fn transfer_sent(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(club_id): Path<Uuid>,
) -> ApiResult<Json<serde_json::Value>> {
    require_secretary(&state, club_id, auth.user_id).await?;
    let billing = state.billing.snapshot();
    let (amount, _) = billing
        .transfer()
        .ok_or_else(|| ApiError::not_found("paying by bank transfer isn't offered here"))?;
    plans_repo::claim_transfer(&state.pool, club_id, auth.user_id, amount, &billing.settings.currency)
        .await?
        .ok_or_else(|| ApiError::conflict("You've already told us about this payment. We'll confirm when it arrives."))?;
    Ok(Json(serde_json::json!({ "waiting": true })))
}

async fn load(state: &AppState, club_id: Uuid) -> ApiResult<plans_repo::ClubPlanRow> {
    plans_repo::club_plan(&state.pool, club_id)
        .await?
        .ok_or_else(|| ApiError::not_found("club not found"))
}

fn stripe_down(error: anyhow::Error) -> ApiError {
    warn!(%error, "Stripe refused a Club plan request");
    ApiError::unavailable("Couldn't open the payment page just now — try again in a minute.")
}
