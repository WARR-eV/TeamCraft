//! *Export STEP…* of the 3D viewer: an Inventor part as a STEP file, made by
//! the server from the exact solid in the file (`GET /files/{id}/step`), so
//! without Inventor. The web view names the file; where it goes is chosen in
//! the native dialog.

use std::{path::PathBuf, sync::atomic::AtomicBool};

use tauri::{AppHandle, State};

use crate::{
    api::ApiError,
    commands::{ask_save_path, signed_in_api},
    workspace, AppState,
};

/// A STEP file on this computer.
#[derive(Debug, serde::Serialize)]
pub struct SavedStep {
    path: PathBuf,
    /// What the server says about it: the model state it shows, when that
    /// may not be `[Primary]`.
    note: Option<String>,
}

/// Saves the STEP file of a file (`version`: of a file version) to a place
/// the user chooses. `name`: the suggested file name. `None` = cancelled.
#[tauri::command]
pub async fn save_step(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    version: bool,
    name: String,
) -> Result<Option<SavedStep>, ApiError> {
    let api = signed_in_api(&state)?;
    let Some(path) = ask_save_path(&app, &name, ("STEP file", &["step", "stp"])).await? else {
        return Ok(None);
    };
    // nothing to stop: the server is done or gives up within a minute
    let never = AtomicBool::new(false);
    let quiet = |_: u64, _: Option<u64>| {};
    let (_, note) = api
        .download_noted(&step_path(&id, version), &path, &never, &quiet)
        .await?;
    Ok(Some(SavedStep { path, note }))
}

/// The API path of the export; the id comes from the web view.
fn step_path(id: &str, version: bool) -> String {
    let kind = if version { "file-versions" } else { "files" };
    format!("/{kind}/{}/step", workspace::enc(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_id_stays_one_part_of_the_path() {
        assert_eq!(step_path("ab-1", false), "/files/ab-1/step");
        assert_eq!(step_path("ab-1", true), "/file-versions/ab-1/step");
        let odd = step_path("../users?x=", false);
        assert_eq!(odd.matches('/').count(), 3, "{odd}");
        assert!(!odd.contains('?'), "{odd}");
    }
}
