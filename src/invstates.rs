//! Model states of Autodesk Inventor assemblies (`.iam`), from the stream
//! `UFRxDoc` (see `docs/src/research/inventor-model-states.md`; #650, #651,
//! #654).
//!
//! The table lists every model state of the file, also those that have no
//! member document:
//!
//! ```text
//! u32 number of states (2 or more)
//! per state:
//!   u8 2 | u32 n, n × UTF-16 name (empty for [Primary] in some files)
//!   | u32 0 | u8 4 | 16 bytes | u32 0
//!   | u32 entries | per entry:
//!       u32 n, n × UTF-16 occurrence id in decimal | u8 flags | u16
//!       | u16 names | names × (u32 n, n × UTF-16) | u16 0
//!   | 4 bytes
//! ```
//!
//! Flag 1: the occurrence is suppressed in this state. Flag 2: the component
//! it places is in the named model state of its own file (without it: its
//! `[Primary]`). The stream repeats the entries of the state that was active
//! when the file was saved under the name `___LODFactoryRep`.
//!
//! `[Primary]` is the first state of the table; its name is empty, or the
//! reserved name in brackets, in the language of the Inventor that saved it.
//!
//! Read strictly: a table that does not add up, or no state that matches the
//! repeated entries, means no model states, never guessed ones. States with
//! the same entries can differ in their placements; which of them was active
//! is told by the id the file was saved with, if it can be read.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::unreachable
)]

use std::{
    collections::{HashMap, HashSet},
    io::{self, Read, Seek},
    path::Path,
};

use crate::invpart::{self, u16_at, u32_at};

/// The name of the model state every file has, where the table stores none.
pub const PRIMARY_STATE: &str = "[Primary]";
/// The entry that repeats the state active at the last save.
const ACTIVE_COPY: &str = "___LODFactoryRep";
/// The storage with one document per model state that was used.
pub const MEMBERS: &str = "/MemberDocs";
/// Largest `UFRxDoc` read.
const MAX_DOC: u64 = 32 * 1024 * 1024;
/// Model states and entries per state read at most.
const MAX_STATES: usize = 1_000;
const MAX_ENTRIES: usize = 100_000;
/// Entries of all states of a table together at most.
const MAX_ALL_ENTRIES: usize = 150_000;
/// Bytes read at most while looking for the table, all places it could start
/// taken together.
const MAX_SEARCH: usize = 64 * 1024 * 1024;
/// What looking at one of those places costs at least.
const START_COST: usize = 1024;
/// Longest state name read (UTF-16 code units).
const MAX_STATE_NAME: usize = 512;

const SUPPRESSED: u8 = 1;
const OTHER_STATE: u8 = 2;

/// What a model state says about one occurrence.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
struct Entry {
    id: u32,
    flags: u8,
    /// The model state of the component; empty: its `[Primary]`.
    component: String,
}

/// One model state.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ModelState {
    pub name: String,
    /// The file's `[Primary]`, under whatever name.
    primary: bool,
    entries: HashMap<u32, Entry>,
}

impl ModelState {
    /// Whether the occurrence `id` is suppressed in this state.
    pub fn suppresses(&self, id: u32) -> bool {
        self.entries
            .get(&id)
            .is_some_and(|e| e.flags & SUPPRESSED != 0)
    }

    /// The model state the occurrence `id` shows of its component; empty:
    /// the component's `[Primary]`.
    pub fn component_state(&self, id: u32) -> &str {
        self.entries.get(&id).map_or("", |e| e.component.as_str())
    }
}

/// The model states of a file, `[Primary]` first.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ModelStates {
    pub states: Vec<ModelState>,
    /// The first state with the entries of the one active at the last save.
    active: usize,
    /// No other state has the same entries.
    certain: bool,
}

impl ModelStates {
    /// The size of the table, in records.
    pub fn weight(&self) -> usize {
        self.states
            .iter()
            .map(|s| {
                let entries = s.entries.values().map(|e| 1 + e.component.len() / 256);
                1 + s.name.len() / 256 + entries.sum::<usize>()
            })
            .sum()
    }

    /// The name of the state that was active at the last save; `None` when
    /// several states say the same and it cannot be told which.
    pub fn active(&self) -> Option<&str> {
        self.certain
            .then(|| self.states.get(self.active))
            .flatten()
            .map(|s| s.name.as_str())
    }

