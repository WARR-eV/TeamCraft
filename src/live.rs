//! Live updates (#603, docs/src/research/live-updates.md): the server tells
//! its connected clients within a fraction of a second that something
//! changed.
//!
//! One watcher task per server instance ([`spawn`]) looks at the audit log
//! every [`TICK`] while at least one stream is open
//! (`services::feed::watch`) and raises the [`Live`] signal when entries
//! became visible. Several instances share the database, so each one sees
//! every write, also those of the command line. Each open stream
//! (`GET /api/v1/feed/stream`, [`pump`]) waits for the signal and sends
//! `event: change` – nothing else: the client then asks the feed
//! (`GET /api/v1/feed?since=`) with its own rights, so a stream can never
//! show anything.
//!
//! A stream ends after [`LIFETIME`] (plus a little jitter), when the client
//! goes away or stops reading, and at shutdown ([`Live::close`]: axum's
//! graceful shutdown waits for every open response). The client reconnects
//! with its cursor and misses nothing.

use std::{
    collections::HashMap,
    pin::Pin,
    sync::{Arc, Mutex},
    task::{Context, Poll},
    time::Duration,
};

use axum::{
    body::Body,
    http::{header, HeaderName},
    response::{IntoResponse, Response},
};
use rand::Rng;
use sqlx::PgPool;
use tokio::{
    io::{AsyncRead, AsyncWrite, AsyncWriteExt, DuplexStream, ReadBuf},
    sync::{oneshot, watch},
    time::{Instant, MissedTickBehavior},
};
use uuid::Uuid;

use crate::{
    error::AppError,
    services::feed::{self, Cursor},
};

/// How often the watcher looks at the audit log while a stream is open.
pub const TICK: Duration = Duration::from_millis(250);
/// A comment line this often keeps proxies from closing an idle stream
/// (nginx closes after 60 s without data by default).
pub const HEARTBEAT: Duration = Duration::from_secs(20);
/// A stream ends after this long (plus up to [`LIFETIME_JITTER`]); the
/// client reconnects, which also checks its token again.
pub const LIFETIME: Duration = Duration::from_secs(15 * 60);
/// Spread of the ends, so clients that connected together do not all
/// reconnect together.
pub const LIFETIME_JITTER: Duration = Duration::from_secs(30);
/// A client that takes longer than this to take a line has stopped reading:
/// its stream ends.
pub const WRITE_TIMEOUT: Duration = Duration::from_secs(30);
/// Open streams per user (the desktop app holds one, a browser one per
/// window or tab until the web UI shares them).
pub const MAX_STREAMS_PER_USER: usize = 16;
/// Open streams per server instance.
pub const MAX_STREAMS: usize = 2000;

/// The first lines of a stream: the browser's reconnect delay and *ready*.
pub const READY: &[u8] = b"retry: 5000\nevent: ready\ndata: {}\n\n";
/// Something changed: ask the feed.
pub const CHANGE: &[u8] = b"event: change\ndata: {}\n\n";
/// The heartbeat, a comment line (ignored by SSE clients).
pub const KEEP_ALIVE: &[u8] = b": keep-alive\n\n";

/// What the streams wait for: a counter raised per change, and the end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Signal {
    pub seq: u64,
    pub closed: bool,
}

#[derive(Default)]
struct Counts {
    total: usize,
    per_user: HashMap<Uuid, usize>,
}

/// The signal and the open streams of this server instance.
pub struct Live {
    signal: watch::Sender<Signal>,
    counts: Mutex<Counts>,
}

/// Why no stream was opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Full {
    /// The user has [`MAX_STREAMS_PER_USER`] open.
    User,
    /// The instance has [`MAX_STREAMS`] open.
    Server,
}

/// An open stream's place, given back when it is dropped.
pub struct Ticket {
    live: Arc<Live>,
    user: Uuid,
}

impl Drop for Ticket {
    fn drop(&mut self) {
        self.live.release(self.user);
    }
}

impl Default for Live {
    fn default() -> Live {
        Live::new()
    }
}

impl Live {
    pub fn new() -> Live {
        let (signal, _) = watch::channel(Signal::default());
        Live {
            signal,
            counts: Mutex::new(Counts::default()),
        }
    }

