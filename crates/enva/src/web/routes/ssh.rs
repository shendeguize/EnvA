//! SSH host management, remote vault preview/diff and merge endpoints.
//!
//! Remote transfers never run while the session lock is held: handlers copy the
//! few values they need, do the network work, and only then take the write lock.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;

use crate::ssh_config::SshHostConfig;
use crate::sync::{SshAuthOptions, SyncError};
use crate::vault::{ConflictResolution, DiffStatus, MergeTarget, VaultDiff, VaultStore};
use crate::web::error::ApiError;
use crate::web::json::{
    RemoteActionInput, RemotePreviewInput, SelectiveRemoteActionInput, SshHostInput, SyncMergeInput,
};
use crate::web::state::{AppState, RemoteSyncExecutor};
use crate::{paths, ssh_hosts};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SshHostOrigin {
    Config,
    Managed,
}

#[derive(Debug, Clone)]
struct ResolvedSshHost {
    host: SshHostConfig,
    origin: SshHostOrigin,
}

fn load_available_ssh_hosts(
    state: &AppState,
    force_refresh: bool,
) -> Result<Vec<ResolvedSshHost>, ApiError> {
    let config_hosts = state.load_config_ssh_hosts(force_refresh)?;
    let managed_hosts = state.load_managed_ssh_hosts()?;

    let mut merged = BTreeMap::new();
    for host in config_hosts {
        merged.insert(
            host.alias.clone(),
            ResolvedSshHost {
                host,
                origin: SshHostOrigin::Config,
            },
        );
    }
    for host in managed_hosts {
        merged.insert(
            host.alias.clone(),
            ResolvedSshHost {
                host,
                origin: SshHostOrigin::Managed,
            },
        );
    }
    Ok(merged.into_values().collect())
}

fn find_available_ssh_host(
    state: &AppState,
    force_refresh: bool,
    alias: &str,
) -> Result<ResolvedSshHost, ApiError> {
    load_available_ssh_hosts(state, force_refresh)?
        .into_iter()
        .find(|candidate| candidate.host.alias == alias)
        .ok_or_else(|| ApiError::not_found(format!("SSH host not found: {alias}")))
}

fn ssh_host_remote_spec(
    host: &SshHostConfig,
    remote_path: &str,
    ssh_password: Option<&str>,
) -> Result<(String, SshAuthOptions), ApiError> {
    let trimmed = remote_path.trim();
    if trimmed.is_empty() {
        return Err(ApiError::bad_request("Remote path must not be empty"));
    }

    Ok((
        format!("{}@{}:{trimmed}", host.user, host.hostname),
        SshAuthOptions {
            password: ssh_password
                .filter(|_| host.identity_file.is_none())
                .map(str::to_owned),
            key_path: host.identity_file.clone(),
            passphrase: None,
        },
    ))
}

fn ssh_host_response(host: &ResolvedSshHost) -> serde_json::Value {
    serde_json::json!({
        "alias": host.host.alias,
        "hostname": host.host.hostname,
        "user": host.host.user,
        "port": host.host.port,
        "identity_file": host.host.identity_file,
        "auth_source": if host.host.identity_file.is_some() { "identity_file" } else { "ssh_agent" },
        "source": if host.origin == SshHostOrigin::Managed { "web" } else { "ssh_config" },
        "editable": host.origin == SshHostOrigin::Managed
    })
}

fn normalize_ssh_host_input(body: SshHostInput) -> Result<SshHostConfig, ApiError> {
    let SshHostInput {
        alias,
        hostname,
        user,
        port,
        identity_file,
    } = body;
    let alias = alias.trim();
    let hostname = hostname.trim();
    let user = user.trim();
    if alias.is_empty() || hostname.is_empty() || user.is_empty() {
        return Err(ApiError::bad_request(
            "alias, hostname, and user are required",
        ));
    }
    if port == 0 {
        return Err(ApiError::bad_request("port must be greater than 0"));
    }

    let identity_file = identity_file
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| {
            paths::resolve_named_path(value, "ssh key")
                .map_err(|error| ApiError::bad_request(error.to_string()))
        })
        .transpose()?;

    Ok(SshHostConfig {
        alias: alias.to_string(),
        hostname: hostname.to_string(),
        user: user.to_string(),
        port,
        identity_file,
    })
}

