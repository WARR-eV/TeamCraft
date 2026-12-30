//! Autodesk Inventor assemblies (`.iam`): which files are placed where (see
//! `docs/src/research/inventor-display-preview.md`).
//!
//! * The stream `UFRxDoc` holds the table of referenced files (the author's
//!   absolute path and a file id per file) and one record per occurrence:
//!
//!   ```text
//!   u32 0 | u32 file id | u32 occurrence id | u32 number | u32 instance
//!   | u32 n, n × UTF-16 title | 6 × 00, 0x80 | flags | …
//!   ```
//!
//!   In the older sample files every record carries its title, and flag
//!   `0x40` means *not visible*. Since Inventor 2024 a title is stored only
//!   for some records (#649; `n` = 0 for the others; all or none of a file
//!   can have one), and the flag marks components with the BOM structure
//!   *Reference*, which are visible; what is hidden is said by the design
//!   view shown (below). The stream starts with the `u16` number of its
//!   layout (`VIEWS_SINCE`), which tells the two apart.
//!
//!   The records are followed by property blocks that are not walked here,
//!   so they are found by scanning for exactly this shape with known ids.
//!   Each block holds the occurrence's name record `01 05 01 00 00 00 05`
//!   (u32 n, n × UTF-16) and, 31 bytes after its end, the record
//!   `01 07 01 00 00 00 07` whose byte is 1 for a suppressed occurrence
//!   (the layout `invasm` reads too; at that place in 2 564 of 2 565
//!   occurrences of the sample set). Suppressed occurrences are left out.
//!   A public description of the blocks says that a record can start with 0
//!   instead of 1; such a record counts too (no file with one was seen).
//! * The segment `AmRxSegment` holds one section of class `232792BC` per
//!   occurrence: `u32 0, u16, u32 ref, [u32 0x203]`, a packed 4 × 4 matrix
//!   and a 124-byte tail with the occurrence id at offset 112 and its
//!   persistent key at offset 120. The matrix
//!   maps component to assembly coordinates as `p' = R·p + t` (column
//!   vectors, centimetres). Its mask has two bits per element (low half:
//!   one, high half: zero; both: minus one); elements without a bit follow
//!   as `f64`.
//!
//! * Flexible sub-assemblies are re-posed by their parent: a section of class
//!   `F17A4562` (`u32 0, u16`, an array of occurrence ids from this assembly
//!   down to the sub-assembly, an array of section refs `(index + 1) | 1 << 31`)
//!   points to sections of class `2238DCC5` (`u32 0, u16, u32 key, u32 kind,
//!   [u32 0x203]`, a packed matrix, 120 bytes): kind 2 replaces the local
//!   placement of the child with that key. Kind 1 (positional
//!   representations, empty path) is not applied.
//!
//! * The segment `DesignViewSegment` lists the design views (class
//!   `328FC2EA`: `u32 0, u16`, an array of refs to the views, the name of the
//!   active view). A view (class `9DC2A241`: `u32 0, u16`, its name, an array
//!   of refs) points to its camera and to what it says about components, one
//!   section each:
//!
//!   ```text
//!   71C22321: u32 0, u16 | path | u8: 0 hidden, 1 shown
//!   D4DDE1F5: u32 0, u16 | path | name of a design view of the component's
//!             own file, the one it shows | refs to more such sections | u8
//!   ```
//!
//!   A path is an array of occurrence ids from this assembly down: `[41]` a
//!   component of the top level, `[120, 129]` the component 129 inside the
//!   sub-assembly 120. Up to release 2023 it is a section of its own (class
//!   `216B3A55`: `u32 0, u16`, the array) and a ref to it stands in its
//!   place. Paths to components deleted since stay in the file and are
//!   ignored (#651). A sub-assembly without a link shows its primary view:
//!   everything. The primary view ([`PRIMARY_VIEW`]) is built in, hides
//!   nothing and is not among the stored views.
//!
//!   When several views say something about one component, the outermost
//!   assembly's counts ([`ViewRules`]): a component its own assembly hides
//!   can be shown by the one above. The preview applies the active view, or
//!   another one chosen in the viewer ([`design_views`], [`kind_in_view`]).
//!   Sources and what is not verified:
//!   `docs/src/research/inventor-model-states.md`.
//!
//! A file with several model states holds a document per state that was used
//! (`invstates::members`), each with an `AmRxSegment`, and in `UFRxDoc` with a
//! file table and occurrence records of its own. Only the one of the state
//! active at the last save is up to date: it says which components there are.
//! Where they are can differ from state to state (`Assembly::placed_in`).
//!
//! Sub-assemblies are files of their own; `services::assemblies` resolves
//! them and composes the placements, applying the overrides and the design
//! views on the way down ([`Overrides::pose`], [`Overrides::passed_down`],
//! [`ViewRules::passed_down`]).
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::unreachable
)]

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{self, Read, Seek};
use std::path::Path;

use crate::invpart::{self, f64_at, u16_at, u32_at};
use crate::invstates::{self, ModelStates};
use crate::nxasm::{Component, Kind};

/// The segment with the occurrence placements.
pub const PLACEMENTS: &str = "AmRxSegment";
/// The layout of `UFRxDoc` since which the design views say what is hidden:
/// 15 in every assembly saved by Inventor 2024 to 2027 seen, 12 in those of
/// 2019 to 2021.
const VIEWS_SINCE: u16 = 15;
/// Occurrence placement section.
const OCCURRENCE: u32 = 0x2327_92BC;
/// A set of overrides: a path of occurrence ids and refs to overrides.
const OVERRIDE_SET: u32 = 0xF17A_4562;
/// One override: child key, kind, placement.
const OVERRIDE: u32 = 0x2238_DCC5;
/// The override kind that re-poses a child of a flexible sub-assembly.
const REPOSE: u32 = 2;
/// Overrides of one file at most; a file with more is not shown in previews
/// (no component would surely be where it belongs).
const MAX_OVERRIDES: usize = 100_000;
/// Longer override paths lead below every level a preview walks into.
const MAX_OVERRIDE_PATH: usize = 32;
/// The segment with the design views (view representations).
const DESIGN_VIEWS: &str = "DesignViewSegment";
/// The list of design views, with the name of the active one.
const VIEW_LIST: u32 = 0x328F_C2EA;
/// One design view: its name, refs to its camera and to what it says about
/// components.
const VIEW: u32 = 0x9DC2_A241;
/// A component a design view hides or shows: its path, then 0 or 1.
const VIEW_ENTRY: u32 = 0x71C2_2321;
/// A component that shows a design view of its own file: its path, the name
/// of that view, refs to more sections of these two classes.
const VIEW_LINK: u32 = 0xD4DD_E1F5;
/// The path of such a component up to release 2023, a section of its own.
const VIEW_PATH: u32 = 0x216B_3A55;
/// The design view every Inventor assembly has: built in and locked, it
/// hides nothing.
pub const PRIMARY_VIEW: &str = "[Primary]";
/// Design views read at most.
const MAX_VIEWS: usize = 1_000;
/// Longest path of occurrence ids read (the preview enters 8 levels).
const MAX_VIEW_PATH: usize = 32;
/// Bytes of entries and links read for all design views of a file together
/// at most (one takes about 30 bytes).
const MAX_VIEW_DATA: usize = 16 * 1024 * 1024;
/// The name record and the suppression record of an occurrence's block,
/// without their first byte (1; 0 is accepted too, see [`is_record`]).
const NAME_RECORD: [u8; 6] = [5, 1, 0, 0, 0, 5];
const SUPPRESSION_RECORD: [u8; 6] = [7, 1, 0, 0, 0, 7];
/// Bytes from the end of the name record to the suppression record.
const SUPPRESSION_AFTER_NAME: usize = 31;
/// Longest property block searched for the records.
const MAX_BLOCK: usize = 4096;
/// Length of the tail after the matrix.
const TAIL: usize = 124;
/// Largest `UFRxDoc` read (the biggest seen: 620 KiB).
const MAX_DOC: u64 = 16 * 1024 * 1024;
/// Largest placement segment inflated.
const MAX_SEGMENT: u64 = 256 * 1024 * 1024;
/// The file table starts within this many bytes (seen: about 2 KiB).
const TABLE_WITHIN: usize = 64 * 1024;
/// Longest text read (UTF-16 code units).
const MAX_TEXT: usize = 4096;
/// Inventor lengths are centimetres.
const TO_MM: f64 = 10.0;

/// A referenced file of the table.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct FileRef {
    id: u32,
    path: String,
}

/// An occurrence record of `UFRxDoc`.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Record {
    file: u32,
    id: u32,
    /// Flag `0x40` is not set.
    flag: bool,
    /// The record carries its title.
    titled: bool,
    suppressed: bool,
    /// Where the record starts and where its header ends.
    start: usize,
    end: usize,
}

/// A placed occurrence of an Inventor assembly.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Occurrence {
    /// The model state the occurrence shows of its component in the state of
    /// its assembly; empty: the component's `[Primary]`.
    pub state: String,
    /// The occurrence id (paths of overrides use it).
    pub id: u32,
    /// The persistent key (overrides of a parent name the child by it).
    pub key: u32,
    /// Poses for components below this one, paths relative to its children.
    pub overrides: Vec<Override>,
    /// What the design view shown says about this component and those below
    /// it, paths from this component down.
    pub rules: ViewRules,
}

/// What design views say about an assembly or a component and what is below
/// it: paths of occurrence ids from there down, an empty path stands for
/// the place itself. For one place the first entry and the first link count:
/// those of the outermost assembly come first.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ViewRules {
    pub entries: Vec<ViewEntry>,
    pub links: Vec<ViewLink>,
}

impl ViewRules {
    /// The size of the rules, in records.
    pub fn weight(&self) -> usize {
        let links = self.links.iter().map(|l| 1 + l.view.len() / 256);
        self.entries.len() + links.sum::<usize>()
    }
}

/// A component a design view hides, or shows although the view of an
/// assembly further down hides it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct ViewEntry {
    pub path: Vec<u32>,
    pub hidden: bool,
}

/// A component that shows a design view of its own file.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ViewLink {
    pub path: Vec<u32>,
    /// The name of the view in the component's file.
    pub view: String,
}

impl ViewRules {
    /// Whether the place itself is hidden.
    pub fn is_hidden(&self) -> bool {
        self.entries
            .iter()
            .find(|e| e.path.is_empty())
            .is_some_and(|e| e.hidden)
    }

    /// The design view the place itself shows; without a link its primary
    /// view.
    pub fn view(&self) -> &str {
        self.links
            .iter()
            .find(|l| l.path.is_empty())
            .map_or(PRIMARY_VIEW, |l| l.view.as_str())
    }

    /// The rules of every component of the next level some path leads to or
    /// through, by occurrence id.
    pub fn by_component(self) -> HashMap<u32, ViewRules> {
        let mut out: HashMap<u32, ViewRules> = HashMap::new();
        for ViewEntry { path, hidden } in self.entries {
            if let Some((id, rest)) = path.split_first() {
                let path = rest.to_vec();
                out.entry(*id)
                    .or_default()
                    .entries
                    .push(ViewEntry { path, hidden });
            }
        }
        for ViewLink { path, view } in self.links {
            if let Some((id, rest)) = path.split_first() {
                let path = rest.to_vec();
                out.entry(*id)
                    .or_default()
                    .links
                    .push(ViewLink { path, view });
            }
        }
        out
    }

    /// The rules for the component `child`: those of the levels above that
    /// lead to it or through it (`above`: [`ViewRules::by_component`] of its
    /// assembly's own rules), then what the view shown of its assembly says.
    pub fn passed_down(above: &HashMap<u32, ViewRules>, child: &Component) -> ViewRules {
        let Some(occurrence) = child.occurrence.as_ref() else {
            return ViewRules::default();
        };
        let mut out = above.get(&occurrence.id).cloned().unwrap_or_default();
        out.entries.extend(occurrence.rules.entries.iter().cloned());
        out.links.extend(occurrence.rules.links.iter().cloned());
        out
    }
}

/// A pose a parent assembly gives a component further down.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Override {
    /// Occurrence ids from the current level down to the sub-assembly whose
    /// child is re-posed; empty: a child of the current level.
    pub path: Vec<u32>,
    /// The key of the re-posed child.
    pub key: u32,
    /// Rotation (row convention) and translation (mm) replacing the child's.
    pub rotation: [[f64; 3]; 3],
    pub translation: [f64; 3],
}

/// The overrides of one assembly, looked up per component: the place each
/// re-poses, and those that lead further down, both in the order given.
#[derive(Debug, Default)]
pub struct Overrides<'a> {
    /// The first override for each child of the current level.
    poses: HashMap<u32, &'a Override>,
    /// Those that lead through a sub-assembly, by its occurrence id.
    below: HashMap<u32, Vec<&'a Override>>,
}

impl<'a> Overrides<'a> {
    pub fn new(overrides: &'a [Override]) -> Self {
        let mut out = Overrides::default();
        for o in overrides {
            match o.path.first() {
                None => {
                    out.poses.entry(o.key).or_insert(o);
                }
                Some(&id) => out.below.entry(id).or_default().push(o),
            }
        }
        out
    }

