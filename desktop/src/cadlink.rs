//! The link to the TeamCraft add-ins inside CAD programs – Autodesk Inventor
//! first (plugins/cad-addins, docs/src/research/cad-addins.md).
//!
//! An add-in runs inside the CAD program and holds **no token**: it tells
//! this app which documents are open and what happens to them, and asks it
//! to act (check out, check in, get latest, show). This app answers with the
//! TeamCraft state of each open file and decides what the add-in shows –
//! whether a change is safe, why not, whether a check-out could help – so
//! the rules live in one place.
//!
//! Channel: newline-delimited JSON (protocol `teamcraft.cad`, version 1,
//! plugins/cad-addins/protocol/README.md) over a per-user local channel
//! that the operating system guards – a named pipe
//! `\\.\pipe\teamcraft-cad-<user SID>` whose only access entry is the user
//! (Windows), a Unix socket `cad.sock` in a `0700` folder of the user
//! (`$XDG_RUNTIME_DIR/teamcraft`, else the temporary folder). No secret on
//! disk, no TCP port.
//!
//! Requests are **untrusted intents**: only the known actions, only files of
//! this working folder that came from TeamCraft, lines of at most 16 KiB.
//! Nothing runs on an intent alone – the user interface asks (check out),
//! opens its own dialog (check in, get latest) or only shows (show), like
//! the SolidCraft bridge (src/scbridge.rs).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::{
    AsyncBufRead, AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt,
};
use tokio::sync::{mpsc, Notify};

use crate::layout::{self, Entry};
use crate::workspace::Status;

/// The protocol's name in `hello` and `welcome`.
pub const SCHEMA: &str = "teamcraft.cad";
/// The major version this app speaks.
pub const VERSION: u64 = 1;
/// Longest line either side sends.
pub const MAX_LINE: usize = 16 * 1024;
/// Paths per `watch` message (an assembly sends several).
pub const MAX_BATCH: usize = 64;
/// Paths one add-in may watch.
pub const MAX_WATCHED: usize = 4096;
/// Longest path (bytes).
pub const MAX_PATH: usize = 2048;
/// Add-ins connected at the same time.
pub const MAX_CLIENTS: usize = 8;
/// What an add-in may ask for.
pub const ACTIONS: [&str; 4] = ["check_out", "check_in", "get_latest", "show"];
/// What an add-in reports.
pub const EVENTS: [&str; 6] = [
    "opened",
    "first_change",
    "saved",
    "saved_as",
    "renamed",
    "closed",
];
/// Every watched file is looked at again this often.
const FULL_REFRESH: Duration = Duration::from_secs(60);
/// Longest wait for the server per revision.
const SERVER_WAIT: Duration = Duration::from_secs(15);
/// Revisions asked about at once in one round: an assembly with hundreds
/// of parts gets its states in a fraction of the time one after the other
/// took, and the server sees at most this many requests of the round at a
/// time.
const SERVER_PARALLEL: usize = 6;
/// Lines queued for one add-in: a whole round (one `state` per watched
/// file) and the answers to its requests fit, so a large assembly loses no
/// state to a full queue; only an add-in that stopped reading does.
const QUEUE: usize = MAX_WATCHED + 64;

// ---------------------------------------------------------------------------
// Messages from an add-in
// ---------------------------------------------------------------------------

/// A line from an add-in, checked.
#[derive(Clone, Debug, PartialEq)]
pub enum Incoming {
    Hello {
        cad: String,
        cad_version: String,
        addin_version: String,
    },
    Watch {
        add: Vec<String>,
        remove: Vec<String>,
    },
    Event {
        kind: String,
        path: String,
        old_path: Option<String>,
    },
    Intent {
        id: u64,
        action: String,
        path: String,
    },
    Ping,
    /// A type from a newer add-in: ignored.
    Other(String),
}

/// Why a line is refused; `fatal` ends the connection (a `hello` this app
/// cannot speak).
#[derive(Clone, Debug, PartialEq)]
pub struct Refused {
    pub text: String,
    pub fatal: bool,
}

fn refused(text: impl Into<String>) -> Refused {
    Refused {
        text: text.into(),
        fatal: false,
    }
}

/// A short text field: at most `max` characters, control characters dropped.
fn short(v: &Value, max: usize) -> String {
    v.as_str()
        .unwrap_or("")
        .chars()
        .filter(|c| !c.is_control())
        .take(max)
        .collect()
}

fn path_of(v: &Value) -> Result<String, Refused> {
    let p = v.as_str().ok_or_else(|| refused("no path"))?;
    if p.is_empty() {
        return Err(refused("empty path"));
    }
    if p.len() > MAX_PATH || p.chars().any(char::is_control) {
        return Err(refused("not a usable path"));
    }
    Ok(p.to_string())
}

fn paths_of(v: &Value) -> Result<Vec<String>, Refused> {
    let Some(list) = v.as_array() else {
        return Ok(Vec::new());
    };
    if list.len() > MAX_BATCH {
        return Err(refused(format!(
            "more than {MAX_BATCH} paths in one message"
        )));
    }
    list.iter().map(path_of).collect()
}

/// Reads one line of an add-in. Unknown fields are ignored, unknown types
/// too (`Other`); everything else that does not fit is refused.
pub fn parse(line: &str) -> Result<Incoming, Refused> {
    if line.len() > MAX_LINE {
        return Err(refused("message too long"));
    }
    let v: Value = serde_json::from_str(line).map_err(|_| refused("not JSON"))?;
    let t = v["t"].as_str().ok_or_else(|| refused("no message type"))?;
    match t {
        "hello" => {
            let fatal = |text: String| Refused { text, fatal: true };
            if v["schema"] != SCHEMA {
                return Err(fatal("not a TeamCraft CAD add-in".into()));
            }
            match v["version"].as_u64() {
                Some(VERSION) => {}
                Some(n) if n > VERSION => {
                    return Err(fatal(format!(
                        "This add-in speaks protocol version {n} – update TeamCraft."
                    )))
                }
                Some(n) => {
                    return Err(fatal(format!(
                        "This add-in speaks protocol version {n} – update the add-in."
                    )))
                }
                None => return Err(fatal("no version".into())),
            }
            Ok(Incoming::Hello {
                cad: short(&v["cad"], 32),
                cad_version: short(&v["cad_version"], 32),
                addin_version: short(&v["addin_version"], 32),
            })
        }
        "watch" => Ok(Incoming::Watch {
            add: paths_of(&v["add"])?,
            remove: paths_of(&v["remove"])?,
        }),
        "event" => {
            let kind = v["kind"].as_str().unwrap_or("");
            if !EVENTS.contains(&kind) {
                return Err(refused(format!("unknown event {kind:?}")));
            }
            let old_path = match &v["old_path"] {
                Value::Null => None,
                p => Some(path_of(p)?),
            };
            Ok(Incoming::Event {
                kind: kind.into(),
                path: path_of(&v["path"])?,
                old_path,
            })
        }
        "intent" => {
            let id = v["id"].as_u64().ok_or_else(|| refused("no id"))?;
            let action = v["action"].as_str().unwrap_or("");
            if !ACTIONS.contains(&action) {
                return Err(refused(format!("unknown action {action:?}")));
            }
            Ok(Incoming::Intent {
                id,
                action: action.into(),
                path: path_of(&v["path"])?,
            })
        }
        "ping" => Ok(Incoming::Ping),
        other => Ok(Incoming::Other(short(&Value::from(other), 32))),
    }
}

// ---------------------------------------------------------------------------
// What this app answers
// ---------------------------------------------------------------------------

/// Everything the state of one open file is made of.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Facts {
    pub item: String,
    pub revision: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub project: Option<String>,
    /// `in_work`, `in_review`, `released`, `obsolete` (unknown offline).
    #[serde(default)]
    pub lifecycle: Option<String>,
    /// The user holds the check-out.
    #[serde(default)]
    pub lock_me: bool,
    /// Who holds the check-out (also when it is the user).
    #[serde(default)]
    pub lock_by: Option<String>,
    /// The file compared with the server: `up_to_date`, `modified`,
    /// `outdated`, `conflict`, `new`, `missing`, `clash`, `moved`.
    #[serde(default)]
    pub file: Option<String>,
    /// `moved`: where the server has the file now (relative to the working
    /// folder) – it was moved or renamed on the server since this copy was
    /// fetched; a Get moves the copy there (#593, `follow.rs`).
    #[serde(default)]
    pub moved_to: Option<String>,
    /// The item's newest revision, when it is newer than this one.
    #[serde(default)]
    pub latest: Option<String>,
    /// Somebody released the user's check-out (changes are kept).
    #[serde(default)]
    pub released_by: Option<String>,
    /// The server did not answer: what the working folder knows.
    #[serde(default)]
    pub offline: bool,
}

