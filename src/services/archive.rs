//! The CAD archive with trash requests.
//!
//! An item goes to the archive as a whole (all its revisions). It keeps its
//! revisions, files and history, but it leaves the daily work: lists, the
//! search, the suggestions, the file browser and *Get* of whole project
//! groups leave it out (`domain::ArchivedFilter`), and nothing of it can be
//! changed (`revisions::ensure_not_archived`) until it is restored. In the
//! file browser the managers of a group and administrators can switch the
//! archived items on ([`browse_rights`]).
//!
//! * **Send to trash** ([`send_to_trash`]): a manager of the item's project
//!   group or an administrator archives at once; another CAD editor who may
//!   change the item sends a **trash request** that waits in the worklist of
//!   the group's managers ([`to_decide`]). One open request per item.
//! * **Decide** ([`decide`]): *Archive* or *Keep*, by a manager of the group
//!   or an administrator; the requester is notified.
//! * **Withdraw** ([`withdraw`]): the requester takes an open request back.
//! * **Restore** ([`restore`]): a manager or administrator takes an item out
//!   of the archive again.
//!
//! An item is not archived while one of its revisions is checked out or in
//! an open change order (409, the message says what to do). An item that
//! the latest revision of a non-archived item uses (BOM line or item
//! reference) is archived only with `confirm_used` – the answer without it
//! names the users. Items without a project group are managed by
//! administrators only.
//!
//! **Locks:** every revision of the item (`FOR UPDATE`, by sequence), then
//! the item, then the request; the checks after that are fresh statements.
//! A check-out locks its revision and then reads the archive state again
//! (`revisions::lock`), a new revision locks the item: whichever comes
//! second sees the other.

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::json;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::ids::ItemId;
use crate::{
    auth::Actor,
    domain::{self, ArchiveRequestStatus, NotificationKind, Role, TrashAction, MAX_ARCHIVE_TEXT},
    error::{AppError, AppResult},
    models::Item,
    services::{
        access, audit, items,
        notifications::{self, Notice},
        projects,
    },
};

/// Most users named in the answer that refuses to archive a used item.
const MAX_USERS_NAMED: i64 = 10;
/// Most requests a worklist list returns.
const MAX_LIST: i64 = 200;
/// Most item numbers one [`lookup`] takes.
pub const MAX_LOOKUP: usize = 5000;

/// A trash request with what the decision needs.
#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct ArchiveRequest {
    pub id: Uuid,
    pub item_id: Uuid,
    pub item_number: String,
    pub item_type: String,
    /// Name of the latest revision.
    pub name: String,
    pub latest_code: String,
    pub latest_state: String,
    pub project_id: Option<Uuid>,
    pub project_code: Option<String>,
    pub requested_by: Uuid,
    pub requested_by_name: String,
    /// `false`: the requester was deactivated (offboarded) since.
    pub requester_active: bool,
    pub requested_at: DateTime<Utc>,
    pub reason: String,
    /// `pending`, `approved`, `rejected` or `withdrawn`.
    pub status: String,
    pub decided_by: Option<Uuid>,
    pub decided_by_name: Option<String>,
    pub decided_at: Option<DateTime<Utc>>,
    pub decision_note: String,
    /// A revision of the item that is checked out now, as `B by Jane Doe`
    /// (archiving waits until it is checked in).
    pub checked_out: Option<String>,
    /// Items that are not archived and whose latest revision uses this one
    /// (BOM line or item reference).
    pub used_in: i64,
}

/// How many items that are not archived use item `i` in their latest
/// revision (a BOM line or an item reference) – an SQL expression over the
/// alias `i`, for [`REQUEST_SELECT`] and [`lookup`].
macro_rules! used_count_sql {
    () => {
        "(SELECT COUNT(*) FROM items ui WHERE ui.id <> i.id AND ui.archived_at IS NULL AND EXISTS (
               SELECT 1 FROM revisions ur WHERE ur.item_id = ui.id
                 AND ur.seq = (SELECT MAX(us.seq) FROM revisions us WHERE us.item_id = ui.id)
                 AND (EXISTS (SELECT 1 FROM bom_lines ub WHERE ub.parent_revision_id = ur.id
                                                       AND ub.child_item_id = i.id)
                      OR EXISTS (SELECT 1 FROM item_references uref
                                 WHERE uref.from_revision_id = ur.id AND uref.to_item_id = i.id))))"
    };
}

const REQUEST_SELECT: &str = concat!(
    "
    SELECT ar.id, ar.item_id, i.number AS item_number, i.item_type, lr.name,
           lr.code AS latest_code, lr.state AS latest_state,
           i.project_id, p.code AS project_code,
           ar.requested_by, ru.display_name AS requested_by_name, ru.active AS requester_active,
           ar.requested_at, ar.reason, ar.status,
           ar.decided_by, du.display_name AS decided_by_name, ar.decided_at, ar.decision_note,
           (SELECT cr.code || ' by ' || cu.display_name FROM revisions cr
            JOIN users cu ON cu.id = cr.checked_out_by
            WHERE cr.item_id = i.id ORDER BY cr.seq DESC LIMIT 1) AS checked_out,
           ",
    used_count_sql!(),
    " AS used_in
    FROM archive_requests ar
    JOIN items i ON i.id = ar.item_id
    LEFT JOIN projects p ON p.id = i.project_id
    JOIN users ru ON ru.id = ar.requested_by
    LEFT JOIN users du ON du.id = ar.decided_by
    CROSS JOIN LATERAL (
        SELECT r.name, r.code, r.state FROM revisions r
        WHERE r.item_id = i.id ORDER BY r.seq DESC LIMIT 1
    ) lr"
);

