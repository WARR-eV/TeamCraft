//! The vault explorer page: folder tree, item list with locks, detail pane
//! with files and one-click check-out / check-in / cancel.

use axum::{
    extract::{Query, State},
    response::Response,
};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use super::{render, WebCtx};
use crate::ids::RevisionId;
use crate::{
    auth::Actor,
    domain::ArchivedFilter,
    error::{AppError, AppResult},
    preview::PreviewFormat,
    services::{
        archive::{self, ArchivedBrowse},
        explorer::{self, Listing},
        files, revisions,
    },
    util, AppState,
};

#[derive(Deserialize, Default)]
pub struct ExplorerQuery {
    /// `mine` (default), `locked`, `none`, `search` or a project group id.
    folder: Option<String>,
    /// Selected revision (detail pane).
    rev: Option<String>,
    #[serde(default)]
    q: String,
    /// `include`: also archived items, where the user may see them (#652).
    /// Only in the address – a visit without it starts without them.
    archived: Option<String>,
}

/// The part of a vault address that switches the archived items on.
const ARCHIVED_ON: &str = "&archived=include";

/// Whether the page's address asks for the archived items; where they are
/// shown is up to `archive::browse_rights`.
fn asks_for_archived(query: &ExplorerQuery) -> bool {
    ArchivedFilter::parse_opt(query.archived.as_deref()) == ArchivedFilter::Include
}

/// The search text and folder of a vault page: `search` for a text without
/// a folder, `mine` for neither.
fn text_and_folder(query: &ExplorerQuery) -> (String, String) {
    let q = query.q.trim().to_string();
    let folder = match query.folder.as_deref().map(str::trim) {
        Some("") | None if !q.is_empty() => "search".to_string(),
        Some("") | None => "mine".to_string(),
        Some(f) => f.to_string(),
    };
    (q, folder)
}

/// The listing of a folder for `me`; an unknown folder is a bad request.
fn listing_of<'a>(folder: &str, q: &'a str, me: &Actor) -> AppResult<Listing<'a>> {
    Ok(match folder {
        "mine" => Listing::CheckedOutBy(me.id),
        "favorites" => Listing::Favorites(me.id),
        "locked" => Listing::AllCheckedOut,
        "none" => Listing::Unassigned,
        "search" => Listing::Search(q),
        id => Listing::Project(
            Uuid::parse_str(id).map_err(|_| AppError::BadRequest("Unknown folder.".into()))?,
        ),
    })
}

/// Which of `ids` the vault page at `uri` (`/vault?…`, as the browser
/// shows it) lists now, with `me`'s rights – for the live updates of the
/// page (#603, `super::live_updates`). Nothing for a query string the page
/// itself would refuse.
pub(super) async fn matching(
    st: &AppState,
    me: &Actor,
    uri: &axum::http::Uri,
    ids: &[Uuid],
) -> AppResult<Vec<Uuid>> {
    let Ok(Query(query)) = Query::<ExplorerQuery>::try_from_uri(uri) else {
        return Ok(Vec::new());
    };
    let (q, folder) = text_and_folder(&query);
    let Ok(listing) = listing_of(&folder, &q, me) else {
        return Ok(Vec::new());
    };
    let archived = if asks_for_archived(&query) {
        archive::browse_rights(&st.db, me).await?
    } else {
        ArchivedBrowse::none()
    };
    explorer::matching(&st.db, me, listing, &q, &archived, ids).await
}

pub async fn show(
    State(st): State<AppState>,
    ctx: WebCtx,
    Query(query): Query<ExplorerQuery>,
) -> AppResult<Response> {
    let (q, folder) = text_and_folder(&query);
    let listing = listing_of(&folder, &q, &ctx.me)?;
    // an empty project group offers New item / Import BOM only to who may
    // create items in it: a CAD editor who is a member, or an administrator
    // (#423) – not to every CAD editor who can see the group
    let can_create = matches!(listing, Listing::Project(id) if ctx.me.can_edit_project(Some(id)));
    // archived items: the switch is offered where it changes the list, and
    // carried from folder to folder; it does nothing for who may not use it
    let rights = archive::browse_rights(&st.db, &ctx.me).await?;
    let archived_on = asks_for_archived(&query) && rights.anywhere();
    let archived_may = listing.may_show_archived(&rights);
    let left_out = ArchivedBrowse::none();
    let archived = if archived_on { &rights } else { &left_out };
    let (folders, entries) = tokio::try_join!(
        explorer::folders(&st.db, &ctx.me, archived),
        explorer::list(&st.db, &ctx.me, listing, &q, archived)
    )?;

    // the detail pane of the selected revision
    let rev_id = super::parse_opt_uuid("Revision", query.rev.as_deref())?;
    let selected = match rev_id {
        None => None,
        Some(id) => {
            let (rev, file_list) = tokio::try_join!(
                revisions::get(&st.db, &ctx.me, RevisionId(id)),
                files::list(&st.db, &ctx.me, id)
            )?;
            let me = &ctx.me;
            let can_work = revisions::ensure_checkout_possible(&rev, me).is_ok();
            let file_list: Vec<_> = file_list
                .into_iter()
                .map(|f| {
                    let preview = PreviewFormat::of_format(&f.format)
                        .or_else(|| PreviewFormat::of(&f.filename))
                        .is_some();
                    let mut value = json!(f);
                    value["preview"] = json!(preview);
                    value["drawing"] = json!(crate::drawing::supports(&f.format));
                    value
                })
                .collect();
            let release = revisions::release_rule(&st.db, me, &rev).await?;
            Some(json!({
                "rev": rev,
                "file_groups": super::file_groups(&me.preferred_cad, &file_list),
                "files": file_list,
                "can": {
                    "checkout": can_work && rev.checked_out_by.is_none(),
                    "checkin": rev.checked_out_by == Some(me.id),
                    "cancel_checkout": release == revisions::Release::Yes,
                    "release_with_reason": release == revisions::Release::WithReason,
                    "restore": rev.item_archived_at.is_some() && rights.in_group(rev.project_id),
                },
            }))
        }
    };
    // the address of this page, with or without the archived items
    let address = |archived: bool| {
        format!(
            "/vault?folder={}{}{}{}",
            util::pct_encode(&folder),
            if q.is_empty() {
                String::new()
            } else {
                format!("&q={}", util::pct_encode(&q))
            },
            if archived { ARCHIVED_ON } else { "" },
            rev_id.map(|id| format!("&rev={id}")).unwrap_or_default(),
        )
    };
    let here = address(archived_on);
    render(
        &st,
        &ctx,
        "explorer.html",
        json!({
            "folders": folders,
            "folder": folder,
            "can_create": can_create,
            "entries": entries,
            "limit": explorer::LIMIT,
            "q": q,
            "selected": selected,
            // archived items: shown now, whether the user may switch them on
            // in this list, the address of the switch and what the links of
            // the page carry along
            "archived_on": archived_on,
            "archived_may": archived_may,
            "archived_switch": address(!archived_on),
            "archived_query": if archived_on { ARCHIVED_ON } else { "" },
            // return address of the lock actions (`?back=`); the restore form
            // returns to `here`, which `render` adds
            "back": util::pct_encode(&here),
            "max_upload_mb": st.config.max_upload_bytes / (1024 * 1024),
        }),
    )
}
