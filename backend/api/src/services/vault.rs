//! Each club's own Stripe key, in Vault — one secret per club, never in the
//! database. See `docs/CLUB_OWN_STRIPE_KEY_PLAN.md` §3 and §8, and
//! `devops/vault/club-stripe-keys/` for the Vault side.
//!
//! The secret for a club lives at
//! `<VAULT_KV_MOUNT>/data/<VAULT_KV_PREFIX>/clubs/<club_id>/stripe` (KV v2),
//! where the prefix is `<brand>/<env>`: the policy this pod logs in with
//! reaches that brand's and that ring's clubs and nothing else, and cannot
//! list them.
//!
//! In the cluster the pod logs in with its projected service-account token
//! (Kubernetes auth). Locally and in CI a Vault dev server and `VAULT_TOKEN`
//! stand in; a token is only used when no Kubernetes role is configured.
//!
//! Unconfigured (no `VAULT_ADDR`), own-key card payments are simply not
//! offered: "not available on this site yet". Nothing falls back to the
//! database.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use fishers_payments::own_key::{ClubKey, ClubKeySecret};
use serde_json::{json, Value};
use tokio::sync::Mutex;
use tracing::{info, warn};
use uuid::Uuid;

/// How long a key read from Vault is kept in memory.
const CACHE_FOR: Duration = Duration::from_secs(300);
const VAULT_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Clone)]
struct Config {
    addr: String,
    kv_mount: String,
    kv_prefix: String,
    auth: Auth,
}

#[derive(Clone)]
enum Auth {
    Kubernetes { path: String, role: String, token_path: String },
    /// WSLVault: a long-lived API key (`wslv_…`), exchanged at
    /// `POST /v1/auth/api-key` for a token that lasts an hour. Scoped by its
    /// policy to this brand's and ring's clubs.
    ApiKey(String),
    /// Local development and CI only.
    Token(String),
}

/// What Vault holds for one club.
#[derive(Clone)]
pub struct ClubSecret {
    pub key: ClubKey,
    pub webhook_secret: ClubKeySecret,
    pub webhook_endpoint_id: String,
}

impl std::fmt::Debug for ClubSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClubSecret")
            .field("key", &self.key)
            .field("webhook_secret", &self.webhook_secret)
            .field("webhook_endpoint_id", &self.webhook_endpoint_id)
            .finish()
    }
}

/// Vault said no, or could not be reached. Never carries a secret.
#[derive(Debug)]
pub struct VaultError(pub String);

impl std::fmt::Display for VaultError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "vault: {}", self.0)
    }
}

impl std::error::Error for VaultError {}

#[derive(Clone)]
pub struct Vault {
    cfg: Option<Config>,
    http: reqwest::Client,
    login: Arc<Mutex<Option<(String, Instant)>>>,
    /// club → (what the database said the key was when it was read, the secret, when).
    cache: Arc<Mutex<HashMap<Uuid, (String, Arc<ClubSecret>, Instant)>>>,
}

impl Default for Vault {
    fn default() -> Self {
        Self {
            cfg: None,
            http: reqwest::Client::new(),
            login: Arc::default(),
            cache: Arc::default(),
        }
    }
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

impl Vault {
    pub fn from_env() -> Self {
        let cfg = (|| {
            let addr = env("VAULT_ADDR")?.trim_end_matches('/').to_string();
            let kv_mount = env("VAULT_KV_MOUNT")?.trim_matches('/').to_string();
            let kv_prefix = env("VAULT_KV_PREFIX")?.trim_matches('/').to_string();
            let auth = match env("VAULT_K8S_ROLE") {
                Some(role) => Auth::Kubernetes {
                    path: env("VAULT_K8S_AUTH_PATH").unwrap_or_else(|| "kubernetes".into()),
                    role,
                    token_path: env("VAULT_TOKEN_PATH")
                        .unwrap_or_else(|| "/var/run/secrets/vault/token".into()),
                },
                None => match env("VAULT_API_KEY") {
                    Some(key) => Auth::ApiKey(key),
                    None => Auth::Token(env("VAULT_TOKEN")?),
                },
            };
            Some(Config { addr, kv_mount, kv_prefix, auth })
        })();
        let mut http = reqwest::Client::builder().timeout(VAULT_TIMEOUT);
        if let Some(pem) = env("VAULT_CACERT").and_then(|p| std::fs::read(p).ok()) {
            match reqwest::Certificate::from_pem(&pem) {
                Ok(cert) => http = http.add_root_certificate(cert),
                Err(error) => warn!(%error, "VAULT_CACERT is not a PEM certificate; using the system roots"),
            }
        }
        match &cfg {
            Some(c) => info!(
                addr = %c.addr,
                prefix = %c.kv_prefix,
                auth = match c.auth {
                    Auth::Kubernetes { .. } => "kubernetes",
                    Auth::ApiKey(_) => "api key",
                    Auth::Token(_) => "token (development)",
                },
                "club Stripe keys are kept in Vault"
            ),
            None => info!("Vault not configured — clubs can't use their own Stripe key on this site"),
        }
        Self {
            cfg,
            http: http.build().unwrap_or_default(),
            login: Arc::default(),
            cache: Arc::default(),
        }
    }

