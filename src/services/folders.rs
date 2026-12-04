//! The file browser of a project group: the folders its files have
//! (`files.folder`, the structure of the engineer's working folder) and the
//! files in them, one folder level per request (read-only; a big group is
//! never loaded as a whole).
//!
//! A file belongs to the latest revision of its item, so the browser shows
//! the group the way a new working folder would look. Items whose latest
//! revision has no file are listed in their own folder (`items.folder`, the
//! top of the group by default), after the files, so every item of the group
//! can be reached from the browser. The top of a group also names the folders
//! that hold an Inventor project file, the folders TeamCraft Desktop suggests
//! to start its Home in (issue #352).
//!
//! # Invariants
//!
//! * **Permission:** a hidden group answers "not found"; nothing of it is
//!   counted or listed.

use serde::Serialize;
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    auth::Actor,
    cadformat::{self, FormatKind},
    error::{AppError, AppResult},
    services::{access, Page},
};

/// More sub-folders than this are never returned for one folder.
pub const MAX_FOLDERS: i64 = 1000;

/// More project folders than this are never returned (`Level::project_folders`).
pub const MAX_PROJECT_FOLDERS: i64 = 20;

/// A folder directly below the listed one.
#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct SubFolder {
    pub name: String,
    /// Path inside the group (`chassis/brackets`), the `folder` to ask for.
    #[sqlx(skip)]
    pub path: String,
    /// Files in it and in the folders below it, items without a file
    /// counted as one each.
    pub files: i64,
}

/// A file of the listed folder with the item it belongs to – or an item
/// without files whose folder (`items.folder`) is the listed one (`file_id`
/// and `filename` are null).
#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct Entry {
    pub file_id: Option<Uuid>,
    pub filename: Option<String>,
    pub size_bytes: Option<i64>,
    /// Format id (see `cadformat`), `""` if unknown or without a file.
    pub format: String,
    /// Label of the format ("SolidWorks assembly"); null if unknown.
    #[sqlx(skip)]
    pub format_label: Option<&'static str>,
    /// What the file contains (`part`, `assembly`, `drawing`, …); null if unknown.
    #[sqlx(skip)]
    pub format_kind: Option<FormatKind>,
    /// Content hash of the file's current version (null without a file).
    pub sha256: Option<String>,
    /// The file has a preview image (`GET /files/{id}/thumbnail`, #420),
    /// stored in it or rendered from its 3D preview.
    #[sqlx(skip)]
    pub thumbnail: bool,
    pub item_number: String,
    pub item_type: String,
    /// Name, code and state of the item's latest revision.
    pub name: String,
    pub code: String,
    pub state: String,
    /// Who holds the lock of the latest revision (desktop: whether it is the
    /// user's own – display names are not unique).
    pub checked_out_by: Option<Uuid>,
    pub checked_out_by_name: Option<String>,
}

/// One folder of a group.
#[derive(Clone, Debug, Serialize)]
pub struct Level {
    /// The listed folder (`""` = the top of the group).
    pub folder: String,
    pub folders: Vec<SubFolder>,
    /// The requested page of the folder's entries, files first, by name.
    pub entries: Vec<Entry>,
    /// Entries of the folder in all (0 beyond the last page).
    pub total: i64,
    /// Only at the top of the group (empty below it): the folders that hold
    /// an Inventor project file (`.ipj`), by path, at most
    /// [`MAX_PROJECT_FOLDERS`]. TeamCraft Desktop suggests them as the
    /// folder its Home starts in (issue #352). A project file at the top of
    /// the group is no suggestion: Home starts there anyway.
    pub project_folders: Vec<String>,
}

/// The latest revision of the item aliased `i`.
const LATEST: &str = "CROSS JOIN LATERAL (SELECT r.id, r.code, r.state, r.name, r.checked_out_by
                             FROM revisions r WHERE r.item_id = i.id
                             ORDER BY r.seq DESC LIMIT 1) lr";

