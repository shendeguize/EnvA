//! Noise-encrypted framing for pairing and sync.

use std::net::SocketAddr;
use std::time::Duration;

use base64::{engine::general_purpose::STANDARD as B64, Engine};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use snow::{Builder, TransportState};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use super::identity::fingerprint;
use super::peers::PeerRecord;
use super::{Identity, LanError, MAX_FRAME_BYTES, PROTOCOL_VERSION};

const PAIR_MAGIC: &[u8; 8] = b"ENVAPAIR";
const SYNC_MAGIC: &[u8; 8] = b"ENVASYN1";
const PAIR_PARAMS: &str = "Noise_XXpsk3_25519_ChaChaPoly_BLAKE2s";
const SYNC_PARAMS: &str = "Noise_XX_25519_ChaChaPoly_BLAKE2s";
const CHUNK_BYTES: usize = 16 * 1024;
const HANDSHAKE_BYTES: usize = 64 * 1024;
const IO_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub(crate) enum Wire {
    PairHello {
        protocol: u8,
        name: String,
        public_key: String,
        listen_port: u16,
    },
    PairAck {
        protocol: u8,
        name: String,
        public_key: String,
        listen_port: u16,
    },
    SyncHello {
        protocol: u8,
        name: String,
    },
    GetVaultInfo,
    VaultInfo {
        exists: bool,
        size: u64,
        sha256: Option<String>,
    },
    GetVault,
    VaultData {
        data_b64: String,
        sha256: String,
    },
    PutVault {
        expected_sha256: Option<String>,
        sha256: String,
        data_b64: String,
    },
    PutAck {
        sha256: String,
    },
    ConfigGet,
    ConfigData {
        config: super::config_sync::PortableConfig,
    },
    ConfigPut {
        config: super::config_sync::PortableConfig,
    },
    Ok,
    Error {
        message: String,
    },
}

#[derive(Debug, Clone)]
pub struct PairingResult {
    pub peer: PeerRecord,
    pub remote_name: String,
}

#[derive(Debug, Clone)]
pub enum SyncCommand {
    VaultInfo,
    GetVault,
    PutVault {
        expected_sha256: Option<String>,
        bytes: Vec<u8>,
    },
    ConfigGet,
    ConfigPut(super::config_sync::PortableConfig),
}

#[derive(Debug, Clone)]
pub enum SyncResponse {
    GetVaultInfo,
    VaultInfo {
        exists: bool,
        size: u64,
        sha256: Option<String>,
    },
    Vault {
        bytes: Vec<u8>,
        sha256: String,
    },
    PutAck {
        sha256: String,
    },
    Config(super::config_sync::PortableConfig),
    Ok,
}

pub(crate) struct SecureChannel {
    stream: TcpStream,
    transport: TransportState,
}

impl SecureChannel {
    pub(crate) async fn send_wire(&mut self, wire: &Wire) -> Result<(), LanError> {
        let payload = serde_json::to_vec(wire)?;
        self.send_bytes(&payload).await
    }

    pub(crate) async fn recv_wire(&mut self) -> Result<Wire, LanError> {
        let payload = self.recv_bytes().await?;
        serde_json::from_slice(&payload).map_err(LanError::from)
    }

    async fn send_bytes(&mut self, payload: &[u8]) -> Result<(), LanError> {
        if payload.len() > MAX_FRAME_BYTES {
            return Err(LanError::Transport("frame exceeds 64 MiB limit".into()));
        }
        write_u32(&mut self.stream, payload.len() as u32).await?;
        let mut buf = vec![0u8; CHUNK_BYTES + 1024];
        for chunk in payload.chunks(CHUNK_BYTES) {
            let len = self
                .transport
                .write_message(chunk, &mut buf)
                .map_err(LanError::from)?;
            write_u32(&mut self.stream, len as u32).await?;
            self.stream.write_all(&buf[..len]).await?;
        }
        self.stream.flush().await?;
        Ok(())
    }

