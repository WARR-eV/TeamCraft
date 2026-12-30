//! 3D previews of NX, SOLIDWORKS, Inventor and Creo assemblies and CATIA
//! products.
//!
//! An assembly's preview is put together from the previews of its
//! component files, with the placements the assembly stores: NX in its
//! structure stream (`nxasm`), SOLIDWORKS in its component tree
//! (`swpart::placements`, sub-assemblies already resolved there), Inventor
//! in `UFRxDoc` and `AmRxSegment` (`invplace`, sub-assemblies are files of
//! their own; a parent may re-pose children of a flexible
//! sub-assembly, `invplace::Override`, and its design view says what is
//! hidden in it and which of its design views it shows,
//! `invplace::ViewRules`), CATIA in the object stream of the
//! product (`catprod`, sub-products are files of their own), Creo in the
//! assembly's `NeuAsmSld` section (`mesh::creo::asm`, sub-assemblies are
//! files of their own).
//!
//! 1. The components are found **by file name** (`NAME.prt` for NX, the
//!    file name of the stored path for SOLIDWORKS and Inventor, `name.prt`
//!    or `name.asm` for Creo, whose files are stored without their
//!    iteration suffix), the way file
//!    references are matched (`references::files_of_revision`): a file of
//!    the assembly's own revision first, otherwise the latest revision of
//!    another item the viewer may see (one in the CAD archive only where
//!    `references::stands_for_name` says so). A CATIA product names no files: a
//!    component is the document whose `CATProdCont` UUID it refers to
//!    (among the CATIA files of the product's revision and those found by
//!    name), otherwise `<part number>.CATPart` or `.CATProduct` by name.
//!    Components that are not in TeamCraft are left out.
//! 2. A component that is an assembly itself is resolved the same way,
//!    its placements composed with the parent's (depth and cycles bounded).
//! 3. Every part is converted like any other part (isolated preview
//!    process, cache per content; as many at a time as the preview queue
//!    runs), then every instance is placed straight into the assembly mesh.
//!    The composition runs through `Previews::render`: once, however many
//!    viewers and thumbnails ask for the assembly at the same time.
//!
//! The viewer gets every part once with its placements
//! ([`Instanced`], `?instances=1`), older clients one mesh with every
//! occurrence written out. When the parts do not fit (`Limits`), the
//! smallest are placed first, so that one huge scan does not push out many
//! small parts. The mesh says how many parts are left out ([`LeftOut`]).
//!
//! The result depends on which component versions were found, so it is
//! cached under a key built from the content hashes of everything used
//! (`Previews::assembly_path`): a new version of a component gives a new
//! preview, an unchanged assembly is built once.
//!
//! # Invariants
//!
//! * **Permission:** only files the viewer may see are used (the same
//!   project-group filter as file references); nothing is written to the
//!   database.
//! * **Bounds:** at most [`MAX_DEPTH`] levels, [`MAX_PLACED`] placed parts,
//!   [`MAX_WORK`], [`MAX_KEPT`] and the triangle `Limits`; what is cut is counted as
//!   left out; an assembly that contains itself
//!   is not entered again.

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    io::Read,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, LazyLock, Mutex,
    },
    time::{Duration, Instant},
};

use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    auth::Actor,
    error::{AppError, AppResult},
    invplace::{self, Overrides, ViewRules},
    invstates::{self, ModelStates, PartStates},
    isolated::{self, Failure, Job},
    mesh::{
        part_key as mesh_key, BoardPlacements, Instance, Instanced, LeftOut, Mesh, PartKey,
        MAX_DRAWN_TRIANGLES, MAX_TRIANGLES,
    },
    nxasm::{self, Kind},
    preview::{PreviewFormat, MAX_PARALLEL},
    services::{access, references},
    AppState,
};

/// Nesting levels of sub-assemblies followed at most.
pub const MAX_DEPTH: usize = 8;
/// Placed parts at most.
pub const MAX_PLACED: usize = 50_000;
/// Work one preview's plan does at most: one unit per component visited, a
/// few more per sub-assembly walked into, a hundred per file read, and the
/// records looked at for each design view and model state of an assembly. A
/// file is read once, however many of its states are shown. The largest
/// assembly measured needs less than a twentieth of it.
pub const MAX_WORK: usize = 1_000_000;
/// Records of the files read that one plan keeps at most: their occurrences,
/// placements, overrides, design views and model states, and the component
/// lists made from them. The largest record, a component with what its
/// occurrence carries, takes about 300 bytes besides its strings; a string
/// counts one record more per 256 bytes, so two short ones add at most 512.
/// A record is therefore under 1 KiB and a plan keeps at most about 200 MB.
/// The largest assembly measured keeps under 3 000 records. At most
/// `preview::MAX_PLANS` plans run at a time.
pub const MAX_KEPT: usize = 200_000;
/// Longest time one plan takes, checked between its steps (what a plan reads
/// is bounded, but slow for many large files).
const PLAN_TIME_LIMIT: Duration = Duration::from_secs(60);
const FRAME_COST: usize = 10;
const READ_COST: usize = 100;
/// What is left of [`MAX_WORK`].
struct Work(usize);

impl Work {
    /// Takes `n` units; `false`, and nothing is taken, when there are not
    /// that many: what is smaller can still be done.
    fn take(&mut self, n: usize) -> bool {
        match self.0.checked_sub(n) {
            Some(left) => {
                self.0 = left;
                true
            }
            None => false,
        }
    }

    /// Cuts `components` to what can still be visited; how many were cut.
    fn visit<T>(&mut self, components: &mut Vec<T>) -> usize {
        let cut = components.len().saturating_sub(self.0);
        components.truncate(components.len() - cut);
        self.0 -= components.len();
        cut
    }
}

/// A component file found in the vault.
#[derive(Clone, Debug, sqlx::FromRow)]
struct Found {
    key: String,
    sha256: String,
    format: String,
    revision_id: Uuid,
}

/// The CAD system of an assembly: how its components are named and which
/// files may be components.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Family {
    Nx,
    SolidWorks,
    Inventor,
    Catia,
    Creo,
}

impl Family {
    fn of(format: &str) -> Option<Family> {
        match format {
            "nx-part" => Some(Family::Nx),
            "solidworks-assembly" => Some(Family::SolidWorks),
            "inventor-assembly" => Some(Family::Inventor),
            "catia-product" => Some(Family::Catia),
            "creo-assembly" => Some(Family::Creo),
            _ => None,
        }
    }

    /// The lower-case file name of a component (CATIA: the UUID of its
    /// document, else its part number).
    fn key(self, component: &nxasm::Component) -> String {
        let name = &component.name;
        match self {
            Family::Nx => format!("{}.prt", name.to_lowercase()),
            Family::SolidWorks | Family::Inventor | Family::Creo => name.to_lowercase(),
            Family::Catia => component
                .document
                .clone()
                .unwrap_or_else(|| name.to_lowercase()),
        }
    }

    fn accepts(self, format: &str) -> bool {
        match self {
            Family::Nx => format == "nx-part",
            Family::SolidWorks => matches!(format, "solidworks-part" | "solidworks-assembly"),
            Family::Inventor => matches!(format, "inventor-part" | "inventor-assembly"),
            Family::Catia => matches!(format, "catia-part" | "catia-product"),
            Family::Creo => matches!(format, "creo-part" | "creo-assembly"),
        }
    }

    /// The preview format of the parts.
    fn part_format(self) -> PreviewFormat {
        match self {
            Family::Nx => PreviewFormat::NxPart,
            Family::SolidWorks => PreviewFormat::SwPart,
            Family::Inventor => PreviewFormat::InvPart,
            Family::Catia => PreviewFormat::CatiaPart,
            Family::Creo => PreviewFormat::CreoPart,
        }
    }
}

/// Entries of [`other_state`] at most; its total counts them all.
pub const MAX_LISTED: usize = 100;

/// What a plan notes to name the components it may show in another model
/// state ([`other_state`]).
#[derive(Debug, Default)]
struct Listed {
    /// Component files drawn or noted: (revision of the file, name as the
    /// assembly gives it).
    sources: Vec<(Uuid, String)>,
    index: HashMap<(Uuid, String), u32>,
    /// For every entry of [`Plan::parts`]: its source, and whether it is
    /// counted in [`Plan::other_state`].
    of_part: Vec<(Option<u32>, bool)>,
    /// The source of every sub-assembly counted in [`Plan::empty_unsure`].
    empty: Vec<Option<u32>>,
}

impl Listed {
    /// The number of the source `key` of `revision`; `None` when the plan
    /// may keep no more, so that the component is counted but not named.
    fn source(&mut self, revision: Uuid, key: String, name: &str, kept: &mut Work) -> Option<u32> {
        let key = (revision, key);
        if let Some(at) = self.index.get(&key) {
            return Some(*at);
        }
        if !kept.take(1 + (key.1.len() + name.len()) / 256) {
            return None;
        }
        let at = u32::try_from(self.sources.len()).ok()?;
        self.sources.push((revision, name.to_string()));
        self.index.insert(key, at);
        Some(at)
    }

    fn flagged(&self, part: usize) -> bool {
        self.of_part.get(part).is_some_and(|(_, flagged)| *flagged)
    }
}

/// The parts of an assembly with their placements in the assembly.
#[derive(Debug)]
pub struct Plan {
    /// (mesh key, placement in the top assembly): the content hash of the
    /// part file, followed by `@<storage>` for the shape of another model
    /// state (`invstates::part_states`).
    pub parts: Vec<(String, nxasm::Component)>,
    /// Occurrences whose shape in the chosen model state cannot be read;
    /// they are drawn in the shape last saved.
    pub other_state: usize,
    /// Sub-assemblies that are empty in what is shown of them, while that may
    /// not be the model state wanted: nothing of theirs is left to count in
    /// `other_state`.
    pub empty_unsure: usize,
    /// Components not placed or not looked into because of [`MAX_PLACED`] or
    /// [`MAX_WORK`] or [`MAX_KEPT`].
    pub over_limit: usize,
    /// Hex key of everything used (for the cache).
    pub key: String,
    /// The preview format of the parts.
    pub part_format: PreviewFormat,
    listed: Listed,
}

