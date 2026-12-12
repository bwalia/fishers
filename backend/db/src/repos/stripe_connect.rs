//! A club's own Stripe account, and which account took each payment.
//!
//! See `docs/STRIPE_CARD_PAYMENTS_PLAN.md` §4. Only the account id is stored;
//! Stripe holds everything else about the club.

use chrono::{DateTime, Utc};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

/// A club's connection, as the database has it.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ClubStripe {
    pub club_id: Uuid,
    pub stripe_account_id: Option<String>,
    pub stripe_charges_enabled: bool,
    pub stripe_details_submitted: bool,
    pub stripe_account_name: Option<String>,
    pub stripe_connected_at: Option<DateTime<Utc>>,
}

impl ClubStripe {
    /// The account to charge on, only while Stripe will take a card on it.
    pub fn chargeable_account(&self) -> Option<&str> {
        self.stripe_account_id
            .as_deref()
            .filter(|_| self.stripe_charges_enabled)
    }

    /// `connected` | `needs_details` | `not_connected`: what the website and
    /// the apps show the committee.
    pub fn state(&self) -> &'static str {
        match (&self.stripe_account_id, self.stripe_charges_enabled) {
            (None, _) => "not_connected",
            (Some(_), true) => "connected",
            (Some(_), false) => "needs_details",
        }
    }
}

const COLS: &str = "id AS club_id, stripe_account_id, stripe_charges_enabled,
    stripe_details_submitted, stripe_account_name, stripe_connected_at";

pub async fn for_club(pool: &PgPool, club_id: Uuid) -> Result<Option<ClubStripe>, sqlx::Error> {
    sqlx::query_as(&format!("SELECT {COLS} FROM clubs WHERE id = $1"))
        .bind(club_id)
        .fetch_optional(pool)
        .await
}

pub async fn club_for_account(
    pool: &PgPool,
    account: &str,
) -> Result<Option<ClubStripe>, sqlx::Error> {
    sqlx::query_as(&format!("SELECT {COLS} FROM clubs WHERE stripe_account_id = $1"))
        .bind(account)
        .fetch_optional(pool)
        .await
}

/// Record the account a secretary has just opened for the club, written to
/// the club's payment audit trail in the same transaction.
///
/// Refuses to replace a different account: changing it means disconnecting
/// first, which tells the committee again. `Ok(false)` is that refusal.
pub async fn connect(
    pool: &PgPool,
    club_id: Uuid,
    account: &str,
    by: Uuid,
) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let changed = sqlx::query(
        "UPDATE clubs
         SET stripe_account_id = $2,
             stripe_connected_at = COALESCE(stripe_connected_at, NOW()),
             stripe_connected_by = COALESCE(stripe_connected_by, $3)
         WHERE id = $1 AND (stripe_account_id IS NULL OR stripe_account_id = $2)",
    )
    .bind(club_id)
    .bind(account)
    .bind(by)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if changed == 0 {
        return Ok(false);
    }
    super::club_payments::audit(
        &mut tx,
        club_id,
        Some(by),
        "stripe_connect",
        "club",
        Some(club_id),
        None,
        Some(json!({ "stripe_account_id": account })),
    )
    .await?;
    tx.commit().await?;
    Ok(true)
}

/// Keep the flags in step with Stripe. Returns the club whose account it is,
/// or `None` for an account no club holds any more.
pub async fn update_from_stripe(
    pool: &PgPool,
    account: &str,
    charges_enabled: bool,
    details_submitted: bool,
    name: Option<&str>,
) -> Result<Option<Uuid>, sqlx::Error> {
    let row: Option<(Uuid,)> = sqlx::query_as(
        "UPDATE clubs
         SET stripe_charges_enabled = $2,
             stripe_details_submitted = $3,
             stripe_account_name = COALESCE($4, stripe_account_name)
         WHERE stripe_account_id = $1
         RETURNING id",
    )
    .bind(account)
    .bind(charges_enabled)
    .bind(details_submitted)
    .bind(name)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| r.0))
}

/// Stop taking cards on the club's account. `by` is `None` when Stripe told us
/// (the club revoked our access from its side). Payments already taken stay
/// in the club's account, and so does the record of which account took them.
pub async fn disconnect(
    pool: &PgPool,
    club_id: Uuid,
    by: Option<Uuid>,
) -> Result<Option<String>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let previous: Option<(Option<String>,)> =
        sqlx::query_as("SELECT stripe_account_id FROM clubs WHERE id = $1 FOR UPDATE")
            .bind(club_id)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(account) = previous.and_then(|p| p.0) else {
        return Ok(None);
    };
    sqlx::query(
        "UPDATE clubs
         SET stripe_account_id = NULL, stripe_charges_enabled = FALSE,
             stripe_details_submitted = FALSE, stripe_account_name = NULL,
             stripe_connected_at = NULL, stripe_connected_by = NULL
         WHERE id = $1",
    )
    .bind(club_id)
    .execute(&mut *tx)
    .await?;
    super::club_payments::audit(
        &mut tx,
        club_id,
        by,
        "stripe_disconnect",
        "club",
        Some(club_id),
        Some(json!({ "stripe_account_id": account })),
        None,
    )
    .await?;
    tx.commit().await?;
    Ok(Some(account))
}