    /// Whether the file has a state of this name.
    pub fn has(&self, name: &str) -> bool {
        self.states.iter().any(|s| s.name == name)
    }

    /// The state asked for: without a name the one active at the last save,
    /// with the empty name or `[Primary]` the primary one. `None` when the
    /// file does not offer it; another state never stands in for it.
    pub fn shown(&self, name: Option<&str>) -> Option<&ModelState> {
        let Some(name) = name else {
            return self.states.get(self.active);
        };
        self.states
            .iter()
            .find(|s| s.name == name)
            .or_else(|| self.states.iter().find(|s| is_primary(name) && s.primary))
    }

    /// Only the states that can be shown completely from the main document:
    /// an occurrence some state suppresses and the document does not place
    /// (`placed`) is missing from every state that has it. `None` when the
    /// active state is one of those.
    pub(crate) fn complete(self, placed: impl Fn(u32) -> bool) -> Option<Self> {
        let unplaced: HashSet<u32> = self
            .states
            .iter()
            .flat_map(|s| s.entries.keys().copied())
            .filter(|&id| !placed(id))
            .collect();
        let whole = |s: &ModelState| unplaced.iter().all(|&id| s.suppresses(id));
        let active = self.states.get(self.active).filter(|s| whole(s))?;
        let name = active.name.clone();
        let states: Vec<ModelState> = self.states.into_iter().filter(|s| whole(s)).collect();
        let active = states.iter().position(|s| s.name == name)?;
        Some(ModelStates {
            states,
            active,
            certain: self.certain,
        })
    }
}

/// Whether `name` stands for the primary model state.
pub fn is_primary(name: &str) -> bool {
    name.is_empty() || name == PRIMARY_STATE
}

/// What is left of a search: every byte read is taken off.
struct Budget(usize);

impl Budget {
    /// `None` once the work is used up; nothing is left then.
    fn take(&mut self, n: usize) -> Option<()> {
        match self.0.checked_sub(n) {
            Some(left) => {
                self.0 = left;
                Some(())
            }
            None => {
                self.0 = 0;
                None
            }
        }
    }
}

/// UTF-16 text with a `u32` length, without control characters; the text
/// and where it ends.
fn text(d: &[u8], at: usize, max: usize) -> Option<(String, usize)> {
    let n = usize::try_from(u32_at(d, at)?).ok()?;
    if n > max {
        return None;
    }
    let end = at.checked_add(4)?.checked_add(n.checked_mul(2)?)?;
    let units: Vec<u16> = d
        .get(at + 4..end)?
        .chunks_exact(2)
        .filter_map(|c| c.try_into().ok().map(u16::from_le_bytes))
        .collect();
    let s = String::from_utf16(&units).ok()?;
    (!s.chars().any(char::is_control)).then_some((s, end))
}

/// The entries of one state at `at` (their number first) and where they end.
fn entries(d: &[u8], at: usize, budget: &mut Budget) -> Option<(Vec<Entry>, usize)> {
    let count = usize::try_from(u32_at(d, at)?).ok()?;
    if count > MAX_ENTRIES {
        return None;
    }
    let mut at = at + 4;
    let mut out = Vec::new();
    for _ in 0..count {
        let start = at;
        let (id, end) = text(d, at, 10)?;
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let flags = *d.get(end)?;
        let names = u16_at(d, end + 3)?;
        if flags == 0 || flags & !(SUPPRESSED | OTHER_STATE) != 0 {
            return None;
        }
        if names != u16::from(flags & OTHER_STATE != 0) {
            return None;
        }
        at = end + 5;
        let mut component = String::new();
        if names == 1 {
            (component, at) = text(d, at, MAX_STATE_NAME)?;
        }
        if u16_at(d, at)? != 0 {
            return None;
        }
        at += 2;
        budget.take(at - start)?;
        out.push(Entry {
            id: id.parse().ok()?,
            flags,
            component,
        });
    }
    Some((out, at))
}

