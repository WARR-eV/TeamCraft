//! The exact surfaces under the 3D preview of an Inventor part
//! (`mesh::inventor_surfaces`): with them the viewer names the diameter of a
//! bore as it stands in the CAD file instead of measuring the triangles. Read
//! in the isolated preview process and cached
//! ([`crate::preview::Previews::surfaces`]). Whoever may see the 3D preview
//! of the file may read them.

use std::path::PathBuf;

use uuid::Uuid;

use crate::{
    auth::Actor,
    error::{AppError, AppResult},
    preview::PreviewFormat,
    services::files,
    AppState,
};

/// The surfaces (JSON, in the preview cache) of the current version of a
/// file, and the SHA-256 of that version. A hidden file is not found.
pub async fn for_file(st: &AppState, actor: &Actor, file_id: Uuid) -> AppResult<(PathBuf, String)> {
    let file = files::get(&st.db, actor, file_id).await?;
    let path = read(st, &file.format, &file.filename, &file.sha256).await?;
    Ok((path, file.sha256))
}

/// The same for a version of a file. A hidden file is not found.
pub async fn for_version(
    st: &AppState,
    actor: &Actor,
    version_id: Uuid,
) -> AppResult<(PathBuf, String)> {
    let (version, _) = files::get_version(&st.db, actor, version_id).await?;
    let file = files::get(&st.db, actor, version.file_id).await?;
    let path = read(st, &file.format, &file.filename, &version.sha256).await?;
    Ok((path, version.sha256))
}

async fn read(st: &AppState, format: &str, filename: &str, sha256: &str) -> AppResult<PathBuf> {
    let format = PreviewFormat::of_file(format, filename)
        .filter(|f| f.has_exact_solid())
        .ok_or_else(|| {
            AppError::BadRequest(format!(
                "{filename}: only Inventor parts (.ipt) have exact dimensions."
            ))
        })?;
    st.previews.surfaces(&st.vault, sha256, format).await
}
