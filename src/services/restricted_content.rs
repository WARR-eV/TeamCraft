//! Whether an answer holds content of a restricted project group (#438):
//! such files and previews must not stay in a browser cache
//! (`crate::filecache`). The answer is only yes or no, asked after the
//! handler has checked the reader's rights.

use sqlx::PgPool;
use uuid::Uuid;

use crate::error::AppResult;

/// What a file route's `{id}` names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Object {
    File,
    FileVersion,
    Revision,
    /// An attachment of a change request.
    Attachment,
}

/// Whether the object belongs to a restricted project group; an attachment
/// does when any item of its change request does.
pub async fn of(pool: &PgPool, object: Object, id: Uuid) -> AppResult<bool> {
    let sql = match object {
        Object::File => {
            "SELECT EXISTS(SELECT 1 FROM files f JOIN revisions r ON r.id = f.revision_id
                JOIN items i ON i.id = r.item_id JOIN projects p ON p.id = i.project_id
                WHERE f.id = $1 AND p.visibility = 'restricted')"
        }
        Object::FileVersion => {
            "SELECT EXISTS(SELECT 1 FROM file_versions v JOIN files f ON f.id = v.file_id
                JOIN revisions r ON r.id = f.revision_id JOIN items i ON i.id = r.item_id
                JOIN projects p ON p.id = i.project_id
                WHERE v.id = $1 AND p.visibility = 'restricted')"
        }
        Object::Revision => {
            "SELECT EXISTS(SELECT 1 FROM revisions r JOIN items i ON i.id = r.item_id
                JOIN projects p ON p.id = i.project_id
                WHERE r.id = $1 AND p.visibility = 'restricted')"
        }
        Object::Attachment => {
            "SELECT EXISTS(SELECT 1 FROM change_request_attachments a
                JOIN change_request_items ri ON ri.request_id = a.request_id
                JOIN items i ON i.id = ri.item_id JOIN projects p ON p.id = i.project_id
                WHERE a.id = $1 AND p.visibility = 'restricted')"
        }
    };
    Ok(sqlx::query_scalar::<_, bool>(sql)
        .bind(id)
        .fetch_one(pool)
        .await?)
}

/// Whether there is any restricted group: what is put together from several
/// items (an assembly preview, a BOM export) may then hold content of one.
pub async fn any_group(pool: &PgPool) -> AppResult<bool> {
    Ok(sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM projects WHERE visibility = 'restricted')",
    )
    .fetch_one(pool)
    .await?)
}
