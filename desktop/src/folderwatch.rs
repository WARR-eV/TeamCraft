//! Watching the working folder in the background: a cheap **stamp** of the
//! tracked files, taken every few seconds by the user interface
//! (`ui/js/background-scan.js`), so *Local changes* and *New on this
//! computer* are scanned again as soon as something changed – also while the
//! app is in the background – and not only when the worklist opens.
//!
//! The stamp reads metadata only, never a file's content and never the
//! server: per tracked file of `.teamcraft/state.json` its existence, size,
//! modification time and read-only flag, and the modification time of every
//! folder that holds tracked files (a new, renamed or deleted file in such a
//! folder changes it – Inventor's *Save All* renames the old file into
//! `OldVersions` and writes a new one). At most [`MAX_ENTRIES`] files.
//!
//! It also names the tracked files that are **loose**: not checked out by
//! the user, writable again and changed in size or time – a CAD program
//! saved them without a check-out. The interface tells the user about new
//! ones right away (*Discard my changes* puts them back, #559).
//!
//! No operating-system file watcher: the crates for that are not under a
//! licence of the project's allow list, and network shares and the folders
//! of virtual machines often send no events. A periodic full scan (every few
//! minutes, in the interface) catches what the stamp cannot see, such as a
//! new file in a folder without tracked files.

use std::{collections::BTreeSet, path::Path, time::UNIX_EPOCH};

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::layout::{self, State};

/// Tracked files one stamp looks at most (the limit of the local scans).
pub const MAX_ENTRIES: usize = crate::newfiles::MAX_ENTRIES;
/// Loose files one stamp names at most.
pub const MAX_LOOSE: usize = 500;

/// The answer of `working_folder_stamp`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct FolderStamp {
    /// Changes whenever a tracked file or a folder holding tracked files
    /// changes; empty without a working folder.
    pub stamp: String,
    /// Tracked files looked at.
    pub tracked: usize,
    /// Tracked files changed although not checked out (`path`, at most
    /// [`MAX_LOOSE`]).
    pub loose: Vec<String>,
    /// The state held more than [`MAX_ENTRIES`] files.
    pub truncated: bool,
}

