//! On-disk vault file format: schema, canonical integrity payload, and
//! legacy migration.
//!
//! A vault file is JSON with three top-level members: `_meta`, `secrets`, and
//! `apps`. The HMAC stored in `_meta.hmac` is computed over the canonical
//! payload produced by [`canonical_data`], which deliberately excludes
//! timestamps and the HMAC itself. Any change to [`canonical_data`] is a
//! breaking format change: vaults written by earlier releases can no longer be
//! verified.

use std::collections::{BTreeMap, HashSet};

use base64::{engine::general_purpose::STANDARD as B64, Engine};
use rand::Rng;
use serde::{Deserialize, Serialize};

/// On-disk format version written by the current release.
pub const FORMAT_VERSION: &str = "2.1";
/// Prefix of generated secret identifiers.
pub const SECRET_ID_PREFIX: &str = "sec_";
/// Prefix of generated app identifiers.
pub const APP_ID_PREFIX: &str = "app_";
/// Lowest accepted Argon2id memory cost (KiB) when opening a vault.
pub const MIN_KDF_MEMORY_COST: u32 = 8192;

/// Argon2id parameters recorded in a vault's `_meta.kdf` object.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KdfParams {
    /// KDF algorithm name. Only `argon2id` is currently written.
    pub algorithm: String,
    /// Memory cost in KiB.
    pub memory_cost: u32,
    /// Iteration (time) cost.
    pub time_cost: u32,
    /// Degree of parallelism.
    pub parallelism: u32,
}

impl Default for KdfParams {
    fn default() -> Self {
        Self {
            algorithm: "argon2id".into(),
            memory_cost: 65536,
            time_cost: 3,
            parallelism: 4,
        }
    }
}

/// The `_meta` object of a vault file.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultMeta {
    /// Format version, e.g. `2.1`.
    pub format_version: String,
    /// Argon2id parameters used to derive the encryption/HMAC keys.
    pub kdf: KdfParams,
    /// Base64 Argon2id salt.
    pub salt: String,
    /// Base64 HMAC-SHA256 over [`canonical_data`].
    pub hmac: String,
    /// RFC 3339 creation timestamp.
    pub created_at: String,
    /// RFC 3339 timestamp of the last write.
    pub updated_at: String,
    /// `user@host` identity that created the vault.
    pub created_by: String,
}

/// A single stored secret.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecretEntry {
    /// Stable identifier (`sec_`-prefixed). Empty for pre-2.1 vaults.
    #[serde(default)]
    pub id: String,
    /// Environment variable name the secret injects as.
    pub key: String,
    /// `ENC[AES256_GCM,...]` ciphertext bound to the alias via AAD.
    pub value: String,
    /// Free-form description.
    #[serde(default)]
    pub description: String,
    /// Free-form tags.
    #[serde(default)]
    pub tags: Vec<String>,
    /// RFC 3339 creation timestamp.
    pub created_at: String,
    /// RFC 3339 timestamp of the last update.
    pub updated_at: String,
}

/// An app definition and its secret bindings.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppEntry {
    /// Stable identifier (`app_`-prefixed). Empty for pre-2.1 vaults.
    #[serde(default)]
    pub id: String,
    /// Free-form description.
    #[serde(default)]
    pub description: String,
    /// Optional launch path for the app.
    #[serde(default)]
    pub app_path: String,
    /// Ordered secret references (aliases in legacy vaults, ids after migration).
    #[serde(default)]
    pub secrets: Vec<String>,
    /// Optional injected-name overrides keyed by secret reference.
    #[serde(default)]
    pub overrides: BTreeMap<String, String>,
}

/// The complete JSON document stored on disk.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultFile {
    #[serde(rename = "_meta")]
    pub meta: VaultMeta,
    /// Secrets keyed by alias.
    #[serde(default)]
    pub secrets: BTreeMap<String, SecretEntry>,
    /// Apps keyed by app name.
    #[serde(default)]
    pub apps: BTreeMap<String, AppEntry>,
}

/// A parsed vault file together with the decoded salt needed to derive keys.
pub struct ParsedVault {
    /// The parsed document.
    pub file: VaultFile,
    /// Decoded Argon2id salt from `_meta.salt`.
    pub salt: Vec<u8>,
}