/// The archive state of an item for one user: what the item page and the
/// desktop toolbar show and offer.
#[derive(Clone, Debug, Serialize)]
pub struct ArchiveInfo {
    pub item_id: Uuid,
    pub number: String,
    pub archived_at: Option<DateTime<Utc>>,
    pub archived_by_name: Option<String>,
    /// Why it was archived (the request's reason or the manager's).
    pub reason: String,
    /// The open trash request, if any.
    pub request: Option<ArchiveRequest>,
    /// What *Send to trash* does for this user: `archive`, `request` or
    /// `refuse` (`domain::TrashAction`).
    pub trash_action: TrashAction,
    /// Manager of the group or administrator: may decide requests and restore.
    pub can_decide: bool,
    /// The open request is the user's own.
    pub can_withdraw: bool,
    /// Why the item cannot be archived right now (checked out, open change
    /// order); empty when nothing stands in the way.
    pub blockers: Vec<String>,
    /// Numbers of the non-archived items whose latest revision uses this
    /// one (the first `MAX_USERS_NAMED` the user may see) …
    pub used_in: Vec<String>,
    /// … and how many there are in all (also those the user may not see).
    pub used_in_total: i64,
}

/// What [`send_to_trash`] did.
#[derive(Clone, Debug, Serialize)]
pub struct TrashOutcome {
    /// `archived` or `requested`.
    pub outcome: &'static str,
    pub item: Item,
    pub request: Option<ArchiveRequest>,
}

/// An archived item a desktop app still has files of ([`lookup`]).
#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct ArchivedRef {
    pub number: String,
    pub project_code: Option<String>,
    pub archived_at: DateTime<Utc>,
    pub archived_by_name: Option<String>,
    /// Items that are not archived and still use it (a structure Get still
    /// copies it for them).
    pub used_in: i64,
}

/// Whether the actor may archive, decide and restore items of the group:
/// its managers and administrators; items without a group: administrators.
async fn manages(
    conn: &mut PgConnection,
    actor: &Actor,
    project_id: Option<Uuid>,
) -> AppResult<bool> {
    match project_id {
        Some(p) => projects::can_manage(conn, actor, p).await,
        None => Ok(actor.is_admin()),
    }
}

/// Where archived items are shown in the file browser (`/vault`,
/// `GET /projects/{code}/files`), group by group (#652). [`browse_rights`]
/// says where a user may switch them on; every visit starts with
/// [`ArchivedBrowse::none`]. It comes on top of the visibility guards of
/// `services::access`: an item of a hidden group stays hidden.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ArchivedBrowse {
    everywhere: bool,
    groups: Vec<Uuid>,
}

impl ArchivedBrowse {
    /// Archived items are left out everywhere.
    pub fn none() -> ArchivedBrowse {
        ArchivedBrowse::default()
    }

    /// Archived items of every group and without a group are shown.
    pub fn all() -> ArchivedBrowse {
        ArchivedBrowse {
            everywhere: true,
            groups: Vec::new(),
        }
    }

    /// Whether archived items of the group are shown (`None`: those without
    /// a project group).
    pub fn in_group(&self, project_id: Option<Uuid>) -> bool {
        self.everywhere || project_id.is_some_and(|p| self.groups.contains(&p))
    }

    /// Whether archived items are shown in any group.
    pub fn anywhere(&self) -> bool {
        self.everywhere || !self.groups.is_empty()
    }

    /// SQL condition on the item aliased `alias`: it is not archived, or it
    /// is shown. The parameters `$first` and the one after it are the two
    /// values of [`ArchivedBrowse::binds`].
    pub(crate) fn sql(alias: &str, first: usize) -> String {
        format!(
            "({alias}.archived_at IS NULL OR ${first}::boolean OR {alias}.project_id = ANY(${}::uuid[]))",
            first + 1
        )
    }

    /// The parameters of [`ArchivedBrowse::sql`], in order.
    pub(crate) fn binds(&self) -> (bool, &[Uuid]) {
        (self.everywhere, &self.groups)
    }
}

/// Where `actor` may see archived items in the file browser: administrators
/// everywhere, managers in the groups they manage, everybody else nowhere –
/// who archives and restores there (`projects::can_manage`). The one rule of
/// the vault page, its live updates and the REST API (#652).
pub async fn browse_rights(pool: &PgPool, actor: &Actor) -> AppResult<ArchivedBrowse> {
    if actor.is_admin() {
        return Ok(ArchivedBrowse::all());
    }
    if !actor.can_edit() {
        return Ok(ArchivedBrowse::none());
    }
    Ok(ArchivedBrowse {
        everywhere: false,
        groups: projects::managed_memberships(pool, actor).await?,
    })
}