/// Finds the component files by their lower-case file names.
async fn resolve(
    pool: &PgPool,
    actor: &Actor,
    revision_id: Uuid,
    keys: &[String],
) -> AppResult<HashMap<String, Found>> {
    let keys: Vec<String> = keys
        .iter()
        .cloned()
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let rows = sqlx::query_as::<_, Found>(sql!(
        "SELECT lower(f.filename) AS key, f.sha256, COALESCE(f.format, '') AS format,
                f.revision_id
         FROM files f
         JOIN revisions r ON r.id = f.revision_id
         JOIN items i ON i.id = r.item_id
         WHERE lower(f.filename) = ANY($1)
           AND (r.id = $2 OR (r.item_id <> (SELECT item_id FROM revisions WHERE id = $2)
                AND r.seq = (SELECT MAX(x.seq) FROM revisions x WHERE x.item_id = r.item_id)
                AND {}))
           AND {}
         ORDER BY (r.id = $2) DESC, i.archived_at IS NOT NULL, i.number, f.filename",
        references::stands_for_name("i", "$2"),
        access::item_visible("i", 3)
    ))
    .bind(&keys)
    .bind(revision_id)
    .bind(&actor.hidden_projects)
    .fetch_all(pool)
    .await?;
    let mut out = HashMap::new();
    for row in rows {
        // the first match wins: own revision, then the lowest item number
        out.entry(row.key.clone()).or_insert(row);
    }
    Ok(out)
}

/// CATIA files of a product's own revision whose documents are compared.
const MAX_OWN_CATIA: i64 = 2_000;

/// Finds the documents of a CATIA product's components, keyed like
/// [`Family::key`]: by the UUID of their `CATProdCont` among the CATIA
/// files of the product's revision and the files found by name, otherwise
/// `<part number>.CATPart` / `.CATProduct` by name. Copies of a document
/// keep its UUID: a file of the product's own revision wins.
async fn resolve_catia(
    st: &AppState,
    actor: &Actor,
    revision_id: Uuid,
    components: &[nxasm::Component],
    stop: &Stop,
) -> AppResult<HashMap<String, Found>> {
    let names = |c: &nxasm::Component| {
        let n = c.name.to_lowercase();
        [format!("{n}.catpart"), format!("{n}.catproduct")]
    };
    let keys: Vec<String> = components.iter().flat_map(names).collect();
    let by_name = resolve(&st.db, actor, revision_id, &keys).await?;
    let mut candidates = sqlx::query_as::<_, Found>(sql!(
        "SELECT lower(f.filename) AS key, f.sha256, COALESCE(f.format, '') AS format,
                f.revision_id
         FROM files f
         JOIN revisions r ON r.id = f.revision_id
         JOIN items i ON i.id = r.item_id
         WHERE f.revision_id = $1 AND f.format IN ('catia-part', 'catia-product')
           AND {}
         ORDER BY f.filename
         LIMIT {MAX_OWN_CATIA}",
        access::item_visible("i", 2)
    ))
    .bind(revision_id)
    .bind(&actor.hidden_projects)
    .fetch_all(&st.db)
    .await?;
    candidates.extend(by_name.values().cloned());
    // the documents, read off the first bytes of every candidate
    let mut documents: HashMap<String, Found> = HashMap::new();
    let mut read: HashSet<String> = HashSet::new();
    for file in candidates {
        stop.check()?;
        if !read.insert(file.sha256.clone()) {
            continue;
        }
        let path = st.vault.object_path(&file.sha256)?;
        let document = isolated::read_file::<Option<String>>(Job::CatiaDocument, &path).await;
        if let Some(Some(document)) = from_reader(document, "product")? {
            documents.entry(document).or_insert(file);
        }
    }
    let mut out = HashMap::new();
    for c in components {
        let key = Family::Catia.key(c);
        let by_document = c.document.as_ref().and_then(|d| documents.get(d));
        let [part, product] = names(c);
        if let Some(file) = by_document
            .or_else(|| by_name.get(&part))
            .or_else(|| by_name.get(&product))
        {
            out.insert(key, file.clone());
        }
    }
    Ok(out)
}

/// Largest component tree read from a SOLIDWORKS assembly.
const MAX_TREE: u64 = 64 * 1024 * 1024;

/// What the file of a blob is (read with seeks, in the `parse-file` child of
/// [`crate::isolated`]), for every format but Inventor assemblies
/// ([`read_file`]). A SOLIDWORKS or Inventor part has no components; a
/// SOLIDWORKS assembly lists its parts, sub-assemblies resolved.
async fn kind_in_view(st: &AppState, sha256: &str, format: &str) -> AppResult<(Kind, bool)> {
    let path = st.vault.object_path(sha256)?;
    if matches!(
        format,
        "solidworks-part" | "inventor-part" | "catia-part" | "creo-part"
    ) {
        return Ok((Kind::Part(Vec::new()), true));
    }
    let job = Job::ComponentKind {
        format: format.to_string(),
    };
    let kind = from_reader(isolated::read_file::<Kind>(job, &path).await, "assembly")?;
    Ok((kind.unwrap_or(Kind::Other), true))
}

/// The answer of the parser child: `None` for a file that cannot be read, an
/// error when the server could not run the reader at all.
pub(crate) fn from_reader<T>(answer: Result<T, Failure>, what: &str) -> AppResult<Option<T>> {
    match answer {
        Ok(value) => Ok(Some(value)),
        Err(Failure::Unreadable(_)) => Ok(None),
        Err(Failure::Unavailable(e)) => Err(AppError::Other(anyhow::anyhow!(
            "reading the {what} failed: {e}"
        ))),
    }
}

/// The work of the [`Job::ComponentKind`] job.
pub(crate) fn component_kind(path: &std::path::Path, format: &str) -> std::io::Result<Kind> {
    match format {
        "solidworks-assembly" => solidworks_assembly(path),
        "catia-product" => crate::catprod::kind_of(path),
        "creo-assembly" => crate::mesh::creo::asm::kind_of(path),
        _ => nxasm::kind_of(path),
    }
}

fn solidworks_assembly(path: &std::path::Path) -> std::io::Result<Kind> {
    let file = std::io::BufReader::new(std::fs::File::open(path)?);
    let Some(mut sw) = crate::swpart::SwContainer::open(file)? else {
        return Ok(Kind::Other);
    };
    Ok(
        match sw
            .read(crate::swpart::COMPONENT_TREE_SECTION, MAX_TREE)?
            .and_then(|xml| crate::swpart::placements(&xml))
        {
            Some(parts) if !parts.is_empty() => Kind::Assembly(parts),
            _ => Kind::Other,
        },
    )
}

/// A component file of a plan as one design view and model state show it.
enum FileRead {
    /// `own`: a part, which may hold components besides its own bodies.
    /// `exact`: the model state asked for is what is shown.
    Shown {
        own: bool,
        components: Arc<Vec<nxasm::Component>>,
        exact: bool,
    },
    /// Not a file with a known shape.
    Unknown,
    /// Not read, or not all of it: nothing of the file may be placed.
    TooLarge,
}

/// An Inventor assembly file of a plan, read once.
enum Opened {
    Read(Box<invplace::Stored>),
    Unknown,
    TooLarge,
}

/// The size of a component list, in records.
fn weigh(kind: &Kind) -> usize {
    let (Kind::Part(components) | Kind::Assembly(components)) = kind else {
        return 0;
    };
    components
        .iter()
        .map(|c| {
            1 + c.name.len() / 256
                + c.occurrence.as_ref().map_or(0, |o| {
                    o.state.len() / 256 + o.overrides.len() + o.rules.weight()
                })
        })
        .sum()
}

fn shown(kind: Kind, exact: bool) -> FileRead {
    let (own, components) = match kind {
        Kind::Part(components) => (true, components),
        Kind::Assembly(components) => (false, components),
        _ => return FileRead::Unknown,
    };
    FileRead::Shown {
        own,
        components: Arc::new(components),
        exact,
    }
}

/// Reads a component file within the work left. An Inventor assembly is read
/// once for a plan (`opened`), whatever design views and model states of it
/// are shown.
#[allow(clippy::too_many_arguments)]
async fn read_file(
    st: &AppState,
    opened: &mut HashMap<String, Opened>,
    work: &mut Work,
    kept: &mut Work,
    sha256: &str,
    format: &str,
    view: Option<&str>,
    state: Option<&str>,
) -> AppResult<FileRead> {
    if format != "inventor-assembly" {
        // a part file of these formats is not read for its components
        let is_part = matches!(
            format,
            "inventor-part" | "solidworks-part" | "catia-part" | "creo-part"
        );
        if !is_part && !work.take(READ_COST) {
            return Ok(FileRead::TooLarge);
        }
        let (kind, exact) = kind_in_view(st, sha256, format).await?;
        // what was read is kept until the plan is done
        if !kept.take(weigh(&kind)) {
            return Ok(FileRead::TooLarge);
        }
        return Ok(shown(kind, exact));
    }
    if !opened.contains_key(sha256) {
        if !work.take(READ_COST) {
            return Ok(FileRead::TooLarge);
        }
        let path = st.vault.object_path(sha256)?;
        let read =
            isolated::read_file::<Option<invplace::Stored>>(Job::InventorAssembly, &path).await;
        let read = match from_reader(read, "assembly")?.flatten() {
            Some(file) if file.too_large() || !kept.take(file.weight()) => Opened::TooLarge,
            Some(file) => Opened::Read(Box::new(file)),
            _ => Opened::Unknown,
        };
        opened.insert(sha256.to_string(), read);
    }
    Ok(match opened.get(sha256) {
        Some(Opened::Read(file)) => {
            if work.take(FRAME_COST + file.cost(view)) {
                let (kind, exact) = file.kind(view, state);
                if kept.take(weigh(&kind)) {
                    shown(kind, exact)
                } else {
                    FileRead::TooLarge
                }
            } else {
                FileRead::TooLarge
            }
        }
        Some(Opened::TooLarge) => FileRead::TooLarge,
        _ => FileRead::Unknown,
    })
}

/// Longest design view name accepted from a request (UTF-8 bytes).
pub const MAX_VIEW_NAME: usize = 512;