/// Errors produced while parsing, validating, or migrating a vault file.
#[derive(Debug, thiserror::Error)]
pub enum VaultFormatError {
    /// The bytes are not valid UTF-8.
    #[error("invalid UTF-8: {0}")]
    InvalidUtf8(String),
    /// The document is not valid JSON for the vault schema.
    #[error("invalid JSON: {0}")]
    InvalidJson(String),
    /// The document declares an unsupported format version.
    #[error("unsupported format version: {0}")]
    UnsupportedFormatVersion(String),
    /// The Argon2id memory cost is below the accepted minimum.
    #[error("kdf.memory_cost {0} is below minimum 8192")]
    MemoryCostTooLow(u32),
    /// `_meta.salt` is not valid base64.
    #[error("bad salt: {0}")]
    BadSalt(String),
    /// `_meta.hmac` is empty, so integrity cannot be checked.
    #[error("missing HMAC — vault integrity cannot be verified")]
    MissingHmac,
    /// `_meta.hmac` is not valid base64.
    #[error("bad hmac: {0}")]
    BadHmac(String),
    /// Two secrets share the same id.
    #[error("duplicate secret id '{0}'")]
    DuplicateSecretId(String),
    /// Two apps share the same id.
    #[error("duplicate app id '{0}'")]
    DuplicateAppId(String),
    /// Two legacy override spellings resolve to different injected names.
    #[error("conflicting override values for secret reference '{0}'")]
    ConflictingOverride(String),
}

/// Parses and structurally validates vault file bytes.
///
/// This checks UTF-8, JSON shape, format version, memory cost, and decodes the
/// salt. It does not derive keys or verify the HMAC.
pub fn parse(bytes: &[u8]) -> Result<ParsedVault, VaultFormatError> {
    let raw = std::str::from_utf8(bytes)
        .map_err(|error| VaultFormatError::InvalidUtf8(error.to_string()))?;
    parse_str(raw)
}

/// Parses and structurally validates a vault file document.
pub fn parse_str(raw: &str) -> Result<ParsedVault, VaultFormatError> {
    let file: VaultFile = serde_json::from_str(raw)
        .map_err(|error| VaultFormatError::InvalidJson(error.to_string()))?;
    validate(&file)?;
    let salt = B64
        .decode(&file.meta.salt)
        .map_err(|error| VaultFormatError::BadSalt(error.to_string()))?;
    Ok(ParsedVault { file, salt })
}

/// Validates metadata invariants without touching key material.
pub fn validate(file: &VaultFile) -> Result<(), VaultFormatError> {
    if !file.meta.format_version.starts_with('2') {
        return Err(VaultFormatError::UnsupportedFormatVersion(
            file.meta.format_version.clone(),
        ));
    }
    if file.meta.kdf.memory_cost < MIN_KDF_MEMORY_COST {
        return Err(VaultFormatError::MemoryCostTooLow(
            file.meta.kdf.memory_cost,
        ));
    }
    Ok(())
}

/// Decodes the stored HMAC, rejecting vaults that cannot be verified.
pub fn decode_hmac(file: &VaultFile) -> Result<Vec<u8>, VaultFormatError> {
    if file.meta.hmac.is_empty() {
        return Err(VaultFormatError::MissingHmac);
    }
    B64.decode(&file.meta.hmac)
        .map_err(|error| VaultFormatError::BadHmac(error.to_string()))
}

/// Builds the exact byte string the file-level HMAC is computed over.
///
/// The payload is a sorted, newline-joined list of `key=value` records.
/// Timestamps and the HMAC itself are intentionally excluded so that re-saving
/// an unchanged vault keeps the same integrity digest.
pub fn canonical_data(file: &VaultFile) -> Vec<u8> {
    // This runs on every load (HMAC verify) and save (HMAC compute), so avoid
    // unnecessary clones: tag/ref sorting borrows existing strings, and the
    // BTreeMap iteration order already sorts overrides.
    let mut parts = Vec::with_capacity(5 + file.secrets.len() * 5 + file.apps.len() * 5);
    parts.push(format!("_meta:format_version={}", file.meta.format_version));
    parts.push(format!("_meta:kdf.algorithm={}", file.meta.kdf.algorithm));
    parts.push(format!(
        "_meta:kdf.memory_cost={}",
        file.meta.kdf.memory_cost
    ));
    parts.push(format!("_meta:kdf.time_cost={}", file.meta.kdf.time_cost));
    parts.push(format!(
        "_meta:kdf.parallelism={}",
        file.meta.kdf.parallelism
    ));
    for (alias, secret) in &file.secrets {
        if !secret.id.is_empty() {
            parts.push(format!("secrets:{alias}:id={}", secret.id));
        }
        parts.push(format!("secrets:{alias}:key={}", secret.key));
        parts.push(format!("secrets:{alias}:value={}", secret.value));
        parts.push(format!(
            "secrets:{alias}:description={}",
            secret.description
        ));
        let mut sorted_tags: Vec<&str> = secret.tags.iter().map(String::as_str).collect();
        sorted_tags.sort_unstable();
        parts.push(format!("secrets:{alias}:tags={}", sorted_tags.join(",")));
    }
    for (app_name, app) in &file.apps {
        if !app.id.is_empty() {
            parts.push(format!("apps:{app_name}:id={}", app.id));
        }
        let mut sorted_secret_refs: Vec<&str> = app.secrets.iter().map(String::as_str).collect();
        sorted_secret_refs.sort_unstable();
        parts.push(format!(
            "apps:{app_name}:secrets={}",
            sorted_secret_refs.join(",")
        ));
        parts.push(format!("apps:{app_name}:description={}", app.description));
        parts.push(format!("apps:{app_name}:app_path={}", app.app_path));
        let override_str: Vec<String> = app
            .overrides
            .iter()
            .map(|(key, value)| format!("{key}={value}"))
            .collect();
        parts.push(format!(
            "apps:{app_name}:overrides={}",
            override_str.join(",")
        ));
    }
    parts.sort_unstable();
    parts.join("\n").into_bytes()
}

