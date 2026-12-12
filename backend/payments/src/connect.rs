//! A club's own Stripe account (Stripe Connect, Standard accounts).
//!
//! The club signs up or signs in on Stripe's page, never ours. We are given an
//! account id (`acct_…`) and nothing else: no keys, no passwords, no bank
//! details. Charges are then opened *on* that account (see
//! [`crate::CheckoutFor::on_account`]), so the club is the merchant of record
//! and the money is the club's from the first second.
//!
//! Standard rather than Express because the club owns the whole relationship:
//! refunds, disputes and payouts are theirs to run in their own dashboard, and
//! Gully Cricket never holds money that belongs to somebody else.

use serde_json::Value;
use tracing::{info, warn};
use uuid::Uuid;

use crate::{stripe_error, StripeClient, STRIPE_TIMEOUT_SECS};

const ACCOUNTS_URL: &str = "/v1/accounts";
const ACCOUNT_LINKS_URL: &str = "/v1/account_links";
/// New Connect platforms may only open accounts through Accounts v2: Stripe
/// refuses `POST /v1/accounts` for them, `type=standard` or `controller[...]`
/// alike. The account it makes is still read, linked and webhooked through v1
/// (it reports itself as `type: standard`), so only the opening moved.
const V2_ACCOUNTS_URL: &str = "/v2/core/accounts";
/// v2 endpoints need a v2-capable version on every request.
const V2_VERSION: &str = "2026-11-18.endive";

/// The country a club's Stripe account is opened in when the deployment says
/// nothing else. Clubs don't record a country, and every club so far is in
/// the UK, paid in GBP.
const DEFAULT_CONNECT_COUNTRY: &str = "gb";

/// The country to open club accounts in: `STRIPE_CONNECT_COUNTRY` (a two-letter
/// ISO code) when it is set to one, otherwise [`DEFAULT_CONNECT_COUNTRY`].
fn connect_country() -> String {
    std::env::var("STRIPE_CONNECT_COUNTRY")
        .ok()
        .map(|c| c.trim().to_ascii_lowercase())
        .filter(|c| c.len() == 2 && c.bytes().all(|b| b.is_ascii_alphabetic()))
        .unwrap_or_else(|| DEFAULT_CONNECT_COUNTRY.to_string())
}

/// The body that opens a club's account with Accounts v2: the same thing a
/// v1 Standard account was. The club gets Stripe's full dashboard, takes
/// payments as the merchant, and Stripe (not us) collects its fees and carries
/// its losses. v2 will not open an account without a country. This is the
/// body Stripe's own Managed Risk example sends
/// (docs.stripe.com/connect/risk-management/connected-accounts-with-managed-risk).
fn v2_account_body(club_id: Uuid, email: Option<&str>, country: &str) -> Value {
    let mut body = serde_json::json!({
        "dashboard": "full",
        "identity": { "country": country },
        // Without asking for card payments the account can finish Stripe's
        // form and still not take a card.
        "configuration": {
            "merchant": { "capabilities": { "card_payments": { "requested": true } } }
        },
        "defaults": {
            "responsibilities": {
                "fees_collector": "stripe",
                "losses_collector": "stripe"
            }
        },
        "metadata": { "fishers_club_id": club_id.to_string() }
    });
    if let Some(email) = email.filter(|e| e.contains('@')) {
        body["contact_email"] = Value::String(email.to_string());
    }
    body
}

/// The key that opens a club's account. Stripe replays the first answer to a
/// key for 24 hours, so a key of only the club and the secretary would hand
/// back the account the club had just disconnected. Counting disconnects
/// makes each connection after one a fresh account, and keeps a double click
/// on the same connection to one account. Before any disconnect the key is
/// the one used since accounts were first opened.
pub fn account_idempotency_key(club_id: Uuid, by: Uuid, disconnects: i64) -> String {
    if disconnects <= 0 {
        format!("connect.v2.{club_id}.{by}")
    } else {
        format!("connect.v2.{club_id}.{by}.{disconnects}")
    }
}

/// What Stripe says about a connected account, cut down to what a committee
/// needs to see.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectedAccount {
    pub id: String,
    /// The name the account goes by on Stripe, so the committee can see whose
    /// account the money is going to.
    pub name: Option<String>,
    /// Stripe will take a card on it. False until Stripe has what it needs.
    pub charges_enabled: bool,
    /// The club has been through Stripe's form, whether or not Stripe has
    /// finished checking it.
    pub details_submitted: bool,
}

/// A change to a connected account that arrives by webhook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectedAccountChange {
    /// `account.updated`: new flags or a new name.
    Updated(ConnectedAccount),
    /// `account.application.deauthorized`: the club took our access away from
    /// Stripe's side. Nothing more may be charged on it.
    Deauthorized { account: String },
}