/// The design views of the Inventor assembly `sha256` (see
/// `invplace::design_views`); `None` for other files and assemblies whose
/// views are not read.
pub async fn design_views(
    st: &AppState,
    sha256: &str,
    format: &str,
) -> AppResult<Option<crate::invplace::DesignViews>> {
    if format != "inventor-assembly" {
        return Ok(None);
    }
    let path = st.vault.object_path(sha256)?;
    let views =
        isolated::read_file::<Option<crate::invplace::DesignViews>>(Job::DesignViews, &path).await;
    Ok(from_reader(views, "design views")?.flatten())
}

/// The design view `view` asked for, checked against the file: `None` for
/// no view and for the one shown without a choice
/// (`DesignViews::default_view`, the default preview), the name for
/// another view the file has. Any other name is refused, so a request
/// cannot make the server compose (and cache) previews of views that do
/// not exist.
async fn checked_view(
    st: &AppState,
    sha256: &str,
    format: &str,
    view: Option<&str>,
) -> AppResult<Option<String>> {
    let Some(view) = view else {
        return Ok(None);
    };
    if view.is_empty() || view.len() > MAX_VIEW_NAME {
        return Err(AppError::BadRequest("Invalid design view name.".into()));
    }
    if format != "inventor-assembly" {
        return Err(AppError::BadRequest(
            "Design views are read from Inventor assemblies only.".into(),
        ));
    }
    let Some(views) = design_views(st, sha256, format).await? else {
        return Err(AppError::BadRequest(
            "This assembly stores no design views TeamCraft can read.".into(),
        ));
    };
    if views.get(view).is_none() {
        return Err(AppError::BadRequest(format!(
            "The assembly has no design view named \u{201c}{view}\u{201d}."
        )));
    }
    Ok((view != views.default_view()).then(|| view.to_string()))
}

/// The model states of the Inventor assembly `sha256` (see `invstates`);
/// `None` for other files and files with one state.
pub async fn model_states(
    st: &AppState,
    sha256: &str,
    format: &str,
) -> AppResult<Option<ModelStates>> {
    if format != "inventor-assembly" {
        return Ok(None);
    }
    let path = st.vault.object_path(sha256)?;
    let states = isolated::read_file::<Option<ModelStates>>(Job::ModelStates, &path).await;
    Ok(from_reader(states, "model states")?.flatten())
}

/// The model state asked for, checked like [`checked_view`]: `None` for no
/// state and for the one active at the last save.
async fn checked_state(
    st: &AppState,
    sha256: &str,
    format: &str,
    state: Option<&str>,
) -> AppResult<Option<String>> {
    let Some(state) = state else {
        return Ok(None);
    };
    if state.is_empty() || state.len() > MAX_VIEW_NAME {
        return Err(AppError::BadRequest("Invalid model state name.".into()));
    }
    let Some(states) = model_states(st, sha256, format).await? else {
        return Err(AppError::BadRequest(
            "This file stores no model states TeamCraft can read.".into(),
        ));
    };
    if !states.has(state) {
        return Err(AppError::BadRequest(format!(
            "The assembly has no model state named \u{201c}{state}\u{201d}."
        )));
    }
    Ok((states.active() != Some(state)).then(|| state.to_string()))
}

/// [`invstates::part_states`] of a stored part, remembered: the content of a
/// hash never changes, and every request asks. A part that cannot be read
/// just now counts as unsure (the cautious answer) and is asked again.
pub(crate) async fn part_states(st: &AppState, sha256: &str) -> AppResult<Arc<PartStates>> {
    static KNOWN: LazyLock<Mutex<HashMap<String, Arc<PartStates>>>> =
        LazyLock::new(Default::default);
    let known = KNOWN
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(sha256)
        .cloned();
    if let Some(known) = known {
        return Ok(known);
    }
    let path = st.vault.object_path(sha256)?;
    let found = isolated::read_file::<PartStates>(Job::PartStates, &path).await;
    let Some(found) = from_reader(found, "part")? else {
        return Ok(Arc::new(PartStates {
            primary_unsure: true,
            ..PartStates::default()
        }));
    };
    let found = Arc::new(found);
    // a file with very many states is not worth the memory
    if found.documents.len() <= 64 {
        let mut memo = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
        memo.insert(sha256.to_string(), found.clone());
    }
    Ok(found)
}

/// Reads the states of the part `sha256` once for a plan, when there is
/// work left for it. Where they are too much to keep, the plan notes the part
/// as one whose shape is unsure, and does not read it again.
async fn read_states<F, Fut>(
    parts_read: &mut HashMap<String, Arc<PartStates>>,
    sha256: &str,
    work: &mut Work,
    kept: &mut Work,
    read: F,
) -> AppResult<()>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = AppResult<Arc<PartStates>>>,
{
    if parts_read.contains_key(sha256) || !work.take(READ_COST) {
        return Ok(());
    }
    let mut states = read().await?;
    if !kept.take(1 + states.documents.len()) {
        states = Arc::new(PartStates {
            primary_unsure: true,
            ..PartStates::default()
        });
    }
    parts_read.insert(sha256.to_string(), states);
    Ok(())
}

/// The mesh key of the part `sha256` in the model state `state`, and whether
/// that is surely the shape drawn. A part without a readable document of the
/// state is drawn as last saved; so is `[Primary]`, which may not be what an
/// Inventor part was saved in.
fn part_key(sha256: &str, state: &str, states: &PartStates) -> (String, bool) {
    if invstates::is_primary(state) {
        return (sha256.to_string(), !states.primary_unsure);
    }
    match states.documents.get(state) {
        Some(storage) => (format!("{sha256}@{storage}"), true),
        None => (sha256.to_string(), false),
    }
}

/// Part of the key of every composition: how the parts found are put
/// together. A new number when that changes (the previews of the parts stay).
/// 2: parts that do not fit are chosen by size and counted in the mesh.
/// 3: `TCMESH02` carries a key per part.
const COMPOSE_RULES: &[u8] = b"\0compose-rules:3";

/// Part of the key of every Inventor composition: the rules by which files
/// and design views become a preview. A new number when they change, so that
/// no preview composed by the old rules is shown (the previews of the parts
/// stay). 2: the design views apply to the components inside sub-assemblies
/// (#649, #651). 3: model states (#650, #654). 4: parts in the shape of
/// their model state. 5: components and placements come from the document of
/// the model state. 6: the design views decide in every assembly saved by
/// Inventor 2024 or later.
const INVENTOR_RULES: &[u8] = b"\0inventor-rules:6";

fn too_large_to_preview() -> AppError {
    AppError::BadRequest("This assembly is too large to preview.".into())
}

/// The parts of the assembly `sha256` (a file of `revision_id` in the
/// format `format`), or `None` when it is no assembly. `view`: the design
/// view of an Inventor assembly to show instead of the active one (checked
/// by `checked_view`: one of the file's own views, else 400). A
/// sub-assembly shows the design view the one above links it to, without a
/// link its primary view (everything).
#[allow(clippy::too_many_arguments)]
pub async fn plan(
    st: &AppState,
    actor: &Actor,
    revision_id: Uuid,
    sha256: &str,
    format: &str,
    view: Option<&str>,
    state: Option<&str>,
    background: bool,
) -> AppResult<Option<Plan>> {
    if format == "kicad-pcb" {
        return board_plan(st, actor, revision_id, sha256, background)
            .await
            .map(Some);
    }
    let Some(family) = Family::of(format) else {
        return Ok(None);
    };
    // held until the plan is made: what it keeps counts per plan
    let slot = st.previews.plan_slot(background).await?;
    // a task of its own: the slot stays taken until the work has ended. When
    // the request is gone (the guard is dropped), the work ends at its next
    // step.
    let abandoned = Arc::new(AtomicBool::new(false));
    let _guard = Abandon(Arc::clone(&abandoned));
    let (st, actor) = (st.clone(), actor.clone());
    let (sha256, format) = (sha256.to_string(), format.to_string());
    let (view, state) = (view.map(str::to_string), state.map(str::to_string));
    tokio::spawn(async move {
        let _slot = slot;
        let stop = Stop {
            deadline: Instant::now() + PLAN_TIME_LIMIT,
            abandoned,
        };
        let (view, state) = (view.as_deref(), state.as_deref());
        plan_in_slot(
            &st,
            &actor,
            revision_id,
            &sha256,
            &format,
            view,
            state,
            family,
            &stop,
        )
        .await
    })
    .await
    .map_err(|e| AppError::Other(anyhow::anyhow!("planning the preview failed: {e}")))?
}

/// Marks a plan as abandoned when its request ends.
struct Abandon(Arc<AtomicBool>);

