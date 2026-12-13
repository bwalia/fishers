mod accounts;
mod admin;
mod auth;
mod availability;
mod chat;
pub(crate) mod club_payments;
mod easy_paying;
mod passes;
mod statements;
mod clubs;
pub(crate) mod cricket;
mod events;
mod invites;
mod live;
mod moderation;
mod motm;
mod notifications;
mod orders;
mod payments;
mod plans;
pub(crate) mod scoreboard_share;
pub(crate) mod selection;
mod stats;
pub(crate) mod stripe_connect;
pub(crate) mod club_stripe_key;
pub(crate) mod step_up;
mod tournament;
mod umpire;
pub(crate) mod users;
pub(crate) mod verification;
mod venue_hire;
mod world_cricket;

use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use serde_json::json;

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use fishers_domain::SportType;

/// Refuse a sport this deployment does not offer.
///
/// The two entry points only — starting a club, and adding a team to one.
/// Deliberately not fixtures: a club that already plays football has to be
/// able to arrange next Sunday's game, and gating the fixture would stop it
/// dead. Turning a sport off decides what may be *started*, never what may
/// carry on. See `services::sports` for the whole of that reasoning.
///
/// 400 rather than 403: nothing here is about permission. The request named
/// something this deployment does not offer, which is a problem with the
/// request, and the message names the sport so the answer is actionable.
pub(crate) fn require_offered_sports(state: &AppState, chosen: &[SportType]) -> ApiResult<()> {
    match state.sports.first_rejected(chosen) {
        None => Ok(()),
        Some(sport) => Err(ApiError::bad_request(format!(
            "{} is not one of the sports this app offers yet",
            sport.as_str()
        ))),
    }
}

/// The live stream, kept apart so main.rs can mount it outside the request
/// timeout.
pub fn live_router() -> Router<AppState> {
    live::router()
}

/// Commentary, kept apart for the same reason: it waits on a language model,
/// not on the database.
pub fn slow_router() -> Router<AppState> {
    cricket::slow_router()
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/health/ready", get(ready))
        .nest("/api/v1", api_v1())
}

fn api_v1() -> Router<AppState> {
    Router::new()
        .merge(accounts::router())
        .merge(admin::router())
        .merge(auth::router())
        .merge(step_up::router())
        .merge(club_stripe_key::router())
        .merge(users::router())
        .merge(club_payments::router())
        .merge(easy_paying::router())
        .merge(passes::router())
        .merge(statements::router())
        .merge(clubs::router())
        .merge(events::router())
        .merge(availability::router())
        .merge(chat::router())
        .merge(invites::router())
        .merge(payments::router())
        .merge(selection::router())
        .merge(tournament::router())
        .merge(umpire::router())
        .merge(cricket::router())
        .merge(motm::router())
        .merge(moderation::router())
        .merge(scoreboard_share::router())
        .merge(stats::router())
        .merge(orders::router())
        .merge(plans::router())
        .merge(stripe_connect::router())
        .merge(notifications::router())
        .merge(verification::router())
        .merge(venue_hire::router())
        .merge(world_cricket::router())
}

/// Liveness says the process answers; readiness says it can serve a request.
///
/// `/health` is a constant, so it keeps returning "ok" after Postgres goes away
/// underneath a running API — every real endpoint then hangs on the pool while
/// the health check insists all is well. Startup scripts wait on this instead.
async fn ready(
    axum::extract::State(state): axum::extract::State<AppState>,
) -> (StatusCode, Json<serde_json::Value>) {
    match sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(&state.pool)
        .await
    {
        Ok(_) => (StatusCode::OK, Json(json!({ "status": "ready" }))),
        Err(e) => {
            // The reason goes to the log, not to the caller: this endpoint is
            // unauthenticated and a sqlx error names hosts, databases and users.
            tracing::error!(error = %e, "readiness probe: database unreachable");
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({ "status": "degraded" })),
            )
        }
    }
}