/// The sub-folders and entries of `folder` (normalised by
/// `domain::normalize_folder`; `""` = the top) in a project group.
pub async fn level(
    pool: &PgPool,
    actor: &Actor,
    project_id: Uuid,
    folder: &str,
    page: Page,
) -> AppResult<Level> {
    access::ensure_visible(
        actor,
        Some(project_id),
        AppError::not_found("Project group not found."),
    )?;
    let visible = access::item_visible("i", 2);
    // $3 = the folder; a file is below it when its folder starts with
    // "<folder>/" (every folder is below the top). The comparison is on the
    // prefix itself, not a LIKE pattern: folder names may contain % and _.
    // An item without files counts in its own folder (items.folder).
    let mut folders = sqlx::query_as::<_, SubFolder>(&format!(
        "SELECT sub.name, COUNT(*) AS files
         FROM (SELECT split_part(CASE WHEN $3 = '' THEN p.folder
                                      ELSE substr(p.folder, length($3) + 2) END, '/', 1) AS name
               FROM (SELECT f.folder
                     FROM items i {LATEST}
                     JOIN files f ON f.revision_id = lr.id
                     WHERE i.project_id = $1 AND {visible}
                     UNION ALL
                     SELECT i.folder
                     FROM items i {LATEST}
                     WHERE i.project_id = $1 AND {visible}
                       AND NOT EXISTS (SELECT 1 FROM files f WHERE f.revision_id = lr.id)) p
               WHERE CASE WHEN $3 = '' THEN p.folder <> ''
                          ELSE left(p.folder, length($3) + 1) = $3 || '/' END) sub
         GROUP BY sub.name
         ORDER BY lower(sub.name), sub.name
         LIMIT {MAX_FOLDERS}"
    ))
    .bind(project_id)
    .bind(&actor.hidden_projects)
    .bind(folder)
    .fetch_all(pool)
    .await?;
    for sub in &mut folders {
        sub.path = if folder.is_empty() {
            sub.name.clone()
        } else {
            format!("{folder}/{}", sub.name)
        };
    }

    #[derive(sqlx::FromRow)]
    struct Counted {
        #[sqlx(flatten)]
        entry: Entry,
        total: i64,
    }
    let rows = sqlx::query_as::<_, Counted>(&format!(
        "SELECT e.*, COUNT(*) OVER () AS total
         FROM (SELECT f.id AS file_id, f.filename, f.size_bytes, COALESCE(f.format, '') AS format,
                      f.sha256,
                      i.number AS item_number, i.item_type, lr.name, lr.code, lr.state,
                      lr.checked_out_by, u.display_name AS checked_out_by_name
               FROM items i {LATEST}
               JOIN files f ON f.revision_id = lr.id
               LEFT JOIN users u ON u.id = lr.checked_out_by
               WHERE i.project_id = $1 AND {visible} AND f.folder = $3
               UNION ALL
               SELECT NULL::uuid, NULL::text, NULL::bigint, '', NULL::text,
                      i.number, i.item_type, lr.name, lr.code, lr.state, lr.checked_out_by,
                      u.display_name
               FROM items i {LATEST}
               LEFT JOIN users u ON u.id = lr.checked_out_by
               WHERE i.project_id = $1 AND {visible} AND i.folder = $3
                 AND NOT EXISTS (SELECT 1 FROM files f WHERE f.revision_id = lr.id)) e
         ORDER BY (e.filename IS NULL), lower(COALESCE(e.filename, e.name)), e.filename,
                  e.item_number
         LIMIT $4 OFFSET $5"
    ))
    .bind(project_id)
    .bind(&actor.hidden_projects)
    .bind(folder)
    .bind(page.limit)
    .bind(page.offset)
    .fetch_all(pool)
    .await?;
    let total = rows.first().map(|r| r.total).unwrap_or(0);
    let entries = rows
        .into_iter()
        .map(|r| {
            let mut entry = r.entry;
            if let Some(info) = cadformat::info(&entry.format) {
                entry.format_label = Some(info.label);
                entry.format_kind = Some(info.kind);
                entry.thumbnail = info.thumbnail && entry.file_id.is_some();
            }
            entry
        })
        .collect();
    // the folders of the project files; a file stored before its format was
    // known is found by its extension
    let project_folders = if folder.is_empty() {
        sqlx::query_scalar::<_, String>(&format!(
            "SELECT f.folder
             FROM items i {LATEST}
             JOIN files f ON f.revision_id = lr.id
             WHERE i.project_id = $1 AND {visible} AND f.folder <> ''
               AND (f.format = 'inventor-project' OR lower(f.filename) LIKE '%.ipj')
             GROUP BY f.folder
             ORDER BY lower(f.folder), f.folder
             LIMIT {MAX_PROJECT_FOLDERS}"
        ))
        .bind(project_id)
        .bind(&actor.hidden_projects)
        .fetch_all(pool)
        .await?
    } else {
        Vec::new()
    };
    Ok(Level {
        folder: folder.to_string(),
        folders,
        entries,
        total,
        project_folders,
    })
}

