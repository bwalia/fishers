//! A club's own restricted Stripe key (`rk_…`), the default way a club takes
//! cards. See `docs/CLUB_OWN_STRIPE_KEY_PLAN.md`.
//!
//! The key arrives once, from the secretary, is checked here against Stripe,
//! and goes to Vault. It never reaches the database, a reply or a log line:
//! [`ClubKey`] cannot be printed, and [`scrub`] takes any key out of the text
//! Stripe sends back before that text goes anywhere.

use serde_json::Value;
use tracing::{info, warn};
use uuid::Uuid;

use crate::{StripeClient, STRIPE_TIMEOUT_SECS};

/// A club's restricted key. Printing it, in a log or a `{:?}`, shows only the
/// mode and the last four characters; the key itself is reached through
/// [`ClubKey::expose`], and only to send it to Stripe.
#[derive(Clone, PartialEq, Eq)]
pub struct ClubKey(String);

impl ClubKey {
    pub fn expose(&self) -> &str {
        &self.0
    }
    pub fn last4(&self) -> String {
        let n = self.0.len();
        self.0[n.saturating_sub(4)..].to_string()
    }
    pub fn livemode(&self) -> bool {
        self.0.starts_with("rk_live_")
    }
}

impl std::fmt::Debug for ClubKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mode = if self.livemode() { "live" } else { "test" };
        write!(f, "ClubKey(rk_{mode}_…{})", self.last4())
    }
}

impl Drop for ClubKey {
    /// Overwrite the key in memory once it is no longer needed.
    fn drop(&mut self) {
        let mut bytes = std::mem::take(&mut self.0).into_bytes();
        bytes.iter_mut().for_each(|b| *b = 0);
        std::hint::black_box(&bytes);
    }
}

/// Which keys a ring takes: test keys everywhere but production.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyMode {
    Test,
    Live,
}

/// Why a key was refused before it was ever sent to Stripe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyRefusal {
    /// `sk_…`: full access. Never taken, owner decision D1.
    Unrestricted,
    /// `pk_…`: the publishable key, which cannot do anything server-side.
    Publishable,
    /// A live key on a test ring, or the other way about.
    WrongMode { wanted: KeyMode },
    /// Not a Stripe key at all.
    Malformed,
}

impl KeyRefusal {
    /// What the secretary reads.
    pub fn message(&self) -> &'static str {
        match self {
            Self::Unrestricted => "That is a full secret key (sk_…). Create a restricted key (rk_…) with only the permissions listed, and use that.",
            Self::Publishable => "That is a publishable key (pk_…). Paste a restricted key (rk_…).",
            Self::WrongMode { wanted: KeyMode::Test } => "This site takes test keys only (rk_test_…).",
            Self::WrongMode { wanted: KeyMode::Live } => "This site takes live keys only (rk_live_…).",
            Self::Malformed => "That doesn't look like a Stripe restricted key. It starts rk_test_ or rk_live_.",
        }
    }
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unrestricted => "unrestricted_key",
            Self::Publishable => "publishable_key",
            Self::WrongMode { .. } => "wrong_key_mode",
            Self::Malformed => "not_a_key",
        }
    }
}

/// Check the shape of a pasted key, and that this ring takes its mode.
pub fn parse_key(raw: &str, ring: KeyMode) -> Result<ClubKey, KeyRefusal> {
    let key = raw.trim();
    if key.starts_with("sk_") {
        return Err(KeyRefusal::Unrestricted);
    }
    if key.starts_with("pk_") {
        return Err(KeyRefusal::Publishable);
    }
    let (mode, rest) = if let Some(rest) = key.strip_prefix("rk_test_") {
        (KeyMode::Test, rest)
    } else if let Some(rest) = key.strip_prefix("rk_live_") {
        (KeyMode::Live, rest)
    } else {
        return Err(KeyRefusal::Malformed);
    };
    if rest.len() < 16 || rest.len() > 255 || !rest.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(KeyRefusal::Malformed);
    }
    if mode != ring {
        return Err(KeyRefusal::WrongMode { wanted: ring });
    }
    Ok(ClubKey(key.to_string()))
}

/// Take every Stripe secret out of a piece of text — Stripe's error messages
/// quote the key they were sent — before it is logged or shown.
pub fn scrub(text: &str) -> String {
    const PREFIXES: [&str; 6] = ["rk_live_", "rk_test_", "sk_live_", "sk_test_", "whsec_", "rk_"];
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    'outer: while !rest.is_empty() {
        for p in PREFIXES {
            if rest.starts_with(p) {
                let tail = rest[p.len()..]
                    .find(|c: char| !(c.is_ascii_alphanumeric() || c == '*'))
                    .unwrap_or(rest.len() - p.len());
                out.push_str(p);
                out.push_str("***");
                rest = &rest[p.len() + tail..];
                continue 'outer;
            }
        }
        let c = rest.chars().next().expect("not empty");
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// Stripe said no, with the HTTP status kept so a caller can tell a key that
/// no longer works (401, 403) from anything else.
#[derive(Debug)]
pub struct StripeRefused {
    pub status: u16,
    /// Stripe's own message, already scrubbed of keys.
    pub message: String,
}

impl std::fmt::Display for StripeRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Stripe refused ({}): {}", self.status, self.message)
    }
}

