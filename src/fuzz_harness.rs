//! One entry point per reader of untrusted files, shared by the fuzz targets
//! in `fuzz/` (`cargo fuzz`, nightly) and the corpus test
//! `tests/parser_corpus.rs` (stable `cargo test`), so both feed the readers
//! exactly the same way.
//!
//! Every function hands the bytes to the reader(s) and ignores the result:
//! an error is a correct answer to a damaged file. What counts is that no
//! reader panics through to here, hangs or allocates what the file only
//! claims. Four readers catch panics of a library on purpose (the STEP
//! kernel `truck` in `mesh::step`, `gltf-json` in `mesh::gltf`,
//! `autodesk-brep` in `mesh::inventor::exact` and `autodesk-appearance` in
//! `mesh::inventor::appearance`); libFuzzer
//! would abort on those too, so the fuzz targets run through [`guarded`]
//! with [`quiet_panics`] instead of libFuzzer's own panic hook.
//!
//! Not part of the server's behaviour; public only for the fuzz crate.

use std::io::Cursor;
use std::panic::{self, AssertUnwindSafe};

/// What a container reader may inflate per section or stream here.
const LIMIT: u64 = 4 * 1024 * 1024;

/// The mesh formats of `mesh::read`, without `step` (see [`mesh_step`]).
pub const MESH_FORMATS: &[&str] = &[
    "stl",
    "obj",
    "ply",
    "off",
    "3mf",
    "amf",
    "gltf",
    "3ds",
    "rhino",
    "pts",
    "las",
    "e57",
    "jt",
    "vtk-legacy",
    "vtk-unstructured",
    "calculix-frd",
    "fusion-design",
    "catia-part",
    "sketchup",
];

/// File names `textindex` treats differently (quoted strings, plain text,
/// not indexed).
const TEXT_NAMES: &[&str] = &["part.stp", "notes.txt", "board.kicad_pcb", "model.bin"];

/// File names `bomtable` reads differently (delimited text, Excel, ODS).
const TABLE_NAMES: &[&str] = &["bom.csv", "bom.tsv", "bom.xlsx", "bom.xls", "bom.ods"];

/// Product structure of a STEP assembly.
pub fn stepbom(data: &[u8]) {
    let _ = crate::stepbom::read(data);
}

/// 2D drawing preview of a DXF file, ASCII and binary, and its thumbnail.
pub fn dxf(data: &[u8]) {
    if let Ok(drawing) = crate::drawing::read("dxf", data) {
        let _ = crate::drawing::png(&drawing, 64);
    }
}

/// A Gerber layer, the board view of it and its thumbnail.
pub fn gerber(data: &[u8]) {
    if let Ok(drawing) = crate::drawing::read("gerber", data) {
        let board = crate::drawing::stack(vec![("a.gbr".to_string(), drawing)]);
        let _ = crate::drawing::png(&board, 64);
    }
}

/// An Excellon drill file and its thumbnail.
pub fn excellon(data: &[u8]) {
    if let Ok(drawing) = crate::drawing::read("excellon", data) {
        let _ = crate::drawing::png(&drawing, 64);
    }
}

/// KiCad boards (s-expression reader, outline, holes, model placements) and
/// the VRML reader of their models.
pub fn kicad(data: &[u8]) {
    let _ = crate::mesh::read("kicad-pcb", data);
    let _ = crate::mesh::kicad_model_names(data);
    let _ = crate::mesh::read("vrml", data);
}

/// SOLIDWORKS 2015+ container: reference sections, the component tree as
/// XML (files and placements), the preview section, the display
/// tessellation of the 3D preview.
pub fn swpart(data: &[u8]) {
    let _ = crate::swpart::reference_data(Cursor::new(data), LIMIT);
    let _ = crate::swpart::components(data);
    let _ = crate::swpart::placements(data);
    let _ = crate::mesh::read("solidworks-part", data);
    if let Ok(Some(mut sw)) = crate::swpart::SwContainer::open(Cursor::new(data)) {
        let _ = sw.read(crate::swpart::PREVIEW_SECTION, LIMIT);
    }
}