    /// The local placement of `child` with the first override for it (the
    /// outermost assembly's, as they come first): the placement only, without
    /// what the occurrence carries.
    pub fn pose(&self, child: &Component) -> Component {
        let found = child
            .occurrence
            .as_ref()
            .and_then(|occurrence| self.poses.get(&occurrence.key));
        let (rotation, translation) = found.map_or((child.rotation, child.translation), |o| {
            (o.rotation, o.translation)
        });
        Component {
            name: child.name.clone(),
            rotation,
            translation,
            layer: child.layer,
            occurrence: None,
            document: child.document.clone(),
        }
    }

    /// Those that lead through the occurrence `id`, as its children see them.
    fn passed_on(&self, id: u32) -> Vec<Override> {
        self.below
            .get(&id)
            .into_iter()
            .flatten()
            .map(|o| Override {
                path: o.path.get(1..).unwrap_or_default().to_vec(),
                ..(*o).clone()
            })
            .collect()
    }

    /// How many overrides [`Overrides::passed_down`] gives for `child`.
    pub fn count_below(&self, child: &Component) -> usize {
        child.occurrence.as_ref().map_or(0, |occurrence| {
            let above = self.below.get(&occurrence.id).map_or(0, Vec::len);
            above + occurrence.overrides.len()
        })
    }

    /// The overrides for the children of the sub-assembly `child`: those of
    /// the levels above that lead through it, then its own.
    pub fn passed_down(&self, child: &Component) -> Vec<Override> {
        let Some(occurrence) = child.occurrence.as_ref() else {
            return Vec::new();
        };
        let mut out = self.passed_on(occurrence.id);
        out.extend(occurrence.overrides.iter().cloned());
        out
    }
}

/// The placement of an occurrence: matrix and persistent key.
#[derive(serde::Serialize, serde::Deserialize)]
struct Placement {
    matrix: [[f64; 4]; 4],
    key: u32,
}

/// The design views (view representations) of an Inventor assembly: their
/// names, what each says about the components, and the view that was active
/// when the file was saved.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DesignViews {
    /// The active view; `None` when the file names none of `views` (the
    /// assembly is then shown like in its primary view).
    pub active: Option<String>,
    /// The primary view first, then the stored ones in their order.
    pub views: Vec<DesignView>,
}

/// One design view.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DesignView {
    pub name: String,
    /// What it says about the components (entries sorted, each once);
    /// paths to components that are no longer in the assembly are left out.
    pub rules: ViewRules,
}

impl DesignView {
    /// How many components of the top level the view hides (not those it
    /// hides inside sub-assemblies).
    pub fn hidden_components(&self) -> usize {
        self.rules
            .entries
            .iter()
            .filter(|e| e.hidden && e.path.len() == 1)
            .count()
    }
}

impl DesignViews {
    /// The view `name`, if the file has one of that name.
    pub fn get(&self, name: &str) -> Option<&DesignView> {
        self.views.iter().find(|v| v.name == name)
    }

    /// The name of the view the assembly is shown in when nobody chooses
    /// one: the active view, else the primary one.
    pub fn default_view(&self) -> &str {
        self.active.as_deref().unwrap_or(PRIMARY_VIEW)
    }

    /// What the view `name` says (without a name, [`Self::default_view`]);
    /// nothing for a name the file does not have, like the primary view.
    fn rules(&self, name: Option<&str>) -> ViewRules {
        self.get(name.unwrap_or_else(|| self.default_view()))
            .map(|v| v.rules.clone())
            .unwrap_or_default()
    }

    /// Leaves out what is said about components that are no longer in the
    /// assembly: views keep the paths of deleted ones.
    fn keep_current(&mut self, occurrences: &[Record]) {
        let ids: HashSet<u32> = occurrences.iter().map(|o| o.id).collect();
        let current = |path: &[u32]| path.first().is_some_and(|id| ids.contains(id));
        for view in &mut self.views {
            view.rules.entries.retain(|entry| current(&entry.path));
            view.rules.links.retain(|link| current(&link.path));
        }
    }
}

/// What an Inventor file is for the preview: an assembly with its
/// components (file name and placement) as the design view `view` shows
/// them, or something else. Without a name the active view, with one the
/// file does not have the primary view; files whose design views are not
/// read have only the one state they were saved in.
///
/// Hidden components are listed too, marked by their rules
/// ([`ViewRules::is_hidden`]): the design view of an assembly above can show
/// them.
pub fn kind_in_view(path: &Path, view: Option<&str>) -> io::Result<Kind> {
    kind_in(path, view, None).map(|(kind, _)| kind)
}

/// [`kind_in_view`] in the model state `state` (`None`: the one active at
/// the last save; empty: `[Primary]`), and whether that state is what is
/// shown: `false` when the file does not offer it, or has states that cannot
/// be read – the components are then those of the last save.
pub fn kind_in(path: &Path, view: Option<&str>, state: Option<&str>) -> io::Result<(Kind, bool)> {
    Ok(match Stored::open(path)? {
        Some(stored) if !stored.too_large() => stored.kind(view, state),
        _ => (Kind::Other, true),
    })
}

/// The visible components of an assembly (bytes of the whole file);
/// `None` when it is no Inventor assembly.
pub fn components(data: &[u8]) -> Option<Vec<Component>> {
    components_in_view(data, None)
}

/// [`components`] as the design view `view` shows them.
pub fn components_in_view(data: &[u8], view: Option<&str>) -> Option<Vec<Component>> {
    let mut ole = cfb::CompoundFile::open(io::Cursor::new(data)).ok()?;
    let mut components = components_in(&mut ole, view, None)
        .ok()
        .flatten()?
        .components;
    components.retain(|c| c.occurrence.as_ref().is_some_and(|o| !o.rules.is_hidden()));
    Some(components)
}

/// The design views of an Inventor assembly file, the primary one first;
/// `None` for other files, for assemblies whose occurrence records all have
/// a title (their design views are not used) and for an unreadable view
/// segment.
pub fn design_views(path: &Path) -> io::Result<Option<DesignViews>> {
    let file = io::BufReader::new(std::fs::File::open(path)?);
    let Ok(mut ole) = cfb::CompoundFile::open(file) else {
        return Ok(None);
    };
    views_in(&mut ole)
}

/// [`design_views`] of the bytes of a whole file.
pub fn design_views_of(data: &[u8]) -> Option<DesignViews> {
    let mut ole = cfb::CompoundFile::open(io::Cursor::new(data)).ok()?;
    views_in(&mut ole).ok().flatten()
}

/// The parts of an assembly the preview needs: placements, overrides, the
/// file table and the occurrence records.
#[derive(serde::Serialize, serde::Deserialize)]
struct Assembly {
    /// Those of the document saved last, with every occurrence there is.
    current: Placed,
    /// Those of the main document, when that is not the one saved last.
    main: Option<Placed>,
    /// Those of the member documents of the other model states, by state.
    members: HashMap<String, Placed>,
    /// The storage of the document saved last, when it is a member document.
    saved: Option<String>,
    files: Vec<FileRef>,
    /// Files only the main document still names; the one saved last places
    /// them nowhere.
    former: Vec<String>,
    occurrences: Vec<Record>,
    /// An occurrence section could not be read: some occurrence is missing.
    skipped: bool,
    /// The model states of a file that has several.
    states: Option<ModelStates>,
    /// There are more overrides than are read ([`MAX_OVERRIDES`]).
    cut: bool,
    /// The number of the layout of `UFRxDoc`.
    layout: u16,
}

/// Where one document of the file places its occurrences.
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Placed {
    placements: HashMap<u32, Placement>,
    overrides: Vec<Override>,
}

impl Assembly {
    /// The document whose placements the model state `state` shows, with the
    /// one saved last for what it lacks. Placements can differ from state to
    /// state, and only the document saved last is up to date: a member
    /// document that lacks a component its state shows was written before
    /// that component was added and is not used.
    fn placed_in(&self, state: Option<&invstates::ModelState>) -> &Placed {
        let main = self.main.as_ref().unwrap_or(&self.current);
        let (Some(state), Some(states)) = (state, &self.states) else {
            return &self.current;
        };
        if states.shown(None).is_some_and(|s| s.name == state.name) {
            return &self.current;
        }
        self.members
            .get(&state.name)
            .filter(|own| {
                self.occurrences
                    .iter()
                    .all(|o| state.suppresses(o.id) || own.placements.contains_key(&o.id))
            })
            .unwrap_or(main)
    }

    /// Every document that is kept.
    fn documents(&self) -> impl Iterator<Item = &Placed> {
        std::iter::once(&self.current)
            .chain(&self.main)
            .chain(self.members.values())
    }

    /// Whether the design views say what is hidden, not flag 0x40: the
    /// layout is that of Inventor 2024 or later, or some record has no
    /// title. The older files the flag was checked with have a title in
    /// every record.
    fn views_decide(&self) -> bool {
        self.layout >= VIEWS_SINCE || self.occurrences.iter().any(|o| !o.titled)
    }
}

fn assembly_in<F: Read + Seek>(ole: &mut cfb::CompoundFile<F>) -> io::Result<Option<Assembly>> {
    let Some(segment) = invpart::segment(ole, PLACEMENTS, MAX_SEGMENT)? else {
        return Ok(None);
    };
    let (placed, overrides, skipped) = placements(&segment)?;
    let mut left = MAX_SEGMENT.saturating_sub(segment.len());
    drop(segment);
    let cut = overrides.is_none();
    let main = Placed {
        placements: placed,
        overrides: overrides.unwrap_or_default(),
    };
    let Ok(doc) = invpart::read_stream(ole, Path::new("/UFRxDoc"), MAX_DOC) else {
        return Ok(None);
    };
    let layout = u16_at(&doc, 0).unwrap_or(0);
    let states = invstates::read(&doc);
    let members = invstates::members(ole, &doc, states.as_ref());
    let mut saved = None;
    let mut others = HashMap::new();
    let mut kept = main.overrides.len();
    for member in &members {
        let Some((own, own_skipped)) = member_placed(ole, &member.storage, &mut left) else {
            continue;
        };
        if member.saved {
            saved = Some((member, own, own_skipped));
        } else if !own_skipped {
            // together no more than one document may have
            kept = kept.saturating_add(own.overrides.len());
            if kept <= MAX_OVERRIDES {
                others.insert(member.state.clone(), own);
            }
        }
    }
    let Some((main_files, end)) = file_table(&doc) else {
        return Ok(None);
    };
    // the document saved last says what the assembly consists of
    let read = saved.and_then(|(member, own, own_skipped)| {
        let section = doc.get(member.section.clone())?;
        let (files, end) = file_table(section)?;
        let known: HashSet<u32> = own.placements.keys().copied().collect();
        let occurrences = occurrences(section, end, &files, &known);
        (!own_skipped && occurrences.len() == known.len())
            .then(|| (member.storage.clone(), own, files, occurrences))
    });
    let assembly = match read {
        Some((document, current, files, occurrences)) => {
            let now: HashSet<String> = files.iter().map(|f| own_key(&f.path)).collect();
            let former = main_files
                .iter()
                .filter(|f| !now.contains(&own_key(&f.path)))
                .map(|f| file_name(&f.path).to_string())
                .collect();
            Assembly {
                current,
                main: (!skipped && !cut).then_some(main),
                members: others,
                saved: Some(document),
                files,
                former,
                occurrences,
                skipped: false,
                states,
                cut: false,
                layout,
            }
        }
        None => {
            let known: HashSet<u32> = main.placements.keys().copied().collect();
            Assembly {
                occurrences: occurrences(&doc, end, &main_files, &known),
                current: main,
                main: None,
                members: others,
                saved: None,
                files: main_files,
                former: Vec::new(),
                skipped,
                states,
                cut,
                layout,
            }
        }
    };
    let placed: HashSet<u32> = assembly.current.placements.keys().copied().collect();
    let states = assembly
        .states
        .clone()
        .and_then(|s| s.complete(|id| placed.contains(&id)));
    Ok(Some(Assembly { states, ..assembly }))
}

/// How a file is looked up by the name at the end of its path.
fn own_key(path: &str) -> String {
    crate::cadrefs::count_key(file_name(path))
}

/// The placements of the member document in the storage `document`, and
/// whether one of them could not be read; `None` without a readable segment,
/// with too many overrides, or when `left` (the bytes that may still be
/// inflated for the whole file) does not suffice.
fn member_placed<F: Read + Seek>(
    ole: &mut cfb::CompoundFile<F>,
    document: &str,
    left: &mut u64,
) -> Option<(Placed, bool)> {
    let Ok(found) = invpart::segment_in(ole, document, PLACEMENTS, *left) else {
        // how much was inflated is not known
        *left = 0;
        return None;
    };
    let segment = found?;
    *left = left.saturating_sub(segment.len());
    let (placements, overrides, skipped) = placements(&segment).ok()?;
    let overrides = overrides?;
    Some((
        Placed {
            placements,
            overrides,
        },
        skipped,
    ))
}

/// The design views of an assembly (see [`design_views`]).
fn views_in<F: Read + Seek>(ole: &mut cfb::CompoundFile<F>) -> io::Result<Option<DesignViews>> {
    let assembly = assembly_in(ole)?;
    Ok(assembly.and_then(|a| views_of(ole, &a)))
}

/// The design views of `assembly`, the contents of `ole`; `None` when they do
/// not say what is hidden ([`Assembly::views_decide`]) or the view segment is
/// missing or unreadable.
fn views_of<F: Read + Seek>(
    ole: &mut cfb::CompoundFile<F>,
    assembly: &Assembly,
) -> Option<DesignViews> {
    if !assembly.views_decide() {
        return None;
    }
    // those of the document saved last: other copies can lag behind
    let saved = assembly.saved.as_deref().and_then(|document| {
        invpart::segment_in(ole, document, DESIGN_VIEWS, MAX_SEGMENT)
            .ok()
            .flatten()
    });
    let segment = match saved {
        Some(segment) => segment,
        None => invpart::segment(ole, DESIGN_VIEWS, MAX_SEGMENT)
            .ok()
            .flatten()?,
    };
    let mut views = read_views(&segment)?;
    views.keep_current(&assembly.occurrences);
    Some(views)
}