fn not_a_manager(number: &str, project_code: Option<&str>) -> AppError {
    AppError::Forbidden(match project_code {
        Some(code) => format!(
            "Only the managers of the project group {code} (and administrators) can archive, keep or restore {number}."
        ),
        None => format!("Only administrators can archive, keep or restore {number} (it has no project group)."),
    })
}

/// The item row as this module needs it.
#[derive(sqlx::FromRow)]
struct ItemRow {
    id: Uuid,
    number: String,
    project_id: Option<Uuid>,
    project_code: Option<String>,
    archived_at: Option<DateTime<Utc>>,
    latest_revision_id: Uuid,
    latest_code: String,
}

/// Locks every revision of the item, then the item (see the module
/// documentation), and reads it. Hidden items answer "not found".
async fn lock_item(conn: &mut PgConnection, actor: &Actor, item_id: Uuid) -> AppResult<ItemRow> {
    sqlx::query("SELECT id FROM revisions WHERE item_id = $1 ORDER BY seq FOR UPDATE")
        .bind(item_id)
        .execute(&mut *conn)
        .await?;
    sqlx::query("SELECT id FROM items WHERE id = $1 FOR UPDATE")
        .bind(item_id)
        .execute(&mut *conn)
        .await?;
    let item = read_item(conn, item_id)
        .await?
        .ok_or_else(access::not_found_item)?;
    access::ensure_visible(actor, item.project_id, access::not_found_item())?;
    Ok(item)
}

async fn read_item(conn: &mut PgConnection, item_id: Uuid) -> AppResult<Option<ItemRow>> {
    Ok(sqlx::query_as::<_, ItemRow>(
        "SELECT i.id, i.number, i.project_id, p.code AS project_code, i.archived_at,
                lr.id AS latest_revision_id, lr.code AS latest_code
         FROM items i
         LEFT JOIN projects p ON p.id = i.project_id
         CROSS JOIN LATERAL (SELECT r.id, r.code FROM revisions r WHERE r.item_id = i.id
                             ORDER BY r.seq DESC LIMIT 1) lr
         WHERE i.id = $1",
    )
    .bind(item_id)
    .fetch_optional(&mut *conn)
    .await?)
}

/// Why the item cannot go to the archive now: a checked-out revision or a
/// revision in an open change order. Change orders the actor may not see
/// are not named.
async fn blockers(
    conn: &mut PgConnection,
    actor: &Actor,
    item: &ItemRow,
) -> AppResult<Vec<String>> {
    let mut out = Vec::new();
    let checked_out = sqlx::query_as::<_, (String, String)>(
        "SELECT r.code, u.display_name FROM revisions r JOIN users u ON u.id = r.checked_out_by
         WHERE r.item_id = $1 ORDER BY r.seq",
    )
    .bind(item.id)
    .fetch_all(&mut *conn)
    .await?;
    for (code, holder) in checked_out {
        out.push(format!(
            "{}/{code} is checked out by {holder} – it has to be checked in (or the check-out cancelled) first.",
            item.number
        ));
    }
    let changes = sqlx::query_as::<_, (String, String, bool)>(sql!(
        "SELECT DISTINCT c.number, c.status, {} AS visible
         FROM change_items ci
         JOIN changes c ON c.id = ci.change_id
         JOIN revisions r ON r.id = ci.revision_id
         WHERE r.item_id = $1 AND c.status IN ('draft', 'in_review', 'rejected')
         ORDER BY c.number",
        access::change_visible("c", 2, 3)
    ))
    .bind(item.id)
    .bind(actor.id)
    .bind(&actor.hidden_projects)
    .fetch_all(&mut *conn)
    .await?;
    for (number, status, visible) in changes {
        let status = domain::ChangeStatus::parse(&status)
            .map(|s| s.label().to_lowercase())
            .unwrap_or(status);
        out.push(if visible {
            format!(
                "{} is in the open change order {number} ({status}) – remove it from the change or finish the change first.",
                item.number
            )
        } else {
            format!(
                "{} is in an open change order you cannot see – it has to be finished first.",
                item.number
            )
        });
    }
    Ok(out)
}

