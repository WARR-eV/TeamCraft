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
//! this working folder that the action is for ([`check_intent`]), lines of
//! at most 16 KiB. Nothing runs on an intent alone – the user interface asks
//! (check out, get outdated), opens its own dialog (check in, check in all,
//! get latest, new item) or only shows (show), like the SolidCraft bridge
//! (src/scbridge.rs).
//!
//! The other way round this app asks for one thing: `open` – open an
//! assembly of the working folder in a chosen model state and design view
//! (#656, [`open_chosen`]), only of an add-in whose `hello` names it. And
//! `place` – put a part or assembly into the assembly being edited
//! ([`cad_place`]), likewise only of an add-in that names it and has said
//! which assembly that is (`active`).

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
use tokio::sync::{mpsc, oneshot, Notify};

use crate::cadlaunch;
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
pub const ACTIONS: [&str; 8] = [
    "check_out",
    "check_in",
    "get_latest",
    "show",
    "check_out_many",
    "check_in_all",
    "get_outdated",
    "new_item",
];
/// The actions newer than protocol version 1 began with, named in `welcome`:
/// an add-in sends one only to an app that names it.
pub const APP_CAPABILITIES: [&str; 5] = [
    "check_out_many",
    "check_in_all",
    "get_outdated",
    "new_item",
    CAN_PLACE,
];
/// Files of one `check_out_many`.
pub const MAX_INTENT_PATHS: usize = 64;
/// What an add-in reports.
pub const EVENTS: [&str; 6] = [
    "opened",
    "first_change",
    "saved",
    "saved_as",
    "renamed",
    "closed",
];
/// What an add-in names in its `hello` when it opens an assembly in a
/// model state and a design view.
pub const CAN_OPEN: &str = "open";
/// Named by an add-in in its `hello` (it can `place`) and by this app in its
/// `welcome` (it wants to hear which assembly is `active`).
pub const CAN_PLACE: &str = "place";
/// How a `place` ended: the user clicks the spot now, it sits at the origin,
/// or nothing was placed.
pub const PLACE_RESULTS: [&str; 3] = ["picking", "placed", "failed"];
/// The files that can be placed into an assembly.
const PLACEABLE: [&str; 2] = [".ipt", ".iam"];
/// Capabilities read from one `hello`.
const MAX_CAPABILITIES: usize = 16;
/// Longest name of a model state or design view (bytes).
pub const MAX_NAME: usize = 512;
/// How an `open` ended: as chosen, without the choice, not at all.
pub const OPEN_RESULTS: [&str; 3] = ["as_asked", "plain", "failed"];
/// Longest wait for the answer to an `open`. The add-in answers before the
/// CAD program loads the file, so no answer means that the program is busy –
/// and takes the request as soon as it is free.
const OPEN_WAIT: Duration = Duration::from_secs(8);
/// How long the app then waits for `open_done` before it says that the file
/// is still opening; a later `open_done` is told when it comes.
const DONE_WAIT: Duration = Duration::from_secs(3);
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
        /// What it can do for this app ([`CAN_OPEN`]); older add-ins name
        /// nothing.
        capabilities: Vec<String>,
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
        /// The files of a `check_out_many` (`path` is among them), else
        /// empty.
        paths: Vec<String>,
    },
    /// The answer to an `open`, before the CAD program loads the file.
    OpenAck {
        /// Refused because an earlier file is still opening.
        busy: bool,
        id: u64,
        ok: bool,
        text: String,
        /// The CAD program's main window.
        window: Option<i64>,
    },
    /// The CAD program is done with the file of an `open`
    /// ([`OPEN_RESULTS`]).
    OpenDone {
        id: u64,
        result: String,
        text: String,
    },
    /// The assembly being edited now, if any.
    Active {
        path: Option<String>,
    },
    /// The first answer to a `place`.
    PlaceAck {
        id: u64,
        ok: bool,
        text: String,
        window: Option<i64>,
    },
    /// The second answer to a taken `place` ([`PLACE_RESULTS`]).
    PlaceDone {
        id: u64,
        result: String,
        text: String,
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

/// The `paths` of a `check_out_many`: 1 to [`MAX_INTENT_PATHS`] usable
/// paths, `path` among them.
fn intent_paths(v: &Value, path: &str) -> Result<Vec<String>, Refused> {
    let list = v.as_array().filter(|l| !l.is_empty());
    let list = list.ok_or_else(|| refused("no paths"))?;
    if list.len() > MAX_INTENT_PATHS {
        return Err(refused(format!(
            "more than {MAX_INTENT_PATHS} paths in one request"
        )));
    }
    let paths: Vec<String> = list.iter().map(path_of).collect::<Result<_, _>>()?;
    if !paths.iter().any(|p| p == path) {
        return Err(refused("path is not among the paths"));
    }
    Ok(paths)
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
                capabilities: v["capabilities"]
                    .as_array()
                    .map(|list| {
                        list.iter()
                            .take(MAX_CAPABILITIES)
                            .map(|c| short(c, 32))
                            .collect()
                    })
                    .unwrap_or_default(),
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
            // *Check in all* is about every check-out: with no file of the
            // working folder open, the add-in has none to name
            let path = if action == "check_in_all" && v["path"] == "" {
                String::new()
            } else {
                path_of(&v["path"])?
            };
            let paths = if action == "check_out_many" {
                intent_paths(&v["paths"], &path)?
            } else {
                Vec::new()
            };
            Ok(Incoming::Intent {
                id,
                action: action.into(),
                path,
                paths,
            })
        }
        "open_ack" => Ok(Incoming::OpenAck {
            busy: v["busy"].as_bool().unwrap_or(false),
            id: v["id"].as_u64().ok_or_else(|| refused("no id"))?,
            ok: v["ok"].as_bool().unwrap_or(false),
            text: short(&v["text"], 400),
            window: v["window"].as_i64(),
        }),
        "open_done" => {
            let id = v["id"].as_u64().ok_or_else(|| refused("no id"))?;
            let result = v["result"].as_str().unwrap_or("");
            if !OPEN_RESULTS.contains(&result) {
                return Err(refused(format!("unknown result {result:?}")));
            }
            Ok(Incoming::OpenDone {
                id,
                result: result.into(),
                text: short(&v["text"], 400),
            })
        }
        "active" => Ok(Incoming::Active {
            path: match &v["path"] {
                Value::Null => None,
                p => Some(path_of(p)?),
            },
        }),
        "place_ack" => Ok(Incoming::PlaceAck {
            id: v["id"].as_u64().ok_or_else(|| refused("no id"))?,
            ok: v["ok"].as_bool().unwrap_or(false),
            text: short(&v["text"], 400),
            window: v["window"].as_i64(),
        }),
        "place_done" => {
            let id = v["id"].as_u64().ok_or_else(|| refused("no id"))?;
            let result = v["result"].as_str().unwrap_or("");
            if !PLACE_RESULTS.contains(&result) {
                return Err(refused(format!("unknown result {result:?}")));
            }
            Ok(Incoming::PlaceDone {
                id,
                result: result.into(),
                text: short(&v["text"], 400),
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
        Some("deleted") => Some("Deleted on the server".into()),
        Some("in_use") => Some("Cannot be read – open in another program?".into()),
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
        "capabilities": APP_CAPABILITIES,
    })
}

pub fn intent_ack(id: u64, ok: bool, text: &str) -> Value {
    json!({ "t": "intent_ack", "id": id, "ok": ok, "text": text })
}

pub fn error(text: &str, fatal: bool) -> Value {
    json!({ "t": "error", "text": text, "fatal": fatal })
}

/// The model state and design view an Inventor assembly is opened in
/// (#656), from the user interface.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct OpenChoice {
    pub model_state: Option<String>,
    pub design_view: Option<String>,
    /// The user picked it, now or for this item before. Otherwise it is what
    /// the file itself has active, and nothing is said when it is not used.
    pub picked: bool,
}

impl OpenChoice {
    /// Nothing chosen: the CAD program decides as always.
    pub fn is_empty(&self) -> bool {
        self.model_state.is_none() && self.design_view.is_none()
    }

    /// Whether an add-in takes the names ([`usable_name`]).
    pub fn usable(&self) -> bool {
        self.model_state.as_deref().is_none_or(usable_name)
            && self.design_view.as_deref().is_none_or(usable_name)
    }

    /// `model state X and design view Y`.
    pub fn words(&self) -> String {
        let state = self.model_state.iter().map(|n| format!("model state {n}"));
        let view = self.design_view.iter().map(|n| format!("design view {n}"));
        state.chain(view).collect::<Vec<_>>().join(" and ")
    }
}

/// A name of a model state or design view that may go to an add-in: not
/// empty, at most [`MAX_NAME`] bytes, no control characters, and no `<` or
/// `>` – they would change the full document name (`chassis.iam<Name>`).
/// The add-in checks the same (`OpenRules.cs`).
pub fn usable_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME
        && !name.chars().any(|c| c.is_control() || c == '<' || c == '>')
}

/// An assembly to open and the add-ins that may open it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OpenWish {
    /// The CAD program (`inventor`).
    pub program: String,
    /// Its version when the project group asks for one; empty = any.
    pub version: String,
    pub path: String,
    /// The working folder: the add-in opens nothing outside.
    pub folder: String,
    /// The Inventor project file the assembly belongs to.
    pub project: Option<String>,
    pub choice: OpenChoice,
}

