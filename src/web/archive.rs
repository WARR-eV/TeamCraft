//! The CAD archive in the web UI: *Send to trash*, the decision on a trash
//! request, *Withdraw*, *Restore* (forms on the revision page) and the
//! page `/archive` with the open requests.

use axum::{
    extract::{Path, State},
    response::Response,
    Form,
};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use super::messages::tr;
use super::{finish, render, WebCtx};
use crate::{
    error::{AppError, AppResult},
    services::archive,
    util, AppState,
};

#[derive(Deserialize)]
pub struct TrashForm {
    #[serde(default)]
    reason: String,
    /// A ticked checkbox: archive although other items still use it.
    confirm_used: Option<String>,
    back: Option<String>,
}

/// `POST /items/{id}/trash`: archives at once (managers, admins) or sends a
/// trash request (other CAD editors of the group).
pub async fn trash(
    State(st): State<AppState>,
    ctx: WebCtx,
    Path(id): Path<Uuid>,
    Form(form): Form<TrashForm>,
) -> AppResult<Response> {
    let back = util::safe_redirect_target(form.back.as_deref());
    let result = archive::send_to_trash(
        &st.db,
        &ctx.me,
        id,
        &form.reason,
        form.confirm_used.is_some(),
    )
    .await;
    finish(&st, result, &back, |done| {
        let message = if done.outcome == "archived" {
            tr(
                ctx.lang,
                "flash.archive.archived",
                &[("number", &done.item.number)],
            )
        } else {
            tr(
                ctx.lang,
                "flash.archive.trashed",
                &[("number", &done.item.number)],
            )
        };
        (back.clone(), message)
    })
}

#[derive(Deserialize)]
pub struct DecideForm {
    /// `archive` or `keep` (the button pressed); missing or anything else
    /// decides nothing and says so.
    #[serde(default)]
    decision: String,
    #[serde(default)]
    note: String,
    confirm_used: Option<String>,
    back: Option<String>,
}

/// `POST /items/{id}/archive/decide`: decides the open trash request of the
/// item (managers of the group, admins).
pub async fn decide(
    State(st): State<AppState>,
    ctx: WebCtx,
    Path(id): Path<Uuid>,
    Form(form): Form<DecideForm>,
) -> AppResult<Response> {
    let back = util::safe_redirect_target(form.back.as_deref());
    // the button pressed: never a decision by default
    let approve = match form.decision.as_str() {
        "archive" => Some(true),
        "keep" => Some(false),
        _ => None,
    };
    let result: AppResult<archive::ArchiveRequest> = async {
        let approve =
            approve.ok_or_else(|| AppError::BadRequest("Choose Archive or Keep.".into()))?;
        let request = archive::open_request_of(&st.db, &ctx.me, id).await?;
        archive::decide(
            &st.db,
            &ctx.me,
            request.id,
            approve,
            &form.note,
            form.confirm_used.is_some(),
        )
        .await
    }
    .await;
    finish(&st, result, &back, |done| {
        let message = if approve == Some(true) {
            tr(
                ctx.lang,
                "flash.archive.approved",
                &[
                    ("number", &done.item_number),
                    ("name", &done.requested_by_name),
                ],
            )
        } else {
            tr(
                ctx.lang,
                "flash.archive.kept",
                &[
                    ("number", &done.item_number),
                    ("name", &done.requested_by_name),
                ],
            )
        };
        (back.clone(), message)
    })
}

#[derive(Deserialize)]
pub struct BackForm {
    back: Option<String>,
}

/// `POST /items/{id}/archive/withdraw`: the requester takes their open
/// trash request back.
pub async fn withdraw(
    State(st): State<AppState>,
    ctx: WebCtx,
    Path(id): Path<Uuid>,
    Form(form): Form<BackForm>,
) -> AppResult<Response> {
    let back = util::safe_redirect_target(form.back.as_deref());
    let result: AppResult<archive::ArchiveRequest> = async {
        let request = archive::open_request_of(&st.db, &ctx.me, id).await?;
        archive::withdraw(&st.db, &ctx.me, request.id).await
    }
    .await;
    finish(&st, result, &back, |done| {
        (
            back.clone(),
            tr(
                ctx.lang,
                "flash.archive.withdrawn",
                &[("number", &done.item_number)],
            ),
        )
    })
}

/// `POST /items/{id}/restore`: takes the item out of the archive.
pub async fn restore(
    State(st): State<AppState>,
    ctx: WebCtx,
    Path(id): Path<Uuid>,
    Form(form): Form<BackForm>,
) -> AppResult<Response> {
    let back = util::safe_redirect_target(form.back.as_deref());
    let result = archive::restore(&st.db, &ctx.me, id).await;
    finish(&st, result, &back, |item| {
        (
            back.clone(),
            tr(
                ctx.lang,
                "flash.archive.restored",
                &[("number", &item.number)],
            ),
        )
    })
}

/// `GET /archive`: the open trash requests the user decides, their own, and
/// the way to the archived items (the item list with *Only archived items*).
pub async fn page(State(st): State<AppState>, ctx: WebCtx) -> AppResult<Response> {
    let (to_decide, mine) = tokio::try_join!(
        archive::to_decide(&st.db, &ctx.me),
        archive::open_by(&st.db, &ctx.me),
    )?;
    render(
        &st,
        &ctx,
        "archive.html",
        json!({ "to_decide": to_decide, "mine": mine }),
    )
}
