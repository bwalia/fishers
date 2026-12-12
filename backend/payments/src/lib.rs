//! Stripe payment integration.
//!
//! `create_payment_intent` calls Stripe when a secret key is configured, and
//! falls back to a stub when one is not — which is how local development and
//! CI run, and the only reason the stub still exists. Webhook *verification* is
//! never stubbed: an unsigned webhook is how someone marks their own fee paid.
//!
//! **A ticket or entry fee is charged on the club's own Stripe account.** A
//! club connects a Standard account (see [`connect`]) and the checkout page is
//! opened *on* it with the `Stripe-Account` header: a direct charge, the club
//! the merchant of record, the money never in ours. The platform account is
//! only the merchant for the Club plan.

pub mod connect;
pub mod own_key;
mod setup;
pub use connect::{ConnectedAccount, ConnectedAccountChange};
pub use setup::{BillingKeys, PromoCode, PromoLength, StripeAccount, StripeSetup};

use fishers_domain::{CreatePaymentIntentRequest, PaymentIntentResponse, PaymentStatus};
use hmac::{Hmac, Mac};
use sha2::Sha256;
use tracing::{info, warn};
use uuid::Uuid;

type HmacSha256 = Hmac<Sha256>;

/// Stripe rejects signatures older than this; so do we, so a captured webhook
/// cannot be replayed tomorrow.
const MAX_SIGNATURE_AGE_SECS: i64 = 300;

const STRIPE_API: &str = "https://api.stripe.com";
const PAYMENT_INTENTS_URL: &str = "/v1/payment_intents";
const CHECKOUT_SESSIONS_URL: &str = "/v1/checkout/sessions";
const BILLING_PORTAL_URL: &str = "/v1/billing_portal/sessions";

/// The API version the admin page's set-up calls are written against. Stripe
/// changed the shape of promotion codes and the billing page's options in it,
/// and an account's own default could be older or newer than that.
const SETUP_VERSION: &str = "2025-09-30.clover";

/// Stripe is in the request path of somebody tapping Pay. It answers in well
/// under a second normally; past this the caller gets an error they can retry
/// rather than a spinner that never ends.
const STRIPE_TIMEOUT_SECS: u64 = 15;

/// The idempotency key for one payment at one endpoint.
///
/// Stripe binds a key to the endpoint it was first used on and refuses it
/// anywhere else. Our payment id alone is therefore not enough: a payment row
/// opened against `/v1/payment_intents` and later retried against
/// `/v1/checkout/sessions` — which is every pending payment across the switch
/// to hosted checkout — was refused for ever, and reusing the row is exactly
/// what stops a second charge.
///
/// Scoping the key by purpose keeps both properties: one key per payment per
/// endpoint, so a retry is still idempotent and a change of endpoint is not
/// poisoned by the old one.
fn idempotency_key(payment_id: Uuid, purpose: Purpose) -> String {
    format!("{payment_id}.{}", purpose.as_str())
}

/// The checkout key, scoped by the account it is opened on as well. A club
/// that reconnects a different Stripe account must not have a retry land on
/// the session its old account opened.
fn checkout_key(payment_id: Uuid, on_account: Option<&str>) -> String {
    match on_account {
        Some(account) => format!("{}.{account}", idempotency_key(payment_id, Purpose::Checkout)),
        None => idempotency_key(payment_id, Purpose::Checkout),
    }
}

/// Which endpoint a key belongs to. An enum rather than a string at the call
/// site: a typo in one of two literals would mint a fresh key on every retry,
/// and the whole point of the key is that a retry is not a second charge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Purpose {
    Intent,
    Checkout,
}