    /// Whether own-key card payments can be offered here at all.
    pub fn enabled(&self) -> bool {
        self.cfg.is_some()
    }

    fn cfg(&self) -> Result<&Config, VaultError> {
        self.cfg.as_ref().ok_or_else(|| VaultError("not configured".into()))
    }

    /// The path of one club's secret under the KV mount, without `data/`.
    fn club_path(cfg: &Config, club_id: Uuid) -> String {
        format!("{}/clubs/{club_id}/stripe", cfg.kv_prefix)
    }

    async fn token(&self) -> Result<String, VaultError> {
        let cfg = self.cfg()?;
        let mut login = self.login.lock().await;
        if let Some((token, until)) = login.as_ref() {
            if Instant::now() < *until {
                return Ok(token.clone());
            }
        }
        let (path, role, token_path) = match &cfg.auth {
            Auth::Token(t) => return Ok(t.clone()),
            Auth::ApiKey(key) => {
                let reply: Value = self
                    .http
                    .post(format!("{}/v1/auth/api-key", cfg.addr))
                    .json(&json!({ "api_key": key }))
                    .send()
                    .await
                    .map_err(|e| VaultError(format!("api-key login: {e}")))?
                    .error_for_status()
                    .map_err(|e| VaultError(format!("api-key login refused: {}", e.status().map(|s| s.as_u16()).unwrap_or(0))))?
                    .json()
                    .await
                    .map_err(|e| VaultError(format!("api-key login reply: {e}")))?;
                let token = reply
                    .get("token")
                    .and_then(Value::as_str)
                    .ok_or_else(|| VaultError("api-key login gave no token".into()))?
                    .to_string();
                // The token lasts an hour; exchange again five minutes early.
                let lasts = reply
                    .get("expires_at")
                    .and_then(Value::as_str)
                    .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
                    .map(|t| (t.timestamp() - chrono::Utc::now().timestamp()).max(0) as u64)
                    .unwrap_or(3600);
                let until = Instant::now() + Duration::from_secs(lasts.saturating_sub(300).max(30));
                *login = Some((token.clone(), until));
                return Ok(token);
            }
            Auth::Kubernetes { path, role, token_path } => (path, role, token_path),
        };
        let jwt = tokio::fs::read_to_string(token_path)
            .await
            .map_err(|e| VaultError(format!("no service-account token at {token_path}: {e}")))?;
        let reply: Value = self
            .http
            .post(format!("{}/v1/auth/{path}/login", cfg.addr))
            .json(&json!({ "role": role, "jwt": jwt.trim() }))
            .send()
            .await
            .map_err(|e| VaultError(format!("login: {e}")))?
            .error_for_status()
            .map_err(|e| VaultError(format!("login refused: {}", e.status().map(|s| s.as_u16()).unwrap_or(0))))?
            .json()
            .await
            .map_err(|e| VaultError(format!("login reply: {e}")))?;
        let token = reply
            .pointer("/auth/client_token")
            .and_then(Value::as_str)
            .ok_or_else(|| VaultError("login gave no token".into()))?
            .to_string();
        let lease = reply.pointer("/auth/lease_duration").and_then(Value::as_u64).unwrap_or(900);
        // Log in again a little before the lease ends.
        let until = Instant::now() + Duration::from_secs(lease.saturating_sub(60).max(30));
        *login = Some((token.clone(), until));
        Ok(token)
    }

