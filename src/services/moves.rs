//! Moving files to another folder of their project group – several at once,
//! with a preview first (`POST /api/v1/files/move`, the desktop *Move to…*
//! dialog).
//!
//! A move changes only where a file lives in the working folder
//! (`files.folder`); its content, versions and item stay. A move needs no
//! check-out: it needs a revision the actor **could** check out – in work, a
//! CAD editor of its group – that **nobody** has checked out, the actor
//! included. Somebody working on the files has them in a working folder:
//! moving them on the server under that work would leave the changed copy
//! behind at its old place. The files of one's own check-out are moved in the
//! working folder instead (the file manager); the desktop app notices it and
//! its check-in moves the file on the server too (`files::set_folder`, one
//! file, inside the actor's own check-out).
//!
//! [`preview`] and [`apply`] build the same [`Plan`]: one line per file with
//! the folder it leaves, the folder it gets and whether it can move. A file
//! cannot move when
//!
//! * its revision is released, in review or obsolete, checked out by somebody
//!   else, or the actor is no CAD editor of its group
//!   (`revisions::ensure_checkout_possible`);
//! * its revision is checked out by the actor ([`OWN_CHECKOUT`]);
//! * it belongs to an older revision of its item (only the files of the latest
//!   revision have a place in the working folder);
//! * another current file of the group already has that folder and name
//!   (compared case-insensitively, as Windows does) – also one moved by the
//!   same request.
//!
//! [`apply`] moves **all or nothing**: one line that cannot move refuses the
//! whole request (409) and nothing changes – the client sends the files the
//! preview showed as movable. The answer names the old folder of every file,
//! so the client can offer *Undo* (the same call with the old folders).
//!
//! An item follows its files: when every file of its latest revision is in
//! one folder after the move and the item's own folder was the folder one of
//! them left, the item's folder (`items.folder`, where new files go) becomes
//! that folder too.
//!
//! # Invariants
//!
//! * **Permission:** every file is visible to the actor ("not found"
//!   otherwise, nothing of a hidden group is told); see above for what each
//!   line needs.
//! * **Locks:** the revisions (`FOR UPDATE`, in id order), the file rows
//!   (`FOR UPDATE`) and, for [`apply`], the duplicate guard's advisory lock of
//!   every group involved (`file_check::CLASH_LOCK`), so a guarded upload and
//!   a move cannot put two files at one place.
//! * **Audit:** [`apply`]: `file.folder` per moved file (as
//!   `files::set_folder`), `item.update` for an item whose folder follows.
//!   [`preview`] writes nothing.
//! * **Notifications / webhooks:** none.
//! * **Atomic:** one transaction; [`preview`] rolls it back.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::{
    auth::Actor,
    domain,
    error::{AppError, AppResult},
    services::{access, audit, file_check, files, folders, revisions},
};

/// Most files one request moves.
pub const MAX_FILES: usize = 500;

/// Most assemblies and drawings named per file in [`Line::used_by`].
pub const MAX_USED_BY: usize = 10;

/// One file to move.
#[derive(Clone, Debug, Deserialize)]
pub struct Wanted {
    /// The file (`files.id`).
    pub file: Uuid,
    /// Its new folder inside its project group (`""` = the top), normalised
    /// like the folder of an upload.
    #[serde(default)]
    pub folder: String,
}

/// What happens to one file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// It moves.
    Move,
    /// It is in that folder already: nothing to do.
    Unchanged,
    /// It cannot move; [`Line::reason`] says why.
    Refused,
}

/// One file of a [`Plan`].
#[derive(Clone, Debug, Serialize)]
pub struct Line {
    pub file_id: Uuid,
    pub filename: String,
    pub item_number: String,
    pub code: String,
    pub revision_id: Uuid,
    pub project_code: Option<String>,
    /// The folder it is in now.
    pub from: String,
    /// The folder it gets.
    pub to: String,
    pub status: Status,
    /// Why it cannot move (only for [`Status::Refused`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Current files of the group that reference this file by name
    /// (`ASM-000012/B Frame.iam`), at most [`MAX_USED_BY`]: CAD programs find
    /// a part by its name and place, so these are worth opening after the
    /// move.
    pub used_by: Vec<String>,
}

