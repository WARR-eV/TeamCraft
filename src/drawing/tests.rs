//! Self-written drawings with known sizes, areas and lengths.

use std::f64::consts::PI;

use super::*;

/// Group code / value pairs as an ASCII DXF section.
fn section(name: &str, body: &[(i32, &str)]) -> String {
    let mut out = format!("0\nSECTION\n2\n{name}\n");
    for (code, value) in body {
        out.push_str(&format!("{code}\n{value}\n"));
    }
    out.push_str("0\nENDSEC\n");
    out
}

/// A drawing in millimetres with these model space entities.
fn millimetres(entities: &[(i32, &str)]) -> String {
    format!(
        "{}{}0\nEOF\n",
        section("HEADER", &[(9, "$INSUNITS"), (70, "4")]),
        section("ENTITIES", entities)
    )
}

fn drawing(text: &str) -> Drawing {
    read("dxf", text.as_bytes()).unwrap()
}

fn near(a: f64, b: f64, within: f64) -> bool {
    (a - b).abs() <= within
}

const LINE_A: [(i32, &str); 6] = [
    (0, "LINE"),
    (8, "0"),
    (10, "0"),
    (20, "0"),
    (11, "10"),
    (21, "0"),
];

#[test]
fn a_plate_with_a_hole_has_size_area_and_cut_length() {
    let text = format!(
        "{}{}{}0\nEOF\n",
        section("HEADER", &[(9, "$INSUNITS"), (70, "4")]),
        section(
            "BLOCKS",
            &[
                (0, "BLOCK"),
                (2, "HOLE"),
                (10, "0"),
                (20, "0"),
                (0, "CIRCLE"),
                (8, "0"),
                (10, "0"),
                (20, "0"),
                (40, "5"),
                (0, "ENDBLK"),
            ]
        ),
        section(
            "ENTITIES",
            &[
                (0, "LWPOLYLINE"),
                (8, "OUTLINE"),
                (90, "4"),
                (70, "1"),
                (10, "0"),
                (20, "0"),
                (10, "100"),
                (20, "0"),
                (10, "100"),
                (20, "50"),
                (10, "0"),
                (20, "50"),
                (0, "INSERT"),
                (8, "HOLES"),
                (2, "hole"),
                (10, "20"),
                (20, "25"),
                (0, "MTEXT"),
                (8, "NOTES"),
                (10, "5"),
                (20, "60"),
                (40, "3.5"),
                (1, "{\\fArial;Plate}\\PThickness %%c2"),
                (0, "LINE"),
                (8, "BEND_LINES"),
                (10, "50"),
                (20, "0"),
                (11, "50"),
                (21, "50"),
            ]
        )
    );
    let found = drawing(&text);
    assert_eq!(found.unit, "mm");
    assert_eq!(found.skipped, 0);
    let [w, h] = found.size_mm.unwrap();
    assert!(near(w, 100.0, 1e-6) && near(h, 50.0, 1e-6), "{w} × {h}");
    let cut = found.cut.unwrap();
    assert_eq!(cut.contours, 2);
    assert!(near(cut.outer_area_mm2.unwrap(), 5000.0, 1e-6));
    assert!(near(cut.length_mm, 300.0 + 10.0 * PI, 1e-6));
    assert!(found.notes.iter().any(|n| n.contains("BEND_LINES")));
    let names: Vec<&str> = found.layers.iter().map(|l| l.name.as_str()).collect();
    // the hole's block is on layer 0: it takes the layer of the insert
    assert_eq!(names, ["OUTLINE", "HOLES", "NOTES", "BEND_LINES"]);
    let texts: Vec<&str> = found
        .layers
        .iter()
        .flat_map(|l| &l.texts)
        .map(|t| t.s.as_str())
        .collect();
    assert_eq!(texts, ["Plate", "Thickness Ø2"]);
}

