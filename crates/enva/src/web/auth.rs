//! JWT authentication, auth middleware and login rate limiting.

use axum::extract::{Request, State};
use axum::http::HeaderMap;
use axum::middleware::Next;
use axum::response::Response;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::error::ApiError;
use super::state::AppState;

pub(crate) const DEFAULT_EXPIRY_SECS: u64 = 1800;
const MAX_ATTEMPTS: usize = 5;
const LOCKOUT_SECS: u64 = 300;
/// How often stale rate-limit buckets are swept away.
const PRUNE_INTERVAL_SECS: u64 = 60;

#[derive(Debug, Serialize, Deserialize)]
pub struct Claims {
    pub vault_path: String,
    pub exp: u64,
    pub iat: u64,
}

#[derive(Debug)]
struct FailureState {
    attempts: HashMap<String, Vec<Instant>>,
    last_prune: Instant,
}

pub struct AuthManager {
    secret: Vec<u8>,
    expiry: Duration,
    failures: Mutex<FailureState>,
}

impl AuthManager {
    pub fn new(secret: &[u8], expiry_secs: u64) -> Self {
        let expiry_secs = if expiry_secs == 0 {
            DEFAULT_EXPIRY_SECS
        } else {
            expiry_secs
        };
        Self {
            secret: secret.to_vec(),
            expiry: Duration::from_secs(expiry_secs),
            failures: Mutex::new(FailureState {
                attempts: HashMap::new(),
                last_prune: Instant::now(),
            }),
        }
    }

    pub fn check_rate_limit(&self, client: &str) -> Result<(), ApiError> {
        let mut failures = self.failures.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        prune_failures(&mut failures, now);
        let attempts = failures.attempts.entry(client.into()).or_default();
        let cutoff = now - Duration::from_secs(LOCKOUT_SECS);
        attempts.retain(|timestamp| *timestamp > cutoff);
        if attempts.len() >= MAX_ATTEMPTS {
            return Err(ApiError::forbidden(format!(
                "Rate limited. Try again in {LOCKOUT_SECS}s."
            )));
        }
        Ok(())
    }

    pub fn record_failure(&self, client: &str) {
        let mut failures = self.failures.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        prune_failures(&mut failures, now);
        failures
            .attempts
            .entry(client.into())
            .or_default()
            .push(now);
    }

    pub fn expiry_secs(&self) -> u64 {
        self.expiry.as_secs()
    }

    /// Issues an HS256 JWT. Enva only ever needs symmetric HS256 tokens, so
    /// the token format is implemented directly with `hmac`/`sha2` instead of
    /// pulling in a general-purpose JWT stack (which also drags in RSA/ECDSA
    /// code paths this product never uses).
    pub fn create_token(&self, vault_path: &str) -> Result<String, ApiError> {
        let now = unix_now();
        let claims = Claims {
            vault_path: vault_path.into(),
            iat: now,
            exp: now + self.expiry.as_secs(),
        };
        encode_hs256(&self.secret, &claims).map_err(|error| ApiError::internal(error.to_string()))
    }

    pub fn verify_token(&self, token: &str) -> Result<Claims, ApiError> {
        let claims = decode_hs256(&self.secret, token)
            .map_err(|error| ApiError::unauthorized(error.to_string()))?;
        if claims.exp <= unix_now() {
            return Err(ApiError::unauthorized("Session token expired"));
        }
        Ok(claims)
    }

    #[cfg(test)]
    pub fn tracked_client_count(&self) -> usize {
        self.failures
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .attempts
            .len()
    }

    #[cfg(test)]
    pub fn expire_prune_interval(&self) {
        let mut failures = self.failures.lock().unwrap_or_else(|e| e.into_inner());
        failures.last_prune = Instant::now() - Duration::from_secs(PRUNE_INTERVAL_SECS + 1);
    }

    #[cfg(test)]
    pub fn record_aged_failure(&self, client: &str, age: Duration) {
        let mut failures = self.failures.lock().unwrap_or_else(|e| e.into_inner());
        failures
            .attempts
            .entry(client.into())
            .or_default()
            .push(Instant::now() - age);
    }
}

