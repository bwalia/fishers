use crate::services::ollama::Ollama;
use crate::services::storage::Storage;
use fishers_agent::AgentService;
use fishers_domain::ResourceTable;
use fishers_notifications::whatsapp::WhatsAppService;
use fishers_notifications::{EmailService, PushService};
use fishers_payments::StripeClient;
use sqlx::PgPool;

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub jwt_secret: String,
    pub access_ttl_secs: i64,
    pub refresh_ttl_secs: i64,
    /// Match fees and tickets, from the vault's STRIPE_* values. The Club plan
    /// uses `billing`, which the admin page can set up instead.
    pub stripe: StripeClient,
    /// How the Club plan is paid for; see `services::billing`.
    pub billing: crate::services::billing::Billing,
    pub push: PushService,
    /// Reads chat threads and proposes admin; disabled without ANTHROPIC_API_KEY.
    pub agent: AgentService,
    pub email: EmailService,
    /// Phone verification codes, via Meta's WhatsApp Cloud API. Off without WHATSAPP_TOKEN.
    pub whatsapp: WhatsAppService,
    /// Duckworth–Lewis resources. Swap in a league's own table by pointing
    /// `DLS_RESOURCE_TABLE` at a CSV of `overs,w0,w1,…,w9` rows.
    pub dls: ResourceTable,
    pub g50: f64,
    /// Writes a line of colour over the top of the one the log already gives.
    /// `None` without OLLAMA_URL, and commentary then stays as written.
    pub ollama: Option<Ollama>,
    /// Object storage for uploads. `None` when the server has no bucket.
    pub storage: Option<Storage>,
    /// Changes to push to connected browsers; see `live`.
    pub live: crate::live::Live,
    /// VERIFICATION_REQUIRED: whether starting a club or accepting an invite
    /// needs a confirmed email or phone. Off until the codes are ready to rely
    /// on — and separate from whether email is configured, so switching on
    /// SMTP for reminders never locks anybody out by surprise.
    pub verification_required: bool,
    /// Checks "Sign in with Google" tokens; off without GOOGLE_CLIENT_ID /
    /// GOOGLE_IOS_CLIENT_ID.
    pub google: std::sync::Arc<crate::services::google::GoogleSignIn>,
    /// Checks Sign in with Apple identity tokens; audience defaults to
    /// `com.fishers.app` when APPLE_CLIENT_ID is unset.
    pub apple: std::sync::Arc<crate::services::apple::AppleSignIn>,
    /// SPORTS_ENABLED: which sports a new club or fixture may be created in.
    ///
    /// Per brand, from the brand's own Helm values: Gully Cricket offers
    /// cricket while the rest are being finished, Fishers offers all of them.
    /// Unset means all, so a ring nobody configured keeps what it had rather
    /// than losing six sports to a missing value.
    ///
    /// Gates what is offered, never what is read: a club already playing
    /// football keeps everything it has.
    pub sports: crate::services::sports::Sports,
    /// CRICKET_FEED_KEY: whether scores from the wider game are being read at
    /// all. Off in int and test on purpose — the feed's free allowance is a
    /// hundred requests a day for a whole deployment, and a ring nobody is
    /// watching must not spend prod's.
    pub world_scores: bool,
    /// The outside scores feed. The list is polled in the background, but a
    /// scorecard is fetched when somebody opens that one match — so the API
    /// needs the same client, and claims from the same daily allowance.
    pub feed: fishers_jobs::world_cricket::Feed,
    /// Seals club bank details at rest; see `services::payout_crypto`.
    pub payout_crypto: crate::services::payout_crypto::PayoutCrypto,
    /// Mints and opens pay-link tokens; see `services::pay_links`.
    pub pay_links: crate::services::pay_links::PayLinkKeys,
    /// Each club's own Stripe key, kept in Vault (never the database).
    pub vault: crate::services::vault::Vault,
}