/// How many times the club has disconnected a Stripe account. It goes into the
/// idempotency key that opens the next account, so connecting again after a
/// disconnect opens a new account instead of Stripe replaying the old one.
pub async fn disconnects(pool: &PgPool, club_id: Uuid) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM club_payment_audit
         WHERE club_id = $1 AND action = 'stripe_disconnect'",
    )
    .bind(club_id)
    .fetch_one(pool)
    .await
}

/// Which account a payment was opened on. Outer `None`: no such payment.
/// Inner `None`: the platform's own account.
pub async fn account_of_payment(
    pool: &PgPool,
    payment_id: Option<Uuid>,
    intent_id: Option<&str>,
) -> Result<Option<Option<String>>, sqlx::Error> {
    let row: Option<(Option<String>,)> = match (payment_id, intent_id) {
        (Some(id), _) => {
            sqlx::query_as("SELECT stripe_account_id FROM payments WHERE id = $1")
                .bind(id)
                .fetch_optional(pool)
                .await?
        }
        (None, Some(intent)) => {
            sqlx::query_as(
                "SELECT stripe_account_id FROM payments WHERE stripe_payment_intent_id = $1",
            )
            .bind(intent)
            .fetch_optional(pool)
            .await?
        }
        (None, None) => None,
    };
    Ok(row.map(|r| r.0))
}

/// Stamp the account a payment is being opened on, before Stripe is called.
pub async fn set_payment_account(
    pool: &PgPool,
    payment_id: Uuid,
    account: Option<&str>,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE payments SET stripe_account_id = $2 WHERE id = $1")
        .bind(payment_id)
        .bind(account)
        .execute(pool)
        .await?;
    Ok(())
}

/// Something still to pay, on the website: the caller's own tickets and the
/// entry fees of clubs they run.
#[derive(Debug, Clone, serde::Serialize, sqlx::FromRow)]
pub struct PaymentDue {
    /// `ticket` | `entry`
    pub kind: String,
    pub id: Uuid,
    pub title: String,
    pub club_name: Option<String>,
    pub starts_at: Option<DateTime<Utc>>,
    pub amount_cents: i32,
    pub currency: String,
    pub paid: bool,
    /// Where on the website to pay it or see it, relative to the site root.
    pub path: String,
}

/// The caller's tickets that cost money, and the entry fees for sides from
/// clubs where they may pay them. Most recent first; paid ones included so
/// the page can show "Paid" rather than a gap.
pub async fn payments_due(pool: &PgPool, user_id: Uuid) -> Result<Vec<PaymentDue>, sqlx::Error> {
    sqlx::query_as(
        r#"
        SELECT * FROM (
            SELECT 'ticket' AS kind, t.id, e.title, c.name AS club_name, e.start_at AS starts_at,
                   t.amount_cents, t.currency, (t.status = 'paid') AS paid,
                   '/events/' || e.id::text || '/tickets' AS path
            FROM event_tickets t
            JOIN events e ON e.id = t.event_id
            LEFT JOIN clubs c ON c.id = e.club_id
            WHERE t.user_id = $1 AND t.status <> 'cancelled' AND t.amount_cents > 0
            UNION ALL
            SELECT 'entry' AS kind, en.id, fb.name AS title, host.name AS club_name,
                   NULL::timestamptz AS starts_at,
                   fb.entry_fee_cents AS amount_cents, 'GBP' AS currency,
                   (en.entry_paid_at IS NOT NULL) AS paid,
                   '/tournaments/invite/' || en.id::text AS path
            FROM tournament_entrants en
            JOIN fixture_blocks fb ON fb.id = en.block_id
            LEFT JOIN clubs host ON host.id = fb.club_id
            JOIN club_members m
              ON m.club_id = COALESCE(en.club_id, fb.club_id)
             AND m.user_id = $1 AND m.status = 'active'
             AND m.role IN ('club_admin', 'super_admin', 'team_captain')
            WHERE en.status = 'accepted' AND COALESCE(fb.entry_fee_cents, 0) > 0
        ) due
        ORDER BY paid, starts_at DESC NULLS LAST
        LIMIT 100
        "#,
    )
    .bind(user_id)
    .fetch_all(pool)
    .await
}
