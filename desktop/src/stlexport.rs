//! *Export STL…* of the person page (#608): parts as STL files in a folder of
//! the user's choice, converted by the server (`GET /files/{id}/stl`). The
//! page (`ui/js/stl-export.js`) runs the files one after another as one task
//! of the list; here are the folder dialog, one file and the stop switch.

use std::{
    collections::BTreeMap,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard,
    },
};

use serde::Serialize;
use tauri::{AppHandle, State};

use crate::{api::ApiError, commands::signed_in_api, workspace, AppState};

/// The folders chosen since the start. The web view only names their number:
/// it never chooses a place on the disk itself.
static FOLDERS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// The stop switch of every export since the start, by its number.
static SWITCHES: Mutex<BTreeMap<u64, Arc<AtomicBool>>> = Mutex::new(BTreeMap::new());

/// Numbered names tried for one file (`bracket (2).stl` …).
const MAX_SAME_NAME: u32 = 999;

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// A folder the user chose: its number for [`stl_export_file`] and its path
/// for display.
#[derive(Serialize)]
pub struct Folder {
    id: usize,
    path: String,
}

/// Asks for the folder of an export with the native dialog. `None` = cancelled.
#[tauri::command]
pub async fn stl_export_folder(app: AppHandle) -> Result<Option<Folder>, ApiError> {
    use tauri_plugin_dialog::DialogExt;
    let picked = tokio::task::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Folder for the STL files")
            .blocking_pick_folder()
            .and_then(|p| p.into_path().ok())
    })
    .await
    .map_err(|e| ApiError::local(format!("The folder dialog failed: {e}")))?;
    Ok(picked.map(|folder| {
        let path = folder.display().to_string();
        let mut folders = locked(&FOLDERS);
        let id = match folders.iter().position(|f| *f == folder) {
            Some(id) => id,
            None => {
                folders.push(folder);
                folders.len() - 1
            }
        };
        Folder { id, path }
    }))
}

/// Writes one part as an STL file into a chosen folder and returns the name
/// of the file. `job`: the number of the export it belongs to; `id`: the file
/// on the server; `deviation`: the chord deviation in millimetres, for STEP
/// parts. A file that is there already is never overwritten: the new one gets
/// a number.
#[tauri::command]
pub async fn stl_export_file(
    state: State<'_, AppState>,
    job: u64,
    folder: usize,
    id: String,
    name: String,
    deviation: Option<f64>,
) -> Result<String, ApiError> {
    let api = signed_in_api(&state)?;
    let cancel = switch_of(job);
    let chosen = locked(&FOLDERS).get(folder).cloned();
    let chosen = chosen.ok_or_else(|| ApiError::local("Choose the folder again."))?;
    let mut path = format!("/files/{}/stl", workspace::enc(&id));
    if let Some(mm) = deviation {
        path.push_str(&format!("?deviation={mm}"));
    }
    let target = tokio::task::spawn_blocking(move || reserve(&chosen, &name))
        .await
        .map_err(|e| ApiError::local(format!("Writing the STL file failed: {e}")))??;
    if let Err(e) = api
        .download_to(&path, &target, &cancel, &|_: u64, _: Option<u64>| {})
        .await
    {
        // the empty file that held the name
        let _ = tokio::fs::remove_file(&target).await;
        return Err(e);
    }
    Ok(target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default())
}

/// Stops the export `job`: the file being made is not written.
#[tauri::command]
pub async fn stl_export_cancel(job: u64) {
    switch_of(job).store(true, Ordering::Relaxed);
}

/// The stop switch of an export. A stop that arrives before the file it is
/// meant for counts as well: both ask for the switch of the same export.
fn switch_of(job: u64) -> Arc<AtomicBool> {
    locked(&SWITCHES).entry(job).or_default().clone()
}

/// Creates an empty file with a free name in `folder`: `name`, else
/// `name (2)` and so on. The file system decides (`create_new`), so nothing
/// that is there or appears meanwhile is overwritten.
fn reserve(folder: &Path, name: &str) -> std::io::Result<PathBuf> {
    let name = workspace::safe_name(name);
    let stem = name.strip_suffix(".stl").unwrap_or(&name);
    for n in 1..=MAX_SAME_NAME {
        let target = folder.join(if n == 1 {
            format!("{stem}.stl")
        } else {
            format!("{stem} ({n}).stl")
        });
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
        {
            Ok(_) => return Ok(target),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(
        ErrorKind::AlreadyExists,
        format!("{stem}.stl and its numbered names are taken in this folder"),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_in_the_folder_is_overwritten() {
        let dir = std::env::temp_dir().join(format!("tc-stl-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("bracket.stl"), b"mine").unwrap();
        let name = |path: PathBuf| path.file_name().unwrap().to_str().unwrap().to_string();
        assert_eq!(
            name(reserve(&dir, "bracket.stl").unwrap()),
            "bracket (2).stl"
        );
        assert_eq!(
            name(reserve(&dir, "bracket.stl").unwrap()),
            "bracket (3).stl"
        );
        assert_eq!(std::fs::read(dir.join("bracket.stl")).unwrap(), b"mine");
        // a name never leaves the folder, and the file is an STL file
        let odd = reserve(&dir, "../up/plate.step").unwrap();
        assert_eq!(odd.parent(), Some(dir.as_path()));
        assert!(name(odd).ends_with(".step.stl"));
        assert!(reserve(&dir.join("gone"), "a.stl").is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_stop_reaches_its_export_only() {
        // the stop comes first, then the file it is meant for
        switch_of(7).store(true, Ordering::Relaxed);
        assert!(switch_of(7).load(Ordering::Relaxed));
        assert!(!switch_of(8).load(Ordering::Relaxed), "another export");
        assert!(switch_of(7).load(Ordering::Relaxed));
    }
}