impl ConnectedAccount {
    /// Read from a Stripe account object, as the API and `account.updated`
    /// both send it.
    pub fn from_stripe(v: &Value) -> Option<Self> {
        let id = v.get("id")?.as_str()?.to_string();
        if !id.starts_with("acct_") {
            return None;
        }
        let name = v
            .pointer("/settings/dashboard/display_name")
            .and_then(Value::as_str)
            .or_else(|| v.pointer("/business_profile/name").and_then(Value::as_str))
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map(str::to_string);
        Some(Self {
            id,
            name,
            charges_enabled: v
                .get("charges_enabled")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            details_submitted: v
                .get("details_submitted")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        })
    }
}

/// Read a connected-account change out of a whole webhook event, or `None` if
/// the event is about something else.
pub fn account_change(event: &Value) -> Option<ConnectedAccountChange> {
    match event.get("type")?.as_str()? {
        "account.updated" => ConnectedAccount::from_stripe(event.pointer("/data/object")?)
            .map(ConnectedAccountChange::Updated),
        "account.application.deauthorized" => {
            // The object is the application; the account is on the event.
            let account = event.get("account")?.as_str()?;
            account
                .starts_with("acct_")
                .then(|| ConnectedAccountChange::Deauthorized {
                    account: account.to_string(),
                })
        }
        _ => None,
    }
}

impl StripeClient {
    async fn connect_call(
        &self,
        method: reqwest::Method,
        path: &str,
        form: &[(&str, &str)],
        idempotency: Option<String>,
    ) -> anyhow::Result<Value> {
        let Some(key) = self.secret_key.as_deref() else {
            anyhow::bail!("card payments are not switched on here");
        };
        let mut request = self
            .http
            .request(method.clone(), self.url(path))
            .bearer_auth(key)
            .timeout(std::time::Duration::from_secs(STRIPE_TIMEOUT_SECS));
        if let Some(k) = idempotency {
            request = request.header("Idempotency-Key", k);
        }
        request = if method == reqwest::Method::GET {
            request.query(form)
        } else {
            request.form(form)
        };
        let response = request.send().await?;
        let status = response.status();
        let body = response.text().await?;
        if !status.is_success() {
            warn!(%status, path, "Stripe refused a Connect request");
            anyhow::bail!("Stripe refused ({status}): {}", stripe_error(&body));
        }
        Ok(serde_json::from_str(&body)?)
    }

