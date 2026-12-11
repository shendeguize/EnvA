//! Shared application state: the cached vault session, SSH host caches and the
//! remote-sync executor abstraction.

use std::fs;
use std::io::Write;
use std::path::Path;
use std::sync::{Arc, RwLock};
use std::time::{Duration, SystemTime};

use rand::Rng;
use tokio::sync::Mutex as AsyncMutex;
use zeroize::Zeroizing;

use super::auth::AuthManager;
use super::error::ApiError;
use crate::lan::LanService;
use crate::paths;
use crate::ssh_config::{self, SshConfigError, SshHostConfig};
use crate::ssh_hosts::{self, ManagedSshHostsError};
use crate::sync;
use crate::vault::{VaultError, VaultStore};

/// Cheap identity of the on-disk vault file. A change means another process
/// (CLI, editor, external sync) replaced the vault while we were serving.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileStamp {
    len: u64,
    modified: Option<SystemTime>,
}

impl FileStamp {
    pub(crate) fn read(path: &str) -> Result<Self, std::io::Error> {
        let metadata = fs::metadata(path)?;
        Ok(Self {
            len: metadata.len(),
            modified: metadata.modified().ok(),
        })
    }
}

/// In-memory vault session: the decrypted store plus the password used to
/// derive its keys, so external changes can be re-read without another login.
pub(crate) struct Session {
    pub(crate) vault_path: String,
    password: Zeroizing<String>,
    pub(crate) store: VaultStore,
    pub(crate) stamp: FileStamp,
}

impl Session {
    pub(crate) fn new(
        vault_path: String,
        password: String,
        store: VaultStore,
        stamp: FileStamp,
    ) -> Self {
        Self {
            vault_path,
            password: Zeroizing::new(password),
            store,
            stamp,
        }
    }

    pub(crate) fn password(&self) -> &str {
        self.password.as_str()
    }

    fn is_stale(&self) -> bool {
        match FileStamp::read(&self.vault_path) {
            Ok(stamp) => stamp != self.stamp,
            Err(_) => true,
        }
    }
}

/// Boxed future type for the dyn-compatible remote executor trait.
pub(crate) type BoxFuture<'a, T> =
    std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'a>>;

/// Performs the remote vault transfer operations that handlers need.
pub(crate) trait RemoteSyncExecutor: Send + Sync {
    fn deploy<'a>(
        &'a self,
        local_vault_path: &'a str,
        vault_password: &'a str,
        remote_spec: &'a str,
        port: u16,
        overwrite: bool,
        auth: sync::SshAuthOptions,
    ) -> BoxFuture<'a, Result<(), sync::SyncError>>;

    fn sync_from<'a>(
        &'a self,
        local_vault_path: &'a str,
        vault_password: &'a str,
        remote_spec: &'a str,
        port: u16,
        overwrite: bool,
        auth: sync::SshAuthOptions,
    ) -> BoxFuture<'a, Result<(), sync::SyncError>>;

    fn download_vault_bytes<'a>(
        &'a self,
        remote_spec: &'a str,
        port: u16,
        auth: sync::SshAuthOptions,
    ) -> BoxFuture<'a, Result<Vec<u8>, sync::SyncError>>;

    fn upload_vault_bytes<'a>(
        &'a self,
        remote_spec: &'a str,
        port: u16,
        overwrite: bool,
        auth: sync::SshAuthOptions,
        contents: Vec<u8>,
    ) -> BoxFuture<'a, Result<(), sync::SyncError>>;
}

struct DefaultRemoteSyncExecutor;

