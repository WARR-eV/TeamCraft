//! Files deleted on the server (#716): a tracked file of a revision whose
//! server file is gone keeps its copy in the working folder. The Workspace
//! tab and *Local changes* list it as *Deleted on the server*
//! (`workspace::status_with`); *Delete locally* here removes an unchanged
//! copy and moves a changed one to `.teamcraft/recovered/<date>/`, so nothing
//! is lost. *Add again* is an ordinary park or check-in of that file
//! (`workspace::send_local`), never chosen by itself.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use crate::{
    api::{Api, ApiError},
    archived::{self, Deleted, Kept},
    discard::{recovered_rel, RECOVERED_DIR},
    layout::{self, Entry, ServerFile, State},
    workspace,
};

/// The tracked files of `item`/`revision` the server has no more: their file
/// id is not among the files of the revision, and no file of the revision is
/// at their place (a file deleted and uploaded again under the same name
/// keeps its copy as that file's). A moved or renamed file keeps its id.
pub fn entries<'a>(
    state: &'a State,
    item: &'a str,
    revision: &'a str,
    server: &[ServerFile],
) -> Vec<&'a Entry> {
    let ids: HashSet<String> = server.iter().map(|f| f.file_id.to_lowercase()).collect();
    let places: HashSet<String> = server.iter().map(|f| layout::key_of(&f.rel())).collect();
    state
        .of_revision(item, revision)
        .filter(|e| {
            !e.file_id.is_empty()
                && !ids.contains(&e.file_id.to_lowercase())
                && !places.contains(&layout::key_of(&e.path))
        })
        .collect()
}

/// The name on disk (the last part) of a tracked file.
pub fn disk_name(e: &Entry) -> &str {
    e.path.rsplit('/').next().unwrap_or(&e.path)
}

