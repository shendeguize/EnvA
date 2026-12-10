//! SSH host management, remote preview and merge endpoint tests.

use std::path::Path;

use axum::body::Body;
use axum::http::Request;
use axum::http::StatusCode;
use serde_json::json;

use super::helpers::*;
use crate::sync;
use crate::vault::VaultStore;

fn write_ssh_config(path: &Path, contents: &str) {
    std::fs::write(path, contents).unwrap();
}

#[tokio::test]
async fn ssh_hosts_requires_auth() {
    let tmp = tempfile::tempdir().unwrap();
    let config = tmp.path().join("config");
    write_ssh_config(&config, "Host prod\n  HostName prod.example.com\n");
    let vault_path = tmp.path().join("ssh-auth.vault.json");
    let (router, _, _) = build_app_with_ssh(
        vault_path.to_str().unwrap(),
        config.to_string_lossy().as_ref(),
    );

    let request = Request::builder()
        .method("GET")
        .uri("/api/ssh/hosts")
        .body(Body::empty())
        .unwrap();
    let response = send(&router, request).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn ssh_hosts_list_and_refresh_work() {
    let tmp = tempfile::tempdir().unwrap();
    let key = tmp.path().join("id_ed25519");
    std::fs::write(&key, "dummy").unwrap();
    let config = tmp.path().join("config");
    write_ssh_config(
        &config,
        &format!(
            "Host *\n  User deploy\n  Port 2200\n  IdentityFile {}\n\nHost prod\n  HostName prod.example.com\n",
            key.to_string_lossy()
        ),
    );
    let vault_path = tmp.path().join("ssh-refresh.vault.json");
    let (router, state, _) = build_app_with_ssh(
        vault_path.to_str().unwrap(),
        config.to_string_lossy().as_ref(),
    );
    let token = login_and_get_token(&router, &state, "testpass1234").await;

    let response = send(
        &router,
        authed_request("GET", "/api/ssh/hosts", &token, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    assert_eq!(json["hosts"].as_array().unwrap().len(), 1);
    assert_eq!(json["hosts"][0]["alias"], "prod");

    write_ssh_config(
        &config,
        &format!(
            "Host *\n  User deploy\n  Port 2200\n  IdentityFile {}\n\nHost prod\n  HostName prod.example.com\n\nHost staging\n  HostName staging.example.com\n",
            key.to_string_lossy()
        ),
    );

    let response = send(
        &router,
        authed_request("POST", "/api/ssh/refresh", &token, Some(r#"{}"#)),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    let hosts = json["hosts"].as_array().unwrap();
    assert_eq!(hosts.len(), 2);
    assert_eq!(hosts[1]["alias"], "staging");
}

#[tokio::test]
async fn ssh_deploy_uses_selected_host_config() {
    let tmp = tempfile::tempdir().unwrap();
    let key = tmp.path().join("id_ed25519");
    std::fs::write(&key, "dummy").unwrap();
    let config = tmp.path().join("config");
    write_ssh_config(
        &config,
        &format!(
            "Host prod\n  HostName prod.example.com\n  User deploy\n  Port 2201\n  IdentityFile {}\n",
            key.to_string_lossy()
        ),
    );
    let vault_path = tmp.path().join("ssh-deploy.vault.json");
    let (router, state, remote) = build_app_with_ssh(
        vault_path.to_str().unwrap(),
        config.to_string_lossy().as_ref(),
    );
    let token = login_and_get_token(&router, &state, "testpass1234").await;

    let response = send(
        &router,
        authed_request(
            "POST",
            "/api/ssh/deploy",
            &token,
            Some(
                r#"{"host_alias":"prod","remote_path":"/srv/enva/prod.vault.json","overwrite":true}"#,
            ),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let calls = remote.calls.lock().unwrap().clone();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].action, "deploy");
    assert_eq!(
        calls[0].remote_spec,
        "deploy@prod.example.com:/srv/enva/prod.vault.json"
    );
    assert_eq!(calls[0].port, 2201);
    assert!(calls[0].overwrite);
    assert_eq!(
        calls[0].key_path.as_deref(),
        Some(key.to_string_lossy().as_ref())
    );
}

#[tokio::test]
async fn ssh_sync_maps_executor_conflict_to_http_conflict() {
    let tmp = tempfile::tempdir().unwrap();
    let config = tmp.path().join("config");
    write_ssh_config(
        &config,
        "Host prod\n  HostName prod.example.com\n  User deploy\n  Port 2201\n",
    );
    let vault_path = tmp.path().join("ssh-sync.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    let (router, state, remote) =
        build_app_with_ssh(&vault_path_str, config.to_string_lossy().as_ref());
    *remote.sync_error.lock().unwrap() =
        Some(sync::SyncError::LocalVaultExists(vault_path_str.clone()));
    let token = login_and_get_token(&router, &state, "testpass1234").await;

    let response = send(
        &router,
        authed_request(
            "POST",
            "/api/ssh/sync-from",
            &token,
            Some(
                r#"{"host_alias":"prod","remote_path":"/srv/enva/prod.vault.json","overwrite":false}"#,
            ),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn ssh_host_crud_persists_managed_hosts() {
    let tmp = tempfile::tempdir().unwrap();
    let config = tmp.path().join("config");
    write_ssh_config(
        &config,
        "Host prod\n  HostName prod.example.com\n  User deploy\n  Port 2201\n",
    );
    let vault_path = tmp.path().join("ssh-hosts.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();

    let (router, state, _) = build_app_with_ssh(&vault_path_str, config.to_string_lossy().as_ref());
    let token = login_and_get_token(&router, &state, "testpass1234").await;

    let response = send(
        &router,
        authed_request(
            "POST",
            "/api/ssh/hosts",
            &token,
            Some(r#"{"alias":"stage","hostname":"stage.example.com","user":"deploy","port":2222}"#),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);

    let response = send(
        &router,
        authed_request("GET", "/api/ssh/hosts", &token, None),
    )
    .await;
    let json = body_json(response).await;
    let hosts = json["hosts"].as_array().unwrap();
    assert_eq!(hosts.len(), 2);
    let stage = hosts.iter().find(|host| host["alias"] == "stage").unwrap();
    assert_eq!(stage["source"], "web");
    assert_eq!(stage["editable"], true);

    let (router2, _, _) = build_app_with_ssh(&vault_path_str, config.to_string_lossy().as_ref());
    let token2 = get_token(&router2, "testpass1234").await;
    let response = send(
        &router2,
        authed_request("GET", "/api/ssh/hosts", &token2, None),
    )
    .await;
    let json = body_json(response).await;
    assert!(json["hosts"]
        .as_array()
        .unwrap()
        .iter()
        .any(|host| host["alias"] == "stage"));

    let response = send(
        &router,
        authed_request(
            "PUT",
            "/api/ssh/hosts/stage",
            &token,
            Some(
                r#"{"alias":"stage-renamed","hostname":"stage2.example.com","user":"deploy","port":2205}"#,
            ),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let response = send(
        &router,
        authed_request("DELETE", "/api/ssh/hosts/stage-renamed", &token, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let response = send(
        &router,
        authed_request("GET", "/api/ssh/hosts", &token, None),
    )
    .await;
    let json = body_json(response).await;
    assert_eq!(json["hosts"].as_array().unwrap().len(), 1);
    assert_eq!(json["hosts"][0]["alias"], "prod");
}

#[tokio::test]
async fn ssh_host_create_rejects_duplicate_alias_from_config() {
    let tmp = tempfile::tempdir().unwrap();
    let config = tmp.path().join("config");
    write_ssh_config(
        &config,
        "Host prod\n  HostName prod.example.com\n  User deploy\n  Port 2201\n",
    );
    let vault_path = tmp.path().join("ssh-dup.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();

    let (router, state, _) = build_app_with_ssh(&vault_path_str, config.to_string_lossy().as_ref());
    let token = login_and_get_token(&router, &state, "testpass1234").await;
    let response = send(
        &router,
        authed_request(
            "POST",
            "/api/ssh/hosts",
            &token,
            Some(r#"{"alias":"prod","hostname":"other.example.com","user":"deploy","port":22}"#),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
}

fn prod_config(tmp: &Path) -> std::path::PathBuf {
    let config = tmp.join("config");
    write_ssh_config(
        &config,
        "Host prod\n  HostName prod.example.com\n  User deploy\n  Port 2201\n",
    );
    config
}

#[tokio::test]
async fn remote_preview_returns_metadata_without_values() {
    let tmp = tempfile::tempdir().unwrap();
    let config = prod_config(tmp.path());
    let vault_path = tmp.path().join("preview.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    let (router, state, remote) =
        build_app_with_ssh(&vault_path_str, config.to_string_lossy().as_ref());
    let token = login_and_get_token(&router, &state, "testpass1234").await;

    let remote_vault = tmp.path().join("remote-preview.vault.json");
    *remote.download_bytes.lock().unwrap() =
        Some(create_vault_bytes(&remote_vault, "remote-pass", |store| {
            store
                .set("redis", "REDIS_URL", "redis://cache", "", &[])
                .unwrap();
            store.create_app("worker", "worker", "").unwrap();
            store.assign("worker", "redis", None).unwrap();
        }));

    let response = send(
        &router,
        authed_request(
            "POST",
            "/api/ssh/remote-preview",
            &token,
            Some(
                r#"{"host_alias":"prod","remote_path":"/srv/enva/remote.vault.json","remote_password":"remote-pass","reveal":false}"#,
            ),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    assert_eq!(json["secrets"].as_array().unwrap().len(), 1);
    assert!(json["secrets"][0].get("value").is_none());
    assert_eq!(json["apps"].as_array().unwrap().len(), 1);
    assert_eq!(json["bindings"].as_array().unwrap().len(), 1);

    let calls = remote.calls.lock().unwrap().clone();
    assert_eq!(calls.last().unwrap().action, "download");
    assert!(calls.last().unwrap().used_password_auth);
}

#[tokio::test]
async fn remote_preview_wrong_password_returns_401() {
    let tmp = tempfile::tempdir().unwrap();
    let config = prod_config(tmp.path());
    let vault_path = tmp.path().join("preview-fail.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    let (router, state, remote) =
        build_app_with_ssh(&vault_path_str, config.to_string_lossy().as_ref());
    let token = login_and_get_token(&router, &state, "testpass1234").await;

    let remote_vault = tmp.path().join("remote-preview-fail.vault.json");
    *remote.download_bytes.lock().unwrap() =
        Some(create_vault_bytes(&remote_vault, "correct-pass", |store| {
            store
                .set("redis", "REDIS_URL", "redis://cache", "", &[])
                .unwrap();
        }));

    let response = send(
        &router,
        authed_request(
            "POST",
            "/api/ssh/remote-preview",
            &token,
            Some(
                r#"{"host_alias":"prod","remote_path":"/srv/enva/remote.vault.json","remote_password":"wrong-pass","reveal":false}"#,
            ),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn sync_preview_returns_diff_without_touching_local_vault() {
    let tmp = tempfile::tempdir().unwrap();
    let config = prod_config(tmp.path());
    let vault_path = tmp.path().join("sync-preview.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    let mut local = VaultStore::create(&vault_path_str, "testpass1234", Some(fast_kdf())).unwrap();
    local
        .set("db", "DB_URL", "postgres://local", "", &[])
        .unwrap();
    local.save().unwrap();

    let (router, state, remote) =
        build_app_with_ssh(&vault_path_str, config.to_string_lossy().as_ref());
    let token = get_token(&router, "testpass1234").await;
    let remote_vault = tmp.path().join("remote-sync-preview.vault.json");
    *remote.download_bytes.lock().unwrap() =
        Some(create_vault_bytes(&remote_vault, "testpass1234", |store| {
            store
                .set("db", "DB_URL", "postgres://remote", "", &[])
                .unwrap();
        }));

    let response = send(
        &router,
        authed_request(
            "POST",
            "/api/ssh/sync-preview",
            &token,
            Some(r#"{"host_alias":"prod","remote_path":"/srv/enva/remote.vault.json"}"#),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    assert_eq!(json["has_conflicts"], true);
    assert_eq!(json["secrets"][0]["alias"], "db");
    assert_eq!(json["secrets"][0]["status"], "Modified");
    let _ = state;

    // Preview is read-only: the local file is untouched.
    let persisted = VaultStore::load(&vault_path_str, "testpass1234").unwrap();
    assert_eq!(persisted.get("db").unwrap(), "postgres://local");
}

#[tokio::test]
async fn selective_sync_is_idempotent_for_selected_app_bindings() {
    let tmp = tempfile::tempdir().unwrap();
    let config = prod_config(tmp.path());
    let vault_path = tmp.path().join("selective-sync.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    let mut local_store =
        VaultStore::create(&vault_path_str, "testpass1234", Some(fast_kdf())).unwrap();
    local_store
        .set("db", "DB_URL", "postgres://db", "", &[])
        .unwrap();
    local_store.save().unwrap();

    let (router, _, remote) =
        build_app_with_ssh(&vault_path_str, config.to_string_lossy().as_ref());
    let token = get_token(&router, "testpass1234").await;
    let remote_vault = tmp.path().join("remote-selective-sync.vault.json");
    *remote.download_bytes.lock().unwrap() =
        Some(create_vault_bytes(&remote_vault, "testpass1234", |store| {
            store
                .set("redis", "REDIS_URL", "redis://cache", "", &[])
                .unwrap();
            store.create_app("worker", "worker", "").unwrap();
            store.assign("worker", "redis", None).unwrap();
        }));

    let body = r#"{"host_alias":"prod","remote_path":"/srv/enva/remote.vault.json","selected_apps":["worker"],"include_bindings":true}"#;
    let response = send(
        &router,
        authed_request("POST", "/api/ssh/selective-sync", &token, Some(body)),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let response = send(
        &router,
        authed_request("POST", "/api/ssh/selective-sync", &token, Some(body)),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let loaded = VaultStore::load(&vault_path_str, "testpass1234").unwrap();
    assert_eq!(loaded.list(None).unwrap().len(), 2);
    assert_eq!(loaded.list_apps().len(), 1);
    assert_eq!(loaded.get("redis").unwrap(), "redis://cache");
    assert_eq!(loaded.get_app_secret_bindings("worker").unwrap().len(), 1);
}

#[tokio::test]
async fn selective_deploy_uploads_merged_remote_vault() {
    let tmp = tempfile::tempdir().unwrap();
    let config = prod_config(tmp.path());
    let vault_path = tmp.path().join("selective-deploy.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    let mut local_store =
        VaultStore::create(&vault_path_str, "testpass1234", Some(fast_kdf())).unwrap();
    local_store
        .set("redis", "REDIS_URL", "redis://cache", "", &[])
        .unwrap();
    local_store.create_app("worker", "worker", "").unwrap();
    local_store.assign("worker", "redis", None).unwrap();
    local_store.save().unwrap();

    let (router, _, remote) =
        build_app_with_ssh(&vault_path_str, config.to_string_lossy().as_ref());
    let token = get_token(&router, "testpass1234").await;
    let remote_vault = tmp.path().join("remote-selective-deploy.vault.json");
    *remote.download_bytes.lock().unwrap() =
        Some(create_vault_bytes(&remote_vault, "testpass1234", |store| {
            store.set("db", "DB_URL", "postgres://db", "", &[]).unwrap();
        }));

    let response = send(
        &router,
        authed_request(
            "POST",
            "/api/ssh/selective-deploy",
            &token,
            Some(
                r#"{"host_alias":"prod","remote_path":"/srv/enva/remote.vault.json","selected_apps":["worker"],"include_bindings":true}"#,
            ),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let uploaded = remote
        .uploaded_payloads
        .lock()
        .unwrap()
        .last()
        .cloned()
        .unwrap();
    let merged = VaultStore::load_from_bytes(&uploaded, "testpass1234").unwrap();
    assert_eq!(merged.list(None).unwrap().len(), 2);
    assert_eq!(merged.get("db").unwrap(), "postgres://db");
    assert_eq!(merged.get("redis").unwrap(), "redis://cache");
    assert_eq!(merged.list_apps().len(), 1);
    assert_eq!(merged.list_apps()[0].name, "worker");
}

#[tokio::test]
async fn sync_merge_applies_typed_resolutions_for_same_name_secret_and_app() {
    let tmp = tempfile::tempdir().unwrap();
    let config = prod_config(tmp.path());
    let vault_path = tmp.path().join("sync-merge-same-name.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();

    let mut local = VaultStore::create(&vault_path_str, "testpass1234", Some(fast_kdf())).unwrap();
    local
        .set("shared", "SHARED_KEY", "local-value", "", &[])
        .unwrap();
    local
        .create_app("shared", "local app description", "/local/path")
        .unwrap();
    local.save().unwrap();

    let (router, _, remote) =
        build_app_with_ssh(&vault_path_str, config.to_string_lossy().as_ref());
    let token = get_token(&router, "testpass1234").await;
    let remote_vault = tmp.path().join("remote-sync-merge-same-name.vault.json");
    *remote.download_bytes.lock().unwrap() =
        Some(create_vault_bytes(&remote_vault, "testpass1234", |store| {
            store
                .set("shared", "SHARED_KEY", "remote-value", "", &[])
                .unwrap();
            store
                .create_app("shared", "remote app description", "/remote/path")
                .unwrap();
        }));

    let body = json!({
        "host_alias": "prod",
        "remote_path": "/srv/enva/remote.vault.json",
        "resolutions": [
            {"choice": "KeepLocal", "target": {"kind": "secret", "name": "shared"}},
            {"choice": "KeepRemote", "target": {"kind": "app", "name": "shared"}}
        ]
    })
    .to_string();
    let response = send(
        &router,
        authed_request("POST", "/api/ssh/sync-merge", &token, Some(&body)),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    assert_eq!(json["merged"], true);

    let response = send(
        &router,
        authed_request("GET", "/api/secrets/shared?reveal=true", &token, None),
    )
    .await;
    assert_eq!(body_json(response).await["value"], "local-value");

    let response = send(&router, authed_request("GET", "/api/apps", &token, None)).await;
    let json = body_json(response).await;
    let app = json["apps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|app| app["name"] == "shared")
        .unwrap();
    assert_eq!(app["description"], "remote app description");
}

#[tokio::test]
async fn sync_merge_missing_resolution_returns_422() {
    let tmp = tempfile::tempdir().unwrap();
    let config = prod_config(tmp.path());
    let vault_path = tmp.path().join("sync-merge-missing.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();

    let mut local = VaultStore::create(&vault_path_str, "testpass1234", Some(fast_kdf())).unwrap();
    local
        .set("shared", "SHARED_KEY", "local-value", "", &[])
        .unwrap();
    local.save().unwrap();

    let (router, _, remote) =
        build_app_with_ssh(&vault_path_str, config.to_string_lossy().as_ref());
    let token = get_token(&router, "testpass1234").await;
    let remote_vault = tmp.path().join("remote-sync-merge-missing.vault.json");
    *remote.download_bytes.lock().unwrap() =
        Some(create_vault_bytes(&remote_vault, "testpass1234", |store| {
            store
                .set("shared", "SHARED_KEY", "remote-value", "", &[])
                .unwrap();
        }));

    let body = json!({
        "host_alias": "prod",
        "remote_path": "/srv/enva/remote.vault.json",
        "resolutions": []
    })
    .to_string();
    let response = send(
        &router,
        authed_request("POST", "/api/ssh/sync-merge", &token, Some(&body)),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
}