/// The non-archived items whose latest revision uses `item` (BOM line or
/// item reference): the first numbers the actor may see, and the total.
async fn users_of(
    conn: &mut PgConnection,
    actor: &Actor,
    item_id: Uuid,
) -> AppResult<(Vec<String>, i64)> {
    const USERS: &str = "
        FROM items ui
        WHERE ui.id <> $1 AND ui.archived_at IS NULL AND EXISTS (
            SELECT 1 FROM revisions ur WHERE ur.item_id = ui.id
              AND ur.seq = (SELECT MAX(us.seq) FROM revisions us WHERE us.item_id = ui.id)
              AND (EXISTS (SELECT 1 FROM bom_lines ub WHERE ub.parent_revision_id = ur.id
                                                    AND ub.child_item_id = $1)
                   OR EXISTS (SELECT 1 FROM item_references uref
                              WHERE uref.from_revision_id = ur.id AND uref.to_item_id = $1)))";
    let total = sqlx::query_scalar::<_, i64>(sql!("SELECT COUNT(*) {USERS}"))
        .bind(item_id)
        .fetch_one(&mut *conn)
        .await?;
    if total == 0 {
        return Ok((Vec::new(), 0));
    }
    let named = sqlx::query_scalar::<_, String>(sql!(
        "SELECT ui.number {USERS} AND {} ORDER BY ui.number LIMIT $3",
        access::item_visible("ui", 2)
    ))
    .bind(item_id)
    .bind(&actor.hidden_projects)
    .bind(MAX_USERS_NAMED)
    .fetch_all(&mut *conn)
    .await?;
    Ok((named, total))
}

/// The sentence that refuses to archive a used item without `confirm_used`.
pub fn used_message(number: &str, named: &[String], total: i64) -> String {
    let mut list = named.join(", ");
    let unnamed = total - named.len() as i64;
    if unnamed > 0 {
        if !list.is_empty() {
            list.push_str(&format!(" and {unnamed} more"));
        } else {
            list = format!("{unnamed} item{}", if unnamed == 1 { "" } else { "s" });
        }
    }
    format!(
        "{number} is still used by {total} item{} that {} not archived ({list}). Archive it anyway only if those uses are going away (confirm_used).",
        if total == 1 { "" } else { "s" },
        if total == 1 { "is" } else { "are" },
    )
}

/// The open request of an item (fresh statement, under the item lock).
async fn pending_of(conn: &mut PgConnection, item_id: Uuid) -> AppResult<Option<ArchiveRequest>> {
    Ok(sqlx::query_as::<_, ArchiveRequest>(sql!(
        "{REQUEST_SELECT} WHERE ar.item_id = $1 AND ar.status = 'pending'"
    ))
    .bind(item_id)
    .fetch_optional(&mut *conn)
    .await?)
}

async fn request_by_id(conn: &mut PgConnection, id: Uuid) -> AppResult<Option<ArchiveRequest>> {
    Ok(
        sqlx::query_as::<_, ArchiveRequest>(sql!("{REQUEST_SELECT} WHERE ar.id = $1"))
            .bind(id)
            .fetch_optional(&mut *conn)
            .await?,
    )
}

fn not_found_request() -> AppError {
    AppError::not_found("Trash request not found.")
}

/// The active managers of the item's group; without one (or without a
/// group) the active administrators. `notifications::notify` keeps only
/// those who may read the item.
async fn deciders(conn: &mut PgConnection, project_id: Option<Uuid>) -> AppResult<Vec<Uuid>> {
    let managers = match project_id {
        Some(p) => {
            sqlx::query_scalar::<_, Uuid>(
                "SELECT pm.user_id FROM project_members pm JOIN users u ON u.id = pm.user_id
                 WHERE pm.project_id = $1 AND pm.manager AND u.active AND u.role <> 'viewer'",
            )
            .bind(p)
            .fetch_all(&mut *conn)
            .await?
        }
        None => Vec::new(),
    };
    if !managers.is_empty() {
        return Ok(managers);
    }
    Ok(
        sqlx::query_scalar::<_, Uuid>("SELECT id FROM users WHERE role = 'admin' AND active")
            .fetch_all(&mut *conn)
            .await?,
    )
}

fn notice(item: &ItemRow, title: String, body: String) -> Notice {
    Notice::revision_ref(
        NotificationKind::ItemUpdate,
        item.latest_revision_id,
        item.id,
        &item.number,
        &item.latest_code,
        title,
        body,
    )
}

fn clean_text(field: &str, value: &str) -> AppResult<String> {
    domain::limit_text(field, value, MAX_ARCHIVE_TEXT)
}

/// The archive state of an item for the actor (item page, desktop toolbar).
pub async fn info(pool: &PgPool, actor: &Actor, item_id: Uuid) -> AppResult<ArchiveInfo> {
    let item = items::get(pool, actor, ItemId(item_id)).await?;
    let mut conn = pool.acquire().await?;
    let row = read_item(&mut conn, item_id)
        .await?
        .ok_or_else(access::not_found_item)?;
    let can_decide = actor.can_edit() && manages(&mut conn, actor, item.project_id).await?;
    let edits = actor.can_edit_project(item.project_id);
    let request = pending_of(&mut conn, item_id).await?;
    let blockers = if item.archived_at.is_none() && edits {
        blockers(&mut conn, actor, &row).await?
    } else {
        Vec::new()
    };
    let (used_in, used_in_total) = if item.archived_at.is_none() {
        users_of(&mut conn, actor, item_id).await?
    } else {
        (Vec::new(), 0)
    };
    Ok(ArchiveInfo {
        item_id,
        number: item.number.clone(),
        archived_at: item.archived_at,
        archived_by_name: item.archived_by_name.clone(),
        reason: item.archive_reason.clone(),
        can_withdraw: request.as_ref().is_some_and(|r| r.requested_by == actor.id),
        request,
        trash_action: TrashAction::of(can_decide, edits),
        can_decide,
        blockers,
        used_in,
        used_in_total,
    })
}