#[test]
fn bulges_and_arcs_are_exact() {
    // two half circles of radius 5
    let circle = drawing(&millimetres(&[
        (0, "LWPOLYLINE"),
        (70, "1"),
        (10, "0"),
        (20, "0"),
        (42, "1"),
        (10, "10"),
        (20, "0"),
        (42, "1"),
    ]));
    let cut = circle.cut.unwrap();
    assert!(near(cut.length_mm, 10.0 * PI, 1e-9));
    assert!(near(cut.outer_area_mm2.unwrap(), 25.0 * PI, 1e-9));

    // a slot: two lines of 20 and two half circles of radius 5
    let slot = drawing(&millimetres(&[
        (0, "LINE"),
        (10, "0"),
        (20, "0"),
        (11, "20"),
        (21, "0"),
        (0, "ARC"),
        (10, "20"),
        (20, "5"),
        (40, "5"),
        (50, "270"),
        (51, "90"),
        (0, "LINE"),
        (10, "20"),
        (20, "10"),
        (11, "0"),
        (21, "10"),
        (0, "ARC"),
        (10, "0"),
        (20, "5"),
        (40, "5"),
        (50, "90"),
        (51, "270"),
    ]));
    let [w, h] = slot.size_mm.unwrap();
    assert!(near(w, 30.0, 1e-4) && near(h, 10.0, 1e-4), "{w} × {h}");
    let cut = slot.cut.unwrap();
    assert_eq!(cut.contours, 1);
    assert!(near(cut.length_mm, 40.0 + 10.0 * PI, 1e-9));
    assert!(near(cut.outer_area_mm2.unwrap(), 200.0 + 25.0 * PI, 1e-9));
}

#[test]
fn ellipses_and_splines() {
    let ellipse = drawing(&millimetres(&[
        (0, "ELLIPSE"),
        (10, "0"),
        (20, "0"),
        (11, "10"),
        (21, "0"),
        (40, "0.5"),
    ]));
    let cut = ellipse.cut.unwrap();
    assert!(near(cut.outer_area_mm2.unwrap(), 50.0 * PI, 1e-9));
    // the perimeter of the ellipse with half axes 10 and 5
    assert!(near(cut.length_mm, 48.4422, 0.01), "{}", cut.length_mm);

    // a cubic with its control points on a line of 30
    let mut spline = vec![(0, "SPLINE"), (71, "3")];
    spline.extend([(40, "0"); 4]);
    spline.extend([(40, "1"); 4]);
    for x in ["0", "10", "20", "30"] {
        spline.extend([(10, x), (20, "0")]);
    }
    let found = drawing(&millimetres(&spline));
    let [w, h] = found.size_mm.unwrap();
    assert!(near(w, 30.0, 1e-6) && near(h, 0.0, 1e-6), "{w} × {h}");
    assert_eq!(found.cut, None, "an open line has no cut");
}

#[test]
fn units_convert_and_without_one_nothing_is_measured() {
    let mut square = Vec::new();
    for [x1, y1, x2, y2] in [
        ["0", "0", "1", "0"],
        ["1", "0", "1", "1"],
        ["1", "1", "0", "1"],
        ["0", "1", "0", "0"],
    ] {
        square.extend([(0, "LINE"), (10, x1), (20, y1), (11, x2), (21, y2)]);
    }
    let inches = format!(
        "{}{}0\nEOF\n",
        section("HEADER", &[(9, "$INSUNITS"), (70, "1")]),
        section("ENTITIES", &square)
    );
    let found = drawing(&inches);
    assert_eq!(found.unit, "inch");
    let cut = found.cut.unwrap();
    assert!(near(cut.length_mm, 101.6, 1e-9));
    assert!(near(cut.outer_area_mm2.unwrap(), 645.16, 1e-9));

    let none = drawing(&format!("{}0\nEOF\n", section("ENTITIES", &square)));
    assert_eq!(none.unit, "");
    assert_eq!(none.size_mm, None);
    assert_eq!(none.cut, None);
    assert!(none.notes.iter().any(|n| n.contains("$INSUNITS")));
}

