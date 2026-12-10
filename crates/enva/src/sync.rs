//! SSH/SFTP vault transport built on pure-Rust `russh`.
//!
//! Password, private-key, and SSH-agent authentication are supported. Host
//! keys are accepted and logged in the same trust-on-first-use spirit as the
//! previous libssh2 transport; this is a local operator tool, not a bastion.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use russh::client::{self, Handle};
use russh::keys::agent::client::{AgentClient, AgentStream};
use russh::keys::{load_secret_key, PrivateKeyWithHashAlg, PublicKeyOrCertificate};
use russh_sftp::client::SftpSession;
use russh_sftp::protocol::StatusCode;
use thiserror::Error;

use crate::{paths, vault::VaultStore};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const AUTH_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteTarget {
    pub user: String,
    pub host: String,
    pub path: String,
    pub port: u16,
}

impl RemoteTarget {
    /// Parses `user@host:/path` (including Windows drive paths like
    /// `user@host:C:/vault.json`).
    pub fn parse(raw: &str, port: u16) -> Result<Self, SyncError> {
        let trimmed = raw.trim();
        let (user, remainder) = trimmed
            .split_once('@')
            .ok_or_else(|| SyncError::InvalidRemoteTarget(trimmed.to_owned()))?;
        // Split at the first ':' so Windows drive paths (`C:/vault.json`) keep
        // their drive letter.
        let (host, path) = remainder
            .split_once(':')
            .ok_or_else(|| SyncError::InvalidRemoteTarget(trimmed.to_owned()))?;
        if user.trim().is_empty() || host.trim().is_empty() || path.trim().is_empty() {
            return Err(SyncError::InvalidRemoteTarget(trimmed.to_owned()));
        }

        Ok(Self {
            user: user.trim().to_owned(),
            host: host.trim().to_owned(),
            path: path.trim().to_owned(),
            port,
        })
    }
}

#[derive(Debug, Clone, Default)]
pub struct SshAuthOptions {
    pub password: Option<String>,
    pub key_path: Option<String>,
    pub passphrase: Option<String>,
}

#[derive(Debug, Error)]
pub enum SyncError {
    #[error("Invalid remote target '{0}'. Use user@host:/path")]
    InvalidRemoteTarget(String),
    #[error("Remote vault already exists at {0}. Pass --overwrite to replace it.")]
    RemoteVaultExists(String),
    #[error("Remote vault not found at {0}")]
    RemoteVaultNotFound(String),
    #[error("Local vault already exists at {0}. Pass --overwrite to replace it.")]
    LocalVaultExists(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("SSH error: {0}")]
    Ssh(String),
    #[error("Vault validation failed: {0}")]
    Vault(String),
}

impl From<russh::Error> for SyncError {
    fn from(error: russh::Error) -> Self {
        SyncError::Ssh(error.to_string())
    }
}

#[async_trait]
pub trait RemoteVaultTransport: Send + Sync {
    async fn upload_vault(
        &self,
        target: &RemoteTarget,
        contents: &[u8],
        overwrite: bool,
    ) -> Result<(), SyncError>;

    async fn download_vault(&self, target: &RemoteTarget) -> Result<Vec<u8>, SyncError>;
}

struct ClientHandler {
    host: String,
    port: u16,
}

impl client::Handler for ClientHandler {
    type Error = SyncError;

