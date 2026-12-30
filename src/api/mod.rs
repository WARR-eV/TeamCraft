//! JSON REST API (`/api/v1`). Authentication: `Authorization: Bearer <token>`
//! with a personal access token created on the account page.
//!
//! Items are addressed by their number and revisions by their code, e.g.
//! `GET /api/v1/items/PRT-000042/revisions/B`. The code `latest` selects the
//! newest revision.

mod archive_api;
mod as_built;
mod change_requests;
mod interchange_api;
mod personal;
mod simulations;
mod tokens_api;
pub(crate) mod uploads_api;
mod webhooks;

mod bom_api;
mod changes_api;
mod concurrency_api;
mod feed_api;
mod files_api;
mod items_api;
mod notifications_api;
mod people_api;
mod projects_api;
mod references_api;
mod step_api;
mod stl_api;
mod surfaces_api;

use axum::{
    extract::{DefaultBodyLimit, FromRequest, Multipart, Path, Query, Request, State},
    http::StatusCode,
    middleware::Next,
    response::{IntoResponse, Response},
    routing::{delete, get, patch, post, put},
    Json, Router,
};
use serde::{de::DeserializeOwned, Deserialize, Deserializer, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{
    auth::{Actor, ApiUser},
    domain::{
        self, AdminRead, ChangeStatus, Decision, ItemType, LifecycleState, LineAction, Priority,
        ProjectVisibility, ReferenceKind, RevisionRule,
    },
    error::{AppError, AppResult},
    models::Revision,
    services::{
        access_log::{self, AccessCtx},
        access_review, attributes, audit, bom, bom_references, changes, checkouts, desktop,
        file_check, files, folders, impacts, imports, items, mass_properties,
        membership_conditions, notifications, package, project_policy, projects, references,
        requests, reviewers, revisions, similar, stats, structure, uploads, users, workset, Page,
    },
    web, AppState,
};

use bom_api::*;
use changes_api::*;
use concurrency_api::*;
use files_api::*;
use items_api::*;
use notifications_api::*;
use projects_api::*;
use references_api::*;

pub fn router(state: &AppState) -> Router<AppState> {
    let upload_limit = usize::try_from(state.config.max_upload_bytes)
        .unwrap_or(usize::MAX)
        .saturating_add(1024 * 1024);
    let import_limit = imports::MAX_STEP_BYTES + 1024 * 1024;
    let attachment_limit = requests::MAX_ATTACHMENT_BYTES + 1024 * 1024;
    Router::new()
        .route("/", get(index))
        .route("/me", get(me))
        .route("/usage", post(usage_report))
        .route("/me/password", post(change_password))
        .route("/audit", get(audit_export))
        .route("/desktop/token", post(desktop_token))
        .route(
            "/tokens",
            get(tokens_api::list_tokens).post(tokens_api::create_token),
        )
        .route("/tokens/{id}", delete(tokens_api::revoke_token))
        .route("/users/suggest", get(people_api::people_suggest))
        .route("/users/{id}/overview", get(people_api::person_overview))
        .route("/users/{id}/holdings", get(user_holdings))
        .route("/users/{id}/offboard", post(user_offboard))
        .route("/worklist", get(worklist))
        .route("/feed", get(feed_api::feed_since))
        .route("/feed/stream", get(feed_api::feed_stream))
        .route("/activity", get(activity))
        .route("/worklist/checkin-all", post(checkin_all))
        .route("/checkouts", post(checkout_many))
        .route("/mcp", post(crate::mcp::http).get(crate::mcp::http_get))
        .route("/assistant", get(assistant_info).post(assistant_ask))
        .route(
            "/assistant/thread",
            get(assistant_thread).delete(assistant_thread_reset),
        )
        .route("/formats", get(formats))
        .route("/branding", get(branding_info))
        .route("/branding/name", put(branding_name_set))
        .route("/branding/{kind}", get(branding_logo))
        .route("/projects", get(list_projects).post(create_project))
        .route("/projects/manager-gaps", get(project_manager_gaps))
        .route("/projects/{code}/visibility", put(set_project_visibility))
        .route(
            "/projects/{code}/policy",
            get(project_policy_get).put(project_policy_set),
        )
        .route("/projects/{code}/access-log", get(project_access_log))
        .route("/projects/{code}/checkouts", get(project_checkouts))
        .route(
            "/projects/{code}/access-review",
            get(project_access_review).post(project_access_review_confirm),
        )
        .route(
            "/projects/{code}/access-review/{review_id}",
            get(project_access_review_snapshot),
        )
        .route(
            "/projects/{code}/review-policy",
            get(review_policy_get).put(review_policy_set),
        )
        .route(
            "/projects/{code}/elevations",
            post(project_elevate).delete(project_elevation_end),
        )
        .route(
            "/projects/{code}/members",
            get(project_members).post(add_project_member),
        )
        .route(
            "/projects/{code}/numbering",
            get(project_numbering).put(set_project_numbering),
        )
        .route("/projects/{code}/default-cad", put(set_project_default_cad))
        .route("/items", get(list_items).post(create_item))
        .route("/items/duplicates", get(item_duplicates))
        .route("/items/suggest", get(item_suggest))
        .route("/items/bulk", post(items_bulk))
        .route("/items/{number}", get(get_item).patch(update_item))
        .route("/attributes", get(list_attributes).post(create_attribute))
        .route("/attributes/{key}", patch(update_attribute))
        .route("/items/{number}/where-used", get(where_used))
        .route("/items/{number}/interchange", get(interchange_api::show))
        .route(
            "/items/{number}/alternates",
            post(interchange_api::add_alternate),
        )
        .route(
            "/items/{number}/alternates/{alternate}",
            delete(interchange_api::delete_alternate),
        )
        .route(
            "/items/{number}/supersession",
            put(interchange_api::supersede).delete(interchange_api::clear_supersession),
        )
        .route(
            "/items/{number}/replace",
            get(interchange_api::plan_replace).post(interchange_api::replace),
        )
        .route("/items/{number}/history", get(item_history))
        .route("/items/{number}/archive", get(archive_api::item_archive))
        .route("/items/{number}/trash", post(archive_api::item_trash))
        .route("/items/{number}/restore", post(archive_api::item_restore))
        .route("/archive/requests", get(archive_api::archive_requests))
        .route(
            "/archive/requests/{id}/decide",
            post(archive_api::archive_decide),
        )
        .route(
            "/archive/requests/{id}/withdraw",
            post(archive_api::archive_withdraw),
        )
        .route("/archive/lookup", post(archive_api::archive_lookup))
        .route("/items/{number}/impacts", get(item_impacts))
        .route(
            "/items/{number}/revisions/{code}/references",
            get(get_references).post(add_reference),
        )
        .route("/references/{id}", axum::routing::delete(delete_reference))
        // simulations
        .route(
            "/items/{number}/revisions/{code}/simulation",
            get(simulations::get_simulation),
        )
        .route(
            "/items/{number}/revisions/{code}/simulation/bases",
            get(simulations::list_bases).post(simulations::add_basis),
        )
        .route(
            "/simulation-bases/{id}",
            axum::routing::delete(simulations::delete_basis),
        )
        .route(
            "/items/{number}/revisions/{code}/simulation/results",
            get(simulations::list_results)
                .post(simulations::add_result)
                .put(simulations::put_results),
        )
        .route(
            "/items/{number}/revisions/{code}/simulation/results/import",
            post(simulations::import_results).layer(DefaultBodyLimit::max(import_limit)),
        )
        .route(
            "/simulation-results/{id}",
            patch(simulations::patch_result).delete(simulations::delete_result),
        )
        .route(
            "/items/{number}/revisions/{code}/simulation/proposals",
            get(simulations::list_proposals),
        )
        .route(
            "/simulation-proposals/{id}/accept",
            post(simulations::accept_proposal),
        )
        .route(
            "/simulation-proposals/{id}/reject",
            post(simulations::reject_proposal),
        )
        .route(
            "/items/{number}/revisions/{code}/simulation/compare",
            get(simulations::compare),
        )
        .route(
            "/items/{number}/simulations",
            get(simulations::item_simulations),
        )
        // as-built records
        .route(
            "/items/{number}/revisions/{code}/as-built",
            get(as_built::get_as_built),
        )
        .route(
            "/items/{number}/revisions/{code}/as-built/record",
            put(as_built::put_record),
        )
        .route(
            "/items/{number}/revisions/{code}/as-built/deviations",
            get(as_built::list_deviations).post(as_built::add_deviation),
        )
        .route(
            "/as-built-deviations/{id}",
            patch(as_built::patch_deviation).delete(as_built::delete_deviation),
        )
        .route(
            "/as-built-deviations/{id}/confirm",
            post(as_built::confirm_concession),
        )
        .route("/items/{number}/built-units", get(as_built::built_units))
        .route(
            "/items/{number}/revisions/{code}/built-units",
            post(as_built::record_unit),
        )
        .route(
            "/projects/{code}/result-templates",
            get(simulations::list_templates).post(simulations::create_template),
        )
        .route(
            "/result-templates/{id}",
            put(simulations::put_template).delete(simulations::delete_template),
        )
        .route("/impacts", get(list_impacts))
        .route("/notifications", get(list_notifications))
        .route("/notifications/read", post(read_notifications))
        .route(
            "/notifications/settings",
            get(get_notification_settings).put(put_notification_settings),
        )
        .route("/notifications/test", post(test_notification))
        .route("/watches", get(list_watches))
        .route("/favorites", get(personal::list_favorites))
        .route(
            "/items/{number}/favorite",
            post(personal::set_favorite).delete(personal::set_favorite),
        )
        .route(
            "/searches",
            get(personal::list_searches).post(personal::create_search),
        )
        .route(
            "/searches/{id}",
            axum::routing::delete(personal::delete_search),
        )
        .route(
            "/items/{number}/revisions/{code}/save-as",
            post(personal::save_as),
        )
        .route(
            "/items/{number}/revisions/{code}/bom/compare",
            get(personal::bom_compare),
        )
        .route(
            "/items/{number}/revisions/{code}/bom/compare.xlsx",
            get(personal::bom_compare_xlsx),
        )
        .route("/items/{number}/watch", post(watch_item).delete(watch_item))
        .route(
            "/changes/{number}/watch",
            post(watch_change).delete(watch_change),
        )
        .route("/impacts/{id}/acknowledge", post(acknowledge_impact))
        .route(
            "/items/{number}/revisions/{code}/impacts/acknowledge",
            post(acknowledge_impacts),
        )
        .route("/changes/{number}/impact", get(change_impact))
        .route(
            "/items/{number}/revisions/{code}",
            get(get_revision).patch(update_revision),
        )
        .route("/items/{number}/revisions/{code}/checkout", post(checkout))
        .route(
            "/items/{number}/revisions/{code}/file-status",
            get(file_status).post(file_status),
        )
        .route(
            "/items/{number}/revisions/{code}/checkin",
            post(checkin).layer(DefaultBodyLimit::max(upload_limit)),
        )
        .route(
            "/items/{number}/revisions/{code}/cancel-checkout",
            post(cancel_checkout),
        )
        .route("/items/{number}/revisions/{code}/revise", post(revise))
        .route("/items/{number}/revisions/{code}/package", get(get_package))
        .route("/items/{number}/revisions/{code}/workset", get(get_workset))
        .route(
            "/items/{number}/revisions/{code}/structure",
            get(get_structure_level),
        )
        .route("/projects/{code}/structure", get(get_structure_roots))
        .route("/projects/{code}/files", get(project_files))
        .route(
            "/projects/{code}/folders",
            get(project_folders)
                .post(create_project_folder)
                .delete(remove_project_folder),
        )
        .route("/projects/{code}/size", get(project_size))
        .route("/projects/{code}/cad-setup", get(project_cad_setup))
        .route("/projects/{code}/file-check", post(project_file_check))
        .route("/items/{number}/revisions/{code}/similar", get(get_similar))
        .route(
            "/bom-imports",
            post(import_bom).layer(DefaultBodyLimit::max(import_limit)),
        )
        .route(
            "/items/{number}/revisions/{code}/bom/from-references",
            get(get_bom_from_references).post(post_bom_from_references),
        )
        .route(
            "/items/{number}/revisions/{code}/bom/import",
            post(import_bom_into).layer(DefaultBodyLimit::max(import_limit)),
        )
        .route("/items/{number}/revisions/{code}/obsolete", post(obsolete))
        .route(
            "/items/{number}/revisions/{code}/bom",
            get(get_bom).post(add_bom_line),
        )
        .route(
            "/items/{number}/revisions/{code}/bom.xlsx",
            get(get_bom_xlsx),
        )
        .route(
            "/items/{number}/revisions/{code}/mass-properties",
            get(get_mass_properties),
        )
        .route("/materials", get(list_materials))
        .route(
            "/items/{number}/revisions/{code}/files",
            get(list_files)
                .post(upload_files)
                .layer(DefaultBodyLimit::max(upload_limit)),
        )
        .route(
            "/bom-lines/{id}",
            patch(update_bom_line).delete(delete_bom_line),
        )
        .route("/uploads", post(uploads_api::create))
        .route(
            "/uploads/{id}",
            get(uploads_api::status)
                .patch(uploads_api::append)
                .delete(uploads_api::abort),
        )
        .route("/uploads/{id}/finish", post(uploads_api::finish))
        .route("/files/move", post(move_files))
        .route("/files/current", post(current_files))
        .route(
            "/files/{id}",
            get(file_meta).patch(update_file).delete(delete_file),
        )
        .route("/files/{id}/content", get(download))
        .route("/files/{id}/thumbnail", get(file_thumbnail))
        .route("/revisions/stamps", post(revision_stamps))
        .route("/revisions/{id}/thumbnail", get(revision_thumbnail))
        .route("/files/{id}/versions", get(file_versions))
        .route("/files/{id}/restore", post(restore_file))
        .route("/file-versions/{id}/content", get(download_version))
        .route("/files/{id}/mesh", get(file_mesh))
        .route("/revisions/{id}/board", get(revision_board))
        .route("/files/{id}/drawing", get(file_drawing))
        .route("/file-versions/{id}/drawing", get(version_drawing))
        .route("/files/{id}/stl", get(stl_api::file_stl))
        .route("/files/{id}/step", get(step_api::file_step))
        .route("/file-versions/{id}/step", get(step_api::version_step))
        .route("/files/{id}/surfaces", get(surfaces_api::file_surfaces))
        .route(
            "/file-versions/{id}/surfaces",
            get(surfaces_api::version_surfaces),
        )
        .route("/file-versions/{id}/mesh", get(version_mesh))
        .route("/files/{id}/design-views", get(file_design_views))
        .route(
            "/file-versions/{id}/design-views",
            get(version_design_views),
        )
        .route("/files/{id}/components", get(file_components))
        .route("/file-versions/{id}/components", get(version_components))
        .route("/files/{id}/other-state", get(file_other_state))
        .route("/file-versions/{id}/other-state", get(version_other_state))
        .route(
            "/file-versions/{id}/annotations",
            get(version_annotations).post(add_version_annotation),
        )
        .route(
            "/annotations/{id}",
            axum::routing::delete(delete_annotation),
        )
        .route("/changes", get(list_changes).post(create_change))
        .route("/changes/{number}", get(get_change))
        .route("/changes/{number}/items", post(add_change_item))
        .route("/changes/{number}/reviewers", post(add_change_reviewer))
        .route(
            "/changes/{number}/reviewers/{username}",
            delete(remove_change_reviewer),
        )
        .route(
            "/changes/{number}/reviewers/{username}/replace",
            post(replace_change_reviewer),
        )
        .route("/changes/{number}/readiness", get(change_readiness))
        .route(
            "/changes/{number}/suggested-reviewers",
            get(change_suggested_reviewers),
        )
        .route(
            "/changes/{number}/dependencies",
            post(add_change_dependencies),
        )
        .route("/changes/{number}/submit", post(submit_change))
        .route("/changes/{number}/review", post(review_change))
        .route("/changes/{number}/withdraw", post(withdraw_change))
        .route("/changes/{number}/cancel", post(cancel_change))
        .route(
            "/change-requests",
            get(change_requests::list).post(change_requests::create),
        )
        .route(
            "/change-requests/{number}",
            get(change_requests::get).patch(change_requests::update),
        )
        .route(
            "/change-requests/{number}/comments",
            post(change_requests::comment),
        )
        .route(
            "/change-requests/{number}/items",
            post(change_requests::add_item),
        )
        .route(
            "/change-requests/{number}/triage",
            post(change_requests::triage),
        )
        .route(
            "/change-requests/{number}/assign",
            post(change_requests::assign),
        )
        .route(
            "/change-requests/{number}/decide",
            post(change_requests::decide),
        )
        .route(
            "/change-requests/{number}/reopen",
            post(change_requests::reopen),
        )
        .route(
            "/change-requests/{number}/withdraw",
            post(change_requests::withdraw),
        )
        .route(
            "/change-requests/{number}/create-change",
            post(change_requests::create_change),
        )
        .route(
            "/change-requests/{number}/link-change",
            post(change_requests::link_change),
        )
        .route(
            "/change-requests/{number}/attachments",
            post(change_requests::attach).layer(DefaultBodyLimit::max(attachment_limit)),
        )
        .route(
            "/change-requests/{number}/watch",
            post(change_requests::watch).delete(change_requests::watch),
        )
        .route(
            "/change-request-attachments/{id}/content",
            get(change_requests::attachment_content),
        )
        // outgoing event webhooks (administrators)
        .route("/webhooks", get(webhooks::list).post(webhooks::create))
        .route(
            "/webhooks/{id}",
            get(webhooks::get)
                .patch(webhooks::update)
                .delete(webhooks::delete),
        )
        .route(
            "/webhooks/{id}/rotate-secret",
            post(webhooks::rotate_secret),
        )
        .route("/webhooks/{id}/test", post(webhooks::test))
        .route("/webhooks/{id}/deliveries", get(webhooks::deliveries))
        .route("/webhook-deliveries/{id}/retry", post(webhooks::retry))
        .fallback(not_found)
        .layer(axum::middleware::from_fn(localized_errors))
}

/// Error messages of the REST API in the language of `Accept-Language` (#477);
/// codes and field names never change, and the MCP endpoint stays English.
async fn localized_errors(req: Request, next: Next) -> Response {
    let lang = if req.uri().path().ends_with("/mcp") {
        "en"
    } else {
        crate::i18n::accept_language(req.headers())
    };
    crate::error::localized(next.run(req).await, lang).await
}

/// `Json` extractor whose rejections use the API error format.
pub struct ApiJson<T>(pub T);

impl<S, T> FromRequest<S> for ApiJson<T>
where
    T: DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = AppError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        match Json::<T>::from_request(req, state).await {
            Ok(Json(value)) => Ok(ApiJson(value)),
            Err(rejection) => Err(AppError::BadRequest(rejection.body_text())),
        }
    }
}

