//! Local-network peer discovery, pairing and vault sync endpoints.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::Json;
use serde::Deserialize;

use crate::lan::{LanService, SyncCommand, SyncResponse};
use crate::vault::VaultStore;

use super::super::error::ApiError;
use super::super::state::AppState;

#[derive(Debug, Deserialize)]
pub(super) struct PairAcceptInput {
    peer_id: String,
    code: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct DeviceNameInput {
    name: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct ManualPeerInput {
    host: String,
    port: u16,
    #[serde(default)]
    name: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct SyncPreviewInput {
    peer_id: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct ConfigApplyInput {
    peer_id: String,
    #[serde(default)]
    apply: bool,
    #[serde(default)]
    push: bool,
}

#[derive(Debug, Deserialize)]
pub(super) struct ConfigPreviewInput {
    peer_id: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct SyncApplyInput {
    peer_id: String,
    #[serde(default)]
    resolutions: Vec<crate::vault::ConflictResolution>,
    #[serde(default)]
    overwrite: bool,
    #[serde(default)]
    push: bool,
}

fn lan(state: &AppState) -> Result<Arc<LanService>, ApiError> {
    state
        .lan()
        .ok_or_else(|| ApiError::bad_request("LAN sync is not available in this build/session"))
}

pub(super) async fn status(
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let service = lan(&state)?;
    Ok(Json(serde_json::to_value(service.status())?))
}

pub(super) async fn peers(
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let service = lan(&state)?;
    Ok(Json(serde_json::json!({
        "status": service.status(),
        "paired": service.peers(),
        "nearby": service.nearby(),
    })))
}

pub(super) async fn pair_start(
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let service = lan(&state)?;
    Ok(Json(serde_json::to_value(service.start_pairing()?)?))
}

pub(super) async fn pair_accept(
    State(state): State<Arc<AppState>>,
    Json(body): Json<PairAcceptInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let service = lan(&state)?;
    let peer = service.accept_pairing(&body.peer_id, &body.code).await?;
    Ok(Json(serde_json::json!({ "peer": peer })))
}

pub(super) async fn rename_device(
    State(state): State<Arc<AppState>>,
    Json(body): Json<DeviceNameInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let service = lan(&state)?;
    let name = service.rename_device(&body.name)?;
    Ok(Json(
        serde_json::json!({ "device_name": name, "status": "updated" }),
    ))
}

pub(super) async fn refresh_discovery(
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let service = lan(&state)?;
    service.refresh_discovery()?;
    Ok(Json(serde_json::json!({ "status": "refreshed" })))
}

pub(super) async fn add_manual(
    State(state): State<Arc<AppState>>,
    Json(body): Json<ManualPeerInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let service = lan(&state)?;
    let name = body.name.as_deref().unwrap_or("manual-peer");
    let peer = service.add_manual(&body.host, body.port, name)?;
    Ok(Json(serde_json::json!({ "peer": peer })))
}

pub(super) async fn unpair(
    State(state): State<Arc<AppState>>,
    Path(peer_id): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let service = lan(&state)?;
    let removed = service.unpair(&peer_id)?;
    Ok(Json(serde_json::json!({ "removed": removed })))
}

pub(super) async fn sync_preview(
    State(state): State<Arc<AppState>>,
    Json(body): Json<SyncPreviewInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let service = lan(&state)?;
    let info = match service
        .sync_with(&body.peer_id, SyncCommand::VaultInfo)
        .await?
    {
        SyncResponse::VaultInfo {
            exists,
            size,
            sha256,
        } => (exists, size, sha256),
        other => {
            return Err(ApiError::bad_request(format!(
                "unexpected response: {other:?}"
            )))
        }
    };
    if !info.0 {
        return Ok(Json(serde_json::json!({
            "exists": false,
            "peer_id": body.peer_id,
            "size": 0,
        })));
    }
    let bytes = match service
        .sync_with(&body.peer_id, SyncCommand::GetVault)
        .await?
    {
        SyncResponse::Vault { bytes, sha256 } => {
            if info.2.as_deref() != Some(sha256.as_str()) {
                return Err(ApiError::conflict(
                    "remote vault changed while reading; preview again",
                ));
            }
            bytes
        }
        other => {
            return Err(ApiError::bad_request(format!(
                "unexpected response: {other:?}"
            )))
        }
    };
    let password = state
        .read(|session| Ok(session.password().to_string()))
        .await?;
    let remote = VaultStore::load_from_bytes(&bytes, &password).map_err(|error| {
        ApiError::bad_request(format!(
            "remote vault could not be decrypted with this vault password; both devices must use the same password: {error}"
        ))
    })?;
    let diff = state
        .read(move |session| Ok(session.store.diff(&remote)))
        .await?;
    Ok(Json(serde_json::json!({
        "exists": true,
        "peer_id": body.peer_id,
        "size": info.1,
        "sha256": info.2,
        "diff": diff,
    })))
}

pub(super) async fn sync_apply(
    State(state): State<Arc<AppState>>,
    Json(body): Json<SyncApplyInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let service = lan(&state)?;
    let info = match service
        .sync_with(&body.peer_id, SyncCommand::VaultInfo)
        .await?
    {
        SyncResponse::VaultInfo {
            exists,
            size,
            sha256,
        } => (exists, size, sha256),
        other => {
            return Err(ApiError::bad_request(format!(
                "unexpected response: {other:?}"
            )))
        }
    };
    if !info.0 {
        return Err(ApiError::bad_request("remote has no vault to sync"));
    }
    let bytes = match service
        .sync_with(&body.peer_id, SyncCommand::GetVault)
        .await?
    {
        SyncResponse::Vault { bytes, sha256 } => {
            if info.2.as_deref() != Some(sha256.as_str()) {
                return Err(ApiError::conflict(
                    "remote vault changed while reading; preview again",
                ));
            }
            bytes
        }
        other => {
            return Err(ApiError::bad_request(format!(
                "unexpected response: {other:?}"
            )))
        }
    };
    let password = state
        .read(|session| Ok(session.password().to_string()))
        .await?;
    let remote = VaultStore::load_from_bytes(&bytes, &password).map_err(|error| {
        ApiError::bad_request(format!(
            "remote vault could not be decrypted with this vault password; both devices must use the same password: {error}"
        ))
    })?;
    let overwrite = body.overwrite;
    let resolutions = body.resolutions;
    state
        .write(move |session| {
            if overwrite {
                session.store = remote;
            } else {
                session
                    .store
                    .merge_from(&remote, &resolutions, None, None)?;
            }
            Ok(())
        })
        .await?;

    let mut pushed = false;
    if body.push {
        let bytes = match state
            .read(|session| Ok(std::fs::read(&session.vault_path)))
            .await?
        {
            Ok(bytes) => bytes,
            Err(error) => return Err(ApiError::internal(format!("read vault: {error}"))),
        };
        service
            .sync_with(
                &body.peer_id,
                SyncCommand::PutVault {
                    expected_sha256: info.2.clone(),
                    bytes,
                },
            )
            .await?;
        pushed = true;
    }
    Ok(Json(serde_json::json!({
        "merged": true,
        "overwritten": body.overwrite,
        "pushed": pushed,
        "peer_id": body.peer_id,
    })))
}

pub(super) async fn config_preview(
    State(state): State<Arc<AppState>>,
    Json(body): Json<ConfigPreviewInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let service = lan(&state)?;
    let remote = match service
        .sync_with(&body.peer_id, SyncCommand::ConfigGet)
        .await?
    {
        SyncResponse::Config(config) => config,
        other => {
            return Err(ApiError::bad_request(format!(
                "unexpected response: {other:?}"
            )))
        }
    };
    let local = service
        .config_snapshot()
        .ok_or_else(|| ApiError::internal("config is unavailable"))?;
    let changes = remote.diff(&local);
    Ok(Json(serde_json::json!({
        "peer_id": body.peer_id,
        "config": remote,
        "changes": changes,
    })))
}

pub(super) async fn config_apply(
    State(state): State<Arc<AppState>>,
    Json(body): Json<ConfigApplyInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let service = lan(&state)?;
    let remote = match service
        .sync_with(&body.peer_id, SyncCommand::ConfigGet)
        .await?
    {
        SyncResponse::Config(config) => config,
        other => {
            return Err(ApiError::bad_request(format!(
                "unexpected response: {other:?}"
            )))
        }
    };
    if body.apply {
        service.apply_config_local(remote)?;
    }
    if body.push {
        let local = service
            .config_snapshot()
            .ok_or_else(|| ApiError::internal("config is unavailable"))?;
        service
            .sync_with(
                &body.peer_id,
                SyncCommand::ConfigPut(crate::lan::PortableConfig::from_config(&local)),
            )
            .await?;
    }
    Ok(Json(serde_json::json!({
        "applied": body.apply,
        "pushed": body.push,
        "peer_id": body.peer_id,
    })))
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default, clippy::await_holding_lock)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn service(dir: &std::path::Path, port: u16) -> Arc<LanService> {
        let mut config = Config::default();
        config.lan.enabled = true;
        config.lan.discovery = false;
        config.lan.port = port;
        let vault = dir.join("vault.json");
        LanService::new(
            config,
            vault.to_string_lossy().into_owned(),
            dir.join("config.yaml"),
        )
        .unwrap()
    }

    fn free_port() -> u16 {
        std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    }

    #[tokio::test]
    async fn status_peers_pairing_and_manual_peers() {
        let _lock = crate::paths::process_lock()
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let dir = tempfile::tempdir().unwrap();
        let old_identity = std::env::var_os("ENVA_LAN_IDENTITY_PATH");
        let old_peers = std::env::var_os("ENVA_LAN_PEERS_PATH");
        std::env::set_var("ENVA_LAN_IDENTITY_PATH", dir.path().join("identity.json"));
        std::env::set_var("ENVA_LAN_PEERS_PATH", dir.path().join("peers.json"));

        let service = service(dir.path(), free_port());
        service.start(false).await.unwrap();
        let state = AppState::new(
            dir.path().join("vault.json").to_string_lossy().into_owned(),
            1800,
        );
        state.set_lan(service);

        let initial_status = status(State(state.clone())).await.unwrap();
        assert_eq!(initial_status.0["running"], true);
        let renamed = rename_device(
            State(state.clone()),
            Json(DeviceNameInput {
                name: "UI device".into(),
            }),
        )
        .await
        .unwrap();
        assert_eq!(renamed.0["device_name"], "UI device");
        let _ = refresh_discovery(State(state.clone())).await.unwrap();
        let status_after = status(State(state.clone())).await.unwrap();
        assert_eq!(status_after.0["device_name"], "UI device");
        let peers = peers(State(state.clone())).await.unwrap();
        assert!(peers.0["paired"].is_array());
        let code = pair_start(State(state.clone())).await.unwrap();
        assert!(code.0["code"].is_string());

        let manual = add_manual(
            State(state.clone()),
            Json(ManualPeerInput {
                host: "127.0.0.1".into(),
                port: 9018,
                name: Some("manual".into()),
            }),
        )
        .await
        .unwrap();
        let id = manual.0["peer"]["id"].as_str().unwrap().to_string();
        let removed = unpair(State(state.clone()), Path(id)).await.unwrap();
        // Manual discovery entries are not paired records, so unpair is a no-op.
        assert_eq!(removed.0["removed"], false);

        let err = pair_accept(
            State(state.clone()),
            Json(PairAcceptInput {
                peer_id: "missing".into(),
                code: "bad".into(),
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.status, axum::http::StatusCode::BAD_REQUEST);

        if let Some(value) = old_identity {
            std::env::set_var("ENVA_LAN_IDENTITY_PATH", value);
        } else {
            std::env::remove_var("ENVA_LAN_IDENTITY_PATH");
        }
        if let Some(value) = old_peers {
            std::env::set_var("ENVA_LAN_PEERS_PATH", value);
        } else {
            std::env::remove_var("ENVA_LAN_PEERS_PATH");
        }
    }

    #[tokio::test]
    async fn missing_lan_service_returns_clear_error() {
        let state = AppState::new("/tmp/vault.json".into(), 1800);
        let err = status(State(state)).await.unwrap_err();
        assert_eq!(err.status, axum::http::StatusCode::BAD_REQUEST);
    }
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default, clippy::await_holding_lock)]
mod error_tests {
    use super::*;
    use crate::config::Config;

    fn service(dir: &std::path::Path) -> Arc<LanService> {
        let mut config = Config::default();
        config.lan.enabled = false;
        config.lan.discovery = false;
        LanService::new(
            config,
            dir.join("vault.json").to_string_lossy().into_owned(),
            dir.join("config.yaml"),
        )
        .unwrap()
    }

    #[tokio::test]
    async fn sync_and_config_endpoints_reject_unpaired_peers() {
        let _lock = crate::paths::process_lock()
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let dir = tempfile::tempdir().unwrap();
        let old_identity = std::env::var_os("ENVA_LAN_IDENTITY_PATH");
        let old_peers = std::env::var_os("ENVA_LAN_PEERS_PATH");
        std::env::set_var("ENVA_LAN_IDENTITY_PATH", dir.path().join("identity.json"));
        std::env::set_var("ENVA_LAN_PEERS_PATH", dir.path().join("peers.json"));
        let state = AppState::new(
            dir.path().join("vault.json").to_string_lossy().into_owned(),
            1800,
        );
        state.set_lan(service(dir.path()));

        let err = sync_preview(
            State(state.clone()),
            Json(SyncPreviewInput {
                peer_id: "missing".into(),
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.status, axum::http::StatusCode::FORBIDDEN);
        let err = pair_accept(
            State(state.clone()),
            Json(PairAcceptInput {
                peer_id: "missing".into(),
                code: "AAAAAAAAAAAAAAAAAAAAAA==".into(),
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.status, axum::http::StatusCode::BAD_REQUEST);
        let err = sync_apply(
            State(state.clone()),
            Json(SyncApplyInput {
                peer_id: "missing".into(),
                resolutions: Vec::new(),
                overwrite: false,
                push: false,
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.status, axum::http::StatusCode::FORBIDDEN);
        let err = config_preview(
            State(state.clone()),
            Json(ConfigPreviewInput {
                peer_id: "missing".into(),
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.status, axum::http::StatusCode::FORBIDDEN);
        let err = config_apply(
            State(state),
            Json(ConfigApplyInput {
                peer_id: "missing".into(),
                apply: false,
                push: false,
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.status, axum::http::StatusCode::FORBIDDEN);

        if let Some(value) = old_identity {
            std::env::set_var("ENVA_LAN_IDENTITY_PATH", value);
        } else {
            std::env::remove_var("ENVA_LAN_IDENTITY_PATH");
        }
        if let Some(value) = old_peers {
            std::env::set_var("ENVA_LAN_PEERS_PATH", value);
        } else {
            std::env::remove_var("ENVA_LAN_PEERS_PATH");
        }
    }
}
