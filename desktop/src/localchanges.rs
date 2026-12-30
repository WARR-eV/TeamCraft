//! *Local changes* (#416): one list over the whole working folder – the
//! files of every revision the working folder tracks that are **modified**,
//! **outdated**, in **conflict**, **new** (a companion of a tracked file, as
//! the STEP export next to a part) or **missing**, grouped by revision.
//!
//! Two passes, both bounded so a huge folder never blocks the app:
//!
//! 1. A **local pass** without the network ([`local_pass`]): every entry of
//!    `.teamcraft/state.json` (at most `newfiles::MAX_ENTRIES`, the limits of *New on this computer*) is compared
//!    with the disk. A file that is gone is *missing*; a file whose size
//!    differs is *modified*; a file with the same size but another
//!    modification time is hashed (at most [`MAX_HASH_BYTES`] per scan) and
//!    *modified* if its SHA-256 differs from the base. A file beyond that
//!    budget (or without a known base hash) is *unknown*: compared first by
//!    the server pass, but never listed as modified on the local pass alone.
//!    An unchanged file is never read.
//! 2. A **server pass** ([`scan`]): the Workspace status of the revisions,
//!    [`SERVER_CONCURRENCY`] at a time (`workspace::status_with` without side effects – the
//!    comparison of the Workspace tab, but no read-only flags, renames or
//!    state writes), at most [`MAX_REVISIONS`] – revisions with a local change
//!    first, then my check-outs, then a window over the rest that moves on
//!    with every scan ([`pick`]), so in a folder with more revisions every
//!    one is compared within a few scans. Only this pass knows *outdated* (a
//!    newer version on the server than the base) and *conflict* (changed
//!    here and on the server). The first failing call (server unreachable,
//!    signed out) stops the pass; the revisions not compared keep what the
//!    local pass found and say so (`compared` false).
//! 3. A **memory** of the server pass (#593): what it found for a revision
//!    is kept ([`remember`]) and used by the next scans that do not compare
//!    that revision again – as long as its tracked files are as they were
//!    then ([`fingerprints`]: places, versions, contents, check-outs and
//!    what the local pass found). A *Get latest*, a check-in or a change on
//!    the disk changes the fingerprint and the earlier result is dropped; a
//!    later comparison of the revision replaces it. So an outdated file no
//!    longer drops out of the list when the window moves on; the list says
//!    when it was compared (`as_of`). The memory lives as long as the app
//!    and belongs to one working folder, server and sign-in.
//! 4. A **version check** of every tracked file (#593, [`current_versions`]):
//!    one `POST /files/current` per [`CURRENT_CHUNK`] files returns the
//!    server's current version of each, so a revision this scan did not
//!    compare still shows a file that is outdated – or in conflict, when it
//!    was changed here as well ([`by_version`]). An older server without the
//!    route (or a failed request) leaves it out: then only the compared and
//!    remembered revisions know *outdated*, and the list says how many were
//!    not compared (`versions_checked` false).
//!
//! [`classify`] puts both together; it is pure and unit-tested. Nothing is
//! uploaded, downloaded or written here: the actions of the list (*Check out
//! (keep my file)*, *Get latest*, *Check in selected*) are the commands the
//! Workspace tab uses (`ui/js/local-changes.js`).

use std::{
    collections::{BTreeMap, HashMap},
    io::Read,
    path::{Path, PathBuf},
    sync::Mutex,
    time::UNIX_EPOCH,
};

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::{
    api::{Api, ApiError},
    layout::{self, Entry, State},
    newfiles::Limits,
    workspace,
};

/// Revisions the server pass compares at most per scan.
pub const MAX_REVISIONS: usize = 100;
/// Revisions the server pass compares at the same time (#555).
pub const SERVER_CONCURRENCY: usize = 6;
/// Bytes the local pass hashes at most per scan (files with the same size
/// but a new modification time); beyond it a file is *unknown* until the
/// server pass compares it.
pub const MAX_HASH_BYTES: u64 = 512 * 1024 * 1024;

/// Where the window over the revisions without a local change and without
/// my check-out starts in the next scan ([`pick`]).
static ROTATION: Mutex<usize> = Mutex::new(0);

/// The server pass's results of earlier scans (#593): the working folder
/// they belong to and the comparison per revision ([`remember`]).
static MEMORY: Mutex<Option<Memory>> = Mutex::new(None);

/// Whose memory it is ([`memory_owner`]: working folder, server, sign-in)
/// and what the server pass found per revision there.
type Memory = (String, HashMap<RevKey, Remembered>);

/// The memory belongs to one working folder, server and sign-in: another
/// one starts empty (the token only as its SHA-256).
fn memory_owner(api: &Api, root: &Path) -> String {
    let token = api
        .token
        .as_deref()
        .map(|t| hex::encode(Sha256::digest(t.as_bytes())))
        .unwrap_or_default();
    format!("{}\n{}\n{token}", root.display(), api.base)
}

/// The file states the list shows (everything but `up_to_date`, `clash` and
/// `inaccessible`). `moved`: the copy here is at another place – the file was
/// moved or renamed on the server since (#593). `moved_locally`: a file of
/// the user's check-out moved to another folder here by hand
/// ([`crate::localmove`]) – the check-in moves it on the server too.
/// `deleted`: deleted on the server, the copy is still here (#716). `in_use`:
/// cannot be read, another program holds it (#683).
pub const SHOWN: [&str; 9] = [
    "in_use",
    "deleted",
    "modified",
    "outdated",
    "conflict",
    "new",
    "moved",
    "moved_locally",
    "missing",
];

/// A revision: `(project, item, revision)`, compared ignoring case.
pub type RevKey = (String, String, String);

fn key_of(project: Option<&str>, item: &str, revision: &str) -> RevKey {
    (
        project.unwrap_or("").to_lowercase(),
        item.to_lowercase(),
        revision.to_lowercase(),
    )
}

/// What the local pass found for one tracked file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Disk {
    /// The file is in the working folder.
    pub exists: bool,
    /// Its content differs from the base: `Some(true)`, equals it:
    /// `Some(false)`, could not be checked (hash budget used up, no base
    /// hash, unreadable): `None` – only the server pass decides then.
    pub modified: Option<bool>,
    /// The file is writable (not read-only).
    pub writable: bool,
}

/// One file of a revision as the server pass (Workspace status) saw it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerFile {
    pub name: String,
    pub path: String,
    pub state: String,
    pub server_version: Option<i64>,
    pub base_version: Option<i64>,
    pub read_only: bool,
    /// State `moved`: where the copy is.
    pub moved_from: Option<String>,
    /// State `moved_locally`: the place the file left (still its place on
    /// the server).
    pub moved_locally_from: Option<String>,
}

/// One revision as the server pass saw it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerRevision {
    pub locked_by_me: bool,
    pub inaccessible: bool,
    pub dir: PathBuf,
    pub files: Vec<ServerFile>,
}

impl From<&workspace::Status> for ServerRevision {
    fn from(s: &workspace::Status) -> ServerRevision {
        ServerRevision {
            locked_by_me: s.locked_by_me,
            inaccessible: s.inaccessible,
            dir: s.dir.clone(),
            files: s
                .files
                .iter()
                .map(|f| ServerFile {
                    name: f.name.clone(),
                    path: f.path.clone(),
                    state: f.state.clone(),
                    server_version: f.server_version,
                    base_version: f.base_version,
                    read_only: f.read_only,
                    moved_from: f.moved_from.clone(),
                    moved_locally_from: f.moved_locally_from.clone(),
                })
                .collect(),
        }
    }
}

/// A file of the list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ChangedFile {
    /// Name on the server.
    pub name: String,
    /// Relative path in the working folder.
    pub path: String,
    /// One of [`SHOWN`].
    pub state: String,
    pub server_version: Option<i64>,
    /// The server version the local copy came from, if known.
    pub base_version: Option<i64>,
    pub writable: bool,
    /// Changed here although the revision is not checked out by me (a file
    /// whose read-only flag was cleared): *Check out (keep my file)*.
    pub without_checkout: bool,
    /// State `moved`: where the copy is (relative); `path` is where the
    /// server has the file now, and a Get moves the copy there (#593).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub moved_from: Option<String>,
    /// State `moved_locally`: the place the file left by hand – still its
    /// place on the server; `path` is where it is now, and the check-in
    /// moves it there on the server too.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub moved_locally_from: Option<String>,
}

/// A revision with at least one file of the list (or an error).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RevisionChanges {
    pub project: Option<String>,
    pub item: String,
    pub code: String,
    /// The revision is checked out by me (server pass) or was when its files
    /// were last written (local pass).
    pub checked_out: bool,
    /// The server pass compared it: `outdated` and `conflict` are known.
    pub compared: bool,
    /// The comparison is from an earlier scan (#593): when it was made (ms
    /// since the epoch). `None` when this scan compared it (or nothing did).
    pub as_of: Option<u64>,
    /// Not compared by this scan, but its files were checked for newer
    /// versions on the server (`POST /files/current`, #593): an outdated
    /// file of it is listed.
    pub versions_checked: bool,
    /// The server answers "not found" (no longer accessible).
    pub inaccessible: bool,
    /// Why it could not be compared (the server pass stopped there).
    pub error: Option<String>,
    /// The folder of its files (absolute).
    pub dir: PathBuf,
    pub files: Vec<ChangedFile>,
}