impl Purpose {
    fn as_str(self) -> &'static str {
        match self {
            Self::Intent => "intent",
            Self::Checkout => "checkout",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct StripeClient {
    pub secret_key: Option<String>,
    /// `pk_…`. Not a secret — it is designed to sit in a web page — but it is
    /// per-deployment, and one image serves every ring here, so the browser is
    /// told at runtime rather than at build time.
    pub publishable_key: Option<String>,
    webhook_secret: Option<String>,
    /// STRIPE_CONNECT_WEBHOOK_SECRET: the second endpoint, the one Stripe
    /// sends connected accounts' events to. A ticket paid on a club's account
    /// settles through this one, never the platform's.
    connect_webhook_secret: Option<String>,
    /// The Club plan's prices (`price_…`), set up in Stripe. Not secrets; per
    /// ring, so they arrive from the vault with the keys.
    pub club_price_month: Option<String>,
    pub club_price_year: Option<String>,
    /// The billing page's settings, made by the admin page. Without one,
    /// Stripe uses the account's default — which has to have been saved in
    /// the dashboard first, the step this exists to spare people.
    pub portal_configuration: Option<String>,
    /// STRIPE_API_BASE: a stand-in for Stripe when testing locally. Unset is Stripe.
    api_base: Option<String>,
    http: reqwest::Client,
}

#[derive(Debug, PartialEq, Eq)]
pub enum WebhookVerification {
    Ok,
    /// No webhook secret configured. Allowed only when the caller decides local
    /// development is acceptable — never in production.
    Unconfigured,
    BadSignature(&'static str),
}

impl StripeClient {
    pub fn from_env() -> Self {
        let webhook_secret = std::env::var("STRIPE_WEBHOOK_SECRET")
            .ok()
            .filter(|s| !s.is_empty());
        if webhook_secret.is_none() {
            warn!("STRIPE_WEBHOOK_SECRET unset — payment webhooks will be refused");
        }
        Self {
            secret_key: std::env::var("STRIPE_SECRET_KEY")
                .ok()
                .filter(|s| !s.is_empty()),
            // The web app reads it from the API; `NEXT_PUBLIC_` is the name
            // Next.js would use for it, kept so one variable serves both.
            publishable_key: std::env::var("NEXT_PUBLIC_STRIPE_PUBLISHABLE_KEY")
                .or_else(|_| std::env::var("STRIPE_PUBLISHABLE_KEY"))
                .ok()
                .filter(|s| !s.is_empty()),
            webhook_secret,
            connect_webhook_secret: std::env::var("STRIPE_CONNECT_WEBHOOK_SECRET")
                .ok()
                .filter(|s| !s.is_empty()),
            club_price_month: std::env::var("STRIPE_CLUB_PRICE_MONTH").ok().filter(|s| !s.is_empty()),
            club_price_year: std::env::var("STRIPE_CLUB_PRICE_YEAR").ok().filter(|s| !s.is_empty()),
            api_base: std::env::var("STRIPE_API_BASE").ok().filter(|s| !s.is_empty()),
            ..Self::default()
        }
    }

    /// The Club plan's client once the admin page has a key: its account, its
    /// webhook and its prices, keeping where this one talks to.
    pub fn for_billing(&self, b: BillingKeys) -> Self {
        Self {
            secret_key: Some(b.secret_key),
            publishable_key: None,
            webhook_secret: b.webhook_secret,
            // The Club plan has no connected accounts.
            connect_webhook_secret: None,
            club_price_month: b.price_month,
            club_price_year: b.price_year,
            portal_configuration: b.portal_configuration,
            api_base: self.api_base.clone(),
            http: self.http.clone(),
        }
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.api_base.as_deref().unwrap_or(STRIPE_API))
    }

    /// The set-up calls the admin page makes, with a key that is not yet saved.
    pub fn setup<'a>(&'a self, key: &'a str) -> StripeSetup<'a> {
        StripeSetup { stripe: self, key }
    }

    /// Whether this ring sells the Club plan. All three are needed: a key to
    /// open the checkout, a price to sell, and the webhook secret, without
    /// which a club would pay and never be told it had. Until then nothing is
    /// held back from anyone.
    pub fn sells_club_plan(&self) -> bool {
        self.secret_key.is_some()
            && self.webhook_secret.is_some()
            && (self.club_price_month.is_some() || self.club_price_year.is_some())
    }

    /// The price for `"month"` or `"year"`, when this ring sells that one.
    pub fn club_price(&self, interval: &str) -> Option<&str> {
        match interval {
            "month" => self.club_price_month.as_deref(),
            "year" => self.club_price_year.as_deref(),
            _ => None,
        }
    }

    /// Stripe's page for subscribing a club. The club's id rides on the
    /// subscription itself, so every later event about it names the club
    /// without our having to remember the session.
    pub async fn create_subscription_checkout(&self, c: &SubscriptionCheckout<'_>) -> anyhow::Result<String> {
        let key = self.secret_key.as_deref().ok_or_else(|| anyhow::anyhow!("Stripe is not configured"))?;
        let club = c.club_id.to_string();
        let trial_end = c.trial_end.map(|t| t.to_string());
        let mut form = vec![
            ("mode", "subscription"),
            ("line_items[0][price]", c.price),
            ("line_items[0][quantity]", "1"),
            ("success_url", c.success_url),
            ("cancel_url", c.cancel_url),
            ("client_reference_id", club.as_str()),
            ("metadata[fishers_club_id]", club.as_str()),
            ("subscription_data[metadata][fishers_club_id]", club.as_str()),
            // Founding-club and partner codes, made in Stripe's dashboard.
            ("allow_promotion_codes", "true"),
        ];
        match (c.customer, c.email) {
            (Some(customer), _) => form.push(("customer", customer)),
            (None, Some(email)) => form.push(("customer_email", email)),
            (None, None) => {}
        }
        // Subscribing inside the free period does not cut it short: the first
        // charge waits for the day it would have ended.
        if let Some(t) = trial_end.as_deref() {
            form.push(("subscription_data[trial_end]", t));
        }
        let session: StripeSession = self.post(key, &self.url(CHECKOUT_SESSIONS_URL), &form).await?;
        info!(club_id = %c.club_id, session = %session.id, "opened a Club plan checkout");
        session.url.ok_or_else(|| anyhow::anyhow!("Stripe returned a checkout session with no page"))
    }

    /// Stripe's own page for the card, invoices, switching monthly or yearly,
    /// and cancelling. Theirs, so none of it is ours to build or get wrong.
    pub async fn create_billing_portal(&self, customer: &str, return_url: &str) -> anyhow::Result<String> {
        let key = self.secret_key.as_deref().ok_or_else(|| anyhow::anyhow!("Stripe is not configured"))?;
        let mut form = vec![("customer", customer), ("return_url", return_url)];
        if let Some(c) = self.portal_configuration.as_deref() {
            form.push(("configuration", c));
        }
        let session: StripeSession = self.post(key, &self.url(BILLING_PORTAL_URL), &form).await?;
        session.url.ok_or_else(|| anyhow::anyhow!("Stripe returned a billing page with no address"))
    }

    async fn post<T: serde::de::DeserializeOwned>(&self, key: &str, url: &str, form: &[(&str, &str)]) -> anyhow::Result<T> {
        let response = self
            .http
            .post(url)
            .bearer_auth(key)
            .timeout(std::time::Duration::from_secs(STRIPE_TIMEOUT_SECS))
            .form(form)
            .send()
            .await?;
        let status = response.status();
        let body = response.text().await?;
        if !status.is_success() {
            warn!(%status, url, "Stripe refused a request");
            anyhow::bail!("Stripe said no ({status}): {}", stripe_error(&body));
        }
        Ok(serde_json::from_str(&body)?)
    }

    pub fn is_configured(&self) -> bool {
        self.secret_key.is_some()
    }

    /// Whether a card can actually be taken end to end.
    ///
    /// Both halves are needed and they fail differently: no secret key and
    /// nothing is ever charged; no publishable key and the browser cannot put
    /// a card form on the screen to charge it with. Offering a card form that
    /// cannot work is worse than not offering one.
    pub fn can_take_cards(&self) -> bool {
        self.secret_key.is_some() && self.publishable_key.is_some()
    }

    /// Open a payment at Stripe and hand back the client secret the app needs
    /// to confirm it.
    ///
    /// Our own payment id goes into the intent's metadata *and* is used as the
    /// idempotency key. The metadata is what the webhook reads to know which
    /// row it is settling; the idempotency key is what stops a double tap, or a
    /// retried request, opening a second payment for the same thing — Stripe
    /// returns the original intent instead of creating another.
    pub async fn create_payment_intent(
        &self,
        payment_id: Uuid,
        req: &CreatePaymentIntentRequest,
    ) -> anyhow::Result<PaymentIntentResponse> {
        let currency = req
            .currency
            .clone()
            .unwrap_or_else(|| "GBP".to_string())
            .to_lowercase();

        let Some(key) = self.secret_key.as_deref() else {
            // No key: local development and CI. Nothing is charged, and the
            // stub secret is obviously not a real one to anybody reading a log.
            info!(
                payment_id = %payment_id,
                amount = req.amount_cents,
                "STRIPE_SECRET_KEY unset — issuing a stub payment intent, nothing will be charged"
            );
            return Ok(PaymentIntentResponse {
                payment_id,
                client_secret: format!("pi_stub_{payment_id}_secret_stub"),
                intent_id: format!("pi_stub_{payment_id}"),
                amount_cents: req.amount_cents,
                currency,
                status: PaymentStatus::Pending,
            });
        };

        let amount = req.amount_cents.to_string();
        let reference = payment_id.to_string();
        let form = [
            ("amount", amount.as_str()),
            ("currency", currency.as_str()),
            // Let Stripe decide which methods to offer from the dashboard
            // rather than pinning the list in code and shipping to change it.
            ("automatic_payment_methods[enabled]", "true"),
            ("metadata[fishers_payment_id]", reference.as_str()),
        ];

        let response = self
            .http
            .post(self.url(PAYMENT_INTENTS_URL))
            .bearer_auth(key)
            .header("Idempotency-Key", idempotency_key(payment_id, Purpose::Intent))
            .timeout(std::time::Duration::from_secs(STRIPE_TIMEOUT_SECS))
            .form(&form)
            .send()
            .await?;

        let status = response.status();
        let body = response.text().await?;
        if !status.is_success() {
            // Stripe's message is safe to log; it describes the request, not
            // the key. The key never appears in an error body.
            warn!(%payment_id, %status, "Stripe refused a payment intent");
            anyhow::bail!("Stripe rejected the payment ({status}): {}", stripe_error(&body));
        }

        let intent: StripeIntent = serde_json::from_str(&body)?;
        let client_secret = intent
            .client_secret
            .ok_or_else(|| anyhow::anyhow!("Stripe returned an intent with no client secret"))?;

        info!(%payment_id, intent = %intent.id, "opened a Stripe payment intent");
        Ok(PaymentIntentResponse {
            payment_id,
            client_secret,
            intent_id: intent.id,
            amount_cents: req.amount_cents,
            currency,
            // Ours, not Stripe's: the money is not ours until the webhook says
            // so, whatever the intent claims at the moment it is created.
            status: PaymentStatus::Pending,
        })
    }

    /// Open a Stripe-hosted checkout page and hand back the URL to send the
    /// payer to.
    ///
    /// Stripe owns the page: the card fields, the wallets, the 3-D Secure
    /// step, the receipts and the localisation are all theirs, and card
    /// details never reach a Fishers origin at all. That is a smaller thing to
    /// maintain than an embedded form and a smaller PCI surface than one.
    ///
    /// Our payment id is the idempotency key and rides in the metadata of both
    /// the session and the payment intent it creates, so whichever webhook
    /// arrives first can find the row it settles.
    pub async fn create_checkout_session(
        &self,
        payment_id: Uuid,
        req: &CreatePaymentIntentRequest,
        what: &CheckoutFor<'_>,
    ) -> anyhow::Result<CheckoutSession> {
        let currency = req
            .currency
            .clone()
            .unwrap_or_else(|| "GBP".to_string())
            .to_lowercase();

        let key = what.with_key.map(own_key::ClubKey::expose).or(self.secret_key.as_deref());
        let Some(key) = key else {
            // No key: local development and CI. Nothing is charged, and the
            // caller sends nobody anywhere.
            info!(
                payment_id = %payment_id,
                amount = req.amount_cents,
                "STRIPE_SECRET_KEY unset — no checkout page, nothing will be charged"
            );
            return Ok(CheckoutSession {
                payment_id,
                url: None,
                session_id: format!("cs_stub_{payment_id}"),
                amount_cents: req.amount_cents,
                currency,
                status: PaymentStatus::Pending,
            });
        };

        let amount = req.amount_cents.to_string();
        let reference = payment_id.to_string();
        let fee = what.application_fee_cents.filter(|f| *f > 0).map(|f| f.to_string());
        let mut form = vec![
            ("mode", "payment"),
            ("success_url", what.success_url),
            ("cancel_url", what.cancel_url),
            ("line_items[0][quantity]", "1"),
            ("line_items[0][price_data][currency]", currency.as_str()),
            ("line_items[0][price_data][unit_amount]", amount.as_str()),
            ("line_items[0][price_data][product_data][name]", what.name),
            ("metadata[fishers_payment_id]", reference.as_str()),
            // Carried onto the intent as well: `payment_intent.succeeded`
            // arrives whether or not the session event does, and it has to be
            // able to name the payment on its own.
            ("payment_intent_data[metadata][fishers_payment_id]", reference.as_str()),
        ];
        // An application fee only exists on a Connect charge.
        if let (Some(fee), Some(_)) = (fee.as_deref(), what.on_account) {
            form.push(("payment_intent_data[application_fee_amount]", fee));
        }

        let mut request = self
            .http
            .post(self.url(CHECKOUT_SESSIONS_URL))
            .bearer_auth(key)
            .header("Idempotency-Key", checkout_key(payment_id, what.on_account))
            .timeout(std::time::Duration::from_secs(STRIPE_TIMEOUT_SECS));
        // A direct charge: the session, the intent and the money are all the
        // club's. Without the header the platform would be the merchant.
        if let Some(account) = what.on_account {
            request = request.header("Stripe-Account", account);
        }
        let response = request.form(&form).send().await?;

        let status = response.status();
        let body = response.text().await?;
        if !status.is_success() {
            let message = own_key::scrub(&stripe_error(&body));
            warn!(%payment_id, %status, message, "Stripe refused a checkout session");
            return Err(own_key::StripeRefused { status: status.as_u16(), message }.into());
        }

        let session: StripeSession = serde_json::from_str(&body)?;
        info!(%payment_id, session = %session.id, "opened a Stripe checkout page");
        Ok(CheckoutSession {
            payment_id,
            url: session.url,
            session_id: session.id,
            amount_cents: req.amount_cents,
            currency,
            // Ours, not Stripe's: the money is not ours until the webhook says
            // so, whatever the session claims at the moment it is created.
            status: PaymentStatus::Pending,
        })
    }

    /// Verify a `Stripe-Signature` header against the raw request body.
    ///
    /// Header shape: `t=1614556800,v1=hex…[,v1=hex…]`. The signed payload is
    /// `"{t}.{body}"`, HMAC-SHA256 with the webhook secret.
    pub fn verify_webhook_signature(
        &self,
        payload: &[u8],
        signature_header: &str,
        now_unix: i64,
    ) -> WebhookVerification {
        verify_signature(self.webhook_secret.as_deref(), payload, signature_header, now_unix)
    }

    /// [`Self::verify_webhook_signature`] for the connected-accounts endpoint.
    pub fn verify_connect_webhook_signature(
        &self,
        payload: &[u8],
        signature_header: &str,
        now_unix: i64,
    ) -> WebhookVerification {
        verify_signature(self.connect_webhook_secret.as_deref(), payload, signature_header, now_unix)
    }
}

/// `Stripe-Signature` against one endpoint's secret.
pub fn verify_signature(
    secret: Option<&str>,
    payload: &[u8],
    signature_header: &str,
    now_unix: i64,
) -> WebhookVerification {
    let Some(secret) = secret else {
        return WebhookVerification::Unconfigured;
    };

    let mut timestamp: Option<i64> = None;
    let mut candidates: Vec<&str> = Vec::new();
    for part in signature_header.split(',') {
        match part.trim().split_once('=') {
            Some(("t", value)) => timestamp = value.parse().ok(),
            Some(("v1", value)) => candidates.push(value),
            _ => {}
        }
    }

    let Some(timestamp) = timestamp else {
        return WebhookVerification::BadSignature("no timestamp in signature header");
    };
    if (now_unix - timestamp).abs() > MAX_SIGNATURE_AGE_SECS {
        return WebhookVerification::BadSignature("signature timestamp is outside the window");
    }
    if candidates.is_empty() {
        return WebhookVerification::BadSignature("no v1 signature in header");
    }

    let mut mac = match HmacSha256::new_from_slice(secret.as_bytes()) {
        Ok(mac) => mac,
        Err(_) => return WebhookVerification::BadSignature("unusable webhook secret"),
    };
    mac.update(timestamp.to_string().as_bytes());
    mac.update(b".");
    mac.update(payload);
    let expected = mac.finalize().into_bytes();

    for candidate in candidates {
        if let Ok(bytes) = hex::decode(candidate) {
            // `ct_eq` via the MAC type: constant time, no early return.
            if bytes.len() == expected.len()
                && bytes
                    .iter()
                    .zip(expected.iter())
                    .fold(0u8, |acc, (a, b)| acc | (a ^ b))
                    == 0
            {
                return WebhookVerification::Ok;
            }
        }
    }
    WebhookVerification::BadSignature("signature did not match")
}

/// What the checkout page is for, in the payer's words and ours.
pub struct CheckoutFor<'a> {
    /// The line on Stripe's page and on the receipt — "Finals day ticket".
    pub name: &'a str,
    /// Where Stripe returns them when they have paid, and when they give up.
    pub success_url: &'a str,
    pub cancel_url: &'a str,
    /// The club's connected account (`acct_…`) to charge on, or `None` for
    /// the platform's own. Chosen by the server from the club the payment is
    /// for, never from anything the browser sent.
    pub on_account: Option<&'a str>,
    /// The club's own restricted key, when the club takes cards that way. The
    /// checkout is then opened on the club's own account with its key, with
    /// no `Stripe-Account` header. Never both this and `on_account`.
    pub with_key: Option<&'a own_key::ClubKey>,
    /// The platform's commission on a Connect payment, in minor units: taken
    /// by Stripe from the club's payment as an application fee. `None` for an
    /// own-key payment, whose commission is invoiced monthly instead.
    pub application_fee_cents: Option<i64>,
}

/// A checkout page, opened.
#[derive(Debug, Clone, serde::Serialize)]
pub struct CheckoutSession {
    pub payment_id: Uuid,
    /// Where to send the payer. `None` when Stripe is not configured, which is
    /// how the caller knows to say so rather than redirect to nowhere.
    pub url: Option<String>,
    pub session_id: String,
    pub amount_cents: i32,
    pub currency: String,
    pub status: PaymentStatus,
}

/// What a Club plan checkout is for.
pub struct SubscriptionCheckout<'a> {
    pub club_id: Uuid,
    pub price: &'a str,
    /// The club's Stripe customer from an earlier subscription, so its cards
    /// and invoices stay in one place.
    pub customer: Option<&'a str>,
    /// Otherwise the secretary's address, to start the customer with.
    pub email: Option<&'a str>,
    /// Unix time the free period ends, when it has not yet.
    pub trial_end: Option<i64>,
    pub success_url: &'a str,
    pub cancel_url: &'a str,
}