/// Most bytes of a JSON body the API reads itself: the optional bodies of
/// `cancel-checkout`, check-in all, file status, `uploads/{id}/finish`, mark
/// read, `change-requests/{number}/create-change` and the MCP endpoint.
/// Checked before parsing, whatever body limit the route has (axum's default
/// is 2 MB); uploads and imports are not read this way and keep their own
/// limits.
pub const MAX_JSON_BODY: usize = 1024 * 1024;

/// `body` once it is known to be at most [`MAX_JSON_BODY`] bytes (413
/// otherwise) – the one way raw request bytes reach `serde_json` in the API
/// and the MCP endpoint. They are read into plain structs or a `Value` (no
/// trait objects), `serde_json` stops at 128 levels of nesting, and a list
/// that costs work per entry is bounded or resolved in one query by its
/// service (`checkouts::check_in_all`, `checkout_many`, `requests::create`).
///
/// CodeQL: a barrier for `rust/unsafe-deserialization`
/// (`.github/codeql/extensions/teamcraft-models/models/json-body.model.yml`
/// names it by its public path `teamcraft::api::bounded_json_body` – keep
/// the name, the module and `pub` in step with that row).
pub fn bounded_json_body(body: &[u8]) -> AppResult<&[u8]> {
    if body.len() > MAX_JSON_BODY {
        return Err(AppError::PayloadTooLarge(format!(
            "The JSON body is larger than {} KiB.",
            MAX_JSON_BODY / 1024
        )));
    }
    Ok(body)
}

