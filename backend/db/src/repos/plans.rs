//! The Club plan: each club's free period and its Stripe subscription.

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

/// What the plan check needs about one club.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ClubPlanRow {
    pub plan_free_until: DateTime<Utc>,
    pub stripe_customer_id: Option<String>,
    pub status: Option<String>,
    pub billing_interval: Option<String>,
    pub current_period_end: Option<DateTime<Utc>>,
    pub cancel_at_period_end: Option<bool>,
}

pub async fn club_plan(pool: &PgPool, club_id: Uuid) -> Result<Option<ClubPlanRow>, sqlx::Error> {
    sqlx::query_as::<_, ClubPlanRow>(
        r#"
        SELECT c.plan_free_until, s.stripe_customer_id, s.status, s.billing_interval,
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

/// A club whose free period is ending, or ended this past week, with no live
/// subscription: the ones that may be due a warning.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct PlanReminderRow {
    pub club_id: Uuid,
    pub club_name: String,
    pub free_until: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
    pub sent: Option<i32>,
}

pub async fn reminder_candidates(pool: &PgPool) -> Result<Vec<PlanReminderRow>, sqlx::Error> {
    sqlx::query_as::<_, PlanReminderRow>(
        r#"
        SELECT c.id AS club_id, c.name AS club_name, c.plan_free_until AS free_until,
               c.created_at, c.plan_reminder_sent AS sent
        FROM clubs c
        LEFT JOIN club_subscriptions s ON s.club_id = c.id
        WHERE c.plan_free_until BETWEEN NOW() - INTERVAL '8 days' AND NOW() + INTERVAL '31 days'
          AND (c.plan_reminder_sent IS NULL OR c.plan_reminder_sent > 0)
          AND (s.status IS NULL OR s.status NOT IN ('active', 'trialing', 'past_due'))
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
    /// Subscribed inside the free period: paying from the day it ends.
    pub first_payment_due: i64,
    pub past_due: i64,
    /// Free period over, no live subscription.
    pub lapsed: i64,
    pub ending_in_30_days: i64,
}

pub async fn stats(pool: &PgPool) -> Result<PlanStats, sqlx::Error> {
    sqlx::query_as::<_, PlanStats>(
        r#"
        WITH c AS (
            SELECT c.plan_free_until, s.status,
                   COALESCE(s.status IN ('active', 'trialing', 'past_due'), false) AS live
            FROM clubs c LEFT JOIN club_subscriptions s ON s.club_id = c.id
        )
        SELECT
            COUNT(*) FILTER (WHERE NOT live AND plan_free_until > NOW()) AS free_period,
            COUNT(*) FILTER (WHERE live) AS subscribed,
            COUNT(*) FILTER (WHERE status = 'trialing') AS first_payment_due,
            COUNT(*) FILTER (WHERE status = 'past_due') AS past_due,
            COUNT(*) FILTER (WHERE NOT live AND plan_free_until <= NOW()) AS lapsed,
            COUNT(*) FILTER (WHERE NOT live AND plan_free_until > NOW()
                             AND plan_free_until <= NOW() + INTERVAL '30 days') AS ending_in_30_days
        FROM c
        "#,
    )
    .fetch_one(pool)
    .await
}

/// Monthly revenue by currency, at list price: paying subscriptions only
/// (`trialing` hasn't paid yet), a yearly price counted as a twelfth.
#[derive(Debug, Clone, serde::Serialize, sqlx::FromRow)]
pub struct MonthlyRevenue {
    pub currency: String,
    pub amount_minor: i64,
}

pub async fn monthly_revenue(pool: &PgPool) -> Result<Vec<MonthlyRevenue>, sqlx::Error> {
    sqlx::query_as::<_, MonthlyRevenue>(
        r#"
        SELECT currency,
               SUM(CASE billing_interval WHEN 'year' THEN unit_amount / 12 ELSE unit_amount END)::BIGINT
                   AS amount_minor
        FROM club_subscriptions
        WHERE status IN ('active', 'past_due') AND unit_amount IS NOT NULL AND currency IS NOT NULL
        GROUP BY currency ORDER BY currency
        "#,
    )
    .fetch_all(pool)
    .await
}
