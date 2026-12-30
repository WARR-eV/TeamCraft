//! KiCad boards (`.kicad_pcb`): the substrate as a solid from the outline on
//! `Edge.Cuts`, with cut-outs and drilled pad holes, and where the 3D models
//! of the footprints go (`services::assemblies` puts them there).
//!
//! What is read, and how it was compared with KiCad's own STEP export:
//! docs/src/research/kicad-board-preview.md.
//!
//! Board coordinates are millimetres with Y up (the file has Y down), the
//! bottom of the board at Z = 0.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Read as _;

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};

use super::earcut::earcut;
use super::sexpr::{self, Node};
use super::*;

/// Largest board file that is read.
pub const MAX_BOARD_BYTES: usize = 64 * 1024 * 1024;
/// KiCad places models this far (mm) off the board faces.
const MODEL_LIFT: f64 = 0.05;
/// Outline pieces whose ends are this close (mm) are joined.
const JOIN: f64 = 0.01;
const MAX_OUTLINE_POINTS: usize = 20_000;
const MAX_LOOPS: usize = 2_000;
const MAX_DRILLS: usize = 20_000;
/// Points of all drilled holes together; holes get coarser, then are left out.
const MAX_DRILL_POINTS: usize = 30_000;
const MAX_MODELS: usize = 50_000;
const COLOR: [u8; 4] = [40, 110, 70, 255];

type Point = [f64; 2];
type Vector = [f64; 3];

/// One 3D model of a footprint. A point `p` of the model file (millimetres)
/// lands at `p · rows + translation`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Model {
    /// The file name of the model path, without folders and variables.
    pub name: String,
    pub rows: [Vector; 3],
    pub translation: Vector,
}

/// A board as the preview shows it.
#[derive(Clone, Debug, Default)]
pub struct Board {
    /// The substrate; empty when no outline could be closed.
    pub mesh: Mesh,
    pub models: Vec<Model>,
    /// What is not shown, and why.
    pub notes: Vec<String>,
}

/// Where the 3D models of a board go, without its solid.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Placements {
    pub models: Vec<Model>,
    /// What is not shown, and why.
    pub notes: Vec<String>,
}

/// The model placements and notes of a board file.
pub fn placements(path: &std::path::Path) -> Result<Placements> {
    let mut data = Vec::new();
    std::fs::File::open(path)?
        .take(MAX_BOARD_BYTES as u64 + 1)
        .read_to_end(&mut data)?;
    let board = board(&data)?;
    Ok(Placements {
        models: board.models,
        notes: board.notes,
    })
}

/// The file name of a footprint's `model` entry, without folders and
/// variables; `None` for a hidden one.
fn model_name<'a>(model: &'a Node<'_>) -> Option<&'a str> {
    let hidden = model.items().iter().any(|n| n.atom() == Some("hide"))
        || model.list("hide").and_then(|h| h.at(1)) == Some("yes");
    let name = model.at(1)?.rsplit(['/', '\\', ':']).next()?.trim();
    (!hidden && !name.is_empty()).then_some(name)
}

/// The files of the 3D models a board names, each once.
pub fn model_names(data: &[u8]) -> Vec<String> {
    let Ok(root) = sexpr::parse(data) else {
        return Vec::new();
    };
    let names: BTreeSet<&str> = root
        .items()
        .iter()
        .filter(|n| matches!(n.head(), Some("footprint" | "module")))
        .flat_map(|f| f.lists("model"))
        .filter_map(model_name)
        .collect();
    names.into_iter().map(str::to_string).collect()
}

/// The substrate of the board alone.
pub fn read(data: &[u8]) -> Result<Mesh> {
    let board = board(data)?;
    if board.mesh.positions.is_empty() {
        bail!("The board outline on Edge.Cuts cannot be closed – there is no board to show.");
    }
    Ok(board.mesh)
}

/// Where a footprint is: its position in file coordinates and its angle
/// (degrees, counter-clockwise as seen on screen).
#[derive(Clone, Copy)]
struct Frame {
    x: f64,
    y: f64,
    cos: f64,
    sin: f64,
}

impl Frame {
    fn new(x: f64, y: f64, degrees: f64) -> Frame {
        let (sin, cos) = degrees.to_radians().sin_cos();
        Frame { x, y, cos, sin }
    }

