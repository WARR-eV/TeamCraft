//! Server-rendered HTML user interface.
//!
//! Conventions:
//! * every page handler takes a [`WebCtx`] (current user + flash message);
//! * state changing requests are `POST` forms followed by a redirect
//!   (post/redirect/get) that carries a flash message in a short-lived cookie;
//! * user errors (validation, conflicts, permissions) of actions redirect back
//!   with an error flash, internal errors render the error page.

mod account;
mod admin;
mod archive;
// the audit log export is shared with the REST API
pub(crate) use admin::{audit_download, audit_filter};
mod as_built;
mod assistant;
mod attributes;
mod auth_pages;
mod bom;
mod branding;
mod changes;
mod dashboard;
mod desktop;
mod exact_surfaces;
mod explorer;
mod formats;
mod imports;
mod interchange;
mod items;
mod live_updates;
mod mass;
mod messages;
mod notifications;
mod personal;
mod references;
mod requests;
mod revisions;
mod season;
mod simulations;
mod step_export;
mod uploads;
mod usage;
mod webhooks;

// posted by the identity provider: mounted outside the cross-site guard
pub(crate) use auth_pages::oidc_backchannel_logout;
pub(crate) use bom::{package_response, package_rule};
pub(crate) use branding::image as branding_image;
pub(crate) use exact_surfaces::surfaces_response;
pub(crate) use imports::{options_from as import_options, receive as receive_import};
pub(crate) use requests::{attachment_response, receive_attachment};
pub(crate) use revisions::{
    accepts_gzip, board_response, drawing_response, file_response, log_file, mesh_response,
    receive_uploads, revision_thumbnail_response, take_session_uploads, thumbnail_response,
    upload_files, version_response, warm_previews, MeshQuery, Received,
};

pub(crate) use step_export::step_response;

