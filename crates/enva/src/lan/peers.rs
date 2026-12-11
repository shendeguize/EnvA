//! Persistent list of paired LAN devices. No secrets or passwords live here.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use base64::{engine::general_purpose::STANDARD as B64, Engine};
use serde::{Deserialize, Serialize};

use super::{identity::write_private_atomic, LanError};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PeerRecord {
    pub id: String,
    pub name: String,
    pub public_key: String,
    pub paired_at: String,
    pub last_host: Option<String>,
    pub last_port: Option<u16>,
    pub last_seen: Option<String>,
    pub protocol: u8,
}

impl PeerRecord {
    pub fn public_key_bytes(&self) -> Result<Vec<u8>, LanError> {
        B64.decode(self.public_key.as_bytes())
            .map_err(|error| LanError::KeyStore(format!("invalid peer public key: {error}")))
    }

    pub fn fingerprint(&self) -> String {
        self.public_key_bytes()
            .map(|key| super::identity::fingerprint(&key))
            .unwrap_or_default()
    }
}

pub struct PeerStore {
    path: PathBuf,
    peers: BTreeMap<String, PeerRecord>,
}

impl PeerStore {
    pub fn load_default() -> Result<Self, LanError> {
        Self::load_at(Self::default_path())
    }

    pub fn default_path() -> PathBuf {
        if let Some(path) = std::env::var_os("ENVA_LAN_PEERS_PATH") {
            return PathBuf::from(path);
        }
        dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".enva")
            .join("peers.json")
    }

    pub fn load_at(path: impl AsRef<Path>) -> Result<Self, LanError> {
        let path = path.as_ref().to_path_buf();
        if !path.exists() {
            return Ok(Self {
                path,
                peers: BTreeMap::new(),
            });
        }
        let raw = std::fs::read(&path)
            .map_err(|error| LanError::KeyStore(format!("read {}: {error}", path.display())))?;
        let list: Vec<PeerRecord> = serde_json::from_slice(&raw)
            .map_err(|error| LanError::KeyStore(format!("parse {}: {error}", path.display())))?;
        let peers = list
            .into_iter()
            .map(|peer| (peer.id.clone(), peer))
            .collect();
        Ok(Self { path, peers })
    }

    pub fn all(&self) -> Vec<PeerRecord> {
        self.peers.values().cloned().collect()
    }

    pub fn get(&self, id: &str) -> Option<&PeerRecord> {
        self.peers.get(id)
    }

    pub fn by_public_key(&self, public_key: &[u8]) -> Option<&PeerRecord> {
        let encoded = B64.encode(public_key);
        self.peers.values().find(|peer| peer.public_key == encoded)
    }

    pub fn upsert(&mut self, peer: PeerRecord) -> Result<(), LanError> {
        self.peers.insert(peer.id.clone(), peer);
        self.save()
    }

    pub fn remove(&mut self, id: &str) -> Result<bool, LanError> {
        let removed = self.peers.remove(id).is_some();
        if removed {
            self.save()?;
        }
        Ok(removed)
    }

    pub fn save(&self) -> Result<(), LanError> {
        let list: Vec<&PeerRecord> = self.peers.values().collect();
        let content = serde_json::to_vec_pretty(&list)?;
        write_private_atomic(&self.path, &content)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer(id: &str, name: &str) -> PeerRecord {
        PeerRecord {
            id: id.into(),
            name: name.into(),
            public_key: B64.encode([1u8; 32]),
            paired_at: "now".into(),
            last_host: Some("127.0.0.1".into()),
            last_port: Some(9018),
            last_seen: None,
            protocol: 1,
        }
    }

    #[test]
    fn peer_store_roundtrip_and_removal() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("peers.json");
        let mut store = PeerStore::load_at(&path).unwrap();
        store.upsert(peer("peer-a", "A")).unwrap();
        store.upsert(peer("peer-b", "B")).unwrap();
        let reloaded = PeerStore::load_at(&path).unwrap();
        assert_eq!(reloaded.all().len(), 2);
        assert!(reloaded.get("peer-a").is_some());
        assert!(reloaded.by_public_key(&[1u8; 32]).is_some());
        let mut store = PeerStore::load_at(&path).unwrap();
        assert!(reloaded.path().ends_with("peers.json"));
        assert!(store.remove("peer-a").unwrap());
        assert!(PeerStore::load_at(&path).unwrap().get("peer-a").is_none());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
    }
}