    /// A local point of the file as a board point (Y up).
    fn place(&self, [x, y]: Point) -> Point {
        [
            self.x + x * self.cos + y * self.sin,
            -(self.y - x * self.sin + y * self.cos),
        ]
    }
}

struct Drill {
    at: Point,
    /// Size along the pad's axes (equal for a round hole).
    size: Point,
    degrees: f64,
}

#[derive(Default)]
struct Reader {
    open: Vec<Vec<Point>>,
    loops: Vec<Vec<Point>>,
    points: usize,
    drills: Vec<Drill>,
    models: Vec<Model>,
    notes: BTreeMap<&'static str, usize>,
    thickness: f64,
}

/// Reads a board.
pub fn board(data: &[u8]) -> Result<Board> {
    if data.len() > MAX_BOARD_BYTES {
        bail!("The board file is too large for a 3D preview.");
    }
    let root = sexpr::parse(data)?;
    if root.head() != Some("kicad_pcb") {
        bail!("This is no KiCad board.");
    }
    let thickness = root
        .list("general")
        .and_then(|g| g.list("thickness"))
        .and_then(|t| t.number(1))
        .filter(|t| *t > 0.0 && *t <= 100.0)
        .unwrap_or(1.6);
    let mut reader = Reader {
        thickness,
        ..Reader::default()
    };
    let identity = Frame::new(0.0, 0.0, 0.0);
    for item in root.items() {
        match item.head() {
            Some("footprint" | "module") => reader.footprint(item)?,
            Some(head) => {
                if let Some(shape) = head.strip_prefix("gr_").or(match head {
                    "bezier" => Some(head),
                    _ => None,
                }) {
                    reader.edge(item, shape, identity)?;
                }
            }
            None => {}
        }
    }
    reader.finish()
}

fn xy(node: Option<&Node<'_>>) -> Option<Point> {
    let node = node?;
    Some([node.number(1)?, node.number(2)?])
}

fn xyz(node: Option<&Node<'_>>, default: f64) -> Vector {
    let xyz = node.and_then(|n| n.list("xyz"));
    [1, 2, 3].map(|at| xyz.and_then(|n| n.number(at)).unwrap_or(default))
}

fn distance([ax, ay]: Point, [bx, by]: Point) -> f64 {
    (ax - bx).hypot(ay - by)
}

/// The points of the arc from `a` through `m` to `b`; a straight line when
/// the three are in one.
fn arc(a: Point, m: Point, b: Point) -> Vec<Point> {
    let (bx, by) = (m[0] - a[0], m[1] - a[1]);
    let (cx, cy) = (b[0] - a[0], b[1] - a[1]);
    let d = 2.0 * (bx * cy - by * cx);
    let (centre, full) = if distance(a, b) < 1e-9 {
        // start and end in one place: `mid` is opposite, a whole circle
        ([(a[0] + m[0]) / 2.0, (a[1] + m[1]) / 2.0], true)
    } else if d.abs() < 1e-9 {
        return vec![a, m, b];
    } else {
        let (b2, c2) = (bx * bx + by * by, cx * cx + cy * cy);
        let centre = [
            a[0] + (cy * b2 - by * c2) / d,
            a[1] + (bx * c2 - cx * b2) / d,
        ];
        (centre, false)
    };
    let angle = |p: Point| (p[1] - centre[1]).atan2(p[0] - centre[0]);
    let radius = distance(a, centre);
    let start = angle(a);
    let turn = |to: f64| (to - start).rem_euclid(std::f64::consts::TAU);
    let sweep = if full {
        std::f64::consts::TAU
    } else {
        let (mid, end) = (turn(angle(m)), turn(angle(b)));
        if mid <= end {
            end
        } else {
            end - std::f64::consts::TAU
        }
    };
    let steps = ((sweep.abs() / (std::f64::consts::PI / 32.0)).ceil() as usize).clamp(2, 64);
    let mut out: Vec<Point> = (0..=steps)
        .map(|i| {
            let t = start + sweep * i as f64 / steps as f64;
            [centre[0] + radius * t.cos(), centre[1] + radius * t.sin()]
        })
        .collect();
    // exact ends, so that joining sees what the file says
    if let Some(first) = out.first_mut() {
        *first = a;
    }
    if let Some(last) = out.last_mut() {
        *last = b;
    }
    out
}