/// May the user change the file, and if not, why and can a check-out help?
#[derive(Clone, Debug, PartialEq)]
pub struct Edit {
    pub ok: bool,
    pub why: Option<String>,
    pub check_out: bool,
}

/// The label of a lifecycle state, as everywhere in TeamCraft
/// (shared/test-vectors/labels.json).
pub fn lifecycle_label(state: &str) -> String {
    match state {
        "in_work" => "WIP".into(),
        "in_review" => "In Review".into(),
        "released" => "Released".into(),
        "obsolete" => "Obsolete".into(),
        other => other
            .split('_')
            .filter(|w| !w.is_empty())
            .map(|w| {
                let mut c = w.chars();
                c.next()
                    .map(|f| f.to_uppercase().chain(c).collect::<String>())
                    .unwrap_or_default()
            })
            .collect::<Vec<_>>()
            .join(" "),
    }
}

/// The rule the add-in warns by: changing a file is safe only while the user
/// holds the check-out of its revision – the server's own rule
/// (`revisions::ensure_editable`), told before the work is done.
pub fn edit_rule(f: &Facts) -> Edit {
    let label = format!("{}/{}", f.item, f.revision);
    let no = |why: String, check_out: bool| Edit {
        ok: false,
        why: Some(why),
        check_out,
    };
    if let Some(by) = &f.released_by {
        return no(
            format!(
                "{by} released your check-out of {label}. Your changes are kept on this \
                 computer – check it out again before you go on."
            ),
            !f.offline,
        );
    }
    if f.lock_me {
        return Edit {
            ok: true,
            why: None,
            check_out: false,
        };
    }
    if let Some(state) = f.lifecycle.as_deref().filter(|s| *s != "in_work") {
        let state = lifecycle_label(state);
        return no(
            match &f.latest {
                Some(latest) => {
                    format!(
                        "{label} is {state} and cannot be changed – revision {latest} is newer."
                    )
                }
                None => format!(
                    "{label} is {state} and cannot be changed – make a new revision in \
                     TeamCraft to change it."
                ),
            },
            false,
        );
    }
    if let Some(by) = &f.lock_by {
        return no(
            format!("{label} is checked out by {by} – changes you make here cannot be checked in."),
            false,
        );
    }
    if f.offline {
        return no(
            format!(
                "{label} is not checked out by you, as far as this computer knows (no \
                 connection to the server)."
            ),
            false,
        );
    }
    no(
        format!(
            "{label} is not checked out. Check it out before you change it – otherwise your \
             changes cannot be checked in."
        ),
        true,
    )
}

/// The one line the add-in shows for a file.
pub fn summary(f: &Facts) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(state) = &f.lifecycle {
        parts.push(lifecycle_label(state));
    }
    let editable = f.lifecycle.as_deref().is_none_or(|s| s == "in_work");
    if let Some(by) = &f.released_by {
        parts.push(format!("Check-out released by {by}"));
    } else if f.lock_me {
        parts.push("Checked out by you".into());
    } else if let Some(by) = &f.lock_by {
        parts.push(format!("Checked out by {by}"));
    } else if editable {
        parts.push("Not checked out".into());
    }
    let file = match f.file.as_deref() {
        Some("modified") => Some("Changed on this computer".to_string()),
        Some("outdated") => Some("Newer version on the server".into()),
        Some("conflict") => Some("Changed here and on the server".into()),
        Some("new") => Some("Not checked in yet".into()),
        Some("missing") => Some("Missing on this computer".into()),
        // #593: Get moves the copy, with its changes – not while a CAD
        // program has it open
        Some("moved") => Some(match &f.moved_to {
            Some(to) => format!(
                "Moved on the server to {to} – close it, then Get latest moves your copy there"
            ),
            None => "Moved on the server – close it, then Get latest moves your copy".into(),
        }),
        Some("moved_locally") => {
            Some("Moved on this computer – the check-in moves it on the server too".into())
        }
        _ => None,
    };
    parts.extend(file);
    if let Some(latest) = &f.latest {
        parts.push(format!("Revision {latest} is newer"));
    }
    if f.offline {
        parts.push("No connection to the server".into());
    }
    parts.join(" · ")
}

fn edit_json(e: &Edit) -> Value {
    json!({ "ok": e.ok, "why": e.why, "check_out": e.check_out })
}

/// `state` of a file of this working folder that came from TeamCraft.
/// `path` is the add-in's own spelling, sent back unchanged.
pub fn state_message(path: &str, f: &Facts) -> Value {
    let lock =
        (f.lock_me || f.lock_by.is_some()).then(|| json!({ "me": f.lock_me, "by": f.lock_by }));
    json!({
        "t": "state",
        "path": path,
        "item": f.item,
        "revision": f.revision,
        "name": f.name,
        "project": f.project,
        "lifecycle": f.lifecycle,
        "lock": lock,
        "file": f.file,
        "latest": f.latest,
        "offline": f.offline,
        "edit": edit_json(&edit_rule(f)),
        "summary": summary(f),
    })
}

/// Where a file the add-in names is, seen from this working folder.
#[derive(Clone, Debug, PartialEq)]
pub enum Located {
    /// Not below the working folder (or in its `.teamcraft` folder).
    Outside,
    /// In the working folder, but not from TeamCraft.
    New,
    /// A file of a revision.
    Tracked(Box<Entry>),
}

/// `state` of a file that is not from TeamCraft: nothing to protect.
pub fn unmanaged_message(path: &str, kind: &str) -> Value {
    let summary = if kind == "new" {
        "New file – not in TeamCraft yet"
    } else {
        "Not in your TeamCraft working folder"
    };
    json!({
        "t": "state",
        "path": path,
        "unmanaged": kind,
        "summary": summary,
        "edit": { "ok": true, "why": null, "check_out": false },
    })
}

pub fn welcome(user: Option<&str>, server_reachable: bool) -> Value {
    json!({
        "t": "welcome",
        "schema": SCHEMA,
        "version": VERSION,
        "signed_in": user.is_some(),
        "user": user,
        "server_reachable": server_reachable,
    })
}

pub fn intent_ack(id: u64, ok: bool, text: &str) -> Value {
    json!({ "t": "intent_ack", "id": id, "ok": ok, "text": text })
}

pub fn error(text: &str, fatal: bool) -> Value {
    json!({ "t": "error", "text": text, "fatal": fatal })
}

/// What the add-in says after this app took an intent.
pub fn taken_text(action: &str) -> &'static str {
    match action {
        "check_out" => "Confirm the check-out in the TeamCraft window.",
        "check_in" => "Check in from the TeamCraft window.",
        "get_latest" => "Choose what to get in the TeamCraft window.",
        _ => "Shown in TeamCraft.",
    }
}

/// The file name for messages (the last part of either separator).
fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

/// Finds the file `path` (as the add-in spells it) in the working folder.
pub fn locate(root: &Path, state: &layout::State, path: &str) -> Located {
    let p = Path::new(path);
    if !p.is_absolute() {
        return Located::Outside;
    }
    let Some(rel) = layout::rel_below(root, p) else {
        return Located::Outside;
    };
    let parts: Vec<&str> = rel.split('/').collect();
    if parts.iter().any(|s| *s == ".." || *s == ".")
        || parts
            .first()
            .is_some_and(|s| s.eq_ignore_ascii_case(layout::STATE_DIR))
    {
        return Located::Outside;
    }
    match state.get(&rel) {
        Some(entry) => Located::Tracked(Box::new(entry.clone())),
        // a file of the user's check-out moved here in the file manager: the
        // check-in moves it on the server too
        None => match crate::localmove::moved_here(root, state, &rel) {
            Some(entry) => Located::Tracked(Box::new(entry)),
            None => Located::New,
        },
    }
}

/// An intent of an add-in that this app takes: the user interface acts on
/// it (event `cad-request`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Request {
    pub action: String,
    pub item: String,
    pub revision: String,
    pub project: Option<String>,
    /// The file's place in the working folder (`/` separated).
    pub file: String,
    /// The CAD program that asks (`inventor`), from its `hello`.
    pub program: String,
}

/// Checks an intent: a known action on a file of this working folder that
/// came from TeamCraft. `Err` is the text the add-in shows.
pub fn check_intent(
    root: &Path,
    state: &layout::State,
    action: &str,
    path: &str,
    program: &str,
) -> Result<Request, String> {
    if !ACTIONS.contains(&action) {
        return Err(format!("TeamCraft does not know the action {action:?}."));
    }
    let name = file_name(path);
    match locate(root, state, path) {
        Located::Outside => Err(format!("{name} is not in your TeamCraft working folder.")),
        Located::New => Err(format!(
            "{name} is not in TeamCraft yet – add it in TeamCraft (New on this computer)."
        )),
        Located::Tracked(e) => Ok(Request {
            action: action.into(),
            item: e.item,
            revision: e.revision,
            project: e.project,
            file: e.path,
            program: program.into(),
        }),
    }
}