/// Result of [`scan`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct LocalChangesScan {
    /// Sorted by item and revision.
    pub revisions: Vec<RevisionChanges>,
    /// A limit was hit (entries or files): there may be more changes than
    /// listed. More revisions than [`MAX_REVISIONS`] show in `compared` <
    /// `tracked` instead.
    pub truncated: bool,
    /// Revisions the server pass compared.
    pub compared: usize,
    /// Revisions not compared by this scan whose comparison of an earlier
    /// scan still holds (#593). `tracked - compared - remembered` revisions
    /// were never compared since their files last changed: an outdated file
    /// among them is not known yet.
    pub remembered: usize,
    /// Revisions the working folder tracks (as far as the scan looked).
    pub tracked: usize,
    /// Every tracked file was checked for a newer version on the server
    /// (#593): *outdated* is known for every revision, also the ones not
    /// compared. False with an older server or when the check failed.
    pub versions_checked: bool,
}

/// What the server pass found for a revision in an earlier scan (#593).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remembered {
    pub revision: ServerRevision,
    /// When it was compared (ms since the epoch).
    pub at_ms: u64,
    /// The revision's tracked files then ([`fingerprints`]).
    pub fingerprint: String,
}

// ---------------------------------------------------------------------------
// Local pass
// ---------------------------------------------------------------------------

/// The tracked files read from the state, grouped by revision, and what the
/// disk says about each of them.
#[derive(Clone, Debug, Default)]
pub struct LocalPass {
    pub entries: Vec<Entry>,
    /// [`layout::key_of`] of `entry.path` → disk state.
    pub disk: HashMap<String, Disk>,
    /// The state held more than `limits.entries` files.
    pub truncated: bool,
}

fn modified_ms(meta: &std::fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// What the disk says about one tracked file; `budget` is the number of
/// bytes that may still be hashed.
pub(crate) fn disk_of(root: &Path, e: &Entry, budget: &mut u64) -> Disk {
    let path = layout::join_rel(root, &e.path);
    let meta = match std::fs::metadata(&path) {
        Ok(m) if m.is_file() => m,
        _ => {
            return Disk {
                exists: false,
                modified: Some(false),
                writable: false,
            }
        }
    };
    let writable = !workspace::is_read_only(&path);
    let (size, mtime) = (meta.len(), modified_ms(&meta));
    let modified = if size != e.size && e.size != 0 {
        // a known size that differs: changed for sure (no size known – an
        // old state – is decided by the hash)
        Some(true)
    } else if size == e.size && mtime == e.modified_ms && mtime != 0 {
        Some(false)
    } else {
        hash_differs(&path, e, size, budget)
    };
    Disk {
        exists: true,
        modified,
        writable,
    }
}

/// `Some(differs)`, or `None` when the file cannot be checked here (no base
/// hash, beyond the hash budget, unreadable).
fn hash_differs(path: &Path, e: &Entry, size: u64, budget: &mut u64) -> Option<bool> {
    if e.sha256.is_empty() || size > *budget {
        return None;
    }
    *budget -= size;
    sha256_file(path).ok().map(|s| s != e.sha256)
}

/// Compares the tracked files of `state` with the disk below `root`, at most
/// `limits.entries` of them. Never fails: what cannot be read counts as
/// missing or modified.
pub(crate) fn local_pass(root: &Path, state: &State, limits: Limits) -> LocalPass {
    let mut out = LocalPass::default();
    let mut budget = MAX_HASH_BYTES;
    for e in state.files.values() {
        if out.entries.len() >= limits.entries {
            out.truncated = true;
            break;
        }
        out.disk
            .insert(layout::key_of(&e.path), disk_of(root, e, &mut budget));
        out.entries.push(e.clone());
    }
    out
}

// ---------------------------------------------------------------------------
// Pure rules
// ---------------------------------------------------------------------------

/// Sort key of a revision in the server pass: rank, item, revision order.
type Rank = (u8, String, (usize, String));

/// The revisions of `entries` in the order the server pass compares them,
/// with their rank: revisions with a local change (missing, modified or not
/// checkable here) first (0), then the ones checked out by me (1), then the
/// rest (2) – each part by item and revision.
pub fn server_order(entries: &[Entry], disk: &HashMap<String, Disk>) -> Vec<(RevKey, u8)> {
    // key → (rank, item, revision order)
    let mut ranks: BTreeMap<RevKey, Rank> = BTreeMap::new();
    for e in entries {
        let key = key_of(e.project.as_deref(), &e.item, &e.revision);
        let d = disk.get(&layout::key_of(&e.path));
        let rank = if d.is_some_and(|d| !d.exists || d.modified != Some(false)) {
            0
        } else if e.checked_out {
            1
        } else {
            2
        };
        let slot = ranks.entry(key).or_insert((
            rank,
            e.item.to_lowercase(),
            layout::revision_order(&e.revision),
        ));
        slot.0 = slot.0.min(rank);
    }
    let mut keys: Vec<(RevKey, Rank)> = ranks.into_iter().collect();
    keys.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    keys.into_iter().map(|(k, r)| (k, r.0)).collect()
}

/// The revisions one scan compares (at most `max`) and where the window
/// starts next time: every revision of rank 0 and 1 (local changes, my
/// check-outs) as far as `max` allows, then the rest from `cursor` on,
/// wrapping around – so over successive scans every revision of a large
/// working folder is compared for *outdated* files, not only the first ones.
pub fn pick(order: &[(RevKey, u8)], cursor: usize, max: usize) -> (Vec<RevKey>, usize) {
    let mut out: Vec<RevKey> = order
        .iter()
        .filter(|(_, r)| *r < 2)
        .take(max)
        .map(|(k, _)| k.clone())
        .collect();
    let rest: Vec<&RevKey> = order
        .iter()
        .filter(|(_, r)| *r >= 2)
        .map(|(k, _)| k)
        .collect();
    if rest.is_empty() {
        return (out, 0);
    }
    let room = max.saturating_sub(out.len()).min(rest.len());
    let start = cursor % rest.len();
    out.extend((0..room).map(|i| rest[(start + i) % rest.len()].clone()));
    (out, (start + room) % rest.len())
}

/// Per revision of `entries`: its tracked files as they are now – place,
/// file id, base version and content, check-out as `state.json` has them,
/// and what the local pass found on the disk (#593). An earlier comparison
/// of the revision holds only while this is the same: a *Get latest* or a
/// check-in (new base), a check-out, a file changed, removed or made
/// writable all change it.
pub fn fingerprints(entries: &[Entry], disk: &HashMap<String, Disk>) -> HashMap<RevKey, String> {
    let mut parts: HashMap<RevKey, Vec<String>> = HashMap::new();
    for e in entries {
        let path = layout::key_of(&e.path);
        let d = disk
            .get(&path)
            .map(|d| format!("{}:{:?}:{}", d.exists, d.modified, d.writable))
            .unwrap_or_default();
        parts
            .entry(key_of(e.project.as_deref(), &e.item, &e.revision))
            .or_default()
            .push(format!(
                "{path}|{}|{}|{}|{}|{d}",
                e.file_id, e.version, e.sha256, e.checked_out
            ));
    }
    parts
        .into_iter()
        .map(|(key, mut lines)| {
            lines.sort();
            (key, lines.join("\n"))
        })
        .collect()
}

/// Keeps this scan's comparisons (`server`, made at `now_ms`) in `memory`
/// and returns the earlier ones that still hold for the revisions this scan
/// did not compare (#593). A revision no longer tracked, or whose
/// [`fingerprints`] changed since its comparison, is forgotten.
pub fn remember(
    memory: &mut HashMap<RevKey, Remembered>,
    fingerprints: &HashMap<RevKey, String>,
    server: &HashMap<RevKey, ServerRevision>,
    now_ms: u64,
) -> HashMap<RevKey, Remembered> {
    memory.retain(|key, r| fingerprints.get(key) == Some(&r.fingerprint));
    let earlier = memory
        .iter()
        .filter(|(key, _)| !server.contains_key(*key))
        .map(|(key, r)| (key.clone(), r.clone()))
        .collect();
    for (key, revision) in server {
        if let Some(fingerprint) = fingerprints.get(key) {
            memory.insert(
                key.clone(),
                Remembered {
                    revision: revision.clone(),
                    at_ms: now_ms,
                    fingerprint: fingerprint.clone(),
                },
            );
        }
    }
    earlier
}

/// An earlier comparison as far as the disk still agrees with it: a file it
/// found *new* (not tracked, so not in the fingerprint) that is gone now, or
/// *missing* that is there now, is left out – and so is a *moved* one whose
/// copy is gone from its old place or which is at its new place now, and a
/// *moved_locally* one that is back at its place.
fn still_on_disk(root: &Path, mut r: Remembered) -> Remembered {
    r.revision.files.retain(|f| match f.state.as_str() {
        "new" => layout::join_rel(root, &f.path).is_file(),
        "missing" => !layout::join_rel(root, &f.path).is_file(),
        "moved" => {
            !layout::join_rel(root, &f.path).exists()
                && f.moved_from
                    .as_deref()
                    .is_some_and(|at| layout::join_rel(root, at).is_file())
        }
        // moved by hand: as long as it has not gone back
        "moved_locally" => f
            .moved_locally_from
            .as_deref()
            .is_some_and(|from| !layout::join_rel(root, from).is_file()),
        "deleted" => layout::join_rel(root, &f.path).is_file(),
        _ => true,
    });
    r
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// The server's current version of a tracked file and its content's SHA-256
/// (`POST /files/current`, #593), and its folder and name on the server
/// (none from a server that does not send them).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Current {
    pub version: i64,
    pub sha256: String,
    pub folder: Option<String>,
    pub filename: Option<String>,
}

impl Current {
    /// Where the file belongs in the working folder (relative), when the
    /// server named its folder and name.
    pub fn place(&self, project: Option<&str>) -> Option<String> {
        let (folder, filename) = (self.folder.as_deref()?, self.filename.as_deref()?);
        (!filename.is_empty()).then(|| layout::local_rel(project, folder, filename))
    }
}

/// What the server said, for [`classify`].
#[derive(Clone, Debug, Default)]
pub struct ServerView {
    /// This scan's comparisons per revision (the server pass).
    pub compared: HashMap<RevKey, ServerRevision>,
    /// Earlier comparisons that still hold ([`remember`], #593).
    pub earlier: HashMap<RevKey, Remembered>,
    /// The current version of every tracked file (lower-case file id →),
    /// when the server could tell ([`current_versions`], #593): *outdated*
    /// is then known for every revision, not only the compared ones.
    pub current: Option<HashMap<String, Current>>,
    /// The revisions the server pass failed on.
    pub errors: HashMap<RevKey, String>,
    /// The files of my check-outs moved by hand in the working folder
    /// ([`crate::localmove::find`]; [`layout::key_of`] of the entry's path →).
    pub by_hand: HashMap<String, crate::localmove::LocalMove>,
}

/// What the current version on the server (`current`) says about a tracked
/// file (#593): `outdated` when the server has other content in a newer
/// version and the copy here is still the one it got (its base), `conflict`
/// when the copy was changed as well; `None` when the server still has the
/// base, the copy is gone (the local pass lists it as missing) or could not
/// be checked here (`modified` unknown – the server pass decides).
pub fn by_version(e: &Entry, d: &Disk, current: &Current) -> Option<&'static str> {
    if current.sha256.eq_ignore_ascii_case(&e.sha256) || current.version <= e.version {
        return None;
    }
    match (d.exists, d.modified) {
        (true, Some(false)) => Some("outdated"),
        (true, Some(true)) => Some("conflict"),
        _ => None,
    }
}