/// A JSON body that may be missing (`None` for an empty body), at most
/// [`MAX_JSON_BODY`] bytes.
pub(crate) fn optional_json<T: DeserializeOwned>(body: &[u8]) -> AppResult<Option<T>> {
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(None);
    }
    serde_json::from_slice(bounded_json_body(body)?)
        .map(Some)
        .map_err(|e| AppError::BadRequest(format!("Invalid JSON body: {e}")))
}

/// Distinguishes "field missing" (`None`) from "field is null" (`Some(None)`).
fn double_option<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

async fn not_found() -> AppError {
    AppError::NotFound("Unknown API endpoint. GET /api/v1 lists the available endpoints.".into())
}

/// `GET /api/v1`: the version, a testing build's label as `build`, the
/// endpoints.
async fn index() -> Json<Value> {
    let mut index = index_body();
    if let Some(build) = crate::build_label::build_label() {
        index["build"] = build.into();
    }
    Json(index)
}

fn index_body() -> Value {
    json!({
        "name": "TeamCraft REST API",
        "version": env!("CARGO_PKG_VERSION"),
        "authentication": "Authorization: Bearer <personal access token>",
        "endpoints": [
            "GET    /api/v1/me                                        the caller, its groups and token_scope",
            "GET    /api/v1/audit?entity_type=&username=&action=&format=json|csv   audit log export (admins)",
            "POST   /api/v1/me/password                            {current_password, new_password} – change own password (throttled; ends web sessions)",
            "GET    /api/v1/activity?limit=                           recent activity I may see (audit entries, newest first, 1–50, default 15; exclude_self=true, include=/exclude= comma-separated user ids) – the desktop Home tab",
            "GET    /api/v1/feed?since=                             live updates: what changed since the cursor of an earlier answer (subjects only: kind, ids, item number and revision code, change order or request number, the revision's check-out holder), with your rights; without since only the cursor; reset=true: load what you show once (cursor too old or too much changed)",
            "GET    /api/v1/feed/stream                             live updates: text/event-stream that says change when something changed (then ask the feed), a comment line every 20 s; ends after about 15 min – reconnect; 429 with 16 open per user",
            "GET    /api/v1/worklist                                  my check-outs, has_checked_in (a file version of mine stored before), reviews waiting for me, my open changes, change requests assigned to me and raised by me, dependents to check (impacts, and grouped by dependent revision as impact_groups), statistics, archive_requests_to_decide (trash requests of the groups I manage) and my_archive_requests",
            "POST   /api/v1/desktop/token                             {code, verifier} – desktop sign-in, no token needed",
            "GET    /api/v1/tokens                                    your personal access tokens (name, prefix, scope, expiry; never the value)",
            "POST   /api/v1/tokens                                    {name, expires_in_days?: 1..3650 (absent = never), scope?: full|write|read_only|mcp_only} – the value is answered once",
            "DELETE /api/v1/tokens/{id}                               revoke a token (your own; admins: any)",
            "POST   /api/v1/users/{id}/offboard                       {release_checkouts?, hand_over_to?: username, revoke_tokens?, confirm_no_manager?} – admins: deactivate a leaver and hand over / release / revoke in one step",
            "GET    /api/v1/users/suggest?q=                         people by username or display name: {people: [{id, username, display_name}]}, active accounts only, at most 5",
            "GET    /api/v1/users/{id}/overview                     a person: the revisions they checked files into most recently (checkins, at most 50, with their files) and the check-outs they hold now (checkouts) – what you may not see is left out",
            "GET    /api/v1/users/{id}/holdings                     what a user still holds: check-outs, open change orders, pending reviews, change requests, owned items, memberships, tokens – admins; group managers for their groups",
            "GET    /api/v1/projects                                  the groups you may see (restricted groups only for members and admins)",
            "POST   /api/v1/projects                                  {code, name, description?, oidc_group?, visibility?}",
            "GET    /api/v1/projects/manager-gaps                     active groups without an active manager (kind none) or whose managers were inactive for 90 days (kind stale) – admins",
            "PUT    /api/v1/projects/{code}/visibility                {visibility: internal|restricted} – managers and admins",
            "GET    /api/v1/projects/{code}/policy                   need-to-know policy and elevation history – managers and admins",
            "PUT    /api/v1/projects/{code}/policy   {admin_read?, interfaces?: {api_tokens|mcp|assistant|webhooks|packages|notification_content|external_llm|desktop_sync: bool}, read_log?, log_retention_days?, review_interval_days?, required_claims?: [{claim, values}], allowed_networks?: [cidr], max_signin_age_hours?} need-to-know policy – managers and admins",
            "GET    /api/v1/projects/{code}/access-log               ?user=&kind=view|download|package|export|workset&channel=web|api|mcp|assistant|desktop&object=&since=&until=&limit=&before= read and download log (groups with read_log), one page with `next` – managers and admins",
            "GET    /api/v1/projects/{code}/review-policy            review policy: min approvals, required reviewers, role group",
            "PUT    /api/v1/projects/{code}/review-policy            {min_approvals?, required_reviewers: [username], role_group?, obsolete_requires_change?, requester_cannot_decide?, concessions_need_review?} – managers and admins",
            "POST   /api/v1/projects/{code}/elevations               {reason} administrator opens 60 minutes of access (policy with_reason)",
            "GET    /api/v1/projects/{code}/access-review            access report of a restricted group (members, source, last sign-in, policy, elevations, reviews); ?format=csv – managers and admins",
            "POST   /api/v1/projects/{code}/access-review            {note} confirm the access review (dated, audited) – managers and admins",
            "GET    /api/v1/projects/{code}/access-review/{id}       the member list as it was at a confirmed review",
            "DELETE /api/v1/projects/{code}/elevations               ends the administrator's running access",
            "GET    /api/v1/projects/{code}/members",
            "POST   /api/v1/projects/{code}/members                   {username, manager?} – managers and admins",
            "GET    /api/v1/projects/{code}/numbering?scheme=         next generated item numbers per type; scheme = preview another scheme",
            "PUT    /api/v1/projects/{code}/numbering                 {scheme} e.g. {PROJECT}-{TYPE}-{YYYY}-{SEQ:4}, empty = {TYPE}-{SEQ:6} – managers and admins",
            "PUT    /api/v1/projects/{code}/default-cad               {program, version?} default CAD program of the group (format family such as inventor, solidworks; empty = none) – TeamCraft Desktop opens the files with it – managers and admins",
            "POST   /api/v1/mcp                                       Model Context Protocol (JSON-RPC 2.0) for AI assistants, see the MCP reference",
            "GET    /api/v1/assistant                                 whether the built-in assistant is enabled, and its quick actions",
            "POST   /api/v1/assistant                                 {question?, action?: ask|release_notes|release_check|review_brief|attention|impact|simulation_status|result_values, context: {kind?, item?, revision?, change?, request?, project?, view?, rule?, query?, filters?, selected?, shown?}, allow_drafts?, thread?}",
            "GET    /api/v1/assistant/thread                          the caller's conversation (thread: true questions), newest message last",
            "DELETE /api/v1/assistant/thread                          new conversation: deletes the caller's thread",
            "GET    /api/v1/branding                                  header {display_name, subtitle} and which logos an administrator replaced: {wide, square} = version token or null, {wide_type, square_type} = content type",
            "PUT    /api/v1/branding/name                             (admin) rename the header: {display_name, subtitle}; empty display_name = configured default; never renames the software",
            "GET    /api/v1/branding/{wide|square}                   the replaced logo (image); 404 = the built-in logo",
            "GET    /api/v1/formats                                   the CAD programs and file formats TeamCraft recognises",
            "GET    /api/v1/items?q=&type=&project=&state=&system=&class=&attr=&value=&archived=&limit=&offset=   system = CAD program, e.g. solidworks, nx, creo; class = make|purchased|standard; attr + value = custom attribute (value: text contains, yes/no, 12, >=10, <=20, 10..20, empty = has a value); archived = exclude (default: archived items left out)|only|include",
            "POST   /api/v1/items                                     {item_type, name, number?, unit?, project?, description?, material?, mass_kg?, unit_cost?, classification?, attributes?, folder?}",
            "GET    /api/v1/items/duplicates?name=&type=&limit=        readable items with a similar name (check before creating one)",
            "GET    /api/v1/items/suggest?q=&limit=                 component picker: readable items matching number, name or file name (at most 10, q of 2+ characters), latest revision, group, thumbnail_file_id",
            "POST   /api/v1/items/bulk                                {action: revise|obsolete, items: [number]} – the latest revision of each item, one by one (at most 200)",
            "GET    /api/v1/items/{number}",
            "PATCH  /api/v1/items/{number}                            {project?, unit?, classification?: make|purchased|standard, folder?} – master data",
            "GET    /api/v1/items/{number}/archive                    archive state for the caller: archived_at, request (open trash request), trash_action (archive|request|refuse), can_decide, blockers, used_in, history",
            "POST   /api/v1/items/{number}/trash                      {reason?, confirm_used?} – Send to trash: managers and admins archive at once, other CAD editors of the group send a request",
            "POST   /api/v1/items/{number}/restore                    take the item out of the archive (managers of the group, admins)",
            "GET    /api/v1/archive/requests                          open trash requests: to_decide (groups I manage; admins: all) and mine",
            "POST   /api/v1/archive/requests/{id}/decide              {decision: archive|keep, note?, confirm_used?} – managers of the group, admins",
            "POST   /api/v1/archive/requests/{id}/withdraw            the requester takes an open request back",
            "POST   /api/v1/archive/lookup                            {numbers: [item number]} – which of them are archived items I may read (at most 5000)",
            "GET    /api/v1/attributes?all=                           custom attribute definitions (all=true: also deactivated ones)",
            "POST   /api/v1/attributes                                {key, data_type: text|number|boolean|choice, label, unit?, choices?, item_types?, position?} – admins",
            "PATCH  /api/v1/attributes/{key}                          {label?, unit?, choices?, item_types?, position?, active?} – admins",
            "GET    /api/v1/items/{number}/where-used?levels=         levels = N walks N levels up (parents of parents)",
            "GET    /api/v1/items/{number}/interchange                alternates, one-way 'alternate for', successor (superseded by), predecessors",
            "POST   /api/v1/items/{number}/alternates                 {item, note?, two_way? = true} – item may be built in instead",
            "DELETE /api/v1/items/{number}/alternates/{alternate}     both directions if you may edit the alternate's group",
            "PUT    /api/v1/items/{number}/supersession               {item, note?} – superseded by item (do not use for new designs)",
            "DELETE /api/v1/items/{number}/supersession",
            "GET    /api/v1/items/{number}/replace?with=              preview: BOM lines of the latest parent revisions and what replacing would do",
            "POST   /api/v1/items/{number}/replace                    {with} – replace in every parent that is in work and not checked out by others",
            "GET    /api/v1/items/{number}/history?limit=             audit log of the item and its revisions",
            "GET    /api/v1/items/{number}/impacts                    impacts on the item (open first)",
            "GET    /api/v1/items/{number}/revisions/{code|latest}",
            "PATCH  /api/v1/items/{number}/revisions/{code}           {name?, description?, material?, mass_kg?, unit_cost?, attributes?: {key: value|null}}",
            "POST   /api/v1/items/{number}/revisions/{code}/checkout",
            "POST   /api/v1/items/{number}/revisions/{code}/checkin   optional multipart: 'file' (new versions), 'comment', 'bases' = {\"name\": version | sha256} → 409 if a file moved on, 'folder' or 'folders' = {\"name\": \"folder\"}, 'uploads' = [upload id] (chunked uploads), 'bom_from_references' = true → also update the BOM from the CAD file (answer: bom)",
            "POST   /api/v1/checkouts                                 {revisions: [{id} | {item, code}]} – check out several revisions in one transaction; a result per revision (ok, reason: not_found | released | in_review | locked | forbidden, message, checked_out_by_name)",
            "POST   /api/v1/uploads                                   {item, revision, filename, size, sha256?, content_type?, base?, folder?, refuse_clash?, refuse_same_name?} – start a chunked, resumable upload (checked-out revision); the refuse flags are the duplicate guard of the multipart upload, applied when the file is stored",
            "GET    /api/v1/uploads/{id}                              state and offset to resume from (also HEAD: Upload-Offset, Upload-Length)",
            "PATCH  /api/v1/uploads/{id}                              header Upload-Offset, body = next chunk (≤ chunk_bytes) → 409 at any other offset",
            "POST   /api/v1/uploads/{id}/finish                       {comment?, check_in?, bom_from_references?} – verify size and sha256, store the new version (and release the check-out; with bom_from_references also update the BOM)",
            "DELETE /api/v1/uploads/{id}                              cancel the upload",
            "GET    /api/v1/items/{number}/revisions/{code}/file-status   current version, sha256 and lock of every file, item_folder; released = {by_name, at, reason, message} when someone else released my check-out",
            "POST   /api/v1/items/{number}/revisions/{code}/file-status   {files: [{filename, sha256, base_version? | base_sha256?}]} → up_to_date | modified | outdated | conflict | new | missing",
            "POST   /api/v1/worklist/checkin-all                      {revisions?: [id]} – check in my check-outs without new files (lock release), one by one",
            "POST   /api/v1/items/{number}/revisions/{code}/cancel-checkout",
            "POST   /api/v1/items/{number}/revisions/{code}/revise",
            "POST   /api/v1/items/{number}/revisions/{code}/obsolete",
            "GET    /api/v1/items/{number}/revisions/{code}/bom?rule=latest|released|as_released&expand=true",
            "POST   /api/v1/items/{number}/revisions/{code}/bom       {child, quantity, find_number?, notes?}",
            "GET    /api/v1/items/{number}/revisions/{code}/bom.xlsx?rule=  the expanded BOM as Excel workbook (the BOM import reads it back)",
            "GET    /api/v1/items/{number}/revisions/{code}/package?rule=  Pack and Go: ZIP with all files of the structure, bom.csv, manifest.json",
            "GET    /api/v1/items/{number}/revisions/{code}/mass-properties?rule=&ref=x,y,z  mass, CG and inertia tensors (about the CG and the reference point, m) from the 3D files, densities and measured masses, with the source of every line",
            "GET    /api/v1/materials                                 the material library: name, density_kg_m3, notes",
            "GET    /api/v1/items/{number}/revisions/{code}/workset?rule=&references=true  desktop Get: files of the structure and the CAD files it references, with folder, version, sha256, lock",
            "GET    /api/v1/items/{number}/revisions/{code}/structure?rule=latest|released&limit=  one level of the structure view: BOM lines with resolved revision, state, lock owner, used_in",
            "GET    /api/v1/projects/{code}/structure?limit=&offset=  top-level items of a group (not used in any BOM of the group) for the structure view",
            "GET    /api/v1/projects/{code}/files?folder=&archived=&limit=&offset=  file browser: the sub-folders and the files of one folder of a group (latest revision of every item; items without files in their own folder; at the top also project_folders: the folders holding an Inventor project file .ipj); archived=include also lists archived items (archived_at) for managers of the group and admins and is ignored for others – archived_shown and can_show_archived say which",
            "GET    /api/v1/projects/{code}/folders                   every folder of the group (of files, items and created folders, with the folders above them), for the desktop app",
            "POST   /api/v1/projects/{code}/folders                   {path} – create a folder that is listed while it is empty (editors of the group; 201 created, 200 existed)",
            "DELETE /api/v1/projects/{code}/folders?path=             remove a created folder and the created ones below it (files are never touched)",
            "GET    /api/v1/projects/{code}/size                      what a whole-group Get copies at most: items, latest_files/latest_bytes, released_items/released_files/released_bytes",
            "GET    /api/v1/projects/{code}/cad-setup                 the group's CAD setup (read-only): default_cad, default_cad_version, project_files (Inventor .ipj of the latest revisions: filename, folder, item_number, code, state), more",
            "POST   /api/v1/projects/{code}/file-check                {files: [{folder, filename, sha256?}]} (1–200) – read-only duplicate check before an item is created: per file the item with a current file at the same place (same_place), files of the same name in other folders (same_name) and with the same content (same_content), at most 20 each",
            "POST   /api/v1/bom-imports                               multipart: file (CSV/Excel BOM or STEP assembly of a CAD program), project, name?, numbers=file|generate, match_existing=true|false, dry_run=true → plan only; creates a new assembly",
            "GET    /api/v1/items/{number}/revisions/{code}/bom/from-references  the BOM the CAD references lead to: children with instance counts, status (new/already_in_bom/differs/circular), to_remove (lines the CAD files count as 0), unmatched names, hidden count",
            "POST   /api/v1/items/{number}/revisions/{code}/bom/from-references  {children: [item numbers], update_quantities?: false, remove?: [{line_id, state} of to_remove]} – adds the chosen lines and removes the named ones in one transaction (revision checked out by me)",
            "POST   /api/v1/items/{number}/revisions/{code}/bom/import  same multipart fields – imports below the revision (checked out by me)",
            "PATCH  /api/v1/bom-lines/{id}                            {quantity?, find_number?, notes?}",
            "DELETE /api/v1/bom-lines/{id}",
            "GET    /api/v1/items/{number}/revisions/{code}/references  references, referrers, CAD file references (files[].references[].instances: how often the file places it, null = not known), impacts",
            "POST   /api/v1/items/{number}/revisions/{code}/references  {item, kind: drawing|specification|reference, note?}",
            "DELETE /api/v1/references/{id}",
            "GET    /api/v1/items/{number}/revisions/{code}/simulation  basis links (out of date?), result values (pass/fail), summary",
            "GET    /api/v1/items/{number}/revisions/{code}/simulation/bases",
            "POST   /api/v1/items/{number}/revisions/{code}/simulation/bases  {item, revision?, file? | file_version_id?, role: geometry|mesh|material|load_case|other, note?}",
            "DELETE /api/v1/simulation-bases/{id}",
            "GET    /api/v1/items/{number}/revisions/{code}/simulation/results",
            "POST   /api/v1/items/{number}/revisions/{code}/simulation/results  {name, value, unit?, lower_limit?, upper_limit?, load_case?, solver?, solver_version?, note?}",
            "PUT    /api/v1/items/{number}/revisions/{code}/simulation/results  {results: [...], replace?: true} – the result set of a solver run",
            "POST   /api/v1/items/{number}/revisions/{code}/simulation/results/import  multipart: file (CSV/Excel: name,value,unit,limit_low,limit_high,load_case), replace?",
            "PATCH  /api/v1/simulation-results/{id}                   any result field",
            "DELETE /api/v1/simulation-results/{id}",
            "GET    /api/v1/items/{number}/revisions/{code}/simulation/proposals?status=   values proposed by the assistant from reports (pending|accepted|rejected|all)",
            "POST   /api/v1/simulation-proposals/{id}/accept          makes a proposed value a result value – CAD editors, revision checked out",
            "POST   /api/v1/simulation-proposals/{id}/reject",
            "GET    /api/v1/items/{number}/revisions/{code}/simulation/compare?with=A   result values of two revisions",
            "GET    /api/v1/items/{number}/simulations                simulations based on the item (out of date?)",
            "GET    /api/v1/items/{number}/revisions/{code}/as-built   build record (design revision built to, serial, date), deviations and summary of an as-built revision",
            "PUT    /api/v1/items/{number}/revisions/{code}/as-built/record  {design, design_revision?, serial_number?, built_on?: YYYY-MM-DD, note?} – revision checked out",
            "GET    /api/v1/items/{number}/revisions/{code}/as-built/deviations",
            "POST   /api/v1/items/{number}/revisions/{code}/as-built/deviations  {kind: dimension|material|component|process|other, feature, designed?, built?, disposition?: open|use_as_is|rework|repair|scrap, note?}",
            "PATCH  /api/v1/as-built-deviations/{id}                  any deviation field",
            "DELETE /api/v1/as-built-deviations/{id}",
            "POST   /api/v1/as-built-deviations/{id}/confirm          a reviewer accepts a \"use as is\" concession",
            "GET    /api/v1/items/{number}/built-units                units built to the design item (older design revision? open deviations?)",
            "POST   /api/v1/items/{number}/revisions/{code}/built-units  {serial_number?, built_on?, number?, name?, note?, project?, with_bom?: true} – records a unit built to this design revision",
            "GET    /api/v1/projects/{code}/result-templates         extraction templates of the group (see the simulation guide)",
            "POST   /api/v1/projects/{code}/result-templates         {name, file_pattern, method: regex|csv|table, pattern | csv_column [csv_key_column, csv_key_value], pick?: first|last, unit?, lower_limit?, upper_limit?, load_case?, solver?, enabled?} – managers and admins",
            "PUT    /api/v1/result-templates/{id}                    the same fields; replaces the template",
            "DELETE /api/v1/result-templates/{id}",
            "GET    /api/v1/impacts                                   open impacts on items of my project groups",
            "GET    /api/v1/notifications?unread=true&limit=          my notifications and the unread count",
            "POST   /api/v1/notifications/read                        {ids?} – mark as read (all without a body)",
            "GET    /api/v1/notifications/settings",
            "PUT    /api/v1/notifications/settings                    {email, mattermost, mattermost_username?, muted: [kind]}",
            "POST   /api/v1/notifications/test                        test notification through every channel I use",
            "GET    /api/v1/watches                                   items and changes I watch",
            "POST   /api/v1/items/{number}/watch                      watch an item (DELETE: stop)",
            "GET    /api/v1/favorites                                 my favorites (latest revision each)",
            "POST   /api/v1/items/{number}/favorite                   add to my favorites (DELETE: remove)",
            "GET    /api/v1/searches                                  my saved item searches",
            "POST   /api/v1/searches                                  {name, q?, type?, project?, state?, system?, class?, attr?, value?, result?, result_name?, archived?}",
            "DELETE /api/v1/searches/{id}",
            "POST   /api/v1/items/{number}/revisions/{code}/save-as   {number?, name?, project?, files?, bom?} – new item from this revision",
            "GET    /api/v1/items/{number}/revisions/{code}/bom/compare?with=A&depth=1|all&rule=   added / removed / changed BOM lines (all levels with depth=all)",
            "GET    /api/v1/items/{number}/revisions/{code}/bom/compare.xlsx?with=A   the same comparison as an Excel workbook",
            "POST   /api/v1/changes/{number}/watch                    watch a change (DELETE: stop)",
            "POST   /api/v1/impacts/{id}/acknowledge                  {note} – the dependent needs no change",
            "POST   /api/v1/items/{number}/revisions/{code}/impacts/acknowledge  {note, impacts?: [id]} – acknowledge all open impacts on the dependent revision (or the listed ones) at once",
            "GET    /api/v1/items/{number}/revisions/{code}/files",
            "POST   /api/v1/items/{number}/revisions/{code}/files     multipart/form-data, field 'file' (same name = new version), 'comment', 'bases', 'folder' (in the project group) or 'folders' = {\"name\": \"folder\"}, 'uploads' (chunked session ids), 'refuse_clash' = true (refuse a new file another item of the group already has at that folder and name, 409) and 'refuse_same_name' = true (also that name in another folder)",
            "GET    /api/v1/files/{id}",
            "POST   /api/v1/files/move                                {files: [{file, folder}], dry_run?} – move files to other folders of their group, all or none (1–500; no check-out needed, revision in work and checked out by nobody, the caller included); dry_run = the preview: per file from, to, status move | unchanged | refused, reason, used_by",
            "POST   /api/v1/files/current                             {ids: [file id]} → {files: [{id, version, sha256}]} – the current version of each readable file (at most 5000 ids; unknown and hidden files left out)",
            "POST   /api/v1/revisions/stamps                          {ids: [revision id]} → {stamps: [{id, stamp}]} – a stamp per readable revision that changes with its lock, state, files, BOM and the item's revisions (at most 200 ids; unknown and hidden revisions left out; not logged as a read) – the desktop app reloads open revision tabs with it",
            "PATCH  /api/v1/files/{id}                                {folder?, retention?} – its place in the working folder; retention all | latest (old versions of a latest file are removed after a grace period) – revision checked out by you",
            "GET    /api/v1/files/{id}/content                   resumable: Range: bytes=N- with If-Range: \"<sha256>\" (ETag) → 206",
            "GET    /api/v1/files/{id}/thumbnail                      preview image stored in Inventor, Solid Edge and SolidWorks files (PNG or BMP, 404 if none)",
            "GET    /api/v1/revisions/{id}/thumbnail                  main thumbnail of a revision: the preview image of its main CAD file (assembly > part > model > drawing > JT; ETag, If-None-Match → 304; 404 if none or not readable)",
            "GET    /api/v1/files/{id}/stl?deviation=                 a single part as binary STL in millimetres; deviation = largest distance from the surface in mm (0.001–10, default 0.01), for STEP parts – files with their own triangles are exported as stored; 400 for assemblies and files without a 3D preview",
            "GET    /api/v1/files/{id}/step                          an Inventor part (.ipt) as STEP (AP214, mm) from its exact solid, without Inventor; 400 with the reason when the solid is missing, open or not what the 3D preview shows",
            "GET    /api/v1/file-versions/{id}/step",
            "GET    /api/v1/files/{id}/drawing                        the 2D preview of a DXF, Gerber or drill file: {unit, bounds, size_mm, cut, layers, skipped, holes?, slots?, notes}; size_mm and cut are null unless certain",
            "GET    /api/v1/revisions/{id}/board                      the Gerber and drill files of a revision stacked, one layer per file with its role; size_mm = size of the outline layer",
            "GET    /api/v1/file-versions/{id}/drawing",
            "GET    /api/v1/files/{id}/surfaces                      the exact surfaces under the triangles of the 3D preview of an Inventor part (.ipt): {version, triangles, mesh, shown, faces: [[first triangle, count, shape or null]], shapes, edges, edges_left_out} – diameters, lengths and angles in mm and degrees; mesh = fingerprint of the preview mesh they belong to; 400 with the reason like /step",
            "GET    /api/v1/files/{id}/surfaces?part=&key=           the same for one part of an assembly preview (TCMESH02): its place and its key there (16 hex digits), with the view and model_state of that mesh; 409 when this part is not in the preview as it is now",
            "GET    /api/v1/file-versions/{id}/surfaces",
            "GET    /api/v1/files/{id}/versions",
            "POST   /api/v1/files/{id}/restore                        {version}",
            "GET    /api/v1/file-versions/{id}/content           resumable like /files/{id}/content",
            "GET    /api/v1/file-versions/{id}/annotations       notes pinned to points of the 3D preview",
            "POST   /api/v1/file-versions/{id}/annotations       {x, y, z, body} – a note at a model point (everyone who reads the file)",
            "DELETE /api/v1/annotations/{id}                     remove a note (its author or an administrator)",
            "DELETE /api/v1/files/{id}",
            "GET    /api/v1/changes?status=",
            "POST   /api/v1/changes                                   {title, description?, priority?}",
            "GET    /api/v1/changes/{number}",
            "GET    /api/v1/changes/{number}/impact                   impact analysis: items that depend on its revisions",
            "POST   /api/v1/changes/{number}/items                    {item, revision?, action?: release|obsolete|supersede, successor?} (obsolete and supersede lines are applied on release)",
            "POST   /api/v1/changes/{number}/reviewers                {username}",
            "DELETE /api/v1/changes/{number}/reviewers/{username}     remove a reviewer from a draft",
            "POST   /api/v1/changes/{number}/reviewers/{old}/replace  {username}: replace a pending reviewer while in review",
            "GET    /api/v1/changes/{number}/suggested-reviewers?limit=  ranked reviewer suggestions with reasons (never assigns)",
            "GET    /api/v1/changes/{number}/readiness                release readiness: unreleased (blocking) and obsolete or file-scan (warning) dependencies",
            "POST   /api/v1/changes/{number}/dependencies             add the in-work revisions of all unreleased dependencies, level by level",
            "POST   /api/v1/changes/{number}/submit",
            "POST   /api/v1/changes/{number}/review                   {decision: approve|reject, comment?, meaning?} – needs the approve token scope",
            "POST   /api/v1/changes/{number}/withdraw",
            "POST   /api/v1/changes/{number}/cancel                   cancel a draft or rejected change (its revisions are free again)",
            "GET    /api/v1/change-requests?status=open|all|<status>&scope=mine|assigned&item=&limit=&offset=",
            "POST   /api/v1/change-requests                           {title, description?, reason?, priority?, due_date?, items?: [{item, revision?, note?}]} – any signed-in user",
            "GET    /api/v1/change-requests/{number}                  request, items, comments, attachments, change orders, history, what I may do",
            "PATCH  /api/v1/change-requests/{number}                  {title?, description?, reason?, priority?, due_date?}",
            "POST   /api/v1/change-requests/{number}/comments         {body} – any signed-in user",
            "POST   /api/v1/change-requests/{number}/items            {item, revision?, note?}",
            "POST   /api/v1/change-requests/{number}/triage           new → in triage (CAD editors of the affected groups, admins)",
            "POST   /api/v1/change-requests/{number}/assign           {username|null}",
            "POST   /api/v1/change-requests/{number}/decide           {decision: accept|reject|defer, comment?}",
            "POST   /api/v1/change-requests/{number}/reopen           deferred → in triage",
            "POST   /api/v1/change-requests/{number}/withdraw         the requester, before the decision",
            "POST   /api/v1/change-requests/{number}/create-change    {title?, priority?} – draft change order with the in-work revisions of the affected items",
            "POST   /api/v1/change-requests/{number}/link-change      {change} – link an open change order",
            "POST   /api/v1/change-requests/{number}/attachments      multipart 'file': PNG, JPEG, GIF, WebP or PDF, up to 10 MiB",
            "GET    /api/v1/change-request-attachments/{id}/content",
            "POST   /api/v1/change-requests/{number}/watch            watch a change request (DELETE: stop)",
            "GET    /api/v1/webhooks                                  outgoing event webhooks and the event names – admins",
            "POST   /api/v1/webhooks                                  {name, url, events, project?, active?} – returns the secret once",
            "GET    /api/v1/webhooks/{id}                             PATCH {name?, url?, events?, project?, active?}, DELETE",
            "POST   /api/v1/webhooks/{id}/rotate-secret               a new secret (shown once)",
            "POST   /api/v1/webhooks/{id}/test                        sends a ping now; returns the delivery",
            "GET    /api/v1/webhooks/{id}/deliveries?limit=           latest deliveries with status, attempts, last error",
            "POST   /api/v1/webhook-deliveries/{id}/retry             send a failed delivery again"
        ]
    })
}

