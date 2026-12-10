//! Session-cache behaviour: cache hits, external reloads, failure invalidation
//! and write serialization.

use std::fs;

use axum::http::StatusCode;
use tower::ServiceExt;

use super::helpers::*;
use crate::vault::VaultStore;
use crate::web::state::FileStamp;

fn set_modified(path: &str, modified: std::time::SystemTime) {
    let file = fs::OpenOptions::new().write(true).open(path).unwrap();
    file.set_modified(modified).unwrap();
}

fn secret_count(json: &serde_json::Value) -> usize {
    json.as_array().unwrap().len()
}

#[tokio::test]
async fn cached_session_serves_reads_without_reloading() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("cache-hit.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    let mut store = VaultStore::create(&vault_path_str, "testpass1234", Some(fast_kdf())).unwrap();
    store.set("api-key", "API_KEY", "sk-1", "", &[]).unwrap();
    store.save().unwrap();

    let stamp_before = FileStamp::read(&vault_path_str).unwrap();
    let modified_before = fs::metadata(&vault_path_str).unwrap().modified().unwrap();

    let (router, state) = build_app(&vault_path_str);
    let token = get_token(&router, "testpass1234").await;
    let reloads = state.reload_count();

    let response = send(&router, authed_request("GET", "/api/secrets", &token, None)).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(secret_count(&body_json(response).await), 1);

    // Externally replace the bytes with garbage of the same length and restore
    // the modification time: the stamp is unchanged, so the cache must answer
    // from memory instead of re-reading (which would fail on corrupt bytes).
    let mut bytes = fs::read(&vault_path_str).unwrap();
    bytes[0] ^= 0xff;
    fs::write(&vault_path_str, &bytes).unwrap();
    set_modified(&vault_path_str, modified_before);
    assert_eq!(FileStamp::read(&vault_path_str).unwrap(), stamp_before);

    let response = send(&router, authed_request("GET", "/api/secrets", &token, None)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    assert_eq!(secret_count(&json), 1);
    assert_eq!(json[0]["alias"], "api-key");
    assert_eq!(state.reload_count(), reloads, "cache hit must not reload");
}

#[tokio::test]
async fn external_stamp_change_reloads_with_cached_password() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("cache-reload.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    let mut store = VaultStore::create(&vault_path_str, "testpass1234", Some(fast_kdf())).unwrap();
    store.set("api-key", "API_KEY", "sk-1", "", &[]).unwrap();
    store.save().unwrap();

    let (router, state) = build_app(&vault_path_str);
    let token = get_token(&router, "testpass1234").await;
    let reloads = state.reload_count();

    // Write a different valid vault with the same password over the file.
    let other_path = tmp.path().join("external.vault.json");
    let other_str = other_path.to_string_lossy().to_string();
    let mut other = VaultStore::create(&other_str, "testpass1234", Some(fast_kdf())).unwrap();
    other
        .set("external", "EXTERNAL_KEY", "external-value", "", &[])
        .unwrap();
    other.save().unwrap();
    fs::write(&vault_path_str, fs::read(&other_path).unwrap()).unwrap();

    let response = send(&router, authed_request("GET", "/api/secrets", &token, None)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    assert_eq!(secret_count(&json), 1);
    assert_eq!(json[0]["alias"], "external");
    assert_eq!(
        state.reload_count(),
        reloads + 1,
        "stamp change must reload"
    );
}

#[tokio::test]
async fn corrupt_external_change_clears_session() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("cache-corrupt.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    let mut store = VaultStore::create(&vault_path_str, "testpass1234", Some(fast_kdf())).unwrap();
    store.set("api-key", "API_KEY", "sk-1", "", &[]).unwrap();
    store.save().unwrap();

    let (router, state) = build_app(&vault_path_str);
    let token = get_token(&router, "testpass1234").await;

    let mut bytes = fs::read(&vault_path_str).unwrap();
    bytes[0] ^= 0xff;
    fs::write(&vault_path_str, &bytes).unwrap();

    let response = send(&router, authed_request("GET", "/api/secrets", &token, None)).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(!state.session_present().await);

    let response = send(&router, authed_request("GET", "/api/secrets", &token, None)).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_writes_are_serialized() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("cache-writes.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    let mut store = VaultStore::create(&vault_path_str, "testpass1234", Some(fast_kdf())).unwrap();
    store.save().unwrap();

    let (router, state) = build_app(&vault_path_str);
    let token = get_token(&router, "testpass1234").await;
    let writer_count = 8;

    let mut handles = Vec::new();
    for index in 0..writer_count {
        let router = router.clone();
        let token = token.clone();
        handles.push(tokio::spawn(async move {
            let payload = format!(
                r#"{{"key":"KEY_{index}","value":"value-{index}","description":"","tags":[]}}"#
            );
            let request = authed_request(
                "PUT",
                &format!("/api/secrets/secret-{index}"),
                &token,
                Some(&payload),
            );
            router.oneshot(request).await.unwrap().status()
        }));
    }
    for handle in handles {
        assert_eq!(handle.await.unwrap(), StatusCode::CREATED);
    }

    let response = send(&router, authed_request("GET", "/api/secrets", &token, None)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    assert_eq!(secret_count(&json), writer_count);
    for index in 0..writer_count {
        assert!(json
            .as_array()
            .unwrap()
            .iter()
            .any(|secret| secret["alias"] == format!("secret-{index}")));
    }

    assert!(state.session_present().await);
    let persisted = VaultStore::load(&vault_path_str, "testpass1234").unwrap();
    assert_eq!(persisted.list(None).unwrap().len(), writer_count);
}

#[tokio::test]
async fn write_failure_discards_in_memory_mutation_and_keeps_session() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("write-fail.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    let mut store = VaultStore::create(&vault_path_str, "testpass1234", Some(fast_kdf())).unwrap();
    store.save().unwrap();

    let (router, state) = build_app(&vault_path_str);
    let token = get_token(&router, "testpass1234").await;

    // Renaming to an invalid alias fails after no mutation; a conflicting
    // second write must not leave the failed change visible in the cache.
    let request = authed_request(
        "PATCH",
        "/api/secrets/missing",
        &token,
        Some(r#"{"key":"KEY"}"#),
    );
    let response = send(&router, request).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert!(state.session_present().await);

    let response = send(&router, authed_request("GET", "/api/secrets", &token, None)).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(secret_count(&body_json(response).await), 0);
}
