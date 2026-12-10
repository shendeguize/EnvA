//! Export/import endpoints, including the scoped export used by the web UI.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Multipart, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;

use crate::transfer::{self, ExportOptions, ImportOptions, TransferFormat};
use crate::web::error::ApiError;
use crate::web::json::{ExportQuery, ExportRequest};
use crate::web::state::AppState;

fn content_type(format: TransferFormat) -> &'static str {
    match format {
        TransferFormat::Env => "text/plain; charset=utf-8",
        TransferFormat::Json | TransferFormat::EnvaJson => "application/json; charset=utf-8",
        TransferFormat::Yaml => "application/yaml; charset=utf-8",
    }
}

fn text_response(content_type: &'static str, body: String) -> Response {
    match Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type)
        .body(Body::from(body))
    {
        Ok(response) => response,
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

fn export_response(
    store: &crate::vault::VaultStore,
    app: Option<&str>,
    aliases: Option<&[String]>,
    format: TransferFormat,
) -> Result<Response, ApiError> {
    let body = transfer::export_text(
        store,
        ExportOptions {
            format,
            app,
            shell_prefix: false,
            aliases,
        },
    )?;
    Ok(text_response(content_type(format), body))
}

/// Legacy GET export: whole vault or one app, using the CLI export semantics.
pub(super) async fn export_secrets_get(
    State(state): State<Arc<AppState>>,
    Query(query): Query<ExportQuery>,
) -> Result<Response, ApiError> {
    let format = query
        .format
        .as_deref()
        .map(TransferFormat::parse)
        .transpose()
        .map_err(ApiError::from)?
        .unwrap_or(TransferFormat::Env);
    state
        .read(|session| export_response(&session.store, query.app.as_deref(), None, format))
        .await
}

/// Scoped export used by the UI: `{scope, aliases?, format}`.
///
/// `scope` is either `"all"` or an application name; `aliases` restricts the
/// output to the selected secret aliases.
pub(super) async fn export_secrets_post(
    State(state): State<Arc<AppState>>,
    Json(body): Json<ExportRequest>,
) -> Result<Response, ApiError> {
    let format = TransferFormat::parse(&body.format).map_err(ApiError::from)?;
    let app = match body.scope.trim() {
        "all" => None,
        "" => {
            return Err(ApiError::bad_request(
                "scope must be \"all\" or an application name",
            ));
        }
        app_name => Some(app_name.to_string()),
    };
    state
        .read(|session| {
            export_response(
                &session.store,
                app.as_deref(),
                body.aliases.as_deref(),
                format,
            )
        })
        .await
}

pub(super) async fn import_secrets(
    State(state): State<Arc<AppState>>,
    mut multipart: Multipart,
) -> Result<Json<serde_json::Value>, ApiError> {
    let mut file_name = None;
    let mut file_bytes = None;
    let mut format = None;
    let mut target_app = None;

    while let Some(field) = multipart.next_field().await.map_err(|error| {
        ApiError::bad_request(format!("failed to read multipart payload: {error}"))
    })? {
        let name = field.name().unwrap_or_default().to_string();
        match name.as_str() {
            "file" => {
                file_name = field.file_name().map(ToOwned::to_owned);
                file_bytes = Some(field.bytes().await.map_err(|error| {
                    ApiError::bad_request(format!("failed to read upload: {error}"))
                })?);
            }
            "format" => {
                let value = field.text().await.map_err(|error| {
                    ApiError::bad_request(format!("failed to read format field: {error}"))
                })?;
                let trimmed = value.trim();
                if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("auto") {
                    format = Some(trimmed.to_string());
                }
            }
            "app" => {
                let value = field.text().await.map_err(|error| {
                    ApiError::bad_request(format!("failed to read app field: {error}"))
                })?;
                let trimmed = value.trim();
                if !trimmed.is_empty() {
                    target_app = Some(trimmed.to_string());
                }
            }
            _ => {}
        }
    }

    let file_bytes = file_bytes.ok_or_else(|| ApiError::bad_request("missing file upload"))?;
    let text = std::str::from_utf8(&file_bytes).map_err(|error| {
        ApiError::bad_request(format!("uploaded file must be valid UTF-8 text: {error}"))
    })?;
    let explicit_format = format
        .as_deref()
        .map(TransferFormat::parse)
        .transpose()
        .map_err(ApiError::from)?;

    let summary = state
        .write(|session| {
            transfer::import_text(
                &mut session.store,
                text,
                ImportOptions {
                    format: explicit_format,
                    source_name: file_name.as_deref(),
                    target_app: target_app.as_deref(),
                },
            )
            .map_err(ApiError::from)
        })
        .await?;

    Ok(Json(serde_json::json!({
        "status": "imported",
        "summary": summary,
    })))
}
