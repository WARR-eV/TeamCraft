//! References inside CAD files: an assembly names its component files, a
//! drawing the model it documents, a STEP file its external parts, a KiCad
//! project its sheets.
//!
//! The names are found without the CAD programs' own libraries: TeamCraft
//! scans the file for text – ASCII/UTF-8 and UTF-16 (Windows programs such
//! as SolidWorks, Inventor, Solid Edge and CATIA store paths that way) – that
//! ends with the extension of a CAD file (`Bracket.SLDPRT`,
//! `C:\Rover\Motor mount.ipt`, `'nozzle.stp'`, `"power.kicad_sch"`). Paths
//! are reduced to the file name. UTF-16 strings with a length prefix (as
//! Inventor stores its references) are also read by their length, so a
//! binary field right after the name cannot hide it. The result is a list of referenced file
//! names; `services::references` matches them against the files in the
//! vault.
//!
//! An Inventor assembly is a compound file, whose streams may lie in the
//! file in scattered sectors: a name that crosses a sector boundary is torn
//! apart for the scan of the raw bytes. An assembly whose file table
//! (`invplace`, stream `UFRxDoc`, read as one piece) can be read therefore
//! references exactly what that table lists. Otherwise the names of its file
//! descriptors (`invasm`) are added to those of the scan, as they are for
//! drawings that hold such a table (not verified with a real `.idw`); the
//! other streams of these files, and compound files of other programs, are
//! only scanned as raw bytes.
//!
//! Two containers are read by their structure instead: NX parts
//! (`nxpart`: only the reference streams) and SOLIDWORKS 2015+ files
//! (`swpart`: the component tree of an assembly, otherwise the document
//! manager's section – both inflated from their compressed sections). The
//! rest of such a file (history, old names) is never scanned. SolidCraft
//! designs (`scdesign`) list the designs their assembly links, read from
//! the document; nothing else in them is scanned.
//!
//! For those three – and for STEP assemblies with external references – the
//! scan also tells how often an assembly places each component
//! ([`instance_counts`], stored as `file_references.instances`); every
//! other format gives names only.
//!
//! For every other file this is a heuristic: a name that a CAD program keeps
//! in its file after the component was removed is still found, and
//! compressed sections of unknown containers are not read. The revision page
//! therefore shows the names as "found in the file".
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::unreachable
)]

use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek};
use std::path::Path;

use crate::cadformat::{self, FormatKind};

/// How a KiCad board file starts.
const KICAD_BOARD: &[u8] = b"(kicad_pcb";

/// Bytes scanned per file.
pub const MAX_SCAN: u64 = 32 * 1024 * 1024;
/// References kept per file.
pub(crate) const MAX_REFERENCES: usize = 500;
/// Longest file name accepted.
const MAX_NAME: usize = 160;

/// Whether files of this format are scanned for references: assemblies,
/// drawings, multi-purpose models (NX, Fusion, FreeCAD, …), STEP/JT (external
/// references), PLM XML and KiCad projects/schematics/boards (3D models).
pub fn scans(format_id: &str) -> bool {
    match cadformat::by_id(format_id) {
        Some(f) => {
            matches!(
                f.kind,
                FormatKind::Assembly | FormatKind::Drawing | FormatKind::Model
            ) || matches!(
                f.id,
                "step" | "jt" | "plmxml" | "kicad-project" | "kicad-schematic" | "kicad-pcb"
            )
        }
        None => false,
    }
}

/// Whether a file name ends with the extension of a file an assembly or a
/// drawing can reference (parts, assemblies, drawings, models, exchange,
/// mesh, visualisation and electronics formats – not simulation models or
/// results, documents, templates
/// or archives). Fluent meshes (`.msh.h5`, `.msh.gz`) are solver input like
/// the plain `.msh`, which the name alone does not classify: not collected.
fn is_referencable(name: &str) -> bool {
    cadformat::detect(name, &[]).is_some_and(|f| {
        !f.id.starts_with("fluent-")
            && !matches!(
                f.kind,
                FormatKind::Document
                    | FormatKind::Other
                    | FormatKind::Simulation
                    | FormatKind::Result
                    | FormatKind::Manufacturing
            )
    })
}

/// Lower-case extensions of all referencable formats, longest first.
fn extensions() -> Vec<&'static str> {
    let mut exts: Vec<&'static str> = cadformat::FORMATS
        .iter()
        .flat_map(|f| f.extensions.iter().copied())
        .filter(|e| is_referencable(&format!("x.{e}")))
        .collect();
    exts.sort_by_key(|e| std::cmp::Reverse(e.len()));
    exts.dedup();
    exts
}

/// Characters that end a file name when walking back from its extension.
fn is_name_boundary(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\\' | '/'
                | ':'
                | '"'
                | '\''
                | '<'
                | '>'
                | '|'
                | '*'
                | '?'
                | '='
                | ','
                | ';'
                | '['
                | ']'
                | '{'
                | '}'
        )
}

/// File names with a referencable extension inside one text run.
fn names_in(run: &str, exts: &[&str], out: &mut Vec<String>) {
    let chars: Vec<char> = run.chars().collect();
    let lower: Vec<char> = chars.iter().flat_map(|c| c.to_lowercase()).collect();
    if lower.len() != chars.len() {
        return; // exotic case mappings: not a file name we can handle
    }
    let mut i = 0;
    while let Some(&ch) = chars.get(i) {
        if ch != '.' {
            i += 1;
            continue;
        }
        // The longest extension that matches here and ends the name.
        let matched = exts.iter().find(|ext| {
            let end = i + 1 + ext.chars().count();
            lower
                .get(i + 1..end)
                .is_some_and(|l| l.iter().copied().eq(ext.chars()))
                && chars
                    .get(end)
                    .is_none_or(|c| !(c.is_alphanumeric() || *c == '_'))
        });
        let Some(ext) = matched else {
            i += 1;
            continue;
        };
        let end = i + 1 + ext.chars().count();
        // Walk back to the start of the name (a single space may be part of it).
        let mut start = i;
        while let Some(&c) = start.checked_sub(1).and_then(|s| chars.get(s)) {
            let double_space = c == ' ' && start >= 2 && chars.get(start - 2) == Some(&' ');
            if is_name_boundary(c) || double_space {
                break;
            }
            start -= 1;
        }
        let span: String = chars.get(start..end).unwrap_or_default().iter().collect();
        let name = span
            .trim()
            .trim_start_matches(|c: char| !(c.is_alphanumeric() || c == '_'));
        // The stem in characters: the extension matched in lower case may
        // have more bytes than `ext` (the Kelvin sign is three bytes).
        let stem = name.chars().count().saturating_sub(ext.chars().count() + 1);
        // Binary data that happens to end in `.jt` or the like: bytes that
        // are no text (U+FFFD after the lossy decoding) inside the name, or
        // right before a name without a letter (`�4.JT`). A real name after
        // a length byte (`�Bracket.SLDPRT`) stays.
        let binary = name.contains(char::REPLACEMENT_CHARACTER)
            || (span.contains(char::REPLACEMENT_CHARACTER)
                && !name.chars().take(stem).any(char::is_alphabetic));
        if stem > 0
            && !binary
            && name.len() <= MAX_NAME
            && name.chars().take(stem).any(char::is_alphanumeric)
        {
            out.push(name.to_string());
        }
        i = end;
    }
}

