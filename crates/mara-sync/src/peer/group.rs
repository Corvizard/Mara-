//! This device's key and its group of paired devices (plan 0020).
//!
//! Each device has an Ed25519 key (its identity in TLS). The group is everyone this device
//! syncs with nearby: members (key, name) and removed keys. Two devices merge their groups
//! whenever they meet, by union, and a removed key stays removed, so pairing a third device
//! with either one, or removing one, reaches every member.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair};
use serde::{Deserialize, Serialize};

use crate::keys::to_hex;

/// A device's public key.
pub type Key = [u8; 32];

/// This device's key pair.
pub struct Identity {
    pkcs8: Vec<u8>,
    public: Key,
}

impl Identity {
    /// A new random key.
    pub fn generate() -> Result<Self, String> {
        let doc = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
            .map_err(|_| "couldn't make a device key".to_owned())?;
        Self::from_pkcs8(doc.as_ref().to_vec())
    }

    fn from_pkcs8(pkcs8: Vec<u8>) -> Result<Self, String> {
        let pair = Ed25519KeyPair::from_pkcs8(&pkcs8).map_err(|_| "damaged device key")?;
        let public = pair
            .public_key()
            .as_ref()
            .try_into()
            .map_err(|_| "damaged device key")?;
        Ok(Self { pkcs8, public })
    }

    /// The key saved at `path`, or a new one saved there (readable by this user only).
    pub fn load_or_create(path: &Path) -> Result<Self, String> {
        if let Ok(bytes) = fs::read(path) {
            return Self::from_pkcs8(bytes);
        }
        let id = Self::generate()?;
        write_private(path, &id.pkcs8)?;
        Ok(id)
    }

    pub fn public(&self) -> Key {
        self.public
    }

    pub fn pkcs8(&self) -> &[u8] {
        &self.pkcs8
    }
}

/// Write `data` atomically, readable by this user only where the OS supports it.
fn write_private(path: &Path, data: &[u8]) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, data).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
    }
    fs::rename(&tmp, path).map_err(|e| e.to_string())
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Member {
    pub name: String,
    /// When the name was set (Unix seconds): the newest name wins a merge.
    pub named: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Group {
    /// By key, as hex.
    pub members: BTreeMap<String, Member>,
    /// Keys (hex) removed from the group, for good.
    pub removed: BTreeSet<String>,
}

/// Longest device name kept.
const MAX_NAME: usize = 64;

pub fn clean_name(name: &str) -> String {
    let name: String = name.chars().filter(|c| !c.is_control()).collect();
    let name = name.trim();
    let name: String = name.chars().take(MAX_NAME).collect();
    if name.is_empty() {
        "Device".into()
    } else {
        name
    }
}

impl Group {
    pub fn is_member(&self, key: &Key) -> bool {
        let k = to_hex(key);
        self.members.contains_key(&k) && !self.removed.contains(&k)
    }

    pub fn is_removed(&self, key: &Key) -> bool {
        self.removed.contains(&to_hex(key))
    }

    /// Add or rename a member.
    pub fn set(&mut self, key: &Key, name: &str, now: u64) {
        let m = Member {
            name: clean_name(name),
            named: now,
        };
        self.members.insert(to_hex(key), m);
    }

    pub fn remove(&mut self, key_hex: &str) {
        self.removed.insert(key_hex.to_owned());
    }

    /// Members that aren't removed.
    pub fn active(&self) -> impl Iterator<Item = (&String, &Member)> {
        self.members
            .iter()
            .filter(|(k, _)| !self.removed.contains(*k))
    }

    /// Take in another device's view of the group.
    pub fn merge(&mut self, other: &Group) {
        for (k, m) in &other.members {
            let newer = self.members.get(k).is_none_or(|mine| m.named > mine.named);
            if newer {
                self.members.insert(k.clone(), m.clone());
            }
        }
        self.removed.extend(other.removed.iter().cloned());
    }

    pub fn load(path: &Path) -> Self {
        fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let json = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        write_private(path, &json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_merge_by_union_and_removal_wins() {
        let (a, b, c) = ([1u8; 32], [2u8; 32], [3u8; 32]);
        let mut g1 = Group::default();
        g1.set(&a, "Laptop", 10);
        g1.set(&b, "Phone", 10);
        let mut g2 = Group::default();
        g2.set(&b, "My phone", 20);
        g2.set(&c, "PC", 10);
        g2.remove(&to_hex(&a));
        g1.merge(&g2);
        assert_eq!(g1.members[&to_hex(&b)].name, "My phone");
        assert!(g1.is_member(&c) && g1.is_member(&b));
        assert!(!g1.is_member(&a) && g1.is_removed(&a));
        // Merging an older view brings nothing back.
        let mut old = Group::default();
        old.set(&a, "Laptop", 30);
        old.set(&b, "Phone", 5);
        g1.merge(&old);
        assert!(!g1.is_member(&a));
        assert_eq!(g1.members[&to_hex(&b)].name, "My phone");
        assert_eq!(g1.active().count(), 2);
    }

    #[test]
    fn names_are_cleaned() {
        assert_eq!(clean_name("  Pixel\n8  "), "Pixel8");
        assert_eq!(clean_name("\t"), "Device");
        assert_eq!(clean_name(&"x".repeat(100)).len(), MAX_NAME);
    }

    #[test]
    fn device_keys_persist() {
        let dir = std::env::temp_dir().join(format!("mara-identity-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("device.key");
        let a = Identity::load_or_create(&path).unwrap();
        let b = Identity::load_or_create(&path).unwrap();
        assert_eq!(a.public(), b.public());
        assert_ne!(a.public(), Identity::generate().unwrap().public());
        fs::remove_dir_all(&dir).unwrap();
    }
}
