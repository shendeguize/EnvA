//! Long-running LAN peer listener, pairing state, and sync backend.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use serde::Serialize;
use tokio::net::{TcpListener, TcpStream};

use crate::config::Config;

use super::config_sync::PortableConfig;
use super::discovery::{is_private_ip, DiscoveredPeer, Discovery};
use super::identity::{generate_pairing_code, pairing_psk, write_private_atomic, Identity};
use super::peers::{PeerRecord, PeerStore};
use super::transport::{
    is_pair_magic, is_sync_magic, pair_as_initiator, pair_as_responder, read_magic, sha256_hex,
    sync_as_responder, sync_request, PairingResult, SecureChannel, SyncCommand, SyncResponse, Wire,
};
use super::{
    LanError, DEFAULT_LAN_PORT, PAIRING_ATTEMPTS_PER_WINDOW, PAIRING_TTL_SECS, PAIRING_WINDOW_SECS,
    PROTOCOL_VERSION,
};

#[derive(Debug, Clone, Serialize)]
pub struct LanStatus {
    pub enabled: bool,
    pub running: bool,
    pub device_name: String,
    pub device_name_auto: bool,
    pub port: u16,
    pub discovery: bool,
    pub id: String,
    pub fingerprint: String,
    pub paired_peers: usize,
    pub nearby_peers: usize,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PairingCode {
    pub code: String,
    pub expires_in: u64,
    pub device_name: String,
}

struct PairingOffer {
    psk: [u8; 32],
    expires_at: Instant,
    attempts: u32,
}

struct AttemptWindow {
    started: Instant,
    count: u32,
}

pub struct LanService {
    config: Arc<RwLock<Config>>,
    config_path: PathBuf,
    vault_path: String,
    identity: Identity,
    peers: Arc<Mutex<PeerStore>>,
    discovery: RwLock<Arc<Discovery>>,
    pairing: Arc<Mutex<Option<PairingOffer>>>,
    attempts: Arc<Mutex<HashMap<IpAddr, AttemptWindow>>>,
    running: AtomicBool,
    port: u16,
    discovery_enabled: bool,
    error: Option<String>,
}

impl LanService {
    pub fn new(
        config: Config,
        vault_path: String,
        config_path: PathBuf,
    ) -> Result<Arc<Self>, LanError> {
        let identity = Identity::load_or_create()?;
        let peers = PeerStore::load_default()?;
        let port = config.lan.port;
        let discovery_enabled = config.lan.discovery;
        let device_name = config.lan.device_name();
        let discovery = Arc::new(Discovery::start(
            &identity,
            &device_name,
            port,
            config.lan.enabled && discovery_enabled,
        )?);
        Ok(Arc::new(Self {
            config: Arc::new(RwLock::new(config)),
            config_path,
            vault_path,
            identity,
            peers: Arc::new(Mutex::new(peers)),
            discovery: RwLock::new(discovery),
            pairing: Arc::new(Mutex::new(None)),
            attempts: Arc::new(Mutex::new(HashMap::new())),
            running: AtomicBool::new(false),
            port,
            discovery_enabled,
            error: None,
        }))
    }

    /// Starts the LAN listener when enabled (or forced by `--lan`).
    pub async fn start(self: &Arc<Self>, force: bool) -> Result<bool, LanError> {
        let enabled = force
            || self
                .config
                .read()
                .map(|config| config.lan.enabled)
                .unwrap_or(false);
        if !enabled {
            return Ok(false);
        }
        if self.running.load(Ordering::Relaxed) {
            return Ok(true);
        }
        let addr = SocketAddr::from(([0, 0, 0, 0], self.port));
        let listener = TcpListener::bind(addr).await.map_err(|error| {
            LanError::Io(std::io::Error::new(
                error.kind(),
                format!("bind LAN port {}: {error}", self.port),
            ))
        })?;
        self.running.store(true, Ordering::Relaxed);
        let service = Arc::clone(self);
        tokio::spawn(async move {
            loop {
                match listener.accept().await {
                    Ok((stream, addr)) => {
                        let service = Arc::clone(&service);
                        tokio::spawn(async move {
                            if let Err(error) = service.handle_connection(stream, addr).await {
                                tracing::debug!("LAN connection from {addr} ended: {error}");
                            }
                        });
                    }
                    Err(error) => {
                        tracing::warn!("LAN accept failed: {error}");
                        tokio::time::sleep(Duration::from_millis(250)).await;
                    }
                }
            }
        });
        Ok(true)
    }

