//! Local copies follow files moved on the server (*Move to…*,
//! `POST /api/v1/files/move`).
//!
//! The server keeps the folder of every file; the working folder mirrors it
//! (`<group>/<folder>/<file>`). After a move the copy on this computer is at
//! the old place: without this module it would show as *missing* at the new
//! place and stay behind as a stray copy. [`follow`] moves it (a rename, the
//! content is never read or changed – also a changed copy keeps its changes)
//! and rewrites its entry in `.teamcraft/state.json`.
//!
//! A copy is **kept** where it is when
//!
//! * a CAD program has it open (`cadlock`): moving it under the program
//!   would lose its next save – the line says so, a later *Get latest*
//!   brings the server's version to the new place;
//! * something else is at the new place already – nothing is overwritten;
//! * the rename fails (the system refused it).
//!
//! Emptied old folders are removed up to the group's folder; a folder with
//! anything else in it stays. Nothing here talks to the server.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::layout::{self, State};

/// One file the server moved (a line of the move's answer).
#[derive(Clone, Debug, Deserialize)]
pub struct Moved {
    pub file_id: String,
    pub project_code: Option<String>,
    pub filename: String,
    /// The folder it left (`from` of the answer).
    pub from: String,
    /// The folder it got (`to` of the answer).
    pub to: String,
}

/// What happened to the local copy of one file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Fate {
    /// Moved to the new place.
    Moved,
    /// There is no copy on this computer: nothing to do.
    NotHere,
    /// Open in a CAD program: kept at the old place.
    KeptOpen,
    /// Something is at the new place already: kept at the old place.
    KeptTaken,
    /// The system refused the rename: kept at the old place.
    Failed,
}

/// The outcome of one file, for the toast and the log of the UI.
#[derive(Clone, Debug, Serialize)]
pub struct Outcome {
    pub file_id: String,
    pub filename: String,
    pub result: Fate,
    /// The old and the new place, relative to the working folder.
    pub from: String,
    pub to: String,
    /// Why it was kept (shown as is).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// The planned step of one file: where its copy is and where it goes.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    /// The copy's entry in `state.json`; none when this computer has no copy.
    pub entry: Option<layout::Entry>,
    pub from: String,
    pub to: String,
}

/// Where the copy of `m` is (its entry in the state, found by the file id –
/// the path of the entry wins over the server's old folder, it is where the
/// file really is) and where it belongs now. Pure.
pub fn plan(state: &State, m: &Moved) -> Step {
    let to = layout::local_rel(m.project_code.as_deref(), &m.to, &m.filename);
    let entry = state
        .files
        .values()
        .find(|e| e.file_id == m.file_id)
        .cloned();
    let from = entry.as_ref().map_or_else(
        || layout::local_rel(m.project_code.as_deref(), &m.from, &m.filename),
        |e| e.path.clone(),
    );
    Step { entry, from, to }
}

/// Moves the local copies of `moved` in the working folder `root`.
pub fn follow(root: &Path, moved: &[Moved]) -> Vec<Outcome> {
    let mut state = State::load(root);
    let mut out = Vec::with_capacity(moved.len());
    let mut changed = false;
    for m in moved {
        let step = plan(&state, m);
        let outcome = |result, message: Option<String>| Outcome {
            file_id: m.file_id.clone(),
            filename: m.filename.clone(),
            result,
            from: step.from.clone(),
            to: step.to.clone(),
            message,
        };
        let Some(entry) = step.entry.clone() else {
            out.push(outcome(Fate::NotHere, None));
            continue;
        };
        let from = root.join(&step.from);
        let to = root.join(&step.to);
        if layout::key_of(&step.from) == layout::key_of(&step.to) || !from.is_file() {
            out.push(outcome(Fate::NotHere, None));
            continue;
        }
        if let Some(open) = crate::cadlock::open_in(&from) {
            out.push(outcome(
                Fate::KeptOpen,
                Some(format!(
                    "{} is open in {} – close it there; Get latest then puts the server's \
                     version at the new place.",
                    m.filename, open.program
                )),
            ));
            continue;
        }
        if to.exists() {
            out.push(outcome(
                Fate::KeptTaken,
                Some(format!(
                    "{} is already at the new place on this computer – nothing was overwritten.",
                    step.to
                )),
            ));
            continue;
        }
        let renamed = to
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::rename(&from, &to));
        if let Err(e) = renamed {
            out.push(outcome(
                Fate::Failed,
                Some(format!("could not be moved: {e}")),
            ));
            continue;
        }
        state.files.remove(&layout::key_of(&step.from));
        state.insert(layout::Entry {
            path: step.to.clone(),
            ..entry
        });
        changed = true;
        remove_empty_dirs(root, &from, m.project_code.as_deref());
        out.push(outcome(Fate::Moved, None));
    }
    if changed {
        // the state on disk, read again under its lock, gets the new places
        // and loses the old ones
        let _ = store_moves(root, &out);
    }
    out
}