/// *Send to trash*: managers of the group and administrators archive at
/// once, the other CAD editors who may change the item send a request.
///
/// # Invariants
///
/// * **Permission:** CAD editor (403); the item is visible (404); a member
///   of its group, its manager or an administrator (403).
/// * **Data:** not archived yet (409); a second request for the same item
///   is refused naming the first requester (409). Archiving at once: no
///   revision checked out or in an open change order (409), and used items
///   only with `confirm_used` (409 naming the users). An open request of
///   somebody else is approved by it.
/// * **Locks:** the item's revisions, then the item (see module docs).
/// * **Audit:** `item.archive_request` or `item.archive`.
/// * **Notifications:** a request: the managers of the group (without
///   one: the administrators); archiving an item with an open request: its
///   requester.
/// * **Atomic:** one transaction.
pub async fn send_to_trash(
    pool: &PgPool,
    actor: &Actor,
    item_id: Uuid,
    reason: &str,
    confirm_used: bool,
) -> AppResult<TrashOutcome> {
    actor.require(Role::Editor)?;
    let reason = clean_text("Reason", reason)?;
    let mut tx = pool.begin().await?;
    let item = lock_item(&mut tx, actor, item_id).await?;
    if item.archived_at.is_some() {
        return Err(AppError::Conflict(format!(
            "{} is already in the archive.",
            item.number
        )));
    }
    let can_manage = manages(&mut tx, actor, item.project_id).await?;
    let action = TrashAction::of(can_manage, actor.can_edit_project(item.project_id));
    let outcome = match action {
        TrashAction::Refuse => {
            return Err(AppError::Forbidden(format!(
                "Only members of the project group {} can send {} to the trash.",
                item.project_code.as_deref().unwrap_or("?"),
                item.number
            )))
        }
        TrashAction::Archive => {
            let pending = pending_of(&mut tx, item.id).await?;
            archive_in(
                &mut tx,
                actor,
                &item,
                &reason,
                confirm_used,
                pending.as_ref(),
            )
            .await?;
            "archived"
        }
        TrashAction::Request => {
            if let Some(open) = pending_of(&mut tx, item.id).await? {
                let who = if open.requested_by == actor.id {
                    "you".to_string()
                } else {
                    open.requested_by_name.clone()
                };
                return Err(AppError::Conflict(format!(
                    "{} was already sent to the trash by {who} on {} – a manager of the group decides.",
                    item.number,
                    open.requested_at.format("%Y-%m-%d")
                )));
            }
            let id = Uuid::new_v4();
            sqlx::query(
                "INSERT INTO archive_requests (id, item_id, requested_by, reason) VALUES ($1, $2, $3, $4)",
            )
            .bind(id)
            .bind(item.id)
            .bind(actor.id)
            .bind(&reason)
            .execute(&mut *tx)
            .await?;
            audit::record_related(
                &mut tx,
                Some(actor),
                "item.archive_request",
                "item",
                Some(item.id),
                Some(item.id),
                format!("Sent {} to the trash (request to archive it)", item.number),
                json!({ "request_id": id, "reason": reason }),
            )
            .await?;
            let recipients = deciders(&mut tx, item.project_id).await?;
            let body = if reason.is_empty() {
                format!(
                    "{} asks to move {} to the archive. Decide in the worklist: Archive or Keep.",
                    actor.display_name, item.number
                )
            } else {
                format!(
                    "{} asks to move {} to the archive: {reason}\nDecide in the worklist: Archive or Keep.",
                    actor.display_name, item.number
                )
            };
            notifications::notify(
                &mut tx,
                Some(actor),
                &recipients,
                &notice(&item, format!("Trash request for {}", item.number), body),
            )
            .await?;
            "requested"
        }
    };
    tx.commit().await?;
    let item_now = items::get(pool, actor, ItemId(item_id)).await?;
    let request = if outcome == "requested" {
        let mut conn = pool.acquire().await?;
        pending_of(&mut conn, item_id).await?
    } else {
        None
    };
    Ok(TrashOutcome {
        outcome,
        item: item_now,
        request,
    })
}