/// Inventor files: the segments of the part graphics and the assembly
/// placements walked, the 3D preview of a part, its exact solid (compared
/// with the preview, written as STEP), the components of an assembly.
pub fn invpart(data: &[u8]) {
    let _ = crate::mesh::read("inventor-part", data);
    let _ = crate::mesh::inventor_surfaces("", data);
    let _ = crate::mesh::inventor_step("", data, "part");
    let _ = crate::invplace::components(data);
    if let Some(views) = crate::invplace::design_views_of(data) {
        for view in views.views.iter().take(4) {
            let _ = crate::invplace::components_in_view(data, Some(&view.name));
        }
    }
    if let Ok(mut ole) = cfb::CompoundFile::open(Cursor::new(data)) {
        for name in ["PmGraphicsSegment", crate::invplace::PLACEMENTS] {
            if let Ok(Some(segment)) = crate::invpart::segment(&mut ole, name, LIMIT) {
                for section in segment.sections() {
                    let _ = section;
                }
            }
        }
    }
}

/// NX part stream container: directory, every stream, the reference
/// streams and the JT tessellation of the 3D preview.
pub fn nxpart(data: &[u8]) {
    for stream in crate::nxpart::streams(data) {
        let _ = crate::nxpart::data(data, &stream);
    }
    let _ = crate::nxpart::reference_streams_in(data);
    let _ = crate::nxpart::reference_streams(Cursor::new(data), LIMIT);
    let _ = crate::mesh::read("nx-part", data);
    let _ = crate::nxasm::components(data);
    let _ = crate::nxasm::visible_layers(data);
}

/// Referenced file names (every container and the text heuristic).
pub fn cadrefs(data: &[u8]) {
    let _ = crate::cadrefs::find(data, "assembly.iam");
}

/// BOM tables exported by CAD programs, read as every supported type.
pub fn bomtable(data: &[u8]) {
    for name in TABLE_NAMES {
        let _ = crate::bomtable::read(name, data);
    }
}

/// Preview images stored in CAD files (OLE, NX, SOLIDWORKS, embedded PNG/DIB).
pub fn thumbnail(data: &[u8]) {
    let _ = crate::thumbnail::extract_from(Cursor::new(data));
}

/// SolidCraft designs: the document of a ZIP or JSON design, its linked
/// designs, the design properties, the embedded thumbnail and the bill of
/// materials.
pub fn scdesign(data: &[u8]) {
    let _ = crate::scdesign::linked_designs(data);
    let _ = crate::scdesign::properties(data);
    if let Some(document) = crate::scdesign::document(&mut Cursor::new(data)) {
        let _ = crate::scdesign::linked_designs(&document);
        if let Some(props) = crate::scdesign::properties(&document) {
            let _ = props.mismatches("P-1", "A", "name", "");
            let _ = crate::scdesign::DesignProperties::from_json(&props.to_json());
        }
    }
    if let Some(mut design) = crate::scdesign::Container::open(Cursor::new(data)) {
        let _ = design.thumbnail();
    }
    let _ = crate::scbom::read(data);
}

/// Text extraction for the full-text search.
pub fn textindex(data: &[u8]) {
    for name in TEXT_NAMES {
        let _ = crate::textindex::extract(name, data);
    }
}

/// HTML report text (charset detection, tokenizer, tables) and the plain
/// text decoding of `textindex`.
pub fn htmltext(data: &[u8]) {
    let _ = crate::htmltext::extract(data);
    let _ = crate::htmltext::decode(data, false);
}

/// Every mesh and simulation result reader except STEP, and the instances
/// of CATIA products.
pub fn mesh(data: &[u8]) {
    for format in MESH_FORMATS {
        let _ = crate::mesh::read(format, data);
    }
    let _ = crate::catprod::components(data);
    let _ = crate::catprod::document(data);
}

