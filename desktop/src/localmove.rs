//! Files of one's own check-out moved in the working folder by hand.
//!
//! *Move to…* refuses the files of a checked-out revision – also the user's
//! own (`services::moves` on the server): somebody working on the files has
//! them in a working folder, and a move on the server would leave the changed
//! copy behind at its old place. Whoever holds the check-out moves its files
//! **in the working folder** instead (in the file manager). This module
//! notices that: a file of the user's check-out (`checked_out` in
//! `.teamcraft/state.json`) that is no longer at its place, while exactly one
//! folder of the same project group holds an untracked file of that name,
//! was moved there.
//!
//! What follows from it (`workspace.rs`, `newfiles.rs`, `localchanges.rs`,
//! `cadlink.rs`):
//!
//! * the Workspace status lists the file as **`moved_locally`** at its new
//!   place (`moved_locally_from`: the place it left, which is still its place
//!   on the server);
//! * the check-in (and *Park*) moves the file on the server too – `PATCH
//!   /files/{id}` with the new folder, inside the check-out – and uploads the
//!   content only when it changed;
//! * *Get* leaves it alone: no second copy at the old place;
//! * *New on this computer* does not offer it as a new file.
//!
//! Only an unambiguous move counts: two missing files of one name in a group,
//! the name in two folders, a folder name the server would refuse, or a group
//! folder larger than the walk ([`MAX_WALK`]) leave everything as it was
//! (*missing*, *new*). Files without a project group are not looked for.
//! Nothing here writes.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::layout::{self, Entry, State};

/// Entries of one group folder the walk reads at most (the limit of *New on
/// this computer*); a larger group finds no moves.
pub const MAX_WALK: usize = crate::newfiles::MAX_ENTRIES;

/// A file of the user's check-out moved by hand inside its group folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalMove {
    /// The place it left: its entry's path – still its place on the server.
    pub from: String,
    /// Where it is now: the new folder and its name (a Creo iteration such
    /// as `bracket.prt.7` is found next to it, see `workspace::newest_local`).
    pub to: String,
    /// The folder it gets on the server, inside its group.
    pub folder: String,
    /// The files on disk that make it up (all Creo iterations), relative.
    pub on_disk: Vec<String>,
}