    async fn recv_bytes(&mut self) -> Result<Vec<u8>, LanError> {
        let total = read_u32(&mut self.stream).await? as usize;
        if total > MAX_FRAME_BYTES {
            return Err(LanError::Transport("frame exceeds 64 MiB limit".into()));
        }
        let mut output = Vec::with_capacity(total);
        while output.len() < total {
            let len = read_u32(&mut self.stream).await? as usize;
            if len > CHUNK_BYTES + 1024 || output.len() + len > total + 1024 {
                return Err(LanError::Transport("invalid encrypted chunk length".into()));
            }
            let mut ciphertext = vec![0u8; len];
            self.stream.read_exact(&mut ciphertext).await?;
            let mut plaintext = vec![0u8; len];
            let plain_len = self
                .transport
                .read_message(&ciphertext, &mut plaintext)
                .map_err(LanError::from)?;
            output.extend_from_slice(&plaintext[..plain_len]);
        }
        Ok(output)
    }
}

pub async fn pair_as_initiator(
    addr: SocketAddr,
    token: &[u8; 16],
    identity: &Identity,
    local_name: &str,
    local_port: u16,
) -> Result<PairingResult, LanError> {
    let mut stream = TcpStream::connect(addr).await?;
    stream.write_all(PAIR_MAGIC).await?;
    let params = PAIR_PARAMS
        .parse()
        .map_err(|error| LanError::Transport(format!("invalid pairing params: {error}")))?;
    let mut handshake = Builder::new(params)
        .local_private_key(identity.private_key())
        .map_err(LanError::from)?
        .psk(3, &psk_from_token(token))
        .map_err(LanError::from)?
        .build_initiator()
        .map_err(LanError::from)?;
    handshake_exchange(&mut stream, &mut handshake).await?;
    let remote_static = handshake
        .get_remote_static()
        .ok_or_else(|| LanError::Transport("peer did not present a static key".into()))?
        .to_vec();
    let mut channel = SecureChannel {
        stream,
        transport: handshake.into_transport_mode().map_err(LanError::from)?,
    };
    channel
        .send_wire(&Wire::PairHello {
            protocol: PROTOCOL_VERSION,
            name: local_name.to_string(),
            public_key: identity.public_key_b64(),
            listen_port: local_port,
        })
        .await?;
    let reply = channel.recv_wire().await?;
    let (remote_name, remote_key, remote_listen_port) = match reply {
        Wire::PairAck {
            protocol,
            name,
            public_key,
            listen_port,
        } => {
            if protocol != PROTOCOL_VERSION {
                return Err(LanError::ProtocolMismatch {
                    peer: protocol,
                    local: PROTOCOL_VERSION,
                });
            }
            (
                name,
                B64.decode(public_key.as_bytes())
                    .map_err(|error| LanError::Transport(error.to_string()))?,
                listen_port,
            )
        }
        Wire::Error { message } => return Err(LanError::Transport(message)),
        other => {
            return Err(LanError::Transport(format!(
                "unexpected pairing reply: {other:?}"
            )))
        }
    };
    if remote_key != remote_static {
        return Err(LanError::PeerIdentityChanged);
    }
    let mut peer = peer_record(&remote_name, &remote_static);
    peer.last_port = Some(remote_listen_port);
    Ok(PairingResult { peer, remote_name })
}

