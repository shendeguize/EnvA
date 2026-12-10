//! JSON request and response bodies for the web API.
//!
//! Keeping the wire types in one module makes the API surface easy to audit and
//! keeps the route modules focused on handler logic.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::vault::ConflictResolution;

#[derive(Serialize)]
pub struct VersionResponse {
    pub version: String,
}

#[derive(Serialize)]
pub struct PathResponse {
    pub resolved_path: String,
}

#[derive(Deserialize)]
pub struct LoginRequest {
    pub password: String,
    #[serde(default)]
    pub vault_path: String,
}

#[derive(Deserialize)]
pub struct InitRequest {
    pub password: String,
    #[serde(default)]
    pub vault_path: String,
}

#[derive(Serialize)]
pub struct LoginResponse {
    pub token: String,
    pub expires_in: u64,
    pub vault_path: String,
}

#[derive(Serialize)]
pub struct SessionSettingsResponse {
    pub vault_path: String,
    pub relogin_required: bool,
}

#[derive(Deserialize)]
pub struct SessionSettingsRequest {
    pub vault_path: String,
}

#[derive(Deserialize)]
pub struct ResolvePathRequest {
    pub kind: String,
    pub path: String,
}

#[derive(Deserialize)]
pub struct UpdateApplyRequest {
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub force: bool,
}

#[derive(Serialize)]
pub struct UpdateApplyResponse {
    pub updated_version: String,
    pub restart_required: bool,
    pub message: String,
}

#[derive(Deserialize)]
pub struct RemoteActionInput {
    pub host_alias: String,
    pub remote_path: String,
    #[serde(default)]
    pub overwrite: bool,
}

#[derive(Deserialize)]
pub struct RemotePreviewInput {
    pub host_alias: String,
    pub remote_path: String,
    pub remote_password: String,
    #[serde(default)]
    pub reveal: bool,
}

#[derive(Deserialize)]
pub struct SyncMergeInput {
    pub host_alias: String,
    pub remote_path: String,
    pub resolutions: Vec<ConflictResolution>,
}

#[derive(Deserialize)]
pub struct SelectiveRemoteActionInput {
    pub host_alias: String,
    pub remote_path: String,
    #[serde(default)]
    pub selected_secrets: Vec<String>,
    #[serde(default)]
    pub selected_apps: Vec<String>,
    #[serde(default)]
    pub include_bindings: bool,
}

#[derive(Deserialize)]
pub struct SshHostInput {
    pub alias: String,
    pub hostname: String,
    pub user: String,
    #[serde(default = "default_ssh_port")]
    pub port: u16,
    #[serde(default)]
    pub identity_file: Option<String>,
}

pub fn default_ssh_port() -> u16 {
    22
}

#[derive(Deserialize)]
pub struct SecretInput {
    pub key: String,
    pub value: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Deserialize)]
pub struct SecretPatchInput {
    #[serde(default)]
    pub alias: Option<String>,
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default)]
    pub value: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub tags: Option<Vec<String>>,
}

#[derive(Deserialize)]
pub struct AppSecretsInput {
    pub secrets: Vec<String>,
    #[serde(default)]
    pub overrides: BTreeMap<String, String>,
}

#[derive(Deserialize)]
pub struct ReorderSecretsRequest {
    pub secrets: Vec<String>,
}

#[derive(Deserialize)]
pub struct ListQuery {
    pub app: Option<String>,
}

#[derive(Deserialize)]
pub struct ExportQuery {
    pub app: Option<String>,
    pub format: Option<String>,
}

#[derive(Deserialize)]
pub struct ExportRequest {
    pub scope: String,
    #[serde(default)]
    pub aliases: Option<Vec<String>>,
    pub format: String,
}

#[derive(Deserialize)]
pub struct RevealQuery {
    #[serde(default)]
    pub reveal: bool,
}

#[derive(Deserialize)]
pub struct CreateAppInput {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub app_path: String,
}

#[derive(Deserialize)]
pub struct UpdateAppInput {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub app_path: Option<String>,
}