use axum::{
    extract::{DefaultBodyLimit, FromRequestParts, Request, State},
    http::{header, request::Parts, HeaderMap, HeaderValue, Method, StatusCode, Uri},
    middleware::{self, Next},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
    Router,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{
    assets,
    auth::{self, Actor, WebUser},
    domain,
    error::{AppError, AppResult, ErrorInfo},
    util, AppState,
};

/// Cookie that remembers the skin for pages without a session (login, errors).
const SKIN_COOKIE: &str = "tc_skin";

/// Items per page in list views.
pub(crate) const PER_PAGE: i64 = 50;

pub fn router(state: &AppState) -> Router<AppState> {
    // Multipart overhead on top of the configured file size limit.
    let upload_limit = usize::try_from(state.config.max_upload_bytes)
        .unwrap_or(usize::MAX)
        .saturating_add(1024 * 1024);
    let import_limit = crate::services::imports::MAX_STEP_BYTES + 1024 * 1024;
    let attachment_limit = crate::services::requests::MAX_ATTACHMENT_BYTES + 1024 * 1024;

    Router::new()
        .route("/", get(dashboard::show))
        // the activity filter on the dashboard (static/app.js)
        .route("/dashboard/activity", get(dashboard::activity))
        .route("/users/suggest", get(dashboard::people_suggest))
        .route("/checkouts/checkin-all", post(dashboard::checkin_all))
        .route("/vault", get(explorer::show))
        .route("/assistant", get(assistant::show).post(assistant::ask))
        .route("/assistant/thread", get(assistant::thread))
        .route("/assistant/thread/reset", post(assistant::reset))
        .route("/assistant/chat", post(assistant::chat))
        // authentication
        .route(
            "/login",
            get(auth_pages::login_page).post(auth_pages::login_submit),
        )
        .route("/logout", post(auth_pages::logout))
        .route("/setup", post(auth_pages::setup_submit))
        .route("/auth/oidc/login", get(auth_pages::oidc_start))
        .route("/auth/oidc/callback", get(auth_pages::oidc_callback))
        .route("/auth/oidc/reauth", get(auth_pages::oidc_reauth))
        // items
        .route(
            "/items",
            get(items::list)
                .post(items::create)
                .layer(DefaultBodyLimit::max(upload_limit)),
        )
        // chunked, resumable uploads of large files (static/app.js)
        .route("/uploads", post(uploads::create))
        .route(
            "/uploads/{id}",
            get(uploads::status)
                .patch(uploads::append)
                .delete(uploads::abort),
        )
        .route("/items/new", get(items::new_form))
        // component picker of the BOM (static/app.js, #419)
        .route("/items/suggest", get(items::suggest))
        .route("/items/{id}", get(items::show))
        .route("/items/{id}/label", get(items::label))
        .route("/items/{id}/qr.svg", get(items::qr_svg))
        .route("/items/{id}/master", post(items::update_master))
        .route("/items/{id}/owner", post(items::set_owner))
        .route("/items/{id}/delete", post(items::delete))
        // the CAD archive: Send to trash, decide, withdraw, restore
        .route("/items/{id}/trash", post(archive::trash))
        .route("/items/{id}/archive/decide", post(archive::decide))
        .route("/items/{id}/archive/withdraw", post(archive::withdraw))
        .route("/items/{id}/restore", post(archive::restore))
        .route("/archive", get(archive::page))
        // alternates, supersession, multi-level where-used, replace in assemblies
        .route("/items/{id}/where-used", get(interchange::where_used))
        .route("/items/{id}/replace", post(interchange::replace))
        .route("/items/{id}/alternates", post(interchange::add_alternate))
        .route(
            "/items/{id}/alternates/{alternate}/delete",
            post(interchange::delete_alternate),
        )
        .route("/items/{id}/supersede", post(interchange::supersede))
        .route(
            "/items/{id}/supersede/delete",
            post(interchange::clear_supersession),
        )
        .route("/i/{number}", get(items::by_number))
        .route("/formats", get(formats::show))
        // revisions & files
        .route("/revisions/{id}", get(revisions::show))
        .route(
            "/revisions/{id}/edit",
            get(revisions::edit_form).post(revisions::update),
        )
        .route("/revisions/{id}/checkout", post(revisions::checkout))
        .route(
            "/revisions/{id}/checkin",
            post(revisions::checkin).layer(DefaultBodyLimit::max(upload_limit)),
        )
        .route(
            "/revisions/{id}/cancel-checkout",
            post(revisions::cancel_checkout),
        )
        .route("/revisions/{id}/revise", post(revisions::revise))
        .route(
            "/revisions/{id}/thumbnail",
            get(revisions::revision_thumbnail),
        )
        .route("/revisions/{id}/obsolete", post(revisions::obsolete))
        .route(
            "/revisions/{id}/files",
            post(revisions::upload).layer(DefaultBodyLimit::max(upload_limit)),
        )
        .route(
            "/revisions/{id}/add-to-change",
            post(changes::add_from_revision),
        )
        .route("/files/{id}/download", get(revisions::download))
        .route("/files/{id}/thumbnail", get(revisions::thumbnail))
        .route("/files/{id}/delete", post(revisions::delete_file))
        .route("/files/{id}/folder", post(revisions::set_file_folder))
        .route("/files/{id}/retention", post(revisions::set_file_retention))
        .route("/files/{id}/restore", post(revisions::restore_version))
        .route("/files/{id}/preview", get(revisions::preview))
        .route("/files/{id}/mesh", get(revisions::mesh))
        .route("/revisions/{id}/board", get(revisions::board))
        .route("/revisions/{id}/board/data", get(revisions::board_data))
        .route("/files/{id}/drawing", get(revisions::drawing))
        .route(
            "/file-versions/{id}/drawing",
            get(revisions::drawing_version),
        )
        .route(
            "/file-versions/{id}/download",
            get(revisions::download_version),
        )
        .route(
            "/file-versions/{id}/preview",
            get(revisions::preview_version),
        )
        .route("/file-versions/{id}/mesh", get(revisions::mesh_version))
        .route("/file-versions/{id}/step", get(step_export::version_step))
        .route(
            "/file-versions/{id}/surfaces",
            get(exact_surfaces::version_surfaces),
        )
        .route(
            "/file-versions/{id}/annotations",
            get(revisions::annotations).post(revisions::add_annotation),
        )
        .route(
            "/annotations/{id}/delete",
            post(revisions::remove_annotation),
        )
        // BOM
        .route("/revisions/{id}/bom", get(bom::show))
        .route(
            "/revisions/{id}/bom/from-references",
            get(bom::from_references).post(bom::apply_from_references),
        )
        .route("/revisions/{id}/bom/compare", get(personal::bom_compare))
        .route(
            "/revisions/{id}/bom/compare.xlsx",
            get(personal::bom_compare_xlsx),
        )
        .route(
            "/revisions/{id}/save-as",
            get(personal::save_as_form).post(personal::save_as_submit),
        )
        .route("/items/{id}/favorite", post(personal::set_favorite))
        .route("/searches", post(personal::save_search))
        .route("/searches/{id}/delete", post(personal::delete_search))
        // BOM import from CAD exports
        .route(
            "/import",
            get(imports::upload_form)
                .post(imports::upload)
                .layer(DefaultBodyLimit::max(import_limit)),
        )
        .route("/import/{id}", get(imports::preview))
        .route("/import/{id}/run", post(imports::run))
        .route("/import/{id}/discard", post(imports::discard))
        // mass properties
        .route("/revisions/{id}/mass", get(mass::show).post(mass::update))
        .route("/revisions/{id}/mass/geometry", post(mass::choose_geometry))
        .route("/revisions/{id}/mass.csv", get(mass::csv))
        .route("/revisions/{id}/mass.json", get(mass::json_export))
        .route(
            "/materials",
            get(mass::materials).post(mass::create_material),
        )
        .route("/materials/{id}", post(mass::update_material))
        .route("/materials/{id}/delete", post(mass::delete_material))
        .route("/revisions/{id}/bom.csv", get(bom::csv))
        .route("/revisions/{id}/bom.xlsx", get(bom::xlsx))
        .route("/revisions/{id}/package.zip", get(bom::package))
        .route("/revisions/{id}/bom/lines", post(bom::add_line))
        .route("/bom-lines/{id}", post(bom::update_line))
        .route("/bom-lines/{id}/delete", post(bom::delete_line))
        .route("/revisions/{id}/references", post(references::add))
        .route("/references/{id}/delete", post(references::delete))
        .route("/impacts/{id}/acknowledge", post(references::acknowledge))
        .route(
            "/revisions/{id}/impacts/acknowledge",
            post(references::acknowledge_all),
        )
        // as-built: build record, deviations, recording a unit of a design
        .route(
            "/revisions/{id}/as-built/record",
            post(as_built::set_record),
        )
        .route(
            "/revisions/{id}/as-built/deviations",
            post(as_built::add_deviation),
        )
        .route(
            "/as-built-deviations/{id}",
            post(as_built::update_deviation),
        )
        .route(
            "/as-built-deviations/{id}/delete",
            post(as_built::delete_deviation),
        )
        .route(
            "/as-built-deviations/{id}/confirm",
            post(as_built::confirm_concession),
        )
        .route("/revisions/{id}/built-units", post(as_built::record_unit))
        // simulations: basis links, result values, comparison
        .route(
            "/revisions/{id}/simulation/bases",
            post(simulations::add_basis),
        )
        .route(
            "/simulation-bases/{id}/delete",
            post(simulations::delete_basis),
        )
        .route(
            "/revisions/{id}/simulation/results",
            post(simulations::add_result),
        )
        .route(
            "/revisions/{id}/simulation/results/import",
            post(simulations::import_results).layer(DefaultBodyLimit::max(import_limit)),
        )
        .route(
            "/revisions/{id}/simulation/results.csv",
            get(simulations::results_csv),
        )
        .route(
            "/revisions/{id}/simulation/compare",
            get(simulations::compare),
        )
        .route("/simulation-results/{id}", post(simulations::update_result))
        .route(
            "/simulation-results/{id}/delete",
            post(simulations::delete_result),
        )
        .route(
            "/revisions/{id}/simulation/fill-with-ai",
            post(simulations::fill_with_ai),
        )
        .route(
            "/simulation-proposals/{id}/accept",
            post(simulations::accept_proposal),
        )
        .route(
            "/simulation-proposals/{id}/reject",
            post(simulations::reject_proposal),
        )
        .route("/notifications", get(notifications::page))
        // live updates (#603): static/live.js
        .route("/live/feed", get(live_updates::feed_since))
        .route("/live/stream", get(live_updates::stream))
        .route("/live/matches", get(live_updates::matches))
        .route("/notifications/read-all", post(notifications::read_all))
        .route("/notifications/{id}/open", get(notifications::open))
        .route("/notifications/{id}/read", post(notifications::read_one))
        .route("/items/{id}/watch", post(notifications::watch_item))
        .route("/changes/{id}/watch", post(notifications::watch_change))
        .route(
            "/account/notifications",
            post(notifications::update_settings),
        )
        .route(
            "/account/notifications/test",
            post(notifications::send_test),
        )
        // changes
        .route("/changes", get(changes::list).post(changes::create))
        .route("/changes/new", get(changes::new_form))
        .route("/changes/{id}", get(changes::show).post(changes::update))
        .route("/changes/{id}/items", post(changes::add_item))
        .route("/changes/{id}/actions", post(changes::add_action))
        .route(
            "/changes/{id}/dependencies",
            post(changes::add_dependencies),
        )
        .route(
            "/changes/{id}/items/{revision_id}/remove",
            post(changes::remove_item),
        )
        .route("/changes/{id}/reviewers", post(changes::add_reviewer))
        .route(
            "/changes/{id}/reviewers/{user_id}/remove",
            post(changes::remove_reviewer),
        )
        .route(
            "/changes/{id}/reviewers/{user_id}/replace",
            post(changes::replace_reviewer),
        )
        .route("/changes/{id}/submit", post(changes::submit))
        .route("/changes/{id}/review", post(changes::review))
        .route("/changes/{id}/withdraw", post(changes::withdraw))
        .route("/changes/{id}/reopen", post(changes::reopen))
        .route("/changes/{id}/cancel", post(changes::cancel))
        .route("/changes/{id}/take-over", post(changes::take_over))
        // change requests (ECR)
        .route("/requests", get(requests::list).post(requests::create))
        .route("/requests/new", get(requests::new_form))
        .route("/requests/{id}", get(requests::show).post(requests::update))
        .route("/requests/{id}/comments", post(requests::comment))
        .route("/requests/{id}/triage", post(requests::triage))
        .route("/requests/{id}/assign", post(requests::assign))
        .route("/requests/{id}/decide", post(requests::decide))
        .route("/requests/{id}/reopen", post(requests::reopen))
        .route("/requests/{id}/withdraw", post(requests::withdraw))
        .route(
            "/requests/{id}/create-change",
            post(requests::create_change),
        )
        .route("/requests/{id}/link-change", post(requests::link_change))
        .route("/requests/{id}/items", post(requests::add_item))
        .route(
            "/requests/{id}/items/{item_id}/remove",
            post(requests::remove_item),
        )
        .route(
            "/requests/{id}/attachments",
            post(requests::attach).layer(DefaultBodyLimit::max(attachment_limit)),
        )
        .route("/requests/{id}/watch", post(notifications::watch_request))
        .route(
            "/request-attachments/{id}",
            get(requests::download_attachment),
        )
        .route(
            "/request-attachments/{id}/delete",
            post(requests::delete_attachment),
        )
        // projects & administration
        .route(
            "/projects",
            get(admin::projects).post(admin::create_project),
        )
        .route(
            "/projects/{id}",
            get(admin::project_show).post(admin::update_project),
        )
        .route("/projects/{id}/numbering", post(admin::update_numbering))
        .route(
            "/projects/{id}/default-cad",
            post(admin::update_default_cad),
        )
        .route("/projects/{id}/visibility", post(admin::update_visibility))
        .route("/projects/{id}/policy", post(admin::update_policy))
        .route("/projects/{id}/access", post(admin::update_access))
        .route("/projects/{id}/conditions", post(admin::update_conditions))
        .route(
            "/projects/{id}/access-review",
            get(admin::access_review).post(admin::confirm_access_review),
        )
        .route(
            "/projects/{id}/access-review.csv",
            get(admin::access_review_csv),
        )
        .route("/projects/{id}/access-log", get(admin::access_log_page))
        .route("/projects/{id}/checkouts", get(admin::checkouts_page))
        .route(
            "/projects/{id}/review-policy",
            post(admin::update_review_policy),
        )
        .route("/projects/{id}/elevate", post(admin::elevate))
        .route("/projects/{id}/elevate/end", post(admin::end_elevation))
        .route("/projects/{id}/members", post(admin::add_member))
        .route(
            "/projects/{id}/result-templates",
            post(admin::add_result_template),
        )
        .route(
            "/result-templates/{id}/delete",
            post(admin::delete_result_template),
        )
        .route(
            "/projects/{id}/members/{user_id}/remove",
            post(admin::remove_member),
        )
        .route(
            "/projects/{id}/members/{user_id}/demote",
            post(admin::demote_member),
        )
        .route(
            "/projects/{id}/members/{user_id}/release-checkouts",
            post(admin::release_member_checkouts),
        )
        .route("/projects/{id}/season", get(season::page).post(season::run))
        .route("/admin/users", get(admin::users).post(admin::create_user))
        .route(
            "/admin/users/{id}",
            get(admin::user_edit).post(admin::update_user),
        )
        .route("/admin/users/{id}/password", post(admin::reset_password))
        .route("/admin/users/{id}/handover", post(admin::handover))
        .route("/admin/users/{id}/offboard", post(admin::offboard))
        .route(
            "/admin/users/{id}/release-checkouts",
            post(admin::release_user_checkouts),
        )
        .route("/users/{id}/holdings", get(admin::user_holdings))
        .route("/admin/audit", get(admin::audit))
        .route("/admin/audit/export", get(admin::audit_export))
        .route("/admin/ai", get(admin::ai))
        .route("/admin/usage", get(usage::page))
        .route("/admin/usage/sharing", post(usage::set_share))
        .route("/admin/branding", get(branding::page))
        .route("/admin/branding/name", post(branding::set_name))
        .route(
            "/admin/branding/{kind}",
            post(branding::upload).layer(DefaultBodyLimit::max(
                crate::services::branding::MAX_LOGO_BYTES + 64 * 1024,
            )),
        )
        .route("/admin/branding/{kind}/reset", post(branding::reset))
        .route("/branding/{kind}", get(branding::logo))
        .route(
            "/admin/attributes",
            get(attributes::list).post(attributes::create),
        )
        .route(
            "/admin/attributes/{id}",
            get(attributes::show).post(attributes::update),
        )
        .route(
            "/admin/webhooks",
            get(webhooks::list).post(webhooks::create),
        )
        .route(
            "/admin/webhooks/{id}",
            get(webhooks::show).post(webhooks::update),
        )
        .route("/admin/webhooks/{id}/delete", post(webhooks::delete))
        .route(
            "/admin/webhooks/{id}/rotate-secret",
            post(webhooks::rotate_secret),
        )
        .route("/admin/webhooks/{id}/test", post(webhooks::test))
        .route(
            "/admin/webhooks/{id}/deliveries/{delivery_id}/retry",
            post(webhooks::retry),
        )
        // own account
        .route("/account", get(account::show))
        .route("/account/password", post(account::change_password))
        .route("/account/tokens", post(account::create_token))
        .route("/account/tokens/{id}/revoke", post(account::revoke_token))
        .route("/account/skin", post(account::set_skin))
        .route("/account/preferred-cad", post(account::set_preferred_cad))
        .route("/account/language", post(account::set_language))
        .route("/account/space-mouse", post(account::set_space_mouse))
        // sign-in of the desktop app
        .route(
            "/desktop/authorize",
            get(desktop::authorize_page).post(desktop::authorize_submit),
        )
        // static assets
        .route("/static/style.css", get(static_asset))
        .route("/static/app.js", get(static_asset))
        .route("/static/media/{*path}", get(static_asset))
        .route("/static/shared/{*path}", get(static_asset))
        .route("/static/favicon.svg", get(favicon))
        .route("/favicon.ico", get(favicon))
        .fallback(not_found)
        .layer(middleware::from_fn_with_state(state.clone(), csrf_guard))
        .layer(middleware::from_fn_with_state(state.clone(), html_errors))
        .layer(middleware::from_fn(script_redirects))
}

/// Header set by `static/app.js` when it sends a form itself (uploads with
/// a progress bar and a cancel button).
pub(crate) const SCRIPT_HEADER: &str = "x-teamcraft-script";

/// A script-sent form gets the redirect target as JSON instead of a `303`,
/// which XMLHttpRequest would follow on its own and thereby consume the flash
/// message; the script then navigates there. Cookies (the flash) stay.
async fn script_redirects(req: Request, next: Next) -> Response {
    let scripted = req.headers().contains_key(SCRIPT_HEADER);
    let response = next.run(req).await;
    if !scripted || response.status() != StatusCode::SEE_OTHER {
        return response;
    }
    let location = response
        .headers()
        .get(header::LOCATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("/")
        .to_string();
    let cookies: Vec<HeaderValue> = response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .cloned()
        .collect();
    let mut json = axum::Json(json!({ "location": location })).into_response();
    for cookie in cookies {
        json.headers_mut().append(header::SET_COOKIE, cookie);
    }
    json.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    json
}

// ---------------------------------------------------------------------------
// Page context & rendering
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Flash {
    /// `success`, `error` or `info`
    pub kind: String,
    pub message: String,
}

impl Flash {
    pub fn success(message: impl Into<String>) -> Self {
        Flash {
            kind: "success".into(),
            message: message.into(),
        }
    }

    pub fn error(message: impl Into<String>) -> Self {
        Flash {
            kind: "error".into(),
            message: message.into(),
        }
    }

    pub fn info(message: impl Into<String>) -> Self {
        Flash {
            kind: "info".into(),
            message: message.into(),
        }
    }
}

/// The signed-in user plus a pending flash message and the number of unread
/// notifications (bell in the header).
pub struct WebCtx {
    pub me: Actor,
    pub flash: Option<Flash>,
    pub unread: i64,
    /// Replaced logos for the header and footer.
    pub branding: crate::services::branding::Branding,
    /// Path and query of this request: the `back` target of the forms in the
    /// header (appearance), so they return here without JavaScript too.
    pub here: String,
    /// The page language (#379): the one saved on the account, else from
    /// `Accept-Language`, English by default.
    pub lang: &'static str,
    /// Live updates (#603): the feed cursor of a `GET` page, taken here –
    /// before the handler reads the page's data – so `static/live.js` asks
    /// `GET /live/feed?since=` for exactly what changed after.
    pub live_cursor: Option<String>,
}

impl FromRequestParts<AppState> for WebCtx {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let WebUser(me) = WebUser::from_request_parts(parts, state).await?;
        // first, before anything of the page is read – the bell included
        let live_cursor = if parts.method == Method::GET {
            Some(crate::services::feed::cursor_now(&state.db).await?)
        } else {
            None
        };
        let unread = crate::services::notifications::unread_count(&state.db, &me).await?;
        let branding = crate::services::branding::current(&state.db).await?;
        Ok(WebCtx {
            lang: messages::page_language(&me, &parts.headers),
            me,
            flash: read_flash(&parts.headers),
            unread,
            branding,
            here: parts
                .uri
                .path_and_query()
                .map(|p| p.as_str().to_string())
                .unwrap_or_else(|| "/".to_string()),
            live_cursor,
        })
    }
}

pub(crate) fn read_flash(headers: &HeaderMap) -> Option<Flash> {
    auth::cookie_value(headers, auth::FLASH_COOKIE)
        .filter(|v| !v.is_empty())
        .and_then(|v| hex::decode(v).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
}

/// A revision's file list (JSON rows with their `format` id) split for the
/// user's preferred CAD program (`cadformat::group_by_family`): the visible
/// group first, then – only when it has files – the collapsed group of the
/// native files of other CAD programs with their count and program names.
/// Display only; the template shows the second group in a `<details>`.
pub(crate) fn file_groups(preferred: &str, files: &[Value]) -> Value {
    let formats: Vec<&str> = files
        .iter()
        .map(|f| f.get("format").and_then(Value::as_str).unwrap_or(""))
        .collect();
    let grouping = crate::cadformat::group_by_family(preferred, &formats);
    let (mut shown, mut other) = (Vec::new(), Vec::new());
    for (file, collapsed) in files.iter().zip(&grouping.collapsed) {
        if *collapsed {
            other.push(file.clone());
        } else {
            shown.push(file.clone());
        }
    }
    let mut groups = vec![json!({ "files": shown, "collapsed": false })];
    if !other.is_empty() {
        groups.push(json!({
            "files": other,
            "collapsed": true,
            "count": grouping.collapsed_count(),
            "families": grouping.other_families.join(", "),
        }));
    }
    json!(groups)
}

fn me_json(me: &Actor) -> Value {
    json!({
        "id": me.id,
        "username": me.username,
        "display_name": me.display_name,
        "initials": domain::initials(&me.display_name, &me.username),
        "avatar": domain::avatar_tint(&me.username),
        "role": me.role,
        "skin": me.skin,
        "preferred_cad": me.preferred_cad,
        "language": me.language,
        "is_admin": me.is_admin(),
        "can_edit": me.can_edit(),
    })
}

/// The skin remembered in the browser (for pages without a session).
pub(crate) fn skin_from_cookie(headers: &HeaderMap) -> &'static str {
    domain::skin_or_default(&auth::cookie_value(headers, SKIN_COOKIE).unwrap_or_default())
}

/// `Set-Cookie` value remembering a skin for one year.
pub(crate) fn skin_cookie(st: &AppState, skin: &str) -> Option<HeaderValue> {
    let secure = if st.config.cookie_secure {
        "; Secure"
    } else {
        ""
    };
    HeaderValue::from_str(&format!(
        "{SKIN_COOKIE}={}; Path=/; HttpOnly; SameSite=Lax; Max-Age=31536000{secure}",
        domain::skin_or_default(skin)
    ))
    .ok()
}

/// Renders a page for a signed-in user.
pub(crate) fn render(
    st: &AppState,
    ctx: &WebCtx,
    template: &str,
    data: Value,
) -> AppResult<Response> {
    let mut data = data;
    if let Value::Object(map) = &mut data {
        map.insert("me".into(), me_json(&ctx.me));
        map.insert("skin".into(), json!(ctx.me.skin));
        map.insert("unread_notifications".into(), json!(ctx.unread));
        map.insert("here".into(), json!(ctx.here));
        map.insert("branding".into(), json!(ctx.branding));
        map.insert("lang".into(), json!(ctx.lang));
        map.insert("live_cursor".into(), json!(ctx.live_cursor));
        map.insert(
            "assistant_enabled".into(),
            json!(crate::services::assistant::enabled(st)),
        );
    }
    render_public(st, template, data, ctx.flash.clone())
}

/// Renders a page that does not require a signed-in user (login, errors).
/// The skin is taken from `data.skin` (default: the house skin).
pub(crate) fn render_public(
    st: &AppState,
    template: &str,
    data: Value,
    flash: Option<Flash>,
) -> AppResult<Response> {
    let mut data = data;
    let has_flash = flash.is_some();
    if let Value::Object(map) = &mut data {
        // error messages reach the pages in English and are worded in the
        // page's language here (#476); success messages are built in it
        let lang = map
            .get("lang")
            .and_then(Value::as_str)
            .unwrap_or("en")
            .to_string();
        if let Some(Value::String(error)) = map.get_mut("error") {
            *error = crate::i18n::error_message(&lang, error);
        }
        let flash = flash.map(|mut flash| {
            if flash.kind == "error" {
                flash.message = crate::i18n::error_message(&lang, &flash.message);
            }
            flash
        });
        map.insert("flash".into(), json!(flash));
        map.insert("local_login".into(), json!(st.config.local_login));
        // a hosted live demo: the banner on every page, the account on the login page
        map.insert(
            "demo".into(),
            json!(st
                .config
                .demo
                .as_ref()
                .map(|d| json!({ "username": d.username, "password": d.password }))),
        );
        let skin = map
            .get("skin")
            .and_then(Value::as_str)
            .map(domain::skin_or_default)
            .unwrap_or(domain::DEFAULT_SKIN);
        map.insert("skin".into(), json!(skin));
        map.insert(
            "skin_scheme".into(),
            json!(domain::skin_scheme(skin).as_str()),
        );
    }
    let html = st
        .templates
        .get_template(template)?
        .render(minijinja::value::Serde(&data))?;
    let mut response = Html(html).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if has_flash {
        if let Ok(v) = HeaderValue::from_str(&auth::clear_flash_cookie(&st.config)) {
            response.headers_mut().append(header::SET_COOKIE, v);
        }
    }
    Ok(response)
}

/// `303 See Other` to `to`.
pub(crate) fn redirect(to: &str) -> Response {
    Redirect::to(to).into_response()
}

/// Redirect that shows `flash` on the next page.
pub(crate) fn redirect_flash(st: &AppState, to: &str, flash: Flash) -> Response {
    let mut flash = flash;
    if flash.message.chars().count() > 600 {
        flash.message = flash.message.chars().take(600).collect::<String>() + "…";
    }
    let mut response = redirect(to);
    let encoded = hex::encode(serde_json::to_vec(&flash).unwrap_or_default());
    if let Ok(v) = HeaderValue::from_str(&auth::flash_cookie(&st.config, &encoded)) {
        response.headers_mut().append(header::SET_COOKIE, v);
    }
    response
}

/// Errors caused by the user (as opposed to bugs or outages).
pub(crate) fn is_user_error(e: &AppError) -> bool {
    matches!(
        e,
        AppError::BadRequest(_)
            | AppError::Conflict(_)
            | AppError::Forbidden(_)
            | AppError::NotFound(_)
            | AppError::PayloadTooLarge(_)
            | AppError::Unavailable(_)
            | AppError::TooManyRequests { .. }
    )
}

/// Finishes a form action: on success redirect to the target returned by
/// `on_ok` with a success message; on user errors redirect to `back` with
/// the error message; internal errors propagate to the error page.
pub(crate) fn finish<T>(
    st: &AppState,
    result: AppResult<T>,
    back: &str,
    on_ok: impl FnOnce(T) -> (String, String),
) -> AppResult<Response> {
    match result {
        Ok(value) => {
            let (to, message) = on_ok(value);
            Ok(redirect_flash(st, &to, Flash::success(message)))
        }
        Err(e) if is_user_error(&e) => {
            Ok(redirect_flash(st, back, Flash::error(e.public_message())))
        }
        Err(e) => Err(e),
    }
}

/// An `.xlsx` download with a sanitised file name (`Content-Disposition`).
pub(crate) fn xlsx_response(bytes: Vec<u8>, filename: &str) -> Response {
    let safe: String = filename
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let mut response = bytes.into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        ),
    );
    if let Ok(value) = HeaderValue::from_str(&format!("attachment; filename=\"{safe}\"")) {
        response
            .headers_mut()
            .insert(header::CONTENT_DISPOSITION, value);
    }
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// Parses an optional UUID form/query value; empty strings mean `None`.
pub(crate) fn parse_opt_uuid(field: &str, value: Option<&str>) -> AppResult<Option<Uuid>> {
    match value.map(str::trim).filter(|v| !v.is_empty()) {
        None => Ok(None),
        Some(v) => Uuid::parse_str(v)
            .map(Some)
            .map_err(|_| AppError::BadRequest(format!("{field}: invalid identifier."))),
    }
}