#[derive(Deserialize)]
struct AuditExportQuery {
    entity_type: Option<String>,
    username: Option<String>,
    action: Option<String>,
    /// `json` (default) or `csv`.
    format: Option<String>,
}

/// `GET /api/v1/audit?entity_type=&username=&action=&format=json|csv` – the
/// filtered audit log as a download (administrators; `x-truncated: true`
/// when more entries matched than one export holds).
async fn audit_export(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Query(q): Query<AuditExportQuery>,
) -> AppResult<Response> {
    let filter = web::audit_filter(&q.entity_type, &q.username, &q.action);
    let (entries, truncated) = audit::export(&st.db, &me, &filter).await?;
    web::audit_download(&entries, truncated, q.format.as_deref() != Some("csv"))
}

/// `GET /api/v1/users/{id}/holdings` – what a user still holds, as the
/// caller may see it (administrators; managers for the groups they manage).
async fn user_holdings(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    Ok(Json(json!(
        crate::services::offboarding::holdings(&st.db, &me, id).await?
    )))
}

#[derive(Deserialize, Default)]
struct OffboardBody {
    #[serde(default)]
    release_checkouts: bool,
    /// Username of the successor.
    hand_over_to: Option<String>,
    #[serde(default)]
    revoke_tokens: bool,
    #[serde(default)]
    confirm_no_manager: bool,
}