/// What a whole-group *Get* copies (#422), counted before it starts: the
/// visible items of the group and the files of their latest revision and of
/// their latest released revision (the two rules of the desktop's *Get
/// project groups*). Files already up to date on a computer are skipped
/// there, so these are the most a *Get* downloads.
#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq, sqlx::FromRow)]
pub struct GroupSize {
    /// Visible items of the group.
    pub items: i64,
    /// Files of the latest revision of every item, and their bytes.
    pub latest_files: i64,
    pub latest_bytes: i64,
    /// Items with a released revision.
    pub released_items: i64,
    /// Files of the latest released revision of those items, and their bytes.
    pub released_files: i64,
    pub released_bytes: i64,
}

/// The [`GroupSize`] of a project group (read-only; a hidden group answers
/// "not found", items of hidden groups are never counted).
pub async fn group_size(pool: &PgPool, actor: &Actor, project_id: Uuid) -> AppResult<GroupSize> {
    access::ensure_visible(
        actor,
        Some(project_id),
        AppError::not_found("Project group not found."),
    )?;
    let visible = access::item_visible("i", 2);
    Ok(sqlx::query_as::<_, GroupSize>(&format!(
        "WITH g AS (
             SELECT (SELECT r.id FROM revisions r WHERE r.item_id = i.id
                     ORDER BY r.seq DESC LIMIT 1) AS latest,
                    (SELECT r.id FROM revisions r WHERE r.item_id = i.id AND r.state = 'released'
                     ORDER BY r.seq DESC LIMIT 1) AS released
             FROM items i
             WHERE i.project_id = $1 AND {visible}),
         lf AS (SELECT COUNT(f.id) AS n, COALESCE(SUM(f.size_bytes), 0)::bigint AS b
                FROM g JOIN files f ON f.revision_id = g.latest),
         rf AS (SELECT COUNT(f.id) AS n, COALESCE(SUM(f.size_bytes), 0)::bigint AS b
                FROM g JOIN files f ON f.revision_id = g.released)
         SELECT (SELECT COUNT(*) FROM g) AS items,
                lf.n AS latest_files, lf.b AS latest_bytes,
                (SELECT COUNT(*) FROM g WHERE g.released IS NOT NULL) AS released_items,
                rf.n AS released_files, rf.b AS released_bytes
         FROM lf CROSS JOIN rf"
    ))
    .bind(project_id)
    .bind(&actor.hidden_projects)
    .fetch_one(pool)
    .await?)
}

/// More project files than this are never returned ([`project_files`]).
pub const MAX_PROJECT_FILES: i64 = 50;

/// A CAD project file the group keeps (an Inventor `.ipj`), in the latest
/// revision of its item.
#[derive(Clone, Debug, Serialize, PartialEq, Eq, sqlx::FromRow)]
pub struct ProjectFile {
    pub filename: String,
    /// Folder inside the group (`""` = the top).
    pub folder: String,
    pub item_number: String,
    /// Code and state of the item's latest revision.
    pub code: String,
    pub state: String,
}

/// The CAD project files of a group (#422, the read-only *CAD setup* of a
/// group for its managers): every Inventor project file (`.ipj`, by format
/// or – stored before the format was known – by extension) of a latest
/// revision, by folder, at most [`MAX_PROJECT_FILES`]. The other CAD
/// programs keep nothing program-specific in the group (admin guide *Set up
/// CAD programs for a project group*).
pub async fn project_files(
    pool: &PgPool,
    actor: &Actor,
    project_id: Uuid,
) -> AppResult<Vec<ProjectFile>> {
    access::ensure_visible(
        actor,
        Some(project_id),
        AppError::not_found("Project group not found."),
    )?;
    let visible = access::item_visible("i", 2);
    Ok(sqlx::query_as::<_, ProjectFile>(&format!(
        "SELECT f.filename, f.folder, i.number AS item_number, lr.code, lr.state
         FROM items i {LATEST}
         JOIN files f ON f.revision_id = lr.id
         WHERE i.project_id = $1 AND {visible}
           AND (f.format = 'inventor-project' OR lower(f.filename) LIKE '%.ipj')
         ORDER BY lower(f.folder), f.folder, lower(f.filename), i.number
         LIMIT {MAX_PROJECT_FILES}"
    ))
    .bind(project_id)
    .bind(&actor.hidden_projects)
    .fetch_all(pool)
    .await?)
}