/// Asks an add-in to open an assembly.
pub fn open_message(id: u64, want: &OpenWish) -> Value {
    json!({
        "t": "open",
        "id": id,
        "path": want.path,
        "folder": want.folder,
        "project": want.project,
        "model_state": want.choice.model_state,
        "design_view": want.choice.design_view,
    })
}

/// Asks an add-in to place a file into the assembly being edited.
pub fn place_message(id: u64, path: &str, folder: &str, into: &str) -> Value {
    json!({ "t": "place", "id": id, "path": path, "folder": folder, "into": into })
}

/// The file name ends like a part or an assembly.
fn placeable(path: &str) -> bool {
    let name = file_name(path).to_lowercase();
    PLACEABLE.iter().any(|e| name.ends_with(e))
}

/// What the add-in says after this app took an intent.
pub fn taken_text(action: &str) -> &'static str {
    match action {
        "check_out" => "Confirm the check-out in the TeamCraft window.",
        "check_in" => "Check in from the TeamCraft window.",
        "get_latest" => "Choose what to get in the TeamCraft window.",
        "check_out_many" => "Confirm the check-out in the TeamCraft window.",
        "check_in_all" => "Confirm Check in all in the TeamCraft window.",
        "get_outdated" => "Confirm getting the latest files in the TeamCraft window.",
        "new_item" => "Fill in the new item in the TeamCraft window.",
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

/// What an add-in asks for, as received.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Intent {
    pub action: String,
    pub path: String,
    /// `check_out_many`: the files.
    pub paths: Vec<String>,
    /// `get_outdated`: what this add-in watches.
    pub watched: Vec<String>,
    /// The connection that asks.
    pub connection: u64,
}

/// One of the files of a request for several.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RequestItem {
    pub item: String,
    pub revision: String,
    pub project: Option<String>,
    /// The file's place in the working folder (`/` separated).
    pub file: String,
}

impl From<Entry> for RequestItem {
    fn from(e: Entry) -> Self {
        RequestItem {
            item: e.item,
            revision: e.revision,
            project: e.project,
            file: e.path,
        }
    }
}

/// An intent of an add-in that this app takes: the user interface acts on
/// it (event `cad-request`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Request {
    pub action: String,
    /// Empty (with `revision`) when `path` is a file that is not from
    /// TeamCraft (`new_item`; `check_in_all` and `get_outdated` may name one).
    pub item: String,
    pub revision: String,
    pub project: Option<String>,
    /// The place of `path` in the working folder (`/` separated).
    pub file: String,
    /// The CAD program that asks (`inventor`), from its `hello`.
    pub program: String,
    /// The add-in's connection: event `cad-gone` names it when it ends.
    pub connection: u64,
    /// `check_out_many`: one per revision. `get_outdated`: the watched files
    /// of revisions, of which the user interface takes the outdated ones.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<RequestItem>,
}

/// The file of a revision at `path`, or why there is none (the text the
/// add-in shows).
fn tracked(root: &Path, state: &layout::State, path: &str) -> Result<Entry, String> {
    let name = file_name(path);
    match locate(root, state, path) {
        Located::Outside => Err(format!("{name} is not in your TeamCraft working folder.")),
        Located::New => Err(format!(
            "{name} is not in TeamCraft yet – add it in TeamCraft (New on this computer)."
        )),
        Located::Tracked(e) => Ok(*e),
    }
}

/// Checks an intent: a known action, and every file it names (and, for
/// `get_outdated`, every file it watches) looked up in this working folder.
///
/// - `check_out`, `check_in`, `get_latest`, `show`: `path` is a file of this
///   working folder that came from TeamCraft.
/// - `check_out_many`: so is every one of `paths`.
/// - `check_in_all`, `get_outdated`: `path` is in the working folder; they act
///   on the user's check-outs and on the watched files of revisions.
/// - `new_item`: `path` is a file in the working folder that is not from
///   TeamCraft.
///
/// `Err` is the text the add-in shows.
pub fn check_intent(
    root: &Path,
    state: &layout::State,
    intent: &Intent,
    program: &str,
) -> Result<Request, String> {
    let action = intent.action.as_str();
    if !ACTIONS.contains(&action) {
        return Err(format!("TeamCraft does not know the action {action:?}."));
    }
    let path = intent.path.as_str();
    let request = |of: Option<RequestItem>, items: Vec<RequestItem>| {
        let (item, revision, project, file) = match of {
            Some(i) => (i.item, i.revision, i.project, i.file),
            None => Default::default(),
        };
        Request {
            action: action.into(),
            item,
            revision,
            project,
            file,
            program: program.into(),
            connection: intent.connection,
            items,
        }
    };
    let outside = || {
        format!(
            "{} is not in your TeamCraft working folder.",
            file_name(path)
        )
    };
    match action {
        "new_item" => match locate(root, state, path) {
            Located::Outside => Err(outside()),
            Located::Tracked(_) => Err(format!("{} is in TeamCraft already.", file_name(path))),
            Located::New => {
                let file = layout::rel_below(root, Path::new(path)).ok_or_else(outside)?;
                if !Path::new(path).is_file() {
                    return Err(format!("Save {} first.", file_name(path)));
                }
                let mut r = request(None, Vec::new());
                r.project = file.split_once('/').map(|(group, _)| group.to_string());
                r.file = file;
                Ok(r)
            }
        },
        "check_in_all" if path.is_empty() => Ok(request(None, Vec::new())),
        "check_in_all" | "get_outdated" => {
            let of = match locate(root, state, path) {
                Located::Outside => return Err(outside()),
                Located::New => None,
                Located::Tracked(e) => Some(RequestItem::from(*e)),
            };
            let mut items = Vec::new();
            if action == "get_outdated" {
                let mut seen = BTreeSet::new();
                for p in &intent.watched {
                    if let Located::Tracked(e) = locate(root, state, p) {
                        if seen.insert(layout::key_of(&e.path)) {
                            items.push(RequestItem::from(*e));
                        }
                    }
                }
                if items.is_empty() {
                    return Err("None of the open files is from TeamCraft.".into());
                }
            }
            Ok(request(of, items))
        }
        "check_out_many" => {
            let primary = RequestItem::from(tracked(root, state, path)?);
            let mut seen = BTreeSet::new();
            let mut items = Vec::new();
            // the revision of `path` first
            for p in std::iter::once(path).chain(intent.paths.iter().map(String::as_str)) {
                let e = tracked(root, state, p)?;
                if seen.insert((e.item.to_lowercase(), e.revision.to_lowercase())) {
                    items.push(RequestItem::from(e));
                }
            }
            Ok(request(Some(primary), items))
        }
        _ => {
            let of = RequestItem::from(tracked(root, state, path)?);
            Ok(request(Some(of), Vec::new()))
        }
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
    /// The CAD program's version, as it names it (`2026.2`).
    version: String,
    /// Takes an `open` ([`CAN_OPEN`]).
    can_open: bool,
    /// Takes a `place` ([`CAN_PLACE`]).
    can_place: bool,
    /// The assembly being edited there.
    assembly: Option<String>,
    /// When it said so last: the newest assembly takes a `place`.
    assembly_at: u64,
    greeted: bool,
    /// The add-in's process, as the pipe names it (Windows).
    process: Option<u32>,
    watched: BTreeSet<String>,
    /// The last `state` line sent per path: only changes are sent again.
    sent: HashMap<String, String>,
}

/// An `open` an add-in was asked for and has not finished.
struct Opening {
    client: u64,
    /// A `place`, not an `open`.
    place: bool,
    /// The file name, for messages.
    file: String,
    /// Who waits for the answer ([`Hub::open_to_end`]), until it came.
    answer: Option<oneshot::Sender<OpenAnswer>>,
    /// Who waits for `open_done`; nobody any more: the user is told then.
    done: Option<oneshot::Sender<Ended>>,
    /// The chosen words, when the user picked them, and the add-in's remark:
    /// what is said once the file is open as asked.
    words: Option<String>,
    remark: String,
}

/// How an `open` ended, with what to tell the user.
#[derive(Clone, Debug, PartialEq)]
pub struct Ended {
    /// One of [`OPEN_RESULTS`].
    pub result: String,
    pub text: String,
}

/// The first answer to an `open`.
#[derive(Clone, Debug, PartialEq)]
struct OpenAnswer {
    ok: bool,
    text: String,
    window: Option<i64>,
    busy: bool,
}

/// What came of asking an add-in to open a file.
#[derive(Clone, Debug, PartialEq)]
pub enum Asked {
    /// No connected add-in can.
    NoAddin,
    /// The add-in opens it, in a CAD program of this version with this main
    /// window. It may have a remark for the user, else it is empty.
    Taken {
        version: String,
        window: Option<i64>,
        remark: String,
    },
    /// The CAD program is busy; it opens the file once it is free.
    Busy { version: String },
    /// The add-in does not open it: why.
    Refused(String),
    /// The CAD program is still opening an earlier file: nothing is to be
    /// opened now.
    StillOpening(String),
}

/// The assembly a *Place in Inventor* goes into.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PlaceTarget {
    /// The assembly's file name.
    pub name: String,
    /// Its path as the add-in spells it: `into` of the `place`.
    pub path: String,
    /// The CAD program (`inventor`).
    pub program: String,
    /// The add-in's connection.
    pub connection: u64,
}

/// What came of asking an add-in to place a file.
#[derive(Clone, Debug, PartialEq)]
pub enum Placed {
    /// No connected add-in has an assembly being edited.
    NoTarget,
    /// The add-in places it; the CAD program's main window.
    Taken { window: Option<i64> },
    /// The CAD program is busy; it places the file once it is free.
    Busy,
    /// The add-in does not: why.
    Refused(String),
}