pub async fn pair_as_responder(
    mut stream: TcpStream,
    token: &[u8; 16],
    identity: &Identity,
    local_name: &str,
    local_port: u16,
) -> Result<PairingResult, LanError> {
    let params = PAIR_PARAMS
        .parse()
        .map_err(|error| LanError::Transport(format!("invalid pairing params: {error}")))?;
    let mut handshake = Builder::new(params)
        .local_private_key(identity.private_key())
        .map_err(LanError::from)?
        .psk(3, &psk_from_token(token))
        .map_err(LanError::from)?
        .build_responder()
        .map_err(LanError::from)?;
    handshake_exchange(&mut stream, &mut handshake).await?;
    let remote_static = handshake
        .get_remote_static()
        .ok_or_else(|| LanError::Transport("peer did not present a static key".into()))?
        .to_vec();
    let mut channel = SecureChannel {
        stream,
        transport: handshake.into_transport_mode().map_err(LanError::from)?,
    };
    let hello = channel.recv_wire().await?;
    let (remote_name, advertised_key, remote_listen_port) = match hello {
        Wire::PairHello {
            protocol,
            name,
            public_key,
            listen_port,
        } => {
            if protocol != PROTOCOL_VERSION {
                channel
                    .send_wire(&Wire::Error {
                        message: format!(
                            "protocol mismatch: peer {protocol}, local {PROTOCOL_VERSION}"
                        ),
                    })
                    .await
                    .ok();
                return Err(LanError::ProtocolMismatch {
                    peer: protocol,
                    local: PROTOCOL_VERSION,
                });
            }
            let key = B64
                .decode(public_key.as_bytes())
                .map_err(|error| LanError::Transport(error.to_string()))?;
            (name, key, listen_port)
        }
        other => {
            return Err(LanError::Transport(format!(
                "unexpected pairing hello: {other:?}"
            )))
        }
    };
    if advertised_key != remote_static {
        return Err(LanError::PeerIdentityChanged);
    }
    channel
        .send_wire(&Wire::PairAck {
            protocol: PROTOCOL_VERSION,
            name: local_name.to_string(),
            public_key: identity.public_key_b64(),
            listen_port: local_port,
        })
        .await?;
    let mut peer = peer_record(&remote_name, &remote_static);
    peer.last_port = Some(remote_listen_port);
    Ok(PairingResult { peer, remote_name })
}

pub(crate) async fn sync_as_responder(
    mut stream: TcpStream,
    identity: &Identity,
) -> Result<(SecureChannel, Vec<u8>), LanError> {
    let params = SYNC_PARAMS
        .parse()
        .map_err(|error| LanError::Transport(format!("invalid sync params: {error}")))?;
    let mut handshake = Builder::new(params)
        .local_private_key(identity.private_key())
        .map_err(LanError::from)?
        .build_responder()
        .map_err(LanError::from)?;
    handshake_exchange(&mut stream, &mut handshake).await?;
    let remote_static = handshake
        .get_remote_static()
        .ok_or_else(|| LanError::Transport("peer did not present a static key".into()))?
        .to_vec();
    let channel = SecureChannel {
        stream,
        transport: handshake.into_transport_mode().map_err(LanError::from)?,
    };
    Ok((channel, remote_static))
}

pub async fn sync_request(
    addr: SocketAddr,
    expected_peer: &PeerRecord,
    identity: &Identity,
    command: SyncCommand,
) -> Result<SyncResponse, LanError> {
    let mut stream = TcpStream::connect(addr).await?;
    stream.write_all(SYNC_MAGIC).await?;
    let params = SYNC_PARAMS
        .parse()
        .map_err(|error| LanError::Transport(format!("invalid sync params: {error}")))?;
    let mut handshake = Builder::new(params)
        .local_private_key(identity.private_key())
        .map_err(LanError::from)?
        .build_initiator()
        .map_err(LanError::from)?;
    handshake_exchange(&mut stream, &mut handshake).await?;
    let remote_static = handshake
        .get_remote_static()
        .ok_or_else(|| LanError::Transport("peer did not present a static key".into()))?
        .to_vec();
    if remote_static != expected_peer.public_key_bytes()? {
        return Err(LanError::PeerIdentityChanged);
    }
    let mut channel = SecureChannel {
        stream,
        transport: handshake.into_transport_mode().map_err(LanError::from)?,
    };
    channel
        .send_wire(&Wire::SyncHello {
            protocol: PROTOCOL_VERSION,
            name: identity.id(),
        })
        .await?;
    let welcome = channel.recv_wire().await?;
    if let Wire::Error { message } = welcome {
        return Err(LanError::Sync(message));
    }
    let wire = match command {
        SyncCommand::VaultInfo => Wire::GetVaultInfo,
        SyncCommand::GetVault => Wire::GetVault,
        SyncCommand::PutVault {
            expected_sha256,
            bytes,
        } => Wire::PutVault {
            expected_sha256,
            sha256: sha256_hex(&bytes),
            data_b64: B64.encode(&bytes),
        },
        SyncCommand::ConfigGet => Wire::ConfigGet,
        SyncCommand::ConfigPut(config) => Wire::ConfigPut { config },
    };
    channel.send_wire(&wire).await?;
    let reply = channel.recv_wire().await?;
    match reply {
        Wire::VaultInfo {
            exists,
            size,
            sha256,
        } => Ok(SyncResponse::VaultInfo {
            exists,
            size,
            sha256,
        }),
        Wire::VaultData { data_b64, sha256 } => {
            let bytes = B64
                .decode(data_b64.as_bytes())
                .map_err(|error| LanError::Transport(error.to_string()))?;
            Ok(SyncResponse::Vault { bytes, sha256 })
        }
        Wire::PutAck { sha256 } => Ok(SyncResponse::PutAck { sha256 }),
        Wire::ConfigData { config } => Ok(SyncResponse::Config(config)),
        Wire::Ok => Ok(SyncResponse::Ok),
        Wire::Error { message } => Err(LanError::Sync(message)),
        other => Err(LanError::Sync(format!("unexpected sync reply: {other:?}"))),
    }
}

