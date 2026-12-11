//! Local-network discovery, pairing, and peer-to-peer vault/config sync.

mod config_sync;
mod discovery;
mod identity;
mod peers;
mod service;
mod transport;

pub use config_sync::PortableConfig;
pub use discovery::{DiscoveredPeer, Discovery};
pub use identity::Identity;
pub use peers::{PeerRecord, PeerStore};
pub use service::{LanService, LanStatus, PairingCode};
pub use transport::{
    pair_as_initiator, pair_as_responder, sync_request, PairingResult, SyncCommand, SyncResponse,
};

/// DNS-SD service type used for Enva peers.
pub const SERVICE_TYPE: &str = "_enva._tcp.local.";
/// Wire protocol version advertised in mDNS and in the Noise handshake.
pub const PROTOCOL_VERSION: u8 = 1;
/// Default LAN peer port. The normal Web UI stays on `web.port`.
pub const DEFAULT_LAN_PORT: u16 = 9018;
/// Maximum encrypted payload/frame accepted on a LAN connection.
pub const MAX_FRAME_BYTES: usize = 64 * 1024 * 1024;
/// Pairing codes are valid for two minutes.
pub const PAIRING_TTL_SECS: u64 = 120;
/// Pairing attempts allowed per client address per window.
pub const PAIRING_ATTEMPTS_PER_WINDOW: u32 = 5;
/// Pairing attempt window.
pub const PAIRING_WINDOW_SECS: u64 = 60;

/// Errors surfaced by the LAN subsystem.
#[derive(Debug, thiserror::Error)]
pub enum LanError {
    #[error("LAN sync is disabled; set `lan.enabled: true` or run `enva serve --lan`")]
    Disabled,
    #[error("LAN listener is not running")]
    NotRunning,
    #[error("invalid LAN address: {0}")]
    InvalidAddress(String),
    #[error("invalid pairing code")]
    InvalidPairingCode,
    #[error("pairing code expired or already used")]
    PairingExpired,
    #[error("too many pairing attempts; wait a minute and try again")]
    PairingRateLimited,
    #[error("peer is not paired")]
    NotPaired,
    #[error("peer identity changed; unpair and pair again")]
    PeerIdentityChanged,
    #[error("protocol mismatch: peer speaks v{peer}, this build speaks v{local}")]
    ProtocolMismatch { peer: u8, local: u8 },
    #[error("secure channel error: {0}")]
    Transport(String),
    #[error("vault sync failed: {0}")]
    Sync(String),
    #[error("config sync failed: {0}")]
    Config(String),
    #[error("network I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("mDNS discovery error: {0}")]
    Discovery(String),
    #[error("key store error: {0}")]
    KeyStore(String),
}

impl From<snow::Error> for LanError {
    fn from(error: snow::Error) -> Self {
        LanError::Transport(format!("Noise handshake: {error}"))
    }
}