/// A club's subscription as a `customer.subscription.*` event describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionUpdate {
    pub club_id: Uuid,
    pub customer: String,
    pub subscription_id: String,
    pub status: String,
    pub interval: Option<String>,
    pub current_period_end: Option<i64>,
    pub cancel_at_period_end: bool,
    /// The price's list amount in minor units (times the quantity), and its currency.
    pub unit_amount: Option<i64>,
    pub currency: Option<String>,
    /// When Stripe made the event: the newest wins.
    pub event_created: i64,
}

/// Read a `customer.subscription.*` event. `None` for any other event, and for
/// a subscription that is not a club's (no `fishers_club_id` on it).
///
/// Stripe moved `current_period_end` from the subscription onto its items in
/// 2025; both places are read, so the API version on the account doesn't matter.
pub fn subscription_update(event: &serde_json::Value) -> Option<SubscriptionUpdate> {
    if !event["type"].as_str()?.starts_with("customer.subscription.") {
        return None;
    }
    let sub = &event["data"]["object"];
    let item = &sub["items"]["data"][0];
    Some(SubscriptionUpdate {
        club_id: sub["metadata"]["fishers_club_id"].as_str()?.parse().ok()?,
        customer: sub["customer"].as_str()?.to_string(),
        subscription_id: sub["id"].as_str()?.to_string(),
        status: sub["status"].as_str()?.to_string(),
        interval: item["price"]["recurring"]["interval"]
            .as_str()
            .or(sub["plan"]["interval"].as_str())
            .map(str::to_string),
        current_period_end: sub["current_period_end"].as_i64().or(item["current_period_end"].as_i64()),
        // Newer accounts cancel with a date in `cancel_at` instead of the flag.
        cancel_at_period_end: sub["cancel_at_period_end"].as_bool().unwrap_or(false) || sub["cancel_at"].is_i64(),
        unit_amount: item["price"]["unit_amount"]
            .as_i64()
            .map(|a| a * item["quantity"].as_i64().unwrap_or(1)),
        currency: item["price"]["currency"].as_str().map(str::to_string),
        event_created: event["created"].as_i64()?,
    })
}

