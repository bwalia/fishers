//! The Club plan: each club's free period, its Stripe subscription, and years
//! paid by bank transfer.

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

/// What the plan check needs about one club.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ClubPlanRow {
    pub plan_free_until: DateTime<Utc>,
    pub plan_paid_until: Option<DateTime<Utc>>,
    pub stripe_customer_id: Option<String>,
    pub status: Option<String>,
    pub billing_interval: Option<String>,
    pub current_period_end: Option<DateTime<Utc>>,
    pub cancel_at_period_end: Option<bool>,
}

pub async fn club_plan(pool: &PgPool, club_id: Uuid) -> Result<Option<ClubPlanRow>, sqlx::Error> {
    sqlx::query_as::<_, ClubPlanRow>(
        r#"
        SELECT c.plan_free_until, c.plan_paid_until, s.stripe_customer_id, s.status, s.billing_interval,
               s.current_period_end, s.cancel_at_period_end
        FROM clubs c
        LEFT JOIN club_subscriptions s ON s.club_id = c.id
        WHERE c.id = $1
        "#,
    )
    .bind(club_id)
    .fetch_optional(pool)
    .await
}

/// A subscription as Stripe's webhook last described it. Applied only when it
/// is newer than what is stored, and never so that an old, dead subscription
/// replaces a live new one: a club that cancelled and subscribed again keeps
/// the plan when the old one sends its last word late.
#[allow(clippy::too_many_arguments)]
pub async fn record_subscription(
    pool: &PgPool,
    club_id: Uuid,
    customer: &str,
    subscription_id: &str,
    status: &str,
    interval: Option<&str>,
    current_period_end: Option<i64>,
    cancel_at_period_end: bool,
    unit_amount: Option<i64>,
    currency: Option<&str>,
    event_created: i64,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(
        r#"
        INSERT INTO club_subscriptions (
            club_id, stripe_customer_id, stripe_subscription_id, status, billing_interval,
            current_period_end, cancel_at_period_end, unit_amount, currency, stripe_event_at
        )
        VALUES ($1, $2, $3, $4, $5, to_timestamp($6), $7, $8, $9, to_timestamp($10))
        ON CONFLICT (club_id) DO UPDATE SET
            stripe_customer_id = EXCLUDED.stripe_customer_id,
            stripe_subscription_id = EXCLUDED.stripe_subscription_id,
            status = EXCLUDED.status,
            billing_interval = EXCLUDED.billing_interval,
            current_period_end = EXCLUDED.current_period_end,
            cancel_at_period_end = EXCLUDED.cancel_at_period_end,
            unit_amount = EXCLUDED.unit_amount,
            currency = EXCLUDED.currency,
            stripe_event_at = EXCLUDED.stripe_event_at,
            updated_at = NOW()
        WHERE club_subscriptions.stripe_event_at <= EXCLUDED.stripe_event_at
          AND (club_subscriptions.stripe_subscription_id = EXCLUDED.stripe_subscription_id
               OR EXCLUDED.status IN ('active', 'trialing', 'past_due')
               OR club_subscriptions.status NOT IN ('active', 'trialing', 'past_due'))
        "#,
    )
    .bind(club_id)
    .bind(customer)
    .bind(subscription_id)
    .bind(status)
    .bind(interval)
    .bind(current_period_end.map(|t| t as f64))
    .bind(cancel_at_period_end)
    .bind(unit_amount)
    .bind(currency)
    .bind(event_created as f64)
    .execute(pool)
    .await?;
    Ok(done.rows_affected() > 0)
}

/// Assistant runs that worked for this club this calendar month (UTC). Failed
/// runs don't count against the free allowance.
pub async fn assistant_runs_this_month(pool: &PgPool, club_id: Uuid) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        r#"
        SELECT COUNT(*) FROM agent_runs r
        JOIN conversations c ON c.id = r.conversation_id
        WHERE c.club_id = $1 AND r.status = 'succeeded'
          AND r.created_at >= date_trunc('month', NOW())
        "#,
    )
    .bind(club_id)
    .fetch_one(pool)
    .await
}

/// A club whose free period or paid year is ending, or ended this past week,
/// with no live subscription: the ones that may be due a warning.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct PlanReminderRow {
    pub club_id: Uuid,
    pub club_name: String,
    /// The later of the free period and a paid year.
    pub until: DateTime<Utc>,
    /// Whether that is a year the club paid for, rather than a free period.
    pub paid: bool,
    pub created_at: DateTime<Utc>,
    pub sent: Option<i32>,
}