/// The facts of a tracked file from the server's answers: the revision's
/// status (lock, file states, released check-out) and the item with its
/// revisions (`GET /items/{number}`: lifecycle state, name, newest code).
pub fn facts_from(entry: &Entry, status: &Status, item: Option<&Value>) -> Facts {
    let key = layout::key_of(&entry.path);
    // a copy the server moved away from here (#593): the status lists the
    // file at its new place, with this place as `moved_from`
    let moved = status.files.iter().find(|f| {
        f.state == "moved"
            && f.moved_from
                .as_deref()
                .is_some_and(|from| layout::key_of(from) == key)
    });
    // a copy moved here by hand: the status lists it at its new place, with
    // the entry's place (still its place on the server) as moved_locally_from
    let by_hand = status.files.iter().find(|f| {
        f.state == "moved_locally"
            && f.moved_locally_from
                .as_deref()
                .is_some_and(|from| layout::key_of(from) == key)
    });
    let (file, moved_to) = match (moved, by_hand) {
        (Some(f), _) => (Some(f.state.clone()), Some(f.path.clone())),
        (None, Some(f)) => (Some(f.state.clone()), None),
        (None, None) => (
            status
                .files
                .iter()
                .find(|f| layout::key_of(&f.path) == key)
                .map(|f| f.state.clone()),
            None,
        ),
    };
    let revisions = item
        .and_then(|v| v["revisions"].as_array())
        .cloned()
        .unwrap_or_default();
    let this = revisions.iter().find(|r| {
        r["code"]
            .as_str()
            .is_some_and(|c| c.eq_ignore_ascii_case(&entry.revision))
    });
    let newest = revisions
        .iter()
        .filter_map(|r| r["code"].as_str())
        .max_by_key(|c| layout::revision_order(c));
    let latest = newest
        .filter(|c| layout::revision_order(c) > layout::revision_order(&entry.revision))
        .map(str::to_string);
    Facts {
        item: entry.item.clone(),
        revision: entry.revision.clone(),
        name: this.and_then(|r| r["name"].as_str()).map(str::to_string),
        project: entry.project.clone(),
        lifecycle: this.and_then(|r| r["state"].as_str()).map(str::to_string),
        lock_me: status.locked_by_me,
        lock_by: status.locked_by_name.clone(),
        file,
        moved_to,
        latest,
        released_by: status
            .released
            .as_ref()
            .and_then(|r| r["by_name"].as_str())
            .map(str::to_string),
        offline: false,
    }
}

/// The facts of a tracked file when the server cannot be asked: what the
/// working folder remembers.
pub fn offline_facts(entry: &Entry) -> Facts {
    Facts {
        item: entry.item.clone(),
        revision: entry.revision.clone(),
        project: entry.project.clone(),
        lock_me: entry.checked_out,
        offline: true,
        ..Facts::default()
    }
}

// ---------------------------------------------------------------------------
// The hub: the connected add-ins and what they watch
// ---------------------------------------------------------------------------

struct Client {
    tx: mpsc::Sender<String>,
    program: String,
    greeted: bool,
    watched: BTreeSet<String>,
    /// The last `state` line sent per path: only changes are sent again.
    sent: HashMap<String, String>,
}

#[derive(Default)]
struct Inner {
    next_id: u64,
    clients: BTreeMap<u64, Client>,
    dirty: BTreeSet<String>,
    dirty_revisions: BTreeSet<(String, String)>,
    /// Item numbers (lowercase) whose revisions all are looked at again.
    dirty_items: BTreeSet<String>,
    all: bool,
}

/// The connected add-ins (shared by the connections and the refresher).
#[derive(Default)]
pub struct Hub {
    inner: Mutex<Inner>,
    wake: Notify,
}

/// What to do with a line of an add-in.
#[derive(Debug, PartialEq)]
pub enum Step {
    /// Send this.
    Reply(Value),
    /// Say welcome (asks the server who is signed in).
    Welcome,
    /// Check the intent and hand it to the user interface.
    Intent {
        id: u64,
        action: String,
        path: String,
    },
    /// Send this and end the connection.
    Close(Value),
    Nothing,
}

impl Hub {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().expect("cad link lock")
    }

    /// A new connection; `None` when too many add-ins are connected.
    pub fn connect(&self, tx: mpsc::Sender<String>) -> Option<u64> {
        let mut inner = self.lock();
        if inner.clients.len() >= MAX_CLIENTS {
            return None;
        }
        inner.next_id += 1;
        let id = inner.next_id;
        inner.clients.insert(
            id,
            Client {
                tx,
                program: String::new(),
                greeted: false,
                watched: BTreeSet::new(),
                sent: HashMap::new(),
            },
        );
        Some(id)
    }

    pub fn disconnect(&self, id: u64) {
        self.lock().clients.remove(&id);
    }

    pub fn program(&self, id: u64) -> String {
        self.lock()
            .clients
            .get(&id)
            .map(|c| c.program.clone())
            .unwrap_or_default()
    }

    /// Looks again at these paths soon.
    pub fn mark<I: IntoIterator<Item = String>>(&self, paths: I) {
        self.lock().dirty.extend(paths);
        self.wake.notify_one();
    }

    /// Looks again at the watched files of a revision soon (this app
    /// changed it: check-out, check-in, Get).
    pub fn revision_changed(&self, item: &str, revision: &str) {
        let mut inner = self.lock();
        if inner.clients.is_empty() {
            return;
        }
        inner
            .dirty_revisions
            .insert((item.to_lowercase(), revision.to_lowercase()));
        drop(inner);
        self.wake.notify_one();
    }

    /// Looks again at the watched files of every revision of an item soon
    /// (the server's live feed, src/live.rs, named the item: a new revision,
    /// a changed name or state).
    pub fn item_changed(&self, item: &str) {
        let mut inner = self.lock();
        if inner.clients.is_empty() {
            return;
        }
        inner.dirty_items.insert(item.to_lowercase());
        drop(inner);
        self.wake.notify_one();
    }

    fn mark_all(&self) {
        self.lock().all = true;
    }

    /// Looks again at every watched file soon (this app changed files of
    /// several revisions: a Get with the structure, *Check out parts…*,
    /// *Discard my changes*).
    pub fn files_changed(&self) {
        if self.connected() {
            self.mark_all();
            self.wake.notify_one();
        }
    }

    /// What one line of add-in `id` means; the hub keeps the watch list.
    pub fn step(&self, id: u64, line: &str) -> Step {
        let parsed = parse(line);
        let mut guard = self.lock();
        // the fields are borrowed apart: the client and the dirty list
        let inner = &mut *guard;
        let Some(client) = inner.clients.get_mut(&id) else {
            return Step::Nothing;
        };
        let msg = match parsed {
            Ok(msg) => msg,
            Err(r) if r.fatal => return Step::Close(error(&r.text, true)),
            Err(r) => return Step::Reply(error(&r.text, false)),
        };
        if !client.greeted && !matches!(msg, Incoming::Hello { .. } | Incoming::Ping) {
            return Step::Close(error("Say hello first.", true));
        }
        match msg {
            Incoming::Hello { cad, .. } => {
                // a new hello starts the watch list from scratch
                client.greeted = true;
                client.program = cad;
                client.watched.clear();
                client.sent.clear();
                Step::Welcome
            }
            Incoming::Watch { add, remove } => {
                for p in &remove {
                    client.watched.remove(p);
                    client.sent.remove(p);
                }
                let fresh: Vec<String> = add
                    .into_iter()
                    .filter(|p| !client.watched.contains(p))
                    .collect();
                if client.watched.len() + fresh.len() > MAX_WATCHED {
                    return Step::Reply(error(
                        &format!("TeamCraft follows at most {MAX_WATCHED} open files."),
                        false,
                    ));
                }
                client.watched.extend(fresh.iter().cloned());
                inner.dirty.extend(fresh);
                self.wake.notify_one();
                Step::Nothing
            }
            Incoming::Event {
                kind,
                path,
                old_path,
            } => {
                if kind == "closed" {
                    return Step::Nothing;
                }
                // saved files changed on disk: their state is looked at again
                client.sent.remove(&path);
                inner.dirty.insert(path);
                inner.dirty.extend(old_path);
                self.wake.notify_one();
                Step::Nothing
            }
            Incoming::Intent { id, action, path } => Step::Intent { id, action, path },
            Incoming::Ping => Step::Reply(json!({ "t": "pong" })),
            Incoming::Other(_) => Step::Nothing,
        }
    }

    /// The paths to look at now (and forgets that they were asked for):
    /// what was marked, the watched files of changed revisions, everything
    /// after [`Hub::mark_all`]. Only watched paths count.
    fn take_work(&self, state: &layout::State, root: &Path) -> Vec<String> {
        let mut inner = self.lock();
        let watched: BTreeSet<String> = inner
            .clients
            .values()
            .flat_map(|c| c.watched.iter().cloned())
            .collect();
        let dirty = std::mem::take(&mut inner.dirty);
        let revisions = std::mem::take(&mut inner.dirty_revisions);
        let items = std::mem::take(&mut inner.dirty_items);
        let all = std::mem::take(&mut inner.all);
        drop(inner);
        watched
            .into_iter()
            .filter(|p| {
                all || dirty.contains(p)
                    || ((!revisions.is_empty() || !items.is_empty())
                        && matches!(locate(root, state, p), Located::Tracked(e)
                            if items.contains(&e.item.to_lowercase())
                                || revisions.contains(&(e.item.to_lowercase(), e.revision.to_lowercase()))))
            })
            .collect()
    }

    /// Sends each add-in the states of the paths it watches – only those
    /// that changed since it got them last.
    fn deliver(&self, lines: &[(String, String)]) {
        let mut inner = self.lock();
        for client in inner.clients.values_mut() {
            for (path, line) in lines {
                if !client.watched.contains(path) || client.sent.get(path) == Some(line) {
                    continue;
                }
                // a full queue: the add-in is not reading; the next refresh
                // sends it again
                if client.tx.try_send(line.clone()).is_ok() {
                    client.sent.insert(path.clone(), line.clone());
                }
            }
        }
    }

    fn connected(&self) -> bool {
        !self.lock().clients.is_empty()
    }
}

