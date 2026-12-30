//! "Save As": a new item from an
//! existing revision – its attributes, optionally its current files and its
//! BOM. The new item starts with revision A, in work and checked out to the
//! author, exactly like a freshly created item.
//!
//! In the source's project group the copied files go into a sub-folder named
//! after the new item number ([`copy_folder`]): the desktop working folder has
//! one place per group, folder and file name, so a copy in the same folder
//! would claim the place of its source (#713). The file names stay, the CAD
//! files reference each other by them.

use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::ids::RevisionId;
use crate::{
    auth::Actor,
    domain::{self, ItemType},
    error::{AppError, AppResult},
    models::Revision,
    services::{audit, items, mass_properties, revisions},
};

pub struct SaveAs {
    /// Empty: a number is generated (`PRT-000043`).
    pub number: Option<String>,
    /// Empty: the name of the source revision.
    pub name: String,
    /// `None`: the project group of the source item.
    pub project_id: Option<Uuid>,
    pub with_files: bool,
    pub with_bom: bool,
}

/// Creates the new item from `source_revision_id` (see the module
/// documentation).
///
/// # Invariants
///
/// * **Permission:** the source revision is visible to the actor; creating
///   the item needs the CAD editor role and membership of the target group;
///   copying out of a restricted group into another one needs a manager of
///   the source group (`items::ensure_may_take_out`).
/// * **Locks:** the target group (`FOR SHARE`, a visibility switch waits)
///   and the number counter that creating the item steps.
/// * **Audit:** `item.create` and `item.save_as`.
/// * **Notifications:** none; the author becomes a watcher of the new item.
/// * **Webhooks:** none.
/// * **Folders:** with files, in the group of the source: the copied files and
///   the new item move one level down ([`copy_folder`]). In another group and
///   without files the folders are those of the source.
/// * **Mass settings:** the density override always; with files the length
///   unit and units shown per file and the chosen geometry file, mapped to
///   the new files. Measured mass, centre of gravity and inertia stay behind:
///   they were measured on a part of the source item.
/// * **Atomic:** item, revision, files and BOM lines in one transaction – a
///   failure leaves no item and no counter step (`tests/atomic_processes.rs`).
pub async fn save_as(
    pool: &PgPool,
    actor: &Actor,
    source_revision_id: Uuid,
    input: SaveAs,
) -> AppResult<Revision> {
    let src = revisions::get(pool, actor, RevisionId(source_revision_id)).await?;
    let item_type = ItemType::parse(&src.item_type)
        .ok_or_else(|| AppError::Other(anyhow::anyhow!("unknown item type {}", src.item_type)))?;
    let name = match input.name.trim() {
        "" => src.name.clone(),
        name => name.to_string(),
    };
    let mut tx = pool.begin().await?;
    // Copying out of a restricted group declassifies its content: managers
    // of the source group (and admins) only.
    let target = input.project_id.or(src.project_id);
    if let Some(source) = src.project_id {
        if target != Some(source) {
            items::ensure_may_take_out(&mut tx, actor, source, "Copying").await?;
        }
    }
    // creation checks the role and the membership in the target project group
    let created = items::create_tx(
        &mut tx,
        actor,
        items::NewItem {
            number: input.number.filter(|n| !n.trim().is_empty()),
            item_type,
            unit: src.unit.clone(),
            project_id: input.project_id.or(src.project_id),
            name,
            description: src.description.clone(),
            material: src.material.clone(),
            mass_kg: src.mass_kg,
            unit_cost: src.unit_cost,
            classification: domain::Classification::parse(&src.classification).unwrap_or_default(),
            attributes: Vec::new(),
            // next to its source; with files, one level down (below)
            folder: src.item_folder.clone(),
        },
    )
    .await?;
    let new_rev = created.revision_id;
    // The custom attribute values are copied as they are (like revise does),
    // including those of attributes that were deactivated meanwhile.
    sqlx::query("UPDATE revisions SET attributes = $2 WHERE id = $1")
        .bind(new_rev)
        .bind(&src.attributes)
        .execute(&mut *tx)
        .await?;
    let label = format!("{}/{}", src.item_number, src.code);
    // A copy out of a restricted group is declassified, the source's
    // identity is not: the file versions do not name it (the audit entry
    // does, redacted for readers who may not see the source).
    let source_restricted =
        match src.project_id {
            Some(source) if target != Some(source) => sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM projects WHERE id = $1 AND visibility = 'restricted')",
            )
            .bind(source)
            .fetch_one(&mut *tx)
            .await?,
            _ => false,
        };
    let copied_from = if source_restricted {
        "a restricted item".to_string()
    } else {
        label.clone()
    };

    let mut files = 0;
    let mut folder = None;
    if input.with_files {
        // the folders of the source files and their places in the copy
        let mut sources: Vec<String> = Vec::new();
        let mut copies: Vec<String> = Vec::new();
        if target == src.project_id {
            sources =
                sqlx::query_scalar("SELECT DISTINCT folder FROM files WHERE revision_id = $1")
                    .bind(src.id)
                    .fetch_all(&mut *tx)
                    .await?;
            if !sources.is_empty() {
                let base = common_folder(&sources);
                for source in &sources {
                    copies.push(copy_folder(&base, &created.number, source)?);
                }
                let item_folder = copy_folder(&base, &created.number, &base)?;
                sqlx::query("UPDATE items SET folder = $2 WHERE id = $1")
                    .bind(created.item_id)
                    .bind(&item_folder)
                    .execute(&mut *tx)
                    .await?;
                folder = Some(item_folder);
            }
        }
        files = sqlx::query(
            "INSERT INTO files (id, revision_id, filename, content_type, size_bytes, sha256,
                                uploaded_by, uploaded_at, format, folder, retention)
             SELECT gen_random_uuid(), $2, filename, content_type, size_bytes, sha256, $3, now(), format,
                    COALESCE(m.copy_folder, f.folder), retention
             FROM files f
             LEFT JOIN UNNEST($4::text[], $5::text[]) AS m(source_folder, copy_folder)
                    ON m.source_folder = f.folder
             WHERE f.revision_id = $1",
        )
        .bind(src.id)
        .bind(new_rev)
        .bind(actor.id)
        .bind(&sources[..])
        .bind(&copies[..])
        .execute(&mut *tx)
        .await?
        .rows_affected();
        // every copied file starts as v1, with the searchable text and the
        // CAD references of the source version
        sqlx::query(
            "INSERT INTO file_versions (id, file_id, version, sha256, size_bytes, content_type, comment,
                                        uploaded_by, uploaded_at, content_text, references_scanned,
                                        export_name, export_name_scanned, solver_summary, properties)
             SELECT gen_random_uuid(), f.id, 1, f.sha256, f.size_bytes, f.content_type,
                    'Copied from ' || $3, $4, now(),
                    COALESCE(ov.content_text, ''), COALESCE(ov.references_scanned, FALSE),
                    ov.export_name, COALESCE(ov.export_name_scanned, FALSE), ov.solver_summary,
                    COALESCE(ov.properties, '{}'::jsonb)
             FROM files f
             LEFT JOIN files ofl ON ofl.revision_id = $2 AND ofl.filename = f.filename
             LEFT JOIN file_versions ov ON ov.file_id = ofl.id AND ov.version = ofl.current_version
             WHERE f.revision_id = $1",
        )
        .bind(new_rev)
        .bind(src.id)
        .bind(&copied_from)
        .bind(actor.id)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO file_references (file_version_id, name, instances)
             SELECT nv.id, fr.name, fr.instances
             FROM files nf
             JOIN file_versions nv ON nv.file_id = nf.id
             JOIN files ofl ON ofl.revision_id = $2 AND ofl.filename = nf.filename
             JOIN file_versions ov ON ov.file_id = ofl.id AND ov.version = ofl.current_version
             JOIN file_references fr ON fr.file_version_id = ov.id
             WHERE nf.revision_id = $1",
        )
        .bind(new_rev)
        .bind(src.id)
        .execute(&mut *tx)
        .await?;
    }
    // after the files: the settings are mapped to the new ones
    let mass_settings =
        mass_properties::copy_to_new_item(&mut tx, src.id, new_rev, actor.id).await?;
    let mut lines = 0;
    if input.with_bom {
        lines = sqlx::query(
            "INSERT INTO bom_lines (id, parent_revision_id, child_item_id, find_number, quantity, notes)
             SELECT gen_random_uuid(), $2, child_item_id, find_number, quantity, notes
             FROM bom_lines WHERE parent_revision_id = $1",
        )
        .bind(src.id)
        .bind(new_rev)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    }
    audit::record_related(
        &mut tx,
        Some(actor),
        "item.save_as",
        "item",
        Some(created.item_id),
        Some(src.item_id),
        format!("Saved {label} as a new item"),
        json!({
            "from_revision": src.id,
            "files": files,
            "bom_lines": lines,
            "folder": folder,
            "mass_settings": mass_settings
        }),
    )
    .await?;
    tx.commit().await?;
    revisions::get(pool, actor, RevisionId(new_rev)).await
}

