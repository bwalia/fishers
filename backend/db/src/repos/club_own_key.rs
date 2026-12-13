//! What the database knows about a club's own Stripe key — never the key.
//!
//! See `docs/CLUB_OWN_STRIPE_KEY_PLAN.md` §3. The key and its webhook secret
//! live in Vault; here are the account it belongs to, its last four
//! characters, whether it still works, and who set it. Every change is
//! written to `club_payment_audit` in the same transaction.

use chrono::{DateTime, Utc};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct OwnKey {
    pub club_id: Uuid,
    pub account_id: Option<String>,
    pub account_name: Option<String>,
    pub last4: Option<String>,
    pub livemode: Option<bool>,
    pub status: Option<String>,
    pub verified_at: Option<DateTime<Utc>>,
    pub set_by: Option<Uuid>,
    /// The club's Connect account, if it uses that way instead.
    pub connect_account_id: Option<String>,
}

impl OwnKey {
    /// `not_set` | `ok` | `invalid`.
    pub fn state(&self) -> &'static str {
        match (&self.account_id, self.status.as_deref()) {
            (None, _) => "not_set",
            (Some(_), Some("invalid")) => "invalid",
            (Some(_), _) => "ok",
        }
    }

    /// The account to charge on, only while the key works.
    pub fn chargeable_account(&self) -> Option<&str> {
        self.account_id.as_deref().filter(|_| self.state() == "ok")
    }

    /// What a cached copy of the Vault secret must still match: a key
    /// replaced or removed through another pod changes this.
    pub fn fingerprint(&self) -> String {
        format!(
            "{}:{}:{}",
            self.account_id.as_deref().unwrap_or("-"),
            self.last4.as_deref().unwrap_or("-"),
            self.verified_at.map(|t| t.timestamp_micros()).unwrap_or(0)
        )
    }
}

const COLS: &str = "id AS club_id, stripe_own_account_id AS account_id,
    stripe_own_account_name AS account_name, stripe_key_last4 AS last4,
    stripe_key_livemode AS livemode, stripe_key_status AS status,
    stripe_key_verified_at AS verified_at, stripe_key_set_by AS set_by,
    stripe_account_id AS connect_account_id";

pub async fn for_club(pool: &PgPool, club_id: Uuid) -> Result<Option<OwnKey>, sqlx::Error> {
    sqlx::query_as(&format!("SELECT {COLS} FROM clubs WHERE id = $1"))
        .bind(club_id)
        .fetch_optional(pool)
        .await
}

/// Whether a Stripe account already takes another club's payments, by
/// either way. One account, one club: its events are matched back by it.
pub async fn account_taken_elsewhere(
    pool: &PgPool,
    account: &str,
    club_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM clubs WHERE id <> $2
            AND (stripe_own_account_id = $1 OR stripe_account_id = $1))",
    )
    .bind(account)
    .bind(club_id)
    .fetch_one(pool)
    .await
}

/// How many keys this club has saved in the last hour (§4.2: five at most).
pub async fn saves_this_hour(pool: &PgPool, club_id: Uuid) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM club_payment_audit
          WHERE club_id = $1 AND action IN ('stripe_key_set', 'stripe_key_replaced')
            AND created_at > NOW() - INTERVAL '1 hour'",
    )
    .bind(club_id)
    .fetch_one(pool)
    .await
}

