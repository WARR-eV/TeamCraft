//! The exact solid (B-rep) of an Autodesk Inventor part, beside the display
//! mesh its preview shows (`docs/src/research/inventor-exact-solid.md`).
//!
//! Inventor stores the solid in the segment `PmBRepSegment`: one section of
//! class `F645595C` with the bodies, and one of class `CC0F7521` per body
//! that says whether it is a solid and which number it has there. The solid
//! is read by the vendored crate `autodesk-brep` (`vendor/README.md`). Two
//! things are made of it:
//!
//! * [`surfaces`]: which triangles of the preview lie on which exact surface,
//!   and the edges between them, so that the viewer can name a diameter or a
//!   length instead of measuring the mesh;
//! * [`step`]: a STEP file of the part, without Inventor.
//!
//! **The display mesh stays the reference.** Both compare the mesh with the
//! solid first ([`compare`]): every face of the mesh must have exactly one
//! partner in the solid, on the same surface *and* with the same border, and
//! the other way round. Otherwise the solid is another one than the one shown
//! (of another model state, or not up to date), and the part gets neither a
//! STEP file nor a single exact measure.
//!
//! The vendored reader indexes without checks: a damaged file can make it
//! panic. It is called only through [`guarded`], and the server calls this
//! module only in the isolated preview process (`crate::preview`).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::panic::{self, AssertUnwindSafe};

use anyhow::{anyhow, bail, Result};
use autodesk_brep::brep::{self, Curve, Loop, Solid, Surface as Stored};
use serde::{Deserialize, Serialize};

use super::{build, open, shown_faces, unit, Face, MAX_SEGMENT, P, TO_MM};
use crate::invpart::{self, Segment};

mod edges;

pub use edges::{EdgeKind, EdgeLine, Round};

/// Bump when `surfaces` or `step` give something else for the same file
/// (part of the names in the preview cache).
pub const VERSION: u32 = 12;

/// Stands behind the name of the part in a STEP file that has the same body
/// more than once in the same place, as the Inventor file has.
pub const TWICE: &str = " (same body more than once)";

/// The segment with the exact solid of a part.
const PART_SOLID: &str = "PmBRepSegment";
/// The bodies.
const SOLID_NODE: u32 = 0xF645_595C;
/// Describes one body of the solid node.
const BODY_NODE: u32 = 0xCC0F_7521;

/// How far a single point of the display mesh may lie from its exact surface
/// or edge (mm). Nearly all are exact up to `f32`; at tolerant edges some are
/// a few micrometres off.
const TOLERANCE: f64 = 0.005;
/// The same per millimetre of the largest coordinate (`f32` rounding).
const TOLERANCE_PER_MM: f64 = 3e-7;
/// How far the middle one of a face's points, sorted by distance, may lie
/// from the surface (mm): with that a bore of 8.000 mm is not taken for one
/// of 8.008 mm.
const USUAL: f64 = 2e-4;
/// The same for the angle between the stored and the exact normal (radians).
const USUAL_TURN: f64 = 1e-4;
/// What the solid's own tolerance of an edge or a spline surface adds to
/// [`TOLERANCE`] at most (mm).
const EDGE_OFF: f64 = 0.05;
/// A radius is named only when the normals of a face bend at least this many
/// times more than they are off: then it is right to about a thousandth.
/// Many circles fit a nearly flat strip.
const BENT: f64 = 1000.0;
/// What normals are off at least (`f32` rounding, radians).
const NOISE: f64 = 1e-6;
/// Pairs of faces compared at most when their corners do not find each other.
/// Nearly all of them end at the first look ([`Border::may_touch`]).
const MAX_PAIRS: usize = 100_000_000;
/// How much of a turn (degrees) may be missing at the end of a bore that is
/// cut off straight.
const END_GAP: f64 = 1.0;
/// Points inside a face, and as many on its border, that are held against a
/// spline surface at most (a search each): evenly spread, so that a face with
/// more of them has at least half as many checked.
const SPLINE_POINTS: usize = 16;
/// Below this part of a square the two directions of a net say nothing about
/// its normal.
const FLAT_NET: f64 = 1e-6;
/// How far a single stored normal may be off the exact one (radians).
const SAME_DIRECTION: f64 = 0.014;
/// Closer to an axis (mm) the normal of a cone or torus says nothing.
const NEAR_AXIS: f64 = 0.02;
/// Two surfaces with radii this close (mm) are the same measure.
const SAME_RADIUS: f64 = 1e-4;
/// Two surfaces with axes or centres this close (mm) are in the same place.
const SAME_PLACE: f64 = 1e-3;
/// Cosine between two axes in the same direction.
const PARALLEL: f64 = 1.0 - 1e-9;

const NO_SOLID: &str = "This Inventor part stores no exact solid (only surfaces or sketches).";
const UNSURE: &str = "The exact solid stored in this Inventor part cannot be matched with its \
    3D preview without doubt, so nothing is taken from it.";
const DAMAGED: &str = "The exact solid of this Inventor part cannot be read (damaged data).";

/// The exact surfaces and edges of a part and the triangles of its preview
/// mesh on them. Lengths are millimetres, as in the preview of an Inventor part.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Surfaces {
    pub version: u32,
    /// Triangles of the preview mesh this belongs to.
    pub triangles: usize,
    /// Its [`crate::mesh::Mesh::fingerprint`]; with another one this is about
    /// another mesh (another version of the file), even with as many triangles.
    pub mesh: u32,
    /// `[first triangle, number of triangles, index into shapes]`, in mesh
    /// order. Faces without a sure measure (spline surfaces, nearly flat
    /// strips of a cylinder) have no shape.
    pub faces: Vec<(usize, usize, Option<usize>)>,
    pub shapes: Vec<Shape>,
    pub edges: Vec<EdgeLine>,
    /// Edges missing in `edges`, the shortest ones: the part has too many.
    pub edges_left_out: usize,
    /// Faces of the preview, also those without a surface.
    pub shown: usize,
}

/// One exact surface. `hollow`: the material is outside (a bore, not a pin).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Shape {
    Plane {
        origin: P,
        /// Out of the material.
        normal: P,
    },
    Cylinder {
        /// On the axis, where the faces on this cylinder begin.
        origin: P,
        axis: P,
        radius: f64,
        /// How far the faces reach along the axis; `None` when they do not
        /// end straight on both sides, so that there is no one length.
        length: Option<f64>,
        /// Degrees of the full turn the faces cover, all of them together.
        turn: f64,
        hollow: bool,
    },
    Cone {
        origin: P,
        axis: P,
        /// At `origin`; it grows along `axis`.
        radius: f64,
        /// Degrees between the axis and the surface.
        half_angle: f64,
        hollow: bool,
    },
    Sphere {
        centre: P,
        radius: f64,
        hollow: bool,
    },
    Torus {
        centre: P,
        axis: P,
        major: f64,
        minor: f64,
        hollow: bool,
    },
}

/// The exact surfaces under the preview of the document `document` of a part
/// (`""`: the file itself, see [`super::read_document`]); an error with the
/// reason when the solid is missing, unreadable, open or not what the preview
/// shows.
pub(crate) fn surfaces(data: &[u8], document: &str) -> Result<Surfaces> {
    let exact = read(data, document)?;
    let (mesh, counts) = build(&exact.shown)?;
    let mut out = Surfaces {
        version: VERSION,
        triangles: mesh.triangle_count(),
        mesh: mesh.fingerprint(),
        faces: Vec::new(),
        shapes: Vec::new(),
        edges: Vec::new(),
        edges_left_out: 0,
        shown: exact.shown.iter().filter(|f| !f.points.is_empty()).count(),
    };
    let shapes = exact.shapes();
    let mut places: HashMap<usize, usize> = HashMap::new();
    // where the faces of the solid stand in `faces`
    let mut shown: Vec<Option<usize>> = vec![None; exact.solid.faces.len()];
    let mut first = 0;
    for (on, count) in exact.on.iter().zip(counts) {
        let Some(j) = on.filter(|_| count > 0) else {
            first += count;
            continue;
        };
        let shape = shapes.get(&j).map(|(group, shape)| {
            *places.entry(*group).or_insert_with(|| {
                out.shapes.push(shape.clone());
                out.shapes.len() - 1
            })
        });
        if let Some(shown) = shown.get_mut(j) {
            *shown = Some(out.faces.len());
        }
        out.faces.push((first, count, shape));
        first += count;
    }
    (out.edges, out.edges_left_out) = guarded(|| edges::lines(&exact.solid, &shown))?;
    Ok(out)
}

/// The part as a STEP file (AP214, millimetres) with the product name
/// `name`, and [`TWICE`] when a body is in it more than once; the same errors
/// as [`surfaces`].
pub(crate) fn step(data: &[u8], document: &str, name: &str) -> Result<String> {
    let exact = read(data, document)?;
    let twice = if exact.twice { TWICE } else { "" };
    guarded(|| autodesk_brep::step::write(&exact.solid, &format!("{name}{twice}")))
}

/// Runs the vendored code; a panic in it is an error about the file.
fn guarded<T>(work: impl FnOnce() -> T) -> Result<T> {
    panic::catch_unwind(AssertUnwindSafe(work)).map_err(|_| anyhow!(DAMAGED))
}

/// The solid of a document and the faces its preview shows, each with its
/// partner.
struct Exact {
    solid: Solid,
    shown: Vec<Face>,
    /// Per shown face its face of the solid; `None` only for an empty one.
    on: Vec<Option<usize>>,
    /// The same body is there more than once in the same place.
    twice: bool,
}

fn read(data: &[u8], document: &str) -> Result<Exact> {
    let mut ole = open(data)?;
    let shown = shown_faces(&mut ole, document)?;
    let segment = invpart::segment_in(&mut ole, document, PART_SOLID, MAX_SEGMENT)?
        .ok_or_else(|| anyhow!(NO_SOLID))?;
    let solid = read_solid(&segment)?;
    guarded(|| compare(solid, shown))?
}

/// The solid bodies of a B-rep segment.
fn read_solid(segment: &Segment) -> Result<Solid> {
    let mut node = None;
    let mut ids = Vec::new();
    for section in segment.sections() {
        let s = section?;
        match s.class {
            SOLID_NODE if node.is_none() => node = Some(s.payload),
            BODY_NODE => ids.extend(solid_id(s.payload)?),
            _ => {}
        }
    }
    match node {
        Some(node) if !ids.is_empty() => solid_of(node, &ids),
        _ => bail!(NO_SOLID),
    }
}

