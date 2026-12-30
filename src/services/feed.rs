//! The live change feed (#603, docs/src/research/live-updates.md): what
//! changed since a reader's last look, read from the audit log with the
//! reader's rights.
//!
//! Every audit entry carries the id of the transaction that wrote it
//! (`audit_log.writer_xid`, migration 0081). A [`Cursor`] is the snapshot of
//! the reader's last read; the entries new to the reader are those visible
//! now that were not visible in that snapshot. So no entry is missed or sent
//! twice, whatever order the transactions commit in, and a long-running
//! transaction delays only its own entries.
//!
//! The feed names subjects (kind, ids, numbers, the lock holder of a
//! revision), never an entry's summary or details. The stream of
//! `crate::live` only says *something changed*; the client then asks
//! [`since`] with its own token.

use serde::Serialize;
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    auth::Actor,
    error::{AppError, AppResult},
    services::{access, audit},
};

/// Most entries one answer carries; with more, the answer says `reset` and
/// the client loads what it shows once.
pub const MAX_ROWS: usize = 500;
/// Longest cursor accepted (the in-progress list of a snapshot is bounded
/// by the server's `max_connections`).
pub const MAX_CURSOR_LEN: usize = 8192;
/// A cursor this many transaction ids behind the current snapshot is too old
/// to catch up from: `reset`. It also bounds the part of the audit log a
/// crafted cursor can make the server scan.
pub const MAX_AGE_XIDS: u64 = 100_000;
/// Most actions listed per subject.
pub const MAX_ACTIONS: usize = 10;
/// Steps of a change order that give its revisions another state. Their audit
/// entry names the change order only, so the feed names the revisions too
/// (open revision pages and tabs, and the CAD add-ins, follow them).
const STATE_STEPS: [&str; 6] = [
    "change.submit",
    "change.withdraw",
    "change.rejected",
    "change.reopen",
    "change.cancel",
    "change.released",
];

/// A snapshot in PostgreSQL's text form `xmin:xmax:xip,…` (`pg_snapshot`),
/// checked: numbers only, `0 < xmin <= xmax`, the in-progress ids ascending
/// within `xmin..xmax`. [`Cursor::text`] writes it back in the same form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cursor {
    xmin: u64,
    xmax: u64,
    xip: Vec<u64>,
}

impl Cursor {
    /// The cursor of `text`, or `None` for anything that is not a snapshot
    /// PostgreSQL would accept.
    pub fn parse(text: &str) -> Option<Cursor> {
        if text.is_empty() || text.len() > MAX_CURSOR_LEN {
            return None;
        }
        let mut parts = text.split(':');
        let xmin = xid(parts.next()?)?;
        let xmax = xid(parts.next()?)?;
        let list = parts.next()?;
        if parts.next().is_some() || xmin == 0 || xmin > xmax {
            return None;
        }
        let mut xip: Vec<u64> = Vec::new();
        if !list.is_empty() {
            for part in list.split(',') {
                let x = xid(part)?;
                if x < xmin || x >= xmax || xip.last().is_some_and(|&last| x <= last) {
                    return None;
                }
                xip.push(x);
            }
        }
        Some(Cursor { xmin, xmax, xip })
    }

    /// The snapshot's text form, as PostgreSQL writes it.
    pub fn text(&self) -> String {
        let list: Vec<String> = self.xip.iter().map(u64::to_string).collect();
        format!("{}:{}:{}", self.xmin, self.xmax, list.join(","))
    }

    /// Whether a reader can catch up from this cursor to `now`: not from the
    /// future (another database, a restored backup) and not more than
    /// [`MAX_AGE_XIDS`] behind.
    pub fn usable(&self, now: &Cursor) -> bool {
        self.xmax <= now.xmax && self.xmin.saturating_add(MAX_AGE_XIDS) >= now.xmin
    }
}