// ---------------------------------------------------------------------------
// Running it: listener, connections, refresher
// ---------------------------------------------------------------------------

/// Reads one line of at most [`MAX_LINE`] bytes; `None` at the end.
async fn read_line<R: AsyncBufRead + Unpin>(reader: &mut R) -> std::io::Result<Option<String>> {
    let mut buf = Vec::new();
    let n = reader
        .take(MAX_LINE as u64 + 1)
        .read_until(b'\n', &mut buf)
        .await?;
    if n == 0 {
        return Ok(None);
    }
    if buf.last() != Some(&b'\n') && buf.len() > MAX_LINE {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "message too long",
        ));
    }
    while matches!(buf.last(), Some(b'\n' | b'\r')) {
        buf.pop();
    }
    String::from_utf8(buf)
        .map(Some)
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "not UTF-8"))
}

/// What a connection needs from the app (a fake in the tests).
pub trait Desk: Clone + Send + Sync + 'static {
    /// `welcome`: who is signed in, whether the server answers.
    fn welcome(&self) -> impl std::future::Future<Output = Value> + Send;
    /// Checks an intent and hands it to the user interface: the ack.
    fn intent(
        &self,
        id: u64,
        action: &str,
        path: &str,
        program: &str,
    ) -> impl std::future::Future<Output = Value> + Send;
}

/// One add-in, until it goes or breaks the protocol.
pub async fn connection<S, D>(hub: Arc<Hub>, desk: D, stream: S)
where
    S: AsyncRead + AsyncWrite + Send + 'static,
    D: Desk,
{
    let (read, mut write) = tokio::io::split(stream);
    let (tx, mut rx) = mpsc::channel::<String>(QUEUE);
    let Some(id) = hub.connect(tx.clone()) else {
        let line = error("Too many CAD add-ins are connected to TeamCraft.", true);
        let _ = write.write_all(format!("{line}\n").as_bytes()).await;
        return;
    };
    let writer = tokio::spawn(async move {
        while let Some(line) = rx.recv().await {
            let mut bytes = line.into_bytes();
            bytes.push(b'\n');
            if write.write_all(&bytes).await.is_err() || write.flush().await.is_err() {
                break;
            }
        }
    });
    let mut reader = tokio::io::BufReader::new(read);
    loop {
        let line = match read_line(&mut reader).await {
            Ok(Some(line)) => line,
            Ok(None) => break,
            Err(e) => {
                let _ = tx.send(error(&e.to_string(), true).to_string()).await;
                break;
            }
        };
        if line.trim().is_empty() {
            continue;
        }
        let reply = match hub.step(id, &line) {
            Step::Nothing => continue,
            Step::Reply(v) => v,
            Step::Welcome => desk.welcome().await,
            Step::Intent {
                id: n,
                action,
                path,
            } => {
                let program = hub.program(id);
                desk.intent(n, &action, &path, &program).await
            }
            Step::Close(v) => {
                let _ = tx.send(v.to_string()).await;
                break;
            }
        };
        if tx.send(reply.to_string()).await.is_err() {
            break;
        }
    }
    hub.disconnect(id);
    drop(tx);
    // the writer sends what is queued (a last error) and ends
    let _ = tokio::time::timeout(Duration::from_secs(2), writer).await;
}

/// The desktop app behind the connections.
#[derive(Clone)]
struct App(AppHandle);

impl Desk for App {
    async fn welcome(&self) -> Value {
        let api = {
            let state = self.0.state::<crate::AppState>();
            crate::commands::signed_in_api(&state).ok()
        };
        let Some(api) = api else {
            return welcome(None, false);
        };
        match tokio::time::timeout(SERVER_WAIT, api.json(reqwest::Method::GET, "/me", None)).await {
            Ok(Ok(me)) => {
                let name = me["display_name"]
                    .as_str()
                    .or(me["username"].as_str())
                    .unwrap_or("")
                    .to_string();
                welcome(Some(&name), true)
            }
            // signed in, but the server does not answer
            _ => welcome(Some(""), false),
        }
    }

    async fn intent(&self, id: u64, action: &str, path: &str, program: &str) -> Value {
        let root = {
            let state = self.0.state::<crate::AppState>();
            crate::commands::workspace_root(&self.0, &state)
        };
        let (action, path, program) = (action.to_string(), path.to_string(), program.to_string());
        let checked = tokio::task::spawn_blocking(move || {
            let state = layout::State::load(&root);
            check_intent(&root, &state, &action, &path, &program)
        })
        .await
        .unwrap_or_else(|_| Err("TeamCraft could not read its working folder.".into()));
        match checked {
            Ok(request) => {
                // the user decides in the TeamCraft window: bring it up
                if let Some(w) = self.0.get_webview_window("main") {
                    let _ = w.unminimize();
                    let _ = w.show();
                    let _ = w.set_focus();
                }
                let text = taken_text(&request.action);
                let _ = self.0.emit("cad-request", &request);
                intent_ack(id, true, text)
            }
            Err(why) => intent_ack(id, false, &why),
        }
    }
}

/// Runs `work` for every input with at most `limit` of them running at
/// once (each its own task); the results in the order of the inputs, `None`
/// where a task panicked (a release build, `panic = "abort"`, ends instead).
async fn bounded<T, R, F, Fut>(inputs: Vec<T>, limit: usize, work: F) -> Vec<Option<R>>
where
    R: Send + 'static,
    F: Fn(T) -> Fut,
    Fut: std::future::Future<Output = R> + Send + 'static,
{
    let mut out: Vec<Option<R>> = std::iter::repeat_with(|| None).take(inputs.len()).collect();
    let mut set = tokio::task::JoinSet::new();
    let mut pending = inputs.into_iter().enumerate();
    loop {
        while set.len() < limit.max(1) {
            let Some((i, input)) = pending.next() else {
                break;
            };
            let fut = work(input);
            set.spawn(async move { (i, fut.await) });
        }
        match set.join_next().await {
            Some(Ok((i, r))) => out[i] = Some(r),
            // a panicked task: its slot stays empty
            Some(Err(_)) => {}
            None => break,
        }
    }
    out
}

/// What the server says about one revision: its file status and the item
/// (lifecycle, newer revisions); `None` when it does not answer in time.
async fn revision_answers(
    api: &crate::api::Api,
    root: &Path,
    project: Option<&str>,
    item: &str,
    code: &str,
) -> Option<(Status, Option<Value>)> {
    tokio::time::timeout(SERVER_WAIT, async {
        let status = crate::workspace::status_with(api, root, project, item, code, false).await?;
        let item_json = api
            .json(
                reqwest::Method::GET,
                &format!("/items/{}", crate::workspace::enc(item)),
                None,
            )
            .await
            .ok();
        Ok::<_, crate::api::ApiError>((status, item_json))
    })
    .await
    .ok()
    .and_then(Result::ok)
}

