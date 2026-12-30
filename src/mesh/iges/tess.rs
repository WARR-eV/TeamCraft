//! One face: its boundary in the parameters of the surface (also across the
//! seam and the poles of closed surfaces), ear clipping there, then interior
//! edges are halved until the triangles lie close to the surface.

use std::collections::HashMap;

use anyhow::{anyhow, bail, Result};

use super::curve::{add, len, mul, sub, P3};
use super::surface::Surface;
use crate::mesh::earcut::earcut;

/// Most boundary points of one face.
const MAX_BOUNDARY: usize = 20_000;
/// Refinement of a face stops at this many triangles.
const MAX_FACE_TRIANGLES: usize = 40_000;

/// A boundary point: where it is in the parameter plane and in space.
#[derive(Clone, Copy, Debug)]
struct Corner {
    uv: [f64; 2],
    at: P3,
}

/// One closed boundary, the first point not repeated at the end.
pub(super) enum Bound {
    /// Points of a curve in space.
    Points(Vec<P3>),
    /// Points given in the parameters of the surface.
    Parameters(Vec<[f64; 2]>),
}

/// Around which parameter of a closed surface a boundary goes once, and in
/// which direction (1 or −1).
type Winding = (usize, f64);

/// The triangles of one face.
#[derive(Default)]
pub(super) struct Patch {
    pub points: Vec<P3>,
    pub triangles: Vec<[u32; 3]>,
}

struct Face<'a> {
    surface: &'a Surface,
    tol: f64,
    reach: f64,
}

/// The value equal to `x` modulo `period` that is nearest to `near`.
fn near(x: f64, near: f64, period: f64) -> f64 {
    near + (x - near + period / 2.0).rem_euclid(period) - period / 2.0
}

fn axis(uv: [f64; 2], k: usize) -> f64 {
    uv.get(k).copied().unwrap_or(0.0)
}

fn with_axis(mut uv: [f64; 2], k: usize, value: f64) -> [f64; 2] {
    if let Some(v) = uv.get_mut(k) {
        *v = value;
    }
    uv
}

/// Twice the signed area of a loop.
fn area(ring: &[Corner]) -> f64 {
    let mut sum = 0.0;
    let mut last = ring.last().map_or([0.0; 2], |c| c.uv);
    for c in ring {
        sum += last[0] * c.uv[1] - c.uv[0] * last[1];
        last = c.uv;
    }
    sum
}

fn mean(ring: &[Corner], k: usize) -> f64 {
    ring.iter().map(|c| axis(c.uv, k)).sum::<f64>() / ring.len().max(1) as f64
}

fn inside(point: [f64; 2], ring: &[Corner]) -> bool {
    let [x, y] = point;
    let mut odd = false;
    let mut last = ring.last().map_or([0.0; 2], |c| c.uv);
    for c in ring {
        let [x0, y0] = c.uv;
        let [x1, y1] = last;
        if (y0 > y) != (y1 > y) && x < x0 + (y - y0) / (y1 - y0) * (x1 - x0) {
            odd = !odd;
        }
        last = c.uv;
    }
    odd
}