fn normalized_selection(values: &[String]) -> HashSet<String> {
    values
        .iter()
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .collect()
}

fn resolution(target: MergeTarget, keep_other: bool) -> ConflictResolution {
    if keep_other {
        ConflictResolution::KeepRemote { target }
    } else {
        ConflictResolution::KeepLocal { target }
    }
}

/// Build the automatic resolutions for modified secrets and apps: `keep_other`
/// selects the "other" vault in the diff.
fn build_merge_resolutions(diff: &VaultDiff, keep_other: bool) -> Vec<ConflictResolution> {
    let secret_resolutions = diff
        .secrets
        .iter()
        .filter(|item| item.status == DiffStatus::Modified)
        .map(|item| resolution(MergeTarget::secret(item.alias.clone()), keep_other));
    let app_resolutions = diff
        .apps
        .iter()
        .filter(|item| item.status == DiffStatus::Modified)
        .map(|item| resolution(MergeTarget::app(item.name.clone()), keep_other));
    secret_resolutions.chain(app_resolutions).collect()
}

fn build_preview_payload(store: &VaultStore, reveal: bool) -> Result<serde_json::Value, ApiError> {
    let metadata = store.list_all_metadata()?;

    let mut secrets = Vec::with_capacity(metadata.secrets.len());
    for secret in metadata.secrets {
        let mut payload = serde_json::json!({
            "id": secret.id,
            "alias": secret.alias,
            "key": secret.key,
            "description": secret.description,
            "tags": secret.tags,
            "apps": secret.apps,
            "updated_at": secret.updated_at,
        });
        if reveal {
            payload["value"] = serde_json::Value::String(store.get(&secret.alias)?);
        }
        secrets.push(payload);
    }

    let apps: Vec<_> = metadata
        .apps
        .into_iter()
        .map(|app| {
            serde_json::json!({
                "id": app.id,
                "name": app.name,
                "description": app.description,
                "app_path": app.app_path,
                "secret_count": app.secret_count,
            })
        })
        .collect();
    let bindings: Vec<_> = metadata
        .bindings
        .into_iter()
        .map(|binding| {
            serde_json::json!({
                "app_name": binding.app_name,
                "secret_id": binding.secret_id,
                "alias": binding.alias,
                "key": binding.key,
                "injected_as": binding.injected_as,
            })
        })
        .collect();

    Ok(serde_json::json!({
        "secrets": secrets,
        "apps": apps,
        "bindings": bindings,
    }))
}

async fn download_remote_vault(
    executor: Arc<dyn RemoteSyncExecutor>,
    remote_spec: String,
    port: u16,
    auth: SshAuthOptions,
) -> Result<Vec<u8>, ApiError> {
    executor
        .download_vault_bytes(&remote_spec, port, auth)
        .await
        .map_err(ApiError::from)
}

async fn load_remote_store(bytes: Vec<u8>, password: String) -> Result<VaultStore, ApiError> {
    tokio::task::spawn_blocking(move || VaultStore::load_from_bytes(&bytes, &password))
        .await
        .map_err(|error| ApiError::from_join("Remote vault load", error))?
        .map_err(ApiError::from)
}

pub(super) async fn list_ssh_hosts(
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let hosts = load_available_ssh_hosts(&state, false)?;
    let payload: Vec<serde_json::Value> = hosts.iter().map(ssh_host_response).collect();
    Ok(Json(serde_json::json!({
        "config_path": state.ssh_config_path(),
        "managed_path": state.managed_ssh_hosts_path(),
        "hosts": payload,
    })))
}

pub(super) async fn refresh_ssh_hosts(
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let hosts = load_available_ssh_hosts(&state, true)?;
    let payload: Vec<serde_json::Value> = hosts.iter().map(ssh_host_response).collect();
    Ok(Json(serde_json::json!({
        "config_path": state.ssh_config_path(),
        "managed_path": state.managed_ssh_hosts_path(),
        "hosts": payload,
        "refreshed": true,
    })))
}