/// The states of `paths` (watched files) now: one server round per
/// revision, [`SERVER_PARALLEL`] revisions at once, the working folder's
/// memory when the server does not answer.
async fn states(
    app: &AppHandle,
    root: &Path,
    state: &layout::State,
    paths: Vec<String>,
) -> Vec<(String, String)> {
    let api = {
        let s = app.state::<crate::AppState>();
        crate::commands::signed_in_api(&s).ok()
    };
    let mut out = Vec::new();
    let mut by_revision: BTreeMap<(String, String), Vec<(String, Entry)>> = BTreeMap::new();
    for path in paths {
        match locate(root, state, &path) {
            Located::Outside => out.push((path.clone(), unmanaged_message(&path, "outside"))),
            Located::New => out.push((path.clone(), unmanaged_message(&path, "new"))),
            Located::Tracked(e) => by_revision
                .entry((e.item.clone(), e.revision.clone()))
                .or_default()
                .push((path, *e)),
        }
    }
    let groups: Vec<Vec<(String, Entry)>> = by_revision.into_values().collect();
    let answers = match api {
        Some(api) => {
            let asks: Vec<(String, String, Option<String>)> = groups
                .iter()
                .map(|files| {
                    let e = &files[0].1;
                    (e.item.clone(), e.revision.clone(), e.project.clone())
                })
                .collect();
            let root = root.to_path_buf();
            bounded(asks, SERVER_PARALLEL, move |(item, code, project)| {
                let (api, root) = (api.clone(), root.clone());
                async move { revision_answers(&api, &root, project.as_deref(), &item, &code).await }
            })
            .await
        }
        None => std::iter::repeat_with(|| None).take(groups.len()).collect(),
    };
    for (files, answers) in groups.into_iter().zip(answers) {
        let answers = answers.flatten();
        for (path, entry) in files {
            let facts = match &answers {
                Some((status, item_json)) => facts_from(&entry, status, item_json.as_ref()),
                None => offline_facts(&entry),
            };
            out.push((path.clone(), state_message(&path, &facts)));
        }
    }
    out.into_iter().map(|(p, v)| (p, v.to_string())).collect()
}

/// The refresher, for as long as the app runs: looks at the files the
/// add-ins asked about (opened, saved, a check-out in this app) and every
/// minute at all watched files, and sends what changed.
async fn refresher(app: AppHandle, hub: Arc<Hub>) {
    let mut last_full = Instant::now();
    loop {
        tokio::select! {
            _ = hub.wake.notified() => {}
            _ = tokio::time::sleep(Duration::from_secs(10)) => {}
        }
        if !hub.connected() {
            continue;
        }
        // a burst of events (an assembly opening) becomes one round
        tokio::time::sleep(Duration::from_millis(300)).await;
        if last_full.elapsed() >= FULL_REFRESH {
            hub.mark_all();
            last_full = Instant::now();
        }
        let root = {
            let state = app.state::<crate::AppState>();
            crate::commands::workspace_root(&app, &state)
        };
        let r = root.clone();
        let state = tokio::task::spawn_blocking(move || layout::State::load(&r))
            .await
            .unwrap_or_default();
        let work = hub.take_work(&state, &root);
        if work.is_empty() {
            continue;
        }
        let lines = states(&app, &root, &state, work).await;
        hub.deliver(&lines);
    }
}

/// Starts the link: the listener and the refresher. A second TeamCraft
/// window of the same user finds the channel taken and leaves it to the
/// first. The policy `CadAddins` = 0 (src/policy.rs) opens no channel at
/// all; `cad-link.json` then says so, and the add-ins tell the user that
/// their organization turned them off instead of offering *Start TeamCraft*.
pub(crate) fn start(app: AppHandle) {
    let enabled = crate::policy::current().cad_link();
    write_launch_info(enabled);
    if !enabled {
        eprintln!("CAD add-in link off: the policy CadAddins is 0");
        return;
    }
    let hub = app.state::<crate::AppState>().cad_link.clone();
    tauri::async_runtime::spawn(refresher(app.clone(), hub.clone()));
    tauri::async_runtime::spawn(async move {
        if let Err(e) = serve(App(app), hub).await {
            eprintln!("CAD add-in link not started: {e}");
        }
    });
}

/// Where the add-ins find this program to start it (*Start TeamCraft* in
/// the add-in): `cad-link.json` with the path of this executable – no
/// secret. Windows: `%LOCALAPPDATA%\TeamCraft`, elsewhere next to the
/// socket.
pub fn launch_info_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("TeamCraft"))
    }
    #[cfg(unix)]
    {
        unix::socket_dir()
    }
}

/// The content of `cad-link.json`: this program, and whether it serves the
/// add-ins (`cad_addins`, false when the policy `CadAddins` turned the link
/// off; older add-ins ignore the field).
pub fn launch_info(exe: &str, enabled: bool) -> Value {
    json!({
        "schema": "teamcraft.cad.desktop",
        "version": VERSION,
        "exe": exe,
        "cad_addins": enabled,
    })
}

fn write_launch_info(enabled: bool) {
    let (Some(dir), Ok(exe)) = (launch_info_dir(), std::env::current_exe()) else {
        return;
    };
    let info = launch_info(&exe.to_string_lossy(), enabled);
    let _ = std::fs::create_dir_all(&dir);
    let temp = dir.join(format!(".cad-link.{}.tmp", std::process::id()));
    if std::fs::write(&temp, info.to_string()).is_ok()
        && std::fs::rename(&temp, dir.join("cad-link.json")).is_err()
    {
        let _ = std::fs::remove_file(&temp);
    }
}

#[cfg(unix)]
async fn serve(app: App, hub: Arc<Hub>) -> std::io::Result<()> {
    let dir =
        unix::socket_dir().ok_or_else(|| std::io::Error::other("no folder for the socket"))?;
    let listener = unix::bind(&dir)?;
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                tauri::async_runtime::spawn(connection(hub.clone(), app.clone(), stream));
            }
            // one failed connection (too many open files, a client gone
            // at once) does not end the link
            Err(e) => {
                eprintln!("CAD add-in not accepted: {e}");
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
        }
    }
}

#[cfg(windows)]
async fn serve(app: App, hub: Arc<Hub>) -> std::io::Result<()> {
    let sid = windows::user_sid().ok_or_else(|| std::io::Error::other("no user SID"))?;
    let name = windows::pipe_name(&sid);
    let mut server = windows::create(&name, &sid, true)?;
    loop {
        let connected = server.connect().await;
        // the next instance exists before this one is handed off, so the
        // pipe name never disappears while the app runs
        let current = std::mem::replace(&mut server, windows::create(&name, &sid, false)?);
        match connected {
            Ok(()) => {
                tauri::async_runtime::spawn(connection(hub.clone(), app.clone(), current));
            }
            // a client that went at once does not end the link
            Err(e) => eprintln!("CAD add-in not accepted: {e}"),
        }
    }
}

#[cfg(unix)]
pub mod unix {
    //! The Unix socket: `cad.sock` in a folder only the user may enter.

    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    use std::path::{Path, PathBuf};

    /// `$XDG_RUNTIME_DIR/teamcraft`, else `<temp>/teamcraft-<uid>`.
    pub fn socket_dir() -> Option<PathBuf> {
        match std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from) {
            Some(dir) if dir.is_absolute() => Some(dir.join("teamcraft")),
            _ => {
                // SAFETY: geteuid has no preconditions and cannot fail.
                let uid = unsafe { libc::geteuid() };
                Some(std::env::temp_dir().join(format!("teamcraft-{uid}")))
            }
        }
    }

    /// The folder is a real folder of this user that nobody else may enter.
    pub fn check_dir(dir: &Path) -> std::io::Result<()> {
        let meta = std::fs::symlink_metadata(dir)?;
        // SAFETY: as above.
        let uid = unsafe { libc::geteuid() };
        if !meta.is_dir() || meta.uid() != uid || meta.mode() & 0o077 != 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                format!("{} is not a private folder of this user", dir.display()),
            ));
        }
        Ok(())
    }

    /// Binds `cad.sock`; a socket nobody answers on is replaced, one that
    /// answers belongs to another TeamCraft window.
    pub fn bind(dir: &Path) -> std::io::Result<tokio::net::UnixListener> {
        if !dir.exists() {
            std::fs::create_dir_all(dir)?;
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        }
        check_dir(dir)?;
        let sock = dir.join("cad.sock");
        if std::fs::symlink_metadata(&sock).is_ok() {
            if std::os::unix::net::UnixStream::connect(&sock).is_ok() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::AddrInUse,
                    "another TeamCraft window serves the CAD add-ins",
                ));
            }
            std::fs::remove_file(&sock)?;
        }
        let listener = tokio::net::UnixListener::bind(&sock)?;
        std::fs::set_permissions(&sock, std::fs::Permissions::from_mode(0o600))?;
        Ok(listener)
    }
}

#[cfg(windows)]
pub mod windows {
    //! The named pipe: owned by the user, whose access entry is the only
    //! one; remote clients refused.