impl std::error::Error for StripeRefused {}

impl StripeRefused {
    /// The key itself is the problem: deleted, rolled, or missing a permission.
    pub fn key_is_broken(&self) -> bool {
        matches!(self.status, 401 | 403)
    }
}

/// The account a club's key belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnAccount {
    pub id: String,
    pub name: Option<String>,
}

/// The club's webhook endpoint, made with its own key.
pub struct OwnWebhook {
    pub id: String,
    /// `whsec_…`. Stripe shows it this once; it goes straight to Vault.
    pub secret: ClubKeySecret,
}

/// A webhook signing secret, as unprintable as the key.
#[derive(Clone, PartialEq, Eq)]
pub struct ClubKeySecret(String);

impl ClubKeySecret {
    pub fn new(s: String) -> Self {
        Self(s)
    }
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for ClubKeySecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ClubKeySecret(whsec_***)")
    }
}

impl ClubKey {
    /// Rebuild a key read back from Vault. It was checked when it was saved.
    pub fn from_vault(s: String) -> Self {
        Self(s)
    }
}

/// The events a club's own webhook endpoint is sent.
pub const OWN_WEBHOOK_EVENTS: [&str; 7] = [
    "checkout.session.completed",
    "checkout.session.async_payment_succeeded",
    "checkout.session.expired",
    "payment_intent.payment_failed",
    "charge.refunded",
    "charge.dispute.created",
    "charge.dispute.closed",
];

impl StripeClient {
    async fn own_call(
        &self,
        key: &ClubKey,
        method: reqwest::Method,
        path: &str,
        form: &[(&str, String)],
    ) -> Result<Value, StripeRefused> {
        let mut request = self
            .http
            .request(method.clone(), self.url(path))
            .bearer_auth(key.expose())
            .timeout(std::time::Duration::from_secs(STRIPE_TIMEOUT_SECS));
        request = if method == reqwest::Method::GET || method == reqwest::Method::DELETE {
            request
        } else {
            request.form(form)
        };
        let response = request.send().await.map_err(|e| StripeRefused {
            status: 0,
            message: scrub(&e.to_string()),
        })?;
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        if !status.is_success() {
            let message = scrub(&crate::stripe_error(&body));
            warn!(%status, path, message, "Stripe refused a club-key request");
            return Err(StripeRefused { status: status.as_u16(), message });
        }
        serde_json::from_str(&body).map_err(|e| StripeRefused {
            status: 0,
            message: format!("unreadable reply from Stripe: {e}"),
        })
    }