/// Archives `item` inside the caller's transaction (item locked by
/// [`lock_item`], permission checked by the caller). `pending`: the open
/// request, approved by this.
async fn archive_in(
    conn: &mut PgConnection,
    actor: &Actor,
    item: &ItemRow,
    reason: &str,
    confirm_used: bool,
    pending: Option<&ArchiveRequest>,
) -> AppResult<()> {
    if let Some(first) = blockers(conn, actor, item).await?.into_iter().next() {
        return Err(AppError::Conflict(format!(
            "{} cannot go to the archive yet: {first}",
            item.number
        )));
    }
    let (named, total) = users_of(conn, actor, item.id).await?;
    if total > 0 && !confirm_used {
        return Err(AppError::Conflict(used_message(
            &item.number,
            &named,
            total,
        )));
    }
    // the reason of the request when the manager gives none
    let reason = match (reason.is_empty(), pending) {
        (true, Some(p)) => p.reason.clone(),
        _ => reason.to_string(),
    };
    sqlx::query(
        "UPDATE items SET archived_at = now(), archived_by = $2, archive_reason = $3 WHERE id = $1",
    )
    .bind(item.id)
    .bind(actor.id)
    .bind(&reason)
    .execute(&mut *conn)
    .await?;
    if let Some(p) = pending {
        sqlx::query(
            "UPDATE archive_requests SET status = 'approved', decided_by = $2, decided_at = now()
             WHERE id = $1 AND status = 'pending'",
        )
        .bind(p.id)
        .bind(actor.id)
        .execute(&mut *conn)
        .await?;
    }
    audit::record_related(
        conn,
        Some(actor),
        "item.archive",
        "item",
        Some(item.id),
        Some(item.id),
        match pending {
            Some(p) => format!(
                "Archived {} (trash request of {})",
                item.number, p.requested_by_name
            ),
            None => format!("Archived {}", item.number),
        },
        json!({
            "reason": reason,
            "request_id": pending.map(|p| p.id),
            "requested_by": pending.map(|p| p.requested_by),
            "used_by": total,
        }),
    )
    .await?;
    if let Some(p) = pending {
        if p.requested_by != actor.id {
            notifications::notify(
                conn,
                Some(actor),
                &[p.requested_by],
                &notice(
                    item,
                    format!("{} is in the archive", item.number),
                    format!(
                        "{} archived {} as you asked. Its files are no longer copied by Get; delete your local copies from the worklist.",
                        actor.display_name, item.number
                    ),
                ),
            )
            .await?;
        }
    }
    Ok(())
}

/// Decides an open trash request: archive (`approve`) or keep the item.
///
/// # Invariants
///
/// * **Permission:** a manager of the item's group or an administrator
///   (403); the item is visible (404).
/// * **Data:** the request is still open (409, naming who decided).
///   Archiving: the rules of [`send_to_trash`] (`confirm_used`, blockers).
/// * **Locks:** the item's revisions, the item, the request.
/// * **Audit:** `item.archive` or `item.archive_keep`.
/// * **Notifications:** the requester.
/// * **Atomic:** one transaction.
pub async fn decide(
    pool: &PgPool,
    actor: &Actor,
    request_id: Uuid,
    approve: bool,
    note: &str,
    confirm_used: bool,
) -> AppResult<ArchiveRequest> {
    actor.require(Role::Editor)?;
    let note = clean_text("Note", note)?;
    let mut tx = pool.begin().await?;
    let item_id =
        sqlx::query_scalar::<_, Uuid>("SELECT item_id FROM archive_requests WHERE id = $1")
            .bind(request_id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(not_found_request)?;
    // a hidden item answers like a missing request
    let item = lock_item(&mut tx, actor, item_id)
        .await
        .map_err(|e| match e {
            AppError::NotFound(_) => not_found_request(),
            other => other,
        })?;
    sqlx::query("SELECT id FROM archive_requests WHERE id = $1 FOR UPDATE")
        .bind(request_id)
        .execute(&mut *tx)
        .await?;
    let request = request_by_id(&mut tx, request_id)
        .await?
        .ok_or_else(not_found_request)?;
    if !manages(&mut tx, actor, item.project_id).await? {
        return Err(not_a_manager(&item.number, item.project_code.as_deref()));
    }
    if request.status != ArchiveRequestStatus::Pending.as_str() {
        let status = ArchiveRequestStatus::parse(&request.status)
            .map(|s| s.label().to_lowercase())
            .unwrap_or_else(|| request.status.clone());
        return Err(AppError::Conflict(format!(
            "This trash request for {} was already decided ({status}{}).",
            item.number,
            request
                .decided_by_name
                .as_deref()
                .map(|n| format!(" by {n}"))
                .unwrap_or_default()
        )));
    }
    if approve {
        if item.archived_at.is_some() {
            // archived meanwhile by other means: only the request is closed
            sqlx::query(
                "UPDATE archive_requests SET status = 'approved', decided_by = $2, decided_at = now(),
                        decision_note = $3 WHERE id = $1",
            )
            .bind(request_id)
            .bind(actor.id)
            .bind(&note)
            .execute(&mut *tx)
            .await?;
        } else {
            archive_in(&mut tx, actor, &item, "", confirm_used, Some(&request)).await?;
            sqlx::query("UPDATE archive_requests SET decision_note = $2 WHERE id = $1")
                .bind(request_id)
                .bind(&note)
                .execute(&mut *tx)
                .await?;
        }
    } else {
        sqlx::query(
            "UPDATE archive_requests SET status = 'rejected', decided_by = $2, decided_at = now(),
                    decision_note = $3 WHERE id = $1",
        )
        .bind(request_id)
        .bind(actor.id)
        .bind(&note)
        .execute(&mut *tx)
        .await?;
        audit::record_related(
            &mut tx,
            Some(actor),
            "item.archive_keep",
            "item",
            Some(item.id),
            Some(item.id),
            format!(
                "Kept {} (trash request of {} declined)",
                item.number, request.requested_by_name
            ),
            json!({ "request_id": request_id, "requested_by": request.requested_by, "note": note }),
        )
        .await?;
        if request.requested_by != actor.id {
            let body = if note.is_empty() {
                format!(
                    "{} decided to keep {}: it stays in the project group.",
                    actor.display_name, item.number
                )
            } else {
                format!(
                    "{} decided to keep {}: {note}",
                    actor.display_name, item.number
                )
            };
            notifications::notify(
                &mut tx,
                Some(actor),
                &[request.requested_by],
                &notice(&item, format!("{} is kept", item.number), body),
            )
            .await?;
        }
    }
    let decided = request_by_id(&mut tx, request_id)
        .await?
        .ok_or_else(not_found_request)?;
    tx.commit().await?;
    Ok(decided)
}

/// The requester takes an open trash request back.
///
/// # Invariants
///
/// * **Permission:** the requester, while they may read the item (404
///   otherwise; a requester who left a restricted group asks a manager to
///   decide). Others: 403.
/// * **Data:** still open (409).
/// * **Locks:** the request.
/// * **Audit:** `item.archive_withdraw`.
/// * **Atomic:** one transaction.
pub async fn withdraw(pool: &PgPool, actor: &Actor, request_id: Uuid) -> AppResult<ArchiveRequest> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT id FROM archive_requests WHERE id = $1 FOR UPDATE")
        .bind(request_id)
        .execute(&mut *tx)
        .await?;
    let request = request_by_id(&mut tx, request_id)
        .await?
        .ok_or_else(not_found_request)?;
    access::ensure_visible(actor, request.project_id, not_found_request())?;
    if request.requested_by != actor.id {
        return Err(AppError::Forbidden(
            "Only the person who sent the item to the trash can withdraw the request; managers decide it with Keep."
                .into(),
        ));
    }
    if request.status != ArchiveRequestStatus::Pending.as_str() {
        return Err(AppError::Conflict(format!(
            "This trash request for {} is no longer open.",
            request.item_number
        )));
    }
    sqlx::query(
        "UPDATE archive_requests SET status = 'withdrawn', decided_by = $2, decided_at = now()
         WHERE id = $1",
    )
    .bind(request_id)
    .bind(actor.id)
    .execute(&mut *tx)
    .await?;
    audit::record_related(
        &mut tx,
        Some(actor),
        "item.archive_withdraw",
        "item",
        Some(request.item_id),
        Some(request.item_id),
        format!("Withdrew the trash request for {}", request.item_number),
        json!({ "request_id": request_id }),
    )
    .await?;
    let done = request_by_id(&mut tx, request_id)
        .await?
        .ok_or_else(not_found_request)?;
    tx.commit().await?;
    Ok(done)
}

