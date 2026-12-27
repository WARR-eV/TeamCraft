//! The exact surfaces under the 3D preview of an Inventor part
//! (`mesh::inventor_surfaces`): with them the viewer names the diameter of a
//! bore as it stands in the CAD file instead of measuring the triangles. Read
//! in the isolated preview process and cached
//! ([`crate::preview::Previews::surfaces`]). Whoever may see the 3D preview
//! of the file may read them.
//!
//! In the preview of an assembly they are asked for part by part
//! ([`PartQuery`]), for the parts this preview shows to who asks.

use std::path::PathBuf;

use serde::Deserialize;
use uuid::Uuid;

use crate::{
    auth::Actor,
    error::{AppError, AppResult},
    mesh::read_part_key,
    models::FileRecord,
    preview::PreviewFormat,
    services::{
        assemblies::{self, PartOfMesh},
        files,
    },
    AppState,
};

/// `?part=` and `?key=`: a part of an assembly preview, by its place and its
/// key in the `TCMESH02`; `?view=` and `?model_state=` as for that mesh.
/// Without them the file itself is the part.
#[derive(Debug, Default, Deserialize)]
pub struct PartQuery {
    pub part: Option<usize>,
    pub key: Option<String>,
    pub view: Option<String>,
    pub model_state: Option<String>,
}

/// The surfaces (JSON, in the preview cache) of the current version of a
/// file or of a part of it, and the SHA-256 of that version. A hidden file is
/// not found.
pub async fn for_file(
    st: &AppState,
    actor: &Actor,
    file_id: Uuid,
    query: &PartQuery,
) -> AppResult<(PathBuf, String)> {
    let file = files::get(&st.db, actor, file_id).await?;
    let path = read(st, actor, &file, &file.sha256, query).await?;
    Ok((path, file.sha256))
}

/// The same for a version of a file. A hidden file is not found.
pub async fn for_version(
    st: &AppState,
    actor: &Actor,
    version_id: Uuid,
    query: &PartQuery,
) -> AppResult<(PathBuf, String)> {
    let (version, _) = files::get_version(&st.db, actor, version_id).await?;
    let file = files::get(&st.db, actor, version.file_id).await?;
    let path = read(st, actor, &file, &version.sha256, query).await?;
    Ok((path, version.sha256))
}

async fn read(
    st: &AppState,
    actor: &Actor,
    file: &FileRecord,
    sha256: &str,
    query: &PartQuery,
) -> AppResult<PathBuf> {
    let format = PreviewFormat::of_file(&file.format, &file.filename);
    let wanted = match (query.part, query.key.as_deref()) {
        (None, None) => {
            let format = format.filter(|f| f.has_exact_solid()).ok_or_else(|| {
                AppError::BadRequest(format!(
                    "{}: only Inventor parts (.ipt) have exact dimensions.",
                    file.filename
                ))
            })?;
            return st.previews.surfaces(&st.vault, sha256, format, "").await;
        }
        (Some(index), Some(key)) => read_part_key(key)
            .map(|key| PartOfMesh { index, key })
            .ok_or_else(|| AppError::BadRequest("The key of a part has 16 hex digits.".into()))?,
        _ => {
            return Err(AppError::BadRequest(
                "A part of an assembly is named by part and key together.".into(),
            ))
        }
    };
    let format = format.filter(|f| f.may_be_assembly()).ok_or_else(|| {
        AppError::BadRequest(format!("{}: only assemblies have parts.", file.filename))
    })?;
    let part = assemblies::part_content(
        st,
        actor,
        file.revision_id,
        sha256,
        format.as_str(),
        query.view.as_deref(),
        query.model_state.as_deref(),
        wanted,
    )
    .await?;
    st.previews
        .surfaces(&st.vault, &part.sha256, part.format, &part.document)
        .await
}
