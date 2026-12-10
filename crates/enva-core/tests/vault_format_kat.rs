//! Frozen known answers for the vault file format (`enva_core::vault_format`).
//!
//! The canonical HMAC payload, the HMAC-SHA256 value, and the JSON schema are
//! part of the on-disk compatibility contract. A failure here means vault
//! files written by an earlier release can no longer be verified or read, so
//! the change is format-breaking and needs a migration rather than a dep bump.

use std::collections::BTreeMap;

use enva_core::vault_crypto;
use enva_core::vault_format::{
    canonical_data, AppEntry, KdfParams, SecretEntry, VaultFile, VaultMeta,
};

/// Fixed HMAC key used only by this test vector.
const KAT_HMAC_KEY: [u8; 32] = [0x42; 32];

/// Exact pre-HMAC payload bytes captured from the released implementation.
/// Newline-joined, sorted; no trailing newline. Timestamps are excluded.
const KAT_CANONICAL: &str = r#"_meta:format_version=2.1
_meta:kdf.algorithm=argon2id
_meta:kdf.memory_cost=8192
_meta:kdf.parallelism=1
_meta:kdf.time_cost=1
apps:backend:app_path=./run.sh
apps:backend:description=backend svc
apps:backend:id=app_00000000000000000000000000000001
apps:backend:overrides=sec_00000000000000000000000000000001=APP_DB,sec_00000000000000000000000000000002=APP_API
apps:backend:secrets=sec_00000000000000000000000000000001,sec_00000000000000000000000000000002
apps:empty-app:app_path=
apps:empty-app:description=
apps:empty-app:overrides=
apps:empty-app:secrets=
secrets:api:description=
secrets:api:id=sec_00000000000000000000000000000002
secrets:api:key=API_KEY
secrets:api:tags=
secrets:api:value=ENC[AES256_GCM,data:YXBp,iv:BBBBBBBBBBBBBBBB,tag:BBBBBBBBBBBBBBBBBBBBBB==,type:str]
secrets:db:description=primary db
secrets:db:id=sec_00000000000000000000000000000001
secrets:db:key=DATABASE_URL
secrets:db:tags=db,prod
secrets:db:value=ENC[AES256_GCM,data:ZGF0YQ==,iv:AAAAAAAAAAAAAAAA,tag:AAAAAAAAAAAAAAAAAAAAAA==,type:str]
secrets:legacy:description=no id yet
secrets:legacy:key=LEGACY_KEY
secrets:legacy:tags=old
secrets:legacy:value=ENC[AES256_GCM,data:bGVnYWN5,iv:CCCCCCCCCCCCCCCC,tag:CCCCCCCCCCCCCCCCCCCCCC==,type:str]"#;

/// HMAC-SHA256(`KAT_HMAC_KEY`, `KAT_CANONICAL`).
const KAT_HMAC_HEX: &str = "292563aa55bc355e17882bc3563073e8dbaf437b5166782f907d7fef2b0c3b28";

