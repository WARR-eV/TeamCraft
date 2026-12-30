//! The layers of a board: which layer a file is (from its `.FileFunction`
//! attribute, else from its name) and the stacked view of all Gerber and drill
//! files of a revision.

use super::{Drawing, Layer, Shape, FOREGROUND};

/// The roles from the bottom of the stack to the top.
const STACK: [&str; 13] = [
    "silk-bottom",
    "paste-bottom",
    "mask-bottom",
    "copper-bottom",
    "copper-inner",
    "copper-top",
    "mask-top",
    "paste-top",
    "silk-top",
    "",
    "outline",
    "drill-npth",
    "drill",
];

/// The fixed colour of a role.
pub(crate) fn color(role: &str) -> i32 {
    match role {
        "copper-top" => 0xC8_37_37,
        "copper-bottom" => 0x37_64_C8,
        "copper-inner" => 0xC8_96_28,
        "mask-top" | "mask-bottom" => 0x2E_8B_57,
        "silk-top" | "silk-bottom" => 0x96_50_B4,
        "paste-top" | "paste-bottom" => 0x87_87_87,
        "outline" => 0xB4_82_0A,
        _ => FOREGROUND,
    }
}

/// The role of the fields of a `.FileFunction` attribute; empty when it is
/// none of the layers of the stack.
pub(crate) fn role_of_function(fields: &[String]) -> &'static str {
    let field = |i: usize| fields.get(i).map_or("", String::as_str);
    let side = |top: &'static str, bottom: &'static str| match field(1) {
        "Top" => top,
        "Bot" => bottom,
        _ => "",
    };
    match field(0) {
        "Copper" => match field(2) {
            "Top" => "copper-top",
            "Bot" => "copper-bottom",
            "Inr" => "copper-inner",
            _ => "",
        },
        "Soldermask" => side("mask-top", "mask-bottom"),
        "Legend" => side("silk-top", "silk-bottom"),
        "Paste" => side("paste-top", "paste-bottom"),
        "Profile" => "outline",
        "Plated" => "drill",
        "NonPlated" => "drill-npth",
        _ => "",
    }
}

/// The role a file name suggests, for files without attributes: the common
/// extensions and names of CAD programs, after the rules of the MIT-licensed
/// package `whats-that-gerber`.
pub(crate) fn role_of_name(name: &str) -> &'static str {
    let name = name.to_ascii_lowercase();
    let (_, ext) = name.rsplit_once('.').unwrap_or(("", ""));
    let has = |parts: &[&str]| parts.iter().any(|p| name.contains(p));
    let drill = matches!(ext, "drl" | "xln" | "exc") || has(&["npth", "plated-drill"]);
    if drill {
        return if has(&["npth"]) {
            "drill-npth"
        } else {
            "drill"
        };
    }
    let by_extension = match ext {
        "gtl" | "cmp" => "copper-top",
        "gbl" | "sol" => "copper-bottom",
        "gts" | "stc" => "mask-top",
        "gbs" | "sts" => "mask-bottom",
        "gto" | "plc" => "silk-top",
        "gbo" | "pls" => "silk-bottom",
        "gtp" | "crc" => "paste-top",
        "gbp" | "crs" => "paste-bottom",
        "gko" | "gm1" | "dim" | "gml" => "outline",
        "g1" | "g2" | "g3" | "g4" => "copper-inner",
        _ => "",
    };
    if !by_extension.is_empty() {
        return by_extension;
    }
    let by_name: [(&str, &[&str]); 10] = [
        (
            "copper-top",
            &[
                "f_cu",
                "f.cu",
                "copper_top",
                "top_copper",
                "top copper",
                "toplayer",
            ],
        ),
        (
            "copper-bottom",
            &[
                "b_cu",
                "b.cu",
                "copper_bottom",
                "bottom_copper",
                "bottom copper",
                "bottomlayer",
            ],
        ),
        (
            "mask-top",
            &[
                "f_mask",
                "f.mask",
                "soldermask_top",
                "top_mask",
                "topmask",
                "topsoldermask",
            ],
        ),
        (
            "mask-bottom",
            &[
                "b_mask",
                "b.mask",
                "soldermask_bottom",
                "bottom_mask",
                "bottommask",
                "bottomsoldermask",
            ],
        ),
        (
            "silk-top",
            &["f_silk", "f.silk", "silkscreen_top", "top_silk", "topsilk"],
        ),
        (
            "silk-bottom",
            &[
                "b_silk",
                "b.silk",
                "silkscreen_bottom",
                "bottom_silk",
                "bottomsilk",
            ],
        ),
        (
            "paste-top",
            &[
                "f_paste",
                "f.paste",
                "solderpaste_top",
                "top_paste",
                "toppaste",
                "tcream",
            ],
        ),
        (
            "paste-bottom",
            &[
                "b_paste",
                "b.paste",
                "solderpaste_bottom",
                "bottom_paste",
                "bottompaste",
                "bcream",
            ],
        ),
        ("outline", &["edge_cuts", "edge.cuts", "outline", "profile"]),
        ("copper-inner", &["_cu.", ".cu.", "internalplane"]),
    ];
    by_name
        .iter()
        .find(|(_, parts)| has(parts))
        .map_or("", |&(role, _)| role)
}

