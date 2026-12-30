//! 2D previews of drawings (DXF) and board files (Gerber, Excellon): a small
//! layered model – layers with name, role, colour and visibility, stroked and
//! filled paths and texts – that the isolated preview
//! child writes as JSON, `shared/js/drawing.js` draws and [`png`] turns into
//! the thumbnail. Sources and limits of the readers:
//! `docs/src/research/dxf-preview.md` and `gerber-preview.md`.
//!
//! The numbers (overall size, contour area, cut length) are only given when
//! they are certain: the drawing states its unit, nothing was skipped and
//! the contours close without ambiguity (`cut.rs`).
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::unreachable
)]

use anyhow::Result;
use serde::{Deserialize, Serialize};

mod aci;
mod aperture;
mod board;
mod cut;
mod dxf;
mod excellon;
mod gerber;
mod png;
mod tags;

pub use board::stack;
pub use png::png;

/// Bump to invalidate every cached drawing preview.
pub const VERSION: u32 = 1;

/// The largest drawing file that is opened.
pub const MAX_BYTES: u64 = 64 * 1024 * 1024;

/// Points of all polylines of a drawing.
pub(crate) const MAX_POINTS: usize = 2_000_000;

/// Colour `-1`: the foreground of the page (AutoCAD colour 7, black or white).
pub const FOREGROUND: i32 = -1;

/// A drawing as it is shown. Coordinates are millimetres when `unit` is not
/// empty, else the units of the file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Drawing {
    /// Unit of the file (`mm`, `inch`, …); empty when the file states none.
    pub unit: String,
    /// `[min x, min y, max x, max y]` of the lines of all layers.
    pub bounds: Option<[f64; 4]>,
    /// Width and height in millimetres of the lines on the visible layers.
    pub size_mm: Option<[f64; 2]>,
    /// Closed contours of a cut part.
    pub cut: Option<Cut>,
    pub layers: Vec<Layer>,
    /// Entities that are not shown.
    pub skipped: u32,
    /// Drilled holes of drill files.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub holes: u32,
    /// Drilled and routed slots of drill files.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub slots: u32,
    pub notes: Vec<String>,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// What a laser or waterjet cut of the drawing needs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cut {
    /// Area inside the outer contour (holes not taken off); `None` when the
    /// contours do not all lie inside one outer contour.
    pub outer_area_mm2: Option<f64>,
    /// Sum of the lengths of all contours.
    pub length_mm: f64,
    pub contours: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub name: String,
    /// `0xRRGGBB` or [`FOREGROUND`].
    pub color: i32,
    /// `false`: off or frozen in the file.
    pub visible: bool,
    /// Layer of a board (`copper-top`, `outline`, `drill`, …); else empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub role: String,
    pub shapes: Vec<Shape>,
    pub texts: Vec<Text>,
}

/// One polyline; a single point is drawn as a dot. Shapes are painted in
/// order.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Shape {
    /// `x, y, x, y, …`
    pub p: Vec<f64>,
    /// Colour of its own instead of the layer's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub c: Option<i32>,
    /// Width of the line in drawing units, with round ends; without it a
    /// hairline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub w: Option<f64>,
    /// The path is closed and filled.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub f: bool,
    /// Erases what the layer (or the enclosing object) had there.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub e: bool,
    /// An object composed on its own of these parts; `p` is then empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub g: Vec<Shape>,
}

impl Shape {
    pub(crate) fn points(&self) -> usize {
        self.p.len() / 2 + self.g.iter().map(Shape::points).sum::<usize>()
    }

    /// Moves every point; line widths are multiplied by `factor`.
    pub(crate) fn apply(&mut self, place: &impl Fn([f64; 2]) -> [f64; 2], factor: f64) {
        for pair in self.p.chunks_exact_mut(2) {
            if let [x, y] = pair {
                [*x, *y] = place([*x, *y]);
            }
        }
        self.w = self.w.map(|w| w * factor);
        for part in &mut self.g {
            part.apply(place, factor);
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Text {
    pub x: f64,
    pub y: f64,
    /// Height of capital letters.
    pub h: f64,
    /// Rotation in degrees, counter-clockwise.
    pub a: f64,
    /// 0 left, 1 centre, 2 right.
    pub ax: u8,
    /// 0 baseline, 1 bottom, 2 middle, 3 top.
    pub ay: u8,
    pub s: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub c: Option<i32>,
}

/// Reads a drawing of the `cadformat` id `format`.
pub fn read(format: &str, data: &[u8]) -> Result<Drawing> {
    match format {
        "dxf" => dxf::read(data),
        "gerber" => gerber::read(data),
        "excellon" => excellon::read(data),
        other => anyhow::bail!("no 2D preview for the format '{other}'"),
    }
}

/// Whether files of a format have a 2D preview.
pub fn supports(format_id: &str) -> bool {
    matches!(format_id, "dxf" | "gerber" | "excellon")
}

#[cfg(test)]
mod tests;
