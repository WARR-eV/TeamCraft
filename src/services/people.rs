//! People (#608): whom the search of the desktop app finds, and the overview
//! of one person – the revisions they checked files into most recently and
//! the check-outs they hold now. Read-only. Of another person only what every
//! history row shows anyway: the username and the display name (no e-mail
//! address, no role). Both lists go through the reader's visibility
//! (`access::item_visible`): a revision of a hidden project group is left
//! out, and nothing says that something was left out.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    auth::Actor,
    error::{AppError, AppResult},
    preview::{PreviewFormat, StlSource},
    services::{access, users},
};

/// At most this many people per [`find`] answer: the search shows them below
/// the items.
pub const FIND_MAX: i64 = 5;

/// Revisions listed as most recently checked in.
pub const CHECKINS_MAX: i64 = 50;

/// Files listed per revision; `file_count` names how many there are.
pub const FILES_MAX: i64 = 100;

/// Check-outs listed (the longest held first).
pub const CHECKOUTS_MAX: i64 = 200;

/// A person as everybody signed in may see them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, sqlx::FromRow)]
pub struct Person {
    pub id: Uuid,
    pub username: String,
    pub display_name: String,
}

/// A revision the person checked files into.
#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct Checkin {
    pub revision_id: Uuid,
    pub item_number: String,
    pub code: String,
    pub name: String,
    pub item_type: String,
    pub state: String,
    pub project_code: Option<String>,
    /// When the person last stored a file of the revision.
    pub checked_in_at: DateTime<Utc>,
    /// The person's files, the latest first, at most [`FILES_MAX`].
    #[sqlx(skip)]
    pub files: Vec<CheckedInFile>,
    /// How many files of the revision the person stored.
    #[sqlx(skip)]
    pub file_count: i64,
}

/// A file of a check-in: the person's newest version of it.
#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct CheckedInFile {
    pub id: Uuid,
    #[serde(skip)]
    revision_id: Uuid,
    pub filename: String,
    /// Format id (see `cadformat`), `""` if unknown.
    pub format: String,
    /// Size of the file's current version.
    pub size_bytes: i64,
    /// The person's newest version of the file.
    pub version: i32,
    /// The file's current version: above `version` somebody else changed the
    /// file since.
    pub current_version: i32,
    pub checked_in_at: DateTime<Utc>,
    /// How the current version can be exported as STL (`tessellated`: with a
    /// chosen deviation, `preview`: the triangles of its 3D preview), `null`
    /// when it cannot (see `services::stl_export`).
    #[sqlx(skip)]
    pub stl: Option<StlSource>,
    #[serde(skip)]
    file_count: i64,
}

/// A revision the person holds now.
#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct Checkout {
    pub revision_id: Uuid,
    pub item_number: String,
    pub code: String,
    pub name: String,
    pub item_type: String,
    pub state: String,
    pub project_code: Option<String>,
    pub checked_out_at: DateTime<Utc>,
}

/// The overview of one person.
#[derive(Clone, Debug, Serialize)]
pub struct Overview {
    pub person: Person,
    /// The most recent check-ins, newest first.
    pub checkins: Vec<Checkin>,
    /// The check-outs held now, the longest held first.
    pub checkouts: Vec<Checkout>,
}

/// Active people whose username or display name contains `query` (ignoring
/// case), the best match first; an empty query finds nobody. The same for
/// every signed-in user, administrators included.
pub async fn find(pool: &PgPool, query: &str) -> AppResult<Vec<Person>> {
    let found = users::matching(pool, query, false, FIND_MAX).await?;
    Ok(found
        .into_iter()
        .map(|p| Person {
            id: p.id,
            username: p.username,
            display_name: p.display_name,
        })
        .collect())
}