/// The deepest folder that holds all of `folders` (`""`: the top of the group).
fn common_folder(folders: &[String]) -> String {
    let mut folders = folders.iter();
    let mut common: Vec<&str> = match folders.next() {
        Some(first) => first.split('/').collect(),
        None => return String::new(),
    };
    for folder in folders {
        let same = common
            .iter()
            .zip(folder.split('/'))
            .take_while(|(a, b)| **a == *b)
            .count();
        common.truncate(same);
    }
    common.join("/")
}

/// The place of the source folder `folder` (`base` or below it) in the copy
/// `number`: a sub-folder of `base` named after the new item, with the same
/// structure below it. An item number that is no valid folder name on every
/// system (`CON`, a trailing dot) is adjusted.
fn copy_folder(base: &str, number: &str, folder: &str) -> AppResult<String> {
    let number = number.trim_end_matches('.');
    let name = match domain::normalize_folder(number) {
        Ok(name) => name,
        Err(_) => format!("_{number}"),
    };
    let below = folder.strip_prefix(base).unwrap_or(folder);
    domain::normalize_folder(&format!("{base}/{name}/{below}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn common(folders: &[&str]) -> String {
        common_folder(&folders.iter().map(|f| f.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn the_copy_goes_one_level_below_the_common_folder() {
        assert_eq!(common(&["chassis"]), "chassis");
        assert_eq!(common(&["chassis/step", "chassis"]), "chassis");
        assert_eq!(common(&["chassis", "chassis-2"]), "");
        assert_eq!(common(&["", "chassis"]), "");
        let place = |base: &str, folder: &str| copy_folder(base, "PRT-000043", folder).unwrap();
        assert_eq!(place("chassis", "chassis"), "chassis/PRT-000043");
        assert_eq!(place("chassis", "chassis/step"), "chassis/PRT-000043/step");
        assert_eq!(place("", ""), "PRT-000043");
        assert_eq!(place("", "drawings"), "PRT-000043/drawings");
        assert_eq!(copy_folder("", "CON", "").unwrap(), "_CON");
        assert_eq!(copy_folder("", "PART.", "").unwrap(), "PART");
    }
}
