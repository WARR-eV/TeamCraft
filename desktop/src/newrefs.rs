//! Which new files of the working folder a CAD file uses (#561): *Check in
//! all*, *Check in selected* and *Check in…* offer to create items for the
//! new parts and sub-assemblies that a file being checked in uses – before
//! the check-in, so *Update the BOM from the CAD file* finds every new
//! component.
//!
//! The names are looked for the way the server reads references
//! (`src/cadrefs.rs`): as text in the file, ASCII/UTF-8 and UTF-16LE – the
//! form Windows CAD programs keep their component paths in (`C:\Rover\Brake\
//! Baseplate.ipt`). ASCII letters are compared ignoring case; a name counts
//! only as a whole file name: at the start or after a path separator, a quote
//! or a control character (the length before a stored string), and with no
//! letter, digit or `_` right after its extension. A Creo iteration number
//! (`bracket.prt.7`) is left off, as assemblies name the file without it.
//!
//! Only the names asked for are looked for: this answers "does this file name
//! that new file?", it is not a reference reader. A file whose references sit
//! in compressed sections names nothing here; the check-in's BOM step lists
//! such components as *not in TeamCraft* afterwards, and the desktop app
//! offers to create them then. Nothing is written or uploaded.
// No panics on file input (as the server's parser modules); not
// `clippy::unreachable`: the code `#[tauri::command]` generates uses it.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use std::{collections::HashMap, io::Read, path::Path};

use tauri::{AppHandle, State};

use crate::{api::ApiError, commands::workspace_root, layout, AppState};

/// Bytes of a file read at most (as the server's reference scan).
pub const MAX_SCAN: u64 = 32 * 1024 * 1024;
/// Files one call reads at most.
pub const MAX_SOURCES: usize = 200;
/// Names one call looks for at most.
pub const MAX_NAMES: usize = 2_000;

/// A UTF-16 code unit outside ASCII, in the one-byte form of the UTF-16
/// views ([`views`]): matches any such unit of a name.
const WIDE: u8 = 0x80;

/// For each file of `sources` (`/`-separated paths below the working
/// folder): the indices of the `names` it uses ([`names_in`]). A file never
/// uses itself; a path outside the working folder or a file that cannot be
/// read uses nothing.
#[tauri::command]
pub async fn new_files_used_by(
    app: AppHandle,
    state: State<'_, AppState>,
    sources: Vec<String>,
    names: Vec<String>,
) -> Result<Vec<Vec<usize>>, ApiError> {
    if sources.len() > MAX_SOURCES || names.len() > MAX_NAMES {
        return Err(ApiError::local(
            "Too many files to compare at once – create items for the new files with Create items… first.",
        ));
    }
    let root = workspace_root(&app, &state);
    tokio::task::spawn_blocking(move || used_by(&root, &sources, &names))
        .await
        .map_err(|e| ApiError::local(format!("Reading the CAD files stopped: {e}")))
}

/// [`new_files_used_by`] without the app: reads every source below `root`.
pub(crate) fn used_by(root: &Path, sources: &[String], names: &[String]) -> Vec<Vec<usize>> {
    sources
        .iter()
        .map(|rel| {
            let Some(content) = read_source(root, rel) else {
                return Vec::new();
            };
            let own = rel.rsplit('/').next().unwrap_or("").to_lowercase();
            names_in(&content, names)
                .into_iter()
                .zip(names)
                .enumerate()
                .filter(|(_, (hit, name))| *hit && name.to_lowercase() != own)
                .map(|(i, _)| i)
                .collect()
        })
        .collect()
}

/// The first [`MAX_SCAN`] bytes of the file at `rel` below `root`; `None`
/// for a path that could leave the working folder (`..`, a drive, a
/// backslash, an absolute path) or a file that cannot be read.
fn read_source(root: &Path, rel: &str) -> Option<Vec<u8>> {
    let parts: Vec<&str> = rel.split('/').filter(|p| !p.is_empty()).collect();
    if parts.is_empty()
        || rel.starts_with('/')
        || rel.contains(['\\', ':', '\0'])
        || parts.iter().any(|p| *p == "." || *p == "..")
    {
        return None;
    }
    let file = std::fs::File::open(layout::join_rel(root, rel)).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut content = Vec::new();
    file.take(MAX_SCAN).read_to_end(&mut content).ok()?;
    Some(content)
}

/// A byte that may stand right before a file name: a control character (the
/// length before a stored string, a separator of binary fields), a path
/// separator, a quote or a bracket.
fn opens_name(b: u8) -> bool {
    b < 0x20 || b"\\/:\"'<>|=([".contains(&b)
}