/// Builds the pagination block used by list templates.
pub(crate) fn pagination(page: i64, total: i64, per_page: i64) -> Value {
    let pages = ((total + per_page - 1) / per_page).max(1);
    let page = page.clamp(1, pages);
    json!({
        "page": page,
        "pages": pages,
        "total": total,
        "prev": if page > 1 { Some(page - 1) } else { None },
        "next": if page < pages { Some(page + 1) } else { None },
    })
}

// ---------------------------------------------------------------------------
// Middleware
// ---------------------------------------------------------------------------

/// Replaces JSON error bodies by HTML pages and sends unauthenticated users
/// to the login page.
async fn html_errors(State(st): State<AppState>, req: Request, next: Next) -> Response {
    let target = req
        .uri()
        .path_and_query()
        .map(|p| p.as_str().to_string())
        .unwrap_or_else(|| "/".into());
    let is_get = req.method() == Method::GET;
    let skin = skin_from_cookie(req.headers());
    let accepted = messages::accept_language(req.headers());
    let request_id = req
        .extensions()
        .get::<crate::RequestId>()
        .map(|r| r.0.clone());
    let path = target.split('?').next().unwrap_or("");
    let passes_through = keeps_json_errors(path);
    // what the signed-in user of a 4xx page is resolved from (#524): copied
    // only when a page may be rendered and a session cookie can sign one in
    let shell = (!passes_through
        && auth::cookie_value(req.headers(), auth::SESSION_COOKIE).is_some())
    .then(|| {
        (
            req.uri().clone(),
            req.headers().clone(),
            req.extensions()
                .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
                .cloned(),
        )
    });
    let response = next.run(req).await;
    if passes_through {
        // shown by the page's own script, in the browser's language
        return crate::error::localized(response, accepted).await;
    }
    let Some(info) = response.extensions().get::<ErrorInfo>().cloned() else {
        return response;
    };
    if info.status == StatusCode::UNAUTHORIZED {
        let to = if is_get && target != "/" {
            format!("/login?next={}", util::pct_encode(&target))
        } else {
            "/login".to_string()
        };
        return redirect(&to);
    }
    // the replaced logos, as on the other pages; not for server errors, whose
    // cause may be the database itself (then the built-in logos are shown)
    let branding = if info.status.is_server_error() {
        crate::services::branding::Branding::default()
    } else {
        crate::services::branding::current(&st.db)
            .await
            .unwrap_or_default()
    };
    let ctx = match shell {
        Some(shell) if keeps_app_shell(info.status) => error_page_ctx(&st, shell).await,
        _ => None,
    };
    let lang = ctx.as_ref().map_or(accepted, |ctx| ctx.lang);
    let data = json!({
        "lang": lang,
        "status": info.status.as_u16(),
        "reason": info.status.canonical_reason().unwrap_or("Error"),
        "message": crate::i18n::error_message(lang, &info.message),
        // *Copy details* (#381): what a bug report needs, nothing more
        "path": path,
        "time": chrono::Utc::now().format("%Y-%m-%d %H:%M:%S UTC").to_string(),
        // not `version`: the footer adds `build` to that one itself
        "report_version": crate::build_label::version_text(),
        // the `x-request-id` of this answer: matches the server log line
        "request_id": request_id,
        "report_details": offers_bug_report(info.status),
        "skin": skin,
        "branding": branding,
    });
    let rendered = match &ctx {
        Some(ctx) => render(&st, ctx, "error.html", data),
        None => render_public(&st, "error.html", data, None),
    };
    match rendered {
        Ok(mut page) => {
            *page.status_mut() = info.status;
            page
        }
        Err(_) => (info.status, info.message).into_response(),
    }
}

