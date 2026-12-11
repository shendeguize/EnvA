//! Persistent Noise static identity for LAN pairing and sync.

use std::path::{Path, PathBuf};

use base64::{engine::general_purpose::STANDARD as B64, Engine};
use rand::RngExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zeroize::{Zeroize, Zeroizing};

use super::LanError;

#[derive(Debug, Serialize, Deserialize)]
struct IdentityFile {
    public_key: String,
    private_key: String,
}

/// Long-lived X25519 key used as the Noise static key.
#[derive(Clone)]
pub struct Identity {
    public_key: Vec<u8>,
    private_key: Zeroizing<Vec<u8>>,
}

impl Identity {
    pub fn load_or_create() -> Result<Self, LanError> {
        Self::load_or_create_at(Self::default_path())
    }

    pub fn default_path() -> PathBuf {
        if let Some(path) = std::env::var_os("ENVA_LAN_IDENTITY_PATH") {
            return PathBuf::from(path);
        }
        dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".enva")
            .join("lan-identity.json")
    }

    pub fn load_or_create_at(path: impl AsRef<Path>) -> Result<Self, LanError> {
        let path = path.as_ref();
        if path.exists() {
            return Self::load_from(path);
        }
        let params = "Noise_XX_25519_ChaChaPoly_BLAKE2s"
            .parse()
            .map_err(|error| LanError::KeyStore(format!("invalid Noise params: {error}")))?;
        let keypair = snow::Builder::new(params)
            .generate_keypair()
            .map_err(LanError::from)?;
        let identity = Self {
            public_key: keypair.public,
            private_key: Zeroizing::new(keypair.private),
        };
        identity.save_to(path)?;
        Ok(identity)
    }

    fn load_from(path: &Path) -> Result<Self, LanError> {
        let raw = std::fs::read(path)
            .map_err(|error| LanError::KeyStore(format!("read {}: {error}", path.display())))?;
        let file: IdentityFile = serde_json::from_slice(&raw)
            .map_err(|error| LanError::KeyStore(format!("parse {}: {error}", path.display())))?;
        let public_key = B64
            .decode(file.public_key.as_bytes())
            .map_err(|error| LanError::KeyStore(format!("invalid public key: {error}")))?;
        let private_key = B64
            .decode(file.private_key.as_bytes())
            .map_err(|error| LanError::KeyStore(format!("invalid private key: {error}")))?;
        if public_key.len() != 32 || private_key.len() != 32 {
            return Err(LanError::KeyStore("identity keys must be 32 bytes".into()));
        }
        Ok(Self {
            public_key,
            private_key: Zeroizing::new(private_key),
        })
    }

    fn save_to(&self, path: &Path) -> Result<(), LanError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| {
                LanError::KeyStore(format!("create {}: {error}", parent.display()))
            })?;
        }
        let mut bytes = B64.encode(&self.private_key).into_bytes();
        let content = serde_json::json!({
            "public_key": B64.encode(&self.public_key),
            "private_key": B64.encode(&self.private_key),
        });
        // Zero the temporary base64 private-key buffer after serialization.
        let content = serde_json::to_vec_pretty(&content)
            .map_err(|error| LanError::KeyStore(format!("serialize identity: {error}")))?;
        bytes.zeroize();
        write_private_atomic(path, &content)
    }

    pub fn public_key(&self) -> &[u8] {
        &self.public_key
    }

    pub fn public_key_b64(&self) -> String {
        B64.encode(&self.public_key)
    }

    pub fn private_key(&self) -> &[u8] {
        &self.private_key
    }

    pub fn fingerprint(&self) -> String {
        fingerprint(self.public_key())
    }

    /// Short, stable identifier used in mDNS TXT records and peer lists.
    pub fn id(&self) -> String {
        self.fingerprint()[..16].to_string()
    }
}