/// Writes the moved entries into `state.json` and removes their old keys.
fn store_moves(root: &Path, done: &[Outcome]) -> std::io::Result<()> {
    let moved: Vec<&Outcome> = done.iter().filter(|o| o.result == Fate::Moved).collect();
    layout::State::update(root, |state| {
        for o in &moved {
            if let Some(entry) = state.files.remove(&layout::key_of(&o.from)) {
                state.insert(layout::Entry {
                    path: o.to.clone(),
                    ..entry
                });
            }
        }
    })
}

/// Removes the folders above `file` that are empty now, up to (not
/// including) the group's folder and never the working folder itself.
fn remove_empty_dirs(root: &Path, file: &Path, group: Option<&str>) {
    let stop: PathBuf = match group.map(str::trim).filter(|g| !g.is_empty()) {
        Some(g) => root.join(layout::safe_name(g)),
        None => root.to_path_buf(),
    };
    let mut dir = file.parent().map(Path::to_path_buf);
    while let Some(d) = dir {
        if d == stop || d == root || !d.starts_with(&stop) {
            break;
        }
        // remove_dir only removes an empty folder
        if std::fs::remove_dir(&d).is_err() {
            break;
        }
        dir = d.parent().map(Path::to_path_buf);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &str, file_id: &str) -> layout::Entry {
        layout::Entry {
            path: path.to_string(),
            project: Some("ROVER".into()),
            item: "PRT-000001".into(),
            revision: "A".into(),
            file_id: file_id.into(),
            filename: path.rsplit('/').next().unwrap().to_string(),
            version: 1,
            sha256: "0".repeat(64),
            checked_out: false,
            size: 4,
            modified_ms: 0,
        }
    }

    fn moved(file_id: &str, name: &str, from: &str, to: &str) -> Moved {
        Moved {
            file_id: file_id.into(),
            project_code: Some("ROVER".into()),
            filename: name.into(),
            from: from.into(),
            to: to.into(),
        }
    }

    #[test]
    fn the_entry_is_found_by_its_file_id() {
        let mut state = State::default();
        state.insert(entry("ROVER/Somewhere/Plate.ipt", "f1"));
        let step = plan(&state, &moved("f1", "Plate.ipt", "Design", "Design/Brake"));
        assert_eq!(step.from, "ROVER/Somewhere/Plate.ipt", "where it really is");
        assert_eq!(step.to, "ROVER/Design/Brake/Plate.ipt");
        assert!(step.entry.is_some());
        let step = plan(&state, &moved("f2", "Other.ipt", "Design", "Top"));
        assert!(step.entry.is_none());
        assert_eq!(step.from, "ROVER/Design/Other.ipt");
    }

    #[test]
    fn a_copy_moves_with_its_entry_and_empty_folders_go() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("ROVER/Design/Old")).unwrap();
        std::fs::write(root.join("ROVER/Design/Old/Plate.ipt"), b"part").unwrap();
        let mut state = State::default();
        state.insert(entry("ROVER/Design/Old/Plate.ipt", "f1"));
        state.save(root).unwrap();

        let out = follow(root, &[moved("f1", "Plate.ipt", "Design/Old", "Brake")]);
        assert_eq!(out[0].result, Fate::Moved, "{out:?}");
        assert_eq!(
            std::fs::read(root.join("ROVER/Brake/Plate.ipt")).unwrap(),
            b"part"
        );
        assert!(
            !root.join("ROVER/Design/Old").exists(),
            "emptied folder removed"
        );
        assert!(!root.join("ROVER/Design").exists(), "and the one above");
        assert!(root.join("ROVER").exists(), "the group's folder stays");
        let state = State::load(root);
        assert!(state.get("ROVER/Design/Old/Plate.ipt").is_none());
        assert_eq!(state.get("ROVER/Brake/Plate.ipt").unwrap().file_id, "f1");
    }

    #[test]
    fn nothing_is_overwritten_and_a_missing_copy_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("ROVER/Design")).unwrap();
        std::fs::create_dir_all(root.join("ROVER/Brake")).unwrap();
        std::fs::write(root.join("ROVER/Design/Plate.ipt"), b"mine").unwrap();
        std::fs::write(root.join("ROVER/Brake/Plate.ipt"), b"other").unwrap();
        std::fs::write(root.join("ROVER/Design/keep.txt"), b"x").unwrap();
        let mut state = State::default();
        state.insert(entry("ROVER/Design/Plate.ipt", "f1"));
        state.insert(entry("ROVER/Design/Gone.ipt", "f2"));
        state.save(root).unwrap();

        let out = follow(
            root,
            &[
                moved("f1", "Plate.ipt", "Design", "Brake"),
                moved("f2", "Gone.ipt", "Design", "Brake"),
                moved("f3", "Never.ipt", "Design", "Brake"),
            ],
        );
        assert_eq!(out[0].result, Fate::KeptTaken);
        assert_eq!(
            std::fs::read(root.join("ROVER/Design/Plate.ipt")).unwrap(),
            b"mine"
        );
        assert_eq!(
            std::fs::read(root.join("ROVER/Brake/Plate.ipt")).unwrap(),
            b"other"
        );
        assert_eq!(out[1].result, Fate::NotHere);
        assert_eq!(out[2].result, Fate::NotHere);
        assert!(State::load(root).get("ROVER/Design/Plate.ipt").is_some());
    }
}