/// The box around what the layers draw; with `widths` the line widths count.
pub(crate) fn bounds(layers: &[Layer], widths: bool) -> Option<[f64; 4]> {
    fn grow(b: &mut Option<[f64; 4]>, shape: &Shape, widths: bool) {
        // what erases adds nothing
        if shape.e {
            return;
        }
        let r = if widths {
            shape.w.unwrap_or(0.0) / 2.0
        } else {
            0.0
        };
        for pair in shape.p.chunks_exact(2) {
            if let &[x, y] = pair {
                let [x0, y0, x1, y1] = b.unwrap_or([x - r, y - r, x + r, y + r]);
                *b = Some([x0.min(x - r), y0.min(y - r), x1.max(x + r), y1.max(y + r)]);
            }
        }
        for part in &shape.g {
            grow(b, part, widths);
        }
    }
    let mut b = None;
    for layer in layers {
        for shape in &layer.shapes {
            grow(&mut b, shape, widths);
        }
    }
    b
}

/// Stacks the drawings of the Gerber and drill files of one revision, given
/// with their file names.
pub fn stack(files: Vec<(String, Drawing)>) -> Drawing {
    let mut board = Drawing {
        unit: "mm".to_string(),
        ..Drawing::default()
    };
    let mut outline_whole = true;
    let mut unknown = Vec::new();
    for (name, drawing) in files {
        if drawing.unit != "mm" {
            board.notes.push(format!(
                "{name} is left out: it has no readable unit or positions."
            ));
            board.skipped += drawing.skipped;
            continue;
        }
        board.skipped += drawing.skipped;
        board.holes += drawing.holes;
        board.slots += drawing.slots;
        for mut layer in drawing.layers {
            // a drill file without an attribute only knows that it drills
            let named = role_of_name(&name);
            if layer.role.is_empty() || (layer.role == "drill" && named == "drill-npth") {
                layer.role = named.to_string();
            }
            if layer.role.is_empty() {
                unknown.push(name.clone());
            }
            if layer.role == "outline" && drawing.skipped > 0 {
                outline_whole = false;
            }
            layer.color = color(&layer.role);
            layer.name.clone_from(&name);
            board.layers.push(layer);
        }
    }
    board.layers.sort_by_key(|l| {
        STACK
            .iter()
            .position(|r| *r == l.role)
            .unwrap_or(STACK.len())
    });
    board.bounds = bounds(&board.layers, true);
    let outline: Vec<Layer> = board
        .layers
        .iter()
        .filter(|l| l.role == "outline")
        .cloned()
        .collect();
    let has = |role: &str| board.layers.iter().any(|l| l.role.starts_with(role));
    let copper = board
        .layers
        .iter()
        .filter(|l| l.role.starts_with("copper"))
        .count();
    let mut notes = vec![format!("Copper layers: {copper}")];
    if outline.is_empty() {
        notes.push("No outline layer was found, so no board size is given.".to_string());
    } else if outline_whole {
        board.size_mm = bounds(&outline, false).map(|[x0, y0, x1, y1]| [x1 - x0, y1 - y0]);
    } else {
        notes.push("The outline is not fully read, so no board size is given.".to_string());
    }
    if !has("drill") {
        notes.push("No drill file was found.".to_string());
    }
    if copper == 0 {
        notes.push("No copper layer was found.".to_string());
    }
    if !unknown.is_empty() {
        notes.push(format!("Layer not recognised: {}", unknown.join(", ")));
    }
    board.notes.splice(0..0, notes);
    board
}
