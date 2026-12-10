//! Session, login, init and route-protection tests.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use serde_json::json;
use std::path::{Component, Path, PathBuf};

use super::helpers::*;
use crate::vault::VaultStore;
use crate::web::routes::api_router;
use crate::web::state::AppState;

/// Canonicalizes the longest existing ancestor and appends the remaining
/// components verbatim. This makes comparisons stable across macOS `/var`
/// symlinks and Windows verbatim/8.3 prefixes, while still supporting resolved
/// app paths that do not exist yet.
fn canonicalish(path: &Path) -> PathBuf {
    if let Ok(canonical) = std::fs::canonicalize(path) {
        return canonical;
    }
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => {
            let mut base = canonicalish(parent);
            base.push(name);
            base
        }
        _ => path
            .components()
            .filter(|component| !matches!(component, Component::CurDir))
            .collect(),
    }
}

fn normalize_path(path: &Path) -> PathBuf {
    canonicalish(path)
}

fn assert_same_path(actual: impl AsRef<Path>, expected: impl AsRef<Path>) {
    assert_eq!(
        normalize_path(actual.as_ref()),
        normalize_path(expected.as_ref()),
        "path mismatch: actual={:?} expected={:?}",
        actual.as_ref(),
        expected.as_ref()
    );
}

#[test]
fn app_state_new_constructs_valid_state() {
    let state = AppState::new("/tmp/test.vault.json".to_string(), SESSION_TIMEOUT);
    assert_eq!(state.vault_path(), "/tmp/test.vault.json");
    assert_eq!(state.session_timeout_secs(), SESSION_TIMEOUT);
}

#[test]
fn api_router_builds_without_panic() {
    let state = AppState::new("/tmp/test.vault.json".to_string(), SESSION_TIMEOUT);
    let _router = api_router(state);
}

#[tokio::test]
async fn init_vault_creates_file() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("new.vault.json");
    let (router, state) = build_app(vault_path.to_str().unwrap());

    let request = Request::builder()
        .method("POST")
        .uri("/api/vault/init")
        .header("content-type", "application/json")
        .body(Body::from(r#"{"password":"securepass123"}"#))
        .unwrap();
    let response = send(&router, request).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(vault_path.exists(), "vault file should be created on disk");
    assert!(!state.session_present().await);
}

#[test]
fn init_vault_uses_requested_relative_path() {
    let _lock = current_dir_lock().lock().unwrap_or_else(|e| e.into_inner());
    block_on(async {
        let tmp = tempfile::tempdir().unwrap();
        let _cwd = push_current_dir(tmp.path());
        let fallback = tmp.path().join("fallback.vault.json");
        let (router, state) = build_app(fallback.to_str().unwrap());

        let request = Request::builder()
            .method("POST")
            .uri("/api/vault/init")
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"password":"securepass123","vault_path":"./relative-init.vault.json"}"#,
            ))
            .unwrap();
        let response = send(&router, request).await;
        assert_eq!(response.status(), StatusCode::OK);

        let resolved = tmp.path().join("./relative-init.vault.json");
        assert!(resolved.exists());
        assert_same_path(state.vault_path(), &resolved);
    });
}

