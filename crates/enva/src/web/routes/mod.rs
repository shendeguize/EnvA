//! API routing table.
//!
//! All routes live under `/api`. Everything except the small public bootstrap
//! set is wrapped by the [`require_auth`] middleware, so handlers no longer
//! perform their own token checks.

pub(super) mod apps;
pub(super) mod lan;
pub(super) mod secrets;
pub(super) mod session;
pub(super) mod ssh;
pub(super) mod transfer;
pub(super) mod update;

use std::sync::Arc;

use axum::routing::{delete, get, post, put};
use axum::{middleware, Router};

use crate::web::auth::require_auth;
use crate::web::state::AppState;

pub(super) fn api_router(state: Arc<AppState>) -> Router {
    let public = Router::new()
        .route("/auth/login", post(session::login))
        .route("/vault/init", post(session::init_vault))
        .route("/version", get(session::get_version))
        .route("/paths/resolve", post(session::resolve_path))
        .route("/session/settings", get(session::get_session_settings))
        .with_state(state.clone());

    let protected = Router::new()
        .route("/auth/logout", post(session::logout))
        .route("/session/settings", put(session::update_session_settings))
        .route("/update/check", get(update::check_for_updates))
        .route("/update/apply", post(update::apply_update))
        .route("/lan/status", get(lan::status))
        .route("/lan/peers", get(lan::peers))
        .route("/lan/peers/manual", post(lan::add_manual))
        .route("/lan/peers/{peer_id}", axum::routing::delete(lan::unpair))
        .route("/lan/device", put(lan::rename_device))
        .route("/lan/discovery/refresh", post(lan::refresh_discovery))
        .route("/lan/pair/start", post(lan::pair_start))
        .route("/lan/pair/accept", post(lan::pair_accept))
        .route("/lan/sync/preview", post(lan::sync_preview))
        .route("/lan/sync/apply", post(lan::sync_apply))
        .route("/lan/config/preview", post(lan::config_preview))
        .route("/lan/config/apply", post(lan::config_apply))
        .route(
            "/ssh/hosts",
            get(ssh::list_ssh_hosts).post(ssh::create_ssh_host),
        )
        .route(
            "/ssh/hosts/{alias}",
            put(ssh::update_ssh_host).delete(ssh::delete_ssh_host),
        )
        .route("/ssh/refresh", post(ssh::refresh_ssh_hosts))
        .route("/ssh/remote-preview", post(ssh::remote_preview))
        .route(
            "/ssh/selective-deploy",
            post(ssh::selective_deploy_to_ssh_host),
        )
        .route(
            "/ssh/selective-sync",
            post(ssh::selective_sync_from_ssh_host),
        )
        .route("/ssh/sync-preview", post(ssh::sync_preview))
        .route("/ssh/sync-merge", post(ssh::sync_merge))
        .route("/ssh/deploy", post(ssh::deploy_vault_to_ssh_host))
        .route("/ssh/sync-from", post(ssh::sync_vault_from_ssh_host))
        .route("/secrets", get(secrets::list_secrets))
        .route(
            "/secrets/export",
            get(transfer::export_secrets_get).post(transfer::export_secrets_post),
        )
        .route("/secrets/import", post(transfer::import_secrets))
        .route(
            "/secrets/{alias}",
            get(secrets::get_secret)
                .put(secrets::upsert_secret)
                .patch(secrets::edit_secret)
                .delete(secrets::delete_secret),
        )
        .route("/apps", get(apps::list_apps).post(apps::create_app))
        .route(
            "/apps/{app}",
            put(apps::update_app).delete(apps::delete_app),
        )
        .route(
            "/apps/{app}/secrets",
            get(apps::get_app_secrets).put(apps::update_app_secrets),
        )
        .route("/apps/{app}/secrets/order", put(apps::reorder_app_secrets))
        .route("/apps/{app}/secrets/{alias}", delete(apps::unassign_secret))
        .route_layer(middleware::from_fn_with_state(state.clone(), require_auth))
        .with_state(state);

    public.merge(protected)
}