/// `POST /api/v1/users/{id}/offboard` – administrators: deactivate a leaver
/// with the chosen offboarding steps (issue #173, step 4).
async fn user_offboard(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(id): Path<Uuid>,
    ApiJson(body): ApiJson<OffboardBody>,
) -> AppResult<Json<Value>> {
    let hand_over_to = match body.hand_over_to.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(name) => Some(
            users::find_by_username(&st.db, name)
                .await?
                .ok_or_else(|| AppError::BadRequest(format!("Unknown user '{name}'.")))?
                .id,
        ),
    };
    let opts = crate::services::deactivation::Offboarding {
        release_checkouts: body.release_checkouts,
        hand_over_to,
        revoke_tokens: body.revoke_tokens,
        confirm_no_manager: body.confirm_no_manager,
    };
    let report = crate::services::deactivation::deactivate(&st.db, &me, id, &opts).await?;
    let summary = report.summary();
    Ok(Json(json!({ "report": report, "summary": summary })))
}

async fn me(
    State(st): State<AppState>,
    crate::auth::ApiCaller { actor: me, scope }: crate::auth::ApiCaller,
) -> AppResult<Json<Value>> {
    // `hidden_projects` is never serialized; the client learns only which of
    // its own groups are restricted (for a badge).
    let mut body = json!(me);
    body["restricted_projects"] = json!(projects::restricted_memberships(&st.db, &me).await?);
    // the groups this user manages (administrators manage all): the desktop
    // app offers their check-out overview (#428)
    body["managed_projects"] = json!(projects::managed_memberships(&st.db, &me).await?);
    body["token_scope"] = json!(scope);
    // "local" or "oidc": a client offers "Change password" only for local accounts
    body["auth_source"] = json!(users::get(&st.db, me.id).await?.auth_source);
    body["capabilities"] = json!({
        "assistant": crate::services::assistant::enabled(&st),
        // TEAMCRAFT_LOCAL_AGENTS=off refuses POST /api/v1/mcp for every token
        // and the desktop's Agent view then runs on the server-side assistant
        "mcp": st.config.local_agents.allowed(),
        "local_agents": st.config.local_agents.allowed(),
    });
    Ok(Json(body))
}