/// Where one file of an assembly's table is placed, over all its model states.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FileUse {
    /// The file has an occurrence, suppressed or not.
    pub placed: bool,
    /// In how many model states an occurrence of it is not suppressed; 0 for
    /// a file with one state.
    pub states: usize,
}

/// Where the files of an assembly's table are placed (see [`file_uses`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FileUses {
    /// The name of the model state active at the last save, where it can be
    /// told.
    pub saved: Option<String>,
    /// The file has several model states.
    pub several: bool,
    /// Every occurrence of every state is known with its file.
    pub complete: bool,
    /// By the file's lookup key (`cadrefs::count_key`).
    pub files: HashMap<String, FileUse>,
}

fn uses_in<F: Read + Seek>(ole: &mut cfb::CompoundFile<F>) -> io::Result<Option<FileUses>> {
    let several = !invstates::member_keys(ole).is_empty();
    let Some(assembly) = assembly_in(ole)? else {
        return Ok(None);
    };
    let doc = invpart::read_stream(ole, Path::new("/UFRxDoc"), MAX_DOC)?;
    let section = invstates::members(ole, &doc, invstates::read(&doc).as_ref())
        .into_iter()
        .find(|m| assembly.saved.as_ref() == Some(&m.storage))
        .and_then(|m| doc.get(m.section))
        .unwrap_or(&doc);
    // every state, also those that cannot be drawn from the main document
    let states = invstates::read(&doc);
    if states.is_none() && several {
        return Ok(None);
    }
    let mut complete = !assembly.skipped
        && assembly.occurrences.len() >= assembly.current.placements.len()
        && assembly.occurrences.iter().all(|o| o.file != 0)
        && states.as_ref().is_none_or(|s| {
            s.clone()
                .complete(|id| assembly.current.placements.contains_key(&id))
                .is_some_and(|c| c.states.len() == s.states.len())
        });
    let mut of_file: HashMap<u32, Vec<u32>> = HashMap::new();
    for o in &assembly.occurrences {
        of_file.entry(o.file).or_default().push(o.id);
    }
    let mut files: HashMap<String, FileUse> = HashMap::new();
    for f in &assembly.files {
        let own = of_file.get(&f.id).map_or(&[][..], Vec::as_slice);
        let used = states.as_ref().map_or(0, |s| {
            s.states
                .iter()
                .filter(|state| own.iter().any(|&id| !state.suppresses(id)))
                .count()
        });
        let entry = files
            .entry(crate::cadrefs::count_key(file_name(&f.path)))
            .or_default();
        entry.placed |= !own.is_empty();
        entry.states = entry.states.max(used);
    }
    for name in &assembly.former {
        files.entry(crate::cadrefs::count_key(name)).or_default();
    }
    // the file table also says how often each file is placed: one it places
    // and no occurrence was found for is not known to be unused
    complete &= crate::invasm::descriptor_counts(section)
        .iter()
        .filter(|(_, count)| *count > 0)
        .all(|(name, _)| {
            files
                .get(&crate::cadrefs::count_key(name))
                .is_some_and(|f| f.placed)
        });
    Ok(Some(FileUses {
        saved: states.as_ref().and_then(|s| s.active().map(str::to_string)),
        several: states.is_some(),
        complete,
        files,
    }))
}

/// Where the files of an assembly are placed over all its model states, so
/// that a part the saved state does not count is not taken for unused. `None`
/// for other files and where it cannot be told.
pub fn file_uses(path: &Path) -> io::Result<Option<FileUses>> {
    let file = io::BufReader::new(std::fs::File::open(path)?);
    let Ok(mut ole) = cfb::CompoundFile::open(file) else {
        return Ok(None);
    };
    uses_in(&mut ole)
}

/// What [`components_in`] reads.
struct Found {
    components: Vec<Component>,
    /// The model state asked for is what is shown.
    exact: bool,
    /// The assembly is empty because everything in it is suppressed.
    all_suppressed: bool,
}

/// An assembly file as read once: every design view and model state is shown
/// from this without reading the file again.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Stored {
    assembly: Assembly,
    views: Option<DesignViews>,
    has_members: bool,
}

impl Stored {
    fn read<F: Read + Seek>(ole: &mut cfb::CompoundFile<F>) -> io::Result<Option<Self>> {
        let Some(mut assembly) = assembly_in(ole)? else {
            return Ok(None);
        };
        let views = views_of(ole, &assembly);
        // what is kept: the placements of the occurrences alone
        let used: HashSet<u32> = assembly.occurrences.iter().map(|o| o.id).collect();
        let documents = std::iter::once(&mut assembly.current)
            .chain(&mut assembly.main)
            .chain(assembly.members.values_mut());
        for document in documents {
            document.placements.retain(|id, _| used.contains(id));
            document.placements.shrink_to_fit();
        }
        Ok(Some(Stored {
            views,
            has_members: !invstates::member_keys(ole).is_empty(),
            assembly,
        }))
    }

    /// The file at `path`; `None` when it is no Inventor assembly.
    pub fn open(path: &Path) -> io::Result<Option<Self>> {
        let file = io::BufReader::new(std::fs::File::open(path)?);
        match cfb::CompoundFile::open(file) {
            Ok(mut ole) => Stored::read(&mut ole),
            Err(_) => Ok(None),
        }
    }

    /// Too much in the file to show it: nothing of it may be placed.
    pub fn too_large(&self) -> bool {
        self.assembly.cut
    }

    /// The names of all files the assembly names, also those it places in
    /// another model state only or nowhere any more.
    pub fn file_names(&self) -> impl Iterator<Item = &str> {
        let files = self.assembly.files.iter().map(|f| file_name(&f.path));
        files.chain(self.assembly.former.iter().map(String::as_str))
    }

    /// The size of what is kept, in records.
    pub fn weight(&self) -> usize {
        let views = self.views.as_ref().map_or(0, |views| {
            views
                .views
                .iter()
                .map(|v| 1 + v.name.len() / 256 + v.rules.weight())
                .sum()
        });
        let files = self.assembly.files.iter().map(|f| 1 + f.path.len() / 256);
        let states = self.assembly.states.as_ref().map_or(0, ModelStates::weight);
        self.assembly.occurrences.len()
            + files.sum::<usize>()
            + self
                .assembly
                .documents()
                .map(|d| d.placements.len() + d.overrides.len())
                .sum::<usize>()
            + states
            + views
    }

    /// The records looked at to show the design view `view`.
    pub fn cost(&self, view: Option<&str>) -> usize {
        let rules = self
            .views
            .as_ref()
            .map_or(0, |views| views.rules(view).weight());
        let overrides = self.assembly.documents().map(|d| d.overrides.len()).max();
        self.assembly.occurrences.len() + 2 * overrides.unwrap_or(0) + rules
    }

    /// What the file is in the design view `view` and the model state
    /// `state`, and whether that state is what is shown.
    pub fn kind(&self, view: Option<&str>, state: Option<&str>) -> (Kind, bool) {
        let found = self.shown(view, state);
        if !found.components.is_empty() || found.all_suppressed {
            (Kind::Assembly(found.components), found.exact)
        } else {
            (Kind::Other, found.exact)
        }
    }

    /// The components that are not suppressed, hidden ones marked by their
    /// rules.
    fn shown(&self, view: Option<&str>, state: Option<&str>) -> Found {
        let assembly = &self.assembly;
        let views_decide = assembly.views_decide();
        // what the view shown says about every occurrence, by its id
        let mut said = self
            .views
            .as_ref()
            .map(|views| views.rules(view))
            .unwrap_or_default()
            .by_component();
        let (state, exact) = match &assembly.states {
            Some(s) => {
                let asked = s.shown(state);
                (asked.or_else(|| s.shown(None)), asked.is_some())
            }
            // no table: one state, or several that cannot be read
            None => (
                None,
                state.is_none_or(invstates::is_primary) && !self.has_members,
            ),
        };
        let names: HashMap<u32, &str> = assembly
            .files
            .iter()
            .map(|f| (f.id, file_name(&f.path)))
            .collect();
        let own = assembly.placed_in(state);
        let own_moved = Overrides::new(&own.overrides);
        let current_moved = Overrides::new(&assembly.current.overrides);
        let mut out = Vec::new();
        let (mut suppressed, mut unread) = (false, false);
        for o in &assembly.occurrences {
            if state.map_or(o.suppressed, |s| s.suppresses(o.id)) {
                suppressed = true;
                continue;
            }
            let (place, moved) = match own.placements.get(&o.id) {
                Some(p) => (Some(p), &own_moved),
                None => (assembly.current.placements.get(&o.id), &current_moved),
            };
            let (Some(name), Some(p)) = (names.get(&o.file), place) else {
                unread = true;
                continue;
            };
            if name.is_empty() {
                unread = true;
                continue;
            }
            let mut rules = said.remove(&o.id).unwrap_or_default();
            if !views_decide && !o.flag {
                rules.entries.push(ViewEntry {
                    path: Vec::new(),
                    hidden: true,
                });
            }
            let mut c = component(name, &p.matrix);
            c.occurrence = Some(Occurrence {
                id: o.id,
                key: p.key,
                overrides: moved.passed_on(o.id),
                rules,
                state: state.map_or("", |s| s.component_state(o.id)).to_string(),
            });
            out.push(c);
        }
        Found {
            all_suppressed: out.is_empty() && suppressed && !unread,
            components: out,
            exact,
        }
    }
}

/// The components of an assembly (see [`Stored`]); `None` when it is no
/// Inventor assembly.
fn components_in<F: Read + Seek>(
    ole: &mut cfb::CompoundFile<F>,
    view: Option<&str>,
    state: Option<&str>,
) -> io::Result<Option<Found>> {
    Ok(Stored::read(ole)?.map(|stored| stored.shown(view, state)))
}

/// The model states of an assembly that the preview can show; `None` for
/// other files and files with one state.
pub fn model_states(path: &Path) -> io::Result<Option<ModelStates>> {
    let file = io::BufReader::new(std::fs::File::open(path)?);
    let Ok(mut ole) = cfb::CompoundFile::open(file) else {
        return Ok(None);
    };
    Ok(assembly_in(&mut ole)?.and_then(|a| a.states))
}

/// How often an assembly with several model states places each file of its
/// table in the state active at the last save, suppressed occurrences left
/// out (a file with only those counts 0); `None` for other files. An empty
/// list: the file has several states, but what the saved one suppresses
/// cannot be told – its counts are not known.
pub fn state_counts(path: &Path) -> io::Result<Option<Vec<(String, u32)>>> {
    let file = io::BufReader::new(std::fs::File::open(path)?);
    let Ok(mut ole) = cfb::CompoundFile::open(file) else {
        return Ok(None);
    };
    // with member documents, never the old flags instead of the states
    let several = !invstates::member_keys(&ole).is_empty();
    let unknown = several.then(Vec::new);
    let assembly = match assembly_in(&mut ole) {
        Ok(Some(assembly)) => assembly,
        Ok(None) => return Ok(unknown),
        Err(e) => return unknown.map(Some).ok_or(e),
    };
    let Some(state) = assembly.states.as_ref().and_then(|s| s.shown(None)) else {
        return Ok(unknown);
    };
    if assembly.skipped || assembly.occurrences.len() < assembly.current.placements.len() {
        return Ok(Some(Vec::new()));
    }
    // a record without a file places one that cannot be told: then no file
    // is known to be placed nowhere
    let unnamed = assembly.occurrences.iter().any(|o| o.file == 0);
    Ok(Some(
        assembly
            .files
            .iter()
            .filter_map(|f| {
                let n = assembly
                    .occurrences
                    .iter()
                    .filter(|o| o.file == f.id && !state.suppresses(o.id))
                    .count();
                let n = u32::try_from(n).unwrap_or(u32::MAX);
                (n > 0 || !unnamed).then(|| (file_name(&f.path).to_string(), n))
            })
            .chain(assembly.former.iter().map(|name| (name.clone(), 0)))
            .collect(),
    ))
}

/// The file names of an assembly's file table (`UFRxDoc`), the files it
/// references now; `None` without a readable table. In a file with several
/// model states the table of the one saved last, then what only the main
/// document still names.
pub(crate) fn table_names<R: Read + Seek>(reader: R) -> Option<Vec<String>> {
    let mut ole = cfb::CompoundFile::open(reader).ok()?;
    let doc = invpart::read_stream(&mut ole, Path::new("/UFRxDoc"), MAX_DOC).ok()?;
    let (main, _) = file_table(&doc)?;
    let mut files = invstates::members(&ole, &doc, invstates::read(&doc).as_ref())
        .into_iter()
        .find(|m| m.saved)
        .and_then(|m| file_table(doc.get(m.section)?))
        .map(|(files, _)| files)
        .unwrap_or_default();
    let now: HashSet<String> = files.iter().map(|f| own_key(&f.path)).collect();
    files.extend(
        main.into_iter()
            .filter(|f| !now.contains(&own_key(&f.path))),
    );
    Some(
        files
            .iter()
            .map(|f| file_name(&f.path).to_string())
            .collect(),
    )
}