/// Record a key that has just been checked with Stripe and saved to Vault.
/// Refused while the club is on Connect (the schema forbids both).
pub async fn save(
    pool: &PgPool,
    club_id: Uuid,
    account: &str,
    account_name: Option<&str>,
    last4: &str,
    livemode: bool,
    by: Uuid,
) -> Result<OwnKey, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let before: Option<OwnKey> = sqlx::query_as(&format!("SELECT {COLS} FROM clubs WHERE id = $1 FOR UPDATE"))
        .bind(club_id)
        .fetch_optional(&mut *tx)
        .await?;
    let after: OwnKey = sqlx::query_as(&format!(
        "UPDATE clubs SET stripe_own_account_id = $2, stripe_own_account_name = $3,
                stripe_key_last4 = $4, stripe_key_livemode = $5, stripe_key_status = 'ok',
                stripe_key_verified_at = NOW(), stripe_key_set_by = $6
          WHERE id = $1 RETURNING {COLS}"
    ))
    .bind(club_id)
    .bind(account)
    .bind(account_name)
    .bind(last4)
    .bind(livemode)
    .bind(by)
    .fetch_one(&mut *tx)
    .await?;
    let replaced = before.as_ref().is_some_and(|b| b.account_id.is_some());
    super::club_payments::audit(
        &mut tx,
        club_id,
        Some(by),
        if replaced { "stripe_key_replaced" } else { "stripe_key_set" },
        "club",
        Some(club_id),
        before.map(|b| json!({ "account": b.account_id, "last4": b.last4 })),
        Some(json!({ "account": account, "last4": last4, "livemode": livemode })),
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

/// Forget the club's key. `by` is `None` when the system does it.
pub async fn remove(pool: &PgPool, club_id: Uuid, by: Option<Uuid>) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    let before: Option<OwnKey> = sqlx::query_as(&format!("SELECT {COLS} FROM clubs WHERE id = $1 FOR UPDATE"))
        .bind(club_id)
        .fetch_optional(&mut *tx)
        .await?;
    sqlx::query(
        "UPDATE clubs SET stripe_own_account_id = NULL, stripe_own_account_name = NULL,
                stripe_key_last4 = NULL, stripe_key_livemode = NULL, stripe_key_status = NULL,
                stripe_key_verified_at = NULL, stripe_key_set_by = NULL
          WHERE id = $1",
    )
    .bind(club_id)
    .execute(&mut *tx)
    .await?;
    super::club_payments::audit(
        &mut tx,
        club_id,
        by,
        "stripe_key_removed",
        "club",
        Some(club_id),
        before.map(|b| json!({ "account": b.account_id, "last4": b.last4 })),
        None,
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Stripe refused the key (401/403): card payments stop until a new one is
/// saved. Returns whether it was working until now, so the committee is
/// told once rather than on every refused checkout.
pub async fn mark_invalid(pool: &PgPool, club_id: Uuid) -> Result<bool, sqlx::Error> {
    let changed = sqlx::query(
        "UPDATE clubs SET stripe_key_status = 'invalid'
          WHERE id = $1 AND stripe_own_account_id IS NOT NULL
            AND stripe_key_status IS DISTINCT FROM 'invalid'",
    )
    .bind(club_id)
    .execute(pool)
    .await?
    .rows_affected()
        > 0;
    if changed {
        let mut conn = pool.acquire().await?;
        super::club_payments::audit(&mut conn, club_id, None, "stripe_key_invalid", "club", Some(club_id), None, None)
            .await?;
    }
    Ok(changed)
}

/// Stamp a payment with the account and the way it is being opened, before
/// Stripe is called.
pub async fn set_payment_route(
    pool: &PgPool,
    payment_id: Uuid,
    account: Option<&str>,
    route: Option<&str>,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE payments SET stripe_account_id = $2, stripe_route = $3 WHERE id = $1")
        .bind(payment_id)
        .bind(account)
        .bind(route)
        .execute(pool)
        .await?;
    Ok(())
}

/// The account and way a payment was opened on, found by our id or the intent.
pub async fn route_of_payment(
    pool: &PgPool,
    payment_id: Option<Uuid>,
    intent_id: Option<&str>,
) -> Result<Option<(Option<String>, Option<String>)>, sqlx::Error> {
    match (payment_id, intent_id) {
        (Some(id), _) => {
            sqlx::query_as("SELECT stripe_account_id, stripe_route FROM payments WHERE id = $1")
                .bind(id)
                .fetch_optional(pool)
                .await
        }
        (None, Some(intent)) => {
            sqlx::query_as(
                "SELECT stripe_account_id, stripe_route FROM payments WHERE stripe_payment_intent_id = $1",
            )
            .bind(intent)
            .fetch_optional(pool)
            .await
        }
        (None, None) => Ok(None),
    }
}

/// A wrong step-up password, counted toward the lock.
pub async fn step_up_failed(pool: &PgPool, user_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO step_up_failures (user_id) VALUES ($1)")
        .bind(user_id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Wrong step-up attempts in the last `secs` seconds.
pub async fn step_up_failures(pool: &PgPool, user_id: Uuid, secs: i64) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM step_up_failures
          WHERE user_id = $1 AND at > NOW() - make_interval(secs => $2)",
    )
    .bind(user_id)
    .bind(secs as f64)
    .fetch_one(pool)
    .await
}

/// A successful step-up clears the count.
pub async fn step_up_cleared(pool: &PgPool, user_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM step_up_failures WHERE user_id = $1")
        .bind(user_id)
        .execute(pool)
        .await?;
    Ok(())
}
