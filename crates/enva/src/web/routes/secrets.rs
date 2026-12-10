//! Secret CRUD endpoints.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;

use crate::web::error::ApiError;
use crate::web::json::{ListQuery, RevealQuery, SecretInput, SecretPatchInput};
use crate::web::state::AppState;

pub(super) async fn list_secrets(
    State(state): State<Arc<AppState>>,
    Query(query): Query<ListQuery>,
) -> Result<Json<Vec<serde_json::Value>>, ApiError> {
    state
        .read(|session| {
            let secrets = session.store.list(query.app.as_deref())?;
            Ok(secrets
                .iter()
                .map(|secret| {
                    serde_json::json!({
                        "id": secret.id,
                        "alias": secret.alias,
                        "key": secret.key,
                        "description": secret.description,
                        "tags": secret.tags,
                        "apps": secret.apps,
                        "updated_at": secret.updated_at,
                        "value_masked": "••••••••"
                    })
                })
                .collect())
        })
        .await
        .map(Json)
}

pub(super) async fn get_secret(
    State(state): State<Arc<AppState>>,
    Path(alias): Path<String>,
    Query(query): Query<RevealQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    state
        .read(|session| {
            let secrets = session.store.list(None)?;
            let info = secrets
                .iter()
                .find(|secret| secret.alias == alias)
                .ok_or_else(|| ApiError::not_found(format!("Alias not found: {alias}")))?;
            let mut payload = serde_json::json!({
                "id": info.id,
                "alias": info.alias,
                "key": info.key,
                "description": info.description,
                "tags": info.tags,
                "apps": info.apps,
                "updated_at": info.updated_at
            });
            if query.reveal {
                payload["value"] = serde_json::Value::String(session.store.get(&alias)?);
            }
            Ok(payload)
        })
        .await
        .map(Json)
}

pub(super) async fn upsert_secret(
    State(state): State<Arc<AppState>>,
    Path(alias): Path<String>,
    Json(body): Json<SecretInput>,
) -> Result<impl IntoResponse, ApiError> {
    let (existed, updated_at) = state
        .write(|session| {
            let store = &mut session.store;
            let existed = store.get(&alias).is_ok();
            store.set(
                &alias,
                &body.key,
                &body.value,
                &body.description,
                &body.tags,
            )?;
            Ok((existed, jiff::Timestamp::now().to_string()))
        })
        .await?;

    let status = if existed {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };
    Ok((
        status,
        Json(serde_json::json!({
            "alias": alias,
            "created": !existed,
            "updated_at": updated_at
        })),
    ))
}

pub(super) async fn edit_secret(
    State(state): State<Arc<AppState>>,
    Path(alias): Path<String>,
    Json(body): Json<SecretPatchInput>,
) -> Result<impl IntoResponse, ApiError> {
    let requested_alias = body
        .alias
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if requested_alias.is_none()
        && body.key.is_none()
        && body.value.is_none()
        && body.description.is_none()
        && body.tags.is_none()
    {
        return Err(ApiError::bad_request(
            "Nothing to edit. Provide at least one of: alias, key, value, description, tags.",
        ));
    }

    let mut current_alias = alias.clone();
    state
        .write(|session| {
            let store = &mut session.store;
            if let Some(new_alias) = requested_alias {
                if new_alias != alias {
                    store.rename_secret(&alias, new_alias)?;
                    current_alias = new_alias.to_string();
                }
            }
            if body.key.is_some()
                || body.value.is_some()
                || body.description.is_some()
                || body.tags.is_some()
            {
                store.edit(
                    &current_alias,
                    body.key.as_deref(),
                    body.value.as_deref(),
                    body.description.as_deref(),
                    body.tags.as_deref(),
                )?;
            }
            Ok(())
        })
        .await?;

    let mut fields = Vec::new();
    if current_alias != alias {
        fields.push("alias");
    }
    if body.key.is_some() {
        fields.push("key");
    }
    if body.value.is_some() {
        fields.push("value");
    }
    if body.description.is_some() {
        fields.push("description");
    }
    if body.tags.is_some() {
        fields.push("tags");
    }
    Ok(Json(serde_json::json!({
        "alias": current_alias,
        "previous_alias": alias,
        "updated_fields": fields,
        "updated_at": jiff::Timestamp::now().to_string()
    })))
}

pub(super) async fn delete_secret(
    State(state): State<Arc<AppState>>,
    Path(alias): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let removed_from_apps = state
        .write(|session| {
            let store = &mut session.store;
            let apps_before: Vec<String> = store
                .list(None)?
                .iter()
                .filter(|secret| secret.alias == alias)
                .flat_map(|secret| secret.apps.clone())
                .collect();
            store.delete(&alias)?;
            Ok(apps_before)
        })
        .await?;

    Ok(Json(
        serde_json::json!({"deleted": true, "removed_from_apps": removed_from_apps}),
    ))
}