impl AppState {
    pub fn new(pool: PgPool, jwt_secret: String, push: PushService) -> Self {
        let access_ttl_secs = std::env::var("JWT_ACCESS_TTL_SECS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(900);
        let refresh_ttl_secs = std::env::var("JWT_REFRESH_TTL_SECS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(2_592_000);
        // Before the struct: `pool` moves into it below.
        let live = crate::live::Live::spawn(pool.clone());
        let payout_crypto = crate::services::payout_crypto::PayoutCrypto::from_env(&jwt_secret);
        let pay_links = crate::services::pay_links::PayLinkKeys::new(&jwt_secret);
        let stripe = StripeClient::from_env();
        // PLATFORM_ADMIN_EMAILS: who runs the whole service. They see the
        // system view and act as the secretary of every club. Lower-cased here
        // and matched against a **verified** email.
        //
        // An environment list rather than a column, on purpose. There is no
        // "make this person an admin" endpoint to get wrong, and somebody who
        // reaches the database cannot promote themselves by writing a row: the
        // list lives in the vault beside the signing keys. Granting it is a
        // deploy, which for this much reach is the right way round.
        fishers_db::repos::clubs::set_platform_admins(
            std::env::var("PLATFORM_ADMIN_EMAILS")
                .unwrap_or_default()
                .split(',')
                .map(|email| email.trim().to_ascii_lowercase())
                .filter(|email| !email.is_empty())
                .collect(),
        );
        Self {
            pool,
            jwt_secret,
            access_ttl_secs,
            refresh_ttl_secs,
            billing: crate::services::billing::Billing::new(stripe.clone()),
            stripe,
            push,
            agent: AgentService::from_env(),
            email: EmailService::from_env(),
            whatsapp: WhatsAppService::from_env(),
            dls: load_dls_table(),
            g50: std::env::var("DLS_G50")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(fishers_domain::dls::DEFAULT_G50),
            ollama: Ollama::from_env(),
            storage: Storage::from_env(),
            live,
            verification_required: matches!(
                std::env::var("VERIFICATION_REQUIRED").as_deref(),
                Ok("true" | "1" | "yes")
            ),
            google: std::sync::Arc::new(crate::services::google::GoogleSignIn::from_env()),
            apple: std::sync::Arc::new(crate::services::apple::AppleSignIn::from_env()),
            sports: crate::services::sports::Sports::from_env(),
            world_scores: std::env::var("CRICKET_FEED_KEY")
                .is_ok_and(|key| !key.trim().is_empty()),
            feed: fishers_jobs::world_cricket::Feed::from_env(),
            payout_crypto,
            pay_links,
            vault: crate::services::vault::Vault::from_env(),
        }
    }

    /// Tell somebody something happened.
    ///
    /// Always stored, then pushed — in that order, and the store is what
    /// makes it real. Push is best-effort by nature: a phone with no token
    /// registered, a server with no APNs key, a browser whose subscription
    /// has lapsed. The app reads notifications back the next time it is
    /// opened, so "they'll be told" is true whether or not a device answered.
    /// [`Self::notify`], with the title, body and kind also kept in the
    /// payload — so an app that doesn't know this kind of notification yet
    /// can still show it in its list, and a push can be routed by its kind.
    pub async fn notify_text(
        &self,
        user_id: uuid::Uuid,
        kind: &str,
        title: &str,
        body: &str,
        mut payload: serde_json::Value,
    ) {
        if let serde_json::Value::Object(map) = &mut payload {
            map.entry("title").or_insert_with(|| serde_json::json!(title));
            map.entry("body").or_insert_with(|| serde_json::json!(body));
            // The push carries the payload's keys, not the kind it was sent
            // as; a payload with only a club id can't be routed without it.
            map.entry("kind").or_insert_with(|| serde_json::json!(kind));
        }
        self.notify(user_id, kind, title, body, payload).await
    }

    pub async fn notify(
        &self,
        user_id: uuid::Uuid,
        kind: &str,
        title: &str,
        body: &str,
        payload: serde_json::Value,
    ) {
        if let Err(error) =
            fishers_db::repos::notifications::record(&self.pool, user_id, kind, &payload).await
        {
            tracing::warn!(%error, kind, "could not store a notification");
        }
        if let Err(error) = self
            .push
            .send(&self.pool, user_id, kind, title, body, payload)
            .await
        {
            tracing::warn!(%error, kind, "push failed");
        }
    }
}

/// The built-in table is a documented approximation. A league holding the
/// official Standard Edition table can drop it in as CSV and the scorecard
/// will say so.
fn load_dls_table() -> ResourceTable {
    let Ok(path) = std::env::var("DLS_RESOURCE_TABLE") else {
        return ResourceTable::default();
    };
    // Set-but-empty is "use the built-in table", not "open a file named ''".
    // .env.example ships `DLS_RESOURCE_TABLE=`, so every plain `cargo run`
    // logged a read error at startup for a file nobody asked for.
    if path.trim().is_empty() {
        return ResourceTable::default();
    }
    match std::fs::read_to_string(&path) {
        Ok(csv) => match parse_resource_csv(&csv) {
            Ok(table) => {
                tracing::info!(%path, "loaded a supplied DLS resource table");
                table
            }
            Err(error) => {
                tracing::error!(%path, %error, "DLS table unusable — falling back to the built-in one");
                ResourceTable::default()
            }
        },
        Err(error) => {
            tracing::error!(%path, %error, "could not read the DLS table");
            ResourceTable::default()
        }
    }
}

/// `overs,w0,w1,…,w9` per line, overs ascending from 0. Blank lines and lines
/// starting `#` are ignored.
fn parse_resource_csv(csv: &str) -> Result<ResourceTable, String> {
    let mut rows: Vec<[f64; 10]> = Vec::new();
    for (number, line) in csv.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let cells: Vec<&str> = line.split(',').map(str::trim).collect();
        if cells.len() != 11 {
            return Err(format!("line {}: expected 11 columns, got {}", number + 1, cells.len()));
        }
        let mut row = [0.0f64; 10];
        for (index, cell) in cells[1..].iter().enumerate() {
            row[index] = cell
                .parse()
                .map_err(|_| format!("line {}: `{cell}` is not a number", number + 1))?;
        }
        rows.push(row);
    }
    ResourceTable::from_rows(rows)
}