/// The `u32` values of an array.
fn words(a: invpart::Array) -> Vec<u32> {
    a.bytes
        .chunks_exact(4)
        .filter_map(|w| w.try_into().ok().map(u32::from_le_bytes))
        .collect()
}

/// The design views of `DesignViewSegment`, the primary one first; `None`
/// when the segment does not have the known shape (no list of views with the
/// name of the active one), cannot be read to its end or its views say more
/// than [`MAX_VIEW_DATA`].
fn read_views(segment: &invpart::Segment) -> Option<DesignViews> {
    // half a list could show parts a view hides
    let sections: Vec<invpart::Section> = segment.sections().collect::<Result<_, _>>().ok()?;
    // the list of views: refs to the views, then the name of the active one
    let active = sections
        .iter()
        .find(|s| s.class == VIEW_LIST)
        .and_then(|s| {
            let mut c = invpart::Cursor::new(s.payload, 6);
            c.array(segment)?;
            text(s.payload, c.at, MAX_TEXT).map(|(name, _)| name)
        })?;
    let mut views = vec![DesignView {
        name: PRIMARY_VIEW.to_string(),
        rules: ViewRules::default(),
    }];
    let mut left = MAX_VIEW_DATA;
    for view in sections.iter().filter(|s| s.class == VIEW) {
        if views.len() > MAX_VIEWS {
            break;
        }
        let Some((name, at)) = text(view.payload, 6, MAX_TEXT) else {
            continue;
        };
        if name.is_empty() || views.iter().any(|v| v.name == name) {
            continue;
        }
        let rules = view_rules(segment, &sections, refs_at(view, at, segment), &mut left)?;
        views.push(DesignView { name, rules });
    }
    // only a view that is offered counts as the active one
    let active = views.iter().any(|v| v.name == active).then_some(active);
    Some(DesignViews { active, views })
}

/// The refs of the array at `at`; none when there is no array.
fn refs_at(section: &invpart::Section, at: usize, segment: &invpart::Segment) -> Vec<u32> {
    invpart::Cursor::new(section.payload, at)
        .array(segment)
        .map(words)
        .unwrap_or_default()
}

/// The section a ref points to, and its place.
fn referenced<'s, 'a>(
    sections: &'s [invpart::Section<'a>],
    r: u32,
) -> Option<(usize, &'s invpart::Section<'a>)> {
    let index = usize::try_from(r & 0x7FFF_FFFF).ok()?.checked_sub(1)?;
    Some((index, sections.get(index)?))
}

/// The path of occurrence ids at the cursor: the array itself, or up to
/// release 2023 a ref to the section with the array.
fn view_path(
    c: &mut invpart::Cursor,
    segment: &invpart::Segment,
    sections: &[invpart::Section],
) -> Option<Vec<u32>> {
    let ids = if u32_at(c.data, c.at)? == invpart::ARRAY {
        c.array(segment)?
    } else {
        let (_, path) = referenced(sections, c.u32()?).filter(|(_, s)| s.class == VIEW_PATH)?;
        invpart::Cursor::new(path.payload, 6).array(segment)?
    };
    let plain = segment.element_size(ids.elem) == Some(4);
    (plain && (1..=MAX_VIEW_PATH).contains(&ids.count)).then(|| words(ids))
}

/// What the sections a design view refers to say about the components, and
/// those a link refers to; a section that does not have the known shape is
/// left out, each is read once. `left`: the bytes that may still be read,
/// `None` when they do not suffice.
fn view_rules(
    segment: &invpart::Segment,
    sections: &[invpart::Section],
    refs: Vec<u32>,
    left: &mut usize,
) -> Option<ViewRules> {
    let mut rules = ViewRules::default();
    let mut read = HashSet::new();
    let mut next = VecDeque::from(refs);
    while let Some(r) = next.pop_front() {
        let Some((index, section)) =
            referenced(sections, r).filter(|(_, s)| matches!(s.class, VIEW_ENTRY | VIEW_LINK))
        else {
            continue;
        };
        if !read.insert(index) {
            continue;
        }
        *left = left.checked_sub(section.payload.len())?;
        let mut c = invpart::Cursor::new(section.payload, 6);
        let Some(path) = view_path(&mut c, segment, sections) else {
            continue;
        };
        if section.class == VIEW_ENTRY {
            // a section cut before this byte does not say what it means
            if let Some(shown @ (0 | 1)) = section.payload.get(c.at).copied() {
                let hidden = shown == 0;
                rules.entries.push(ViewEntry { path, hidden });
            }
            continue;
        }
        let Some((view, end)) = text(section.payload, c.at, MAX_TEXT) else {
            continue;
        };
        // their paths start at this assembly too, not at the link
        next.extend(refs_at(section, end, segment));
        if !view.is_empty() {
            rules.links.push(ViewLink { path, view });
        }
    }
    rules.entries.sort_unstable();
    rules.entries.dedup();
    Some(rules)
}

/// The file name of a stored (Windows or Unix) path.
fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

/// A `Component` (row-vector convention, mm) from an Inventor matrix.
fn component(name: &str, m: &[[f64; 4]; 4]) -> Component {
    let (rotation, translation) = pose(m);
    Component {
        name: name.to_string(),
        rotation,
        translation,
        layer: None,
        occurrence: None,
        document: None,
    }
}

/// Rotation rows and translation (mm) of an Inventor matrix.
fn pose(m: &[[f64; 4]; 4]) -> ([[f64; 3]; 3], [f64; 3]) {
    let mut rotation = [[0.0; 3]; 3];
    for (i, row) in rotation.iter_mut().enumerate() {
        for (k, r) in row.iter_mut().enumerate() {
            // p'_k = sum_i p_i rotation[i][k] = sum_i R[k][i] p_i
            *r = m
                .get(k)
                .and_then(|mrow| mrow.get(i))
                .copied()
                .unwrap_or(0.0);
        }
    }
    let t = |r: usize| m.get(r).and_then(|row| row.get(3)).copied().unwrap_or(0.0) * TO_MM;
    (rotation, [t(0), t(1), t(2)])
}

/// Placements by occurrence id, overrides by path from this assembly
/// (`None`: more than [`MAX_OVERRIDES`]), and whether an occurrence section
/// could not be read.
type Placements = (HashMap<u32, Placement>, Option<Vec<Override>>, bool);

/// The placement of every occurrence id of the segment, and the overrides
/// it gives components further down (paths from this assembly).
fn placements(segment: &invpart::Segment) -> io::Result<Placements> {
    let mut out = HashMap::new();
    // section index -> (child key, kind, matrix)
    let mut poses: HashMap<usize, (u32, u32, [[f64; 4]; 4])> = HashMap::new();
    let mut sets: Vec<(Vec<u32>, Vec<u32>)> = Vec::new();
    let mut skipped = false;
    for section in segment.sections() {
        let s = section?;
        let p = s.payload;
        if s.class == OVERRIDE {
            let (Some(key), Some(kind)) = (u32_at(p, 6), u32_at(p, 10)) else {
                continue;
            };
            let at = if u32_at(p, 14) == Some(0x203) { 18 } else { 14 };
            if let Some((m, _)) = matrix(p, at) {
                poses.insert(s.index, (key, kind, m));
            }
            continue;
        }
        if s.class == OVERRIDE_SET {
            let mut c = invpart::Cursor::new(p, 6);
            let (Some(path), Some(refs)) = (c.array(segment), c.array(segment)) else {
                continue;
            };
            sets.push((words(path), words(refs)));
            continue;
        }
        if s.class != OCCURRENCE {
            continue;
        }
        let mut at = 10;
        if u32_at(p, at) == Some(0x203) {
            at += 4;
        }
        let Some((m, end)) = matrix(p, at) else {
            skipped = true;
            continue;
        };
        if p.len().checked_sub(end) != Some(TAIL) {
            skipped = true;
            continue;
        }
        if let (Some(id), Some(key)) = (u32_at(p, end + 112), u32_at(p, end + 120)) {
            out.insert(id, Placement { matrix: m, key });
        }
    }
    let mut overrides = Vec::new();
    for (path, refs) in sets {
        if path.is_empty() || path.len() > MAX_OVERRIDE_PATH {
            continue;
        }
        for r in refs {
            let index = usize::try_from(r & 0x7FFF_FFFF)
                .ok()
                .and_then(|i| i.checked_sub(1));
            let Some(&(key, kind, m)) = index.and_then(|i| poses.get(&i)) else {
                continue;
            };
            if kind != REPOSE {
                continue;
            }
            if overrides.len() >= MAX_OVERRIDES {
                return Ok((out, None, skipped));
            }
            let (rotation, translation) = pose(&m);
            overrides.push(Override {
                path: path.clone(),
                key,
                rotation,
                translation,
            });
        }
    }
    Ok((out, Some(overrides), skipped))
}

/// A packed matrix at `at` and where it ends.
fn matrix(p: &[u8], at: usize) -> Option<([[f64; 4]; 4], usize)> {
    let mask = u32_at(p, at)?;
    let mut m = [[0.0; 4]; 4];
    let mut next = at + 4;
    for k in 0..16 {
        let one = mask >> k & 1 == 1;
        let zero = mask >> (16 + k) & 1 == 1;
        let v = match (one, zero) {
            (true, true) => -1.0,
            (true, false) => 1.0,
            (false, true) => 0.0,
            (false, false) => {
                let v = f64_at(p, next)?;
                next += 8;
                v
            }
        };
        if !v.is_finite() {
            return None;
        }
        *m.get_mut(k / 4)?.get_mut(k % 4)? = v;
    }
    (m.get(3) == Some(&[0.0, 0.0, 0.0, 1.0])).then_some((m, next))
}

/// UTF-16 text with a `u32` length; no control characters.
fn text(d: &[u8], at: usize, max: usize) -> Option<(String, usize)> {
    let n = usize::try_from(u32_at(d, at)?).ok()?;
    if n > max {
        return None;
    }
    let bytes = d.get(at + 4..at + 4 + 2 * n)?;
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .filter_map(|c| c.try_into().ok().map(u16::from_le_bytes))
        .collect();
    let s = String::from_utf16(&units).ok()?;
    if s.chars()
        .any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n'))
    {
        return None;
    }
    Some((s, at + 4 + 2 * n))
}

/// One record of the file table at `at` and where it ends.
fn file_record(d: &[u8], at: usize) -> Option<(FileRef, usize)> {
    let (path, at) = text(d, at, MAX_TEXT)?;
    let at = at + 4; // library id
    let (_, at) = text(d, at, MAX_TEXT)?; // library name
    let mut at = at + 2;
    if u32_at(d, at)? >> 16 != 0 {
        if u16_at(d, at)? != 0 {
            return None;
        }
        at += 2;
    }
    let (_, at) = text(d, at, MAX_TEXT)?; // display name
    let count = usize::try_from(u32_at(d, at)?).ok()?;
    if count > 10_000 {
        return None;
    }
    let at = at + 4 + 6 * count + 4 + 32;
    let id = u32_at(d, at)?;
    let flags = u32_at(d, at + 12)?;
    let mut end = at + 16;
    if crate::invasm::record_flags(flags).member {
        // an iPart / iAssembly member: its name and the factory's file id
        let (_, e) = text(d, end, MAX_TEXT)?;
        end = e + 4;
    }
    (end <= d.len()).then_some((FileRef { id, path }, end))
}

/// The referenced-file table: `u32 n, text caption, u32, n records`. It is
/// found by trying the offsets near the start of the stream.
fn file_table(d: &[u8]) -> Option<(Vec<FileRef>, usize)> {
    let last = d.len().min(TABLE_WITHIN);
    'offsets: for start in 0x40..last {
        let n = usize::try_from(u32_at(d, start)?).ok()?;
        // a record takes at least 60 bytes
        if n == 0 || n > d.len() / 60 {
            continue;
        }
        let Some((_, at)) = text(d, start + 4, 256) else {
            continue;
        };
        let mut at = at + 4;
        match u32_at(d, at) {
            Some(len) if (3..2048).contains(&len) => {}
            _ => continue,
        }
        let mut files = Vec::with_capacity(n.min(1024));
        for _ in 0..n {
            let Some((f, end)) = file_record(d, at) else {
                continue 'offsets;
            };
            if !f
                .path
                .rsplit(['\\', '/'])
                .next()
                .is_some_and(|name| name.contains('.'))
            {
                continue 'offsets;
            }
            files.push(f);
            at = end;
        }
        return Some((files, at));
    }
    None
}

/// The occurrence records after the file table whose ids have a placement.
fn occurrences(d: &[u8], from: usize, files: &[FileRef], placed: &HashSet<u32>) -> Vec<Record> {
    let ids: HashSet<u32> = files.iter().map(|f| f.id).collect();
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut at = from;
    while at + 28 < d.len() && seen.len() < placed.len() {
        match occurrence_at(d, at, &ids, placed) {
            Some(o) if !seen.contains(&o.id) => {
                seen.insert(o.id);
                at = o.end;
                out.push(o);
            }
            _ => at += 1,
        }
    }
    // the property block of a record ends where the next record starts
    let ends: Vec<usize> = out
        .iter()
        .skip(1)
        .map(|o| o.start)
        .chain(std::iter::once(d.len()))
        .collect();
    for (o, &stop) in out.iter_mut().zip(&ends) {
        o.suppressed = suppressed(d, o.end, stop);
    }
    out
}

