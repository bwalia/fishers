//! How the Club plan is paid for, as the admin page set it up.
//!
//! The admin types the prices and, once, pastes the Stripe secret key. The
//! server makes everything else in Stripe — the plan, its prices, the billing
//! page, the webhook — so nobody who runs this has to learn Stripe's dashboard.
//! A bank account can be given too, for clubs that would rather pay a year by
//! transfer and skip the card fees.
//!
//! Prod runs two API pods. Each keeps a snapshot of the settings and reads the
//! row again every [`REFRESH_SECS`]; the pod that saved them reloads at once.
//! Until the admin page has a key, the vault's `STRIPE_*` values are used as
//! before.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

use fishers_db::repos::billing::{self as repo, BillingSettings};
use fishers_payments::{BillingKeys, StripeClient, StripeSetup};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use tracing::{error, info, warn};

use super::payout_crypto::PayoutCrypto;

const REFRESH_SECS: u64 = 30;
/// Binds the sealed secrets to this use: they don't open as anything else.
const SEALED_FOR: &[u8] = b"club plan billing";

/// The Stripe secrets, sealed together in one column.
#[derive(Serialize, Deserialize)]
struct Secrets {
    secret_key: String,
    webhook_secret: Option<String>,
}

/// Where a club sends a year's payment by bank transfer.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Bank {
    pub account_name: String,
    pub sort_code: String,
    pub account_number: String,
}

/// The settings as one pod last read them.
pub struct Snapshot {
    /// The Club plan's Stripe client.
    pub stripe: StripeClient,
    pub settings: BillingSettings,
    /// Whether the saved key could be unsealed. False after JWT_SECRET rotates
    /// with no PAYOUT_DETAILS_KEY: the admin page asks for the key again.
    pub key_opens: bool,
}

impl Snapshot {
    /// A year by bank transfer: offered once there's a yearly price and an
    /// account to pay it into. Returns the amount and the account.
    pub fn transfer(&self) -> Option<(i64, Bank)> {
        let s = &self.settings;
        Some((s.price_year_amount?, Bank {
            account_name: s.bank_account_name.clone()?,
            sort_code: s.bank_sort_code.clone()?,
            account_number: s.bank_account_number.clone()?,
        }))
    }

    /// Whether clubs can pay for the plan here at all. Until they can, nothing
    /// is held back from anyone.
    pub fn on_sale(&self) -> bool {
        self.stripe.sells_club_plan() || self.transfer().is_some()
    }
}

#[derive(Clone)]
pub struct Billing {
    /// The vault's STRIPE_* values, for a ring the admin page hasn't set up.
    env: StripeClient,
    now: Arc<RwLock<Arc<Snapshot>>>,
    on_sale: Arc<AtomicBool>,
}

impl Billing {
    pub fn new(env: StripeClient) -> Self {
        let first = Snapshot { stripe: env.clone(), settings: BillingSettings::default(), key_opens: false };
        Self {
            on_sale: Arc::new(AtomicBool::new(first.on_sale())),
            now: Arc::new(RwLock::new(Arc::new(first))),
            env,
        }
    }

    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.now.read().expect("billing lock").clone()
    }

    /// The scheduler reads this each tick, so a plan put on sale from the
    /// admin page starts its reminders without a restart.
    pub fn on_sale_flag(&self) -> Arc<AtomicBool> {
        self.on_sale.clone()
    }

    pub async fn reload(&self, pool: &PgPool, crypto: &PayoutCrypto) {
        let settings = match repo::get(pool).await {
            Ok(s) => s.unwrap_or_default(),
            Err(e) => return warn!(error = %e, "could not read the billing settings"),
        };
        let secrets = open(crypto, &settings);
        let key_opens = secrets.is_some();
        let stripe = match secrets {
            Some(secrets) => self.env.for_billing(BillingKeys {
                secret_key: secrets.secret_key,
                webhook_secret: secrets.webhook_secret,
                price_month: settings.price_month_id.clone(),
                price_year: settings.price_year_id.clone(),
                portal_configuration: settings.portal_configuration_id.clone(),
            }),
            None => self.env.clone(),
        };
        let next = Snapshot { stripe, settings, key_opens };
        self.on_sale.store(next.on_sale(), Ordering::Relaxed);
        *self.now.write().expect("billing lock") = Arc::new(next);
    }

    pub fn spawn_refresh(&self, pool: PgPool, crypto: PayoutCrypto) {
        let billing = self.clone();
        tokio::spawn(async move {
            let mut every = tokio::time::interval(std::time::Duration::from_secs(REFRESH_SECS));
            loop {
                every.tick().await;
                billing.reload(&pool, &crypto).await;
            }
        });
    }
}

