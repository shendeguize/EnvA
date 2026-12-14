//! Centralized API error type and HTTP status mappings.
//!
//! Every route handler returns [`ApiError`]. Conversions from the domain error
//! types are implemented by explicit variant matching so an error can only map
//! to a single HTTP status and no handler has to hand-write an error envelope.

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;

use crate::lan::LanError;
use crate::ssh_config::SshConfigError;
use crate::ssh_hosts::ManagedSshHostsError;
use crate::sync::SyncError;
use crate::transfer::TransferError;
use crate::update::UpdateError;
use crate::vault::VaultError;

/// API error with a status code and a message rendered as `{"error": "..."}`.
#[derive(Debug)]
pub struct ApiError {
    pub status: StatusCode,
    pub message: String,
}

impl ApiError {
    pub fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }

    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, message)
    }

    pub fn unauthorized(message: impl Into<String>) -> Self {
        Self::new(StatusCode::UNAUTHORIZED, message)
    }

    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::new(StatusCode::FORBIDDEN, message)
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, message)
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, message)
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, message)
    }

    /// Map a failed `spawn_blocking` join, prefixing the operation name.
    pub fn from_join(context: &str, error: tokio::task::JoinError) -> Self {
        Self::internal(format!("{context} task failed: {error}"))
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(serde_json::json!({ "error": self.message })),
        )
            .into_response()
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.status, self.message)
    }
}

impl From<LanError> for ApiError {
    fn from(error: LanError) -> Self {
        let status = match &error {
            LanError::Disabled | LanError::NotRunning => StatusCode::BAD_REQUEST,
            LanError::InvalidAddress(_) | LanError::InvalidPairingCode => StatusCode::BAD_REQUEST,
            LanError::PairingExpired => StatusCode::GONE,
            LanError::PairingRateLimited => StatusCode::TOO_MANY_REQUESTS,
            LanError::NotPaired | LanError::PeerIdentityChanged => StatusCode::FORBIDDEN,
            LanError::ProtocolMismatch { .. } => StatusCode::CONFLICT,
            LanError::Io(_) | LanError::Transport(_) => StatusCode::BAD_GATEWAY,
            LanError::Sync(_) | LanError::Config(_) => StatusCode::UNPROCESSABLE_ENTITY,
            LanError::Json(_) | LanError::Discovery(_) | LanError::KeyStore(_) => {
                StatusCode::INTERNAL_SERVER_ERROR
            }
        };
        Self::new(status, error.to_string())
    }
}

impl From<VaultError> for ApiError {
    fn from(error: VaultError) -> Self {
        let status = match &error {
            VaultError::Auth(_) => StatusCode::UNAUTHORIZED,
            VaultError::Corrupted(_) => StatusCode::UNPROCESSABLE_ENTITY,
            VaultError::AliasNotFound(_) | VaultError::AppNotFound(_) => StatusCode::NOT_FOUND,
            VaultError::AliasExists(_) | VaultError::AppExists(_) => StatusCode::CONFLICT,
            VaultError::InvalidAlias(_) => StatusCode::BAD_REQUEST,
            VaultError::Crypto(_) | VaultError::Io(_) | VaultError::Json(_) => {
                StatusCode::INTERNAL_SERVER_ERROR
            }
        };
        Self::new(status, error.to_string())
    }
}

impl From<SshConfigError> for ApiError {
    fn from(error: SshConfigError) -> Self {
        let status = match &error {
            SshConfigError::EmptyPath | SshConfigError::Resolve { .. } => StatusCode::BAD_REQUEST,
            SshConfigError::Read { source, .. }
                if source.kind() == std::io::ErrorKind::NotFound =>
            {
                StatusCode::NOT_FOUND
            }
            SshConfigError::Read { .. } => StatusCode::INTERNAL_SERVER_ERROR,
        };
        Self::new(status, error.to_string())
    }
}

impl From<ManagedSshHostsError> for ApiError {
    fn from(error: ManagedSshHostsError) -> Self {
        let status = match &error {
            ManagedSshHostsError::EmptyPath | ManagedSshHostsError::Resolve { .. } => {
                StatusCode::BAD_REQUEST
            }
            ManagedSshHostsError::DuplicateAlias { .. } => StatusCode::CONFLICT,
            ManagedSshHostsError::Read { .. }
            | ManagedSshHostsError::Parse { .. }
            | ManagedSshHostsError::Serialize { .. }
            | ManagedSshHostsError::Write { .. } => StatusCode::INTERNAL_SERVER_ERROR,
        };
        Self::new(status, error.to_string())
    }
}