/// Drop empty buckets and per-client attempts that are older than the lockout
/// window. Runs at most once per prune interval.
fn prune_failures(failures: &mut FailureState, now: Instant) {
    if now.duration_since(failures.last_prune) < Duration::from_secs(PRUNE_INTERVAL_SECS) {
        return;
    }
    failures.last_prune = now;
    let cutoff = now - Duration::from_secs(LOCKOUT_SECS);
    failures.attempts.retain(|_, attempts| {
        attempts.retain(|timestamp| *timestamp > cutoff);
        !attempts.is_empty()
    });
}

/// Extract the bearer token from request headers.
fn extract_token(headers: &HeaderMap) -> Result<String, ApiError> {
    headers
        .get("authorization")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(|token| token.to_string())
        .ok_or_else(|| ApiError::unauthorized("Missing or invalid Authorization header"))
}

/// Stable identifier for the login rate limiter.
///
/// Uses the real peer address from axum's `ConnectInfo`; forwarded-for headers
/// are deliberately ignored because they are client controlled.
pub(crate) fn client_id(peer: SocketAddr) -> String {
    peer.ip().to_string()
}

/// Middleware guarding every route except the public ones.
pub(crate) async fn require_auth(
    State(state): State<Arc<AppState>>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let token = extract_token(request.headers())?;
    let claims = state.auth().verify_token(&token)?;
    if claims.vault_path != state.vault_path() {
        return Err(ApiError::unauthorized(
            "Vault path changed. Please sign in again.",
        ));
    }
    Ok(next.run(request).await)
}

const JWT_HEADER: &str = "{\"alg\":\"HS256\",\"typ\":\"JWT\"}";

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .as_secs()
}

type HmacSha256 = Hmac<Sha256>;

fn sign(secret: &[u8], signing_input: &str) -> Result<Vec<u8>, String> {
    let mut mac = <HmacSha256 as KeyInit>::new_from_slice(secret)
        .map_err(|error| format!("invalid token secret: {error}"))?;
    mac.update(signing_input.as_bytes());
    Ok(mac.finalize().into_bytes().to_vec())
}

fn encode_hs256(secret: &[u8], claims: &Claims) -> Result<String, String> {
    let header = URL_SAFE_NO_PAD.encode(JWT_HEADER);
    let payload =
        URL_SAFE_NO_PAD.encode(serde_json::to_vec(claims).map_err(|error| error.to_string())?);
    let signing_input = format!("{header}.{payload}");
    let signature = sign(secret, &signing_input)?;
    Ok(format!(
        "{signing_input}.{}",
        URL_SAFE_NO_PAD.encode(signature)
    ))
}