#[test]
fn doubtful_drawings_give_no_numbers() {
    // something that is not shown
    let mut entities = LINE_A.to_vec();
    entities.push((0, "3DSOLID"));
    let found = drawing(&millimetres(&entities));
    assert_eq!(found.skipped, 1);
    assert_eq!(found.size_mm, None);

    // contours that cross
    let mut bow = Vec::new();
    for [x1, y1, x2, y2] in [
        ["0", "0", "10", "10"],
        ["10", "10", "10", "0"],
        ["10", "0", "0", "10"],
        ["0", "10", "0", "0"],
    ] {
        bow.extend([(0, "LINE"), (10, x1), (20, y1), (11, x2), (21, y2)]);
    }
    let found = drawing(&millimetres(&bow));
    assert!(found.size_mm.is_some());
    assert_eq!(found.cut, None);
    assert!(found.notes.iter().any(|n| n.contains("cross")));

    // the same line twice
    let mut twice = LINE_A.to_vec();
    twice.extend(LINE_A);
    assert_eq!(drawing(&millimetres(&twice)).cut, None);
}

#[test]
fn layers_colours_and_mirrored_entities() {
    let text = format!(
        "{}{}0\nEOF\n",
        section(
            "TABLES",
            &[
                (0, "LAYER"),
                (2, "Red"),
                (70, "0"),
                (62, "1"),
                (0, "LAYER"),
                (2, "Frozen"),
                (70, "1"),
                (62, "7"),
            ]
        ),
        section(
            "ENTITIES",
            &[
                (0, "CIRCLE"),
                (8, "Red"),
                (10, "10"),
                (20, "0"),
                (40, "1"),
                (230, "-1"),
                (0, "LINE"),
                (8, "Frozen"),
                (10, "0"),
                (20, "0"),
                (11, "1"),
                (21, "1"),
            ]
        )
    );
    let found = drawing(&text);
    let [red, frozen] = found.layers.as_slice() else {
        panic!("{:?}", found.layers);
    };
    assert_eq!(red.color, 0x00FF_0000);
    assert!(red.visible);
    assert!(!frozen.visible);
    assert_eq!(frozen.color, FOREGROUND);
    let first_x = red.shapes.first().and_then(|s| s.p.first()).copied();
    assert_eq!(first_x, Some(-11.0), "mirrored by the extrusion (0, 0, -1)");
}

#[test]
fn a_hatch_is_drawn_as_its_outline() {
    let found = drawing(&millimetres(&[
        (0, "HATCH"),
        (91, "1"),
        (92, "2"),
        (72, "0"),
        (73, "1"),
        (93, "3"),
        (10, "0"),
        (20, "0"),
        (10, "4"),
        (20, "0"),
        (10, "0"),
        (20, "3"),
        (97, "0"),
    ]));
    assert_eq!(found.skipped, 0);
    let points = found.layers.first().and_then(|l| l.shapes.first()).unwrap();
    assert_eq!(points.p.len(), 12);
    assert_eq!(found.cut, None);
}

fn binary(short: bool) -> Vec<u8> {
    enum V {
        S(&'static str),
        F(f64),
        I(i16),
    }
    let mut out = b"AutoCAD Binary DXF\r\n\x1a\x00".to_vec();
    for (code, value) in [
        (0u16, V::S("SECTION")),
        (2, V::S("HEADER")),
        (9, V::S("$INSUNITS")),
        (70, V::I(4)),
        (0, V::S("ENDSEC")),
        (0, V::S("SECTION")),
        (2, V::S("ENTITIES")),
        (0, V::S("LINE")),
        (10, V::F(0.0)),
        (20, V::F(0.0)),
        (11, V::F(3.0)),
        (21, V::F(4.0)),
        (0, V::S("ENDSEC")),
        (0, V::S("EOF")),
    ] {
        if short {
            out.push(u8::try_from(code).unwrap());
        } else {
            out.extend(code.to_le_bytes());
        }
        match value {
            V::S(s) => {
                out.extend(s.as_bytes());
                out.push(0);
            }
            V::F(f) => out.extend(f.to_le_bytes()),
            V::I(i) => out.extend(i.to_le_bytes()),
        }
    }
    out
}

#[test]
fn binary_files_with_one_and_two_byte_codes() {
    for short in [false, true] {
        let found = read("dxf", &binary(short)).unwrap();
        assert_eq!(found.unit, "mm", "{short}");
        assert_eq!(found.size_mm, Some([3.0, 4.0]), "{short}");
    }
}

#[test]
fn what_is_no_drawing_is_refused() {
    for data in [
        &b""[..],
        b"hello",
        b"0\nEOF\n",
        b"AutoCAD Binary DXF\r\n\x1a\x00",
        b"0\nSECTION\n2\nENTITIES\n0\nENDSEC\n0\nEOF\n",
    ] {
        assert!(read("dxf", data).is_err(), "{data:?}");
    }
    assert!(read("step", b"0\nEOF\n").is_err());
}

#[test]
fn a_block_that_inserts_itself_ends() {
    let text = format!(
        "{}{}0\nEOF\n",
        section(
            "BLOCKS",
            &[
                (0, "BLOCK"),
                (2, "A"),
                (0, "LINE"),
                (10, "0"),
                (20, "0"),
                (11, "1"),
                (21, "0"),
                (0, "INSERT"),
                (2, "A"),
                (10, "1"),
                (0, "ENDBLK"),
            ]
        ),
        section("ENTITIES", &[(0, "INSERT"), (2, "A")])
    );
    assert_eq!(drawing(&text).skipped, 1);
}

#[test]
fn the_thumbnail_and_the_cache_name() {
    let image = png(&drawing(&millimetres(&LINE_A)), 64).unwrap();
    assert!(image.starts_with(b"\x89PNG"));
    let sha = "a".repeat(64);
    assert_eq!(
        crate::preview::cache_entry(&format!("{sha}.2d.v{VERSION}.json")),
        crate::preview::CacheEntry::Current(&sha)
    );
    assert_eq!(
        crate::preview::cache_entry(&format!("{sha}.2d.v0.err")),
        crate::preview::CacheEntry::Stale
    );
}

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/drawing")
            .join(name),
    )
    .unwrap()
}