    /// Verifies the server key against `~/.ssh/known_hosts` when an entry
    /// exists. Unknown hosts are accepted with a warning (trust on first use)
    /// because Enva has no non-interactive way to ask; changed keys are always
    /// rejected.
    async fn check_server_key(
        &mut self,
        server_public_key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let public_key = match server_public_key {
            PublicKeyOrCertificate::PublicKey { key, .. } => key.clone(),
            PublicKeyOrCertificate::Certificate(certificate) => {
                russh::keys::PublicKey::new(certificate.public_key().clone(), String::new())
            }
        };
        let Some(known_hosts) = dirs::home_dir().map(|home| home.join(".ssh").join("known_hosts"))
        else {
            tracing::warn!("no home directory; accepting SSH host key without known_hosts check");
            return Ok(true);
        };

        match russh::keys::known_hosts::check_known_hosts_path(
            &self.host,
            self.port,
            &public_key,
            &known_hosts,
        ) {
            Ok(true) => Ok(true),
            Ok(false) => {
                tracing::warn!(
                    host = %self.host,
                    port = self.port,
                    "SSH host key is not in known_hosts; accepting and recording it (trust on first use)"
                );
                if let Err(error) = russh::keys::known_hosts::learn_known_hosts_path(
                    &self.host,
                    self.port,
                    &public_key,
                    &known_hosts,
                ) {
                    tracing::warn!("failed to record SSH host key in known_hosts: {error}");
                }
                Ok(true)
            }
            Err(russh::keys::Error::KeyChanged { line }) => Err(SyncError::Ssh(format!(
                "SSH host key for {}:{} changed (known_hosts line {line}); refusing to connect",
                self.host, self.port
            ))),
            Err(error) => Err(SyncError::Ssh(format!(
                "failed to check known_hosts for {}:{}: {error}",
                self.host, self.port
            ))),
        }
    }
}

struct ConnectedSftp {
    _session: Handle<ClientHandler>,
    sftp: SftpSession,
}

pub struct RusshTransport {
    auth: SshAuthOptions,
}

impl RusshTransport {
    pub fn new(auth: SshAuthOptions) -> Self {
        Self { auth }
    }

    async fn connect(&self, target: &RemoteTarget) -> Result<ConnectedSftp, SyncError> {
        let config = Arc::new(client::Config {
            inactivity_timeout: Some(Duration::from_secs(120)),
            keepalive_interval: Some(Duration::from_secs(30)),
            keepalive_max: 3,
            ..client::Config::default()
        });

        let connect = client::connect(
            config,
            (target.host.as_str(), target.port),
            ClientHandler {
                host: target.host.clone(),
                port: target.port,
            },
        );
        let mut session = tokio::time::timeout(CONNECT_TIMEOUT, connect)
            .await
            .map_err(|_| SyncError::Ssh("timed out connecting to the SSH server".into()))?
            .map_err(|error| SyncError::Ssh(error.to_string()))?;

        let authenticated = if let Some(password) = self.auth.password.as_deref() {
            let auth = session.authenticate_password(&target.user, password);
            tokio::time::timeout(AUTH_TIMEOUT, auth)
                .await
                .map_err(|_| SyncError::Ssh("SSH password authentication timed out".into()))?
                .map_err(|error| SyncError::Ssh(error.to_string()))?
                .success()
        } else if let Some(key_path) = self.auth.key_path.as_deref() {
            let resolved = paths::resolve_named_path(key_path, "ssh key")
                .map_err(|error| SyncError::Ssh(error.to_string()))?;
            let key = load_secret_key(Path::new(&resolved), self.auth.passphrase.as_deref())
                .map_err(|error| SyncError::Ssh(format!("failed to load SSH key: {error}")))?;
            let hash_alg = session
                .best_supported_rsa_hash()
                .await
                .ok()
                .flatten()
                .flatten();
            let auth = session.authenticate_publickey(
                &target.user,
                PrivateKeyWithHashAlg::new(Arc::new(key), hash_alg),
            );
            tokio::time::timeout(AUTH_TIMEOUT, auth)
                .await
                .map_err(|_| SyncError::Ssh("SSH key authentication timed out".into()))?
                .map_err(|error| SyncError::Ssh(error.to_string()))?
                .success()
        } else {
            authenticate_with_agent(&mut session, &target.user).await?
        };

        if !authenticated {
            return Err(SyncError::Ssh("SSH authentication failed".into()));
        }

        let channel = session
            .channel_open_session()
            .await
            .map_err(|error| SyncError::Ssh(error.to_string()))?;
        channel
            .request_subsystem(true, "sftp")
            .await
            .map_err(|error| SyncError::Ssh(error.to_string()))?;
        let sftp = SftpSession::new(channel.into_stream())
            .await
            .map_err(|error| SyncError::Ssh(format!("failed to start SFTP: {error}")))?;
        Ok(ConnectedSftp {
            _session: session,
            sftp,
        })
    }
}