/// The preview or the outcome of a move.
#[derive(Clone, Debug, Serialize)]
pub struct Plan {
    pub lines: Vec<Line>,
    /// Lines that move.
    pub moving: usize,
    /// Lines that cannot move.
    pub refused: usize,
    /// Target folders the group does not have yet (they appear with the
    /// move), as `CODE/folder`.
    pub new_folders: Vec<String>,
    /// Items whose own folder follows their files (`PRT-000012`).
    pub items_following: Vec<String>,
    /// `true` once the files were moved ([`apply`]).
    pub applied: bool,
}

/// The plan without changing anything.
pub async fn preview(pool: &PgPool, actor: &Actor, wanted: &[Wanted]) -> AppResult<Plan> {
    let mut tx = pool.begin().await?;
    let plan = plan_in(&mut tx, actor, wanted, false).await?;
    tx.rollback().await?;
    Ok(plan)
}

/// Moves the files – all of them or none (409 with the first reason).
pub async fn apply(pool: &PgPool, actor: &Actor, wanted: &[Wanted]) -> AppResult<Plan> {
    let mut tx = pool.begin().await?;
    let mut plan = plan_in(&mut tx, actor, wanted, true).await?;
    if let Some(line) = plan.lines.iter().find(|l| l.status == Status::Refused) {
        let others = plan.refused - 1;
        return Err(AppError::Conflict(format!(
            "{} cannot move: {}{} Nothing was moved.",
            line.filename,
            line.reason.as_deref().unwrap_or("refused."),
            if others > 0 {
                format!(" ({others} more cannot move either.)")
            } else {
                String::new()
            }
        )));
    }
    if plan.moving == 0 {
        tx.rollback().await?;
        plan.applied = true;
        return Ok(plan);
    }
    let mut touched: BTreeMap<Uuid, BTreeSet<String>> = BTreeMap::new();
    for line in plan.lines.iter().filter(|l| l.status == Status::Move) {
        let rev = revisions::lock(&mut tx, line.revision_id).await?;
        files::move_to_folder(
            &mut tx,
            actor,
            &rev,
            line.file_id,
            &line.filename,
            &line.from,
            &line.to,
        )
        .await?;
        touched
            .entry(rev.item_id)
            .or_default()
            .insert(line.from.clone());
    }
    for rev_id in plan
        .lines
        .iter()
        .filter(|l| l.status == Status::Move)
        .map(|l| l.revision_id)
        .collect::<BTreeSet<_>>()
    {
        sqlx::query("UPDATE revisions SET updated_at = now() WHERE id = $1")
            .bind(rev_id)
            .execute(&mut *tx)
            .await?;
    }
    plan.items_following = follow_items(&mut tx, actor, &touched).await?;
    tx.commit().await?;
    plan.applied = true;
    Ok(plan)
}

/// A file row with what the plan needs.
#[derive(sqlx::FromRow)]
struct FileRow {
    id: Uuid,
    revision_id: Uuid,
    filename: String,
    folder: String,
}