pub(super) async fn create_ssh_host(
    State(state): State<Arc<AppState>>,
    Json(body): Json<SshHostInput>,
) -> Result<impl IntoResponse, ApiError> {
    let host = normalize_ssh_host_input(body)?;
    let config_hosts = state.load_config_ssh_hosts(false)?;
    if config_hosts
        .iter()
        .any(|candidate| candidate.alias == host.alias)
    {
        return Err(ApiError::conflict(format!(
            "SSH host alias already exists in ssh config: {}",
            host.alias
        )));
    }

    let mut managed_hosts = state.load_managed_ssh_hosts()?;
    if managed_hosts
        .iter()
        .any(|candidate| candidate.alias == host.alias)
    {
        return Err(ApiError::conflict(format!(
            "SSH host alias already exists: {}",
            host.alias
        )));
    }

    managed_hosts.push(host.clone());
    ssh_hosts::save_managed_hosts(&state.managed_ssh_hosts_path(), &managed_hosts)?;

    Ok((
        StatusCode::CREATED,
        Json(serde_json::json!({
            "created": true,
            "host": ssh_host_response(&ResolvedSshHost {
                host,
                origin: SshHostOrigin::Managed,
            }),
        })),
    ))
}

pub(super) async fn update_ssh_host(
    State(state): State<Arc<AppState>>,
    Path(alias): Path<String>,
    Json(body): Json<SshHostInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let updated_host = normalize_ssh_host_input(body)?;
    let config_hosts = state.load_config_ssh_hosts(false)?;
    if config_hosts
        .iter()
        .any(|candidate| candidate.alias == alias)
    {
        return Err(ApiError::forbidden(format!(
            "SSH host '{alias}' comes from ssh config and is read-only"
        )));
    }

    let mut managed_hosts = state.load_managed_ssh_hosts()?;
    let existing_index = managed_hosts
        .iter()
        .position(|candidate| candidate.alias == alias)
        .ok_or_else(|| ApiError::not_found(format!("SSH host not found: {alias}")))?;

    if updated_host.alias != alias
        && (config_hosts
            .iter()
            .any(|candidate| candidate.alias == updated_host.alias)
            || managed_hosts.iter().enumerate().any(|(index, candidate)| {
                index != existing_index && candidate.alias == updated_host.alias
            }))
    {
        return Err(ApiError::conflict(format!(
            "SSH host alias already exists: {}",
            updated_host.alias
        )));
    }

    managed_hosts[existing_index] = updated_host.clone();
    ssh_hosts::save_managed_hosts(&state.managed_ssh_hosts_path(), &managed_hosts)?;

    Ok(Json(serde_json::json!({
        "updated": true,
        "previous_alias": alias,
        "host": ssh_host_response(&ResolvedSshHost {
            host: updated_host,
            origin: SshHostOrigin::Managed,
        }),
    })))
}

pub(super) async fn delete_ssh_host(
    State(state): State<Arc<AppState>>,
    Path(alias): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let config_hosts = state.load_config_ssh_hosts(false)?;
    if config_hosts
        .iter()
        .any(|candidate| candidate.alias == alias)
    {
        return Err(ApiError::forbidden(format!(
            "SSH host '{alias}' comes from ssh config and is read-only"
        )));
    }

    let mut managed_hosts = state.load_managed_ssh_hosts()?;
    let original_len = managed_hosts.len();
    managed_hosts.retain(|candidate| candidate.alias != alias);
    if managed_hosts.len() == original_len {
        return Err(ApiError::not_found(format!("SSH host not found: {alias}")));
    }

    ssh_hosts::save_managed_hosts(&state.managed_ssh_hosts_path(), &managed_hosts)?;
    Ok(Json(serde_json::json!({
        "deleted": true,
        "alias": alias,
    })))
}

