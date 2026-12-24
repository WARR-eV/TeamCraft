//! Archived items still on this computer (the CAD archive): a manager of a
//! project group moved an item to the archive, but its files are still in
//! the working folder. Get no longer copies archived items, and nothing is
//! deleted without the user – the worklist section *Archived, still on this
//! computer* lists them and offers *Delete locally*, and a prompt asks for it
//! every few hours while some are left (ui/js/archive.js, #652).
//!
//! * [`scan`]: the distinct items `.teamcraft/state.json` tracks (at most
//!   [`MAX_ITEMS`]) are looked up on the server (`POST /archive/lookup`);
//!   for every archived one the tracked files are compared with the disk –
//!   *unchanged*, *modified*, *missing* or *unknown* (not hashed: beyond
//!   [`MAX_HASH_BYTES`] per scan). The scan writes nothing. A server without
//!   the archive (older than this app) answers 404: `supported` is false.
//! * [`delete`]: asks the server **again** which of the chosen items are
//!   archived (a manager may have restored one meanwhile – its files stay),
//!   then per tracked file of those items: an unchanged file is deleted; a
//!   changed one (also a file the user still had writable, or one whose base
//!   is not known) is **never deleted** – it is moved to
//!   `.teamcraft/recovered/<date>/<path>` when the user ticked *also the
//!   changed files*, else kept and reported. The state entries of the files
//!   that are gone are removed ([`layout::State::forget`]), and folders left
//!   empty are removed up to the group folder. A file another program holds
//!   open (Windows) is reported, not forced.

use std::{collections::BTreeMap, path::Path, time::UNIX_EPOCH};

use reqwest::Method;
use serde::Serialize;
use serde_json::{json, Value};

use crate::{
    api::{Api, ApiError},
    discard::{recovered_rel, RECOVERED_DIR},
    layout::{self, Entry, State},
    workspace,
};

/// Items looked up at most per scan (the server's limit of `/archive/lookup`).
pub const MAX_ITEMS: usize = 5000;
/// Bytes the scan hashes at most (files with the same size but a new
/// modification time); beyond it a file is *unknown*. [`delete`] always
/// hashes before it deletes.
pub const MAX_HASH_BYTES: u64 = 256 * 1024 * 1024;

/// One tracked file of an archived item.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LocalFile {
    /// Workspace-relative path with `/`.
    pub path: String,
    pub revision: String,
    /// `unchanged`, `modified`, `missing` or `unknown` (not compared).
    pub state: String,
    /// The working folder still marks it as checked out by the user
    /// (writable) – the lock itself is gone, an archived item has none.
    pub checked_out: bool,
    pub size: u64,
}

/// An archived item with files in the working folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ArchivedLocal {
    pub item: String,
    pub project: Option<String>,
    pub archived_at: Option<String>,
    pub archived_by_name: Option<String>,
    /// Items that are not archived and still use it (a structure Get still
    /// copies it for them): the worklist lists it but does not suggest
    /// *Delete locally*.
    pub used_in: i64,
    pub files: Vec<LocalFile>,
}