    pub fn status(&self) -> LanStatus {
        let current = self.current_config();
        let enabled = current.lan.enabled;
        let device_name = current.lan.device_name();
        let paired = self
            .peers
            .lock()
            .map(|peers| peers.all().len())
            .unwrap_or(0);
        let nearby = self.nearby().len();
        LanStatus {
            enabled,
            running: self.running.load(Ordering::Relaxed),
            device_name,
            device_name_auto: current.lan.device_name.is_none()
                || current
                    .lan
                    .device_name
                    .as_deref()
                    .map(|name| name.trim().is_empty())
                    .unwrap_or(true),
            port: self.port,
            discovery: self.discovery_enabled,
            id: self.identity.id(),
            fingerprint: self.identity.fingerprint(),
            paired_peers: paired,
            nearby_peers: nearby,
            error: self.error.clone(),
        }
    }

    pub fn peers(&self) -> Vec<PeerRecord> {
        let discovered = self
            .discovery
            .read()
            .map(|discovery| discovery.list())
            .unwrap_or_default();
        let Ok(mut peers) = self.peers.lock() else {
            return Vec::new();
        };
        for record in peers.all() {
            let Some(current) = discovered.iter().find(|peer| peer.id == record.id) else {
                continue;
            };
            let name = current.name.trim();
            if name.is_empty() || name == record.name {
                continue;
            }
            let mut updated = record;
            updated.name = name.to_string();
            updated.last_host = Some(current.host.clone());
            updated.last_port = Some(current.port);
            updated.last_seen = Some(now_iso());
            let _ = peers.upsert(updated);
        }
        peers.all()
    }

    pub fn nearby(&self) -> Vec<DiscoveredPeer> {
        let paired = self.peers.lock().map(|p| p.all()).unwrap_or_default();
        let paired_ids: std::collections::HashSet<_> =
            paired.iter().map(|p| p.id.as_str()).collect();
        self.discovery
            .read()
            .map(|discovery| discovery.list())
            .unwrap_or_default()
            .into_iter()
            .filter(|peer| !paired_ids.contains(peer.id.as_str()))
            .collect()
    }

    pub fn add_manual(
        &self,
        host: &str,
        port: u16,
        name: &str,
    ) -> Result<DiscoveredPeer, LanError> {
        self.discovery
            .read()
            .map_err(|_| LanError::Discovery("discovery lock poisoned".into()))?
            .add_manual(host, port, name)
    }

    /// Rebuild the mDNS browser/advertisement. Useful after Wi-Fi changes or
    /// when a long-lived browser misses peer announcements.
    pub fn refresh_discovery(&self) -> Result<(), LanError> {
        let config = self.current_config();
        let name = config.lan.device_name();
        let fresh = Arc::new(Discovery::start(
            &self.identity,
            &name,
            self.port,
            config.lan.enabled && self.discovery_enabled,
        )?);
        let mut guard = self
            .discovery
            .write()
            .map_err(|_| LanError::Discovery("discovery lock poisoned".into()))?;
        *guard = fresh;
        Ok(())
    }

