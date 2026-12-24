//! Project groups: list, create, members, visibility and numbering.

use super::*;
use crate::domain::{ArchivedFilter, Role};

// ---------------------------------------------------------------------------
// Projects
// ---------------------------------------------------------------------------

pub(super) async fn list_projects(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
) -> AppResult<Json<Value>> {
    Ok(Json(json!(projects::list(&st.db, &me, false).await?)))
}

/// Groups without a present manager (#173 step 7) – administrators.
pub(super) async fn project_manager_gaps(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
) -> AppResult<Json<Value>> {
    let gaps = crate::services::manager_gaps::list(&st.db, &me).await?;
    Ok(Json(json!({
        "stale_days": crate::services::manager_gaps::STALE_DAYS,
        "groups": crate::services::manager_gaps::to_json(&gaps),
    })))
}

#[derive(Deserialize)]
pub(super) struct CreateProject {
    code: String,
    name: String,
    #[serde(default)]
    description: String,
    oidc_group: Option<String>,
    /// `internal` (default) or `restricted`.
    visibility: Option<String>,
}

pub(super) async fn create_project(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    ApiJson(body): ApiJson<CreateProject>,
) -> AppResult<Response> {
    let project = projects::create(
        &st.db,
        &me,
        &body.code,
        &body.name,
        &body.description,
        body.oidc_group.as_deref(),
        parse_visibility(body.visibility.as_deref().unwrap_or("internal"))?,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(json!(project))).into_response())
}

pub(super) fn parse_visibility(raw: &str) -> AppResult<ProjectVisibility> {
    ProjectVisibility::parse(raw)
        .ok_or_else(|| AppError::BadRequest("visibility must be internal or restricted.".into()))
}

#[derive(Deserialize)]
pub(super) struct SetVisibility {
    visibility: String,
}

/// `PUT /api/v1/projects/{code}/visibility` – managers of the group, admins.
pub(super) async fn set_project_visibility(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(code): Path<String>,
    ApiJson(body): ApiJson<SetVisibility>,
) -> AppResult<Json<Value>> {
    let project = projects::get_by_code_for_management(&st.db, &me, &code).await?;
    let visibility = parse_visibility(&body.visibility)?;
    Ok(Json(json!(
        projects::set_visibility(&st.db, &me, project.id, visibility).await?
    )))
}

pub(super) async fn project_members(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(code): Path<String>,
) -> AppResult<Json<Value>> {
    let project = projects::get_by_code_for_management(&st.db, &me, &code).await?;
    Ok(Json(json!(projects::members(&st.db, project.id).await?)))
}

#[derive(Deserialize)]
pub(super) struct AddMember {
    username: String,
    #[serde(default)]
    manager: bool,
}

pub(super) async fn add_project_member(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(code): Path<String>,
    ApiJson(body): ApiJson<AddMember>,
) -> AppResult<Response> {
    let project = projects::get_by_code_for_management(&st.db, &me, &code).await?;
    let member =
        projects::add_member(&st.db, &me, project.id, &body.username, body.manager).await?;
    Ok((StatusCode::CREATED, Json(json!(member))).into_response())
}

#[derive(Deserialize)]
pub(super) struct NumberingQuery {
    scheme: Option<String>,
}

pub(super) async fn project_numbering(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(code): Path<String>,
    Query(q): Query<NumberingQuery>,
) -> AppResult<Json<Value>> {
    let project = projects::get_by_code(&st.db, &me, &code).await?;
    let preview = projects::numbering_preview(&st.db, &project, q.scheme.as_deref()).await?;
    Ok(Json(json!(preview)))
}

#[derive(Deserialize)]
pub(super) struct SetNumbering {
    #[serde(default)]
    scheme: Option<String>,
}

pub(super) async fn set_project_numbering(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(code): Path<String>,
    ApiJson(body): ApiJson<SetNumbering>,
) -> AppResult<Json<Value>> {
    let project = projects::get_by_code(&st.db, &me, &code).await?;
    let project = projects::set_number_scheme(
        &st.db,
        &me,
        project.id,
        body.scheme.as_deref().unwrap_or(""),
    )
    .await?;
    let preview = projects::numbering_preview(&st.db, &project, None).await?;
    Ok(Json(json!({ "project": project, "numbering": preview })))
}