#[tokio::test]
async fn init_vault_rejects_empty_password() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("empty.vault.json");
    let (router, _) = build_app(vault_path.to_str().unwrap());

    let request = Request::builder()
        .method("POST")
        .uri("/api/vault/init")
        .header("content-type", "application/json")
        .body(Body::from(r#"{"password":""}"#))
        .unwrap();
    let response = send(&router, request).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert!(!vault_path.exists());
}

#[tokio::test]
async fn init_vault_rejects_short_password() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("short.vault.json");
    let (router, _) = build_app(vault_path.to_str().unwrap());

    let request = Request::builder()
        .method("POST")
        .uri("/api/vault/init")
        .header("content-type", "application/json")
        .body(Body::from(r#"{"password":"abc"}"#))
        .unwrap();
    let response = send(&router, request).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert!(!vault_path.exists());
}

#[tokio::test]
async fn init_vault_rejects_duplicate() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("dup.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();

    VaultStore::create(&vault_path_str, "existingpass1", None).unwrap();
    assert!(vault_path.exists());

    let (router, _) = build_app(&vault_path_str);
    let request = Request::builder()
        .method("POST")
        .uri("/api/vault/init")
        .header("content-type", "application/json")
        .body(Body::from(r#"{"password":"anotherpass1"}"#))
        .unwrap();
    let response = send(&router, request).await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn login_rejects_wrong_password() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("auth.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    VaultStore::create(&vault_path_str, "correctpw", None).unwrap();

    let (router, _) = build_app(&vault_path_str);
    let request = login_request(r#"{"password":"wrongpass"}"#);
    let response = send(&router, request).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn login_rejects_missing_vault() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("nonexistent.vault.json");
    let (router, _) = build_app(vault_path.to_str().unwrap());

    let request = login_request(r#"{"password":"anything"}"#);
    let response = send(&router, request).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn login_accepts_correct_password() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("ok.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    VaultStore::create(&vault_path_str, "correctpw", None).unwrap();

    let (router, state) = build_app(&vault_path_str);
    let request = login_request(r#"{"password":"correctpw"}"#);
    let response = send(&router, request).await;
    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    assert_eq!(json["expires_in"], SESSION_TIMEOUT);
    assert_eq!(json["vault_path"], vault_path_str);
    assert!(json["token"].as_str().is_some());
    assert!(state.session_present().await);
}

#[tokio::test]
async fn login_expires_in_uses_configured_session_timeout() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("timeout.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    VaultStore::create(&vault_path_str, "correctpw", None).unwrap();

    let state = AppState::new(vault_path_str.clone(), 120);
    let router = Router::new().nest("/api", api_router(state.clone()));
    let request = login_request(r#"{"password":"correctpw"}"#);
    let response = send(&router, request).await;
    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    assert_eq!(json["expires_in"], 120);
}

#[test]
fn login_uses_requested_relative_path() {
    let _lock = current_dir_lock().lock().unwrap_or_else(|e| e.into_inner());
    block_on(async {
        let tmp = tempfile::tempdir().unwrap();
        let _cwd = push_current_dir(tmp.path());
        let requested = tmp.path().join("./selected.vault.json");
        let requested_str = requested.to_string_lossy().to_string();
        VaultStore::create(&requested_str, "correctpw", None).unwrap();

        let fallback = tmp.path().join("fallback.vault.json");
        let (router, state) = build_app(fallback.to_str().unwrap());
        let request =
            login_request(r#"{"password":"correctpw","vault_path":"./selected.vault.json"}"#);
        let response = send(&router, request).await;
        assert_eq!(response.status(), StatusCode::OK);

        let json = body_json(response).await;
        assert_same_path(
            json["vault_path"].as_str().expect("vault_path string"),
            &requested,
        );
        assert_same_path(state.vault_path(), &requested);
    });
}

#[tokio::test]
async fn login_rate_limits_after_repeated_failures() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("ratelimit.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    let mut store = VaultStore::create(&vault_path_str, "correctpw", Some(fast_kdf())).unwrap();
    store.save().unwrap();

    let (router, _) = build_app(&vault_path_str);
    for _ in 0..5 {
        let request = login_request(r#"{"password":"wrongpass"}"#);
        let response = send(&router, request).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    let request = login_request(r#"{"password":"correctpw"}"#);
    let response = send(&router, request).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[test]
fn update_session_settings_requires_relogin_after_path_change() {
    let _lock = current_dir_lock().lock().unwrap_or_else(|e| e.into_inner());
    block_on(async {
        let tmp = tempfile::tempdir().unwrap();
        let _cwd = push_current_dir(tmp.path());
        let current = tmp.path().join("current.vault.json");
        let current_str = current.to_string_lossy().to_string();
        let (router, state) = build_app(&current_str);
        let token = login_and_get_token(&router, &state, "testpass1234").await;

        let request = authed_request(
            "PUT",
            "/api/session/settings",
            &token,
            Some(r#"{"vault_path":"./next.vault.json"}"#),
        );
        let response = send(&router, request).await;
        assert_eq!(response.status(), StatusCode::OK);
        let json = body_json(response).await;
        assert_eq!(json["relogin_required"], true);
        assert_same_path(state.vault_path(), tmp.path().join("./next.vault.json"));
        assert!(!state.session_present().await);

        let request = authed_request("GET", "/api/apps", &token, None);
        let response = send(&router, request).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    });
}

#[test]
fn resolve_path_endpoint_resolves_relative_app_path() {
    let _lock = current_dir_lock().lock().unwrap_or_else(|e| e.into_inner());
    block_on(async {
        let tmp = tempfile::tempdir().unwrap();
        let _cwd = push_current_dir(tmp.path());
        let vault_path = tmp.path().join("resolve-endpoint.vault.json");
        let (router, _) = build_app(vault_path.to_str().unwrap());

        let request = Request::builder()
            .method("POST")
            .uri("/api/paths/resolve")
            .header("content-type", "application/json")
            .body(Body::from(r#"{"kind":"app","path":"./bin/tool"}"#))
            .unwrap();
        let response = send(&router, request).await;
        assert_eq!(response.status(), StatusCode::OK);
        let json = body_json(response).await;
        assert_same_path(
            json["resolved_path"]
                .as_str()
                .expect("resolved_path string"),
            tmp.path().join("./bin/tool"),
        );
    });
}

#[tokio::test]
async fn logout_clears_session() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("logout.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    let (router, state) = build_app(&vault_path_str);
    let token = login_and_get_token(&router, &state, "testpass1234").await;
    assert!(state.session_present().await);

    let request = authed_request("POST", "/api/auth/logout", &token, None);
    let response = send(&router, request).await;
    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    assert_eq!(json["status"], "logged_out");
    assert!(!state.session_present().await);

    let request = authed_request("GET", "/api/secrets", &token, None);
    let response = send(&router, request).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn request_without_auth_header_returns_401() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("no-auth.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    VaultStore::create(&vault_path_str, "testpass1234", Some(fast_kdf())).unwrap();
    let (router, _) = build_app(&vault_path_str);

    let request = Request::builder()
        .method("GET")
        .uri("/api/secrets")
        .body(Body::empty())
        .unwrap();
    let response = send(&router, request).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let json = body_json(response).await;
    assert!(json["error"].as_str().unwrap().contains("Authorization"));
}

#[tokio::test]
async fn request_with_invalid_token_returns_401() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("bad-token.vault.json");
    let vault_path_str = vault_path.to_str().unwrap().to_string();
    VaultStore::create(&vault_path_str, "testpass1234", Some(fast_kdf())).unwrap();
    let (router, _) = build_app(&vault_path_str);

    let request = authed_request("GET", "/api/secrets", "not.a.valid.jwt", None);
    let response = send(&router, request).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn public_routes_do_not_require_auth() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("public.vault.json");
    let (router, _) = build_app(vault_path.to_str().unwrap());

    let version = Request::builder()
        .method("GET")
        .uri("/api/version")
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&router, version).await.status(), StatusCode::OK);

    let settings = Request::builder()
        .method("GET")
        .uri("/api/session/settings")
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&router, settings).await.status(), StatusCode::OK);

    let resolve = Request::builder()
        .method("POST")
        .uri("/api/paths/resolve")
        .header("content-type", "application/json")
        .body(Body::from(r#"{"kind":"vault","path":"/tmp/x.vault.json"}"#))
        .unwrap();
    assert_eq!(send(&router, resolve).await.status(), StatusCode::OK);
}

#[tokio::test]
async fn protected_routes_require_auth() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = tmp.path().join("protected.vault.json");
    let (router, _) = build_app(vault_path.to_str().unwrap());

    for (method, uri) in [
        ("GET", "/api/secrets"),
        ("GET", "/api/apps"),
        ("GET", "/api/ssh/hosts"),
        ("GET", "/api/update/check"),
        ("POST", "/api/auth/logout"),
        ("PUT", "/api/session/settings"),
        ("POST", "/api/secrets/export"),
    ] {
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            send(&router, request).await.status(),
            StatusCode::UNAUTHORIZED,
            "{method} {uri} must require auth"
        );
    }
}

#[test]
fn login_response_shape_is_stable() {
    // Compile-time documentation of the login wire shape.
    let response = crate::web::json::LoginResponse {
        token: "t".into(),
        expires_in: 60,
        vault_path: "/tmp/v".into(),
    };
    assert_eq!(
        json!({
            "token": response.token,
            "expires_in": response.expires_in,
            "vault_path": response.vault_path,
        })["expires_in"],
        60
    );
}
