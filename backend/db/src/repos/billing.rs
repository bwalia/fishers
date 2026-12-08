//! How the Club plan is paid for: one row, written by the admin page.

use chrono::{DateTime, Utc};
use sqlx::PgPool;

#[derive(Debug, Clone, Default, sqlx::FromRow)]
pub struct BillingSettings {
    pub price_month_amount: Option<i64>,
    pub price_year_amount: Option<i64>,
    pub currency: String,
    pub secrets_sealed: Option<Vec<u8>>,
    pub secrets_key_id: Option<String>,
    pub key_hint: Option<String>,
    pub account_id: Option<String>,
    pub account_name: Option<String>,
    pub livemode: Option<bool>,
    pub charges_enabled: Option<bool>,
    pub product_id: Option<String>,
    pub price_month_id: Option<String>,
    pub price_year_id: Option<String>,
    pub portal_configuration_id: Option<String>,
    pub webhook_endpoint_id: Option<String>,
    pub problem: Option<String>,
    pub bank_account_name: Option<String>,
    pub bank_sort_code: Option<String>,
    pub bank_account_number: Option<String>,
    pub updated_at: Option<DateTime<Utc>>,
}

pub async fn get(pool: &PgPool) -> Result<Option<BillingSettings>, sqlx::Error> {
    sqlx::query_as::<_, BillingSettings>("SELECT * FROM billing_settings")
        .fetch_optional(pool)
        .await
}

pub async fn save(pool: &PgPool, s: &BillingSettings) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"
        INSERT INTO billing_settings (
            id, price_month_amount, price_year_amount, currency, secrets_sealed, secrets_key_id,
            key_hint, account_id, account_name, livemode, charges_enabled, product_id,
            price_month_id, price_year_id, portal_configuration_id, webhook_endpoint_id, problem,
            bank_account_name, bank_sort_code, bank_account_number, updated_at
        )
        VALUES (TRUE, $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, NOW())
        ON CONFLICT (id) DO UPDATE SET
            price_month_amount = EXCLUDED.price_month_amount,
            price_year_amount = EXCLUDED.price_year_amount,
            currency = EXCLUDED.currency,
            secrets_sealed = EXCLUDED.secrets_sealed,
            secrets_key_id = EXCLUDED.secrets_key_id,
            key_hint = EXCLUDED.key_hint,
            account_id = EXCLUDED.account_id,
            account_name = EXCLUDED.account_name,
            livemode = EXCLUDED.livemode,
            charges_enabled = EXCLUDED.charges_enabled,
            product_id = EXCLUDED.product_id,
            price_month_id = EXCLUDED.price_month_id,
            price_year_id = EXCLUDED.price_year_id,
            portal_configuration_id = EXCLUDED.portal_configuration_id,
            webhook_endpoint_id = EXCLUDED.webhook_endpoint_id,
            problem = EXCLUDED.problem,
            bank_account_name = EXCLUDED.bank_account_name,
            bank_sort_code = EXCLUDED.bank_sort_code,
            bank_account_number = EXCLUDED.bank_account_number,
            updated_at = NOW()
        "#,
    )
    .bind(s.price_month_amount)
    .bind(s.price_year_amount)
    .bind(&s.currency)
    .bind(&s.secrets_sealed)
    .bind(&s.secrets_key_id)
    .bind(&s.key_hint)
    .bind(&s.account_id)
    .bind(&s.account_name)
    .bind(s.livemode)
    .bind(s.charges_enabled)
    .bind(&s.product_id)
    .bind(&s.price_month_id)
    .bind(&s.price_year_id)
    .bind(&s.portal_configuration_id)
    .bind(&s.webhook_endpoint_id)
    .bind(&s.problem)
    .bind(&s.bank_account_name)
    .bind(&s.bank_sort_code)
    .bind(&s.bank_account_number)
    .execute(pool)
    .await?;
    Ok(())
}