#[derive(Default)]
struct Inner {
    /// Counts the `active` messages.
    activations: u64,
    next_id: u64,
    next_open: u64,
    openings: HashMap<u64, Opening>,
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
        intent: Intent,
    },
    /// Tell the user how opening a file ended when it is not as chosen.
    OpenEnded {
        text: String,
        failed: bool,
    },
    /// The assembly a `place` would go into may be another one now.
    PlacesChanged,
    /// Tell the user what became of a `place`.
    PlaceEnded {
        text: String,
        failed: bool,
    },
    /// Send this and end the connection.
    Close(Value),
    Nothing,
}

/// The leading number of a version (`2026` of `2026.2`).
fn major(version: &str) -> &str {
    let end = version
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(version.len());
    &version[..end]
}

/// The add-in that is asked to open `want`: of its CAD program, in the
/// version the group asks for (the leading number), one that can. One that
/// has the file open goes first, then the one that connected last.
fn opener(clients: &BTreeMap<u64, Client>, want: &OpenWish) -> Option<u64> {
    clients
        .iter()
        .filter(|(_, c)| c.greeted && c.can_open && c.program == want.program)
        .filter(|(_, c)| want.version.is_empty() || major(&c.version) == major(&want.version))
        .max_by_key(|(id, c)| {
            let open = c.watched.iter().any(|p| p.eq_ignore_ascii_case(&want.path));
            (open, **id)
        })
        .map(|(id, _)| *id)
}

/// The add-in a `place` goes to: the one that named its assembly last, of
/// those that edit `into` when one is given.
fn place_client<'a>(
    clients: &'a BTreeMap<u64, Client>,
    into: Option<&str>,
) -> Option<(u64, &'a Client)> {
    clients
        .iter()
        .filter(|(_, c)| c.greeted && c.can_place && c.assembly.is_some())
        .filter(|(_, c)| into.is_none() || c.assembly.as_deref() == into)
        .max_by_key(|(_, c)| c.assembly_at)
        .map(|(id, c)| (*id, c))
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
                version: String::new(),
                can_open: false,
                can_place: false,
                assembly: None,
                assembly_at: 0,
                greeted: false,
                process: None,
                watched: BTreeSet::new(),
                sent: HashMap::new(),
            },
        );
        Some(id)
    }

    pub fn disconnect(&self, id: u64) {
        let mut inner = self.lock();
        inner.clients.remove(&id);
        // who waits for its answer learns that none comes
        inner.openings.retain(|_, o| o.client != id);
    }

    /// The process of the add-in of connection `id`.
    pub fn set_process(&self, id: u64, process: u32) {
        if let Some(c) = self.lock().clients.get_mut(&id) {
            c.process = Some(process);
        }
    }

    /// [`Hub::open_to_end`] for who does not wait for the file to load.
    #[cfg(test)]
    pub async fn open(&self, want: &OpenWish, wait: Duration) -> Asked {
        self.open_to_end(want, wait).await.0
    }

    /// Asks an add-in to open an assembly in a model state and a design view
    /// and waits for its answer, at most `wait` – not for the file to load.
    /// For a taken one, the receiver hears how it ended; dropped or closed,
    /// the user is told instead ([`Step::OpenEnded`]).
    pub async fn open_to_end(
        &self,
        want: &OpenWish,
        wait: Duration,
    ) -> (Asked, Option<oneshot::Receiver<Ended>>) {
        let (version, answer, end) = {
            let mut guard = self.lock();
            let inner = &mut *guard;
            let Some(client) = opener(&inner.clients, want) else {
                return (Asked::NoAddin, None);
            };
            inner.next_open += 1;
            let id = inner.next_open;
            let line = open_message(id, want).to_string();
            if line.len() >= MAX_LINE {
                return (Asked::Refused("the path is too long.".into()), None);
            }
            let c = &inner.clients[&client];
            // the user just clicked: the add-in's program may come to the
            // front, with whatever it asks while it opens the file
            if let Some(process) = c.process {
                cadlaunch::allow_foreground(process);
            }
            if c.tx.try_send(line).is_err() {
                // not reading any more
                return (Asked::NoAddin, None);
            }
            let (tx, rx) = oneshot::channel();
            let (done, end) = oneshot::channel();
            let opening = Opening {
                client,
                place: false,
                file: file_name(&want.path).to_string(),
                answer: Some(tx),
                done: Some(done),
                words: want.choice.picked.then(|| want.choice.words()),
                remark: String::new(),
            };
            let version = c.version.clone();
            inner.openings.insert(id, opening);
            (version, rx, end)
        };
        let asked = match tokio::time::timeout(wait, answer).await {
            Ok(Ok(a)) if a.ok => {
                let taken = Asked::Taken {
                    version,
                    window: a.window,
                    remark: a.text,
                };
                return (taken, Some(end));
            }
            Ok(Ok(a)) if a.busy => Asked::StillOpening(a.text),
            Ok(Ok(a)) => Asked::Refused(a.text),
            // the CAD program or its add-in went away
            Ok(Err(_)) => Asked::NoAddin,
            Err(_) => Asked::Busy { version },
        };
        (asked, None)
    }

    /// The add-in and the assembly a `place` goes to: of those that can, the
    /// one that named its assembly last.
    pub fn place_target(&self) -> Option<PlaceTarget> {
        place_client(&self.lock().clients, None).map(|(id, c)| PlaceTarget {
            name: file_name(c.assembly.as_deref().unwrap_or("")).to_string(),
            path: c.assembly.clone().unwrap_or_default(),
            program: c.program.clone(),
            connection: id,
        })
    }

    /// Asks the add-in that edits the assembly `into` (the one the user saw,
    /// [`PlaceTarget::path`]) to place the file `path` of the working folder
    /// `folder` there, and waits for its answer, at most `wait`.
    pub async fn place(&self, path: &str, folder: &str, into: &str, wait: Duration) -> Placed {
        let answer = {
            let mut guard = self.lock();
            let inner = &mut *guard;
            let Some((client, c)) = place_client(&inner.clients, Some(into)) else {
                return match place_client(&inner.clients, None) {
                    Some((_, other)) => Placed::Refused(format!(
                        "{} was meant for {}, but {} is active in Inventor now. Nothing was placed.",
                        file_name(path),
                        file_name(into),
                        file_name(other.assembly.as_deref().unwrap_or(""))
                    )),
                    None => Placed::NoTarget,
                };
            };
            inner.next_open += 1;
            let id = inner.next_open;
            let line = place_message(id, path, folder, into).to_string();
            if line.len() >= MAX_LINE {
                return Placed::Refused("The path is too long.".into());
            }
            if c.tx.try_send(line).is_err() {
                return Placed::NoTarget;
            }
            let (tx, rx) = oneshot::channel();
            let opening = Opening {
                client,
                place: true,
                file: file_name(path).to_string(),
                answer: Some(tx),
                done: None,
                words: None,
                remark: String::new(),
            };
            inner.openings.insert(id, opening);
            rx
        };
        match tokio::time::timeout(wait, answer).await {
            Ok(Ok(a)) if a.ok => Placed::Taken { window: a.window },
            Ok(Ok(a)) => Placed::Refused(a.text),
            Ok(Err(_)) => Placed::NoTarget,
            Err(_) => Placed::Busy,
        }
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
            Incoming::Hello {
                cad,
                cad_version,
                capabilities,
                ..
            } => {
                // a new hello starts the watch list from scratch
                client.greeted = true;
                client.program = cad;
                client.version = cad_version;
                client.can_open = capabilities.iter().any(|c| c == CAN_OPEN);
                client.can_place = capabilities.iter().any(|c| c == CAN_PLACE);
                client.assembly = None;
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
            Incoming::Intent {
                id: intent_id,
                action,
                path,
                paths,
            } => {
                // only the files this very add-in watches
                let watched = if action == "get_outdated" {
                    client.watched.iter().cloned().collect()
                } else {
                    Vec::new()
                };
                Step::Intent {
                    id: intent_id,
                    intent: Intent {
                        connection: id,
                        action,
                        path,
                        paths,
                        watched,
                    },
                }
            }
            Incoming::OpenAck {
                busy,
                id: open,
                ok,
                text,
                window,
            } => {
                let opening = inner
                    .openings
                    .get_mut(&open)
                    .filter(|o| o.client == id && !o.place);
                let Some(opening) = opening else {
                    return Step::Nothing;
                };
                let file = opening.file.clone();
                let answer = OpenAnswer {
                    ok,
                    text: text.clone(),
                    window,
                    busy,
                };
                if ok {
                    opening.remark = text.clone();
                }
                let heard = opening
                    .answer
                    .take()
                    .is_some_and(|tx| tx.send(answer).is_ok());
                if ok {
                    return Step::Nothing;
                }
                inner.openings.remove(&open);
                if heard {
                    Step::Nothing
                } else {
                    // refused after the wait was over: nobody opens it now
                    Step::OpenEnded {
                        text: format!("{file} was not opened: {text}"),
                        failed: true,
                    }
                }
            }
            Incoming::OpenDone {
                id: open,
                result,
                text,
            } => {
                if inner
                    .openings
                    .get(&open)
                    .is_none_or(|o| o.client != id || o.place)
                {
                    return Step::Nothing;
                }
                let Some(opening) = inner.openings.remove(&open) else {
                    return Step::Nothing;
                };
                let text = match (result.as_str(), &opening.words) {
                    ("as_asked", _) if !opening.remark.is_empty() => {
                        format!("Inventor opened {}. {}", opening.file, opening.remark)
                    }
                    ("as_asked", Some(words)) => {
                        format!("Inventor opened {} as chosen: {words}.", opening.file)
                    }
                    ("as_asked", None) => format!("Inventor opened {}.", opening.file),
                    _ => text,
                };
                let failed = result == "failed";
                let waited = opening.done.is_some_and(|tx| {
                    tx.send(Ended {
                        result,
                        text: text.clone(),
                    })
                    .is_ok()
                });
                if waited {
                    Step::Nothing
                } else {
                    Step::OpenEnded { text, failed }
                }
            }
            Incoming::Active { path } => {
                let assembly = path.filter(|p| p.to_lowercase().ends_with(".iam"));
                inner.activations += 1;
                client.assembly_at = inner.activations;
                if client.assembly == assembly {
                    return Step::Nothing;
                }
                client.assembly = assembly;
                Step::PlacesChanged
            }
            Incoming::PlaceAck {
                id: place,
                ok,
                text,
                window,
            } => {
                let opening = inner.openings.get_mut(&place);
                let Some(opening) = opening.filter(|o| o.client == id && o.place) else {
                    return Step::Nothing;
                };
                let file = opening.file.clone();
                let answer = OpenAnswer {
                    ok,
                    text: text.clone(),
                    window,
                    busy: false,
                };
                let heard = opening
                    .answer
                    .take()
                    .is_some_and(|tx| tx.send(answer).is_ok());
                if ok {
                    return Step::Nothing;
                }
                inner.openings.remove(&place);
                if heard {
                    Step::Nothing
                } else {
                    // some reasons of the add-in begin that way themselves
                    let start = format!("{file} was not placed");
                    let text = if text.starts_with(&start) {
                        text
                    } else {
                        format!("{start}: {text}")
                    };
                    Step::PlaceEnded { text, failed: true }
                }
            }
            Incoming::PlaceDone {
                id: place,
                result,
                text,
            } => {
                if inner
                    .openings
                    .get(&place)
                    .is_none_or(|o| o.client != id || !o.place)
                {
                    return Step::Nothing;
                }
                inner.openings.remove(&place);
                Step::PlaceEnded {
                    text,
                    failed: result == "failed",
                }
            }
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
        intent: Intent,
        program: &str,
    ) -> impl std::future::Future<Output = Value> + Send;
    /// A file this app asked the add-in to open is open, but not as chosen –
    /// or not at all (`failed`): tells the user.
    fn open_ended(&self, text: &str, failed: bool);
    /// The add-in of this connection is gone.
    fn gone(&self, _connection: u64) {}
    /// The assembly a `place` would go into changed.
    fn places_changed(&self) {}
    /// What became of a `place`.
    fn place_ended(&self, _text: &str, _failed: bool) {}
}