/// `GET /api/v1/projects/{code}/policy` – managers and admins: how
/// administrators read the group, and the elevation history.
pub(super) async fn project_policy_get(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(code): Path<String>,
) -> AppResult<Json<Value>> {
    let project = projects::get_by_code_for_management(&st.db, &me, &code).await?;
    Ok(Json(json!(
        project_policy::get(&st.db, &me, project.id).await?
    )))
}

#[derive(Deserialize)]
pub(super) struct SetPolicy {
    admin_read: Option<String>,
    /// Interface name (`api_tokens`, `mcp`, `assistant`, `webhooks`,
    /// `packages`, `notification_content`, `external_llm`, `desktop_sync`) to allowed.
    interfaces: Option<std::collections::BTreeMap<String, bool>>,
    read_log: Option<bool>,
    /// 1 to 36500 days; `0` removes the retention (the log is kept until
    /// purged by hand).
    log_retention_days: Option<i32>,
    /// The access review is due every this many days (1 to 3650); `0`
    /// removes the schedule.
    review_interval_days: Option<i32>,
    /// Conditions on membership: `[{claim, values}]` from the last single
    /// sign-on (`[]` removes them).
    required_claims: Option<Vec<membership_conditions::ClaimCondition>>,
    /// Client address ranges (CIDR); `[]` = any address.
    allowed_networks: Option<Vec<String>>,
    /// Hours after signing in that the group stays visible; `0` removes it.
    max_signin_age_hours: Option<i32>,
}

/// `PUT /api/v1/projects/{code}/policy` – managers and admins. Every field
/// is optional; what is left out stays as it is.
pub(super) async fn project_policy_set(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    origin: crate::auth::Origin,
    Path(code): Path<String>,
    ApiJson(body): ApiJson<SetPolicy>,
) -> AppResult<Json<Value>> {
    let project = projects::get_by_code_for_management(&st.db, &me, &code).await?;
    let mode = body
        .admin_read
        .as_deref()
        .map(|raw| {
            AdminRead::parse(raw).ok_or_else(|| {
                AppError::BadRequest("admin_read must be implicit, with_reason or none.".into())
            })
        })
        .transpose()?;
    let mut update = project_policy::AccessUpdate {
        read_log: body.read_log,
        log_retention_days: body.log_retention_days.map(|d| (d != 0).then_some(d)),
        review_interval_days: body.review_interval_days.map(|d| (d != 0).then_some(d)),
        ..Default::default()
    };
    for (name, allowed) in body.interfaces.iter().flatten() {
        let interface = project_policy::Interface::parse(name).ok_or_else(|| {
            AppError::BadRequest(format!(
                "Unknown interface '{name}': use api_tokens, mcp, assistant, webhooks, packages, notification_content, external_llm or desktop_sync."
            ))
        })?;
        update.interfaces.push((interface, *allowed));
    }
    let access_changes = !update.interfaces.is_empty()
        || update.read_log.is_some()
        || update.log_retention_days.is_some()
        || update.review_interval_days.is_some();
    let conditions = membership_conditions::ConditionsUpdate {
        required_claims: body.required_claims,
        allowed_networks: body.allowed_networks,
        max_signin_age_hours: body.max_signin_age_hours.map(|h| (h != 0).then_some(h)),
    };
    let condition_changes = conditions.required_claims.is_some()
        || conditions.allowed_networks.is_some()
        || conditions.max_signin_age_hours.is_some();
    if mode.is_none() && !access_changes && !condition_changes {
        return Err(AppError::BadRequest(
            "Give admin_read, interfaces, read_log, log_retention_days, review_interval_days, \
             required_claims, allowed_networks or max_signin_age_hours."
                .into(),
        ));
    }
    if let Some(mode) = mode {
        project_policy::set_admin_read(&st.db, &me, project.id, mode).await?;
    }
    if access_changes {
        project_policy::set_access(&st.db, &me, project.id, update).await?;
    }
    if condition_changes {
        membership_conditions::set(&st.db, &me, project.id, conditions, &origin).await?;
    }
    Ok(Json(json!(
        project_policy::get(&st.db, &me, project.id).await?
    )))
}

