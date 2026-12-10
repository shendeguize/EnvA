//! Shared helpers for the web API tests.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use axum::body::{to_bytes, Body};
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode};
use axum::Router;
use serde_json::Value;
use tower::ServiceExt;

use crate::sync::{self, SshAuthOptions};
use crate::vault::{KdfParams, VaultStore};
use crate::web::routes::api_router;
use crate::web::state::{AppState, BoxFuture, RemoteSyncExecutor};

pub(crate) const SESSION_TIMEOUT: u64 = 1800;

pub(crate) fn build_app(vault_path: &str) -> (Router, Arc<AppState>) {
    let state = AppState::new(vault_path.to_string(), SESSION_TIMEOUT);
    let router = Router::new().nest("/api", api_router(state.clone()));
    (router, state)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RemoteCall {
    pub(crate) action: &'static str,
    pub(crate) remote_spec: String,
    pub(crate) port: u16,
    pub(crate) overwrite: bool,
    pub(crate) key_path: Option<String>,
    pub(crate) used_password_auth: bool,
    pub(crate) uploaded_len: Option<usize>,
}

#[derive(Default)]
pub(crate) struct FakeRemoteSyncExecutor {
    pub(crate) calls: Mutex<Vec<RemoteCall>>,
    pub(crate) deploy_error: Mutex<Option<sync::SyncError>>,
    pub(crate) sync_error: Mutex<Option<sync::SyncError>>,
    pub(crate) download_error: Mutex<Option<sync::SyncError>>,
    pub(crate) download_bytes: Mutex<Option<Vec<u8>>>,
    pub(crate) upload_error: Mutex<Option<sync::SyncError>>,
    pub(crate) uploaded_payloads: Mutex<Vec<Vec<u8>>>,
}

impl RemoteSyncExecutor for FakeRemoteSyncExecutor {
    fn deploy<'a>(
        &'a self,
        _local_vault_path: &'a str,
        _vault_password: &'a str,
        remote_spec: &'a str,
        port: u16,
        overwrite: bool,
        auth: SshAuthOptions,
    ) -> BoxFuture<'a, Result<(), sync::SyncError>> {
        self.calls.lock().unwrap().push(RemoteCall {
            action: "deploy",
            remote_spec: remote_spec.to_string(),
            port,
            overwrite,
            key_path: auth.key_path,
            used_password_auth: auth.password.is_some(),
            uploaded_len: None,
        });
        let error = self.deploy_error.lock().unwrap().take();
        Box::pin(async move { error.map_or(Ok(()), Err) })
    }

    fn sync_from<'a>(
        &'a self,
        _local_vault_path: &'a str,
        _vault_password: &'a str,
        remote_spec: &'a str,
        port: u16,
        overwrite: bool,
        auth: SshAuthOptions,
    ) -> BoxFuture<'a, Result<(), sync::SyncError>> {
        self.calls.lock().unwrap().push(RemoteCall {
            action: "sync_from",
            remote_spec: remote_spec.to_string(),
            port,
            overwrite,
            key_path: auth.key_path,
            used_password_auth: auth.password.is_some(),
            uploaded_len: None,
        });
        let error = self.sync_error.lock().unwrap().take();
        Box::pin(async move { error.map_or(Ok(()), Err) })
    }

    fn download_vault_bytes<'a>(
        &'a self,
        remote_spec: &'a str,
        port: u16,
        auth: SshAuthOptions,
    ) -> BoxFuture<'a, Result<Vec<u8>, sync::SyncError>> {
        self.calls.lock().unwrap().push(RemoteCall {
            action: "download",
            remote_spec: remote_spec.to_string(),
            port,
            overwrite: false,
            key_path: auth.key_path,
            used_password_auth: auth.password.is_some(),
            uploaded_len: None,
        });
        let error = self.download_error.lock().unwrap().take();
        let bytes = self
            .download_bytes
            .lock()
            .unwrap()
            .clone()
            .unwrap_or_default();
        Box::pin(async move { error.map_or(Ok(bytes), Err) })
    }

    fn upload_vault_bytes<'a>(
        &'a self,
        remote_spec: &'a str,
        port: u16,
        overwrite: bool,
        auth: SshAuthOptions,
        contents: Vec<u8>,
    ) -> BoxFuture<'a, Result<(), sync::SyncError>> {
        self.calls.lock().unwrap().push(RemoteCall {
            action: "upload_bytes",
            remote_spec: remote_spec.to_string(),
            port,
            overwrite,
            key_path: auth.key_path,
            used_password_auth: auth.password.is_some(),
            uploaded_len: Some(contents.len()),
        });
        self.uploaded_payloads.lock().unwrap().push(contents);
        let error = self.upload_error.lock().unwrap().take();
        Box::pin(async move { error.map_or(Ok(()), Err) })
    }
}