    fn counts(&self) -> std::sync::MutexGuard<'_, Counts> {
        // a panic while counting cannot leave the numbers half written
        self.counts.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Something changed: every open stream sends `change` once (changes
    /// before a stream took the line are folded into it).
    pub fn changed(&self) {
        self.signal.send_modify(|s| s.seq = s.seq.wrapping_add(1));
    }

    /// The server shuts down: every stream ends, no new one opens.
    pub fn close(&self) {
        self.signal.send_modify(|s| s.closed = true);
    }

    pub fn is_closed(&self) -> bool {
        self.signal.borrow().closed
    }

    /// Open streams of this instance.
    pub fn streams(&self) -> usize {
        self.counts().total
    }

    /// A place for a stream of `user` and the signal to wait for (only
    /// changes after this call count), or why not.
    pub fn open(self: &Arc<Self>, user: Uuid) -> Result<(Ticket, watch::Receiver<Signal>), Full> {
        let mut counts = self.counts();
        if counts.total >= MAX_STREAMS {
            return Err(Full::Server);
        }
        let mine = counts.per_user.entry(user).or_insert(0);
        if *mine >= MAX_STREAMS_PER_USER {
            return Err(Full::User);
        }
        *mine += 1;
        counts.total += 1;
        drop(counts);
        let ticket = Ticket {
            live: self.clone(),
            user,
        };
        Ok((ticket, self.signal.subscribe()))
    }

    fn release(&self, user: Uuid) {
        let mut counts = self.counts();
        counts.total = counts.total.saturating_sub(1);
        let none_left = match counts.per_user.get_mut(&user) {
            Some(n) => {
                *n = n.saturating_sub(1);
                *n == 0
            }
            None => false,
        };
        if none_left {
            counts.per_user.remove(&user);
        }
    }
}

/// Writes one line within [`WRITE_TIMEOUT`]; false when the client is gone
/// or stopped reading.
async fn send<W: AsyncWrite + Unpin>(out: &mut W, line: &[u8]) -> bool {
    let write = async {
        out.write_all(line).await?;
        out.flush().await
    };
    matches!(tokio::time::timeout(WRITE_TIMEOUT, write).await, Ok(Ok(())))
}

/// Runs one stream: *ready*, then `change` per signal and a heartbeat when
/// nothing happened for [`HEARTBEAT`], until `lifetime` ends, the server
/// closes or the client is gone – `gone` resolves when the response body
/// was dropped ([`Watched`]), a failed write shows it too. The ticket is
/// given back at the end.
pub async fn pump<W: AsyncWrite + Unpin>(
    mut out: W,
    mut signal: watch::Receiver<Signal>,
    mut gone: oneshot::Receiver<()>,
    lifetime: Duration,
    ticket: Ticket,
) {
    let end = Instant::now() + lifetime;
    let closed = signal.borrow_and_update().closed;
    if !closed && send(&mut out, READY).await {
        loop {
            let line: &[u8] = tokio::select! {
                changed = signal.changed() => {
                    if changed.is_err() || signal.borrow_and_update().closed {
                        break;
                    }
                    CHANGE
                }
                _ = &mut gone => break,
                _ = tokio::time::sleep(HEARTBEAT) => KEEP_ALIVE,
                _ = tokio::time::sleep_until(end) => break,
            };
            if !send(&mut out, line).await {
                break;
            }
        }
    }
    drop(ticket);
}

/// The reading end of a stream (the response body): when the body is
/// dropped – the client went away – its `gone` sender goes with it and wakes
/// [`pump`], so the stream's place is free at once instead of at the next
/// heartbeat.
pub struct Watched {
    inner: DuplexStream,
    _gone: oneshot::Sender<()>,
}

impl AsyncRead for Watched {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_read(cx, buf)
    }
}

/// A pipe for one stream: the end [`pump`] writes to, the end the response
/// body reads from, and the receiver that resolves when that end is dropped.
pub fn pipe() -> (DuplexStream, Watched, oneshot::Receiver<()>) {
    let (writer, reader) = tokio::io::duplex(4096);
    let (gone_tx, gone_rx) = oneshot::channel();
    let reader = Watched {
        inner: reader,
        _gone: gone_tx,
    };
    (writer, reader, gone_rx)
}

/// The response of `GET /api/v1/feed/stream` for `user`: an event stream
/// (`text/event-stream`, not cached, not buffered by nginx) run by [`pump`],
/// or 429 when the user has [`MAX_STREAMS_PER_USER`] open and 503 when the
/// instance is full – the client then asks the feed on a timer instead.
pub fn response(live: &Arc<Live>, user: Uuid) -> Result<Response, AppError> {
    let (ticket, signal) = live.open(user).map_err(|full| match full {
        Full::User => AppError::TooManyRequests {
            message: format!(
                "You have {MAX_STREAMS_PER_USER} live connections open – close some TeamCraft \
                 windows or tabs."
            ),
            retry_after: Duration::from_secs(60),
        },
        Full::Server => AppError::Unavailable(
            "The server has no room for another live connection; your screens update a little \
             later instead."
                .into(),
        ),
    })?;
    let jitter = u64::try_from(LIFETIME_JITTER.as_millis()).unwrap_or(0);
    let lifetime = LIFETIME + Duration::from_millis(rand::thread_rng().gen_range(0..=jitter));
    let (writer, reader, gone) = pipe();
    tokio::spawn(pump(writer, signal, gone, lifetime, ticket));
    let body = Body::from_stream(tokio_util::io::ReaderStream::new(reader));
    Ok((
        [
            (header::CONTENT_TYPE, "text/event-stream"),
            (header::CACHE_CONTROL, "no-cache"),
            (HeaderName::from_static("x-accel-buffering"), "no"),
        ],
        body,
    )
        .into_response())
}

/// Starts the watcher of this instance; it ends when [`Live::close`] was
/// called.
pub fn spawn(pool: PgPool, live: Arc<Live>) {
    tokio::spawn(watcher(pool, live));
}