async fn authenticate_with_agent(
    session: &mut Handle<ClientHandler>,
    user: &str,
) -> Result<bool, SyncError> {
    #[cfg(unix)]
    {
        let agent = AgentClient::connect_env()
            .await
            .map_err(agent_connect_error)?;
        try_agent_identities(session, user, agent).await
    }
    #[cfg(windows)]
    {
        match AgentClient::connect_named_pipe("\\\\.\\pipe\\openssh-ssh-agent").await {
            Ok(agent) => try_agent_identities(session, user, agent).await,
            Err(_) => {
                let agent = AgentClient::connect_pageant()
                    .await
                    .map_err(agent_connect_error)?;
                try_agent_identities(session, user, agent).await
            }
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (session, user);
        Err(SyncError::Ssh(
            "SSH agent authentication is unsupported on this platform".into(),
        ))
    }
}

fn agent_connect_error<E: std::fmt::Display>(error: E) -> SyncError {
    SyncError::Ssh(format!(
        "failed to connect to the SSH agent (provide --ssh-password or --ssh-key): {error}"
    ))
}

#[cfg(any(unix, windows))]
async fn try_agent_identities<R: AgentStream + Unpin + Send>(
    session: &mut Handle<ClientHandler>,
    user: &str,
    mut agent: AgentClient<R>,
) -> Result<bool, SyncError> {
    let identities = agent
        .request_identities()
        .await
        .map_err(|error| SyncError::Ssh(format!("SSH agent identity lookup failed: {error}")))?;
    for identity in identities {
        let key = identity.public_key().into_owned();
        match session
            .authenticate_publickey_with(user, key, None, &mut agent)
            .await
        {
            Ok(result) if result.success() => return Ok(true),
            Ok(_) => continue,
            Err(error) => {
                return Err(SyncError::Ssh(format!(
                    "SSH agent authentication failed: {error}"
                )))
            }
        }
    }
    Ok(false)
}

#[async_trait]
impl RemoteVaultTransport for RusshTransport {
    async fn upload_vault(
        &self,
        target: &RemoteTarget,
        contents: &[u8],
        overwrite: bool,
    ) -> Result<(), SyncError> {
        let connected = self.connect(target).await?;
        let sftp = &connected.sftp;
        let resolved = resolve_remote_path(sftp, &target.path).await?;
        let exists = sftp
            .try_exists(resolved.as_str())
            .await
            .map_err(map_sftp_error)?;
        if exists && !overwrite {
            return Err(SyncError::RemoteVaultExists(target.path.clone()));
        }

        ensure_remote_parent_dir(sftp, &resolved).await?;

        let temp_path = remote_temp_path(&resolved);
        sftp.write(temp_path.as_str(), contents)
            .await
            .map_err(map_sftp_error)?;

        let renamed = if overwrite {
            match sftp
                .posix_rename(temp_path.as_str(), resolved.as_str())
                .await
            {
                Ok(true) => true,
                Ok(false) | Err(_) => {
                    let _ = sftp.remove_file(resolved.as_str()).await;
                    match sftp.rename(temp_path.as_str(), resolved.as_str()).await {
                        Ok(()) => true,
                        Err(error) => {
                            let _ = sftp.remove_file(temp_path.as_str()).await;
                            return Err(map_sftp_error(error));
                        }
                    }
                }
            }
        } else {
            match sftp.rename(temp_path.as_str(), resolved.as_str()).await {
                Ok(()) => true,
                Err(error) => {
                    let _ = sftp.remove_file(temp_path.as_str()).await;
                    return Err(map_sftp_error(error));
                }
            }
        };

        if !renamed {
            let _ = sftp.remove_file(temp_path.as_str()).await;
            return Err(SyncError::Ssh(
                "failed to move the uploaded vault into place".into(),
            ));
        }
        Ok(())
    }

    async fn download_vault(&self, target: &RemoteTarget) -> Result<Vec<u8>, SyncError> {
        let connected = self.connect(target).await?;
        let resolved = resolve_remote_path(&connected.sftp, &target.path).await?;
        match connected.sftp.read(resolved.as_str()).await {
            Ok(bytes) => Ok(bytes),
            Err(error) if is_not_found(&error) => {
                Err(SyncError::RemoteVaultNotFound(target.path.clone()))
            }
            Err(error) => Err(map_sftp_error(error)),
        }
    }
}

fn map_sftp_error(error: russh_sftp::client::error::Error) -> SyncError {
    SyncError::Ssh(error.to_string())
}

fn is_not_found(error: &russh_sftp::client::error::Error) -> bool {
    matches!(
        error,
        russh_sftp::client::error::Error::Status(status)
            if status.status_code == StatusCode::NoSuchFile
    )
}

pub async fn upload_remote_vault_with_transport<T: RemoteVaultTransport + ?Sized>(
    transport: &T,
    remote_spec: &str,
    port: u16,
    overwrite: bool,
    contents: &[u8],
) -> Result<(), SyncError> {
    let target = RemoteTarget::parse(remote_spec, port)?;
    transport.upload_vault(&target, contents, overwrite).await
}

pub async fn deploy_vault_with_transport<T: RemoteVaultTransport + ?Sized>(
    transport: &T,
    local_vault_path: &str,
    vault_password: &str,
    remote_spec: &str,
    port: u16,
    overwrite: bool,
) -> Result<(), SyncError> {
    validate_local_vault(local_vault_path, vault_password).await?;
    let target = RemoteTarget::parse(remote_spec, port)?;
    let contents = std::fs::read(local_vault_path)?;
    transport.upload_vault(&target, &contents, overwrite).await
}

pub async fn sync_from_remote_with_transport<T: RemoteVaultTransport + ?Sized>(
    transport: &T,
    local_vault_path: &str,
    vault_password: &str,
    remote_spec: &str,
    port: u16,
    overwrite: bool,
) -> Result<(), SyncError> {
    let target = RemoteTarget::parse(remote_spec, port)?;
    let local_path = Path::new(local_vault_path);
    if local_path.exists() && !overwrite {
        return Err(SyncError::LocalVaultExists(local_vault_path.to_owned()));
    }

    let contents = transport.download_vault(&target).await?;
    if let Some(parent) = local_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }

    let temp_dir = local_path.parent().unwrap_or_else(|| Path::new("."));
    let mut temp_file = tempfile::NamedTempFile::new_in(temp_dir)?;
    use std::io::Write;
    temp_file.write_all(&contents)?;
    temp_file.flush()?;

    validate_local_vault(temp_file.path().to_string_lossy().as_ref(), vault_password).await?;

    temp_file
        .persist(local_path)
        .map_err(|error| SyncError::Io(error.error))?;
    Ok(())
}

