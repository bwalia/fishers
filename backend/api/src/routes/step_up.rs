//! Re-authenticating before something that moves money: adding, replacing or
//! removing a club's own Stripe key. See `docs/CLUB_OWN_STRIPE_KEY_PLAN.md` §4.1.
//!
//! A signed-in session is not enough on its own — a phone left unlocked on a
//! bar table, or a stolen access token, must not be able to point a club's
//! card payments at somebody else's Stripe account. So the caller proves it
//! is them again: the password, or, for somebody who signs in with Google,
//! Apple or WhatsApp and has none, a six-digit code sent to the address or
//! number they have already confirmed.
//!
//! Either gives a step-up token (`typ = "step_up"`, ten minutes) that the
//! key routes take in the `X-Step-Up` header. It is useless as an access
//! token, and an access token is useless as one. Five wrong passwords or
//! codes in fifteen minutes lock it.

use argon2::password_hash::{PasswordHash, PasswordVerifier};
use argon2::Argon2;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::routing::post;
use axum::{Json, Router};
use chrono::{Duration, Utc};
use fishers_db::repos::club_own_key as keys_repo;
use fishers_db::repos::users as users_repo;
use fishers_db::repos::verification as codes;
use jsonwebtoken::{encode, EncodingKey, Header};
use rand::Rng;
use serde::Deserialize;
use serde_json::json;
use tracing::warn;
use uuid::Uuid;

use crate::auth::{decode_token, AuthUser, Claims};
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

const STEP_UP: &str = "step_up";
const TTL_SECS: i64 = 600;
const CODE_TTL_SECS: i64 = 600;
const MAX_FAILURES: i64 = 5;
const LOCK_SECS: i64 = 900;
pub const HEADER: &str = "x-step-up";

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/auth/step-up", post(step_up))
        .route("/auth/step-up/code", post(send_code))
}

#[derive(Deserialize)]
struct StepUpRequest {
    #[serde(default)]
    password: Option<String>,
    #[serde(default)]
    code: Option<String>,
}

fn locked() -> ApiError {
    ApiError::too_many("too many wrong attempts — try again in 15 minutes").with_code("step_up_locked")
}

async fn step_up(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<StepUpRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    if keys_repo::step_up_failures(&state.pool, auth.user_id, LOCK_SECS).await? >= MAX_FAILURES {
        return Err(locked());
    }
    let user = users_repo::find_by_id(&state.pool, auth.user_id)
        .await?
        .ok_or_else(|| ApiError::unauthorized("account not found"))?;

    let proved = match (body.password.as_deref(), body.code.as_deref().map(str::trim)) {
        (Some(password), _) => {
            let Some(hash) = user.password_hash.as_deref() else {
                return Err(ApiError::bad_request(
                    "your account has no password — ask for a code instead",
                )
                .with_code("no_password"));
            };
            let parsed = PasswordHash::new(hash).map_err(|_| ApiError::internal("bad password hash"))?;
            Argon2::default().verify_password(password.as_bytes(), &parsed).is_ok()
        }
        (None, Some(code)) => {
            if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
                return Err(ApiError::bad_request("the code is six digits"));
            }
            match codes::active(&state.pool, user.id, STEP_UP).await? {
                Some(live) if codes::take_attempt(&state.pool, live.id, MAX_FAILURES as i32).await? => {
                    let expected = super::verification::hash_code(
                        &state.jwt_secret,
                        user.id,
                        STEP_UP,
                        &live.target,
                        code,
                    );
                    let ok = super::verification::constant_time_eq(
                        expected.as_bytes(),
                        live.code_hash.as_bytes(),
                    );
                    if ok {
                        codes::consume(&state.pool, live.id).await?;
                    }
                    ok
                }
                _ => false,
            }
        }
        (None, None) => return Err(ApiError::bad_request("send your password, or a code")),
    };

    if !proved {
        keys_repo::step_up_failed(&state.pool, user.id).await?;
        warn!(user_id = %user.id, "a step-up was refused");
        // 403, not 401: a 401 tells the apps and the website the session has
        // ended, and a mistyped password must not sign anybody out.
        return Err(ApiError::forbidden("that isn't right").with_code("step_up_refused"));
    }
    keys_repo::step_up_cleared(&state.pool, user.id).await?;
    Ok(Json(json!({ "step_up_token": issue(&state, user.id)?, "expires_in": TTL_SECS })))
}