/// A byte that cannot continue a file name after its extension.
fn closes_name(b: u8) -> bool {
    !(b.is_ascii_alphanumeric() || b == b'_')
}

/// The name as assemblies spell it: without a Creo iteration number
/// (`bracket.prt.7` → `bracket.prt`); `None` without an extension.
fn logical(name: &str) -> Option<&str> {
    let (stem, ext) = name.rsplit_once('.')?;
    if stem.is_empty() || ext.is_empty() {
        return None;
    }
    if ext.bytes().all(|b| b.is_ascii_digit()) {
        return logical(stem);
    }
    Some(name)
}

/// The content as three byte strings with ASCII letters in lower case: the
/// bytes themselves (ASCII and UTF-8), and the UTF-16LE code units from an
/// even and from an odd offset, one byte per unit – ASCII as it is, any
/// other unit as [`WIDE`].
fn views(content: &[u8]) -> [Vec<u8>; 3] {
    let narrow: Vec<u8> = content.iter().map(u8::to_ascii_lowercase).collect();
    let wide = |offset: usize| -> Vec<u8> {
        content
            .get(offset..)
            .unwrap_or_default()
            .chunks_exact(2)
            .map(|pair| match pair {
                [lo, hi] => unit_byte(u16::from_le_bytes([*lo, *hi])),
                _ => WIDE,
            })
            .collect()
    };
    [narrow, wide(0), wide(1)]
}

/// One UTF-16 code unit in the form of the UTF-16 views.
fn unit_byte(unit: u16) -> u8 {
    match u8::try_from(unit) {
        Ok(b) if b < 0x80 => b.to_ascii_lowercase(),
        _ => WIDE,
    }
}

/// A name to look for: its index in the request and its two spellings.
struct Needle {
    index: usize,
    /// UTF-8 bytes, ASCII letters in lower case.
    narrow: Vec<u8>,
    /// One byte per UTF-16 unit ([`unit_byte`]).
    wide: Vec<u8>,
}