#[derive(serde::Deserialize)]
struct StripeSession {
    id: String,
    url: Option<String>,
}

/// The three fields we read back. Stripe sends a great deal more.
#[derive(serde::Deserialize)]
struct StripeIntent {
    id: String,
    client_secret: Option<String>,
}

/// Stripe's own words for what went wrong, for the log and the error we raise.
fn stripe_error(body: &str) -> String {
    serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| {
            v.get("error")
                .and_then(|e| e.get("message"))
                .and_then(|m| m.as_str())
                .map(str::to_string)
        })
        .unwrap_or_else(|| "no reason given".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signed(secret: &str, timestamp: i64, body: &[u8]) -> String {
        let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).unwrap();
        mac.update(timestamp.to_string().as_bytes());
        mac.update(b".");
        mac.update(body);
        format!("t={timestamp},v1={}", hex::encode(mac.finalize().into_bytes()))
    }

    fn client(secret: Option<&str>) -> StripeClient {
        StripeClient {
            secret_key: None,
            webhook_secret: secret.map(str::to_string),
            ..StripeClient::default()
        }
    }

    #[test]
    fn one_payment_gets_a_different_key_for_each_endpoint() {
        let payment = Uuid::new_v4();
        let intent = idempotency_key(payment, Purpose::Intent);
        let checkout = idempotency_key(payment, Purpose::Checkout);

        // Stripe refuses a key reused on a different endpoint, so a payment
        // row opened for an intent and retried as a checkout must not carry
        // the key it already spent.
        assert_ne!(intent, checkout);
        // Both still name the payment, so a retry of the same thing is still
        // the same key and still cannot charge twice.
        assert!(intent.starts_with(&payment.to_string()));
        assert!(checkout.starts_with(&payment.to_string()));
        assert_eq!(intent, idempotency_key(payment, Purpose::Intent));
    }

    #[test]
    fn a_correct_signature_verifies() {
        let body = br#"{"id":"evt_1","type":"payment_intent.succeeded"}"#;
        let header = signed("whsec_test", 1_700_000_000, body);
        assert_eq!(
            client(Some("whsec_test")).verify_webhook_signature(body, &header, 1_700_000_010),
            WebhookVerification::Ok
        );
    }

    #[test]
    fn a_tampered_body_does_not_verify() {
        let body = br#"{"amount":100}"#;
        let header = signed("whsec_test", 1_700_000_000, body);
        let tampered = br#"{"amount":999}"#;
        assert!(matches!(
            client(Some("whsec_test")).verify_webhook_signature(tampered, &header, 1_700_000_010),
            WebhookVerification::BadSignature(_)
        ));
    }

    #[test]
    fn another_secret_does_not_verify() {
        let body = br#"{"amount":100}"#;
        let header = signed("whsec_attacker", 1_700_000_000, body);
        assert!(matches!(
            client(Some("whsec_test")).verify_webhook_signature(body, &header, 1_700_000_010),
            WebhookVerification::BadSignature(_)
        ));
    }

    #[test]
    fn a_replayed_signature_expires() {
        let body = br#"{"amount":100}"#;
        let header = signed("whsec_test", 1_700_000_000, body);
        assert!(matches!(
            client(Some("whsec_test")).verify_webhook_signature(body, &header, 1_700_099_999),
            WebhookVerification::BadSignature(_)
        ));
    }

    #[test]
    fn a_missing_secret_is_reported_rather_than_waved_through() {
        assert_eq!(
            client(None).verify_webhook_signature(b"{}", "t=1,v1=aa", 1),
            WebhookVerification::Unconfigured
        );
    }

    fn subscription_event(kind: &str, object: serde_json::Value) -> serde_json::Value {
        serde_json::json!({ "id": "evt_1", "type": kind, "created": 1_800_000_000, "data": { "object": object } })
    }

    #[test]
    fn a_club_subscription_event_is_read() {
        let club = Uuid::new_v4();
        let event = subscription_event("customer.subscription.updated", serde_json::json!({
            "id": "sub_1", "customer": "cus_1", "status": "active", "cancel_at_period_end": false,
            "metadata": { "fishers_club_id": club.to_string() },
            // The 2025+ shape: the period end and the price on the item.
            "items": { "data": [{ "current_period_end": 1_802_000_000, "quantity": 1,
                "price": { "unit_amount": 6000, "currency": "gbp", "recurring": { "interval": "year" } } }] }
        }));
        assert_eq!(subscription_update(&event), Some(SubscriptionUpdate {
            club_id: club,
            customer: "cus_1".into(),
            subscription_id: "sub_1".into(),
            status: "active".into(),
            interval: Some("year".into()),
            current_period_end: Some(1_802_000_000),
            cancel_at_period_end: false,
            unit_amount: Some(6000),
            currency: Some("gbp".into()),
            event_created: 1_800_000_000,
        }));
    }

    #[test]
    fn the_older_shape_and_a_scheduled_cancel_are_read_too() {
        let club = Uuid::new_v4();
        let event = subscription_event("customer.subscription.updated", serde_json::json!({
            "id": "sub_1", "customer": "cus_1", "status": "active",
            "current_period_end": 1_801_000_000, "plan": { "interval": "month" },
            "cancel_at_period_end": false, "cancel_at": 1_801_000_000,
            "metadata": { "fishers_club_id": club.to_string() }, "items": { "data": [] }
        }));
        let update = subscription_update(&event).unwrap();
        assert_eq!(update.interval.as_deref(), Some("month"));
        assert_eq!(update.current_period_end, Some(1_801_000_000));
        assert!(update.cancel_at_period_end);
    }

    #[test]
    fn other_events_and_other_subscriptions_are_not_a_club_plan() {
        let object = serde_json::json!({ "id": "sub_1", "customer": "cus_1", "status": "active", "metadata": {} });
        assert_eq!(subscription_update(&subscription_event("customer.subscription.updated", object.clone())), None);
        assert_eq!(subscription_update(&subscription_event("payment_intent.succeeded", object)), None);
    }

    #[test]
    fn the_plan_is_sold_only_with_a_key_a_price_and_a_webhook_secret() {
        let mut c = client(Some("whsec_test"));
        assert!(!c.sells_club_plan());
        c.secret_key = Some("sk_test_x".into());
        assert!(!c.sells_club_plan(), "no price yet");
        c.club_price_year = Some("price_y".into());
        assert!(c.sells_club_plan());
        assert_eq!(c.club_price("year"), Some("price_y"));
        assert_eq!(c.club_price("month"), None);
        c.webhook_secret = None;
        assert!(!c.sells_club_plan(), "a club would pay and never be told");
    }

    #[test]
    fn a_malformed_header_is_rejected() {
        for header in ["", "nonsense", "v1=abcd", "t=notanumber,v1=abcd"] {
            assert!(matches!(
                client(Some("whsec_test")).verify_webhook_signature(b"{}", header, 1_700_000_000),
                WebhookVerification::BadSignature(_)
            ), "accepted {header:?}");
        }
    }
}
