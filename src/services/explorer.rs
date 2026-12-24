//! The vault explorer: items as a folder browser (project group → items →
//! files), the way engineering vaults are usually worked with – every row
//! shows the lock, and check-out / check-in / cancel are one click away.
//!
//! Archived items are left out of the folders, their counts and the search,
//! except where the caller passes an [`ArchivedBrowse`] that shows them
//! (`archive::browse_rights`, #652).

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    auth::Actor,
    domain,
    error::{AppError, AppResult},
    services::{access, archive::ArchivedBrowse, thumbnails},
};

/// Rows shown at most in one folder (the search narrows larger folders).
pub const LIMIT: i64 = 500;

/// One item of a folder, with its latest revision and its lock.
#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct Entry {
    pub item_id: Uuid,
    pub number: String,
    pub item_type: String,
    pub project_id: Option<Uuid>,
    pub project_code: Option<String>,
    pub revision_id: Uuid,
    pub code: String,
    pub name: String,
    pub state: String,
    pub checked_out_by: Option<Uuid>,
    pub checked_out_by_name: Option<String>,
    pub checked_out_at: Option<DateTime<Utc>>,
    /// When the item went to the archive (listed only where the user has
    /// archived items shown); it is read-only.
    pub archived_at: Option<DateTime<Utc>>,
    pub updated_at: DateTime<Utc>,
    pub file_count: i64,
    /// Main thumbnail of the revision (`services::thumbnails`, #420): its
    /// file and the content hash (image URL `?v=`); filled by [`list`].
    #[sqlx(skip)]
    pub thumbnail_file_id: Option<Uuid>,
    #[sqlx(skip)]
    pub thumbnail_sha256: Option<String>,
}

/// A folder of the tree: a project group with its item and lock counts.
#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct Folder {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub items: i64,
    pub locked: i64,
}

/// The folders (active project groups the actor may see) with counts, in
/// one query. The check-outs are counted once for all groups (not per
/// group: that read every checked-out revision once per group). Archived
/// items count where `archived` shows them.
pub async fn folders(
    pool: &PgPool,
    actor: &Actor,
    archived: &ArchivedBrowse,
) -> AppResult<Vec<Folder>> {
    let (everywhere, groups) = archived.binds();
    Ok(sqlx::query_as::<_, Folder>(sql!(
        "WITH locked AS (
             SELECT i.project_id, COUNT(*) AS locked
             FROM revisions r JOIN items i ON i.id = r.item_id
             WHERE r.checked_out_by IS NOT NULL
             GROUP BY i.project_id
         )
         SELECT p.id, p.code, p.name,
                (SELECT COUNT(*) FROM items i WHERE i.project_id = p.id AND {}) AS items,
                COALESCE(l.locked, 0) AS locked
         FROM projects p LEFT JOIN locked l ON l.project_id = p.id
         WHERE p.active AND {} ORDER BY p.code",
        ArchivedBrowse::sql("i", 2),
        access::project_visible("p.id", 1)
    ))
    .bind(&actor.hidden_projects)
    .bind(everywhere)
    .bind(groups)
    .fetch_all(pool)
    .await?)
}

/// What the middle pane lists.
pub enum Listing<'a> {
    /// Items of a project group (latest revision each).
    Project(Uuid),
    /// Every revision checked out by this user.
    CheckedOutBy(Uuid),
    /// Every checked-out revision.
    AllCheckedOut,
    /// Items without project group.
    Unassigned,
    /// Search over all items (number or name).
    Search(&'a str),
    /// The favorites of this user (latest revision each).
    Favorites(Uuid),
}

impl Listing<'_> {
    /// Whether a user with these rights (`archive::browse_rights`) can have
    /// archived items in this listing: a listing across groups shows them of
    /// the groups the rights reach.
    pub fn may_show_archived(&self, rights: &ArchivedBrowse) -> bool {
        match self {
            Listing::Project(id) => rights.in_group(Some(*id)),
            Listing::Unassigned => rights.in_group(None),
            Listing::Search(_) | Listing::Favorites(_) => rights.anywhere(),
            // an archived item is never checked out
            Listing::CheckedOutBy(_) | Listing::AllCheckedOut => false,
        }
    }

    /// The parameters `$4` and `$5` of [`listing_sql`]. A list of check-outs
    /// leaves nothing out: a lock is never hidden.
    fn archived_binds<'b>(&self, archived: &'b ArchivedBrowse) -> (bool, &'b [Uuid]) {
        match self {
            Listing::CheckedOutBy(_) | Listing::AllCheckedOut => (true, &[]),
            _ => archived.binds(),
        }
    }
}

const SELECT: &str =
    "SELECT i.id AS item_id, i.number, i.item_type, i.project_id, p.code AS project_code,
        r.id AS revision_id, r.code, r.name, r.state, r.checked_out_by,
        u.display_name AS checked_out_by_name, r.checked_out_at, i.archived_at, r.updated_at,
        (SELECT COUNT(*) FROM files f WHERE f.revision_id = r.id) AS file_count
    FROM items i
    LEFT JOIN projects p ON p.id = i.project_id";