/// A rounded L-shaped outline with a column of 14 holes, in inches, drawn by
/// a nested block reference with an array (see the fixtures' README).
#[test]
fn a_file_with_an_array_of_holes() {
    let found = read("dxf", &fixture("dxf/arrayed-holes.dxf")).unwrap();
    assert_eq!(found.unit, "inch");
    assert_eq!(found.skipped, 0);
    let [w, h] = found.size_mm.unwrap();
    assert!(near(w, 47.05, 1e-3) && near(h, 184.15, 1e-3), "{w} × {h}");
    let cut = found.cut.unwrap();
    assert_eq!(cut.contours, 15);
    assert!(near(cut.length_mm, 744.6827, 1e-3), "{}", cut.length_mm);
    assert!(near(cut.outer_area_mm2.unwrap(), 5082.2973, 1e-3));
}

#[test]
fn binary_files_of_two_releases() {
    for name in ["dxf/bin_dxf_r12.dxf", "dxf/bin_dxf_r14.dxf"] {
        let found = read("dxf", &fixture(name)).unwrap();
        let shapes: usize = found.layers.iter().map(|l| l.shapes.len()).sum();
        assert_eq!(shapes, 3, "{name}");
        assert_eq!(found.skipped, 0, "{name}");
    }
}

#[test]
fn embedded_objects_leaders_and_triangles() {
    let text = "0\nSECTION\n2\nENTITIES\n\
        0\nMTEXT\n10\n0\n20\n0\n40\n2\n1\nnote\n101\nEmbedded Object\n1\nother\n40\n99\n\
        0\nSOLID\n10\n0\n20\n0\n11\n10\n21\n0\n12\n0\n22\n10\n\
        0\nLEADER\n72\n0\n76\n2\n10\n0\n20\n0\n10\n5\n20\n5\n\
        0\nENDSEC\n0\nEOF\n";
    let found = read("dxf", text.as_bytes()).unwrap();
    assert_eq!(found.skipped, 0);
    assert!(found.cut.is_none(), "a leader annotates, it is not cut");
    let layer = found.layers.first().unwrap();
    assert_eq!(layer.shapes.len(), 2);
    let texts: Vec<_> = layer.texts.iter().map(|t| (t.s.as_str(), t.h)).collect();
    assert_eq!(texts, [("note", 2.0)]);
}

fn board_file(name: &str) -> Vec<u8> {
    fixture(&format!("kicad-board/{name}"))
}

fn layer_of(found: &Drawing) -> &Layer {
    found.layers.first().unwrap()
}