/// `GET /api/v1/assistant`: whether the assistant is enabled and what it offers.
async fn assistant_info(State(st): State<AppState>, ApiUser(_me): ApiUser) -> Json<Value> {
    let actions: Vec<Value> = crate::assistant::Action::ALL
        .iter()
        .map(|a| json!({ "id": a.as_str(), "label": a.label(), "needs": a.needs() }))
        .collect();
    Json(json!({
        "enabled": crate::services::assistant::enabled(&st),
        "model": st.assistant.as_ref().map(|a| a.model.clone()),
        "provider": st.assistant.as_ref().map(|a| a.provider_name),
        // where the questions go (host only, never the key or a path)
        "host": st.assistant.as_ref().map(|a| a.host.clone()),
        "max_question_chars": crate::assistant::MAX_QUESTION_CHARS,
        "actions": actions,
    }))
}

#[derive(Deserialize)]
struct AssistantBody {
    question: Option<String>,
    action: Option<String>,
    /// The page the caller is on (`crate::pagecontext`): identifiers are
    /// hints, resolved with the caller's rights.
    #[serde(default)]
    context: Value,
    #[serde(default)]
    allow_drafts: bool,
    /// Ask in the caller's conversation (stored, follow-ups see it).
    #[serde(default)]
    thread: bool,
}