/// The number of the solid body a body node describes; `None` for a surface
/// body. Files of Inventor 2008 to 2010 have four bytes more in front.
fn solid_id(node: &[u8]) -> Result<Option<i32>> {
    let shift = if node.len() == 27 { 4 } else { 0 };
    let id = invpart::u32_at(node, 15 + shift).map(|id| i32::from_le_bytes(id.to_le_bytes()));
    match (node.get(10 + shift), id) {
        (Some(0), Some(id)) if id != -1 => Ok(Some(id)),
        (Some(_), Some(_)) => Ok(None),
        _ => bail!(DAMAGED),
    }
}

/// The bodies `ids` of a solid node; refused when one of them is not closed
/// or has anything the reader does not carry over exactly.
fn solid_of(node: &[u8], ids: &[i32]) -> Result<Solid> {
    match guarded(|| brep::read(node, ids))? {
        Ok(solid) if closed(&solid) => Ok(solid),
        Ok(_) => bail!("The solid of this Inventor part is not closed."),
        Err(blocked) if blocked.reasons == [brep::NO_SOLID] => bail!(NO_SOLID),
        Err(blocked) => {
            bail!("The exact solid of this Inventor part cannot be read ({blocked}).")
        }
    }
}

/// Every edge is used by exactly two sides, once in each direction.
fn closed(solid: &Solid) -> bool {
    let mut uses: HashMap<usize, (u32, u32)> = HashMap::new();
    for face in &solid.faces {
        for boundary in &face.loops {
            let Loop::Edges(edges) = boundary else {
                continue;
            };
            for &(edge, along) in edges {
                let used = uses.entry(edge).or_default();
                if along {
                    used.0 += 1;
                } else {
                    used.1 += 1;
                }
            }
        }
    }
    !solid.solids.is_empty() && uses.values().all(|&used| used == (1, 1))
}

/// The points of a shown face in millimetres.
fn points(face: &Face) -> Vec<P> {
    let mm = |p: &[f32; 3]| p.map(|c| f64::from(c) * TO_MM);
    face.points.iter().map(mm).collect()
}

/// Finds for every shown face its one partner in the solid; an error when a
/// face on either side has none or several.
fn compare(solid: Solid, shown: Vec<Face>) -> Result<Exact> {
    let faces = shown.iter().filter(|f| !f.points.is_empty()).count();
    let differs = |alone: usize| {
        anyhow!(
            "The exact solid stored in this Inventor part differs from its 3D preview \
             in {alone} of {} faces, so nothing is taken from it. Saving the part again \
             in Inventor can help.",
            faces.max(solid.faces.len())
        )
    };
    if faces != solid.faces.len() {
        return Err(differs(faces.abs_diff(solid.faces.len())));
    }
    let points: Vec<Vec<P>> = shown.iter().map(points).collect();
    let largest = points.iter().flatten().flatten().copied();
    let largest = largest.map(f64::abs).fold(0.0, f64::max);
    let tolerance = TOLERANCE.max(TOLERANCE_PER_MM * largest);
    let grid = Grid::new(&points, tolerance);
    let borders: Vec<Border> = shown
        .iter()
        .zip(&points)
        .map(|(f, at)| Border::new(border(f, at)))
        .collect();
    let edges: Vec<Edge> = (0..solid.edges.len())
        .map(|e| Edge::new(&solid, e, tolerance))
        .collect();
    let bounds: Vec<Vec<&Edge>> = solid.faces.iter().map(|f| bounding(f, &edges)).collect();
    let probe = |j: usize| {
        let face = solid.faces.get(j)?;
        let surface = solid.surfaces.get(face.surface)?;
        Some(Probe::new(surface, face.forward, tolerance, largest))
    };
    let fits = |probe: &Probe, i: usize, j: usize| {
        let (Some(face), Some(at)) = (shown.get(i), points.get(i)) else {
            return false;
        };
        let (Some(border), Some(edges)) = (borders.get(i), bounds.get(j)) else {
            return false;
        };
        if at.is_empty() || !border.may_touch(edges) || !bounded(&border.sides, edges) {
            return false;
        }
        probe.fits(face, at, &border.sides, edges)
    };

    // a face of the solid is shown where all of its corners are mesh points
    // of one shown face
    let mut partners: Vec<Vec<usize>> = vec![Vec::new(); solid.faces.len()];
    let mut taken = vec![false; shown.len()];
    let mut corners_near: HashMap<usize, Vec<usize>> = HashMap::new();
    for ((j, face), partners) in solid.faces.iter().enumerate().zip(&mut partners) {
        let mut candidates: Option<Vec<usize>> = None;
        for corner in corners(&solid, face) {
            let near = corners_near.entry(corner).or_insert_with(|| {
                let at = solid.points.get(corner);
                at.map(|&p| grid.near(p)).unwrap_or_default()
            });
            candidates = Some(match candidates {
                None => near.clone(),
                Some(old) => old
                    .into_iter()
                    .filter(|i| near.binary_search(i).is_ok())
                    .collect(),
            });
            if candidates.as_ref().is_some_and(Vec::is_empty) {
                break;
            }
        }
        let candidates = candidates.unwrap_or_default();
        if candidates.is_empty() {
            continue;
        }
        let Some(probe) = probe(j) else { continue };
        partners.extend(candidates.into_iter().filter(|&i| fits(&probe, i, j)));
        for &i in partners.iter() {
            if let Some(taken) = taken.get_mut(i) {
                *taken = true;
            }
        }
    }

    // the mesh may begin a full circle elsewhere than the solid, and corners
    // at tolerant edges are further off: the rest is tried one by one
    let free: Vec<usize> = (0..shown.len())
        .filter(|&i| taken.get(i) == Some(&false) && points.get(i).is_some_and(|p| !p.is_empty()))
        .collect();
    let alone = partners.iter().filter(|p| p.is_empty()).count();
    if free.len().saturating_mul(alone) > MAX_PAIRS {
        bail!(UNSURE);
    }
    for (j, partners) in partners.iter_mut().enumerate() {
        if partners.is_empty() {
            let Some(probe) = probe(j) else { continue };
            partners.extend(free.iter().copied().filter(|&i| fits(&probe, i, j)));
        }
    }

    // one to one
    let alone = partners.iter().filter(|p| p.is_empty()).count();
    if alone > 0 {
        return Err(differs(alone));
    }
    // Faces that all fit each other (of two bodies in the same place, the
    // halves of a ball) are on the same surface with the same border: it makes
    // no difference which is which, as long as there are as many on each side.
    // The upper half of a ball twice is not taken for both halves: the solid
    // is closed, so the faces next to them would be turned the other way.
    let mut alike: BTreeMap<&[usize], Vec<usize>> = BTreeMap::new();
    for (j, partners) in partners.iter().enumerate() {
        alike.entry(partners).or_default().push(j);
    }
    let mut on: Vec<Option<usize>> = vec![None; shown.len()];
    for (partners, faces) in alike {
        if partners.len() != faces.len() {
            bail!(UNSURE);
        }
        for (&i, j) in partners.iter().zip(faces) {
            match on.get_mut(i) {
                Some(on) if on.is_none() => *on = Some(j),
                _ => bail!(UNSURE),
            }
        }
    }
    let twice = twice(&solid, &partners);
    Ok(Exact {
        solid,
        shown,
        on,
        twice,
    })
}

/// Whether two of the bodies have all their faces in the same places: then
/// the shown faces that fit them (`partners`) are the same.
fn twice(solid: &Solid, partners: &[Vec<usize>]) -> bool {
    let mut bodies = HashSet::new();
    !solid.solids.iter().enumerate().all(|(k, outside)| {
        let hollows = solid.voids.get(k).into_iter().flatten().flatten();
        let faces = outside.iter().chain(hollows);
        let mut fits: Vec<&[usize]> = faces
            .filter_map(|&j| partners.get(j).map(Vec::as_slice))
            .collect();
        fits.sort_unstable();
        bodies.insert(fits)
    })
}

impl Exact {
    /// The measure of every face of the solid that has a sure one, with the
    /// first face of its group: faces on one surface that share an edge (the
    /// two halves of a bore) are one. The bores of two lugs are two.
    fn shapes(&self) -> HashMap<usize, (usize, Shape)> {
        let mut faces: HashMap<usize, Vec<(usize, &Face)>> = HashMap::new();
        let groups = joined(&self.solid);
        for (face, on) in self.shown.iter().zip(&self.on) {
            if let Some((j, &group)) = on.and_then(|j| Some((j, groups.get(j)?))) {
                faces.entry(group).or_default().push((j, face));
            }
        }
        let mut out = HashMap::new();
        for (group, faces) in faces {
            let Some(stored) = self.solid.faces.get(group) else {
                continue;
            };
            let Some(surface) = self.solid.surfaces.get(stored.surface) else {
                continue;
            };
            let faces_on = Group {
                surface,
                forward: stored.forward,
                faces: faces.iter().map(|&(_, face)| face).collect(),
            };
            if let Some(shape) = faces_on.shape() {
                out.extend(faces.iter().map(|&(j, _)| (j, (group, shape.clone()))));
            }
        }
        out
    }
}

/// Per face of the solid the first face it is one surface with: on the same
/// surface, with the material on the same side, and joined by an edge.
fn joined(solid: &Solid) -> Vec<usize> {
    fn first(group: &[usize], mut j: usize) -> usize {
        while let Some(&up) = group.get(j).filter(|&&up| up != j) {
            j = up;
        }
        j
    }
    let mut group: Vec<usize> = (0..solid.faces.len()).collect();
    let mut at_edge: HashMap<usize, usize> = HashMap::new();
    for (j, face) in solid.faces.iter().enumerate() {
        for edge in edges_of(face) {
            let other = *at_edge.entry(edge).or_insert(j);
            let one = |j: usize| {
                let face = solid.faces.get(j)?;
                Some((solid.surfaces.get(face.surface)?, face.forward))
            };
            let (Some((a, along)), Some((b, forward))) = (one(other), one(j)) else {
                continue;
            };
            if other != j && same(a, b) && hollow(a, along) == hollow(b, forward) {
                let (a, b) = (first(&group, other), first(&group, j));
                if let Some(up) = group.get_mut(a.max(b)) {
                    *up = a.min(b);
                }
            }
        }
    }
    (0..group.len()).map(|j| first(&group, j)).collect()
}

/// The edges in the loops of a face, in order.
fn edges_of(face: &brep::Face) -> impl Iterator<Item = usize> + '_ {
    face.loops.iter().flat_map(|boundary| {
        let edges = match boundary {
            Loop::Edges(edges) => edges.as_slice(),
            Loop::Vertex(_) => &[],
        };
        edges.iter().map(|&(edge, _)| edge)
    })
}