pub(crate) fn build_app_with_ssh(
    vault_path: &str,
    ssh_config_path: &str,
) -> (Router, Arc<AppState>, Arc<FakeRemoteSyncExecutor>) {
    let remote = Arc::new(FakeRemoteSyncExecutor::default());
    let managed_path = Path::new(ssh_config_path)
        .with_file_name("managed-ssh-hosts.json")
        .to_string_lossy()
        .to_string();
    let state = AppState::new_with_options(
        vault_path.to_string(),
        SESSION_TIMEOUT,
        ssh_config_path.to_string(),
        managed_path,
        remote.clone(),
    );
    let router = Router::new().nest("/api", api_router(state.clone()));
    (router, state, remote)
}

pub(crate) fn fast_kdf() -> KdfParams {
    KdfParams {
        algorithm: "argon2id".into(),
        memory_cost: 8192,
        time_cost: 1,
        parallelism: 1,
    }
}

pub(crate) fn create_vault_bytes(
    path: &Path,
    password: &str,
    configure: impl FnOnce(&mut VaultStore),
) -> Vec<u8> {
    let path_str = path.to_string_lossy().to_string();
    let mut store = VaultStore::create(&path_str, password, Some(fast_kdf())).unwrap();
    configure(&mut store);
    store.save().unwrap();
    std::fs::read(path).unwrap()
}

/// Run a future on a dedicated current-thread runtime.
///
/// Used by tests that must hold the process-wide current-directory lock while
/// performing async requests: a `std::sync::MutexGuard` cannot be held across
/// `.await`, so the guard lives in the sync test body and the requests run
/// inside this runtime.
pub(crate) fn block_on<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(future)
}

pub(crate) fn current_dir_lock() -> &'static Mutex<()> {
    crate::paths::process_lock()
}

pub(crate) struct CurrentDirGuard {
    original: PathBuf,
}

impl Drop for CurrentDirGuard {
    fn drop(&mut self) {
        std::env::set_current_dir(&self.original).unwrap();
    }
}

pub(crate) fn push_current_dir(path: &Path) -> CurrentDirGuard {
    let original = std::env::current_dir().unwrap();
    std::env::set_current_dir(path).unwrap();
    CurrentDirGuard { original }
}

pub(crate) async fn send(router: &Router, request: Request<Body>) -> axum::response::Response {
    router.clone().oneshot(request).await.unwrap()
}

pub(crate) async fn body_json(response: axum::response::Response) -> Value {
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

pub(crate) async fn body_text(response: axum::response::Response) -> String {
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

/// Build a login request carrying the peer address that axum's `ConnectInfo`
/// extractor reads in production.
pub(crate) fn login_request(body: &str) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri("/api/auth/login")
        .header("content-type", "application/json")
        .extension(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 41000))))
        .body(Body::from(body.to_string()))
        .unwrap()
}

pub(crate) async fn get_token(router: &Router, password: &str) -> String {
    let request = login_request(&format!(r#"{{"password":"{password}"}}"#));
    let response = send(router, request).await;
    assert_eq!(response.status(), StatusCode::OK, "login must succeed");
    let json = body_json(response).await;
    json["token"].as_str().unwrap().to_string()
}

pub(crate) async fn login_and_get_token(
    router: &Router,
    state: &Arc<AppState>,
    password: &str,
) -> String {
    let vault_path = state.vault_path();
    VaultStore::create(&vault_path, password, Some(fast_kdf())).unwrap();
    get_token(router, password).await
}

pub(crate) fn authed_request(
    method: &str,
    uri: &str,
    token: &str,
    body: Option<&str>,
) -> Request<Body> {
    let builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json");
    match body {
        Some(body) => builder.body(Body::from(body.to_string())).unwrap(),
        None => builder.body(Body::empty()).unwrap(),
    }
}

pub(crate) fn authed_import_request(
    uri: &str,
    token: &str,
    file_name: &str,
    file_contents: &str,
    format: Option<&str>,
    app: Option<&str>,
) -> Request<Body> {
    let boundary = "enva-boundary";
    let mut body = String::new();
    body.push_str(&format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{file_name}\"\r\nContent-Type: text/plain\r\n\r\n{file_contents}\r\n"
    ));
    if let Some(format) = format {
        body.push_str(&format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"format\"\r\n\r\n{format}\r\n"
        ));
    }
    if let Some(app) = app {
        body.push_str(&format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"app\"\r\n\r\n{app}\r\n"
        ));
    }
    body.push_str(&format!("--{boundary}--\r\n"));

    Request::builder()
        .method("POST")
        .uri(uri)
        .header("authorization", format!("Bearer {token}"))
        .header(
            "content-type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body))
        .unwrap()
}