pub fn fingerprint(public_key: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(public_key);
    hex(&hasher.finalize())
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

/// Human-friendly pairing alphabet: Crockford Base32 without ambiguous
/// characters (I, L, O, U). Eight characters carry 40 bits.
const PAIRING_ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// Generates an eight-character, grouped `XXXX-XXXX` pairing code.
pub fn generate_pairing_code() -> String {
    let mut rng = rand::rng();
    let mut chars = [0u8; 8];
    for slot in &mut chars {
        *slot = PAIRING_ALPHABET[rng.random_range(0..PAIRING_ALPHABET.len())];
    }
    format!(
        "{}{}{}{}-{}{}{}{}",
        chars[0] as char,
        chars[1] as char,
        chars[2] as char,
        chars[3] as char,
        chars[4] as char,
        chars[5] as char,
        chars[6] as char,
        chars[7] as char
    )
}

/// Normalizes user input to uppercase `XXXX-XXXX`, accepting lowercase,
/// spaces, or missing separators.
pub fn normalize_pairing_code(raw: &str) -> Result<String, LanError> {
    let cleaned: Vec<u8> = raw
        .bytes()
        .filter(|byte| byte.is_ascii_alphanumeric())
        .map(|byte| match byte.to_ascii_uppercase() {
            b'I' | b'L' => b'1',
            b'O' => b'0',
            other => other,
        })
        .collect();
    if cleaned.len() != 8 || cleaned.iter().any(|byte| !PAIRING_ALPHABET.contains(byte)) {
        return Err(LanError::InvalidPairingCode);
    }
    Ok(format!(
        "{}-{}",
        String::from_utf8_lossy(&cleaned[..4]),
        String::from_utf8_lossy(&cleaned[4..])
    ))
}

/// Derives the Noise PSK from a normalized pairing code.
pub fn pairing_psk(code: &str) -> Result<[u8; 32], LanError> {
    let normalized = normalize_pairing_code(code)?;
    let digest = Sha256::digest(normalized.as_bytes());
    let mut psk = [0u8; 32];
    psk.copy_from_slice(&digest);
    Ok(psk)
}

pub(crate) fn write_private_atomic(path: &Path, content: &[u8]) -> Result<(), LanError> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)
        .map_err(|error| LanError::KeyStore(format!("create {}: {error}", parent.display())))?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)
        .map_err(|error| LanError::KeyStore(format!("create temp file: {error}")))?;
    {
        use std::io::Write as _;
        temp.write_all(content)
            .map_err(|error| LanError::KeyStore(format!("write temp file: {error}")))?;
        temp.flush()
            .map_err(|error| LanError::KeyStore(format!("flush temp file: {error}")))?;
        temp.as_file()
            .sync_all()
            .map_err(|error| LanError::KeyStore(format!("sync temp file: {error}")))?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = temp
            .as_file()
            .set_permissions(std::fs::Permissions::from_mode(0o600));
    }
    temp.persist(path).map_err(|error| {
        LanError::KeyStore(format!("persist {}: {}", path.display(), error.error))
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_roundtrip_and_fingerprint() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("identity.json");
        let first = Identity::load_or_create_at(&path).unwrap();
        let second = Identity::load_or_create_at(&path).unwrap();
        assert_eq!(first.public_key(), second.public_key());
        assert_eq!(first.private_key(), second.private_key());
        assert_eq!(first.id().len(), 16);
        assert_eq!(first.public_key_b64().len(), 44);
        assert_eq!(first.fingerprint().len(), 64);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
    }

    #[test]
    fn pairing_codes_are_grouped_and_normalized() {
        let code = generate_pairing_code();
        assert_eq!(code.len(), 9);
        assert_eq!(&code[4..5], "-");
        let lower = code.to_lowercase().replace('-', "");
        assert_eq!(normalize_pairing_code(&lower).unwrap(), code);
        assert!(pairing_psk(&code).is_ok());
        assert!(pairing_psk("short").is_err());
        assert_eq!(normalize_pairing_code("abcd-efgi").unwrap(), "ABCD-EFG1");
        assert_eq!(normalize_pairing_code("ABCD-EFGO").unwrap(), "ABCD-EFG0");
        assert!(normalize_pairing_code("ABCD-EFG!").is_err());
    }

    #[test]
    fn private_address_filter() {
        assert!(super::super::discovery::is_private_ip(
            "127.0.0.1".parse().unwrap()
        ));
        assert!(super::super::discovery::is_private_ip(
            "192.168.1.2".parse().unwrap()
        ));
        assert!(super::super::discovery::is_private_ip(
            "10.1.2.3".parse().unwrap()
        ));
        assert!(!super::super::discovery::is_private_ip(
            "8.8.8.8".parse().unwrap()
        ));
    }
}