async fn plan_in(
    conn: &mut PgConnection,
    actor: &Actor,
    wanted: &[Wanted],
    for_apply: bool,
) -> AppResult<Plan> {
    if wanted.is_empty() {
        return Err(AppError::BadRequest("Choose the files to move.".into()));
    }
    if wanted.len() > MAX_FILES {
        return Err(AppError::BadRequest(format!(
            "At most {MAX_FILES} files can be moved at once."
        )));
    }
    let mut targets: HashMap<Uuid, String> = HashMap::new();
    for w in wanted {
        let folder = domain::normalize_folder(&w.folder)?;
        if targets.insert(w.file, folder).is_some() {
            return Err(AppError::BadRequest(
                "A file is listed twice – each file moves to one folder.".into(),
            ));
        }
    }
    let ids: Vec<Uuid> = wanted.iter().map(|w| w.file).collect();
    // which revisions: read without a lock, then lock them in a stable order
    // (two moves of overlapping files cannot deadlock), then the file rows
    let rev_ids = sqlx::query_scalar::<_, Uuid>(
        "SELECT DISTINCT revision_id FROM files WHERE id = ANY($1) ORDER BY revision_id",
    )
    .bind(&ids)
    .fetch_all(&mut *conn)
    .await?;
    let mut revs = HashMap::new();
    for id in rev_ids {
        let rev = revisions::lock(conn, id).await?;
        access::ensure_visible(actor, rev.project_id, access::not_found_file())?;
        revs.insert(id, rev);
    }
    let rows = sqlx::query_as::<_, FileRow>(
        "SELECT id, revision_id, filename, folder FROM files
         WHERE id = ANY($1) ORDER BY id FOR UPDATE",
    )
    .bind(&ids)
    .fetch_all(&mut *conn)
    .await?;
    if rows.len() != ids.len() {
        return Err(access::not_found_file());
    }
    let by_id: HashMap<Uuid, FileRow> = rows.into_iter().map(|r| (r.id, r)).collect();

    // the groups involved: their duplicate guard (apply) and their latest
    // revisions
    let projects: BTreeSet<Uuid> = revs.values().filter_map(|r| r.project_id).collect();
    if for_apply {
        for pid in &projects {
            sqlx::query("SELECT pg_advisory_xact_lock($1, hashtext($2::uuid::text))")
                .bind(file_check::CLASH_LOCK)
                .bind(pid)
                .execute(&mut *conn)
                .await?;
        }
    }
    let item_ids: Vec<Uuid> = revs.values().map(|r| r.item_id).collect();
    let latest: HashMap<Uuid, i32> = sqlx::query_as::<_, (Uuid, i32)>(
        "SELECT item_id, max(seq) FROM revisions WHERE item_id = ANY($1) GROUP BY item_id",
    )
    .bind(&item_ids)
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .collect();

    // one line per file, in the order asked for
    let mut lines = Vec::with_capacity(wanted.len());
    for w in wanted {
        let row = &by_id[&w.file];
        let rev = &revs[&row.revision_id];
        let to = targets[&w.file].clone();
        let mut line = Line {
            file_id: row.id,
            filename: row.filename.clone(),
            item_number: rev.item_number.clone(),
            code: rev.code.clone(),
            revision_id: rev.id,
            project_code: rev.project_code.clone(),
            from: row.folder.clone(),
            to,
            status: Status::Move,
            reason: None,
            used_by: Vec::new(),
        };
        if latest.get(&rev.item_id).copied() != Some(rev.seq) {
            line.status = Status::Refused;
            line.reason = Some(format!(
                "{} is not the latest revision of {} – only the files of the latest revision \
                 have a place in the working folder.",
                revisions::label(rev),
                rev.item_number
            ));
        } else if line.from == line.to {
            line.status = Status::Unchanged;
        } else if let Err(e) = revisions::ensure_checkout_possible(rev, actor) {
            line.status = Status::Refused;
            line.reason = Some(user_message(e)?);
        } else if rev.checked_out_by.is_some() {
            // checked out by the actor (somebody else's check-out failed above)
            line.status = Status::Refused;
            line.reason = Some(format!("{} {OWN_CHECKOUT}", revisions::label(rev)));
        }
        lines.push(line);
    }

    refuse_clashes(conn, &revs, &mut lines).await?;
    add_used_by(conn, actor, &revs, &mut lines).await?;

    let mut new_folders = BTreeSet::new();
    for line in lines.iter().filter(|l| l.status == Status::Move) {
        let rev = &revs[&line.revision_id];
        if let (Some(pid), false) = (rev.project_id, line.to.is_empty()) {
            if !folders::exists_tx(conn, pid, &line.to).await? {
                new_folders.insert(format!(
                    "{}/{}",
                    rev.project_code.as_deref().unwrap_or("?"),
                    line.to
                ));
            }
        }
    }
    let moving = lines.iter().filter(|l| l.status == Status::Move).count();
    let refused = lines.iter().filter(|l| l.status == Status::Refused).count();
    Ok(Plan {
        lines,
        moving,
        refused,
        new_folders: new_folders.into_iter().collect(),
        items_following: Vec::new(),
        applied: false,
    })
}