/// One archived item of a `/archive/lookup` answer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ArchivedRef {
    pub number: String,
    pub project: Option<String>,
    pub archived_at: Option<String>,
    pub archived_by_name: Option<String>,
    /// Items that are not archived and still use it (0 when the server
    /// does not say).
    pub used_in: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ArchivedScan {
    /// The server knows the archive (false: older server, nothing to show).
    pub supported: bool,
    pub items: Vec<ArchivedLocal>,
    /// Items the working folder tracks; `truncated` when more than
    /// [`MAX_ITEMS`] (only the first were looked up).
    pub tracked: usize,
    pub truncated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Kept {
    pub path: String,
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Deleted {
    /// Deleted files (unchanged copies of the server version).
    pub deleted: Vec<String>,
    /// Changed files moved aside: `(path, where it went)`.
    pub moved: Vec<(String, String)>,
    /// Files of the item that were already gone (only their record removed).
    pub forgotten: Vec<String>,
    /// Files left in place, with the reason.
    pub kept: Vec<Kept>,
    /// Items that are not (or no longer) archived – nothing of them touched.
    pub not_archived: Vec<String>,
    /// `.teamcraft/recovered/<date>` when anything was moved there.
    pub recovered_dir: Option<String>,
    /// The sentence for the user ([`summary`]).
    pub summary: String,
}

/// The distinct items the state tracks, sorted, at most `limit`; and how
/// many there are in all.
pub fn tracked_items(state: &State, limit: usize) -> (Vec<String>, usize) {
    let mut seen: BTreeMap<String, String> = BTreeMap::new();
    for e in state.files.values() {
        if e.item.trim().is_empty() {
            continue;
        }
        seen.entry(e.item.to_lowercase())
            .or_insert_with(|| e.item.clone());
    }
    let total = seen.len();
    (seen.into_values().take(limit).collect(), total)
}

/// The archived items of a `/archive/lookup` answer; a row without a number
/// is skipped.
pub fn parse_lookup(v: &Value) -> Vec<ArchivedRef> {
    let text = |r: &Value, k: &str| r.get(k).and_then(Value::as_str).map(str::to_string);
    v.get("archived")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|r| {
                    Some(ArchivedRef {
                        number: text(r, "number")?,
                        project: text(r, "project_code"),
                        archived_at: text(r, "archived_at"),
                        archived_by_name: text(r, "archived_by_name"),
                        used_in: r.get("used_in").and_then(Value::as_i64).unwrap_or(0),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The tracked entries of an item, by path.
fn entries_of<'a>(state: &'a State, item: &str) -> Vec<&'a Entry> {
    let mut list: Vec<&Entry> = state
        .files
        .values()
        .filter(|e| e.item.eq_ignore_ascii_case(item))
        .collect();
    list.sort_by(|a, b| a.path.cmp(&b.path));
    list
}

fn modified_ms(meta: &std::fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// What a tracked file is on disk: `missing`, `unchanged`, `modified` or –
/// when it would have to be hashed beyond `budget` – `unknown`. An unchanged
/// size and modification time is trusted (as the Workspace status does).
async fn file_state(root: &Path, e: &Entry, budget: &mut u64) -> (String, u64) {
    let path = layout::join_rel(root, &e.path);
    let Ok(meta) = tokio::fs::metadata(&path).await else {
        return ("missing".into(), 0);
    };
    if !meta.is_file() {
        return ("missing".into(), 0);
    }
    let size = meta.len();
    if e.sha256.is_empty() {
        return ("unknown".into(), size);
    }
    if e.size != 0 && e.size != size {
        return ("modified".into(), size);
    }
    let modified = modified_ms(&meta);
    if e.size == size && e.modified_ms == modified && modified != 0 {
        return ("unchanged".into(), size);
    }
    if size > *budget {
        return ("unknown".into(), size);
    }
    *budget -= size;
    match workspace::sha256_of(&path).await {
        Ok(sha) if sha == e.sha256 => ("unchanged".into(), size),
        Ok(_) => ("modified".into(), size),
        Err(_) => ("unknown".into(), size),
    }
}

/// Asks the server which of `items` are archived. `None`: the server has no
/// archive (404 – older than this app).
async fn lookup(api: &Api, items: &[String]) -> Result<Option<Vec<ArchivedRef>>, ApiError> {
    if items.is_empty() {
        return Ok(Some(Vec::new()));
    }
    match api
        .json(
            Method::POST,
            "/archive/lookup",
            Some(&json!({ "numbers": items })),
        )
        .await
    {
        Ok(v) => Ok(Some(parse_lookup(&v))),
        Err(e) if e.status == 404 => Ok(None),
        Err(e) => Err(e),
    }
}

/// The archived items with files in the working folder (writes nothing).
pub async fn scan(api: &Api, root: &Path) -> Result<ArchivedScan, ApiError> {
    let state = State::load(root);
    let (items, tracked) = tracked_items(&state, MAX_ITEMS);
    let Some(archived) = lookup(api, &items).await? else {
        return Ok(ArchivedScan {
            supported: false,
            tracked,
            ..ArchivedScan::default()
        });
    };
    Ok(ArchivedScan {
        supported: true,
        items: compare(root, &state, archived).await,
        tracked,
        truncated: tracked > items.len(),
    })
}

/// The tracked files of the archived items compared with the disk; items
/// without any tracked file are left out.
pub async fn compare(root: &Path, state: &State, archived: Vec<ArchivedRef>) -> Vec<ArchivedLocal> {
    let mut budget = MAX_HASH_BYTES;
    let mut out = Vec::new();
    for a in archived {
        let mut files = Vec::new();
        for e in entries_of(state, &a.number) {
            let (st, size) = file_state(root, e, &mut budget).await;
            files.push(LocalFile {
                path: e.path.clone(),
                revision: e.revision.clone(),
                state: st,
                checked_out: e.checked_out,
                size,
            });
        }
        if files.is_empty() {
            continue;
        }
        out.push(ArchivedLocal {
            item: a.number,
            project: a.project,
            archived_at: a.archived_at,
            archived_by_name: a.archived_by_name,
            used_in: a.used_in,
            files,
        });
    }
    out
}

/// Removes the folders that `rel`'s removal left empty, up to (not
/// including) the first level – the group folder – and never the state folder.
pub fn remove_empty_parents(root: &Path, rel: &str) {
    let parts: Vec<&str> = rel.split('/').filter(|p| !p.is_empty()).collect();
    // parts[..n] is a folder; stop above the group folder (n == 1)
    for n in (2..parts.len()).rev() {
        if parts[0] == layout::STATE_DIR {
            return;
        }
        let dir = layout::join_rel(root, &parts[..n].join("/"));
        if std::fs::remove_dir(&dir).is_err() {
            return; // not empty (or gone): the folders above are not empty either
        }
    }
}

/// [`delete`] after the server named the archived items: `archived` are the
/// item numbers the server confirmed (compared ignoring case).
pub async fn delete_confirmed(
    root: &Path,
    items: &[String],
    archived: &[String],
    include_modified: bool,
) -> Result<Deleted, ApiError> {
    let state = State::load(root);
    let mut out = Deleted::default();
    let date: String = workspace::now_utc().chars().take(10).collect();
    let dir_rel = format!("{}/{RECOVERED_DIR}/{date}", layout::STATE_DIR);
    let mut gone: Vec<String> = Vec::new();
    let mut removed_rels: Vec<String> = Vec::new();
    for item in items {
        if !archived.iter().any(|a| a.eq_ignore_ascii_case(item)) {
            out.not_archived.push(item.clone());
            continue;
        }
        for e in entries_of(&state, item) {
            let path = layout::join_rel(root, &e.path);
            let Ok(meta) = tokio::fs::metadata(&path).await else {
                out.forgotten.push(e.path.clone());
                gone.push(e.path.clone());
                continue;
            };
            if !meta.is_file() {
                out.kept.push(Kept {
                    path: e.path.clone(),
                    reason: "not a file".into(),
                });
                continue;
            }
            let unchanged = !e.sha256.is_empty()
                && workspace::sha256_of(&path).await.ok().as_deref() == Some(e.sha256.as_str());
            if unchanged {
                // a read-only file cannot be deleted on Windows
                let _ = workspace::set_read_only(&path, false);
                match tokio::fs::remove_file(&path).await {
                    Ok(()) => {
                        out.deleted.push(e.path.clone());
                        gone.push(e.path.clone());
                        removed_rels.push(e.path.clone());
                    }
                    Err(err) => {
                        let _ = workspace::set_read_only(
                            &path,
                            layout::read_only_wanted(e.checked_out),
                        );
                        out.kept.push(Kept {
                            path: e.path.clone(),
                            reason: format!(
                                "could not be deleted – is it open in a CAD program? ({err})"
                            ),
                        });
                    }
                }
                continue;
            }
            let why = if e.sha256.is_empty() {
                "the version it came from is not known"
            } else {
                "changed on this computer"
            };
            if !include_modified {
                out.kept.push(Kept {
                    path: e.path.clone(),
                    reason: format!("{why} – kept"),
                });
                continue;
            }
            let recovered =
                recovered_rel(&dir_rel, &e.path, |c| layout::join_rel(root, c).exists());
            let target = layout::join_rel(root, &recovered);
            if let Some(parent) = target.parent() {
                tokio::fs::create_dir_all(parent).await?;
            }
            match tokio::fs::rename(&path, &target).await {
                Ok(()) => {
                    out.moved.push((e.path.clone(), recovered));
                    out.recovered_dir = Some(dir_rel.clone());
                    gone.push(e.path.clone());
                    removed_rels.push(e.path.clone());
                }
                Err(err) => out.kept.push(Kept {
                    path: e.path.clone(),
                    reason: format!(
                        "{why}; could not be moved aside – is it open in a CAD program? ({err})"
                    ),
                }),
            }
        }
    }
    State::forget(root, &gone).map_err(|e| ApiError::local(format!("Workspace state: {e}")))?;
    for rel in &removed_rels {
        remove_empty_parents(root, rel);
    }
    out.summary = summary(&out);
    Ok(out)
}

/// Deletes the local files of the archived `items` (see the module
/// documentation): the server is asked first which of them are archived.
pub async fn delete(
    api: &Api,
    root: &Path,
    items: &[String],
    include_modified: bool,
) -> Result<Deleted, ApiError> {
    if items.len() > MAX_ITEMS {
        return Err(ApiError::local(format!(
            "At most {MAX_ITEMS} items at once."
        )));
    }
    let Some(archived) = lookup(api, items).await? else {
        return Err(ApiError::local(
            "This server has no archive (it is older than this app) – nothing was deleted.",
        ));
    };
    let confirmed: Vec<String> = archived.into_iter().map(|a| a.number).collect();
    delete_confirmed(root, items, &confirmed, include_modified).await
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// The sentence the app shows after *Delete locally*.
pub fn summary(d: &Deleted) -> String {
    let mut parts = Vec::new();
    if !d.deleted.is_empty() {
        parts.push(format!(
            "{} deleted",
            plural(d.deleted.len(), "file", "files")
        ));
    }
    if !d.moved.is_empty() {
        parts.push(format!(
            "{} moved aside",
            plural(d.moved.len(), "changed file", "changed files")
        ));
    }
    if !d.forgotten.is_empty() {
        parts.push(format!(
            "{} already gone",
            plural(d.forgotten.len(), "file was", "files were")
        ));
    }
    if !d.kept.is_empty() {
        parts.push(format!("{} kept", plural(d.kept.len(), "file", "files")));
    }
    if !d.not_archived.is_empty() {
        parts.push(format!(
            "{} no longer archived – left alone",
            d.not_archived.join(", ")
        ));
    }
    let mut out = if parts.is_empty() {
        "Nothing to delete".to_string()
    } else {
        parts.join("; ")
    };
    if let Some(dir) = &d.recovered_dir {
        out.push_str(&format!(". Your changed files are in {dir}"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::path::PathBuf;

    fn sha(bytes: &[u8]) -> String {
        hex::encode(Sha256::digest(bytes))
    }

    fn path_of(root: &Path, rel: &str) -> PathBuf {
        layout::join_rel(root, rel)
    }

    fn entry(rel: &str, item: &str, content: &[u8], checked_out: bool) -> Entry {
        Entry {
            path: rel.to_string(),
            project: Some("ROVER".into()),
            item: item.into(),
            revision: "A".into(),
            file_id: format!("f-{rel}"),
            filename: rel.rsplit('/').next().unwrap().to_string(),
            version: 1,
            sha256: sha(content),
            checked_out,
            size: content.len() as u64,
            modified_ms: 0,
        }
    }

    /// A tracked file: (rel, item, base content, local content or None for
    /// a missing file, checked out).
    type FileSpec<'a> = (&'a str, &'a str, &'a [u8], Option<&'a [u8]>, bool);

    /// A working folder with `files`.
    fn workspace(files: &[FileSpec<'_>]) -> tempfile::TempDir {
        let ws = tempfile::tempdir().unwrap();
        let mut entries = Vec::new();
        for (rel, item, base, local, checked_out) in files {
            if let Some(local) = local {
                let p = path_of(ws.path(), rel);
                std::fs::create_dir_all(p.parent().unwrap()).unwrap();
                std::fs::write(&p, local).unwrap();
                if !checked_out {
                    workspace::set_read_only(&p, true).unwrap();
                }
            }
            entries.push(entry(rel, item, base, *checked_out));
        }
        State::store(ws.path(), entries).unwrap();
        ws
    }

    #[test]
    fn tracked_items_are_distinct_sorted_and_capped() {
        let mut state = State::default();
        for (rel, item) in [
            ("ROVER/a.ipt", "PRT-2"),
            ("ROVER/b.ipt", "PRT-1"),
            ("ROVER/c.ipt", "prt-1"),
            ("ROVER/d.ipt", "ASM-1"),
        ] {
            state.insert(entry(rel, item, b"x", false));
        }
        let (items, total) = tracked_items(&state, 10);
        assert_eq!(total, 3, "PRT-1 and prt-1 are one item");
        assert_eq!(items, vec!["ASM-1", "PRT-1", "PRT-2"]);
        let (items, total) = tracked_items(&state, 2);
        assert_eq!((items.len(), total), (2, 3));
    }

    #[test]
    fn the_lookup_answer_is_read_leniently() {
        let v = json!({ "archived": [
            { "number": "PRT-1", "project_code": "ROVER", "archived_at": "2026-12-01T10:00:00Z", "archived_by_name": "Erika", "used_in": 2 },
            { "project_code": "X" },
            { "number": "PRT-2", "project_code": null }
        ] });
        let list = parse_lookup(&v);
        assert_eq!(list.len(), 2, "a row without a number is skipped");
        assert_eq!(list[0].number, "PRT-1");
        assert_eq!(list[0].used_in, 2);
        assert_eq!(list[1].project, None);
        assert_eq!(list[1].used_in, 0, "an older server sends no count");
        assert!(parse_lookup(&json!({})).is_empty());
    }

    #[tokio::test]
    async fn compare_tells_unchanged_modified_and_missing() {
        let ws = workspace(&[
            (
                "ROVER/bracket/Bracket.ipt",
                "PRT-1",
                b"base",
                Some(b"base"),
                false,
            ),
            (
                "ROVER/bracket/Bracket.idw",
                "PRT-1",
                b"base",
                Some(b"changed!"),
                false,
            ),
            ("ROVER/bracket/Bracket.stp", "PRT-1", b"base", None, false),
            ("ROVER/other/Other.ipt", "PRT-2", b"o", Some(b"o"), false),
        ]);
        let state = State::load(ws.path());
        let found = compare(
            ws.path(),
            &state,
            vec![
                ArchivedRef {
                    number: "PRT-1".into(),
                    project: Some("ROVER".into()),
                    used_in: 1,
                    ..ArchivedRef::default()
                },
                ArchivedRef {
                    number: "PRT-9".into(),
                    ..ArchivedRef::default()
                },
            ],
        )
        .await;
        assert_eq!(found.len(), 1, "an item without tracked files is left out");
        assert_eq!(found[0].used_in, 1, "the server's count is passed on");
        let states: Vec<(&str, &str)> = found[0]
            .files
            .iter()
            .map(|f| (f.path.as_str(), f.state.as_str()))
            .collect();
        assert_eq!(
            states,
            vec![
                ("ROVER/bracket/Bracket.idw", "modified"),
                ("ROVER/bracket/Bracket.ipt", "unchanged"),
                ("ROVER/bracket/Bracket.stp", "missing"),
            ]
        );
    }

    #[tokio::test]
    async fn delete_removes_unchanged_files_and_keeps_changed_ones() {
        let ws = workspace(&[
            (
                "ROVER/bracket/Bracket.ipt",
                "PRT-1",
                b"base",
                Some(b"base"),
                false,
            ),
            (
                "ROVER/bracket/Bracket.idw",
                "PRT-1",
                b"base",
                Some(b"changed!"),
                true,
            ),
            ("ROVER/bracket/Bracket.stp", "PRT-1", b"base", None, false),
            ("ROVER/other/Other.ipt", "PRT-2", b"o", Some(b"o"), false),
        ]);
        let root = ws.path();
        let d = delete_confirmed(root, &["PRT-1".into()], &["prt-1".into()], false)
            .await
            .unwrap();
        assert_eq!(d.deleted, vec!["ROVER/bracket/Bracket.ipt"]);
        assert_eq!(d.forgotten, vec!["ROVER/bracket/Bracket.stp"]);
        assert_eq!(d.kept.len(), 1);
        assert!(d.kept[0].reason.contains("changed on this computer"));
        assert!(d.moved.is_empty() && d.recovered_dir.is_none());
        assert!(!path_of(root, "ROVER/bracket/Bracket.ipt").exists());
        assert_eq!(
            std::fs::read(path_of(root, "ROVER/bracket/Bracket.idw")).unwrap(),
            b"changed!",
            "a changed file is never deleted"
        );
        let state = State::load(root);
        assert!(state.get("ROVER/bracket/Bracket.ipt").is_none());
        assert!(state.get("ROVER/bracket/Bracket.stp").is_none());
        assert!(
            state.get("ROVER/bracket/Bracket.idw").is_some(),
            "the kept file stays tracked"
        );
        assert!(
            state.get("ROVER/other/Other.ipt").is_some(),
            "other items untouched"
        );
        assert!(path_of(root, "ROVER/other/Other.ipt").exists());
        assert!(d.summary.contains("1 file deleted") && d.summary.contains("1 file kept"));
    }

    #[tokio::test]
    async fn changed_files_move_aside_only_when_asked_and_empty_folders_go() {
        let ws = workspace(&[
            (
                "ROVER/bracket/Bracket.ipt",
                "PRT-1",
                b"base",
                Some(b"base"),
                false,
            ),
            (
                "ROVER/bracket/Bracket.idw",
                "PRT-1",
                b"base",
                Some(b"changed!"),
                false,
            ),
        ]);
        let root = ws.path();
        let d = delete_confirmed(root, &["PRT-1".into()], &["PRT-1".into()], true)
            .await
            .unwrap();
        assert_eq!(d.deleted.len(), 1);
        assert_eq!(d.moved.len(), 1);
        let (from, to) = &d.moved[0];
        assert_eq!(from, "ROVER/bracket/Bracket.idw");
        assert!(
            to.starts_with(".teamcraft/recovered/") && to.ends_with("ROVER/bracket/Bracket.idw")
        );
        assert_eq!(
            std::fs::read(path_of(root, to)).unwrap(),
            b"changed!",
            "the change is kept"
        );
        assert!(
            !path_of(root, "ROVER/bracket").exists(),
            "the empty item folder is removed"
        );
        assert!(path_of(root, "ROVER").is_dir(), "the group folder stays");
        assert!(State::load(root).files.is_empty());
        assert!(d
            .summary
            .contains("Your changed files are in .teamcraft/recovered/"));
    }

    #[tokio::test]
    async fn items_the_server_does_not_confirm_are_left_alone() {
        let ws = workspace(&[("ROVER/a/A.ipt", "PRT-1", b"a", Some(b"a"), false)]);
        let root = ws.path();
        let d = delete_confirmed(root, &["PRT-1".into()], &[], true)
            .await
            .unwrap();
        assert_eq!(d.not_archived, vec!["PRT-1"]);
        assert!(d.deleted.is_empty());
        assert!(path_of(root, "ROVER/a/A.ipt").exists());
        assert!(State::load(root).get("ROVER/a/A.ipt").is_some());
        assert!(d.summary.contains("no longer archived"));
    }

    #[test]
    fn empty_parents_stop_at_the_group_folder_and_at_content() {
        let ws = tempfile::tempdir().unwrap();
        let root = ws.path();
        std::fs::create_dir_all(path_of(root, "ROVER/a/b/c")).unwrap();
        std::fs::create_dir_all(path_of(root, "ROVER/x")).unwrap();
        std::fs::write(path_of(root, "ROVER/a/keep.txt"), b"k").unwrap();
        remove_empty_parents(root, "ROVER/a/b/c/file.ipt");
        assert!(!path_of(root, "ROVER/a/b").exists());
        assert!(
            path_of(root, "ROVER/a").is_dir(),
            "a folder with content stays"
        );
        remove_empty_parents(root, "ROVER/x/file.ipt");
        assert!(!path_of(root, "ROVER/x").exists());
        assert!(path_of(root, "ROVER").is_dir());
        std::fs::create_dir_all(path_of(root, ".teamcraft/recovered/d")).unwrap();
        remove_empty_parents(root, ".teamcraft/recovered/d/file.ipt");
        assert!(
            path_of(root, ".teamcraft/recovered/d").is_dir(),
            "never in the state folder"
        );
    }
}
