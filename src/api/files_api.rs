//! Files of a revision: versions, previews, downloads and metadata.

use super::*;

// ---------------------------------------------------------------------------
// Files
// ---------------------------------------------------------------------------

pub(super) async fn list_files(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path((number, code)): Path<(String, String)>,
) -> AppResult<Json<Value>> {
    let rev = revision_at(&st, &me, &number, &code).await?;
    Ok(Json(json!(files::list(&st.db, &me, rev.id).await?)))
}

#[derive(Deserialize)]
pub(super) struct CurrentBody {
    ids: Vec<Uuid>,
}

/// `POST /api/v1/files/current` `{ids: [...]}`: the current version and
/// SHA-256 of each file the caller may read (at most
/// `files::MAX_CURRENT` ids; unknown and hidden files are left out) – the
/// desktop app checks every file of its working folder for a newer version
/// in one request (#593).
pub(super) async fn current_files(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    ApiJson(body): ApiJson<CurrentBody>,
) -> AppResult<Json<Value>> {
    let files = files::current_versions(&st.db, &me, &body.ids).await?;
    Ok(Json(json!({ "files": files })))
}

pub(super) async fn upload_files(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path((number, code)): Path<(String, String)>,
    mut multipart: Multipart,
) -> AppResult<Response> {
    let rev = revision_at(&st, &me, &number, &code).await?;
    let stored = web::upload_files(&st, &me, rev.id, &mut multipart).await?;
    let mut records = Vec::with_capacity(stored.len());
    for s in &stored {
        records.push(files::get(&st.db, &me, s.file_id).await?);
    }
    Ok((StatusCode::CREATED, Json(json!(records))).into_response())
}

pub(super) async fn file_versions(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    Ok(Json(json!(files::versions(&st.db, &me, id).await?)))
}

#[derive(Deserialize)]
pub(super) struct RestoreBody {
    version: i32,
}

pub(super) async fn restore_file(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(id): Path<Uuid>,
    ApiJson(body): ApiJson<RestoreBody>,
) -> AppResult<Json<Value>> {
    Ok(Json(json!(
        files::restore_version(&st.db, &me, id, body.version).await?
    )))
}

pub(super) async fn download_version(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    log: AccessCtx,
    Path(id): Path<Uuid>,
    headers: axum::http::HeaderMap,
) -> AppResult<Response> {
    web::version_response(&st, &me, &log, id, &headers).await
}

/// 3D preview mesh of the current version (binary `TCMESH01`, see `mesh`).
pub(super) async fn file_mesh(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(id): Path<Uuid>,
    headers: axum::http::HeaderMap,
) -> AppResult<Response> {
    let file = files::get(&st.db, &me, id).await?;
    let sha = file.sha256.clone();
    web::mesh_response(&st, &me, &file, &sha, web::accepts_gzip(&headers)).await
}

/// 3D preview mesh of a file version.
pub(super) async fn version_mesh(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(id): Path<Uuid>,
    headers: axum::http::HeaderMap,
) -> AppResult<Response> {
    let (version, _) = files::get_version(&st.db, &me, id).await?;
    let file = files::get(&st.db, &me, version.file_id).await?;
    web::mesh_response(
        &st,
        &me,
        &file,
        &version.sha256,
        web::accepts_gzip(&headers),
    )
    .await
}

pub(super) async fn file_meta(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    Ok(Json(json!(files::get(&st.db, &me, id).await?)))
}

#[derive(Deserialize)]
pub(super) struct UpdateFile {
    /// Folder inside the project group (`""` = top).
    folder: Option<String>,
    /// `all` (keep every version) or `latest` (keep only the newest one).
    retention: Option<String>,
}

/// Changes the folder and / or the version retention of a file while its
/// revision is checked out.
pub(super) async fn update_file(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(id): Path<Uuid>,
    ApiJson(body): ApiJson<UpdateFile>,
) -> AppResult<Json<Value>> {
    if body.folder.is_none() && body.retention.is_none() {
        return Err(AppError::BadRequest(
            "Give a folder and / or a retention (all or latest).".into(),
        ));
    }
    let retention = match body.retention.as_deref() {
        Some(raw) => Some(
            crate::domain::FileRetention::parse(raw)
                .ok_or_else(|| AppError::BadRequest("The retention is all or latest.".into()))?,
        ),
        None => None,
    };
    let mut file = None;
    if let Some(folder) = &body.folder {
        file = Some(files::set_folder(&st.db, &me, id, folder).await?);
    }
    if let Some(retention) = retention {
        file = Some(files::set_retention(&st.db, &me, id, retention).await?);
    }
    Ok(Json(json!(file)))
}

#[derive(Deserialize)]
pub(super) struct MoveFiles {
    /// `[{file, folder}]`: each file and the folder it gets in its group.
    files: Vec<crate::services::moves::Wanted>,
    /// `true`: only the preview – nothing moves.
    #[serde(default)]
    dry_run: bool,
}

/// `POST /api/v1/files/move` – moves files to other folders of their group,
/// all or none (`services::moves`); with `dry_run` the preview of the same
/// request. No check-out needed: a revision the caller could check out.
pub(super) async fn move_files(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    ApiJson(body): ApiJson<MoveFiles>,
) -> AppResult<Json<Value>> {
    let plan = if body.dry_run {
        crate::services::moves::preview(&st.db, &me, &body.files).await?
    } else {
        crate::services::moves::apply(&st.db, &me, &body.files).await?
    };
    Ok(Json(json!(plan)))
}

pub(super) async fn download(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    log: AccessCtx,
    Path(id): Path<Uuid>,
    headers: axum::http::HeaderMap,
) -> AppResult<Response> {
    web::file_response(&st, &me, &log, id, &headers).await
}

/// The preview image embedded in an Inventor, Solid Edge or SolidWorks file.
pub(super) async fn file_thumbnail(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(id): Path<Uuid>,
    headers: axum::http::HeaderMap,
) -> AppResult<Response> {
    web::thumbnail_response(&st, &me, id, &headers).await
}

/// The main thumbnail of a revision (#420), see `services::thumbnails`.
pub(super) async fn revision_thumbnail(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(id): Path<Uuid>,
    headers: axum::http::HeaderMap,
) -> AppResult<Response> {
    web::revision_thumbnail_response(&st, &me, id, &headers).await
}

pub(super) async fn delete_file(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    files::delete(&st.db, &me, id).await?;
    Ok(StatusCode::NO_CONTENT)
}