/// A transaction id of a snapshot's text: 1–20 digits.
fn xid(text: &str) -> Option<u64> {
    if text.is_empty() || text.len() > 20 || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// One thing that changed, with what a client matches its screens by.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Subject {
    /// The audit entry's entity type: `revision`, `item`, `change`,
    /// `change_request`, `project`, … (an administrator also sees `user`,
    /// `webhook` and the like).
    pub kind: String,
    pub id: Option<Uuid>,
    /// What happened (`revision.checkin`, `change.submit`, …), oldest first,
    /// each once, at most [`MAX_ACTIONS`].
    pub actions: Vec<String>,
    /// Items and revisions: the item.
    pub item_id: Option<Uuid>,
    pub item_number: Option<String>,
    /// Items and revisions: the code of the item's project group (a page
    /// that lists a group follows it: the web UI's vault folder).
    pub project_code: Option<String>,
    /// Revisions: the revision's code.
    pub revision_code: Option<String>,
    /// Change orders and change requests: their number.
    pub number: Option<String>,
    /// Revisions: who holds the check-out now (id and display name), or
    /// nobody.
    pub checked_out_by: Option<Uuid>,
    pub checked_out_by_name: Option<String>,
}

/// An answer of the feed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Feed {
    /// Where the next call starts (`since=`).
    pub cursor: String,
    /// The cursor could not be caught up from (too old, unknown, too much
    /// changed): load everything shown once; `subjects` is empty.
    pub reset: bool,
    pub subjects: Vec<Subject>,
}

/// The audit entries new to a reader whose last snapshot is bound at `$1`:
/// written by a transaction that had not started (`>= xmax`) or was still
/// running (in `xip`) when `$1` was taken – exactly the entries not visible
/// in `$1` – and with an id below the current snapshot's `xmax`, as every
/// entry the reader can see has: an entry restored from a backup of another
/// database cluster can carry an id from this cluster's future
/// ([`forget_foreign_xids`] clears them at start). Both arms of the `OR` use
/// the index on `writer_xid`, so a look reads only the new entries, however
/// long another transaction keeps the snapshot's `xmin` back.
const NEW_SINCE: &str = "(a.writer_xid >= pg_snapshot_xmax($1::pg_snapshot)
            OR a.writer_xid = ANY(ARRAY(SELECT pg_snapshot_xip($1::pg_snapshot))))
           AND a.writer_xid < pg_snapshot_xmax(pg_current_snapshot())";

#[derive(sqlx::FromRow)]
struct Row {
    id: i64,
    action: String,
    entity_type: String,
    entity_id: Option<Uuid>,
    item_id: Option<Uuid>,
    item_number: Option<String>,
    project_code: Option<String>,
    revision_code: Option<String>,
    checked_out_by: Option<Uuid>,
    checked_out_by_name: Option<String>,
    change_number: Option<String>,
    request_number: Option<String>,
}

/// The current snapshot's text.
async fn snapshot(conn: &mut sqlx::PgConnection) -> AppResult<String> {
    Ok(
        sqlx::query_scalar::<_, String>("SELECT pg_current_snapshot()::text")
            .fetch_one(&mut *conn)
            .await?,
    )
}

/// The current snapshot as a cursor to start from. The web UI takes it
/// before a page reads its data (`web::WebCtx`): the page's later
/// `GET /live/feed?since=` then names every change the page may not show
/// yet – at most one more, from a transaction that committed between the
/// two, but never one less.
///
/// # Invariants
///
/// * **Permission:** none – a snapshot names transaction ids only, nothing
///   of any entry.
/// * **Audit:** none – reads nothing.
pub async fn cursor_now(pool: &PgPool) -> AppResult<String> {
    Ok(
        sqlx::query_scalar::<_, String>("SELECT pg_current_snapshot()::text")
            .fetch_one(pool)
            .await?,
    )
}

