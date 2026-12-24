//! A BOM from the CAD references the server found.
//!
//! The scan of the CAD files (`cadrefs`, matched by
//! [`references::files_of_revision`]) knows which part files an assembly
//! uses. This module turns that into a **plan** (what the BOM of the revision
//! would be, with quantities) and applies the lines the user ticked.
//!
//! # Which references count
//!
//! * Files of an **assembly** format (SOLIDWORKS `.SLDASM`, Inventor, …),
//!   NX files and SolidCraft designs **that have component instances** (an
//!   NX `.prt` or a SolidCraft `.sc` is a part or an assembly by its content,
//!   not by its extension), and STEP assemblies whose occurrences lead to
//!   **external files**. Drawings and every other file do not count: a
//!   drawing's link to its model is a *drawing of* reference.
//! * **Quantity:** NX – the placed instances of the component (hidden layers
//!   left out, as in the preview); SOLIDWORKS – the instances of the
//!   component tree without `swExcludeFromBOM` (a component with only
//!   excluded instances is left out); STEP – the assembly occurrences of the
//!   external file; Inventor – the occurrences in the file descriptor table
//!   (suppressed ones left out; a part with only suppressed ones is left
//!   out); SolidCraft – the placements of each linked design; otherwise 1,
//!   flagged *assumed*.
//! * A child is listed once per item. Unmatched names are listed as *not in
//!   TeamCraft* (never created). Children in project groups the actor may not
//!   see are only counted.
//!
//! # Invariants of [`apply`]
//!
//! * **Permission:** the revision is visible ("not found" otherwise); it is
//!   checked out by the actor and editable (`revisions::ensure_editable`, 409
//!   otherwise).
//! * **Lines:** only children of the plan can be chosen; an existing line is
//!   never duplicated or replaced, its quantity is changed only when
//!   `update_quantities` is set; a child that would make the BOM circular is
//!   refused per line. A part may have several lines (`compare_lines`): the
//!   one made from the CAD file is compared with the CAD quantity and is the
//!   only one changed; without exactly one such line their sum is compared
//!   and nothing is changed. A line is removed only when `remove`
//!   names it by id, the plan lists it in `to_remove` and it is still as it
//!   was shown (`state`).
//! * **Locks:** the parent revision row.
//! * **Audit:** `bom.add` per line (as `bom::add_tx`), `bom.update` per
//!   changed quantity and one `bom.from_references` with the counts.
//! * **Atomic:** one transaction.
//!
//! # At check-in (#407)
//!
//! A check-in with *Update the BOM from the CAD file*
//! (`bom_from_references`) runs `apply_on_checkin` in the check-in's
//! transaction, after the new versions and their references are stored:
//! new children are added, CAD-counted quantities corrected, circular
//! children refused, nothing removed, parts with several lines only reported
//! (see its invariants).

use std::{
    collections::{HashMap, HashSet},
    sync::{LazyLock, Mutex},
};

use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::ids::RevisionId;
use crate::{
    auth::Actor,
    cadformat::FormatKind,
    error::{AppError, AppResult},
    models::Revision,
    services::{
        access, audit, bom,
        references::{self, FileWithReferences},
        revisions,
    },
    util, AppState,
};

/// Note of a line whose quantity the CAD file does not tell.
pub const ASSUMED_NOTE: &str = "quantity not known from the CAD file – check it";
/// Start of the note of a line made from counted CAD instances.
const COUNTED_NOTE: &str = "From the CAD references (";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum QuantitySource {
    /// Instances counted in the CAD file.
    CadInstances,
    /// The file does not tell: 1.
    Assumed,
}

impl QuantitySource {
    pub fn label(self) -> &'static str {
        match self {
            QuantitySource::CadInstances => "CAD instances",
            QuantitySource::Assumed => "assumed 1",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChildStatus {
    /// Not in the BOM yet.
    New,
    /// A line with the same quantity exists.
    AlreadyInBom,
    /// A line exists with another quantity.
    Differs,
    /// Adding it would make the BOM circular.
    Circular,
}

impl ChildStatus {
    pub fn label(self) -> &'static str {
        match self {
            ChildStatus::New => "new line",
            ChildStatus::AlreadyInBom => "already in the BOM",
            ChildStatus::Differs => "differs",
            ChildStatus::Circular => "circular",
        }
    }
}

/// A child found in the CAD references.
#[derive(Clone, Debug, Serialize)]
pub struct PlannedChild {
    pub item_id: Uuid,
    pub item_number: String,
    pub item_name: String,
    pub quantity: f64,
    pub quantity_source: QuantitySource,
    pub quantity_label: &'static str,
    /// The quantities as shown (`4`, not `4.0`).
    pub quantity_text: String,
    pub bom_quantity_text: Option<String>,
    /// The CAD file that references it and the referenced file.
    pub via: String,
    pub status: ChildStatus,
    pub status_label: &'static str,
    /// The BOM quantity held against the CAD count: that of the line made
    /// from the CAD file, else of all lines of the part together.
    pub bom_quantity: Option<f64>,
    /// How many lines the part has.
    pub bom_lines: usize,
    /// A differing quantity that cannot be changed here: several lines, none
    /// of them the only one made from the CAD file.
    pub by_hand: bool,
    /// Ticked by default (new lines).
    pub selected: bool,
}

/// A BOM line the CAD files count as 0: its part is there but placed nowhere,
/// suppressed or excluded from the BOM, or – for a line made from the CAD
/// file – no longer referenced. Lines added by hand for parts without a CAD
/// file are never listed, and none at all unless every count of the structure
/// files is known.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ObsoleteLine {
    /// Where the CAD file still uses the part, for an Inventor assembly (`0 in
    /// [Primary], used in 2 other model states`); only *not placed directly in
    /// this assembly in any model state* means unused here (a sub-assembly
    /// may still hold the part).
    pub model_states: Option<String>,
    pub line_id: Uuid,
    pub find_number: i32,
    /// What the line said when listed; a removal sends it back.
    pub state: String,
    pub item_id: Uuid,
    pub item_number: String,
    pub item_name: String,
    pub bom_quantity: f64,
    pub bom_quantity_text: String,
}

/// A BOM line as [`obsolete_lines`] looks at it.
#[derive(Clone, sqlx::FromRow)]
struct LineRow {
    id: Uuid,
    find_number: i32,
    item_id: Uuid,
    item_number: String,
    item_name: String,
    quantity: f64,
    notes: String,
}