/// Paths whose errors stay JSON: the viewer fetches preview meshes and exact
/// surfaces itself and shows the JSON error message; so do the chunked upload of app.js (a 401
/// too, it then asks to sign in), the assistant and the live updates
/// (static/live.js stops at a 401 instead of reading the login page).
fn keeps_json_errors(path: &str) -> bool {
    path.ends_with("/mesh")
        || path.ends_with("/surfaces")
        || path.ends_with("/drawing")
        || path.ends_with("/board/data")
        || path == "/uploads"
        || path.starts_with("/uploads/")
        || path.starts_with("/assistant/")
        || path.starts_with("/live/")
}

/// Whether an error page offers *Details for a bug report* (#381): only for
/// server errors. A missing or hidden object (404, also need-to-know) or a
/// refusal (403) is not a bug, and the details would invite reports of it
/// (#524).
pub(crate) fn offers_bug_report(status: StatusCode) -> bool {
    status.is_server_error()
}

/// Whether an error page keeps the app shell (top bar and navigation) for a
/// signed-in user (#524): for client errors, so a 404 is a page of the app
/// with a way on. Server errors stay plain – their cause may be the database
/// the shell is read from.
pub(crate) fn keeps_app_shell(status: StatusCode) -> bool {
    status.is_client_error()
}