/// The Gerber files KiCad wrote of the board in the fixtures.
#[test]
fn layers_of_a_kicad_board() {
    for (name, role) in [
        ("board-F_Cu.gtl", "copper-top"),
        ("board-B_Cu.gbl", "copper-bottom"),
        ("board-F_Mask.gts", "mask-top"),
        ("board-B_Mask.gbs", "mask-bottom"),
        ("board-F_Paste.gtp", "paste-top"),
        ("board-F_Silkscreen.gto", "silk-top"),
        ("board-Edge_Cuts.gm1", "outline"),
    ] {
        let found = read("gerber", &board_file(name)).unwrap();
        assert_eq!(found.skipped, 0, "{name}");
        assert_eq!(found.unit, "mm", "{name}");
        assert_eq!(layer_of(&found).role, role, "{name}");
        assert!(found.size_mm.is_some(), "{name}");
        assert!(crate::drawing::png(&found, 64).is_some(), "{name}");
    }
    // the centre line of the outline, not the edge of its 0.1 mm line
    let outline = read("gerber", &board_file("board-Edge_Cuts.gm1")).unwrap();
    let [w, h] = outline.size_mm.unwrap();
    assert!(near(w, 40.0, 1e-6) && near(h, 30.0, 1e-6), "{w} × {h}");
}

#[test]
fn flashes_macros_and_arcs_of_a_copper_layer() {
    let found = read("gerber", &board_file("board-F_Cu.gtl")).unwrap();
    let shapes = &layer_of(&found).shapes;
    // 4 round pads, the oval one, a turned rectangle, a rounded rectangle of
    // 9 primitives, a turned oval of 3, and 3 tracks
    assert_eq!(shapes.len(), 4 + 1 + 1 + 9 + 3 + 3);
    let pad = shapes.first().unwrap();
    assert_eq!(
        (pad.p.as_slice(), pad.w),
        ([110.0, -110.0].as_slice(), Some(1.8))
    );
    // the arc track: a quarter circle of 3 mm around (118, -118)
    let arc = shapes.last().unwrap();
    assert_eq!(arc.w, Some(0.25));
    assert_eq!(arc.p.get(..2).unwrap(), [121.0, -118.0]);
    assert_eq!(arc.p.get(arc.p.len() - 2..).unwrap(), [118.0, -115.0]);
    for point in arc.p.chunks_exact(2) {
        let [x, y] = [point[0], point[1]];
        assert!(near((x - 118.0).hypot(y + 118.0), 3.0, 1e-6));
        assert!(x >= 118.0 - 1e-6 && y >= -118.0 - 1e-6);
    }
}

#[test]
fn drill_files_of_a_kicad_board() {
    let plated = read("excellon", &board_file("board-PTH.drl")).unwrap();
    assert_eq!((plated.holes, plated.slots, plated.skipped), (4, 1, 0));
    assert_eq!(layer_of(&plated).role, "drill");
    let unplated = read("excellon", &board_file("board-NPTH.drl")).unwrap();
    assert_eq!(
        (unplated.holes, unplated.slots, unplated.skipped),
        (2, 0, 0)
    );
    assert_eq!(layer_of(&unplated).role, "drill-npth");
    assert!(unplated
        .notes
        .iter()
        .any(|n| n == "Drill sizes: 3.200 mm (2×)"));
    // the same holes in inches without decimal points
    for name in ["board-PTH-inch.drl", "board-PTH-inch-route.drl"] {
        let inch = read("excellon", &board_file(name)).unwrap();
        assert_eq!((inch.holes, inch.slots, inch.skipped), (4, 1, 0), "{name}");
        let hole = layer_of(&inch).shapes.first().unwrap();
        assert!(near(hole.p[0], 110.0, 0.003) && near(hole.p[1], -110.0, 0.003));
        assert!(near(hole.w.unwrap(), 1.0, 0.002), "{name}");
    }
}

