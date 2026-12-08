//! What the admin page does in Stripe so that nobody has to open Stripe's
//! dashboard: check the key, make the plan and its prices, set up the billing
//! page, register the webhook, and make promotion codes.
//!
//! Errors carry Stripe's own message ("Invalid API Key provided: sk_test_****abcd"):
//! they are shown to the platform admin, who is the person who can fix them.

use reqwest::Method;
use serde::Serialize;
use serde_json::Value;

use crate::{stripe_error, StripeClient, SETUP_VERSION, STRIPE_TIMEOUT_SECS};

/// The events the Club plan's webhook listens for. Subscriptions only: the
/// club's id rides on each one (see `subscription_update`).
const WEBHOOK_EVENTS: [&str; 3] = [
    "customer.subscription.created",
    "customer.subscription.updated",
    "customer.subscription.deleted",
];

/// What the admin page saved, for the Club plan's client.
pub struct BillingKeys {
    pub secret_key: String,
    pub webhook_secret: Option<String>,
    pub price_month: Option<String>,
    pub price_year: Option<String>,
    pub portal_configuration: Option<String>,
}

pub struct StripeSetup<'a> {
    pub(crate) stripe: &'a StripeClient,
    pub(crate) key: &'a str,
}

/// The account a key opens.
#[derive(Debug, Clone)]
pub struct StripeAccount {
    pub id: String,
    pub name: Option<String>,
    /// False until Stripe has checked the business: live cards are refused.
    pub charges_enabled: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PromoCode {
    pub id: String,
    pub code: String,
    pub percent_off: Option<f64>,
    /// Stripe's: `once`, `repeating` or `forever`.
    pub duration: String,
    pub months: Option<i64>,
    pub times_redeemed: i64,
}

/// How long a promotion code's discount lasts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromoLength {
    /// The first payment only.
    Once,
    Months(u32),
    Forever,
}