impl Face<'_> {
    fn corner(&self, uv: [f64; 2]) -> Corner {
        Corner {
            uv,
            at: self.surface.eval(uv),
        }
    }

    /// Whether the line along which parameter `k` runs through `uv` is a
    /// single point (a pole).
    fn degenerate(&self, k: usize, uv: [f64; 2]) -> bool {
        let Some([a, b]) = self.surface.domain.get(k).copied().flatten() else {
            return false;
        };
        let first = self.surface.eval(with_axis(uv, k, a));
        [0.31, 0.67].iter().all(|f| {
            let other = self.surface.eval(with_axis(uv, k, a + (b - a) * f));
            len(sub(other, first)) < 0.1 * self.tol
        })
    }

    /// The points strictly between two parameters on the straight line that
    /// joins them, as many as the surface needs. The same points come out of
    /// both directions.
    fn between(&self, a: Corner, b: Corner, depth: usize, out: &mut Vec<Corner>) {
        let m = self.corner([0.5 * (a.uv[0] + b.uv[0]), 0.5 * (a.uv[1] + b.uv[1])]);
        let off = len(sub(m.at, mul(add(a.at, b.at), 0.5)));
        if depth < 2 || (depth < 8 && off > self.tol) {
            self.between(a, m, depth + 1, out);
            out.push(m);
            self.between(m, b, depth + 1, out);
        }
    }

    /// The parameter `k` after a pole, where the loop is known to run
    /// counterclockwise against the surface normal (IGES 5.3 §4.145): on the
    /// line of the pole it goes one way only, so that a seam is met once on
    /// each side.
    fn past_pole(&self, k: usize, at: Corner, from: f64, to: f64) -> f64 {
        let Some(period) = self.surface.period.get(k).copied().flatten() else {
            return to;
        };
        let other = 1 - k.min(1);
        // a cone's apex is below the rest of the surface
        let top = self
            .surface
            .domain
            .get(other)
            .copied()
            .flatten()
            .is_some_and(|[a, b]| axis(at.uv, other) > 0.5 * (a + b));
        let direction = if top == (k == 0) { -1.0 } else { 1.0 };
        let mut step = (direction * (to - from)).rem_euclid(period);
        if step < 1e-6 * period {
            step = period;
        }
        from + direction * step
    }

    /// A boundary in parameters. `oriented`: the face is on the
    /// left of the boundary.
    fn ring(&self, bound: &Bound, oriented: bool) -> Result<(Vec<Corner>, Option<Winding>)> {
        let mut ring: Vec<Corner> = Vec::new();
        match bound {
            Bound::Parameters(uvs) => {
                let corners: Vec<Corner> = uvs.iter().map(|&uv| self.corner(uv)).collect();
                for (i, &c) in corners.iter().enumerate() {
                    ring.push(c);
                    if let Some(&next) = corners.get((i + 1) % corners.len()) {
                        self.between(c, next, 0, &mut ring);
                    }
                    if ring.len() > MAX_BOUNDARY {
                        bail!("An IGES face has too many boundary points.");
                    }
                }
            }
            Bound::Points(points) => {
                if points.len() > MAX_BOUNDARY {
                    bail!("An IGES face has too many boundary points.");
                }
                let mut hint = None;
                let mut found = Vec::with_capacity(points.len());
                for &p in points {
                    let uv = self
                        .surface
                        .invert(p, hint, self.reach)
                        .ok_or_else(|| anyhow!("An IGES boundary does not lie on its surface."))?;
                    hint = Some(uv);
                    let pole = [0usize, 1].into_iter().find(|&k| self.degenerate(k, uv));
                    found.push((Corner { uv, at: p }, pole));
                }
                // a pole has no parameter of its own: start somewhere else
                let start = found.iter().position(|f| f.1.is_none()).unwrap_or(0);
                found.rotate_left(start);
                let mut pole: Option<(usize, Corner)> = None;
                for (mut c, degenerate) in found {
                    if let Some(k) = degenerate {
                        let before = ring.last().map_or(axis(c.uv, k), |l| axis(l.uv, k));
                        c.uv = with_axis(c.uv, k, before);
                        pole = Some((k, c));
                        ring.push(c);
                        continue;
                    }
                    if let Some(last) = ring.last().copied() {
                        for k in 0..2 {
                            if let Some(period) = self.surface.period.get(k).copied().flatten() {
                                c.uv = with_axis(
                                    c.uv,
                                    k,
                                    near(axis(c.uv, k), axis(last.uv, k), period),
                                );
                            }
                        }
                    }
                    if let Some((k, mut p)) = pole.take() {
                        if oriented {
                            let from = axis(p.uv, k);
                            let to = self.past_pole(k, p, from, axis(c.uv, k));
                            for i in 1..8 {
                                let u = from + (to - from) * f64::from(i) / 8.0;
                                ring.push(self.corner(with_axis(p.uv, k, u)));
                            }
                            c.uv = with_axis(c.uv, k, to);
                        }
                        p.uv = with_axis(p.uv, k, axis(c.uv, k));
                        ring.push(p);
                    }
                    ring.push(c);
                }
                if let (Some((k, mut p)), Some(first)) = (pole, ring.first().copied()) {
                    p.uv = with_axis(p.uv, k, axis(first.uv, k));
                    ring.push(p);
                }
            }
        }
        let (Some(&first), Some(&last)) = (ring.first(), ring.last()) else {
            bail!("An IGES boundary is empty.");
        };
        let mut wound = None;
        for k in 0..2 {
            let Some(period) = self.surface.period.get(k).copied().flatten() else {
                continue;
            };
            let closing = near(axis(first.uv, k), axis(last.uv, k), period);
            let turns = ((closing - axis(first.uv, k)) / period).round();
            if turns != 0.0 {
                if turns.abs() != 1.0 || wound.is_some() {
                    bail!("An IGES boundary winds more than once around its surface.");
                }
                wound = Some((k, turns));
                ring.push(Corner {
                    uv: with_axis(first.uv, k, closing),
                    at: first.at,
                });
            }
        }
        Ok((ring, wound))
    }

    /// The boundary of the whole parameter rectangle.
    fn rectangle(&self) -> Result<Vec<Corner>> {
        let [Some([u0, u1]), Some([v0, v1])] = self.surface.domain else {
            bail!("An IGES surface without boundary has no end.");
        };
        let corners = [[u0, v0], [u1, v0], [u1, v1], [u0, v1]].map(|uv| self.corner(uv));
        let mut ring = Vec::new();
        for (a, b) in [(0, 1), (1, 2), (2, 3), (3, 0)] {
            if let (Some(&a), Some(&b)) = (corners.get(a), corners.get(b)) {
                ring.push(a);
                self.between(a, b, 0, &mut ring);
            }
        }
        Ok(ring)
    }

    /// The side of the parameter `other` = 1 − `k` on which the face lies of
    /// a boundary that runs towards `turns` along `k`: the face is on the
    /// left, seen against the normal of the surface.
    fn side(k: usize, turns: f64) -> f64 {
        let order = if k == 0 { 1.0 } else { -1.0 };
        turns * order
    }

    /// Cuts a face that goes around a closed surface open along a seam.
    fn open_up(&self, mut wound: Vec<(Vec<Corner>, usize, f64)>) -> Result<Vec<Corner>> {
        let second = if wound.len() == 2 { wound.pop() } else { None };
        let (Some((mut ring, k, turns)), true) = (wound.pop(), wound.is_empty()) else {
            bail!("An IGES face goes around its surface in a way that is not read.");
        };
        let other = 1 - k.min(1);
        let period = self
            .surface
            .period
            .get(k)
            .copied()
            .flatten()
            .ok_or_else(|| anyhow!("An IGES face winds around an open surface."))?;
        if turns < 0.0 {
            ring.reverse();
        }
        let (Some(&start), Some(&end)) = (ring.first(), ring.last()) else {
            bail!("An IGES boundary is empty.");
        };
        let side = Self::side(k, turns);
        if let Some((mut back, k2, turns2)) = second {
            if k2 != k {
                bail!("An IGES face winds around its surface in two directions.");
            }
            if turns2 > 0.0 {
                back.reverse();
            }
            let first = back.first().copied().unwrap_or(end);
            let along = near(axis(first.uv, k), axis(end.uv, k), period) - axis(first.uv, k);
            let across = match self.surface.period.get(other).copied().flatten() {
                Some(p) => {
                    let gap = (side * (mean(&back, other) - mean(&ring, other))).rem_euclid(p);
                    mean(&ring, other) + side * gap - mean(&back, other)
                }
                None => 0.0,
            };
            for c in &mut back {
                c.uv = with_axis(c.uv, k, axis(c.uv, k) + along);
                c.uv = with_axis(c.uv, other, axis(c.uv, other) + across);
            }
            let (Some(&from), Some(&to)) = (back.first(), back.last()) else {
                bail!("An IGES boundary is empty.");
            };
            self.between(end, from, 0, &mut ring);
            ring.extend(back);
            self.between(to, start, 0, &mut ring);
            return Ok(ring);
        }
        // one boundary only: the face reaches a pole
        let level = axis(start.uv, other);
        let mut poles: Vec<f64> = Vec::new();
        if let Some([a, b]) = self.surface.domain.get(other).copied().flatten() {
            if self.surface.period.get(other).copied().flatten().is_none() {
                poles.extend(
                    [a, b]
                        .into_iter()
                        .filter(|&v| self.degenerate(k, with_axis(start.uv, other, v))),
                );
            }
        } else if k == 0 {
            poles.extend(self.surface.apex());
        }
        if poles.len() > 1 {
            poles.retain(|&v| (v - level) * side > 0.0);
        }
        let &[pole] = poles.as_slice() else {
            bail!("An IGES face goes around its surface and has no end.");
        };
        let top = self.corner(with_axis(end.uv, other, pole));
        let bottom = self.corner(with_axis(start.uv, other, pole));
        self.between(end, top, 0, &mut ring);
        ring.push(top);
        for i in 1..8 {
            let u = axis(end.uv, k) - period * f64::from(i) / 8.0;
            ring.push(self.corner(with_axis(top.uv, k, u)));
        }
        ring.push(bottom);
        self.between(bottom, start, 0, &mut ring);
        Ok(ring)
    }

    /// The outer boundary (the largest) followed by the holes inside it.
    fn rings(&self, bounds: &[Bound], whole: bool, oriented: bool) -> Result<Vec<Vec<Corner>>> {
        let mut closed = Vec::new();
        let mut wound = Vec::new();
        for bound in bounds {
            let (ring, turns) = self.ring(bound, oriented)?;
            match turns {
                Some((k, turns)) => wound.push((ring, k, turns)),
                None => closed.push(ring),
            }
        }
        let outer = if !wound.is_empty() {
            self.open_up(wound)?
        } else if whole || closed.is_empty() {
            self.rectangle()?
        } else {
            let largest = closed
                .iter()
                .enumerate()
                .max_by(|a, b| area(a.1).abs().total_cmp(&area(b.1).abs()))
                .map_or(0, |(i, _)| i);
            closed.remove(largest)
        };
        let mut rings = vec![outer];
        for mut hole in closed {
            for k in 0..2 {
                if let Some(period) = self.surface.period.get(k).copied().flatten() {
                    let middle = rings.first().map_or(0.0, |r| mean(r, k));
                    let shift = near(mean(&hole, k), middle, period) - mean(&hole, k);
                    for c in &mut hole {
                        c.uv = with_axis(c.uv, k, axis(c.uv, k) + shift);
                    }
                }
            }
            let held = hole
                .first()
                .zip(rings.first())
                .is_some_and(|(c, outer)| inside(c.uv, outer));
            if held {
                rings.push(hole);
            }
        }
        Ok(rings)
    }

    /// How long one step of each parameter is, around the boundary.
    fn metric(&self, ring: &[Corner]) -> [f64; 2] {
        if self.surface.is_plane() {
            return [1.0, 1.0];
        }
        let mut sum = [0.0; 2];
        let step = (ring.len() / 16).max(1);
        let middle = [mean(ring, 0), mean(ring, 1)];
        for c in ring.iter().step_by(step) {
            let uv = [0.5 * (c.uv[0] + middle[0]), 0.5 * (c.uv[1] + middle[1])];
            let [su, sv] = self.surface.tangents(uv);
            sum[0] += len(su);
            sum[1] += len(sv);
        }
        let n = ring.iter().step_by(step).count().max(1) as f64;
        sum.map(|s| (s / n).max(1e-9))
    }

    /// Halves the interior edges that are too far from the surface.
    fn refine(
        &self,
        corners: &mut Vec<Corner>,
        mut tris: Vec<[usize; 3]>,
        scale: [f64; 2],
    ) -> Vec<[usize; 3]> {
        let mut edges = delaunay(&mut tris, &plane(corners, scale));
        if self.surface.is_plane() {
            return tris;
        }
        for _ in 0..10 {
            if tris.len() >= MAX_FACE_TRIANGLES {
                break;
            }
            let mut middles: HashMap<Edge, Option<usize>> = HashMap::new();
            let mut next = Vec::with_capacity(tris.len());
            let mut split = false;
            for &[a, b, c] in &tris {
                let mids = [(a, b), (b, c), (c, a)].map(|(a, b)| {
                    let e = edge(a, b);
                    *middles.entry(e).or_insert_with(|| {
                        if edges.get(&e).map(Vec::len) != Some(2) {
                            return None;
                        }
                        let (p, q) = (*corners.get(e.0)?, *corners.get(e.1)?);
                        let m = self.corner([0.5 * (p.uv[0] + q.uv[0]), 0.5 * (p.uv[1] + q.uv[1])]);
                        let off = len(sub(m.at, mul(add(p.at, q.at), 0.5)));
                        // also edges whose ends meet across the seam of a closed surface
                        if off <= self.tol {
                            return None;
                        }
                        corners.push(m);
                        Some(corners.len() - 1)
                    })
                });
                split |= mids.iter().any(Option::is_some);
                match mids {
                    [None, None, None] => next.push([a, b, c]),
                    [Some(x), None, None] => next.extend([[a, x, c], [x, b, c]]),
                    [None, Some(y), None] => next.extend([[b, y, a], [y, c, a]]),
                    [None, None, Some(z)] => next.extend([[c, z, b], [z, a, b]]),
                    [Some(x), Some(y), None] => next.extend([[x, b, y], [a, x, y], [a, y, c]]),
                    [None, Some(y), Some(z)] => next.extend([[y, c, z], [b, y, z], [b, z, a]]),
                    [Some(x), None, Some(z)] => next.extend([[z, a, x], [c, z, x], [c, x, b]]),
                    [Some(x), Some(y), Some(z)] => {
                        next.extend([[a, x, z], [x, b, y], [z, y, c], [x, y, z]]);
                    }
                }
            }
            tris = next;
            if !split {
                break;
            }
            edges = delaunay(&mut tris, &plane(corners, scale));
        }
        tris
    }
}