/// `GET /api/v1/projects/{code}/access-log` – managers and admins: who read
/// or downloaded what (groups with a read log), newest first, one page;
/// `next` is the `before` of the following page (`null` on the last).
/// Filters: `user`, `kind`, `channel`, `object`, `since`, `until`
/// (RFC 3339 or `YYYY-MM-DD`), `limit`.
pub(super) async fn project_access_log(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(code): Path<String>,
    Query(q): Query<access_log::FilterQuery>,
) -> AppResult<Json<Value>> {
    let project = projects::get_by_code_for_management(&st.db, &me, &code).await?;
    let page = access_log::page(&st.db, &me, project.id, &q.parse()?).await?;
    Ok(Json(json!({ "entries": page.entries, "next": page.next })))
}

/// `GET /api/v1/projects/{code}/checkouts` – who holds which lock in the
/// group, grouped per holder (#428): administrators and the group's managers.
pub(super) async fn project_checkouts(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(code): Path<String>,
) -> AppResult<Json<Value>> {
    let project = projects::get_by_code_for_management(&st.db, &me, &code).await?;
    let overview = crate::services::lock_overview::for_project(&st.db, &me, project.id).await?;
    Ok(Json(json!(overview)))
}

/// `GET /api/v1/projects/{code}/review-policy` – anybody who sees the group.
pub(super) async fn review_policy_get(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(code): Path<String>,
) -> AppResult<Json<Value>> {
    let project = projects::get_by_code(&st.db, &me, &code).await?;
    Ok(Json(json!(
        project_policy::get_review_policy(&st.db, &me, project.id).await?
    )))
}

#[derive(Deserialize)]
pub(super) struct SetReviewPolicy {
    /// Empty or null: all reviewers must approve.
    #[serde(default)]
    min_approvals: Option<i32>,
    #[serde(default)]
    required_reviewers: Vec<String>,
    /// Code of the role group (empty or null: none).
    #[serde(default)]
    role_group: Option<String>,
    /// Obsolete and supersede only through a change order (omitted: unchanged).
    #[serde(default)]
    obsolete_requires_change: Option<bool>,
    /// The requester of a change request does not decide it (omitted: unchanged).
    #[serde(default)]
    requester_cannot_decide: Option<bool>,
    /// "Use as is" deviations need a reviewer's confirmation (omitted: unchanged).
    #[serde(default)]
    concessions_need_review: Option<bool>,
}

/// `PUT /api/v1/projects/{code}/review-policy` – managers and admins.
pub(super) async fn review_policy_set(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(code): Path<String>,
    ApiJson(body): ApiJson<SetReviewPolicy>,
) -> AppResult<Json<Value>> {
    let project = projects::get_by_code_for_management(&st.db, &me, &code).await?;
    let input = project_policy::ReviewPolicyInput {
        min_approvals: body.min_approvals,
        required_usernames: body.required_reviewers,
        role_group_code: body.role_group,
        obsolete_requires_change: body.obsolete_requires_change,
        requester_cannot_decide: body.requester_cannot_decide,
        concessions_need_review: body.concessions_need_review,
    };
    Ok(Json(json!(
        project_policy::set_review_policy(&st.db, &me, project.id, &input).await?
    )))
}

#[derive(Deserialize)]
pub(super) struct Elevate {
    reason: String,
}

/// `POST /api/v1/projects/{code}/elevations` – administrators, policy
/// `with_reason`: opens a time-limited, audited access.
pub(super) async fn project_elevate(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(code): Path<String>,
    ApiJson(body): ApiJson<Elevate>,
) -> AppResult<Response> {
    me.require(Role::Admin)?;
    let project = projects::get_by_code_for_management(&st.db, &me, &code).await?;
    let e = project_policy::elevate(&st.db, &me, project.id, &body.reason).await?;
    Ok((StatusCode::CREATED, Json(json!(e))).into_response())
}