/// Upgrades a parsed vault document to the current format in place.
///
/// Missing ids are generated, legacy alias references are rewritten to ids,
/// duplicates are removed, and the format version is bumped. Uses random ids.
pub fn migrate_in_place(file: &mut VaultFile) -> Result<(), VaultFormatError> {
    migrate_in_place_with(file, generate_prefixed_id)
}

/// Upgrades a parsed vault document in place using `next_id` to mint ids.
///
/// Tests use a deterministic `next_id` to freeze migration output.
pub fn migrate_in_place_with(
    file: &mut VaultFile,
    mut next_id: impl FnMut(&str) -> String,
) -> Result<(), VaultFormatError> {
    let mut used_secret_ids = HashSet::new();
    for entry in file.secrets.values_mut() {
        if entry.id.is_empty() {
            entry.id = unique_id(SECRET_ID_PREFIX, &mut used_secret_ids, &mut next_id);
        } else if !used_secret_ids.insert(entry.id.clone()) {
            return Err(VaultFormatError::DuplicateSecretId(entry.id.clone()));
        }
    }

    let alias_to_id: BTreeMap<String, String> = file
        .secrets
        .iter()
        .map(|(alias, entry)| (alias.clone(), entry.id.clone()))
        .collect();

    let mut used_app_ids = HashSet::new();
    for app in file.apps.values_mut() {
        if app.id.is_empty() {
            app.id = unique_id(APP_ID_PREFIX, &mut used_app_ids, &mut next_id);
        } else if !used_app_ids.insert(app.id.clone()) {
            return Err(VaultFormatError::DuplicateAppId(app.id.clone()));
        }

        let mut seen_refs = HashSet::new();
        let mut normalized_refs = Vec::with_capacity(app.secrets.len());
        for secret_ref in &app.secrets {
            let normalized = alias_to_id
                .get(secret_ref)
                .cloned()
                .unwrap_or_else(|| secret_ref.clone());
            if seen_refs.insert(normalized.clone()) {
                normalized_refs.push(normalized);
            }
        }
        app.secrets = normalized_refs;

        let mut normalized_overrides = BTreeMap::new();
        for (secret_ref, env_name) in &app.overrides {
            let normalized = alias_to_id
                .get(secret_ref)
                .cloned()
                .unwrap_or_else(|| secret_ref.clone());
            if let Some(existing) = normalized_overrides.get(&normalized) {
                if existing != env_name {
                    return Err(VaultFormatError::ConflictingOverride(normalized));
                }
                continue;
            }
            normalized_overrides.insert(normalized, env_name.clone());
        }
        app.overrides = normalized_overrides;
    }

    file.meta.format_version = FORMAT_VERSION.into();
    Ok(())
}

/// Generates a random `prefix`-prefixed identifier (16 random bytes, hex).
pub fn generate_prefixed_id(prefix: &str) -> String {
    let mut bytes = [0u8; 16];
    rand::rng().fill_bytes(&mut bytes);
    let mut encoded = String::with_capacity(prefix.len() + bytes.len() * 2);
    encoded.push_str(prefix);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut encoded, "{byte:02x}");
    }
    encoded
}

/// Generates ids until one is not already in `used`, then records it.
pub fn next_unique_id(prefix: &str, used: &mut HashSet<String>) -> String {
    unique_id(prefix, used, &mut generate_prefixed_id)
}