/// Takes an item out of the archive again.
///
/// # Invariants
///
/// * **Permission:** a manager of the item's group or an administrator
///   (403); the item is visible (404).
/// * **Data:** the item is archived (409).
/// * **Locks:** the item's revisions, then the item.
/// * **Audit:** `item.restore` (with who archived it and when).
/// * **Atomic:** one transaction.
pub async fn restore(pool: &PgPool, actor: &Actor, item_id: Uuid) -> AppResult<Item> {
    actor.require(Role::Editor)?;
    let mut tx = pool.begin().await?;
    let item = lock_item(&mut tx, actor, item_id).await?;
    if !manages(&mut tx, actor, item.project_id).await? {
        return Err(not_a_manager(&item.number, item.project_code.as_deref()));
    }
    let Some(archived_at) = item.archived_at else {
        return Err(AppError::Conflict(format!(
            "{} is not in the archive.",
            item.number
        )));
    };
    let archived_by =
        sqlx::query_scalar::<_, Option<Uuid>>("SELECT archived_by FROM items WHERE id = $1")
            .bind(item.id)
            .fetch_one(&mut *tx)
            .await?;
    sqlx::query(
        "UPDATE items SET archived_at = NULL, archived_by = NULL, archive_reason = '' WHERE id = $1",
    )
    .bind(item.id)
    .execute(&mut *tx)
    .await?;
    audit::record_related(
        &mut tx,
        Some(actor),
        "item.restore",
        "item",
        Some(item.id),
        Some(item.id),
        format!("Restored {} from the archive", item.number),
        json!({ "archived_at": archived_at, "archived_by": archived_by }),
    )
    .await?;
    tx.commit().await?;
    items::get(pool, actor, ItemId(item_id)).await
}

/// Open trash requests the actor decides: of the groups they manage, all
/// for administrators – only items they may read. Oldest first.
pub async fn to_decide(pool: &PgPool, actor: &Actor) -> AppResult<Vec<ArchiveRequest>> {
    if !actor.can_edit() {
        return Ok(Vec::new());
    }
    Ok(sqlx::query_as::<_, ArchiveRequest>(sql!(
        "{REQUEST_SELECT}
         WHERE ar.status = 'pending' AND {}
           AND ($3 OR i.project_id IN (SELECT pm.project_id FROM project_members pm
                                       WHERE pm.user_id = $1 AND pm.manager))
         ORDER BY ar.requested_at, i.number
         LIMIT $4",
        access::item_visible("i", 2)
    ))
    .bind(actor.id)
    .bind(&actor.hidden_projects)
    .bind(actor.is_admin())
    .bind(MAX_LIST)
    .fetch_all(pool)
    .await?)
}