/// `DELETE /api/v1/projects/{code}/elevations` – ends the running elevation.
pub(super) async fn project_elevation_end(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(code): Path<String>,
) -> AppResult<StatusCode> {
    me.require(Role::Admin)?;
    let project = projects::get_by_code_for_management(&st.db, &me, &code).await?;
    project_policy::end_elevation(&st.db, &me, project.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub(super) struct ReviewQuery {
    /// `json` (default) or `csv`.
    format: Option<String>,
}

/// `GET /api/v1/projects/{code}/access-review` – managers and admins: the
/// access report of a restricted group (members, source, last sign-in,
/// administrator policy, elevations, confirmed reviews) as JSON, or CSV with
/// `?format=csv`.
pub(super) async fn project_access_review(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(code): Path<String>,
    Query(q): Query<ReviewQuery>,
) -> AppResult<Response> {
    let project = projects::get_by_code_for_management(&st.db, &me, &code).await?;
    let report = access_review::report(&st.db, &me, project.id).await?;
    match q.format.as_deref() {
        None | Some("json") => Ok(Json(json!(report)).into_response()),
        Some("csv") => Ok((
            [(
                axum::http::header::CONTENT_TYPE,
                "text/csv; charset=utf-8".to_string(),
            )],
            access_review::to_csv(&report),
        )
            .into_response()),
        Some(_) => Err(AppError::BadRequest("format must be json or csv.".into())),
    }
}

#[derive(Deserialize)]
pub(super) struct ConfirmReview {
    #[serde(default)]
    note: String,
}

/// `POST /api/v1/projects/{code}/access-review` – managers and admins:
/// confirms (audited, dated) that the access was reviewed.
pub(super) async fn project_access_review_confirm(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(code): Path<String>,
    ApiJson(body): ApiJson<ConfirmReview>,
) -> AppResult<Response> {
    let project = projects::get_by_code_for_management(&st.db, &me, &code).await?;
    let r = access_review::confirm(&st.db, &me, project.id, &body.note).await?;
    Ok((StatusCode::CREATED, Json(json!(r))).into_response())
}

/// `GET /api/v1/projects/{code}/access-review/{review_id}` – the member list
/// as it was when a review was confirmed.
pub(super) async fn project_access_review_snapshot(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path((code, review_id)): Path<(String, Uuid)>,
) -> AppResult<Json<Value>> {
    let project = projects::get_by_code_for_management(&st.db, &me, &code).await?;
    Ok(Json(
        access_review::snapshot(&st.db, &me, project.id, review_id).await?,
    ))
}

// ---------------------------------------------------------------------------
// File browser
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub(super) struct FolderQuery {
    /// Folder inside the group (`chassis/brackets`); empty = the top.
    folder: Option<String>,
    /// `include`: also the archived items, for the managers of the group and
    /// administrators; ignored for everybody else (#652).
    archived: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
}

/// `GET /api/v1/projects/{code}/files?folder=` – one folder of a project
/// group: its sub-folders and its files (see `services::folders`). The answer
/// says whether archived items are listed (`archived_shown`) and whether the
/// caller may have them listed (`can_show_archived`).
pub(super) async fn project_files(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(code): Path<String>,
    Query(q): Query<FolderQuery>,
) -> AppResult<Json<Value>> {
    let project = projects::get_by_code(&st.db, &me, &code).await?;
    let folder = domain::normalize_folder(q.folder.as_deref().unwrap_or(""))?;
    let page = Page::new(q.limit, q.offset);
    let archived = ArchivedFilter::parse_opt(q.archived.as_deref()) == ArchivedFilter::Include;
    Ok(Json(json!(
        folders::level(&st.db, &me, project.id, &folder, page, archived).await?
    )))
}

/// `GET /api/v1/projects/{code}/size` – what a whole-group *Get* copies at
/// most: items, and files and bytes of the latest and of the latest released
/// revisions (#422, see `services::folders::group_size`).
pub(super) async fn project_size(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(code): Path<String>,
) -> AppResult<Json<Value>> {
    let project = projects::get_by_code(&st.db, &me, &code).await?;
    Ok(Json(json!(
        folders::group_size(&st.db, &me, project.id).await?
    )))
}

/// `GET /api/v1/projects/{code}/cad-setup` – the CAD setup the group keeps
/// (read-only, #422): its default CAD program and its Inventor project
/// files (see `services::folders::project_files`).
pub(super) async fn project_cad_setup(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(code): Path<String>,
) -> AppResult<Json<Value>> {
    let project = projects::get_by_code(&st.db, &me, &code).await?;
    let files = folders::project_files(&st.db, &me, project.id).await?;
    Ok(Json(json!({
        "default_cad": project.default_cad,
        "default_cad_version": project.default_cad_version,
        "project_files": files,
        "more": files.len() as i64 >= folders::MAX_PROJECT_FILES,
    })))
}

#[derive(Deserialize)]
pub(super) struct FolderBody {
    /// Folder inside the group (`chassis/brackets`), not empty.
    path: String,
}

/// `GET /api/v1/projects/{code}/folders` – every folder of the group (of
/// files, of items and the ones created on purpose, with the folders above
/// them), for the desktop app to compare new local folders with.
pub(super) async fn project_folders(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(code): Path<String>,
) -> AppResult<Json<Value>> {
    let project = projects::get_by_code(&st.db, &me, &code).await?;
    Ok(Json(
        json!({ "folders": folders::all(&st.db, &me, project.id).await? }),
    ))
}

/// `POST /api/v1/projects/{code}/folders` `{path}` – creates a folder that is
/// listed while it is still empty; 201 when created, 200 when it existed.
pub(super) async fn create_project_folder(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(code): Path<String>,
    ApiJson(body): ApiJson<FolderBody>,
) -> AppResult<Response> {
    let project = projects::get_by_code(&st.db, &me, &code).await?;
    let created = folders::create(&st.db, &me, project.id, &body.path).await?;
    let path = domain::normalize_folder(&body.path)?;
    let status = if created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(json!({ "path": path, "created": created }))).into_response())
}

