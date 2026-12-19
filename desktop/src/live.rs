//! Live updates (#603, docs/src/research/live-updates.md): while the user is
//! signed in, the app holds the server's event stream
//! (`GET /api/v1/feed/stream`). At each `change` – and at `ready`, to catch
//! up on what happened while it connected – it asks the feed
//! (`GET /api/v1/feed?since=<cursor>`) what changed, with the user's token,
//! and tells
//!
//! * the user interface: the event `live` with the subjects (or `reset`);
//!   shell.js updates the open tabs, the worklist, the bell and the lock
//!   marks (live-rules.js);
//! * the CAD add-ins (src/cadlink.rs): the watched files of the changed
//!   revisions and items are looked at again.
//!
//! The stream carries no data: everything comes from the feed, so it shows
//! only what the user may see. Without a stream – an older server, a proxy
//! that cuts it, the server's limit of streams – the feed is asked every
//! [`POLL`] while the stream is tried again ([`backoff`]). An older server
//! without the feed: nothing, the user interface's own timers stay.
//!
//! A sign-out, a sign-in or another server ends the session within
//! [`IDLE_CHECK`]: nothing of the old session is delivered after it.

use std::time::Duration;

use reqwest::{header, Method};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager};
use tokio::time::{sleep, Instant};

use crate::api::{Api, ApiError};

/// The server sends a heartbeat every 20 s: a stream silent this long is
/// dead (a proxy, a sleeping laptop) and is opened again.
pub const READ_TIMEOUT: Duration = Duration::from_secs(45);
/// How long the stream's headers may take.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
/// How often the feed is asked while there is no stream.
pub const POLL: Duration = Duration::from_secs(10);
/// How soon a sign-out, a sign-in or another server is noticed.
pub const IDLE_CHECK: Duration = Duration::from_secs(2);
/// A stream that ended after at least this long ended normally (the
/// server's lifetime, a restart, a proxy's time limit): it is opened again
/// at once.
pub const HEALTHY: Duration = Duration::from_secs(10);
/// A server without the feed is asked again after this long (it may be
/// updated meanwhile).
pub const UNSUPPORTED_RETRY: Duration = Duration::from_secs(300);
/// Most bytes of one unfinished event line kept: a stream that sends more
/// is not a TeamCraft stream.
pub const MAX_PENDING: usize = 16 * 1024;
/// Longest cursor kept (the server's feed::MAX_CURSOR_LEN).
pub const MAX_CURSOR: usize = 8192;

/// Starts the live updates for as long as the app runs.
pub(crate) fn start(app: AppHandle) {
    tauri::async_runtime::spawn(run(app));
}

/// The events of a server-sent event stream, fed in pieces as they come
/// (an event may be split across pieces): the names of the finished events
/// (`event:` lines; `message` when an event has none). Comment lines
/// (`: keep-alive`) are skipped.
#[derive(Default)]
pub struct Events {
    pending: Vec<u8>,
    name: Option<String>,
    data: bool,
}

impl Events {
    /// The events finished by `chunk`; `None` when a line grew beyond
    /// [`MAX_PENDING`] (not an event stream).
    pub fn push(&mut self, chunk: &[u8]) -> Option<Vec<String>> {
        let mut out = Vec::new();
        for &b in chunk {
            if b != b'\n' {
                if self.pending.len() >= MAX_PENDING {
                    return None;
                }
                self.pending.push(b);
                continue;
            }
            let mut line = std::mem::take(&mut self.pending);
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            if line.is_empty() {
                // a blank line ends an event
                if self.name.is_some() || self.data {
                    out.push(self.name.take().unwrap_or_else(|| "message".into()));
                }
                self.name = None;
                self.data = false;
                continue;
            }
            if line[0] == b':' {
                continue;
            }
            let text = String::from_utf8_lossy(&line);
            let (field, value) = match text.split_once(':') {
                Some((f, v)) => (f.to_string(), v.strip_prefix(' ').unwrap_or(v).to_string()),
                None => (text.to_string(), String::new()),
            };
            match field.as_str() {
                "event" => self.name = Some(value),
                "data" => self.data = true,
                _ => {}
            }
        }
        Some(out)
    }
}

