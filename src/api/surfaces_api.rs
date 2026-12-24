//! The exact surfaces under the 3D preview of an Inventor part.

use axum::http::HeaderMap;

use super::*;
use crate::services::exact_surfaces;

/// `GET /api/v1/files/{id}/surfaces`: of the current version, for the
/// triangles of its preview mesh.
pub(super) async fn file_surfaces(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> AppResult<Response> {
    let (path, sha256) = exact_surfaces::for_file(&st, &me, id).await?;
    web::surfaces_response(&path, &sha256, web::accepts_gzip(&headers)).await
}

/// `GET /api/v1/file-versions/{id}/surfaces`: the same for one version.
pub(super) async fn version_surfaces(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> AppResult<Response> {
    let (path, sha256) = exact_surfaces::for_version(&st, &me, id).await?;
    web::surfaces_response(&path, &sha256, web::accepts_gzip(&headers)).await
}