/// A cubic Bézier curve.
fn bezier(p: [Point; 4]) -> Vec<Point> {
    const STEPS: usize = 24;
    let [a, b, c, d] = p;
    (0..=STEPS)
        .map(|i| {
            let t = i as f64 / STEPS as f64;
            let s = 1.0 - t;
            let w = [s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t];
            [0, 1].map(|k| {
                let of = |q: Point| if k == 0 { q[0] } else { q[1] };
                w[0] * of(a) + w[1] * of(b) + w[2] * of(c) + w[3] * of(d)
            })
        })
        .collect()
}

impl Reader {
    fn note(&mut self, note: &'static str) {
        *self.notes.entry(note).or_default() += 1;
    }

    fn footprint(&mut self, footprint: &Node<'_>) -> Result<()> {
        let at = footprint.list("at");
        let Some([x, y]) = xy(at) else {
            self.note("footprints without a position, left out");
            return Ok(());
        };
        let degrees = at.and_then(|a| a.number(3)).unwrap_or(0.0);
        let back = footprint
            .list("layer")
            .and_then(|l| l.at(1))
            .is_some_and(|l| l.starts_with("B."));
        let frame = Frame::new(x, y, degrees);
        for item in footprint.items() {
            match item.head() {
                Some("pad") => self.pad(item, frame)?,
                Some("model") => self.model(item, frame, degrees, back)?,
                Some(head) => {
                    if let Some(shape) = head.strip_prefix("fp_") {
                        self.edge(item, shape, frame)?;
                    }
                }
                None => {}
            }
        }
        Ok(())
    }

