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
//! * **Bounds:** at most [`MAX_DEPTH`] levels, [`MAX_PLACED`] placed parts
//!   and the triangle `Limits`; an assembly that contains itself
//!   is not entered again.

use std::{
    collections::{HashMap, HashSet},
    io::Read,
    path::PathBuf,
    sync::{Arc, LazyLock, Mutex},
};

use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    auth::Actor,
    error::{AppError, AppResult},
    invplace::{Override, ViewRules},
    invstates::{self, ModelStates},
    mesh::{Instance, Instanced, LeftOut, Mesh, MAX_DRAWN_TRIANGLES, MAX_TRIANGLES},
    nxasm::{self, Kind},
    preview::{PreviewFormat, MAX_PARALLEL},
    services::{access, references},
    AppState,
};

/// Nesting levels of sub-assemblies followed at most.
pub const MAX_DEPTH: usize = 8;
/// Placed parts at most.
pub const MAX_PLACED: usize = 50_000;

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

/// The parts of an assembly with their placements in the assembly.
#[derive(Debug)]
pub struct Plan {
    /// (mesh key, placement in the top assembly): the content hash of the
    /// part file, followed by `@<storage>` for the shape of another model
    /// state (`invstates::member_storage`).
    pub parts: Vec<(String, nxasm::Component)>,
    /// Component names that were not found (or could not be read).
    pub missing: Vec<String>,
    /// Occurrences whose shape in the chosen model state cannot be read;
    /// they are drawn in the shape last saved.
    pub other_state: usize,
    /// Sub-assemblies that are empty in what is shown of them, while that may
    /// not be the model state wanted: nothing of theirs is left to count in
    /// `other_state`.
    pub empty_unsure: usize,
    /// Hex key of everything used (for the cache).
    pub key: String,
    /// The preview format of the parts.
    pub part_format: PreviewFormat,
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
        if !read.insert(file.sha256.clone()) {
            continue;
        }
        let path = st.vault.object_path(&file.sha256)?;
        let document = tokio::task::spawn_blocking(move || crate::catprod::document_of(&path))
            .await
            .map_err(|e| AppError::Other(anyhow::anyhow!("reading the product failed: {e}")))?;
        if let Ok(Some(document)) = document {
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

/// What the file of a blob is (read with seeks, off the async runtime). A
/// SOLIDWORKS or Inventor part has no components; a SOLIDWORKS assembly
/// lists its parts, sub-assemblies resolved; an Inventor assembly lists its
/// parts and sub-assemblies with what its design view `view` (`None`: the
/// active one) says about them, the hidden ones too.
async fn kind_in_view(
    st: &AppState,
    sha256: &str,
    format: &str,
    view: Option<&str>,
    state: Option<&str>,
) -> AppResult<(Kind, bool)> {
    let path = st.vault.object_path(sha256)?;
    let format = format.to_string();
    let view = view.map(str::to_string);
    let state = state.map(str::to_string);
    tokio::task::spawn_blocking(move || {
        if format == "inventor-assembly" {
            return crate::invplace::kind_in(&path, view.as_deref(), state.as_deref())
                .unwrap_or((Kind::Other, true));
        }
        let kind = match format.as_str() {
            "solidworks-part" => Kind::Part(Vec::new()),
            "solidworks-assembly" => solidworks_assembly(&path).unwrap_or(Kind::Other),
            "inventor-part" => Kind::Part(Vec::new()),
            "catia-part" => Kind::Part(Vec::new()),
            "catia-product" => crate::catprod::kind_of(&path).unwrap_or(Kind::Other),
            "creo-part" => Kind::Part(Vec::new()),
            "creo-assembly" => crate::mesh::creo::asm::kind_of(&path).unwrap_or(Kind::Other),
            _ => nxasm::kind_of(&path).unwrap_or(Kind::Other),
        };
        (kind, true)
    })
    .await
    .map_err(|e| AppError::Other(anyhow::anyhow!("reading the assembly failed: {e}")))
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
    tokio::task::spawn_blocking(move || crate::invplace::design_views(&path).ok().flatten())
        .await
        .map_err(|e| AppError::Other(anyhow::anyhow!("reading the design views failed: {e}")))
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
    tokio::task::spawn_blocking(move || crate::invplace::model_states(&path).ok().flatten())
        .await
        .map_err(|e| AppError::Other(anyhow::anyhow!("reading the model states failed: {e}")))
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

/// [`invstates::has_member_documents`] of a stored part, remembered: the
/// content of a hash never changes, and every request asks. A part that cannot
/// be read just now counts as having them (the cautious answer) and is asked
/// again.
async fn has_member_documents(st: &AppState, sha256: &str) -> AppResult<bool> {
    static KNOWN: LazyLock<Mutex<HashMap<String, bool>>> = LazyLock::new(Default::default);
    let known = KNOWN
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(sha256)
        .copied();
    if let Some(known) = known {
        return Ok(known);
    }
    let path = st.vault.object_path(sha256)?;
    let found = tokio::task::spawn_blocking(move || invstates::has_member_documents(&path))
        .await
        .map_err(|e| AppError::Other(anyhow::anyhow!("reading the part failed: {e}")))?;
    let Ok(found) = found else {
        return Ok(true);
    };
    let mut memo = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    memo.insert(sha256.to_string(), found);
    Ok(found)
}

/// The mesh key of the part `sha256` in the model state `state`, and whether
/// that is surely the shape drawn. A part without a readable document of the
/// state is drawn as last saved; so is `[Primary]` of an Inventor part
/// (`inventor`), which may have been saved in another state.
async fn part_key(
    st: &AppState,
    sha256: &str,
    state: &str,
    inventor: bool,
) -> AppResult<(String, bool)> {
    if invstates::is_primary(state) {
        let doubtful = inventor && has_member_documents(st, sha256).await?;
        return Ok((sha256.to_string(), !doubtful));
    }
    let path = st.vault.object_path(sha256)?;
    let state = state.to_string();
    let storage = tokio::task::spawn_blocking(move || {
        invstates::member_storage(&path, &state).ok().flatten()
    })
    .await
    .map_err(|e| AppError::Other(anyhow::anyhow!("reading the part failed: {e}")))?;
    Ok(match storage {
        Some(storage) => (format!("{sha256}@{storage}"), true),
        None => (sha256.to_string(), false),
    })
}

/// Part of the key of every composition: how the parts found are put
/// together. A new number when that changes (the previews of the parts stay).
/// 2: parts that do not fit are chosen by size and counted in the mesh.
const COMPOSE_RULES: &[u8] = b"\0compose-rules:2";

/// Part of the key of every Inventor composition: the rules by which files
/// and design views become a preview. A new number when they change, so that
/// no preview composed by the old rules is shown (the previews of the parts
/// stay). 2: the design views apply to the components inside sub-assemblies
/// (#649, #651). 3: model states (#650, #654). 4: parts in the shape of
/// their model state.
const INVENTOR_RULES: &[u8] = b"\0inventor-rules:4";

/// The parts of the assembly `sha256` (a file of `revision_id` in the
/// format `format`), or `None` when it is no assembly. `view`: the design
/// view of an Inventor assembly to show instead of the active one (checked
/// by `checked_view`: one of the file's own views, else 400). A
/// sub-assembly shows the design view the one above links it to, without a
/// link its primary view (everything).
pub async fn plan(
    st: &AppState,
    actor: &Actor,
    revision_id: Uuid,
    sha256: &str,
    format: &str,
    view: Option<&str>,
    state: Option<&str>,
) -> AppResult<Option<Plan>> {
    let Some(family) = Family::of(format) else {
        return Ok(None);
    };
    let view = checked_view(st, sha256, format, view).await?;
    let state = checked_state(st, sha256, format, state).await?;
    let (top, exact) = kind_in_view(st, sha256, format, view.as_deref(), state.as_deref()).await?;
    let Kind::Assembly(top) = top else {
        return Ok(None);
    };
    let identity = nxasm::identity();
    let mut plan = Plan {
        parts: Vec::new(),
        missing: Vec::new(),
        other_state: 0,
        empty_unsure: 0,
        key: String::new(),
        part_format: family.part_format(),
    };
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
        top,
        identity,
        revision_id,
        vec![sha256.to_string()],
        Vec::new(),
        ViewRules::default(),
        !exact,
    )];
    while let Some((components, parent, revision, path, overrides, rules, unsure)) = stack.pop() {
        let above = rules.by_component();
        let found = if family == Family::Catia {
            resolve_catia(st, actor, revision, &components).await?
        } else {
            let keys: Vec<String> = components.iter().map(|c| family.key(c)).collect();
            resolve(&st.db, actor, revision, &keys).await?
        };
        // by content, design view and model state
        let mut kinds: HashMap<(String, String, String), (Kind, bool)> = HashMap::new();
        let mut keys_of: HashMap<(String, String), (String, bool)> = HashMap::new();
        for c in components.iter().rev() {
            // hidden by the design view of a level above or of this assembly
            let rules = ViewRules::passed_down(&above, c);
            if rules.is_hidden() {
                continue;
            }
            let placement = Override::pose(&overrides, c).within(&parent);
            let Some(file) = found.get(&family.key(c)) else {
                plan.missing.push(c.name.clone());
                hasher.update(b"\0missing:");
                hasher.update(c.name.as_bytes());
                continue;
            };
            hasher.update(b"\0");
            hasher.update(file.sha256.as_bytes());
            if !family.accepts(&file.format) || path.contains(&file.sha256) {
                plan.missing.push(c.name.clone());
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
                let k = kind_in_view(st, &shown.0, &file.format, Some(&shown.1), Some(&shown.2))
                    .await?;
                kinds.insert(shown.clone(), k);
            }
            // a part may hold components besides its own bodies
            let (own, children, exact) = match kinds.get(&shown) {
                Some((Kind::Part(children), exact)) => (true, children, *exact),
                Some((Kind::Assembly(children), exact)) => (false, children, *exact),
                _ => {
                    plan.missing.push(c.name.clone());
                    continue;
                }
            };
            if own {
                if plan.parts.len() >= MAX_PLACED {
                    plan.missing.push(c.name.clone());
                } else {
                    let wanted = (file.sha256.clone(), component_state.to_string());
                    if !keys_of.contains_key(&wanted) {
                        let key =
                            part_key(st, &wanted.0, &wanted.1, family == Family::Inventor).await?;
                        keys_of.insert(wanted.clone(), key);
                    }
                    if let Some((key, readable)) = keys_of.get(&wanted) {
                        hasher.update(key.as_bytes());
                        if unsure || !readable {
                            plan.other_state += 1;
                            // the note is part of the mesh: not the one without it
                            hasher.update(b"\0other-state");
                        }
                        plan.parts.push((key.clone(), placement.clone()));
                    }
                }
            }
            if !own && children.is_empty() && (unsure || !exact) {
                hasher.update(b"\0other-state");
                plan.empty_unsure += 1;
            }
            if !children.is_empty() {
                if path.len() < MAX_DEPTH {
                    let mut deeper = path.clone();
                    deeper.push(file.sha256.clone());
                    let below = Override::passed_down(&overrides, c);
                    stack.push((
                        children.clone(),
                        placement,
                        file.revision_id,
                        deeper,
                        below,
                        rules,
                        unsure || !exact,
                    ));
                } else {
                    plan.missing.push(c.name.clone());
                }
            }
        }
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
) -> AppResult<Option<PathBuf>> {
    let Some(mut plan) = plan(st, actor, revision_id, sha256, format, view, state).await? else {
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
        .filter(|(part, _)| as_saved.contains(part))
        .count();
    // a part can have been counted already
    plan.other_state = plan.other_state.min(plan.parts.len());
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
    let mut failed = parts.iter().filter(|(_, size)| size.is_none()).count();
    let too_large = parts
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
            total: (plan.parts.len() + plan.empty_unsure) as u32,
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
            missing: Vec::new(),
            other_state: 0,
            empty_unsure: 0,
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
            missing: Vec::new(),
            other_state: 0,
            empty_unsure: 1,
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
    fn a_preview_without_parts_has_its_own_key() {
        let plan = Plan {
            parts: ["a", "b"]
                .map(|p| (p.to_string(), nxasm::identity()))
                .to_vec(),
            missing: Vec::new(),
            other_state: 0,
            empty_unsure: 0,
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
            missing: Vec::new(),
            other_state: 0,
            empty_unsure: 0,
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
            missing: Vec::new(),
            other_state: 0,
            empty_unsure: 0,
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