    async fn request(
        &self,
        method: reqwest::Method,
        api: &str,
        body: Option<Value>,
    ) -> Result<Option<Value>, VaultError> {
        let cfg = self.cfg()?;
        let token = self.token().await?;
        let mut req = self
            .http
            .request(method, format!("{}/v1/{}/{api}", cfg.addr, cfg.kv_mount))
            .header("X-Vault-Token", token);
        if let Some(body) = body {
            req = req.json(&body);
        }
        let res = req.send().await.map_err(|e| VaultError(format!("unreachable: {e}")))?;
        let status = res.status();
        if status == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if status == reqwest::StatusCode::FORBIDDEN {
            // The cached login may have been revoked: log in afresh next time.
            *self.login.lock().await = None;
        }
        if !status.is_success() {
            return Err(VaultError(format!("refused ({})", status.as_u16())));
        }
        if status == reqwest::StatusCode::NO_CONTENT {
            return Ok(Some(Value::Null));
        }
        res.json().await.map(Some).map_err(|e| VaultError(format!("unreadable reply: {e}")))
    }

    /// One club's secret, or `None` if it has none. `fingerprint` is what the
    /// database says about the key now (its account and when it was saved):
    /// a cached copy is used only while that still matches, so a key replaced
    /// or removed through another pod is never used from this one's memory.
    pub async fn read(&self, club_id: Uuid, fingerprint: &str) -> Result<Option<Arc<ClubSecret>>, VaultError> {
        if let Some((seen, secret, at)) = self.cache.lock().await.get(&club_id) {
            if seen == fingerprint && at.elapsed() < CACHE_FOR {
                return Ok(Some(secret.clone()));
            }
        }
        let cfg = self.cfg()?;
        let Some(v) = self
            .request(reqwest::Method::GET, &format!("data/{}", Self::club_path(cfg, club_id)), None)
            .await?
        else {
            self.forget(club_id).await;
            return Ok(None);
        };
        let data = v.pointer("/data/data");
        let get = |k: &str| data.and_then(|d| d.get(k)).and_then(Value::as_str).map(str::to_string);
        let (Some(key), Some(webhook_secret), Some(webhook_endpoint_id)) =
            (get("restricted_key"), get("webhook_secret"), get("webhook_endpoint_id"))
        else {
            // A deleted version reads as data: null.
            self.forget(club_id).await;
            return Ok(None);
        };
        let secret = Arc::new(ClubSecret {
            key: ClubKey::from_vault(key),
            webhook_secret: ClubKeySecret::new(webhook_secret),
            webhook_endpoint_id,
        });
        self.cache
            .lock()
            .await
            .insert(club_id, (fingerprint.to_string(), secret.clone(), Instant::now()));
        Ok(Some(secret))
    }

    /// Save a club's secret as a new version, then destroy every older one, so
    /// a replaced key is gone from Vault and not just superseded.
    pub async fn write(&self, club_id: Uuid, secret: &ClubSecret, set_by: Uuid) -> Result<(), VaultError> {
        let cfg = self.cfg()?;
        let path = Self::club_path(cfg, club_id);
        let reply = self
            .request(
                reqwest::Method::POST,
                &format!("data/{path}"),
                Some(json!({ "data": {
                    "restricted_key": secret.key.expose(),
                    "webhook_secret": secret.webhook_secret.expose(),
                    "webhook_endpoint_id": secret.webhook_endpoint_id,
                    "set_at": chrono::Utc::now().to_rfc3339(),
                    "set_by": set_by.to_string(),
                }})),
            )
            .await?
            .ok_or_else(|| VaultError("write answered 404".into()))?;
        self.forget(club_id).await;
        let version = reply.pointer("/data/version").and_then(Value::as_u64).unwrap_or(1);
        if version > 1 {
            let older: Vec<u64> = (version.saturating_sub(50).max(1)..version).collect();
            if let Err(error) = self
                .request(reqwest::Method::POST, &format!("destroy/{path}"), Some(json!({ "versions": older })))
                .await
            {
                // The new key is saved; the old one is superseded but kept
                // until the next replacement or removal. Loud, not fatal.
                warn!(%club_id, %error, "could not destroy a club's older Stripe key versions");
            }
        }
        Ok(())
    }

    /// Remove a club's secret: every version and its metadata.
    pub async fn delete(&self, club_id: Uuid) -> Result<(), VaultError> {
        let cfg = self.cfg()?;
        self.request(
            reqwest::Method::DELETE,
            &format!("metadata/{}", Self::club_path(cfg, club_id)),
            None,
        )
        .await?;
        self.forget(club_id).await;
        Ok(())
    }

    pub async fn forget(&self, club_id: Uuid) {
        self.cache.lock().await.remove(&club_id);
    }
}