/// The border of a shown face.
struct Border {
    sides: Vec<[P; 2]>,
    /// Where a point spanned by one of the sides can lie at all.
    reach: Option<[P; 2]>,
}

impl Border {
    fn new(sides: Vec<[P; 2]>) -> Border {
        let long = sides.iter().map(|&[a, b]| length(sub(a, b)));
        let half = long.fold(0.0, f64::max) / 2.0;
        let reach = frame(sides.iter().flatten().copied()).map(|around| widened(around, half));
        Border { sides, reach }
    }

    /// Whether the border can run along these edges ([`bounded`]): a quick
    /// look at one point.
    fn may_touch(&self, edges: &[&Edge]) -> bool {
        match (edges.first(), self.reach) {
            (None, None) => true,
            (Some(edge), Some(reach)) => {
                let [p, ..] = edge.inner;
                inside(p, widened(reach, edge.limit))
            }
            _ => false,
        }
    }
}

/// The box around some points; `None` without any.
fn frame(points: impl Iterator<Item = P>) -> Option<[P; 2]> {
    points.fold(None, |around, p| {
        let [low, high] = around.unwrap_or([p, p]);
        Some([both(low, p, f64::min), both(high, p, f64::max)])
    })
}

fn widened([low, high]: [P; 2], by: f64) -> [P; 2] {
    [low.map(|c| c - by), high.map(|c| c + by)]
}

/// Whether a point lies in a box; never for one that is no number.
fn inside(p: P, [low, high]: [P; 2]) -> bool {
    both(p, low, f64::max) == p && both(p, high, f64::min) == p
}

/// A point as a key; -0.0 and 0.0 are the same place.
fn bits(p: P) -> [u64; 3] {
    p.map(|c| (c + 0.0).to_bits())
}

/// The sides of the triangles of a shown face without a second triangle.
/// Points in the same place count as one, so a full turn closes.
fn border(face: &Face, at: &[P]) -> Vec<[P; 2]> {
    let mut places = HashMap::new();
    let place: Vec<usize> = face
        .points
        .iter()
        .enumerate()
        .map(|(i, &p)| *places.entry(bits(p.map(f64::from))).or_insert(i))
        .collect();
    let mut sides: HashMap<(usize, usize), usize> = HashMap::new();
    for t in &face.triangles {
        let [a, b, c] = t.map(|k| place.get(k as usize).copied().unwrap_or_default());
        for (from, to) in [(a, b), (b, c), (c, a)] {
            if from != to {
                *sides.entry((from.min(to), from.max(to))).or_default() += 1;
            }
        }
    }
    let mut open: Vec<(usize, usize)> = sides
        .into_iter()
        .filter(|(_, uses)| uses % 2 == 1)
        .map(|(side, _)| side)
        .collect();
    open.sort_unstable();
    open.into_iter()
        .filter_map(|(a, b)| Some([*at.get(a)?, *at.get(b)?]))
        .collect()
}

/// An edge of the solid that the border of a shown face is held against.
struct Edge<'a> {
    /// A circle or ellipse, all around.
    round: Option<&'a Curve>,
    /// Any other edge: its ends, or points along a spline, close together.
    line: Vec<P>,
    /// The box around `line`.
    within: Option<[P; 2]>,
    /// Where it begins and ends: a tolerant curve need not reach there.
    ends: [P; 2],
    /// A quarter, half and three quarters of the way.
    inner: [P; 3],
    /// How far a point of the mesh may be off; with what the edge itself is
    /// off its faces.
    limit: f64,
}

/// How far a spline edge may bend away from the straight pieces that stand
/// for it (mm), before every one is halved once more.
const PIECE_OFF: f64 = 5e-4;
/// With more points than this a spline edge is not divided further.
const PIECES: usize = 4096;

/// Points along a spline edge, close enough together for [`PIECE_OFF`]; none
/// for other curves.
fn pieces(curve: &Curve) -> Vec<P> {
    let mut steps = 8;
    loop {
        steps *= 2;
        let line = curve.spline_samples(steps);
        // every second point lies between two of the coarser line
        let bent = line.windows(3).step_by(2).map(|three| match three {
            &[a, p, b] => beside(p, a, b),
            _ => 0.0,
        });
        if bent.fold(0.0, f64::max) <= PIECE_OFF || line.len() > PIECES {
            return line;
        }
    }
}

impl<'a> Edge<'a> {
    fn new(solid: &'a Solid, e: usize, tolerance: f64) -> Edge<'a> {
        let edge = solid.edges.get(e);
        let curve = edge.and_then(|edge| solid.curves.get(edge.curve));
        let line: Vec<P> = match (curve, edge) {
            (Some(Curve::Line { .. }), Some(edge)) => {
                let ends = [edge.start, edge.end];
                ends.iter()
                    .filter_map(|&k| solid.points.get(k).copied())
                    .collect()
            }
            (Some(curve), _) => pieces(curve),
            _ => Vec::new(),
        };
        let off = solid.edge_offs.get(e).copied().unwrap_or_default();
        let limit = tolerance + off.clamp(0.0, EDGE_OFF);
        Edge {
            round: curve.filter(|c| matches!(c, Curve::Ellipse { .. })),
            within: frame(line.iter().copied()).map(|around| widened(around, limit)),
            line,
            ends: edge.map_or([[f64::NAN; 3]; 2], |edge| {
                [edge.start, edge.end]
                    .map(|k| solid.points.get(k).copied().unwrap_or([f64::NAN; 3]))
            }),
            inner: solid.inner.get(e).copied().unwrap_or([[f64::NAN; 3]; 3]),
            limit,
        }
    }

    /// Whether `p` lies on the edge; on a circle or ellipse, on any part of
    /// it.
    fn holds(&self, p: P) -> bool {
        if self
            .ends
            .iter()
            .any(|&end| length(sub(p, end)) <= self.limit)
        {
            return true;
        }
        if let Some(curve) = self.round {
            return brep::distance_from_curve(curve, p) <= self.limit;
        }
        self.within.is_some_and(|within| inside(p, within))
            && self
                .line
                .windows(2)
                .any(|piece| matches!(piece, &[a, b] if beside(p, a, b) <= self.limit))
    }
}

/// `f` of the coordinates of two points.
fn both(a: P, b: P, f: fn(f64, f64) -> f64) -> P {
    let ([ax, ay, az], [bx, by, bz]) = (a, b);
    [f(ax, bx), f(ay, by), f(az, bz)]
}

/// The distance of `p` from the straight piece between `a` and `b`.
fn beside(p: P, a: P, b: P) -> f64 {
    let along = sub(b, a);
    let t = dot(sub(p, a), along) / dot(along, along).max(f64::MIN_POSITIVE);
    length(sub(p, add(a, mul(along, t.clamp(0.0, 1.0)))))
}

/// The edges that bound a face. One that the face has on both sides (a seam)
/// is no border.
fn bounding<'a, 'b>(face: &brep::Face, edges: &'b [Edge<'a>]) -> Vec<&'b Edge<'a>> {
    let mut uses: BTreeMap<usize, usize> = BTreeMap::new();
    for edge in edges_of(face) {
        *uses.entry(edge).or_default() += 1;
    }
    uses.into_iter()
        .filter(|(_, uses)| uses % 2 == 1)
        .filter_map(|(edge, _)| edges.get(edge))
        .collect()
}

/// Whether the border of a shown face runs along these edges, and along all
/// of each: every side of it has both ends on one of the edges, and the
/// points inside every edge are spanned by a side on it. (The arc between
/// two points, up to half a turn, lies in the ball around them.)
fn bounded(sides: &[[P; 2]], edges: &[&Edge]) -> bool {
    let mut on_edge: Vec<Vec<&[P; 2]>> = vec![Vec::new(); edges.len()];
    for side in sides {
        let mut found = false;
        for (edge, on) in edges.iter().zip(&mut on_edge) {
            if side.iter().all(|&p| edge.holds(p)) {
                on.push(side);
                found = true;
            }
        }
        if !found {
            return false;
        }
    }
    edges.iter().zip(&on_edge).all(|(edge, on)| {
        edge.inner.iter().all(|&p| {
            on.iter().any(|&&[a, b]| {
                let middle = mul(add(a, b), 0.5);
                length(sub(p, middle)) <= length(sub(a, b)) / 2.0 + edge.limit
            })
        })
    })
}

/// The corners of a face of the solid as indices of its points.
fn corners(solid: &Solid, face: &brep::Face) -> BTreeSet<usize> {
    let mut out = BTreeSet::new();
    for boundary in &face.loops {
        match boundary {
            Loop::Vertex(v) => {
                out.insert(*v);
            }
            Loop::Edges(edges) => {
                for edge in edges.iter().filter_map(|&(e, _)| solid.edges.get(e)) {
                    out.extend([edge.start, edge.end]);
                }
            }
        }
    }
    out
}

/// The points of the shown faces by where they are.
struct Grid {
    tolerance: f64,
    cells: HashMap<[i64; 3], Vec<(usize, P)>>,
}

impl Grid {
    fn new(faces: &[Vec<P>], tolerance: f64) -> Grid {
        let mut grid = Grid {
            tolerance,
            cells: HashMap::new(),
        };
        for (i, points) in faces.iter().enumerate() {
            for &p in points {
                grid.cells.entry(grid.cell(p)).or_default().push((i, p));
            }
        }
        grid
    }

    fn cell(&self, p: P) -> [i64; 3] {
        p.map(|c| (c / (2.0 * self.tolerance)).floor() as i64)
    }

    /// The shown faces with a point at `p`, in ascending order.
    fn near(&self, p: P) -> Vec<usize> {
        let [x, y, z] = self.cell(p);
        let mut out = BTreeSet::new();
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let key = [
                        x.saturating_add(dx),
                        y.saturating_add(dy),
                        z.saturating_add(dz),
                    ];
                    for &(i, q) in self.cells.get(&key).into_iter().flatten() {
                        if length(sub(p, q)) <= self.tolerance {
                            out.insert(i);
                        }
                    }
                }
            }
        }
        out.into_iter().collect()
    }
}

/// A surface of the solid that points of the mesh are held against.
struct Probe<'a> {
    surface: &'a Stored,
    forward: bool,
    tolerance: f64,
    /// For the middle one of the distances.
    usual: f64,
    /// For the middle one of the angles between the normals.
    usual_turn: f64,
    /// What the search on a spline surface starts from.
    grid: Option<brep::SurfaceGrid>,
}