/// The actor's own open trash requests (items they may still read).
pub async fn open_by(pool: &PgPool, actor: &Actor) -> AppResult<Vec<ArchiveRequest>> {
    Ok(sqlx::query_as::<_, ArchiveRequest>(sql!(
        "{REQUEST_SELECT}
         WHERE ar.status = 'pending' AND ar.requested_by = $1 AND {}
         ORDER BY ar.requested_at DESC
         LIMIT $3",
        access::item_visible("i", 2)
    ))
    .bind(actor.id)
    .bind(&actor.hidden_projects)
    .bind(MAX_LIST)
    .fetch_all(pool)
    .await?)
}

/// The open trash request of an item the actor may read (404 without one) –
/// the web UI decides and withdraws by item.
pub async fn open_request_of(
    pool: &PgPool,
    actor: &Actor,
    item_id: Uuid,
) -> AppResult<ArchiveRequest> {
    items::get(pool, actor, ItemId(item_id)).await?;
    let mut conn = pool.acquire().await?;
    pending_of(&mut conn, item_id).await?.ok_or_else(|| {
        AppError::not_found("There is no open trash request for this item (any more).")
    })
}

/// The trash requests of an item, newest first (item page history).
pub async fn of_item(
    pool: &PgPool,
    actor: &Actor,
    item_id: Uuid,
) -> AppResult<Vec<ArchiveRequest>> {
    items::get(pool, actor, ItemId(item_id)).await?;
    Ok(sqlx::query_as::<_, ArchiveRequest>(sql!(
        "{REQUEST_SELECT} WHERE ar.item_id = $1 ORDER BY ar.requested_at DESC LIMIT $2"
    ))
    .bind(item_id)
    .bind(MAX_LIST)
    .fetch_all(pool)
    .await?)
}

/// Which of `numbers` are archived items the actor may read – the desktop
/// app asks for the items it has files of in the working folder. At most
/// [`MAX_LOOKUP`] numbers (400 beyond).
pub async fn lookup(
    pool: &PgPool,
    actor: &Actor,
    numbers: &[String],
) -> AppResult<Vec<ArchivedRef>> {
    if numbers.len() > MAX_LOOKUP {
        return Err(AppError::BadRequest(format!(
            "At most {MAX_LOOKUP} item numbers per request."
        )));
    }
    let numbers: Vec<String> = numbers
        .iter()
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .collect();
    if numbers.is_empty() {
        return Ok(Vec::new());
    }
    Ok(sqlx::query_as::<_, ArchivedRef>(sql!(
        "SELECT i.number, p.code AS project_code, i.archived_at, au.display_name AS archived_by_name,
                {} AS used_in
         FROM items i
         LEFT JOIN projects p ON p.id = i.project_id
         LEFT JOIN users au ON au.id = i.archived_by
         WHERE i.number = ANY($1) AND i.archived_at IS NOT NULL AND {}
         ORDER BY i.number",
        used_count_sql!(),
        access::item_visible("i", 2)
    ))
    .bind(&numbers)
    .bind(&actor.hidden_projects)
    .fetch_all(pool)
    .await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archived_items_are_shown_only_where_the_rights_reach() {
        let (managed, other) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let none = ArchivedBrowse::none();
        assert!(!none.anywhere() && !none.in_group(Some(managed)) && !none.in_group(None));

        let manager = ArchivedBrowse {
            everywhere: false,
            groups: vec![managed],
        };
        assert!(manager.anywhere() && manager.in_group(Some(managed)));
        assert!(
            !manager.in_group(Some(other)),
            "only the groups they manage"
        );
        assert!(!manager.in_group(None), "no group: administrators only");
        assert_eq!(manager.binds(), (false, &[managed][..]));

        let admin = ArchivedBrowse::all();
        assert!(admin.anywhere() && admin.in_group(Some(other)) && admin.in_group(None));
        assert!(admin.binds().0);

        assert_eq!(
            ArchivedBrowse::sql("i", 4),
            "(i.archived_at IS NULL OR $4::boolean OR i.project_id = ANY($5::uuid[]))"
        );
    }

    #[test]
    fn the_used_message_names_what_it_may() {
        let named = vec!["ASM-1".to_string(), "ASM-2".to_string()];
        let m = used_message("PRT-9", &named, 2);
        assert!(
            m.starts_with("PRT-9 is still used by 2 items that are not archived (ASM-1, ASM-2).")
        );
        assert!(m.contains("confirm_used"));
        let m = used_message("PRT-9", &named, 5);
        assert!(m.contains("(ASM-1, ASM-2 and 3 more)"));
        // only hidden users: counted, never named
        let m = used_message("PRT-9", &[], 1);
        assert!(m.contains("used by 1 item that is not archived (1 item)"));
        assert!(!m.contains("ASM"));
    }
}