pub async fn reminder_candidates(pool: &PgPool) -> Result<Vec<PlanReminderRow>, sqlx::Error> {
    sqlx::query_as::<_, PlanReminderRow>(
        r#"
        SELECT * FROM (
            SELECT c.id AS club_id, c.name AS club_name,
                   GREATEST(c.plan_free_until, COALESCE(c.plan_paid_until, c.plan_free_until)) AS until,
                   COALESCE(c.plan_paid_until > c.plan_free_until, false) AS paid,
                   c.created_at, c.plan_reminder_sent AS sent, s.status
            FROM clubs c
            LEFT JOIN club_subscriptions s ON s.club_id = c.id
        ) c
        WHERE c.until BETWEEN NOW() - INTERVAL '8 days' AND NOW() + INTERVAL '31 days'
          AND (c.sent IS NULL OR c.sent > 0)
          AND (c.status IS NULL OR c.status NOT IN ('active', 'trialing', 'past_due'))
        "#,
    )
    .fetch_all(pool)
    .await
}

pub async fn mark_reminder(pool: &PgPool, club_id: Uuid, days: i32) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE clubs SET plan_reminder_sent = $2 WHERE id = $1")
        .bind(club_id)
        .bind(days)
        .execute(pool)
        .await?;
    Ok(())
}

/// The whole system's Club plan, for the admin page.
#[derive(Debug, Clone, serde::Serialize, sqlx::FromRow)]
pub struct PlanStats {
    pub free_period: i64,
    pub subscribed: i64,
    /// Inside a year paid by bank transfer, with no live subscription.
    pub paid_by_transfer: i64,
    /// Subscribed inside the free period: paying from the day it ends.
    pub first_payment_due: i64,
    pub past_due: i64,
    /// Free period and any paid year over, no live subscription.
    pub lapsed: i64,
    /// Transfers a secretary says they've sent, waiting for the admin.
    pub transfers_waiting: i64,
    pub ending_in_30_days: i64,
}

pub async fn stats(pool: &PgPool) -> Result<PlanStats, sqlx::Error> {
    sqlx::query_as::<_, PlanStats>(
        r#"
        WITH c AS (
            SELECT c.plan_free_until, s.status,
                   COALESCE(c.plan_paid_until > NOW(), false) AS paid,
                   GREATEST(c.plan_free_until, COALESCE(c.plan_paid_until, c.plan_free_until)) AS until,
                   COALESCE(s.status IN ('active', 'trialing', 'past_due'), false) AS live
            FROM clubs c LEFT JOIN club_subscriptions s ON s.club_id = c.id
        )
        SELECT
            COUNT(*) FILTER (WHERE NOT live AND NOT paid AND plan_free_until > NOW()) AS free_period,
            COUNT(*) FILTER (WHERE live) AS subscribed,
            COUNT(*) FILTER (WHERE NOT live AND paid) AS paid_by_transfer,
            COUNT(*) FILTER (WHERE status = 'trialing') AS first_payment_due,
            COUNT(*) FILTER (WHERE status = 'past_due') AS past_due,
            COUNT(*) FILTER (WHERE NOT live AND until <= NOW()) AS lapsed,
            COUNT(*) FILTER (WHERE NOT live AND until > NOW()
                             AND until <= NOW() + INTERVAL '30 days') AS ending_in_30_days,
            (SELECT COUNT(*) FROM club_plan_transfers WHERE status = 'pending') AS transfers_waiting
        FROM c
        "#,
    )
    .fetch_one(pool)
    .await
}

/// Monthly revenue by currency, at list price: paying subscriptions (`trialing`
/// hasn't paid yet) and the bank-transfer years running now, a yearly price
/// counted as a twelfth.
#[derive(Debug, Clone, serde::Serialize, sqlx::FromRow)]
pub struct MonthlyRevenue {
    pub currency: String,
    pub amount_minor: i64,
}

pub async fn monthly_revenue(pool: &PgPool) -> Result<Vec<MonthlyRevenue>, sqlx::Error> {
    sqlx::query_as::<_, MonthlyRevenue>(
        r#"
        SELECT currency, SUM(monthly)::BIGINT AS amount_minor FROM (
            SELECT currency, CASE billing_interval WHEN 'year' THEN unit_amount / 12 ELSE unit_amount END AS monthly
            FROM club_subscriptions
            WHERE status IN ('active', 'past_due') AND unit_amount IS NOT NULL AND currency IS NOT NULL
            UNION ALL
            -- The latest confirmed transfer per club, while the year it bought runs.
            SELECT currency, amount / 12 FROM (
                SELECT DISTINCT ON (club_id) currency, amount
                FROM club_plan_transfers
                WHERE status = 'confirmed' AND covers_until > NOW()
                ORDER BY club_id, decided_at DESC
            ) t
        ) m
        GROUP BY currency ORDER BY currency
        "#,
    )
    .fetch_all(pool)
    .await
}

/// The reference a club puts on its bank transfer: short enough for any UK
/// bank's 18 characters, and the same every year for the same club.
pub fn transfer_reference(club_id: Uuid) -> String {
    format!("CP-{}", club_id.simple().to_string()[..8].to_uppercase())
}