impl Drop for Abandon {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// When a plan ends before it is complete; checked between its steps.
struct Stop {
    deadline: Instant,
    abandoned: Arc<AtomicBool>,
}

impl Stop {
    fn check(&self) -> AppResult<()> {
        if self.abandoned.load(Ordering::Relaxed) {
            // nobody reads this answer
            return Err(AppError::BadRequest(
                "The preview was not waited for.".into(),
            ));
        }
        if Instant::now() < self.deadline {
            return Ok(());
        }
        Err(AppError::BadRequest(
            "Preparing the preview of this assembly took too long. Try again later.".into(),
        ))
    }
}

#[allow(clippy::too_many_arguments)]
async fn plan_in_slot(
    st: &AppState,
    actor: &Actor,
    revision_id: Uuid,
    sha256: &str,
    format: &str,
    view: Option<&str>,
    state: Option<&str>,
    family: Family,
    stop: &Stop,
) -> AppResult<Option<Plan>> {
    // abandoned while the task was waiting to run
    stop.check()?;
    let view = checked_view(st, sha256, format, view).await?;
    let state = checked_state(st, sha256, format, state).await?;
    let mut work = Work(MAX_WORK);
    let mut kept = Work(MAX_KEPT);
    let mut opened: HashMap<String, Opened> = HashMap::new();
    let top = read_file(
        st,
        &mut opened,
        &mut work,
        &mut kept,
        sha256,
        format,
        view.as_deref(),
        state.as_deref(),
    )
    .await?;
    let (mut top, exact) = match top {
        FileRead::Shown {
            own: false,
            components,
            exact,
        } => (
            Arc::try_unwrap(components).unwrap_or_else(|kept| (*kept).clone()),
            exact,
        ),
        FileRead::TooLarge => return Err(too_large_to_preview()),
        _ => return Ok(None),
    };
    let identity = nxasm::identity();
    let mut plan = Plan {
        parts: Vec::new(),
        other_state: 0,
        empty_unsure: 0,
        listed: Listed::default(),
        over_limit: 0,
        key: String::new(),
        part_format: family.part_format(),
    };
    plan.over_limit += work.visit(&mut top);
    // by content, design view and model state
    let mut kinds: HashMap<(String, String, String), FileRead> = HashMap::new();
    // Inventor parts, by content: every model state is found in one read
    let mut parts_read: HashMap<String, Arc<PartStates>> = HashMap::new();
    // the key: the files used, in this order; what the design views say comes
    // from these files and the name of the view chosen
    let mut hasher = Sha256::new();
    hasher.update(sha256.as_bytes());
    hasher.update(COMPOSE_RULES);
    if family == Family::Inventor {
        hasher.update(INVENTOR_RULES);
    }
    if let Some(view) = &view {
        // another design view: another composition
        hasher.update(b"\0view:");
        hasher.update(view.as_bytes());
    }
    if let Some(state) = &state {
        hasher.update(b"\0state:");
        hasher.update(state.as_bytes());
    }
    // (components, placement of the assembly, its revision, path of hashes;
    // for Inventor the poses and the design view rules the levels above
    // give components further down, and whether an assembly above may show
    // another model state than asked for)
    let mut stack = vec![(
        Arc::new(top),
        identity,
        revision_id,
        vec![sha256.to_string()],
        Vec::new(),
        ViewRules::default(),
        !exact,
    )];
    while let Some((components, parent, revision, path, overrides, rules, unsure)) = stack.pop() {
        let above = rules.by_component();
        let moved = Overrides::new(&overrides);
        let found = if family == Family::Catia {
            resolve_catia(st, actor, revision, &components, stop).await?
        } else {
            let keys: Vec<String> = components.iter().map(|c| family.key(c)).collect();
            resolve(&st.db, actor, revision, &keys).await?
        };
        for c in components.iter().rev() {
            stop.check()?;
            // hidden by the design view of a level above or of this assembly
            let rules = ViewRules::passed_down(&above, c);
            if rules.is_hidden() {
                continue;
            }
            let placement = moved.pose(c).within(&parent);
            let Some(file) = found.get(&family.key(c)) else {
                hasher.update(b"\0missing:");
                hasher.update(c.name.as_bytes());
                continue;
            };
            hasher.update(b"\0");
            hasher.update(file.sha256.as_bytes());
            if !family.accepts(&file.format) || path.contains(&file.sha256) {
                continue;
            }
            // the model state the assembly above gives this component
            let component_state = c.occurrence.as_ref().map_or("", |o| o.state.as_str());
            let shown = (
                file.sha256.clone(),
                rules.view().to_string(),
                component_state.to_string(),
            );
            if !kinds.contains_key(&shown) {
                let read = read_file(
                    st,
                    &mut opened,
                    &mut work,
                    &mut kept,
                    &shown.0,
                    &file.format,
                    Some(&shown.1),
                    Some(&shown.2),
                )
                .await?;
                kinds.insert(shown.clone(), read);
            }
            let (own, children, exact) = match kinds.get(&shown) {
                Some(FileRead::Shown {
                    own,
                    components,
                    exact,
                }) => (*own, components, *exact),
                Some(FileRead::TooLarge) => {
                    plan.over_limit += 1;
                    continue;
                }
                _ => continue,
            };
            if own {
                if plan.parts.len() >= MAX_PLACED {
                    plan.over_limit += 1;
                } else {
                    let sha = &file.sha256;
                    let inventor = family == Family::Inventor;
                    if inventor {
                        read_states(&mut parts_read, sha, &mut work, &mut kept, || {
                            part_states(st, sha)
                        })
                        .await?;
                    }
                    // without the work to read it, a part is drawn as last
                    // saved, and counted
                    let (key, readable) = match parts_read.get(sha) {
                        Some(states) => part_key(sha, component_state, states),
                        None => (sha.clone(), !inventor),
                    };
                    hasher.update(key.as_bytes());
                    if unsure || !readable {
                        plan.other_state += 1;
                        // the note is part of the mesh: not the one without it
                        hasher.update(b"\0other-state");
                    }
                    // only where it is: names and overrides are not kept
                    let mut at = placement.clone();
                    at.name = String::new();
                    at.occurrence = None;
                    let source =
                        plan.listed
                            .source(file.revision_id, family.key(c), &c.name, &mut kept);
                    plan.listed.of_part.push((source, unsure || !readable));
                    plan.parts.push((key, at));
                }
            }
            if !own && children.is_empty() && (unsure || !exact) {
                hasher.update(b"\0other-state");
                plan.empty_unsure += 1;
                let source =
                    plan.listed
                        .source(file.revision_id, family.key(c), &c.name, &mut kept);
                plan.listed.empty.push(source);
            }
            if !children.is_empty() {
                // paid before the copy: every component, and what is passed
                // down to them
                let cost = FRAME_COST + children.len() + moved.count_below(c) + rules.weight();
                if path.len() < MAX_DEPTH && !work.take(cost) {
                    plan.over_limit += 1;
                } else if path.len() < MAX_DEPTH {
                    let mut deeper = path.clone();
                    deeper.push(file.sha256.clone());
                    stack.push((
                        Arc::clone(children),
                        placement,
                        file.revision_id,
                        deeper,
                        moved.passed_down(c),
                        rules,
                        unsure || !exact,
                    ));
                }
            }
        }
    }
    if plan.over_limit > 0 {
        hasher.update(b"\0over:");
        hasher.update(plan.over_limit.to_le_bytes());
    }
    let digest = hasher.finalize();
    plan.key = digest.iter().take(12).map(|b| format!("{b:02x}")).collect();
    Ok(Some(plan))
}

/// The composed preview mesh of an assembly (cached), or `None` when the
/// file is no assembly or none of its parts is in TeamCraft. `view`: an
/// Inventor design view other than the active one ([`plan`]).
#[allow(clippy::too_many_arguments)]
pub async fn mesh(
    st: &AppState,
    actor: &Actor,
    revision_id: Uuid,
    sha256: &str,
    format: &str,
    view: Option<&str>,
    state: Option<&str>,
    instanced: bool,
    background: bool,
) -> AppResult<Option<PathBuf>> {
    let planned = plan(
        st,
        actor,
        revision_id,
        sha256,
        format,
        view,
        state,
        background,
    );
    let Some(mut plan) = planned.await? else {
        return Ok(None);
    };
    // the two forms are kept side by side
    let (base, limits) = if instanced {
        (derived_key(&plan.key, ["instances"]), Limits::INSTANCED)
    } else {
        (plan.key.clone(), Limits::WRITTEN_OUT)
    };
    let path = st.previews.assembly_path(sha256, &base)?;
    if tokio::fs::metadata(&path).await.is_ok() {
        return Ok(Some(path));
    }
    let (meshes, as_saved) = part_meshes(st, &plan).await?;
    // parts whose shape of the state turned out unreadable are drawn as last
    // saved, and counted
    plan.other_state += plan
        .parts
        .iter()
        .enumerate()
        // a part can have been counted already
        .filter(|(i, (part, _))| as_saved.contains(part) && !plan.listed.flagged(*i))
        .count();
    // a preview without some parts is kept under its own name: once they can
    // be converted (a higher size limit, a full disk emptied), the next view
    // composes the whole one
    let mut key = key_without(&base, &plan, &meshes);
    if !as_saved.is_empty() {
        let mut shapes: Vec<&str> = as_saved.iter().map(String::as_str).collect();
        shapes.sort_unstable();
        key = Some(derived_key(key.as_deref().unwrap_or(&base), shapes));
    }
    let path = match key {
        Some(key) => st.previews.assembly_path(sha256, &key)?,
        None => path,
    };
    // composed once, however many viewers (and the thumbnail) ask for it
    let target = path.clone();
    let partial = st
        .previews
        .assembly_path(sha256, &derived_key(&base, ["partial"]))?;
    st.previews
        .render(&path.to_string_lossy(), move || {
            compose(&plan, &meshes, &target, &partial, limits)
        })
        .await?
        .map_err(|e| AppError::Other(anyhow::anyhow!("cannot store the assembly preview: {e}")))
}

/// A component that may be shown in another model state.
#[derive(Debug, serde::Serialize)]
pub struct OtherPart {
    pub number: String,
    pub code: String,
    /// Name of the item revision.
    pub name: String,
    /// Name of the component as the assembly gives it.
    pub component: String,
    /// How often it is meant.
    pub count: usize,
}

/// The components behind the note "may be shown in another model state".
#[derive(Debug, Default, serde::Serialize)]
pub struct OtherState {
    /// Every occurrence meant, listed or not.
    pub total: usize,
    /// At most [`MAX_LISTED`], the most frequent first.
    pub parts: Vec<OtherPart>,
}

/// How many occurrences may be shown in another model state, and how many of
/// them each source has. `as_saved`: the mesh keys whose shape of the state
/// turned out unreadable ([`part_meshes`]).
fn tally(plan: &Plan, as_saved: &HashSet<String>) -> (usize, Vec<(u32, usize)>) {
    let parts = plan
        .parts
        .iter()
        .zip(&plan.listed.of_part)
        .filter(|((part, _), (_, flagged))| *flagged || as_saved.contains(part))
        .map(|(_, (source, _))| *source);
    let mut total = 0;
    let mut counts: HashMap<u32, usize> = HashMap::new();
    for source in parts.chain(plan.listed.empty.iter().copied()) {
        total += 1;
        if let Some(source) = source {
            *counts.entry(source).or_default() += 1;
        }
    }
    let mut counts: Vec<(u32, usize)> = counts.into_iter().collect();
    counts.sort_unstable_by_key(|&(source, count)| (std::cmp::Reverse(count), source));
    (total, counts)
}

/// Other rules of composing a KiCad board: another number, another cache key.
const BOARD_RULES: &[u8] = b"board-rules:1";

/// A KiCad board with the 3D models of its footprints as it was read for the
/// actor: the plan and what is not shown.
struct BoardRead {
    plan: Plan,
    notes: Vec<String>,
    /// File names of models found nowhere.
    missing: BTreeSet<String>,
}

/// The substrate of the board and every model found by its file name, in the
/// board's revision first. A `.wrl` model that is nowhere is replaced by a
/// STEP file of the same name.
async fn read_board(
    st: &AppState,
    actor: &Actor,
    revision_id: Uuid,
    sha256: &str,
) -> AppResult<BoardRead> {
    let path = st.vault.object_path(sha256)?;
    let read = isolated::read_file::<BoardPlacements>(Job::KicadBoard, &path).await;
    let board = from_reader(read, "board")?.unwrap_or_default();
    // the names a model can be found by, the best first
    let names = |name: &str| -> Vec<String> {
        let name = name.to_lowercase();
        match name.strip_suffix(".wrl") {
            Some(stem) => vec![name.clone(), format!("{stem}.step"), format!("{stem}.stp")],
            None => vec![name],
        }
    };
    let keys: Vec<String> = board.models.iter().flat_map(|m| names(&m.name)).collect();
    let mut found = resolve(&st.db, actor, revision_id, &keys).await?;
    found.retain(|_, file| matches!(file.format.as_str(), "step" | "vrml"));

    let mut plan = Plan {
        parts: vec![(sha256.to_string(), nxasm::identity())],
        other_state: 0,
        empty_unsure: 0,
        listed: Listed::default(),
        over_limit: 0,
        key: String::new(),
        part_format: PreviewFormat::KicadPcb,
    };
    let mut hasher = Sha256::new();
    hasher.update(sha256.as_bytes());
    hasher.update(BOARD_RULES);
    let mut missing = BTreeSet::new();
    for model in &board.models {
        let Some(file) = names(&model.name).iter().find_map(|k| found.get(k)) else {
            hasher.update(b"\0missing:");
            hasher.update(model.name.as_bytes());
            missing.insert(model.name.clone());
            continue;
        };
        hasher.update(b"\0");
        hasher.update(file.sha256.as_bytes());
        if plan.parts.len() > MAX_PLACED {
            plan.over_limit += 1;
            continue;
        }
        // one VRML unit is 0.1 inch in KiCad
        let unit = if file.format == "vrml" { 2.54 } else { 1.0 };
        let mut placement = nxasm::identity();
        placement.rotation = model.rows.map(|row| row.map(|v| v * unit));
        placement.translation = model.translation;
        plan.parts
            .push((format!("{}#{}", file.sha256, file.format), placement));
    }
    let digest = hasher.finalize();
    plan.key = digest.iter().take(12).map(|b| format!("{b:02x}")).collect();
    Ok(BoardRead {
        plan,
        notes: board.notes,
        missing,
    })
}

/// [`plan`] of a KiCad board.
async fn board_plan(
    st: &AppState,
    actor: &Actor,
    revision_id: Uuid,
    sha256: &str,
    background: bool,
) -> AppResult<Plan> {
    let _slot = st.previews.plan_slot(background).await?;
    Ok(read_board(st, actor, revision_id, sha256).await?.plan)
}

/// What the preview of a KiCad board does not show: the reader's notes and the
/// models found nowhere, with what the actor may see.
pub async fn board_notes(
    st: &AppState,
    actor: &Actor,
    revision_id: Uuid,
    sha256: &str,
) -> AppResult<Vec<String>> {
    let _slot = st.previews.plan_slot(false).await?;
    let read = read_board(st, actor, revision_id, sha256).await?;
    let mut notes = read.notes;
    if !read.missing.is_empty() {
        let shown: Vec<&str> = read
            .missing
            .iter()
            .take(MAX_LISTED)
            .map(String::as_str)
            .collect();
        let more = read.missing.len() - shown.len();
        let more = if more > 0 {
            format!(" and {more} more")
        } else {
            String::new()
        };
        notes.push(format!(
            "3D models not found, not shown: {}{more}.",
            shown.join(", ")
        ));
    }
    Ok(notes)
}

/// The components of an assembly preview ([`mesh`]) that may be shown in
/// another model state. It plans the preview anew, in a plan slot and within
/// its time limit, with what the actor may see; nothing of it is cached.
pub async fn other_state(
    st: &AppState,
    actor: &Actor,
    revision_id: Uuid,
    sha256: &str,
    format: &str,
    view: Option<&str>,
    state: Option<&str>,
) -> AppResult<OtherState> {
    let planned = plan(st, actor, revision_id, sha256, format, view, state, false);
    let Some(plan) = planned.await? else {
        return Ok(OtherState::default());
    };
    // only a part with a shape of its own state can turn out unreadable; the
    // preview has converted them already
    let as_saved = if plan.parts.iter().any(|(part, _)| part.contains('@')) {
        part_meshes(st, &plan).await?.1
    } else {
        HashSet::new()
    };
    let (total, counts) = tally(&plan, &as_saved);
    let revisions: Vec<Uuid> = counts
        .iter()
        .map(|&(source, _)| plan.listed.sources[source as usize].0)
        .collect();
    let items: HashMap<Uuid, (String, String, String)> =
        sqlx::query_as::<_, (Uuid, String, String, String)>(sql!(
            "SELECT r.id, i.number, r.code, r.name
             FROM revisions r JOIN items i ON i.id = r.item_id
             WHERE r.id = ANY($1) AND {}",
            access::item_visible("i", 2)
        ))
        .bind(&revisions)
        .bind(&actor.hidden_projects)
        .fetch_all(&st.db)
        .await?
        .into_iter()
        .map(|(id, number, code, name)| (id, (number, code, name)))
        .collect();
    let parts = counts
        .into_iter()
        .filter_map(|(source, count)| {
            let (revision, component) = &plan.listed.sources[source as usize];
            let (number, code, name) = items.get(revision)?.clone();
            Some(OtherPart {
                number,
                code,
                name,
                component: component.clone(),
                count,
            })
        })
        .take(MAX_LISTED)
        .collect();
    Ok(OtherState { total, parts })
}

/// What an Inventor assembly places on its top level ([`components`]).
#[derive(Debug, Default, serde::Serialize)]
pub struct Components {
    /// The components of the file could be read; otherwise the lists say
    /// nothing.
    pub read: bool,
    /// The model state asked for is what is listed; `false` when the file has
    /// states that cannot be read (listed is what was saved last).
    pub exact: bool,
    /// In the order of the assembly.
    pub components: Vec<PlacedComponent>,
    /// Placed components with no file the actor may see.
    pub missing: usize,
    /// Item numbers of files the assembly names and does not place in this
    /// model state.
    pub not_placed: Vec<String>,
}

/// A component file as the assembly shows it: one entry for every model
/// state and design view it is placed in.
#[derive(Debug, serde::Serialize)]
pub struct PlacedComponent {
    pub number: String,
    pub code: String,
    /// The lifecycle state of the revision.
    pub state: String,
    pub item_type: String,
    pub name: String,
    pub file_id: Uuid,
    pub filename: String,
    /// The model state and the design view of the component; `null` when the
    /// file does not say it for certain.
    pub model_state: Option<String>,
    pub design_view: Option<String>,
    pub count: usize,
    /// How many of `count` the design view of the assembly hides.
    pub hidden: usize,
}

#[derive(sqlx::FromRow)]
struct ComponentFile {
    key: String,
    file_id: Uuid,
    filename: String,
    revision_id: Uuid,
    number: String,
    code: String,
    state: String,
    item_type: String,
    name: String,
}

/// The components an Inventor assembly places on its top level in a model
/// state and a design view (checked like those of [`plan`]), found like the
/// parts of its preview. What the view hides is listed and counted.
pub async fn components(
    st: &AppState,
    actor: &Actor,
    revision_id: Uuid,
    sha256: &str,
    format: &str,
    view: Option<&str>,
    state: Option<&str>,
) -> AppResult<Components> {
    let view = checked_view(st, sha256, format, view).await?;
    let state = checked_state(st, sha256, format, state).await?;
    if format != "inventor-assembly" {
        return Ok(Components::default());
    }
    let path = st.vault.object_path(sha256)?;
    let stored =
        isolated::read_file::<Option<invplace::Stored>>(Job::InventorAssembly, &path).await;
    let stored = from_reader(stored, "assembly")?.flatten();
    let read = stored.and_then(|stored| {
        if stored.too_large() || stored.weight() > MAX_KEPT {
            return None;
        }
        let (kind, exact) = stored.kind(view.as_deref(), state.as_deref());
        let Kind::Assembly(placed) = kind else {
            return None;
        };
        let names: Vec<String> = stored.file_names().map(str::to_lowercase).collect();
        Some((placed, exact, names))
    });
    let Some((placed, exact, names)) = read else {
        return Ok(Components::default());
    };
    let family = Family::Inventor;
    let mut keys: Vec<String> = placed.iter().map(|c| family.key(c)).collect();
    keys.extend(names);
    let mut found = resolve(&st.db, actor, revision_id, &keys).await?;
    found.retain(|_, file| family.accepts(&file.format));
    let files = component_files(&st.db, actor, &found).await?;

    let mut out = Components {
        read: true,
        exact,
        ..Components::default()
    };
    let mut listed: HashMap<(String, Option<String>, Option<String>), usize> = HashMap::new();
    let mut shown: HashSet<String> = HashSet::new();
    for c in &placed {
        let key = family.key(c);
        let Some(file) = files.get(&key) else {
            out.missing += 1;
            continue;
        };
        shown.insert(key.clone());
        let occurrence = c.occurrence.as_ref();
        // without a table of states that can be read nothing is certain
        let model_state = occurrence.filter(|_| exact).map(|o| {
            if invstates::is_primary(&o.state) {
                invstates::PRIMARY_STATE.to_string()
            } else {
                o.state.clone()
            }
        });
        let design_view = occurrence.map(|o| o.rules.view().to_string());
        let hidden = occurrence.is_some_and(|o| o.rules.is_hidden());
        let at = *listed
            .entry((key, model_state.clone(), design_view.clone()))
            .or_insert_with(|| {
                out.components.push(PlacedComponent {
                    number: file.number.clone(),
                    code: file.code.clone(),
                    state: file.state.clone(),
                    item_type: file.item_type.clone(),
                    name: file.name.clone(),
                    file_id: file.file_id,
                    filename: file.filename.clone(),
                    model_state,
                    design_view,
                    count: 0,
                    hidden: 0,
                });
                out.components.len() - 1
            });
        out.components[at].count += 1;
        out.components[at].hidden += usize::from(hidden);
    }
    let not_placed: std::collections::BTreeSet<String> = files
        .iter()
        .filter(|(key, _)| !shown.contains(*key))
        .map(|(_, file)| file.number.clone())
        .collect();
    out.not_placed = not_placed.into_iter().collect();
    Ok(out)
}

/// The files and items of what [`resolve`] found, by its keys.
async fn component_files(
    pool: &PgPool,
    actor: &Actor,
    found: &HashMap<String, Found>,
) -> AppResult<HashMap<String, ComponentFile>> {
    let revisions: HashSet<Uuid> = found.values().map(|f| f.revision_id).collect();
    let revisions: Vec<Uuid> = revisions.into_iter().collect();
    let keys: Vec<&str> = found.keys().map(String::as_str).collect();
    let rows = sqlx::query_as::<_, ComponentFile>(sql!(
        "SELECT lower(f.filename) AS key, f.id AS file_id, f.filename, r.id AS revision_id,
                i.number, r.code, r.state, i.item_type, r.name
         FROM files f
         JOIN revisions r ON r.id = f.revision_id
         JOIN items i ON i.id = r.item_id
         WHERE r.id = ANY($1) AND lower(f.filename) = ANY($2) AND {}
         ORDER BY f.filename",
        access::item_visible("i", 3)
    ))
    .bind(&revisions)
    .bind(&keys)
    .bind(&actor.hidden_projects)
    .fetch_all(pool)
    .await?;
    let mut out = HashMap::new();
    for row in rows {
        // the same name can be in other revisions found for other names
        if found
            .get(&row.key)
            .is_some_and(|f| f.revision_id == row.revision_id)
        {
            out.entry(row.key.clone()).or_insert(row);
        }
    }
    Ok(out)
}

/// A cache key made from another one and what sets the variant apart.
fn derived_key<'a>(base: &str, what: impl IntoIterator<Item = &'a str>) -> String {
    let mut hasher = Sha256::new();
    hasher.update(base.as_bytes());
    for what in what {
        hasher.update(b"\0");
        hasher.update(what.as_bytes());
    }
    let digest = hasher.finalize();
    digest.iter().take(12).map(|b| format!("{b:02x}")).collect()
}