/// The `count` states from `at`, if every one has the known shape and no
/// occurrence is named twice in one: (name, is `[Primary]`, entries).
fn table(
    d: &[u8],
    mut at: usize,
    count: usize,
    budget: &mut Budget,
) -> Option<Vec<(String, bool, Vec<Entry>)>> {
    let mut out: Vec<(String, bool, Vec<Entry>)> = Vec::new();
    let mut names = HashSet::new();
    let mut all = 0usize;
    for _ in 0..count {
        if d.get(at) != Some(&2) {
            return None;
        }
        let (mut name, end) = text(d, at + 1, MAX_STATE_NAME)?;
        if d.get(end..end + 5)? != [0, 0, 0, 0, 4] || d.get(end + 21..end + 25)? != [0; 4] {
            return None;
        }
        budget.take(end + 25 - at)?;
        let (list, after) = entries(d, end + 25, budget)?;
        all = all.saturating_add(list.len());
        if all > MAX_ALL_ENTRIES {
            return None;
        }
        let mut ids = HashSet::new();
        if !list.iter().all(|e| ids.insert(e.id)) {
            return None;
        }
        let reserved = name.is_empty() || (name.starts_with('[') && name.ends_with(']'));
        let primary = out.is_empty() && reserved;
        if primary && name.is_empty() {
            name = PRIMARY_STATE.to_string();
        }
        if name.is_empty() || !names.insert(name.clone()) {
            return None;
        }
        out.push((name, primary, list));
        at = after + 4;
    }
    Some(out)
}

/// The entries repeated for the state active at the last save.
fn active_entries(d: &[u8]) -> Option<Vec<Entry>> {
    let mut name = u32::try_from(ACTIVE_COPY.len())
        .ok()?
        .to_le_bytes()
        .to_vec();
    name.extend(ACTIVE_COPY.encode_utf16().flat_map(u16::to_le_bytes));
    let at = d.windows(name.len()).position(|w| w == name.as_slice())?;
    // two u32, then the number of entries
    entries(d, at + name.len() + 8, &mut Budget(MAX_SEARCH)).map(|(list, _)| list)
}

/// The model states in the content of `UFRxDoc`; `None` for a file with one
/// state, or when the table or the active state cannot be told.
pub fn read(d: &[u8]) -> Option<ModelStates> {
    read_within(d, &mut Budget(MAX_SEARCH))
}

fn read_within(d: &[u8], budget: &mut Budget) -> Option<ModelStates> {
    // the number of states, then the first state
    let mut found = None;
    for at in 4..d.len() {
        if d.get(at) != Some(&2) {
            continue;
        }
        let count = usize::try_from(u32_at(d, at - 4)?).ok()?;
        if !(2..=MAX_STATES).contains(&count) {
            continue;
        }
        budget.take(START_COST)?;
        found = table(d, at, count, budget);
        if found.is_some() {
            break;
        }
    }
    let found = found?;
    let mut active = active_entries(d)?;
    active.sort_unstable();
    let matching: Vec<usize> = found
        .iter()
        .enumerate()
        .filter(|(_, (_, _, list))| {
            let mut list = list.clone();
            list.sort_unstable();
            list == active
        })
        .map(|(at, _)| at)
        .collect();
    let first = *matching.first()?;
    let states: Vec<ModelState> = found
        .into_iter()
        .map(|(name, primary, list)| ModelState {
            name,
            primary,
            entries: list.into_iter().map(|e| (e.id, e)).collect(),
        })
        .collect();
    // of several with the same entries the one whose id the file names
    let told = match matching.as_slice() {
        [one] => Some(*one),
        several => saved_among(d, &states).filter(|at| several.contains(at)),
    };
    Some(ModelStates {
        states,
        active: told.unwrap_or(first),
        certain: told.is_some(),
    })
}

/// Which of `states` was active at the last save, by the id the file names.
fn saved_among(d: &[u8], states: &[ModelState]) -> Option<usize> {
    let id = saved_state(d)?;
    if id == 1 {
        return states.iter().position(|s| s.primary);
    }
    let sections = sections(d, states);
    let mut found = sections.iter().filter(|s| u32::from(s.number) + 2 == id);
    let section = found.next()?;
    if found.next().is_some() {
        return None;
    }
    states.iter().position(|s| s.name == section.state)
}

/// The keys of the member documents of the file.
pub(crate) fn member_keys<F: Read + Seek>(ole: &cfb::CompoundFile<F>) -> Vec<String> {
    match ole.read_storage(MEMBERS) {
        Ok(entries) => entries
            .filter(|e| e.is_storage())
            .take(MAX_STATES)
            .map(|e| e.name().to_string())
            .collect(),
        Err(_) => Vec::new(),
    }
}