    /// Whose account the key is for. Needs the key's Account read permission.
    pub async fn own_account(&self, key: &ClubKey) -> Result<OwnAccount, StripeRefused> {
        let v = self.own_call(key, reqwest::Method::GET, "/v1/account", &[]).await?;
        let id = v
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| id.starts_with("acct_"))
            .ok_or(StripeRefused { status: 0, message: "Stripe returned no account".into() })?
            .to_string();
        let name = v
            .pointer("/settings/dashboard/display_name")
            .and_then(Value::as_str)
            .or_else(|| v.pointer("/business_profile/name").and_then(Value::as_str))
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map(str::to_string);
        Ok(OwnAccount { id, name })
    }

    /// Prove the key can open a checkout: open an unpaid one for £1 and expire
    /// it straight away. Nothing is charged and nobody is sent to it.
    pub async fn own_checkout_check(&self, key: &ClubKey, back: &str) -> Result<(), StripeRefused> {
        let v = self
            .own_call(
                key,
                reqwest::Method::POST,
                "/v1/checkout/sessions",
                &[
                    ("mode", "payment".into()),
                    ("success_url", back.to_string()),
                    ("cancel_url", back.to_string()),
                    ("line_items[0][quantity]", "1".into()),
                    ("line_items[0][price_data][currency]", "gbp".into()),
                    ("line_items[0][price_data][unit_amount]", "100".into()),
                    ("line_items[0][price_data][product_data][name]", "Key check (never charged)".into()),
                    ("metadata[fishers_key_check]", "1".into()),
                ],
            )
            .await?;
        if let Some(id) = v.get("id").and_then(Value::as_str) {
            let expire = format!("/v1/checkout/sessions/{id}/expire");
            if let Err(e) = self.own_call(key, reqwest::Method::POST, &expire, &[]).await {
                // The session expires on its own in 24 hours; nothing to charge.
                warn!(error = %e, "could not expire the key-check session");
            }
        }
        Ok(())
    }

    /// The club's own webhook endpoint, pointing back at this server.
    pub async fn own_webhook_create(
        &self,
        key: &ClubKey,
        url: &str,
        club_id: Uuid,
        description: &str,
    ) -> Result<OwnWebhook, StripeRefused> {
        let mut form: Vec<(&str, String)> = vec![
            ("url", url.to_string()),
            ("description", description.to_string()),
            ("metadata[fishers_club_id]", club_id.to_string()),
        ];
        for e in OWN_WEBHOOK_EVENTS {
            form.push(("enabled_events[]", e.to_string()));
        }
        let v = self
            .own_call(key, reqwest::Method::POST, "/v1/webhook_endpoints", &form)
            .await?;
        let id = v.get("id").and_then(Value::as_str).map(str::to_string);
        let secret = v.get("secret").and_then(Value::as_str).map(str::to_string);
        match (id, secret) {
            (Some(id), Some(secret)) => {
                info!(%club_id, endpoint = %id, "made a club's own webhook endpoint");
                Ok(OwnWebhook { id, secret: ClubKeySecret(secret) })
            }
            _ => Err(StripeRefused { status: 0, message: "Stripe returned no webhook endpoint".into() }),
        }
    }

    /// Remove the club's webhook endpoint. Best effort: a key already deleted
    /// in Stripe's dashboard can't, and the endpoint then just fails quietly.
    pub async fn own_webhook_delete(&self, key: &ClubKey, endpoint: &str) -> Result<(), StripeRefused> {
        let path = format!("/v1/webhook_endpoints/{endpoint}");
        self.own_call(key, reqwest::Method::DELETE, &path, &[]).await.map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Key-shaped test values, assembled here so no literal in the source
    /// looks like a real key to a secret scanner. None of them is a key.
    fn fake(prefix: &str, tail: &str) -> String {
        format!("{prefix}{}{tail}", "AbCdEfGhIjKlMnOpQrStUv")
    }

    #[test]
    fn only_restricted_keys_of_this_rings_mode_are_taken() {
        let test_key = fake("rk_test_", "WxYz0123");
        assert!(parse_key(&test_key, KeyMode::Test).is_ok());
        assert_eq!(parse_key(&format!("  {test_key}\n"), KeyMode::Test).unwrap().expose(), test_key);
        assert_eq!(parse_key(&fake("sk_test_", ""), KeyMode::Test), Err(KeyRefusal::Unrestricted));
        assert_eq!(parse_key(&fake("sk_live_", ""), KeyMode::Live), Err(KeyRefusal::Unrestricted));
        assert_eq!(parse_key(&fake("pk_test_", ""), KeyMode::Test), Err(KeyRefusal::Publishable));
        assert_eq!(
            parse_key(&fake("rk_live_", ""), KeyMode::Test),
            Err(KeyRefusal::WrongMode { wanted: KeyMode::Test })
        );
        assert_eq!(
            parse_key(&test_key, KeyMode::Live),
            Err(KeyRefusal::WrongMode { wanted: KeyMode::Live })
        );
        assert_eq!(parse_key("rk_test_short", KeyMode::Test), Err(KeyRefusal::Malformed));
        assert_eq!(parse_key("rk_test_has space in it 12345678", KeyMode::Test), Err(KeyRefusal::Malformed));
        assert_eq!(parse_key("hello", KeyMode::Test), Err(KeyRefusal::Malformed));
    }

    #[test]
    fn a_key_never_prints() {
        let key = parse_key(&fake("rk_test_", "WxYz0123"), KeyMode::Test).unwrap();
        let shown = format!("{key:?}");
        assert_eq!(shown, "ClubKey(rk_test_…0123)");
        assert!(!shown.contains("AbCd"));
        assert_eq!(key.last4(), "0123");
        assert!(!key.livemode());
        assert_eq!(format!("{:?}", ClubKeySecret::new("whsec_abc".into())), "ClubKeySecret(whsec_***)");
    }

    #[test]
    fn stripe_text_is_scrubbed_of_keys() {
        let said = "Invalid API Key provided: rk_test_51AbC****0123. Also sk_live_abc123 and whsec_zzz9.";
        let clean = scrub(said);
        assert_eq!(clean, "Invalid API Key provided: rk_test_***. Also sk_live_*** and whsec_***.");
        assert_eq!(scrub("nothing secret here"), "nothing secret here");
        assert_eq!(scrub("ends with rk_test_ABC"), "ends with rk_test_***");
    }
}