/// E57 point clouds: the bytes as they are (almost always refused by the
/// page checksums), then cut to whole pages with the file length in the
/// header set and every page checksum recomputed, so the fuzzer reaches the
/// XML, the packets and the bit-packed streams behind the checksums.
pub fn e57(data: &[u8]) {
    let _ = crate::mesh::read("e57", data);
    let pages = data.len() / 1024 * 1024;
    if pages == 0 {
        return;
    }
    let mut sealed = data.get(..pages).unwrap_or_default().to_vec();
    if let Some(length) = sealed.get_mut(16..24) {
        length.copy_from_slice(&(pages as u64).to_le_bytes());
    }
    crate::mesh::seal_e57_pages(&mut sealed);
    let _ = crate::mesh::read("e57", &sealed);
}

/// File names whose format `cadformat::detect` decides by content (the
/// solver files of Fluent, STAR-CCM+ and Simcenter 3D among them).
const DETECT_NAMES: &[&str] = &[
    "a.sim", "a.fem", "a.afm", "a.dat", "a.msh", "a.out", "a.java", "a.op2", "a.trn", "a.jou",
    "a.cas.h5", "a.msh.h5", "a.dat.gz", "a.prt", "a.asm", "a.sc", "a.db", "a.e",
];

/// Format detection over the first `HEAD_LEN` bytes, as at an upload.
pub fn cadformat(data: &[u8]) {
    let head = data.get(..crate::cadformat::HEAD_LEN).unwrap_or(data);
    for name in DETECT_NAMES {
        let _ = crate::cadformat::detect(name, head);
    }
}

/// Extraction templates of every method over the input as a file's head
/// and as its tail.
pub fn resultscan(data: &[u8]) {
    use crate::resultscan::{extract_with_tail, ResultTemplate};
    let template =
        |method: &str, pattern: &str, column: &str, key: &str, pick: &str| ResultTemplate {
            id: uuid::Uuid::nil(),
            project_id: uuid::Uuid::nil(),
            name: format!("{method}-{pick}-{key}"),
            file_pattern: "*".into(),
            method: method.into(),
            pattern: pattern.into(),
            csv_column: column.into(),
            csv_key_column: key.into(),
            csv_key_value: if key.is_empty() {
                String::new()
            } else {
                "1".into()
            },
            pick: pick.into(),
            unit: String::new(),
            lower_limit: None,
            upper_limit: None,
            load_case: String::new(),
            solver: String::new(),
            enabled: true,
            created_at: chrono::DateTime::UNIX_EPOCH,
            updated_at: chrono::DateTime::UNIX_EPOCH,
        };
    let templates = [
        template("regex", r"value:\s*([-+0-9.eE]+)", "", "", "last"),
        template("regex", r"([-+0-9.eE]+)", "", "", "first"),
        template("csv", "", "value", "", "last"),
        template("csv", "", "value", "iteration", "first"),
        template("table", "", "value", "", "last"),
        template("table", "", "value", "Iteration", "last"),
    ];
    let half = data.len() / 2;
    let (head, tail) = data.split_at(half);
    let _ = extract_with_tail("report-file-0.out", data, &[], &templates);
    let _ = extract_with_tail("report-file-0.out", head, tail, &templates);
    let _ = crate::resultscan::parse_exchange(crate::resultscan::EXCHANGE_CSV, data);
    let _ = crate::resultscan::parse_exchange(crate::resultscan::EXCHANGE_JSON, data);
}

/// The solver summary of every supported format over the input as a
/// file's head and as its head and tail, and the window cut.
pub fn solversummary(data: &[u8]) {
    let half = data.len() / 2;
    let (head, tail) = data.split_at(half);
    for id in [
        "fluent-transcript",
        "fluent-report",
        "nastran-f06",
        "nastran-bulk",
        "starccm-macro",
        "starccm-log",
        "",
    ] {
        let _ = crate::solversummary::summarize(id, data, &[]);
        let (h, t) = crate::solversummary::windows(head, tail);
        let _ = crate::solversummary::summarize(id, &h, &t);
        let (h, t) = crate::solversummary::windows(data, &[]);
        let _ = crate::solversummary::summarize(id, &h, &t);
    }
}