fn issue(state: &AppState, user_id: Uuid) -> ApiResult<String> {
    let now = Utc::now();
    let claims = Claims {
        sub: user_id,
        iat: now.timestamp(),
        exp: (now + Duration::seconds(TTL_SECS)).timestamp(),
        typ: STEP_UP.into(),
        jti: Some(Uuid::new_v4()),
    };
    encode(&Header::default(), &claims, &EncodingKey::from_secret(state.jwt_secret.as_bytes()))
        .map_err(|_| ApiError::internal("failed to issue a step-up token"))
}

/// The caller re-authenticated in the last ten minutes, as themselves.
pub fn require(state: &AppState, headers: &HeaderMap, user_id: Uuid) -> ApiResult<()> {
    let needed = || {
        ApiError::forbidden("confirm it's you first — enter your password again")
            .with_code("step_up_required")
    };
    let token = headers
        .get(HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .ok_or_else(needed)?;
    let claims = decode_token(state, token).map_err(|_| needed())?;
    if claims.typ != STEP_UP || claims.sub != user_id {
        return Err(needed());
    }
    Ok(())
}

#[derive(Deserialize, Default)]
struct CodeRequest {
    /// `email` (default) or `phone`: where to send it. Only an address or
    /// number the person has already confirmed.
    #[serde(default)]
    channel: Option<String>,
}

/// A code for somebody with no password. Somebody with one uses it.
async fn send_code(
    State(state): State<AppState>,
    auth: AuthUser,
    body: Option<Json<CodeRequest>>,
) -> ApiResult<Json<serde_json::Value>> {
    let user = users_repo::find_by_id(&state.pool, auth.user_id)
        .await?
        .ok_or_else(|| ApiError::unauthorized("account not found"))?;
    if user.password_hash.is_some() {
        return Err(ApiError::bad_request("enter your password instead").with_code("has_password"));
    }
    if keys_repo::step_up_failures(&state.pool, user.id, LOCK_SECS).await? >= MAX_FAILURES {
        return Err(locked());
    }
    let channel = body.and_then(|b| b.0.channel).unwrap_or_else(|| "email".into());
    let target = match channel.as_str() {
        "email" if user.email_verified_at.is_some() && state.email.enabled() => user.email.clone(),
        "phone" if user.phone_verified_at.is_some() && state.whatsapp.enabled() => user.phone.clone(),
        "email" | "phone" => None,
        _ => return Err(ApiError::bad_request("channel is email or phone")),
    }
    .ok_or_else(|| {
        ApiError::bad_request(format!(
            "there's no confirmed {} on your account to send a code to",
            if channel == "email" { "email address" } else { "WhatsApp number" }
        ))
        .with_code("no_confirmed_channel")
    })?;

    let (sent_this_hour, since_last) = codes::recent_sends(&state.pool, user.id, STEP_UP, 3600).await?;
    if since_last.is_some_and(|s| s < 60) || sent_this_hour >= 5 {
        return Err(ApiError::too_many("a code is on its way — wait a minute before asking again"));
    }
    let code = format!("{:06}", rand::rngs::OsRng.gen_range(0..1_000_000u32));
    let hash = super::verification::hash_code(&state.jwt_secret, user.id, STEP_UP, &target, &code);
    codes::create(&state.pool, user.id, STEP_UP, &target, &hash, CODE_TTL_SECS).await?;

    let app = &state.email.brand.name;
    let sent = if channel == "email" {
        let text = format!(
            "{code} is your {app} code to confirm it's you.\n\nSomebody signed in as you is changing how a club takes card payments. If that isn't you, don't share this code, and sign out of {app} everywhere from your profile.\n\nThe code lasts 10 minutes."
        );
        let html = format!(
            "<p><strong style=\"font-size:22px;letter-spacing:3px\">{code}</strong></p><p>is your {} code to confirm it's you.</p><p>Somebody signed in as you is changing how a club takes card payments. If that isn't you, don't share this code.</p><p>The code lasts 10 minutes.</p>",
            fishers_notifications::brand::html_escape(app)
        );
        state
            .email
            .send_html(&target, &format!("{code} is your {app} confirmation code"), &text, &html)
            .await
    } else {
        state.whatsapp.send_code(&target, &code).await
    };
    if let Err(e) = sent {
        warn!(error = %e, "step-up code not delivered");
        if let Ok(Some(live)) = codes::active(&state.pool, user.id, STEP_UP).await {
            let _ = codes::consume(&state.pool, live.id).await;
        }
        return Err(ApiError {
            status: axum::http::StatusCode::BAD_GATEWAY,
            message: "we couldn't send the code — try again shortly".into(),
            code: None,
        });
    }
    Ok(Json(json!({
        "sent_to": super::verification::mask(&channel, &target),
        "expires_in": CODE_TTL_SECS,
    })))
}