/// The cache key of a composition that lacks parts without a mesh; `None`
/// when every part has one.
fn key_without(base: &str, plan: &Plan, meshes: &HashMap<String, PathBuf>) -> Option<String> {
    let lacking: std::collections::BTreeSet<&str> = plan
        .parts
        .iter()
        .map(|(part, _)| part.as_str())
        .filter(|part| !meshes.contains_key(*part))
        .collect();
    (!lacking.is_empty()).then(|| derived_key(base, lacking))
}

/// The preview mesh of every distinct part, through the normal (isolated,
/// cached) preview: as many conversions at a time as the preview queue runs
/// ([`MAX_PARALLEL`]) instead of one after the other. A part that has no
/// preview is missing in the answer ([`compose`] counts it).
/// Also returns the keys of model state shapes that could not be read and
/// stand for the part as last saved.
async fn part_meshes(
    st: &AppState,
    plan: &Plan,
) -> AppResult<(HashMap<String, PathBuf>, HashSet<String>)> {
    let mut seen = HashSet::new();
    let distinct: Vec<String> = plan
        .parts
        .iter()
        .filter(|(part, _)| seen.insert(part.as_str()))
        .map(|(part, _)| part.clone())
        .collect();
    let workers = MAX_PARALLEL.min(distinct.len());
    let queue = Arc::new(Mutex::new(distinct.into_iter()));
    // the tasks end with this request: a dropped `JoinSet` stops them
    let mut tasks = tokio::task::JoinSet::new();
    for _ in 0..workers {
        let (previews, vault, queue) = (st.previews.clone(), st.vault.clone(), queue.clone());
        let format = plan.part_format;
        tasks.spawn(async move {
            let mut found = Vec::new();
            loop {
                let next = queue.lock().unwrap_or_else(|e| e.into_inner()).next();
                let Some(part) = next else { break };
                // `<hash>` or `<hash>@<storage of a model state>`
                let (sha, document) = match part.split_once('@') {
                    Some((sha, document)) => (sha, Some(document)),
                    None => (part.as_str(), None),
                };
                if let Some(document) = document {
                    let shape = previews.inventor_state_mesh(&vault, sha, document).await;
                    if let Ok(Some(path)) = shape {
                        found.push((part, path, false));
                        continue;
                    }
                }
                // `<hash>#<format>`: a model placed on a KiCad board
                let (sha, format) = of_format(sha, format);
                if let Ok(path) = previews.mesh(&vault, sha, format).await {
                    let as_saved = document.is_some();
                    found.push((part, path, as_saved));
                }
            }
            found
        });
    }
    let mut meshes = HashMap::new();
    let mut as_saved = HashSet::new();
    while let Some(found) = tasks.join_next().await {
        let found = found
            .map_err(|e| AppError::Other(anyhow::anyhow!("converting the parts failed: {e}")))?;
        for (part, path, fallback) in found {
            if fallback {
                as_saved.insert(part.clone());
            }
            meshes.insert(part, path);
        }
    }
    Ok((meshes, as_saved))
}

