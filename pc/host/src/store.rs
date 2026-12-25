//! Durable, DPAPI-protected state: this PC's identity, its TLS certificate and the paired phones.
//!
//! Files use the same names and JSON layout as the previous Windows app (`identity.bin`,
//! `certificate.bin`, `devices.bin` under `%LOCALAPPDATA%\Camber`), so phones paired before the
//! upgrade stay paired and keep trusting the same certificate fingerprint.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use parking_lot::Mutex;
use rand::RngCore;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};

use camber_core::Device;

use crate::dpapi;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct StoredDeviceRecord {
    id: String,
    name: String,
    platform: String,
    paired_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct StoredDevice {
    device: StoredDeviceRecord,
    token_hash: String,
}

pub struct Store {
    root: PathBuf,
    pc_id: String,
    devices: Mutex<BTreeMap<String, StoredDevice>>,
}

/// `%LOCALAPPDATA%\Camber`, or `CAMBER_DATA_DIR` for isolated test runs.
pub fn default_root() -> PathBuf {
    if let Some(dir) = std::env::var_os("CAMBER_DATA_DIR") {
        return PathBuf::from(dir);
    }
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("Camber")
}

impl Store {
    pub fn open(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        fs::create_dir_all(&root).with_context(|| format!("Could not create {}", root.display()))?;
        let pc_id = match read::<String>(&root, "identity") {
            Ok(Some(id)) if !id.is_empty() => id,
            _ => {
                let id = uuid::Uuid::new_v4().simple().to_string();
                write(&root, "identity", &id)?;
                id
            }
        };
        // A damaged device list fails closed: no phone is trusted until it pairs again.
        let devices = read::<BTreeMap<String, StoredDevice>>(&root, "devices").ok().flatten().unwrap_or_default();
        Ok(Self { root, pc_id, devices: Mutex::new(devices) })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn pc_id(&self) -> &str {
        &self.pc_id
    }

    pub fn read_secret<T: DeserializeOwned>(&self, name: &str) -> Result<Option<T>> {
        read(&self.root, name)
    }

    pub fn write_secret<T: Serialize>(&self, name: &str, value: &T) -> Result<()> {
        write(&self.root, name, value)
    }

    /// Enrolls a phone. Only a SHA-256 digest of its 256-bit bearer token is stored.
    pub fn add(&self, name: &str, platform: &str) -> Result<(Device, String)> {
        let mut token = [0u8; 32];
        rand::rng().fill_bytes(&mut token);
        let device = Device {
            id: uuid::Uuid::new_v4().simple().to_string(),
            name: name.to_owned(),
            platform: platform.to_owned(),
            paired_at: Utc::now(),
        };
        let record = StoredDevice {
            device: StoredDeviceRecord {
                id: device.id.clone(),
                name: device.name.clone(),
                platform: device.platform.clone(),
                paired_at: device.paired_at,
            },
            token_hash: hex::encode_upper(Sha256::digest(token)),
        };
        let mut devices = self.devices.lock();
        devices.insert(device.id.clone(), record);
        write(&self.root, "devices", &*devices)?;
        Ok((device, hex::encode_upper(token)))
    }

    pub fn authenticate(&self, id: &str, token: &str) -> bool {
        let devices = self.devices.lock();
        let Some(entry) = devices.get(id) else { return false };
        if token.len() != 64 {
            return false;
        }
        let (Ok(token), Ok(expected)) = (hex::decode(token), hex::decode(&entry.token_hash)) else { return false };
        let actual = Sha256::digest(token);
        expected.len() == actual.len() && expected.iter().zip(actual.iter()).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
    }

    pub fn devices(&self) -> Vec<Device> {
        let mut list: Vec<Device> = self
            .devices
            .lock()
            .values()
            .map(|d| Device {
                id: d.device.id.clone(),
                name: d.device.name.clone(),
                platform: d.device.platform.clone(),
                paired_at: d.device.paired_at,
            })
            .collect();
        list.sort_by(|a, b| b.paired_at.cmp(&a.paired_at));
        list
    }

    pub fn revoke(&self, id: &str) -> Result<bool> {
        let mut devices = self.devices.lock();
        let removed = devices.remove(id).is_some();
        if removed {
            write(&self.root, "devices", &*devices)?;
        }
        Ok(removed)
    }
}

fn path(root: &Path, name: &str) -> PathBuf {
    root.join(format!("{name}.bin"))
}

fn read<T: DeserializeOwned>(root: &Path, name: &str) -> Result<Option<T>> {
    let file = path(root, name);
    if !file.exists() {
        return Ok(None);
    }
    let sealed = fs::read(&file)?;
    let mut bytes = dpapi::unprotect(&sealed)?;
    let parsed = serde_json::from_slice(&bytes).context("Stored data is damaged");
    bytes.iter_mut().for_each(|b| *b = 0);
    parsed.map(Some)
}

fn write<T: Serialize + ?Sized>(root: &Path, name: &str, value: &T) -> Result<()> {
    let mut bytes = serde_json::to_vec(value)?;
    let sealed = dpapi::protect(&bytes);
    bytes.iter_mut().for_each(|b| *b = 0);
    let file = path(root, name);
    let temp = file.with_extension("bin.tmp");
    fs::write(&temp, sealed?)?;
    fs::rename(&temp, &file)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("camber-store-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn identity_persists_and_devices_authenticate() {
        let root = temp_root();
        let store = Store::open(&root).unwrap();
        let (device, token) = store.add("Pixel", "android").unwrap();
        assert!(store.authenticate(&device.id, &token));
        assert!(store.authenticate(&device.id, &token.to_lowercase()), "hex is case-insensitive like the previous app");
        assert!(!store.authenticate(&device.id, &"0".repeat(64)));
        assert!(!store.authenticate("unknown", &token));
        assert!(!store.authenticate(&device.id, "short"));

        let reopened = Store::open(&root).unwrap();
        assert_eq!(reopened.pc_id(), store.pc_id());
        assert!(reopened.authenticate(&device.id, &token));
        assert!(reopened.revoke(&device.id).unwrap());
        assert!(!reopened.authenticate(&device.id, &token));
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn device_file_matches_previous_windows_layout() {
        let root = temp_root();
        let store = Store::open(&root).unwrap();
        let (device, _) = store.add("Galaxy", "android").unwrap();
        let raw: serde_json::Value = store.read_secret("devices").unwrap().unwrap();
        let entry = &raw[&device.id];
        assert_eq!(entry["Device"]["Name"], "Galaxy");
        assert_eq!(entry["TokenHash"].as_str().unwrap().len(), 64);
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn damaged_device_list_fails_closed() {
        let root = temp_root();
        fs::write(root.join("devices.bin"), b"not protected").unwrap();
        let store = Store::open(&root).unwrap();
        assert!(store.devices().is_empty());
        fs::remove_dir_all(root).ok();
    }
}