    /// Open a Standard-style account for a club (through Accounts v2, see
    /// [`V2_ACCOUNTS_URL`]). The club fills it in on Stripe's
    /// page afterwards; all we send is enough for Stripe to label it.
    ///
    /// The idempotency key is the club, the person connecting and how many
    /// times the club has disconnected (see [`account_idempotency_key`]), so a
    /// double click is one account, not two.
    pub async fn create_connected_account(
        &self,
        club_id: Uuid,
        by: Uuid,
        disconnects: i64,
        email: Option<&str>,
    ) -> anyhow::Result<String> {
        let Some(key) = self.secret_key.as_deref() else {
            anyhow::bail!("card payments are not switched on here");
        };
        let response = self
            .http
            .post(self.url(V2_ACCOUNTS_URL))
            .bearer_auth(key)
            .header("Stripe-Version", V2_VERSION)
            .header("Idempotency-Key", account_idempotency_key(club_id, by, disconnects))
            .timeout(std::time::Duration::from_secs(STRIPE_TIMEOUT_SECS))
            .json(&v2_account_body(club_id, email, &connect_country()))
            .send()
            .await?;
        let status = response.status();
        let body = response.text().await?;
        if !status.is_success() {
            warn!(%status, path = V2_ACCOUNTS_URL, "Stripe refused a Connect request");
            anyhow::bail!("Stripe refused ({status}): {}", stripe_error(&body));
        }
        let v: Value = serde_json::from_str(&body)?;
        let id = v
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| id.starts_with("acct_"))
            .ok_or_else(|| anyhow::anyhow!("Stripe returned no account id"))?;
        info!(%club_id, account = id, "opened a Stripe account for a club");
        Ok(id.to_string())
    }

    /// Stripe's own page for the club to fill in or finish its details. Links
    /// last a few minutes and are single use, so one is made per click.
    pub async fn onboarding_link(
        &self,
        account: &str,
        refresh_url: &str,
        return_url: &str,
    ) -> anyhow::Result<String> {
        let v = self
            .connect_call(
                reqwest::Method::POST,
                ACCOUNT_LINKS_URL,
                &[
                    ("account", account),
                    ("refresh_url", refresh_url),
                    ("return_url", return_url),
                    ("type", "account_onboarding"),
                ],
                None,
            )
            .await?;
        v.get("url")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| anyhow::anyhow!("Stripe returned no onboarding link"))
    }

    /// The account as Stripe sees it now.
    pub async fn connected_account(&self, account: &str) -> anyhow::Result<ConnectedAccount> {
        let v = self
            .connect_call(
                reqwest::Method::GET,
                &format!("{ACCOUNTS_URL}/{account}"),
                &[],
                None,
            )
            .await?;
        ConnectedAccount::from_stripe(&v)
            .ok_or_else(|| anyhow::anyhow!("Stripe returned no account"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_account_reads_its_name_and_flags() {
        let a = ConnectedAccount::from_stripe(&json!({
            "id": "acct_123",
            "charges_enabled": true,
            "details_submitted": true,
            "settings": { "dashboard": { "display_name": "Southall CC" } },
            "business_profile": { "name": "Ignored when the dashboard has one" }
        }))
        .unwrap();
        assert_eq!(a.id, "acct_123");
        assert_eq!(a.name.as_deref(), Some("Southall CC"));
        assert!(a.charges_enabled && a.details_submitted);
    }

    #[test]
    fn a_half_finished_account_cannot_take_cards() {
        let a = ConnectedAccount::from_stripe(&json!({
            "id": "acct_9",
            "business_profile": { "name": "  " }
        }))
        .unwrap();
        assert!(!a.charges_enabled);
        assert!(!a.details_submitted);
        assert_eq!(a.name, None);
    }

    #[test]
    fn a_club_account_is_opened_like_a_standard_one() {
        let club = Uuid::nil();
        let b = v2_account_body(club, Some("sec@club.test"), "gb");
        assert_eq!(b["dashboard"], "full");
        // Stripe refuses a v2 account without one (400 identity.country).
        assert_eq!(b["identity"]["country"], "gb");
        assert_eq!(
            b["configuration"]["merchant"]["capabilities"]["card_payments"]["requested"],
            true
        );
        assert_eq!(b["defaults"]["responsibilities"]["fees_collector"], "stripe");
        assert_eq!(b["defaults"]["responsibilities"]["losses_collector"], "stripe");
        assert_eq!(b["metadata"]["fishers_club_id"], club.to_string());
        assert_eq!(b["contact_email"], "sec@club.test");

        let no_email = v2_account_body(club, Some("not an email"), "gb");
        assert!(no_email.get("contact_email").is_none());
    }

    #[test]
    fn club_accounts_open_in_the_uk_unless_told_otherwise() {
        assert_eq!(DEFAULT_CONNECT_COUNTRY, "gb");
        assert_eq!(connect_country().len(), 2);
    }

    #[test]
    fn only_account_ids_are_accounts() {
        assert_eq!(
            ConnectedAccount::from_stripe(&json!({ "id": "cus_1" })),
            None
        );
    }

    #[test]
    fn reconnecting_after_a_disconnect_opens_a_new_account() {
        let club = Uuid::new_v4();
        let by = Uuid::new_v4();
        // The first connection keeps the key it always had.
        assert_eq!(account_idempotency_key(club, by, 0), format!("connect.v2.{club}.{by}"));
        // A double click is one account.
        assert_eq!(account_idempotency_key(club, by, 0), account_idempotency_key(club, by, 0));
        assert_eq!(account_idempotency_key(club, by, 2), account_idempotency_key(club, by, 2));
        // Each disconnect makes the next connection a new key.
        assert_ne!(account_idempotency_key(club, by, 0), account_idempotency_key(club, by, 1));
        assert_ne!(account_idempotency_key(club, by, 1), account_idempotency_key(club, by, 2));
        // Another club, or another secretary, never shares one.
        assert_ne!(account_idempotency_key(club, by, 0), account_idempotency_key(Uuid::new_v4(), by, 0));
        assert_ne!(account_idempotency_key(club, by, 0), account_idempotency_key(club, Uuid::new_v4(), 0));
    }

    #[test]
    fn webhook_changes_are_read() {
        let updated = account_change(&json!({
            "type": "account.updated",
            "account": "acct_1",
            "data": { "object": { "id": "acct_1", "charges_enabled": false } }
        }));
        assert!(
            matches!(updated, Some(ConnectedAccountChange::Updated(a)) if a.id == "acct_1" && !a.charges_enabled)
        );

        let gone = account_change(&json!({
            "type": "account.application.deauthorized",
            "account": "acct_2",
            "data": { "object": { "id": "ca_123", "object": "application" } }
        }));
        assert_eq!(
            gone,
            Some(ConnectedAccountChange::Deauthorized {
                account: "acct_2".into()
            })
        );

        assert_eq!(account_change(&json!({ "type": "charge.succeeded" })), None);
    }
}