/// `POST /api/v1/assistant`: runs the assistant with the caller's rights.
async fn assistant_ask(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    origin: crate::auth::Origin,
    ApiJson(body): ApiJson<AssistantBody>,
) -> AppResult<Json<Value>> {
    let run = crate::services::assistant::chat(
        &st,
        &me,
        body.action.as_deref(),
        body.question.as_deref(),
        &body.context,
        body.allow_drafts,
        body.thread,
        origin,
    )
    .await?;
    Ok(Json(json!(run)))
}

/// `GET /api/v1/assistant/thread`: the caller's conversation.
async fn assistant_thread(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
) -> AppResult<Json<Value>> {
    let Some(client) = st.assistant.as_deref() else {
        return Err(crate::assistant::AssistantError::Disabled.into_app_error());
    };
    let thread =
        crate::services::assistant_threads::load(&st.db, &me, client.retention_days).await?;
    Ok(Json(json!(thread)))
}

/// `DELETE /api/v1/assistant/thread`: a new conversation.
async fn assistant_thread_reset(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
) -> AppResult<Json<Value>> {
    if !crate::services::assistant::enabled(&st) {
        return Err(crate::assistant::AssistantError::Disabled.into_app_error());
    }
    crate::services::assistant_threads::reset(&st.db, &me).await?;
    Ok(Json(json!({ "deleted": true })))
}

#[derive(Deserialize)]
struct DesktopTokenBody {
    code: String,
    verifier: String,
}

