//! The CAD archive and its trash requests (`services::archive`).

use super::*;

use crate::services::archive;

/// `GET /api/v1/items/{number}/archive`: the archive state of an item for
/// the caller – archived or not, the open trash request, what *Send to
/// trash* does for the caller (`trash_action`: `archive`, `request` or
/// `refuse`), whether they decide (`can_decide`), what stands in the way
/// (`blockers`), which items still use it (`used_in`, `used_in_total`) –
/// and the item's earlier requests (`history`, newest first).
pub(super) async fn item_archive(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(number): Path<String>,
) -> AppResult<Json<Value>> {
    let item = items::get_by_number(&st.db, &me, &number).await?;
    let (info, history) = tokio::try_join!(
        archive::info(&st.db, &me, item.id),
        archive::of_item(&st.db, &me, item.id),
    )?;
    let mut body = json!(info);
    body["history"] = json!(history);
    Ok(Json(body))
}

#[derive(Deserialize, Default)]
pub(super) struct TrashBody {
    /// Why the item should go to the archive (optional, at most 2000 characters).
    #[serde(default)]
    reason: String,
    /// Archive although non-archived items still use it (managers).
    #[serde(default)]
    confirm_used: bool,
}

/// `POST /api/v1/items/{number}/trash` `{reason?, confirm_used?}`: *Send to
/// trash*. Managers of the group and administrators archive at once
/// (`outcome: "archived"`), other CAD editors of the group send a request
/// (`outcome: "requested"`, `request`).
pub(super) async fn item_trash(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(number): Path<String>,
    ApiJson(body): ApiJson<TrashBody>,
) -> AppResult<Json<Value>> {
    let item = items::get_by_number(&st.db, &me, &number).await?;
    let outcome =
        archive::send_to_trash(&st.db, &me, item.id, &body.reason, body.confirm_used).await?;
    Ok(Json(json!(outcome)))
}

/// `POST /api/v1/items/{number}/restore`: takes the item out of the archive
/// (managers of the group, administrators).
pub(super) async fn item_restore(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(number): Path<String>,
) -> AppResult<Json<Value>> {
    let item = items::get_by_number(&st.db, &me, &number).await?;
    let restored = archive::restore(&st.db, &me, item.id).await?;
    Ok(Json(json!(restored)))
}

/// `GET /api/v1/archive/requests`: the open trash requests the caller
/// decides (`to_decide`) and their own open ones (`mine`).
pub(super) async fn archive_requests(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
) -> AppResult<Json<Value>> {
    let (to_decide, mine) = tokio::try_join!(
        archive::to_decide(&st.db, &me),
        archive::open_by(&st.db, &me),
    )?;
    Ok(Json(json!({ "to_decide": to_decide, "mine": mine })))
}

#[derive(Deserialize)]
pub(super) struct DecideBody {
    /// `archive` or `keep`.
    decision: String,
    #[serde(default)]
    note: String,
    #[serde(default)]
    confirm_used: bool,
}

/// `POST /api/v1/archive/requests/{id}/decide` `{decision: "archive"|"keep",
/// note?, confirm_used?}`.
pub(super) async fn archive_decide(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(id): Path<Uuid>,
    ApiJson(body): ApiJson<DecideBody>,
) -> AppResult<Json<Value>> {
    let approve = match body.decision.trim().to_ascii_lowercase().as_str() {
        "archive" | "approve" | "approved" => true,
        "keep" | "reject" | "rejected" => false,
        other => {
            return Err(AppError::BadRequest(format!(
                "Unknown decision '{other}': archive or keep."
            )))
        }
    };
    let decided = archive::decide(&st.db, &me, id, approve, &body.note, body.confirm_used).await?;
    Ok(Json(json!(decided)))
}

/// `POST /api/v1/archive/requests/{id}/withdraw`: the requester takes an
/// open request back.
pub(super) async fn archive_withdraw(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Value>> {
    let done = archive::withdraw(&st.db, &me, id).await?;
    Ok(Json(json!(done)))
}

#[derive(Deserialize)]
pub(super) struct LookupBody {
    numbers: Vec<String>,
}

/// `POST /api/v1/archive/lookup` `{numbers: [...]}`: which of these item
/// numbers are archived items the caller may read (at most 5000 numbers) –
/// the desktop app asks for the items it has files of in the working folder.
pub(super) async fn archive_lookup(
    State(st): State<AppState>,
    ApiUser(me): ApiUser,
    ApiJson(body): ApiJson<LookupBody>,
) -> AppResult<Json<Value>> {
    let archived = archive::lookup(&st.db, &me, &body.numbers).await?;
    Ok(Json(json!({ "archived": archived })))
}