/// The files on disk that make up a tracked file: the file itself and its
/// Creo iterations.
fn copies(root: &Path, e: &Entry) -> Vec<PathBuf> {
    let path = layout::join_rel(root, &e.path);
    let Some(dir) = path.parent() else {
        return Vec::new();
    };
    let wanted = layout::key_of(disk_name(e));
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|read| {
            read.flatten()
                .filter(|d| {
                    let name = d.file_name().to_string_lossy().to_string();
                    layout::key_of(layout::logical_name(&name).0) == wanted && d.path().is_file()
                })
                .map(|d| d.path())
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

/// The server folder of a file that is added again: the one of the revision's
/// files in the same working-folder directory (`dirs`,
/// `workspace::revision_dirs`), else the directory below the group folder.
pub fn server_folder(project: Option<&str>, path: &str, dirs: &[(String, String)]) -> String {
    let dir = path.rsplit_once('/').map(|(dir, _)| dir).unwrap_or("");
    if let Some((_, folder)) = dirs
        .iter()
        .find(|(rel, _)| layout::key_of(rel) == layout::key_of(dir))
    {
        return folder.clone();
    }
    match project {
        Some(p) if !p.trim().is_empty() => dir
            .split_once('/')
            .map(|(_, folder)| folder.to_string())
            .unwrap_or_default(),
        _ => dir.to_string(),
    }
}

/// *Delete locally* of the files at `paths` (relative, in the working folder)
/// that are deleted on the server, given the revision's files as the server
/// has them now; other paths are left alone.
pub async fn delete_confirmed(
    root: &Path,
    item: &str,
    code: &str,
    server: &[ServerFile],
    paths: &[String],
) -> Result<Deleted, ApiError> {
    let state = State::load(root);
    let wanted: HashSet<String> = paths.iter().map(|p| layout::key_of(p)).collect();
    let mut out = Deleted::default();
    let date: String = workspace::now_utc().chars().take(10).collect();
    let dir_rel = format!("{}/{RECOVERED_DIR}/{date}", layout::STATE_DIR);
    let mut gone: Vec<String> = Vec::new();
    for e in entries(&state, item, code, server) {
        if !wanted.contains(&layout::key_of(&e.path)) {
            continue;
        }
        let mut left = false;
        for path in copies(root, e) {
            let rel = layout::rel_of(root, &path).unwrap_or_else(|| e.path.clone());
            let was_read_only = workspace::is_read_only(&path);
            let sha = match workspace::sha256_of(&path).await {
                Ok(sha) => sha,
                Err(err) => {
                    left = true;
                    out.kept.push(Kept {
                        path: rel,
                        reason: err.to_string(),
                    });
                    continue;
                }
            };
            let done = if !e.sha256.is_empty() && sha.eq_ignore_ascii_case(&e.sha256) {
                // a read-only file cannot be deleted on Windows
                let _ = workspace::set_read_only(&path, false);
                tokio::fs::remove_file(&path)
                    .await
                    .map(|()| out.deleted.push(rel.clone()))
            } else {
                let recovered =
                    recovered_rel(&dir_rel, &rel, |c| layout::join_rel(root, c).exists());
                let target = layout::join_rel(root, &recovered);
                if let Some(parent) = target.parent() {
                    tokio::fs::create_dir_all(parent).await?;
                }
                tokio::fs::rename(&path, &target).await.map(|()| {
                    out.moved.push((rel.clone(), recovered));
                    out.recovered_dir = Some(dir_rel.clone());
                })
            };
            if let Err(err) = done {
                left = true;
                let _ = workspace::set_read_only(&path, was_read_only);
                out.kept.push(Kept {
                    path: rel,
                    reason: format!("could not be removed – is it open in a CAD program? ({err})"),
                });
            }
        }
        if !left {
            gone.push(e.path.clone());
        }
    }
    State::forget(root, &gone).map_err(|e| ApiError::local(format!("Workspace state: {e}")))?;
    for rel in &gone {
        archived::remove_empty_parents(root, rel);
    }
    out.summary = archived::summary(&out);
    Ok(out)
}

/// [`delete_confirmed`] after asking the server for the revision's files.
pub async fn delete(
    api: &Api,
    root: &Path,
    project: Option<&str>,
    item: &str,
    code: &str,
    paths: &[String],
) -> Result<Deleted, ApiError> {
    let rev = workspace::revision_files(api, project, item, code).await?;
    delete_confirmed(root, item, code, &rev.files, paths).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn entry(rel: &str, file_id: &str, content: &[u8]) -> Entry {
        Entry {
            path: rel.into(),
            project: Some("ROVER".into()),
            item: "PRT-000001".into(),
            revision: "A".into(),
            file_id: file_id.into(),
            filename: rel.rsplit('/').next().unwrap().into(),
            version: 1,
            sha256: hex::encode(Sha256::digest(content)),
            checked_out: true,
            size: content.len() as u64,
            modified_ms: 0,
        }
    }

    fn server(file_id: &str, name: &str) -> ServerFile {
        ServerFile {
            project: Some("ROVER".into()),
            item: "PRT-000001".into(),
            revision: "A".into(),
            file_id: file_id.into(),
            filename: name.into(),
            folder: "frame".into(),
            version: 1,
            sha256: String::new(),
            size: 0,
            locked_by_me: true,
        }
    }

    #[test]
    fn a_file_is_deleted_when_its_id_and_its_place_are_gone() {
        let mut state = State::default();
        state.insert(entry("ROVER/frame/a.txt", "1", b"a"));
        state.insert(entry("ROVER/frame/b.txt", "2", b"b"));
        state.insert(entry("ROVER/frame/c.txt", "3", b"c"));
        state.insert(entry("ROVER/frame/d.txt", "4", b"d"));
        // a: still there; b: gone; c: renamed (same id); d: uploaded again
        let now = [
            server("1", "a.txt"),
            server("3", "c2.txt"),
            server("9", "D.TXT"),
        ];
        let gone: Vec<&str> = entries(&state, "prt-000001", "a", &now)
            .iter()
            .map(|e| e.path.as_str())
            .collect();
        assert_eq!(gone, ["ROVER/frame/b.txt"]);
        assert!(entries(&state, "PRT-000001", "B", &now).is_empty());
    }

    #[test]
    fn the_folder_of_a_file_added_again() {
        let dirs = [("ROVER/frame".to_string(), "Frame".to_string())];
        assert_eq!(
            server_folder(Some("ROVER"), "rover/Frame/b.txt", &dirs),
            "Frame"
        );
        assert_eq!(
            server_folder(Some("ROVER"), "ROVER/x/y/b.txt", &dirs),
            "x/y"
        );
        assert_eq!(server_folder(Some("ROVER"), "ROVER/b.txt", &dirs), "");
        assert_eq!(server_folder(None, "x/b.txt", &[]), "x");
    }

    #[tokio::test]
    async fn delete_locally_keeps_every_change() {
        let ws = tempfile::tempdir().unwrap();
        let dir = ws.path().join("ROVER").join("frame");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("same.txt"), b"base").unwrap();
        std::fs::write(dir.join("edited.txt"), b"my work").unwrap();
        std::fs::write(dir.join("live.txt"), b"base").unwrap();
        workspace::set_read_only(&dir.join("same.txt"), true).unwrap();
        State::store(
            ws.path(),
            [
                entry("ROVER/frame/same.txt", "1", b"base"),
                entry("ROVER/frame/edited.txt", "2", b"base"),
                entry("ROVER/frame/live.txt", "3", b"base"),
            ],
        )
        .unwrap();
        let paths = [
            "ROVER/frame/same.txt".to_string(),
            "ROVER/frame/edited.txt".to_string(),
            // still on the server: left alone although named
            "ROVER/frame/live.txt".to_string(),
        ];
        let d = delete_confirmed(
            ws.path(),
            "PRT-000001",
            "A",
            &[server("3", "live.txt")],
            &paths,
        )
        .await
        .unwrap();
        assert_eq!(d.deleted, ["ROVER/frame/same.txt"]);
        assert_eq!(d.moved.len(), 1);
        let kept = layout::join_rel(ws.path(), &d.moved[0].1);
        assert_eq!(std::fs::read(kept).unwrap(), b"my work");
        assert!(dir.join("live.txt").is_file());
        assert!(!dir.join("same.txt").exists() && !dir.join("edited.txt").exists());
        let state = State::load(ws.path());
        assert_eq!(state.files.len(), 1);
        assert!(state.get("ROVER/frame/live.txt").is_some());
    }
}
