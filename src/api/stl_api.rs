//! A single part as an STL file (#608).

use axum::{body::Body, http::header};
use tokio_util::io::ReaderStream;

use super::*;
use crate::{services::stl_export, util};

#[derive(Deserialize)]
pub(super) struct StlQuery {
    /// Chord deviation in millimetres, for STEP parts.
    deviation: Option<String>,
}

/// `GET /api/v1/files/{id}/stl?deviation=<mm>`: the current version as
/// binary STL in millimetres; logged like a download of the file.
pub(super) async fn file_stl(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    log: AccessCtx,
    Path(id): Path<Uuid>,
    Query(query): Query<StlQuery>,
) -> AppResult<Response> {
    let export = stl_export::for_file(&st, &me, id, query.deviation.as_deref()).await?;
    web::log_file(&st, &log, &me, export.file.id, &export.file.filename).await?;
    let unreadable =
        |e: std::io::Error| AppError::Other(anyhow::anyhow!("cannot read the STL file: {e}"));
    let stl = tokio::fs::File::open(&export.path)
        .await
        .map_err(unreadable)?;
    let size = stl.metadata().await.map_err(unreadable)?.len();
    Response::builder()
        .header(header::CONTENT_TYPE, "model/stl")
        .header(header::CONTENT_LENGTH, size)
        .header(
            header::CONTENT_DISPOSITION,
            util::content_disposition(&export.filename),
        )
        .header(header::CACHE_CONTROL, "private, no-cache")
        .body(Body::from_stream(ReaderStream::new(stl)))
        .map_err(|e| AppError::Other(anyhow::anyhow!("building the STL response failed: {e}")))
}