/// One add-in, until it goes or breaks the protocol.
#[cfg(any(unix, test))]
pub async fn connection<S, D>(hub: Arc<Hub>, desk: D, stream: S)
where
    S: AsyncRead + AsyncWrite + Send + 'static,
    D: Desk,
{
    connection_of(hub, desk, stream, None).await;
}

/// [`connection`] of an add-in whose process is known.
async fn connection_of<S, D>(hub: Arc<Hub>, desk: D, stream: S, process: Option<u32>)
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
    if let Some(process) = process {
        hub.set_process(id, process);
    }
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
            Step::OpenEnded { text, failed } => {
                desk.open_ended(&text, failed);
                continue;
            }
            Step::PlacesChanged => {
                desk.places_changed();
                continue;
            }
            Step::PlaceEnded { text, failed } => {
                desk.place_ended(&text, failed);
                continue;
            }
            Step::Welcome => desk.welcome().await,
            Step::Intent { id: n, intent } => {
                let program = hub.program(id);
                desk.intent(n, intent, &program).await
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
    desk.gone(id);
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

    async fn intent(&self, id: u64, intent: Intent, program: &str) -> Value {
        let root = {
            let state = self.0.state::<crate::AppState>();
            crate::commands::workspace_root(&self.0, &state)
        };
        let program = program.to_string();
        let checked = tokio::task::spawn_blocking(move || {
            let state = layout::State::load(&root);
            check_intent(&root, &state, &intent, &program)
        })
        .await
        .unwrap_or_else(|_| Err("TeamCraft could not read its working folder.".into()));
        match checked {
            Ok(request) => {
                // the user decides in the TeamCraft window: bring it up
                if let Some(w) = self.0.get_webview_window("main") {
                    let _ = w.unminimize();
                    let _ = w.show();
                    // the dialog's buttons must not be behind the taskbar
                    crate::windowfit::fit_to_work_area(&w);
                    let _ = w.set_focus();
                }
                let text = taken_text(&request.action);
                let _ = self.0.emit("cad-request", &request);
                intent_ack(id, true, text)
            }
            Err(why) => intent_ack(id, false, &why),
        }
    }

    fn open_ended(&self, text: &str, failed: bool) {
        let _ = self
            .0
            .emit("cad-open-ended", json!({ "text": text, "failed": failed }));
    }

    fn gone(&self, connection: u64) {
        let _ = self.0.emit("cad-gone", connection);
    }

    fn places_changed(&self) {
        let _ = self.0.emit("cad-places", ());
    }

    fn place_ended(&self, text: &str, failed: bool) {
        let _ = self
            .0
            .emit("cad-place-ended", json!({ "text": text, "failed": failed }));
    }
}

// ---------------------------------------------------------------------------
// Placing a part or an assembly into the assembly being edited
// ---------------------------------------------------------------------------

/// Where *Place in Inventor* would put a file now; `None`: no button.
#[tauri::command]
pub fn cad_place_target(state: tauri::State<'_, crate::AppState>) -> Option<PlaceTarget> {
    state.cad_link.place_target()
}

/// *Place in Inventor*: asks the add-in to put the part or assembly `file`
/// of a revision into the assembly being edited. The user interface gets the
/// file first; nothing is checked out. Returns what to tell the user.
#[tauri::command]
pub async fn cad_place(
    app: AppHandle,
    state: tauri::State<'_, crate::AppState>,
    project: Option<String>,
    item: String,
    code: String,
    file: String,
    into: String,
) -> Result<String, crate::api::ApiError> {
    use crate::api::ApiError;
    if !placeable(&file) {
        return Err(ApiError::local(format!(
            "{file} is not an Inventor part or assembly."
        )));
    }
    let api = crate::commands::signed_in_api(&state)?;
    let root = crate::commands::workspace_root(&app, &state);
    let (_, found) =
        crate::workspace::locate(&api, &root, project.as_deref(), &item, &code, &file).await?;
    let Some(path) = found.filter(|p| p.is_file()) else {
        return Err(ApiError::local(format!(
            "{file} is not in the working folder – get the files first."
        )));
    };
    let (Some(path), Some(folder)) = (path_text(&path), path_text(&root)) else {
        return Err(ApiError::local("The path is too long."));
    };
    match state.cad_link.place(&path, &folder, &into, OPEN_WAIT).await {
        Placed::NoTarget => Err(ApiError::local(
            "No assembly is active in an Inventor with the TeamCraft add-in.",
        )),
        Placed::Refused(why) => Err(ApiError::local(why)),
        Placed::Busy => {
            Ok("Inventor is busy – it places the file if it gets free within 20 seconds.".into())
        }
        Placed::Taken { window } => {
            if let Some(window) = window {
                // the user clicks the spot there
                let _ = tokio::task::spawn_blocking(move || {
                    if let Some(p) = cadlaunch::installed()
                        .iter()
                        .find(|p| p.family == "inventor")
                    {
                        cadlaunch::raise_window(p, window);
                    }
                })
                .await;
            }
            Ok(format!("Placing {file} in Inventor …"))
        }
    }
}

// ---------------------------------------------------------------------------
// Opening an assembly in a chosen model state and design view (#656)
// ---------------------------------------------------------------------------

/// What [`open_chosen`] did.
#[derive(Debug, PartialEq)]
pub enum Chosen {
    /// The add-in of a running Inventor opens the file. `other`: the version
    /// that does when it is not the planned one ("Inventor 2025").
    /// `pending` is empty once the file is open; else it is what to say
    /// instead of "Opened": the CAD program is still at it.
    Taken {
        other: String,
        note: String,
        pending: String,
    },
    /// Nothing was opened, and nothing else is to be: why.
    Failed(String),
    /// Open the file as always, and say this (empty = nothing).
    Without(String),
}

/// A path as the CAD program spells it: one kind of separator on Windows;
/// `None` when it is not text or longer than an add-in takes.
fn path_text(p: &Path) -> Option<String> {
    let s = p.to_str()?;
    let s = if cfg!(windows) {
        s.replace('/', "\\")
    } else {
        s.to_string()
    };
    (s.len() <= MAX_PATH).then_some(s)
}