/// The STEP tessellation through `truck` (slow, catches the kernel's
/// panics itself; the server runs it in a child process with a time limit).
pub fn mesh_step(data: &[u8]) {
    let _ = crate::mesh::read("step", data);
}

/// The IGES reader on its own: `mesh` would spend little time on it.
pub fn mesh_iges(data: &[u8]) {
    let _ = crate::mesh::read("iges", data);
}

/// Simulation result meshes read directly (VTK legacy, VTK XML, CalculiX
/// FRD) – `mesh` reaches them by format id, this target spends all its time
/// there.
pub fn simmesh(data: &[u8]) {
    let _ = crate::simmesh::vtk_legacy(data);
    let _ = crate::simmesh::vtk_xml(data);
    let _ = crate::simmesh::frd(data);
}

/// The text layer of PDF reports (`pdf_oxide`; the server runs it in the
/// `text-extract` child with time and memory limits, the fuzzer in-process).
pub fn pdftext(data: &[u8]) {
    let _ = crate::pdftext::extract(data);
}

/// A target: its name (as in `fuzz/fuzz_targets/<name>.rs`) and entry point.
pub type Target = (&'static str, fn(&[u8]));

/// Creo part container: table of contents, every section inflated and
/// parsed, the unit, the 3D preview tessellated from the B-rep and the
/// components of an assembly.
pub fn creopart(data: &[u8]) {
    if let Ok(toc) = crate::mesh::creo::container::toc(data) {
        for e in toc.iter().take(400) {
            if let Ok(Some(body)) = crate::mesh::creo::container::section(data, &toc, &e.name) {
                let _ = crate::mesh::creo::tagged::parse(&body);
            }
        }
        let _ = crate::mesh::creo::unit_mm(data, &toc);
    }
    let _ = crate::mesh::read("creo-part", data);
    let _ = crate::mesh::creo::asm::components(data);
}

/// Every target by name: the fuzz targets and the corpus test use this list.
pub const TARGETS: &[Target] = &[
    ("stepbom", stepbom),
    ("dxf", dxf),
    ("gerber", gerber),
    ("excellon", excellon),
    ("kicad", kicad),
    ("swpart", swpart),
    ("nxpart", nxpart),
    ("invpart", invpart),
    ("creopart", creopart),
    ("cadrefs", cadrefs),
    ("bomtable", bomtable),
    ("thumbnail", thumbnail),
    ("scdesign", scdesign),
    ("textindex", textindex),
    ("htmltext", htmltext),
    ("mesh", mesh),
    ("mesh_step", mesh_step),
    ("mesh_iges", mesh_iges),
    ("e57", e57),
    ("cadformat", cadformat),
    ("resultscan", resultscan),
    ("simmesh", simmesh),
    ("pdftext", pdftext),
    ("solversummary", solversummary),
];

/// A panic hook that prints the message and nothing else: panics a reader
/// catches itself stay harmless, [`guarded`] decides about the rest.
pub fn quiet_panics() {
    panic::set_hook(Box::new(|info| eprintln!("panic: {info}")));
}

/// Runs `target` and aborts the process if a panic reaches it – the crash
/// libFuzzer records.
pub fn guarded(target: fn(&[u8]), data: &[u8]) {
    if panic::catch_unwind(AssertUnwindSafe(|| target(data))).is_err() {
        std::process::abort();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_target_takes_empty_and_odd_input() {
        for (_, target) in TARGETS {
            for data in [&b""[..], b"\0", b"ISO-10303-21;", &[0xD0, 0xCF, 0x11, 0xE0]] {
                target(data);
            }
        }
    }

    #[test]
    fn target_names_are_unique() {
        let mut names: Vec<&str> = TARGETS.iter().map(|(n, _)| *n).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), TARGETS.len());
    }
}