fn open(crypto: &PayoutCrypto, s: &BillingSettings) -> Option<Secrets> {
    let (sealed, key_id) = (s.secrets_sealed.as_deref()?, s.secrets_key_id.as_deref()?);
    match crypto.open_value(SEALED_FOR, sealed, key_id) {
        Ok(secrets) => Some(secrets),
        Err(e) => {
            // The key that sealed them is gone (JWT_SECRET rotated with no
            // PAYOUT_DETAILS_KEY). The admin page asks for the key again.
            error!(error = %e, "the saved Stripe key can't be opened — enter it again on the admin page");
            None
        }
    }
}

/// What the admin page sends.
#[derive(Debug, Deserialize)]
pub struct SaveBilling {
    /// Only when adding or changing it; absent keeps the saved one.
    pub secret_key: Option<String>,
    /// Pence. `None` stops selling that way.
    pub month_amount: Option<i64>,
    pub year_amount: Option<i64>,
    /// `None` stops offering bank transfer.
    pub bank: Option<Bank>,
}

/// Why a save was refused before anything was changed.
#[derive(Debug)]
pub struct Refused(pub String);

/// Check what was sent, then make or update everything in Stripe. Progress is
/// kept step by step: a failure part way is saved as `problem`, and saving
/// again carries on from there. A new key that Stripe refuses changes nothing.
pub async fn save(
    state: &crate::state::AppState,
    input: SaveBilling,
    brand: &str,
    web_base: &str,
) -> Result<BillingSettings, SaveError> {
    for amount in [input.month_amount, input.year_amount].into_iter().flatten() {
        // Stripe's floor for a pound charge is 30p; above £1,000 is a typo.
        if !(50..=100_000).contains(&amount) {
            return Err(Refused("Prices must be between £0.50 and £1,000.".into()).into());
        }
    }
    let bank = input.bank.map(clean_bank).transpose().map_err(Refused)?;
    let new_key = input.secret_key.map(|k| k.trim().to_string()).filter(|k| !k.is_empty());
    if let Some(k) = &new_key {
        check_key(k).map_err(Refused)?;
    }

    let mut s = repo::get(&state.pool).await?.unwrap_or_default();
    if s.currency.is_empty() {
        s.currency = "gbp".into();
    }
    let saved = open(&state.payout_crypto, &s);
    let stripe = state.billing.env.clone();

    // A new key has to open an account before anything else is touched.
    let account = match &new_key {
        Some(k) => Some(
            stripe
                .setup(k)
                .account()
                .await
                .map_err(|e| Refused(format!("Stripe didn't accept that key: {e}")))?,
        ),
        None => None,
    };

    s.bank_account_name = bank.as_ref().map(|b| b.account_name.clone());
    s.bank_sort_code = bank.as_ref().map(|b| b.sort_code.clone());
    s.bank_account_number = bank.as_ref().map(|b| b.account_number.clone());

    let key = new_key.clone().or_else(|| saved.as_ref().map(|x| x.secret_key.clone()));
    let Some(key) = key else {
        // No Stripe: the prices are for bank transfer alone.
        s.price_month_amount = input.month_amount;
        s.price_year_amount = input.year_amount;
        s.problem = None;
        repo::save(&state.pool, &s).await?;
        state.billing.reload(&state.pool, &state.payout_crypto).await;
        return Ok(s);
    };

    let mut webhook_secret = saved.as_ref().and_then(|x| x.webhook_secret.clone());
    let old_key = saved.as_ref().map(|x| x.secret_key.as_str());
    let run = Sync {
        setup: stripe.setup(&key),
        old: old_key.filter(|k| *k != key).map(|k| stripe.setup(k)),
        brand,
        web_base,
    };
    let result = run.go(&mut s, &mut webhook_secret, account, &key, input.month_amount, input.year_amount).await;
    s.problem = result.err().map(|e| e.to_string());
    let (sealed, key_id) = state.payout_crypto.seal_value(SEALED_FOR, &Secrets { secret_key: key.clone(), webhook_secret });
    s.secrets_sealed = Some(sealed);
    s.secrets_key_id = Some(key_id);
    s.key_hint = Some(hint(&key));
    repo::save(&state.pool, &s).await?;
    state.billing.reload(&state.pool, &state.payout_crypto).await;
    info!(problem = ?s.problem, "Club plan billing saved");
    Ok(s)
}

#[derive(Debug)]
pub enum SaveError {
    Refused(String),
    Db(sqlx::Error),
}

impl From<Refused> for SaveError {
    fn from(r: Refused) -> Self {
        Self::Refused(r.0)
    }
}

impl From<sqlx::Error> for SaveError {
    fn from(e: sqlx::Error) -> Self {
        Self::Db(e)
    }
}