/// Which of `names` occur in `content` as whole file names (see the module
/// documentation), in the order of `names`. Every `.` of the content anchors
/// the comparison: the extension first, then the names with that extension.
pub fn names_in(content: &[u8], names: &[String]) -> Vec<bool> {
    let mut found = vec![false; names.len()];
    // the names by their extension (with the dot, lower case, ASCII only)
    let mut by_ext: HashMap<Vec<u8>, Vec<Needle>> = HashMap::new();
    for (index, name) in names.iter().enumerate() {
        let Some(name) = logical(name) else { continue };
        let narrow: Vec<u8> = name.bytes().map(|b| b.to_ascii_lowercase()).collect();
        let Some(dot) = narrow.iter().rposition(|b| *b == b'.') else {
            continue;
        };
        let Some(ext) = narrow.get(dot..).map(<[u8]>::to_vec) else {
            continue;
        };
        if !ext.is_ascii() {
            continue;
        }
        let wide = name.encode_utf16().map(unit_byte).collect();
        by_ext.entry(ext).or_default().push(Needle {
            index,
            narrow,
            wide,
        });
    }
    if by_ext.is_empty() {
        return found;
    }
    for (v, view) in views(content).iter().enumerate() {
        let utf16 = v > 0;
        for (dot, _) in view.iter().enumerate().filter(|(_, b)| **b == b'.') {
            for (ext, needles) in &by_ext {
                let end = dot + ext.len();
                if view.get(dot..end) != Some(ext.as_slice())
                    || !view.get(end).is_none_or(|b| closes_name(*b))
                {
                    continue;
                }
                for needle in needles {
                    let spelled = if utf16 { &needle.wide } else { &needle.narrow };
                    let Some(start) = end.checked_sub(spelled.len()) else {
                        continue;
                    };
                    let opened = start == 0
                        || start
                            .checked_sub(1)
                            .and_then(|before| view.get(before))
                            .is_some_and(|b| opens_name(*b));
                    if opened && view.get(start..end) == Some(spelled.as_slice()) {
                        if let Some(slot) = found.get_mut(needle.index) {
                            *slot = true;
                        }
                    }
                }
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn utf16(text: &str) -> Vec<u8> {
        text.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    #[test]
    fn a_path_in_ascii_names_the_file_ignoring_case() {
        let content = b"\x00\x01junk C:\\Rover\\Brake\\Baseplate.ipt\x00more";
        assert_eq!(
            names_in(
                content,
                &names(&["baseplate.IPT", "Other.ipt", "Brake.iam"])
            ),
            vec![true, false, false]
        );
    }

    #[test]
    fn utf16_paths_are_found_at_either_offset() {
        let path = utf16("D:\\Work\\Break_assembly.iam");
        let mut even = b"\x10\x00\x00\x00".to_vec();
        even.extend_from_slice(&path);
        let mut odd = b"\x07".to_vec();
        odd.extend_from_slice(&path);
        for content in [even, odd] {
            assert_eq!(
                names_in(&content, &names(&["Break_assembly.iam", "Baseplate.ipt"])),
                vec![true, false]
            );
        }
    }

    #[test]
    fn a_stored_name_after_its_length_is_found() {
        // a length-prefixed UTF-16 string: the unit before it is a control character
        let mut content = vec![0x0d, 0x00];
        content.extend_from_slice(&utf16("Baseplate.ipt"));
        content.extend_from_slice(&[0x01, 0x02]);
        assert_eq!(names_in(&content, &names(&["Baseplate.ipt"])), vec![true]);
    }

    #[test]
    fn only_whole_file_names_count() {
        let names = names(&["Baseplate.ipt"]);
        for content in [
            &b"\\MainBaseplate.ipt\x00"[..],
            b"\\Main Baseplate.ipt\x00",
            b"\\Baseplate.iptx\x00",
            b"\\Baseplate.ipt_old\x00",
            b"Baseplate ipt",
        ] {
            assert_eq!(names_in(content, &names), vec![false], "{content:?}");
        }
        for content in [
            &b"Baseplate.ipt"[..],
            b"'Baseplate.ipt'",
            b"\"/rover/Baseplate.ipt\"",
            b"/rover/Baseplate.ipt.bak",
            b"x=Baseplate.ipt;",
        ] {
            assert_eq!(names_in(content, &names), vec![true], "{content:?}");
        }
    }

    #[test]
    fn non_ascii_names_match_in_both_encodings() {
        let names = names(&["Lagerbock_für_Rad.ipt"]);
        assert_eq!(
            names_in("C:\\a\\Lagerbock_für_Rad.ipt".as_bytes(), &names),
            vec![true]
        );
        assert_eq!(
            names_in(&utf16("C:\\a\\Lagerbock_für_Rad.ipt"), &names),
            vec![true]
        );
        assert_eq!(
            names_in(&utf16("C:\\a\\Lagerbock_fur_Rad.ipt"), &names),
            vec![false]
        );
    }

    #[test]
    fn iterations_and_names_without_an_extension() {
        assert_eq!(logical("bracket.prt.7"), Some("bracket.prt"));
        assert_eq!(logical("bracket.prt"), Some("bracket.prt"));
        assert_eq!(logical("README"), None);
        assert_eq!(logical(".hidden"), None);
        assert_eq!(logical("7"), None);
        let content = b"\x00bracket.prt\x00";
        assert_eq!(
            names_in(content, &names(&["bracket.prt.7", "README", ""])),
            vec![true, false, false]
        );
        assert_eq!(names_in(b"", &names(&["a.ipt"])), vec![false]);
        assert_eq!(names_in(b"a.ipt", &[]), Vec::<bool>::new());
    }

    #[test]
    fn used_by_reads_the_working_folder_only() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("ROVER/Design/Brake")).unwrap();
        std::fs::write(
            root.join("ROVER/Design/Main.iam"),
            utf16("C:\\TeamCraft\\ROVER\\Design\\Brake\\Break_assembly.iam\0Main.iam"),
        )
        .unwrap();
        std::fs::write(
            root.join("ROVER/Design/Brake/Break_assembly.iam"),
            b"..\\Brake\\Baseplate.ipt\x00",
        )
        .unwrap();
        std::fs::write(root.join("outside.iam"), b"\\Baseplate.ipt").unwrap();
        let wanted = names(&[
            "Break_assembly.iam",
            "Baseplate.ipt",
            "Main.iam",
            "Sketch.ipt",
        ]);
        let sources = names(&[
            "ROVER/Design/Main.iam",
            "ROVER/Design/Brake/Break_assembly.iam",
            "ROVER/Design/missing.iam",
            "../outside.iam",
            "ROVER/../outside.iam",
            "C:/outside.iam",
            "ROVER\\Design\\Main.iam",
            "ROVER/Design",
        ]);
        assert_eq!(
            used_by(root, &sources, &wanted),
            vec![
                // Main.iam names itself too: never counted
                vec![0],
                vec![1],
                vec![],
                vec![],
                vec![],
                vec![],
                vec![],
                vec![],
            ]
        );
    }
}