/// The wait before the next try after `failures` failed tries in a row:
/// 2 s, 5 s, 15 s, 30 s, then every 60 s.
pub fn backoff(failures: u32) -> Duration {
    Duration::from_secs(match failures {
        0 => 2,
        1 => 5,
        2 => 15,
        3 => 30,
        _ => 60,
    })
}

/// Whether `text` looks like a cursor of the feed (`xmin:xmax:xip,…`); the
/// app keeps nothing else.
pub fn cursor_ok(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= MAX_CURSOR
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || b == b':' || b == b',')
}

/// What the CAD add-ins look at again for a feed answer.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct CadWork {
    /// Everything (`reset`, or a revision or item without a number).
    pub all: bool,
    /// Revisions by item number and revision code.
    pub revisions: Vec<(String, String)>,
    /// Every revision of these items.
    pub items: Vec<String>,
}

/// The CAD add-ins' share of a feed answer: revisions and items; other
/// subjects (change orders, groups, …) change no file state.
pub fn cad_work(feed: &Value) -> CadWork {
    let mut work = CadWork::default();
    if feed["reset"] == true {
        work.all = true;
        return work;
    }
    for s in feed["subjects"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[])
    {
        let kind = s["kind"].as_str().unwrap_or("");
        if kind != "revision" && kind != "item" {
            continue;
        }
        let item = s["item_number"].as_str().filter(|n| !n.is_empty());
        let code = s["revision_code"].as_str().filter(|c| !c.is_empty());
        match (kind, item, code) {
            ("revision", Some(item), Some(code)) => {
                let key = (item.to_string(), code.to_string());
                if !work.revisions.contains(&key) {
                    work.revisions.push(key);
                }
            }
            (_, Some(item), _) => {
                if !work.items.iter().any(|i| i == item) {
                    work.items.push(item.to_string());
                }
            }
            // gone or hidden meanwhile: look at everything
            _ => work.all = true,
        }
    }
    work
}

/// Whether a feed answer is worth telling anybody: a reset or subjects.
pub fn worth_telling(feed: &Value) -> bool {
    feed["reset"] == true || feed["subjects"].as_array().is_some_and(|s| !s.is_empty())
}

/// The signed-in connection: the server and the token.
fn current(app: &AppHandle) -> Option<Api> {
    let state = app.state::<crate::AppState>();
    let s = state.settings.lock().expect("settings lock").clone();
    Some(Api {
        client: state.client.clone(),
        base: s.server_url?,
        token: Some(s.token?),
    })
}

/// Whether `api` is still the signed-in connection.
fn still(app: &AppHandle, api: &Api) -> bool {
    current(app).is_some_and(|now| now.base == api.base && now.token == api.token)
}

async fn run(app: AppHandle) {
    loop {
        match current(&app) {
            Some(api) => session(&app, &api).await,
            None => sleep(IDLE_CHECK).await,
        }
    }
}

/// Waits `pause`; false when the connection changed meanwhile.
async fn wait_for(app: &AppHandle, api: &Api, pause: Duration) -> bool {
    let end = Instant::now() + pause;
    while Instant::now() < end {
        if !still(app, api) {
            return false;
        }
        sleep(IDLE_CHECK.min(end.saturating_duration_since(Instant::now()))).await;
    }
    still(app, api)
}

/// Waits `pause` and asks the feed every [`POLL`] meanwhile; false when the
/// connection changed.
async fn poll_for(
    app: &AppHandle,
    api: &Api,
    cursor: &mut Option<String>,
    pause: Duration,
) -> bool {
    let end = Instant::now() + pause;
    loop {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return still(app, api);
        }
        if !wait_for(app, api, POLL.min(left)).await {
            return false;
        }
        catch_up(app, api, cursor).await;
    }
}

/// How a stream ended.
enum Ended {
    /// The sign-in changed.
    Switched,
    /// After a while, normally: open it again at once.
    Closed,
    /// Refused or broken: poll and try again later.
    Failed,
    /// The server is full or the user has too many streams: try much later.
    Busy,
}