/// Desktop sign-in: one-time code from the browser + PKCE verifier → token.
/// Unauthenticated by design (the code is the credential).
async fn desktop_token(
    State(st): State<AppState>,
    ApiJson(body): ApiJson<DesktopTokenBody>,
) -> AppResult<Json<Value>> {
    let limits = st.config.token_limits();
    let token = desktop::exchange(&st.db, &body.code, &body.verifier, limits).await?;
    Ok(Json(json!(token)))
}

/// The personal start page of the desktop app (and the web dashboard).
async fn worklist(State(st): State<AppState>, ApiUser(me): ApiUser) -> AppResult<Json<Value>> {
    // independent queries run concurrently (like the dashboard)
    let (checkouts, checked_in, reviews, open, unread, my_changes, assigned, my_requests, stats) =
        tokio::try_join!(
            revisions::checked_out_by(&st.db, &me),
            revisions::has_checked_in(&st.db, &me),
            changes::pending_reviews(&st.db, &me),
            impacts::open_for(&st.db, &me),
            notifications::unread_count(&st.db, &me),
            changes::open_by(&st.db, &me),
            requests::assigned_to(&st.db, &me),
            requests::open_by(&st.db, &me),
            stats::load(&st.db, &me),
        )?;
    // the CAD archive: trash requests I decide and my own open ones
    let (archive_to_decide, my_archive_requests) = tokio::try_join!(
        crate::services::archive::to_decide(&st.db, &me),
        crate::services::archive::open_by(&st.db, &me),
    )?;
    // the picture of each check-out (the rows of the desktop's *Check in
    // all*): one batched query, like the lists (#420)
    let ids: Vec<Uuid> = checkouts.iter().map(|r| r.id).collect();
    let thumbs = crate::services::thumbnails::main_for_revisions(&st.db, &ids).await?;
    let checkouts: Vec<Value> = checkouts
        .iter()
        .map(|r| {
            let mut row = json!(r);
            if let Some(t) = thumbs.get(&r.id) {
                row["thumbnail_file_id"] = json!(t.file_id);
                row["thumbnail_sha256"] = json!(t.sha256);
            }
            row
        })
        .collect();
    Ok(Json(json!({
        "checkouts": checkouts,
        // the caller has stored a file version here before (#422)
        "has_checked_in": checked_in,
        "reviews": reviews,
        "impact_groups": impacts::group_by_dependent(open.clone()),
        "impacts": open,
        "notifications_unread": unread,
        "my_changes": my_changes,
        "requests_assigned": assigned,
        "my_requests": my_requests,
        "archive_requests_to_decide": archive_to_decide,
        "my_archive_requests": my_archive_requests,
        "stats": stats,
    })))
}

#[derive(Deserialize)]
struct ActivityQuery {
    limit: Option<i64>,
    exclude_self: Option<bool>,
    include: Option<String>,
    exclude: Option<String>,
}

/// `GET /api/v1/activity?limit=&exclude_self=&include=&exclude=`: the recent
/// activity the caller may see – the web dashboard's *Recent activity*, for
/// the desktop Home tab (#513 T9). Newest first, 1–50 entries (default 15);
/// entries that name something the caller may not see are redacted like
/// everywhere else (`audit::recent`). `exclude_self=true` leaves out the
/// caller's own entries, `include=` / `exclude=` take comma-separated user
/// ids (only / never these people). Without them: everyone, as before.
async fn activity(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Query(q): Query<ActivityQuery>,
) -> AppResult<Json<Value>> {
    let limit = q.limit.unwrap_or(15).clamp(1, 50);
    let filter = audit::ActivityFilter::from_params(
        q.exclude_self.unwrap_or(false),
        q.include.as_deref(),
        q.exclude.as_deref(),
    )?;
    let entries = audit::recent(&st.db, &me, limit, &filter).await?;
    Ok(Json(json!(entries)))
}

/// The file formats TeamCraft recognises, grouped by CAD program.
async fn formats(ApiUser(_me): ApiUser) -> Json<Value> {
    Json(json!({
        "systems": crate::cadformat::catalogue(),
        "kinds": crate::cadformat::FormatKind::ALL
            .iter()
            .map(|k| json!({ "id": k, "label": k.label() }))
            .collect::<Vec<_>>(),
    }))
}

#[derive(Deserialize)]
struct PasswordBody {
    current_password: String,
    new_password: String,
}

/// `POST /api/v1/me/password` `{current_password, new_password}`: the caller
/// changes their own password (clients such as the desktop app). Wrong
/// current passwords count like failed sign-ins (429 with `Retry-After` once
/// the counter is full, see [`users::change_own_password`]); the web
/// sessions of the user end, personal access tokens stay. 204 on success.
async fn change_password(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    ApiJson(body): ApiJson<PasswordBody>,
) -> AppResult<StatusCode> {
    users::change_own_password(
        &st.db,
        &st.sign_in,
        &me,
        &body.current_password,
        &body.new_password,
        None,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /api/v1/branding`: which logos an administrator replaced (version
/// tokens; `null` = built-in logo) and their content types. Clients load the
/// images from `/api/v1/branding/{wide|square}`.
async fn branding_info(
    State(st): State<AppState>,
    ApiUser(_me): ApiUser,
) -> AppResult<Json<Value>> {
    let b = crate::services::branding::current(&st.db).await?;
    Ok(Json(json!({
        "display_name": b.name(&st.config.instance_name),
        "subtitle": b.subtitle,
        "wide": b.wide,
        "square": b.square,
        "wide_type": b.wide_type,
        "square_type": b.square_type,
    })))
}

#[derive(serde::Deserialize)]
struct BrandingNameBody {
    /// Empty = back to the configured instance name.
    #[serde(default)]
    display_name: String,
    /// Empty = no subtitle; `PLM` = the default.
    #[serde(default)]
    subtitle: String,
}

/// `PUT /api/v1/branding/name` (administrators): the header name and subtitle.
async fn branding_name_set(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    ApiJson(body): ApiJson<BrandingNameBody>,
) -> AppResult<Json<Value>> {
    crate::services::branding::set_names(&st.db, &me, &body.display_name, &body.subtitle).await?;
    branding_info(State(st), ApiUser(me)).await
}

/// `GET /api/v1/branding/{kind}`: the replaced logo as an image.
async fn branding_logo(
    State(st): State<AppState>,
    ApiUser(_me): ApiUser,
    axum::extract::Path(kind): axum::extract::Path<String>,
    headers: axum::http::HeaderMap,
) -> AppResult<axum::response::Response> {
    web::branding_image(&st, &kind, &headers, false).await
}

/// `POST /api/v1/usage` – a desktop app's anonymous daily report (#383):
/// exactly the documented fields, unknown action names dropped; nothing in
/// it names the user. 204 when stored.
async fn usage_report(
    State(st): State<AppState>,
    ApiUser(_me): ApiUser,
    ApiJson(report): ApiJson<Value>,
) -> AppResult<StatusCode> {
    let today = chrono::Utc::now().date_naive();
    let report = crate::services::usage::check_report(&report, today)?;
    crate::services::usage::record(&st.db, &report).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_bodies_above_the_limit_are_refused_before_parsing() {
        assert!(matches!(
            bounded_json_body(&vec![b'1'; MAX_JSON_BODY + 1]),
            Err(AppError::PayloadTooLarge(_))
        ));
        assert_eq!(bounded_json_body(b"{}").unwrap(), b"{}");
        // an unfinished document: refused for its size, never parsed
        let mut body = b"{\"ids\": [".to_vec();
        body.resize(MAX_JSON_BODY + 1, b' ');
        assert!(matches!(
            optional_json::<Value>(&body),
            Err(AppError::PayloadTooLarge(_))
        ));
    }

    #[test]
    fn optional_json_bodies_may_be_missing() {
        assert!(optional_json::<Value>(b"").unwrap().is_none());
        assert!(optional_json::<Value>(b" \r\n\t").unwrap().is_none());
        assert_eq!(
            optional_json::<Value>(b"{\"a\": 1}").unwrap(),
            Some(json!({ "a": 1 }))
        );
        assert!(matches!(
            optional_json::<Value>(b"{"),
            Err(AppError::BadRequest(_))
        ));
    }
}