impl<'a> Probe<'a> {
    /// `largest`: the largest coordinate of the part.
    fn new(surface: &'a Stored, forward: bool, tolerance: f64, largest: f64) -> Probe<'a> {
        // a net can be an approximation; the file says how good it is
        let (grid, slack) = match surface {
            Stored::Spline(net) => (net.grid(), net.tolerance.clamp(0.0, EDGE_OFF)),
            _ => (None, 0.0),
        };
        let tolerance = tolerance + slack;
        Probe {
            surface,
            forward,
            tolerance,
            usual: if measurable(surface) {
                USUAL.max(TOLERANCE_PER_MM * largest)
            } else {
                // no measure is taken from it, and the distance from an
                // elliptical surface is an estimate
                tolerance
            },
            usual_turn: if slack > USUAL {
                SAME_DIRECTION
            } else {
                USUAL_TURN
            },
            grid,
        }
    }

    /// Whether the face with the border `sides` lies on the surface: all of
    /// its points up to the tolerance, most of them exactly, and with the
    /// same normals. A point on the border may be off as far as the one of
    /// the `edges` it lies on.
    fn fits(&self, face: &Face, points: &[P], sides: &[[P; 2]], edges: &[&Edge]) -> bool {
        let border: HashSet<[u64; 3]> = sides.iter().flatten().map(|&p| bits(p)).collect();
        if let (Stored::Spline(net), Some(grid)) = (self.surface, &self.grid) {
            return self.fits_net(net, grid, face, (points, &border));
        }
        let mut offs = Vec::with_capacity(points.len());
        for &p in points {
            let with_edge = |off: f64| {
                border.contains(&bits(p))
                    && edges.iter().any(|edge| off <= edge.limit && edge.holds(p))
            };
            match distance(self.surface, p) {
                Some((off, _)) if off <= self.tolerance || with_edge(off) => offs.push(off),
                _ => return false,
            }
        }
        let turns = turns(self.surface, self.forward, face, points);
        turns.iter().all(|&turn| turn <= SAME_DIRECTION)
            && middle(offs) <= self.usual
            && middle(turns) <= self.usual_turn
    }

    /// The same for a spline surface, with some points inside the face and
    /// some on its border.
    fn fits_net(
        &self,
        net: &brep::SplineSurface,
        grid: &brep::SurfaceGrid,
        face: &Face,
        (points, border): (&[P], &HashSet<[u64; 3]>),
    ) -> bool {
        let (rim, inner): (Vec<_>, Vec<_>) = points
            .iter()
            .enumerate()
            .partition(|&(_, &p)| border.contains(&bits(p)));
        let side = if self.forward == net.forward {
            1.0
        } else {
            -1.0
        };
        let mut turns = Vec::new();
        for (some, limit) in [
            (inner, self.tolerance),
            // the edges of a net are measured at a few points only
            (rim, self.tolerance + EDGE_OFF),
        ] {
            let every = some.len().div_ceil(SPLINE_POINTS).max(1);
            for (k, &p) in some.into_iter().step_by(every) {
                let (off, [u, v]) = net.nearest(grid, p);
                if off.is_nan() || off > limit {
                    return false;
                }
                let [_, along, across] = net.point(grid, u, v);
                let (normal, long) = (cross(along, across), length(along).max(length(across)));
                // where a side of the net is a point it has no normal
                let whole = length(normal) > FLAT_NET * long * long;
                if let Some(&stored) = face.normals.get(k).filter(|&&n| whole && length(n) > 0.5) {
                    turns.push(length(sub(mul(unit(normal), side), stored)));
                }
            }
        }
        turns.iter().all(|&turn| turn <= SAME_DIRECTION) && middle(turns) <= self.usual_turn
    }
}

/// How far the stored normals of a face are off the exact ones (radians).
/// Points without a normal on either side are left out.
fn turns(surface: &Stored, forward: bool, face: &Face, points: &[P]) -> Vec<f64> {
    let side = if forward { 1.0 } else { -1.0 };
    let stored = points.iter().zip(&face.normals);
    stored
        .filter(|(_, &stored)| length(stored) > 0.5)
        .filter_map(|(&p, &stored)| {
            let (_, normal) = distance(surface, p)?;
            Some(length(sub(mul(normal?, side), stored)))
        })
        .collect()
}

/// The middle one of some values by size; 0 without any.
fn middle(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    values.get(values.len() / 2).copied().unwrap_or_default()
}

/// Whether the surface has a measure of its own (a radius, a position).
fn measurable(surface: &Stored) -> bool {
    match surface {
        Stored::Cone { ratio, .. } => *ratio == 1.0,
        Stored::Spline(_) => false,
        _ => true,
    }
}

/// How far `p` lies from a surface given by numbers, and the surface normal
/// there (`None` close to an axis and for elliptical surfaces).
fn distance(surface: &Stored, p: P) -> Option<(f64, Option<P>)> {
    match *surface {
        Stored::Plane { origin, normal, .. } => {
            Some((dot(sub(p, origin), normal).abs(), Some(normal)))
        }
        Stored::Cone { ratio, .. } if ratio != 1.0 => Some((surface.distance(p)?, None)),
        Stored::Cone {
            centre,
            axis,
            radius,
            sine,
            cosine,
            ..
        } => {
            let slope = sine / cosine;
            let (h, across, rho) = around(p, centre, axis);
            let off = (rho - (radius.abs() + h * slope)).abs() / (1.0 + slope * slope).sqrt();
            let normal = (rho > NEAR_AXIS).then(|| {
                let away = unit(sub(mul(across, 1.0 / rho), mul(axis, slope)));
                mul(away, cosine.signum())
            });
            Some((off, normal))
        }
        Stored::Sphere {
            centre,
            radius,
            outward,
            ..
        } => {
            let d = sub(p, centre);
            let normal = mul(unit(d), if outward { 1.0 } else { -1.0 });
            Some(((length(d) - radius.abs()).abs(), Some(normal)))
        }
        Stored::Torus {
            centre,
            axis,
            major,
            minor,
            outward,
            ..
        } => {
            let (h, across, rho) = around(p, centre, axis);
            // a tube that crosses the axis comes back on the other side
            let (major, minor) = (major.abs(), minor.abs());
            let near = ((rho - major).hypot(h) - minor).abs();
            let far = ((rho + major).hypot(h) - minor).abs();
            let side = if near <= far { major } else { -major };
            let normal = (rho > NEAR_AXIS).then(|| {
                let line = mul(across, side / rho);
                let away = unit(sub(sub(p, centre), line));
                mul(away, if outward { 1.0 } else { -1.0 })
            });
            Some((near.min(far), normal))
        }
        Stored::Spline(_) => None,
    }
}

/// `p` about an axis: its height, the vector from the axis to it, the length
/// of that vector.
fn around(p: P, centre: P, axis: P) -> (f64, P, f64) {
    let d = sub(p, centre);
    let h = dot(d, axis);
    let across = sub(d, mul(axis, h));
    (h, across, length(across))
}

/// Whether two round surfaces are the same one. Planes and spline surfaces
/// are never put together.
fn same(a: &Stored, b: &Stored) -> bool {
    let close = |a: f64, b: f64| (a.abs() - b.abs()).abs() <= SAME_RADIUS;
    match (a, b) {
        (
            Stored::Cone {
                centre: ca,
                axis: aa,
                radius: ra,
                ratio: 1.0,
                sine: sa,
                cosine: ka,
                ..
            },
            Stored::Cone {
                centre: cb,
                axis: ab,
                radius: rb,
                ratio: 1.0,
                sine: sb,
                cosine: kb,
                ..
            },
        ) => {
            let turned = dot(*aa, *ab);
            let (h, _, beside) = around(*cb, *ca, *aa);
            let (slope, other) = (sa / ka, sb / kb * turned.signum());
            turned.abs() >= PARALLEL
                && beside <= SAME_PLACE
                && (slope - other).abs() <= 1e-6
                && close(ra.abs() + h * slope, *rb)
        }
        (
            Stored::Sphere {
                centre: ca,
                radius: ra,
                ..
            },
            Stored::Sphere {
                centre: cb,
                radius: rb,
                ..
            },
        ) => length(sub(*ca, *cb)) <= SAME_PLACE && close(*ra, *rb),
        (
            Stored::Torus {
                centre: ca,
                axis: aa,
                major: ma,
                minor: na,
                ..
            },
            Stored::Torus {
                centre: cb,
                axis: ab,
                major: mb,
                minor: nb,
                ..
            },
        ) => {
            length(sub(*ca, *cb)) <= SAME_PLACE
                && dot(*aa, *ab).abs() >= PARALLEL
                && close(*ma, *mb)
                && close(*na, *nb)
        }
        _ => false,
    }
}

/// Whether the material is outside a round surface; `false` for others.
fn hollow(surface: &Stored, forward: bool) -> bool {
    match *surface {
        Stored::Cone { cosine, .. } => (cosine > 0.0) != forward,
        Stored::Sphere { outward, .. } | Stored::Torus { outward, .. } => outward != forward,
        Stored::Plane { .. } | Stored::Spline(_) => false,
    }
}

/// Faces of the preview that are one surface.
struct Group<'a> {
    surface: &'a Stored,
    forward: bool,
    faces: Vec<&'a Face>,
}