pub(super) async fn remote_preview(
    State(state): State<Arc<AppState>>,
    Json(body): Json<RemotePreviewInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    if body.remote_password.trim().is_empty() {
        return Err(ApiError::bad_request("Remote password must not be empty"));
    }

    let host = find_available_ssh_host(&state, false, &body.host_alias)?;
    let (remote_spec, auth) = ssh_host_remote_spec(
        &host.host,
        &body.remote_path,
        Some(body.remote_password.as_str()),
    )?;
    let remote_spec_for_response = remote_spec.clone();
    let port = host.host.port;
    let bytes = download_remote_vault(state.remote_sync(), remote_spec, port, auth).await?;
    let remote_store = load_remote_store(bytes, body.remote_password).await?;
    let payload = build_preview_payload(&remote_store, body.reveal)?;
    Ok(Json(serde_json::json!({
        "host_alias": body.host_alias,
        "remote_spec": remote_spec_for_response,
        "reveal": body.reveal,
        "secrets": payload["secrets"].clone(),
        "apps": payload["apps"].clone(),
        "bindings": payload["bindings"].clone(),
    })))
}

pub(super) async fn sync_preview(
    State(state): State<Arc<AppState>>,
    Json(body): Json<RemoteActionInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let host = find_available_ssh_host(&state, false, &body.host_alias)?;
    let (remote_spec, auth) = ssh_host_remote_spec(&host.host, &body.remote_path, None)?;
    let port = host.host.port;
    let bytes = download_remote_vault(state.remote_sync(), remote_spec, port, auth).await?;

    let password = state
        .read(|session| Ok(session.password().to_string()))
        .await?;
    let remote_store = load_remote_store(bytes, password).await?;
    let diff = state
        .read(move |session| {
            let diff = session.store.diff(&remote_store);
            Ok(serde_json::to_value(diff)?)
        })
        .await?;
    Ok(Json(diff))
}

pub(super) async fn sync_merge(
    State(state): State<Arc<AppState>>,
    Json(body): Json<SyncMergeInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let host = find_available_ssh_host(&state, false, &body.host_alias)?;
    let (remote_spec, auth) = ssh_host_remote_spec(&host.host, &body.remote_path, None)?;
    let port = host.host.port;
    let bytes = download_remote_vault(state.remote_sync(), remote_spec, port, auth).await?;

    let password = state
        .read(|session| Ok(session.password().to_string()))
        .await?;
    let remote_store = load_remote_store(bytes, password).await?;
    let resolutions = body.resolutions;
    state
        .write(move |session| {
            session
                .store
                .merge_from(&remote_store, &resolutions, None, None)
                .map_err(ApiError::from)
        })
        .await?;

    Ok(Json(serde_json::json!({
        "merged": true,
        "host_alias": body.host_alias,
    })))
}

pub(super) async fn selective_sync_from_ssh_host(
    State(state): State<Arc<AppState>>,
    Json(body): Json<SelectiveRemoteActionInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let selected_secrets = normalized_selection(&body.selected_secrets);
    let selected_apps = normalized_selection(&body.selected_apps);
    if selected_secrets.is_empty() && selected_apps.is_empty() {
        return Err(ApiError::bad_request(
            "Select at least one secret or application",
        ));
    }

    let host = find_available_ssh_host(&state, false, &body.host_alias)?;
    let (remote_spec, auth) = ssh_host_remote_spec(&host.host, &body.remote_path, None)?;
    let port = host.host.port;
    let bytes = download_remote_vault(state.remote_sync(), remote_spec, port, auth).await?;

    let password = state
        .read(|session| Ok(session.password().to_string()))
        .await?;
    let remote_store = load_remote_store(bytes, password).await?;
    let include_bindings = body.include_bindings;
    let (secret_count, app_count, binding_count) = state
        .write(move |session| {
            let remote_subset =
                remote_store.clone_selected(&selected_secrets, &selected_apps, include_bindings)?;
            let diff = session.store.diff(&remote_subset);
            let resolutions = build_merge_resolutions(&diff, true);
            session
                .store
                .merge_from(&remote_subset, &resolutions, None, None)?;
            let metadata = remote_subset.list_all_metadata()?;
            Ok((
                metadata.secrets.len(),
                metadata.apps.len(),
                metadata.bindings.len(),
            ))
        })
        .await?;

    Ok(Json(serde_json::json!({
        "synced": true,
        "host_alias": body.host_alias,
        "selected_secret_count": secret_count,
        "selected_app_count": app_count,
        "selected_binding_count": binding_count,
        "include_bindings": include_bindings,
    })))
}