/// The overview of an active person, for every signed-in user. A deactivated
/// or unknown person is not found.
///
/// A check-in is a file version the person stored while the revision existed:
/// a new revision takes the files of the old one over with their authors and
/// times, and those are no check-ins into it. Items in the CAD archive are
/// left out, as in every list.
pub async fn overview(pool: &PgPool, actor: &Actor, person_id: Uuid) -> AppResult<Overview> {
    let person = sqlx::query_as::<_, Person>(
        "SELECT id, username, display_name FROM users WHERE id = $1 AND active",
    )
    .bind(person_id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| AppError::not_found("User not found."))?;

    let visible = access::item_visible("i", 2);
    let mut checkins = sqlx::query_as::<_, Checkin>(sql!(
        "SELECT r.id AS revision_id, i.number AS item_number, r.code, r.name, i.item_type,
                r.state, p.code AS project_code, max(v.uploaded_at) AS checked_in_at
         FROM file_versions v
         JOIN files f ON f.id = v.file_id
         JOIN revisions r ON r.id = f.revision_id
         JOIN items i ON i.id = r.item_id
         LEFT JOIN projects p ON p.id = i.project_id
         WHERE v.uploaded_by = $1 AND v.uploaded_at >= r.created_at
           AND i.archived_at IS NULL AND {visible}
         GROUP BY r.id, i.id, p.code
         ORDER BY max(v.uploaded_at) DESC, i.number, r.code
         LIMIT $3"
    ))
    .bind(person.id)
    .bind(&actor.hidden_projects)
    .bind(CHECKINS_MAX)
    .fetch_all(pool)
    .await?;
    let revision_ids: Vec<Uuid> = checkins.iter().map(|c| c.revision_id).collect();
    let mut files = files_of(pool, person.id, &revision_ids).await?;
    for checkin in &mut checkins {
        let list = files.remove(&checkin.revision_id).unwrap_or_default();
        checkin.file_count = list.first().map_or(0, |f| f.file_count);
        checkin.files = list;
    }

    let checkouts = sqlx::query_as::<_, Checkout>(sql!(
        "SELECT r.id AS revision_id, i.number AS item_number, r.code, r.name, i.item_type,
                r.state, p.code AS project_code,
                COALESCE(r.checked_out_at, r.updated_at) AS checked_out_at
         FROM revisions r
         JOIN items i ON i.id = r.item_id
         LEFT JOIN projects p ON p.id = i.project_id
         WHERE r.checked_out_by = $1 AND {visible}
         ORDER BY COALESCE(r.checked_out_at, r.updated_at), i.number, r.code
         LIMIT $3"
    ))
    .bind(person.id)
    .bind(&actor.hidden_projects)
    .bind(CHECKOUTS_MAX)
    .fetch_all(pool)
    .await?;
    Ok(Overview {
        person,
        checkins,
        checkouts,
    })
}

/// The person's files of the revisions (already read with the visibility
/// guard of [`overview`]) per revision, the latest first.
async fn files_of(
    pool: &PgPool,
    person_id: Uuid,
    revision_ids: &[Uuid],
) -> AppResult<HashMap<Uuid, Vec<CheckedInFile>>> {
    if revision_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = sqlx::query_as::<_, CheckedInFile>(
        "SELECT id, revision_id, filename, format, size_bytes, version, current_version,
                checked_in_at, file_count
         FROM (SELECT l.*, count(*) OVER (PARTITION BY l.revision_id) AS file_count,
                      row_number() OVER (PARTITION BY l.revision_id
                                         ORDER BY l.checked_in_at DESC, l.filename, l.id) AS place
               FROM (SELECT DISTINCT ON (f.id) f.id, f.revision_id, f.filename,
                            COALESCE(f.format, '') AS format,
                            f.size_bytes, v.version, f.current_version,
                            v.uploaded_at AS checked_in_at
                     FROM file_versions v
                     JOIN files f ON f.id = v.file_id
                     JOIN revisions r ON r.id = f.revision_id
                     WHERE v.uploaded_by = $1 AND f.revision_id = ANY($2)
                       AND v.uploaded_at >= r.created_at
                     ORDER BY f.id, v.version DESC) l) n
         WHERE place <= $3
         ORDER BY revision_id, place",
    )
    .bind(person_id)
    .bind(revision_ids)
    .bind(FILES_MAX)
    .fetch_all(pool)
    .await?;
    let mut by_revision: HashMap<Uuid, Vec<CheckedInFile>> = HashMap::new();
    for mut file in rows {
        file.stl = PreviewFormat::of_file(&file.format, &file.filename)
            .and_then(PreviewFormat::stl_source);
        by_revision.entry(file.revision_id).or_default().push(file);
    }
    Ok(by_revision)
}
