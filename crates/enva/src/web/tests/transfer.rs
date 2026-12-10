//! Export/import endpoint tests.

use axum::http::{header, StatusCode};

use super::helpers::*;
use crate::vault::VaultStore;

fn export_body(scope: &str, aliases: Option<&[&str]>, format: &str) -> String {
    let mut body = serde_json::json!({ "scope": scope, "format": format });
    if let Some(aliases) = aliases {
        body["aliases"] = serde_json::json!(aliases);
    }
    body.to_string()
}

#[tokio::test]
async fn export_secrets_env_resolves_references_in_assignment_order() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("export-app-env-order.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();

    let mut store = VaultStore::create(&vault_path_str, "testpass1234", Some(fast_kdf())).unwrap();
    store
        .set("early-zeta", "ZZZ", "root-value", "", &[])
        .unwrap();
    store
        .set("late-alpha", "AAA", "$ZZZ/suffix", "", &[])
        .unwrap();
    store.create_app("chainapp", "", "").unwrap();
    store.assign("chainapp", "early-zeta", None).unwrap();
    store.assign("chainapp", "late-alpha", None).unwrap();
    store.save().unwrap();

    let (router, _) = build_app(&vault_path_str);
    let token = get_token(&router, "testpass1234").await;

    let response = send(
        &router,
        authed_request(
            "GET",
            "/api/secrets/export?app=chainapp&format=env",
            &token,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers().get(header::CONTENT_TYPE).unwrap(),
        "text/plain; charset=utf-8"
    );
    let exported = body_text(response).await;
    assert_eq!(exported.trim(), "ZZZ=root-value\nAAA=root-value/suffix");
}

#[tokio::test]
async fn export_secrets_supports_enva_json_bundle() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("export-bundle.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();

    let mut store = VaultStore::create(&vault_path_str, "testpass1234", Some(fast_kdf())).unwrap();
    store
        .set("db-url", "DATABASE_URL", "postgres://x", "", &[])
        .unwrap();
    store
        .set("api-key", "API_KEY", "secret-token", "", &[])
        .unwrap();
    store
        .create_app("backend", "Backend", "/srv/backend")
        .unwrap();
    store
        .assign("backend", "db-url", Some("BACKEND_DB"))
        .unwrap();
    store.assign("backend", "api-key", None).unwrap();
    store.save().unwrap();

    let (router, _) = build_app(&vault_path_str);
    let token = get_token(&router, "testpass1234").await;

    let response = send(
        &router,
        authed_request(
            "GET",
            "/api/secrets/export?app=backend&format=enva-json",
            &token,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers().get(header::CONTENT_TYPE).unwrap(),
        "application/json; charset=utf-8"
    );

    let json: serde_json::Value = serde_json::from_str(&body_text(response).await).unwrap();
    assert_eq!(json["schema"], "enva-bundle");
    assert_eq!(json["apps"][0]["name"], "backend");
    let bindings = json["apps"][0]["bindings"].as_array().unwrap();
    assert!(bindings
        .iter()
        .any(|binding| binding["alias"] == "db-url" && binding["injected_as"] == "BACKEND_DB"));
}

#[tokio::test]
async fn import_secrets_accepts_yaml_bundle() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("import-bundle.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    let (router, state) = build_app(&vault_path_str);
    let token = login_and_get_token(&router, &state, "testpass1234").await;

    let yaml = concat!(
        "schema: \"enva-bundle\"\n",
        "version: 1\n",
        "secrets: [{\"alias\":\"db-url\",\"key\":\"DATABASE_URL\",\"value\":\"postgres://bundle\",\"description\":\"\",\"tags\":[]}]\n",
        "apps: [{\"name\":\"backend\",\"description\":\"Backend\",\"app_path\":\"/srv/backend\",\"bindings\":[{\"alias\":\"db-url\",\"injected_as\":\"BACKEND_DB\"}]}]\n"
    );
    let request = authed_import_request(
        "/api/secrets/import",
        &token,
        "bundle.yaml",
        yaml,
        Some("yaml"),
        None,
    );
    let response = send(&router, request).await;
    assert_eq!(response.status(), StatusCode::OK);

    let response = send(
        &router,
        authed_request("GET", "/api/apps/backend/secrets", &token, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    let secrets = json["secrets"].as_array().unwrap();
    assert_eq!(secrets[0]["alias"], "db-url");
    assert_eq!(secrets[0]["injected_as"], "BACKEND_DB");
}

fn seed_export_vault(path: &str) -> VaultStore {
    let mut store = VaultStore::create(path, "testpass1234", Some(fast_kdf())).unwrap();
    store
        .set(
            "db-url",
            "DATABASE_URL",
            "postgres://x",
            "db",
            &["infra".into()],
        )
        .unwrap();
    store
        .set("api-key", "API_KEY", "secret-token", "api", &[])
        .unwrap();
    store
        .create_app("backend", "Backend", "/srv/backend")
        .unwrap();
    store
        .assign("backend", "db-url", Some("BACKEND_DB"))
        .unwrap();
    store.assign("backend", "api-key", None).unwrap();
    store.save().unwrap();
    store
}

#[tokio::test]
async fn post_export_env_selection_uses_app_override_keys() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("post-export-env.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    seed_export_vault(&vault_path_str);

    let (router, _) = build_app(&vault_path_str);
    let token = get_token(&router, "testpass1234").await;

    let response = send(
        &router,
        authed_request(
            "POST",
            "/api/secrets/export",
            &token,
            Some(&export_body("backend", Some(&["db-url"]), "env")),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers().get(header::CONTENT_TYPE).unwrap(),
        "text/plain; charset=utf-8"
    );
    assert_eq!(body_text(response).await, "BACKEND_DB=postgres://x");
}

#[tokio::test]
async fn post_export_json_selection_only_includes_selected_aliases() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("post-export-json.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    seed_export_vault(&vault_path_str);

    let (router, _) = build_app(&vault_path_str);
    let token = get_token(&router, "testpass1234").await;

    let response = send(
        &router,
        authed_request(
            "POST",
            "/api/secrets/export",
            &token,
            Some(&export_body("all", Some(&["api-key"]), "json")),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers().get(header::CONTENT_TYPE).unwrap(),
        "application/json; charset=utf-8"
    );
    let json: serde_json::Value = serde_json::from_str(&body_text(response).await).unwrap();
    assert_eq!(json["API_KEY"], "secret-token");
    assert!(json.get("DATABASE_URL").is_none());
}

#[tokio::test]
async fn post_export_bundle_selection_filters_secrets_and_bindings() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("post-export-bundle.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    seed_export_vault(&vault_path_str);

    let (router, _) = build_app(&vault_path_str);
    let token = get_token(&router, "testpass1234").await;

    let response = send(
        &router,
        authed_request(
            "POST",
            "/api/secrets/export",
            &token,
            Some(&export_body("all", Some(&["db-url"]), "enva-json")),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let json: serde_json::Value = serde_json::from_str(&body_text(response).await).unwrap();
    assert_eq!(json["schema"], "enva-bundle");
    let secrets = json["secrets"].as_array().unwrap();
    assert_eq!(secrets.len(), 1);
    assert_eq!(secrets[0]["alias"], "db-url");
    assert_eq!(secrets[0]["value"], "postgres://x");
    let apps = json["apps"].as_array().unwrap();
    assert_eq!(apps.len(), 1);
    let bindings = apps[0]["bindings"].as_array().unwrap();
    assert_eq!(bindings.len(), 1);
    assert_eq!(bindings[0]["alias"], "db-url");
    assert_eq!(bindings[0]["injected_as"], "BACKEND_DB");
}

#[tokio::test]
async fn post_export_yaml_bundle_has_schema_header() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("post-export-yaml.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    seed_export_vault(&vault_path_str);

    let (router, _) = build_app(&vault_path_str);
    let token = get_token(&router, "testpass1234").await;

    let response = send(
        &router,
        authed_request(
            "POST",
            "/api/secrets/export",
            &token,
            Some(&export_body("backend", None, "yaml")),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers().get(header::CONTENT_TYPE).unwrap(),
        "application/yaml; charset=utf-8"
    );
    let yaml = body_text(response).await;
    assert!(yaml.starts_with("schema: \"enva-bundle\"\n"));
    assert!(yaml.contains("version: 1"));
}

#[tokio::test]
async fn post_export_without_aliases_exports_whole_scope() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("post-export-all.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    seed_export_vault(&vault_path_str);

    let (router, _) = build_app(&vault_path_str);
    let token = get_token(&router, "testpass1234").await;

    let response = send(
        &router,
        authed_request(
            "POST",
            "/api/secrets/export",
            &token,
            Some(&export_body("all", None, "env")),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let env = body_text(response).await;
    assert!(env.contains("API_KEY=secret-token"));
    assert!(env.contains("DATABASE_URL=postgres://x"));
}

#[tokio::test]
async fn post_export_rejects_unknown_alias_and_format() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("post-export-errors.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    seed_export_vault(&vault_path_str);

    let (router, _) = build_app(&vault_path_str);
    let token = get_token(&router, "testpass1234").await;

    let response = send(
        &router,
        authed_request(
            "POST",
            "/api/secrets/export",
            &token,
            Some(&export_body("all", Some(&["ghost"]), "env")),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    let response = send(
        &router,
        authed_request(
            "POST",
            "/api/secrets/export",
            &token,
            Some(&export_body("all", None, "toml")),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    let response = send(
        &router,
        authed_request(
            "POST",
            "/api/secrets/export",
            &token,
            Some(&export_body("ghost-app", None, "env")),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}