/// Whether every structure file told all its references and how often it
/// places each. Only then can a line be said to count 0: a file that could
/// not be read completely may place the part under a name not seen.
fn all_counted(sources: &[SourceFile<'_>]) -> bool {
    sources.iter().filter(|s| is_structure(s)).all(|s| {
        let references = &s.file.references;
        !references.is_empty()
            // with as many as are kept there may be more
            && references.len() < crate::cadrefs::MAX_REFERENCES
            && references.iter().all(|r| {
                s.counts
                    .is_some_and(|c| c.contains_key(&r.name.to_lowercase()))
            })
    })
}

/// What a line says, to tell whether it changed since it was shown.
fn line_state(quantity: f64, find_number: i32, notes: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(quantity.to_bits().to_le_bytes());
    hasher.update(find_number.to_le_bytes());
    hasher.update(notes.as_bytes());
    let digest = hasher.finalize();
    digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// Whether a line was made from the CAD file, by its note.
fn made_from_cad(notes: &str) -> bool {
    notes.starts_with(COUNTED_NOTE) || notes == ASSUMED_NOTE
}

/// How the lines of one part compare with what the CAD files count for it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct LineCheck {
    /// The quantity held against the CAD count: that of the one line made
    /// from the CAD file, else the sum of all lines.
    quantity: f64,
    matches: bool,
    /// The line the comparison page may set to the CAD quantity: the one made
    /// from the CAD file, or else the only line there is.
    change: Option<Uuid>,
}

/// The one rule for the lines of a part (at least one), used by the notice,
/// the comparison page and the check-in. The line made from the CAD file is
/// the measure, whatever was added by hand beside it; without exactly one
/// such line the sum is.
fn compare_lines(lines: &[LineRow], cad: f64) -> LineCheck {
    let mut from_cad = lines.iter().filter(|l| made_from_cad(&l.notes));
    let marked = match (from_cad.next(), from_cad.next()) {
        (Some(line), None) => Some(line),
        _ => None,
    };
    let quantity = match marked {
        Some(line) => line.quantity,
        None => lines.iter().map(|l| l.quantity).sum(),
    };
    let only = match lines {
        [line] => Some(line),
        _ => None,
    };
    LineCheck {
        quantity,
        matches: (quantity - cad).abs() < 1e-9,
        change: marked.or(only).map(|l| l.id),
    }
}

/// The lines of the BOM of a revision whose parts the actor may see, grouped
/// by part.
async fn lines_of(
    conn: &mut PgConnection,
    actor: &Actor,
    revision_id: Uuid,
) -> AppResult<Vec<LineRow>> {
    Ok(sqlx::query_as::<_, LineRow>(sql!(
        "SELECT bl.id, bl.find_number, i.id AS item_id, i.number AS item_number,
                COALESCE(latest.name, '') AS item_name, bl.quantity, bl.notes
         FROM bom_lines bl
         JOIN items i ON i.id = bl.child_item_id
         LEFT JOIN LATERAL (
             SELECT r.name FROM revisions r
             WHERE r.item_id = i.id ORDER BY r.seq DESC LIMIT 1
         ) latest ON true
         WHERE bl.parent_revision_id = $1 AND {}
         ORDER BY i.number, bl.find_number",
        access::item_visible("i", 2)
    ))
    .bind(revision_id)
    .bind(&actor.hidden_projects)
    .fetch_all(&mut *conn)
    .await?)
}

fn by_part(lines: &[LineRow]) -> HashMap<Uuid, Vec<LineRow>> {
    let mut out: HashMap<Uuid, Vec<LineRow>> = HashMap::new();
    for line in lines {
        out.entry(line.item_id).or_default().push(line.clone());
    }
    out
}

/// The lines whose CAD quantity is 0. `referenced`: every item a counted or
/// uncounted reference of the files can mean; `excluded`: the items behind
/// references that count 0.
fn obsolete_lines(
    lines: Vec<LineRow>,
    referenced: &HashSet<Uuid>,
    excluded: &[Uuid],
    by_note: bool,
) -> Vec<ObsoleteLine> {
    lines
        .into_iter()
        .filter(|l| !referenced.contains(&l.item_id))
        .filter(|l| excluded.contains(&l.item_id) || by_note && made_from_cad(&l.notes))
        .map(|l| ObsoleteLine {
            model_states: None,
            line_id: l.id,
            find_number: l.find_number,
            state: line_state(l.quantity, l.find_number, &l.notes),
            item_id: l.item_id,
            item_number: l.item_number,
            item_name: l.item_name,
            bom_quantity: l.quantity,
            bom_quantity_text: util::format_number(l.quantity, 4),
        })
        .collect()
}

/// A referenced file TeamCraft does not have (or not visible to the actor).
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Unmatched {
    pub name: String,
    pub via: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Plan {
    pub revision_id: Uuid,
    pub children: Vec<PlannedChild>,
    /// Lines of the BOM that the CAD files count as 0.
    pub to_remove: Vec<ObsoleteLine>,
    pub not_in_teamcraft: Vec<Unmatched>,
    /// Referenced items in project groups the actor may not see (counted,
    /// not named).
    pub hidden: i64,
    /// Components of the CAD files that are excluded from the BOM there.
    pub excluded: Vec<String>,
    /// A CAD file of the revision waits to be read again: what is stored may
    /// be out of date, so no line is removed or changed by it.
    pub being_read: bool,
    /// The revision has a file whose references describe its structure.
    #[serde(skip)]
    pub structure: bool,
    /// Items the structure files reference only through components excluded
    /// from the BOM there (`excluded`): still in the CAD file.
    #[serde(skip)]
    pub excluded_items: Vec<Uuid>,
}

/// A child before it is compared with the BOM.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Candidate {
    pub item_id: Uuid,
    pub item_number: String,
    pub item_name: String,
    pub quantity: f64,
    pub source: QuantitySource,
    pub via: String,
}

/// One CAD file of the revision with what is known about its components.
pub(crate) struct SourceFile<'a> {
    pub file: &'a FileWithReferences,
    /// Format id (`nx-part`, …).
    pub format: &'a str,
    /// Instance counts by lower case file name (`None`: the file tells none).
    pub counts: Option<&'a HashMap<String, u32>>,
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Collected {
    pub children: Vec<Candidate>,
    pub unmatched: Vec<Unmatched>,
    pub excluded: Vec<String>,
    /// The items behind `excluded` (other revisions' files only).
    pub excluded_items: Vec<Uuid>,
}

/// The structure rule: a file with references describes the structure of
/// its revision when it is of an assembly format, or an NX part, SolidCraft
/// design or STEP file whose references carry instance counts (`counted`:
/// an assembly by content, not by extension).
fn structure_rule(kind: Option<FormatKind>, format: &str, counted: bool) -> bool {
    match kind {
        Some(FormatKind::Assembly) => true,
        // NX, SolidCraft: an assembly by content (it has component instances)
        Some(FormatKind::Model) if matches!(format, "nx-part" | "solidcraft-design") => counted,
        // STEP: an assembly with external references (occurrences counted)
        Some(FormatKind::Exchange) if format == "step" => counted,
        _ => false,
    }
}

/// Does this file's references describe the structure of the revision?
fn is_structure(src: &SourceFile<'_>) -> bool {
    structure_rule(
        src.file.format_kind,
        src.format,
        src.counts.is_some_and(|c| !c.is_empty()),
    )
}

/// Has the revision a structure file, by what the reference scan stored
/// (`file_references.instances`)? Cheap – no file is parsed and no name is
/// matched; the caller has checked that the actor may read the revision.
/// Offers *Update the BOM from the CAD file* at check-in (web form, desktop
/// `file-status`).
pub async fn has_structure(pool: &PgPool, revision_id: Uuid) -> AppResult<bool> {
    let rows = sqlx::query_as::<_, (String, bool)>(
        "SELECT COALESCE(f.format, ''), COALESCE(bool_or(fr.instances >= 0), FALSE)
         FROM files f
         JOIN file_versions fv ON fv.file_id = f.id AND fv.version = f.current_version
         JOIN file_references fr ON fr.file_version_id = fv.id
         WHERE f.revision_id = $1
         GROUP BY f.id, f.format",
    )
    .bind(revision_id)
    .fetch_all(pool)
    .await?;
    Ok(rows.iter().any(|(format, counted)| {
        structure_rule(
            crate::cadformat::by_id(format).map(|f| f.kind),
            format,
            *counted,
        )
    }))
}

/// The children of the structure files: the first match of every referenced
/// name that is another item, once per item.
pub(crate) fn collect(files: &[SourceFile<'_>]) -> Collected {
    let mut out = Collected::default();
    let mut seen: HashSet<Uuid> = HashSet::new();
    let mut seen_unmatched: HashSet<String> = HashSet::new();
    for src in files.iter().filter(|s| is_structure(s)) {
        for name in &src.file.references {
            let key = name.name.to_lowercase();
            let counted = src.counts.and_then(|c| c.get(&key)).copied();
            if counted == Some(0) {
                if !out.excluded.contains(&name.name) {
                    out.excluded.push(name.name.clone());
                }
                // still in the CAD file, only not in its BOM
                for m in name.matches.iter().filter(|m| !m.same_revision) {
                    if !out.excluded_items.contains(&m.item_id) {
                        out.excluded_items.push(m.item_id);
                    }
                }
                continue;
            }
            if name.matches.is_empty() {
                if seen_unmatched.insert(key) {
                    out.unmatched.push(Unmatched {
                        name: name.name.clone(),
                        via: src.file.filename.clone(),
                    });
                }
                continue;
            }
            // the revision's own files are no children
            let Some(m) = name.matches.iter().find(|m| !m.same_revision) else {
                continue;
            };
            if !seen.insert(m.item_id) {
                continue;
            }
            let (quantity, source) = match counted {
                Some(n) => (f64::from(n), QuantitySource::CadInstances),
                None => (1.0, QuantitySource::Assumed),
            };
            out.children.push(Candidate {
                item_id: m.item_id,
                item_number: m.item_number.clone(),
                item_name: m.item_name.clone(),
                quantity,
                source,
                via: format!("{} → {}", src.file.filename, m.filename),
            });
        }
    }
    out
}

/// The status of a candidate: how the lines of its part compare with the CAD
/// quantity (`compare_lines`), or without a line whether one may be added.
fn status_of(check: Option<LineCheck>, circular: bool) -> ChildStatus {
    match check {
        Some(c) if c.matches => ChildStatus::AlreadyInBom,
        Some(_) => ChildStatus::Differs,
        None if circular => ChildStatus::Circular,
        None => ChildStatus::New,
    }
}

/// The note of a line created from a candidate.
pub(crate) fn line_note(c: &Candidate) -> String {
    match c.source {
        QuantitySource::CadInstances => format!(
            "From the CAD references ({} instance{})",
            util::format_number(c.quantity, 4),
            if (c.quantity - 1.0).abs() < 1e-9 {
                ""
            } else {
                "s"
            }
        ),
        QuantitySource::Assumed => ASSUMED_NOTE.to_string(),
    }
}

#[derive(sqlx::FromRow)]
struct FileRow {
    id: Uuid,
    format: String,
    size_bytes: i64,
    sha256: String,
    /// Whether the reference scan has read the current version.
    scanned: bool,
}

/// The stored instance counts of one file, by lower case name (`None`: the
/// file told none).
fn stored_counts(file: &FileWithReferences) -> Option<HashMap<String, u32>> {
    let counts: HashMap<String, u32> = file
        .references
        .iter()
        .filter_map(|r| {
            r.instances
                .and_then(|n| u32::try_from(n).ok())
                .map(|n| (r.name.to_lowercase(), n))
        })
        .collect();
    (!counts.is_empty()).then_some(counts)
}

/// Hidden items (project groups the actor may not see) among the names.
async fn hidden_names(
    conn: &mut PgConnection,
    actor: &Actor,
    revision_id: Uuid,
    names: &[String],
) -> AppResult<Vec<(String, Uuid)>> {
    if names.is_empty() || actor.hidden_projects.is_empty() {
        return Ok(Vec::new());
    }
    let keys: Vec<String> = names.iter().map(|n| n.to_lowercase()).collect();
    Ok(sqlx::query_as::<_, (String, Uuid)>(sql!(
        "SELECT DISTINCT lower(f.filename), i.id
         FROM files f
         JOIN revisions r ON r.id = f.revision_id
         JOIN items i ON i.id = r.item_id
         WHERE lower(f.filename) = ANY($1)
           AND r.item_id <> (SELECT item_id FROM revisions WHERE id = $2)
           AND r.seq = (SELECT MAX(x.seq) FROM revisions x WHERE x.item_id = r.item_id)
           AND {} AND i.project_id = ANY($3)",
        references::stands_for_name("i", "$2")
    ))
    .bind(&keys)
    .bind(revision_id)
    .bind(&actor.hidden_projects)
    .fetch_all(&mut *conn)
    .await?)
}

/// What the BOM of the revision would be, from the CAD references.
///
/// Read-only; the actor must be able to read the revision. No file is read:
/// the quantities are the instance counts the reference scan stored
/// (`rescan-references` renews them), so this and the notice on the revision
/// page ([`differences`]) say the same.
pub async fn plan(st: &AppState, actor: &Actor, revision_id: Uuid) -> AppResult<Plan> {
    let mut plan = stored_plan(st, actor, revision_id).await?;
    if !plan.to_remove.is_empty() {
        tell_model_states(st, actor, revision_id, &mut plan.to_remove).await?;
    }
    Ok(plan)
}

/// [`plan`] without the notes of the lines to remove: no file is read.
async fn stored_plan(st: &AppState, actor: &Actor, revision_id: Uuid) -> AppResult<Plan> {
    let rev = revisions::get(&st.db, actor, RevisionId(revision_id)).await?;
    access::ensure_visible(actor, rev.project_id, access::not_found_revision())?;
    let mut conn = st.db.acquire().await?;
    plan_on(&mut conn, actor, &rev, true).await
}

/// Says on every line to remove where the Inventor assemblies still use its
/// part: the counts are those of one model state. Read from the stored files,
/// only when there is such a line, and without holding a database connection.
async fn tell_model_states(
    st: &AppState,
    actor: &Actor,
    revision_id: Uuid,
    lines: &mut [ObsoleteLine],
) -> AppResult<()> {
    let (files, rows) = {
        let mut conn = st.db.acquire().await?;
        load_files(&mut conn, actor, revision_id).await?
    };
    let assemblies: Vec<String> = rows
        .into_iter()
        .filter(|r| r.format == "inventor-assembly")
        .map(|r| r.sha256)
        .collect();
    if assemblies.is_empty() {
        return Ok(());
    }
    let mut read = Vec::new();
    for sha256 in assemblies {
        read.push(uses_of(st, &sha256).await?);
    }
    for line in lines {
        let names: HashSet<String> = files
            .iter()
            .flat_map(|f| &f.references)
            .filter(|r| r.matches.iter().any(|m| m.item_id == line.item_id))
            .map(|r| crate::cadrefs::count_key(&r.name))
            .collect();
        line.model_states = Some(model_states_note(&read, &names));
    }
    Ok(())
}

/// Assemblies whose file uses are remembered at most.
const REMEMBERED_USES: usize = 100;

/// [`crate::invplace::file_uses`] of a stored assembly. Remembered: the
/// content of a hash never changes.
async fn uses_of(st: &AppState, sha256: &str) -> AppResult<Option<crate::invplace::FileUses>> {
    static KNOWN: LazyLock<Mutex<HashMap<String, Option<crate::invplace::FileUses>>>> =
        LazyLock::new(Default::default);
    let known = || KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(uses) = known().get(sha256) {
        return Ok(uses.clone());
    }
    let path = st.vault.object_path(sha256)?;
    let uses = tokio::task::spawn_blocking(move || crate::invplace::file_uses(&path))
        .await
        .map_err(|e| AppError::Other(anyhow::anyhow!("reading the model states failed: {e}")))?;
    // a file that cannot be read just now is asked again
    let Ok(uses) = uses else {
        return Ok(None);
    };
    let mut known = known();
    if known.len() >= REMEMBERED_USES {
        known.clear();
    }
    known.insert(sha256.to_string(), uses.clone());
    Ok(uses)
}

/// The note of a line to remove; `read`: per assembly where its files are
/// placed (`None`: could not be told); `names`: the files of the part.
fn model_states_note(
    read: &[Option<crate::invplace::FileUses>],
    names: &HashSet<String>,
) -> String {
    let (mut placed, mut several, mut unsure) = (false, false, false);
    let (mut states, mut saved) = (0, None);
    for uses in read {
        let Some(uses) = uses else {
            unsure = true;
            continue;
        };
        unsure |= !uses.complete;
        several |= uses.several;
        for found in names.iter().filter_map(|n| uses.files.get(n)) {
            placed |= found.placed;
            if found.states > states {
                states = found.states;
                saved = uses.saved.as_deref();
            }
        }
    }
    if states > 0 {
        let saved = saved.unwrap_or("the saved model state");
        let plural = if states == 1 { "" } else { "s" };
        format!("0 in {saved}, used in {states} other model state{plural}")
    } else if unsure {
        "may be used in another model state: not all of them could be read".to_string()
    } else if !placed {
        "not placed directly in this assembly in any model state".to_string()
    } else if several {
        "suppressed in every model state".to_string()
    } else {
        "placed, but suppressed or excluded from the BOM".to_string()
    }
}

/// The plan of `rev` on one connection: inside a transaction it sees the
/// references and BOM lines that transaction wrote (the check-in).
/// `cycles`: whether new children are checked for making the BOM circular.
async fn plan_on(
    conn: &mut PgConnection,
    actor: &Actor,
    rev: &Revision,
    cycles: bool,
) -> AppResult<Plan> {
    access::ensure_visible(actor, rev.project_id, access::not_found_revision())?;
    let (files, rows) = load_files(conn, actor, rev.id).await?;
    let meta: HashMap<Uuid, &FileRow> = rows.iter().map(|r| (r.id, r)).collect();
    let counts: HashMap<Uuid, HashMap<String, u32>> = files
        .iter()
        .filter_map(|f| stored_counts(f).map(|c| (f.file_id, c)))
        .collect();
    let unread = unread_structure(&rows, &files);
    let being_read = being_read(&rows);
    let mut plan = compare_on(conn, actor, rev, &files, &meta, &counts, cycles).await?;
    plan.being_read = being_read;
    if unread || being_read {
        plan.to_remove.clear();
    }
    if being_read {
        for child in &mut plan.children {
            if child.quantity_source == QuantitySource::Assumed {
                child.quantity_label = "still being read";
            }
        }
    }
    Ok(plan)
}

/// Whether a file waits for the reference scan (after an update that reads it
/// better): what is stored for it may be out of date.
fn being_read(files: &[FileRow]) -> bool {
    files
        .iter()
        .any(|row| !row.scanned && crate::cadrefs::scans(&row.format))
}

/// Whether a file that may describe the structure was not read completely:
/// an assembly without any stored reference (a failed or timed out scan
/// stores none), or a STEP file longer than what is scanned. Such a file may
/// use any part, so then no line can be said to count 0.
fn unread_structure(all: &[FileRow], with_references: &[FileWithReferences]) -> bool {
    all.iter().any(|row| {
        let assembly =
            crate::cadformat::by_id(&row.format).is_some_and(|f| f.kind == FormatKind::Assembly);
        let scanned = i64::try_from(crate::cadrefs::MAX_SCAN).unwrap_or(i64::MAX);
        let cut = row.format == "step" && row.size_bytes > scanned;
        cut || (assembly && !with_references.iter().any(|f| f.file_id == row.id))
    })
}

/// The files of the revision with their matched references, and the format
/// and size of every file (also of those without a reference).
async fn load_files(
    conn: &mut PgConnection,
    actor: &Actor,
    revision_id: Uuid,
) -> AppResult<(Vec<FileWithReferences>, Vec<FileRow>)> {
    let files = references::files_of_revision_on(conn, actor, revision_id).await?;
    let rows = sqlx::query_as::<_, FileRow>(
        "SELECT f.id, COALESCE(f.format, '') AS format, f.size_bytes, f.sha256,
                COALESCE(fv.references_scanned, FALSE) AS scanned
         FROM files f
         LEFT JOIN file_versions fv ON fv.file_id = f.id AND fv.version = f.current_version
         WHERE f.revision_id = $1",
    )
    .bind(revision_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok((files, rows))
}

/// The plan from the loaded files and their counts, compared with the BOM
/// of `rev` on `conn`.
async fn compare_on(
    conn: &mut PgConnection,
    actor: &Actor,
    rev: &Revision,
    files: &[FileWithReferences],
    meta: &HashMap<Uuid, &FileRow>,
    counts: &HashMap<Uuid, HashMap<String, u32>>,
    cycles: bool,
) -> AppResult<Plan> {
    let revision_id = rev.id;
    let sources: Vec<SourceFile<'_>> = files
        .iter()
        .map(|f| SourceFile {
            file: f,
            format: meta.get(&f.file_id).map_or("", |r| r.format.as_str()),
            counts: counts.get(&f.file_id),
        })
        .collect();
    let structure = sources.iter().any(is_structure);
    let mut collected = collect(&sources);

    let lines = lines_of(conn, actor, revision_id).await?;
    let existing = by_part(&lines);
    let mut children = Vec::new();
    for c in collected.children {
        let own = existing.get(&c.item_id).map_or(&[][..], Vec::as_slice);
        let check = (!own.is_empty()).then(|| compare_lines(own, c.quantity));
        let bom_quantity = check.map(|k| k.quantity);
        let circular =
            cycles && check.is_none() && bom::creates_cycle(conn, rev.item_id, c.item_id).await?;
        let status = status_of(check, circular);
        children.push(PlannedChild {
            item_id: c.item_id,
            item_number: c.item_number,
            item_name: c.item_name,
            quantity: c.quantity,
            quantity_source: c.source,
            quantity_label: c.source.label(),
            quantity_text: util::format_number(c.quantity, 4),
            bom_quantity_text: bom_quantity.map(|q| util::format_number(q, 4)),
            via: c.via,
            status,
            status_label: status.label(),
            bom_quantity,
            bom_lines: own.len(),
            by_hand: check.is_some_and(|k| !k.matches && k.change.is_none()),
            selected: status == ChildStatus::New,
        });
    }

    // names no visible item has: some may belong to hidden items
    let names: Vec<String> = collected.unmatched.iter().map(|u| u.name.clone()).collect();
    let hidden = hidden_names(conn, actor, revision_id, &names).await?;
    let hidden_keys: HashSet<&str> = hidden.iter().map(|(k, _)| k.as_str()).collect();
    collected
        .unmatched
        .retain(|u| !hidden_keys.contains(u.name.to_lowercase().as_str()));
    let hidden_items: HashSet<Uuid> = hidden.iter().map(|(_, id)| *id).collect();
    let to_remove = if structure && all_counted(&sources) {
        let mut referenced: HashSet<Uuid> = children.iter().map(|c| c.item_id).collect();
        for src in &sources {
            for name in &src.file.references {
                let counted = src.counts.and_then(|c| c.get(&name.name.to_lowercase()));
                if counted != Some(&0) {
                    referenced.extend(name.matches.iter().map(|m| m.item_id));
                }
            }
        }
        // a reference that leads to no visible item may be a renamed or
        // replaced file of the very part a note speaks of
        let by_note = sources
            .iter()
            .filter(|s| is_structure(s))
            .all(|s| s.file.references.iter().all(|r| !r.matches.is_empty()));
        obsolete_lines(lines, &referenced, &collected.excluded_items, by_note)
    } else {
        Vec::new()
    };
    Ok(Plan {
        revision_id,
        children,
        to_remove,
        not_in_teamcraft: collected.unmatched,
        hidden: hidden_items.len() as i64,
        excluded: collected.excluded,
        // set by the caller, which knows the files
        being_read: false,
        structure,
        excluded_items: collected.excluded_items,
    })
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct ApplyRequest {
    /// Item numbers of the children to add.
    #[serde(default)]
    pub children: Vec<String>,
    /// Also change the quantity of existing lines that differ.
    #[serde(default)]
    pub update_quantities: bool,
    /// Lines of `to_remove` to remove.
    #[serde(default)]
    pub remove: Vec<RemoveLine>,
}

/// A line of `to_remove` to remove, as it was listed.
#[derive(Clone, Debug, Deserialize)]
pub struct RemoveLine {
    pub line_id: Uuid,
    pub state: String,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct Refused {
    pub child: String,
    pub reason: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct ApplyResult {
    pub added: Vec<String>,
    pub updated: Vec<String>,
    pub removed: Vec<String>,
    /// Lines chosen to be removed that changed since they were listed: kept
    /// (item numbers).
    pub changed: Vec<String>,
    /// Chosen but left as they are (already in the BOM, quantity differs
    /// without `update_quantities`).
    pub skipped: Vec<String>,
    pub refused: Vec<Refused>,
}

/// Adds the chosen children of the plan as BOM lines (see the module docs).
pub async fn apply(
    st: &AppState,
    actor: &Actor,
    revision_id: Uuid,
    req: &ApplyRequest,
) -> AppResult<ApplyResult> {
    let rev = revisions::get(&st.db, actor, RevisionId(revision_id)).await?;
    revisions::ensure_editable(&rev, actor)?;
    if req.children.is_empty() && req.remove.is_empty() {
        return Err(AppError::BadRequest(
            "Choose at least one child to add or line to remove.".into(),
        ));
    }
    let plan = stored_plan(st, actor, revision_id).await?;
    let by_number: HashMap<&str, &PlannedChild> = plan
        .children
        .iter()
        .map(|c| (c.item_number.as_str(), c))
        .collect();
    let mut chosen: Vec<&PlannedChild> = Vec::new();
    let mut seen = HashSet::new();
    for number in &req.children {
        let number = number.trim();
        let Some(child) = by_number.get(number) else {
            return Err(AppError::BadRequest(format!(
                "{number} is not a part the CAD references of this revision lead to."
            )));
        };
        if seen.insert(number.to_string()) {
            chosen.push(child);
        }
    }

    let mut tx = st.db.begin().await?;
    let parent = revisions::lock(&mut tx, revision_id).await?;
    revisions::ensure_editable(&parent, actor)?;
    let mut result = apply_children(&mut tx, actor, &parent, &chosen, |_, _| {
        req.update_quantities && !plan.being_read
    })
    .await?;
    // below the lock: a line is removed only as it was listed
    let lines = lines_of(&mut tx, actor, parent.id).await?;
    let mut asked = HashSet::new();
    for request in req.remove.iter().filter(|r| asked.insert(r.line_id)) {
        // gone already: another session removed it
        let Some(line) = lines.iter().find(|l| l.id == request.line_id) else {
            continue;
        };
        if line_state(line.quantity, line.find_number, &line.notes) != request.state {
            result.changed.push(line.item_number.clone());
            continue;
        }
        if !plan.to_remove.iter().any(|l| l.line_id == line.id) {
            return Err(AppError::BadRequest(format!(
                "The CAD files of this revision do not count line {} ({}) as 0.",
                line.find_number, line.item_number
            )));
        }
        sqlx::query("DELETE FROM bom_lines WHERE id = $1 AND parent_revision_id = $2")
            .bind(line.id)
            .bind(parent.id)
            .execute(&mut *tx)
            .await?;
        bom::touch(&mut tx, parent.id).await?;
        // everything the line said, to add it again by hand
        audit::record_related(
            &mut tx,
            Some(actor),
            "bom.remove",
            "revision",
            Some(parent.id),
            Some(line.item_id),
            format!(
                "Removed {} × {} (find no. {}, note \u{201c}{}\u{201d}) from {} (CAD references)",
                util::format_number(line.quantity, 4),
                line.item_number,
                line.find_number,
                line.notes,
                revisions::label(&parent)
            ),
            json!({
                "item_id": parent.item_id,
                "line_id": line.id,
                "child_item_id": line.item_id,
                "quantity": line.quantity,
                "find_number": line.find_number,
                "notes": line.notes,
            }),
        )
        .await?;
        result.removed.push(line.item_number.clone());
    }
    audit::record_related(
        &mut tx,
        Some(actor),
        "bom.from_references",
        "revision",
        Some(parent.id),
        None,
        format!(
            "Created BOM lines of {} from the CAD references: {} added, {} updated, {} removed",
            revisions::label(&parent),
            result.added.len(),
            result.updated.len(),
            result.removed.len()
        ),
        json!({
            "item_id": parent.item_id,
            "source": "cad_references",
            "added": result.added.len(),
            "updated": result.updated.len(),
            "removed": result.removed.len(),
            "skipped": result.skipped.len(),
            "refused": result.refused.len(),
        }),
    )
    .await?;
    tx.commit().await?;
    Ok(result)
}

/// The shared step of [`apply`] and [`apply_on_checkin`], on the locked
/// parent: adds the chosen children that have no line yet, sets the line of a
/// differing part to the CAD quantity (`compare_lines`) where `update`, given
/// the child and its number of lines, says so, refuses a child that
/// would make the BOM circular. Never removes a line.
async fn apply_children(
    tx: &mut PgConnection,
    actor: &Actor,
    parent: &Revision,
    chosen: &[&PlannedChild],
    update: impl Fn(&PlannedChild, usize) -> bool,
) -> AppResult<ApplyResult> {
    // decided under the lock: another session may have added lines meanwhile
    let existing = by_part(&lines_of(tx, actor, parent.id).await?);
    let mut result = ApplyResult::default();
    for child in chosen.iter().copied() {
        let candidate = Candidate {
            item_id: child.item_id,
            item_number: child.item_number.clone(),
            item_name: child.item_name.clone(),
            quantity: child.quantity,
            source: child.quantity_source,
            via: child.via.clone(),
        };
        let own = existing.get(&child.item_id);
        let change = own
            .filter(|lines| update(child, lines.len()))
            .and_then(|lines| {
                let check = compare_lines(lines, child.quantity);
                let id = check.change.filter(|_| !check.matches)?;
                let before = lines.iter().find(|l| l.id == id)?.quantity;
                Some((id, before))
            });
        match own {
            Some(_) if change.is_some() => {
                let Some((line_id, before)) = change else {
                    continue;
                };
                let quantity = child.quantity;
                sqlx::query(
                    "UPDATE bom_lines SET quantity = $3 WHERE id = $1 AND parent_revision_id = $2",
                )
                .bind(line_id)
                .bind(parent.id)
                .bind(quantity)
                .execute(&mut *tx)
                .await?;
                bom::touch(&mut *tx, parent.id).await?;
                audit::record_related(
                    &mut *tx,
                    Some(actor),
                    "bom.update",
                    "revision",
                    Some(parent.id),
                    Some(child.item_id),
                    format!(
                        "Changed the quantity of {} in {} from {} to {} (CAD references)",
                        child.item_number,
                        revisions::label(parent),
                        util::format_number(before, 4),
                        util::format_number(quantity, 4)
                    ),
                    json!({ "item_id": parent.item_id, "line_id": line_id }),
                )
                .await?;
                result.updated.push(child.item_number.clone());
            }
            Some(_) => result.skipped.push(child.item_number.clone()),
            None => {
                match bom::add_tx(
                    &mut *tx,
                    actor,
                    parent,
                    child.item_id,
                    &child.item_number,
                    child.quantity,
                    None,
                    &line_note(&candidate),
                )
                .await
                {
                    Ok(_) => result.added.push(child.item_number.clone()),
                    Err(AppError::Conflict(reason)) if child.status == ChildStatus::Circular => {
                        result.refused.push(Refused {
                            child: child.item_number.clone(),
                            reason,
                        })
                    }
                    Err(e) => return Err(e),
                }
            }
        }
    }
    Ok(result)
}

/// What the BOM step of a check-in changed (#407). Item numbers, except
/// `not_in_teamcraft` (referenced file names).
#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct CheckinBom {
    /// New lines (children with the status *new*).
    pub added: Vec<String>,
    /// Lines whose quantity was corrected to the counted CAD instances.
    pub updated: Vec<String>,
    /// Parts with several lines that differ from the counted CAD instances:
    /// a check-in leaves them alone.
    pub differs: Vec<String>,
    /// A CAD file waits to be read again: no quantity was compared.
    pub being_read: bool,
    /// Lines whose child the CAD files no longer reference – kept.
    pub kept_not_in_cad: Vec<String>,
    /// Referenced files TeamCraft does not have – never created.
    pub not_in_teamcraft: Vec<String>,
    /// Children refused because they would make the BOM circular.
    pub refused: Vec<Refused>,
}

impl CheckinBom {
    /// Nothing changed and nothing to report.
    pub fn is_empty(&self) -> bool {
        self.added.is_empty()
            && self.updated.is_empty()
            && self.differs.is_empty()
            && !self.being_read
            && self.kept_not_in_cad.is_empty()
            && self.not_in_teamcraft.is_empty()
            && self.refused.is_empty()
    }

    /// One line for the check-in result: `BOM: 4 lines added, 1 quantity
    /// changed · not in TeamCraft: Lager.ipt · no longer in the CAD file:
    /// PRT-000012 (kept)`; `None` when no line was added, changed or refused
    /// no part with several lines differs and no file is still being read
    /// (even with lines kept or files missing).
    pub fn summary(&self) -> Option<String> {
        if self.added.is_empty()
            && self.updated.is_empty()
            && self.refused.is_empty()
            && self.differs.is_empty()
            && !self.being_read
        {
            return None;
        }
        fn plural(n: usize, one: &str, many: &str) -> String {
            format!("{n} {}", if n == 1 { one } else { many })
        }
        let mut changes = Vec::new();
        if !self.added.is_empty() {
            changes.push(format!(
                "{} added",
                plural(self.added.len(), "line", "lines")
            ));
        }
        if !self.updated.is_empty() {
            changes.push(format!(
                "{} changed",
                plural(self.updated.len(), "quantity", "quantities")
            ));
        }
        let mut parts = vec![if changes.is_empty() {
            "BOM unchanged".to_string()
        } else {
            format!("BOM: {}", changes.join(", "))
        }];
        if !self.refused.is_empty() {
            let names: Vec<&str> = self.refused.iter().map(|r| r.child.as_str()).collect();
            parts.push(format!("refused (circular): {}", names.join(", ")));
        }
        if !self.differs.is_empty() {
            parts.push(format!(
                "several lines differ from the CAD file: {} (left as they are)",
                self.differs.join(", ")
            ));
        }
        if self.being_read {
            parts.push("quantities not compared: CAD files are still being read".to_string());
        }
        if !self.not_in_teamcraft.is_empty() {
            parts.push(format!(
                "not in TeamCraft: {}",
                self.not_in_teamcraft.join(", ")
            ));
        }
        if !self.kept_not_in_cad.is_empty() {
            parts.push(format!(
                "no longer in the CAD file: {} (kept)",
                self.kept_not_in_cad.join(", ")
            ));
        }
        Some(parts.join(" · "))
    }
}

/// The visible children of existing lines that are not among `children`
/// (item numbers, sorted).
async fn lines_not_in(
    conn: &mut PgConnection,
    actor: &Actor,
    parent_revision_id: Uuid,
    children: &[Uuid],
) -> AppResult<Vec<String>> {
    Ok(sqlx::query_scalar::<_, String>(sql!(
        "SELECT DISTINCT i.number
         FROM bom_lines bl
         JOIN items i ON i.id = bl.child_item_id
         WHERE bl.parent_revision_id = $1 AND NOT (bl.child_item_id = ANY($2))
           AND {}
         ORDER BY i.number",
        access::item_visible("i", 3)
    ))
    .bind(parent_revision_id)
    .bind(children)
    .bind(&actor.hidden_projects)
    .fetch_all(&mut *conn)
    .await?)
}

/// The BOM step of a check-in with *Update the BOM from the CAD file* (#407):
/// the plan of the version being checked in, applied inside the check-in's
/// transaction (`files::check_in_with`).
///
/// # Invariants
///
/// * **Permission:** that of the check-in – `parent` is the revision row the
///   caller locked, checked out by the actor and editable
///   (`revisions::ensure_editable`).
/// * **Counts:** the instance counts the reference scan stored with the
///   references of the new versions (no file is parsed under the lock).
/// * **Lines:** children with the status *new* are added; the quantity of a
///   differing line is changed only when the CAD file counts it (*CAD
///   instances*, never an *assumed 1*); a part with several lines is never
///   changed, only reported as `differs`; while a file of the revision waits
///   to be read again (`being_read`) no quantity is changed; a circular child
///   is refused; no line is ever removed – lines whose child is no longer referenced are reported
///   as `kept_not_in_cad` (a child whose components are only excluded from
///   the BOM in the CAD file is still referenced: kept, not reported),
///   referenced files TeamCraft does not have as `not_in_teamcraft`.
/// * **No structure:** a revision without a structure file (assembly, NX or
///   STEP assembly with counts) is left alone: `None`.
/// * **Audit:** `bom.add` / `bom.update` per line and one
///   `bom.from_references` with `"source": "checkin"`, only when a line was
///   added or changed.
/// * **Atomic:** runs in the caller's transaction.
pub(crate) async fn apply_on_checkin(
    tx: &mut PgConnection,
    actor: &Actor,
    parent: &Revision,
) -> AppResult<Option<CheckinBom>> {
    revisions::ensure_editable(parent, actor)?;
    let plan = plan_on(&mut *tx, actor, parent, true).await?;
    if !plan.structure {
        return Ok(None);
    }
    let chosen: Vec<&PlannedChild> = plan
        .children
        .iter()
        .filter(|c| c.status != ChildStatus::AlreadyInBom)
        .collect();
    let applied = apply_children(&mut *tx, actor, parent, &chosen, |c, lines| {
        lines == 1 && !plan.being_read && c.quantity_source == QuantitySource::CadInstances
    })
    .await?;
    let differs = chosen
        .iter()
        .filter(|c| {
            !plan.being_read
                && c.bom_lines > 1
                && c.status == ChildStatus::Differs
                && c.quantity_source == QuantitySource::CadInstances
        })
        .map(|c| c.item_number.clone())
        .collect();
    // children still in the CAD file: counted ones and those only excluded
    // from its BOM there (not "no longer in the CAD file")
    let mut referenced: Vec<Uuid> = plan.children.iter().map(|c| c.item_id).collect();
    referenced.extend(plan.excluded_items.iter().copied());
    let kept_not_in_cad = lines_not_in(&mut *tx, actor, parent.id, &referenced).await?;
    let result = CheckinBom {
        added: applied.added,
        updated: applied.updated,
        differs,
        being_read: plan.being_read,
        kept_not_in_cad,
        not_in_teamcraft: plan.not_in_teamcraft.into_iter().map(|u| u.name).collect(),
        refused: applied.refused,
    };
    if !result.added.is_empty() || !result.updated.is_empty() {
        audit::record_related(
            &mut *tx,
            Some(actor),
            "bom.from_references",
            "revision",
            Some(parent.id),
            None,
            format!(
                "Updated the BOM of {} from the CAD file at check-in: {} added, {} updated",
                revisions::label(parent),
                result.added.len(),
                result.updated.len()
            ),
            json!({
                "item_id": parent.item_id,
                "source": "checkin",
                "added": result.added.len(),
                "updated": result.updated.len(),
                "differs": result.differs.len(),
                "kept_not_in_cad": result.kept_not_in_cad.len(),
                "not_in_teamcraft": result.not_in_teamcraft.len(),
                "refused": result.refused.len(),
            }),
        )
        .await?;
    }
    Ok(Some(result))
}

/// How the BOM of a revision differs from its CAD files.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Differences {
    /// Lines with another counted quantity or a CAD quantity of 0.
    pub lines: usize,
    /// The model state the CAD quantities are those of, for a file with
    /// several.
    pub model_state: Option<String>,
}

/// The lines of the plan that differ from what the CAD files count (the lines
/// of one part count as one). A new
/// child is not a differing line, nor is an *assumed 1*.
fn differing_lines(plan: &Plan) -> usize {
    if plan.being_read {
        return 0;
    }
    plan.children
        .iter()
        .filter(|c| {
            c.status == ChildStatus::Differs && c.quantity_source == QuantitySource::CadInstances
        })
        .count()
        + plan.to_remove.len()
}

/// Model states remembered per content at most.
const REMEMBERED_STATES: usize = 1_000;

/// How the notice names the model state active at the last save; `None` for
/// a file with one state. Remembered: the content of a hash never changes.
async fn saved_state(st: &AppState, sha256: &str) -> AppResult<Option<String>> {
    static KNOWN: LazyLock<Mutex<HashMap<String, Option<String>>>> =
        LazyLock::new(Default::default);
    let known = || KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(said) = known().get(sha256) {
        return Ok(said.clone());
    }
    let path = st.vault.object_path(sha256)?;
    let states = tokio::task::spawn_blocking(move || crate::invplace::model_states(&path))
        .await
        .map_err(|e| AppError::Other(anyhow::anyhow!("reading the model states failed: {e}")))?;
    // a file that cannot be read just now is asked again
    let Ok(states) = states else {
        return Ok(None);
    };
    let said = states.map(|states| match states.active() {
        Some(name) => format!("model state \u{201c}{name}\u{201d}"),
        None => "the model state saved last".to_string(),
    });
    let mut known = known();
    if known.len() >= REMEMBERED_STATES {
        known.clear();
    }
    known.insert(sha256.to_string(), said.clone());
    Ok(said)
}

/// For the notice on the revision and BOM pages: `None` without a difference
/// (or without a structure file). Compares with the counts stored with the
/// references; no file is read unless something differs.
pub async fn differences(
    st: &AppState,
    actor: &Actor,
    revision_id: Uuid,
) -> AppResult<Option<Differences>> {
    let rev = revisions::get(&st.db, actor, RevisionId(revision_id)).await?;
    access::ensure_visible(actor, rev.project_id, access::not_found_revision())?;
    if !has_structure(&st.db, revision_id).await? {
        return Ok(None);
    }
    let (lines, assemblies) = {
        let mut conn = st.db.acquire().await?;
        let lines = differing_lines(&plan_on(&mut conn, actor, &rev, false).await?);
        if lines == 0 {
            return Ok(None);
        }
        let assemblies: Vec<String> = sqlx::query_scalar(
            "SELECT sha256 FROM files
             WHERE revision_id = $1 AND format = 'inventor-assembly'
             ORDER BY filename",
        )
        .bind(revision_id)
        .fetch_all(&mut *conn)
        .await?;
        (lines, assemblies)
    };
    let mut model_state = None;
    for sha256 in assemblies {
        model_state = saved_state(st, &sha256).await?;
        if model_state.is_some() {
            break;
        }
    }
    Ok(Some(Differences { lines, model_state }))
}

/// Number of matched, not yet used structure children (for the hint on the
/// revision page): children found in the CAD references with the status new.
pub fn new_children(plan: &Plan) -> usize {
    plan.children
        .iter()
        .filter(|c| c.status == ChildStatus::New)
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::references::{FileMatch, ReferencedName};

    fn m(item: u128, number: &str, filename: &str, same: bool) -> FileMatch {
        FileMatch {
            key: filename.to_lowercase(),
            item_id: Uuid::from_u128(item),
            item_number: number.into(),
            item_name: format!("{number} name"),
            revision_id: Uuid::from_u128(item + 1000),
            revision_code: "A".into(),
            revision_state: "in_work".into(),
            file_id: Uuid::from_u128(item + 2000),
            filename: filename.into(),
            same_revision: same,
            export_name: false,
        }
    }

    fn file(name: &str, kind: FormatKind, refs: Vec<(&str, Vec<FileMatch>)>) -> FileWithReferences {
        FileWithReferences {
            file_id: Uuid::from_u128(9),
            filename: name.into(),
            format_kind: Some(kind),
            references: refs
                .into_iter()
                .map(|(n, matches)| ReferencedName {
                    name: n.into(),
                    instances: None,
                    matches,
                })
                .collect(),
        }
    }

    #[test]
    fn dedupes_skips_self_and_lists_unmatched() {
        let asm = file(
            "A.SLDASM",
            FormatKind::Assembly,
            vec![
                ("bolt.sldprt", vec![m(1, "PRT-1", "bolt.sldprt", false)]),
                // the same item through a second name
                ("bolt2.sldprt", vec![m(1, "PRT-1", "bolt2.sldprt", false)]),
                // only the revision's own file
                ("own.sldprt", vec![m(2, "ASM-1", "own.sldprt", true)]),
                ("ghost.sldprt", vec![]),
                ("Ghost.SLDPRT", vec![]),
            ],
        );
        let c = collect(&[SourceFile {
            file: &asm,
            format: "solidworks-assembly",
            counts: None,
        }]);
        assert_eq!(c.children.len(), 1);
        assert_eq!(c.children[0].item_number, "PRT-1");
        assert_eq!(c.children[0].quantity, 1.0);
        assert_eq!(c.children[0].source, QuantitySource::Assumed);
        assert_eq!(c.unmatched.len(), 1, "unmatched names once, any case");
        assert_eq!(c.unmatched[0].name, "ghost.sldprt");
        assert!(line_note(&c.children[0]).contains("check it"));
    }

    #[test]
    fn quantities_come_from_the_instance_counts() {
        let asm = file(
            "A.SLDASM",
            FormatKind::Assembly,
            vec![
                ("bolt.sldprt", vec![m(1, "PRT-1", "bolt.sldprt", false)]),
                ("glue.sldprt", vec![m(3, "PRT-3", "glue.sldprt", false)]),
                ("nut.sldprt", vec![m(4, "PRT-4", "nut.sldprt", false)]),
            ],
        );
        let counts: HashMap<String, u32> = [
            ("bolt.sldprt".to_string(), 4),
            ("glue.sldprt".to_string(), 0),
        ]
        .into();
        let c = collect(&[SourceFile {
            file: &asm,
            format: "solidworks-assembly",
            counts: Some(&counts),
        }]);
        let numbers: Vec<_> = c.children.iter().map(|c| c.item_number.as_str()).collect();
        assert_eq!(numbers, ["PRT-1", "PRT-4"]);
        assert_eq!(c.children[0].quantity, 4.0);
        assert_eq!(c.children[0].source, QuantitySource::CadInstances);
        assert_eq!(
            line_note(&c.children[0]),
            "From the CAD references (4 instances)"
        );
        assert_eq!(c.children[1].source, QuantitySource::Assumed);
        assert_eq!(c.excluded, ["glue.sldprt"]);
        // still in the assembly, only excluded from its BOM: never "no
        // longer in the CAD file" at check-in
        assert_eq!(c.excluded_items, [Uuid::from_u128(3)]);
    }

    #[test]
    fn excluded_components_of_the_own_revision_are_no_items() {
        let asm = file(
            "A.iam",
            FormatKind::Assembly,
            vec![
                ("own.ipt", vec![m(2, "ASM-1", "own.ipt", true)]),
                ("ghost.ipt", vec![]),
            ],
        );
        let counts: HashMap<String, u32> =
            [("own.ipt".to_string(), 0), ("ghost.ipt".to_string(), 0)].into();
        let c = collect(&[SourceFile {
            file: &asm,
            format: "inventor-assembly",
            counts: Some(&counts),
        }]);
        assert_eq!(c.excluded, ["own.ipt", "ghost.ipt"]);
        assert!(c.excluded_items.is_empty());
        assert!(c.children.is_empty() && c.unmatched.is_empty());
    }

    #[test]
    fn the_structure_rule_needs_counts_for_models_and_step() {
        assert!(structure_rule(
            Some(FormatKind::Assembly),
            "inventor-assembly",
            false
        ));
        assert!(!structure_rule(Some(FormatKind::Model), "nx-part", false));
        assert!(structure_rule(Some(FormatKind::Model), "nx-part", true));
        assert!(structure_rule(
            Some(FormatKind::Model),
            "solidcraft-design",
            true
        ));
        assert!(!structure_rule(Some(FormatKind::Model), "creo-part", true));
        assert!(!structure_rule(Some(FormatKind::Exchange), "step", false));
        assert!(structure_rule(Some(FormatKind::Exchange), "step", true));
        assert!(!structure_rule(
            Some(FormatKind::Drawing),
            "inventor-drawing",
            true
        ));
        assert!(!structure_rule(None, "", true));
    }

    #[test]
    fn drawings_and_parts_do_not_count_and_nx_needs_instances() {
        let refs = || vec![("bolt.prt", vec![m(1, "PRT-1", "bolt.prt", false)])];
        let drawing = file("D.SLDDRW", FormatKind::Drawing, refs());
        let part = file("P.SLDPRT", FormatKind::Part, refs());
        let nx = file("N.prt", FormatKind::Model, refs());
        let sources = |nx_counts| {
            vec![
                SourceFile {
                    file: &drawing,
                    format: "solidworks-drawing",
                    counts: None,
                },
                SourceFile {
                    file: &part,
                    format: "solidworks-part",
                    counts: None,
                },
                SourceFile {
                    file: &nx,
                    format: "nx-part",
                    counts: nx_counts,
                },
            ]
        };
        assert!(collect(&sources(None)).children.is_empty());
        let empty = HashMap::new();
        assert!(collect(&sources(Some(&empty))).children.is_empty());
        let counts: HashMap<String, u32> = [("bolt.prt".to_string(), 6)].into();
        let c = collect(&sources(Some(&counts)));
        assert_eq!(c.children.len(), 1);
        assert_eq!(c.children[0].quantity, 6.0);
    }

    #[test]
    fn step_files_count_only_with_external_occurrences() {
        let step = file(
            "pump.stp",
            FormatKind::Exchange,
            vec![("bolt.stp", vec![m(1, "PRT-1", "bolt.stp", false)])],
        );
        let source = |counts| SourceFile {
            file: &step,
            format: "step",
            counts,
        };
        // a STEP file that only names other files is no structure
        assert!(collect(&[source(None)]).children.is_empty());
        let counts: HashMap<String, u32> = [("bolt.stp".to_string(), 4)].into();
        let c = collect(&[source(Some(&counts))]);
        assert_eq!(c.children.len(), 1);
        assert_eq!(c.children[0].quantity, 4.0);
        assert_eq!(c.children[0].source, QuantitySource::CadInstances);
    }

    #[test]
    fn solidcraft_designs_count_only_with_placements() {
        let design = file(
            "frame.sc",
            FormatKind::Model,
            vec![("wheel.sc", vec![m(1, "PRT-1", "wheel.sc", false)])],
        );
        let source = |counts| SourceFile {
            file: &design,
            format: "solidcraft-design",
            counts,
        };
        assert!(collect(&[source(None)]).children.is_empty());
        let counts: HashMap<String, u32> = [("wheel.sc".to_string(), 2)].into();
        let c = collect(&[source(Some(&counts))]);
        assert_eq!(c.children.len(), 1);
        assert_eq!(c.children[0].quantity, 2.0);
    }

    #[test]
    fn stored_counts_come_from_the_references() {
        let mut asm = file(
            "A.iam",
            FormatKind::Assembly,
            vec![
                ("Bolt.ipt", vec![m(1, "PRT-1", "Bolt.ipt", false)]),
                ("glue.ipt", vec![]),
            ],
        );
        assert_eq!(stored_counts(&asm), None, "no counts stored: none known");
        asm.references[0].instances = Some(4);
        asm.references[1].instances = Some(0);
        let counts = stored_counts(&asm).unwrap();
        assert_eq!(counts.get("bolt.ipt"), Some(&4));
        assert_eq!(counts.get("glue.ipt"), Some(&0));
    }

    #[test]
    fn lines_the_cad_files_count_as_nothing() {
        let line = |item: u128, notes: &str| LineRow {
            id: Uuid::from_u128(item + 100),
            find_number: 10,
            item_id: Uuid::from_u128(item),
            item_number: format!("PRT-{item}"),
            item_name: String::new(),
            quantity: 3.0,
            notes: notes.to_string(),
        };
        let lines = vec![
            // still referenced
            line(1, "From the CAD references (3 instances)"),
            // excluded in the CAD file, added by hand
            line(2, ""),
            // made from the CAD file and gone from it
            line(3, "From the CAD references (3 instances)"),
            line(4, ASSUMED_NOTE),
            // added by hand, no CAD file: screws, glue
            line(5, "M4 screws"),
        ];
        let referenced: HashSet<Uuid> = [Uuid::from_u128(1)].into();
        let excluded = [Uuid::from_u128(2)];
        // with a reference that leads nowhere, a note alone is not enough
        let found = obsolete_lines(lines.clone(), &referenced, &excluded, false);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].item_number, "PRT-2");
        let found = obsolete_lines(lines, &referenced, &excluded, true);
        let numbers: Vec<&str> = found.iter().map(|l| l.item_number.as_str()).collect();
        assert_eq!(numbers, ["PRT-2", "PRT-3", "PRT-4"]);
        assert_eq!(found[0].bom_quantity_text, "3");
    }

    fn line(id: u128, quantity: f64, notes: &str) -> LineRow {
        LineRow {
            id: Uuid::from_u128(id),
            find_number: 10,
            item_id: Uuid::from_u128(1),
            item_number: "PRT-1".into(),
            item_name: String::new(),
            quantity,
            notes: notes.to_string(),
        }
    }

    #[test]
    fn the_line_from_the_cad_file_is_the_measure_of_a_part() {
        let cad = "From the CAD references (3 instances)";
        let id = |n: u128| Some(Uuid::from_u128(n));
        let check = |lines: &[LineRow], count: f64| {
            let c = compare_lines(lines, count);
            (c.quantity, c.matches, c.change)
        };
        // a line by hand beside it does not matter
        let both = [line(1, 4.0, cad), line(2, 2.0, "spares")];
        assert_eq!(check(&both, 4.0), (4.0, true, id(1)));
        let both = [line(1, 5.0, cad), line(2, 2.0, "spares")];
        assert_eq!(check(&both, 4.0), (5.0, false, id(1)));
        // no such line, or two: the sum, and nothing to change
        let by_hand = [line(1, 1.0, ""), line(2, 3.0, "")];
        assert_eq!(check(&by_hand, 4.0), (4.0, true, None));
        assert_eq!(check(&by_hand, 5.0), (4.0, false, None));
        let twice = [line(1, 3.0, cad), line(2, 2.0, ASSUMED_NOTE)];
        assert_eq!(check(&twice, 7.0), (5.0, false, None));
        // one line: as before, whoever made it
        assert_eq!(check(&[line(1, 3.0, "")], 7.0), (3.0, false, id(1)));
        assert_ne!(line_state(3.0, 10, cad), line_state(3.0, 20, cad));
        assert_ne!(line_state(3.0, 10, cad), line_state(2.0, 10, cad));
    }

    #[test]
    fn only_a_part_no_state_places_is_called_unused() {
        use crate::invplace::{FileUse, FileUses};
        let uses = |placed, states, complete| {
            Some(FileUses {
                saved: Some("[Primary]".into()),
                several: true,
                complete,
                files: [("bolt.ipt".to_string(), FileUse { placed, states })].into(),
            })
        };
        let bolt: HashSet<String> = ["bolt.ipt".to_string()].into();
        let note = |read: Option<FileUses>| model_states_note(&[read], &bolt);
        assert_eq!(
            note(uses(true, 2, true)),
            "0 in [Primary], used in 2 other model states"
        );
        assert_eq!(
            note(uses(false, 0, true)),
            "not placed directly in this assembly in any model state"
        );
        assert_eq!(note(uses(true, 0, true)), "suppressed in every model state");
        assert!(note(uses(false, 0, false)).starts_with("may be used"));
        assert!(note(None).starts_with("may be used"));
    }

    #[test]
    fn a_structure_file_without_references_was_not_read() {
        let row = |id: u128, format: &str, size_bytes: i64| FileRow {
            id: Uuid::from_u128(id),
            format: format.into(),
            size_bytes,
            sha256: String::new(),
            scanned: true,
        };
        // the helper `file` has the id 9
        let read = [file(
            "A.iam",
            FormatKind::Assembly,
            vec![("bolt.ipt", vec![])],
        )];
        let parts = [row(9, "inventor-assembly", 10), row(1, "inventor-part", 10)];
        assert!(!unread_structure(&parts, &read));
        // a second assembly of which the scan stored nothing
        let second = [
            row(9, "inventor-assembly", 10),
            row(2, "inventor-assembly", 10),
        ];
        assert!(unread_structure(&second, &read));
        let long = i64::try_from(crate::cadrefs::MAX_SCAN).unwrap_or(i64::MAX) + 1;
        assert!(unread_structure(&[row(9, "step", long)], &read));
        assert!(!unread_structure(&[row(9, "step", 10)], &read));
    }

    #[test]
    fn no_line_counts_nothing_unless_every_count_is_known() {
        let asm = file(
            "A.iam",
            FormatKind::Assembly,
            vec![("bolt.ipt", vec![]), ("nut.ipt", vec![])],
        );
        let complete = |file, counts: Option<&HashMap<String, u32>>| {
            all_counted(&[SourceFile {
                file,
                format: "inventor-assembly",
                counts,
            }])
        };
        let all: HashMap<String, u32> =
            [("bolt.ipt".to_string(), 2), ("nut.ipt".to_string(), 0)].into();
        assert!(complete(&asm, Some(&all)));
        // the table was not read to its end: one count is missing
        let some: HashMap<String, u32> = [("bolt.ipt".to_string(), 2)].into();
        assert!(!complete(&asm, Some(&some)));
        assert!(!complete(&asm, None));
    }

    #[test]
    fn the_checkin_summary_says_what_changed() {
        assert_eq!(CheckinBom::default().summary(), None);
        let bom = CheckinBom {
            added: vec![
                "PRT-1".into(),
                "PRT-2".into(),
                "PRT-3".into(),
                "PRT-4".into(),
            ],
            updated: vec!["PRT-5".into()],
            differs: Vec::new(),
            being_read: false,
            kept_not_in_cad: vec!["PRT-000012".into()],
            not_in_teamcraft: vec!["Lager.ipt".into()],
            refused: Vec::new(),
        };
        assert_eq!(
            bom.summary().unwrap(),
            "BOM: 4 lines added, 1 quantity changed · not in TeamCraft: Lager.ipt · \
             no longer in the CAD file: PRT-000012 (kept)"
        );
        // nothing changed: no line, even with something to report
        let only_report = CheckinBom {
            not_in_teamcraft: vec!["Lager.ipt".into()],
            kept_not_in_cad: vec!["PRT-000012".into()],
            ..CheckinBom::default()
        };
        assert_eq!(only_report.summary(), None);
        let differs = CheckinBom {
            differs: vec!["PRT-6".into()],
            ..CheckinBom::default()
        };
        assert_eq!(
            differs.summary().unwrap(),
            "BOM unchanged · several lines differ from the CAD file: PRT-6 (left as they are)"
        );
        let waiting = CheckinBom {
            being_read: true,
            ..CheckinBom::default()
        };
        assert_eq!(
            waiting.summary().unwrap(),
            "BOM unchanged · quantities not compared: CAD files are still being read"
        );
        let refused = CheckinBom {
            refused: vec![Refused {
                child: "ASM-1".into(),
                reason: "circular".into(),
            }],
            ..CheckinBom::default()
        };
        assert_eq!(
            refused.summary().unwrap(),
            "BOM unchanged · refused (circular): ASM-1"
        );
    }

    #[test]
    fn status_compares_with_the_bom() {
        assert_eq!(status_of(None, false), ChildStatus::New);
        assert_eq!(status_of(None, true), ChildStatus::Circular);
        assert_eq!(
            status_of(Some(compare_lines(&[line(1, 2.0, "")], 2.0)), false),
            ChildStatus::AlreadyInBom
        );
        assert_eq!(
            status_of(Some(compare_lines(&[line(1, 2.0, "")], 4.0)), false),
            ChildStatus::Differs
        );
        // an existing line is never "circular"
        assert_eq!(
            status_of(Some(compare_lines(&[line(1, 2.0, "")], 2.0)), true),
            ChildStatus::AlreadyInBom
        );
    }
}