/// Where the server has a tracked file now, when that is another place than
/// its copy's (`e.path`): moved or renamed on the server since (#593).
fn moved_to(e: &Entry, current: &Current) -> Option<String> {
    current
        .place(e.project.as_deref())
        .filter(|place| layout::key_of(place) != layout::key_of(&e.path))
}

/// Adds what [`by_version`] finds for the tracked files `list` of a
/// revision to its `rows`: a file not listed yet gets a row, a row that
/// says *modified* or *outdated* takes the state and the server version.
/// Rows of other states (a conflict, a new or missing file) stay as they
/// are.
///
/// A copy whose file the server has at another place now ([`moved_to`])
/// is listed as *moved* at that place (`moved_from` = the copy) – or as
/// *missing* there when the copy is gone too – instead of what the local
/// pass said about the old place. When a copy is at the new place already,
/// the old entry is a left-over and not listed at all, not even as outdated
/// or missing: a Get never updates it.
fn apply_current(
    root: &Path,
    rows: &mut Vec<ChangedFile>,
    list: &[&Entry],
    disk: &HashMap<String, Disk>,
    current: &HashMap<String, Current>,
) {
    for e in list {
        let path = layout::key_of(&e.path);
        let (Some(d), Some(cur)) = (disk.get(&path), current.get(&e.file_id.to_lowercase())) else {
            continue;
        };
        if let Some(place) = moved_to(e, cur) {
            let here = layout::key_of(&place);
            // the file belongs at `place` now: what the local pass said about
            // the old place (missing, modified) is no longer the file's row
            rows.retain(|f| layout::key_of(&f.path) != path);
            let taken = list.iter().any(|o| layout::key_of(&o.path) == here)
                || layout::join_rel(root, &place).exists();
            if taken {
                // a left-over beside the copy at the new place
                continue;
            }
            // the copy is at the old place: moved; not here at all: missing
            // at its new place (a Get puts it there)
            let state = if d.exists { "moved" } else { "missing" };
            match rows.iter_mut().find(|f| layout::key_of(&f.path) == here) {
                Some(row) if row.state == "missing" && d.exists => {
                    row.state = "moved".into();
                    row.moved_from = Some(e.path.clone());
                }
                Some(_) => {}
                None => rows.push(ChangedFile {
                    name: cur.filename.clone().unwrap_or_else(|| e.filename.clone()),
                    path: place,
                    state: state.into(),
                    server_version: Some(cur.version),
                    base_version: Some(e.version),
                    writable: false,
                    without_checkout: false,
                    moved_from: d.exists.then(|| e.path.clone()),
                    moved_locally_from: None,
                }),
            }
            continue;
        }
        let Some(state) = by_version(e, d, cur) else {
            continue;
        };
        let without_checkout = state == "conflict" && !e.checked_out;
        match rows.iter_mut().find(|f| layout::key_of(&f.path) == path) {
            Some(row) if matches!(row.state.as_str(), "modified" | "outdated") => {
                row.state = state.to_string();
                row.server_version = Some(cur.version);
                row.without_checkout = without_checkout;
            }
            Some(_) => {}
            None => rows.push(ChangedFile {
                name: e.filename.clone(),
                path: e.path.clone(),
                state: state.to_string(),
                server_version: Some(cur.version),
                base_version: Some(e.version),
                writable: d.writable,
                without_checkout,
                moved_from: None,
                moved_locally_from: None,
            }),
        }
    }
}