/// One signed-in connection, until it changes.
async fn session(app: &AppHandle, api: &Api) {
    let mut cursor: Option<String> = None;
    let mut failures = 0u32;
    loop {
        if !still(app, api) {
            return;
        }
        if cursor.is_none() {
            match feed(api, None).await {
                Ok(v) => {
                    if let Some(c) = v["cursor"].as_str().filter(|c| cursor_ok(c)) {
                        cursor = Some(c.to_string());
                    }
                }
                // an older server: its user interface timers stay
                Err(e) if e.status == 404 || e.status == 405 => {
                    if !wait_for(app, api, UNSUPPORTED_RETRY).await {
                        return;
                    }
                    continue;
                }
                Err(_) => {}
            }
            if cursor.is_none() {
                let pause = backoff(failures);
                failures = failures.saturating_add(1);
                if !wait_for(app, api, pause).await {
                    return;
                }
                continue;
            }
        }
        match stream(app, api, &mut cursor).await {
            Ended::Switched => return,
            Ended::Closed => failures = 0,
            Ended::Failed => {
                let pause = backoff(failures);
                failures = failures.saturating_add(1);
                if !poll_for(app, api, &mut cursor, pause).await {
                    return;
                }
            }
            Ended::Busy => {
                failures = failures.max(4);
                if !poll_for(app, api, &mut cursor, Duration::from_secs(60)).await {
                    return;
                }
            }
        }
    }
}

/// The feed from `cursor` (or the start).
async fn feed(api: &Api, cursor: Option<&str>) -> Result<Value, ApiError> {
    let path = match cursor {
        Some(c) => format!("/feed?since={c}"),
        None => "/feed".to_string(),
    };
    api.json(Method::GET, &path, None).await
}

/// Asks the feed what changed since `cursor` and tells the user interface
/// and the CAD add-ins. A failed call keeps the cursor: the next one
/// catches up.
async fn catch_up(app: &AppHandle, api: &Api, cursor: &mut Option<String>) {
    let answer = feed(api, cursor.as_deref()).await;
    let Ok(v) = answer else { return };
    let Some(next) = v["cursor"].as_str().filter(|c| cursor_ok(c)) else {
        return;
    };
    *cursor = Some(next.to_string());
    if !worth_telling(&v) || !still(app, api) {
        return;
    }
    tell(app, &v);
}

/// The user interface and the CAD add-ins learn what changed.
fn tell(app: &AppHandle, feed: &Value) {
    let reset = feed["reset"] == true;
    let subjects = if reset {
        Value::Array(Vec::new())
    } else {
        feed["subjects"].clone()
    };
    let _ = app.emit("live", json!({ "reset": reset, "subjects": subjects }));
    let hub = app.state::<crate::AppState>().cad_link.clone();
    let work = cad_work(feed);
    if work.all {
        hub.files_changed();
    }
    for (item, code) in &work.revisions {
        hub.revision_changed(item, code);
    }
    for item in &work.items {
        hub.item_changed(item);
    }
}

/// How a stream that was open ended (closed or broken): after it ran for a
/// while, it is opened again at once and the failures are forgotten; a
/// stream that ends at once is tried again later.
fn ended(ready: bool, started: Instant) -> Ended {
    if ready && started.elapsed() >= HEALTHY {
        Ended::Closed
    } else {
        Ended::Failed
    }
}

