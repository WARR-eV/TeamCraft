# Live updates: every change on every screen in under 2 seconds

Question: how can every TeamCraft screen show a change made by anyone, from
any client, within 2 seconds? It must do so without measurable load on the
server or the clients while nothing happens. The desktop app and the CAD
add-ins come first, the web UI follows (built in the same month). Issue #603.
Date: 2026-12-16.

## Where TeamCraft stands

Before this work the server never told a client that something changed; each
client polled what it showed:

| Where                                     | How it learned of a change                                  | Delay              |
|-------------------------------------------|-------------------------------------------------------------|--------------------|
| open revision tabs (desktop)              | `POST /revisions/stamps` every 20 s and on focus            | up to 20 s         |
| change order and request tabs (desktop)   | never; loaded when opened                                   | until reopened     |
| *Check-outs* tab                          | every 30 s while in front                                   | up to 30 s         |
| worklist and its rail count               | after the user's own actions only                           | until then         |
| lock marks in the *Files* view and search | the user's own check-outs only                              | until reload       |
| notifications                             | every 60 s                                                  | up to 60 s         |
| CAD add-in panel                          | every watched file every 60 s, plus the user's own actions  | up to 60 s         |
| web UI                                    | never                                                       | until reload       |

The server checks every action itself, so stale screens never led to wrong
data, only to confusing ones: a part shown as checked out minutes after its
check-in, a *Move to…* button on a file somebody else has just checked out.

## Options

| Option | Idle cost | Delay | Fits TeamCraft? |
|---|---|---|---|
| **Poll faster** (every 1 s) | every client asks all the time: 200 clients make 200 requests per second even when nothing changes | 0–1 s | no: the load grows with the clients, not with the changes |
| **WebSocket** | one open connection per client | ms | two-way is not needed; needs an upgrade through every proxy, its own auth and framing; no new crate wanted for it |
| **Server-Sent Events (SSE)** | one open HTTP response per client, a comment line every ~20 s | ms | yes: plain HTTP GET with the usual bearer token or cookie; axum already has it (`axum::response::sse`); browsers reconnect on their own (`EventSource`) |
| **Long polling** | one open request per client, re-sent after each answer | ms + one round trip | works everywhere, but a new request per change and per timeout; SSE is the same idea without the re-sends |

**Decision: SSE as a wake-up signal, the data fetched with a normal request.**
The stream carries no data, only *something changed*. The client then asks
`GET /api/v1/feed?since=<cursor>` with its own rights. So the stream can
never leak anything, and the feed is an ordinary authenticated JSON route
that also works without the stream (fallback polling).

## Where the server learns of a change

Every change to product data already writes an `audit_log` row in the same
transaction (`services::audit::record`, a project rule). The feed reads that
table, so no service has to remember to announce its changes.

### Not `LISTEN/NOTIFY` in the write transactions