/// The list: per revision of `entries` either the files of its server status
/// in a [`SHOWN`] state – of this scan (`view.compared`) or, when this scan
/// did not compare it, of an earlier one that still holds (`view.earlier`,
/// #593, with its time in `as_of`) – or the missing and modified files of
/// the local pass (`disk`). A revision this scan did not compare also gets
/// what the current versions (`view.current`) say about its files
/// ([`by_version`]). `view.errors` holds the revisions the server pass
/// failed on. Revisions without such a file and without an error are left
/// out; at most `max_files` files are listed (the second value is true when
/// some were left out).
pub fn classify(
    root: &Path,
    entries: &[Entry],
    disk: &HashMap<String, Disk>,
    view: &ServerView,
    max_files: usize,
) -> (Vec<RevisionChanges>, bool) {
    let mut groups: BTreeMap<RevKey, Vec<&Entry>> = BTreeMap::new();
    for e in entries {
        groups
            .entry(key_of(e.project.as_deref(), &e.item, &e.revision))
            .or_default()
            .push(e);
    }
    let mut out = Vec::new();
    let mut listed = 0usize;
    let mut cut = false;
    for (key, list) in groups {
        let first = list[0];
        let local_checked_out = list.iter().any(|e| e.checked_out);
        let dir_of_first = layout::join_rel(root, &first.path)
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| root.to_path_buf());
        let mut rev = RevisionChanges {
            project: first.project.clone(),
            item: first.item.clone(),
            code: first.revision.clone(),
            checked_out: local_checked_out,
            compared: false,
            as_of: None,
            versions_checked: false,
            inaccessible: false,
            error: view.errors.get(&key).cloned(),
            dir: dir_of_first,
            files: Vec::new(),
        };
        let now = view.compared.get(&key);
        let compared = match (now, view.earlier.get(&key)) {
            (Some(s), _) => Some(s),
            (None, Some(r)) => {
                rev.as_of = Some(r.at_ms);
                Some(&r.revision)
            }
            (None, None) => None,
        };
        if let Some(s) = compared {
            rev.compared = true;
            rev.inaccessible = s.inaccessible;
            rev.checked_out = s.locked_by_me;
            if !s.dir.as_os_str().is_empty() {
                rev.dir = s.dir.clone();
            }
            for f in &s.files {
                if !SHOWN.contains(&f.state.as_str()) {
                    continue;
                }
                let changed = matches!(f.state.as_str(), "modified" | "conflict" | "new");
                rev.files.push(ChangedFile {
                    name: f.name.clone(),
                    path: f.path.clone(),
                    state: f.state.clone(),
                    server_version: f.server_version,
                    base_version: f.base_version,
                    writable: !matches!(f.state.as_str(), "missing" | "moved") && !f.read_only,
                    without_checkout: changed && !s.locked_by_me && !s.inaccessible,
                    moved_from: f.moved_from.clone(),
                    moved_locally_from: f.moved_locally_from.clone(),
                });
            }
        } else {
            for e in &list {
                let Some(d) = disk.get(&layout::key_of(&e.path)) else {
                    continue;
                };
                // a file that could not be checked here (`None`) waits for
                // the server pass: never "modified" – and never offered a
                // check-out – on a guess
                // a file of my check-out moved by hand: listed at its new place
                if let Some(m) = view
                    .by_hand
                    .get(&layout::key_of(&e.path))
                    .filter(|_| !d.exists)
                {
                    rev.files.push(ChangedFile {
                        name: e.filename.clone(),
                        path: m.to.clone(),
                        state: "moved_locally".into(),
                        server_version: None,
                        base_version: Some(e.version),
                        writable: true,
                        without_checkout: false,
                        moved_from: None,
                        moved_locally_from: Some(e.path.clone()),
                    });
                    continue;
                }
                let state = if !d.exists {
                    "missing"
                } else if d.modified == Some(true) {
                    "modified"
                } else {
                    continue;
                };
                rev.files.push(ChangedFile {
                    name: e.filename.clone(),
                    path: e.path.clone(),
                    state: state.to_string(),
                    server_version: None,
                    base_version: Some(e.version),
                    writable: d.writable,
                    without_checkout: state == "modified" && !e.checked_out,
                    moved_from: None,
                    moved_locally_from: None,
                });
            }
        }
        // #593: a revision this scan did not compare learns from the current
        // versions whether a file of it is outdated – or moved – now (an
        // inaccessible one has nothing to get)
        if let (None, Some(current), false) = (now, &view.current, rev.inaccessible) {
            apply_current(root, &mut rev.files, &list, disk, current);
            rev.versions_checked = true;
        }
        if rev.files.is_empty() && rev.error.is_none() {
            continue;
        }
        if listed + rev.files.len() > max_files {
            cut = true;
            continue;
        }
        listed += rev.files.len();
        rev.files
            .sort_by_key(|f| (f.path.to_lowercase(), f.name.to_lowercase()));
        out.push(rev);
    }
    out.sort_by_key(|r| (r.item.to_lowercase(), layout::revision_order(&r.code)));
    (out, cut)
}

// ---------------------------------------------------------------------------
// The scan
// ---------------------------------------------------------------------------

/// The whole scan: local pass, then the server pass over at most
/// [`MAX_REVISIONS`] revisions ([`pick`], the window moves on with every
/// scan), then [`classify`].
pub async fn scan(api: &Api, root: &Path) -> Result<LocalChangesScan, ApiError> {
    if !root.is_dir() {
        return Ok(LocalChangesScan::default());
    }
    let limits = Limits::default();
    let dir = root.to_path_buf();
    let (local, by_hand) = tokio::task::spawn_blocking(move || {
        let state = State::load(&dir);
        // files of my check-outs moved by hand: a walk only when one is missing
        let by_hand = crate::localmove::find(&dir, &state, |_| true);
        (local_pass(&dir, &state, limits), by_hand)
    })
    .await
    .map_err(|e| ApiError::local(format!("The scan for local changes stopped: {e}")))?;
    let order = server_order(&local.entries, &local.disk);
    let tracked = order.len();
    let chosen = {
        let mut cursor = ROTATION.lock().unwrap_or_else(|e| e.into_inner());
        let (chosen, next) = pick(&order, *cursor, MAX_REVISIONS);
        *cursor = next;
        chosen
    };
    let names: HashMap<RevKey, (Option<String>, String, String)> = local
        .entries
        .iter()
        .map(|e| {
            (
                key_of(e.project.as_deref(), &e.item, &e.revision),
                (e.project.clone(), e.item.clone(), e.revision.clone()),
            )
        })
        .collect();
    let jobs: Vec<(RevKey, Option<String>, String, String)> = chosen
        .iter()
        .filter_map(|key| {
            names.get(key).map(|(project, item, code)| {
                (key.clone(), project.clone(), item.clone(), code.clone())
            })
        })
        .collect();
    let mut server = HashMap::new();
    let mut errors = HashMap::new();
    // [`SERVER_CONCURRENCY`] revisions at a time (#555): one after the other,
    // 100 revisions were 200 round trips in a row
    for batch in jobs.chunks(SERVER_CONCURRENCY) {
        let mut running = Vec::with_capacity(batch.len());
        for (key, project, item, code) in batch.iter().cloned() {
            let api = api.clone();
            let root = root.to_path_buf();
            running.push((
                key,
                tokio::spawn(async move {
                    // compares only: no read-only flags, renames or state writes
                    workspace::status_with(&api, &root, project.as_deref(), &item, &code, false)
                        .await
                        .map(|status| ServerRevision::from(&status))
                }),
            ));
        }
        // the answers in order: the first failure stops the pass as before
        let mut failed = false;
        for (key, task) in running {
            if failed {
                task.abort();
                continue;
            }
            let answer = task
                .await
                .unwrap_or_else(|e| Err(ApiError::local(format!("The comparison stopped: {e}"))));
            match answer {
                Ok(revision) => {
                    server.insert(key, revision);
                }
                Err(e) => {
                    // unreachable server, signed out …: the rest keeps the local view
                    errors.insert(key, e.to_string());
                    failed = true;
                }
            }
        }
        if failed {
            break;
        }
    }
    let compared = server.len();
    // #593: the revisions this scan did not compare keep what an earlier
    // scan found, as long as their files are as they were then
    let prints = fingerprints(&local.entries, &local.disk);
    let earlier: HashMap<RevKey, Remembered> = {
        let owner = memory_owner(api, root);
        let mut memory = MEMORY.lock().unwrap_or_else(|e| e.into_inner());
        if memory.as_ref().is_none_or(|(of, _)| *of != owner) {
            *memory = Some((owner, HashMap::new()));
        }
        let (_, revisions) = memory.get_or_insert_with(Default::default);
        remember(revisions, &prints, &server, now_ms())
    };
    let earlier: HashMap<RevKey, Remembered> = earlier
        .into_iter()
        .map(|(key, r)| (key, still_on_disk(root, r)))
        .collect();
    // #593: and every tracked file is checked for a newer version at once
    let current = if errors.is_empty() {
        current_versions(api, &local.entries).await
    } else {
        // the server pass failed (unreachable, signed out): no second try
        None
    };
    let view = ServerView {
        compared: server,
        earlier,
        current,
        errors,
        by_hand,
    };
    let (revisions, cut) = classify(root, &local.entries, &local.disk, &view, limits.files);
    Ok(LocalChangesScan {
        revisions,
        // more revisions than one scan compares is not "truncated": the
        // window moves on and `tracked`/`compared` say it
        truncated: local.truncated || cut,
        compared,
        remembered: view.earlier.len(),
        tracked,
        versions_checked: view.current.is_some(),
    })
}

/// File ids one `POST /files/current` takes at most (the server's
/// `files::MAX_CURRENT`); more go in several requests.
pub const CURRENT_CHUNK: usize = 5000;

/// A file id as the server writes it (a UUID): anything else would make it
/// refuse the whole request.
fn is_file_id(id: &str) -> bool {
    id.len() == 36
        && id.char_indices().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => c == '-',
            _ => c.is_ascii_hexdigit(),
        })
}