impl StripeSetup<'_> {
    async fn call(&self, method: Method, path: &str, form: &[(&str, &str)]) -> anyhow::Result<Value> {
        let mut request = self
            .stripe
            .http
            .request(method.clone(), self.stripe.url(path))
            .bearer_auth(self.key)
            .header("Stripe-Version", SETUP_VERSION)
            .timeout(std::time::Duration::from_secs(STRIPE_TIMEOUT_SECS));
        request = if method == Method::GET { request.query(form) } else { request.form(form) };
        let response = request.send().await?;
        let status = response.status();
        let body = response.text().await?;
        if !status.is_success() {
            tracing::warn!(%status, path, "Stripe refused a set-up request");
            anyhow::bail!("{} ({status})", stripe_error(&body));
        }
        Ok(serde_json::from_str(&body)?)
    }

    pub async fn account(&self) -> anyhow::Result<StripeAccount> {
        let a = self.call(Method::GET, "/v1/account", &[]).await?;
        let text = |v: &Value| v.as_str().filter(|s| !s.is_empty()).map(str::to_string);
        Ok(StripeAccount {
            id: id(&a)?,
            name: text(&a["settings"]["dashboard"]["display_name"])
                .or_else(|| text(&a["business_profile"]["name"]))
                .or_else(|| text(&a["email"])),
            charges_enabled: a["charges_enabled"].as_bool().unwrap_or(false),
        })
    }

    pub async fn create_product(&self, name: &str) -> anyhow::Result<String> {
        id(&self.call(Method::POST, "/v1/products", &[("name", name)]).await?)
    }

    pub async fn create_price(&self, product: &str, currency: &str, amount: i64, interval: &str) -> anyhow::Result<String> {
        let amount = amount.to_string();
        let nickname = if interval == "year" { "Yearly" } else { "Monthly" };
        id(&self
            .call(Method::POST, "/v1/prices", &[
                ("product", product),
                ("currency", currency),
                ("unit_amount", &amount),
                ("recurring[interval]", interval),
                ("nickname", nickname),
            ])
            .await?)
    }

    /// Stripe never deletes a price that has been used. Archived, it sells to
    /// nobody new and keeps charging whoever is already on it.
    pub async fn archive_price(&self, price: &str) -> anyhow::Result<()> {
        self.call(Method::POST, &format!("/v1/prices/{price}"), &[("active", "false")]).await?;
        Ok(())
    }

    /// The billing page: card, invoices, cancelling at the end of the period,
    /// and switching between monthly and yearly when both are sold. A club in
    /// its free period that switches stays free until it ends.
    pub async fn save_portal(
        &self,
        existing: Option<&str>,
        product: &str,
        prices: &[&str],
        privacy_url: &str,
        terms_url: &str,
    ) -> anyhow::Result<String> {
        let mut form = vec![
            ("business_profile[privacy_policy_url]", privacy_url),
            ("business_profile[terms_of_service_url]", terms_url),
            ("features[invoice_history][enabled]", "true"),
            ("features[payment_method_update][enabled]", "true"),
            ("features[customer_update][enabled]", "true"),
            ("features[customer_update][allowed_updates][0]", "email"),
            ("features[customer_update][allowed_updates][1]", "address"),
            ("features[subscription_cancel][enabled]", "true"),
            ("features[subscription_cancel][mode]", "at_period_end"),
        ];
        let keys: Vec<String> = (0..prices.len())
            .map(|i| format!("features[subscription_update][products][0][prices][{i}]"))
            .collect();
        if prices.len() > 1 {
            form.extend([
                ("features[subscription_update][enabled]", "true"),
                ("features[subscription_update][default_allowed_updates][0]", "price"),
                ("features[subscription_update][products][0][product]", product),
                ("features[subscription_update][proration_behavior]", "create_prorations"),
                ("features[subscription_update][trial_update_behavior]", "continue_trial"),
            ]);
            form.extend(keys.iter().map(String::as_str).zip(prices.iter().copied()));
        } else {
            form.push(("features[subscription_update][enabled]", "false"));
        }
        let path = match existing {
            Some(c) => format!("/v1/billing_portal/configurations/{c}"),
            None => "/v1/billing_portal/configurations".to_string(),
        };
        id(&self.call(Method::POST, &path, &form).await?)
    }

    /// Every webhook endpoint on the account, as `(id, url)`.
    pub async fn webhook_endpoints(&self) -> anyhow::Result<Vec<(String, String)>> {
        let list = self.call(Method::GET, "/v1/webhook_endpoints", &[("limit", "100")]).await?;
        Ok(list["data"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|e| Some((e["id"].as_str()?.to_string(), e["url"].as_str()?.to_string())))
            .collect())
    }

    /// A new endpoint, and its signing secret — which Stripe shows only now.
    pub async fn create_webhook(&self, url: &str, description: &str) -> anyhow::Result<(String, String)> {
        let mut form = vec![("url", url), ("description", description)];
        let keys: Vec<String> = (0..WEBHOOK_EVENTS.len()).map(|i| format!("enabled_events[{i}]")).collect();
        form.extend(keys.iter().map(String::as_str).zip(WEBHOOK_EVENTS));
        let e = self.call(Method::POST, "/v1/webhook_endpoints", &form).await?;
        let secret = e["secret"].as_str().ok_or_else(|| anyhow::anyhow!("Stripe made the webhook but sent no secret"))?;
        Ok((id(&e)?, secret.to_string()))
    }

    pub async fn delete_webhook(&self, endpoint: &str) -> anyhow::Result<()> {
        self.call(Method::DELETE, &format!("/v1/webhook_endpoints/{endpoint}"), &[]).await?;
        Ok(())
    }

    /// The live promotion codes, newest first.
    pub async fn promotion_codes(&self) -> anyhow::Result<Vec<PromoCode>> {
        let list = self
            .call(Method::GET, "/v1/promotion_codes", &[
                ("active", "true"),
                ("limit", "100"),
                ("expand[]", "data.promotion.coupon"),
            ])
            .await?;
        Ok(list["data"].as_array().into_iter().flatten().filter_map(promo_code).collect())
    }

    /// A code a secretary types at checkout, and the discount behind it.
    pub async fn create_promotion_code(&self, code: &str, percent_off: u32, length: PromoLength) -> anyhow::Result<()> {
        let percent = percent_off.to_string();
        let months = match length {
            PromoLength::Months(m) => m.to_string(),
            _ => String::new(),
        };
        let mut form = vec![("percent_off", percent.as_str()), ("name", code)];
        match length {
            PromoLength::Once => form.push(("duration", "once")),
            PromoLength::Forever => form.push(("duration", "forever")),
            PromoLength::Months(_) => form.extend([("duration", "repeating"), ("duration_in_months", months.as_str())]),
        }
        let coupon = id(&self.call(Method::POST, "/v1/coupons", &form).await?)?;
        let made = self
            .call(Method::POST, "/v1/promotion_codes", &[
                ("promotion[type]", "coupon"),
                ("promotion[coupon]", &coupon),
                ("code", code),
            ])
            .await;
        if made.is_err() {
            // A code already taken: don't leave its discount lying about.
            let _ = self.call(Method::DELETE, &format!("/v1/coupons/{coupon}"), &[]).await;
        }
        made.map(|_| ())
    }

    pub async fn deactivate_promotion_code(&self, promo: &str) -> anyhow::Result<()> {
        self.call(Method::POST, &format!("/v1/promotion_codes/{promo}"), &[("active", "false")]).await?;
        Ok(())
    }
}

fn id(v: &Value) -> anyhow::Result<String> {
    v["id"].as_str().map(str::to_string).ok_or_else(|| anyhow::anyhow!("Stripe's answer had no id"))
}

/// One code from a list. The discount sits under `promotion.coupon` from the
/// 2025-09-30 API on, and under `coupon` before it.
fn promo_code(p: &Value) -> Option<PromoCode> {
    let c = if p["promotion"]["coupon"].is_object() { &p["promotion"]["coupon"] } else { &p["coupon"] };
    Some(PromoCode {
        id: p["id"].as_str()?.to_string(),
        code: p["code"].as_str()?.to_string(),
        percent_off: c["percent_off"].as_f64(),
        duration: c["duration"].as_str().unwrap_or("once").to_string(),
        months: c["duration_in_months"].as_i64(),
        times_redeemed: p["times_redeemed"].as_i64().unwrap_or(0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_promotion_code_is_read_in_either_shape() {
        let new = serde_json::json!({ "id": "promo_1", "code": "FOUNDING", "times_redeemed": 2,
            "promotion": { "type": "coupon", "coupon": { "percent_off": 50.0, "duration": "repeating", "duration_in_months": 3 } } });
        let old = serde_json::json!({ "id": "promo_2", "code": "OLD",
            "coupon": { "percent_off": 10.0, "duration": "forever" } });
        let a = promo_code(&new).unwrap();
        assert_eq!((a.code.as_str(), a.percent_off, a.duration.as_str(), a.months, a.times_redeemed),
            ("FOUNDING", Some(50.0), "repeating", Some(3), 2));
        let b = promo_code(&old).unwrap();
        assert_eq!((b.percent_off, b.duration.as_str(), b.months), (Some(10.0), "forever", None));
    }
}