/// Why the files of the actor's own check-out do not move here (after the
/// revision's label).
pub const OWN_CHECKOUT: &str = "is checked out by you – move the file in your working folder \
     (the file manager); TeamCraft Desktop notices it and the check-in moves it on the server too.";

/// The message of a refusal the user can act on; anything else is an error
/// of the request.
fn user_message(e: AppError) -> AppResult<String> {
    match e {
        AppError::Conflict(m)
        | AppError::Forbidden(m)
        | AppError::BadRequest(m)
        | AppError::NotFound(m) => Ok(m),
        other => Err(other),
    }
}

/// A current file of a group at a place (lower-cased folder and name).
#[derive(sqlx::FromRow)]
struct Occupant {
    id: Uuid,
    project_id: Uuid,
    folder: String,
    filename: String,
    item_number: String,
    code: String,
}

/// Refuses the lines whose target place is taken: by a current file that
/// stays (not moved by this request, or refused), or by another line of
/// this request that moves there first. Repeated until nothing changes – a
/// refused line stays in its folder and may take a place another line wanted.
async fn refuse_clashes(
    conn: &mut PgConnection,
    revs: &HashMap<Uuid, crate::models::Revision>,
    lines: &mut [Line],
) -> AppResult<()> {
    let projects: Vec<Uuid> = revs
        .values()
        .filter_map(|r| r.project_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let names: Vec<String> = lines
        .iter()
        .map(|l| l.filename.to_lowercase())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let occupants = sqlx::query_as::<_, Occupant>(
        "SELECT f.id, i.project_id, f.folder, f.filename, i.number AS item_number, r.code
         FROM files f
         JOIN revisions r ON r.id = f.revision_id
         JOIN items i ON i.id = r.item_id
         WHERE i.project_id = ANY($1) AND lower(f.filename) = ANY($2)
           AND i.archived_at IS NULL
           AND r.seq = (SELECT max(lr.seq) FROM revisions lr WHERE lr.item_id = i.id)",
    )
    .bind(&projects)
    .bind(&names)
    .fetch_all(&mut *conn)
    .await?;
    loop {
        let moving: HashSet<Uuid> = lines
            .iter()
            .filter(|l| l.status == Status::Move)
            .map(|l| l.file_id)
            .collect();
        // places that stay taken: files that do not move away
        let mut taken: HashMap<(Uuid, String, String), String> = HashMap::new();
        for o in occupants.iter().filter(|o| !moving.contains(&o.id)) {
            taken.insert(
                (
                    o.project_id,
                    o.folder.to_lowercase(),
                    o.filename.to_lowercase(),
                ),
                format!("{}/{}", o.item_number, o.code),
            );
        }
        let mut changed = false;
        for line in lines.iter_mut().filter(|l| l.status == Status::Move) {
            let Some(pid) = revs[&line.revision_id].project_id else {
                continue;
            };
            let key = (pid, line.to.to_lowercase(), line.filename.to_lowercase());
            if let Some(holder) = taken.get(&key) {
                let place = if line.to.is_empty() {
                    "at the top of the group".to_string()
                } else {
                    format!("in {}", line.to)
                };
                line.reason = Some(format!(
                    "{} {place} already belongs to {holder} – two files with one name in one \
                     folder would overwrite each other in the working folder.",
                    line.filename
                ));
                line.status = Status::Refused;
                changed = true;
            } else {
                let label = format!("{}/{}", line.item_number, line.code);
                taken.insert(key, label);
            }
        }
        // a refused line stays where it is: start over with it as an occupant
        if !changed {
            return Ok(());
        }
    }
}

/// Fills [`Line::used_by`]: the current files of the group whose current
/// version references the file's name (visible ones only).
async fn add_used_by(
    conn: &mut PgConnection,
    actor: &Actor,
    revs: &HashMap<Uuid, crate::models::Revision>,
    lines: &mut [Line],
) -> AppResult<()> {
    let projects: Vec<Uuid> = revs
        .values()
        .filter_map(|r| r.project_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if projects.is_empty() {
        return Ok(());
    }
    let names: Vec<String> = lines
        .iter()
        .map(|l| l.filename.to_lowercase())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let visible = access::item_visible("i", 3);
    let rows = sqlx::query_as::<_, (Uuid, String, Uuid, String)>(sql!(
        "SELECT DISTINCT i.project_id, lower(fr.name), f.id,
                i.number || '/' || r.code || ' ' || f.filename
         FROM file_references fr
         JOIN file_versions fv ON fv.id = fr.file_version_id
         JOIN files f ON f.id = fv.file_id AND fv.version = f.current_version
         JOIN revisions r ON r.id = f.revision_id
         JOIN items i ON i.id = r.item_id
         WHERE i.project_id = ANY($1) AND lower(fr.name) = ANY($2) AND {visible}
           AND r.seq = (SELECT max(lr.seq) FROM revisions lr WHERE lr.item_id = i.id)
         ORDER BY 4"
    ))
    .bind(&projects)
    .bind(&names)
    .bind(&actor.hidden_projects)
    .fetch_all(&mut *conn)
    .await?;
    for line in lines.iter_mut() {
        let Some(pid) = revs[&line.revision_id].project_id else {
            continue;
        };
        let name = line.filename.to_lowercase();
        line.used_by = rows
            .iter()
            .filter(|(p, n, f, _)| *p == pid && *n == name && *f != line.file_id)
            .map(|(_, _, _, label)| label.clone())
            .take(MAX_USED_BY)
            .collect();
    }
    Ok(())
}

/// The items whose folder follows their moved files (see the module
/// documentation); returns their numbers.
async fn follow_items(
    conn: &mut PgConnection,
    actor: &Actor,
    touched: &BTreeMap<Uuid, BTreeSet<String>>,
) -> AppResult<Vec<String>> {
    let mut followed = Vec::new();
    for (item_id, left) in touched {
        let (number, folder) = sqlx::query_as::<_, (String, String)>(
            "SELECT number, folder FROM items WHERE id = $1 FOR UPDATE",
        )
        .bind(item_id)
        .fetch_one(&mut *conn)
        .await?;
        let now: Vec<String> = sqlx::query_scalar::<_, String>(
            "SELECT DISTINCT f.folder FROM files f
             JOIN revisions r ON r.id = f.revision_id
             WHERE r.item_id = $1
               AND r.seq = (SELECT max(lr.seq) FROM revisions lr WHERE lr.item_id = $1)",
        )
        .bind(item_id)
        .fetch_all(&mut *conn)
        .await?;
        let [only] = now.as_slice() else {
            continue;
        };
        if *only == folder || !left.contains(&folder) {
            continue;
        }
        sqlx::query("UPDATE items SET folder = $2 WHERE id = $1")
            .bind(item_id)
            .bind(only)
            .execute(&mut *conn)
            .await?;
        audit::record(
            conn,
            Some(actor),
            "item.update",
            "item",
            Some(*item_id),
            format!(
                "The folder of {number} follows its files: {} → {}",
                shown(&folder),
                shown(only)
            ),
            json!({ "folder": only, "from": folder, "reason": "files moved" }),
        )
        .await?;
        followed.push(number);
    }
    Ok(followed)
}

fn shown(folder: &str) -> String {
    if folder.is_empty() {
        "the top of the group".to_string()
    } else {
        format!("{folder}/")
    }
}