/// The signed-in user of a request that ended in an error page, read again
/// from its URI, headers and peer address (the handler's own extractors are
/// gone with its request) as a read-only GET. `None` without a valid session
/// or when reading it fails – the page is then shown without the shell.
async fn error_page_ctx(
    st: &AppState,
    (uri, headers, peer): (
        Uri,
        HeaderMap,
        Option<axum::extract::ConnectInfo<std::net::SocketAddr>>,
    ),
) -> Option<WebCtx> {
    let mut req = Request::new(axum::body::Body::empty());
    *req.uri_mut() = uri;
    *req.headers_mut() = headers;
    if let Some(peer) = peer {
        req.extensions_mut().insert(peer);
    }
    let (mut parts, _) = req.into_parts();
    WebCtx::from_request_parts(&mut parts, st).await.ok()
}

/// Rejects cross-site form submissions (defence in depth on top of
/// `SameSite=Lax` cookies): the `Origin` (or `Referer`) of every
/// non-GET request must match the host the browser talked to.
async fn csrf_guard(State(st): State<AppState>, req: Request, next: Next) -> Response {
    let safe = matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS);
    if !safe && !same_origin(req.headers(), &st.config.public_url) {
        tracing::warn!(
            origin = ?req.headers().get(header::ORIGIN),
            path = %crate::logged_path(req.extensions(), req.uri(), st.config.log_route_templates),
            "blocked cross-site request"
        );
        return AppError::Forbidden(
            "Cross-site request blocked. Reload the page and try again.".into(),
        )
        .into_response();
    }
    next.run(req).await
}