fn unique_id(
    prefix: &str,
    used: &mut HashSet<String>,
    next_id: &mut impl FnMut(&str) -> String,
) -> String {
    loop {
        let candidate = next_id(prefix);
        if used.insert(candidate.clone()) {
            return candidate;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixed_file() -> VaultFile {
        let mut overrides = BTreeMap::new();
        overrides.insert("sec_bbbb".to_string(), "APP_DB".to_string());
        let mut secrets = BTreeMap::new();
        secrets.insert(
            "db".to_string(),
            SecretEntry {
                id: "sec_aaaa".to_string(),
                key: "DATABASE_URL".to_string(),
                value: "ENC[AES256_GCM,data:aaa,iv:bbb,tag:ccc,type:str]".to_string(),
                description: "primary database".to_string(),
                tags: vec!["prod".to_string(), "db".to_string()],
                created_at: "2026-01-01T00:00:00Z".to_string(),
                updated_at: "2026-01-02T00:00:00Z".to_string(),
            },
        );
        let mut apps = BTreeMap::new();
        apps.insert(
            "backend".to_string(),
            AppEntry {
                id: "app_cccc".to_string(),
                description: "backend service".to_string(),
                app_path: "./run.sh".to_string(),
                secrets: vec!["sec_aaaa".to_string()],
                overrides,
            },
        );
        VaultFile {
            meta: VaultMeta {
                format_version: "2.1".to_string(),
                kdf: KdfParams {
                    algorithm: "argon2id".to_string(),
                    memory_cost: 8192,
                    time_cost: 1,
                    parallelism: 1,
                },
                salt: B64.encode([7u8; 32]),
                hmac: String::new(),
                created_at: "2026-01-01T00:00:00Z".to_string(),
                updated_at: "2026-01-01T00:00:00Z".to_string(),
                created_by: "user@host".to_string(),
            },
            secrets,
            apps,
        }
    }

    #[test]
    fn canonical_data_is_sorted_and_excludes_timestamps() {
        let mut file = fixed_file();
        let first = canonical_data(&file);
        file.meta.updated_at = "2030-01-01T00:00:00Z".to_string();
        file.secrets.get_mut("db").unwrap().updated_at = "2030-01-01T00:00:00Z".to_string();
        assert_eq!(first, canonical_data(&file));
    }

    #[test]
    fn migration_is_deterministic_with_fixed_generator() {
        let mut file = fixed_file();
        file.meta.format_version = "2.0".to_string();
        file.secrets.get_mut("db").unwrap().id.clear();
        file.apps.get_mut("backend").unwrap().id.clear();
        file.apps.get_mut("backend").unwrap().secrets = vec!["db".to_string()];
        let mut overrides = BTreeMap::new();
        overrides.insert("db".to_string(), "APP_DB".to_string());
        file.apps.get_mut("backend").unwrap().overrides = overrides;

        let counters = std::cell::RefCell::new(BTreeMap::<String, u32>::new());
        migrate_in_place_with(&mut file, |prefix| {
            let mut counters = counters.borrow_mut();
            let counter = counters.entry(prefix.to_string()).or_insert(0);
            *counter += 1;
            format!("{prefix}generated{counter}")
        })
        .unwrap();

        let secret = file.secrets.get("db").unwrap();
        assert_eq!(secret.id, "sec_generated1");
        let app = file.apps.get("backend").unwrap();
        assert_eq!(app.id, "app_generated1");
        assert_eq!(app.secrets, vec!["sec_generated1".to_string()]);
        assert_eq!(app.overrides["sec_generated1"], "APP_DB");
        assert_eq!(file.meta.format_version, FORMAT_VERSION);
    }

    #[test]
    fn duplicate_ids_are_rejected() {
        let mut file = fixed_file();
        let mut duplicate = file.secrets.get("db").unwrap().clone();
        duplicate.id = "sec_aaaa".to_string();
        file.secrets.insert("cache".to_string(), duplicate);
        assert!(matches!(
            migrate_in_place(&mut file),
            Err(VaultFormatError::DuplicateSecretId(_))
        ));
    }

    #[test]
    fn parse_rejects_low_memory_cost() {
        let mut file = fixed_file();
        file.meta.kdf.memory_cost = 1024;
        file.meta.hmac = "Zm9v".to_string();
        let raw = serde_json::to_vec(&file).unwrap();
        assert!(matches!(
            parse(&raw),
            Err(VaultFormatError::MemoryCostTooLow(1024))
        ));
    }

    #[test]
    fn parse_rejects_empty_hmac() {
        let file = fixed_file();
        let raw = serde_json::to_vec(&file).unwrap();
        let parsed = parse(&raw).unwrap();
        assert!(matches!(
            decode_hmac(&parsed.file),
            Err(VaultFormatError::MissingHmac)
        ));
    }
}
