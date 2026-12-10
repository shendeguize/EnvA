//! Secret CRUD endpoint tests.

use axum::http::StatusCode;
use serde_json::json;

use super::helpers::*;
use crate::vault::VaultStore;

#[tokio::test]
async fn list_secrets_empty_vault() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("list-empty.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    let (router, state) = build_app(&vault_path_str);
    let token = login_and_get_token(&router, &state, "testpass1234").await;

    let response = send(&router, authed_request("GET", "/api/secrets", &token, None)).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(body_json(response).await.as_array().unwrap().is_empty());
}

#[tokio::test]
async fn list_secrets_with_data() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("list-data.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();

    let mut store = VaultStore::create(&vault_path_str, "testpass1234", Some(fast_kdf())).unwrap();
    store
        .set("api-key", "API_KEY", "sk-12345", "", &[])
        .unwrap();
    store
        .set(
            "db-url",
            "DATABASE_URL",
            "postgres://localhost/db",
            "DB conn",
            &[],
        )
        .unwrap();
    store.save().unwrap();

    let (router, _) = build_app(&vault_path_str);
    let token = get_token(&router, "testpass1234").await;

    let response = send(&router, authed_request("GET", "/api/secrets", &token, None)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    let secrets = json.as_array().unwrap();
    assert_eq!(secrets.len(), 2);
    assert_eq!(secrets[0]["value_masked"], "••••••••");
}

#[tokio::test]
async fn upsert_secret_creates_new() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("upsert-new.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    let (router, state) = build_app(&vault_path_str);
    let token = login_and_get_token(&router, &state, "testpass1234").await;

    let payload = r#"{"key":"MY_SECRET","value":"s3cret","description":"test","tags":["dev"]}"#;
    let response = send(
        &router,
        authed_request("PUT", "/api/secrets/my-secret", &token, Some(payload)),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let json = body_json(response).await;
    assert_eq!(json["alias"], "my-secret");
    assert_eq!(json["created"], true);
}

#[tokio::test]
async fn upsert_secret_updates_existing() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("upsert-update.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    let (router, state) = build_app(&vault_path_str);
    let token = login_and_get_token(&router, &state, "testpass1234").await;

    let payload = r#"{"key":"MY_KEY","value":"v1","description":"","tags":[]}"#;
    let response = send(
        &router,
        authed_request("PUT", "/api/secrets/update-me", &token, Some(payload)),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);

    let payload = r#"{"key":"MY_KEY","value":"v2","description":"updated","tags":["new"]}"#;
    let response = send(
        &router,
        authed_request("PUT", "/api/secrets/update-me", &token, Some(payload)),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    assert_eq!(json["created"], false);

    let response = send(
        &router,
        authed_request("GET", "/api/secrets/update-me?reveal=true", &token, None),
    )
    .await;
    let json = body_json(response).await;
    assert_eq!(json["value"], "v2");
}

#[tokio::test]
async fn upsert_secret_rejects_invalid_alias() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("upsert-bad.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    let (router, state) = build_app(&vault_path_str);
    let token = login_and_get_token(&router, &state, "testpass1234").await;

    let payload = r#"{"key":"K","value":"v","description":"","tags":[]}"#;
    let response = send(
        &router,
        authed_request("PUT", "/api/secrets/UPPER_CASE", &token, Some(payload)),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn get_secret_masked() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("get-masked.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();

    let mut store = VaultStore::create(&vault_path_str, "testpass1234", Some(fast_kdf())).unwrap();
    store
        .set(
            "my-sec",
            "MY_SEC",
            "hidden-val",
            "a secret",
            &["tag1".into()],
        )
        .unwrap();
    store.save().unwrap();

    let (router, _) = build_app(&vault_path_str);
    let token = get_token(&router, "testpass1234").await;

    let response = send(
        &router,
        authed_request("GET", "/api/secrets/my-sec", &token, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    assert_eq!(json["alias"], "my-sec");
    assert_eq!(json["key"], "MY_SEC");
    assert!(
        json.get("value").is_none(),
        "value should not be present when not revealed"
    );
}

#[tokio::test]
async fn get_secret_revealed() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("get-reveal.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();

    let mut store = VaultStore::create(&vault_path_str, "testpass1234", Some(fast_kdf())).unwrap();
    store
        .set("my-sec", "MY_SEC", "hidden-val", "", &[])
        .unwrap();
    store.save().unwrap();

    let (router, _) = build_app(&vault_path_str);
    let token = get_token(&router, "testpass1234").await;

    let response = send(
        &router,
        authed_request("GET", "/api/secrets/my-sec?reveal=true", &token, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    assert_eq!(json["value"], "hidden-val");
}

#[tokio::test]
async fn get_secret_not_found() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("get-404.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    let (router, state) = build_app(&vault_path_str);
    let token = login_and_get_token(&router, &state, "testpass1234").await;

    let response = send(
        &router,
        authed_request("GET", "/api/secrets/nonexistent", &token, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn delete_secret_success() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("del-ok.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();

    let mut store = VaultStore::create(&vault_path_str, "testpass1234", Some(fast_kdf())).unwrap();
    store.set("rm-me", "RM_ME", "gone", "", &[]).unwrap();
    store.save().unwrap();

    let (router, _) = build_app(&vault_path_str);
    let token = get_token(&router, "testpass1234").await;

    let response = send(
        &router,
        authed_request("DELETE", "/api/secrets/rm-me", &token, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    assert_eq!(json["deleted"], true);

    let response = send(&router, authed_request("GET", "/api/secrets", &token, None)).await;
    assert!(body_json(response).await.as_array().unwrap().is_empty());
}

#[tokio::test]
async fn delete_secret_not_found() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("del-404.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    let (router, state) = build_app(&vault_path_str);
    let token = login_and_get_token(&router, &state, "testpass1234").await;

    let response = send(
        &router,
        authed_request("DELETE", "/api/secrets/ghost", &token, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn edit_secret_key_only() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("edit-key.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();

    let mut store = VaultStore::create(&vault_path_str, "testpass1234", Some(fast_kdf())).unwrap();
    store
        .set("my-sec", "OLD_KEY", "the-value", "desc", &["tag1".into()])
        .unwrap();
    store.save().unwrap();

    let (router, _) = build_app(&vault_path_str);
    let token = get_token(&router, "testpass1234").await;

    let response = send(
        &router,
        authed_request(
            "PATCH",
            "/api/secrets/my-sec",
            &token,
            Some(r#"{"key":"NEW_KEY"}"#),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    assert_eq!(json["alias"], "my-sec");
    let fields = json["updated_fields"].as_array().unwrap();
    assert!(fields.iter().any(|field| field == "key"));

    let response = send(
        &router,
        authed_request("GET", "/api/secrets/my-sec?reveal=true", &token, None),
    )
    .await;
    let json = body_json(response).await;
    assert_eq!(json["key"], "NEW_KEY");
    assert_eq!(json["value"], "the-value");
    assert_eq!(json["description"], "desc");
}

#[tokio::test]
async fn edit_secret_value_only() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("edit-val.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();

    let mut store = VaultStore::create(&vault_path_str, "testpass1234", Some(fast_kdf())).unwrap();
    store.set("my-sec", "MY_KEY", "old-val", "", &[]).unwrap();
    store.save().unwrap();

    let (router, _) = build_app(&vault_path_str);
    let token = get_token(&router, "testpass1234").await;

    let response = send(
        &router,
        authed_request(
            "PATCH",
            "/api/secrets/my-sec",
            &token,
            Some(r#"{"value":"new-val"}"#),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let response = send(
        &router,
        authed_request("GET", "/api/secrets/my-sec?reveal=true", &token, None),
    )
    .await;
    let json = body_json(response).await;
    assert_eq!(json["key"], "MY_KEY");
    assert_eq!(json["value"], "new-val");
}

#[tokio::test]
async fn edit_secret_not_found() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("edit-nf.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    let (router, state) = build_app(&vault_path_str);
    let token = login_and_get_token(&router, &state, "testpass1234").await;

    let response = send(
        &router,
        authed_request(
            "PATCH",
            "/api/secrets/ghost",
            &token,
            Some(r#"{"key":"X"}"#),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn edit_secret_empty_body_rejected() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("edit-empty.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();

    let mut store = VaultStore::create(&vault_path_str, "testpass1234", Some(fast_kdf())).unwrap();
    store.set("s1", "K", "v", "", &[]).unwrap();
    store.save().unwrap();

    let (router, _) = build_app(&vault_path_str);
    let token = get_token(&router, "testpass1234").await;

    let response = send(
        &router,
        authed_request("PATCH", "/api/secrets/s1", &token, Some(r#"{}"#)),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn edit_secret_can_rename_alias_and_preserve_app_binding() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("rename-secret-route.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();

    let mut store = VaultStore::create(&vault_path_str, "testpass1234", Some(fast_kdf())).unwrap();
    store
        .set("db", "DATABASE_URL", "postgres://x", "", &[])
        .unwrap();
    store.create_app("backend", "backend", "./run.sh").unwrap();
    store.assign("backend", "db", Some("BACKEND_DB")).unwrap();
    store.save().unwrap();

    let (router, _) = build_app(&vault_path_str);
    let token = get_token(&router, "testpass1234").await;

    let response = send(
        &router,
        authed_request(
            "PATCH",
            "/api/secrets/db",
            &token,
            Some(r#"{"alias":"primary-db"}"#),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    assert_eq!(json["alias"], "primary-db");
    assert!(json["updated_fields"]
        .as_array()
        .unwrap()
        .iter()
        .any(|field| field == "alias"));

    let response = send(
        &router,
        authed_request("GET", "/api/secrets/primary-db?reveal=true", &token, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["value"], "postgres://x");

    let response = send(
        &router,
        authed_request("GET", "/api/secrets/db?reveal=true", &token, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    let response = send(
        &router,
        authed_request("GET", "/api/apps/backend/secrets", &token, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    let secrets = json["secrets"].as_array().unwrap();
    assert_eq!(secrets[0]["alias"], "primary-db");
    assert_eq!(secrets[0]["injected_as"], "BACKEND_DB");
}

#[tokio::test]
async fn list_secrets_include_metadata_fields() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("list-meta.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    let mut store = VaultStore::create(&vault_path_str, "testpass1234", Some(fast_kdf())).unwrap();
    store
        .set("api", "API_KEY", "v", "desc", &["prod".into()])
        .unwrap();
    store.save().unwrap();

    let (router, _) = build_app(&vault_path_str);
    let token = get_token(&router, "testpass1234").await;
    let response = send(&router, authed_request("GET", "/api/secrets", &token, None)).await;
    let json = body_json(response).await;
    assert_eq!(json[0]["description"], "desc");
    assert_eq!(json[0]["tags"], json!(["prod"]));
    assert!(json[0]["updated_at"].as_str().is_some());
}