    /// Persist a custom device name and re-advertise it immediately.
    pub fn rename_device(&self, name: &str) -> Result<String, LanError> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 64 || name.chars().any(char::is_control) {
            return Err(LanError::Config(
                "device name must be 1-64 printable characters".into(),
            ));
        }
        let mut config = self.current_config();
        config.lan.device_name = Some(name.to_string());
        let yaml = serde_norway::to_string(&config)
            .map_err(|error| LanError::Config(format!("serialize config: {error}")))?;
        if self.config_path.exists() {
            let backup = self.config_path.with_extension(format!(
                "yaml.bak.{}",
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|duration| duration.as_secs())
                    .unwrap_or(0)
            ));
            let _ = std::fs::copy(&self.config_path, &backup);
        }
        write_private_atomic(&self.config_path, yaml.as_bytes())?;
        if let Ok(mut guard) = self.config.write() {
            *guard = config;
        }
        self.refresh_discovery()?;
        Ok(name.to_string())
    }

    pub fn config_snapshot(&self) -> Option<Config> {
        Some(self.current_config())
    }

    /// Re-read the config file so CLI/UI changes from another process are
    /// visible to the long-running LAN service on its next request.
    fn current_config(&self) -> Config {
        let path = self.config_path.to_str();
        if let Some(path) = path {
            if self.config_path.exists() {
                return crate::config::ConfigLoader::load(Some(path), None);
            }
        }
        self.config
            .read()
            .map(|config| config.clone())
            .unwrap_or_default()
    }

    pub fn unpair(&self, peer_id: &str) -> Result<bool, LanError> {
        self.peers
            .lock()
            .map_err(|_| LanError::KeyStore("peer store lock poisoned".into()))?
            .remove(peer_id)
    }

    /// Applies portable config locally, writing the same backup + normalized
    /// YAML as a peer-initiated config put.
    pub fn apply_config_local(&self, config: PortableConfig) -> Result<(), LanError> {
        self.apply_config(config)
    }

    pub fn start_pairing(&self) -> Result<PairingCode, LanError> {
        if !self.running.load(Ordering::Relaxed) {
            return Err(LanError::NotRunning);
        }
        let code = generate_pairing_code();
        let psk = pairing_psk(&code)?;
        if let Ok(mut offer) = self.pairing.lock() {
            *offer = Some(PairingOffer {
                psk,
                expires_at: Instant::now() + Duration::from_secs(PAIRING_TTL_SECS),
                attempts: 0,
            });
        }
        Ok(PairingCode {
            code,
            expires_in: PAIRING_TTL_SECS,
            device_name: self.status().device_name,
        })
    }

    /// Client side: connect to a visible peer and present the code shown there.
    pub async fn accept_pairing(
        &self,
        discovery_id: &str,
        code: &str,
    ) -> Result<PeerRecord, LanError> {
        let psk = pairing_psk(code)?;
        let peer = self
            .discovery
            .read()
            .map(|discovery| discovery.list())
            .unwrap_or_default()
            .into_iter()
            .find(|peer| peer.id == discovery_id)
            .ok_or_else(|| LanError::InvalidAddress("peer is no longer visible".into()))?;
        let addr: SocketAddr = format!("{}:{}", peer.host, peer.port)
            .parse()
            .map_err(|_| LanError::InvalidAddress(format!("{}:{}", peer.host, peer.port)))?;
        let name = self.status().device_name;
        let result = pair_as_initiator(addr, &psk, &self.identity, &name, self.port).await?;
        let mut record = result.peer;
        record.last_host = Some(peer.host.clone());
        record.last_port = Some(peer.port);
        if let Ok(mut peers) = self.peers.lock() {
            peers.upsert(record.clone())?;
        }
        Ok(record)
    }

    pub async fn sync_with(
        &self,
        peer_id: &str,
        command: SyncCommand,
    ) -> Result<SyncResponse, LanError> {
        let peer = self
            .peers
            .lock()
            .map(|peers| peers.get(peer_id).cloned())
            .ok()
            .flatten()
            .ok_or(LanError::NotPaired)?;
        let discovered = self
            .discovery
            .read()
            .map(|discovery| discovery.list())
            .unwrap_or_default()
            .into_iter()
            .find(|candidate| candidate.id == peer_id);
        let host = peer
            .last_host
            .clone()
            .or_else(|| discovered.as_ref().map(|candidate| candidate.host.clone()))
            .ok_or_else(|| {
                LanError::InvalidAddress("paired peer has no address; rediscover it".into())
            })?;
        let port = peer
            .last_port
            .or_else(|| discovered.as_ref().map(|candidate| candidate.port))
            .unwrap_or(DEFAULT_LAN_PORT);
        let addr: SocketAddr = format!("{host}:{port}")
            .parse()
            .map_err(|_| LanError::InvalidAddress(format!("{host}:{port}")))?;
        let response = sync_request(
            addr,
            &peer,
            &self.identity,
            &self.status().device_name,
            command,
        )
        .await?;
        if let Ok(mut peers) = self.peers.lock() {
            if let Some(mut entry) = peers.get(peer_id).cloned() {
                entry.last_seen = Some(now_iso());
                entry.last_host = Some(host);
                entry.last_port = Some(port);
                let _ = peers.upsert(entry);
            }
        }
        Ok(response)
    }

    async fn handle_connection(
        self: Arc<Self>,
        mut stream: TcpStream,
        addr: SocketAddr,
    ) -> Result<(), LanError> {
        if !is_private_ip(addr.ip()) {
            return Err(LanError::InvalidAddress(format!(
                "refusing non-private peer {}",
                addr.ip()
            )));
        }
        let magic = read_magic(&mut stream).await?;
        if is_pair_magic(&magic) {
            return self.handle_pair_connection(stream, addr).await;
        }
        if is_sync_magic(&magic) {
            return self.handle_sync_connection(stream, addr).await;
        }
        Err(LanError::Transport("unknown connection magic".into()))
    }

    async fn handle_pair_connection(
        self: Arc<Self>,
        stream: TcpStream,
        addr: SocketAddr,
    ) -> Result<(), LanError> {
        if !self.allow_pairing_attempt(addr.ip()) {
            return Err(LanError::PairingRateLimited);
        }
        let token = {
            let mut offer = self
                .pairing
                .lock()
                .map_err(|_| LanError::Transport("pairing state poisoned".into()))?;
            let Some(active) = offer.as_mut() else {
                return Err(LanError::PairingExpired);
            };
            if Instant::now() >= active.expires_at {
                *offer = None;
                return Err(LanError::PairingExpired);
            }
            active.attempts += 1;
            if active.attempts > PAIRING_ATTEMPTS_PER_WINDOW {
                *offer = None;
                return Err(LanError::PairingRateLimited);
            }
            active.psk
        };
        let name = self.status().device_name;
        let result: PairingResult =
            pair_as_responder(stream, &token, &self.identity, &name, self.port).await?;
        let mut peer = result.peer;
        peer.last_host = Some(addr.ip().to_string());
        if let Ok(mut peers) = self.peers.lock() {
            peers.upsert(peer)?;
        }
        if let Ok(mut offer) = self.pairing.lock() {
            *offer = None;
        }
        Ok(())
    }

    async fn handle_sync_connection(
        self: Arc<Self>,
        stream: TcpStream,
        _addr: SocketAddr,
    ) -> Result<(), LanError> {
        let (mut channel, remote_static) = sync_as_responder(stream, &self.identity).await?;
        let hello = channel.recv_wire().await?;
        let (protocol, remote_name) = match hello {
            Wire::SyncHello { protocol, name } => (protocol, name),
            other => {
                let _ = channel
                    .send_wire(&Wire::Error {
                        message: format!("expected SyncHello, got {other:?}"),
                    })
                    .await;
                return Err(LanError::Transport("unexpected sync hello".into()));
            }
        };
        if protocol != PROTOCOL_VERSION {
            let _ = channel
                .send_wire(&Wire::Error {
                    message: format!(
                        "protocol mismatch: peer {protocol}, local {PROTOCOL_VERSION}"
                    ),
                })
                .await;
            return Err(LanError::ProtocolMismatch {
                peer: protocol,
                local: PROTOCOL_VERSION,
            });
        }
        let mut authorized_peer = self
            .peers
            .lock()
            .ok()
            .and_then(|peers| peers.by_public_key(&remote_static).cloned());
        let authorized = authorized_peer.is_some();
        if let Some(peer) = authorized_peer.as_mut() {
            let name = remote_name.trim();
            if !name.is_empty() && name != peer.name {
                peer.name = name.to_string();
                peer.last_seen = Some(now_iso());
                if let Ok(mut peers) = self.peers.lock() {
                    let _ = peers.upsert(peer.clone());
                }
            }
        }
        if !authorized {
            let _ = channel
                .send_wire(&Wire::Error {
                    message: "peer is not paired".into(),
                })
                .await;
            return Err(LanError::NotPaired);
        }
        channel.send_wire(&Wire::Ok).await?;
        let request = channel.recv_wire().await?;
        let result = self.handle_sync_request(&mut channel, request).await;
        if let Err(error) = &result {
            let _ = channel
                .send_wire(&Wire::Error {
                    message: error.to_string(),
                })
                .await;
        }
        result
    }

    async fn handle_sync_request(
        &self,
        channel: &mut SecureChannel,
        request: Wire,
    ) -> Result<(), LanError> {
        match request {
            Wire::GetVaultInfo => {
                let info = self.vault_info()?;
                channel
                    .send_wire(&Wire::VaultInfo {
                        exists: info.0,
                        size: info.1,
                        sha256: info.2,
                    })
                    .await?;
            }
            Wire::GetVault => {
                let bytes = std::fs::read(&self.vault_path).map_err(|error| {
                    LanError::Sync(format!("read local vault '{}': {error}", self.vault_path))
                })?;
                channel
                    .send_wire(&Wire::VaultData {
                        data_b64: B64.encode(&bytes),
                        sha256: sha256_hex(&bytes),
                    })
                    .await?;
            }
            Wire::PutVault {
                expected_sha256,
                sha256,
                data_b64,
            } => {
                let bytes = B64
                    .decode(data_b64.as_bytes())
                    .map_err(|error| LanError::Sync(format!("invalid vault payload: {error}")))?;
                if sha256_hex(&bytes) != sha256 {
                    return Err(LanError::Sync(
                        "uploaded vault hash does not match payload".into(),
                    ));
                }
                let current = std::fs::read(&self.vault_path).ok();
                if let Some(expected) = expected_sha256.as_deref() {
                    let actual = current.as_deref().map(sha256_hex);
                    if actual.as_deref() != Some(expected) {
                        return Err(LanError::Sync(
                            "remote vault changed since preview; preview again".into(),
                        ));
                    }
                } else if current.is_some() {
                    return Err(LanError::Sync(
                        "remote vault already exists; preview before pushing".into(),
                    ));
                }
                write_vault_atomic(Path::new(&self.vault_path), &bytes)?;
                channel.send_wire(&Wire::PutAck { sha256 }).await?;
            }
            Wire::ConfigGet => {
                let config = PortableConfig::from_config(&self.current_config());
                channel.send_wire(&Wire::ConfigData { config }).await?;
            }
            Wire::ConfigPut { config } => {
                self.apply_config(config)?;
                channel.send_wire(&Wire::Ok).await?;
            }
            other => {
                return Err(LanError::Sync(format!(
                    "unsupported sync request: {other:?}"
                )))
            }
        }
        Ok(())
    }

    fn vault_info(&self) -> Result<(bool, u64, Option<String>), LanError> {
        match std::fs::read(&self.vault_path) {
            Ok(bytes) => Ok((true, bytes.len() as u64, Some(sha256_hex(&bytes)))),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok((false, 0, None)),
            Err(error) => Err(LanError::Sync(format!(
                "read local vault '{}': {error}",
                self.vault_path
            ))),
        }
    }

    fn apply_config(&self, portable: PortableConfig) -> Result<(), LanError> {
        let mut config = self
            .config
            .read()
            .map_err(|_| LanError::Config("config lock poisoned".into()))?
            .clone();
        portable.apply_to(&mut config);
        let yaml = serde_norway::to_string(&config)
            .map_err(|error| LanError::Config(format!("serialize config: {error}")))?;
        if self.config_path.exists() {
            let backup = self.config_path.with_extension(format!(
                "yaml.bak.{}",
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|duration| duration.as_secs())
                    .unwrap_or(0)
            ));
            let _ = std::fs::copy(&self.config_path, &backup);
        }
        write_private_atomic(&self.config_path, yaml.as_bytes())?;
        if let Ok(mut guard) = self.config.write() {
            *guard = config;
        }
        Ok(())
    }

    fn allow_pairing_attempt(&self, ip: IpAddr) -> bool {
        let mut attempts = match self.attempts.lock() {
            Ok(attempts) => attempts,
            Err(_) => return false,
        };
        let now = Instant::now();
        let window = attempts.entry(ip).or_insert(AttemptWindow {
            started: now,
            count: 0,
        });
        if now.duration_since(window.started) > Duration::from_secs(PAIRING_WINDOW_SECS) {
            window.started = now;
            window.count = 0;
        }
        window.count += 1;
        window.count <= PAIRING_ATTEMPTS_PER_WINDOW
    }
}