impl RemoteSyncExecutor for DefaultRemoteSyncExecutor {
    fn deploy<'a>(
        &'a self,
        local_vault_path: &'a str,
        vault_password: &'a str,
        remote_spec: &'a str,
        port: u16,
        overwrite: bool,
        auth: sync::SshAuthOptions,
    ) -> BoxFuture<'a, Result<(), sync::SyncError>> {
        Box::pin(sync::deploy_vault(
            local_vault_path,
            vault_password,
            remote_spec,
            port,
            overwrite,
            auth,
        ))
    }

    fn sync_from<'a>(
        &'a self,
        local_vault_path: &'a str,
        vault_password: &'a str,
        remote_spec: &'a str,
        port: u16,
        overwrite: bool,
        auth: sync::SshAuthOptions,
    ) -> BoxFuture<'a, Result<(), sync::SyncError>> {
        Box::pin(sync::sync_from_remote(
            local_vault_path,
            vault_password,
            remote_spec,
            port,
            overwrite,
            auth,
        ))
    }

    fn download_vault_bytes<'a>(
        &'a self,
        remote_spec: &'a str,
        port: u16,
        auth: sync::SshAuthOptions,
    ) -> BoxFuture<'a, Result<Vec<u8>, sync::SyncError>> {
        Box::pin(sync::download_remote_vault(remote_spec, port, auth))
    }

    fn upload_vault_bytes<'a>(
        &'a self,
        remote_spec: &'a str,
        port: u16,
        overwrite: bool,
        auth: sync::SshAuthOptions,
        contents: Vec<u8>,
    ) -> BoxFuture<'a, Result<(), sync::SyncError>> {
        Box::pin(async move {
            sync::upload_remote_vault(remote_spec, port, overwrite, auth, &contents).await
        })
    }
}

pub struct AppState {
    vault_path: RwLock<String>,
    session_timeout: Duration,
    auth: AuthManager,
    session: AsyncMutex<Option<Session>>,
    /// Serializes whole-vault mutations (API writes and external file
    /// replacement such as SSH sync-from) without blocking read-only requests.
    mutation: AsyncMutex<()>,
    ssh_config_path: RwLock<String>,
    managed_ssh_hosts_path: RwLock<String>,
    ssh_hosts: RwLock<Option<Vec<SshHostConfig>>>,
    remote_sync: Arc<dyn RemoteSyncExecutor>,
    lan: RwLock<Option<Arc<LanService>>>,
    #[cfg(test)]
    reloads: std::sync::atomic::AtomicUsize,
}

impl AppState {
    pub fn new(vault_path: String, session_timeout_secs: u64) -> Arc<Self> {
        Self::new_with_options(
            vault_path,
            session_timeout_secs,
            ssh_config::DEFAULT_SSH_CONFIG_PATH.to_string(),
            ssh_hosts::DEFAULT_MANAGED_SSH_HOSTS_PATH.to_string(),
            Arc::new(DefaultRemoteSyncExecutor),
        )
    }

    pub fn set_lan(&self, lan: Arc<LanService>) {
        if let Ok(mut slot) = self.lan.write() {
            *slot = Some(lan);
        }
    }

    pub(crate) fn lan(&self) -> Option<Arc<LanService>> {
        self.lan.read().ok().and_then(|slot| slot.clone())
    }

    pub(crate) fn new_with_options(
        vault_path: String,
        session_timeout_secs: u64,
        ssh_config_path: String,
        managed_ssh_hosts_path: String,
        remote_sync: Arc<dyn RemoteSyncExecutor>,
    ) -> Arc<Self> {
        let mut secret = vec![0u8; 32];
        rand::rng().fill_bytes(&mut secret);
        Arc::new(Self {
            vault_path: RwLock::new(vault_path),
            session_timeout: Duration::from_secs(if session_timeout_secs == 0 {
                super::auth::DEFAULT_EXPIRY_SECS
            } else {
                session_timeout_secs
            }),
            auth: AuthManager::new(&secret, session_timeout_secs),
            session: AsyncMutex::new(None),
            mutation: AsyncMutex::new(()),
            ssh_config_path: RwLock::new(ssh_config_path),
            managed_ssh_hosts_path: RwLock::new(managed_ssh_hosts_path),
            ssh_hosts: RwLock::new(None),
            remote_sync,
            lan: RwLock::new(None),
            #[cfg(test)]
            reloads: std::sync::atomic::AtomicUsize::new(0),
        })
    }

