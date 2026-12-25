use chrono::{DateTime, Duration, Utc};
use parking_lot::Mutex;
use rand::RngCore;
use sha2::{Digest, Sha256};

use crate::clock::{self, SharedClock};
use crate::protocol::{PairingPayload, PROTOCOL_VERSION};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PairingError {
    #[error("A local HTTPS origin is required.")]
    InvalidEndpoint,
    #[error("Invalid certificate fingerprint.")]
    InvalidFingerprint,
}

#[derive(Default)]
struct Inner {
    pending_hash: Option<[u8; 32]>,
    expires: Option<DateTime<Utc>>,
    failures: u32,
    window: Option<DateTime<Utc>>,
}

/// Single-use, two-minute pairing secrets. Only a SHA-256 digest of the current secret is kept,
/// creating a new code replaces the old one, and failures are limited to five per minute.
pub struct PairingService {
    clock: SharedClock,
    inner: Mutex<Inner>,
}

impl Default for PairingService {
    fn default() -> Self {
        Self::new(clock::system())
    }
}

pub const PAIRING_LIFETIME_SECS: i64 = 120;

impl PairingService {
    pub fn new(clock: SharedClock) -> Self {
        Self { clock, inner: Mutex::new(Inner::default()) }
    }

    pub fn create(&self, pc_id: &str, name: &str, endpoint: &str, fingerprint: &str) -> Result<PairingPayload, PairingError> {
        let url = url::Url::parse(endpoint).map_err(|_| PairingError::InvalidEndpoint)?;
        if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() || url.path() != "/" || url.query().is_some() {
            return Err(PairingError::InvalidEndpoint);
        }
        if fingerprint.len() != 64 || !fingerprint.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(PairingError::InvalidFingerprint);
        }
        let mut secret_bytes = [0u8; 32];
        rand::rng().fill_bytes(&mut secret_bytes);
        let secret = hex::encode_upper(secret_bytes);
        let expires_at = self.clock.now() + Duration::seconds(PAIRING_LIFETIME_SECS);
        let mut inner = self.inner.lock();
        inner.pending_hash = Some(Sha256::digest(secret.as_bytes()).into());
        inner.expires = Some(expires_at);
        Ok(PairingPayload {
            version: PROTOCOL_VERSION,
            pc_id: pc_id.to_owned(),
            name: name.to_owned(),
            endpoint: endpoint.trim_end_matches('/').to_owned(),
            fingerprint: fingerprint.to_owned(),
            secret,
            expires_at,
        })
    }

    pub fn consume(&self, secret: &str, version: i32) -> bool {
        let now = self.clock.now();
        let mut inner = self.inner.lock();
        if inner.window.is_none_or(|w| now - w >= Duration::minutes(1)) {
            inner.failures = 0;
            inner.window = Some(now);
        }
        if inner.failures >= 5 {
            return false;
        }
        let (Some(expected), Some(expires)) = (inner.pending_hash, inner.expires) else {
            inner.failures += 1;
            return false;
        };
        if version != PROTOCOL_VERSION || secret.len() != 64 || now >= expires {
            inner.failures += 1;
            return false;
        }
        let actual: [u8; 32] = Sha256::digest(secret.as_bytes()).into();
        let difference = actual.iter().zip(expected.iter()).fold(0u8, |acc, (a, b)| acc | (a ^ b));
        if difference != 0 {
            inner.failures += 1;
            return false;
        }
        inner.pending_hash = None;
        inner.expires = None;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::ManualClock;

    const ENDPOINT: &str = "https://192.168.1.2:47771";

    fn fingerprint() -> String {
        "A".repeat(64)
    }

    #[test]
    fn pairing_tokens_are_single_use() {
        let p = PairingService::default();
        let q = p.create("pc", "PC", ENDPOINT, &fingerprint()).unwrap();
        assert!(p.consume(&q.secret, 1));
        assert!(!p.consume(&q.secret, 1));
    }

    #[test]
    fn pairing_tokens_expire_at_two_minutes() {
        let c = ManualClock::new();
        let p = PairingService::new(c.clone());
        let q = p.create("pc", "PC", ENDPOINT, &fingerprint()).unwrap();
        c.advance_secs(120);
        assert!(!p.consume(&q.secret, 1));
    }

    #[test]
    fn new_qr_invalidates_old_qr() {
        let p = PairingService::default();
        let a = p.create("pc", "PC", ENDPOINT, &fingerprint()).unwrap();
        let b = p.create("pc", "PC", ENDPOINT, &fingerprint()).unwrap();
        assert!(!p.consume(&a.secret, 1));
        assert!(p.consume(&b.secret, 1));
    }

    #[test]
    fn pairing_brute_force_is_rate_limited() {
        let p = PairingService::default();
        let q = p.create("pc", "PC", ENDPOINT, &fingerprint()).unwrap();
        for _ in 0..5 {
            p.consume(&"0".repeat(64), 1);
        }
        assert!(!p.consume(&q.secret, 1));
    }

    #[test]
    fn rate_limit_window_resets_after_a_minute() {
        let c = ManualClock::new();
        let p = PairingService::new(c.clone());
        let q = p.create("pc", "PC", ENDPOINT, &fingerprint()).unwrap();
        for _ in 0..5 {
            p.consume(&"0".repeat(64), 1);
        }
        c.advance_secs(61);
        assert!(p.consume(&q.secret, 1));
    }

    #[test]
    fn wrong_version_is_rejected() {
        let p = PairingService::default();
        let q = p.create("pc", "PC", ENDPOINT, &fingerprint()).unwrap();
        assert!(!p.consume(&q.secret, 2));
    }

    #[test]
    fn only_local_https_origins_are_accepted() {
        let p = PairingService::default();
        assert_eq!(p.create("pc", "PC", "http://192.168.1.2:47771", &fingerprint()), Err(PairingError::InvalidEndpoint));
        assert_eq!(p.create("pc", "PC", "https://u:p@192.168.1.2:47771", &fingerprint()), Err(PairingError::InvalidEndpoint));
        assert_eq!(p.create("pc", "PC", "https://192.168.1.2:47771/x", &fingerprint()), Err(PairingError::InvalidEndpoint));
        assert_eq!(p.create("pc", "PC", ENDPOINT, "XYZ"), Err(PairingError::InvalidFingerprint));
    }

    #[test]
    fn secret_is_64_uppercase_hex() {
        let q = PairingService::default().create("pc", "PC", ENDPOINT, &fingerprint()).unwrap();
        assert_eq!(q.secret.len(), 64);
        assert!(q.secret.bytes().all(|b| b.is_ascii_digit() || (b'A'..=b'F').contains(&b)));
    }
}
