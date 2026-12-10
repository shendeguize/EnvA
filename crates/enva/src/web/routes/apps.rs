//! Application and app-binding endpoints.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;

use crate::web::error::ApiError;
use crate::web::json::{AppSecretsInput, CreateAppInput, ReorderSecretsRequest, UpdateAppInput};
use crate::web::state::AppState;

pub(super) async fn list_apps(
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    state
        .read(|session| {
            let apps: Vec<serde_json::Value> = session
                .store
                .list_apps()
                .iter()
                .map(|app| {
                    serde_json::json!({
                        "id": app.id,
                        "name": app.name,
                        "description": app.description,
                        "app_path": app.app_path,
                        "key_count": app.secret_count
                    })
                })
                .collect();
            Ok(serde_json::json!({ "apps": apps }))
        })
        .await
        .map(Json)
}

pub(super) async fn create_app(
    State(state): State<Arc<AppState>>,
    Json(body): Json<CreateAppInput>,
) -> Result<impl IntoResponse, ApiError> {
    state
        .write(|session| {
            session
                .store
                .create_app(&body.name, &body.description, &body.app_path)
                .map_err(ApiError::from)
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(serde_json::json!({"app": body.name, "created": true})),
    ))
}

pub(super) async fn update_app(
    State(state): State<Arc<AppState>>,
    Path(app): Path<String>,
    Json(body): Json<UpdateAppInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let mut current_app = app.clone();
    state
        .write(|session| {
            let store = &mut session.store;
            if let Some(new_name) = body.name.as_deref() {
                let trimmed = new_name.trim();
                if !trimmed.is_empty() && trimmed != app {
                    store.rename_app(&app, trimmed)?;
                    current_app = trimmed.to_string();
                }
            }
            let app_entry = store.get_app_entry_mut(&current_app)?;
            if let Some(description) = &body.description {
                app_entry.description = description.clone();
            }
            if let Some(app_path) = &body.app_path {
                app_entry.app_path = app_path.clone();
            }
            Ok(())
        })
        .await?;

    Ok(Json(serde_json::json!({
        "app": current_app,
        "previous_app": app,
        "updated": true
    })))
}

pub(super) async fn delete_app(
    State(state): State<Arc<AppState>>,
    Path(app): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    state
        .write(|session| session.store.delete_app(&app).map_err(ApiError::from))
        .await?;
    Ok(Json(serde_json::json!({"deleted": true, "app": app})))
}

pub(super) async fn get_app_secrets(
    State(state): State<Arc<AppState>>,
    Path(app): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    state
        .read(|session| {
            let bindings = session.store.get_app_secret_bindings(&app)?;
            let secrets: Vec<serde_json::Value> = bindings
                .iter()
                .map(|binding| {
                    serde_json::json!({
                        "id": binding.secret_id,
                        "alias": binding.alias,
                        "key": binding.key,
                        "injected_as": binding.injected_as,
                    })
                })
                .collect();
            Ok(serde_json::json!({ "app": app, "secrets": secrets }))
        })
        .await
        .map(Json)
}

pub(super) async fn update_app_secrets(
    State(state): State<Arc<AppState>>,
    Path(app): Path<String>,
    Json(body): Json<AppSecretsInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    state
        .write(|session| {
            let store = &mut session.store;
            if store.list_apps().iter().all(|info| info.name != app) {
                store.create_app(&app, "", "")?;
            }
            let mut errors = Vec::new();
            for alias in &body.secrets {
                let override_key = body.overrides.get(alias).map(String::as_str);
                if let Err(error) = store.assign(&app, alias, override_key) {
                    errors.push(format!("{alias}: {error}"));
                }
            }
            if !errors.is_empty() {
                return Err(ApiError::bad_request(format!(
                    "Failed to assign: {}",
                    errors.join("; ")
                )));
            }
            Ok(())
        })
        .await?;
    Ok(Json(serde_json::json!({"app": app, "status": "updated"})))
}

pub(super) async fn unassign_secret(
    State(state): State<Arc<AppState>>,
    Path((app, alias)): Path<(String, String)>,
) -> Result<impl IntoResponse, ApiError> {
    state
        .write(|session| session.store.unassign(&app, &alias).map_err(ApiError::from))
        .await?;
    Ok(Json(serde_json::json!({"unassigned": true})))
}

pub(super) async fn reorder_app_secrets(
    State(state): State<Arc<AppState>>,
    Path(app): Path<String>,
    Json(body): Json<ReorderSecretsRequest>,
) -> Result<impl IntoResponse, ApiError> {
    state
        .write(|session| {
            session
                .store
                .reorder_app_secrets(&app, &body.secrets)
                .map_err(ApiError::from)
        })
        .await?;
    Ok(Json(
        serde_json::json!({ "app": app, "status": "reordered" }),
    ))
}