    pub(crate) fn auth(&self) -> &AuthManager {
        &self.auth
    }

    pub(crate) fn session_timeout_secs(&self) -> u64 {
        // The JWT expiry and the advertised login lifetime share one source of
        // truth; the Duration field is what `serve` configured.
        debug_assert_eq!(self.session_timeout.as_secs(), self.auth.expiry_secs());
        self.session_timeout.as_secs()
    }

    pub(crate) fn remote_sync(&self) -> Arc<dyn RemoteSyncExecutor> {
        self.remote_sync.clone()
    }

    pub(crate) fn vault_path(&self) -> String {
        self.vault_path
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    pub(crate) fn set_vault_path(&self, vault_path: String) {
        *self
            .vault_path
            .write()
            .unwrap_or_else(|error| error.into_inner()) = vault_path;
    }

    pub(crate) async fn set_session(&self, session: Session) {
        *self.session.lock().await = Some(session);
    }

    pub(crate) async fn clear_session(&self) {
        *self.session.lock().await = None;
    }

    #[cfg(test)]
    pub(crate) async fn session_present(&self) -> bool {
        self.session.lock().await.is_some()
    }

    #[cfg(test)]
    pub(crate) fn reload_count(&self) -> usize {
        self.reloads.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Run a read-only closure against the cached session, reloading the vault
    /// first when the file changed on disk.
    pub(crate) async fn read<T>(
        &self,
        handler: impl FnOnce(&Session) -> Result<T, ApiError>,
    ) -> Result<T, ApiError> {
        let mut slot = self.session.lock().await;
        let session = self.ensure_fresh(&mut slot).await?;
        handler(session)
    }

    /// Run a mutating closure against the cached session and persist the result
    /// atomically. The session mutex serializes concurrent writers.
    pub(crate) async fn write<T>(
        &self,
        handler: impl FnOnce(&mut Session) -> Result<T, ApiError>,
    ) -> Result<T, ApiError> {
        let _mutation = self.mutation.lock().await;
        let mut slot = self.session.lock().await;
        let outcome = {
            let session = self.ensure_fresh(&mut slot).await?;
            match handler(session) {
                Ok(value) => {
                    let vault_path = session.vault_path.clone();
                    session
                        .store
                        .export_bytes()
                        .map(|bytes| (value, vault_path, bytes))
                        .map_err(ApiError::from)
                }
                Err(error) => Err(error),
            }
        };
        let (value, vault_path, bytes) = match outcome {
            Ok(persisted) => persisted,
            Err(error) => {
                // Discard partial in-memory mutations before returning the
                // error, so the cache never serves unsaved changes.
                let _ = self.reload_locked(&mut slot).await;
                return Err(error);
            }
        };

        let written = tokio::task::spawn_blocking(move || write_atomic(&vault_path, &bytes))
            .await
            .map_err(|error| ApiError::from_join("Vault save", error))?;

        match written {
            Ok(stamp) => {
                if let Some(session) = slot.as_mut() {
                    session.stamp = stamp;
                }
                Ok(value)
            }
            Err(error) => {
                // The in-memory store now diverges from disk; drop the session
                // so the next request re-authenticates instead of serving
                // unsaved changes.
                *slot = None;
                Err(ApiError::from(error))
            }
        }
    }

    /// Acquires the whole-vault mutation lock. Callers that replace the vault
    /// file outside the regular write path (SSH sync-from) must hold this while
    /// doing so and reload the session before releasing it.
    pub(crate) async fn lock_mutations(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.mutation.lock().await
    }

    /// Reload the cached session from disk. Used after an operation replaced
    /// the vault file behind our back (remote sync-from).
    pub(crate) async fn reload_session(&self) -> Result<(), ApiError> {
        let mut slot = self.session.lock().await;
        if slot.is_none() {
            return Ok(());
        }
        self.reload_locked(&mut slot).await
    }

    async fn ensure_fresh<'a>(
        &self,
        slot: &'a mut Option<Session>,
    ) -> Result<&'a mut Session, ApiError> {
        let configured_path = self.vault_path();
        let session = slot
            .as_ref()
            .ok_or_else(|| ApiError::unauthorized("Not authenticated"))?;
        if session.vault_path != configured_path {
            *slot = None;
            return Err(ApiError::unauthorized(
                "Vault path changed. Please sign in again.",
            ));
        }
        if session.is_stale() {
            self.reload_locked(slot).await?;
        }
        slot.as_mut()
            .ok_or_else(|| ApiError::unauthorized("Not authenticated"))
    }