/// Opens the assembly `path` of the working folder `root` in the chosen
/// model state and design view, through the add-in in a running Inventor –
/// in the version of `program` unless `any_version` will do. Nothing else
/// can pass the choice on, so without such an add-in the caller opens the
/// file as always; the user is told when the choice was their own.
pub async fn open_chosen(
    hub: &Hub,
    program: &cadlaunch::Installed,
    any_version: bool,
    path: &Path,
    root: &Path,
    choice: &OpenChoice,
) -> Chosen {
    if program.family != "inventor" || choice.is_empty() {
        return Chosen::Without(String::new());
    }
    let words = choice.words();
    let without = |why: &str| {
        Chosen::Without(if choice.picked {
            format!("Not in {words}: {why}")
        } else {
            String::new()
        })
    };
    if !choice.usable() {
        return without("that name cannot be passed on to Inventor.");
    }
    let (Some(file), Some(folder)) = (path_text(path), path_text(root)) else {
        return without("the path is too long.");
    };
    let (p, r) = (path.to_path_buf(), root.to_path_buf());
    let project = tokio::task::spawn_blocking(move || cadlaunch::project_file(&p, &r))
        .await
        .ok()
        .flatten();
    let want = OpenWish {
        program: program.family.clone(),
        version: if any_version {
            String::new()
        } else {
            program.version.clone()
        },
        path: file,
        folder,
        project: project.as_deref().and_then(path_text),
        choice: choice.clone(),
    };
    // another version than the planned one (the group asks for none)
    let other = |version: &str| {
        let running = major(version);
        if running.is_empty() || running == major(&program.version) {
            String::new()
        } else {
            format!("{} {running}", cadlaunch::short_name(&program.family))
        }
    };
    let still = format!(
        "Inventor is opening {}. It may be waiting for an answer – look at Inventor.",
        file_name(&want.path)
    );
    let (asked, end) = hub.open_to_end(&want, OPEN_WAIT).await;
    match asked {
        Asked::NoAddin => without("that needs the TeamCraft add-in in a running Inventor."),
        Asked::Refused(why) => without(&why),
        Asked::StillOpening(why) => Chosen::Failed(why),
        Asked::Busy { version } => Chosen::Taken {
            other: other(&version),
            note: String::new(),
            pending: still,
        },
        Asked::Taken {
            version,
            window,
            remark,
        } => {
            if let Some(window) = window {
                let program = program.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    cadlaunch::raise_window(&program, window);
                })
                .await;
            }
            // the add-in's remark: the assembly was open already, so it may
            // show another model state or design view
            let mut note = if !choice.picked {
                String::new()
            } else if remark.is_empty() {
                format!("As chosen: {words}.")
            } else {
                remark
            };
            let mut pending = String::new();
            let ended = match end {
                Some(mut end) => match tokio::time::timeout(DONE_WAIT, &mut end).await {
                    Ok(Ok(ended)) => Some(ended),
                    // the CAD program or its add-in went: no `open_done` comes
                    Ok(Err(_)) => {
                        return Chosen::Failed(format!(
                            "Inventor closed before {} was open.",
                            file_name(&want.path)
                        ));
                    }
                    Err(_) => {
                        // from here on a late `open_done` is told by itself;
                        // one that came just now is still here
                        end.close();
                        end.try_recv().ok()
                    }
                },
                None => None,
            };
            match ended {
                Some(e) if e.result == "as_asked" => {}
                Some(e) if e.result == "failed" => return Chosen::Failed(e.text),
                Some(e) => note = e.text,
                None => {
                    note = String::new();
                    pending = still;
                }
            }
            Chosen::Taken {
                other: other(&version),
                note,
                pending,
            }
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
                let process = windows::client_process(&current);
                tauri::async_runtime::spawn(connection_of(
                    hub.clone(),
                    app.clone(),
                    current,
                    process,
                ));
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

    #[link(name = "kernel32")]
    extern "system" {
        fn GetNamedPipeClientProcessId(pipe: *mut c_void, process_id: *mut u32) -> i32;
    }

    /// The process at the other end of a connected pipe.
    pub fn client_process(server: &NamedPipeServer) -> Option<u32> {
        use std::os::windows::io::AsRawHandle;
        let mut process = 0u32;
        // SAFETY: the handle is the server's own open pipe; `process` is a
        // plain value the call writes.
        let ok = unsafe {
            GetNamedPipeClientProcessId(server.as_raw_handle().cast::<c_void>(), &mut process)
        };
        (ok != 0 && process != 0).then_some(process)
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
                Incoming::OpenAck { .. } => "open_ack",
                Incoming::OpenDone { .. } => "open_done",
                Incoming::Active { .. } => "active",
                Incoming::PlaceAck { .. } => "place_ack",
                Incoming::PlaceDone { .. } => "place_done",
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
        let hello = parse(&vectors()["add_in_sends"][0]["line"].to_string()).unwrap();
        assert!(
            matches!(&hello, Incoming::Hello { capabilities, .. } if *capabilities == [CAN_OPEN, CAN_PLACE]),
            "{hello:?}"
        );
        // an older add-in names nothing it can do
        let older = parse(r#"{"t":"hello","schema":"teamcraft.cad","version":1}"#).unwrap();
        assert!(matches!(older, Incoming::Hello { capabilities, .. } if capabilities.is_empty()));
    }

    #[test]
    fn the_names_of_an_open_are_the_pinned_ones() {
        let names = vectors()["open_names"].clone();
        for n in names["taken"].as_array().unwrap() {
            assert!(usable_name(n.as_str().unwrap()), "{n}");
        }
        for n in names["refused"].as_array().unwrap() {
            assert!(!usable_name(n.as_str().unwrap()), "{n}");
        }
        assert!(usable_name(&"a".repeat(MAX_NAME)));
        assert!(!usable_name(&"a".repeat(MAX_NAME + 1)));
        let choice = |state: Option<&str>, view: Option<&str>| OpenChoice {
            model_state: state.map(str::to_string),
            design_view: view.map(str::to_string),
            picked: true,
        };
        assert!(choice(None, None).is_empty() && choice(None, None).usable());
        assert!(!choice(None, Some("Front")).is_empty());
        assert!(choice(Some("Light"), Some("Front")).usable());
        assert!(!choice(Some("Light"), Some("<Front>")).usable());
        assert!(!choice(Some(""), None).usable());
        assert_eq!(choice(Some("Light"), None).words(), "model state Light");
        assert_eq!(
            choice(Some("Light"), Some("Front")).words(),
            "model state Light and design view Front"
        );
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
        let why = check_intent(
            root,
            &layout::State::default(),
            &intent("show", outside),
            "inventor",
        )
        .unwrap_err();
        assert_eq!(intent_ack(8, false, &why), sends[3]["line"]);
        let refused = parse(r#"{"t":"hello","schema":"teamcraft.cad","version":2}"#).unwrap_err();
        assert_eq!(error(&refused.text, refused.fatal), sends[4]["line"]);
        assert_eq!(json!({"t": "pong"}), sends[5]["line"]);
        let mut want = OpenWish {
            program: "inventor".into(),
            path: "C:\\Users\\sam\\Documents\\TeamCraft\\ROVER\\chassis.iam".into(),
            folder: "C:\\Users\\sam\\Documents\\TeamCraft".into(),
            project: Some("C:\\Users\\sam\\Documents\\TeamCraft\\ROVER\\Rover.ipj".into()),
            choice: OpenChoice {
                model_state: Some("Lightweight".into()),
                design_view: Some("Without covers".into()),
                picked: true,
            },
            ..OpenWish::default()
        };
        assert_eq!(open_message(3, &want), sends[6]["line"]);
        want.project = None;
        want.choice.model_state = None;
        assert_eq!(open_message(4, &want), sends[7]["line"]);
        for (n, action) in ["check_out_many", "check_in_all", "get_outdated", "new_item"]
            .into_iter()
            .enumerate()
        {
            assert_eq!(APP_CAPABILITIES[n], action);
            assert_eq!(
                intent_ack(9 + n as u64, true, taken_text(action)),
                sends[8 + n]["line"]
            );
        }
        assert_eq!(
            intent_ack(13, false, "bracket.ipt is in TeamCraft already."),
            sends[12]["line"]
        );
        assert_eq!(APP_CAPABILITIES[4], CAN_PLACE);
        assert_eq!(
            place_message(
                5,
                "C:\\Users\\sam\\Documents\\TeamCraft\\ROVER\\bracket.ipt",
                "C:\\Users\\sam\\Documents\\TeamCraft",
                "C:\\Users\\sam\\Documents\\TeamCraft\\ROVER\\chassis.iam"
            ),
            sends[13]["line"]
        );
        assert_eq!(sends.as_array().unwrap().len(), 14);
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

    fn intent(action: &str, path: &str) -> Intent {
        Intent {
            action: action.into(),
            path: path.into(),
            ..Intent::default()
        }
    }

    /// A working folder with two files of one revision, one of another and a
    /// file that is not from TeamCraft, which exists on disk.
    fn several() -> (PathBuf, layout::State) {
        let root = std::env::temp_dir().join(format!(
            "tc-cadlink-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(root.join("ROVER/chassis")).unwrap();
        std::fs::write(root.join("ROVER/chassis/new.ipt"), b"x").unwrap();
        let mut state = layout::State::default();
        for (path, item, rev) in [
            ("ROVER/chassis/bracket.ipt", "PRT-000042", "A"),
            ("ROVER/chassis/bracket.idw", "PRT-000042", "A"),
            ("ROVER/chassis/wheel.ipt", "PRT-000043", "B"),
        ] {
            state.insert(entry(path, item, rev, false));
        }
        (root, state)
    }

    fn many(root: &Path, first: &str, all: &[&str]) -> Intent {
        Intent {
            paths: all.iter().map(|p| abs(root, p)).collect(),
            ..intent("check_out_many", &abs(root, first))
        }
    }

    #[test]
    fn check_out_many_lists_each_revision_once_and_names_a_file_it_refuses() {
        let (root, state) = several();
        let want = many(
            &root,
            "ROVER/chassis/wheel.ipt",
            &[
                "ROVER/chassis/bracket.ipt",
                "ROVER/chassis/bracket.idw",
                "ROVER/chassis/wheel.ipt",
                "ROVER/chassis/wheel.ipt",
            ],
        );
        let r = check_intent(&root, &state, &want, "inventor").unwrap();
        assert_eq!((r.item.as_str(), r.revision.as_str()), ("PRT-000043", "B"));
        let listed: Vec<&str> = r.items.iter().map(|i| i.item.as_str()).collect();
        assert_eq!(listed, ["PRT-000043", "PRT-000042"]);
        for (bad, why) in [
            ("ROVER/chassis/new.ipt", "new.ipt is not in TeamCraft yet"),
            (
                "ROVER/../../x.ipt",
                "x.ipt is not in your TeamCraft working folder.",
            ),
            (
                ".teamcraft/state.json",
                "state.json is not in your TeamCraft working folder.",
            ),
        ] {
            let want = many(
                &root,
                "ROVER/chassis/wheel.ipt",
                &["ROVER/chassis/wheel.ipt", bad],
            );
            let err = check_intent(&root, &state, &want, "inventor").unwrap_err();
            assert!(err.contains(why), "{bad}: {err}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn check_in_all_needs_no_open_file() {
        let line = |action: &str| {
            json!({"t": "intent", "id": 1, "action": action, "path": ""}).to_string()
        };
        assert!(matches!(
            parse(&line("check_in_all")),
            Ok(Incoming::Intent { path, .. }) if path.is_empty()
        ));
        for action in ["get_outdated", "check_in", "new_item"] {
            assert!(parse(&line(action)).is_err(), "{action}");
        }
        let r = check_intent(
            Path::new("/no/such/folder"),
            &layout::State::default(),
            &intent("check_in_all", ""),
            "inventor",
        )
        .unwrap();
        assert_eq!((r.action.as_str(), r.file.as_str()), ("check_in_all", ""));
    }

    #[test]
    fn check_out_many_needs_one_to_64_usable_paths_with_path_among_them() {
        let line = |paths: Value| {
            json!({"t": "intent", "id": 1, "action": "check_out_many", "path": "C:\\a.ipt",
                   "paths": paths})
            .to_string()
        };
        let many: Vec<String> = std::iter::once("C:\\a.ipt".to_string())
            .chain((1..MAX_INTENT_PATHS).map(|n| format!("C:\\{n}.ipt")))
            .collect();
        assert!(matches!(
            parse(&line(json!(many))),
            Ok(Incoming::Intent { paths, .. }) if paths.len() == MAX_INTENT_PATHS
        ));
        let mut too_many = many;
        too_many.push("C:\\more.ipt".into());
        for (paths, why) in [
            (Value::Null, "no paths"),
            (json!("C:\\a.ipt"), "no paths"),
            (json!([]), "no paths"),
            (json!(too_many), "more than 64"),
            (json!(["C:\\a.ipt", ""]), "empty path"),
            (json!(["C:\\a.ipt", 7]), "no path"),
            (json!(["C:\\a.ipt", "C:\\b\n.ipt"]), "not a usable path"),
            (
                json!(["C:\\a.ipt", "x".repeat(MAX_PATH + 1)]),
                "not a usable path",
            ),
            (json!(["C:\\b.ipt"]), "not among the paths"),
        ] {
            let r = parse(&line(paths.clone())).expect_err(why);
            assert!(r.text.contains(why) && !r.fatal, "{paths}: {}", r.text);
        }
        // the other actions take no paths
        let other = parse(
            r#"{"t":"intent","id":1,"action":"check_in_all","path":"C:\\a.ipt","paths":[""]}"#,
        );
        assert!(matches!(other, Ok(Incoming::Intent { paths, .. }) if paths.is_empty()));
    }

    #[test]
    fn check_in_all_and_get_outdated_stay_in_the_working_folder() {
        let (root, state) = several();
        for action in ["check_in_all", "get_outdated"] {
            let mut want = intent(action, &abs(&root, "ROVER/../../x.ipt"));
            want.watched = vec![abs(&root, "ROVER/chassis/wheel.ipt")];
            assert!(check_intent(&root, &state, &want, "inventor")
                .unwrap_err()
                .contains("not in your TeamCraft working folder"));
            // from a new file too: it is not what they act on
            want.path = abs(&root, "ROVER/chassis/new.ipt");
            let r = check_intent(&root, &state, &want, "inventor").unwrap();
            assert_eq!(r.item, "");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn get_outdated_takes_only_what_this_add_in_watches() {
        let (root, state) = several();
        let (a, b) = (Hub::default(), "ROVER/chassis/wheel.ipt");
        let (tx, _rx) = mpsc::channel(8);
        let first = a.connect(tx.clone()).unwrap();
        let second = a.connect(tx).unwrap();
        let part = abs(&root, "ROVER/chassis/bracket.ipt");
        for (client, watched) in [
            (
                first,
                vec![
                    part.clone(),
                    abs(&root, "ROVER/chassis/new.ipt"),
                    abs(&root, "ROVER/../../x.ipt"),
                ],
            ),
            (second, vec![abs(&root, b)]),
        ] {
            greet(&a, client, "2026", &[]);
            a.step(client, &json!({"t": "watch", "add": watched}).to_string());
        }
        let line = json!({"t": "intent", "id": 5, "action": "get_outdated", "path": part});
        let Step::Intent { intent: want, .. } = a.step(first, &line.to_string()) else {
            panic!("an intent");
        };
        let r = check_intent(&root, &state, &want, "inventor").unwrap();
        let files: Vec<&str> = r.items.iter().map(|i| i.file.as_str()).collect();
        assert_eq!(files, ["ROVER/chassis/bracket.ipt"]);
        let nothing = intent("get_outdated", &part);
        assert!(check_intent(&root, &state, &nothing, "inventor")
            .unwrap_err()
            .contains("None of the open files"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn new_item_takes_only_a_saved_file_that_is_not_in_teamcraft() {
        let (root, state) = several();
        let ask = |path: &str| {
            check_intent(
                &root,
                &state,
                &intent("new_item", &abs(&root, path)),
                "inventor",
            )
        };
        let r = ask("ROVER/chassis/new.ipt").unwrap();
        assert_eq!(r.file, "ROVER/chassis/new.ipt");
        assert_eq!(r.project.as_deref(), Some("ROVER"));
        assert_eq!((r.item.as_str(), r.revision.as_str()), ("", ""));
        assert_eq!(
            ask("ROVER/chassis/bracket.ipt").unwrap_err(),
            "bracket.ipt is in TeamCraft already."
        );
        assert_eq!(
            ask("ROVER/chassis/unsaved.ipt").unwrap_err(),
            "Save unsaved.ipt first."
        );
        for outside in ["ROVER/../../x.ipt", ".teamcraft/state.json"] {
            assert!(ask(outside)
                .unwrap_err()
                .contains("not in your TeamCraft working folder"));
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn only_files_of_the_working_folder_from_teamcraft_are_acted_on() {
        let (root, state) = root_and_state();
        let tracked = abs(&root, "ROVER/chassis/bracket.ipt");
        let r = check_intent(&root, &state, &intent("check_out", &tracked), "inventor").unwrap();
        assert_eq!(
            r,
            Request {
                action: "check_out".into(),
                item: "PRT-000042".into(),
                revision: "A".into(),
                project: Some("ROVER".into()),
                file: "ROVER/chassis/bracket.ipt".into(),
                program: "inventor".into(),
                connection: 0,
                items: Vec::new(),
            }
        );
        // a new file, the state folder, an escape upwards, a relative path,
        // an action nobody knows
        let new = abs(&root, "ROVER/chassis/new.ipt");
        assert!(
            check_intent(&root, &state, &intent("show", &new), "inventor")
                .unwrap_err()
                .contains("not in TeamCraft yet")
        );
        let hidden = abs(&root, ".teamcraft/state.json");
        assert_eq!(locate(&root, &state, &hidden), Located::Outside);
        let up = abs(&root, "ROVER/../../etc/passwd");
        assert_eq!(locate(&root, &state, &up), Located::Outside);
        assert_eq!(
            locate(&root, &state, "ROVER/chassis/bracket.ipt"),
            Located::Outside
        );
        assert!(check_intent(&root, &state, &intent("delete", &tracked), "inventor").is_err());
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
                changed_locally: false,
                problem: None,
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
                changed_locally: false,
                problem: None,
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
                intent: Intent {
                    action: "show".into(),
                    path: "/w/a.ipt".into(),
                    connection: id,
                    ..Intent::default()
                }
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

    /// An add-in of Inventor `version` says hello.
    fn greet(hub: &Hub, id: u64, version: &str, capabilities: &[&str]) {
        let hello = json!({
            "t": "hello", "schema": SCHEMA, "version": VERSION, "cad": "inventor",
            "cad_version": version, "addin_version": "0.1.0", "capabilities": capabilities,
        });
        assert_eq!(hub.step(id, &hello.to_string()), Step::Welcome);
    }

    /// An assembly in the model state Lightweight, in Inventor `version`
    /// (empty = any).
    fn wish(version: &str) -> OpenWish {
        OpenWish {
            program: "inventor".into(),
            version: version.into(),
            path: "/w/ROVER/chassis.iam".into(),
            folder: "/w".into(),
            project: None,
            choice: OpenChoice {
                model_state: Some("Lightweight".into()),
                design_view: None,
                picked: true,
            },
        }
    }

    /// Longer than any answer of a test takes.
    const SOON: Duration = Duration::from_secs(20);

    #[tokio::test]
    async fn an_add_in_answers_before_it_opens_the_assembly() {
        let hub = Arc::new(Hub::default());
        let (tx, mut rx) = mpsc::channel(16);
        let id = hub.connect(tx).unwrap();
        greet(&hub, id, "2026.2", &[CAN_OPEN]);
        let (tx, _other_rx) = mpsc::channel(16);
        let other = hub.connect(tx).unwrap();
        greet(&hub, other, "2026.2", &[]);
        let asking = hub.clone();
        let asked = tokio::spawn(async move { asking.open(&wish(""), SOON).await });
        let line: Value = serde_json::from_str(&rx.recv().await.unwrap()).unwrap();
        assert_eq!(line["t"], "open");
        assert_eq!(line["path"], "/w/ROVER/chassis.iam");
        assert_eq!(line["model_state"], "Lightweight");
        let n = &line["id"];
        // another add-in cannot answer for it
        let no = json!({"t": "open_ack", "id": n, "ok": false, "text": "no"}).to_string();
        assert_eq!(hub.step(other, &no), Step::Nothing);
        let ack = json!({"t": "open_ack", "id": n, "ok": true, "text": "", "window": 4711});
        assert_eq!(hub.step(id, &ack.to_string()), Step::Nothing);
        assert_eq!(
            asked.await.unwrap(),
            Asked::Taken {
                version: "2026.2".into(),
                window: Some(4711),
                remark: String::new()
            }
        );
        // loaded, but not as chosen: the user hears it, once
        let done = json!({"t": "open_done", "id": n, "result": "plain", "text": "plainly"});
        assert_eq!(hub.step(other, &done.to_string()), Step::Nothing);
        assert_eq!(
            hub.step(id, &done.to_string()),
            Step::OpenEnded {
                text: "plainly".into(),
                failed: false
            }
        );
        assert_eq!(hub.step(id, &done.to_string()), Step::Nothing);
    }

    #[tokio::test]
    async fn a_refusal_a_busy_program_and_a_gone_add_in_are_told_apart() {
        let hub = Arc::new(Hub::default());
        let (tx, mut rx) = mpsc::channel(16);
        let id = hub.connect(tx).unwrap();
        greet(&hub, id, "2026.2", &[CAN_OPEN]);
        let ask = |hub: &Arc<Hub>| {
            let hub = hub.clone();
            tokio::spawn(async move { hub.open(&wish(""), SOON).await })
        };
        let refusal = |line: String| {
            let line: Value = serde_json::from_str(&line).unwrap();
            json!({"t": "open_ack", "id": line["id"], "ok": false, "text": "another project"})
                .to_string()
        };
        let asked = ask(&hub);
        let no = refusal(rx.recv().await.unwrap());
        assert_eq!(hub.step(id, &no), Step::Nothing);
        assert_eq!(
            asked.await.unwrap(),
            Asked::Refused("another project".into())
        );
        // no answer in time: the request waits in the busy program …
        assert_eq!(
            hub.open(&wish(""), Duration::from_millis(5)).await,
            Asked::Busy {
                version: "2026.2".into()
            }
        );
        // … and when it is refused later, nobody but the user can hear it
        let no = refusal(rx.recv().await.unwrap());
        assert_eq!(
            hub.step(id, &no),
            Step::OpenEnded {
                text: "chassis.iam was not opened: another project".into(),
                failed: true
            }
        );
        assert_eq!(hub.step(id, &no), Step::Nothing, "told once");
        // the CAD program ends instead of answering
        let asked = ask(&hub);
        rx.recv().await.unwrap();
        hub.disconnect(id);
        assert_eq!(asked.await.unwrap(), Asked::NoAddin);
        assert!(hub.lock().openings.is_empty());
    }

    #[tokio::test]
    async fn only_an_add_in_that_can_in_the_right_version_is_asked() {
        let hub = Hub::default();
        let now = Duration::from_millis(5);
        assert_eq!(hub.open(&wish(""), now).await, Asked::NoAddin);
        let (tx, _rx1) = mpsc::channel(16);
        let older = hub.connect(tx).unwrap();
        assert_eq!(hub.open(&wish(""), now).await, Asked::NoAddin, "no hello");
        greet(&hub, older, "2026.2", &[]);
        assert_eq!(hub.open(&wish(""), now).await, Asked::NoAddin, "too old");
        let (tx, _rx2) = mpsc::channel(16);
        let v2025 = hub.connect(tx).unwrap();
        greet(&hub, v2025, "2025.3", &[CAN_OPEN]);
        let (tx, _rx3) = mpsc::channel(16);
        let v2027 = hub.connect(tx).unwrap();
        greet(&hub, v2027, "2027", &["something newer", CAN_OPEN]);
        // nobody answers here: who was asked is the one that is busy
        let version = |asked: Asked| match asked {
            Asked::Busy { version } => version,
            other => panic!("{other:?}"),
        };
        // the version the project group asks for
        assert_eq!(version(hub.open(&wish("2025"), now).await), "2025.3");
        assert_eq!(version(hub.open(&wish("2027"), now).await), "2027");
        assert_eq!(hub.open(&wish("2026"), now).await, Asked::NoAddin);
        // any will do: the one started last, or the one that has it open
        assert_eq!(version(hub.open(&wish(""), now).await), "2027");
        let watch = r#"{"t":"watch","add":["/w/ROVER/Chassis.iam"],"remove":[]}"#;
        assert_eq!(hub.step(v2025, watch), Step::Nothing);
        assert_eq!(version(hub.open(&wish(""), now).await), "2025.3");
        // another CAD program's add-in is never asked
        let nx = OpenWish {
            program: "nx".into(),
            ..wish("")
        };
        assert_eq!(hub.open(&nx, now).await, Asked::NoAddin);
        assert_eq!(major("2026.2"), "2026");
        assert_eq!(major("2026"), "2026");
        assert_eq!(major(""), "");
    }

    #[tokio::test]
    async fn the_choice_goes_to_the_add_in_or_the_file_opens_as_always() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("Rover.ipj"), b"").unwrap();
        let path = root.join("chassis.iam");
        let inventor = cadlaunch::Installed {
            family: "inventor".into(),
            version: "2026".into(),
            label: "Inventor 2026".into(),
            path: PathBuf::from("/p/Inventor.exe"),
        };
        let mut choice = OpenChoice {
            model_state: Some("Lightweight".into()),
            design_view: Some("Without covers".into()),
            picked: true,
        };
        let hub = Arc::new(Hub::default());
        // no add-in: one line, and only for the user's own choice
        assert_eq!(
            open_chosen(&hub, &inventor, true, &path, root, &choice).await,
            Chosen::Without("Not in model state Lightweight and design view Without covers: that needs the TeamCraft add-in in a running Inventor.".into())
        );
        choice.picked = false;
        let silent = Chosen::Without(String::new());
        assert_eq!(
            open_chosen(&hub, &inventor, true, &path, root, &choice).await,
            silent
        );
        choice.picked = true;
        // nothing chosen, another program: as always
        let nothing = OpenChoice::default();
        assert_eq!(
            open_chosen(&hub, &inventor, true, &path, root, &nothing).await,
            silent
        );
        let solidworks = cadlaunch::Installed {
            family: "solidworks".into(),
            ..inventor.clone()
        };
        assert_eq!(
            open_chosen(&hub, &solidworks, true, &path, root, &choice).await,
            silent
        );
        // an add-in of another version, which the group allows
        let (tx, mut rx) = mpsc::channel(16);
        let id = hub.connect(tx).unwrap();
        greet(&hub, id, "2025.1", &[CAN_OPEN]);
        let addin = hub.clone();
        let answered = tokio::spawn(async move {
            let line: Value = serde_json::from_str(&rx.recv().await.unwrap()).unwrap();
            let ack = json!({"t": "open_ack", "id": line["id"], "ok": true, "text": ""});
            addin.step(id, &ack.to_string());
            let done =
                json!({"t": "open_done", "id": line["id"], "result": "as_asked", "text": ""});
            // the one who asked waits for it: not told a second time
            assert_eq!(addin.step(id, &done.to_string()), Step::Nothing);
            (line, rx)
        });
        assert_eq!(
            open_chosen(&hub, &inventor, true, &path, root, &choice).await,
            Chosen::Taken {
                other: "Inventor 2025".into(),
                note: "As chosen: model state Lightweight and design view Without covers.".into(),
                pending: String::new(),
            }
        );
        let (line, mut rx) = answered.await.unwrap();
        assert_eq!(line["path"], path_text(&path).unwrap());
        assert_eq!(line["folder"], path_text(root).unwrap());
        let project = path_text(&root.join("Rover.ipj")).unwrap();
        assert_eq!(line["project"], project);
        // open there already: the add-in's remark, not "as chosen"
        let addin = hub.clone();
        let answered = tokio::spawn(async move {
            let line: Value = serde_json::from_str(&rx.recv().await.unwrap()).unwrap();
            let ack = json!({"t": "open_ack", "id": line["id"], "ok": true, "text": "Open."});
            addin.step(id, &ack.to_string());
            let done =
                json!({"t": "open_done", "id": line["id"], "result": "as_asked", "text": ""});
            addin.step(id, &done.to_string());
            rx
        });
        assert!(matches!(
            open_chosen(&hub, &inventor, true, &path, root, &choice).await,
            Chosen::Taken { note, .. } if note == "Open."
        ));
        let mut rx = answered.await.unwrap();
        // no open_done in time (Inventor asks something): not "opened" yet
        let addin = hub.clone();
        let answered = tokio::spawn(async move {
            let line: Value = serde_json::from_str(&rx.recv().await.unwrap()).unwrap();
            let ack = json!({"t": "open_ack", "id": line["id"], "ok": true, "text": ""});
            addin.step(id, &ack.to_string());
            (line["id"].clone(), rx)
        });
        assert!(matches!(
            open_chosen(&hub, &inventor, true, &path, root, &choice).await,
            Chosen::Taken { pending, .. } if pending.contains("may be waiting for an answer")
        ));
        let (open, mut rx) = answered.await.unwrap();
        // … and the user hears it once it is open
        let done = json!({"t": "open_done", "id": open, "result": "as_asked", "text": ""});
        assert_eq!(
            hub.step(id, &done.to_string()),
            Step::OpenEnded {
                text: "Inventor opened chassis.iam as chosen: model state Lightweight and design view Without covers.".into(),
                failed: false
            }
        );
        // still opening an earlier one: nothing is opened beside it
        let addin = hub.clone();
        let answered = tokio::spawn(async move {
            let line: Value = serde_json::from_str(&rx.recv().await.unwrap()).unwrap();
            let ack = json!({"t": "open_ack", "id": line["id"], "ok": false, "text": "waiting", "busy": true});
            addin.step(id, &ack.to_string());
            rx
        });
        assert_eq!(
            open_chosen(&hub, &inventor, true, &path, root, &choice).await,
            Chosen::Failed("waiting".into())
        );
        let _rx = answered.await.unwrap();
        // the add-in goes before open_done: nothing more would come
        let (tx, mut gone) = mpsc::channel(16);
        let other = hub.connect(tx).unwrap();
        greet(&hub, other, "2026.2", &[CAN_OPEN]);
        let addin = hub.clone();
        let answered = tokio::spawn(async move {
            let line: Value = serde_json::from_str(&gone.recv().await.unwrap()).unwrap();
            let ack = json!({"t": "open_ack", "id": line["id"], "ok": true, "text": ""});
            addin.step(other, &ack.to_string());
            addin.disconnect(other);
        });
        assert_eq!(
            open_chosen(&hub, &inventor, true, &path, root, &choice).await,
            Chosen::Failed("Inventor closed before chassis.iam was open.".into())
        );
        answered.await.unwrap();
        // the group asks for 2026: an Inventor 2025 is not asked
        assert!(matches!(
            open_chosen(&hub, &inventor, false, &path, root, &choice).await,
            Chosen::Without(why) if why.contains("needs the TeamCraft add-in")
        ));
        // a name that would change the document name never leaves this app
        choice.model_state = Some("Light<weight>".into());
        assert!(matches!(
            open_chosen(&hub, &inventor, true, &path, root, &choice).await,
            Chosen::Without(why) if why.contains("cannot be passed on")
        ));
    }

    #[tokio::test]
    async fn a_file_goes_to_the_add_in_whose_assembly_was_named_last() {
        let hub = Arc::new(Hub::default());
        let now = Duration::from_millis(5);
        let (tx, mut rx) = mpsc::channel(16);
        let id = hub.connect(tx).unwrap();
        greet(&hub, id, "2026.2", &[CAN_PLACE]);
        let (tx, _rx) = mpsc::channel(16);
        let older = hub.connect(tx).unwrap();
        greet(&hub, older, "2026.2", &[CAN_OPEN]);
        let active = |path: &str| json!({"t": "active", "path": path}).to_string();
        // an add-in that cannot place offers no target
        assert_eq!(hub.step(older, &active("/w/old.iam")), Step::PlacesChanged);
        assert_eq!(hub.place_target(), None);
        assert_eq!(
            hub.place("/w/a.ipt", "/w", "/w/old.iam", now).await,
            Placed::NoTarget
        );
        // a part is no assembly
        assert_eq!(hub.step(id, &active("/w/a.ipt")), Step::Nothing);
        assert_eq!(hub.step(id, &active("/w/top.iam")), Step::PlacesChanged);
        assert_eq!(hub.step(id, &active("/w/top.iam")), Step::Nothing);
        assert_eq!(
            hub.place_target().map(|t| (t.name, t.connection)),
            Some(("top.iam".to_string(), id))
        );
        // the user saw another assembly than the one that is active now
        assert!(matches!(
            hub.place("/w/a.ipt", "/w", "/w/arm.iam", now).await,
            Placed::Refused(why) if why.contains("arm.iam") && why.contains("top.iam")
        ));
        let asking = hub.clone();
        let asked =
            tokio::spawn(async move { asking.place("/w/a.ipt", "/w", "/w/top.iam", SOON).await });
        let line: Value = serde_json::from_str(&rx.recv().await.unwrap()).unwrap();
        assert_eq!(line, place_message(1, "/w/a.ipt", "/w", "/w/top.iam"));
        // neither another add-in nor an answer to an `open` counts
        let ack = json!({"t": "place_ack", "id": 1, "ok": true, "text": "", "window": 7});
        assert_eq!(hub.step(older, &ack.to_string()), Step::Nothing);
        let wrong = json!({"t": "open_ack", "id": 1, "ok": false, "text": "no"});
        assert_eq!(hub.step(id, &wrong.to_string()), Step::Nothing);
        assert_eq!(hub.step(id, &ack.to_string()), Step::Nothing);
        assert_eq!(asked.await.unwrap(), Placed::Taken { window: Some(7) });
        let done = json!({"t": "place_done", "id": 1, "result": "picking", "text": "Click."});
        assert_eq!(
            hub.step(id, &done.to_string()),
            Step::PlaceEnded {
                text: "Click.".into(),
                failed: false
            }
        );
        assert_eq!(hub.step(id, &done.to_string()), Step::Nothing);
        // the assembly is closed: no target any more
        assert_eq!(
            hub.step(id, r#"{"t":"active","path":null}"#),
            Step::PlacesChanged
        );
        assert_eq!(hub.place_target(), None);
        assert!(placeable("C:\\w\\A.IPT") && placeable("/w/b.iam"));
        assert!(!placeable("/w/b.idw") && !placeable("/w/ipt"));
    }

    #[tokio::test]
    async fn a_late_refusal_of_a_place_names_the_file_once() {
        let hub = Arc::new(Hub::default());
        let (tx, mut rx) = mpsc::channel(16);
        let id = hub.connect(tx).unwrap();
        greet(&hub, id, "2026.2", &[CAN_PLACE]);
        hub.step(id, r#"{"t":"active","path":"/w/top.iam"}"#);
        for (n, reason) in [(1, "busy."), (2, "a.ipt was not placed: busy.")] {
            let wait = Duration::from_millis(5);
            let placed = hub.place("/w/a.ipt", "/w", "/w/top.iam", wait).await;
            assert_eq!(placed, Placed::Busy);
            rx.recv().await.unwrap();
            let no = json!({"t": "place_ack", "id": n, "ok": false, "text": reason});
            assert_eq!(
                hub.step(id, &no.to_string()),
                Step::PlaceEnded {
                    text: "a.ipt was not placed: busy.".into(),
                    failed: true
                }
            );
        }
    }

    #[tokio::test]
    async fn the_user_hears_when_a_file_opened_without_the_choice() {
        let hub = Arc::new(Hub::default());
        let desk = FakeDesk::default();
        let (ours, theirs) = tokio::io::duplex(64 * 1024);
        let task = tokio::spawn(connection(hub.clone(), desk.clone(), theirs));
        let (read, mut write) = tokio::io::split(ours);
        let mut lines = tokio::io::BufReader::new(read).lines();
        let hello = vectors()["add_in_sends"][0]["line"].to_string();
        write
            .write_all(format!("{hello}\n").as_bytes())
            .await
            .unwrap();
        assert!(lines.next_line().await.unwrap().is_some(), "welcome");
        let asking = hub.clone();
        let asked = tokio::spawn(async move { asking.open(&wish("2026"), SOON).await });
        let open: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
        assert_eq!(open["t"], "open");
        let ack = json!({"t": "open_ack", "id": open["id"], "ok": true, "text": ""});
        let done = json!({"t": "open_done", "id": open["id"], "result": "failed", "text": "gone"});
        write
            .write_all(format!("{ack}\n").as_bytes())
            .await
            .unwrap();
        assert!(matches!(asked.await.unwrap(), Asked::Taken { .. }));
        write
            .write_all(format!("{done}\n").as_bytes())
            .await
            .unwrap();
        // the add-in goes: every line before that was read
        drop((write, lines));
        task.await.unwrap();
        assert_eq!(*desk.0.lock().unwrap(), vec![("gone".to_string(), true)]);
    }

    /// Remembers what it told the user.
    #[derive(Clone, Default)]
    struct FakeDesk(Arc<Mutex<Vec<(String, bool)>>>);

    impl Desk for FakeDesk {
        async fn welcome(&self) -> Value {
            welcome(Some("Sam Example"), true)
        }
        async fn intent(&self, id: u64, intent: Intent, program: &str) -> Value {
            intent_ack(id, true, &format!("{} from {program}", intent.action))
        }
        fn open_ended(&self, text: &str, failed: bool) {
            self.0.lock().unwrap().push((text.to_string(), failed));
        }
    }

    #[tokio::test]
    async fn a_connection_speaks_the_protocol_end_to_end() {
        let hub = Arc::new(Hub::default());
        let (ours, theirs) = tokio::io::duplex(64 * 1024);
        let task = tokio::spawn(connection(hub.clone(), FakeDesk::default(), theirs));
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