async fn handshake_exchange(
    stream: &mut TcpStream,
    handshake: &mut snow::HandshakeState,
) -> Result<(), LanError> {
    let mut buf = vec![0u8; HANDSHAKE_BYTES];
    let mut wire = vec![0u8; HANDSHAKE_BYTES];
    // Initiator: e; responder: e,ee,s,es; initiator: s,se. The responder waits
    // for the first message, writes its reply, then reads the final message.
    if handshake.is_initiator() {
        let len = handshake
            .write_message(&[], &mut buf)
            .map_err(LanError::from)?;
        write_u32(stream, len as u32).await?;
        stream.write_all(&buf[..len]).await?;
        let incoming = read_handshake(stream).await?;
        handshake
            .read_message(&incoming, &mut wire)
            .map_err(LanError::from)?;
        let len = handshake
            .write_message(&[], &mut buf)
            .map_err(LanError::from)?;
        write_u32(stream, len as u32).await?;
        stream.write_all(&buf[..len]).await?;
    } else {
        let incoming = read_handshake(stream).await?;
        handshake
            .read_message(&incoming, &mut wire)
            .map_err(LanError::from)?;
        let len = handshake
            .write_message(&[], &mut buf)
            .map_err(LanError::from)?;
        write_u32(stream, len as u32).await?;
        stream.write_all(&buf[..len]).await?;
        let incoming = read_handshake(stream).await?;
        handshake
            .read_message(&incoming, &mut wire)
            .map_err(LanError::from)?;
    }
    stream.flush().await?;
    Ok(())
}

async fn read_handshake(stream: &mut TcpStream) -> Result<Vec<u8>, LanError> {
    let len = read_u32(stream).await? as usize;
    if len == 0 || len > HANDSHAKE_BYTES {
        return Err(LanError::Transport("invalid handshake length".into()));
    }
    let mut buf = vec![0u8; len];
    stream.read_exact(&mut buf).await?;
    Ok(buf)
}

async fn write_u32(stream: &mut TcpStream, value: u32) -> Result<(), LanError> {
    stream.write_all(&value.to_be_bytes()).await?;
    Ok(())
}

async fn read_u32(stream: &mut TcpStream) -> Result<u32, LanError> {
    let mut buf = [0u8; 4];
    stream.read_exact(&mut buf).await?;
    Ok(u32::from_be_bytes(buf))
}

fn peer_record(name: &str, public_key: &[u8]) -> PeerRecord {
    PeerRecord {
        id: fingerprint(public_key)[..16].to_string(),
        name: name.to_string(),
        public_key: B64.encode(public_key),
        paired_at: now_iso(),
        last_host: None,
        last_port: None,
        last_seen: Some(now_iso()),
        protocol: PROTOCOL_VERSION,
    }
}