impl Group<'_> {
    /// The measure, when there is one and it is sure.
    fn shape(&self) -> Option<Shape> {
        if !measurable(self.surface) || !self.bent() {
            return None;
        }
        let hollow = hollow(self.surface, self.forward);
        Some(match *self.surface {
            Stored::Plane { origin, normal, .. } => Shape::Plane {
                origin: tidy(origin),
                normal: tidy(mul(normal, if self.forward { 1.0 } else { -1.0 })),
            },
            Stored::Cone {
                centre,
                axis,
                radius,
                sine: 0.0,
                ..
            } => {
                let (low, high, turn, straight) = self.extent(centre, axis);
                Shape::Cylinder {
                    origin: tidy(add(centre, mul(axis, low))),
                    axis: tidy(axis),
                    radius: round(radius.abs()),
                    length: straight.then(|| round(high - low)),
                    turn: (turn * 10.0).round() / 10.0,
                    hollow,
                }
            }
            Stored::Cone {
                centre,
                axis,
                radius,
                sine,
                cosine,
                ..
            } => {
                let slope = sine / cosine;
                Shape::Cone {
                    origin: tidy(centre),
                    axis: tidy(mul(axis, slope.signum())),
                    radius: round(radius.abs()),
                    half_angle: round(slope.abs().atan().to_degrees()),
                    hollow,
                }
            }
            Stored::Sphere { centre, radius, .. } => Shape::Sphere {
                centre: tidy(centre),
                radius: round(radius.abs()),
                hollow,
            },
            Stored::Torus {
                centre,
                axis,
                major,
                minor,
                ..
            } => Shape::Torus {
                centre: tidy(centre),
                axis: tidy(axis),
                major: round(major.abs()),
                minor: round(minor.abs()),
                hollow,
            },
            Stored::Spline(_) => return None,
        })
    }

    /// Whether the faces of a round surface bend far enough to tell its
    /// radius ([`BENT`]); `true` for a plane.
    fn bent(&self) -> bool {
        self.faces.iter().any(|face| {
            let normals = face.normals.iter().filter(|&&n| length(n) > 0.5);
            let bend = match *self.surface {
                Stored::Plane { .. } => return true,
                // of the tube; the turn about the axis says nothing about it
                Stored::Torus { axis, .. } => {
                    let along = normals.map(|&n| dot(n, axis));
                    let (low, high) = along.fold((1.0f64, -1.0f64), |(low, high), n| {
                        (low.min(n), high.max(n))
                    });
                    high - low
                }
                _ => {
                    let first = normals.clone().next().copied().unwrap_or_default();
                    let turned = normals.map(|&n| length(sub(n, first)));
                    turned.fold(0.0, f64::max)
                }
            };
            let off = middle(turns(self.surface, self.forward, face, &points(face)));
            bend >= BENT * off.max(NOISE)
        })
    }

    /// Where the faces begin and end along an axis, how many degrees around
    /// it their triangles cover, and whether they end straight across the
    /// axis on both sides.
    fn extent(&self, centre: P, axis: P) -> (f64, f64, f64, bool) {
        let (x, y) = across_axis(axis);
        // height and angle
        let place = |p: P| {
            let (h, across, _) = around(p, centre, axis);
            let angle = dot(across, y).atan2(dot(across, x)).to_degrees();
            (h, angle.rem_euclid(360.0))
        };
        let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
        let mut spans = Vec::new();
        let mut sides = Vec::new();
        for face in &self.faces {
            let points = points(face);
            let at: Vec<(f64, f64)> = points.iter().map(|&p| place(p)).collect();
            for t in &face.triangles {
                let corners = t.map(|k| at.get(k as usize).copied().unwrap_or_default());
                for (h, _) in corners {
                    low = low.min(h);
                    high = high.max(h);
                }
                spans.push(span(corners.map(|c| c.1)));
            }
            sides.extend(
                border(face, &points)
                    .into_iter()
                    .map(|side| side.map(place)),
            );
        }
        if low > high {
            return (0.0, 0.0, 0.0, false);
        }
        let turn = covered(spans);
        // from the points of the mesh: without the noise of `f32`
        let (low, high) = (tenth_micron(low), tenth_micron(high));
        let straight = |end: f64| {
            let there =
                |side: &&[(f64, f64); 2]| side.iter().all(|(h, _)| (h - end).abs() <= TOLERANCE);
            let along = sides.iter().filter(there);
            covered(along.map(|&[a, b]| span([a.1, b.1, b.1])).collect()) >= turn - END_GAP
        };
        (low, high, turn, straight(low) && straight(high))
    }
}

/// Two unit vectors across an axis.
fn across_axis(axis: P) -> (P, P) {
    let helper = if axis[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let x = unit(cross(axis, helper));
    (x, cross(axis, x))
}

/// The part of the turn a triangle covers, from its corners' angles (0 to
/// 360): the turn without the largest gap between them. The end can be
/// beyond 360.
fn span(mut angles: [f64; 3]) -> (f64, f64) {
    angles.sort_by(f64::total_cmp);
    let [a, b, c] = angles;
    let gaps = [
        (b - a, (b, a + 360.0)),
        (c - b, (c, b + 360.0)),
        (a + 360.0 - c, (a, c)),
    ];
    let widest = gaps.iter().max_by(|x, y| x.0.total_cmp(&y.0));
    widest.map_or((a, c), |gap| gap.1)
}

/// Degrees covered by the spans together, at most 360.
fn covered(spans: Vec<(f64, f64)>) -> f64 {
    let mut parts = Vec::with_capacity(spans.len() + 1);
    for (from, to) in spans {
        if to > 360.0 {
            parts.push((from, 360.0));
            parts.push((0.0, to - 360.0));
        } else {
            parts.push((from, to));
        }
    }
    parts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut total, mut end) = (0.0, 0.0f64);
    for (from, to) in parts {
        total += (to - from.max(end)).max(0.0);
        end = end.max(to);
    }
    total
}

/// Without the noise of the conversion from centimetres.
fn round(v: f64) -> f64 {
    let r = (v * 1e9).round() / 1e9;
    // no negative zero
    r + 0.0
}

fn tenth_micron(v: f64) -> f64 {
    (v * 1e4).round() / 1e4
}

fn tidy(p: P) -> P {
    p.map(round)
}