/// The last part of a relative path: the name on disk.
fn last(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

/// Whether the copy of `e` is at its place: the file, or a Creo iteration
/// of it.
pub fn at_place(root: &Path, e: &Entry) -> bool {
    let path = layout::join_rel(root, &e.path);
    if path.is_file() {
        return true;
    }
    let Some(dir) = path.parent() else {
        return false;
    };
    let wanted = layout::key_of(last(&e.path));
    std::fs::read_dir(dir)
        .map(|read| {
            read.flatten().any(|d| {
                let name = d.file_name().to_string_lossy().to_string();
                layout::key_of(layout::logical_name(&name).0) == wanted && d.path().is_file()
            })
        })
        .unwrap_or(false)
}

/// The group folder of an entry as on disk; `None` without a group.
fn group_dir(e: &Entry) -> Option<String> {
    let group = e
        .project
        .as_deref()
        .map(str::trim)
        .filter(|g| !g.is_empty())?;
    Some(layout::safe_name(group))
}

/// The server folder of the folder `dir_rel` below the group folder `group`.
fn folder_of(group: &str, dir_rel: &str) -> Option<String> {
    let rest = dir_rel.strip_prefix(group)?;
    let rest = rest.strip_prefix('/').unwrap_or(rest);
    layout::normalize_folder(rest).ok()
}

/// Untracked files per name: name → (their folders, their files).
type Found = HashMap<String, (Vec<String>, Vec<String>)>;

/// Where the untracked files named like `names` (keys of logical names) are
/// in the group folder `group`. `None` when the walk ran out of
/// [`MAX_WALK`] – nothing is claimed then.
fn walk(root: &Path, group: &str, names: &HashSet<String>, state: &State) -> Option<Found> {
    let mut out: Found = HashMap::new();
    let mut budget = MAX_WALK;
    let mut stack = vec![group.to_string()];
    while let Some(dir_rel) = stack.pop() {
        let Ok(read) = std::fs::read_dir(layout::join_rel(root, &dir_rel)) else {
            continue;
        };
        for entry in read.flatten() {
            budget = budget.checked_sub(1)?;
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let Ok(disk) = entry.file_name().into_string() else {
                continue;
            };
            let disk = layout::nfc(&disk);
            if kind.is_dir() {
                if !crate::newfiles::skipped_dir(&disk) {
                    stack.push(format!("{dir_rel}/{disk}"));
                }
                continue;
            }
            if !kind.is_file() || layout::is_ignored(&disk) {
                continue;
            }
            let logical = layout::logical_name(&disk).0;
            let name = layout::key_of(logical);
            // another tracked file of this name at this place
            if !names.contains(&name) || state.get(&format!("{dir_rel}/{logical}")).is_some() {
                continue;
            }
            let slot = out.entry(name).or_default();
            let here = layout::key_of(&dir_rel);
            if !slot.0.iter().any(|d| layout::key_of(d) == here) {
                slot.0.push(dir_rel.clone());
            }
            slot.1.push(format!("{dir_rel}/{disk}"));
        }
    }
    Some(out)
}

/// The moves of the entries `wanted` picks among the files of the user's
/// check-outs: [`layout::key_of`] of the entry's path → its move. Only the
/// group folders of the picked entries that are not at their place are
/// walked – usually none.
pub fn find(
    root: &Path,
    state: &State,
    wanted: impl Fn(&Entry) -> bool,
) -> HashMap<String, LocalMove> {
    // the missing files of my check-outs per (group, name) – all of them, so
    // that two missing files of one name are seen as ambiguous
    let mut missing: HashMap<(String, String), Vec<&Entry>> = HashMap::new();
    let mut groups: HashMap<String, String> = HashMap::new();
    for e in state.files.values().filter(|e| e.checked_out) {
        let Some(group) = group_dir(e) else {
            continue;
        };
        if at_place(root, e) {
            continue;
        }
        let group_key = layout::key_of(&group);
        missing
            .entry((group_key.clone(), layout::key_of(last(&e.path))))
            .or_default()
            .push(e);
        if wanted(e) {
            groups.insert(group_key, group);
        }
    }
    let mut out = HashMap::new();
    for (group_key, group) in groups {
        let names: HashSet<String> = missing
            .keys()
            .filter(|(g, _)| *g == group_key)
            .map(|(_, name)| name.clone())
            .collect();
        let Some(found) = walk(root, &group, &names, state) else {
            continue;
        };
        for name in names {
            let [e] = missing[&(group_key.clone(), name.clone())].as_slice() else {
                continue;
            };
            let Some((dirs, files)) = found.get(&name) else {
                continue;
            };
            let ([dir], true) = (dirs.as_slice(), wanted(e)) else {
                continue;
            };
            let Some(folder) = folder_of(&group, dir) else {
                continue;
            };
            out.insert(
                layout::key_of(&e.path),
                LocalMove {
                    from: e.path.clone(),
                    to: format!("{dir}/{}", last(&e.path)),
                    folder,
                    on_disk: files.clone(),
                },
            );
        }
    }
    out
}

/// The keys ([`layout::key_of`]) of every file on disk that makes up one of
/// `moves` – the files *New on this computer* does not offer.
pub fn keys_on_disk(moves: &HashMap<String, LocalMove>) -> HashSet<String> {
    moves
        .values()
        .flat_map(|m| m.on_disk.iter().map(|rel| layout::key_of(rel)))
        .collect()
}

/// The tracked entry whose file was moved by hand to `rel` (a relative path
/// of the working folder, `/` separated), if any: what the CAD link uses for
/// a document opened at its new place. Cheap when nothing is missing – the
/// group folder is walked only when a file of the user's check-outs with
/// this name is not at its place.
pub fn moved_here(root: &Path, state: &State, rel: &str) -> Option<Entry> {
    let name = layout::key_of(layout::logical_name(last(rel)).0);
    let candidates: Vec<String> = state
        .files
        .values()
        .filter(|e| {
            e.checked_out
                && group_dir(e).is_some()
                && layout::key_of(last(&e.path)) == name
                && !at_place(root, e)
        })
        .map(|e| layout::key_of(&e.path))
        .collect();
    if candidates.is_empty() {
        return None;
    }
    let here = layout::key_of(rel);
    let moves = find(root, state, |e| {
        candidates.contains(&layout::key_of(&e.path))
    });
    let (key, _) = moves
        .iter()
        .find(|(_, m)| m.on_disk.iter().any(|d| layout::key_of(d) == here))?;
    state.files.get(key).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &str, checked_out: bool) -> Entry {
        Entry {
            path: path.into(),
            project: Some("ROVER".into()),
            item: "PRT-000001".into(),
            revision: "A".into(),
            file_id: format!("id-{path}"),
            filename: last(path).into(),
            version: 1,
            sha256: "0".repeat(64),
            checked_out,
            size: 4,
            modified_ms: 0,
        }
    }

    fn put(root: &Path, rel: &str) {
        let path = layout::join_rel(root, rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"data").unwrap();
    }

    fn state(entries: &[Entry]) -> State {
        let mut s = State::default();
        for e in entries {
            s.insert(e.clone());
        }
        s
    }

    #[test]
    fn a_checked_out_file_moved_by_hand_is_found_at_its_new_place() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        put(root, "ROVER/frame/Bracket.ipt");
        put(root, "ROVER/chassis/Plate.ipt");
        let s = state(&[
            entry("ROVER/chassis/Bracket.ipt", true),
            entry("ROVER/chassis/Plate.ipt", true),
        ]);
        let moves = find(root, &s, |_| true);
        assert_eq!(moves.len(), 1, "{moves:?}");
        let m = &moves[&layout::key_of("ROVER/chassis/Bracket.ipt")];
        assert_eq!(m.from, "ROVER/chassis/Bracket.ipt");
        assert_eq!(m.to, "ROVER/frame/Bracket.ipt");
        assert_eq!(m.folder, "frame");
        assert_eq!(m.on_disk, vec!["ROVER/frame/Bracket.ipt".to_string()]);
        assert!(keys_on_disk(&moves).contains("rover/frame/bracket.ipt"));
        // to the top of the group
        let dir = tempfile::tempdir().unwrap();
        put(dir.path(), "ROVER/Bracket.ipt");
        let moves = find(dir.path(), &s, |_| true);
        assert_eq!(moves.values().next().unwrap().folder, "");
    }

    #[test]
    fn only_files_of_my_check_out_and_only_unambiguous_moves_count() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        put(root, "ROVER/frame/Bracket.ipt");
        // not checked out by me: missing stays missing
        assert!(find(
            root,
            &state(&[entry("ROVER/chassis/Bracket.ipt", false)]),
            |_| true
        )
        .is_empty());
        // the name in two folders
        put(root, "ROVER/other/Bracket.ipt");
        let s = state(&[entry("ROVER/chassis/Bracket.ipt", true)]);
        assert!(find(root, &s, |_| true).is_empty());
        // two missing files of one name
        let dir = tempfile::tempdir().unwrap();
        put(dir.path(), "ROVER/frame/Bracket.ipt");
        let two = state(&[
            entry("ROVER/chassis/Bracket.ipt", true),
            entry("ROVER/old/Bracket.ipt", true),
        ]);
        assert!(find(dir.path(), &two, |_| true).is_empty());
        // a file of that name that TeamCraft tracks is no candidate
        let dir = tempfile::tempdir().unwrap();
        put(dir.path(), "ROVER/frame/Bracket.ipt");
        let tracked = state(&[
            entry("ROVER/chassis/Bracket.ipt", true),
            Entry {
                item: "PRT-000002".into(),
                ..entry("ROVER/frame/Bracket.ipt", false)
            },
        ]);
        assert!(find(dir.path(), &tracked, |_| true).is_empty());
        // another group's folder is not looked at
        let dir = tempfile::tempdir().unwrap();
        put(dir.path(), "MARS/Bracket.ipt");
        assert!(find(dir.path(), &s, |_| true).is_empty());
    }

    #[test]
    fn creo_iterations_move_as_one_file_and_hidden_folders_are_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        put(root, "ROVER/frame/bracket.prt.3");
        put(root, "ROVER/frame/bracket.prt.4");
        put(root, "ROVER/.teamcraft/recovered/bracket.prt");
        let s = state(&[entry("ROVER/chassis/bracket.prt", true)]);
        let moves = find(root, &s, |_| true);
        let m = moves.values().next().expect("found");
        assert_eq!(m.to, "ROVER/frame/bracket.prt");
        assert_eq!(m.on_disk.len(), 2);
        // an iteration at the old place: still there, not moved
        put(root, "ROVER/chassis/bracket.prt.5");
        assert!(find(root, &s, |_| true).is_empty());
    }

    #[test]
    fn wanted_limits_the_walk_but_not_the_ambiguity() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        put(root, "ROVER/frame/Bracket.ipt");
        let mut other = entry("ROVER/old/Bracket.ipt", true);
        other.item = "PRT-000009".into();
        let s = state(&[entry("ROVER/chassis/Bracket.ipt", true), other]);
        // only PRT-000001 is asked about – the other missing Bracket.ipt
        // still makes the name ambiguous
        assert!(find(root, &s, |e| e.item == "PRT-000001").is_empty());
        let alone = state(&[entry("ROVER/chassis/Bracket.ipt", true)]);
        assert!(find(root, &alone, |e| e.item == "PRT-000009").is_empty());
        assert_eq!(find(root, &alone, |e| e.item == "PRT-000001").len(), 1);
    }

    // such a folder cannot be made on Windows at all
    #[cfg(not(windows))]
    #[test]
    fn a_folder_the_server_would_refuse_is_no_move() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        put(root, "ROVER/bad|name/Bracket.ipt");
        let s = state(&[entry("ROVER/chassis/Bracket.ipt", true)]);
        assert!(find(root, &s, |_| true).is_empty());
    }
    #[test]
    fn a_document_at_the_new_place_is_the_moved_entry() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        put(root, "ROVER/frame/Bracket.ipt");
        put(root, "ROVER/frame/Loose.ipt");
        let s = state(&[entry("ROVER/chassis/Bracket.ipt", true)]);
        let e = moved_here(root, &s, "ROVER/frame/bracket.ipt").expect("moved");
        assert_eq!(e.path, "ROVER/chassis/Bracket.ipt");
        // another untracked file, or one nobody misses, is no move
        assert_eq!(moved_here(root, &s, "ROVER/frame/Loose.ipt"), None);
        put(root, "ROVER/chassis/Bracket.ipt");
        assert_eq!(moved_here(root, &s, "ROVER/frame/Bracket.ipt"), None);
    }
}