pub async fn deploy_vault(
    local_vault_path: &str,
    vault_password: &str,
    remote_spec: &str,
    port: u16,
    overwrite: bool,
    auth: SshAuthOptions,
) -> Result<(), SyncError> {
    let transport = RusshTransport::new(auth);
    deploy_vault_with_transport(
        &transport,
        local_vault_path,
        vault_password,
        remote_spec,
        port,
        overwrite,
    )
    .await
}

pub async fn sync_from_remote(
    local_vault_path: &str,
    vault_password: &str,
    remote_spec: &str,
    port: u16,
    overwrite: bool,
    auth: SshAuthOptions,
) -> Result<(), SyncError> {
    let transport = RusshTransport::new(auth);
    sync_from_remote_with_transport(
        &transport,
        local_vault_path,
        vault_password,
        remote_spec,
        port,
        overwrite,
    )
    .await
}

pub async fn upload_remote_vault(
    remote_spec: &str,
    port: u16,
    overwrite: bool,
    auth: SshAuthOptions,
    contents: &[u8],
) -> Result<(), SyncError> {
    let transport = RusshTransport::new(auth);
    upload_remote_vault_with_transport(&transport, remote_spec, port, overwrite, contents).await
}

pub async fn download_remote_vault(
    remote_spec: &str,
    port: u16,
    auth: SshAuthOptions,
) -> Result<Vec<u8>, SyncError> {
    let target = RemoteTarget::parse(remote_spec, port)?;
    let transport = RusshTransport::new(auth);
    transport.download_vault(&target).await
}

/// Parses and HMAC-verifies a vault, keeping the Argon2id work off the async
/// runtime threads that serve HTTP requests.
async fn validate_local_vault(
    local_vault_path: &str,
    vault_password: &str,
) -> Result<(), SyncError> {
    let path = local_vault_path.to_owned();
    let password = vault_password.to_owned();
    let result = tokio::task::spawn_blocking(move || VaultStore::load(&path, &password))
        .await
        .map_err(|error| SyncError::Ssh(format!("vault validation task failed: {error}")))?;
    result
        .map(|_| ())
        .map_err(|error| SyncError::Vault(error.to_string()))
}