/// What changed for `actor` since `since` (a cursor of an earlier answer);
/// without one, only the cursor to start from.
///
/// # Invariants
///
/// * **Permission:** the reader's own rights – the audit log's visibility
///   rule (`audit::visible_clause`: need-to-know groups, restricted items,
///   change orders and requests the reader may see, the reader's own
///   account entries; administrators all but what their policy hides).
/// * **Change orders:** an entry that gives revisions another state also
///   names those revisions whose item the reader may see ([`STATE_STEPS`]).
/// * **Data:** subjects only (kind, ids, numbers, the current lock holder of
///   a revision the reader can see), never summaries or details; the rows
///   and the next cursor come from one snapshot (`REPEATABLE READ`), so the
///   next call misses nothing and repeats nothing.
/// * **Audit:** none – reads only, not logged as a read (it shows nothing a
///   list would not).
/// * **Atomic:** one read-only transaction.
pub async fn since(pool: &PgPool, actor: &Actor, since: Option<&str>) -> AppResult<Feed> {
    let mut tx = pool.begin().await?;
    // the cursor and the rows from the same snapshot
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    let now_text = snapshot(&mut tx).await?;
    let fresh = |reset: bool| Feed {
        cursor: now_text.clone(),
        reset,
        subjects: Vec::new(),
    };
    let Some(since) = since else {
        tx.commit().await?;
        return Ok(fresh(false));
    };
    let now = Cursor::parse(&now_text).ok_or_else(|| {
        AppError::Other(anyhow::anyhow!(
            "the database answered a snapshot that cannot be read: {now_text}"
        ))
    })?;
    let cursor = match Cursor::parse(since) {
        Some(c) if c.usable(&now) => c,
        _ => {
            tx.commit().await?;
            return Ok(fresh(true));
        }
    };
    // $1 cursor, $2 hidden groups, $3 admin, $4 actor, $5 limit; no ORDER BY:
    // the scan stops at the limit, the rows are put in order below
    let mut rows = sqlx::query_as::<_, Row>(sql!(
        "SELECT a.id, a.action, a.entity_type, a.entity_id,
                si.id AS item_id, si.number AS item_number, sr.code AS revision_code,
                (SELECT p.code FROM projects p WHERE p.id = si.project_id) AS project_code,
                sr.checked_out_by,
                (SELECT u.display_name FROM users u WHERE u.id = sr.checked_out_by)
                  AS checked_out_by_name,
                (SELECT c.number FROM changes c
                 WHERE a.entity_type = 'change' AND c.id = a.entity_id) AS change_number,
                (SELECT cr.number FROM change_requests cr
                 WHERE a.entity_type = 'change_request' AND cr.id = a.entity_id)
                  AS request_number
         FROM audit_log a
         LEFT JOIN revisions sr ON a.entity_type = 'revision' AND sr.id = a.entity_id
         LEFT JOIN items si ON si.id = CASE a.entity_type WHEN 'item' THEN a.entity_id
                                                          WHEN 'revision' THEN sr.item_id END
         WHERE {NEW_SINCE}
           AND ({visible})
         LIMIT $5",
        visible = audit::visible_clause(2, 3, 4),
    ))
    .bind(cursor.text())
    .bind(&actor.hidden_projects)
    .bind(actor.is_admin())
    .bind(actor.id)
    .bind(i64::try_from(MAX_ROWS + 1).unwrap_or(i64::MAX))
    .fetch_all(&mut *tx)
    .await?;
    if rows.len() > MAX_ROWS {
        tx.commit().await?;
        return Ok(fresh(true));
    }
    rows.sort_by_key(|r| r.id);
    let revisions = stepped_revisions(&mut tx, actor, &rows).await?;
    tx.commit().await?;
    if revisions.len() > MAX_ROWS {
        return Ok(fresh(true));
    }
    rows.extend(revisions);
    Ok(Feed {
        cursor: now_text,
        reset: false,
        subjects: subjects(rows),
    })
}

