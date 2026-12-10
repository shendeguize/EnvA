//! Application and app-binding endpoint tests.

use axum::http::StatusCode;

use super::helpers::*;
use crate::vault::VaultStore;

#[tokio::test]
async fn create_app_success() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("create-app.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    let (router, state) = build_app(&vault_path_str);
    let token = login_and_get_token(&router, &state, "testpass1234").await;

    let payload = r#"{"name":"myapp","description":"My App","app_path":"/usr/local/myapp"}"#;
    let response = send(
        &router,
        authed_request("POST", "/api/apps", &token, Some(payload)),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let json = body_json(response).await;
    assert_eq!(json["app"], "myapp");
    assert_eq!(json["created"], true);
}

#[tokio::test]
async fn create_app_accepts_relative_app_path() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("create-rel-app.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    let (router, state) = build_app(&vault_path_str);
    let token = login_and_get_token(&router, &state, "testpass1234").await;

    let payload = r#"{"name":"worker","description":"Worker","app_path":"./bin/worker"}"#;
    let response = send(
        &router,
        authed_request("POST", "/api/apps", &token, Some(payload)),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);

    let response = send(&router, authed_request("GET", "/api/apps", &token, None)).await;
    let json = body_json(response).await;
    let apps = json["apps"].as_array().unwrap();
    assert_eq!(apps[0]["app_path"], "./bin/worker");
}

#[tokio::test]
async fn create_app_duplicate_rejected() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("dup-app.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    let (router, state) = build_app(&vault_path_str);
    let token = login_and_get_token(&router, &state, "testpass1234").await;

    let payload = r#"{"name":"dupapp","description":"","app_path":""}"#;
    let response = send(
        &router,
        authed_request("POST", "/api/apps", &token, Some(payload)),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);

    let response = send(
        &router,
        authed_request("POST", "/api/apps", &token, Some(payload)),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn list_apps_empty() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("apps-empty.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    let (router, state) = build_app(&vault_path_str);
    let token = login_and_get_token(&router, &state, "testpass1234").await;

    let response = send(&router, authed_request("GET", "/api/apps", &token, None)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    assert!(json["apps"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn list_apps_with_data() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("apps-data.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();

    let mut store = VaultStore::create(&vault_path_str, "testpass1234", Some(fast_kdf())).unwrap();
    store
        .create_app("backend", "Backend service", "/opt/be")
        .unwrap();
    store.save().unwrap();

    let (router, _) = build_app(&vault_path_str);
    let token = get_token(&router, "testpass1234").await;

    let response = send(&router, authed_request("GET", "/api/apps", &token, None)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    let apps = json["apps"].as_array().unwrap();
    assert_eq!(apps.len(), 1);
    assert_eq!(apps[0]["name"], "backend");
}

#[tokio::test]
async fn update_app_fields() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("upd-app.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();

    let mut store = VaultStore::create(&vault_path_str, "testpass1234", Some(fast_kdf())).unwrap();
    store.create_app("myapp", "old desc", "/old/path").unwrap();
    store.save().unwrap();

    let (router, _) = build_app(&vault_path_str);
    let token = get_token(&router, "testpass1234").await;

    let response = send(
        &router,
        authed_request(
            "PUT",
            "/api/apps/myapp",
            &token,
            Some(r#"{"description":"new desc","app_path":"/new/path"}"#),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let response = send(&router, authed_request("GET", "/api/apps", &token, None)).await;
    let json = body_json(response).await;
    let apps = json["apps"].as_array().unwrap();
    assert_eq!(apps[0]["description"], "new desc");
    assert_eq!(apps[0]["app_path"], "/new/path");
}

#[tokio::test]
async fn update_app_fields_accepts_tilde_app_path() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("upd-app-tilde.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();

    let mut store = VaultStore::create(&vault_path_str, "testpass1234", Some(fast_kdf())).unwrap();
    store.create_app("myapp", "old desc", "/old/path").unwrap();
    store.save().unwrap();

    let (router, _) = build_app(&vault_path_str);
    let token = get_token(&router, "testpass1234").await;

    let response = send(
        &router,
        authed_request(
            "PUT",
            "/api/apps/myapp",
            &token,
            Some(r#"{"description":"new desc","app_path":"~/bin/new-path"}"#),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let response = send(&router, authed_request("GET", "/api/apps", &token, None)).await;
    let json = body_json(response).await;
    assert_eq!(json["apps"][0]["app_path"], "~/bin/new-path");
}

#[tokio::test]
async fn update_app_can_rename_name_and_preserve_bindings() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("rename-app-route.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();

    let mut store = VaultStore::create(&vault_path_str, "testpass1234", Some(fast_kdf())).unwrap();
    store.set("api", "API_KEY", "secret", "", &[]).unwrap();
    store
        .create_app("backend", "old desc", "/old/path")
        .unwrap();
    store.assign("backend", "api", Some("RENAMED_KEY")).unwrap();
    store.save().unwrap();

    let (router, _) = build_app(&vault_path_str);
    let token = get_token(&router, "testpass1234").await;

    let response = send(
        &router,
        authed_request(
            "PUT",
            "/api/apps/backend",
            &token,
            Some(r#"{"name":"api-service","description":"new desc","app_path":"/new/path"}"#),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["app"], "api-service");

    let response = send(&router, authed_request("GET", "/api/apps", &token, None)).await;
    let json = body_json(response).await;
    let apps = json["apps"].as_array().unwrap();
    assert_eq!(apps.len(), 1);
    assert_eq!(apps[0]["name"], "api-service");
    assert_eq!(apps[0]["description"], "new desc");
    assert_eq!(apps[0]["app_path"], "/new/path");

    let response = send(
        &router,
        authed_request("GET", "/api/apps/api-service/secrets", &token, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    assert_eq!(json["secrets"][0]["alias"], "api");
    assert_eq!(json["secrets"][0]["injected_as"], "RENAMED_KEY");

    let response = send(
        &router,
        authed_request("GET", "/api/apps/backend/secrets", &token, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn delete_app_success() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("del-app.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();

    let mut store = VaultStore::create(&vault_path_str, "testpass1234", Some(fast_kdf())).unwrap();
    store.create_app("myapp", "test app", "").unwrap();
    store.save().unwrap();

    let (router, _) = build_app(&vault_path_str);
    let token = get_token(&router, "testpass1234").await;

    let response = send(
        &router,
        authed_request("DELETE", "/api/apps/myapp", &token, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["deleted"], true);

    let response = send(&router, authed_request("GET", "/api/apps", &token, None)).await;
    assert!(body_json(response).await["apps"]
        .as_array()
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn delete_app_not_found() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("del-app-nf.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    let (router, state) = build_app(&vault_path_str);
    let token = login_and_get_token(&router, &state, "testpass1234").await;

    let response = send(
        &router,
        authed_request("DELETE", "/api/apps/ghost", &token, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn get_app_secrets_success() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("get-app-sec.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();

    let mut store = VaultStore::create(&vault_path_str, "testpass1234", Some(fast_kdf())).unwrap();
    store
        .set("db-url", "DATABASE_URL", "postgres://x", "", &[])
        .unwrap();
    store.create_app("myapp", "", "").unwrap();
    store.assign("myapp", "db-url", None).unwrap();
    store.save().unwrap();

    let (router, _) = build_app(&vault_path_str);
    let token = get_token(&router, "testpass1234").await;

    let response = send(
        &router,
        authed_request("GET", "/api/apps/myapp/secrets", &token, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    assert_eq!(json["app"], "myapp");
    let secrets = json["secrets"].as_array().unwrap();
    assert_eq!(secrets.len(), 1);
    assert_eq!(secrets[0]["alias"], "db-url");
    assert_eq!(secrets[0]["key"], "DATABASE_URL");
}

#[tokio::test]
async fn get_app_secrets_not_found() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("app-sec-nf.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    let (router, state) = build_app(&vault_path_str);
    let token = login_and_get_token(&router, &state, "testpass1234").await;

    let response = send(
        &router,
        authed_request("GET", "/api/apps/nonexistent/secrets", &token, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn update_app_secrets_success() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("upd-app-sec.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();

    let mut store = VaultStore::create(&vault_path_str, "testpass1234", Some(fast_kdf())).unwrap();
    store
        .set("db-url", "DATABASE_URL", "postgres://x", "", &[])
        .unwrap();
    store.create_app("myapp", "", "").unwrap();
    store.save().unwrap();

    let (router, _) = build_app(&vault_path_str);
    let token = get_token(&router, "testpass1234").await;

    let payload = r#"{"secrets":["db-url"],"overrides":{}}"#;
    let response = send(
        &router,
        authed_request("PUT", "/api/apps/myapp/secrets", &token, Some(payload)),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["status"], "updated");

    let response = send(
        &router,
        authed_request("GET", "/api/apps/myapp/secrets", &token, None),
    )
    .await;
    let json = body_json(response).await;
    assert_eq!(json["secrets"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn update_app_secrets_rejects_nonexistent_secret() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("app-sec-bad.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    let (router, state) = build_app(&vault_path_str);
    let token = login_and_get_token(&router, &state, "testpass1234").await;

    let payload = r#"{"secrets":["no-such-secret"],"overrides":{}}"#;
    let response = send(
        &router,
        authed_request("PUT", "/api/apps/testapp/secrets", &token, Some(payload)),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    // The failed assignment must not be persisted or cached.
    let response = send(
        &router,
        authed_request("GET", "/api/apps/testapp/secrets", &token, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn reorder_app_secrets_updates_binding_order() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("reorder-app-secrets.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();

    let mut store = VaultStore::create(&vault_path_str, "testpass1234", Some(fast_kdf())).unwrap();
    store.set("first", "FIRST_KEY", "first", "", &[]).unwrap();
    store
        .set("second", "SECOND_KEY", "second", "", &[])
        .unwrap();
    store.create_app("myapp", "", "").unwrap();
    store.assign("myapp", "first", None).unwrap();
    store.assign("myapp", "second", None).unwrap();
    store.save().unwrap();

    let (router, _) = build_app(&vault_path_str);
    let token = get_token(&router, "testpass1234").await;

    let response = send(
        &router,
        authed_request(
            "PUT",
            "/api/apps/myapp/secrets/order",
            &token,
            Some(r#"{"secrets":["second","first"]}"#),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let response = send(
        &router,
        authed_request("GET", "/api/apps/myapp/secrets", &token, None),
    )
    .await;
    let json = body_json(response).await;
    let secrets = json["secrets"].as_array().unwrap();
    assert_eq!(secrets[0]["alias"], "second");
    assert_eq!(secrets[1]["alias"], "first");
}

#[tokio::test]
async fn unassign_secret_success() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("unassign-ok.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();

    let mut store = VaultStore::create(&vault_path_str, "testpass1234", Some(fast_kdf())).unwrap();
    store
        .set("db-url", "DATABASE_URL", "postgres://x", "", &[])
        .unwrap();
    store.create_app("myapp", "", "").unwrap();
    store.assign("myapp", "db-url", None).unwrap();
    store.save().unwrap();

    let (router, _) = build_app(&vault_path_str);
    let token = get_token(&router, "testpass1234").await;

    let response = send(
        &router,
        authed_request("DELETE", "/api/apps/myapp/secrets/db-url", &token, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["unassigned"], true);
}

#[tokio::test]
async fn unassign_secret_app_not_found() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("unassign-nf.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    let (router, state) = build_app(&vault_path_str);
    let token = login_and_get_token(&router, &state, "testpass1234").await;

    let response = send(
        &router,
        authed_request("DELETE", "/api/apps/ghost/secrets/something", &token, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}
