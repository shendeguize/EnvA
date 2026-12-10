//! Session, authentication, health and vault-path endpoints.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::{ConnectInfo, State};
use axum::Json;

use crate::web::auth::client_id;
use crate::web::error::ApiError;
use crate::web::json::{
    InitRequest, LoginRequest, LoginResponse, PathResponse, ResolvePathRequest,
    SessionSettingsRequest, SessionSettingsResponse, VersionResponse,
};
use crate::web::state::{AppState, FileStamp, Session};
use crate::{paths, vault::VaultStore};

pub(super) async fn get_version() -> Json<VersionResponse> {
    Json(VersionResponse {
        version: format!("v{}", env!("CARGO_PKG_VERSION")),
    })
}

pub(super) async fn resolve_path(
    Json(body): Json<ResolvePathRequest>,
) -> Result<Json<PathResponse>, ApiError> {
    let resolved = match body.kind.as_str() {
        "vault" => paths::resolve_vault_path(&body.path),
        "app" => paths::resolve_app_path(&body.path),
        _ => return Err(ApiError::bad_request("Unsupported path kind")),
    }
    .map_err(|error| ApiError::bad_request(error.to_string()))?;

    Ok(Json(PathResponse {
        resolved_path: resolved,
    }))
}

pub(super) async fn get_session_settings(
    State(state): State<Arc<AppState>>,
) -> Json<SessionSettingsResponse> {
    Json(SessionSettingsResponse {
        vault_path: state.vault_path(),
        relogin_required: false,
    })
}

pub(super) async fn update_session_settings(
    State(state): State<Arc<AppState>>,
    Json(body): Json<SessionSettingsRequest>,
) -> Result<Json<SessionSettingsResponse>, ApiError> {
    let vault_path = paths::resolve_vault_path(&body.vault_path)
        .map_err(|error| ApiError::bad_request(error.to_string()))?;
    let relogin_required = vault_path != state.vault_path();
    if relogin_required {
        state.set_vault_path(vault_path.clone());
        state.clear_session().await;
    }

    Ok(Json(SessionSettingsResponse {
        vault_path,
        relogin_required,
    }))
}

pub(super) async fn login(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Json(body): Json<LoginRequest>,
) -> Result<Json<LoginResponse>, ApiError> {
    let client = client_id(peer);
    if body.password.is_empty() {
        return Err(ApiError::bad_request("Password must not be empty"));
    }

    state.auth().check_rate_limit(&client)?;
    let vault_path = state.resolve_requested_vault_path(&body.vault_path)?;
    let password = body.password;

    // One Argon2id derivation per login; every later request reuses this store.
    let load_path = vault_path.clone();
    let load_password = password.clone();
    let loaded = tokio::task::spawn_blocking(move || VaultStore::load(&load_path, &load_password))
        .await
        .map_err(|error| ApiError::from_join("Vault load", error))?;
    let store = match loaded {
        Ok(store) => store,
        Err(_) => {
            state.auth().record_failure(&client);
            return Err(ApiError::unauthorized("Invalid password"));
        }
    };
    let stamp = FileStamp::read(&vault_path)
        .map_err(|_| ApiError::unauthorized("Vault file is not readable"))?;

    state.set_vault_path(vault_path.clone());
    state
        .set_session(Session::new(vault_path.clone(), password, store, stamp))
        .await;

    let token = state.auth().create_token(&vault_path)?;
    Ok(Json(LoginResponse {
        token,
        expires_in: state.session_timeout_secs(),
        vault_path,
    }))
}

pub(super) async fn init_vault(
    State(state): State<Arc<AppState>>,
    Json(body): Json<InitRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    if body.password.is_empty() {
        return Err(ApiError::bad_request("Password must not be empty"));
    }
    if body.password.len() < 8 {
        return Err(ApiError::bad_request(
            "Password must be at least 8 characters",
        ));
    }
    let vault_path = state.resolve_requested_vault_path(&body.vault_path)?;
    if std::path::Path::new(&vault_path).exists() {
        return Err(ApiError::conflict(
            "Vault already exists. Delete it first or choose a different path.",
        ));
    }

    let create_path = vault_path.clone();
    let create_password = body.password;
    tokio::task::spawn_blocking(move || {
        VaultStore::create(&create_path, &create_password, None).map(|_| ())
    })
    .await
    .map_err(|error| ApiError::from_join("Vault creation", error))?
    .map_err(|error| ApiError::internal(error.to_string()))?;

    state.set_vault_path(vault_path.clone());
    state.clear_session().await;
    Ok(Json(
        serde_json::json!({"status": "created", "vault_path": vault_path}),
    ))
}

pub(super) async fn logout(
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    state.clear_session().await;
    Ok(Json(serde_json::json!({"status": "logged_out"})))
}