/// A secretary says the year's payment has gone. `None` when one is already
/// waiting: a second tap is not a second year.
pub async fn claim_transfer(
    pool: &PgPool,
    club_id: Uuid,
    user_id: Uuid,
    amount: i64,
    currency: &str,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        r#"
        INSERT INTO club_plan_transfers (club_id, amount, currency, reference, claimed_by)
        VALUES ($1, $2, $3, $4, $5)
        ON CONFLICT (club_id) WHERE status = 'pending' DO NOTHING
        RETURNING id
        "#,
    )
    .bind(club_id)
    .bind(amount)
    .bind(currency)
    .bind(transfer_reference(club_id))
    .bind(user_id)
    .fetch_optional(pool)
    .await
}

/// When this club's waiting transfer was claimed, if one is.
pub async fn pending_transfer(pool: &PgPool, club_id: Uuid) -> Result<Option<DateTime<Utc>>, sqlx::Error> {
    sqlx::query_scalar("SELECT claimed_at FROM club_plan_transfers WHERE club_id = $1 AND status = 'pending'")
        .bind(club_id)
        .fetch_optional(pool)
        .await
}

#[derive(Debug, Clone, serde::Serialize, sqlx::FromRow)]
pub struct PendingTransfer {
    pub id: Uuid,
    pub club_id: Uuid,
    pub club_name: String,
    pub amount: i64,
    pub currency: String,
    pub reference: String,
    pub claimed_by_name: Option<String>,
    pub claimed_at: DateTime<Utc>,
}

/// Every transfer waiting for the admin, oldest first.
pub async fn pending_transfers(pool: &PgPool) -> Result<Vec<PendingTransfer>, sqlx::Error> {
    sqlx::query_as::<_, PendingTransfer>(
        r#"
        SELECT t.id, t.club_id, c.name AS club_name, t.amount, t.currency, t.reference,
               u.name AS claimed_by_name, t.claimed_at
        FROM club_plan_transfers t
        JOIN clubs c ON c.id = t.club_id
        LEFT JOIN users u ON u.id = t.claimed_by
        WHERE t.status = 'pending'
        ORDER BY t.claimed_at
        "#,
    )
    .fetch_all(pool)
    .await
}

/// What deciding a transfer did, for telling the secretary.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct DecidedTransfer {
    pub club_id: Uuid,
    pub club_name: String,
    pub claimed_by: Option<Uuid>,
    /// Set when it was confirmed: the date the plan now runs to.
    pub covers_until: Option<DateTime<Utc>>,
}

/// The admin's answer. Confirming adds a year from whichever is later: today,
/// the end of the free period, or the end of a year already paid — so paying
/// early never loses time. `None` when it was already decided.
pub async fn decide_transfer(
    pool: &PgPool,
    transfer_id: Uuid,
    admin_id: Uuid,
    received: bool,
) -> Result<Option<DecidedTransfer>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let Some((club_id, claimed_by)) = sqlx::query_as::<_, (Uuid, Option<Uuid>)>(
        r#"
        UPDATE club_plan_transfers SET status = $3, decided_by = $2, decided_at = NOW()
        WHERE id = $1 AND status = 'pending'
        RETURNING club_id, claimed_by
        "#,
    )
    .bind(transfer_id)
    .bind(admin_id)
    .bind(if received { "confirmed" } else { "rejected" })
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(None);
    };
    let (club_name, covers_until) = if received {
        let (name, until) = sqlx::query_as::<_, (String, DateTime<Utc>)>(
            r#"
            UPDATE clubs
            SET plan_paid_until = GREATEST(NOW(), plan_free_until, COALESCE(plan_paid_until, NOW()))
                                  + INTERVAL '1 year',
                plan_reminder_sent = NULL
            WHERE id = $1
            RETURNING name, plan_paid_until
            "#,
        )
        .bind(club_id)
        .fetch_one(&mut *tx)
        .await?;
        sqlx::query("UPDATE club_plan_transfers SET covers_until = $2 WHERE id = $1")
            .bind(transfer_id)
            .bind(until)
            .execute(&mut *tx)
            .await?;
        (name, Some(until))
    } else {
        let name = sqlx::query_scalar("SELECT name FROM clubs WHERE id = $1")
            .bind(club_id)
            .fetch_one(&mut *tx)
            .await?;
        (name, None)
    };
    tx.commit().await?;
    Ok(Some(DecidedTransfer { club_id, club_name, claimed_by, covers_until }))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_transfer_reference_fits_a_uk_bank_and_is_stable() {
        let club = uuid::Uuid::parse_str("1a2b3c4d-0000-4000-8000-000000000000").unwrap();
        let r = super::transfer_reference(club);
        assert_eq!(r, "CP-1A2B3C4D");
        assert!(r.len() <= 18);
    }
}