#[test]
fn the_board_stacks_its_layers() {
    let files = [
        ("gerber", "board-F_Cu.gtl"),
        ("gerber", "board-Edge_Cuts.gm1"),
        ("gerber", "board-B_Cu.gbl"),
        ("excellon", "board-PTH.drl"),
        ("excellon", "board-NPTH.drl"),
    ];
    let board = crate::drawing::stack(
        files
            .map(|(format, name)| (name.to_string(), read(format, &board_file(name)).unwrap()))
            .to_vec(),
    );
    let roles: Vec<&str> = board.layers.iter().map(|l| l.role.as_str()).collect();
    assert_eq!(
        roles,
        [
            "copper-bottom",
            "copper-top",
            "outline",
            "drill-npth",
            "drill"
        ]
    );
    let [w, h] = board.size_mm.unwrap();
    assert!(near(w, 40.0, 1e-6) && near(h, 30.0, 1e-6), "{w} × {h}");
    assert_eq!((board.holes, board.slots, board.skipped), (6, 1, 0));
    assert_eq!(board.notes, ["Copper layers: 2"]);
}

/// Files without attributes get their layer from the name.
#[test]
fn layers_by_file_name() {
    let square = b"%FSLAX26Y26*%%MOMM*%%ADD10C,0.1*%D10*X0Y0D02*G01*X10000000Y0D01*\
        X10000000Y5000000D01*X0Y5000000D01*X0Y0D01*M02*";
    let files: Vec<(String, Drawing)> = ["x.GTL", "x.gbs", "x-B_SilkS.gbr", "x.gko", "odd.gbr"]
        .map(|name| (name.to_string(), read("gerber", square).unwrap()))
        .to_vec();
    let board = crate::drawing::stack(files);
    let roles: Vec<&str> = board.layers.iter().map(|l| l.role.as_str()).collect();
    assert_eq!(
        roles,
        ["silk-bottom", "mask-bottom", "copper-top", "", "outline"]
    );
    let [w, h] = board.size_mm.unwrap();
    assert!(near(w, 10.0, 1e-9) && near(h, 5.0, 1e-9));
    assert!(board.notes.iter().any(|n| n == "No drill file was found."));
    assert!(board
        .notes
        .iter()
        .any(|n| n == "Layer not recognised: odd.gbr"));
}

#[test]
fn regions_polarity_repeats_and_holed_apertures() {
    let text = b"%FSLAX26Y26*%%MOIN*%\
        %AMDONUT*1,1,$1,0,0*1,0,$1x0.5,0,0*%\
        %ADD10DONUT,0.1*%%ADD11C,0.05X0.02*%%ADD12P,0.1X4*%%ADD13O,0.2X0.1*%\
        G36*X0Y0D02*G01*X1000000D01*Y1000000D01*X0D01*Y0D01*G37*\
        %LPC*%D10*X500000Y500000D03*%LPD*%\
        %SRX3Y2I2.0J3.0*%D11*X0Y0D03*D12*X100000D03*D13*Y200000D03*%SR*%M02*";
    let found = read("gerber", text).unwrap();
    assert_eq!((found.skipped, found.unit.as_str()), (0, "mm"));
    let shapes = &layer_of(&found).shapes;
    assert_eq!(shapes.len(), 2 + 3 * 6);
    let region = shapes.first().unwrap();
    assert!(region.f && !region.e && region.p.len() == 10);
    // the macro with exposure off is composed on its own and erases here
    let donut = shapes.get(1).unwrap();
    assert!(donut.e && donut.g.len() == 2 && donut.g[1].e && !donut.g[0].e);
    assert!(near(donut.g[0].w.unwrap(), 2.54, 1e-9));
    // the repeats: along y first, 3 inches apart, then along x, 2 inches
    let at = |i: usize| (shapes[i].p[0], shapes[i].p[1]);
    let (x0, y0) = at(2);
    assert!(near(at(5).0, x0, 1e-9) && near(at(5).1, y0 + 76.2, 1e-9));
    assert!(near(at(8).0, x0 + 50.8, 1e-9) && near(at(8).1, y0, 1e-9));
}