    async fn reload_locked(&self, slot: &mut Option<Session>) -> Result<(), ApiError> {
        let (vault_path, password) = match slot.as_ref() {
            Some(session) => (session.vault_path.clone(), session.password().to_string()),
            None => return Err(ApiError::unauthorized("Not authenticated")),
        };
        match tokio::task::spawn_blocking(move || load_with_stamp(&vault_path, &password)).await {
            Ok(Ok((store, stamp))) => {
                if let Some(session) = slot.as_mut() {
                    session.store = store;
                    session.stamp = stamp;
                }
                #[cfg(test)]
                self.reloads
                    .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Ok(())
            }
            _ => {
                *slot = None;
                Err(ApiError::unauthorized(
                    "Session expired. Please sign in again.",
                ))
            }
        }
    }

    pub(crate) fn resolve_requested_vault_path(
        &self,
        requested_path: &str,
    ) -> Result<String, ApiError> {
        if requested_path.trim().is_empty() {
            return Ok(self.vault_path());
        }
        paths::resolve_vault_path(requested_path)
            .map_err(|error| ApiError::bad_request(error.to_string()))
    }

    pub(crate) fn ssh_config_path(&self) -> String {
        self.ssh_config_path
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    pub(crate) fn managed_ssh_hosts_path(&self) -> String {
        self.managed_ssh_hosts_path
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    pub(crate) fn load_config_ssh_hosts(
        &self,
        force_refresh: bool,
    ) -> Result<Vec<SshHostConfig>, SshConfigError> {
        if !force_refresh {
            let cached = self
                .ssh_hosts
                .read()
                .unwrap_or_else(|error| error.into_inner())
                .clone();
            if let Some(hosts) = cached {
                return Ok(hosts);
            }
        }

        let hosts = ssh_config::load_ssh_hosts(&self.ssh_config_path())?;
        *self
            .ssh_hosts
            .write()
            .unwrap_or_else(|error| error.into_inner()) = Some(hosts.clone());
        Ok(hosts)
    }

    pub(crate) fn load_managed_ssh_hosts(
        &self,
    ) -> Result<Vec<SshHostConfig>, ManagedSshHostsError> {
        ssh_hosts::load_managed_hosts(&self.managed_ssh_hosts_path())
    }
}

/// Load the vault and record the file stamp of the exact bytes we read.
///
/// Retries when the file changes between the load and the metadata read, so a
/// concurrent writer cannot leave the cache stamping new bytes onto old data.
fn load_with_stamp(
    vault_path: &str,
    password: &str,
) -> Result<(VaultStore, FileStamp), VaultError> {
    for _ in 0..3 {
        let before = FileStamp::read(vault_path).map_err(VaultError::Io)?;
        let store = VaultStore::load(vault_path, password)?;
        let after = FileStamp::read(vault_path).map_err(VaultError::Io)?;
        if before == after {
            return Ok((store, after));
        }
    }
    Err(VaultError::Corrupted(
        "vault file changed while loading; retry the request".into(),
    ))
}

/// Write vault bytes to a temporary file in the same directory and rename it
/// into place, returning the stamp of the persisted file.
fn write_atomic(vault_path: &str, bytes: &[u8]) -> Result<FileStamp, std::io::Error> {
    let path = Path::new(vault_path);
    let directory = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(directory)?;
    let mut temp = tempfile::NamedTempFile::new_in(directory)?;
    temp.write_all(bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        temp.as_file()
            .set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|error| error.error)?;
    FileStamp::read(vault_path)
}