/// How large a composed preview may be.
#[derive(Clone, Copy, Debug)]
struct Limits {
    /// Triangles of the distinct parts: they take the memory.
    distinct: usize,
    /// Triangles drawn, every occurrence counted.
    drawn: usize,
    /// Every part once with its placements (`TCMESH02`).
    instanced: bool,
}

impl Limits {
    const INSTANCED: Limits = Limits {
        distinct: MAX_TRIANGLES,
        drawn: MAX_DRAWN_TRIANGLES,
        instanced: true,
    };
    const WRITTEN_OUT: Limits = Limits {
        distinct: MAX_TRIANGLES,
        drawn: MAX_TRIANGLES,
        instanced: false,
    };
}

/// Which placed parts go into a preview within `limits`: the smallest first,
/// so that as many as possible are shown. `parts`: (content hash, triangles;
/// `None` without a mesh) in the order of the plan. Equal sizes are taken by
/// content hash, equal parts in the order of the plan.
fn select(parts: &[(&str, Option<usize>)], limits: Limits) -> Vec<bool> {
    let mut order: Vec<(usize, &str, usize)> = parts
        .iter()
        .enumerate()
        .filter_map(|(at, (part, triangles))| triangles.map(|n| (n, *part, at)))
        .collect();
    order.sort_unstable();
    let mut chosen = vec![false; parts.len()];
    let mut taken: HashSet<&str> = HashSet::new();
    let (mut distinct, mut drawn) = (0usize, 0usize);
    for (triangles, part, at) in order {
        if limits.instanced {
            if taken.insert(part) {
                distinct = distinct.saturating_add(triangles);
            }
        } else {
            // written out, every occurrence takes its own memory
            distinct = distinct.saturating_add(triangles);
        }
        drawn = drawn.saturating_add(triangles);
        if distinct > limits.distinct || drawn > limits.drawn {
            break;
        }
        if let Some(chosen) = chosen.get_mut(at) {
            *chosen = true;
        }
    }
    chosen
}

/// The triangle count of a cached part mesh, read off its header.
fn triangles_of(path: &std::path::Path) -> Option<usize> {
    let mut head = [0; 48];
    std::fs::File::open(path)
        .and_then(|mut file| file.read_exact(&mut head))
        .ok()?;
    Mesh::triangles_in_header(&head)
}

/// The placed parts of a plan with their triangles (`None` without a mesh),
/// and which of them are shown within `limits` ([`select`]).
#[allow(clippy::type_complexity)]
fn weighed<'a>(
    plan: &'a Plan,
    meshes: &HashMap<String, PathBuf>,
    limits: Limits,
) -> (Vec<(&'a str, Option<usize>)>, Vec<bool>) {
    let mut sizes: HashMap<&str, Option<usize>> = HashMap::new();
    let parts: Vec<(&str, Option<usize>)> = plan
        .parts
        .iter()
        .map(|(part, _)| {
            let size = *sizes
                .entry(part.as_str())
                .or_insert_with(|| meshes.get(part).and_then(|p| triangles_of(p)));
            (part.as_str(), size)
        })
        .collect();
    let chosen = select(&parts, limits);
    (parts, chosen)
}

/// A part of an assembly preview as the viewer has it: its place in the
/// `TCMESH02` ([`mesh`] with `instanced`) and its key there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PartOfMesh {
    pub index: usize,
    pub key: PartKey,
}

/// The mesh key ([`Plan::parts`]) of the part that [`compose`] would write at
/// this place now; `None` when that is not the mesh the viewer has. A damaged
/// mesh in the cache moves the places behind it: then there is no answer, and
/// never one about another part.
fn part_at(plan: &Plan, meshes: &HashMap<String, PathBuf>, wanted: PartOfMesh) -> Option<String> {
    let (parts, chosen) = weighed(plan, meshes, Limits::INSTANCED);
    let mut seen = HashSet::new();
    let shown = parts.iter().zip(&chosen).filter(|(_, chosen)| **chosen);
    let part = shown
        .map(|((part, _), _)| *part)
        .filter(|part| seen.insert(*part))
        .nth(wanted.index)?;
    let mesh = Mesh::decode(&std::fs::read(meshes.get(part)?).ok()?).ok()?;
    (mesh_key(&mesh) == wanted.key).then(|| part.to_string())
}

/// The file content behind a part of a preview.
#[derive(Debug, PartialEq, Eq)]
pub struct PartContent {
    pub sha256: String,
    /// The storage of the model state shown, "" for the shape last saved.
    pub document: String,
    pub format: PreviewFormat,
}