/// The key of the member document of each model state: the table of states
/// names it behind the state's name (`01 01 00 00`, then the key). Of
/// several places for one name the first counts.
fn member_documents(d: &[u8], keys: &[String]) -> HashMap<String, String> {
    let keys: HashSet<&str> = keys.iter().map(String::as_str).collect();
    let mut out = HashMap::new();
    let mut seen = 0;
    for (at, _) in d.windows(4).enumerate().filter(|(_, w)| *w == [1, 1, 0, 0]) {
        let Some((key, _)) = text(d, at + 4, 64) else {
            continue;
        };
        if !keys.contains(key.as_str()) {
            continue;
        }
        // the name ends here, and its length is in front of it
        for units in 1..=MAX_STATE_NAME {
            let Some(start) = at.checked_sub(units * 2 + 4) else {
                break;
            };
            if u32_at(d, start) != u32::try_from(units).ok() {
                continue;
            }
            if let Some((name, end)) = text(d, start, MAX_STATE_NAME) {
                if end == at {
                    out.entry(name).or_insert_with(|| key.clone());
                }
            }
        }
        seen += 1;
        if seen >= MAX_STATES {
            break;
        }
    }
    out
}

/// The member document of a model state other than `[Primary]`.
pub(crate) struct Member {
    pub state: String,
    /// Its storage (`/MemberDocs/<key>`).
    pub storage: String,
    /// Where `UFRxDoc` holds its file table and occurrence records.
    pub section: std::ops::Range<usize>,
    /// The document written at the last save. Inventor brings the others up
    /// to date only when their model state is activated: theirs, and the main
    /// document, can lack components and keep deleted ones.
    pub saved: bool,
}

/// The member documents that belong to `states`. Behind the main document
/// `UFRxDoc` holds one section per state other than `[Primary]`:
///
/// ```text
/// name | u16 n | u16 1 | key of the member document | u32 0
/// | u32 entries | entries (like in the table) | … | file table | records
/// ```
///
/// The state numbered `n` has the id `n + 2` ([`saved_state`]).
pub(crate) fn members<F: Read + Seek>(
    ole: &cfb::CompoundFile<F>,
    d: &[u8],
    states: Option<&ModelStates>,
) -> Vec<Member> {
    let Some(states) = states else {
        return Vec::new();
    };
    let keys: HashSet<String> = member_keys(ole).into_iter().collect();
    let sections = sections(d, &states.states);
    let mut active = active_entries(d).unwrap_or_default();
    active.sort_unstable();
    let ends = sections.iter().skip(1).map(|s| s.start);
    let ends = ends.chain(std::iter::once(d.len()));
    let mut out = Vec::new();
    for (s, end) in sections.iter().zip(ends) {
        if !keys.contains(&s.key) {
            continue;
        }
        out.push(Member {
            state: s.state.clone(),
            storage: format!("{MEMBERS}/{}", s.key),
            section: s.start..end,
            saved: states.active() == Some(s.state.as_str()) && s.entries == active,
        });
    }
    out
}

/// A section of `UFRxDoc` (see [`members`]).
struct Section {
    state: String,
    number: u16,
    key: String,
    entries: Vec<Entry>,
    /// Behind the key.
    start: usize,
}

/// The sections of `states` in stream order, the first of each state.
fn sections(d: &[u8], states: &[ModelState]) -> Vec<Section> {
    let mut wanted: HashSet<&str> = states
        .iter()
        .filter(|s| !s.primary)
        .map(|s| s.name.as_str())
        .collect();
    let mut budget = Budget(MAX_SEARCH);
    let mut out = Vec::new();
    for at in 0..d.len() {
        if wanted.is_empty() {
            break;
        }
        // cheap first: a length, and behind the name the u16 1
        let Some(units) = u32_at(d, at).and_then(|n| usize::try_from(n).ok()) else {
            break;
        };
        let end = at + 4 + 2 * units.min(MAX_STATE_NAME);
        if !(1..=MAX_STATE_NAME).contains(&units) || u16_at(d, end + 2) != Some(1) {
            continue;
        }
        if budget.take(START_COST).is_none() {
            break;
        }
        let Some((name, _)) = text(d, at, MAX_STATE_NAME) else {
            continue;
        };
        if !wanted.contains(name.as_str()) {
            continue;
        }
        if let Some(section) = section(d, name, end, &mut budget) {
            wanted.remove(section.state.as_str());
            out.push(section);
        }
    }
    out
}