    /// A graphic item of the board or a footprint, if it is on `Edge.Cuts`.
    fn edge(&mut self, item: &Node<'_>, shape: &str, frame: Frame) -> Result<()> {
        if item.list("layer").and_then(|l| l.at(1)) != Some("Edge.Cuts") {
            return Ok(());
        }
        let point = |name: &str| xy(item.list(name)).map(|p| frame.place(p));
        match shape {
            "line" => {
                if let (Some(a), Some(b)) = (point("start"), point("end")) {
                    self.path(vec![a, b], false)?;
                }
            }
            "arc" => match (point("start"), point("mid"), point("end")) {
                (Some(a), Some(m), Some(b)) => self.path(arc(a, m, b), false)?,
                _ => self.note("outline arcs in an older file format, not read"),
            },
            "circle" => {
                if let (Some(c), Some(e)) = (point("center"), point("end")) {
                    let r = distance(c, e);
                    if r > 0.0 {
                        self.path(round(c, [2.0 * r, 2.0 * r], 0.0, 64), true)?;
                    }
                }
            }
            "rect" => {
                let corner = |name: &str| xy(item.list(name));
                if let (Some([ax, ay]), Some([bx, by])) = (corner("start"), corner("end")) {
                    let ring = [[ax, ay], [bx, ay], [bx, by], [ax, by]];
                    self.path(ring.map(|p| frame.place(p)).to_vec(), true)?;
                }
            }
            "poly" => {
                let mut ring = Vec::new();
                for part in item.list("pts").map(Node::items).unwrap_or_default() {
                    match part.head() {
                        Some("xy") => ring.extend(xy(Some(part)).map(|p| frame.place(p))),
                        Some("arc") => {
                            let p = |name: &str| xy(part.list(name)).map(|p| frame.place(p));
                            if let (Some(a), Some(m), Some(b)) = (p("start"), p("mid"), p("end")) {
                                ring.extend(arc(a, m, b));
                            }
                        }
                        _ => {}
                    }
                    if ring.len() > MAX_OUTLINE_POINTS {
                        bail!("The board outline has too many points for a preview.");
                    }
                }
                if ring.len() >= 3 {
                    self.path(ring, true)?;
                }
            }
            "curve" | "bezier" => {
                let mut points = item
                    .list("pts")
                    .into_iter()
                    .flat_map(|p| p.lists("xy"))
                    .filter_map(|p| xy(Some(p)))
                    .map(|p| frame.place(p));
                if let (Some(a), Some(b), Some(c), Some(d)) =
                    (points.next(), points.next(), points.next(), points.next())
                {
                    self.path(bezier([a, b, c, d]), false)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn path(&mut self, path: Vec<Point>, closed: bool) -> Result<()> {
        self.points += path.len();
        if self.points > MAX_OUTLINE_POINTS {
            bail!("The board outline has too many points for a preview.");
        }
        if closed {
            self.loops.push(path);
        } else {
            // a piece without length closes nothing
            let first = path.first().copied();
            if first.is_some_and(|a| path.iter().any(|&p| distance(a, p) > JOIN)) {
                self.open.push(path);
            }
        }
        Ok(())
    }

    /// The drilled hole of a pad. Its angle in the file includes the
    /// footprint's.
    fn pad(&mut self, pad: &Node<'_>, frame: Frame) -> Result<()> {
        let Some(drill) = pad.list("drill") else {
            return Ok(());
        };
        let at = pad.list("at");
        let Some(local) = xy(at) else {
            return Ok(());
        };
        let oval = drill.at(1) == Some("oval");
        let first = if oval { 2 } else { 1 };
        let Some(width) = drill.number(first).filter(|w| *w > 0.0) else {
            return Ok(());
        };
        let height = drill
            .number(first + 1)
            .filter(|h| oval && *h > 0.0)
            .unwrap_or(width);
        if self.drills.len() >= MAX_DRILLS {
            bail!("The board has too many drilled holes for a preview.");
        }
        self.drills.push(Drill {
            at: frame.place(local),
            size: [width, height],
            degrees: at.and_then(|a| a.number(3)).unwrap_or(0.0),
        });
        Ok(())
    }

    fn model(&mut self, model: &Node<'_>, frame: Frame, degrees: f64, back: bool) -> Result<()> {
        let Some(name) = model_name(model) else {
            return Ok(());
        };
        // millimetres; the older `at` is in inches
        let offset = match model.list("offset") {
            Some(offset) => xyz(Some(offset), 0.0),
            None => xyz(model.list("at"), 0.0).map(|v| v * 25.4),
        };
        let [sx, sy, sz] = xyz(model.list("scale"), 1.0);
        let [rx, ry, rz] = xyz(model.list("rotate"), 0.0);
        if sx == 0.0 || sy == 0.0 || sz == 0.0 {
            self.note("models with a scale of zero, left out");
            return Ok(());
        }
        if self.models.len() >= MAX_MODELS {
            bail!("The board has too many 3D models for a preview.");
        }
        let footprint = |[x, y, z]: Vector| {
            let [x, y, z] = if back { [x, -y, -z] } else { [x, y, z] };
            rotate_z([x, y, z], degrees)
        };
        let rows = [[sx, 0.0, 0.0], [0.0, sy, 0.0], [0.0, 0.0, sz]].map(|axis| {
            // scaled first, then turned about X, Y and Z, each the other way
            // round than in mathematics
            let v = rotate_x(axis, -rx);
            let v = rotate_y(v, -ry);
            footprint(rotate_z(v, -rz))
        });
        let [x, y] = frame.place([0.0, 0.0]);
        let [ox, oy, oz] = footprint(offset);
        let side = if back {
            -MODEL_LIFT
        } else {
            self.thickness + MODEL_LIFT
        };
        self.models.push(Model {
            name: name.to_string(),
            rows,
            translation: [x + ox, y + oy, side + oz],
        });
        Ok(())
    }

    fn finish(mut self) -> Result<Board> {
        let (mut loops, unclosed) = join(std::mem::take(&mut self.open));
        loops.append(&mut self.loops);
        let loops: Vec<Vec<Point>> = loops
            .into_iter()
            .map(simplified)
            .filter(|ring| ring.len() >= 3 && area(ring).abs() > 1e-6)
            .collect();
        if loops.len() > MAX_LOOPS {
            bail!("The board outline has too many cut-outs for a preview.");
        }
        let mesh = self.solid(&loops)?;
        let mut notes = Vec::new();
        if unclosed > 0 {
            notes.push(format!(
                "{unclosed} part(s) of the outline on Edge.Cuts are not closed and are not shown."
            ));
        }
        if loops.is_empty() {
            notes.push("The board has no closed outline on Edge.Cuts.".to_string());
        }
        notes.extend(
            self.notes
                .iter()
                .map(|(note, count)| format!("{count} {note}.")),
        );
        Ok(Board {
            mesh,
            models: self.models,
            notes,
        })
    }

    /// Extrudes the closed loops: a loop inside another is a cut-out, one
    /// inside a cut-out is board again.
    fn solid(&mut self, loops: &[Vec<Point>]) -> Result<Mesh> {
        let depth: Vec<usize> = loops
            .iter()
            .enumerate()
            .map(|(i, ring)| {
                let Some(&point) = ring.first() else { return 0 };
                loops
                    .iter()
                    .enumerate()
                    .filter(|(j, other)| *j != i && inside(other, point))
                    .count()
            })
            .collect();
        let holes = self.holes(loops);
        let mut mesh = Mesh::default();
        for (outer, level) in loops.iter().zip(&depth) {
            if level % 2 != 0 {
                continue;
            }
            let mut rings = vec![oriented(outer.clone(), true)];
            for (ring, other) in loops.iter().zip(&depth) {
                if *other == level + 1 && ring.first().is_some_and(|&p| inside(outer, p)) {
                    rings.push(oriented(ring.clone(), false));
                }
            }
            let cut_outs: Vec<Vec<Point>> = rings.iter().skip(1).cloned().collect();
            for (centre, ring) in &holes {
                // a hole belongs to the innermost board area around it
                let here = inside(outer, *centre) && !cut_outs.iter().any(|c| inside(c, *centre));
                if here {
                    rings.push(oriented(ring.clone(), false));
                }
            }
            extrude(&mut mesh, &rings, self.thickness);
            mesh.parts += 1;
            check_triangles(mesh.triangle_count())?;
        }
        if !mesh.positions.is_empty() {
            mesh.set_look(COLOR);
        }
        Ok(mesh)
    }

    /// The drilled holes that lie wholly on the board and do not overlap, as
    /// (centre, ring).
    fn holes(&mut self, loops: &[Vec<Point>]) -> Vec<(Point, Vec<Point>)> {
        let drills = std::mem::take(&mut self.drills);
        let segments = (MAX_DRILL_POINTS / drills.len().max(1)).clamp(8, 24);
        let mut used: Vec<(Point, f64)> = Vec::new();
        let mut out = Vec::new();
        let mut points = 0;
        for drill in drills {
            let radius = drill.size[0].max(drill.size[1]) / 2.0;
            let on_board = loops.iter().filter(|r| inside(r, drill.at)).count() % 2 == 1;
            let clear = loops
                .iter()
                .all(|ring| edges(ring).all(|(a, b)| to_segment(drill.at, a, b) > radius));
            if !on_board || !clear {
                self.note("drilled holes on or outside the board edge, not cut");
                continue;
            }
            let mut twice = false;
            let overlaps = used.iter().any(|&(at, r)| {
                let apart = distance(at, drill.at);
                twice |= apart < 1e-6 && (r - radius).abs() < 1e-6;
                apart < r + radius
            });
            if overlaps {
                // the same hole again (stacked pads) needs no note
                if !twice {
                    self.note("drilled holes overlapping another one, not cut");
                }
                continue;
            }
            let ring = round(drill.at, drill.size, drill.degrees, segments);
            if points + ring.len() > MAX_DRILL_POINTS {
                self.note("drilled holes beyond the preview's limit, not cut");
                continue;
            }
            points += ring.len();
            used.push((drill.at, radius));
            out.push((drill.at, ring));
        }
        out
    }
}

/// A circle or slot of `size` (width, height) turned by `degrees`, as a ring
/// of about `segments` points.
fn round(centre: Point, size: Point, degrees: f64, segments: usize) -> Vec<Point> {
    let [width, height] = size;
    let radius = width.min(height) / 2.0;
    let half = (width.max(height) - width.min(height)) / 2.0;
    let along = if width >= height { 0.0 } else { 90.0 };
    let turn = (degrees + along).to_radians();
    let (sin, cos) = turn.sin_cos();
    let steps = (segments / 2).max(4);
    let mut out = Vec::with_capacity(2 * steps + 2);
    for (end, from) in [(half, -90.0_f64), (-half, 90.0)] {
        // a circle's two halves share their ends
        let count = if half > 1e-9 { steps + 1 } else { steps };
        for i in 0..count {
            let t = (from + 180.0 * i as f64 / steps as f64).to_radians();
            let (x, y) = (end + radius * t.cos(), radius * t.sin());
            out.push([centre[0] + x * cos - y * sin, centre[1] + x * sin + y * cos]);
        }
    }
    out
}

/// Joins open pieces whose ends meet within [`JOIN`]; the closed rings and
/// the number of chains that stay open.
fn join(paths: Vec<Vec<Point>>) -> (Vec<Vec<Point>>, usize) {
    let cell = |[x, y]: Point| ((x / JOIN).floor() as i64, (y / JOIN).floor() as i64);
    let mut ends: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, path) in paths.iter().enumerate() {
        for end in [path.first(), path.last()].into_iter().flatten() {
            ends.entry(cell(*end)).or_default().push(i);
        }
    }
    let mut paths: Vec<Option<Vec<Point>>> = paths.into_iter().map(Some).collect();
    let (mut rings, mut unclosed) = (Vec::new(), 0);
    for start in 0..paths.len() {
        let Some(mut chain) = paths.get_mut(start).and_then(Option::take) else {
            continue;
        };
        let mut reversed = false;
        loop {
            let (Some(&first), Some(&last)) = (chain.first(), chain.last()) else {
                break;
            };
            if chain.len() > 2 && distance(first, last) <= JOIN {
                chain.pop();
                rings.push(chain);
                break;
            }
            let (cx, cy) = cell(last);
            let mut best: Option<(f64, usize, bool)> = None;
            for x in cx.saturating_sub(1)..=cx.saturating_add(1) {
                for y in cy.saturating_sub(1)..=cy.saturating_add(1) {
                    for &i in ends.get(&(x, y)).into_iter().flatten() {
                        let Some(Some(path)) = paths.get(i) else {
                            continue;
                        };
                        for (end, turned) in [(path.first(), false), (path.last(), true)] {
                            let Some(&end) = end else { continue };
                            let gap = distance(last, end);
                            if gap <= JOIN && best.is_none_or(|(g, _, _)| gap < g) {
                                best = Some((gap, i, turned));
                            }
                        }
                    }
                }
            }
            let next = best.and_then(|(_, i, turned)| {
                let mut path = paths.get_mut(i).and_then(Option::take)?;
                if turned {
                    path.reverse();
                }
                Some(path)
            });
            match next {
                Some(path) => chain.extend(path.into_iter().skip(1)),
                None if !reversed => {
                    chain.reverse();
                    reversed = true;
                }
                None => {
                    unclosed += 1;
                    break;
                }
            }
        }
    }
    (rings, unclosed)
}

/// The ring without repeated points and points in the middle of a straight
/// line (ear clipping drops those from the faces, which would open the solid).
fn simplified(ring: Vec<Point>) -> Vec<Point> {
    let mut out: Vec<Point> = Vec::with_capacity(ring.len());
    let straight = |a: Point, b: Point, c: Point| {
        let cross = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        cross.abs() <= 1e-9 * distance(a, c).max(1e-9)
    };
    for p in ring {
        if out.last().is_some_and(|&q| distance(p, q) < 1e-6) {
            continue;
        }
        while let [.., a, b] = out.as_slice() {
            if !straight(*a, *b, p) {
                break;
            }
            out.pop();
        }
        out.push(p);
    }
    // the same across the seam
    while let ([.., a, b], Some(&first)) = (out.as_slice(), out.first()) {
        if distance(*b, first) >= 1e-6 && !straight(*a, *b, first) {
            break;
        }
        out.pop();
    }
    while let [first, second, .., last] = out.as_slice() {
        if !straight(*last, *first, *second) {
            break;
        }
        out.remove(0);
    }
    out
}

fn edges(ring: &[Point]) -> impl Iterator<Item = (Point, Point)> + '_ {
    let next = ring.iter().skip(1).chain(ring.first());
    ring.iter().copied().zip(next.copied())
}

/// Twice the area, positive for a counter-clockwise ring.
fn area(ring: &[Point]) -> f64 {
    edges(ring).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum()
}

fn oriented(mut ring: Vec<Point>, counter_clockwise: bool) -> Vec<Point> {
    if (area(&ring) > 0.0) != counter_clockwise {
        ring.reverse();
    }
    ring
}

fn inside(ring: &[Point], [x, y]: Point) -> bool {
    edges(ring)
        .filter(|(a, b)| {
            (a[1] > y) != (b[1] > y) && x < a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
        })
        .count()
        % 2
        == 1
}

fn to_segment(p: Point, a: Point, b: Point) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let length = dx * dx + dy * dy;
    let t = if length > 0.0 {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    distance(p, [a[0] + t * dx, a[1] + t * dy])
}

/// A plate of `thickness` with the outline `rings[0]` (counter-clockwise) and
/// the holes after it (clockwise).
fn extrude(mesh: &mut Mesh, rings: &[Vec<Point>], thickness: f64) {
    let mut coords = Vec::new();
    let mut starts = Vec::new();
    for ring in rings {
        if !coords.is_empty() {
            starts.push(coords.len());
        }
        coords.extend_from_slice(ring);
    }
    let triangles = earcut(&coords, &starts);
    let base = mesh.vertex_count() as u32;
    let count = coords.len() as u32;
    for z in [0.0, thickness] {
        for &[x, y] in &coords {
            mesh.vertex([x, y, z]);
        }
    }
    for [a, b, c] in triangles {
        let (Some(&p), Some(&q), Some(&r)) = (coords.get(a), coords.get(b), coords.get(c)) else {
            continue;
        };
        let [a, mut b, mut c] = [a as u32, b as u32, c as u32];
        if area(&[p, q, r]) < 0.0 {
            std::mem::swap(&mut b, &mut c);
        }
        mesh.indices
            .extend([base + count + a, base + count + b, base + count + c]);
        mesh.indices.extend([base + a, base + c, base + b]);
    }
    for ring in rings {
        for ([ax, ay], [bx, by]) in edges(ring) {
            let a = mesh.vertex([ax, ay, 0.0]);
            let b = mesh.vertex([bx, by, 0.0]);
            let c = mesh.vertex([bx, by, thickness]);
            let d = mesh.vertex([ax, ay, thickness]);
            mesh.indices.extend([a, b, c, a, c, d]);
        }
    }
}

fn rotate_x([x, y, z]: Vector, degrees: f64) -> Vector {
    let (s, c) = degrees.to_radians().sin_cos();
    [x, y * c - z * s, y * s + z * c]
}

fn rotate_y([x, y, z]: Vector, degrees: f64) -> Vector {
    let (s, c) = degrees.to_radians().sin_cos();
    [x * c + z * s, y, z * c - x * s]
}

fn rotate_z([x, y, z]: Vector, degrees: f64) -> Vector {
    let (s, c) = degrees.to_radians().sin_cos();
    [x * c - y * s, x * s + y * c, z]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vector, b: Vector) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-6)
    }

    fn place(model: &Model, p: Vector) -> Vector {
        let [r0, r1, r2] = model.rows;
        [0, 1, 2].map(|k| {
            let of = |v: Vector| v.get(k).copied().unwrap_or(0.0);
            p[0] * of(r0) + p[1] * of(r1) + p[2] * of(r2) + of(model.translation)
        })
    }

    fn pcb(items: &str) -> Board {
        let text = format!("(kicad_pcb (general (thickness 1.6)) {items})");
        board(text.as_bytes()).unwrap()
    }

    fn line(a: (f64, f64), b: (f64, f64)) -> String {
        format!(
            "(gr_line (start {} {}) (end {} {}) (layer \"Edge.Cuts\"))",
            a.0, a.1, b.0, b.1
        )
    }

    #[test]
    fn an_outline_with_small_gaps_is_joined() {
        let square = [
            line((0.0, 0.0), (10.0, 0.0)),
            // 0.008 mm off, and drawn the other way round
            line((10.0, 10.0), (10.0, 0.008)),
            line((10.0, 10.0), (0.0, 10.0)),
            line((0.0, 10.0), (0.0, 0.0)),
        ]
        .concat();
        let found = pcb(&square);
        assert!(found.notes.is_empty(), "{:?}", found.notes);
        let b = found.mesh.bounds();
        assert!((b[3] - 10.0).abs() < 1e-4 && (b[1] + 10.0).abs() < 1e-4);
        assert!((b[5] - 1.6).abs() < 1e-4, "{b:?}");
        assert!(found.mesh.check().is_ok());
        // a gap of 0.1 mm stays open
        let open = pcb(&line((0.0, 0.0), (10.0, 0.0)));
        assert!(open.mesh.positions.is_empty());
        assert!(open.notes.iter().any(|n| n.contains("not closed")));
        assert!(read(b"(kicad_pcb)").is_err());
    }

    /// Volume of a closed mesh from its triangles.
    fn volume(mesh: &Mesh) -> f64 {
        let at = |i: u32| -> Vector {
            let v = mesh
                .positions
                .chunks_exact(3)
                .nth(i as usize)
                .unwrap_or_default();
            [0, 1, 2].map(|k| f64::from(v.get(k).copied().unwrap_or(0.0)))
        };
        mesh.indices
            .chunks_exact(3)
            .map(|t| {
                let (a, b, c) = (at(t[0]), at(t[1]), at(t[2]));
                (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                    + a[2] * (b[0] * c[1] - b[1] * c[0]))
                    / 6.0
            })
            .sum()
    }

    #[test]
    fn cut_outs_and_drilled_holes_are_taken_off() {
        let outline = "(gr_rect (start 0 0) (end 20 10) (layer Edge.Cuts))";
        let cut = "(gr_rect (start 2 2) (end 6 8) (layer \"Edge.Cuts\"))";
        let full = pcb(outline);
        assert!((volume(&full.mesh) - 320.0).abs() < 1e-2);
        let found = pcb(&format!("{outline}{cut}"));
        assert!((volume(&found.mesh) - (320.0 - 38.4)).abs() < 1e-2);
        // a cut-out drawn inside a footprint, and a pad hole
        let inner = "(footprint \"x\" (layer \"F.Cu\") (at 12 5 90)
            (fp_rect (start -1 -1) (end 1 1) (layer \"Edge.Cuts\"))
            (pad \"1\" thru_hole circle (at 3 0 90) (size 2 2) (drill 1)))";
        let found = pcb(&format!("{outline}{inner}"));
        let hole = std::f64::consts::PI * 0.25 * 1.6;
        let removed = 320.0 - volume(&found.mesh);
        assert!((removed - 6.4 - hole).abs() < 0.05, "{removed}");
        // counter-clockwise on screen: local +X points up, to file y 2
        assert!(found
            .mesh
            .positions
            .chunks_exact(3)
            .any(|p| (p[1] + 1.5).abs() < 1e-4 && (p[0] - 12.0).abs() < 1e-4));
        assert!(found.notes.is_empty(), "{:?}", found.notes);
    }

    #[test]
    fn a_back_side_model_with_an_offset() {
        // the footprint is mirrored in Y: rotation 90, offset (1, 2, 0.5)
        let found = pcb("(footprint \"x\" (layer \"B.Cu\") (at 10 20 90)
            (model \"${KIPRJMOD}/3d/part.step\"
              (offset (xyz 1 2 0.5)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0))))");
        let [model] = found.models.as_slice() else {
            panic!("{:?}", found.models);
        };
        assert_eq!(model.name, "part.step");
        // flipped: offset (1, -2, -0.5), then turned by 90°: (2, 1, -0.5)
        assert!(close(place(model, [0.0; 3]), [12.0, -19.0, -0.55]));
        // the model's up points away from the bottom
        assert!(close(place(model, [0.0, 0.0, 1.0]), [12.0, -19.0, -1.55]));
    }

    #[test]
    fn model_rotations_and_older_positions() {
        let model = |settings: &str| {
            pcb(&format!(
                "(footprint \"x\" (layer F.Cu) (at 0 0)
                 (model \"a.wrl\" (offset (xyz 0 0 0)) {settings}))"
            ))
        };
        // -90 about X stands the model'\''s +Y up
        let found = model("(rotate (xyz -90 0 0))");
        let [m] = found.models.as_slice() else {
            panic!("{:?}", found.notes);
        };
        assert!(close(place(m, [0.0, 1.0, 0.0]), [0.0, 0.0, 2.65]));
        // X first, then Y, then Z
        let found = model("(rotate (xyz 90 -180 -90))");
        let [m] = found.models.as_slice() else {
            panic!("{:?}", found.notes);
        };
        assert!(close(place(m, [1.0, 0.0, 0.0]), [0.0, -1.0, 1.65]));
        assert!(close(place(m, [0.0, 0.0, 1.0]), [-1.0, 0.0, 1.65]));
        // the older `at` is in inches
        let found = pcb("(footprint x (layer F.Cu) (at 0 0)
            (model a.step (at (xyz 0.1 0.2 0.05))))");
        let [m] = found.models.as_slice() else {
            panic!("{:?}", found.notes);
        };
        assert!(close(place(m, [0.0; 3]), [2.54, 5.08, 2.92]));
        let found = model("(scale (xyz 0 1 1))");
        assert!(found.models.is_empty());
        assert_eq!(found.notes.len(), 2, "{:?}", found.notes);
        assert!(model("hide").models.is_empty());
    }
}