fn write_vault_atomic(path: &Path, content: &[u8]) -> Result<(), LanError> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    {
        use std::io::Write as _;
        temp.write_all(content)?;
        temp.flush()?;
        temp.as_file().sync_all()?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = temp
            .as_file()
            .set_permissions(std::fs::Permissions::from_mode(0o600));
    }
    temp.persist(path)
        .map_err(|error| LanError::Io(error.error))?;
    Ok(())
}

fn now_iso() -> String {
    jiff::Timestamp::now().to_string()
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default, clippy::await_holding_lock)]
mod tests {
    use super::*;
    use crate::lan::config_sync::PortableKdf;

    fn free_ports() -> (u16, u16) {
        // Hold both listeners while reserving, so the two tests never pick the
        // same ephemeral port.
        let first = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let second = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        (
            first.local_addr().unwrap().port(),
            second.local_addr().unwrap().port(),
        )
    }

    fn config(port: u16, name: &str, vault: &Path) -> Config {
        let mut config = Config::default();
        config.vault_path = Some(vault.to_string_lossy().into_owned());
        config.lan.enabled = true;
        config.lan.discovery = false;
        config.lan.device_name = Some(name.to_string());
        config.lan.port = port;
        config
    }

    #[tokio::test]
    async fn pair_sync_and_config_roundtrip() {
        let _lock = crate::paths::process_lock()
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let dir = tempfile::tempdir().unwrap();
        let old_identity = std::env::var_os("ENVA_LAN_IDENTITY_PATH");
        let old_peers = std::env::var_os("ENVA_LAN_PEERS_PATH");
        std::env::set_var("ENVA_LAN_IDENTITY_PATH", dir.path().join("identity.json"));
        std::env::set_var("ENVA_LAN_PEERS_PATH", dir.path().join("peers.json"));

        let (port_a, port_b) = free_ports();
        let vault_a = dir.path().join("a-vault.json");
        let vault_b = dir.path().join("b-vault.json");
        let config_a = dir.path().join("config-a.yaml");
        let config_b = dir.path().join("config-b.yaml");
        let a = LanService::new(
            config(port_a, "A", &vault_a),
            vault_a.to_string_lossy().into_owned(),
            config_a.clone(),
        )
        .unwrap();
        let b = LanService::new(
            config(port_b, "B", &vault_b),
            vault_b.to_string_lossy().into_owned(),
            config_b.clone(),
        )
        .unwrap();
        a.start(false).await.unwrap();
        b.start(false).await.unwrap();

        let code = a.start_pairing().unwrap();
        let manual = b.add_manual("127.0.0.1", port_a, "A").unwrap();
        let paired = b.accept_pairing(&manual.id, &code.code).await.unwrap();
        assert_eq!(paired.name, "A");
        let mut a_peer = None;
        for _ in 0..40 {
            if let Some(peer) = a.peers().into_iter().find(|peer| peer.name == "B") {
                a_peer = Some(peer);
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let a_peer = a_peer.expect("A should record B after pairing");
        assert_eq!(a.status().nearby_peers, 0);
        assert_eq!(a.status().paired_peers, 1);

        let renamed_b = b.rename_device("B renamed").unwrap();
        assert_eq!(renamed_b, "B renamed");
        let info = b
            .sync_with(&a_peer.id, SyncCommand::VaultInfo)
            .await
            .unwrap();
        assert!(matches!(
            info,
            SyncResponse::VaultInfo { exists: false, .. }
        ));
        let a_peer_after = a
            .peers()
            .into_iter()
            .find(|peer| peer.name == "B renamed")
            .expect("A should learn B's renamed device name during sync");
        assert_eq!(a_peer_after.id, a_peer.id);

        let payload = b"encrypted-vault-bytes".to_vec();
        let ack = b
            .sync_with(
                &a_peer.id,
                SyncCommand::PutVault {
                    expected_sha256: None,
                    bytes: payload.clone(),
                },
            )
            .await
            .unwrap();
        assert!(matches!(ack, SyncResponse::PutAck { .. }));
        assert_eq!(std::fs::read(&vault_a).unwrap(), payload);

        let config_response = b
            .sync_with(&a_peer.id, SyncCommand::ConfigGet)
            .await
            .unwrap();
        assert!(matches!(config_response, SyncResponse::Config(_)));

        let remote_config = PortableConfig {
            logging_level: Some("debug".into()),
            kdf: Some(PortableKdf {
                algorithm: "argon2id".into(),
                memory_cost: 8192,
                time_cost: 1,
                parallelism: 1,
            }),
            apps: std::collections::BTreeMap::new(),
        };
        b.sync_with(&a_peer.id, SyncCommand::ConfigPut(remote_config.clone()))
            .await
            .unwrap();
        let written = std::fs::read_to_string(&config_a).unwrap();
        assert!(written.contains("level: debug"));
        let mut external =
            crate::config::ConfigLoader::load(Some(config_a.to_str().unwrap()), None);
        external.apps.insert(
            "external".into(),
            crate::config::AppConfig {
                description: "external".into(),
                app_path: "/tmp/external".into(),
                override_system: false,
            },
        );
        std::fs::write(&config_a, serde_norway::to_string(&external).unwrap()).unwrap();
        assert!(a.config_snapshot().unwrap().apps.contains_key("external"));
        assert!(written.contains("memory_cost: 8192"));

        if let Some(value) = old_identity {
            std::env::set_var("ENVA_LAN_IDENTITY_PATH", value);
        } else {
            std::env::remove_var("ENVA_LAN_IDENTITY_PATH");
        }
        if let Some(value) = old_peers {
            std::env::set_var("ENVA_LAN_PEERS_PATH", value);
        } else {
            std::env::remove_var("ENVA_LAN_PEERS_PATH");
        }
    }
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default, clippy::await_holding_lock)]
mod error_tests {
    use super::*;
    use crate::lan::config_sync::PortableConfig;