/// Whether `bytes` starts with the record `record`: a byte 0 or 1, then its
/// other bytes. In the files seen the first byte is 1.
fn is_record(bytes: &[u8], record: &[u8]) -> bool {
    matches!(bytes.split_first(), Some((0 | 1, rest)) if rest.starts_with(record))
}

/// Whether the property block `from..to` marks its occurrence suppressed:
/// the suppression record 31 bytes after the end of the first name record,
/// with the byte 1. Anything else counts as not suppressed.
fn suppressed(d: &[u8], from: usize, to: usize) -> bool {
    let Some(block) = d.get(from..to.min(from.saturating_add(MAX_BLOCK))) else {
        return false;
    };
    let Some(at) = block
        .windows(1 + NAME_RECORD.len())
        .position(|w| is_record(w, &NAME_RECORD))
    else {
        return false;
    };
    let Some(n) = u32_at(block, at + 7).and_then(|n| usize::try_from(n).ok()) else {
        return false;
    };
    let Some(record) = n
        .checked_mul(2)
        .and_then(|b| b.checked_add(at + 11 + SUPPRESSION_AFTER_NAME))
    else {
        return false;
    };
    block
        .get(record..)
        .is_some_and(|b| is_record(b, &SUPPRESSION_RECORD))
        && block.get(record + 7) == Some(&1)
}