#[test]
fn gerber_that_is_not_certain() {
    // no coordinate format, incremental coordinates, a negative image
    for text in [
        &b"%MOMM*%X0Y0D02*M02*"[..],
        b"%FSLIX26Y26*%%MOMM*%M02*",
        b"%FSLAX26Y26*%%MOMM*%%IPNEG*%M02*",
        b"just text",
    ] {
        assert!(read("gerber", text).is_err());
    }
    // no unit: drawn, but no size
    let found = read("gerber", b"%FSLAX26Y26*%%ADD10C,1*%D10*X1000000Y0D03*M02*").unwrap();
    assert_eq!((found.unit.as_str(), found.size_mm), ("", None));
    // an arc without a quadrant mode, a line of a turned rectangle and a block
    // aperture are counted
    let text = b"%FSLAX26Y26*%%MOMM*%%ADD10C,1*%%ADD11R,1X2*%D10*X0Y0D02*\
        G02*X1000000Y1000000I1000000J0D01*G01*%LR45*%D11*X0D01*%LR0*%\
        %ABD20*%D10*X0Y0D03*%AB*%D20*X0Y0D03*M02*";
    let found = read("gerber", text).unwrap();
    assert_eq!((found.skipped, found.size_mm), (3, None));
}

#[test]
fn single_quadrant_arcs() {
    // a circle of radius 5 around (5, 5) in four operations; the offsets have
    // no sign, and start and end in one place are a dot, not a circle
    let text = b"%FSLAX26Y26*%%MOMM*%%ADD10C,0.1*%D10*G74*G03*X10000000Y5000000D02*\
        X5000000Y10000000I5000000J0D01*X0Y5000000I0J5000000D01*\
        X5000000Y0I5000000J0D01*X10000000Y5000000I0J5000000D01*\
        X10000000Y5000000I5000000J0D01*M02*";
    let found = read("gerber", text).unwrap();
    assert_eq!(found.skipped, 0);
    let shapes = &layer_of(&found).shapes;
    assert_eq!(shapes.len(), 5);
    for shape in shapes.iter().take(4) {
        assert!(shape.p.len() > 8);
        for p in shape.p.chunks_exact(2) {
            assert!(near((p[0] - 5.0).hypot(p[1] - 5.0), 5.0, 1e-9), "{p:?}");
        }
    }
    assert_eq!(shapes[4].p, [10.0, 5.0, 10.0, 5.0]);
    let size = found.size_mm.unwrap();
    assert!(
        near(size[0], 10.1, 1e-9) && near(size[1], 10.1, 1e-9),
        "{size:?}"
    );
}

#[test]
fn drill_files_without_a_stated_format() {
    let found = read("excellon", b"M48\nMETRIC\nT1C0.8\n%\nT1\nX1000Y2000\nM30\n").unwrap();
    assert_eq!((found.holes, found.size_mm), (0, None));
    assert_eq!(found.unit, "");
    assert!(layer_of(&found).shapes.is_empty());
    assert!(found
        .notes
        .iter()
        .any(|n| n.starts_with("Positions are not shown")));
    assert!(found.notes.iter().any(|n| n == "Drill sizes: 0.800 mm"));
    // with a template and the zeros named, the same numbers have a meaning
    let found = read(
        "excellon",
        b"M48\nMETRIC,TZ,000.000\nT1C0.8\n%\nT1\nX1000Y2000\nX11000Y2000\nM30\n",
    )
    .unwrap();
    assert_eq!(found.holes, 2);
    let [w, h] = found.size_mm.unwrap();
    assert!(near(w, 10.8, 1e-9) && near(h, 0.8, 1e-9), "{w} × {h}");
    // leading zeros kept, trailing ones left out: 001 is 1 mm
    let found = read(
        "excellon",
        b"M48\nMETRIC,LZ,000.000\nT1C0.8\n%\nT1\nX001Y002\nM30\n",
    )
    .unwrap();
    assert_eq!(layer_of(&found).shapes[0].p, [1.0, 2.0]);
}

/// Half circle routed with a radius, and what is only counted.
#[test]
fn routed_arcs_and_repeats() {
    let text = b"M48\nMETRIC\nT01C1.0\n%\nT01\nG00X0.0Y0.0\nM15\nG03X10.0Y0.0A5.0\nM16\n\
        G05\nR3X1.0\nM30\n";
    let found = read("excellon", text).unwrap();
    assert_eq!((found.slots, found.skipped, found.size_mm), (1, 1, None));
    let path = &layer_of(&found).shapes[0].p;
    // counter-clockwise from the left end runs below
    assert!(path.chunks_exact(2).all(|p| p[1] <= 1e-9));
    assert!(path.chunks_exact(2).any(|p| near(p[1], -5.0, 1e-9)));
}