async fn resolve_remote_path(sftp: &SftpSession, remote_path: &str) -> Result<String, SyncError> {
    if !remote_path.starts_with('~') {
        return Ok(remote_path.to_owned());
    }
    if let Ok(Some(expanded)) = sftp.expand_path(remote_path).await {
        return Ok(expanded.to_string());
    }
    let home = sftp
        .canonicalize(".")
        .await
        .map_err(|error| SyncError::Ssh(format!("failed to resolve remote home: {error}")))?;
    Ok(expand_remote_tilde(remote_path, &home.to_string()))
}

pub(crate) fn expand_remote_tilde(remote_path: &str, home_dir: &str) -> String {
    if remote_path == "~" {
        home_dir.to_owned()
    } else if let Some(rest) = remote_path.strip_prefix("~/") {
        format!("{}/{rest}", home_dir.trim_end_matches('/'))
    } else {
        remote_path.to_owned()
    }
}

fn remote_parent(path: &str) -> Option<&str> {
    let trimmed = path.trim_end_matches('/');
    let index = trimmed.rfind('/')?;
    if index == 0 {
        Some("/")
    } else {
        Some(&trimmed[..index])
    }
}

async fn ensure_remote_parent_dir(sftp: &SftpSession, remote_path: &str) -> Result<(), SyncError> {
    let mut current = remote_parent(remote_path);
    let mut missing = Vec::new();
    while let Some(directory) = current {
        if directory.is_empty() || directory == "/" || directory.ends_with(':') {
            break;
        }
        if sftp.try_exists(directory).await.map_err(map_sftp_error)? {
            break;
        }
        missing.push(directory.to_owned());
        current = remote_parent(directory);
    }
    for directory in missing.into_iter().rev() {
        if let Err(error) = sftp.create_dir(directory.as_str()).await {
            if !sftp
                .try_exists(directory.as_str())
                .await
                .map_err(map_sftp_error)?
            {
                return Err(SyncError::Ssh(format!(
                    "failed to create remote directory '{directory}': {error}"
                )));
            }
        }
    }
    Ok(())
}