struct Sync<'a> {
    setup: StripeSetup<'a>,
    /// The key being replaced, to tidy up its webhook.
    old: Option<StripeSetup<'a>>,
    brand: &'a str,
    web_base: &'a str,
}

impl Sync<'_> {
    async fn go(
        &self,
        s: &mut BillingSettings,
        webhook_secret: &mut Option<String>,
        account: Option<fishers_payments::StripeAccount>,
        key: &str,
        month: Option<i64>,
        year: Option<i64>,
    ) -> anyhow::Result<()> {
        let account = match account {
            Some(a) => a,
            None => self.setup.account().await.map_err(|e| anyhow::anyhow!("Couldn't reach your Stripe account: {e}"))?,
        };
        let live = key.contains("_live_");
        if s.account_id.as_deref() != Some(account.id.as_str()) || s.livemode != Some(live) {
            // Another account, or test and live: nothing made before exists there.
            if let (Some(old), Some(endpoint)) = (&self.old, s.webhook_endpoint_id.as_deref()) {
                if let Err(e) = old.delete_webhook(endpoint).await {
                    warn!(error = %e, "couldn't remove the old account's webhook");
                }
            }
            s.product_id = None;
            s.price_month_id = None;
            s.price_year_id = None;
            s.portal_configuration_id = None;
            s.webhook_endpoint_id = None;
            *webhook_secret = None;
        }
        s.account_id = Some(account.id);
        s.account_name = account.name;
        s.livemode = Some(live);
        s.charges_enabled = Some(account.charges_enabled);

        let product = match s.product_id.clone() {
            Some(p) => p,
            None => {
                let p = self
                    .setup
                    .create_product(&format!("{} Club plan", self.brand))
                    .await
                    .map_err(|e| anyhow::anyhow!("Couldn't make the Club plan in Stripe: {e}"))?;
                s.product_id = Some(p.clone());
                p
            }
        };

        let currency = s.currency.clone();
        self.price(&product, &currency, "month", &mut s.price_month_id, &mut s.price_month_amount, month).await?;
        self.price(&product, &currency, "year", &mut s.price_year_id, &mut s.price_year_amount, year).await?;

        let prices: Vec<&str> = [&s.price_month_id, &s.price_year_id].into_iter().flatten().map(String::as_str).collect();
        if !prices.is_empty() {
            let portal = self
                .setup
                .save_portal(
                    s.portal_configuration_id.as_deref(),
                    &product,
                    &prices,
                    &format!("{}/privacy", self.web_base),
                    &format!("{}/terms", self.web_base),
                )
                .await
                .map_err(|e| anyhow::anyhow!("Couldn't set up the billing page: {e}"))?;
            s.portal_configuration_id = Some(portal);
        }

        self.webhook(s, webhook_secret)
            .await
            .map_err(|e| anyhow::anyhow!("Couldn't set up payment notifications (the webhook): {e}"))
    }

    /// Make a new price when the amount changed, then retire the old one.
    /// Stripe can't edit a price, and an archived one keeps charging the clubs
    /// already on it: a price change is for new subscribers only.
    async fn price(
        &self,
        product: &str,
        currency: &str,
        interval: &str,
        id: &mut Option<String>,
        amount: &mut Option<i64>,
        wanted: Option<i64>,
    ) -> anyhow::Result<()> {
        if price_unchanged(id.as_deref(), *amount, wanted) {
            return Ok(());
        }
        let made = match wanted {
            Some(a) => Some(
                self.setup
                    .create_price(product, currency, a, interval)
                    .await
                    .map_err(|e| anyhow::anyhow!("Couldn't set the {interval}ly price: {e}"))?,
            ),
            None => None,
        };
        if let Some(old) = id.take() {
            if let Err(e) = self.setup.archive_price(&old).await {
                warn!(error = %e, price = %old, "couldn't retire an old Club plan price");
            }
        }
        *id = made;
        *amount = wanted;
        Ok(())
    }

    /// Keep the endpoint we made while it's still there; otherwise clear out
    /// any for our address (their secrets are lost to us) and make a new one.
    async fn webhook(&self, s: &mut BillingSettings, secret: &mut Option<String>) -> anyhow::Result<()> {
        let url = format!("{}/api/v1/payments/webhook", self.web_base);
        let endpoints = self.setup.webhook_endpoints().await?;
        let ours = s.webhook_endpoint_id.as_deref();
        if secret.is_some() && endpoints.iter().any(|(id, u)| Some(id.as_str()) == ours && *u == url) {
            return Ok(());
        }
        for (id, _) in endpoints.iter().filter(|(_, u)| *u == url) {
            self.setup.delete_webhook(id).await?;
        }
        let (id, signing) = self.setup.create_webhook(&url, &format!("{} Club plan", self.brand)).await?;
        s.webhook_endpoint_id = Some(id);
        *secret = Some(signing);
        Ok(())
    }
}