    use std::ffi::c_void;
    use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
    use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, HANDLE};
    use windows_sys::Win32::Security::Authorization::{
        ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
        SDDL_REVISION_1,
    };
    use windows_sys::Win32::Security::{
        GetTokenInformation, TokenUser, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY,
        TOKEN_USER,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    /// `\\.\pipe\teamcraft-cad-<SID>` – the add-in builds the same name.
    pub fn pipe_name(sid: &str) -> String {
        format!(r"\\.\pipe\teamcraft-cad-{sid}")
    }

    /// The security descriptor of the pipe: owner and only access entry
    /// are the user (protected, nothing inherited).
    pub fn sddl(sid: &str) -> String {
        format!("O:{sid}D:P(A;;GA;;;{sid})")
    }

    /// The SID of the user this process runs as (`S-1-5-21-…`).
    pub fn user_sid() -> Option<String> {
        // SAFETY: the token handle is closed on every path; the buffer is
        // u64-aligned and as large as GetTokenInformation asked for; the
        // string ConvertSidToStringSidW allocates is read up to its NUL
        // and freed with LocalFree.
        unsafe {
            let mut token: HANDLE = std::ptr::null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
                return None;
            }
            let mut len = 0u32;
            GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut len);
            let mut buf = vec![0u64; (len as usize).div_ceil(8).max(1)];
            let ok = GetTokenInformation(
                token,
                TokenUser,
                buf.as_mut_ptr().cast::<c_void>(),
                len,
                &mut len,
            );
            CloseHandle(token);
            if ok == 0 {
                return None;
            }
            let user = &*(buf.as_ptr().cast::<TOKEN_USER>());
            let mut text: *mut u16 = std::ptr::null_mut();
            if ConvertSidToStringSidW(user.User.Sid, &mut text) == 0 || text.is_null() {
                return None;
            }
            let mut n = 0usize;
            while *text.add(n) != 0 {
                n += 1;
            }
            let sid = String::from_utf16_lossy(std::slice::from_raw_parts(text, n));
            LocalFree(text.cast::<c_void>());
            Some(sid)
        }
    }

    /// One instance of the pipe; `first` fails when the name exists already
    /// (another TeamCraft window, or someone squatting it).
    pub fn create(name: &str, sid: &str, first: bool) -> std::io::Result<NamedPipeServer> {
        let wide: Vec<u16> = sddl(sid).encode_utf16().chain(std::iter::once(0)).collect();
        let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        // SAFETY: `wide` is NUL-terminated; `sd` is freed with LocalFree
        // after the pipe was created (the pipe keeps its own copy).
        unsafe {
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(
                wide.as_ptr(),
                SDDL_REVISION_1,
                &mut sd,
                std::ptr::null_mut(),
            ) == 0
            {
                return Err(std::io::Error::last_os_error());
            }
            let mut attributes = SECURITY_ATTRIBUTES {
                nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: sd,
                bInheritHandle: 0,
            };
            let server = ServerOptions::new()
                .first_pipe_instance(first)
                .reject_remote_clients(true)
                .create_with_security_attributes_raw(
                    name,
                    (&mut attributes as *mut SECURITY_ATTRIBUTES).cast::<c_void>(),
                );
            LocalFree(sd);
            server
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vectors() -> Value {
        serde_json::from_str(include_str!(
            "../../plugins/cad-addins/protocol/vectors.json"
        ))
        .expect("vectors.json")
    }

    #[test]
    fn the_lines_an_add_in_sends_are_understood() {
        for case in vectors()["add_in_sends"].as_array().unwrap() {
            let line = case["line"].to_string();
            let msg = parse(&line).unwrap_or_else(|e| panic!("{}: {e:?}", case["name"]));
            let kind = match msg {
                Incoming::Hello { .. } => "hello",
                Incoming::Watch { .. } => "watch",
                Incoming::Event { .. } => "event",
                Incoming::Intent { .. } => "intent",
                Incoming::Ping => "ping",
                Incoming::Other(_) => "other",
            };
            assert_eq!(kind, case["kind"], "{}", case["name"]);
        }
        let saved_as = parse(&vectors()["add_in_sends"][3]["line"].to_string()).unwrap();
        assert!(matches!(
            saved_as,
            Incoming::Event {
                old_path: Some(_),
                ..
            }
        ));
    }

    #[test]
    fn bad_lines_are_refused_with_the_reason() {
        for case in vectors()["desktop_refuses"].as_array().unwrap() {
            let line = case["line"].as_str().unwrap();
            let r = parse(line).expect_err(case["name"].as_str().unwrap());
            assert!(
                r.text.contains(case["error"].as_str().unwrap()),
                "{}: {}",
                case["name"],
                r.text
            );
            assert_eq!(
                r.fatal,
                case["fatal"].as_bool().unwrap(),
                "{}",
                case["name"]
            );
        }
        // the size caps
        assert!(parse(&"x".repeat(MAX_LINE + 1)).is_err());
        let many: Vec<String> = (0..=MAX_BATCH).map(|i| format!("C:\\p{i}.ipt")).collect();
        let line = json!({"t": "watch", "add": many, "remove": []}).to_string();
        assert!(parse(&line).unwrap_err().text.contains("more than"));
        let long = json!({"t": "event", "kind": "saved", "path": "C:\\".to_string() + &"a".repeat(MAX_PATH)});
        assert!(parse(&long.to_string()).is_err());
        let control = json!({"t": "event", "kind": "saved", "path": "C:\\a\nb.ipt"});
        assert!(parse(&control.to_string()).is_err());
        // a type of a newer add-in is ignored, not refused
        assert_eq!(
            parse(r#"{"t":"telemetry","x":1}"#),
            Ok(Incoming::Other("telemetry".into()))
        );
    }

    #[test]
    fn the_state_of_each_case_is_pinned() {
        for case in vectors()["states"].as_array().unwrap() {
            let facts: Facts = serde_json::from_value(case["facts"].clone()).unwrap();
            let path = case["path"].as_str().unwrap();
            assert_eq!(
                state_message(path, &facts),
                case["message"],
                "{}",
                case["name"]
            );
        }
        for case in vectors()["unmanaged"].as_array().unwrap() {
            let msg = unmanaged_message(
                case["path"].as_str().unwrap(),
                case["kind"].as_str().unwrap(),
            );
            assert_eq!(msg, case["message"], "{}", case["name"]);
        }
    }

    #[test]
    fn the_lines_this_app_sends_are_pinned() {
        let sends = vectors()["desktop_sends"].clone();
        assert_eq!(welcome(Some("Sam Example"), true), sends[0]["line"]);
        assert_eq!(welcome(None, false), sends[1]["line"]);
        assert_eq!(
            intent_ack(7, true, taken_text("check_out")),
            sends[2]["line"]
        );
        let root = Path::new(if cfg!(windows) { "C:\\w" } else { "/w" });
        let outside = if cfg!(windows) {
            "C:\\Temp\\sketch.ipt"
        } else {
            "/tmp/sketch.ipt"
        };
        let why =
            check_intent(root, &layout::State::default(), "show", outside, "inventor").unwrap_err();
        assert_eq!(intent_ack(8, false, &why), sends[3]["line"]);
        let refused = parse(r#"{"t":"hello","schema":"teamcraft.cad","version":2}"#).unwrap_err();
        assert_eq!(error(&refused.text, refused.fatal), sends[4]["line"]);
        assert_eq!(json!({"t": "pong"}), sends[5]["line"]);
    }

    #[tokio::test]
    async fn revisions_are_asked_about_a_few_at_a_time_and_answered_in_order() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let running = Arc::new(AtomicUsize::new(0));
        let most = Arc::new(AtomicUsize::new(0));
        let (r, m) = (running.clone(), most.clone());
        let out = bounded((0..20u64).collect(), 3, move |n| {
            let (r, m) = (r.clone(), m.clone());
            async move {
                let now = r.fetch_add(1, Ordering::SeqCst) + 1;
                m.fetch_max(now, Ordering::SeqCst);
                // later inputs finish first
                tokio::time::sleep(Duration::from_millis(20 - n)).await;
                r.fetch_sub(1, Ordering::SeqCst);
                assert_ne!(n, 7, "a task that panics on purpose");
                n * 10
            }
        })
        .await;
        assert_eq!(most.load(Ordering::SeqCst), 3, "at most 3 at once");
        assert_eq!(running.load(Ordering::SeqCst), 0);
        // in the order of the inputs; the panicked one is empty, the rest go on
        let want: Vec<Option<u64>> = (0..20u64).map(|n| (n != 7).then_some(n * 10)).collect();
        assert_eq!(out, want);
        // nothing to do, and a limit of 0 still runs one at a time
        assert!(bounded(Vec::<u64>::new(), 3, |n| async move { n })
            .await
            .is_empty());
        assert_eq!(
            bounded(vec![1u64, 2], 0, |n| async move { n }).await,
            vec![Some(1), Some(2)]
        );
    }

    #[test]
    fn cad_link_json_names_this_program_and_whether_it_serves_add_ins() {
        let on = launch_info(r"C:\Program Files\TeamCraft\teamcraft-desktop.exe", true);
        assert_eq!(on["schema"], "teamcraft.cad.desktop");
        assert_eq!(on["version"], VERSION);
        assert_eq!(
            on["exe"],
            r"C:\Program Files\TeamCraft\teamcraft-desktop.exe"
        );
        assert_eq!(on["cad_addins"], true);
        // the policy CadAddins = 0: the add-ins learn it from here
        assert_eq!(
            launch_info("/opt/teamcraft/teamcraft-desktop", false)["cad_addins"],
            false
        );
        // the add-in's side reads the same file (LaunchInfo in
        // plugins/cad-addins/core/Host.cs, pinned by vectors.json)
        let pinned = &vectors()["cad_link_json"];
        assert_eq!(
            launch_info(pinned["exe"].as_str().unwrap(), false),
            pinned["turned_off"]
        );
    }

    #[test]
    fn labels_follow_the_shared_ones() {
        let labels: Value =
            serde_json::from_str(include_str!("../../shared/test-vectors/labels.json")).unwrap();
        for case in labels["cases"].as_array().unwrap() {
            let (Some(code), Some(label)) = (case[0].as_str(), case[1].as_str()) else {
                continue;
            };
            // roles are not lifecycle states
            if code == "editor" || code.is_empty() {
                continue;
            }
            assert_eq!(lifecycle_label(code), label, "{code}");
        }
    }

    fn entry(path: &str, item: &str, revision: &str, checked_out: bool) -> Entry {
        Entry {
            path: path.into(),
            project: Some("ROVER".into()),
            item: item.into(),
            revision: revision.into(),
            file_id: "f".into(),
            filename: path.rsplit('/').next().unwrap().into(),
            version: 1,
            sha256: String::new(),
            checked_out,
            size: 0,
            modified_ms: 0,
        }
    }

    fn root_and_state() -> (PathBuf, layout::State) {
        let root = PathBuf::from(if cfg!(windows) { "C:\\w" } else { "/w" });
        let mut state = layout::State::default();
        state.insert(entry("ROVER/chassis/bracket.ipt", "PRT-000042", "A", true));
        (root, state)
    }

    fn abs(root: &Path, rel: &str) -> String {
        layout::join_rel(root, rel).to_string_lossy().to_string()
    }

    #[test]
    fn only_files_of_the_working_folder_from_teamcraft_are_acted_on() {
        let (root, state) = root_and_state();
        let tracked = abs(&root, "ROVER/chassis/bracket.ipt");
        let r = check_intent(&root, &state, "check_out", &tracked, "inventor").unwrap();
        assert_eq!(
            r,
            Request {
                action: "check_out".into(),
                item: "PRT-000042".into(),
                revision: "A".into(),
                project: Some("ROVER".into()),
                file: "ROVER/chassis/bracket.ipt".into(),
                program: "inventor".into(),
            }
        );
        // a new file, the state folder, an escape upwards, a relative path,
        // an action nobody knows
        let new = abs(&root, "ROVER/chassis/new.ipt");
        assert!(check_intent(&root, &state, "show", &new, "inventor")
            .unwrap_err()
            .contains("not in TeamCraft yet"));
        let hidden = abs(&root, ".teamcraft/state.json");
        assert_eq!(locate(&root, &state, &hidden), Located::Outside);
        let up = abs(&root, "ROVER/../../etc/passwd");
        assert_eq!(locate(&root, &state, &up), Located::Outside);
        assert_eq!(
            locate(&root, &state, "ROVER/chassis/bracket.ipt"),
            Located::Outside
        );
        assert!(check_intent(&root, &state, "delete", &tracked, "inventor").is_err());
    }

    #[test]
    fn a_copy_the_server_moved_away_says_where_it_went() {
        // #593: the status lists the file at its new place, with the place
        // of this copy as moved_from
        let e = entry("ROVER/chassis/bracket.ipt", "PRT-000042", "A", true);
        let file =
            |path: &str, state: &str, moved_from: Option<&str>| crate::workspace::LocalFile {
                name: "bracket.ipt".into(),
                local_name: None,
                path: path.into(),
                state: state.into(),
                size: 1,
                server_version: Some(2),
                base_version: Some(1),
                read_only: false,
                clash_with: None,
                open_in: None,
                moved_from: moved_from.map(str::to_string),
                moved_locally_from: None,
            };
        let status = |files| Status {
            dir: PathBuf::from("/w"),
            exists: true,
            locked_by_me: true,
            locked_by_name: Some("Sam Example".into()),
            files,
            inaccessible: false,
            released: None,
            bom_structure: false,
        };
        let moved = status(vec![file(
            "ROVER/frame/bracket.ipt",
            "moved",
            Some("rover/Chassis/Bracket.ipt"),
        )]);
        let f = facts_from(&e, &moved, None);
        assert_eq!(
            f.file.as_deref(),
            Some("moved"),
            "found by its old place, any case"
        );
        assert_eq!(f.moved_to.as_deref(), Some("ROVER/frame/bracket.ipt"));
        assert!(edit_rule(&f).ok, "still checked out: changes move along");
        assert!(
            summary(&f).ends_with(
                "Moved on the server to ROVER/frame/bracket.ipt – close it, then Get latest moves your copy there"
            ),
            "{}",
            summary(&f)
        );
        // the file still at this place: as before, no moved_to
        let here = status(vec![file("ROVER/chassis/bracket.ipt", "modified", None)]);
        let f = facts_from(&e, &here, None);
        assert_eq!(f.file.as_deref(), Some("modified"));
        assert_eq!(f.moved_to, None);
        // another copy's move does not count for this one
        let other = status(vec![file(
            "ROVER/frame/bracket.ipt",
            "moved",
            Some("ROVER/old/bracket.ipt"),
        )]);
        assert_eq!(facts_from(&e, &other, None).file, None);
        // moved by hand on this computer: found by the entry's place
        let by_hand = status(vec![crate::workspace::LocalFile {
            moved_locally_from: Some("ROVER/chassis/bracket.ipt".into()),
            ..file("ROVER/frame/bracket.ipt", "moved_locally", None)
        }]);
        let f = facts_from(&e, &by_hand, None);
        assert_eq!(f.file.as_deref(), Some("moved_locally"));
        assert_eq!(f.moved_to, None);
        assert!(edit_rule(&f).ok);
        assert!(summary(&f).ends_with("the check-in moves it on the server too"));
    }

    #[test]
    fn facts_come_from_the_status_and_the_item() {
        let e = entry("ROVER/chassis/bracket.ipt", "PRT-000042", "A", false);
        let status = Status {
            dir: PathBuf::from("/w"),
            exists: true,
            locked_by_me: false,
            locked_by_name: Some("Kim Lee".into()),
            files: vec![crate::workspace::LocalFile {
                name: "bracket.ipt".into(),
                local_name: None,
                path: "ROVER/chassis/Bracket.ipt".into(),
                state: "outdated".into(),
                size: 1,
                server_version: Some(3),
                base_version: Some(2),
                read_only: true,
                clash_with: None,
                open_in: None,
                moved_from: None,
                moved_locally_from: None,
            }],
            inaccessible: false,
            released: None,
            bom_structure: false,
        };
        let item = json!({"item": {}, "revisions": [
            {"code": "A", "state": "in_work", "name": "Bracket"},
            {"code": "B", "state": "in_work", "name": "Bracket v2"}
        ]});
        let f = facts_from(&e, &status, Some(&item));
        assert_eq!(
            f.file.as_deref(),
            Some("outdated"),
            "found despite the case"
        );
        assert_eq!(f.lifecycle.as_deref(), Some("in_work"));
        assert_eq!(f.name.as_deref(), Some("Bracket"));
        assert_eq!(f.latest.as_deref(), Some("B"));
        assert_eq!(f.lock_by.as_deref(), Some("Kim Lee"));
        assert!(!edit_rule(&f).ok);
        // the newest revision has no newer one; without the item nothing is guessed
        let newest = entry("ROVER/chassis/bracket.ipt", "PRT-000042", "B", false);
        assert_eq!(facts_from(&newest, &status, Some(&item)).latest, None);
        assert_eq!(facts_from(&e, &status, None).lifecycle, None);
        // offline: the working folder's memory of the check-out
        let mine = entry("ROVER/chassis/bracket.ipt", "PRT-000042", "A", true);
        let off = offline_facts(&mine);
        assert!(off.offline && off.lock_me && edit_rule(&off).ok);
    }

    #[test]
    fn the_hub_keeps_the_watch_list_and_sends_only_changes() {
        let hub = Hub::default();
        let (tx, mut rx) = mpsc::channel(16);
        let id = hub.connect(tx).unwrap();
        // nothing before hello
        let watch = r#"{"t":"watch","add":["/w/a.ipt"],"remove":[]}"#;
        assert!(matches!(hub.step(id, watch), Step::Close(_)));
        let hello = r#"{"t":"hello","schema":"teamcraft.cad","version":1,"cad":"inventor"}"#;
        assert_eq!(hub.step(id, hello), Step::Welcome);
        assert_eq!(hub.program(id), "inventor");
        assert_eq!(hub.step(id, watch), Step::Nothing);
        let (root, state) = root_and_state();
        assert_eq!(hub.take_work(&state, &root), vec!["/w/a.ipt".to_string()]);
        assert!(hub.take_work(&state, &root).is_empty(), "taken once");
        let line = (String::from("/w/a.ipt"), String::from("{\"t\":\"state\"}"));
        hub.deliver(std::slice::from_ref(&line));
        assert_eq!(rx.try_recv().unwrap(), line.1);
        hub.deliver(std::slice::from_ref(&line));
        assert!(rx.try_recv().is_err(), "unchanged state not sent again");
        // a save makes the path dirty and sends its state again
        let saved = r#"{"t":"event","kind":"saved","path":"/w/a.ipt"}"#;
        assert_eq!(hub.step(id, saved), Step::Nothing);
        assert_eq!(hub.take_work(&state, &root).len(), 1);
        hub.deliver(std::slice::from_ref(&line));
        assert_eq!(rx.try_recv().unwrap(), line.1);
        // paths nobody watches are never sent
        hub.deliver(&[("/w/b.ipt".into(), "x".into())]);
        assert!(rx.try_recv().is_err());
        // intents and pings
        let intent = r#"{"t":"intent","id":3,"action":"show","path":"/w/a.ipt"}"#;
        assert_eq!(
            hub.step(id, intent),
            Step::Intent {
                id: 3,
                action: "show".into(),
                path: "/w/a.ipt".into()
            }
        );
        assert_eq!(
            hub.step(id, r#"{"t":"ping"}"#),
            Step::Reply(json!({"t": "pong"}))
        );
        // a new hello clears the list
        assert_eq!(hub.step(id, hello), Step::Welcome);
        hub.mark_all();
        assert!(hub.take_work(&state, &root).is_empty());
        hub.disconnect(id);
        assert!(!hub.connected());
    }

    #[test]
    fn a_changed_revision_refreshes_its_watched_files() {
        let hub = Hub::default();
        let (tx, _rx) = mpsc::channel(16);
        let id = hub.connect(tx).unwrap();
        let (root, state) = root_and_state();
        let tracked = abs(&root, "ROVER/chassis/bracket.ipt");
        let other = abs(&root, "ROVER/other.ipt");
        hub.step(id, r#"{"t":"hello","schema":"teamcraft.cad","version":1}"#);
        let watch = json!({"t": "watch", "add": [tracked, other], "remove": []});
        hub.step(id, &watch.to_string());
        hub.take_work(&state, &root);
        hub.revision_changed("prt-000042", "a");
        assert_eq!(hub.take_work(&state, &root), vec![tracked.clone()]);
        // the live feed names the item (src/live.rs): every revision of it
        hub.item_changed("PRT-000042");
        assert_eq!(hub.take_work(&state, &root), vec![tracked.clone()]);
        hub.item_changed("prt-999999");
        assert!(hub.take_work(&state, &root).is_empty(), "another item");
        // a Get with the structure: every watched file again
        hub.files_changed();
        let mut all = hub.take_work(&state, &root);
        all.sort();
        let mut want = vec![tracked, other];
        want.sort();
        assert_eq!(all, want);
        // nothing connected: nothing to do
        hub.disconnect(id);
        hub.files_changed();
        assert!(hub.take_work(&state, &root).is_empty());
    }

    #[test]
    fn too_many_add_ins_or_watched_files_are_refused() {
        let hub = Hub::default();
        let mut keep = Vec::new();
        for _ in 0..MAX_CLIENTS {
            let (tx, rx) = mpsc::channel(1);
            keep.push(rx);
            assert!(hub.connect(tx).is_some());
        }
        let (tx, _rx) = mpsc::channel(1);
        assert!(hub.connect(tx).is_none());
        let id = 1;
        hub.step(id, r#"{"t":"hello","schema":"teamcraft.cad","version":1}"#);
        for batch in 0..MAX_WATCHED / MAX_BATCH {
            let add: Vec<String> = (0..MAX_BATCH)
                .map(|i| format!("/w/{batch}/{i}.ipt"))
                .collect();
            let line = json!({"t": "watch", "add": add, "remove": []}).to_string();
            assert_eq!(hub.step(id, &line), Step::Nothing);
        }
        let line = r#"{"t":"watch","add":["/w/one-more.ipt"],"remove":[]}"#;
        assert!(matches!(hub.step(id, line), Step::Reply(_)));
    }

    #[derive(Clone)]
    struct FakeDesk;

    impl Desk for FakeDesk {
        async fn welcome(&self) -> Value {
            welcome(Some("Sam Example"), true)
        }
        async fn intent(&self, id: u64, action: &str, _path: &str, program: &str) -> Value {
            intent_ack(id, true, &format!("{action} from {program}"))
        }
    }

    #[tokio::test]
    async fn a_connection_speaks_the_protocol_end_to_end() {
        let hub = Arc::new(Hub::default());
        let (ours, theirs) = tokio::io::duplex(64 * 1024);
        let task = tokio::spawn(connection(hub.clone(), FakeDesk, theirs));
        let (read, mut write) = tokio::io::split(ours);
        let mut lines = tokio::io::BufReader::new(read).lines();
        write
            .write_all(b"{\"t\":\"hello\",\"schema\":\"teamcraft.cad\",\"version\":1,\"cad\":\"inventor\"}\n")
            .await
            .unwrap();
        let welcome: Value =
            serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
        assert_eq!(welcome["t"], "welcome");
        assert_eq!(welcome["user"], "Sam Example");
        write
            .write_all(b"{\"t\":\"intent\",\"id\":9,\"action\":\"show\",\"path\":\"/w/a.ipt\"}\r\n")
            .await
            .unwrap();
        let ack: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
        assert_eq!(ack, intent_ack(9, true, "show from inventor"));
        // an over-long line ends the connection with an error
        write.write_all(&vec![b'x'; MAX_LINE + 10]).await.unwrap();
        let err: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
        assert_eq!(err["t"], "error");
        assert_eq!(err["fatal"], true);
        task.await.unwrap();
        assert!(!hub.connected(), "the hub forgot the add-in");
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn the_pipe_admits_this_user_and_is_taken_once() {
        use tokio::net::windows::named_pipe::ClientOptions;
        let sid = windows::user_sid().expect("the user's SID");
        assert!(sid.starts_with("S-1-"), "{sid}");
        assert_eq!(
            windows::sddl("S-1-5-21-1"),
            "O:S-1-5-21-1D:P(A;;GA;;;S-1-5-21-1)"
        );
        assert_eq!(
            windows::pipe_name("S-1-5-21-1"),
            r"\\.\pipe\teamcraft-cad-S-1-5-21-1"
        );
        // a name of its own: a running TeamCraft keeps the real one
        let name = format!(r"\\.\pipe\teamcraft-cad-test-{}-{sid}", std::process::id());
        let server = windows::create(&name, &sid, true).expect("the first instance");
        // a second window (or a squatter) cannot take the name
        assert!(windows::create(&name, &sid, true).is_err());
        // this user may connect and talk
        let mut client = ClientOptions::new()
            .open(&name)
            .expect("this user connects");
        server.connect().await.unwrap();
        let (read, mut write) = tokio::io::split(server);
        client.write_all(b"{\"t\":\"ping\"}\n").await.unwrap();
        let mut lines = tokio::io::BufReader::new(read).lines();
        assert_eq!(
            lines.next_line().await.unwrap().unwrap(),
            "{\"t\":\"ping\"}"
        );
        write.write_all(b"{\"t\":\"pong\"}\n").await.unwrap();
        let mut answer = vec![0u8; 13];
        client.read_exact(&mut answer).await.unwrap();
        assert_eq!(answer, b"{\"t\":\"pong\"}\n");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn the_socket_lives_in_a_private_folder() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("teamcraft");
        let listener = unix::bind(&dir).unwrap();
        let mode = std::fs::metadata(&dir).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        let sock = std::fs::metadata(dir.join("cad.sock"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(sock & 0o777, 0o600);
        // a second window finds it taken
        assert!(unix::bind(&dir).is_err());
        drop(listener);
        // a stale socket is replaced
        assert!(unix::bind(&dir).is_ok());
        // a folder others may enter is refused
        let open = tmp.path().join("open");
        std::fs::create_dir(&open).unwrap();
        std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(unix::bind(&open).is_err());
    }
}