PostgreSQL's `NOTIFY` would wake the server at commit. A transaction that
calls `NOTIFY`, though, takes a cluster-wide lock at commit, so notifying
transactions commit one after the other
([DBOS](https://dbos.dev/blog/postgres-listen-notify-scalability),
[Recall.ai](https://recall.ai/blog/postgres-listen-notify-does-not-scale),
[pgsql-hackers](https://www.postgresql.org/message-id/eb110ca0-52ba-433a-aa39-7ebb5453d4ef%40app.fastmail.com)).
PostgreSQL 19 wakes fewer listening backends, but the commit lock stays.
`LISTEN` also needs a session-level connection, which PgBouncer in
transaction mode does not give. TeamCraft's write rate is low, so the lock
would rarely hurt, but it is not needed either.

**Decision:** one watcher task per server instance looks for new audit rows
every 250 ms, and only while at least one stream is open. That is at most
4 queries per second per instance, whatever the number of clients, and
none at all without clients. Several instances share the database, so each
watcher sees every write, also those of the command line.

### A cursor that misses nothing

`audit_log.id` is a `BIGSERIAL`: numbers are handed out at insert, but
transactions commit in any order. A reader that asks for "`id > last`" can
miss a row with a smaller number that commits after a larger one is already
visible
([event-driven.io](https://event-driven.io/en/ordering_in_postgres_outbox/),
[incremental sync](https://hashnode.com/posts/incremental-sync-missing-rows-watermark/6b14e8f51d36004fccc54058)).

The usual fix stores the writing transaction's id (`xid8`,
`pg_current_xact_id()`) and reads only rows of transactions older than
`pg_snapshot_xmin(pg_current_snapshot())`, the oldest transaction still
running. Then one long write transaction (a large BOM import, a forgotten
`psql` session after an `UPDATE`) holds back every event of every user
until it ends.

**Decision: the cursor is the reader's last snapshot.** New rows are those
visible now that were not visible in the cursor snapshot:

```sql
WHERE (a.writer_xid >= pg_snapshot_xmax($cursor)          -- started after it
       OR a.writer_xid = ANY(ARRAY(SELECT pg_snapshot_xip($cursor))))  -- running then
  AND a.writer_xid < pg_snapshot_xmax(pg_current_snapshot())
```

That is exactly "not visible in `$cursor`" (the same as
`NOT pg_visible_in_snapshot(a.writer_xid, $cursor)`), written so that both
arms use the index on `writer_xid`: a read touches only the new rows, however
long another transaction keeps `xmin` back. The last line leaves out rows
whose id is ahead of this cluster's counter – a backup restored with
`pg_restore` keeps the ids of the cluster it came from; the server clears
those at start (`feed::forget_foreign_xids`).

* **Nothing missed, nothing twice.** A transaction still running at the last
  read is in the snapshot's in-progress list (`xip`), so its rows show up
  once it commits, and rows of transactions that were already finished are
  skipped.
* **Long transactions delay only themselves.**
* **The cursor stays small.** Its text form is `xmin:xmax:xip,…`; the
  in-progress list is bounded by `max_connections`.
* **One snapshot per read.** The new cursor comes from the same snapshot
  the rows were read with: one `REPEATABLE READ` read-only transaction.
* **Exact ids only.** `pg_current_xact_id()` gives the top-level id inside
  savepoints too, the one a snapshot lists.
* **The migration rewrites nothing.** The column is added without a
  default, then given `DEFAULT pg_current_xact_id()`, so new rows only. Old
  rows stay `NULL`, outside the partial index, and are never part of a feed.

The server checks a cursor before using it: its syntax, its length, and its
age. A cursor more than 100 000 transaction ids behind the current snapshot,
or one from the future, is answered with `reset` instead of rows, and the
client then loads everything it shows once. This also bounds how much of the
log a crafted cursor can make the server scan. The same happens when more
than 500 rows are new (a client that slept for hours).

## What the feed tells a client

Only rows the reader may see pass. The visibility rule is the one of the
audit log (`audit::visible_clause`: need-to-know groups, restricted items,
own change requests). From each row the feed returns the subject, never the
summary or the details:

* the kind (`revision`, `item`, `change`, `change_request`, `project`, …)
  and the action;
* the ids, plus what a client matches its screens with: item number and
  revision code, change order and request numbers;
* for revisions, the current check-out holder, so lists can update their
  lock marks in place without a request per row.

The audit entry of a change order step names the change order only. For the
steps that give revisions another state (submit, withdraw, rejection,
reopen, cancel, release) the feed adds one `revision` subject per revision of
the change whose item the reader may see, so open revision pages and tabs and
the CAD add-ins follow without a rule of their own.

Entries of deleted items are not delivered to readers other than
administrators, because their visibility can no longer be checked. A tab
showing a deleted revision still learns it from its stamp: the revision is
missing from the answer.

## Delivery to the screens

The stream (`GET /api/v1/feed/stream`, `text/event-stream`) sends
`event: change` when the watcher saw new rows, and a comment line every 20 s.
It ends on its own after 15 minutes (with a few seconds of jitter), at
server shutdown and when the client disconnects. The client reconnects with
its cursor, so the end costs nothing, and a revoked token stops working at
the next reconnect at the latest. The number of open streams is limited per
user and per server, so they cannot exhaust the server's connections.

* **TeamCraft Desktop.** The Rust side holds the stream, outside the web
  view. On `change` it fetches the feed and hands the subjects to the UI:
  * open revision tabs re-check their stamps at once;
  * change order, request and *Check-outs* tabs about a subject load again,
    with the same rules as the revision tabs: no reload under a dialog or
    while typing;
  * the worklist and the notification bell refresh;
  * lock marks in the visible lists update in place.

  It also hands the item numbers to the CAD link, which asks the server
  again for the watched files of exactly those items.
* **CAD add-ins** get the new states over the existing pipe. The protocol
  does not change: `state` lines were already pushed by the desktop app.
* **Web UI** (`static/live.js`, `src/web/live_updates.rs`). The same feed
  and stream with the session cookie, at `GET /live/feed` (plus the bell's
  unread count) and `GET /live/stream`. Browsers allow about six HTTP/1.1
  connections per server, so the tabs of a browser share one stream: they
  elect a holder with the Web Locks API
  ([MDN](https://developer.mozilla.org/en-US/docs/Web/API/Web_Locks_API)) –
  the lock passes to the next tab when the holder closes – and it passes
  each wake-up on over a `BroadcastChannel`. Each tab then asks the feed
  from its own cursor. Web Locks exist only on secure pages; over plain
  HTTP (outside `localhost`) a visible page asks the feed every 10 s
  instead, never one stream per tab.

  The cursor of a page is taken in the request extractor (`WebCtx`) before
  anything of the page is read, so a change committed while the page was
  built comes with the first answer, and the user's own action – POST,
  redirect, GET – is already inside the page and never reported back. A
  page reloads when an answer names what it shows: its item, change order or
  request (`data-tc-*` of `<main>`), the item numbers of its rows
  (`data-tc-row`, `data-live-item`), its group (`project_code` of item and
  revision subjects, for vault folders and group pages), every revision on the
  check-out views, every subject of a kind on the lists, items, revisions,
  changes, requests and groups on the dashboard (not the audit entry every
  question to the assistant writes), and on the notifications page another
  unread count. It reloads at once only when that disturbs nothing – no
  typed text that differs from the page as drawn in a form that is not a
  GET search, no open dialog, menu or assistant, no turned 3D view, no text
  selection, the page visible – else it shows a *Reload* line; while a form
  is on its way or an upload runs it waits without a line (the change may be
  the upload's own, and the next page shows it). Never sooner than 3 s after
  it was loaded, the dashboard not sooner than 10 s. Lists that are not bound to a group (*Items* with
  its filters and search, the vault's search, favorites and items without a
  group) cannot tell from a subject whether a changed item falls into their
  filter: they ask `GET /live/matches` with their own path and query string
  and the item ids the feed named that they do not show (at most 50, else
  they simply load again). The server answers with the page's own query –
  `items::search` with `ItemFilter::only` first (cheap), then, only when an
  item falls into the filter, the page's own page of rows; `explorer::matching`
  the same over the vault's listing and its limit – and the reader's rights,
  so a new item, or one a change brought into the filter, shows within the
  same second, an item that matches but lands on another page reloads
  nothing, and nothing hidden is confirmed. A question that gets no answer
  (network, server error) keeps the page's cursor, so it is asked again.

## Deployment

* **nginx** buffers responses and closes upstream reads that are idle for
  60 s (`proxy_read_timeout`). The stream sends `X-Accel-Buffering: no` and
  a comment line every 20 s, and the admin guide shows `proxy_buffering off`
  and a longer `proxy_read_timeout` for the stream route
  ([Mercure](https://mercure.rocks/docs/1.0/deployment/reverse-proxy),
  [proxies and keep-alives](https://tianpan.co/blog/2026-06-03-the-sse-keepalive-your-reverse-proxy-stripped-between-provider-and-client)).
  Caddy streams by default.
* **Proxies that cut or buffer streams** (some company proxies): the desktop
  app notices that no line came for 45 s and falls back to asking the feed
  every 10 s. Slower, but nothing breaks.
* **Graceful shutdown.** axum's graceful shutdown waits for open responses,
  so the streams end when the shutdown signal arrives; otherwise every stop
  would wait for the container's kill timeout.

## Delay and load

```text
watcher tick 0–0.25 s + stream (ms) + feed request ~0.05 s + reload of what is shown 0.1–0.5 s  →  well under 2 s
```

These are estimates, to be measured with two real clients. Idle cost per
client: one open connection and a comment line every 20 s. A burst of
changes inside one watcher tick becomes one wake-up; *Check in all* with 50
files costs each client one feed request, not 50.

## Sources

* [DBOS – Postgres LISTEN/NOTIFY Can Actually Scale](https://dbos.dev/blog/postgres-listen-notify-scalability)
* [Recall.ai – Postgres LISTEN/NOTIFY does not scale](https://recall.ai/blog/postgres-listen-notify-does-not-scale)
* [pgsql-hackers – Out-of-order NOTIFY proposal](https://www.postgresql.org/message-id/eb110ca0-52ba-433a-aa39-7ebb5453d4ef%40app.fastmail.com)
* [event-driven.io – Ordering in Postgres outbox](https://event-driven.io/en/ordering_in_postgres_outbox/)
* [Incremental sync: missing rows and watermarks](https://hashnode.com/posts/incremental-sync-missing-rows-watermark/6b14e8f51d36004fccc54058)
* [Mercure – reverse proxy notes](https://mercure.rocks/docs/1.0/deployment/reverse-proxy)
* [SSE keep-alives and reverse proxies](https://tianpan.co/blog/2026-06-03-the-sse-keepalive-your-reverse-proxy-stripped-between-provider-and-client)
* PostgreSQL documentation, *Transaction ID and Snapshot Information Functions*
  (`pg_current_xact_id`, `pg_current_snapshot`, `pg_snapshot_xmin`,
  `pg_snapshot_xmax`, `pg_snapshot_xip`, `pg_visible_in_snapshot`)