/// The watcher: first it clears transaction ids a restored backup brought
/// from another database cluster (`feed::forget_foreign_xids`); the first
/// look takes the snapshot to compare with; then, while a stream is open, a
/// look per [`TICK`]. Without streams it keeps its last snapshot, so the
/// first look after a pause still sees what changed in between. A failing
/// database is logged once per minute.
async fn watcher(pool: PgPool, live: Arc<Live>) {
    match feed::forget_foreign_xids(&pool).await {
        Ok(0) => {}
        Ok(n) => tracing::info!(entries = n, "live updates: restored audit entries left out"),
        Err(e) => {
            tracing::warn!(error = %e, "live updates: checking restored audit entries failed")
        }
    }
    let mut last: Option<Cursor> = None;
    let mut tick = tokio::time::interval(TICK);
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut warned: Option<Instant> = None;
    loop {
        tick.tick().await;
        if live.is_closed() {
            return;
        }
        if last.is_some() && live.streams() == 0 {
            continue;
        }
        match feed::watch(&pool, last.as_ref()).await {
            Ok((now, changed)) => {
                if changed {
                    live.changed();
                }
                last = Some(now);
                warned = None;
            }
            Err(e) => {
                if warned.is_none_or(|at| at.elapsed() >= Duration::from_secs(60)) {
                    tracing::warn!(error = %e, "live updates: looking for changes failed");
                    warned = Some(Instant::now());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncReadExt;

    #[test]
    fn streams_are_counted_per_user_and_given_back() {
        let live = Arc::new(Live::new());
        let (a, b) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let mut held = Vec::new();
        for _ in 0..MAX_STREAMS_PER_USER {
            held.push(live.open(a).expect("room"));
        }
        assert_eq!(live.open(a).err(), Some(Full::User));
        let other = live.open(b).expect("another user");
        assert_eq!(live.streams(), MAX_STREAMS_PER_USER + 1);
        drop(held.pop());
        assert!(live.open(a).is_ok(), "a place given back is free again");
        drop(other);
        drop(held);
        assert_eq!(live.streams(), 0);
        assert!(live.counts().per_user.is_empty());
    }

    #[tokio::test]
    async fn a_stream_says_ready_change_and_ends_at_close() {
        let live = Arc::new(Live::new());
        let (ticket, signal) = live.open(Uuid::from_u128(7)).expect("room");
        let (writer, mut reader, gone) = pipe();
        let task = tokio::spawn(pump(writer, signal, gone, LIFETIME, ticket));
        let mut buf = [0u8; 256];
        let n = reader.read(&mut buf).await.expect("read");
        assert_eq!(&buf[..n], READY);
        // two changes before the stream takes the line: one `change`
        live.changed();
        live.changed();
        let n = reader.read(&mut buf).await.expect("read");
        assert_eq!(&buf[..n], CHANGE);
        live.close();
        let mut rest = Vec::new();
        reader
            .read_to_end(&mut rest)
            .await
            .expect("read to the end");
        assert!(rest.is_empty(), "{:?}", String::from_utf8_lossy(&rest));
        task.await.expect("pump ended");
        assert_eq!(live.streams(), 0, "the place was given back");
        // closed: a new stream ends at once, without a line
        let (ticket, signal) = live.open(Uuid::from_u128(7)).expect("room");
        let (writer, mut reader, gone) = pipe();
        pump(writer, signal, gone, LIFETIME, ticket).await;
        let mut rest = Vec::new();
        reader
            .read_to_end(&mut rest)
            .await
            .expect("read to the end");
        assert!(rest.is_empty());
    }

    #[tokio::test]
    async fn a_stream_ends_when_the_client_is_gone_or_its_time_is_up() {
        let live = Arc::new(Live::new());
        // gone before the first line
        let (ticket, signal) = live.open(Uuid::from_u128(8)).expect("room");
        let (writer, reader, gone) = pipe();
        drop(reader);
        pump(writer, signal, gone, LIFETIME, ticket).await;
        assert_eq!(live.streams(), 0);
        // gone while waiting: the place is free at once, not at the next
        // heartbeat
        let (ticket, signal) = live.open(Uuid::from_u128(8)).expect("room");
        let (writer, mut reader, gone) = pipe();
        let task = tokio::spawn(pump(writer, signal, gone, LIFETIME, ticket));
        let mut buf = [0u8; 256];
        let n = reader.read(&mut buf).await.expect("read");
        assert_eq!(&buf[..n], READY);
        drop(reader);
        tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .expect("the stream ended without waiting for a heartbeat")
            .expect("pump ended");
        assert_eq!(live.streams(), 0);
        // the time is up
        let (ticket, signal) = live.open(Uuid::from_u128(8)).expect("room");
        let (writer, mut reader, gone) = pipe();
        pump(writer, signal, gone, Duration::from_millis(50), ticket).await;
        let mut text = Vec::new();
        reader
            .read_to_end(&mut text)
            .await
            .expect("read to the end");
        assert_eq!(text, READY);
        assert_eq!(live.streams(), 0);
    }
}