/// The current version of every tracked file of `entries` (lower-case file
/// id →), [`CURRENT_CHUNK`] ids per request (`POST /files/current`, #593).
/// `None` when the server cannot tell – an older server without the route,
/// a refused or failed request: the scan then knows *outdated* only for the
/// revisions it compares (and the ones it remembers).
async fn current_versions(api: &Api, entries: &[Entry]) -> Option<HashMap<String, Current>> {
    let ids: std::collections::BTreeSet<String> = entries
        .iter()
        .map(|e| e.file_id.to_lowercase())
        .filter(|id| is_file_id(id))
        .collect();
    let ids: Vec<String> = ids.into_iter().collect();
    let mut out = HashMap::new();
    for chunk in ids.chunks(CURRENT_CHUNK) {
        let answer = api
            .json(
                reqwest::Method::POST,
                "/files/current",
                Some(&serde_json::json!({ "ids": chunk })),
            )
            .await
            .ok()?;
        for f in answer["files"].as_array()? {
            let (Some(id), Some(version), Some(sha256)) = (
                f["id"].as_str(),
                f["version"].as_i64(),
                f["sha256"].as_str(),
            ) else {
                continue;
            };
            out.insert(
                id.to_lowercase(),
                Current {
                    version,
                    sha256: sha256.to_lowercase(),
                    folder: f["folder"].as_str().map(str::to_string),
                    filename: f["filename"].as_str().map(str::to_string),
                },
            );
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(item: &str, rev: &str, name: &str, checked_out: bool) -> Entry {
        Entry {
            path: format!("ROVER/{item}/{name}"),
            project: Some("ROVER".into()),
            item: item.into(),
            revision: rev.into(),
            file_id: format!("id-{name}"),
            filename: name.into(),
            version: 2,
            sha256: "a".repeat(64),
            checked_out,
            size: 10,
            modified_ms: 1000,
        }
    }

    fn disk(exists: bool, modified: bool, writable: bool) -> Disk {
        Disk {
            exists,
            modified: Some(modified),
            writable,
        }
    }

    fn server_file(e: &Entry, state: &str, server_version: Option<i64>) -> ServerFile {
        ServerFile {
            name: e.filename.clone(),
            path: e.path.clone(),
            state: state.into(),
            server_version,
            base_version: Some(e.version),
            read_only: false,
            moved_from: None,
            moved_locally_from: None,
        }
    }

    fn key(e: &Entry) -> RevKey {
        key_of(e.project.as_deref(), &e.item, &e.revision)
    }

    fn run(
        entries: &[Entry],
        d: &[(&Entry, Disk)],
        server: &[(&Entry, ServerRevision)],
    ) -> Vec<RevisionChanges> {
        let disk: HashMap<String, Disk> = d
            .iter()
            .map(|(e, d)| (layout::key_of(&e.path), d.clone()))
            .collect();
        let view = ServerView {
            compared: server.iter().map(|(e, s)| (key(e), s.clone())).collect(),
            ..ServerView::default()
        };
        classify(Path::new("/ws"), entries, &disk, &view, 1000).0
    }

    #[test]
    fn modified_without_checkout_from_the_local_pass() {
        let e = entry("PRT-1", "A", "bracket.prt", false);
        let out = run(
            std::slice::from_ref(&e),
            &[(&e, disk(true, true, true))],
            &[],
        );
        assert_eq!(out.len(), 1);
        let f = &out[0].files[0];
        assert_eq!(f.state, "modified");
        assert!(f.without_checkout);
        assert!(f.writable);
        assert!(!out[0].compared);
    }

    #[test]
    fn modified_in_my_checkout_needs_no_checkout() {
        let e = entry("PRT-1", "A", "bracket.prt", true);
        let out = run(
            std::slice::from_ref(&e),
            &[(&e, disk(true, true, true))],
            &[],
        );
        assert!(!out[0].files[0].without_checkout);
        assert!(out[0].checked_out);
    }

    #[test]
    fn conflict_and_outdated_come_from_the_server_pass() {
        let a = entry("PRT-1", "A", "bracket.prt", false);
        let b = entry("PRT-1", "A", "bracket.drw", false);
        let s = ServerRevision {
            locked_by_me: false,
            inaccessible: false,
            dir: PathBuf::from("/ws/ROVER/PRT-1"),
            files: vec![
                server_file(&a, "conflict", Some(3)),
                server_file(&b, "outdated", Some(4)),
            ],
        };
        let out = run(
            &[a.clone(), b.clone()],
            &[(&a, disk(true, true, true)), (&b, disk(true, false, false))],
            &[(&a, s)],
        );
        assert!(out[0].compared);
        let states: Vec<_> = out[0].files.iter().map(|f| f.state.as_str()).collect();
        assert_eq!(states, ["outdated", "conflict"]);
        let conflict = &out[0].files[1];
        assert!(conflict.without_checkout);
        assert_eq!(conflict.server_version, Some(3));
        assert_eq!(conflict.base_version, Some(2));
        assert!(!out[0].files[0].without_checkout);
    }

    #[test]
    fn missing_and_unchanged_files() {
        let a = entry("PRT-1", "A", "bracket.prt", false);
        let b = entry("PRT-2", "B", "plate.prt", false);
        let out = run(
            &[a.clone(), b.clone()],
            &[
                (&a, disk(false, false, false)),
                (&b, disk(true, false, false)),
            ],
            &[],
        );
        assert_eq!(out.len(), 1, "an unchanged revision is not listed");
        assert_eq!(out[0].files[0].state, "missing");
        assert!(!out[0].files[0].without_checkout);
    }

    #[test]
    fn up_to_date_and_clash_from_the_server_are_left_out() {
        let a = entry("PRT-1", "A", "bracket.prt", true);
        let s = ServerRevision {
            locked_by_me: true,
            inaccessible: false,
            dir: PathBuf::new(),
            files: vec![
                server_file(&a, "up_to_date", Some(2)),
                server_file(&a, "clash", None),
            ],
        };
        let out = run(
            std::slice::from_ref(&a),
            &[(&a, disk(true, false, true))],
            &[(&a, s)],
        );
        assert!(out.is_empty());
    }

    #[test]
    fn server_order_puts_local_changes_and_checkouts_first() {
        let rest = entry("PRT-1", "A", "a.prt", false);
        let mine = entry("PRT-2", "A", "b.prt", true);
        let changed = entry("PRT-3", "A", "c.prt", false);
        let disk: HashMap<String, Disk> = [
            (layout::key_of(&rest.path), disk(true, false, false)),
            (layout::key_of(&mine.path), disk(true, false, true)),
            (layout::key_of(&changed.path), disk(true, true, true)),
        ]
        .into_iter()
        .collect();
        let order = server_order(&[rest.clone(), mine.clone(), changed.clone()], &disk);
        assert_eq!(
            order,
            vec![(key(&changed), 0), (key(&mine), 1), (key(&rest), 2)]
        );
    }

    fn rk(i: usize) -> RevKey {
        ("rover".into(), format!("prt-{i}"), "a".into())
    }

    #[test]
    fn pick_rotates_over_the_rest_and_keeps_changes_first() {
        let mut order = vec![(rk(100), 0), (rk(101), 1)];
        order.extend((0..5).map(|i| (rk(i), 2)));
        // room for 2 of the rest per scan: 0,1 – 2,3 – 4,0 – …
        let (a, next) = pick(&order, 0, 4);
        assert_eq!(a, vec![rk(100), rk(101), rk(0), rk(1)]);
        let (b, next) = pick(&order, next, 4);
        assert_eq!(b, vec![rk(100), rk(101), rk(2), rk(3)]);
        let (c, next) = pick(&order, next, 4);
        assert_eq!(c, vec![rk(100), rk(101), rk(4), rk(0)]);
        assert_eq!(next, 1);
        // everything fits: each revision once, whatever the cursor
        let (all, _) = pick(&order, 3, 100);
        assert_eq!(all.len(), 7);
        let unique: std::collections::BTreeSet<_> = all.iter().collect();
        assert_eq!(unique.len(), 7);
        // only changes: no room for the rest, the cursor stays in range
        let (few, next) = pick(&order, 2, 1);
        assert_eq!(few, vec![rk(100)]);
        assert_eq!(next, 2);
        assert_eq!(pick(&[], 9, 10), (vec![], 0));
    }

    #[test]
    fn an_unchecked_file_is_compared_first_but_never_listed_on_a_guess() {
        let e = entry("PRT-1", "A", "huge.prt", false);
        let unknown = Disk {
            exists: true,
            modified: None,
            writable: true,
        };
        let d: HashMap<String, Disk> = [(layout::key_of(&e.path), unknown.clone())]
            .into_iter()
            .collect();
        assert_eq!(
            server_order(std::slice::from_ref(&e), &d),
            vec![(key(&e), 0)]
        );
        let out = run(std::slice::from_ref(&e), &[(&e, unknown)], &[]);
        assert!(out.is_empty(), "not modified, no check-out offered");
    }

    #[test]
    fn file_cap_truncates() {
        let entries: Vec<Entry> = (0..5)
            .map(|i| entry(&format!("PRT-{i}"), "A", "p.prt", false))
            .collect();
        let disk: HashMap<String, Disk> = entries
            .iter()
            .map(|e| (layout::key_of(&e.path), disk(false, false, false)))
            .collect();
        let (out, cut) = classify(Path::new("/ws"), &entries, &disk, &ServerView::default(), 3);
        assert_eq!(out.len(), 3);
        assert!(cut);
    }

    #[test]
    fn a_failed_revision_is_listed_with_its_error() {
        let a = entry("PRT-1", "A", "bracket.prt", false);
        let errors: HashMap<RevKey, String> = [(key(&a), "server unreachable".to_string())]
            .into_iter()
            .collect();
        let disk: HashMap<String, Disk> = [(layout::key_of(&a.path), disk(true, false, false))]
            .into_iter()
            .collect();
        let view = ServerView {
            errors,
            ..ServerView::default()
        };
        let (out, _) = classify(Path::new("/ws"), &[a], &disk, &view, 10);
        assert_eq!(out[0].error.as_deref(), Some("server unreachable"));
        assert!(out[0].files.is_empty());
    }

    fn outdated(e: &Entry) -> ServerRevision {
        ServerRevision {
            locked_by_me: false,
            inaccessible: false,
            dir: PathBuf::new(),
            files: vec![server_file(e, "outdated", Some(3))],
        }
    }

    fn prints_of(entries: &[Entry], d: &[(&Entry, Disk)]) -> HashMap<RevKey, String> {
        let disk: HashMap<String, Disk> = d
            .iter()
            .map(|(e, d)| (layout::key_of(&e.path), d.clone()))
            .collect();
        fingerprints(entries, &disk)
    }

    #[test]
    fn an_outdated_file_stays_listed_when_the_window_moves_on() {
        // #593: scan 1 compares PRT-1 (outdated), scan 2 compares only PRT-2
        let a = entry("PRT-1", "A", "box.ipt", false);
        let b = entry("PRT-2", "A", "plate.ipt", false);
        let entries = [a.clone(), b.clone()];
        let d = disk(true, false, false);
        let prints = prints_of(&entries, &[(&a, d.clone()), (&b, d.clone())]);
        let mut memory = HashMap::new();
        let first: HashMap<RevKey, ServerRevision> = [(key(&a), outdated(&a))].into();
        assert!(remember(&mut memory, &prints, &first, 1_000).is_empty());
        let second: HashMap<RevKey, ServerRevision> = [(
            key(&b),
            ServerRevision {
                files: vec![server_file(&b, "up_to_date", Some(2))],
                ..outdated(&b)
            },
        )]
        .into();
        let earlier = remember(&mut memory, &prints, &second, 2_000);
        assert_eq!(earlier.keys().collect::<Vec<_>>(), vec![&key(&a)]);
        let disk: HashMap<String, Disk> = entries
            .iter()
            .map(|e| (layout::key_of(&e.path), d.clone()))
            .collect();
        let view = ServerView {
            compared: second,
            earlier,
            ..ServerView::default()
        };
        let (out, _) = classify(Path::new("/ws"), &entries, &disk, &view, 100);
        assert_eq!(out.len(), 1, "PRT-1 is still listed, PRT-2 is up to date");
        assert_eq!(out[0].item, "PRT-1");
        assert_eq!(out[0].files[0].state, "outdated");
        assert_eq!(out[0].files[0].server_version, Some(3));
        assert!(out[0].compared);
        assert_eq!(out[0].as_of, Some(1_000), "says when it was compared");
        // the third scan compares PRT-1 again: up to date now, nothing listed
        let third: HashMap<RevKey, ServerRevision> = [(
            key(&a),
            ServerRevision {
                files: vec![server_file(&a, "up_to_date", Some(3))],
                ..outdated(&a)
            },
        )]
        .into();
        let earlier = remember(&mut memory, &prints, &third, 3_000);
        let view = ServerView {
            compared: third,
            earlier,
            ..ServerView::default()
        };
        let (out, _) = classify(Path::new("/ws"), &entries, &disk, &view, 100);
        assert!(out.is_empty());
        assert_eq!(memory[&key(&a)].at_ms, 3_000);
    }

    fn current(version: i64, sha: &str) -> Current {
        Current {
            version,
            sha256: sha.into(),
            folder: None,
            filename: None,
        }
    }

    #[test]
    fn by_version_needs_newer_other_content() {
        let e = entry("PRT-1", "A", "box.ipt", false); // base v2, "aaa…"
        let same = disk(true, false, false);
        let newer = current(3, &"b".repeat(64));
        assert_eq!(by_version(&e, &same, &newer), Some("outdated"));
        assert_eq!(
            by_version(&e, &disk(true, true, true), &newer),
            Some("conflict"),
            "changed here and on the server"
        );
        // the server still has the base (also in another letter case)
        assert_eq!(by_version(&e, &same, &current(2, &"a".repeat(64))), None);
        assert_eq!(by_version(&e, &same, &current(3, &"A".repeat(64))), None);
        // no newer version: never outdated on a guess
        assert_eq!(by_version(&e, &same, &current(2, &"b".repeat(64))), None);
        // gone here (the local pass lists it) or not checkable here
        assert_eq!(by_version(&e, &disk(false, false, false), &newer), None);
        let unknown = Disk {
            exists: true,
            modified: None,
            writable: false,
        };
        assert_eq!(by_version(&e, &unknown, &newer), None);
    }

    #[test]
    fn current_versions_find_outdated_files_of_revisions_not_compared() {
        // #593: 3 revisions, only PRT-1 compared – PRT-2 is outdated, PRT-3
        // changed here and on the server, PRT-4 unchanged on the server
        let a = entry("PRT-1", "A", "a.ipt", false);
        let b = entry("PRT-2", "A", "b.ipt", false);
        let c = entry("PRT-3", "A", "c.ipt", false);
        let d = entry("PRT-4", "A", "d.ipt", false);
        let entries = [a.clone(), b.clone(), c.clone(), d.clone()];
        let disk: HashMap<String, Disk> = [
            (layout::key_of(&a.path), disk(true, false, false)),
            (layout::key_of(&b.path), disk(true, false, false)),
            (layout::key_of(&c.path), disk(true, true, true)),
            (layout::key_of(&d.path), disk(true, false, false)),
        ]
        .into();
        let newer = current(5, &"f".repeat(64));
        let view = ServerView {
            compared: [(
                key(&a),
                ServerRevision {
                    files: vec![server_file(&a, "up_to_date", Some(2))],
                    ..outdated(&a)
                },
            )]
            .into(),
            current: Some(
                [
                    // the server pass of PRT-1 is newer than this: it wins
                    (a.file_id.clone(), newer.clone()),
                    (b.file_id.clone(), newer.clone()),
                    (c.file_id.clone(), newer.clone()),
                    (d.file_id.clone(), current(2, &"a".repeat(64))),
                ]
                .into(),
            ),
            ..ServerView::default()
        };
        let (out, _) = classify(Path::new("/ws"), &entries, &disk, &view, 100);
        let rows: Vec<(&str, &str, Option<i64>, bool)> = out
            .iter()
            .map(|r| {
                let f = &r.files[0];
                (
                    r.item.as_str(),
                    f.state.as_str(),
                    f.server_version,
                    f.without_checkout,
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                ("PRT-2", "outdated", Some(5), false),
                ("PRT-3", "conflict", Some(5), true)
            ]
        );
        assert!(out.iter().all(|r| r.versions_checked && !r.compared));
        assert!(out.iter().all(|r| r.files.len() == 1), "no second row");
    }

    #[test]
    fn current_versions_update_an_earlier_result() {
        // remembered as outdated (v3); meanwhile v4 is on the server – and a
        // file remembered up to date has a newer version too
        let a = entry("PRT-1", "A", "a.ipt", false);
        let b = entry("PRT-1", "A", "b.ipt", false);
        let entries = [a.clone(), b.clone()];
        let same = disk(true, false, false);
        let disk: HashMap<String, Disk> = [
            (layout::key_of(&a.path), same.clone()),
            (layout::key_of(&b.path), same),
        ]
        .into();
        let earlier = Remembered {
            revision: ServerRevision {
                files: vec![
                    server_file(&a, "outdated", Some(3)),
                    server_file(&b, "up_to_date", Some(2)),
                ],
                ..outdated(&a)
            },
            at_ms: 1_000,
            fingerprint: String::new(),
        };
        let view = ServerView {
            earlier: [(key(&a), earlier)].into(),
            current: Some(
                [
                    (a.file_id.clone(), current(4, &"d".repeat(64))),
                    (b.file_id.clone(), current(3, &"e".repeat(64))),
                ]
                .into(),
            ),
            ..ServerView::default()
        };
        let (out, _) = classify(Path::new("/ws"), &entries, &disk, &view, 100);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].as_of, Some(1_000));
        assert!(out[0].versions_checked);
        let files: Vec<(&str, &str, Option<i64>)> = out[0]
            .files
            .iter()
            .map(|f| (f.name.as_str(), f.state.as_str(), f.server_version))
            .collect();
        assert_eq!(
            files,
            [
                ("a.ipt", "outdated", Some(4)),
                ("b.ipt", "outdated", Some(3))
            ]
        );
        // without the current versions (an older server) the earlier result alone
        let view = ServerView {
            current: None,
            ..view
        };
        let (out, _) = classify(Path::new("/ws"), &entries, &disk, &view, 100);
        assert_eq!(out[0].files.len(), 1);
        assert!(!out[0].versions_checked);
    }

    #[test]
    fn file_ids_are_checked_before_they_are_sent() {
        assert!(is_file_id("0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b"));
        assert!(!is_file_id("id-box.ipt"));
        assert!(!is_file_id(""));
        assert!(!is_file_id("0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5g"));
        assert!(!is_file_id("0190a1b2c-3d4-7e5f-8a9b-0c1d2e3f4a5b"));
    }

    /// A fake server for one request: answers `status` with `body` and hands
    /// back the request it read (head and body).
    async fn answer_once(
        status: &'static str,
        body: &'static str,
    ) -> (Api, tokio::task::JoinHandle<String>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut raw = Vec::new();
            let mut buf = [0u8; 8192];
            loop {
                let n = sock.read(&mut buf).await.unwrap();
                if n == 0 {
                    break;
                }
                raw.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&raw);
                if let Some((head, rest)) = text.split_once("\r\n\r\n") {
                    let length = head
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().parse::<usize>().unwrap())
                        })
                        .unwrap_or(0);
                    if rest.len() >= length {
                        break;
                    }
                }
            }
            let response = format!(
                "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            sock.write_all(response.as_bytes()).await.unwrap();
            String::from_utf8_lossy(&raw).to_string()
        });
        let api = Api {
            client: reqwest::Client::new(),
            base: format!("http://{addr}"),
            token: Some("fake-test-token".into()),
        };
        (api, server)
    }

    const FILE_A: &str = "0190A1B2-C3D4-7E5F-8A9B-0C1D2E3F4A5B";
    const FILE_B: &str = "0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5c";

    fn tracked() -> Vec<Entry> {
        let mut a = entry("PRT-1", "A", "box.ipt", false);
        a.file_id = FILE_A.into();
        let mut b = entry("PRT-2", "A", "lid.ipt", false);
        b.file_id = FILE_B.into();
        // a copy of the same file elsewhere and a file without a server id
        let mut again = a.clone();
        again.path = "elsewhere/box.ipt".into();
        let local = entry("PRT-3", "A", "notes.txt", false);
        vec![a, b, again, local]
    }

    /// Mixed versions (#593): an older server has no `POST /files/current`
    /// (`/files/{id}` takes no POST there, so axum answers 405), and a proxy or
    /// a refusal (a read-only token: 403) may answer anything else. The app
    /// then goes on without the version check instead of failing the scan.
    #[tokio::test]
    async fn an_older_server_without_the_route_leaves_the_version_check_out() {
        for (status, body) in [
            ("405 Method Not Allowed", ""),
            (
                "404 Not Found",
                r#"{"error":{"code":"not_found","message":"Not found"}}"#,
            ),
            (
                "403 Forbidden",
                r#"{"error":{"code":"forbidden","message":"Read-only token"}}"#,
            ),
            ("200 OK", "<html>a sign-in page of a proxy</html>"),
            ("200 OK", r#"{"items":[]}"#),
        ] {
            let (api, server) = answer_once(status, body).await;
            assert!(
                current_versions(&api, &tracked()).await.is_none(),
                "{status} {body}"
            );
            server.await.unwrap();
        }
    }

    /// The request is the one this server reads (`{ids: [uuid]}`, each id
    /// once, lower case, no local ids), and its answer becomes the map.
    #[tokio::test]
    async fn this_server_answers_the_versions_of_the_files() {
        let (api, server) = answer_once(
            "200 OK",
            r#"{"files":[{"id":"0190A1B2-C3D4-7E5F-8A9B-0C1D2E3F4A5B","version":3,"sha256":"BBBB","folder":"Electronics","filename":"box.ipt"},{"id":"x","version":"2"}]}"#,
        )
        .await;
        let current = current_versions(&api, &tracked()).await.expect("answer");
        let raw = server.await.unwrap();
        assert!(raw.starts_with("POST /api/v1/files/current "), "{raw}");
        assert!(raw
            .to_ascii_lowercase()
            .contains("authorization: bearer fake-test-token"));
        let body = raw.split_once("\r\n\r\n").unwrap().1;
        let sent: serde_json::Value = serde_json::from_str(body).unwrap();
        assert_eq!(
            sent,
            serde_json::json!({ "ids": [FILE_A.to_lowercase(), FILE_B] })
        );
        // a file the server left out (hidden, deleted) is not in the map
        assert_eq!(current.len(), 1);
        assert_eq!(
            current.get(&FILE_A.to_lowercase()),
            Some(&Current {
                version: 3,
                sha256: "bbbb".into(),
                folder: Some("Electronics".into()),
                filename: Some("box.ipt".into()),
            })
        );
    }

    /// #593 (`GCU_Plate.ipt`): a file moved or renamed on the server after
    /// this computer fetched it. Its copy is at the old place: it is listed
    /// as *moved* at the new place – never *Not in working folder* – and a
    /// left-over copy beside the one at the new place is not listed at all
    /// (also not as outdated: a Get never updates it).
    #[test]
    fn a_file_moved_on_the_server_is_listed_as_moved() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let mut plate = entry("PRT-1", "A", "GCU_Plate.ipt", false);
        plate.path = "ROVER/Old/GCU_Plate.ipt".into();
        let mut cover = entry("PRT-2", "A", "Cover.ipt", false);
        cover.path = "ROVER/Old/Cover.ipt".into();
        // PRT-3: moved, then fetched again – the old copy stayed behind
        let mut old = entry("PRT-3", "A", "Arm.ipt", false);
        old.path = "ROVER/Old/Arm.ipt".into();
        let mut new = old.clone();
        new.path = "ROVER/Arms/Arm.ipt".into();
        new.version = 3;
        std::fs::create_dir_all(root.join("ROVER/Arms")).unwrap();
        std::fs::write(root.join("ROVER/Arms/Arm.ipt"), b"v3").unwrap();
        // PRT-4: moved on the server, and the copy here was deleted too
        let mut gone = entry("PRT-4", "A", "Gone.ipt", false);
        gone.path = "ROVER/Old/Gone.ipt".into();
        let entries = [
            plate.clone(),
            cover.clone(),
            old.clone(),
            new.clone(),
            gone.clone(),
        ];
        let mut disk: HashMap<String, Disk> = entries
            .iter()
            .map(|e| (layout::key_of(&e.path), disk(true, false, false)))
            .collect();
        // the left-over of PRT-3 was deleted: no "Not in working folder"
        // for the old place either
        let deleted = Disk {
            exists: false,
            modified: Some(false),
            writable: false,
        };
        disk.insert(layout::key_of(&old.path), deleted.clone());
        disk.insert(layout::key_of(&gone.path), deleted);
        let at = |c: Current, folder: &str, name: &str| Current {
            folder: Some(folder.into()),
            filename: Some(name.into()),
            ..c
        };
        let view = ServerView {
            current: Some(
                [
                    // moved, same content
                    (
                        plate.file_id.to_lowercase(),
                        at(current(2, &plate.sha256), "Electronics", "GCU_Plate.ipt"),
                    ),
                    // renamed and changed
                    (
                        cover.file_id.to_lowercase(),
                        at(current(4, &"c".repeat(64)), "Old", "Cover plate.ipt"),
                    ),
                    // a newer version than the left-over copy has
                    (
                        old.file_id.to_lowercase(),
                        at(current(3, &"d".repeat(64)), "Arms", "Arm.ipt"),
                    ),
                    (
                        gone.file_id.to_lowercase(),
                        at(current(2, &gone.sha256), "Electronics", "Gone.ipt"),
                    ),
                ]
                .into(),
            ),
            ..ServerView::default()
        };
        let (out, _) = classify(root, &entries, &disk, &view, 100);
        // item, state, path, moved from, server version
        type Row<'a> = (&'a str, &'a str, &'a str, Option<&'a str>, Option<i64>);
        let rows: Vec<Row<'_>> = out
            .iter()
            .flat_map(|r| {
                r.files.iter().map(move |f| {
                    (
                        r.item.as_str(),
                        f.state.as_str(),
                        f.path.as_str(),
                        f.moved_from.as_deref(),
                        f.server_version,
                    )
                })
            })
            .collect();
        assert_eq!(
            rows,
            [
                (
                    "PRT-1",
                    "moved",
                    "ROVER/Electronics/GCU_Plate.ipt",
                    Some("ROVER/Old/GCU_Plate.ipt"),
                    Some(2)
                ),
                (
                    "PRT-2",
                    "moved",
                    "ROVER/Old/Cover plate.ipt",
                    Some("ROVER/Old/Cover.ipt"),
                    Some(4)
                ),
                // missing where it belongs now, not at its old place
                (
                    "PRT-4",
                    "missing",
                    "ROVER/Electronics/Gone.ipt",
                    None,
                    Some(2)
                ),
            ]
        );
        assert_eq!(out[1].files[0].name, "Cover plate.ipt");

        // a server that does not send the place: as before (#594) – the
        // local pass's missing copies, nothing moved
        let plain = ServerView {
            current: Some([(plate.file_id.to_lowercase(), current(2, &plate.sha256))].into()),
            ..ServerView::default()
        };
        let before: Vec<(String, String, String)> = classify(root, &entries, &disk, &plain, 100)
            .0
            .iter()
            .flat_map(|r| {
                r.files
                    .iter()
                    .map(|f| (r.item.clone(), f.state.clone(), f.path.clone()))
            })
            .collect();
        assert_eq!(
            before,
            [
                (
                    "PRT-3".to_string(),
                    "missing".to_string(),
                    "ROVER/Old/Arm.ipt".to_string()
                ),
                (
                    "PRT-4".to_string(),
                    "missing".to_string(),
                    "ROVER/Old/Gone.ipt".to_string()
                ),
            ]
        );
    }

    /// The server pass's *moved* (Workspace status) reaches the list with the
    /// copy's place, and a remembered one holds only while the copy is still
    /// at its old place and nothing is at the new one.
    #[test]
    fn a_moved_file_of_the_server_pass_keeps_its_old_place() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("ROVER/Old")).unwrap();
        std::fs::write(root.join("ROVER/Old/GCU_Plate.ipt"), b"x").unwrap();
        let mut e = entry("PRT-1", "A", "GCU_Plate.ipt", false);
        e.path = "ROVER/Old/GCU_Plate.ipt".into();
        let moved = ServerFile {
            path: "ROVER/Electronics/GCU_Plate.ipt".into(),
            moved_from: Some(e.path.clone()),
            ..server_file(&e, "moved", Some(2))
        };
        let revision = ServerRevision {
            files: vec![moved],
            ..outdated(&e)
        };
        let out = run(
            std::slice::from_ref(&e),
            &[(&e, disk(true, false, false))],
            &[(&e, revision.clone())],
        );
        let f = &out[0].files[0];
        assert_eq!(f.state, "moved");
        assert_eq!(f.moved_from.as_deref(), Some("ROVER/Old/GCU_Plate.ipt"));
        assert!(!f.writable && !f.without_checkout);

        let remembered = |revision: ServerRevision| Remembered {
            revision,
            at_ms: 1,
            fingerprint: String::new(),
        };
        let kept = still_on_disk(root, remembered(revision.clone()));
        assert_eq!(kept.revision.files.len(), 1);
        // Get moved it: the new place has it now
        std::fs::create_dir_all(root.join("ROVER/Electronics")).unwrap();
        std::fs::write(root.join("ROVER/Electronics/GCU_Plate.ipt"), b"x").unwrap();
        assert!(still_on_disk(root, remembered(revision.clone()))
            .revision
            .files
            .is_empty());
        // or the old copy was deleted here
        std::fs::remove_file(root.join("ROVER/Electronics/GCU_Plate.ipt")).unwrap();
        std::fs::remove_file(root.join("ROVER/Old/GCU_Plate.ipt")).unwrap();
        assert!(still_on_disk(root, remembered(revision))
            .revision
            .files
            .is_empty());
    }

    #[test]
    fn get_latest_or_a_change_drops_the_earlier_result() {
        let a = entry("PRT-1", "A", "box.ipt", false);
        let before = prints_of(std::slice::from_ref(&a), &[(&a, disk(true, false, false))]);
        let mut memory = HashMap::new();
        let first: HashMap<RevKey, ServerRevision> = [(key(&a), outdated(&a))].into();
        remember(&mut memory, &before, &first, 1_000);
        let none = HashMap::new();
        // nothing changed: the earlier result holds
        assert_eq!(remember(&mut memory, &before, &none, 2_000).len(), 1);
        // Get latest: state.json has the new base version
        let mut fetched = a.clone();
        fetched.version = 3;
        let after = prints_of(
            std::slice::from_ref(&fetched),
            &[(&fetched, disk(true, false, false))],
        );
        assert!(remember(&mut memory, &after, &none, 3_000).is_empty());
        assert!(memory.is_empty(), "forgotten");
        // changed on the disk since the comparison: forgotten as well
        remember(&mut memory, &before, &first, 4_000);
        let changed = prints_of(std::slice::from_ref(&a), &[(&a, disk(true, true, true))]);
        assert!(remember(&mut memory, &changed, &none, 5_000).is_empty());
        // no longer tracked: forgotten
        remember(&mut memory, &before, &first, 6_000);
        assert!(remember(&mut memory, &HashMap::new(), &none, 7_000).is_empty());
        assert!(memory.is_empty());
    }

    #[test]
    fn fingerprints_group_by_revision_and_ignore_the_order() {
        let a = entry("PRT-1", "A", "a.ipt", false);
        let b = entry("PRT-1", "A", "b.ipt", false);
        let c = entry("PRT-2", "A", "c.ipt", false);
        let d = disk(true, false, false);
        let one = prints_of(
            &[a.clone(), b.clone(), c.clone()],
            &[(&a, d.clone()), (&b, d.clone()), (&c, d.clone())],
        );
        let other = prints_of(
            &[c.clone(), b.clone(), a.clone()],
            &[(&a, d.clone()), (&b, d.clone()), (&c, d.clone())],
        );
        assert_eq!(one, other);
        assert_eq!(one.len(), 2);
        let mut mine = a.clone();
        mine.checked_out = true;
        let checked_out = prints_of(&[mine.clone(), b.clone()], &[(&mine, d.clone()), (&b, d)]);
        assert_ne!(checked_out[&key(&a)], one[&key(&a)], "a check-out counts");
    }

    #[test]
    fn an_earlier_result_follows_the_disk_for_new_and_missing_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("ROVER/PRT-1")).unwrap();
        std::fs::write(root.join("ROVER/PRT-1/back.ipt"), b"x").unwrap();
        let file = |name: &str, state: &str| ServerFile {
            name: name.into(),
            path: format!("ROVER/PRT-1/{name}"),
            state: state.into(),
            server_version: None,
            base_version: None,
            read_only: false,
            moved_from: None,
            moved_locally_from: None,
        };
        let r = Remembered {
            revision: ServerRevision {
                locked_by_me: false,
                inaccessible: false,
                dir: PathBuf::new(),
                files: vec![
                    file("gone.step", "new"),
                    file("back.ipt", "missing"),
                    file("still.ipt", "missing"),
                    file("old.ipt", "outdated"),
                ],
            },
            at_ms: 1,
            fingerprint: String::new(),
        };
        let names: Vec<String> = still_on_disk(root, r)
            .revision
            .files
            .into_iter()
            .map(|f| f.name)
            .collect();
        assert_eq!(names, ["still.ipt", "old.ipt"]);
    }

    #[test]
    fn local_pass_reads_the_disk() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("ROVER/PRT-1")).unwrap();
        let same = b"0123456789";
        std::fs::write(root.join("ROVER/PRT-1/same.prt"), same).unwrap();
        std::fs::write(root.join("ROVER/PRT-1/bigger.prt"), b"01234567890123").unwrap();
        let mut state = State::default();
        let mut add = |name: &str, sha: String| {
            let mut e = entry("PRT-1", "A", name, false);
            e.sha256 = sha;
            state.insert(e);
        };
        // same size, other time → hashed: the content equals the base
        add("same.prt", hex::encode(Sha256::digest(same)));
        add("bigger.prt", "b".repeat(64));
        add("gone.prt", "c".repeat(64));
        let pass = local_pass(root, &state, Limits::default());
        assert!(!pass.truncated);
        let get = |name: &str| pass.disk[&layout::key_of(&format!("ROVER/PRT-1/{name}"))].clone();
        assert!(get("same.prt").exists && get("same.prt").modified == Some(false));
        assert_eq!(get("bigger.prt").modified, Some(true));
        assert!(!get("gone.prt").exists);
        let small = local_pass(
            root,
            &state,
            Limits {
                entries: 2,
                files: 10,
            },
        );
        assert!(small.truncated);
        assert_eq!(small.entries.len(), 2);
    }
    #[test]
    fn a_file_of_my_check_out_moved_by_hand_is_listed_at_its_new_place() {
        let e = entry("PRT-1", "A", "bracket.ipt", true);
        let loose = entry("PRT-1", "A", "gone.ipt", true);
        let disk: HashMap<String, Disk> = [
            (layout::key_of(&e.path), disk(false, false, false)),
            (layout::key_of(&loose.path), disk(false, false, false)),
        ]
        .into();
        let view = ServerView {
            by_hand: [(
                layout::key_of(&e.path),
                crate::localmove::LocalMove {
                    from: e.path.clone(),
                    to: "ROVER/frame/bracket.ipt".into(),
                    folder: "frame".into(),
                    on_disk: vec!["ROVER/frame/bracket.ipt".into()],
                },
            )]
            .into(),
            ..ServerView::default()
        };
        let (out, _) = classify(
            Path::new("/ws"),
            &[e.clone(), loose.clone()],
            &disk,
            &view,
            100,
        );
        let files: Vec<(&str, &str, Option<&str>)> = out[0]
            .files
            .iter()
            .map(|f| {
                (
                    f.path.as_str(),
                    f.state.as_str(),
                    f.moved_locally_from.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            files,
            [
                (
                    "ROVER/frame/bracket.ipt",
                    "moved_locally",
                    Some("ROVER/PRT-1/bracket.ipt")
                ),
                ("ROVER/PRT-1/gone.ipt", "missing", None),
            ]
        );
        assert!(SHOWN.contains(&"moved_locally"));
    }
}