/// Runs of printable text in single-byte encodings (ASCII, UTF-8, Latin-1).
fn byte_runs(content: &[u8], skip: Option<&std::ops::Range<usize>>, mut f: impl FnMut(&str)) {
    let mut start = None;
    for (i, &b) in content.iter().enumerate() {
        let printable =
            ((0x20..0x7f).contains(&b) || b >= 0x80) && !skip.is_some_and(|s| s.contains(&i));
        match (printable, start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                if i - s >= 5 {
                    f(&String::from_utf8_lossy(
                        content.get(s..i).unwrap_or_default(),
                    ));
                }
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        if content.len() - s >= 5 {
            f(&String::from_utf8_lossy(
                content.get(s..).unwrap_or_default(),
            ));
        }
    }
}

/// Runs of printable UTF-16LE text (Latin-1 and Latin Extended-A), at both
/// byte alignments.
fn utf16_runs(content: &[u8], skip: Option<&std::ops::Range<usize>>, mut f: impl FnMut(&str)) {
    for align in 0..2 {
        let mut run = String::new();
        let mut i = align;
        while let Some(&[lo, hi]) = content.get(i..i + 2) {
            let unit = u16::from_le_bytes([lo, hi]);
            let printable = printable_unit(unit)
                && !skip.is_some_and(|s| s.contains(&i) || s.contains(&(i + 1)));
            if printable {
                run.push(char::from_u32(u32::from(unit)).unwrap_or('?'));
            } else {
                if run.chars().count() >= 5 {
                    f(&run);
                }
                run.clear();
            }
            i += 2;
        }
        if run.chars().count() >= 5 {
            f(&run);
        }
    }
}

/// Shortest and longest length-prefixed UTF-16 string read by
/// [`prefixed_utf16_strings`], in code units.
const PREFIXED_MIN: usize = 5;
const PREFIXED_MAX: usize = 1024;

/// Whether a UTF-16 code unit is text for the scans (Latin-1 and Latin
/// Extended-A, as in [`utf16_runs`], and the combining diacritical marks: a
/// name that went through macOS is decomposed, `a` + U+0308 for `ä`, and a
/// CAD program on Windows that resolved such a file stores it that way).
fn printable_unit(unit: u16) -> bool {
    (0x20..0x7f).contains(&unit) || (0xa0..0x180).contains(&unit) || (0x300..0x370).contains(&unit)
}

/// Length-prefixed UTF-16LE strings: a `u32` LE count of code units directly
/// followed by exactly that many printable units. Inventor stores the paths
/// of its references this way (`57 00 00 00` + 87 units of
/// `C:\…\Planet_SpurGear.iam`), and the field after the string may
/// itself look like text – `43 00` is a `C` – which a plain
/// [`utf16_runs`] scan glues onto the extension (`….iamC`), so the name was
/// lost. The count gives the exact end of the string.
fn prefixed_utf16_strings(
    content: &[u8],
    skip: Option<&std::ops::Range<usize>>,
    mut f: impl FnMut(&str),
) {
    let mut i = 0;
    while let Some(head) = content.get(i..i + 4) {
        let count = <[u8; 4]>::try_from(head).map_or(0, u32::from_le_bytes) as usize;
        if (PREFIXED_MIN..=PREFIXED_MAX).contains(&count) {
            let end = i + 4 + 2 * count;
            let skipped = skip.is_some_and(|s| s.start < end && i < s.end);
            if let (false, Some(body)) = (skipped, content.get(i + 4..end)) {
                let units: Vec<u16> = body
                    .chunks_exact(2)
                    .map(|p| <[u8; 2]>::try_from(p).map_or(0, u16::from_le_bytes))
                    .collect();
                if units.iter().all(|&u| printable_unit(u)) {
                    let text: String = units
                        .iter()
                        .map(|&u| char::from_u32(u32::from(u)).unwrap_or('?'))
                        .collect();
                    f(&text);
                    i = end;
                    continue;
                }
            }
        }
        i += 1;
    }
}

/// Finds `needle` in `haystack` at or after `from`.
fn find_bytes(haystack: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    haystack
        .get(from..)?
        .windows(needle.len())
        .position(|window| window == needle)
        .map(|i| from + i)
}

/// Byte range of the `FILE_NAME(...)` entity in the HEADER of an ISO
/// 10303-21 (STEP) file, if there is one. It carries the name the exporting
/// program chose, not a reference to another file.
fn step_file_name_entity(content: &[u8]) -> Option<std::ops::Range<usize>> {
    let start = content
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .unwrap_or(content.len());
    if !content.get(start..)?.starts_with(b"ISO-10303-21;") {
        return None;
    }
    let header = find_bytes(content, start, b"HEADER;")?;
    let header_end = find_bytes(content, header + b"HEADER;".len(), b"ENDSEC;")?;
    let name = find_bytes(content, header + b"HEADER;".len(), b"FILE_NAME")?;
    if name >= header_end {
        return None;
    }
    let open = name + content.get(name..)?.iter().position(|&b| b == b'(')?;
    // Quoted strings may contain parentheses; `''` is an escaped quote.
    let mut depth = 0usize;
    let mut in_string = false;
    let mut i = open;
    while let Some(&b) = content.get(i) {
        match b {
            b'\'' if in_string && content.get(i + 1) == Some(&b'\'') => i += 1,
            b'\'' => in_string = !in_string,
            b'(' if !in_string => depth += 1,
            b')' if !in_string => {
                depth -= 1;
                if depth == 0 {
                    return Some(name..i + 1);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// Bytes of a STEP file read for its export name: the HEADER comes first.
pub const EXPORT_NAME_SCAN: u64 = 64 * 1024;

/// The name a STEP file was exported under – the first string of the
/// `FILE_NAME(...)` entity in its HEADER, reduced to the file name – when it
/// is the name of a referencable file and differs from `own_name`. Other
/// files may reference the file under that name (an assembly exported
/// together with its parts, a part renamed after the export); it is a
/// second name of the file itself and never a reference to another file.
pub fn step_export_name(content: &[u8], own_name: &str) -> Option<String> {
    let entity = step_file_name_entity(content)?;
    let text = content.get(entity)?;
    let open = text.iter().position(|&b| b == b'(')?;
    let rest = text.get(open + 1..)?;
    let quote = rest.iter().position(|b| !b.is_ascii_whitespace())?;
    if rest.get(quote) != Some(&b'\'') {
        return None;
    }
    // the string up to the closing quote; `''` is an escaped quote
    let mut value = Vec::new();
    let mut i = quote + 1;
    loop {
        match (rest.get(i), rest.get(i + 1)) {
            (Some(b'\''), Some(b'\'')) => {
                value.push(b'\'');
                i += 2;
            }
            (Some(b'\''), _) => break,
            (Some(&b), _) => {
                value.push(b);
                i += 1;
            }
            (None, _) => return None,
        }
    }
    let value = String::from_utf8_lossy(&value);
    let name = value.rsplit(['\\', '/']).next().unwrap_or_default().trim();
    let name = cadformat::normalize_name(name);
    let fits = !name.is_empty()
        && name.len() <= MAX_NAME
        && !name.contains(char::REPLACEMENT_CHARACTER)
        && is_referencable(name)
        && name.to_lowercase() != cadformat::normalize_name(own_name).to_lowercase();
    fits.then(|| name.to_string())
}

/// [`step_export_name`] of a stored file (its first [`EXPORT_NAME_SCAN`]
/// bytes), read in the `parse-file` child ([`crate::isolated`]); `None` if it
/// cannot be read.
pub async fn scan_export_name(path: &Path, own_name: &str) -> Option<String> {
    let job = crate::isolated::Job::ExportName {
        own_name: own_name.to_string(),
    };
    crate::isolated::read_file::<Option<String>>(job, path)
        .await
        .ok()
        .flatten()
}

/// The work of [`scan_export_name`], in this process.
pub(crate) fn export_name_in(path: &Path, own_name: &str) -> std::io::Result<Option<String>> {
    let mut head = Vec::new();
    std::fs::File::open(path)?
        .take(EXPORT_NAME_SCAN)
        .read_to_end(&mut head)?;
    Ok(step_export_name(&head, own_name))
}

/// The CAD file names referenced in `content`, without `own_name`; each name
/// once (case-insensitive), in the order found.
pub fn find(content: &[u8], own_name: &str) -> Vec<String> {
    // KiCad boards: the files of the footprints' 3D models
    if content.starts_with(KICAD_BOARD) {
        return finish(crate::mesh::kicad_model_names(content), own_name);
    }
    // NX parts: only the reference streams, never the history in the rest
    // of the file ("Part renamed from …").
    if let Some(streams) = crate::nxpart::reference_streams_in(content) {
        return from_nx_streams(&streams, own_name);
    }
    // SOLIDWORKS 2015+: only the inflated reference sections.
    if let Ok(Some(data)) = crate::swpart::reference_data(std::io::Cursor::new(content), MAX_SCAN) {
        return from_sw_sections(data, own_name);
    }
    with_descriptor_names(std::io::Cursor::new(content), raw_names(content), own_name)
}

/// The names of an Inventor file descriptor table, then those of the raw
/// scan; only the scan's when there is no table or it cannot be read. A
/// scanned name that is only the end of a table name is left out: the half of
/// a name torn apart by the sectors.
fn with_descriptor_names<R: Read + Seek>(
    mut reader: R,
    mut scanned: Vec<String>,
    own_name: &str,
) -> Vec<String> {
    let mut names = crate::invasm::referenced_files(&mut reader, MAX_SCAN);
    // an assembly with a readable file table references what that lists:
    // the text elsewhere in the file is history, embedded reports and
    // names read wrongly. A table that misses a descriptor is not trusted.
    if count_key(own_name).ends_with(".iam") && reader.rewind().is_ok() {
        if let Some(mut table) = crate::invplace::table_names(&mut reader) {
            table.retain(|n| n.len() <= MAX_NAME);
            let listed: HashSet<String> = table.iter().map(|n| count_key(n)).collect();
            if names.iter().all(|n| listed.contains(&count_key(n))) {
                return finish(table, own_name);
            }
        }
    }
    names.retain(|n| n.len() <= MAX_NAME);
    // bounded: the comparison below is scanned names × table names
    names.truncate(MAX_REFERENCES);
    let table: Vec<String> = names.iter().map(|n| count_key(n)).collect();
    scanned.retain(|n| {
        let n = count_key(n);
        table.contains(&n) || !table.iter().any(|t| t.ends_with(&n))
    });
    names.extend(scanned);
    finish(names, own_name)
}

/// SOLIDWORKS 2015+ files: the component files of an assembly's component
/// tree; without one (drawings) the names in the document manager's
/// section; nothing if neither inflates.
fn from_sw_sections(data: crate::swpart::ReferenceData, own_name: &str) -> Vec<String> {
    let names = match (data.components, data.content_manager) {
        (Some(paths), _) => paths
            .iter()
            .map(|p| p.rsplit(['\\', '/']).next().unwrap_or(p).trim().to_string())
            .collect(),
        (None, Some(section)) => raw_names(&section),
        (None, None) => Vec::new(),
    };
    finish(names, own_name)
}

/// All names with a referencable extension, in the order found.
fn raw_names(content: &[u8]) -> Vec<String> {
    let exts = extensions();
    // The export name in the STEP header is not a reference to another file.
    let skip = step_file_name_entity(content);
    let mut found = Vec::new();
    byte_runs(content, skip.as_ref(), |run| {
        names_in(run, &exts, &mut found)
    });
    utf16_runs(content, skip.as_ref(), |run| {
        names_in(run, &exts, &mut found)
    });
    // Length-prefixed strings have exact ends: a path is reduced to its last
    // part as a whole, so `=`, `,` or `(` inside the name do not cut it
    // (`Spring L=20_D=8.ipt`, `Bolt M4 x 12, stainless.ipt`).
    let mut exact = Vec::new();
    prefixed_utf16_strings(content, skip.as_ref(), |text| {
        let last = text.rsplit(['\\', '/']).next().unwrap_or(text).trim();
        if last.len() <= MAX_NAME && is_referencable(last) {
            exact.push(last.to_string());
        } else {
            names_in(text, &exts, &mut found);
        }
    });
    // The other scans cut such names at those characters: drop a name that
    // is only the tail of an exact one after a boundary (`8.ipt`).
    found.retain(|name| {
        let name = name.to_lowercase();
        !exact.iter().any(|e| {
            let e = e.to_lowercase();
            // the scans trim spaces after the boundary (`…M4 x 12, stainless.ipt`)
            e.len() > name.len()
                && e.ends_with(&name)
                && e.get(..e.len() - name.len()).is_some_and(|head| {
                    head.ends_with("  ")
                        || head
                            .trim_end()
                            .chars()
                            .next_back()
                            .is_some_and(is_name_boundary)
                })
        })
    });
    found.extend(exact);
    found
}

/// Normalised (Creo iterations, Unicode NFC as stored file names are), without
/// the file itself, each name once.
fn finish(found: Vec<String>, own_name: &str) -> Vec<String> {
    let own = count_key(own_name);
    let mut seen = HashSet::new();
    found
        .into_iter()
        .map(|n| cadformat::normalize_name(&crate::util::nfc(&n)).to_string())
        .filter(|n| n.to_lowercase() != own && is_referencable(n))
        .filter(|n| seen.insert(n.to_lowercase()))
        .take(MAX_REFERENCES)
        .collect()
}

/// Each reference stream of an NX part starts with the part itself – under
/// the name it was saved with, which differs from the file name after a
/// rename – followed by its components.
fn from_nx_streams(streams: &[Vec<u8>], own_name: &str) -> Vec<String> {
    let names = streams
        .iter()
        .flat_map(|s| raw_names(s).into_iter().skip(1))
        .collect();
    finish(names, own_name)
}

/// A file name referenced by a CAD file, with how often the file places it
/// where its format tells (see [`instance_counts`]).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FileRef {
    pub name: String,
    /// Instances counted in the file; `Some(0)`: only instances excluded
    /// from the BOM; `None`: not known.
    pub instances: Option<u32>,
}

/// The lookup key of a referenced file name: normalised as [`finish`] does,
/// lower case.
pub(crate) fn count_key(name: &str) -> String {
    cadformat::normalize_name(&crate::util::nfc(name)).to_lowercase()
}

/// How often an assembly places each component file – keyed by the lower
/// case, normalised file name – where its format tells:
///
/// * NX (`nx-part`): the placed components (`NAME.prt`), hidden layers left
///   out as in the preview (`nxasm::kind_of`);
/// * SOLIDWORKS 2015+ assemblies: the instances of the component tree
///   without `swExcludeFromBOM` (`swpart::file_component_counts`; a file
///   with only excluded instances counts 0);
/// * STEP assemblies with external references: the assembly occurrences of
///   each external file (`stepbom::external_instance_counts`);
/// * Inventor assemblies: the occurrences of each referenced file from the
///   file descriptor table without the suppressed ones
///   (`invasm::file_occurrence_counts`; only suppressed ones count 0); with
///   several model states without those the state active at the last save
///   suppresses (`invplace::state_counts`), and none when its states cannot
///   be read.
/// * SolidCraft assemblies: the placements of the components linked to each
///   design (`scdesign::linked_designs`).
///
/// `None` for every other format and for files without component data.
/// Blocking (reads the file).
pub fn instance_counts(path: &Path, format: &str) -> Option<HashMap<String, u32>> {
    let mut counts: HashMap<String, u32> = HashMap::new();
    match format {
        "nx-part" => {
            let comps = match crate::nxasm::kind_of(path).ok()? {
                crate::nxasm::Kind::Assembly(c) | crate::nxasm::Kind::Part(c) => c,
                crate::nxasm::Kind::Other => return None,
            };
            for c in comps {
                let key = count_key(&format!("{}.prt", c.name));
                let n = counts.entry(key).or_default();
                *n = n.saturating_add(1);
            }
        }
        "solidworks-assembly" => {
            let file = std::io::BufReader::new(std::fs::File::open(path).ok()?);
            for (p, n) in crate::swpart::file_component_counts(file, MAX_SCAN).ok()?? {
                let key = count_key(p.rsplit(['\\', '/']).next().unwrap_or(&p).trim());
                let total = counts.entry(key).or_default();
                *total = total.saturating_add(n);
            }
        }
        "step" => {
            let mut content = Vec::new();
            std::fs::File::open(path)
                .ok()?
                .take(MAX_SCAN)
                .read_to_end(&mut content)
                .ok()?;
            for (name, n) in crate::stepbom::external_instance_counts(&content)? {
                let total = counts.entry(count_key(&name)).or_default();
                *total = total.saturating_add(n);
            }
        }
        "solidcraft-design" => {
            let mut file = std::io::BufReader::new(std::fs::File::open(path).ok()?);
            let document = crate::scdesign::document(&mut file)?;
            for (name, n) in crate::scdesign::linked_designs(&document)? {
                let total = counts.entry(count_key(&name)).or_default();
                *total = total.saturating_add(n);
            }
        }
        "inventor-assembly" => {
            // with several model states: what the one active at the last
            // save suppresses (#650), an empty list (no counts) when that
            // cannot be told; else the flags of the occurrences
            let found = match crate::invplace::state_counts(path) {
                Ok(Some(found)) => found,
                _ => {
                    let file = std::io::BufReader::new(std::fs::File::open(path).ok()?);
                    crate::invasm::file_occurrence_counts(file, MAX_SCAN).ok()??
                }
            };
            if found.is_empty() {
                return None; // no descriptor table: the counts are not known
            }
            for (name, n) in found {
                let total = counts.entry(count_key(&name)).or_default();
                *total = total.saturating_add(n);
            }
        }
        _ => return None,
    }
    Some(counts)
}

/// The names with their counts: a name the counts do not list is `None`
/// (not known), as is every name when the file tells no counts.
pub fn with_counts(names: Vec<String>, counts: Option<&HashMap<String, u32>>) -> Vec<FileRef> {
    names
        .into_iter()
        .map(|name| {
            let instances = counts.and_then(|c| c.get(&count_key(&name)).copied());
            FileRef { name, instances }
        })
        .collect()
}

/// Reads a stored file and finds its references: NX parts through their
/// stream directory and SOLIDWORKS 2015+ files through their sections (with
/// seeks, so large files are read completely), everything else from its
/// first [`MAX_SCAN`] bytes. The instance counts come from
/// [`instance_counts`] for the file's `format`.
///
/// The parsers of untrusted files do not run in the server process: with the
/// regular binary name the scan runs in the confined `scan-refs` child (the
/// sandbox of the other parser children, plus time and memory limits); tests
/// and unusual installations scan on a blocking thread, as before.
pub async fn scan_file(path: &Path, own_name: &str, format: &str) -> Vec<FileRef> {
    match crate::preview::worker_exe() {
        Some(exe) => scan_isolated(&exe, path, own_name, format).await,
        None => scan_in_process(path, own_name, format).await,
    }
}

/// The references of one stored file, synchronously – the work of the
/// `scan-refs` child and of the in-process fallback alike.
pub fn scan(path: &Path, own_name: &str, format: &str) -> std::io::Result<Vec<FileRef>> {
    let names = names_in_file(path, own_name)?;
    let counts = if names.is_empty() {
        None
    } else {
        instance_counts(path, format)
    };
    Ok(with_counts(names, counts.as_ref()))
}

/// The scan on a blocking thread (tests and unusual installations).
async fn scan_in_process(path: &Path, own_name: &str, format: &str) -> Vec<FileRef> {
    let path = path.to_path_buf();
    let own = own_name.to_string();
    let format = format.to_string();
    tokio::task::spawn_blocking(move || scan(&path, &own, &format))
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default()
}

/// Wall-time limit of one `scan-refs` child.
const SCAN_TIME_LIMIT: std::time::Duration = std::time::Duration::from_secs(60);
/// Address-space limit of one `scan-refs` child: NX and SOLIDWORKS files are
/// read with seeks, and the limit bounds what a crafted file can claim.
const SCAN_MEMORY_BYTES: u64 = 1024 * 1024 * 1024;

/// The scan in the confined `scan-refs` child. Like the in-process scan, any
/// failure means "no references found" – a file without references and an
/// unreadable one were indistinguishable to the caller before as well.
async fn scan_isolated(exe: &Path, path: &Path, own_name: &str, format: &str) -> Vec<FileRef> {
    let outcome = async {
        let child = tokio::process::Command::new(exe)
            .arg("scan-refs")
            .arg("--format")
            .arg(format)
            .arg("--input")
            .arg(path)
            .arg("--own-name")
            .arg(own_name)
            .arg("--max-memory-bytes")
            .arg(SCAN_MEMORY_BYTES.to_string())
            .env_clear()
            .env("RUST_LOG", "error")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| format!("the reference scanner could not be started: {e}"))?;
        let out = tokio::time::timeout(SCAN_TIME_LIMIT, child.wait_with_output())
            .await
            .map_err(|_| format!("no result within {} s", SCAN_TIME_LIMIT.as_secs()))?
            .map_err(|e| format!("the reference scanner failed: {e}"))?;
        crate::preview::forward_sandbox_warnings("scan-refs", &out.stderr);
        if !out.status.success() {
            let message = String::from_utf8_lossy(&out.stderr);
            return Err(message.trim().chars().take(500).collect::<String>());
        }
        serde_json::from_slice::<Vec<FileRef>>(&out.stdout)
            .map_err(|e| format!("the reference scanner answered unreadably: {e}"))
    }
    .await;
    match outcome {
        Ok(refs) => refs,
        Err(message) => {
            tracing::debug!(%message, "no references from the scan-refs child");
            Vec::new()
        }
    }
}

fn names_in_file(path: &Path, own: &str) -> std::io::Result<Vec<String>> {
    let mut file = std::io::BufReader::new(std::fs::File::open(path)?);
    let mut head = Vec::new();
    (&mut file)
        .take(KICAD_BOARD.len() as u64)
        .read_to_end(&mut head)?;
    file.seek(std::io::SeekFrom::Start(0))?;
    if head == KICAD_BOARD {
        // a board is read whole: its models may stand anywhere
        let mut board = Vec::new();
        (&mut file)
            .take(crate::mesh::MAX_BOARD_BYTES as u64)
            .read_to_end(&mut board)?;
        return Ok(find(&board, own));
    }
    if let Some(streams) = crate::nxpart::reference_streams(&mut file, MAX_SCAN)? {
        return Ok(from_nx_streams(&streams, own));
    }
    if let Some(data) = crate::swpart::reference_data(&mut file, MAX_SCAN)? {
        return Ok(from_sw_sections(data, own));
    }
    if let Some(document) = crate::scdesign::document(&mut file) {
        let names = crate::scdesign::linked_designs(&document)
            .map(|links| links.into_keys().collect())
            .unwrap_or_default();
        return Ok(finish(names, own));
    }
    let mut content = Vec::new();
    file.seek(std::io::SeekFrom::Start(0))?;
    (&mut file).take(MAX_SCAN).read_to_end(&mut content)?;
    // from the file, not from `content`: the table of an assembly larger
    // than MAX_SCAN is found too
    file.seek(std::io::SeekFrom::Start(0))?;
    Ok(with_descriptor_names(file, raw_names(&content), own))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16(s: &str) -> Vec<u8> {
        s.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    #[test]
    fn fluent_meshes_are_not_referencable() {
        for name in ["pipe.msh.gz", "pipe.msh.h5", "pipe.msh", "pipe.cas.h5"] {
            assert!(!is_referencable(name), "{name}");
        }
        assert!(is_referencable("pipe.stl"));
        assert!(!extensions().contains(&"msh.gz"));
    }

    #[test]
    fn which_formats_are_scanned() {
        for id in [
            "solidworks-assembly",
            "solidworks-drawing",
            "inventor-assembly",
            "catia-product",
            "creo-assembly",
            "solidedge-assembly",
            "nx-part",
            "fusion-distributed",
            "dwg",
            "step",
            "jt",
            "kicad-project",
            "kicad-pcb",
        ] {
            assert!(scans(id), "{id}");
        }
        for id in [
            "solidworks-part",
            "stl",
            "pdf",
            "parasolid-text",
            "",
            "nope",
        ] {
            assert!(!scans(id), "{id}");
        }
    }

    #[test]
    fn windows_paths_in_utf16() {
        // SolidWorks / Inventor style: UTF-16LE paths between binary data.
        let mut content = vec![0x01, 0x00, 0x7f, 0x13];
        content.extend(utf16("C:\\Users\\erika\\Rover\\Motor mount.SLDPRT"));
        content.extend([0x00, 0x00, 0x05, 0x00]);
        content.extend(utf16("D:\\Lib\\ISO 4762 M6 x 20.ipt"));
        content.extend([0xff, 0xfe, 0x00, 0x00]);
        content.extend(utf16("Halterung_für_Düse.SLDPRT"));
        content.extend([0x00, 0x00]);
        content.extend(utf16("Rover.SLDASM")); // the file itself
        let refs = find(&content, "rover.sldasm");
        assert_eq!(
            refs,
            vec![
                "Motor mount.SLDPRT",
                "ISO 4762 M6 x 20.ipt",
                "Halterung_für_Düse.SLDPRT"
            ]
        );
    }

    /// A length-prefixed UTF-16 string as Inventor writes it: `u32` count of
    /// code units, then the units.
    fn prefixed(s: &str) -> Vec<u8> {
        let units = utf16(s);
        let mut out = u32::try_from(units.len() / 2)
            .unwrap_or(0)
            .to_le_bytes()
            .to_vec();
        out.extend(units);
        out
    }

    #[test]
    fn inventor_length_prefixed_references() {
        // Bytes as in a real Inventor 2027 assembly: the path, then the next
        // field `43 00 00 00` (a "C" to a plain UTF-16 scan) and the
        // length-prefixed workspace name.
        let mut content = vec![0x00, 0x13, 0x88, 0x01];
        content.extend(prefixed(
            "C:\\Projects\\Rover\\Workspace\\Drive\\Gearbox\\Planet\\\
             Design Accelerator\\Planet_SpurGear.iam",
        ));
        content.extend([0x43, 0x00, 0x00, 0x00]);
        content.extend(prefixed("Workspace"));
        content.extend([0x02, 0x00, 0x00, 0x00, 0xff, 0xfe]);
        content.extend(prefixed("Drive\\Gearbox\\RingGear.iam"));
        content.extend([0x43, 0x00, 0x00, 0x00]);
        // names with `=` and `,` stay whole – only the cut tail was found before
        content.extend(prefixed("C:\\Rover\\Bumper\\Spring L=20_D=8.ipt"));
        content.extend([0x43, 0x00, 0x00, 0x00]);
        content.extend(prefixed(
            "C:\\Rover\\Standard parts\\Bolt M4 x 12, stainless.ipt",
        ));
        content.extend([0x00, 0x00]);
        let refs = find(&content, "Gearbox.iam");
        assert_eq!(
            refs,
            vec![
                "Planet_SpurGear.iam",
                "RingGear.iam",
                "Spring L=20_D=8.ipt",
                "Bolt M4 x 12, stainless.ipt"
            ]
        );
        // a different file whose name only ends the same way is kept
        let mut both = prefixed("C:\\Rover\\Big Bracket.ipt");
        both.extend([0x00, 0x00, 0x00, 0x00]);
        both.extend(utf16("C:\\Rover\\Bracket.ipt"));
        both.extend([0x00, 0x00]);
        assert_eq!(
            find(&both, "rover.iam"),
            vec!["Big Bracket.ipt", "Bracket.ipt"]
        );
        // without the length prefix the glued "C" hides the name
        let mut plain = utf16("C:\\Rover\\Motor mount.iam");
        plain.extend([0x43, 0x00, 0x00, 0x00]);
        assert!(find(&plain, "rover.iam").is_empty());
    }

    #[test]
    fn decomposed_names_are_found_composed() {
        // An assembly saved on Windows after its parts came through a Mac:
        // the references are decomposed (NFD), the stored files composed (NFC).
        let mut content = prefixed("C:\\ROVER\\Design\\Rad Mitte\\Planetentra\u{308}ger2.ipt");
        content.extend([0x43, 0x00, 0x00, 0x00]);
        content.extend(utf16("Gearbox\\Motor_shaft_hu\u{308}lse.ipt"));
        content.extend([0x00, 0x00]);
        // (plain UTF-16 runs are listed before the length-prefixed strings)
        assert_eq!(
            find(&content, "Rad Mitte TEST3.iam"),
            vec!["Motor_shaft_h\u{fc}lse.ipt", "Planetentr\u{e4}ger2.ipt"]
        );
        // the file's own name is left out in either form
        let mut own = prefixed("C:\\Rad\\Stirnra\u{308}der3.iam");
        own.extend([0x00, 0x00]);
        assert!(find(&own, "Stirnr\u{e4}der3.iam").is_empty());
        assert_eq!(count_key("Ha\u{308}lfte.IPT"), count_key("H\u{e4}lfte.ipt"));
    }

    #[test]
    fn prefixed_strings_need_exact_printable_length() {
        fn collect(content: &[u8]) -> Vec<String> {
            let mut out = Vec::new();
            prefixed_utf16_strings(content, None, |t| out.push(t.to_string()));
            out
        }
        // count larger than the data: nothing
        let mut short = 40u32.to_le_bytes().to_vec();
        short.extend(utf16("bracket.ipt"));
        assert!(collect(&short).is_empty());
        // a non-printable unit inside the counted range: nothing
        let mut broken = 11u32.to_le_bytes().to_vec();
        broken.extend(utf16("brack"));
        broken.extend([0x01, 0x00]);
        broken.extend(utf16("t.ipt"));
        assert!(collect(&broken).is_empty());
        // below the minimum length: nothing
        let mut tiny = prefixed("a.ip");
        tiny.extend([0x00, 0x00]);
        assert!(collect(&tiny).is_empty());
        // the exact string, even with text right after it
        let mut exact = prefixed("bracket.ipt");
        exact.extend(utf16("CX"));
        assert_eq!(collect(&exact), vec!["bracket.ipt"]);
        // inside a skipped range (STEP FILE_NAME): nothing
        let mut skipped = Vec::new();
        let range = 0..exact.len();
        prefixed_utf16_strings(&exact, Some(&range), |t| skipped.push(t.to_string()));
        assert!(skipped.is_empty());
    }

    #[test]
    fn odd_alignment_and_ascii() {
        let mut content = vec![0x00];
        content.extend(utf16("bracket.CATPart"));
        content.extend([0x00, 0x00, 0x09]);
        content.extend(b"#UGC:2 ASSEMBLY\x00\x03BRACKET.PRT\x00\x02FRAME_SIDE.PRT.3\x00");
        let refs = find(&content, "stage.asm");
        assert_eq!(
            refs,
            vec!["BRACKET.PRT", "FRAME_SIDE.PRT", "bracket.CATPart"]
        );
    }

    #[test]
    fn text_formats() {
        let step = b"ISO-10303-21;\nDATA;\n#5=DOCUMENT_FILE('nozzle.stp','',$,#6,'','');\n\
            #7=APPLIED_EXTERNAL_IDENTIFICATION_ASSIGNMENT('injector plate.STEP',#8,(#9));\n\
            #10=PRODUCT('NOZ','Nozzle 1.5 mm','',(#2));\nENDSEC;";
        assert_eq!(
            find(step, "engine.step"),
            vec!["nozzle.stp", "injector plate.STEP"]
        );
        let kicad = b"(kicad_sch (sheet (property \"Sheetfile\" \"power.kicad_sch\") \
            (property \"Sheetfile\" \"sensors/imu.kicad_sch\")))";
        assert_eq!(
            find(kicad, "main.kicad_sch"),
            vec!["power.kicad_sch", "imu.kicad_sch"]
        );
    }

    #[test]
    fn step_header_name_is_not_a_reference() {
        let step = b"ISO-10303-21;\nHEADER;\n\
            FILE_DESCRIPTION((''),'2;1');\n\
            FILE_NAME('export name.stp','2021-01-01',(''),(''),'','','');\n\
            FILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\nENDSEC;\nDATA;\n\
            #5=DOCUMENT_FILE('export name.stp','',$,#6,'','');\n\
            #7=DOCUMENT_FILE('nozzle.stp','',$,#6,'','');\nENDSEC;\nEND-ISO-10303-21;\n";
        assert_eq!(
            find(step, "stored.stp"),
            vec!["export name.stp", "nozzle.stp"]
        );
    }

    #[test]
    fn no_false_friends() {
        // Version numbers, documents, templates, extensions inside words.
        let content = b"Version 2.5 released\x00see manual.pdf\x00Part.prtdot\x00\
            stl.stlfile\x00.SLDPRT\x00file.x_tx\x00  -  .stp\x00";
        assert!(
            find(content, "a.sldasm").is_empty(),
            "{:?}",
            find(content, "a.sldasm")
        );
        assert!(find(b"", "a.sldasm").is_empty());
        // Each name once, regardless of case; Creo iterations collapse.
        let content =
            b"\x00bolt.sldprt\x00BOLT.SLDPRT\x00Bolt.sldprt\x00frame.prt.2\x00frame.prt.3\x00";
        assert_eq!(find(content, "x.sldasm"), vec!["bolt.sldprt", "frame.prt"]);
    }

    #[test]
    fn many_references_are_capped() {
        let mut content = Vec::new();
        for i in 0..800 {
            content.extend(format!("\x00part-{i}.ipt").as_bytes());
        }
        assert_eq!(find(&content, "big.iam").len(), MAX_REFERENCES);
    }

    #[test]
    fn paths_are_reduced_to_the_file_name() {
        // POSIX, Windows, UNC and URL-like paths: only the last component.
        let content = b"\x00/home/erika/rover/wheel.sldprt\x00\
            \\\\server\\share\\cad\\hub.ipt\x00file:///C:/lib/axle.step\x00";
        assert_eq!(
            find(content, "rover.sldasm"),
            vec!["wheel.sldprt", "hub.ipt", "axle.step"]
        );
    }

    #[test]
    fn the_file_itself_is_never_a_reference() {
        // Own name in another case, with a path and as a Creo iteration.
        let content = b"\x00C:\\work\\FRAME.ASM.4\x00frame.asm\x00bolt.prt.2\x00";
        assert_eq!(find(content, "frame.asm.7"), vec!["bolt.prt"]);
    }

    #[test]
    fn non_cad_files_are_not_references() {
        // Documents, simulation decks and results, manufacturing data,
        // templates: never component files of an assembly.
        let content = b"\x00manual.pdf\x00job.inp\x00result.frd\x00mesh.vtu\x00\
            nc.mfg\x00sheet.slddrt\x00project.ipj\x00real part.par\x00";
        assert_eq!(find(content, "a.asm"), vec!["real part.par"]);
    }

    #[test]
    fn names_end_at_separators_and_double_spaces() {
        // A single space is part of a name, two spaces end it; quotes,
        // `=` and `;` are separators.
        let content =
            b"text  Motor mount.ipt\x00name=\"Shaft 20.ipt\";ref='nut.ipt'\x00[plate.ipt]";
        assert_eq!(
            find(content, "x.iam"),
            vec!["Motor mount.ipt", "Shaft 20.ipt", "nut.ipt", "plate.ipt"]
        );
    }

    #[test]
    fn the_longest_extension_wins() {
        // `.kicad_sch` is not cut to some shorter extension, `.catproduct`
        // not to `.cat…`; a name followed by letters is no match at all.
        let content = b"\x00power.kicad_sch\x00Top.CATProduct\x00shaft.stpx\x00";
        assert_eq!(
            find(content, "main.kicad_pro"),
            vec!["power.kicad_sch", "Top.CATProduct"]
        );
    }

    #[test]
    fn names_without_a_stem_or_too_long_are_dropped() {
        let long = format!("\x00{}.ipt\x00", "x".repeat(MAX_NAME));
        assert!(
            find(long.as_bytes(), "a.iam").is_empty(),
            "longer than MAX_NAME"
        );
        let fits = format!("\x00{}.ipt\x00", "x".repeat(MAX_NAME - 4));
        assert_eq!(find(fits.as_bytes(), "a.iam").len(), 1);
        // only punctuation before the extension
        assert!(find(b"\x00___.ipt\x00--.stp\x00", "a.iam").is_empty());
    }

    #[test]
    fn short_runs_are_ignored() {
        // Printable runs shorter than five characters are binary noise.
        assert!(find(b"\x00a.st\x00", "x.asm").is_empty());
        assert_eq!(find(b"\x00ab.stp\x00", "x.asm"), vec!["ab.stp"]);
    }

    #[test]
    fn step_header_name_is_only_skipped_inside_the_header() {
        // A FILE_NAME-like string in the DATA section is not the header entity.
        let step = b"ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nENDSEC;\nDATA;\n\
            #1=FILE_NAME('wheel.stp');\nENDSEC;\n";
        assert_eq!(find(step, "rover.stp"), vec!["wheel.stp"]);
        // Parentheses and escaped quotes inside the header name are handled.
        let step = b"ISO-10303-21;\nHEADER;\n\
            FILE_NAME('it''s (v2).stp','2026',('a(b)'),(''),'','','');\nENDSEC;\nDATA;\n\
            #5=DOCUMENT_FILE('rim.stp','',$,#6,'','');\nENDSEC;\n";
        assert_eq!(find(step, "rover.stp"), vec!["rim.stp"]);
        // Without the ISO header the same text is an ordinary string.
        let not_step = b"FILE_NAME('export.stp','2026');";
        assert_eq!(find(not_step, "x.stp"), vec!["export.stp"]);
    }

    #[test]
    fn solidworks_sections_reduce_component_paths() {
        let data = crate::swpart::ReferenceData {
            components: Some(vec![
                "C:\\p\\Bolt.SLDPRT".into(),
                "D:/lib/Nut.SLDPRT".into(),
                "C:\\p\\bolt.sldprt".into(),
                "C:\\p\\Top.SLDASM".into(),
            ]),
            content_manager: Some(b"\x00ignored.SLDPRT\x00".to_vec()),
        };
        assert_eq!(
            from_sw_sections(data, "top.sldasm"),
            vec!["Bolt.SLDPRT", "Nut.SLDPRT"],
            "the component tree wins over the document manager"
        );
        let drawing = crate::swpart::ReferenceData {
            components: None,
            content_manager: Some(b"\x00C:\\p\\Bracket.SLDPRT\x00".to_vec()),
        };
        assert_eq!(
            from_sw_sections(drawing, "b.slddrw"),
            vec!["Bracket.SLDPRT"]
        );
        let empty = crate::swpart::ReferenceData {
            components: None,
            content_manager: None,
        };
        assert!(from_sw_sections(empty, "b.slddrw").is_empty());
    }

    #[test]
    fn nx_streams_skip_the_name_the_part_was_saved_with() {
        // Each stream starts with the part itself (here under an old name).
        let streams = vec![
            b"\x00old_name.prt\x00wheel.prt\x00hub.prt\x00".to_vec(),
            b"\x00old_name.prt\x00HUB.prt\x00axle.prt\x00".to_vec(),
        ];
        assert_eq!(
            from_nx_streams(&streams, "new_name.prt"),
            vec!["wheel.prt", "hub.prt", "axle.prt"]
        );
    }

    #[tokio::test]
    async fn solidcraft_assemblies_list_their_linked_designs_with_counts() {
        let document = br#"{"format":"solidcraft/40",
            "occurrences":[{"id":5,"component":1,"name":"a"},{"id":6,"component":1,"name":"b"},
                           {"id":7,"component":2,"name":"c"}],
            "links":{"1":{"path":"parts/Plate.sc","feature":3},
                     "2":{"path":"frame.sc","feature":4},
                     "9":{"path":"","feature":5}},
            "notes":"mentions old_bracket.step in a text"}"#;
        // frame.sc is the scanned file itself, never its own reference; the
        // text field is not scanned.
        let expected = vec![FileRef {
            name: "Plate.sc".into(),
            instances: Some(2),
        }];
        for (encoding, bytes) in [
            ("json", document.to_vec()),
            ("zip", crate::scdesign::sample::design(document, None)),
        ] {
            let path =
                std::env::temp_dir().join(format!("teamcraft-sc-{}.sc", uuid::Uuid::new_v4()));
            std::fs::write(&path, &bytes).unwrap();
            let found = scan_file(&path, "frame.sc", "solidcraft-design").await;
            std::fs::remove_file(&path).ok();
            assert_eq!(found, expected, "{encoding}");
        }
    }

    #[tokio::test]
    async fn scan_file_reads_stored_files() {
        let path = std::env::temp_dir().join(format!("teamcraft-cadrefs-{}", uuid::Uuid::new_v4()));
        std::fs::write(&path, b"\x00bracket.SLDPRT\x00frame.SLDASM\x00").unwrap();
        // not a SOLIDWORKS 2015+ container: names only, no counts
        assert_eq!(
            scan_file(&path, "frame.sldasm", "solidworks-assembly").await,
            vec![FileRef {
                name: "bracket.SLDPRT".into(),
                instances: None
            }]
        );
        std::fs::remove_file(&path).ok();
        assert!(
            scan_file(&path, "frame.sldasm", "solidworks-assembly")
                .await
                .is_empty(),
            "missing file"
        );
    }

    #[test]
    fn counts_are_matched_by_the_normalised_name_in_any_case() {
        let counts: HashMap<String, u32> = [
            ("bolt.sldprt".to_string(), 4),
            ("glue.sldprt".to_string(), 0),
            ("gear.prt".to_string(), 2),
        ]
        .into();
        let names = vec![
            "Bolt.SLDPRT".to_string(),
            "glue.sldprt".to_string(),
            // a Creo iteration suffix is not part of the name
            "gear.prt.3".to_string(),
            "nut.sldprt".to_string(),
        ];
        let refs = with_counts(names.clone(), Some(&counts));
        let got: Vec<_> = refs
            .iter()
            .map(|r| (r.name.as_str(), r.instances))
            .collect();
        assert_eq!(
            got,
            [
                ("Bolt.SLDPRT", Some(4)),
                ("glue.sldprt", Some(0)),
                ("gear.prt.3", Some(2)),
                ("nut.sldprt", None)
            ]
        );
        assert!(with_counts(names, None)
            .iter()
            .all(|r| r.instances.is_none()));
    }

    #[test]
    fn inventor_assemblies_count_their_occurrences() {
        let path = std::env::temp_dir().join(format!("teamcraft-iam-{}", uuid::Uuid::new_v4()));
        std::fs::write(
            &path,
            crate::invasm::test_assembly(&[
                ("C:\\Rover\\Wheel\\Wheel.iam", false, 4),
                ("C:\\CC\\ISO 4762\\ISO 4762 - M6 x 20.ipt", true, 16),
                ("C:\\Rover\\Frame.ipt", false, 1),
            ]),
        )
        .unwrap();
        let counts = instance_counts(&path, "inventor-assembly").unwrap();
        assert_eq!(counts.get("wheel.iam"), Some(&4));
        assert_eq!(counts.get("iso 4762 - m6 x 20.ipt"), Some(&16));
        assert_eq!(counts.get("frame.ipt"), Some(&1));
        let refs = with_counts(
            vec!["Wheel.iam".into(), "Frame.ipt".into(), "Bracket.ipt".into()],
            Some(&counts),
        );
        assert_eq!(
            refs.iter().map(|r| r.instances).collect::<Vec<_>>(),
            vec![Some(4), Some(1), None]
        );
        // a part file (no assembly occurrences) and a compound file without
        // a descriptor table have no counts
        assert_eq!(instance_counts(&path, "inventor-part"), None);
        std::fs::write(&path, crate::invasm::test_assembly(&[])).unwrap();
        assert_eq!(instance_counts(&path, "inventor-assembly"), None);
        // suppressed occurrences are not counted; only suppressed ones: 0
        // (still referenced, left out of the BOM like excluded SOLIDWORKS parts)
        std::fs::write(
            &path,
            crate::invasm::test_assembly_with_records(
                &[
                    ("C:\\Rover\\Wheel.iam", false, 2),
                    ("C:\\Rover\\Frame.ipt", false, 1),
                ],
                &[("Wheel", false), ("Frame", true), ("Wheel", true)],
            ),
        )
        .unwrap();
        let counts = instance_counts(&path, "inventor-assembly").unwrap();
        assert_eq!(counts.get("wheel.iam"), Some(&1));
        assert_eq!(counts.get("frame.ipt"), Some(&0));
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn only_assemblies_with_component_data_have_counts() {
        let path = std::env::temp_dir().join(format!("teamcraft-counts-{}", uuid::Uuid::new_v4()));
        std::fs::write(&path, b"\x00bracket.SLDPRT\x00").unwrap();
        for format in [
            "solidworks-assembly",
            "nx-part",
            "inventor-assembly",
            "step",
        ] {
            assert_eq!(instance_counts(&path, format), None, "{format}");
        }
        std::fs::remove_file(&path).ok();
    }

    /// Regression: the extension is compared in lower case, and the Kelvin
    /// sign `K` (U+212A, three bytes in UTF-8) lower-cases to an ASCII `k`.
    /// The name's stem was then cut at a byte position inside that sign – a
    /// panic on a file that holds such text.
    #[test]
    fn a_non_ascii_letter_in_the_extension_does_not_panic() {
        let content = "board a.\u{212A}icad_pcb and other text".as_bytes();
        let names = find(content, "x.kicad_pro");
        // Composing (NFC) turns the Kelvin sign into the letter K it is
        // canonically equivalent to: the name is found whole, like its ASCII
        // spelling `board a.Kicad_pcb` would be.
        assert_eq!(names, vec!["board a.Kicad_pcb"]);
        assert_eq!(
            find(b"board a.Kicad_pcb and other text", "x.kicad_pro"),
            names
        );
        // the same text as UTF-16 is not even read as a name (Latin only)
        let utf16: Vec<u8> = "a.\u{212A}icad_pcb "
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        find(&utf16, "x.kicad_pro");
    }

    fn step(header_name: &str) -> Vec<u8> {
        format!(
            "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\n\
             FILE_NAME({header_name},'2026-11-06',(''),(''),'','','');\nENDSEC;\nDATA;\nENDSEC;\n"
        )
        .into_bytes()
    }

    #[test]
    fn the_step_export_name_is_a_second_name_of_the_file() {
        assert_eq!(
            step_export_name(&step("'bracket.stp'"), "bracket_v2.stp").as_deref(),
            Some("bracket.stp")
        );
        // a path is reduced to the file name, spaces around it are dropped
        assert_eq!(
            step_export_name(&step("  'C:\\Export\\Rover\\Wheel hub.STEP' "), "x.stp").as_deref(),
            Some("Wheel hub.STEP")
        );
        assert_eq!(
            step_export_name(&step("'/srv/out/it''s (v2).stp'"), "x.stp").as_deref(),
            Some("it's (v2).stp")
        );
        // a native name the exporting program kept is a name as well
        assert_eq!(
            step_export_name(&step("'Bracket.SLDPRT'"), "bracket.stp").as_deref(),
            Some("Bracket.SLDPRT")
        );
        // not a second name: the same name, no name, no file name, a
        // document, a name that is not text, a broken or missing entity
        for header in [
            "'BRACKET_V2.stp'",
            "''",
            "'   '",
            "'Part1'",
            "'C:\\Export\\'",
            "'notes.pdf'",
            "$",
            "'unterminated.stp",
        ] {
            assert_eq!(
                step_export_name(&step(header), "bracket_v2.stp"),
                None,
                "{header}"
            );
        }
        let latin1 = b"ISO-10303-21;\nHEADER;\nFILE_NAME('Halterung_f\xfcr.stp','x');\nENDSEC;\n";
        assert_eq!(step_export_name(latin1, "x.stp"), None);
        let no_step = b"FILE_NAME('bracket.stp','2026');";
        assert_eq!(step_export_name(no_step, "x.stp"), None);
        let in_data =
            b"ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('X'));\nENDSEC;\nDATA;\n#1=FILE_NAME('b.stp');\n";
        assert_eq!(step_export_name(in_data, "x.stp"), None);
        // never an outgoing reference of the file itself
        assert!(find(&step("'bracket.stp'"), "bracket_v2.stp").is_empty());
    }

    #[test]
    fn binary_noise_is_no_file_name() {
        // `.JT` after bytes that are no text (seen in a JT file's
        // compressed segments): no name
        let mut content = vec![0x01, 0x9f, b'4', b'.', b'J', b'T', b'\n'];
        // inside a name as well
        content.extend(b"\x02ab\x9fcd.stp\x00");
        assert!(
            find(&content, "x.jt").is_empty(),
            "{:?}",
            find(&content, "x.jt")
        );
        // a real name after a length byte stays, also a numeric one in text
        let mut content = vec![0x01, 0x8e];
        content.extend(b"Bracket.SLDPRT\x00\x004711.stp\x00");
        assert_eq!(find(&content, "x.sldasm"), ["Bracket.SLDPRT", "4711.stp"]);
    }

    /// Found by cargo mutants: runs shorter than five bytes are dropped, also
    /// late in the file and at its end.
    #[test]
    fn byte_runs_need_five_printable_bytes() {
        let runs = |content: &[u8], skip: Option<&std::ops::Range<usize>>| {
            let mut out = Vec::new();
            byte_runs(content, skip, |r| out.push(r.to_string()));
            out
        };
        let content = b"\0\0\0\0\0\0\0\0abcd\0ABCDE\0\0xyz";
        assert_eq!(runs(content, None), ["ABCDE"]);
        assert_eq!(
            runs(b"\0\0\0\0\0\0\0\0UVWXY", None),
            ["UVWXY"],
            "a run at the end"
        );
        assert_eq!(runs(b"\0\0\0\0\0\0\0\0UVWX", None), Vec::<String>::new());
        // a skipped range splits a run
        assert_eq!(runs(b"ABCDEFGHIJ", Some(&(5..6))), ["ABCDE"]);
    }

    /// Found by cargo mutants: the end of the HEADER section is searched
    /// after `HEADER;` – also when the header starts far into the file and
    /// right after an `ENDSEC;`.
    #[test]
    fn the_file_name_entity_is_found_inside_the_header_only() {
        let entity = b"FILE_NAME('it''s a) b.stp','',(''),(''),'','','')";
        let file = |before_header: &str| {
            let mut c = format!("ISO-10303-21;{before_header}HEADER;\n").into_bytes();
            let at = c.len();
            c.extend_from_slice(entity);
            c.extend_from_slice(b";\nENDSEC;\nDATA;\nENDSEC;\nEND-ISO-10303-21;\n");
            (c, at)
        };
        let comment = format!("\n/* {} */\n", "x".repeat(400));
        let (content, at) = file(&comment);
        assert_eq!(step_file_name_entity(&content), Some(at..at + entity.len()));
        let (content, at) = file("\nENDSEC;");
        assert_eq!(step_file_name_entity(&content), Some(at..at + entity.len()));
        // FILE_NAME after the end of the header is not the entity
        let late = b"ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\n#1=FILE_NAME('x');\nENDSEC;\n";
        assert_eq!(step_file_name_entity(late), None);
    }

    /// Found by cargo mutants: the stored-file variant was only covered by
    /// the integration tests.
    #[tokio::test]
    async fn the_export_name_of_a_stored_file() {
        let dir = std::env::temp_dir().join(format!("teamcraft-step-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let stored = dir.join("object");
        std::fs::write(&stored, step("'Bracket.STEP'")).unwrap();
        assert_eq!(
            scan_export_name(&stored, "bracket_v2.stp").await.as_deref(),
            Some("Bracket.STEP")
        );
        assert_eq!(
            scan_export_name(&stored, "bracket.step").await,
            None,
            "own name"
        );
        assert_eq!(scan_export_name(&dir.join("missing"), "x.stp").await, None);
        // only the first EXPORT_NAME_SCAN bytes are read
        let mut late = format!("ISO-10303-21;\n/* {} */\n", "x".repeat(70 * 1024)).into_bytes();
        late.extend(
            step("'Bracket.STEP'")
                .into_iter()
                .skip("ISO-10303-21;\n".len()),
        );
        let far = dir.join("far");
        std::fs::write(&far, &late).unwrap();
        assert_eq!(
            step_export_name(&late, "x.stp").as_deref(),
            Some("Bracket.STEP")
        );
        assert_eq!(scan_export_name(&far, "x.stp").await, None);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Found by cargo mutants: a non-printable unit ends a UTF-16 run.
    #[test]
    fn utf16_runs_end_at_non_printable_units() {
        let utf16 = |s: &str| {
            s.encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<u8>>()
        };
        let runs = |content: &[u8], skip: Option<&std::ops::Range<usize>>| {
            let mut out = Vec::new();
            utf16_runs(content, skip, |r| out.push(r.to_string()));
            out
        };
        let mut content = utf16("ABCDE");
        content.extend_from_slice(&[0, 0]);
        content.extend(utf16("Größe"));
        let found = runs(&content, None);
        assert!(found.contains(&"ABCDE".to_string()), "{found:?}");
        assert!(found.contains(&"Größe".to_string()), "{found:?}");
        assert!(found.iter().all(|r| !r.contains('\0')), "{found:?}");
        // a skipped byte splits the run: both halves are too short
        let found = runs(&utf16("ABCDEFGH"), Some(&(8..9)));
        assert!(found.iter().all(|r| r.chars().count() < 8), "{found:?}");
        // skipping only the high byte of 'E' (bytes 8–9) drops exactly that
        // unit: "ABCD" is too short, "FGHIJKL" stays
        assert_eq!(runs(&utf16("ABCDEFGHIJKL"), Some(&(9..10))), ["FGHIJKL"]);
    }

    /// The documented limits (found by cargo mutants: a behavioural test
    /// would have to scan more than 32 MiB).
    #[test]
    fn scan_limits() {
        assert_eq!(MAX_SCAN, 32 * 1024 * 1024);
        assert_eq!(EXPORT_NAME_SCAN, 64 * 1024);
    }

    /// The JSON contract of the `scan-refs` child: the references cross the
    /// process boundary as a JSON array of [`FileRef`], and a broken answer
    /// is an error the caller turns into "no references", not a panic.
    #[test]
    fn the_scan_child_json_contract() {
        let refs = vec![
            FileRef {
                name: "Bracket.SLDPRT".into(),
                instances: Some(3),
            },
            FileRef {
                name: "Motor mount.ipt".into(),
                instances: None,
            },
        ];
        let json = serde_json::to_string(&refs).unwrap_or_default();
        let back: Vec<FileRef> = serde_json::from_str(&json).unwrap_or_default();
        assert_eq!(back, refs);
        assert!(serde_json::from_str::<Vec<FileRef>>("not json").is_err());
        assert!(serde_json::from_str::<Vec<FileRef>>("[{\"name\":1}]").is_err());
    }

    /// A compound file stores a stream in sectors, of 4096 bytes here. The
    /// sectors of two streams alternate, so that a path across a boundary is
    /// not in one piece in the file.
    fn torn_assembly(path: &str) -> Vec<u8> {
        let probe = crate::invasm::test_assembly(&[(path, false, 1)]);
        // where the path starts within the stream
        let at = {
            let mut cfb = cfb::CompoundFile::open(std::io::Cursor::new(&probe)).unwrap();
            let mut data = Vec::new();
            let mut stream = cfb.open_stream(crate::invasm::DESCRIPTOR_STREAM).unwrap();
            stream.read_to_end(&mut data).unwrap();
            let needle = utf16(path);
            data.windows(needle.len())
                .position(|w| w == needle)
                .unwrap()
        };
        // two streams grown in turns: their sectors alternate in the file
        let mut table = vec![0u8; 4096 - at - utf16(path).len() / 2];
        {
            let mut cfb = cfb::CompoundFile::open(std::io::Cursor::new(&probe)).unwrap();
            let mut stream = cfb.open_stream(crate::invasm::DESCRIPTOR_STREAM).unwrap();
            stream.read_to_end(&mut table).unwrap();
        }
        table.resize(3 * 4096, 0);
        let mut cfb = cfb::CompoundFile::create(std::io::Cursor::new(Vec::new())).unwrap();
        cfb.create_stream(crate::invasm::DESCRIPTOR_STREAM).unwrap();
        cfb.create_stream("/other").unwrap();
        for (i, chunk) in table.chunks(4096).enumerate() {
            for (name, data) in [
                (crate::invasm::DESCRIPTOR_STREAM, chunk.to_vec()),
                ("/other", vec![0u8; 4096]),
            ] {
                let mut stream = cfb.open_stream(name).unwrap();
                stream.set_len((i as u64 + 1) * 4096).unwrap();
                stream
                    .seek(std::io::SeekFrom::Start(i as u64 * 4096))
                    .unwrap();
                std::io::Write::write_all(&mut stream, &data).unwrap();
                std::io::Write::flush(&mut stream).unwrap();
            }
        }
        cfb.flush().unwrap();
        cfb.into_inner().into_inner()
    }

    #[test]
    fn a_name_torn_apart_by_the_sectors_is_found() {
        let name = "Synthetic spacer ring 13 TEST.ipt";
        let path = format!("C:\\Work\\Demo\\{name}");
        let content = torn_assembly(&path);
        // the premise: the raw bytes do not hold the name in one piece
        assert!(!raw_names(&content).iter().any(|n| n == name));
        // the whole name, and not the torn-off half next to it
        assert_eq!(find(&content, "top.iam"), [name]);

        let dir = std::env::temp_dir().join(format!("teamcraft-torn-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let stored = dir.join("object");
        std::fs::write(&stored, &content).unwrap();
        let names = names_in_file(&stored, "top.iam").unwrap();
        assert!(names.iter().any(|n| n == name), "{names:?}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_broken_compound_file_is_still_scanned_as_bytes() {
        let whole = torn_assembly("C:\\Work\\Demo\\Part.ipt");
        let mut content = whole.get(..600).unwrap().to_vec();
        content.extend_from_slice(b"'Bracket.ipt'");
        assert_eq!(find(&content, "top.iam"), ["Bracket.ipt"]);
    }

    /// The synchronous scan both the `scan-refs` child and the in-process
    /// fallback run: a plain file's text yields its referenced CAD names.
    #[test]
    fn the_sync_scan_finds_references() {
        let dir = std::env::temp_dir().join(format!("tc-scan-test-{}", std::process::id()));
        let path = dir.join("asm.txt");
        if std::fs::create_dir_all(&dir).is_ok()
            && std::fs::write(
                &path,
                b"components: 'Bracket.SLDPRT' and \"Motor mount.ipt\"",
            )
            .is_ok()
        {
            let refs = scan(&path, "asm.txt", "solidworks-assembly").unwrap_or_default();
            let names: Vec<&str> = refs.iter().map(|r| r.name.as_str()).collect();
            assert!(names.contains(&"Bracket.SLDPRT"), "{names:?}");
            assert!(names.contains(&"Motor mount.ipt"), "{names:?}");
            // the file's own name is not listed as a reference of itself
            assert!(!names.contains(&"asm.txt"), "{names:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