/// The content hash and preview format of a mesh key without a model state:
/// `format`, or the one named after `#`.
fn of_format(part: &str, format: PreviewFormat) -> (&str, PreviewFormat) {
    match part.split_once('#') {
        Some((sha, id)) => (sha, PreviewFormat::of_format(id).unwrap_or(format)),
        None => (part, format),
    }
}

/// What a mesh key ([`Plan::parts`]) stands for. A model state whose shape
/// turned out unreadable (`as_saved`, [`part_meshes`]) is shown as last
/// saved, so that is what is measured.
fn content_of(part: &str, as_saved: &HashSet<String>, format: PreviewFormat) -> PartContent {
    let (sha256, document) = part.split_once('@').unwrap_or((part, ""));
    let (sha256, format) = of_format(sha256, format);
    let document = if as_saved.contains(part) {
        ""
    } else {
        document
    };
    PartContent {
        sha256: sha256.to_string(),
        document: document.to_string(),
        format,
    }
}

/// The file content of one part of an assembly preview, for its exact
/// dimensions. Like the preview itself it is planned anew for this actor, in
/// a plan slot and within its time limit: a part the actor may not see (any
/// more) is not in the plan. There, and when the assembly or one of its parts
/// has changed, the answer is the same 409, which names nothing.
#[allow(clippy::too_many_arguments)]
pub async fn part_content(
    st: &AppState,
    actor: &Actor,
    revision_id: Uuid,
    sha256: &str,
    format: &str,
    view: Option<&str>,
    state: Option<&str>,
    wanted: PartOfMesh,
) -> AppResult<PartContent> {
    let changed = || {
        AppError::Conflict(
            "This part is not in the preview as it is now. Load the 3D view again.".into(),
        )
    };
    let planned = plan(st, actor, revision_id, sha256, format, view, state, false);
    let plan = planned.await?.ok_or_else(changed)?;
    let (meshes, as_saved) = part_meshes(st, &plan).await?;
    let format = plan.part_format;
    // the part is read and its key computed: only so many at once
    let part = st
        .previews
        .render(&format!("part {sha256}"), move || {
            part_at(&plan, &meshes, wanted)
        })
        .await?
        .ok_or_else(changed)?;
    Ok(content_of(&part, &as_saved, format))
}