/// The query of a listing up to its common conditions: `$1` = the listing's
/// id (group or user), `$2` = LIKE pattern of `query` (empty: none), `$3` =
/// the actor's hidden groups, `$4` and `$5` = where archived items are shown
/// (`Listing::archived_binds`). One rule for [`list`] and [`matching`]; a
/// hidden or unknown project group answers "not found".
async fn listing_sql(
    pool: &PgPool,
    actor: &Actor,
    listing: Listing<'_>,
    query: &str,
) -> AppResult<(String, Option<Uuid>, String)> {
    if let Listing::Project(id) = listing {
        // unknown and hidden groups answer alike (no existence oracle)
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM projects WHERE id = $1)")
                .bind(id)
                .fetch_one(pool)
                .await?;
        if !exists {
            return Err(AppError::not_found("Folder not found."));
        }
        access::ensure_visible(actor, Some(id), AppError::not_found("Folder not found."))?;
    }
    let pattern = if query.trim().is_empty() {
        String::new()
    } else {
        domain::like_pattern(query)
    };
    let latest = "JOIN LATERAL (SELECT * FROM revisions r WHERE r.item_id = i.id
                                ORDER BY r.seq DESC LIMIT 1) r ON true";
    let (sql, id) = match listing {
        Listing::Project(id) => (
            format!("{SELECT} {latest} LEFT JOIN users u ON u.id = r.checked_out_by WHERE i.project_id = $1"),
            Some(id),
        ),
        Listing::Unassigned => (
            format!("{SELECT} {latest} LEFT JOIN users u ON u.id = r.checked_out_by WHERE i.project_id IS NULL AND $1::uuid IS NULL"),
            None,
        ),
        Listing::Search(_) => (
            format!("{SELECT} {latest} LEFT JOIN users u ON u.id = r.checked_out_by WHERE $1::uuid IS NULL"),
            None,
        ),
        Listing::CheckedOutBy(user) => (
            format!("{SELECT} JOIN revisions r ON r.item_id = i.id LEFT JOIN users u ON u.id = r.checked_out_by
                     WHERE r.checked_out_by = $1"),
            Some(user),
        ),
        Listing::Favorites(user) => (
            format!("{SELECT} {latest} LEFT JOIN users u ON u.id = r.checked_out_by
                     WHERE i.id IN (SELECT item_id FROM favorites WHERE user_id = $1)"),
            Some(user),
        ),
        Listing::AllCheckedOut => (
            format!("{SELECT} JOIN revisions r ON r.item_id = i.id LEFT JOIN users u ON u.id = r.checked_out_by
                     WHERE r.checked_out_by IS NOT NULL AND $1::uuid IS NULL"),
            None,
        ),
    };
    let sql = format!(
        "{sql} AND ($2 = '' OR i.number ILIKE $2 OR r.name ILIKE $2) AND {} AND {}",
        access::item_visible("i", 3),
        ArchivedBrowse::sql("i", 4)
    );
    Ok((sql, id, pattern))
}

/// Entries of a folder the actor may see, filtered by `query` (number or
/// name, may be empty). Every listing shows only items the actor may read;
/// a hidden project group answers "not found". Archived items are listed
/// where `archived` shows them.
pub async fn list(
    pool: &PgPool,
    actor: &Actor,
    listing: Listing<'_>,
    query: &str,
    archived: &ArchivedBrowse,
) -> AppResult<Vec<Entry>> {
    let (everywhere, groups) = listing.archived_binds(archived);
    let (sql, id, pattern) = listing_sql(pool, actor, listing, query).await?;
    let sql = sql!("{sql} ORDER BY i.number LIMIT {LIMIT}");
    let mut entries = sqlx::query_as::<_, Entry>(sql)
        .bind(id)
        .bind(&pattern)
        .bind(&actor.hidden_projects)
        .bind(everywhere)
        .bind(groups)
        .fetch_all(pool)
        .await?;
    // the thumbnails of the whole listing in one query (#420)
    let ids: Vec<Uuid> = entries.iter().map(|e| e.revision_id).collect();
    let thumbs = thumbnails::main_for_revisions(pool, &ids).await?;
    for entry in &mut entries {
        if let Some(thumb) = thumbs.get(&entry.revision_id) {
            entry.thumbnail_file_id = Some(thumb.file_id);
            entry.thumbnail_sha256 = Some(thumb.sha256.clone());
        }
    }
    Ok(entries)
}

/// Which of `ids` (items) the listing shows now, with the actor's read
/// rights – the conditions of [`list`] narrowed to those items (cheap), and
/// only when one falls into them, within its first [`LIMIT`] rows as `list`
/// orders them (the live updates of the vault's lists, #603). At most
/// [`crate::services::items::MATCHING_MAX`] ids are checked; like `list`, a
/// hidden or unknown project group answers "not found".
pub async fn matching(
    pool: &PgPool,
    actor: &Actor,
    listing: Listing<'_>,
    query: &str,
    archived: &ArchivedBrowse,
    ids: &[Uuid],
) -> AppResult<Vec<Uuid>> {
    let ids: Vec<Uuid> = ids
        .iter()
        .copied()
        .take(crate::services::items::MATCHING_MAX)
        .collect();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let (everywhere, groups) = listing.archived_binds(archived);
    let (sql, id, pattern) = listing_sql(pool, actor, listing, query).await?;
    let narrowed = sql!("SELECT DISTINCT m.item_id FROM ({sql} AND i.id = ANY($6::uuid[])) m");
    let found: Vec<Uuid> = sqlx::query_scalar(narrowed)
        .bind(id)
        .bind(&pattern)
        .bind(&actor.hidden_projects)
        .bind(everywhere)
        .bind(groups)
        .bind(&ids)
        .fetch_all(pool)
        .await?;
    if found.is_empty() {
        return Ok(found);
    }
    // the rows `list` shows: a long listing ends at LIMIT
    let shown = sql!(
        "SELECT DISTINCT m.item_id FROM ({sql} ORDER BY i.number LIMIT {LIMIT}) m
         WHERE m.item_id = ANY($6::uuid[])"
    );
    Ok(sqlx::query_scalar::<_, Uuid>(shown)
        .bind(id)
        .bind(&pattern)
        .bind(&actor.hidden_projects)
        .bind(everywhere)
        .bind(groups)
        .bind(&found)
        .fetch_all(pool)
        .await?)
}
