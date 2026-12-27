//! An Inventor part as a STEP file, made without Inventor from the exact
//! solid the file stores (`mesh::inventor_step`), in the isolated preview
//! process and cached ([`crate::preview::Previews::step`]). Whoever may see
//! the 3D preview of the file may export it.
//!
//! The export is refused, with the reason, when the solid is missing, open or
//! not the one the 3D preview shows: nobody gets another part than the one on
//! the screen.
//!
//! Both hold the shape of the model state that was active when the file was
//! last saved. Where that may be another one than `[Primary]`, the export says
//! so: in its name, in the name of the part inside, and with [`STATE_NOTE`].
//! So does the export of a part that has the same body more than once in the
//! same place ([`TWICE_NOTE`]): nobody sees that on the screen.

use std::path::{Path, PathBuf};

use tokio::io::AsyncReadExt;
use uuid::Uuid;

use crate::{
    auth::Actor,
    error::{AppError, AppResult},
    mesh::BODY_TWICE,
    models::FileRecord,
    preview::PreviewFormat,
    services::{assemblies, files, stl_export::stem},
    AppState,
};

/// What the user is told about a part that may show another model state than
/// `[Primary]`. ASCII only: it is sent as a header too.
pub const STATE_NOTE: &str = "This part has model states, and it was not last saved in \
    [Primary] or the file does not say so. The 3D preview and the STEP file show the \
    model state it was last saved in.";

/// The same in the name of the STEP file and of the part in it.
const STATE_NAME: &str = " (model state as saved)";

/// What the user is told about a part with [`BODY_TWICE`]; ASCII only too.
pub const TWICE_NOTE: &str = "This part has the same body more than once in the same place, \
    and so has the STEP file. A volume or mass taken from it counts the body that often. \
    Check the bodies of the part in Inventor.";

/// Bytes at the beginning of a STEP file that hold the name of the part.
const HEAD: u64 = 8 * 1024;

/// A STEP file ready to be sent.
#[derive(Debug)]
pub struct StepExport {
    /// The exported file.
    pub file: FileRecord,
    /// The name of the STEP file.
    pub filename: String,
    /// Where it lies in the preview cache.
    pub path: PathBuf,
    /// What the user has to know about it.
    pub note: Option<String>,
}

/// [`STATE_NOTE`] for a stored Inventor part that needs it.
pub async fn state_note(st: &AppState, sha256: &str) -> AppResult<Option<&'static str>> {
    let states = assemblies::part_states(st, sha256).await?;
    Ok(states.primary_unsure.then_some(STATE_NOTE))
}

/// The current version of a file. A hidden file is not found.
pub async fn for_file(st: &AppState, actor: &Actor, file_id: Uuid) -> AppResult<StepExport> {
    let file = files::get(&st.db, actor, file_id).await?;
    let sha256 = file.sha256.clone();
    make(st, file, &sha256, None).await
}

/// A version of a file (`bracket.v2.step`). A hidden file is not found.
pub async fn for_version(st: &AppState, actor: &Actor, version_id: Uuid) -> AppResult<StepExport> {
    let (version, _) = files::get_version(&st.db, actor, version_id).await?;
    let file = files::get(&st.db, actor, version.file_id).await?;
    make(st, file, &version.sha256, Some(version.version)).await
}

async fn make(
    st: &AppState,
    file: FileRecord,
    sha256: &str,
    version: Option<i32>,
) -> AppResult<StepExport> {
    let format = PreviewFormat::of_file(&file.format, &file.filename)
        .filter(|f| f.has_exact_solid())
        .ok_or_else(|| {
            AppError::BadRequest(format!(
                "{}: only Inventor parts (.ipt) are exported as STEP.",
                file.filename
            ))
        })?;
    let state_note = state_note(st, sha256).await?;
    let state = state_note.map_or("", |_| STATE_NAME);
    let name = stem(&file.filename);
    let product = format!("{name}{state}");
    let path = st
        .previews
        .step(&st.vault, sha256, format, &product)
        .await?;
    let head = head(&path)
        .await
        .map_err(|e| AppError::Other(anyhow::anyhow!("cannot read the STEP file: {e}")))?;
    let twice = says_twice(&head, &product);
    let version = version.map(|n| format!(".v{n}")).unwrap_or_default();
    let bodies = if twice { BODY_TWICE } else { "" };
    let notes: Vec<&str> = state_note
        .into_iter()
        .chain(twice.then_some(TWICE_NOTE))
        .collect();
    Ok(StepExport {
        filename: format!("{name}{version}{state}{bodies}.step"),
        file,
        path,
        note: (!notes.is_empty()).then(|| notes.join(" ")),
    })
}

/// The first [`HEAD`] bytes of a STEP file (ASCII).
async fn head(path: &Path) -> std::io::Result<String> {
    let mut head = Vec::new();
    let file = tokio::fs::File::open(path).await?;
    file.take(HEAD).read_to_end(&mut head).await?;
    Ok(String::from_utf8_lossy(&head).into_owned())
}

/// Whether the conversion added [`BODY_TWICE`] to the name `product`.
fn says_twice(head: &str, product: &str) -> bool {
    !product.ends_with(BODY_TWICE) && head.contains(&format!("{BODY_TWICE}.step'"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_body_that_is_there_twice_is_read_from_the_name() {
        let head = |name: &str| format!("HEADER;\nFILE_NAME('{name}.step','',(''));\nENDSEC;");
        assert!(!says_twice(&head("ring"), "ring"));
        let twice = format!("ring{BODY_TWICE}");
        assert!(says_twice(&head(&twice), "ring"));
        // the name the user gave the file says nothing about the bodies
        assert!(!says_twice(&head(&twice), &twice));
    }

    #[test]
    fn the_notes_can_be_sent_as_a_header() {
        for note in [STATE_NOTE, TWICE_NOTE] {
            assert!(note.bytes().all(|b| (b' '..=b'~').contains(&b)), "{note}");
        }
    }
}