fn ms(t: std::io::Result<std::time::SystemTime>) -> u64 {
    t.ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// The stamp of the working folder `root` (see the module documentation).
pub fn stamp_workspace(root: &Path) -> FolderStamp {
    if !root.is_dir() {
        return FolderStamp::default();
    }
    stamp(root, &State::load(root), MAX_ENTRIES)
}

/// The stamp of the tracked files of `state` below `root`, at most `max`.
pub(crate) fn stamp(root: &Path, state: &State, max: usize) -> FolderStamp {
    let mut out = FolderStamp::default();
    let mut hasher = Sha256::new();
    let mut dirs = BTreeSet::new();
    for (key, e) in &state.files {
        if out.tracked >= max {
            out.truncated = true;
            break;
        }
        out.tracked += 1;
        let path = layout::join_rel(root, &e.path);
        hasher.update(key.as_bytes());
        match std::fs::metadata(&path) {
            Ok(meta) if meta.is_file() => {
                let (size, mtime) = (meta.len(), ms(meta.modified()));
                let writable = !meta.permissions().readonly();
                hasher.update(size.to_le_bytes());
                hasher.update(mtime.to_le_bytes());
                hasher.update([u8::from(writable)]);
                let changed = (e.size != 0 && size != e.size)
                    || (e.modified_ms != 0 && mtime != e.modified_ms);
                if !e.checked_out && writable && changed && out.loose.len() < MAX_LOOSE {
                    out.loose.push(e.path.clone());
                }
            }
            _ => hasher.update(b"-"),
        }
        if let Some(dir) = path.parent() {
            dirs.insert(dir.to_path_buf());
        }
    }
    for dir in &dirs {
        hasher.update(dir.to_string_lossy().as_bytes());
        hasher.update(ms(std::fs::metadata(dir).and_then(|m| m.modified())).to_le_bytes());
    }
    out.stamp = hex::encode(&hasher.finalize()[..16]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace;

    fn entry(rel: &str, size: u64, mtime: u64, checked_out: bool) -> layout::Entry {
        layout::Entry {
            path: rel.to_string(),
            project: Some("G".into()),
            item: "PRT-1".into(),
            revision: "A".into(),
            file_id: "f".into(),
            filename: rel.rsplit('/').next().unwrap().to_string(),
            version: 1,
            sha256: "x".into(),
            checked_out,
            size,
            modified_ms: mtime,
        }
    }

    /// A working folder with two tracked files as a Get leaves them: the
    /// state holds their size and time, the files are read-only.
    fn folder() -> (tempfile::TempDir, State) {
        let ws = tempfile::tempdir().unwrap();
        let mut state = State::default();
        for (rel, checked_out) in [("G/a/Bolt.ipt", false), ("G/a/Plate.ipt", true)] {
            let p = layout::join_rel(ws.path(), rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, b"content").unwrap();
            let meta = std::fs::metadata(&p).unwrap();
            state.insert(entry(rel, meta.len(), ms(meta.modified()), checked_out));
            if !checked_out {
                workspace::set_read_only(&p, true).unwrap();
            }
        }
        (ws, state)
    }

    #[test]
    fn the_stamp_is_stable_until_something_changes() {
        let (ws, state) = folder();
        let a = stamp(ws.path(), &state, MAX_ENTRIES);
        assert_eq!(a.tracked, 2);
        assert!(a.loose.is_empty());
        assert_eq!(
            a,
            stamp(ws.path(), &state, MAX_ENTRIES),
            "nothing changed: the same stamp"
        );
        // a new file next to tracked ones changes the folder's time
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(ws.path().join("G/a/new.step"), b"x").unwrap();
        let b = stamp(ws.path(), &state, MAX_ENTRIES);
        assert_ne!(a.stamp, b.stamp);
        assert!(b.loose.is_empty(), "a new file is not a loose tracked file");
    }

    #[test]
    fn a_save_without_check_out_is_loose_a_checked_out_one_is_not() {
        let (ws, state) = folder();
        let before = stamp(ws.path(), &state, MAX_ENTRIES);
        // what Inventor's Save All does: the read-only file is renamed away
        // and a new, writable one written in its place
        let bolt = layout::join_rel(ws.path(), "G/a/Bolt.ipt");
        std::fs::create_dir_all(ws.path().join("G/a/OldVersions")).unwrap();
        std::fs::rename(&bolt, ws.path().join("G/a/OldVersions/Bolt.0001.ipt")).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&bolt, b"saved again").unwrap();
        // the checked-out file is saved too: a change, not a loose file
        std::fs::write(layout::join_rel(ws.path(), "G/a/Plate.ipt"), b"edited!").unwrap();
        let after = stamp(ws.path(), &state, MAX_ENTRIES);
        assert_ne!(before.stamp, after.stamp);
        assert_eq!(after.loose, vec!["G/a/Bolt.ipt".to_string()]);
        assert!(!workspace::is_read_only(&bolt));
    }

    #[test]
    fn missing_files_and_limits() {
        let (ws, state) = folder();
        let a = stamp(ws.path(), &state, MAX_ENTRIES);
        let bolt = layout::join_rel(ws.path(), "G/a/Bolt.ipt");
        workspace::set_read_only(&bolt, false).unwrap();
        std::fs::remove_file(&bolt).unwrap();
        let b = stamp(ws.path(), &state, MAX_ENTRIES);
        assert_ne!(a.stamp, b.stamp, "a deleted file changes the stamp");
        assert!(b.loose.is_empty(), "a missing file is not loose");
        let c = stamp(ws.path(), &state, 1);
        assert!(c.truncated && c.tracked == 1);
        assert_eq!(
            stamp_workspace(&ws.path().join("nope")),
            FolderStamp::default()
        );
    }
}