/// Places the part meshes and writes the assembly mesh, within `limits`, to
/// `target`, and returns where it is. A preview that lacks a part whose mesh
/// is there but cannot be read (a passing I/O error, a damaged cache file) is
/// written to `partial` instead, so that the next view tries again; `false` when no part could be placed. Run through
/// `Previews::render`: a request that waited for another one's composition
/// finds `target`.
fn compose(
    plan: &Plan,
    meshes: &HashMap<String, PathBuf>,
    target: &std::path::Path,
    partial: &std::path::Path,
    limits: Limits,
) -> std::io::Result<Option<PathBuf>> {
    if target.exists() {
        return Ok(Some(target.to_path_buf()));
    }
    // weighed before any is loaded
    let (parts, chosen) = weighed(plan, meshes, limits);
    let mut failed = parts.iter().filter(|(_, size)| size.is_none()).count();
    let too_large = plan.over_limit
        + parts
            .iter()
            .zip(&chosen)
            .filter(|((_, size), chosen)| size.is_some() && !**chosen)
            .count();
    let placed = plan
        .parts
        .iter()
        .zip(&chosen)
        .filter(|(_, chosen)| **chosen)
        .map(|(part, _)| part);
    let mut unreadable = plan
        .parts
        .iter()
        .zip(&parts)
        .any(|((part, _), (_, size))| size.is_none() && meshes.contains_key(part));
    // every part is loaded once; `None`: its file is damaged
    let mut slots: HashMap<&str, Option<u32>> = HashMap::new();
    let mut scene = Instanced::default();
    for (part, placement) in placed {
        let slot = *slots.entry(part.as_str()).or_insert_with(|| {
            let mesh = meshes
                .get(part)
                .and_then(|p| std::fs::read(p).ok())
                .and_then(|b| Mesh::decode(&b).ok())?;
            scene.parts.push(mesh);
            Some(scene.parts.len() as u32 - 1)
        });
        match slot {
            Some(slot) => scene.instances.push(Instance {
                part: slot,
                rotation: placement.rotation,
                translation: placement.translation,
            }),
            None => {
                failed += 1;
                unreadable = true;
            }
        }
    }
    let other_state = plan.other_state + plan.empty_unsure;
    if too_large + failed + other_state > 0 {
        scene.left_out = Some(LeftOut {
            total: (plan.parts.len() + plan.empty_unsure + plan.over_limit) as u32,
            too_large: too_large as u32,
            failed: failed as u32,
            other_state: other_state as u32,
        });
    }
    if scene.instances.is_empty() {
        return Ok(None);
    }
    let bytes = if limits.instanced {
        if scene.check().is_err() {
            return Ok(None);
        }
        scene.encode()
    } else {
        let mesh = scene.flatten();
        if mesh.positions.is_empty() || mesh.check().is_err() {
            return Ok(None);
        }
        mesh.encode()
    };
    let target = if unreadable { partial } else { target };
    let dir = target.parent().unwrap_or(target);
    std::fs::create_dir_all(dir)?;
    let tmp = target.with_extension(format!("{}.tmp", Uuid::new_v4().simple()));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, target)?;
    Ok(Some(target.to_path_buf()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A part mesh of `triangles` triangles.
    fn part(triangles: usize) -> Mesh {
        Mesh {
            positions: vec![0., 0., 0., 1., 0., 0., 0., 1., 0.],
            indices: [0, 1, 2].repeat(triangles),
            parts: 1,
            ..Mesh::default()
        }
    }

    /// Composes `placed` (names of `meshes`) within `limit`; a name without a
    /// mesh is a part that could not be converted.
    fn composed(placed: &[&str], meshes: &[(&str, usize)], limit: usize) -> Option<Mesh> {
        let dir = std::env::temp_dir().join(format!("tc-compose-{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let files: HashMap<String, PathBuf> = meshes
            .iter()
            .map(|(name, triangles)| {
                let path = dir.join(name);
                std::fs::write(&path, part(*triangles).encode()).unwrap();
                (name.to_string(), path)
            })
            .collect();
        let plan = Plan {
            parts: placed
                .iter()
                .map(|name| (name.to_string(), nxasm::identity()))
                .collect(),
            other_state: 0,
            empty_unsure: 0,
            listed: Listed::default(),
            over_limit: 0,
            key: String::new(),
            part_format: PreviewFormat::InvPart,
        };
        let target = dir.join("assembly.tcm");
        let limits = Limits {
            distinct: limit,
            drawn: limit,
            instanced: false,
        };
        let built = compose(&plan, &files, &target, &dir.join("partial.tcm"), limits).unwrap();
        let mesh = built.map(|path| Mesh::decode(&std::fs::read(path).unwrap()).unwrap());
        std::fs::remove_dir_all(&dir).ok();
        mesh
    }

    #[test]
    fn a_part_is_found_by_its_place_and_key_in_the_preview() {
        let dir = std::env::temp_dir().join(format!("tc-part-at-{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut meshes = HashMap::new();
        for (name, triangles) in [("plate", 5), ("screw@/MemberDocs/x", 2), ("nut", 3)] {
            let path = dir.join(triangles.to_string());
            std::fs::write(&path, part(triangles).encode()).unwrap();
            meshes.insert(name.to_string(), path);
        }
        let mut mirrored = nxasm::identity();
        mirrored.rotation[0] = [-1.0, 0.0, 0.0];
        let placed = |names: &[&str]| Plan {
            // every second one mirrored: the part is the same
            parts: names
                .iter()
                .enumerate()
                .map(|(k, name)| match k % 2 {
                    0 => (name.to_string(), nxasm::identity()),
                    _ => (name.to_string(), mirrored.clone()),
                })
                .collect(),
            other_state: 0,
            empty_unsure: 0,
            listed: Listed::default(),
            over_limit: 0,
            key: String::new(),
            part_format: PreviewFormat::InvPart,
        };
        // "gone" has no mesh and so no place
        let screw = "screw@/MemberDocs/x";
        let plan = placed(&["gone", screw, screw, "plate", screw, "nut"]);
        let (target, partial) = (dir.join("a.tcm"), dir.join("b.tcm"));
        let path = compose(&plan, &meshes, &target, &partial, Limits::INSTANCED);
        let bytes = std::fs::read(path.unwrap().unwrap()).unwrap();
        let scene = Instanced::decode(&bytes).unwrap();
        assert_eq!((scene.parts.len(), scene.instances.len()), (3, 5));
        let wanted: Vec<PartOfMesh> = bytes[bytes.len() - 3 * 8..]
            .chunks_exact(8)
            .enumerate()
            .map(|(index, key)| PartOfMesh {
                index,
                key: key.try_into().unwrap(),
            })
            .collect();
        let found = |plan: &Plan| -> Vec<Option<String>> {
            wanted.iter().map(|&w| part_at(plan, &meshes, w)).collect()
        };
        let named = |names: [&str; 3]| names.map(|n| Some(n.to_string())).to_vec();
        assert_eq!(found(&plan), named([screw, "plate", "nut"]));
        // the plan of somebody who may not see the plate, or without it now:
        // no answer about another part
        let without = placed(&[screw, "nut"]);
        assert_eq!(found(&without), [Some(screw.to_string()), None, None]);
        assert_eq!(found(&placed(&[])), [None, None, None]);
        // the same place with another shape
        std::fs::write(&meshes["nut"], part(4).encode()).unwrap();
        assert_eq!(found(&plan)[2], None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_unreadable_model_state_is_measured_as_last_saved() {
        let of = |part: &str, as_saved: &[&str]| {
            let as_saved = as_saved.iter().map(|s| s.to_string()).collect();
            let found = content_of(part, &as_saved, PreviewFormat::InvPart);
            (found.sha256, found.document)
        };
        let is = |sha: &str, document: &str| (sha.to_string(), document.to_string());
        assert_eq!(of("ab", &[]), is("ab", ""));
        assert_eq!(of("ab@/MemberDocs/x", &[]), is("ab", "/MemberDocs/x"));
        assert_eq!(of("ab@/MemberDocs/x", &["ab@/MemberDocs/x"]), is("ab", ""));
        assert_eq!(
            of("ab@/MemberDocs/x", &["ab@/MemberDocs/y"]),
            is("ab", "/MemberDocs/x")
        );
    }

    #[test]
    fn small_parts_are_not_pushed_out_by_a_huge_one() {
        let meshes = [("scan", 100), ("screw", 2), ("plate", 5)];
        let mesh = composed(&["scan", "screw", "plate", "screw"], &meshes, 20).unwrap();
        assert_eq!(mesh.triangle_count(), 9);
        assert_eq!(
            mesh.left_out,
            Some(LeftOut {
                total: 4,
                too_large: 1,
                failed: 0,
                other_state: 0
            })
        );
        // the same parts in another order: the same choice
        let other = composed(&["screw", "plate", "screw", "scan"], &meshes, 20).unwrap();
        assert_eq!(other.triangle_count(), 9);
        assert_eq!(other.left_out, mesh.left_out);
    }

    #[test]
    fn a_complete_preview_says_nothing_and_failed_parts_are_counted() {
        let meshes = [("screw", 2)];
        let mesh = composed(&["screw", "screw"], &meshes, 4).unwrap();
        assert_eq!((mesh.triangle_count(), mesh.left_out), (4, None));
        let mesh = composed(&["screw", "broken", "screw"], &meshes, 2).unwrap();
        assert_eq!(
            mesh.left_out,
            Some(LeftOut {
                total: 3,
                too_large: 1,
                failed: 1,
                other_state: 0
            })
        );
        // nothing to show: no preview
        assert_eq!(composed(&["screw"], &meshes, 1), None);
        assert_eq!(composed(&["broken"], &meshes, 4), None);
    }

    #[test]
    fn an_empty_sub_assembly_of_an_unsure_state_is_said() {
        let dir = std::env::temp_dir().join(format!("tc-empty-{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("screw");
        std::fs::write(&file, part(2).encode()).unwrap();
        let plan = Plan {
            parts: vec![("screw".into(), nxasm::identity())],
            other_state: 0,
            empty_unsure: 1,
            listed: Listed::default(),
            over_limit: 0,
            key: String::new(),
            part_format: PreviewFormat::InvPart,
        };
        let files = HashMap::from([("screw".to_string(), file)]);
        let built = compose(
            &plan,
            &files,
            &dir.join("assembly.tcm"),
            &dir.join("partial.tcm"),
            Limits::WRITTEN_OUT,
        )
        .unwrap();
        let mesh = Mesh::decode(&std::fs::read(built.unwrap()).unwrap()).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(
            mesh.left_out,
            Some(LeftOut {
                total: 2,
                too_large: 0,
                failed: 0,
                other_state: 1
            })
        );
    }

    #[test]
    fn components_of_another_state_are_counted_by_source() {
        let mut listed = Listed::default();
        let (one, two) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let mut kept = Work(2);
        let a = listed.source(one, "a.ipt".into(), "a.ipt", &mut kept);
        let b = listed.source(two, "b.ipt".into(), "b.ipt", &mut kept);
        assert_eq!(listed.source(one, "a.ipt".into(), "a.ipt", &mut kept), a);
        // nothing more may be kept: counted, not named
        assert_eq!(listed.source(two, "c.ipt".into(), "c.ipt", &mut kept), None);
        let part = |key: &str| (key.to_string(), nxasm::identity());
        listed.of_part = vec![(a, false), (b, true), (b, true), (a, false), (None, true)];
        listed.empty = vec![a];
        let plan = Plan {
            parts: vec![part("x@1"), part("y"), part("y"), part("z"), part("w")],
            other_state: 3,
            empty_unsure: 1,
            over_limit: 0,
            key: String::new(),
            part_format: PreviewFormat::InvPart,
            listed,
        };
        let (a, b) = (a.unwrap(), b.unwrap());
        assert_eq!(tally(&plan, &HashSet::new()), (4, vec![(b, 2), (a, 1)]));
        let as_saved = HashSet::from(["x@1".to_string()]);
        assert_eq!(tally(&plan, &as_saved), (5, vec![(a, 2), (b, 2)]));
    }

    #[test]
    fn work_is_bounded_and_what_is_cut_is_counted() {
        let mut work = Work(5);
        let mut components = vec![0; 3];
        assert_eq!(work.visit(&mut components), 0);
        assert!(work.take(1));
        let mut more = vec![0; 4];
        assert_eq!(work.visit(&mut more), 3);
        assert_eq!(more.len(), 1);
        assert!(!work.take(1));
        // what is refused takes nothing: smaller work is still done
        let mut work = Work(5);
        assert!(!work.take(6));
        assert!(work.take(5));
    }

    #[tokio::test]
    async fn a_part_that_is_too_much_to_keep_is_read_once() {
        let mut parts_read = HashMap::new();
        let (mut work, mut kept) = (Work(MAX_WORK), Work(0));
        let mut reads = 0;
        for _ in 0..50 {
            read_states(&mut parts_read, "abc", &mut work, &mut kept, || {
                reads += 1;
                async { Ok(Arc::new(PartStates::default())) }
            })
            .await
            .unwrap();
        }
        assert_eq!(reads, 1);
        assert!(parts_read["abc"].primary_unsure);
    }

    #[test]
    fn a_plan_ends_at_its_deadline_or_when_nobody_waits() {
        let abandoned = Arc::new(AtomicBool::new(false));
        let mut stop = Stop {
            deadline: Instant::now() + Duration::from_secs(60),
            abandoned: Arc::clone(&abandoned),
        };
        assert!(stop.check().is_ok());
        drop(Abandon(abandoned));
        assert!(stop.check().is_err());
        stop.abandoned = Arc::default();
        stop.deadline = Instant::now();
        assert!(stop.check().is_err());
    }

    #[test]
    fn a_part_is_keyed_by_the_document_of_its_state() {
        let mut states = PartStates::default();
        states
            .documents
            .insert("Short".into(), "/MemberDocs/x".into());
        let key = |state: &str, states: &PartStates| part_key("abc", state, states);
        assert_eq!(key("", &states), ("abc".to_string(), true));
        assert_eq!(
            key("Short", &states),
            ("abc@/MemberDocs/x".to_string(), true)
        );
        assert_eq!(key("Long", &states), ("abc".to_string(), false));
        states.primary_unsure = true;
        assert_eq!(key("", &states), ("abc".to_string(), false));
    }

    #[test]
    fn a_preview_without_parts_has_its_own_key() {
        let plan = Plan {
            parts: ["a", "b"]
                .map(|p| (p.to_string(), nxasm::identity()))
                .to_vec(),
            other_state: 0,
            empty_unsure: 0,
            listed: Listed::default(),
            over_limit: 0,
            key: "0123abcd".into(),
            part_format: PreviewFormat::InvPart,
        };
        let mesh = |name: &str| (name.to_string(), PathBuf::from(name));
        let all = HashMap::from([mesh("a"), mesh("b")]);
        assert_eq!(key_without(&plan.key, &plan, &all), None);
        let one = key_without(&plan.key, &plan, &HashMap::from([mesh("a")])).unwrap();
        let other = key_without(&plan.key, &plan, &HashMap::from([mesh("b")])).unwrap();
        assert_eq!(one.len(), 24);
        assert_ne!(one, other);
    }

    #[test]
    fn instances_written_out_are_the_composed_mesh() {
        let dir = std::env::temp_dir().join(format!("tc-instances-{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("screw");
        std::fs::write(&file, part(2).encode()).unwrap();
        let mut moved = nxasm::identity();
        moved.translation = [10.0, 0.0, 0.0];
        let plan = Plan {
            parts: vec![("screw".into(), nxasm::identity()), ("screw".into(), moved)],
            other_state: 0,
            empty_unsure: 0,
            listed: Listed::default(),
            over_limit: 0,
            key: String::new(),
            part_format: PreviewFormat::InvPart,
        };
        let files = HashMap::from([("screw".to_string(), file)]);
        let build = |limits, name| {
            let target = dir.join(name);
            let built = compose(&plan, &files, &target, &dir.join("partial.tcm"), limits).unwrap();
            std::fs::read(built.unwrap()).unwrap()
        };
        let flat = Mesh::decode(&build(Limits::WRITTEN_OUT, "flat.tcm")).unwrap();
        let scene = Instanced::decode(&build(Limits::INSTANCED, "instanced.tcm")).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!((scene.parts.len(), scene.instances.len()), (1, 2));
        let written = scene.flatten();
        assert_eq!(written.positions, flat.positions);
        assert_eq!(written.indices, flat.indices);
    }

    #[test]
    fn a_preview_without_an_unreadable_part_is_not_kept_as_the_whole_one() {
        let dir = std::env::temp_dir().join(format!("tc-damaged-{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("screw"), part(2).encode()).unwrap();
        std::fs::write(dir.join("damaged"), b"TCMESH01").unwrap();
        let plan = Plan {
            parts: ["screw", "damaged"]
                .map(|p| (p.to_string(), nxasm::identity()))
                .to_vec(),
            other_state: 0,
            empty_unsure: 0,
            listed: Listed::default(),
            over_limit: 0,
            key: String::new(),
            part_format: PreviewFormat::InvPart,
        };
        let files = ["screw", "damaged"]
            .map(|p| (p.to_string(), dir.join(p)))
            .into();
        let target = dir.join("assembly.tcm");
        let built = compose(
            &plan,
            &files,
            &target,
            &dir.join("partial.tcm"),
            Limits::WRITTEN_OUT,
        )
        .unwrap();
        assert_ne!(built.as_deref(), Some(target.as_path()));
        assert!(built.is_some() && !target.exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn equal_sizes_are_chosen_by_content() {
        let limits = |distinct, drawn| Limits {
            distinct,
            drawn,
            instanced: true,
        };
        assert_eq!(
            select(
                &[("b", Some(3)), ("a", Some(3)), ("c", None)],
                limits(3, 30)
            ),
            [false, true, false]
        );
        // further occurrences of a part cost drawn triangles only
        let parts = [("a", Some(3)), ("a", Some(3)), ("a", Some(3))];
        assert_eq!(select(&parts, limits(3, 6)), [true, true, false]);
    }
}