fn psk_from_token(token: &[u8; 16]) -> [u8; 32] {
    use sha2::Digest as _;
    let digest = Sha256::digest(token);
    let mut psk = [0u8; 32];
    psk.copy_from_slice(&digest);
    psk
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn now_iso() -> String {
    jiff::Timestamp::now().to_string()
}

/// Reads the first magic bytes to decide between pairing and sync.
pub(crate) async fn read_magic(stream: &mut TcpStream) -> Result<[u8; 8], LanError> {
    let mut magic = [0u8; 8];
    tokio::time::timeout(IO_TIMEOUT, stream.read_exact(&mut magic))
        .await
        .map_err(|_| LanError::Transport("timed out reading connection magic".into()))??;
    Ok(magic)
}

pub(crate) fn is_pair_magic(magic: &[u8; 8]) -> bool {
    magic == PAIR_MAGIC
}

pub(crate) fn is_sync_magic(magic: &[u8; 8]) -> bool {
    magic == SYNC_MAGIC
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncReadExt;
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn pairing_and_vault_info_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let a = Identity::load_or_create_at(dir.path().join("a.json")).unwrap();
        let b = Identity::load_or_create_at(dir.path().join("b.json")).unwrap();
        let token = [7u8; 16];
        let b_for_sync = b.clone();

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut magic = [0u8; 8];
            stream.read_exact(&mut magic).await.unwrap();
            assert!(is_pair_magic(&magic));
            let result = pair_as_responder(stream, &token, &b, "B", 19019)
                .await
                .unwrap();
            assert_eq!(result.peer.name, "A");
            result.peer
        });

        let client = pair_as_initiator(addr, &token, &a, "A", 19018)
            .await
            .unwrap();
        assert_eq!(client.peer.name, "B");
        let server_peer = server.await.unwrap();
        assert_eq!(client.peer.public_key, B64.encode(b_for_sync.public_key()));
        assert_eq!(server_peer.public_key, B64.encode(a.public_key()));

        // A second connection exercises the sync handshake and framing.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let expected = client.peer.clone();
        let a_for_server = a.clone();
        let sync_server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut magic = [0u8; 8];
            stream.read_exact(&mut magic).await.unwrap();
            assert!(is_sync_magic(&magic));
            let (mut channel, remote) = sync_as_responder(stream, &b_for_sync).await.unwrap();
            assert_eq!(remote, a_for_server.public_key());
            let hello = channel.recv_wire().await.unwrap();
            assert!(matches!(hello, Wire::SyncHello { .. }));
            channel.send_wire(&Wire::Ok).await.unwrap();
            let request = channel.recv_wire().await.unwrap();
            assert!(matches!(request, Wire::GetVaultInfo));
            channel
                .send_wire(&Wire::VaultInfo {
                    exists: false,
                    size: 0,
                    sha256: None,
                })
                .await
                .unwrap();
        });

        let response = sync_request(addr, &expected, &a, SyncCommand::VaultInfo)
            .await
            .unwrap();
        match response {
            SyncResponse::VaultInfo { exists, .. } => assert!(!exists),
            other => panic!("unexpected response: {other:?}"),
        }
        sync_server.await.unwrap();
    }
}

#[cfg(test)]
mod error_tests {
    use super::*;
    use tokio::io::AsyncReadExt;
    use tokio::net::TcpListener;

    #[test]
    fn magic_and_digest_helpers() {
        assert!(is_pair_magic(b"ENVAPAIR"));
        assert!(is_sync_magic(b"ENVASYN1"));
        assert!(!is_pair_magic(b"ENVASYN1"));
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[tokio::test]
    async fn pairing_rejects_wrong_token() {
        let dir = tempfile::tempdir().unwrap();
        let a = Identity::load_or_create_at(dir.path().join("a.json")).unwrap();
        let b = Identity::load_or_create_at(dir.path().join("b.json")).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut magic = [0u8; 8];
            stream.read_exact(&mut magic).await.unwrap();
            pair_as_responder(stream, &[1u8; 16], &b, "B", 9019).await
        });
        let result = pair_as_initiator(addr, &[2u8; 16], &a, "A", 9018).await;
        assert!(result.is_err());
        assert!(server.await.unwrap().is_err());
    }
}