fn authority(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}

/// Whether the request originates from a page served by this instance.
pub(crate) fn same_origin(headers: &HeaderMap, public_url: &str) -> bool {
    let header_str = |name: header::HeaderName| headers.get(name).and_then(|v| v.to_str().ok());
    let source = match header_str(header::ORIGIN) {
        Some("null") => return false,
        Some(origin) => authority(origin),
        None => match header_str(header::REFERER) {
            Some(referer) => authority(referer),
            // Neither header: browsers send one on every cross-site POST, so a
            // request without both is not a browser form post (F4).
            None => return false,
        },
    };
    let Some(source) = source else { return false };
    let mut allowed: Vec<String> = Vec::new();
    if let Some(host) = header_str(header::HOST) {
        allowed.push(host.to_ascii_lowercase());
    }
    if let Some(fwd) = header_str(header::HeaderName::from_static("x-forwarded-host")) {
        if let Some(first) = fwd.split(',').next() {
            allowed.push(first.trim().to_ascii_lowercase());
        }
    }
    if let Some(public) = authority(public_url) {
        allowed.push(public);
    }
    allowed.contains(&source)
}

// ---------------------------------------------------------------------------
// Static assets & fallback
// ---------------------------------------------------------------------------

/// Embedded stylesheets, scripts, logos and fonts (see `assets`).
async fn static_asset(uri: Uri, headers: HeaderMap) -> Response {
    match assets::resolve(uri.path(), uri.query()) {
        Some((asset, current)) => assets::respond(asset, current, &headers),
        None => not_found().await.into_response(),
    }
}