/// The revisions of the change orders whose entries in `rows` are one of
/// [`STATE_STEPS`], as revision rows with that action – only those whose item
/// `actor` may see. At most [`MAX_ROWS`] + 1.
async fn stepped_revisions(
    conn: &mut sqlx::PgConnection,
    actor: &Actor,
    rows: &[Row],
) -> AppResult<Vec<Row>> {
    let (changes, actions): (Vec<Uuid>, Vec<String>) = rows
        .iter()
        .filter(|r| r.entity_type == "change" && STATE_STEPS.contains(&r.action.as_str()))
        .filter_map(|r| r.entity_id.map(|id| (id, r.action.clone())))
        .unzip();
    if changes.is_empty() {
        return Ok(Vec::new());
    }
    // $1 changes, $2 their actions, $3 hidden groups, $4 limit
    Ok(sqlx::query_as::<_, Row>(sql!(
        "SELECT 0::bigint AS id, c.action, 'revision'::text AS entity_type, r.id AS entity_id,
                i.id AS item_id, i.number AS item_number, r.code AS revision_code,
                p.code AS project_code, r.checked_out_by,
                u.display_name AS checked_out_by_name,
                NULL::text AS change_number, NULL::text AS request_number
         FROM UNNEST($1::uuid[], $2::text[]) AS c(change_id, action)
         JOIN change_items ci ON ci.change_id = c.change_id
         JOIN revisions r ON r.id = ci.revision_id
         JOIN items i ON i.id = r.item_id
         LEFT JOIN projects p ON p.id = i.project_id
         LEFT JOIN users u ON u.id = r.checked_out_by
         WHERE {visible}
         LIMIT $4",
        visible = access::item_visible("i", 3),
    ))
    .bind(changes)
    .bind(actions)
    .bind(&actor.hidden_projects)
    .bind(i64::try_from(MAX_ROWS + 1).unwrap_or(i64::MAX))
    .fetch_all(conn)
    .await?)
}

/// One subject per entity (kind and id), in the order they first changed,
/// with its actions; the numbers and the lock holder are the current ones
/// (the same in every row of the answer).
fn subjects(rows: Vec<Row>) -> Vec<Subject> {
    let mut out: Vec<Subject> = Vec::new();
    for row in rows {
        let at = out
            .iter()
            .position(|s| s.kind == row.entity_type && s.id == row.entity_id);
        let subject = match at {
            Some(i) => &mut out[i],
            None => {
                out.push(Subject {
                    number: row.change_number.or(row.request_number),
                    kind: row.entity_type,
                    id: row.entity_id,
                    actions: Vec::new(),
                    item_id: row.item_id,
                    item_number: row.item_number,
                    project_code: row.project_code,
                    revision_code: row.revision_code,
                    checked_out_by: row.checked_out_by,
                    checked_out_by_name: row.checked_out_by_name,
                });
                out.last_mut().expect("just pushed")
            }
        };
        if subject.actions.len() < MAX_ACTIONS && !subject.actions.contains(&row.action) {
            subject.actions.push(row.action);
        }
    }
    out
}

/// One look of the server's watcher (`crate::live`): the current snapshot
/// and whether any audit entry became visible since `prev` – for anyone,
/// without visibility (it only wakes the streams; each client then reads
/// [`since`] with its own rights). Without `prev` only the snapshot.
///
/// # Invariants
///
/// * **Permission:** none – background task, nothing of the entries leaves
///   it but "something changed".
/// * **Data:** the snapshot and the answer come from one statement, so the
///   next look misses nothing.
/// * **Audit:** none – reads only.
/// * **Atomic:** one statement.
pub async fn watch(pool: &PgPool, prev: Option<&Cursor>) -> AppResult<(Cursor, bool)> {
    let (text, changed): (String, bool) = match prev {
        None => (
            sqlx::query_scalar::<_, String>("SELECT pg_current_snapshot()::text")
                .fetch_one(pool)
                .await?,
            false,
        ),
        Some(prev) => {
            sqlx::query_as::<_, (String, bool)>(sql!(
                "SELECT pg_current_snapshot()::text,
                        EXISTS (SELECT 1 FROM audit_log a WHERE {NEW_SINCE})"
            ))
            .bind(prev.text())
            .fetch_one(pool)
            .await?
        }
    };
    let now = Cursor::parse(&text).ok_or_else(|| {
        AppError::Other(anyhow::anyhow!(
            "the database answered a snapshot that cannot be read: {text}"
        ))
    })?;
    Ok((now, changed))
}

