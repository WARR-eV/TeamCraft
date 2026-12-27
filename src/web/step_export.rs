//! *Export STEP* of the 3D preview page: an Inventor part as a STEP file,
//! made from its exact solid (`services::step_export`).

use axum::{
    body::Body,
    extract::{Path, State},
    http::header,
    response::Response,
};
use tokio_util::io::ReaderStream;
use uuid::Uuid;

use super::log_file;
use crate::{
    auth::{Actor, WebUser},
    error::{AppError, AppResult},
    services::{
        access_log::AccessCtx,
        step_export::{self, StepExport},
    },
    util, AppState,
};

/// The response header with what the user has to know about the file.
const NOTE_HEADER: &str = "x-teamcraft-note";

/// `GET /file-versions/{id}/step`.
pub async fn version_step(
    State(st): State<AppState>,
    WebUser(me): WebUser,
    log: AccessCtx,
    Path(id): Path<Uuid>,
) -> AppResult<Response> {
    let export = step_export::for_version(&st, &me, id).await?;
    step_response(&st, &me, &log, export).await
}

/// Sends the STEP file, with a note in [`NOTE_HEADER`] when there is one;
/// logged like a download of the file it is made from. Shared with the REST
/// API.
pub(crate) async fn step_response(
    st: &AppState,
    me: &Actor,
    log: &AccessCtx,
    export: StepExport,
) -> AppResult<Response> {
    log_file(st, log, me, export.file.id, &export.file.filename).await?;
    let unreadable =
        |e: std::io::Error| AppError::Other(anyhow::anyhow!("cannot read the STEP file: {e}"));
    let step = tokio::fs::File::open(&export.path)
        .await
        .map_err(unreadable)?;
    let size = step.metadata().await.map_err(unreadable)?.len();
    let mut response = Response::builder();
    if let Some(note) = export.note {
        response = response.header(NOTE_HEADER, note);
    }
    response
        .header(header::CONTENT_TYPE, "model/step")
        .header(header::CONTENT_LENGTH, size)
        .header(
            header::CONTENT_DISPOSITION,
            util::content_disposition(&export.filename),
        )
        .header(header::CACHE_CONTROL, "private, no-cache")
        .body(Body::from_stream(ReaderStream::new(step)))
        .map_err(|e| AppError::Other(anyhow::anyhow!("building the STEP response failed: {e}")))
}