impl From<SyncError> for ApiError {
    fn from(error: SyncError) -> Self {
        let status = match error {
            SyncError::InvalidRemoteTarget(_) => StatusCode::BAD_REQUEST,
            SyncError::RemoteVaultExists(_) | SyncError::LocalVaultExists(_) => {
                StatusCode::CONFLICT
            }
            SyncError::RemoteVaultNotFound(_) => StatusCode::NOT_FOUND,
            SyncError::Vault(_) => StatusCode::UNPROCESSABLE_ENTITY,
            SyncError::Ssh(_) => StatusCode::BAD_GATEWAY,
            SyncError::Io(_) => StatusCode::INTERNAL_SERVER_ERROR,
        };
        Self::new(status, error.to_string())
    }
}

impl From<UpdateError> for ApiError {
    fn from(error: UpdateError) -> Self {
        let status = match error {
            UpdateError::Network { .. } | UpdateError::ApiStatus { .. } => StatusCode::BAD_GATEWAY,
            UpdateError::ReleaseNotFound { .. } => StatusCode::NOT_FOUND,
            UpdateError::UnsupportedPlatform { .. } => StatusCode::UNPROCESSABLE_ENTITY,
            UpdateError::AssetMissing { .. }
            | UpdateError::Verification { .. }
            | UpdateError::DowngradeRequiresForce { .. }
            | UpdateError::PermissionDenied { .. }
            | UpdateError::Io { .. }
            | UpdateError::InvalidPayload { .. } => StatusCode::INTERNAL_SERVER_ERROR,
            #[cfg(target_os = "macos")]
            UpdateError::Signing { .. } => StatusCode::INTERNAL_SERVER_ERROR,
        };
        Self::new(status, error.to_string())
    }
}

impl From<TransferError> for ApiError {
    fn from(error: TransferError) -> Self {
        let status = match &error {
            TransferError::Vault(VaultError::AppNotFound(_))
            | TransferError::Vault(VaultError::AliasNotFound(_))
            | TransferError::MissingExportScope => StatusCode::NOT_FOUND,
            TransferError::Vault(VaultError::Corrupted(_)) => StatusCode::UNPROCESSABLE_ENTITY,
            _ => StatusCode::BAD_REQUEST,
        };
        Self::new(status, error.to_string())
    }
}

impl From<tokio::task::JoinError> for ApiError {
    fn from(error: tokio::task::JoinError) -> Self {
        Self::internal(format!("background task failed: {error}"))
    }
}

impl From<std::io::Error> for ApiError {
    fn from(error: std::io::Error) -> Self {
        Self::internal(format!("I/O error: {error}"))
    }
}

impl From<serde_json::Error> for ApiError {
    fn from(error: serde_json::Error) -> Self {
        Self::internal(format!("JSON error: {error}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vault_error_maps_by_variant() {
        assert_eq!(
            ApiError::from(VaultError::Auth("bad".into())).status,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            ApiError::from(VaultError::Corrupted("bad".into())).status,
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            ApiError::from(VaultError::AliasNotFound("bad".into())).status,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            ApiError::from(VaultError::AppExists("bad".into())).status,
            StatusCode::CONFLICT
        );
        assert_eq!(
            ApiError::from(VaultError::InvalidAlias("bad".into())).status,
            StatusCode::BAD_REQUEST
        );
    }

    #[test]
    fn sync_error_maps_by_variant() {
        assert_eq!(
            ApiError::from(SyncError::InvalidRemoteTarget("x".into())).status,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            ApiError::from(SyncError::LocalVaultExists("x".into())).status,
            StatusCode::CONFLICT
        );
        assert_eq!(
            ApiError::from(SyncError::RemoteVaultNotFound("x".into())).status,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            ApiError::from(SyncError::Ssh("x".into())).status,
            StatusCode::BAD_GATEWAY
        );
    }

    #[test]
    fn transfer_error_maps_by_variant() {
        assert_eq!(
            ApiError::from(TransferError::UnsupportedFormat("x".into())).status,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            ApiError::from(TransferError::MissingExportScope).status,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            ApiError::from(TransferError::Vault(VaultError::AliasNotFound("x".into()))).status,
            StatusCode::NOT_FOUND
        );
    }

    #[test]
    fn api_error_renders_json_error_envelope() {
        let response = ApiError::bad_request("nope").into_response();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }
}
