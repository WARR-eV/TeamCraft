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

/// 3D preview mesh of the current version (binary `TCMESH01`, see `mesh`;
/// with `?instances=1` an assembly comes as `TCMESH02`, see `mesh::Instanced`).
pub(super) async fn file_mesh(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(id): Path<Uuid>,
    axum::extract::Query(query): axum::extract::Query<web::MeshQuery>,
    headers: axum::http::HeaderMap,
) -> AppResult<Response> {
    let file = files::get(&st.db, &me, id).await?;
    let sha = file.sha256.clone();
    web::mesh_response(&st, &me, &file, &sha, &headers, &query).await
}

/// The stacked board view of a revision as JSON.
pub(super) async fn revision_board(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(id): Path<Uuid>,
) -> AppResult<Response> {
    web::board_response(&st, &me, id).await
}

/// 2D preview of a drawing as JSON.
pub(super) async fn file_drawing(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(id): Path<Uuid>,
    headers: axum::http::HeaderMap,
) -> AppResult<Response> {
    let file = files::get(&st.db, &me, id).await?;
    web::drawing_response(&st, &file, &file.sha256, &headers).await
}

/// 2D preview of a drawing of a file version.
pub(super) async fn version_drawing(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(id): Path<Uuid>,
    headers: axum::http::HeaderMap,
) -> AppResult<Response> {
    let (version, _) = files::get_version(&st.db, &me, id).await?;
    let file = files::get(&st.db, &me, version.file_id).await?;
    web::drawing_response(&st, &file, &version.sha256, &headers).await
}

/// 3D preview mesh of a file version.
pub(super) async fn version_mesh(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(id): Path<Uuid>,
    axum::extract::Query(query): axum::extract::Query<web::MeshQuery>,
    headers: axum::http::HeaderMap,
) -> AppResult<Response> {
    let (version, _) = files::get_version(&st.db, &me, id).await?;
    let file = files::get(&st.db, &me, version.file_id).await?;
    web::mesh_response(&st, &me, &file, &version.sha256, &headers, &query).await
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

/// The design views of an Inventor assembly as JSON: the active one (null
/// when the file names none of its views) and every view, the primary one
/// first, with the number of top-level components it hides. A file without
/// design views TeamCraft reads (another format, an older Inventor assembly)
/// has none. The model states are those of a file with several (empty
/// otherwise), the active one `null` when it cannot be told
/// (`docs/src/research/inventor-model-states.md`).
pub(crate) fn design_views_json(
    views: Option<crate::invplace::DesignViews>,
    states: Option<crate::invstates::ModelStates>,
) -> Value {
    let views = views.unwrap_or_default();
    json!({
        "active": views.active,
        "views": views.views.iter().map(|view| json!({
            "name": view.name,
            "hidden": view.hidden_components(),
        })).collect::<Vec<_>>(),
        "model_states": states.iter().flat_map(|s| &s.states).map(|state| json!({
            "name": state.name,
        })).collect::<Vec<_>>(),
        "active_model_state": states.as_ref().and_then(|s| s.active()),
    })
}

/// `GET /files/{id}/design-views`: the design views of the current version
/// (choose one with `?view=` on `/files/{id}/mesh`).
pub(super) async fn file_design_views(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    let file = files::get(&st.db, &me, id).await?;
    let views = crate::services::assemblies::design_views(&st, &file.sha256, &file.format).await?;
    let states = crate::services::assemblies::model_states(&st, &file.sha256, &file.format).await?;
    Ok(Json(design_views_json(views, states)))
}

/// `GET /file-versions/{id}/design-views`: the design views of one version.
pub(super) async fn version_design_views(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    let (version, _) = files::get_version(&st.db, &me, id).await?;
    let file = files::get(&st.db, &me, version.file_id).await?;
    let views =
        crate::services::assemblies::design_views(&st, &version.sha256, &file.format).await?;
    let states =
        crate::services::assemblies::model_states(&st, &version.sha256, &file.format).await?;
    Ok(Json(design_views_json(views, states)))
}

/// `GET /files/{id}/other-state`: the components of an assembly preview that
/// may be shown in another model state (the note of the 3D viewer), with
/// `?view=` and `?model_state=` of the preview. Only files the caller may see
/// are in the preview, so only those are named.
pub(super) async fn file_other_state(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(id): Path<Uuid>,
    axum::extract::Query(query): axum::extract::Query<web::MeshQuery>,
) -> AppResult<Json<Value>> {
    let file = files::get(&st.db, &me, id).await?;
    other_state(&st, &me, &file, &file.sha256, &query).await
}

/// `GET /file-versions/{id}/other-state`: the same for one version.
pub(super) async fn version_other_state(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(id): Path<Uuid>,
    axum::extract::Query(query): axum::extract::Query<web::MeshQuery>,
) -> AppResult<Json<Value>> {
    let (version, _) = files::get_version(&st.db, &me, id).await?;
    let file = files::get(&st.db, &me, version.file_id).await?;
    other_state(&st, &me, &file, &version.sha256, &query).await
}

/// `GET /files/{id}/components`: what an Inventor assembly places on its top
/// level in a model state and a design view, with the state and the view it
/// gives each component (`?view=` and `?model_state=` as for the preview).
/// Only items the caller may see are named.
pub(super) async fn file_components(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(id): Path<Uuid>,
    axum::extract::Query(query): axum::extract::Query<web::MeshQuery>,
) -> AppResult<Json<Value>> {
    let file = files::get(&st.db, &me, id).await?;
    components(&st, &me, &file, &file.sha256, &query).await
}

/// `GET /file-versions/{id}/components`: the same for one version.
pub(super) async fn version_components(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(id): Path<Uuid>,
    axum::extract::Query(query): axum::extract::Query<web::MeshQuery>,
) -> AppResult<Json<Value>> {
    let (version, _) = files::get_version(&st.db, &me, id).await?;
    let file = files::get(&st.db, &me, version.file_id).await?;
    components(&st, &me, &file, &version.sha256, &query).await
}

async fn components(
    st: &AppState,
    me: &crate::auth::Actor,
    file: &crate::models::FileRecord,
    sha256: &str,
    query: &web::MeshQuery,
) -> AppResult<Json<Value>> {
    let found = crate::services::assemblies::components(
        st,
        me,
        file.revision_id,
        sha256,
        &file.format,
        query.view.as_deref(),
        query.model_state.as_deref(),
    )
    .await?;
    Ok(Json(json!(found)))
}

async fn other_state(
    st: &AppState,
    me: &crate::auth::Actor,
    file: &crate::models::FileRecord,
    sha256: &str,
    query: &web::MeshQuery,
) -> AppResult<Json<Value>> {
    let found = crate::services::assemblies::other_state(
        st,
        me,
        file.revision_id,
        sha256,
        &file.format,
        query.view.as_deref(),
        query.model_state.as_deref(),
    )
    .await?;
    Ok(Json(json!(found)))
}