/// Nothing to do: the same amount, and a price exactly when one is wanted.
fn price_unchanged(id: Option<&str>, amount: Option<i64>, wanted: Option<i64>) -> bool {
    amount == wanted && id.is_some() == wanted.is_some()
}

fn check_key(key: &str) -> Result<(), String> {
    let ok_prefix = ["sk_live_", "sk_test_", "rk_live_", "rk_test_"].iter().any(|p| key.starts_with(p));
    if key.starts_with("pk_") {
        return Err("That's the publishable key. Paste the secret key — it starts with sk_.".into());
    }
    if !ok_prefix || key.len() < 20 || key.chars().any(char::is_whitespace) {
        return Err("That doesn't look like a Stripe secret key. It starts with sk_live_ or sk_test_.".into());
    }
    Ok(())
}

/// "sk_live_…a1b2": recognisable, not usable.
fn hint(key: &str) -> String {
    format!("{}…{}", &key[..8], &key[key.len() - 4..])
}

fn clean_bank(b: Bank) -> Result<Bank, String> {
    let digits = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
    let sort_code = digits(&b.sort_code);
    let account_number = digits(&b.account_number);
    let account_name = b.account_name.trim().to_string();
    if account_name.is_empty() || account_name.chars().count() > 70 {
        return Err("Give the name on the bank account.".into());
    }
    if sort_code.len() != 6 || b.sort_code.chars().any(|c| !(c.is_ascii_digit() || c == '-' || c == ' ')) {
        return Err("A sort code is six digits, like 12-34-56.".into());
    }
    if account_number.len() != 8 || b.account_number.chars().any(|c| !(c.is_ascii_digit() || c == ' ')) {
        return Err("An account number is eight digits.".into());
    }
    Ok(Bank {
        account_name,
        sort_code: format!("{}-{}-{}", &sort_code[..2], &sort_code[2..4], &sort_code[4..]),
        account_number,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_price_is_remade_only_when_it_changes() {
        assert!(price_unchanged(Some("price_1"), Some(600), Some(600)));
        assert!(price_unchanged(None, None, None));
        assert!(!price_unchanged(Some("price_1"), Some(600), Some(500)), "new amount");
        assert!(!price_unchanged(Some("price_1"), Some(600), None), "stop selling it");
        // Set for bank transfer before Stripe was connected: still to make.
        assert!(!price_unchanged(None, Some(6000), Some(6000)));
    }

    #[test]
    fn keys_are_checked_before_stripe_is_asked() {
        assert!(check_key("sk_test_51AbCdEfGhIjKlMnOp").is_ok());
        assert!(check_key("rk_live_51AbCdEfGhIjKlMnOp").is_ok());
        assert!(check_key("pk_live_51AbCdEfGhIjKlMnOp").unwrap_err().contains("publishable"));
        assert!(check_key("sk_test_short").is_err());
        assert!(check_key("whsec_51AbCdEfGhIjKlMnOp").is_err());
        assert_eq!(hint("sk_live_51AbCdEfGhIjKlMnOpa1b2"), "sk_live_…a1b2");
    }

    #[test]
    fn bank_details_are_tidied_and_checked() {
        let b = clean_bank(Bank { account_name: " Gully Ltd ".into(), sort_code: "12 34 56".into(), account_number: "1234 5678".into() }).unwrap();
        assert_eq!((b.account_name.as_str(), b.sort_code.as_str(), b.account_number.as_str()), ("Gully Ltd", "12-34-56", "12345678"));
        assert!(clean_bank(Bank { account_name: "X".into(), sort_code: "12345".into(), account_number: "12345678".into() }).is_err());
        assert!(clean_bank(Bank { account_name: "X".into(), sort_code: "123456".into(), account_number: "1234567a".into() }).is_err());
        assert!(clean_bank(Bank { account_name: "".into(), sort_code: "123456".into(), account_number: "12345678".into() }).is_err());
    }

    #[test]
    fn the_secrets_open_only_as_billing_secrets() {
        let crypto = PayoutCrypto::new(None, "jwt");
        let (sealed, id) = crypto.seal_value(SEALED_FOR, &Secrets { secret_key: "sk_test_x".into(), webhook_secret: Some("whsec_y".into()) });
        let s = BillingSettings { secrets_sealed: Some(sealed.clone()), secrets_key_id: Some(id.clone()), ..Default::default() };
        assert_eq!(open(&crypto, &s).unwrap().secret_key, "sk_test_x");
        assert!(crypto.open_value::<Secrets>(uuid::Uuid::nil().as_bytes(), &sealed, &id).is_err());
        assert!(!sealed.windows(9).any(|w| w == b"sk_test_x"), "plaintext leaked");
    }
}