pub(super) async fn selective_deploy_to_ssh_host(
    State(state): State<Arc<AppState>>,
    Json(body): Json<SelectiveRemoteActionInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let selected_secrets = normalized_selection(&body.selected_secrets);
    let selected_apps = normalized_selection(&body.selected_apps);
    if selected_secrets.is_empty() && selected_apps.is_empty() {
        return Err(ApiError::bad_request(
            "Select at least one secret or application",
        ));
    }
    let include_bindings = body.include_bindings;

    let local_subset = state
        .read(move |session| {
            session
                .store
                .clone_selected(&selected_secrets, &selected_apps, include_bindings)
                .map_err(ApiError::from)
        })
        .await?;
    let password = state
        .read(|session| Ok(session.password().to_string()))
        .await?;

    let host = find_available_ssh_host(&state, false, &body.host_alias)?;
    let (remote_spec, auth) = ssh_host_remote_spec(&host.host, &body.remote_path, None)?;
    let port = host.host.port;
    let executor = state.remote_sync();
    let download = executor
        .download_vault_bytes(&remote_spec, port, auth.clone())
        .await;

    let mut final_store = match download {
        Ok(bytes) => {
            let mut remote_store = load_remote_store(bytes, password).await?;
            let diff = remote_store.diff(&local_subset);
            let resolutions = build_merge_resolutions(&diff, true);
            remote_store
                .merge_from(&local_subset, &resolutions, None, None)
                .map_err(ApiError::from)?;
            remote_store
        }
        Err(SyncError::RemoteVaultNotFound(_)) => local_subset,
        Err(other) => return Err(ApiError::from(other)),
    };

    let final_bytes = final_store.export_bytes().map_err(ApiError::from)?;
    let metadata = final_store.list_all_metadata().map_err(ApiError::from)?;

    let executor = state.remote_sync();
    executor
        .upload_vault_bytes(&remote_spec, port, true, auth, final_bytes)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(serde_json::json!({
        "deployed": true,
        "host_alias": body.host_alias,
        "remote_spec": remote_spec,
        "selected_secret_count": metadata.secrets.len(),
        "selected_app_count": metadata.apps.len(),
        "selected_binding_count": metadata.bindings.len(),
        "include_bindings": include_bindings,
    })))
}

pub(super) async fn deploy_vault_to_ssh_host(
    State(state): State<Arc<AppState>>,
    Json(body): Json<RemoteActionInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let (vault_path, password) = state
        .read(|session| Ok((session.vault_path.clone(), session.password().to_string())))
        .await?;
    let host = find_available_ssh_host(&state, false, &body.host_alias)?;
    let (remote_spec, auth) = ssh_host_remote_spec(&host.host, &body.remote_path, None)?;
    let port = host.host.port;
    let overwrite = body.overwrite;
    let executor = state.remote_sync();
    executor
        .deploy(&vault_path, &password, &remote_spec, port, overwrite, auth)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(serde_json::json!({
        "deployed": true,
        "host_alias": body.host_alias,
        "remote_spec": remote_spec,
        "overwrite": overwrite,
    })))
}

pub(super) async fn sync_vault_from_ssh_host(
    State(state): State<Arc<AppState>>,
    Json(body): Json<RemoteActionInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let (vault_path, password) = state
        .read(|session| Ok((session.vault_path.clone(), session.password().to_string())))
        .await?;
    let host = find_available_ssh_host(&state, false, &body.host_alias)?;
    let (remote_spec, auth) = ssh_host_remote_spec(&host.host, &body.remote_path, None)?;
    let port = host.host.port;
    let overwrite = body.overwrite;
    let _mutation = state.lock_mutations().await;
    let executor = state.remote_sync();
    executor
        .sync_from(&vault_path, &password, &remote_spec, port, overwrite, auth)
        .await
        .map_err(ApiError::from)?;

    // The local vault file was replaced: refresh the cached session right away.
    state.reload_session().await?;

    Ok(Json(serde_json::json!({
        "synced": true,
        "host_alias": body.host_alias,
        "remote_spec": remote_spec,
        "overwrite": overwrite,
    })))
}
