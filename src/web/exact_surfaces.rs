//! The exact surfaces of an Inventor part for *Measure* in the 3D viewer
//! (`services::exact_surfaces`), also of a part of an assembly.

use std::path::Path as FilePath;

use axum::{
    body::Body,
    extract::{Path, Query, State},
    http::{header, HeaderMap},
    response::Response,
};
use tokio_util::io::ReaderStream;
use uuid::Uuid;

use super::revisions::{accepts_gzip, gzip_body};
use crate::{
    auth::WebUser,
    error::{AppError, AppResult},
    services::exact_surfaces::{self, PartQuery},
    AppState,
};

/// `GET /file-versions/{id}/surfaces`.
pub async fn version_surfaces(
    State(st): State<AppState>,
    WebUser(me): WebUser,
    Path(id): Path<Uuid>,
    Query(query): Query<PartQuery>,
    headers: HeaderMap,
) -> AppResult<Response> {
    let (path, sha256) = exact_surfaces::for_version(&st, &me, id, &query).await?;
    surfaces_response(&path, &sha256, accepts_gzip(&headers)).await
}

/// Sends the surfaces (JSON); like the preview mesh they are not logged.
/// `sha256`: the file asked for, of a part of an assembly that assembly.
/// Shared with the REST API.
pub(crate) async fn surfaces_response(
    path: &FilePath,
    sha256: &str,
    gzip: bool,
) -> AppResult<Response> {
    let file = tokio::fs::File::open(path)
        .await
        .map_err(|e| AppError::Other(anyhow::anyhow!("cannot open the exact surfaces: {e}")))?;
    let response = Response::builder()
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::CACHE_CONTROL, "private, no-cache")
        .header(header::VARY, "accept-encoding")
        .header("x-content-sha256", sha256);
    let built = if gzip {
        response
            .header(header::CONTENT_ENCODING, "gzip")
            .body(gzip_body(file.into_std().await))
    } else {
        response.body(Body::from_stream(ReaderStream::new(file)))
    };
    built.map_err(|e| AppError::Other(anyhow::anyhow!("building the response failed: {e}")))
}