/// The TeamCraft icon is the favicon.
async fn favicon(uri: Uri, headers: HeaderMap) -> Response {
    match assets::resolve(assets::FAVICON, uri.query()) {
        Some((asset, current)) => assets::respond(asset, current, &headers),
        None => not_found().await.into_response(),
    }
}

async fn not_found() -> AppError {
    AppError::NotFound("The page you are looking for does not exist.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.insert(
                header::HeaderName::from_static(k),
                HeaderValue::from_static(v),
            );
        }
        h
    }

    /// #524: bug-report details only for server errors; the app shell for
    /// client errors (404, 403, need-to-know not found) only.
    #[test]
    fn error_pages_report_details_and_shell_by_status() {
        for status in [
            StatusCode::BAD_REQUEST,
            StatusCode::FORBIDDEN,
            StatusCode::NOT_FOUND,
            StatusCode::CONFLICT,
            StatusCode::PAYLOAD_TOO_LARGE,
        ] {
            assert!(!offers_bug_report(status), "{status}");
            assert!(keeps_app_shell(status), "{status}");
        }
        for status in [
            StatusCode::INTERNAL_SERVER_ERROR,
            StatusCode::BAD_GATEWAY,
            StatusCode::SERVICE_UNAVAILABLE,
        ] {
            assert!(offers_bug_report(status), "{status}");
            assert!(!keeps_app_shell(status), "{status}");
        }
    }

    #[test]
    fn origin_checks() {
        let public = "https://plm.example.org";
        assert!(same_origin(
            &headers(&[("origin", "https://plm.example.org")]),
            public
        ));
        assert!(same_origin(
            &headers(&[
                ("origin", "http://localhost:8080"),
                ("host", "localhost:8080")
            ]),
            public
        ));
        assert!(same_origin(
            &headers(&[
                ("origin", "https://proxy.example.org"),
                ("x-forwarded-host", "proxy.example.org")
            ]),
            public
        ));
        assert!(!same_origin(
            &headers(&[
                ("origin", "https://evil.example"),
                ("host", "plm.example.org")
            ]),
            public
        ));
        assert!(!same_origin(&headers(&[("origin", "null")]), public));
        assert!(same_origin(
            &headers(&[("referer", "https://plm.example.org/items?q=1")]),
            public
        ));
        assert!(!same_origin(
            &headers(&[("referer", "https://evil.example/x")]),
            public
        ));
        // F4: neither header present is refused.
        assert!(!same_origin(&headers(&[]), public));
    }

    #[test]
    fn pagination_block() {
        let p = pagination(2, 120, 50);
        assert_eq!(p["pages"], 3);
        assert_eq!(p["prev"], 1);
        assert_eq!(p["next"], 3);
        let single = pagination(1, 0, 50);
        assert_eq!(single["pages"], 1);
        assert!(single["next"].is_null());
    }

    #[test]
    fn file_groups_put_other_cad_programs_into_a_second_group() {
        let files = vec![
            json!({ "filename": "bracket.prt", "format": "nx-part" }),
            json!({ "filename": "bracket.sldprt", "format": "solidworks-part" }),
            json!({ "filename": "bracket.step", "format": "step" }),
            json!({ "filename": "bracket.ipt", "format": "inventor-part" }),
        ];
        let names = |g: &Value| -> Vec<String> {
            g["files"]
                .as_array()
                .unwrap()
                .iter()
                .map(|f| f["filename"].as_str().unwrap().to_string())
                .collect()
        };
        let groups = file_groups("nx", &files);
        assert_eq!(groups.as_array().map(Vec::len), Some(2));
        assert_eq!(names(&groups[0]), ["bracket.prt", "bracket.step"]);
        assert_eq!(groups[0]["collapsed"], false);
        assert_eq!(names(&groups[1]), ["bracket.sldprt", "bracket.ipt"]);
        assert_eq!(groups[1]["collapsed"], true);
        assert_eq!(groups[1]["count"], 2);
        assert_eq!(groups[1]["families"], "SolidWorks, Inventor");

        // no preference, or no file of the preferred program: one group with all
        for preferred in ["", "creo"] {
            let groups = file_groups(preferred, &files);
            assert_eq!(groups.as_array().map(Vec::len), Some(1), "{preferred}");
            assert_eq!(names(&groups[0]).len(), 4);
        }
        // an empty list still gives one (empty) group
        assert_eq!(file_groups("nx", &[]).as_array().map(Vec::len), Some(1));
    }
}