/// Holds the event stream until it ends; at `ready` and each `change` the
/// feed is asked.
async fn stream(app: &AppHandle, api: &Api, cursor: &mut Option<String>) -> Ended {
    let Ok(url) = api.url("/feed/stream") else {
        return Ended::Failed;
    };
    let send = api
        .request(Method::GET, &url)
        .header(header::ACCEPT, "text/event-stream")
        // the events must arrive as they are sent, not in compressed blocks
        .header(header::ACCEPT_ENCODING, "identity")
        .send();
    let mut resp = match tokio::time::timeout(CONNECT_TIMEOUT, send).await {
        Ok(Ok(r)) => r,
        _ => return Ended::Failed,
    };
    let status = resp.status().as_u16();
    if status == 429 || status == 503 {
        return Ended::Busy;
    }
    let is_stream = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("text/event-stream"));
    if !resp.status().is_success() || !is_stream {
        return Ended::Failed;
    }
    let started = Instant::now();
    let mut last = Instant::now();
    let mut ready = false;
    let mut events = Events::default();
    loop {
        let chunk = tokio::select! {
            c = resp.chunk() => c,
            _ = sleep(IDLE_CHECK) => {
                if !still(app, api) {
                    return Ended::Switched;
                }
                // silent: a proxy that holds the events back or a laptop
                // that slept – the feed is asked every POLL meanwhile
                if last.elapsed() >= READ_TIMEOUT {
                    return Ended::Failed;
                }
                continue;
            }
        };
        let bytes = match chunk {
            Ok(Some(bytes)) => bytes,
            // the end: normal after a while (the server's lifetime, a
            // restart, a proxy's time limit), a broken stream at once
            Ok(None) | Err(_) => return ended(ready, started),
        };
        last = Instant::now();
        // not an event stream (a proxy's page): tried again later
        let Some(names) = events.push(&bytes) else {
            return Ended::Failed;
        };
        // several changes in one piece: one look at the feed
        let mut ask = false;
        for name in names {
            match name.as_str() {
                "ready" => {
                    ready = true;
                    ask = true;
                }
                "change" => ask = true,
                _ => {}
            }
        }
        if ask {
            if !still(app, api) {
                return Ended::Switched;
            }
            catch_up(app, api, cursor).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_are_found_across_pieces_and_comments_skipped() {
        let mut e = Events::default();
        assert_eq!(
            e.push(b"retry: 5000\nevent: re").unwrap(),
            Vec::<String>::new()
        );
        assert_eq!(e.push(b"ady\ndata: {}\n").unwrap(), Vec::<String>::new());
        assert_eq!(e.push(b"\n").unwrap(), ["ready"]);
        assert_eq!(e.push(b": keep-alive\n\n").unwrap(), Vec::<String>::new());
        assert_eq!(
            e.push(b"event: change\ndata: {}\n\nevent: change\r\ndata: {}\r\n\r\n")
                .unwrap(),
            ["change", "change"]
        );
        assert_eq!(e.push(b"data: x\n\n").unwrap(), ["message"]);
    }

    #[test]
    fn a_line_without_end_is_not_an_event_stream() {
        let mut e = Events::default();
        assert!(e.push(&[b'x'; MAX_PENDING]).is_some());
        assert!(e.push(b"x").is_none());
    }

    #[test]
    fn tries_wait_longer_up_to_a_minute() {
        assert_eq!(backoff(0), Duration::from_secs(2));
        assert!(backoff(1) < backoff(2) && backoff(2) < backoff(3));
        assert_eq!(backoff(4), Duration::from_secs(60));
        assert_eq!(backoff(u32::MAX), Duration::from_secs(60));
    }

    #[test]
    fn only_cursors_are_kept() {
        assert!(cursor_ok("750:760:751,755"));
        assert!(cursor_ok("750:750:"));
        for bad in ["", "750:760:751&x=1", "../x", "1 2", "é"] {
            assert!(!cursor_ok(bad), "{bad}");
        }
        assert!(!cursor_ok(&"1".repeat(MAX_CURSOR + 1)));
    }

    #[test]
    fn the_cad_addins_look_at_the_changed_revisions_and_items() {
        let feed = json!({ "reset": false, "subjects": [
            { "kind": "revision", "item_number": "P-1", "revision_code": "A" },
            { "kind": "revision", "item_number": "P-1", "revision_code": "A" },
            { "kind": "item", "item_number": "P-2" },
            { "kind": "change", "number": "ECO-1" },
            { "kind": "project" }
        ]});
        assert_eq!(
            cad_work(&feed),
            CadWork {
                all: false,
                revisions: vec![("P-1".into(), "A".into())],
                items: vec!["P-2".into()],
            }
        );
        assert!(worth_telling(&feed));
        // a revision without its numbers (deleted meanwhile): everything
        let gone = json!({ "reset": false, "subjects": [{ "kind": "revision" }] });
        assert!(cad_work(&gone).all);
        let reset = json!({ "reset": true, "subjects": [] });
        assert!(cad_work(&reset).all && worth_telling(&reset));
        let nothing = json!({ "reset": false, "subjects": [] });
        assert_eq!(cad_work(&nothing), CadWork::default());
        assert!(!worth_telling(&nothing));
    }
}
