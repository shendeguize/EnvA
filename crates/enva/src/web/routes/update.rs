//! Update check/apply endpoints.

use axum::Json;

use crate::update;
use crate::web::error::ApiError;
use crate::web::json::{UpdateApplyRequest, UpdateApplyResponse};

pub(super) async fn check_for_updates() -> Result<Json<update::UpdateCheck>, ApiError> {
    tokio::task::spawn_blocking(|| update::check_for_update(None))
        .await
        .map_err(|error| ApiError::from_join("Update check", error))?
        .map(Json)
        .map_err(ApiError::from)
}

pub(super) async fn apply_update(
    Json(body): Json<UpdateApplyRequest>,
) -> Result<Json<UpdateApplyResponse>, ApiError> {
    let version = body.version;
    let force = body.force;
    let outcome =
        tokio::task::spawn_blocking(move || update::update_binary(version.as_deref(), force))
            .await
            .map_err(|error| ApiError::from_join("Update", error))?
            .map_err(ApiError::from)?;

    match outcome {
        update::UpdateOutcome::Updated(result) => Ok(Json(UpdateApplyResponse {
            updated_version: result.updated_version,
            restart_required: true,
            message: "Update applied successfully. Please restart the Enva server.".into(),
        })),
        update::UpdateOutcome::AlreadyUpToDate { current_version } => {
            Ok(Json(UpdateApplyResponse {
                updated_version: current_version,
                restart_required: false,
                message: "Already up to date.".into(),
            }))
        }
    }
}