/// The section of the state `state` whose name ends at `end`.
fn section(d: &[u8], state: String, end: usize, budget: &mut Budget) -> Option<Section> {
    let number = u16_at(d, end)?;
    let (key, start) = text(d, end + 4, 64)?;
    if key.is_empty() || u32_at(d, start)? != 0 {
        return None;
    }
    let (mut entries, _) = entries(d, start + 4, budget)?;
    entries.sort_unstable();
    Some(Section {
        state,
        number,
        key,
        entries,
        start,
    })
}

/// The id of the model state a file with several states was saved in (1:
/// `[Primary]`); the record stands in front of the package appended to
/// `UFRxDoc`.
fn saved_state(d: &[u8]) -> Option<u32> {
    const HEAD: [u8; 6] = [3, 0, 0x90, 0, 0, 0];
    d.windows(HEAD.len()).enumerate().find_map(|(at, w)| {
        let package = d.get(at + 18..at + 22) == Some(b"PK\x03\x04".as_slice());
        (w == HEAD && u32_at(d, at + 10) == Some(0) && package)
            .then(|| u32_at(d, at + 6))
            .flatten()
    })
}

/// What a part file says about its model states.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PartStates {
    /// The main document may hold the shape of another state than
    /// `[Primary]`: there are member documents, and the file does not say
    /// that `[Primary]` was active when it was saved.
    pub primary_unsure: bool,
    /// By state name, the storage (e.g. `/MemberDocs/x…`) whose `RSeStorage`
    /// holds that state's shape.
    pub documents: HashMap<String, String>,
}