    #[tokio::test]
    async fn disabled_and_unpaired_operations_fail_cleanly() {
        let _lock = crate::paths::process_lock()
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let dir = tempfile::tempdir().unwrap();
        let old_identity = std::env::var_os("ENVA_LAN_IDENTITY_PATH");
        let old_peers = std::env::var_os("ENVA_LAN_PEERS_PATH");
        std::env::set_var("ENVA_LAN_IDENTITY_PATH", dir.path().join("identity.json"));
        std::env::set_var("ENVA_LAN_PEERS_PATH", dir.path().join("peers.json"));
        let mut config = Config::default();
        config.lan.enabled = false;
        config.lan.discovery = false;
        let service = LanService::new(
            config,
            dir.path().join("vault.json").to_string_lossy().into_owned(),
            dir.path().join("config.yaml"),
        )
        .unwrap();
        assert!(!service.start(false).await.unwrap());
        assert!(matches!(service.start_pairing(), Err(LanError::NotRunning)));
        assert!(!service.unpair("missing").unwrap());
        assert!(service.config_snapshot().is_some());
        assert!(matches!(
            service.sync_with("missing", SyncCommand::VaultInfo).await,
            Err(LanError::NotPaired)
        ));
        assert!(service
            .apply_config_local(PortableConfig::default())
            .is_ok());
        assert!(service.add_manual("10.0.0.1", 9018, "manual").is_ok());
        assert!(service.add_manual("8.8.8.8", 9018, "public").is_err());

        let mut enabled = Config::default();
        enabled.lan.enabled = true;
        enabled.lan.discovery = false;
        enabled.lan.port = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            listener.local_addr().unwrap().port()
        };
        let blocker = std::net::TcpListener::bind(("0.0.0.0", enabled.lan.port)).unwrap();
        let conflicting = LanService::new(
            enabled.clone(),
            dir.path().join("vault.json").to_string_lossy().into_owned(),
            dir.path().join("config.yaml"),
        )
        .unwrap();
        assert!(conflicting.start(false).await.is_err());
        drop(blocker);

        let mut record = PeerRecord {
            id: "no-address".into(),
            name: "No Address".into(),
            public_key: B64.encode([2u8; 32]),
            paired_at: "now".into(),
            last_host: None,
            last_port: None,
            last_seen: None,
            protocol: PROTOCOL_VERSION,
        };
        if let Ok(mut peers) = service.peers.lock() {
            peers.upsert(record.clone()).unwrap();
        }
        assert!(matches!(
            service.sync_with(&record.id, SyncCommand::VaultInfo).await,
            Err(LanError::InvalidAddress(_))
        ));
        record.id.clear();

        if let Some(value) = old_identity {
            std::env::set_var("ENVA_LAN_IDENTITY_PATH", value);
        } else {
            std::env::remove_var("ENVA_LAN_IDENTITY_PATH");
        }
        if let Some(value) = old_peers {
            std::env::set_var("ENVA_LAN_PEERS_PATH", value);
        } else {
            std::env::remove_var("ENVA_LAN_PEERS_PATH");
        }
    }
}