/// Clears the transaction ids of audit entries that come from another
/// database cluster: a backup restored with `pg_restore` (src/backup.rs)
/// keeps `writer_xid` as the old cluster counted, and an id from this
/// cluster's future would make the entry look new again and again. Run by
/// the watcher when the server starts; returns how many entries it cleared.
/// The entries stay as they are otherwise – they are only never part of a
/// feed, like those written before migration 0081.
///
/// # Invariants
///
/// * **Permission:** none – start-up housekeeping, no actor.
/// * **Data:** only `writer_xid` of entries whose id is not below the
///   current snapshot's `xmax` (no transaction of this cluster can have
///   written them); nothing else of the audit log changes.
/// * **Audit:** none – the column is bookkeeping of the feed, not part of
///   the audit trail.
/// * **Atomic:** one statement.
pub async fn forget_foreign_xids(pool: &PgPool) -> AppResult<u64> {
    let done = sqlx::query(
        "UPDATE audit_log SET writer_xid = NULL
         WHERE writer_xid >= pg_snapshot_xmax(pg_current_snapshot())",
    )
    .execute(pool)
    .await?;
    Ok(done.rows_affected())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_snapshot_reads_and_writes_back_the_same() {
        for text in ["750:750:", "750:760:751", "3:900:3,17,899"] {
            let c = Cursor::parse(text).unwrap_or_else(|| panic!("{text}"));
            assert_eq!(c.text(), text);
        }
    }

    #[test]
    fn what_is_not_a_snapshot_is_refused() {
        for text in [
            "",
            "750",
            "750:760",
            "750:760:751:1",
            "0:10:",
            "760:750:",
            "750:760:749",
            "750:760:760",
            "750:760:755,752",
            "750:760:752,752",
            "750:760:,",
            "750:760:751,",
            "-1:10:",
            "1:+10:",
            "1: 10:",
            "a:b:",
            "1:99999999999999999999999:",
        ] {
            assert_eq!(Cursor::parse(text), None, "{text:?}");
        }
        let long = format!("1:{}:", "9".repeat(MAX_CURSOR_LEN));
        assert_eq!(Cursor::parse(&long), None);
    }

    #[test]
    fn a_cursor_is_usable_until_it_is_too_old_or_from_the_future() {
        let now = Cursor::parse("200000:200010:200003").unwrap();
        assert!(Cursor::parse("199990:200000:").unwrap().usable(&now));
        assert!(Cursor::parse("200000:200010:200003").unwrap().usable(&now));
        assert!(Cursor::parse("100000:100001:").unwrap().usable(&now));
        assert!(!Cursor::parse("99999:100001:").unwrap().usable(&now));
        assert!(!Cursor::parse("200000:200011:").unwrap().usable(&now));
    }

    fn row(kind: &str, id: u128, action: &str) -> Row {
        Row {
            id: 0,
            action: action.into(),
            entity_type: kind.into(),
            entity_id: Some(Uuid::from_u128(id)),
            item_id: None,
            item_number: None,
            project_code: None,
            revision_code: None,
            checked_out_by: None,
            checked_out_by_name: None,
            change_number: if kind == "change" {
                Some("ECO-1".to_string())
            } else {
                None
            },
            request_number: if kind == "change_request" {
                Some("ECR-1".to_string())
            } else {
                None
            },
        }
    }

    #[test]
    fn one_subject_per_entity_with_its_actions_in_order() {
        let s = subjects(vec![
            row("revision", 1, "revision.checkout"),
            row("change", 2, "change.update"),
            row("revision", 1, "file.upload"),
            row("revision", 1, "revision.checkout"),
            row("change_request", 3, "change_request.comment"),
        ]);
        assert_eq!(s.len(), 3);
        assert_eq!(s[0].kind, "revision");
        assert_eq!(s[0].actions, ["revision.checkout", "file.upload"]);
        assert_eq!(s[1].number.as_deref(), Some("ECO-1"));
        assert_eq!(s[2].number.as_deref(), Some("ECR-1"));
        let many: Vec<Row> = (0..20)
            .map(|i| row("item", 9, &format!("item.a{i}")))
            .collect();
        assert_eq!(subjects(many)[0].actions.len(), MAX_ACTIONS);
    }
}