/// [`PartStates`] of the file at `path`, read once for all states. An error
/// means the file could not be read, not that it has no states.
pub fn part_states(path: &Path) -> io::Result<PartStates> {
    let file = io::BufReader::new(std::fs::File::open(path)?);
    let mut ole = match cfb::CompoundFile::open(file) {
        Ok(ole) => ole,
        // not a compound file: that does not change
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof
            ) =>
        {
            return Ok(PartStates::default())
        }
        Err(e) => return Err(e),
    };
    let keys = member_keys(&ole);
    if keys.is_empty() {
        return Ok(PartStates::default());
    }
    let Ok(doc) = invpart::read_stream(&mut ole, Path::new("/UFRxDoc"), MAX_DOC) else {
        return Ok(PartStates {
            primary_unsure: true,
            documents: HashMap::new(),
        });
    };
    Ok(PartStates {
        primary_unsure: saved_state(&doc) != Some(1),
        documents: member_documents(&doc, &keys)
            .into_iter()
            .map(|(name, key)| (name, format!("{MEMBERS}/{key}")))
            .collect(),
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn text16(s: &str) -> Vec<u8> {
        let units: Vec<u16> = s.encode_utf16().collect();
        let mut out = (units.len() as u32).to_le_bytes().to_vec();
        for u in units {
            out.extend(u.to_le_bytes());
        }
        out
    }

    /// (occurrence id, suppressed, state of the component)
    pub(crate) type Said<'a> = (u32, bool, &'a str);

    fn list(said: &[Said]) -> Vec<u8> {
        let mut out = (said.len() as u32).to_le_bytes().to_vec();
        for &(id, suppressed, state) in said {
            out.extend(text16(&id.to_string()));
            out.push(u8::from(suppressed) | if state.is_empty() { 0 } else { 2 });
            out.extend(0u16.to_le_bytes());
            out.extend(u16::from(!state.is_empty()).to_le_bytes());
            if !state.is_empty() {
                out.extend(text16(state));
            }
            out.extend(0u16.to_le_bytes());
        }
        out
    }

    /// A made-up table of model states with the copy of the active one.
    pub(crate) fn states_doc(states: &[(&str, &[Said])], active: usize) -> Vec<u8> {
        let mut d = text16("___LODFactoryRep");
        d.extend(6u32.to_le_bytes());
        d.extend(0u32.to_le_bytes());
        d.extend(list(states[active].1));
        d.extend((states.len() as u32).to_le_bytes());
        for (name, said) in states {
            d.push(2);
            d.extend(text16(name));
            d.extend([0, 0, 0, 0, 4]);
            d.extend([0x44; 16]);
            d.extend(0u32.to_le_bytes());
            d.extend(list(said));
            d.extend([0, 0, 1, 0]);
        }
        d
    }

    /// The start of the section of a state other than `[Primary]`; its file
    /// table and records follow.
    pub(crate) fn section_doc(name: &str, number: u16, key: &str, said: &[Said]) -> Vec<u8> {
        let mut d = text16(name);
        d.extend(number.to_le_bytes());
        d.extend(1u16.to_le_bytes());
        d.extend(text16(key));
        d.extend(0u32.to_le_bytes());
        d.extend(list(said));
        d
    }

    /// The record of the state (by id) a file was saved in.
    pub(crate) fn saved_doc(id: u32) -> Vec<u8> {
        let mut d = vec![3, 0, 0x90, 0, 0, 0];
        d.extend(id.to_le_bytes());
        d.extend([0; 8]);
        d.extend(b"PK\x03\x04");
        d
    }

    #[test]
    fn of_states_with_the_same_entries_the_id_tells_the_active_one() {
        let none: &[Said] = &[];
        let mut d = states_doc(&[("", none), ("A", none), ("B", none)], 2);
        assert_eq!(read(&d).unwrap().active(), None);
        d.extend(section_doc("A", 0, "xA", none));
        d.extend(section_doc("B", 1, "xB", none));
        let active = |id: u32| {
            let mut d = d.clone();
            d.extend(saved_doc(id));
            read(&d).unwrap().active().map(str::to_string)
        };
        assert_eq!(active(1).as_deref(), Some(PRIMARY_STATE));
        assert_eq!(active(2).as_deref(), Some("A"));
        assert_eq!(active(3).as_deref(), Some("B"));
        assert_eq!(active(4), None);
    }

    #[test]
    fn states_suppression_and_component_states_are_read() {
        let primary: &[Said] = &[(3, true, ""), (4, false, "Long")];
        let other: &[Said] = &[(5, true, ""), (4, false, "Short")];
        let read = read(&states_doc(&[("", primary), ("Other", other)], 1)).unwrap();
        assert_eq!(read.active(), Some("Other"));
        assert_eq!(read.states[0].name, PRIMARY_STATE);
        let shown = read.shown(None).unwrap();
        assert!(shown.suppresses(5) && !shown.suppresses(3) && !shown.suppresses(4));
        assert_eq!(shown.component_state(4), "Short");
        assert_eq!(shown.component_state(5), "");
        // the empty name is [Primary]; nothing stands in for an unknown one
        for name in ["", PRIMARY_STATE] {
            assert!(read.shown(Some(name)).unwrap().suppresses(3));
        }
        assert!(read.shown(Some("nope")).is_none());
    }

    #[test]
    fn states_with_the_same_entries_leave_the_active_name_open() {
        let none: &[Said] = &[];
        let read = read(&states_doc(&[("A", none), ("B", none)], 1)).unwrap();
        assert_eq!(read.active(), None);
        assert!(read.shown(None).is_some());
    }

    #[test]
    fn primary_is_the_first_state_under_any_reserved_name() {
        let a: &[Said] = &[(3, true, "")];
        let b: &[Said] = &[];
        let localised = read(&states_doc(&[("[Prim\u{e4}r]", a), ("B", b)], 1)).unwrap();
        assert!(localised.shown(Some("")).unwrap().suppresses(3));
        // a first state with a name of its own is not taken for it
        let other = read(&states_doc(&[("A", a), ("B", b)], 1)).unwrap();
        assert!(other.shown(Some("")).is_none());
        // left out because an occurrence is missing: nothing stands in
        let doc = states_doc(&[("", b), ("B", a)], 1);
        let kept = read(&doc).unwrap().complete(|id| id != 3).unwrap();
        assert!(kept.shown(Some("")).is_none());
    }

    #[test]
    fn an_occurrence_named_twice_gives_no_states() {
        let twice: &[Said] = &[(3, true, ""), (3, false, "Long")];
        assert!(read(&states_doc(&[("", twice), ("B", &[])], 1)).is_none());
    }

    #[test]
    fn the_search_for_the_table_is_bounded_as_a_whole() {
        let a: &[Said] = &[(3, true, "")];
        let good = states_doc(&[("", a), ("B", &[])], 0);
        let mut budget = Budget(MAX_SEARCH);
        assert!(read_within(&good, &mut budget).is_some());
        assert!(MAX_SEARCH - budget.0 < 4 * START_COST);
        // many places that look like a start and fail late: their steps
        // count together, and the search gives up
        let mut bad = Vec::new();
        for _ in 0..200 {
            bad.extend(3u32.to_le_bytes());
            bad.push(2);
            bad.extend(text16("x"));
            bad.extend([0, 0, 0, 0, 4]);
            bad.extend([0x44; 16]);
            bad.extend(0u32.to_le_bytes());
            bad.extend(list(a));
        }
        bad.extend(&good);
        let mut budget = Budget(50 * START_COST);
        assert!(read_within(&bad, &mut budget).is_none());
        assert_eq!(budget.0, 0);
        assert!(read_within(&bad, &mut Budget(MAX_SEARCH)).is_some());
    }

    #[test]
    fn states_that_miss_an_occurrence_are_not_offered() {
        let a: &[Said] = &[(3, true, "")];
        let b: &[Said] = &[];
        let doc = states_doc(&[("A", a), ("B", b)], 0);
        // 3 is not placed: only the state without it can be shown
        let kept = read(&doc).unwrap().complete(|id| id != 3).unwrap();
        assert_eq!(kept.states.len(), 1);
        assert_eq!(kept.active(), Some("A"));
        let doc = states_doc(&[("A", a), ("B", b)], 1);
        assert!(read(&doc).unwrap().complete(|id| id != 3).is_none());
        assert_eq!(
            read(&doc).unwrap().complete(|_| true).unwrap().states.len(),
            2
        );
    }

    #[test]
    fn a_table_with_too_many_entries_gives_no_states() {
        let each = MAX_ALL_ENTRIES / 3;
        let said: Vec<Said> = (0..each as u32).map(|id| (id, true, "")).collect();
        let names = ["A", "B", "C", "D"];
        let states: Vec<(&str, &[Said])> = names.iter().map(|&n| (n, said.as_slice())).collect();
        let most = MAX_ALL_ENTRIES / each;
        assert!(read(&states_doc(&states[..most], 0)).is_some());
        assert!(read(&states_doc(&states[..=most], 0)).is_none());
    }

    #[test]
    fn a_table_that_does_not_add_up_gives_no_states() {
        let a: &[Said] = &[(3, true, "")];
        let b: &[Said] = &[];
        let good = states_doc(&[("A", a), ("B", b)], 0);
        assert!(read(&good).is_some());
        // cut anywhere: none
        for end in 0..good.len() - 4 {
            assert!(read(&good[..end]).is_none(), "cut at {end}");
        }
        // one state only: nothing to choose
        assert!(read(&states_doc(&[("A", a)], 0)).is_none());
        // the same name twice
        assert!(read(&states_doc(&[("A", a), ("A", b)], 0)).is_none());
        // no state matches the copy of the active one
        let mut other = good.clone();
        let at = other.iter().position(|&x| x == b'3').unwrap();
        other[at] = b'9';
        assert!(read(&other).is_none());
    }

    #[test]
    fn the_member_key_follows_the_state_name() {
        let mut d = vec![0; 7];
        for (name, key) in [("Short", "xKey"), ("Short", "yKey"), ("Other", "zKey")] {
            d.extend(text16(name));
            d.extend([1, 1, 0, 0]);
            d.extend(text16(key));
        }
        let keys = vec!["xKey".to_string(), "yKey".to_string()];
        let found = member_documents(&d, &keys);
        // the first place counts; a key without a document is none
        assert_eq!(found.len(), 1);
        assert_eq!(found.get("Short").map(String::as_str), Some("xKey"));
        assert!(member_documents(&d, &[]).is_empty());
    }

    #[test]
    fn the_saved_state_stands_before_the_package() {
        let mut d = vec![9; 5];
        d.extend([3, 0, 0x90, 0, 0, 0]);
        d.extend(2u32.to_le_bytes());
        d.extend(0u32.to_le_bytes());
        d.extend(100u32.to_le_bytes());
        d.extend(b"PK\x03\x04");
        assert_eq!(saved_state(&d), Some(2));
        d.truncate(d.len() - 1);
        assert_eq!(saved_state(&d), None);
    }
}