/// A frozen vault document exercising sorted tags, sorted overrides, an app
/// with a non-empty id, an app with an empty id, and a secret with an empty
/// (pre-migration) id.
const KAT_JSON: &str = r#"{"_meta":{"format_version":"2.1","kdf":{"algorithm":"argon2id","memory_cost":8192,"time_cost":1,"parallelism":1},"salt":"BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwc=","hmac":"","created_at":"2026-01-01T00:00:00Z","updated_at":"2026-01-01T00:00:00Z","created_by":"kat@enva"},"secrets":{"api":{"id":"sec_00000000000000000000000000000002","key":"API_KEY","value":"ENC[AES256_GCM,data:YXBp,iv:BBBBBBBBBBBBBBBB,tag:BBBBBBBBBBBBBBBBBBBBBB==,type:str]","description":"","tags":[],"created_at":"2026-01-01T00:00:00Z","updated_at":"2026-01-01T00:00:00Z"},"db":{"id":"sec_00000000000000000000000000000001","key":"DATABASE_URL","value":"ENC[AES256_GCM,data:ZGF0YQ==,iv:AAAAAAAAAAAAAAAA,tag:AAAAAAAAAAAAAAAAAAAAAA==,type:str]","description":"primary db","tags":["prod","db"],"created_at":"2026-01-01T00:00:00Z","updated_at":"2026-01-02T00:00:00Z"},"legacy":{"id":"","key":"LEGACY_KEY","value":"ENC[AES256_GCM,data:bGVnYWN5,iv:CCCCCCCCCCCCCCCC,tag:CCCCCCCCCCCCCCCCCCCCCC==,type:str]","description":"no id yet","tags":["old"],"created_at":"2026-01-01T00:00:00Z","updated_at":"2026-01-01T00:00:00Z"}},"apps":{"backend":{"id":"app_00000000000000000000000000000001","description":"backend svc","app_path":"./run.sh","secrets":["sec_00000000000000000000000000000002","sec_00000000000000000000000000000001"],"overrides":{"sec_00000000000000000000000000000001":"APP_DB","sec_00000000000000000000000000000002":"APP_API"}},"empty-app":{"id":"","description":"","app_path":"","secrets":[],"overrides":{}}}}"#;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn fixture() -> VaultFile {
    let mut overrides = BTreeMap::new();
    overrides.insert(
        "sec_00000000000000000000000000000002".to_string(),
        "APP_API".to_string(),
    );
    overrides.insert(
        "sec_00000000000000000000000000000001".to_string(),
        "APP_DB".to_string(),
    );
    let mut secrets = BTreeMap::new();
    secrets.insert(
        "db".to_string(),
        SecretEntry {
            id: "sec_00000000000000000000000000000001".into(),
            key: "DATABASE_URL".into(),
            value: "ENC[AES256_GCM,data:ZGF0YQ==,iv:AAAAAAAAAAAAAAAA,tag:AAAAAAAAAAAAAAAAAAAAAA==,type:str]".into(),
            description: "primary db".into(),
            tags: vec!["prod".into(), "db".into()],
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-02T00:00:00Z".into(),
        },
    );
    secrets.insert(
        "api".to_string(),
        SecretEntry {
            id: "sec_00000000000000000000000000000002".into(),
            key: "API_KEY".into(),
            value: "ENC[AES256_GCM,data:YXBp,iv:BBBBBBBBBBBBBBBB,tag:BBBBBBBBBBBBBBBBBBBBBB==,type:str]".into(),
            description: String::new(),
            tags: Vec::new(),
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
        },
    );
    secrets.insert(
        "legacy".to_string(),
        SecretEntry {
            id: String::new(),
            key: "LEGACY_KEY".into(),
            value: "ENC[AES256_GCM,data:bGVnYWN5,iv:CCCCCCCCCCCCCCCC,tag:CCCCCCCCCCCCCCCCCCCCCC==,type:str]".into(),
            description: "no id yet".into(),
            tags: vec!["old".into()],
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
        },
    );
    let mut apps = BTreeMap::new();
    apps.insert(
        "backend".to_string(),
        AppEntry {
            id: "app_00000000000000000000000000000001".into(),
            description: "backend svc".into(),
            app_path: "./run.sh".into(),
            secrets: vec![
                "sec_00000000000000000000000000000002".into(),
                "sec_00000000000000000000000000000001".into(),
            ],
            overrides,
        },
    );
    apps.insert(
        "empty-app".to_string(),
        AppEntry {
            id: String::new(),
            description: String::new(),
            app_path: String::new(),
            secrets: Vec::new(),
            overrides: BTreeMap::new(),
        },
    );
    VaultFile {
        meta: VaultMeta {
            format_version: "2.1".into(),
            kdf: KdfParams {
                algorithm: "argon2id".into(),
                memory_cost: 8192,
                time_cost: 1,
                parallelism: 1,
            },
            salt: "BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwc=".into(),
            hmac: String::new(),
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
            created_by: "kat@enva".into(),
        },
        secrets,
        apps,
    }
}

/// Locks the exact bytes covered by `_meta.hmac`.
#[test]
fn canonical_hmac_input_matches_frozen_known_answer() {
    assert_eq!(
        canonical_data(&fixture()),
        KAT_CANONICAL.as_bytes(),
        "canonical HMAC input changed — this breaks all existing vaults"
    );
}

/// Locks the file-level HMAC over the canonical payload.
#[test]
fn hmac_sha256_matches_frozen_known_answer() {
    let mac =
        vault_crypto::compute_hmac(&KAT_HMAC_KEY, canonical_data(&fixture()).as_slice()).unwrap();
    assert_eq!(hex(&mac), KAT_HMAC_HEX);
}

/// The frozen JSON document must parse and canonicalize to the same payload,
/// so the serde schema (field names/defaults) is frozen too.
#[test]
fn frozen_json_fixture_parses_to_same_canonical_payload() {
    let file: VaultFile = serde_json::from_str(KAT_JSON).expect("frozen fixture must parse");
    assert_eq!(canonical_data(&file), KAT_CANONICAL.as_bytes());
}

/// Reordering tags/overrides in memory must not change the canonical payload.
#[test]
fn canonical_payload_is_order_insensitive_for_sets() {
    let mut file = fixture();
    file.secrets
        .get_mut("db")
        .unwrap()
        .tags
        .sort_by_key(|tag| std::cmp::Reverse(tag.clone()));
    let app = file.apps.get_mut("backend").unwrap();
    app.secrets.reverse();
    let reversed_overrides: BTreeMap<_, _> = app
        .overrides
        .iter()
        .rev()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    app.overrides = reversed_overrides;
    assert_eq!(canonical_data(&file), KAT_CANONICAL.as_bytes());
}