fn add(a: P, b: P) -> P {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn mul(a: P, k: f64) -> P {
    a.map(|c| c * k)
}

fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: P, b: P) -> P {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn length(a: P) -> f64 {
    dot(a, a).sqrt()
}

#[cfg(test)]
mod tests {
    use super::super::{read_document, tests::with_member, PART_GRAPHICS};
    use super::*;
    use crate::invpart::tests::file;

    /// 139 faces, bores of 20, 25 and 35 mm.
    const CTC: &[u8] = include_bytes!(
        "../../../tests/fixtures/cad/nist/ctc-01/inventor-2021/INV_nist_ctc_01_asme1_2021.ipt"
    );
    /// 8 faces: a disc of 63 mm with a hole of 32 mm.
    const FTC: &[u8] = include_bytes!(
        "../../../tests/fixtures/cad/nist/ftc-11/inventor-2021/INV_nist_ftc_11_asme1_2021.ipt"
    );

    fn segment(data: &[u8], name: &str) -> Segment {
        let mut ole = open(data).unwrap();
        invpart::segment_in(&mut ole, "", name, MAX_SEGMENT)
            .unwrap()
            .unwrap()
    }

    /// The solid node and the body nodes of a part.
    fn nodes(data: &[u8]) -> (Vec<u8>, Vec<Vec<u8>>) {
        let segment = segment(data, PART_SOLID);
        let of = |class: u32| -> Vec<Vec<u8>> {
            let all = segment.sections().map(|s| s.unwrap());
            all.filter(|s| s.class == class)
                .map(|s| s.payload.to_vec())
                .collect()
        };
        (of(SOLID_NODE).remove(0), of(BODY_NODE))
    }

    /// A part with the display mesh of one file and the solid of another.
    fn mixed(mesh: &[u8], solid: &[u8]) -> Vec<u8> {
        let graphics = segment(mesh, PART_GRAPHICS);
        let classes = graphics.classes.clone();
        let sections = graphics
            .sections()
            .map(|s| {
                let s = s.unwrap();
                let class = classes.iter().position(|&c| c == s.class).unwrap();
                (u8::try_from(class).unwrap(), s.payload.to_vec())
            })
            .collect();
        let (node, bodies) = nodes(solid);
        let mut stored = vec![(0u8, node)];
        stored.extend(bodies.into_iter().map(|b| (1u8, b)));
        file(
            &[
                (PART_GRAPHICS, &classes, sections),
                (PART_SOLID, &[SOLID_NODE, BODY_NODE], stored),
            ],
            &[],
        )
    }

    #[test]
    fn every_face_of_a_disc_has_its_exact_surface() {
        let found = surfaces(FTC, "").unwrap();
        assert_eq!((found.shown, found.faces.len()), (8, 8));
        // the ranges fill the mesh of the preview without a gap
        let mesh = super::super::read_part(FTC).unwrap();
        assert_eq!(found.triangles, mesh.triangle_count());
        assert_eq!(found.mesh, mesh.fingerprint());
        let mut next = 0;
        // face by face those the mesh names
        let sizes: Vec<usize> = found.faces.iter().map(|&(_, count, _)| count).collect();
        let named: Vec<usize> = mesh.face_sizes.iter().map(|&n| n as usize).collect();
        assert_eq!(sizes, named);
        for (first, count, shape) in &found.faces {
            assert_eq!(*first, next);
            assert!(shape.is_some_and(|shape| shape < found.shapes.len()));
            next += count;
        }
        assert_eq!(next, found.triangles);
        // every edge is a circle between two faces
        assert_eq!((found.edges.len(), found.edges_left_out), (8, 0));
        let mut circles = Vec::new();
        for edge in &found.edges {
            assert_eq!(edge.kind, EdgeKind::Circle);
            assert_eq!(edge.faces.len(), 2);
            assert!(edge.faces.iter().all(|&f| f < found.faces.len()));
            let radius = edge.round.unwrap().radius;
            let around = std::f64::consts::TAU * radius;
            assert!((edge.length.unwrap() - around).abs() < 1e-6);
            circles.push((radius * 100.0).round() / 100.0);
        }
        circles.sort_by(f64::total_cmp);
        assert_eq!(
            circles,
            [16.0, 16.0, 18.96, 19.05, 28.49, 28.58, 31.5, 31.5]
        );
        let mut round = Vec::new();
        for shape in &found.shapes {
            if let Shape::Cylinder {
                radius,
                turn,
                length,
                hollow,
                ..
            } = shape
            {
                assert_eq!(*turn, 360.0);
                assert!(length.is_some_and(|l| (l - 1.5).abs() < 1e-4), "{length:?}");
                round.push((*radius, *hollow));
            }
        }
        round.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(round, [(16.0, true), (31.5, false)]);
    }

    #[test]
    fn the_triangles_of_a_face_lie_on_its_surface() {
        let found = surfaces(FTC, "").unwrap();
        let mesh = super::super::read_part(FTC).unwrap();
        for &(first, count, shape) in &found.faces {
            let Shape::Cylinder {
                origin,
                axis,
                radius,
                ..
            } = found.shapes[shape.unwrap()]
            else {
                continue;
            };
            for &i in &mesh.indices[3 * first..3 * (first + count)] {
                let p = &mesh.positions[3 * i as usize..][..3];
                let p = [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])];
                let (_, _, rho) = around(p, origin, axis);
                // the refined points are close to the cylinder, not on it
                assert!((rho - radius).abs() < 0.05, "{rho} {radius}");
            }
        }
    }

    #[test]
    fn a_step_file_holds_every_face() {
        let text = step(FTC, "", "Ring 'A'").unwrap();
        assert!(text.starts_with("ISO-10303-21;"));
        assert!(text.trim_end().ends_with("END-ISO-10303-21;"));
        assert!(text.contains("PRODUCT('Ring ''A''','Ring ''A'''"));
        assert_eq!(text.matches("=MANIFOLD_SOLID_BREP(").count(), 1);
        assert_eq!(text.matches("=ADVANCED_FACE(").count(), 8);
    }

    #[test]
    fn a_solid_that_is_not_the_one_shown_gives_nothing() {
        // the same bytes put together again are fine …
        let own = mixed(FTC, FTC);
        assert_eq!(surfaces(&own, "").unwrap(), surfaces(FTC, "").unwrap());
        assert_eq!(step(&own, "", "a").unwrap(), step(FTC, "", "a").unwrap());
        // … another solid (as of another model state) is not exported and
        // names no measure
        let other = mixed(FTC, CTC);
        for result in [
            step(&other, "", "a").map(drop),
            surfaces(&other, "").map(drop),
        ] {
            let reason = result.unwrap_err().to_string();
            assert!(reason.contains("differs from its 3D preview"), "{reason}");
        }
    }

    /// A part of a cylinder about the x axis, from x = 0 to `end` (of the
    /// angle), shown from inside.
    fn tube(radius: f64, from: f64, to: f64, end: impl Fn(f64) -> f64) -> Face {
        const STEPS: u32 = 16;
        let mut face = Face {
            solid: true,
            ..Face::default()
        };
        for k in 0..=STEPS {
            let angle = from + (to - from) * f64::from(k) / f64::from(STEPS);
            let (sin, cos) = angle.rem_euclid(360.0).to_radians().sin_cos();
            for x in [0.0, end(angle)] {
                face.points.push(cm([x, radius * cos, radius * sin]));
                face.normals.push([0.0, -cos, -sin]);
            }
            if k > 0 {
                let at = 2 * k;
                face.triangles.push([at - 2, at - 1, at]);
                face.triangles.push([at - 1, at + 1, at]);
            }
        }
        face
    }

    fn cm(p: P) -> [f32; 3] {
        p.map(|c| (c / TO_MM) as f32)
    }

    fn cylinder(at: P, radius: f64) -> Stored {
        Stored::Cone {
            centre: at,
            axis: [1.0, 0.0, 0.0],
            major: [0.0, 1.0, 0.0],
            radius,
            ratio: 1.0,
            sine: 0.0,
            cosine: 1.0,
        }
    }

    /// Two plates of 20 × 20 × 2 mm, 10 mm apart along x, each with a bore of
    /// the given radius about the x axis: the solid, and the faces shown.
    fn plates(bores: [Option<f64>; 2]) -> (Solid, Vec<Face>) {
        let mut solid = Solid::default();
        let mut shown = Vec::new();
        fn edge(solid: &mut Solid, ends: [usize; 2], curve: Curve, inner: [P; 3]) -> (usize, bool) {
            solid.curves.push(curve);
            solid.inner.push(inner);
            solid.edges.push(brep::Edge {
                start: ends[0],
                end: ends[1],
                curve: solid.curves.len() - 1,
                forward: true,
            });
            (solid.edges.len() - 1, true)
        }
        fn line(solid: &mut Solid, a: usize, b: usize) -> (usize, bool) {
            let (from, along) = (solid.points[a], sub(solid.points[b], solid.points[a]));
            let curve = Curve::Line {
                origin: from,
                direction: unit(along),
            };
            let inner = [0.25, 0.5, 0.75].map(|k| add(from, mul(along, k)));
            edge(solid, [a, b], curve, inner)
        }
        fn face(solid: &mut Solid, surface: Stored, forward: bool, loops: Vec<Vec<(usize, bool)>>) {
            solid.surfaces.push(surface);
            solid.faces.push(brep::Face {
                surface: solid.surfaces.len() - 1,
                forward,
                loops: loops.into_iter().map(Loop::Edges).collect(),
                blends: Vec::new(),
                made: Vec::new(),
                matched: Vec::new(),
            });
        }
        let flat = |points: &[P], normal: P, triangles: Vec<[u32; 3]>| Face {
            points: points.iter().map(|&p| cm(p)).collect(),
            normals: vec![normal; points.len()],
            triangles,
            solid: true,
            colour: None,
            body: None,
        };
        let plane = |origin: P, normal: P| Stored::Plane {
            origin,
            normal,
            u: [0.0; 3],
        };
        let corners = [(10.0, 10.0), (-10.0, 10.0), (-10.0, -10.0), (10.0, -10.0)];
        for (x, bore) in [0.0, 10.0].into_iter().zip(bores) {
            let first = solid.points.len();
            let mut rims = Vec::new();
            let mut circles = Vec::new();
            for (side, x) in [x, x + 2.0].into_iter().enumerate() {
                let at = first + 4 * side;
                solid.points.extend(corners.map(|(y, z)| [x, y, z]));
                let rim: Vec<_> = (0..4)
                    .map(|k| line(&mut solid, at + k, at + (k + 1) % 4))
                    .collect();
                rims.push(rim);
            }
            for x in [x, x + 2.0] {
                let Some(radius) = bore else { continue };
                solid.points.push([x, radius, 0.0]);
                let at = solid.points.len() - 1;
                let curve = Curve::Ellipse {
                    centre: [x, 0.0, 0.0],
                    normal: [1.0, 0.0, 0.0],
                    major: [0.0, 1.0, 0.0],
                    radius,
                    ratio: 1.0,
                };
                let inner = [[x, 0.0, radius], [x, -radius, 0.0], [x, 0.0, -radius]];
                circles.push(edge(&mut solid, [at, at], curve, inner));
            }
            for (side, x) in [x, x + 2.0].into_iter().enumerate() {
                let normal = [if side == 0 { -1.0 } else { 1.0 }, 0.0, 0.0];
                let mut loops = vec![rims[side].clone()];
                loops.extend(circles.get(side).map(|&circle| vec![circle]));
                face(&mut solid, plane([x, 0.0, 0.0], normal), true, loops);
                let mut points: Vec<P> = corners.map(|(y, z)| [x, y, z]).to_vec();
                let mut triangles = vec![[0, 1, 2], [0, 2, 3]];
                if let Some(radius) = bore {
                    // four points of the circle belong to each corner; none
                    // is where the edge of the solid begins
                    triangles.clear();
                    for k in 0..16u32 {
                        let angle = (11.25 + 22.5 * f64::from(k)).to_radians();
                        points.push([x, radius * angle.cos(), radius * angle.sin()]);
                        let (corner, next) = (k / 4, (k + 1) % 16);
                        triangles.push([corner, 4 + k, 4 + next]);
                        if k % 4 == 3 {
                            triangles.push([corner, (corner + 1) % 4, 4 + next]);
                        }
                    }
                }
                shown.push(flat(&points, normal, triangles));
            }
            let normals = [
                [0.0, 0.0, 1.0],
                [0.0, -1.0, 0.0],
                [0.0, 0.0, -1.0],
                [0.0, 1.0, 0.0],
            ];
            for (k, normal) in normals.into_iter().enumerate() {
                let [a, b] = [first + k, first + (k + 1) % 4];
                let sides = [line(&mut solid, a, a + 4), line(&mut solid, b, b + 4)];
                let loops = vec![vec![rims[0][k], sides[1], rims[1][k], sides[0]]];
                let points = [a, b, b + 4, a + 4].map(|p| solid.points[p]);
                face(&mut solid, plane(points[0], normal), true, loops);
                shown.push(flat(&points, normal, vec![[0, 1, 2], [0, 2, 3]]));
            }
            if let Some(radius) = bore {
                let loops = circles.iter().map(|&circle| vec![circle]).collect();
                face(&mut solid, cylinder([x, 0.0, 0.0], radius), false, loops);
                let mut wall = tube(radius, 11.25, 371.25, |_| 2.0);
                for p in &mut wall.points {
                    p[0] += (x / TO_MM) as f32;
                }
                shown.push(wall);
            }
        }
        (solid, shown)
    }

    fn refused(solid: Solid, shown: Vec<Face>) -> String {
        compare(solid, shown).map(drop).unwrap_err().to_string()
    }

    #[test]
    fn a_bore_in_the_other_plate_is_another_part() {
        for bores in [[None, None], [Some(4.0), None], [None, Some(4.0)]] {
            let (solid, shown) = plates(bores);
            assert!(compare(solid, shown).is_ok(), "{bores:?}");
        }
        // on the same cylinder and planes, only elsewhere on them
        let (solid, _) = plates([Some(4.0), None]);
        let (_, shown) = plates([None, Some(4.0)]);
        let reason = refused(solid, shown);
        assert!(reason.contains("in 5 of 13 faces"), "{reason}");
        // one face more
        let (solid, _) = plates([Some(4.0), None]);
        let (_, shown) = plates([None, None]);
        assert!(refused(solid, shown).contains("in 1 of 13 faces"));
        // a bore of 8.008 mm is not one of 8 mm
        let (solid, _) = plates([Some(4.004), None]);
        let (_, shown) = plates([Some(4.0), None]);
        assert!(refused(solid, shown).contains("differs"));
    }

    #[test]
    fn the_same_body_twice_fits_twice() {
        let (mut solid, mut shown) = plates([Some(4.0), None]);
        let faces = solid.faces.clone();
        // the plate with the bore has seven faces, the other one six
        solid.solids = vec![(0..7).collect(), (7..13).collect()];
        assert!(!compare(solid.clone(), shown.clone()).unwrap().twice);
        solid.faces.extend(faces.clone());
        shown.extend(shown.clone());
        solid.solids.push((13..20).collect());
        solid.solids.push((20..26).collect());
        let exact = compare(solid, shown).unwrap();
        assert!(exact.twice, "the STEP file has to say so");
        let used: BTreeSet<usize> = exact.on.iter().flatten().copied().collect();
        assert_eq!((exact.on.len(), used.len()), (26, 26), "every face once");
        // one face twice in the solid, another one twice in the mesh
        let (mut solid, mut shown) = plates([Some(4.0), None]);
        solid.faces.push(faces[0].clone());
        shown.push(shown[1].clone());
        assert_eq!(refused(solid, shown), UNSURE);
    }

    /// Faces on the circle of 5 mm about the origin in the plane z = 0, given
    /// by their surface and the direction they run along it; every two of them
    /// are a body with a circle of its own.
    fn on_circles(faces: &[(Stored, bool)]) -> Solid {
        let mut solid = Solid::default();
        for (k, (surface, along)) in faces.iter().enumerate() {
            if k % 2 == 0 {
                solid.points.push([5.0, 0.0, 0.0]);
                solid.curves.push(Curve::Ellipse {
                    centre: [0.0; 3],
                    normal: [0.0, 0.0, 1.0],
                    major: [1.0, 0.0, 0.0],
                    radius: 5.0,
                    ratio: 1.0,
                });
                solid
                    .inner
                    .push([[0.0, 5.0, 0.0], [-5.0, 0.0, 0.0], [0.0, -5.0, 0.0]]);
                solid.edges.push(brep::Edge {
                    start: k / 2,
                    end: k / 2,
                    curve: k / 2,
                    forward: true,
                });
                solid.solids.push(vec![k, k + 1]);
            }
            solid.surfaces.push(surface.clone());
            solid.faces.push(brep::Face {
                surface: k,
                forward: true,
                loops: vec![Loop::Edges(vec![(k / 2, *along)])],
                blends: Vec::new(),
                made: Vec::new(),
                matched: Vec::new(),
            });
        }
        solid
    }

    /// The half of a ball of 5 mm above (`up` 1) or below (-1) the plane
    /// z = 0, seen from outside; or, `flat`, the disc there that faces that
    /// way.
    fn half_ball(up: f64, flat: bool) -> Face {
        const AROUND: u32 = 16;
        const RINGS: u32 = 4;
        let mut face = Face {
            solid: true,
            ..Face::default()
        };
        for ring in 0..=RINGS {
            let share = f64::from(ring) / f64::from(RINGS);
            for k in 0..AROUND {
                let (sin, cos) = (f64::from(k) / f64::from(AROUND) * 360.0)
                    .to_radians()
                    .sin_cos();
                let (height, width) = (share * 90.0).to_radians().sin_cos();
                // the top is one point
                let width = if ring < RINGS { width } else { 0.0 };
                let (p, normal) = if flat {
                    let width = 5.0 * (1.0 - share);
                    ([width * cos, width * sin, 0.0], [0.0, 0.0, up])
                } else {
                    let out = [width * cos, width * sin, up * height];
                    (mul(out, 5.0), out)
                };
                face.points.push(cm(p));
                face.normals.push(normal);
                if ring > 0 {
                    let at = ring * AROUND;
                    let (a, b) = (at - AROUND + k, at - AROUND + (k + 1) % AROUND);
                    let (c, d) = (at + k, at + (k + 1) % AROUND);
                    let pieces = [[a, b, d], [a, d, c]];
                    for [p, q, r] in pieces.into_iter().take(if ring < RINGS { 2 } else { 1 }) {
                        let turned = if up > 0.0 { [p, q, r] } else { [p, r, q] };
                        face.triangles.push(turned);
                    }
                }
            }
        }
        face
    }

    #[test]
    fn halves_of_a_ball_are_told_by_the_faces_beside_them() {
        let ball = Stored::Sphere {
            centre: [0.0; 3],
            pole: [0.0, 0.0, 1.0],
            u: [1.0, 0.0, 0.0],
            radius: 5.0,
            outward: true,
        };
        let disc = |up: f64| Stored::Plane {
            origin: [0.0; 3],
            normal: [0.0, 0.0, up],
            u: [1.0, 0.0, 0.0],
        };
        let (above, below) = (|| half_ball(1.0, false), || half_ball(-1.0, false));
        // a whole ball: both halves fit both, and have one measure
        let solid = on_circles(&[(ball.clone(), true), (ball.clone(), false)]);
        assert!(closed(&solid));
        let exact = compare(solid, vec![below(), above()]).unwrap();
        assert!(exact.on.iter().all(Option::is_some) && !exact.twice);
        let shapes = exact.shapes();
        assert_eq!(shapes.len(), 2);
        assert_eq!(shapes.get(&0), shapes.get(&1));
        assert!(matches!(shapes[&0].1, Shape::Sphere { radius, .. } if radius == 5.0));
        // the upper half twice runs along the circle the same way twice: it is
        // closed only by discs, which both face down
        let twice = [(ball.clone(), true), (ball.clone(), true)];
        assert!(!closed(&on_circles(&twice)));
        let half = [(ball.clone(), true), (disc(-1.0), false)];
        let solid = on_circles(&[half.clone(), half].concat());
        assert!(closed(&solid));
        let (down, up) = (|| half_ball(-1.0, true), || half_ball(1.0, true));
        let exact = compare(solid.clone(), vec![above(), down(), above(), down()]).unwrap();
        assert!(exact.twice);
        // shown are an upper and a lower half, each with its disc
        assert_eq!(refused(solid, vec![above(), down(), below(), up()]), UNSURE);
    }

    /// Straight pieces stand for a spline edge, more of them where it bends:
    /// here a quarter of a circle of 80 mm in one span.
    #[test]
    fn a_long_bent_edge_is_followed_closely() {
        let ends = [[80.0, 0.0, 0.0], [0.0, 80.0, 0.0]];
        let mut solid = Solid::default();
        solid.points.extend(ends);
        solid.curves.push(Curve::Spline {
            degree: 2,
            knots: vec![0.0, 1.0],
            multiplicities: vec![3, 3],
            points: vec![ends[0], [80.0, 80.0, 0.0], ends[1]],
            weights: Some(vec![1.0, std::f64::consts::FRAC_1_SQRT_2, 1.0]),
            closed: false,
            tolerance: 0.0,
        });
        solid.edges.push(brep::Edge {
            start: 0,
            end: 1,
            curve: 0,
            forward: true,
        });
        // a tolerant corner beside the end of the curve
        solid.points[0] = [80.0, -0.02, 0.0];
        let edge = Edge::new(&solid, 0, TOLERANCE);
        assert!(edge.holds(solid.points[0]) && !edge.holds([80.0, 0.0, 0.02]));
        for k in 1..1000 {
            let (sin, cos) = (std::f64::consts::FRAC_PI_2 * f64::from(k) / 1000.0).sin_cos();
            let at = |radius: f64| [radius * cos, radius * sin, 0.0];
            assert!(edge.holds(at(80.0)), "{k}");
            assert!(!edge.holds(at(80.0 + 2.0 * TOLERANCE)), "{k}");
            assert!(!edge.holds(at(80.0 - 2.0 * TOLERANCE)), "{k}");
        }
    }

    /// A square of 3 × 3 points, one of them off its plane.
    #[test]
    fn only_a_border_may_leave_the_surface_with_its_edge() {
        let plane = Stored::Plane {
            origin: [0.0; 3],
            normal: [0.0, 0.0, 1.0],
            u: [1.0, 0.0, 0.0],
        };
        // a straight edge along one side of the square
        let edge = |y: f64, limit: f64| {
            let ends = [[0.0, y, 0.0], [2.0, y, 0.0]];
            Edge {
                round: None,
                line: ends.to_vec(),
                within: frame(ends.into_iter()).map(|around| widened(around, limit)),
                ends,
                inner: [[1.0, y, 0.0]; 3],
                limit,
            }
        };
        let fits = |lifted: u32, by: f64, limits: [f64; 2]| {
            let mut face = Face {
                solid: true,
                ..Face::default()
            };
            for k in 0..9u32 {
                let z = if k == lifted { by } else { 0.0 };
                let (x, y) = (f64::from(k % 3), f64::from(k / 3));
                face.points.push(cm([x, y, z]));
                face.normals.push([0.0, 0.0, 1.0]);
            }
            for k in [0u32, 1, 3, 4] {
                face.triangles.push([k, k + 1, k + 4]);
                face.triangles.push([k, k + 4, k + 3]);
            }
            let at = points(&face);
            let sides = border(&face, &at);
            assert_eq!(sides.len(), 8);
            let edges = [edge(0.0, limits[0]), edge(2.0, limits[1])];
            let edges: Vec<&Edge> = edges.iter().collect();
            Probe::new(&plane, true, TOLERANCE, 10.0).fits(&face, &at, &sides, &edges)
        };
        let (corner, middle) = (0, 4);
        assert!(fits(corner, 0.008, [0.01, TOLERANCE]));
        assert!(
            !fits(corner, 0.008, [TOLERANCE, 0.01]),
            "the inexact edge is on the other side"
        );
        assert!(fits(middle, 0.004, [TOLERANCE; 2]));
        assert!(!fits(middle, 0.008, [0.01; 2]), "inside there is no edge");
    }

    /// A dome over a square of 10 mm, as a net and as triangles.
    fn dome(net_height: f64, shown_height: f64) -> (Stored, Face) {
        // (x, y) of the points of a net of degree 2, and Bernstein's weights
        let at = |i: usize, j: usize| [5.0 * i as f64, 5.0 * j as f64];
        let weights = |t: f64| [(1.0 - t) * (1.0 - t), 2.0 * t * (1.0 - t), t * t];
        let mut points = Vec::new();
        for i in 0..3 {
            for j in 0..3 {
                let [x, y] = at(i, j);
                points.push([x, y, if (i, j) == (1, 1) { net_height } else { 0.0 }]);
            }
        }
        let net = brep::SplineSurface {
            degree: [2, 2],
            knots: [vec![0.0, 1.0], vec![0.0, 1.0]],
            multiplicities: [vec![3, 3], vec![3, 3]],
            count: [3, 3],
            points,
            weights: None,
            closed: [false, false],
            forward: true,
            tolerance: 0.0,
            search: [0, 0],
        };
        let mut face = Face {
            solid: true,
            ..Face::default()
        };
        const STEPS: u32 = 6;
        for i in 0..=STEPS {
            for j in 0..=STEPS {
                let [u, v] = [i, j].map(|k| f64::from(k) / f64::from(STEPS));
                let [[_, a, _], [_, b, _]] = [weights(u), weights(v)];
                // z = 4 h u (1 - u) v (1 - v) and its slopes
                let z = shown_height * a * b;
                let slope = |t: f64, other: f64| shown_height * (2.0 - 4.0 * t) * other / 10.0;
                face.points.push(cm([10.0 * u, 10.0 * v, z]));
                face.normals.push(unit([-slope(u, b), -slope(v, a), 1.0]));
                if i > 0 && j > 0 {
                    let k = i * (STEPS + 1) + j;
                    let [left, below] = [k - 1, k - STEPS - 1];
                    face.triangles.push([below - 1, below, k]);
                    face.triangles.push([below - 1, k, left]);
                }
            }
        }
        (Stored::Spline(net), face)
    }

    #[test]
    fn a_spline_face_with_another_inside_does_not_fit() {
        let fits = |net: f64, shown: f64, forward: bool| {
            let (surface, face) = dome(net, shown);
            let at = points(&face);
            let sides = border(&face, &at);
            assert_eq!(sides.len(), 24);
            Probe::new(&surface, forward, TOLERANCE, 10.0).fits(&face, &at, &sides, &[])
        };
        assert!(fits(4.0, 4.0, true));
        assert!(!fits(4.0, 4.0, false), "seen from behind");
        // the same border, a tenth of a millimetre and less apart inside
        assert!(!fits(4.0, 4.4, true));
        assert!(!fits(4.0, 4.01, true));
        assert!(!fits(4.0, 0.0, true));
    }

    #[test]
    fn a_border_far_away_is_no_candidate() {
        let (solid, shown) = plates([Some(4.0), None]);
        let edges: Vec<Edge> = (0..solid.edges.len())
            .map(|e| Edge::new(&solid, e, TOLERANCE))
            .collect();
        for face in &solid.faces {
            let edges = bounding(face, &edges);
            for shown in &shown {
                let sides = border(shown, &points(shown));
                let far = sides
                    .iter()
                    .map(|side| side.map(|p| add(p, [0.0, 99.0, 0.0])));
                assert!(!Border::new(far.collect()).may_touch(&edges));
                // nothing that fits is lost by the quick look
                let border = Border::new(sides);
                assert!(border.may_touch(&edges) || !bounded(&border.sides, &edges));
            }
        }
        let ball = Border::new(Vec::new());
        assert!(ball.may_touch(&[]), "a whole ball has no border");
        assert!(!ball.may_touch(&edges.iter().collect::<Vec<_>>()));
    }

    #[test]
    fn the_bores_of_two_plates_are_two() {
        let (solid, shown) = plates([Some(4.0), Some(4.0)]);
        let exact = compare(solid, shown).unwrap();
        let shapes = exact.shapes();
        assert_eq!(shapes.len(), 14, "every face has its measure");
        let mut bores: Vec<_> = shapes.values().filter(|(_, s)| round_bore(s)).collect();
        bores.sort_by_key(|(group, _)| *group);
        let at = |x: f64| Shape::Cylinder {
            origin: [x, 0.0, 0.0],
            axis: [1.0, 0.0, 0.0],
            radius: 4.0,
            length: Some(2.0),
            turn: 360.0,
            hollow: true,
        };
        let found: Vec<_> = bores.into_iter().map(|(_, shape)| shape.clone()).collect();
        assert_eq!(found, [at(0.0), at(10.0)]);
    }

    fn round_bore(shape: &Shape) -> bool {
        matches!(shape, Shape::Cylinder { .. })
    }

    /// The shape of a wall seen from inside on a cylinder about the x axis.
    fn shape_of(faces: &[Face], surface: &Stored) -> Option<Shape> {
        let group = Group {
            surface,
            forward: false,
            faces: faces.iter().collect(),
        };
        group.shape()
    }

    #[test]
    fn a_length_is_named_only_between_straight_ends() {
        let on = cylinder([0.0; 3], 4.0);
        let length = |faces: &[Face]| match shape_of(faces, &on) {
            Some(Shape::Cylinder { length, turn, .. }) => (length, turn),
            other => panic!("{other:?}"),
        };
        let straight = |from: f64, to: f64, end: f64| tube(4.0, from, to, move |_| end);
        assert_eq!(length(&[straight(0.0, 360.0, 5.0)]), (Some(5.0), 360.0));
        let halves = [straight(0.0, 180.0, 5.0), straight(180.0, 360.0, 5.0)];
        assert_eq!(length(&halves), (Some(5.0), 360.0));
        // a step half way around, and a slanted end
        let step = [straight(0.0, 180.0, 5.0), straight(180.0, 360.0, 7.0)];
        assert_eq!(length(&step), (None, 360.0));
        let slanted = tube(4.0, 0.0, 360.0, |angle| 5.0 + angle.to_radians().cos());
        assert_eq!(length(&[slanted]), (None, 360.0));
    }

    #[test]
    fn a_nearly_flat_strip_names_no_radius() {
        // 9 mm wide; where the circles touch they are 0.0001 mm apart at most
        let wide = |radius: f64| 9.0f64.atan2(radius).to_degrees() / 2.0;
        let strip = |radius: f64| {
            let half = wide(radius);
            vec![tube(radius, -half, half, |_| 5.0)]
        };
        let on = |radius: f64, shown: f64| cylinder([0.0, shown - radius, 0.0], radius);
        let own = shape_of(&strip(1000.0), &on(1000.0, 1000.0));
        assert!(matches!(own, Some(Shape::Cylinder { radius, .. }) if radius == 1000.0));
        let (shown, other) = (strip(1010.0), on(1000.0, 1010.0));
        let probe = Probe::new(&other, false, TOLERANCE, 1010.0);
        assert!(
            probe.fits(&shown[0], &points(&shown[0]), &[], &[]),
            "it does lie there"
        );
        assert_eq!(shape_of(&shown, &other), None);
    }

    #[test]
    fn parts_without_a_solid_say_so() {
        let graphics = segment(FTC, PART_GRAPHICS);
        let classes = graphics.classes.clone();
        let sections: Vec<(u8, Vec<u8>)> = graphics
            .sections()
            .map(|s| {
                let s = s.unwrap();
                let class = classes.iter().position(|&c| c == s.class).unwrap();
                (u8::try_from(class).unwrap(), s.payload.to_vec())
            })
            .collect();
        let none = file(&[(PART_GRAPHICS, &classes, sections)], &[]);
        for result in [
            step(&none, "", "a").map(drop),
            surfaces(&none, "").map(drop),
        ] {
            assert_eq!(result.unwrap_err().to_string(), NO_SOLID);
        }
        assert!(step(b"ISO-10303-21;", "", "a").is_err());
        assert!(step(FTC, "/MemberDocs/none", "a").is_err());
    }

    #[test]
    fn a_model_state_is_measured_in_its_own_shape() {
        // the file itself is another part, of 139 faces
        let data = with_member(CTC.to_vec(), FTC);
        let state = "/MemberDocs/x1";
        let found = surfaces(&data, state).unwrap();
        assert_eq!((found.shown, found.edges.len()), (8, 8));
        let shown = read_document(&data, state).unwrap();
        assert_eq!(found.mesh, shown.fingerprint());
    }

    #[test]
    fn only_solid_bodies_are_taken() {
        let node = |kind: u8, id: i32| {
            let mut d = vec![0u8; 23];
            d[10] = kind;
            d[15..19].copy_from_slice(&id.to_le_bytes());
            d
        };
        assert_eq!(solid_id(&node(0, 463)).unwrap(), Some(463));
        assert_eq!(solid_id(&node(3, 464)).unwrap(), None);
        assert_eq!(solid_id(&node(0, -1)).unwrap(), None);
        assert!(solid_id(&[0; 12]).is_err());
        // Inventor 2008 to 2010
        let mut old = [0u8; 27];
        old[19..23].copy_from_slice(&1993i32.to_le_bytes());
        assert_eq!(solid_id(&old).unwrap(), Some(1993));
    }

    /// The vendored reader may panic on damaged data; what comes out here is
    /// an error, or a solid that still has to match the mesh.
    #[test]
    fn damaged_solids_are_errors_not_panics() {
        let (node, bodies) = nodes(FTC);
        let ids: Vec<i32> = bodies.iter().filter_map(|b| solid_id(b).unwrap()).collect();
        let shown = shown_faces(&mut open(FTC).unwrap(), "").unwrap();
        let check = |damaged: &[u8]| {
            let Ok(solid) = solid_of(damaged, &ids) else {
                return;
            };
            if let Ok(Ok(exact)) = guarded(|| compare(solid, shown.clone())) {
                let _ = guarded(|| exact.shapes());
                let _ = guarded(|| autodesk_brep::step::write(&exact.solid, "a"));
            }
        };
        for part in 0..64 {
            check(&node[..node.len() * part / 64]);
        }
        let mut damaged = node.clone();
        for k in 0..192 {
            let at = node.len() * k / 192;
            for value in [0x00, 0xFF, node[at] ^ 0x01] {
                damaged[at] = value;
                check(&damaged);
            }
            damaged[at] = node[at];
        }
        assert!(solid_of(&node, &ids).is_ok(), "the undamaged one is read");
    }

    #[test]
    fn cylinders_are_one_only_in_the_same_place() {
        let cylinder = |y: f64, radius: f64| cylinder([0.0, y, 0.0], radius);
        assert!(same(&cylinder(0.0, 5.0), &cylinder(0.0, 5.0)));
        assert!(!same(&cylinder(0.0, 5.0), &cylinder(0.0, 5.001)));
        assert!(!same(&cylinder(0.0, 5.0), &cylinder(0.01, 5.0)));
        let ball = Stored::Sphere {
            centre: [0.0; 3],
            pole: [0.0, 0.0, 1.0],
            u: [1.0, 0.0, 0.0],
            radius: 5.0,
            outward: true,
        };
        assert!(!same(&cylinder(0.0, 5.0), &ball));
        assert!(same(&ball, &ball));
    }

    #[test]
    fn a_cone_described_from_another_place_is_the_same() {
        let cone = |z: f64, turned: bool| {
            let slope = 0.5f64;
            let k = 1.0 / (1.0 + slope * slope).sqrt();
            Stored::Cone {
                centre: [0.0, 0.0, z],
                axis: [0.0, 0.0, if turned { -1.0 } else { 1.0 }],
                major: [1.0, 0.0, 0.0],
                radius: 5.0 + slope * z,
                ratio: 1.0,
                sine: if turned { -slope * k } else { slope * k },
                cosine: k,
            }
        };
        assert!(same(&cone(0.0, false), &cone(4.0, false)));
        assert!(same(&cone(0.0, false), &cone(4.0, true)));
        let p = [7.0, 0.0, 4.0];
        let (off, normal) = distance(&cone(0.0, false), p).unwrap();
        assert!(off < 1e-12);
        let (_, other) = distance(&cone(4.0, true), p).unwrap();
        assert!(length(sub(normal.unwrap(), other.unwrap())) < 1e-12);
    }

    #[test]
    fn the_turn_of_a_bore_is_added_up() {
        assert_eq!(span([10.0, 30.0, 20.0]), (10.0, 30.0));
        assert_eq!(span([350.0, 5.0, 355.0]), (350.0, 365.0));
        assert_eq!(covered(vec![(0.0, 90.0), (45.0, 180.0)]), 180.0);
        assert_eq!(covered(vec![(350.0, 370.0), (0.0, 20.0)]), 30.0);
        assert_eq!(covered(vec![(0.0, 200.0), (180.0, 380.0)]), 360.0);
        assert_eq!(covered(Vec::new()), 0.0);
    }
}