fn occurrence_at(
    d: &[u8],
    at: usize,
    files: &HashSet<u32>,
    placed: &HashSet<u32>,
) -> Option<Record> {
    let v = |k: usize| u32_at(d, at + 4 * k);
    let (zero, file, id, number, instance) = (v(0)?, v(1)?, v(2)?, v(3)?, v(4)?);
    if zero != 0
        || !placed.contains(&id)
        || (file != 0 && !files.contains(&file))
        || !(1..=0xFFFF).contains(&number)
        || !(1..=0xFFFF).contains(&instance)
    {
        return None;
    }
    let (title, end) = text(d, at + 20, 1024)?;
    if file == 0 && !title.ends_with(&format!(":{number}")) {
        return None;
    }
    let flags = d.get(end..end + 8)?;
    if flags.get(..6)? != [0; 6] || flags.get(6)? & 0x80 == 0 {
        return None;
    }
    let flag = flags.get(7)? & 0x40 == 0;
    Some(Record {
        file,
        id,
        flag,
        titled: !title.is_empty(),
        suppressed: false,
        start: at,
        end: end + 8,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::invpart::tests::{array, file};

    fn text16(s: &str) -> Vec<u8> {
        let units: Vec<u16> = s.encode_utf16().collect();
        let mut out = (units.len() as u32).to_le_bytes().to_vec();
        for u in units {
            out.extend(u.to_le_bytes());
        }
        out
    }

    fn file_rec(id: u32, path: &str) -> Vec<u8> {
        let mut r = text16(path);
        r.extend(113u32.to_le_bytes());
        r.extend(text16("Workspace"));
        r.extend(0u16.to_le_bytes());
        r.extend(text16(""));
        r.extend(0u32.to_le_bytes()); // n × 6 bytes
        r.extend(0u32.to_le_bytes()); // 2 × u16
        r.extend([0x11; 32]); // two GUIDs
        r.extend(id.to_le_bytes());
        r.extend(1u32.to_le_bytes());
        r.extend(0x23u32.to_le_bytes());
        r.extend(1u32.to_le_bytes());
        r
    }

    fn occ_rec(
        file: u32,
        id: u32,
        number: u32,
        title: &str,
        visible: bool,
        suppressed: bool,
    ) -> Vec<u8> {
        let mut r = vec![0; 4];
        for v in [file, id, number, 1] {
            r.extend(v.to_le_bytes());
        }
        r.extend(text16(title));
        r.extend([0, 0, 0, 0, 0, 0, 0x80, if visible { 0x20 } else { 0x60 }]);
        // property blocks: name record, identifier record, suppression record
        r.extend([0xEE; 37]);
        r.push(1);
        r.extend(NAME_RECORD);
        r.extend(text16(title.split(':').next().unwrap_or_default()));
        r.extend([0; 4]);
        r.extend([1, 2, 1, 0, 0, 0, 2]);
        r.extend([0x33; 20]);
        r.push(1);
        r.extend(SUPPRESSION_RECORD);
        r.push(u8::from(suppressed));
        r.extend([0xEE; 11]);
        r
    }

    /// `UFRxDoc` with the given files and occurrences.
    fn doc(files: &[(u32, &str)], occs: &[(u32, u32, &str, bool)]) -> Vec<u8> {
        doc_with(files, occs, &[])
    }

    /// `UFRxDoc` whose occurrences `suppressed` are suppressed.
    fn doc_with(
        files: &[(u32, &str)],
        occs: &[(u32, u32, &str, bool)],
        suppressed: &[u32],
    ) -> Vec<u8> {
        let mut d = vec![0x55; 0x50];
        // the layout of Inventor 2019 to 2021
        d.splice(..2, 12u16.to_le_bytes());
        d.extend((files.len() as u32).to_le_bytes());
        d.extend(text16(""));
        d.extend(0u32.to_le_bytes());
        for (id, path) in files {
            d.extend(file_rec(*id, path));
        }
        d.extend([0, 0, 0, 0, 0, 0]);
        d.extend((occs.len() as u32).to_le_bytes());
        for (k, (file, id, title, visible)) in occs.iter().enumerate() {
            d.extend(occ_rec(
                *file,
                *id,
                k as u32 + 1,
                title,
                *visible,
                suppressed.contains(id),
            ));
        }
        d.extend([0; 29]);
        d
    }

    /// A placement section for `id`: rotation about z by 90° and `t` (cm).
    fn placement(id: u32, t: [f64; 3], first: bool) -> Vec<u8> {
        let mut p = vec![0u8; 10];
        if first {
            p.extend(0x203u32.to_le_bytes());
        }
        // R = [[0,-1,0],[1,0,0],[0,0,1]]: elements 0,5 zero; 1 minus one;
        // 4 one; 10 one; 2,6,8,9 zero; 3,7,11 stored; 12..14 zero; 15 one
        let one: u32 = 1 << 1 | 1 << 4 | 1 << 10 | 1 << 15;
        let zero: u32 = 1 << 0
            | 1 << 1
            | 1 << 2
            | 1 << 5
            | 1 << 6
            | 1 << 8
            | 1 << 9
            | 1 << 12
            | 1 << 13
            | 1 << 14;
        p.extend((one | zero << 16).to_le_bytes());
        for v in t {
            p.extend(v.to_le_bytes());
        }
        let mut tail = vec![0u8; TAIL];
        tail[112..116].copy_from_slice(&id.to_le_bytes());
        tail[120..124].copy_from_slice(&(id + 100).to_le_bytes());
        p.extend(tail);
        p
    }

    /// A translation only (cm) as a packed matrix.
    fn shift(t: [f64; 3]) -> Vec<u8> {
        let one: u32 = 1 | 1 << 5 | 1 << 10 | 1 << 15;
        let zero: u32 = [1, 2, 4, 6, 8, 9, 12, 13, 14]
            .iter()
            .map(|b| 1u32 << b)
            .sum();
        let mut p = (one | zero << 16).to_le_bytes().to_vec();
        for v in t {
            p.extend(v.to_le_bytes());
        }
        p
    }

    /// An override section: child `key`, `kind`, translation (cm).
    fn override_pose(key: u32, kind: u32, t: [f64; 3], first: bool) -> Vec<u8> {
        let mut p = vec![0u8; 6];
        p.extend(key.to_le_bytes());
        p.extend(kind.to_le_bytes());
        if first {
            p.extend(0x203u32.to_le_bytes());
        }
        p.extend(shift(t));
        p.extend([0u8; 120]);
        p
    }

    /// An override set: a path of occurrence ids and section refs.
    fn override_set(path: &[u32], refs: &[usize]) -> Vec<u8> {
        let words = |v: Vec<u32>| v.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>();
        let mut p = vec![0u8; 6];
        p.extend(array(0, path.len(), &words(path.to_vec())));
        let refs: Vec<u32> = refs.iter().map(|&i| (i as u32 + 1) | 0x8000_0000).collect();
        p.extend(array(0, refs.len(), &words(refs.clone())));
        p
    }

    fn assembly(placements: Vec<(u8, Vec<u8>)>, doc: Vec<u8>) -> Vec<u8> {
        file(
            &[(
                PLACEMENTS,
                &[OCCURRENCE, 0xFDCD_32FE, OVERRIDE_SET, OVERRIDE],
                placements,
            )],
            &[("/UFRxDoc", doc)],
        )
    }

    #[test]
    fn a_file_suppressed_in_the_saved_state_counts_the_states_that_use_it() {
        let mut d = doc(
            &[
                (1, r"C:\a\Used.ipt"),
                (2, r"C:\a\Other.ipt"),
                (3, r"C:\a\Spare.ipt"),
            ],
            &[(1, 1, "Used:1", true), (2, 2, "Other:1", true)],
        );
        // a state lists only the occurrences it says something about
        let primary = [(2, true, "")];
        // the table says once for Spare.ipt and no record places it: unsure
        let mut unsure = d.clone();
        unsure.extend(crate::invstates::tests::states_doc(
            &[("[Primary]", &primary[..]), ("Full", &[])],
            0,
        ));
        // then its flags say it is placed nowhere
        let spare = file_rec(3, r"C:\a\Spare.ipt");
        let at = d.windows(spare.len()).position(|w| w == spare).unwrap();
        let flags = at + spare.len() - 4;
        d[flags..flags + 4].copy_from_slice(&0x10u32.to_le_bytes());
        d.extend(crate::invstates::tests::states_doc(
            &[("[Primary]", &primary[..]), ("Full", &[])],
            0,
        ));
        let read = |d: Vec<u8>| {
            let bytes = assembly(
                vec![
                    (0, placement(1, [0.0; 3], true)),
                    (0, placement(2, [1.0, 0.0, 0.0], false)),
                ],
                d,
            );
            let mut ole = cfb::CompoundFile::open(io::Cursor::new(bytes)).unwrap();
            uses_in(&mut ole).unwrap().unwrap()
        };
        assert!(!read(unsure).complete);
        let uses = read(d);
        assert_eq!(uses.saved.as_deref(), Some("[Primary]"));
        assert!(uses.several && uses.complete, "{uses:?}");
        let of = |name: &str| uses.files[name];
        assert_eq!((of("used.ipt").placed, of("used.ipt").states), (true, 2));
        assert_eq!((of("other.ipt").placed, of("other.ipt").states), (true, 1));
        assert_eq!((of("spare.ipt").placed, of("spare.ipt").states), (false, 0));
    }

    /// An assembly saved in the model state "B" (or in "A"): the main
    /// document places 1 and 2, B's own 1, 3 and 4, A's own 1 (and 4). 2 was
    /// deleted while B was active.
    fn saved_in_b(active: usize, a_is_complete: bool, records: bool) -> Vec<u8> {
        use crate::invstates::tests::{section_doc, states_doc};
        let (used, gone) = ((1, r"C:\a\Used.ipt"), (2, r"C:\a\Gone.ipt"));
        let new = (7, r"C:\a\New.ipt");
        let primary = [(3, true, "")];
        let (a, b) = ([(3, true, ""), (1, false, "Long")], [(1, false, "Short")]);
        let mut d = doc(&[used, gone], &[(1, 1, "", true), (2, 2, "", true)]);
        d.extend(states_doc(
            &[("", &primary[..]), ("A", &a[..]), ("B", &b[..])],
            active,
        ));
        d.extend(section_doc("A", 0, "xA", &a));
        d.extend(doc(&[used, new], &[(1, 1, "", true), (7, 4, "", true)]));
        d.extend(section_doc("B", 1, "xB", &b));
        let mut of_b = vec![(1, 1, "", true), (7, 3, "", true)];
        if records {
            of_b.push((7, 4, "", true));
        }
        d.extend(doc(&[used, new], &of_b));
        let placed = |all: &[(u32, f64)]| {
            all.iter()
                .enumerate()
                .map(|(k, &(id, x))| (0, placement(id, [x, 0.0, 0.0], k == 0)))
                .collect::<Vec<_>>()
        };
        let main = assembly(placed(&[(1, 1.0), (2, 2.0)]), d);
        let of_a: &[(u32, f64)] = if a_is_complete {
            &[(1, 5.0), (4, 6.0)]
        } else {
            &[(1, 5.0)]
        };
        let member = |to: Vec<u8>, key: &str, all: &[(u32, f64)]| {
            let of = assembly(placed(all), Vec::new());
            crate::mesh::with_member_named(to, key, &of)
        };
        let main = member(main, "xA", of_a);
        member(main, "xB", &[(1, 7.0), (3, 8.0), (4, 9.0)])
    }

    /// Occurrence, file, x (mm) and state of what the model state shows.
    fn placed_in(bytes: &[u8], state: Option<&str>) -> Vec<(u32, String, f64, String)> {
        let mut ole = cfb::CompoundFile::open(io::Cursor::new(bytes)).unwrap();
        let found = components_in(&mut ole, None, state).unwrap().unwrap();
        assert!(found.exact);
        let one = |c: Component| {
            let o = c.occurrence.unwrap();
            (o.id, c.name, c.translation[0], o.state)
        };
        found.components.into_iter().map(one).collect()
    }

    #[test]
    fn the_document_saved_last_says_what_an_assembly_consists_of() {
        let row =
            |id: u32, file: &str, x: f64, state: &str| (id, file.to_string(), x, state.to_string());
        let bytes = saved_in_b(2, true, true);
        let saved = [
            row(1, "Used.ipt", 70.0, "Short"),
            row(3, "New.ipt", 80.0, ""),
            row(4, "New.ipt", 90.0, ""),
        ];
        assert_eq!(placed_in(&bytes, None), saved);
        assert_eq!(placed_in(&bytes, Some("B")), saved);
        // the main document places 1, what it lacks comes from the last save
        assert_eq!(
            placed_in(&bytes, Some("")),
            [row(1, "Used.ipt", 10.0, ""), row(4, "New.ipt", 90.0, "")]
        );
        // a state with a document of its own
        assert_eq!(
            placed_in(&bytes, Some("A")),
            [
                row(1, "Used.ipt", 50.0, "Long"),
                row(4, "New.ipt", 60.0, "")
            ]
        );
        // which is not used when it lacks a component the state shows
        assert_eq!(
            placed_in(&saved_in_b(2, false, true), Some("A")),
            [
                row(1, "Used.ipt", 10.0, "Long"),
                row(4, "New.ipt", 90.0, "")
            ]
        );
    }

    #[test]
    fn a_member_document_that_does_not_add_up_is_not_the_one_saved_last() {
        // B places 4 and has no record of it: the main document counts, and
        // it does not place 3, which the active state shows
        let bytes = saved_in_b(2, true, false);
        let mut ole = cfb::CompoundFile::open(io::Cursor::new(&bytes)).unwrap();
        let read = assembly_in(&mut ole).unwrap().unwrap();
        assert!(read.saved.is_none() && read.states.is_none());
        let found = components_in(&mut ole, None, None).unwrap().unwrap();
        assert!(!found.exact);
    }

    #[test]
    fn files_and_counts_are_those_of_the_document_saved_last() {
        let path =
            std::env::temp_dir().join(format!("tc-saved-{}.iam", uuid::Uuid::new_v4().simple()));
        std::fs::write(&path, saved_in_b(2, true, true)).unwrap();
        let found = crate::cadrefs::scan(&path, "Top.iam", "inventor-assembly");
        let uses = file_uses(&path);
        std::fs::remove_file(&path).ok();
        let found = found.unwrap();
        let refs: Vec<(&str, Option<u32>)> = found
            .iter()
            .map(|r| (r.name.as_str(), r.instances))
            .collect();
        // Gone.ipt is still named by the main document, and placed nowhere
        assert_eq!(
            refs,
            [
                ("Used.ipt", Some(1)),
                ("New.ipt", Some(2)),
                ("Gone.ipt", Some(0))
            ]
        );
        let uses = uses.unwrap().unwrap();
        assert_eq!(uses.saved.as_deref(), Some("B"));
        assert_eq!(uses.files["new.ipt"].states, 3);
        assert!(!uses.files["gone.ipt"].placed);
    }

    #[test]
    fn references_are_the_file_table_not_old_names() {
        let mut d = doc(
            &[(1, r"C:\a\Used.ipt"), (2, r"C:\a\Spare.ipt")],
            &[(1, 1, "Used:1", true)],
        );
        // the flags of the second file say it is placed nowhere
        let spare = file_rec(2, r"C:\a\Spare.ipt");
        let at = d.windows(spare.len()).position(|w| w == spare).unwrap();
        let flags = at + spare.len() - 4;
        d[flags..flags + 4].copy_from_slice(&0x10u32.to_le_bytes());
        // a name the file keeps from its history
        d.extend(text16(r"C:\a\Former.iam"));
        let bytes = assembly(vec![(0, placement(1, [0.0; 3], true))], d);
        let path =
            std::env::temp_dir().join(format!("tc-table-{}.iam", uuid::Uuid::new_v4().simple()));
        std::fs::write(&path, bytes).unwrap();
        let found = crate::cadrefs::scan(&path, "Top.iam", "inventor-assembly");
        std::fs::remove_file(&path).ok();
        let found = found.unwrap();
        let refs: Vec<(&str, Option<u32>)> = found
            .iter()
            .map(|r| (r.name.as_str(), r.instances))
            .collect();
        assert_eq!(refs, [("Used.ipt", Some(1)), ("Spare.ipt", Some(0))]);
    }

    #[test]
    fn of_several_overrides_for_one_place_the_first_counts() {
        let at = |path: &[u32], key: u32, x: f64| Override {
            path: path.to_vec(),
            key,
            rotation: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            translation: [x, 0.0, 0.0],
        };
        let all = [
            at(&[], 5, 1.0),
            at(&[7], 5, 2.0),
            at(&[], 6, 3.0),
            at(&[], 5, 4.0),
            at(&[7], 9, 5.0),
            at(&[8, 7], 5, 6.0),
            at(&[7, 2], 5, 7.0),
        ];
        let moved = Overrides::new(&all);
        let mut identity = [[0.0; 4]; 4];
        for (i, row) in identity.iter_mut().enumerate() {
            row[i] = 1.0;
        }
        let mut child = component("Bolt.ipt", &identity);
        child.occurrence = Some(Occurrence {
            id: 7,
            key: 5,
            overrides: vec![at(&[], 1, 8.0)],
            rules: ViewRules::default(),
            state: String::new(),
        });
        assert_eq!(moved.pose(&child).translation, [1.0, 0.0, 0.0]);
        let below = moved.passed_down(&child);
        let below: Vec<(&[u32], u32, f64)> = below
            .iter()
            .map(|o| (o.path.as_slice(), o.key, o.translation[0]))
            .collect();
        // the levels above in their order, then the component's own
        let expected: [(&[u32], u32, f64); 4] =
            [(&[], 5, 2.0), (&[], 9, 5.0), (&[2], 5, 7.0), (&[], 1, 8.0)];
        assert_eq!(below, expected);
        child.occurrence = None;
        assert_eq!(moved.pose(&child).translation, [0.0; 3]);
    }

    #[test]
    fn only_the_placements_of_occurrences_are_kept() {
        let bytes = assembly(
            vec![
                (0, placement(1, [0.0; 3], true)),
                (0, placement(2, [1.0, 0.0, 0.0], false)),
            ],
            doc_with(&[(1, r"C:\ABolt.ipt")], &[(1, 1, "Bolt:1", true)], &[1]),
        );
        let mut ole = cfb::CompoundFile::open(io::Cursor::new(bytes)).unwrap();
        let stored = Stored::read(&mut ole).unwrap().unwrap();
        assert_eq!(stored.assembly.current.placements.len(), 1);
        // one occurrence, its placement, one file
        assert_eq!(stored.weight(), 3);
    }

    #[test]
    fn a_file_with_too_many_overrides_places_nothing() {
        let refs = vec![2; MAX_OVERRIDES + 1];
        let bytes = assembly(
            vec![
                (0, placement(1, [0.0; 3], true)),
                (3, override_pose(777, 2, [0.0, 0.0, 9.0], true)),
                (3, override_pose(778, 2, [0.0; 3], false)),
                (2, override_set(&[1], &refs)),
            ],
            doc_with(&[(1, r"C:\ASub.iam")], &[(1, 1, "Sub:1", true)], &[1]),
        );
        let path =
            std::env::temp_dir().join(format!("tc-over-{}.iam", uuid::Uuid::new_v4().simple()));
        std::fs::write(&path, bytes).unwrap();
        let stored = Stored::open(&path);
        let found = kind_in(&path, None, None);
        std::fs::remove_file(&path).ok();
        assert!(stored.unwrap().unwrap().too_large());
        assert!(matches!(found.unwrap(), (Kind::Other, true)));
    }

    #[test]
    fn an_assembly_with_everything_suppressed_is_empty_not_unreadable() {
        let bytes = assembly(
            vec![(0, placement(1, [0.0; 3], true))],
            doc_with(&[(1, r"C:\ABolt.ipt")], &[(1, 1, "Bolt:1", true)], &[1]),
        );
        let path =
            std::env::temp_dir().join(format!("tc-empty-{}.iam", uuid::Uuid::new_v4().simple()));
        std::fs::write(&path, bytes).unwrap();
        let found = kind_in(&path, None, None);
        std::fs::remove_file(&path).ok();
        assert!(matches!(found.unwrap(), (Kind::Assembly(c), true) if c.is_empty()));
    }

    #[test]
    fn suppressed_occurrences_are_left_out_and_overrides_go_down() {
        // sections: 0 placement Sub, 1 placement Bolt, 2 placement Bolt,
        // 3 override (key 777, kind 2), 4 override (kind 1), 5 set [1] -> 3, 4
        let bytes = assembly(
            vec![
                (0, placement(1, [0.0; 3], true)),
                (0, placement(2, [1.0, 0.0, 0.0], false)),
                (0, placement(3, [2.0, 0.0, 0.0], false)),
                (3, override_pose(777, 2, [0.0, 0.0, 9.0], true)),
                (3, override_pose(778, 1, [5.0, 5.0, 5.0], false)),
                (2, override_set(&[1], &[3, 4])),
            ],
            doc_with(
                &[(1, r"C:ASub.iam"), (2, r"C:ABolt.ipt")],
                &[
                    (1, 1, "Sub:1", true),
                    (2, 2, "Bolt:1", true),
                    (2, 3, "Bolt:2", true),
                ],
                &[3],
            ),
        );
        let c = components(&bytes).unwrap();
        assert_eq!(c.len(), 2, "the suppressed Bolt:2 is left out");
        let sub = &c[0];
        let occurrence = sub.occurrence.as_ref().unwrap();
        assert_eq!((occurrence.id, occurrence.key), (1, 101));
        assert_eq!(occurrence.overrides.len(), 1, "kind 1 is not applied");
        assert_eq!(occurrence.overrides[0].path, Vec::<u32>::new());
        assert_eq!(occurrence.overrides[0].translation, [0.0, 0.0, 90.0]);
        assert!(c[1].occurrence.as_ref().unwrap().overrides.is_empty());

        // a child of Sub with key 777 takes the pose Sub's parent gives it
        let mut child = component(
            "Pin.ipt",
            &[
                [1., 0., 0., 3.],
                [0., 1., 0., 0.],
                [0., 0., 1., 0.],
                [0., 0., 0., 1.],
            ],
        );
        child.occurrence = Some(Occurrence {
            state: String::new(),
            id: 5,
            key: 777,
            overrides: Vec::new(),
            rules: ViewRules::default(),
        });
        let below = Overrides::new(&[]).passed_down(sub);
        assert_eq!(
            Overrides::new(&below).pose(&child).translation,
            [0.0, 0.0, 90.0]
        );
        // other children keep their own placement
        child.occurrence = Some(Occurrence {
            state: String::new(),
            id: 6,
            key: 9,
            overrides: Vec::new(),
            rules: ViewRules::default(),
        });
        assert_eq!(
            Overrides::new(&below).pose(&child).translation,
            [30.0, 0.0, 0.0]
        );
        // an override two levels down passes through Sub when the path leads there
        let deep = vec![Override {
            path: vec![1, 5],
            ..occurrence.overrides[0].clone()
        }];
        let through = Overrides::new(&deep).passed_down(sub);
        assert_eq!(through[0].path, vec![5]);
        assert!(Overrides::new(&deep).passed_down(&c[1]).is_empty());
    }

    #[test]
    fn components_carry_file_names_and_placements_in_millimetres() {
        let bytes = assembly(
            vec![
                (0, placement(1, [1.0, 2.0, 3.0], true)),
                (1, vec![1, 2, 3]),
                (0, placement(2, [0.0, 0.0, 0.0], false)),
                (0, placement(3, [5.0, 0.0, 0.0], false)),
            ],
            doc(
                &[
                    (1, r"C:\Work\Pump\Shaft.ipt"),
                    (2, r"C:\Work\Pump\Sub\Gear Box.iam"),
                ],
                &[
                    (1, 1, "Shaft:1", true),
                    (2, 2, "Gear Box:1", true),
                    (1, 3, "Shaft:2", false),
                ],
            ),
        );
        let c = components(&bytes).unwrap();
        assert_eq!(c.len(), 2, "the hidden Shaft:2 is left out");
        assert_eq!(c[0].name, "Shaft.ipt");
        assert_eq!(c[1].name, "Gear Box.iam");
        assert_eq!(c[0].translation, [10.0, 20.0, 30.0]);
        // R maps x to y: (1, 0, 0) lands at (0, 1, 0) + t
        let p = c[0].place([1.0, 0.0, 0.0]);
        assert!(
            (p[0] - 10.0).abs() < 1e-9 && (p[1] - 21.0).abs() < 1e-9 && (p[2] - 30.0).abs() < 1e-9,
            "{p:?}"
        );
    }

    const CLASSES: [u32; 4] = [OCCURRENCE, 0xFDCD_32FE, OVERRIDE_SET, OVERRIDE];
    const VIEW_CLASSES: [u32; 5] = [VIEW_LIST, VIEW, VIEW_ENTRY, VIEW_LINK, VIEW_PATH];

    /// A design view to write: its name, the paths it hides, the views it
    /// links components to.
    type ViewSpec<'a> = (&'a str, &'a [&'a [u32]], &'a [(&'a [u32], &'a str)]);

    fn words_of(v: &[u32]) -> Vec<u8> {
        v.iter().flat_map(|w| w.to_le_bytes()).collect()
    }

    /// Refs to sections, by their place.
    fn refs(sections: &[usize]) -> Vec<u8> {
        let r: Vec<u32> = sections
            .iter()
            .map(|&i| (i as u32 + 1) | 0x8000_0000)
            .collect();
        array(0, r.len(), &words_of(&r))
    }

    /// The start of an entry or a link: its head and its path; element type
    /// 8: the occurrence ids of Inventor 2027.
    fn head(path: &[u32]) -> Vec<u8> {
        let mut p = vec![0u8; 6];
        p.extend(array(8, path.len(), &words_of(path)));
        p
    }

    /// An entry: the component at the path is hidden or shown.
    fn entry(path: &[u32], hidden: bool) -> Vec<u8> {
        let mut p = head(path);
        p.push(u8::from(!hidden));
        p
    }

    /// A link: the component at the path shows its view `view`; `children`:
    /// the sections it refers to.
    fn link(path: &[u32], view: &str, children: &[usize]) -> Vec<u8> {
        let mut p = head(path);
        p.extend(text16(view));
        p.extend(refs(children));
        p.push(1);
        p
    }

    /// `DesignViewSegment` (classes `VIEW_CLASSES`): the list of `views` with
    /// the active one, the views, then the entries and links of each.
    fn design_views(active: &str, views: &[ViewSpec]) -> Vec<(u8, Vec<u8>)> {
        let places = |from: usize, to: usize| refs(&(from..to).collect::<Vec<usize>>());
        let mut list = vec![0u8; 6];
        list.extend(places(1, 1 + views.len()));
        list.extend(text16(active));
        let mut out: Vec<(u8, Vec<u8>)> = vec![(0, list)];
        let mut said: Vec<(u8, Vec<u8>)> = Vec::new();
        for (name, hidden, links) in views {
            let first = 1 + views.len() + said.len();
            for path in hidden.iter() {
                said.push((2, entry(path, true)));
            }
            for (path, view) in links.iter() {
                said.push((3, link(path, view, &[])));
            }
            let mut v = vec![0u8; 6];
            v.extend(text16(name));
            v.extend(places(first, 1 + views.len() + said.len()));
            out.push((1, v));
        }
        out.extend(said);
        out
    }

    /// An assembly with a placement for the occurrences 1, 2 and 3, the
    /// document `doc` and the design views `views`.
    fn with_views(doc: Vec<u8>, views: Option<Vec<(u8, Vec<u8>)>>) -> Vec<u8> {
        let placements = vec![
            (0, placement(1, [0.0; 3], true)),
            (0, placement(2, [1.0, 0.0, 0.0], false)),
            (0, placement(3, [2.0, 0.0, 0.0], false)),
        ];
        let mut segments: Vec<crate::invpart::tests::SegmentSpec> =
            vec![(PLACEMENTS, &CLASSES, placements)];
        if let Some(views) = views {
            segments.push((DESIGN_VIEWS, &VIEW_CLASSES, views));
        }
        file(&segments, &[("/UFRxDoc", doc)])
    }

    fn assembly_2027(views: Option<Vec<(u8, Vec<u8>)>>) -> Vec<u8> {
        // Inventor 2027: no titles; flag 0x40 marks the Reference component 2
        let doc = doc(
            &[(1, r"C:\A\Shaft.ipt"), (2, r"C:\A\Bolt.ipt")],
            &[(1, 1, "", true), (1, 2, "", false), (2, 3, "", true)],
        );
        with_views(doc, views)
    }

    fn ids(c: &[Component]) -> Vec<u32> {
        c.iter()
            .map(|c| c.occurrence.as_ref().unwrap().id)
            .collect()
    }

    /// The occurrence ids the view `view` of the file shows.
    fn shown(bytes: &[u8], view: Option<&str>) -> Vec<u32> {
        ids(&components_in_view(bytes, view).unwrap())
    }

    /// What the active view of the file says about the occurrence `id`.
    fn rules_of(bytes: &[u8], id: u32) -> ViewRules {
        let mut ole = cfb::CompoundFile::open(io::Cursor::new(bytes)).unwrap();
        let listed = components_in(&mut ole, None, None)
            .unwrap()
            .unwrap()
            .components;
        let mut found = listed.into_iter().filter_map(|c| c.occurrence);
        found.find(|o| o.id == id).unwrap().rules
    }

    fn hides(path: &[u32]) -> ViewEntry {
        ViewEntry {
            path: path.to_vec(),
            hidden: true,
        }
    }

    fn shows(path: &[u32]) -> ViewEntry {
        ViewEntry {
            path: path.to_vec(),
            hidden: false,
        }
    }

    fn linked(path: &[u32], view: &str) -> ViewLink {
        ViewLink {
            path: path.to_vec(),
            view: view.to_string(),
        }
    }

    #[test]
    fn inventor_2027_takes_the_hidden_components_from_the_active_design_view() {
        // "Front" is active and hides the Bolt (3); "Default" would hide 1
        let views = design_views(
            "Front",
            &[("Default", &[&[1]], &[]), ("Front", &[&[3]], &[])],
        );
        let c = components(&assembly_2027(Some(views))).unwrap();
        assert_eq!(
            ids(&c),
            [1, 2],
            "flag 0x40 (Reference) does not hide 2, the active view hides 3"
        );
        // nothing hidden in the active view: everything is shown
        let views = design_views(
            "Front",
            &[("Default", &[&[1], &[2], &[3]], &[]), ("Front", &[], &[])],
        );
        let c = components(&assembly_2027(Some(views))).unwrap();
        assert_eq!(ids(&c), [1, 2, 3]);
        // no design views: nothing is hidden either
        let c = components(&assembly_2027(None)).unwrap();
        assert_eq!(ids(&c), [1, 2, 3]);
        // a damaged view segment never panics and hides nothing
        let mut views = design_views("Front", &[("Front", &[&[3]], &[])]);
        views[0].1.truncate(9);
        let bytes = assembly_2027(Some(views));
        assert_eq!(ids(&components(&bytes).unwrap()), [1, 2, 3]);
        assert_eq!(design_views_of(&bytes), None);
    }

    #[test]
    fn every_design_view_can_be_shown() {
        let bytes = assembly_2027(Some(design_views(
            "Front",
            &[("Default", &[&[1], &[1]], &[]), ("Front", &[&[3]], &[])],
        )));
        let views = design_views_of(&bytes).unwrap();
        assert_eq!(views.active.as_deref(), Some("Front"));
        assert_eq!(views.default_view(), "Front");
        let names: Vec<&str> = views.views.iter().map(|v| v.name.as_str()).collect();
        assert_eq!(
            names,
            [PRIMARY_VIEW, "Default", "Front"],
            "the primary view first, then the stored order"
        );
        let hidden: Vec<usize> = views.views.iter().map(|v| v.hidden_components()).collect();
        assert_eq!(hidden, [0, 1, 1], "a path stored twice counts once");
        // the view chosen in the viewer, not the active one
        assert_eq!(shown(&bytes, Some("Default")), [2, 3]);
        assert_eq!(shown(&bytes, Some("Front")), [1, 2]);
        assert_eq!(shown(&bytes, Some(PRIMARY_VIEW)), [1, 2, 3]);
        // no name: the active view; a name the file does not have hides
        // nothing, like the primary view
        assert_eq!(shown(&bytes, None), [1, 2]);
        assert_eq!(shown(&bytes, Some("Back")), [1, 2, 3]);
        // no design views stored: none to choose
        assert_eq!(design_views_of(&assembly_2027(None)), None);
        // not an assembly at all
        assert_eq!(design_views_of(b"not a compound file"), None);
    }

    #[test]
    fn the_primary_view_is_offered_once_and_only_an_offered_view_is_active() {
        fn names(v: &DesignViews) -> Vec<&str> {
            v.views.iter().map(|v| v.name.as_str()).collect()
        }
        // the primary view was active when the file was saved
        let bytes = assembly_2027(Some(design_views(
            PRIMARY_VIEW,
            &[("Default", &[&[1]], &[])],
        )));
        let views = design_views_of(&bytes).unwrap();
        assert_eq!(views.active.as_deref(), Some(PRIMARY_VIEW));
        assert_eq!(names(&views), [PRIMARY_VIEW, "Default"]);
        assert_eq!(shown(&bytes, None), [1, 2, 3]);
        // a stored view of that name is not offered a second time, and the
        // primary view hides nothing
        let bytes = assembly_2027(Some(design_views(
            PRIMARY_VIEW,
            &[("Default", &[], &[]), (PRIMARY_VIEW, &[&[2]], &[])],
        )));
        let views = design_views_of(&bytes).unwrap();
        assert_eq!(names(&views), [PRIMARY_VIEW, "Default"]);
        assert_eq!(shown(&bytes, None), [1, 2, 3]);
        // the stored name is none of the views read: nothing is active, and
        // everything is shown
        let bytes = assembly_2027(Some(design_views("Master", &[("Default", &[&[1]], &[])])));
        let views = design_views_of(&bytes).unwrap();
        assert_eq!(views.active, None);
        assert_eq!(views.default_view(), PRIMARY_VIEW);
        assert_eq!(names(&views), [PRIMARY_VIEW, "Default"]);
        assert_eq!(shown(&bytes, None), [1, 2, 3]);
    }

    #[test]
    fn one_record_without_a_title_is_enough_for_the_design_views() {
        // two records kept a title (#649), one of them with flag 0x40
        let mixed = doc(
            &[(1, r"C:\A\Shaft.ipt"), (2, r"C:\A\Bolt.ipt")],
            &[
                (1, 1, "Shaft:1", true),
                (1, 2, "Shaft:2", false),
                (2, 3, "", true),
            ],
        );
        let views = design_views("Front", &[("Front", &[&[3]], &[])]);
        let bytes = with_views(mixed.clone(), Some(views));
        assert_eq!(
            shown(&bytes, None),
            [1, 2],
            "the view decides, not the flag"
        );
        assert_eq!(design_views_of(&bytes).unwrap().views.len(), 2);
        assert_eq!(shown(&with_views(mixed, None), None), [1, 2, 3]);
    }

    #[test]
    fn hidden_components_are_paths_through_the_sub_assemblies() {
        // 3 is hidden inside 1, 7 inside 1 inside 3; 99 is no longer in the
        // assembly
        let bytes = assembly_2027(Some(design_views(
            "Front",
            &[(
                "Front",
                &[&[2], &[1, 3], &[3, 1, 7], &[99], &[99, 1], &[99, 2, 3]],
                &[],
            )],
        )));
        let views = design_views_of(&bytes).unwrap();
        let front = views.get("Front").unwrap();
        assert_eq!(
            front.rules.entries,
            [hides(&[1, 3]), hides(&[2]), hides(&[3, 1, 7])],
            "the paths of the deleted component are left out"
        );
        assert_eq!(front.hidden_components(), 1);
        assert_eq!(shown(&bytes, None), [1, 3], "only 2 is hidden itself");
        assert_eq!(rules_of(&bytes, 1).entries, [hides(&[3])]);
        assert_eq!(rules_of(&bytes, 2).entries, [hides(&[])]);
        assert_eq!(rules_of(&bytes, 3).entries, [hides(&[1, 7])]);
    }

    #[test]
    fn a_shown_entry_does_not_hide() {
        // sections: 0 list, 1 view, 2 to 4 entries
        let mut views = design_views("Front", &[("Front", &[&[1], &[2], &[3, 4]], &[])]);
        views[2].1 = entry(&[1], false);
        views[4].1 = entry(&[3, 4], false);
        let bytes = assembly_2027(Some(views));
        assert_eq!(shown(&bytes, None), [1, 3]);
        assert_eq!(rules_of(&bytes, 1).entries, [shows(&[])]);
        assert_eq!(rules_of(&bytes, 3).entries, [shows(&[4])]);
        let views = design_views_of(&bytes).unwrap();
        assert_eq!(views.get("Front").unwrap().hidden_components(), 1);
    }

    #[test]
    fn components_show_the_design_view_their_assembly_links_them_to() {
        let views: [ViewSpec; 2] = [
            ("Default", &[], &[(&[3], "Closed")]),
            (
                "Front",
                &[&[1, 5]],
                &[
                    (&[1], "Open"),
                    (&[1, 4], "Cut"),
                    (&[99], "Open"),
                    (&[2], ""),
                ],
            ),
        ];
        let bytes = assembly_2027(Some(design_views("Front", &views)));
        let first = rules_of(&bytes, 1);
        assert_eq!(first.view(), "Open");
        assert_eq!(first.links, [linked(&[], "Open"), linked(&[4], "Cut")]);
        assert_eq!(first.entries, [hides(&[5])]);
        // without a link, or with one that names nothing: the primary view
        assert_eq!(rules_of(&bytes, 2).view(), PRIMARY_VIEW);
        assert_eq!(rules_of(&bytes, 3), ViewRules::default());
        // with "Default" active other components are linked
        let bytes = assembly_2027(Some(design_views("Default", &views)));
        assert_eq!(rules_of(&bytes, 3).view(), "Closed");
        assert_eq!(rules_of(&bytes, 1), ViewRules::default());
    }

    #[test]
    fn what_stands_below_a_link_is_read_too() {
        // the view names only the link (section 2); the link refers to an
        // entry (3) and a further link (4) that refers to an entry (5) and
        // back to the first link; all paths start at the assembly
        let mut views = design_views("Front", &[("Front", &[], &[(&[1], "Open")])]);
        assert_eq!(views.len(), 3);
        views[2].1 = link(&[1], "Open", &[3, 4]);
        views.push((2, entry(&[1, 6], true)));
        views.push((3, link(&[1, 4], "Cut", &[5, 2])));
        views.push((2, entry(&[1, 4, 8], false)));
        let bytes = assembly_2027(Some(views));
        assert_eq!(
            rules_of(&bytes, 1),
            ViewRules {
                entries: vec![shows(&[4, 8]), hides(&[6])],
                links: vec![linked(&[], "Open"), linked(&[4], "Cut")],
            }
        );
        assert_eq!(shown(&bytes, None), [1, 2, 3]);
    }

    #[test]
    fn paths_up_to_release_2023_are_sections_of_their_own() {
        // the entry holds a ref to the path (section 3), then the byte
        let by_ref = |section: u32, shown: u8| {
            let mut p = vec![0u8; 6];
            p.extend((section + 1).to_le_bytes());
            p.push(shown);
            p
        };
        let with = |entry: Vec<u8>| {
            let mut views = design_views("Front", &[("Front", &[&[9]], &[])]);
            views[2].1 = entry;
            views.push((4, head(&[2])));
            assembly_2027(Some(views))
        };
        assert_eq!(shown(&with(by_ref(3, 0)), None), [1, 3]);
        assert_eq!(shown(&with(by_ref(3, 1)), None), [1, 2, 3]);
        // a ref to a section that is no path, and one to nowhere
        assert_eq!(shown(&with(by_ref(1, 0)), None), [1, 2, 3]);
        assert_eq!(shown(&with(by_ref(77, 0)), None), [1, 2, 3]);
    }

    /// The child `id` of a sub-assembly whose shown view says `rules` of it.
    fn child(id: u32, rules: ViewRules) -> Component {
        let mut c = component("Pin.ipt", &[[0.0; 4]; 4]);
        c.occurrence = Some(Occurrence {
            state: String::new(),
            id,
            key: id + 100,
            overrides: Vec::new(),
            rules,
        });
        c
    }

    #[test]
    fn the_outermost_assembly_decides_what_a_sub_assembly_shows() {
        // what the assembly above says about its component, a sub-assembly:
        // hide 5, show 7, show 4 in "Cut" and hide 6 inside it
        let above = ViewRules {
            entries: vec![hides(&[4, 6]), hides(&[5]), shows(&[7])],
            links: vec![linked(&[], "Open"), linked(&[4], "Cut")],
        }
        .by_component();
        assert_eq!(above.len(), 3, "the empty path is about the place itself");
        // the view shown of the sub-assembly hides 7 and 8
        let hidden = || ViewRules {
            entries: vec![hides(&[])],
            links: Vec::new(),
        };
        let passed = |id: u32, rules: ViewRules| ViewRules::passed_down(&above, &child(id, rules));
        assert!(passed(5, ViewRules::default()).is_hidden());
        assert!(!passed(7, hidden()).is_hidden(), "shown by the one above");
        assert!(passed(8, hidden()).is_hidden());
        // it links 4 to "Half" and hides 9 in it: the outermost link counts,
        // what is hidden adds up
        let own = ViewRules {
            entries: vec![hides(&[9])],
            links: vec![linked(&[], "Half")],
        };
        let four = passed(4, own.clone());
        assert!(!four.is_hidden());
        assert_eq!(four.view(), "Cut");
        assert_eq!(four.entries, [hides(&[6]), hides(&[9])]);
        // a component nothing above leads to: only what its assembly says
        assert_eq!(passed(3, own.clone()), own);
        // a component without an occurrence (other CAD systems): nothing
        let other = component("Pin.ipt", &[[0.0; 4]; 4]);
        assert_eq!(ViewRules::passed_down(&above, &other), ViewRules::default());
    }

    #[test]
    fn damaged_design_views_never_panic_and_hide_nothing_they_do_not_name() {
        // sections: 0 list, 1 view, 2 and 3 entries, 4 and 5 links
        let good = || {
            design_views(
                "Front",
                &[("Front", &[&[2], &[1, 4]], &[(&[1], "Open"), (&[3], "Cut")])],
            )
        };
        assert_eq!(good().len(), 6);
        // the payload `bytes` in place of the section `at`
        let with = |at: usize, bytes: Vec<u8>| {
            let mut views = good();
            views[at].1 = bytes;
            assembly_2027(Some(views))
        };
        assert_eq!(shown(&with(2, entry(&[2], true)), None), [1, 3]);
        // an entry cut anywhere, also before its last byte: not read
        let whole = entry(&[2], true);
        for cut in 0..whole.len() {
            let bytes = with(2, whole[..cut].to_vec());
            assert_eq!(shown(&bytes, None), [1, 2, 3], "cut at {cut}");
        }
        // the view and a link cut anywhere: a shorter answer
        for at in [1, 4] {
            for cut in 0..good()[at].1.len() {
                let bytes = with(at, good()[at].1[..cut].to_vec());
                assert!((2..=3).contains(&shown(&bytes, None).len()));
            }
        }
        // a last byte that is neither 0 nor 1
        let mut other = whole.clone();
        other[whole.len() - 1] = 2;
        assert_eq!(shown(&with(2, other), None), [1, 2, 3]);
        // a path without ids, one that is too long, a count beyond the data
        assert_eq!(shown(&with(2, entry(&[], true)), None), [1, 2, 3]);
        let long = [2; MAX_VIEW_PATH + 1];
        assert_eq!(shown(&with(2, entry(&long, true)), None), [1, 2, 3]);
        let mut huge = whole.clone();
        huge[10..14].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(shown(&with(2, huge), None), [1, 2, 3]);
        // a link whose name is longer than its section: no link
        let mut endless = head(&[1]);
        endless.extend(u32::MAX.to_le_bytes());
        assert_eq!(rules_of(&with(4, endless), 1).view(), PRIMARY_VIEW);
        // refs to nothing, to the list, to the view itself, to no section
        let mut view = vec![0u8; 6];
        view.extend(text16("Front"));
        let to = [0, 0x8000_0000, 1, 2, u32::MAX, 3 | 0x8000_0000];
        view.extend(array(0, to.len(), &words_of(&to)));
        assert_eq!(shown(&with(1, view), None), [1, 3]);
    }

    #[test]
    fn design_views_that_say_too_much_are_not_read() {
        let bytes = assembly_2027(Some(design_views(
            "Front",
            &[("Front", &[&[2]], &[(&[1], "Open")])],
        )));
        let mut ole = cfb::CompoundFile::open(io::Cursor::new(bytes)).unwrap();
        let segment = invpart::segment(&mut ole, DESIGN_VIEWS, MAX_SEGMENT)
            .unwrap()
            .unwrap();
        let sections: Vec<invpart::Section> = segment.sections().map(Result::unwrap).collect();
        // the entry (section 2) and the link (section 3): each is read once,
        // however often it is named
        let mut left = sections[2].payload.len() + sections[3].payload.len();
        let rules = view_rules(&segment, &sections, vec![3, 3, 4, 4, 3], &mut left).unwrap();
        assert_eq!(rules.entries, [hides(&[2])]);
        assert_eq!(rules.links, [linked(&[1], "Open")]);
        assert_eq!(left, 0);
        // nothing left for another one
        assert_eq!(view_rules(&segment, &sections, vec![3], &mut left), None);
        // refs to other sections cost nothing
        assert_eq!(
            view_rules(&segment, &sections, vec![1, 2, 9], &mut left),
            Some(ViewRules::default())
        );
    }

    #[test]
    fn design_views_are_not_offered_when_every_record_has_a_title() {
        // older files: the flag decides (checked with files of 2019 to 2022),
        // so no design view is offered and none is applied
        let doc = doc(
            &[(1, r"C:\A\Shaft.ipt")],
            &[
                (1, 1, "Shaft:1", true),
                (1, 2, "Shaft:2", true),
                (1, 3, "Shaft:3", true),
            ],
        );
        let views = design_views(
            "Front",
            &[
                ("Default", &[&[1]], &[]),
                ("Front", &[&[2]], &[(&[1], "Open")]),
            ],
        );
        let bytes = with_views(doc, Some(views));
        assert_eq!(design_views_of(&bytes), None);
        assert_eq!(shown(&bytes, Some("Default")), [1, 2, 3]);
        assert_eq!(rules_of(&bytes, 1), ViewRules::default());
    }

    #[test]
    fn titled_records_keep_flag_0x40_as_hidden() {
        // every record has a title: the flag decides, the design views are
        // not read
        let doc = doc(
            &[(1, r"C:\A\Shaft.ipt"), (2, r"C:\A\Bolt.ipt")],
            &[
                (1, 1, "Shaft:1", true),
                (1, 2, "Shaft:2", false),
                (2, 3, "Bolt:1", true),
            ],
        );
        let views = design_views("Front", &[("Default", &[], &[]), ("Front", &[&[3]], &[])]);
        let bytes = with_views(doc, Some(views));
        assert_eq!(ids(&components(&bytes).unwrap()), [1, 3]);
        // listed for the assembly above, marked as hidden
        assert_eq!(rules_of(&bytes, 2).entries, [hides(&[])]);
    }

    #[test]
    fn since_inventor_2024_the_design_views_decide_also_when_every_record_has_a_title() {
        let mut doc = doc(
            &[(1, r"C:\A\Shaft.ipt"), (2, r"C:\A\Bolt.ipt")],
            &[
                (1, 1, "Shaft:1", true),
                (1, 2, "Shaft:2", false),
                (2, 3, "Bolt:1", true),
            ],
        );
        doc.splice(..2, VIEWS_SINCE.to_le_bytes());
        let views = design_views("Front", &[("Default", &[], &[]), ("Front", &[&[3]], &[])]);
        let bytes = with_views(doc.clone(), Some(views));
        // flag 0x40 (BOM structure Reference) hides nothing
        assert_eq!(shown(&bytes, None), [1, 2]);
        assert_eq!(shown(&bytes, Some("Default")), [1, 2, 3]);
        let listed = design_views_of(&bytes).unwrap().views;
        assert_eq!(listed.len(), 3, "the primary view and the two stored");
        // nor does it without design views
        assert_eq!(shown(&with_views(doc, None), None), [1, 2, 3]);
    }

    #[test]
    fn records_that_start_with_0_mark_suppressed_occurrences_too() {
        // the public description of the property blocks: 0 or 1; every file
        // seen here has 1
        let block = |name: u8, suppression: u8, value: u8| {
            let mut b = vec![0xEE; 9];
            b.push(name);
            b.extend(NAME_RECORD);
            b.extend(text16("Bolt"));
            b.extend([0; SUPPRESSION_AFTER_NAME]);
            b.push(suppression);
            b.extend(SUPPRESSION_RECORD);
            b.push(value);
            b
        };
        for (name, suppression) in [(1, 1), (0, 1), (1, 0), (0, 0)] {
            let b = block(name, suppression, 1);
            assert!(suppressed(&b, 0, b.len()), "{name} {suppression}");
            assert!(!suppressed(&b, 0, b.len() - 1), "cut before the value");
            let b = block(name, suppression, 0);
            assert!(!suppressed(&b, 0, b.len()), "{name} {suppression}");
        }
        for (name, suppression) in [(2, 1), (1, 2)] {
            let b = block(name, suppression, 1);
            assert!(!suppressed(&b, 0, b.len()), "{name} {suppression}");
        }
    }

    #[test]
    fn identity_and_minus_one_elements() {
        let mut p = 0x7BDE_8421u32.to_le_bytes().to_vec();
        let (m, end) = matrix(&p, 0).unwrap();
        assert_eq!(end, 4);
        assert_eq!(
            m,
            [
                [1., 0., 0., 0.],
                [0., 1., 0., 0.],
                [0., 0., 1., 0.],
                [0., 0., 0., 1.]
            ]
        );
        // a bottom row other than 0 0 0 1 is refused
        p = (0x7BDE_8421u32 & !(1 << 15) & !(1 << 31))
            .to_le_bytes()
            .to_vec();
        p.extend(2.0f64.to_le_bytes());
        assert!(matrix(&p, 0).is_none());
        // both bits: minus one
        let mirror = 0x7BDE_8421u32 | 1 << 16;
        assert_eq!(matrix(&mirror.to_le_bytes(), 0).unwrap().0[0][0], -1.0);
    }

    #[test]
    fn files_that_are_no_inventor_assemblies() {
        assert!(components(b"ISO-10303-21;").is_none());
        assert!(components(&[]).is_none());
        // a part: no placement segment
        let part = file(&[("PmGraphicsSegment", &[1], vec![])], &[]);
        assert!(components(&part).is_none());
        // placements but no readable file table
        let bytes = assembly(vec![(0, placement(1, [0.0; 3], true))], vec![0; 200]);
        assert!(components(&bytes).is_none());
    }

    #[test]
    fn damaged_assemblies_never_panic() {
        let bytes = assembly(
            vec![(0, placement(1, [1.0, 2.0, 3.0], true))],
            doc(&[(1, r"C:\A\Shaft.ipt")], &[(1, 1, "Shaft:1", true)]),
        );
        assert_eq!(components(&bytes).unwrap().len(), 1);
        let d = doc(&[(1, r"C:\A\Shaft.ipt")], &[(1, 1, "Shaft:1", true)]);
        for cut in 0..d.len() {
            if let Some((files, end)) = file_table(&d[..cut]) {
                let _ = occurrences(&d[..cut], end, &files, &HashSet::from([1]));
            }
        }
        let p = placement(1, [1.0, 2.0, 3.0], true);
        for cut in 0..p.len() {
            let _ = matrix(&p[..cut], 14);
        }
    }
}