fn decode_hs256(secret: &[u8], token: &str) -> Result<Claims, String> {
    let mut parts = token.split('.');
    let (Some(header), Some(payload), Some(signature), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err("Malformed token".into());
    };
    if header.is_empty() || payload.is_empty() || signature.is_empty() {
        return Err("Malformed token".into());
    }
    let header_bytes = URL_SAFE_NO_PAD
        .decode(header)
        .map_err(|_| "Malformed token header".to_string())?;
    let header_json: serde_json::Value =
        serde_json::from_slice(&header_bytes).map_err(|_| "Malformed token header".to_string())?;
    if header_json.get("alg").and_then(|value| value.as_str()) != Some("HS256") {
        return Err("Unsupported token algorithm".into());
    }

    let signature = URL_SAFE_NO_PAD
        .decode(signature)
        .map_err(|_| "Malformed token signature".to_string())?;
    let mut mac = <HmacSha256 as KeyInit>::new_from_slice(secret)
        .map_err(|error| format!("invalid token secret: {error}"))?;
    mac.update(format!("{header}.{payload}").as_bytes());
    mac.verify_slice(&signature)
        .map_err(|_| "Invalid token signature".to_string())?;

    let payload_bytes = URL_SAFE_NO_PAD
        .decode(payload)
        .map_err(|_| "Malformed token payload".to_string())?;
    serde_json::from_slice(&payload_bytes).map_err(|_| "Malformed token payload".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_and_verify_token_roundtrip() {
        let manager = AuthManager::new(b"test-secret-key", 1800);
        let token = manager.create_token("/tmp/vault.json").unwrap();
        let claims = manager.verify_token(&token).unwrap();
        assert_eq!(claims.vault_path, "/tmp/vault.json");
        assert!(claims.exp > claims.iat);
        assert_eq!(claims.exp - claims.iat, 1800);
    }

    #[test]
    fn token_expiry_uses_configured_session_timeout() {
        let manager = AuthManager::new(b"secret", 42);
        let token = manager.create_token("/tmp/vault.json").unwrap();
        let claims = manager.verify_token(&token).unwrap();
        assert_eq!(claims.exp - claims.iat, 42);
    }

    #[test]
    fn zero_session_timeout_falls_back_to_default() {
        let manager = AuthManager::new(b"secret", 0);
        let token = manager.create_token("/tmp/vault.json").unwrap();
        let claims = manager.verify_token(&token).unwrap();
        assert_eq!(claims.exp - claims.iat, DEFAULT_EXPIRY_SECS);
    }

    #[test]
    fn verify_rejects_tampered_token() {
        let manager = AuthManager::new(b"test-secret-key", 1800);
        let token = manager.create_token("/tmp/vault.json").unwrap();
        assert!(manager.verify_token(&format!("{token}tampered")).is_err());
    }

    #[test]
    fn verify_rejects_garbage_token() {
        let manager = AuthManager::new(b"test-secret-key", 1800);
        assert!(manager.verify_token("not.a.valid.jwt").is_err());
        assert!(manager.verify_token("").is_err());
    }

    #[test]
    fn check_rate_limit_ok_initially() {
        let manager = AuthManager::new(b"secret", 1800);
        assert!(manager.check_rate_limit("client1").is_ok());
    }

    #[test]
    fn rate_limit_blocks_after_max_failures() {
        let manager = AuthManager::new(b"secret", 1800);
        for _ in 0..MAX_ATTEMPTS {
            manager.record_failure("abuser");
        }
        let error = manager.check_rate_limit("abuser").unwrap_err();
        assert_eq!(error.status, axum::http::StatusCode::FORBIDDEN);
        assert!(manager.check_rate_limit("innocent").is_ok());
    }

    #[test]
    fn rate_limit_prunes_empty_buckets_periodically() {
        let manager = AuthManager::new(b"secret", 1800);
        manager.record_aged_failure("stale", Duration::from_secs(LOCKOUT_SECS + 100));
        manager.record_failure("recent");
        assert_eq!(manager.tracked_client_count(), 2);

        // Within the prune interval nothing is swept.
        assert!(manager.check_rate_limit("third").is_ok());
        assert_eq!(manager.tracked_client_count(), 3);

        // Once the interval elapses the stale bucket is dropped, the client
        // with a fresh failure is kept and the new check creates its own entry.
        manager.expire_prune_interval();
        assert!(manager.check_rate_limit("fourth").is_ok());
        assert_eq!(manager.tracked_client_count(), 2);
        assert!(manager.check_rate_limit("fourth").is_ok());

        // Empty buckets from a previous prune interval are removed as well.
        manager.expire_prune_interval();
        assert!(manager.check_rate_limit("fourth").is_ok());
        assert_eq!(manager.tracked_client_count(), 2);
    }

    #[test]
    fn client_id_uses_peer_ip() {
        let peer: SocketAddr = "127.0.0.1:54321".parse().unwrap();
        assert_eq!(client_id(peer), "127.0.0.1");
    }

    #[test]
    fn verify_rejects_expired_token() {
        let manager = AuthManager::new(b"secret", 1);
        let token = manager.create_token("/tmp/vault.json").unwrap();
        // Rewrite the payload expiration to the past while keeping a valid
        // signature is impossible without the secret; instead use a manager
        // that signs an already-expired claim.
        assert!(manager.verify_token(&token).is_ok());
        let expired = encode_hs256(
            b"secret",
            &Claims {
                vault_path: "/tmp/vault.json".into(),
                iat: 0,
                exp: 1,
            },
        )
        .unwrap();
        assert!(manager.verify_token(&expired).is_err());
    }

    #[test]
    fn verify_rejects_wrong_algorithm() {
        let manager = AuthManager::new(b"secret", 1800);
        let header = URL_SAFE_NO_PAD.encode("{\"alg\":\"none\",\"typ\":\"JWT\"}");
        let payload = URL_SAFE_NO_PAD
            .encode(format!(
                r#"{{"vault_path":"/tmp/v.json","iat":0,"exp":{} }}"#,
                u64::MAX
            ))
            .replace(' ', "");
        let token = format!("{header}.{payload}.sig");
        assert!(manager.verify_token(&token).is_err());
    }
}
