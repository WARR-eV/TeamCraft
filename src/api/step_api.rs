//! An Inventor part as a STEP file, made from its exact solid.

use super::*;
use crate::services::step_export;

/// `GET /api/v1/files/{id}/step`: the current version as STEP (AP214,
/// millimetres); logged like a download of the file.
pub(super) async fn file_step(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    log: AccessCtx,
    Path(id): Path<Uuid>,
) -> AppResult<Response> {
    let export = step_export::for_file(&st, &me, id).await?;
    web::step_response(&st, &me, &log, export).await
}

/// `GET /api/v1/file-versions/{id}/step`: the same for one version.
pub(super) async fn version_step(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    log: AccessCtx,
    Path(id): Path<Uuid>,
) -> AppResult<Response> {
    let export = step_export::for_version(&st, &me, id).await?;
    web::step_response(&st, &me, &log, export).await
}