fn remote_temp_path(remote_path: &str) -> String {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{remote_path}.enva-upload-{stamp}.tmp")
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    #[derive(Default)]
    struct FakeTransport {
        uploaded: Mutex<Vec<u8>>,
        upload_result: Mutex<Option<Result<(), SyncError>>>,
        download_result: Mutex<Option<Result<Vec<u8>, SyncError>>>,
    }

    #[async_trait]
    impl RemoteVaultTransport for FakeTransport {
        async fn upload_vault(
            &self,
            _target: &RemoteTarget,
            contents: &[u8],
            _overwrite: bool,
        ) -> Result<(), SyncError> {
            self.uploaded.lock().unwrap().clear();
            self.uploaded.lock().unwrap().extend_from_slice(contents);
            self.upload_result.lock().unwrap().take().unwrap_or(Ok(()))
        }

        async fn download_vault(&self, _target: &RemoteTarget) -> Result<Vec<u8>, SyncError> {
            self.download_result
                .lock()
                .unwrap()
                .take()
                .unwrap_or_else(|| Ok(Vec::new()))
        }
    }

    fn create_test_vault(path: &Path, password: &str) -> Vec<u8> {
        let vault_path = path.to_string_lossy().to_string();
        VaultStore::create(&vault_path, password, None).unwrap();
        std::fs::read(path).unwrap()
    }

    #[test]
    fn remote_target_parse_requires_user_host_and_path() {
        assert!(RemoteTarget::parse("host:/vault.json", 22).is_err());
        assert!(RemoteTarget::parse("user@host", 22).is_err());
        assert!(RemoteTarget::parse("user@host:/vault.json", 22).is_ok());
    }

    #[test]
    fn remote_target_parse_supports_windows_drive_paths() {
        let target = RemoteTarget::parse("user@host:C:/Users/alice/vault.json", 22).unwrap();
        assert_eq!(target.user, "user");
        assert_eq!(target.host, "host");
        assert_eq!(target.path, "C:/Users/alice/vault.json");
    }

    #[tokio::test]
    async fn deploy_vault_with_transport_uploads_validated_vault() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_path = tmp.path().join("deploy.vault.json");
        let expected = create_test_vault(&vault_path, "testpass1234");
        let transport = FakeTransport::default();

        deploy_vault_with_transport(
            &transport,
            vault_path.to_string_lossy().as_ref(),
            "testpass1234",
            "user@example:/vaults/prod.json",
            22,
            false,
        )
        .await
        .unwrap();

        assert_eq!(*transport.uploaded.lock().unwrap(), expected);
    }

    #[tokio::test]
    async fn upload_remote_vault_with_transport_sends_raw_contents() {
        let transport = FakeTransport::default();
        upload_remote_vault_with_transport(
            &transport,
            "user@example:/vaults/prod.json",
            22,
            true,
            b"raw-vault-bytes",
        )
        .await
        .unwrap();

        assert_eq!(*transport.uploaded.lock().unwrap(), b"raw-vault-bytes");
    }

    #[tokio::test]
    async fn deploy_vault_with_transport_rejects_invalid_password() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_path = tmp.path().join("deploy-invalid.vault.json");
        create_test_vault(&vault_path, "testpass1234");
        let transport = FakeTransport::default();

        let error = deploy_vault_with_transport(
            &transport,
            vault_path.to_string_lossy().as_ref(),
            "wrongpass",
            "user@example:/vaults/prod.json",
            22,
            false,
        )
        .await
        .unwrap_err();
        assert!(matches!(error, SyncError::Vault(_)));
    }

    #[tokio::test]
    async fn sync_from_remote_with_transport_writes_and_validates_vault() {
        let tmp = tempfile::tempdir().unwrap();
        let source_path = tmp.path().join("remote-source.vault.json");
        let source_bytes = create_test_vault(&source_path, "testpass1234");
        let local_path = tmp.path().join("synced.vault.json");
        let transport = FakeTransport::default();
        *transport.download_result.lock().unwrap() = Some(Ok(source_bytes));

        sync_from_remote_with_transport(
            &transport,
            local_path.to_string_lossy().as_ref(),
            "testpass1234",
            "user@example:/vaults/prod.json",
            22,
            false,
        )
        .await
        .unwrap();

        assert!(local_path.exists());
        VaultStore::load(local_path.to_string_lossy().as_ref(), "testpass1234").unwrap();
    }

    #[test]
    fn expand_remote_tilde_replaces_leading_tilde() {
        assert_eq!(
            expand_remote_tilde("~/.enva/vault.json", "/home/alice"),
            "/home/alice/.enva/vault.json"
        );
    }

    #[test]
    fn expand_remote_tilde_handles_bare_tilde() {
        assert_eq!(expand_remote_tilde("~", "/home/alice"), "/home/alice");
    }

    #[test]
    fn expand_remote_tilde_ignores_absolute_path() {
        assert_eq!(
            expand_remote_tilde("/opt/vault.json", "/home/alice"),
            "/opt/vault.json"
        );
    }

    #[test]
    fn expand_remote_tilde_strips_trailing_slash_from_home() {
        assert_eq!(
            expand_remote_tilde("~/.enva/vault.json", "/root/"),
            "/root/.enva/vault.json"
        );
    }

    #[test]
    fn remote_parent_handles_nested_paths() {
        assert_eq!(remote_parent("/home/alice/vault.json"), Some("/home/alice"));
        assert_eq!(remote_parent("/vault.json"), Some("/"));
        assert_eq!(remote_parent("vault.json"), None);
    }

    #[tokio::test]
    async fn sync_from_remote_with_transport_rejects_existing_file_without_overwrite() {
        let tmp = tempfile::tempdir().unwrap();
        let local_path = tmp.path().join("existing.vault.json");
        std::fs::write(&local_path, b"already here").unwrap();
        let transport = FakeTransport::default();

        let error = sync_from_remote_with_transport(
            &transport,
            local_path.to_string_lossy().as_ref(),
            "testpass1234",
            "user@example:/vaults/prod.json",
            22,
            false,
        )
        .await
        .unwrap_err();
        assert!(matches!(error, SyncError::LocalVaultExists(_)));
    }
}