/// `DELETE /api/v1/projects/{code}/folders?path=` – removes a folder created
/// on purpose (and the created ones below it); files are never touched.
pub(super) async fn remove_project_folder(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(code): Path<String>,
    Query(q): Query<FolderBody>,
) -> AppResult<Json<Value>> {
    let project = projects::get_by_code(&st.db, &me, &code).await?;
    let removed = folders::remove(&st.db, &me, project.id, &q.path).await?;
    Ok(Json(json!({ "removed": removed })))
}

#[derive(Deserialize)]
pub(super) struct FileCheckBody {
    /// The files to check (1 to `file_check::MAX_FILES`).
    files: Vec<file_check::Wanted>,
}

/// `POST /api/v1/projects/{code}/file-check` – read-only: what the group
/// already has for files that are about to become new items – a current file
/// at the same place, of the same name, with the same content (issue #359,
/// see `services::file_check`).
pub(super) async fn project_file_check(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(code): Path<String>,
    ApiJson(body): ApiJson<FileCheckBody>,
) -> AppResult<Json<Value>> {
    let project = projects::get_by_code(&st.db, &me, &code).await?;
    let checked = file_check::check(&st.db, &me, project.id, &body.files).await?;
    Ok(Json(json!({ "files": checked })))
}

#[derive(Deserialize)]
pub(super) struct SetDefaultCad {
    /// Format family (`inventor`, `solidworks`, …); empty or absent = none.
    #[serde(default)]
    program: Option<String>,
    /// Version of the program (`2026`); empty or absent = any version.
    #[serde(default)]
    version: Option<String>,
}

/// `PUT /api/v1/projects/{code}/default-cad` – managers and admins: the CAD
/// program TeamCraft Desktop opens the group's files with.
pub(super) async fn set_project_default_cad(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(code): Path<String>,
    ApiJson(body): ApiJson<SetDefaultCad>,
) -> AppResult<Json<Value>> {
    let project = projects::get_by_code(&st.db, &me, &code).await?;
    let project = projects::set_default_cad(
        &st.db,
        &me,
        project.id,
        body.program.as_deref().unwrap_or(""),
        body.version.as_deref().unwrap_or(""),
    )
    .await?;
    Ok(Json(json!(project)))
}