/// The corners in the parameter plane, both directions of one scale.
fn plane(corners: &[Corner], scale: [f64; 2]) -> Vec<[f64; 2]> {
    corners
        .iter()
        .map(|c| [c.uv[0] * scale[0], c.uv[1] * scale[1]])
        .collect()
}

/// The two corners of an edge, the smaller number first.
type Edge = (usize, usize);

fn edge(a: usize, b: usize) -> Edge {
    (a.min(b), a.max(b))
}

/// Twice the signed area of a triangle.
fn turn(p: [f64; 2], q: [f64; 2], r: [f64; 2]) -> f64 {
    (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])
}

/// Whether `d` lies in the circle through the counterclockwise triangle
/// `a`, `b`, `c` – by more than rounding: the corners of a grid lie on
/// one circle.
fn in_circle(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> bool {
    let [a, b, c] = [a, b, c].map(|p| [p[0] - d[0], p[1] - d[1]]);
    let (mut sum, mut size) = (0.0, 0.0);
    for (p, q, r) in [(a, b, c), (b, c, a), (c, a, b)] {
        let square = p[0] * p[0] + p[1] * p[1];
        sum += square * (q[0] * r[1] - r[0] * q[1]);
        size += square * ((q[0] * r[1]).abs() + (r[0] * q[1]).abs());
    }
    sum > 1e-12 * size
}

/// Turns the edge between two triangles while a corner lies in the circle
/// through the triangle next to it (Lawson): every edge once, then only
/// those around a turned one, because a face goes through here after each
/// refinement. The triangles are counterclockwise. Returns the triangles at
/// each edge.
fn delaunay(tris: &mut [[usize; 3]], plane: &[[f64; 2]]) -> HashMap<Edge, Vec<usize>> {
    let at = |i: usize| plane.get(i).copied().unwrap_or_default();
    let mut edges: HashMap<Edge, Vec<usize>> = HashMap::with_capacity(tris.len() * 2);
    // in the order of the triangles, so that the result is always the same
    let mut open: Vec<Edge> = Vec::new();
    for (i, &[a, b, c]) in tris.iter().enumerate() {
        for e in [edge(a, b), edge(b, c), edge(c, a)] {
            let owners = edges.entry(e).or_default();
            owners.push(i);
            if owners.len() == 2 {
                open.push(e);
            }
        }
    }
    let mut left = 32 * tris.len();
    while let Some(e) = open.pop() {
        let Some(&[i, j]) = edges.get(&e).map(Vec::as_slice) else {
            continue;
        };
        let (Some(&first), Some(&second)) = (tris.get(i), tris.get(j)) else {
            continue;
        };
        let third = |t: [usize; 3]| t.into_iter().find(|&v| v != e.0 && v != e.1);
        let (Some(c), Some(d)) = (third(first), third(second)) else {
            continue;
        };
        // first = a, b, c and second = b, a, d
        let [x, y, z] = first;
        let (a, b) = if [(x, y), (y, z), (z, x)].contains(&e) {
            e
        } else {
            (e.1, e.0)
        };
        let (pa, pb, pc, pd) = (at(a), at(b), at(c), at(d));
        if !in_circle(pa, pb, pc, pd)
            || turn(pa, pd, pc) <= 0.0
            || turn(pd, pb, pc) <= 0.0
            || edges.contains_key(&edge(c, d))
        {
            continue;
        }
        if left == 0 {
            break;
        }
        left -= 1;
        for (k, t) in [(i, [a, d, c]), (j, [d, b, c])] {
            if let Some(slot) = tris.get_mut(k) {
                *slot = t;
            }
        }
        for (moved, old, new) in [(edge(b, c), i, j), (edge(a, d), j, i)] {
            let owners = edges.get_mut(&moved).into_iter().flatten();
            for owner in owners.filter(|o| **o == old) {
                *owner = new;
            }
        }
        edges.remove(&e);
        edges.insert(edge(c, d), vec![i, j]);
        open.extend([edge(b, c), edge(c, a), edge(a, d), edge(d, b)]);
    }
    edges
}

/// The triangles of the face of `surface` inside `bounds`; `whole`: the
/// outer boundary is that of the surface itself. `oriented`: each boundary
/// has the face on its left. `forward`: the normal of the face is that of
/// the surface.
pub(super) fn face(
    surface: &Surface,
    bounds: &[Bound],
    whole: bool,
    oriented: bool,
    forward: bool,
    tol: f64,
    reach: f64,
) -> Result<Patch> {
    let face = Face {
        surface,
        tol,
        reach,
    };
    let rings = face.rings(bounds, whole, oriented)?;
    let scale = face.metric(rings.first().map_or(&[][..], Vec::as_slice));
    let mut corners = Vec::new();
    let mut holes = Vec::new();
    for (i, ring) in rings.into_iter().enumerate() {
        if i > 0 {
            holes.push(corners.len());
        }
        corners.extend(ring);
        if corners.len() > MAX_BOUNDARY {
            bail!("An IGES face has too many boundary points.");
        }
    }
    let plane = plane(&corners, scale);
    // every triangle counterclockwise in the parameter plane
    let mut tris = Vec::new();
    for [a, mut b, mut c] in earcut(&plane, &holes) {
        let at = |i: usize| plane.get(i).copied().unwrap_or_default();
        if turn(at(a), at(b), at(c)) < 0.0 {
            std::mem::swap(&mut b, &mut c);
        }
        tris.push([a, b, c]);
    }
    let tris = face.refine(&mut corners, tris, scale);
    let mut patch = Patch {
        points: corners.iter().map(|c| c.at).collect(),
        triangles: Vec::new(),
    };
    let weld = 1e-3 * tol;
    for [a, b, c] in tris {
        let at = |i: usize| patch.points.get(i).copied().unwrap_or_default();
        let (p, q, r) = (at(a), at(b), at(c));
        // edges that collapse into a pole leave no triangle
        if len(sub(p, q)) <= weld || len(sub(q, r)) <= weld || len(sub(r, p)) <= weld {
            continue;
        }
        let [a, b, c] = [a, b, c].map(u32::try_from);
        let (a, b, c) = (a?, b?, c?);
        patch
            .triangles
            .push(if forward { [a, b, c] } else { [a, c, b] });
    }
    if patch.triangles.is_empty() {
        bail!("An IGES face could not be tessellated.");
    }
    Ok(patch)
}
