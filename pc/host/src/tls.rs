//! The PC's self-signed TLS identity. Phones pin the SHA-256 fingerprint of this certificate,
//! carried in the pairing QR code, so no certificate authority is ever involved.

use std::sync::Arc;

use anyhow::{Context, Result, anyhow, bail};
use base64::Engine;
use p12_keystore::{KeyStore, KeyStoreEntry, Pkcs12ImportPolicy, PrivateKeyChain};
use rustls::ServerConfig;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use sha2::{Digest, Sha256};

use crate::store::Store;

pub struct Identity {
    pub certificate: CertificateDer<'static>,
    key: PrivatePkcs8KeyDer<'static>,
    pub fingerprint: String,
}

impl Identity {
    fn new(certificate: Vec<u8>, key: Vec<u8>) -> Self {
        let fingerprint = hex::encode_upper(Sha256::digest(&certificate));
        Self { certificate: CertificateDer::from(certificate), key: PrivatePkcs8KeyDer::from(key), fingerprint }
    }

    /// Loads the stored identity, or creates and stores a new RSA-3072 identity.
    pub fn load_or_create(store: &Store) -> Result<Self> {
        if let Ok(Some(encoded)) = store.read_secret::<String>("certificate") {
            match decode_pfx(&encoded) {
                Ok(identity) => return Ok(identity),
                Err(error) => tracing::warn!("stored certificate unusable, creating a new one: {error:#}"),
            }
        }
        let identity = generate()?;
        store.write_secret("certificate", &encode_pfx(&identity)?)?;
        Ok(identity)
    }

    pub fn server_config(&self) -> Result<Arc<ServerConfig>> {
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let mut config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()?
            .with_no_client_auth()
            .with_single_cert(vec![self.certificate.clone()], PrivateKeyDer::Pkcs8(self.key.clone_key()))
            .context("TLS identity rejected")?;
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(Arc::new(config))
    }
}

fn generate() -> Result<Identity> {
    let key = rcgen::KeyPair::generate_rsa_for(&rcgen::PKCS_RSA_SHA256, rcgen::RsaKeySize::_3072)?;
    let mut params = rcgen::CertificateParams::default();
    let mut name = rcgen::DistinguishedName::new();
    name.push(rcgen::DnType::CommonName, "Camber Local Camera");
    params.distinguished_name = name;
    params.key_usages = vec![rcgen::KeyUsagePurpose::DigitalSignature, rcgen::KeyUsagePurpose::KeyEncipherment];
    let now = time_now();
    params.not_before = now - rcgen_days(1);
    params.not_after = now + rcgen_days(730);
    let certificate = params.self_signed(&key)?;
    Ok(Identity::new(certificate.der().to_vec(), key.serialize_der()))
}

fn time_now() -> time::OffsetDateTime {
    time::OffsetDateTime::now_utc()
}

fn rcgen_days(days: i64) -> time::Duration {
    time::Duration::days(days)
}

/// The store keeps a password-less PKCS#12 archive, base64-encoded, like the previous Windows app.
fn decode_pfx(encoded: &str) -> Result<Identity> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(encoded.trim())?;
    let keystore = KeyStore::from_pkcs12(&bytes, "", Pkcs12ImportPolicy::Relaxed).map_err(|e| anyhow!("{e:?}"))?;
    let (_, chain) = keystore.private_key_chain().ok_or_else(|| anyhow!("archive has no private key"))?;
    let certificate = chain.certs().first().ok_or_else(|| anyhow!("archive has no certificate"))?;
    if chain.key().as_der().is_empty() {
        bail!("archive key is empty");
    }
    Ok(Identity::new(certificate.as_der().to_vec(), chain.key().as_der().to_vec()))
}

fn encode_pfx(identity: &Identity) -> Result<String> {
    let certificate = p12_keystore::Certificate::from_der(identity.certificate.as_ref()).map_err(|e| anyhow!("{e:?}"))?;
    let key = p12_keystore::PrivateKey::from_der(identity.key.secret_pkcs8_der()).map_err(|e| anyhow!("{e:?}"))?;
    let local_key_id = Sha256::digest(identity.certificate.as_ref()).to_vec();
    let mut keystore = KeyStore::new();
    keystore.add_entry("camber", KeyStoreEntry::PrivateKeyChain(PrivateKeyChain::new(local_key_id, key, vec![certificate])));
    let bytes = keystore.writer("").write().map_err(|e| anyhow!("{e:?}"))?;
    Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_round_trips_through_the_store() {
        let root = std::env::temp_dir().join(format!("camber-tls-{}", uuid::Uuid::new_v4().simple()));
        let store = Store::open(&root).unwrap();
        let first = Identity::load_or_create(&store).unwrap();
        assert_eq!(first.fingerprint.len(), 64);
        first.server_config().unwrap();
        let second = Identity::load_or_create(&store).unwrap();
        assert_eq!(first.fingerprint, second.fingerprint, "a restart must keep the pinned fingerprint");
        std::fs::remove_dir_all(root).ok();
    }

    /// Reads the certificate the previous Windows app created, when one exists on this machine,
    /// without changing it. Skips silently elsewhere (CI).
    #[test]
    fn previous_windows_certificate_is_readable() {
        let Some(base) = std::env::var_os("LOCALAPPDATA") else { return };
        let root = std::path::PathBuf::from(base).join("Camber");
        if !root.join("certificate.bin").exists() {
            return;
        }
        let sealed = std::fs::read(root.join("certificate.bin")).unwrap();
        let json = crate::dpapi::unprotect(&sealed).unwrap();
        let encoded: String = serde_json::from_slice(&json).unwrap();
        let identity = decode_pfx(&encoded).expect("legacy certificate parses");
        identity.server_config().expect("legacy certificate serves TLS");
    }
}
