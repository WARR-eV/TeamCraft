//! IGES 5.3 (fixed ASCII form) for the 3D preview: manifold solid B-rep
//! objects (186 with 514, 510, 508, 504, 502), trimmed (144) and bounded
//! (143, 141) surfaces, bounded planes (108) and free surfaces, subfigure
//! instances (308, 408), colours (directory number or 314) and the unit of
//! the global section. Coordinates come out in millimetres.
//!
//! * `file`: the sections, directory entries and parameters;
//! * `curve`: matrices (124) and the curves 100, 102, 104, 110, 126;
//! * `surface`: 108, 118, 120, 122, 128, 190–198;
//! * `tess`: one face from its boundaries.
//!
//! Faces that cannot be read are left out and counted ([`Mesh::faces`]).
//! Names (406 form 15, labels) are not carried: the preview mesh has none.

mod curve;
mod file;
mod surface;
mod tess;

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use anyhow::{anyhow, bail, Result};

use self::curve::{cross, dot, len, sub, Affine, Curve, MAX_DEPTH, P3};
use self::file::{File, Params};
use self::surface::Surface;
use self::tess::{Bound, Patch};
use super::{check_triangles, Mesh, MAX_TRIANGLES};

/// Curves and surfaces read for one file, repeats included.
const MAX_GEOMETRY: usize = 1_000_000;
/// Entities placed through subfigures.
const MAX_ENTITIES: usize = 2_000_000;
/// Faces and instances of one preview.
const MAX_FACES: usize = 200_000;
/// Colour of faces without one where others have one.
const NEUTRAL: [u8; 3] = [176, 188, 200];
/// Largest distance of the triangles from the surface, of the model size.
const CHORD: f64 = 0.001;

/// Entities that are faces or solids but are not read: they count as left out.
const UNREAD: [i64; 13] = [
    114, 140, 150, 152, 154, 156, 158, 160, 162, 164, 168, 180, 184,
];

struct Reader<'a> {
    file: File<'a>,
    /// Vertex and edge lists, read once.
    lists: HashMap<usize, Rc<Params>>,
    /// Points of the edges read so far: both faces get the same ones.
    edges: HashMap<(i64, i64), Rc<Vec<P3>>>,
    budget: usize,
    tol: f64,
    reach: f64,
}

/// A face of the model: its triangles and its colour.
struct Shown {
    patch: Patch,
    color: Option<[u8; 4]>,
}

/// The entities a preview starts from, with where subfigures put them.
struct Items {
    list: Vec<(usize, Affine)>,
    members: HashSet<usize>,
    used: HashSet<usize>,
    /// Entities placed so far: subfigures can name each other many times.
    visits: usize,
}

impl Reader<'_> {
    fn list(&mut self, pointer: i64, kind: i64) -> Result<(usize, Rc<Params>)> {
        let index = self.file.index(pointer)?;
        if self.file.entry(index).kind != kind {
            bail!("An IGES edge or vertex pointer names the wrong entity.");
        }
        if let Some(p) = self.lists.get(&index) {
            return Ok((index, p.clone()));
        }
        let p = Rc::new(self.file.params(index)?);
        self.lists.insert(index, p.clone());
        Ok((index, p))
    }

    /// Vertex `n` (from 1) of the vertex list (502) at `pointer`.
    fn vertex(&mut self, pointer: i64, n: i64) -> Result<P3> {
        let (index, p) = self.list(pointer, 502)?;
        let at = usize::try_from(n)
            .ok()
            .and_then(|n| n.checked_sub(1))
            .filter(|&n| n < p.0.len() / 3)
            .ok_or_else(|| anyhow!("An IGES vertex number is out of range."))?;
        let place = Affine::of(&self.file, self.file.entry(index).matrix)?;
        Ok(place.point(p.point(1 + 3 * at)?))
    }

    /// The points of edge `n` (from 1) of the edge list (504) at `pointer`,
    /// from its start vertex to its end vertex.
    fn edge(&mut self, pointer: i64, n: i64) -> Result<Rc<Vec<P3>>> {
        if let Some(points) = self.edges.get(&(pointer, n)) {
            return Ok(points.clone());
        }
        let (_, p) = self.list(pointer, 504)?;
        let at = usize::try_from(n)
            .ok()
            .and_then(|n| n.checked_sub(1))
            .filter(|&n| n < p.0.len() / 5)
            .ok_or_else(|| anyhow!("An IGES edge number is out of range."))?;
        let at = 1 + 5 * at;
        let curve = Curve::read(&self.file, p.int(at)?, &mut self.budget, 0)?;
        let start = self.vertex(p.int(at + 1)?, p.int(at + 2)?)?;
        let end = self.vertex(p.int(at + 3)?, p.int(at + 4)?)?;
        let mut points = curve.sample(self.tol)?;
        let off = |points: &[P3], a: P3, b: P3| {
            points.first().map_or(0.0, |&p| len(sub(p, a)))
                + points.last().map_or(0.0, |&p| len(sub(p, b)))
        };
        if off(&points, end, start) < off(&points, start, end) {
            points.reverse();
        }
        if let Some(p) = points.first_mut() {
            *p = start;
        }
        if let Some(p) = points.last_mut() {
            *p = end;
        }
        let points = Rc::new(points);
        self.edges.insert((pointer, n), points.clone());
        Ok(points)
    }

    /// A loop (508): uses of edges, or of vertices where an edge is a point.
    fn edge_loop(&mut self, pointer: i64) -> Result<Vec<P3>> {
        let index = self.file.index(pointer)?;
        if self.file.entry(index).kind != 508 {
            bail!("An IGES face names a loop that is none.");
        }
        let p = self.file.params(index)?;
        let n = p.count(0, 5)?;
        let mut at = 1;
        let mut out: Vec<P3> = Vec::new();
        for _ in 0..n {
            let kind = p.int(at)?;
            let (list, number) = (p.int(at + 1)?, p.int(at + 2)?);
            let forward = p.int(at + 3)? != 0;
            // parameter space curves of this use: (isoparametric flag, curve)
            let curves = p.count(at + 4, 2)?;
            at += 5 + 2 * curves;
            if kind == 1 {
                out.push(self.vertex(list, number)?);
                continue;
            }
            let points = self.edge(list, number)?;
            // the last point of an edge is the first of the next one
            let keep = points.len().saturating_sub(1);
            if forward {
                out.extend(points.iter().take(keep));
            } else {
                out.extend(points.iter().rev().take(keep));
            }
            if out.len() > 100_000 {
                bail!("An IGES loop has too many points.");
            }
        }
        Ok(out)
    }

    /// A face (510): surface, loop count, outer loop flag, loops.
    fn brep_face(&mut self, index: usize, forward: bool) -> Result<Patch> {
        let p = self.file.params(index)?;
        let surface = Surface::read(&self.file, p.int(0)?, &mut self.budget)?;
        let n = p.count(1, 1)?;
        let mut bounds = Vec::new();
        for i in 0..n {
            bounds.push(Bound::Points(self.edge_loop(p.int(3 + i)?)?));
        }
        tess::face(
            &surface, &bounds, false, true, forward, self.tol, self.reach,
        )
    }

    /// A curve in space as a closed boundary.
    fn space_bound(&mut self, pointer: i64) -> Result<Bound> {
        let curve = Curve::read(&self.file, pointer, &mut self.budget, 0)?;
        let mut points = curve.sample(self.tol)?;
        let closed = points
            .first()
            .zip(points.last())
            .is_some_and(|(&a, &b)| len(sub(a, b)) <= self.reach);
        if !closed {
            bail!("An IGES boundary curve is not closed.");
        }
        points.pop();
        Ok(Bound::Points(points))
    }

    /// A curve on a surface (142): the curve in space, else the one in the
    /// parameters of the surface.
    fn surface_bound(&mut self, surface: &Surface, pointer: i64) -> Result<Bound> {
        let index = self.file.index(pointer)?;
        if self.file.entry(index).kind != 142 {
            bail!("An IGES trimmed surface names a boundary that is none.");
        }
        let p = self.file.params(index)?;
        let (parameter, space) = (p.int(2)?, p.int(3)?);
        if space != 0 {
            return self.space_bound(space);
        }
        if parameter == 0 || !surface.takes_parameter_curves() {
            bail!("An IGES boundary has no curve that is read.");
        }
        let curve = Curve::read(&self.file, parameter, &mut self.budget, 0)?;
        let width = surface.domain[0].map_or(1.0, |[a, b]| (b - a).abs());
        let mut points = curve.sample(1e-3 * width.max(1e-9))?;
        points.pop();
        Ok(Bound::Parameters(
            points.into_iter().map(|[u, v, _]| [u, v]).collect(),
        ))
    }

    /// A trimmed surface (144): surface, outer flag, inner count, outer and
    /// inner boundaries.
    fn trimmed(&mut self, index: usize) -> Result<Patch> {
        let p = self.file.params(index)?;
        let surface = Surface::read(&self.file, p.int(0)?, &mut self.budget)?;
        let whole = p.int(1)? == 0;
        let inner = p.count(2, 1)?;
        let mut bounds = Vec::new();
        if !whole {
            bounds.push(self.surface_bound(&surface, p.int(3)?)?);
        }
        for i in 0..inner {
            bounds.push(self.surface_bound(&surface, p.int(4 + i)?)?);
        }
        tess::face(&surface, &bounds, whole, false, true, self.tol, self.reach)
    }

    /// A boundary (141): type, preference, surface, then per curve the curve
    /// in space, its sense and its parameter curves.
    fn boundary(&mut self, pointer: i64) -> Result<Bound> {
        let index = self.file.index(pointer)?;
        if self.file.entry(index).kind != 141 {
            bail!("An IGES bounded surface names a boundary that is none.");
        }
        let p = self.file.params(index)?;
        let n = p.count(3, 3)?;
        let mut at = 4;
        let mut pieces = Vec::new();
        for _ in 0..n {
            let curve = Curve::read(&self.file, p.int(at)?, &mut self.budget, 0)?;
            let reversed = p.int(at + 1)? == 2;
            at += 3 + p.count(at + 2, 1)?;
            let mut piece = curve.sample(self.tol)?;
            if reversed {
                piece.reverse();
            }
            pieces.push(piece);
            if pieces.iter().map(Vec::len).sum::<usize>() > 100_000 {
                bail!("An IGES loop has too many points.");
            }
        }
        // each curve turned so that it goes on where the one before ended
        let ends = |p: &[P3]| (p.first().copied(), p.last().copied());
        if let [first, second, ..] = pieces.as_mut_slice() {
            if let ((Some(a), Some(b)), (Some(c), Some(d))) = (ends(first), ends(second)) {
                let gap = |p: P3| len(sub(p, c)).min(len(sub(p, d)));
                if gap(a) < gap(b) {
                    first.reverse();
                }
            }
        }
        let mut points: Vec<P3> = Vec::new();
        for mut piece in pieces {
            if let (Some(&last), (Some(a), Some(b))) = (points.last(), ends(&piece)) {
                if len(sub(b, last)) < len(sub(a, last)) {
                    piece.reverse();
                }
                points.pop();
            }
            points.extend(piece);
        }
        points.pop();
        Ok(Bound::Points(points))
    }

    /// A bounded surface (143): type, surface, boundary count, boundaries.
    fn bounded(&mut self, index: usize) -> Result<Patch> {
        let p = self.file.params(index)?;
        let surface = Surface::read(&self.file, p.int(1)?, &mut self.budget)?;
        let n = p.count(2, 1)?;
        let mut bounds = Vec::new();
        for i in 0..n {
            bounds.push(self.boundary(p.int(3 + i)?)?);
        }
        tess::face(&surface, &bounds, false, true, true, self.tol, self.reach)
    }

    /// A surface on its own: a bounded plane (108) or a whole surface.
    fn free(&mut self, index: usize) -> Result<Patch> {
        // directory pointers are the sequence number of the first line
        let pointer = i64::try_from(2 * index + 1)?;
        let surface = Surface::read(&self.file, pointer, &mut self.budget)?;
        let mut bounds = Vec::new();
        let entry = self.file.entry(index);
        if entry.kind == 108 {
            let mut bound = self.space_bound(self.file.params(index)?.int(4)?)?;
            // the curve is placed with the plane it bounds
            let place = Affine::of(&self.file, entry.matrix)?;
            if let Bound::Points(points) = &mut bound {
                for p in points {
                    *p = place.point(*p);
                }
            }
            bounds.push(bound);
        }
        let whole = bounds.is_empty();
        tess::face(&surface, &bounds, whole, false, true, self.tol, self.reach)
    }

    /// The faces of a shell (514): count, then face and orientation.
    fn shell(
        &mut self,
        pointer: i64,
        forward: bool,
        inherited: Option<[u8; 4]>,
        out: &mut Vec<Shown>,
        total: &mut usize,
    ) -> Result<()> {
        let index = self.file.index(pointer)?;
        if self.file.entry(index).kind != 514 {
            bail!("An IGES solid names a shell that is none.");
        }
        let color = self.color(index).or(inherited);
        let p = self.file.params(index)?;
        let n = p.count(0, 2)?;
        for i in 0..n {
            *total += 1;
            if *total > MAX_FACES {
                bail!("The IGES file has too many faces to preview.");
            }
            let outward = (p.int(2 + 2 * i)? != 0) == forward;
            let face = p.int(1 + 2 * i).and_then(|at| self.file.index(at));
            let Ok(face) = face else { continue };
            if self.file.entry(face).kind != 510 {
                continue;
            }
            let color = self
                .color(face)
                .or_else(|| self.surface_color(face))
                .or(color);
            if let Ok(patch) = self.brep_face(face, outward) {
                out.push(Shown { patch, color });
            }
        }
        Ok(())
    }

    /// A solid (186): shell, its orientation, voids with theirs.
    fn solid(&mut self, index: usize, out: &mut Vec<Shown>, total: &mut usize) -> Result<()> {
        let color = self.color(index);
        let p = self.file.params(index)?;
        let voids = p.count(2, 2)?;
        self.shell(p.int(0)?, p.int(1)? != 0, color, out, total)?;
        for i in 0..voids {
            self.shell(p.int(3 + 2 * i)?, p.int(4 + 2 * i)? != 0, color, out, total)?;
        }
        // a solid that comes out inside out is turned over as a whole
        let volume: f64 = out
            .iter()
            .flat_map(|s| {
                s.patch.triangles.iter().map(move |t| {
                    let [a, b, c] =
                        t.map(|k| s.patch.points.get(k as usize).copied().unwrap_or_default());
                    dot(a, cross(b, c))
                })
            })
            .sum();
        if volume < 0.0 {
            for s in out {
                for t in &mut s.patch.triangles {
                    t.swap(1, 2);
                }
            }
        }
        Ok(())
    }

    /// The colour of a directory entry: a number or a definition (314).
    fn color(&self, index: usize) -> Option<[u8; 4]> {
        let number = self.file.entry(index).color;
        let rgb = match number {
            1 => [0, 0, 0],
            2 => [255, 0, 0],
            3 => [0, 255, 0],
            4 => [0, 0, 255],
            5 => [255, 255, 0],
            6 => [255, 0, 255],
            7 => [0, 255, 255],
            8 => [255, 255, 255],
            n if n < 0 => {
                let at = self.file.index(n.checked_neg()?).ok()?;
                if self.file.entry(at).kind != 314 {
                    return None;
                }
                let p = self.file.params(at).ok()?;
                // percent of red, green and blue
                let [r, g, b] = p.point(0).ok()?;
                [r, g, b].map(|v| (v.clamp(0.0, 100.0) * 2.55).round() as u8)
            }
            _ => return None,
        };
        let [r, g, b] = rgb;
        Some([r, g, b, 255])
    }

    /// The colour of the surface under a face or trimmed surface.
    fn surface_color(&self, index: usize) -> Option<[u8; 4]> {
        let entry = self.file.entry(index);
        let at = match entry.kind {
            510 | 144 => 0,
            143 => 1,
            _ => return None,
        };
        let p = self.file.params(index).ok()?;
        let surface = self.file.index(p.int(at).ok()?).ok()?;
        self.color(surface)
    }

    /// The faces of one item; `total` counts those of the file.
    fn item(&mut self, index: usize, total: &mut usize) -> Result<Vec<Shown>> {
        let entry = self.file.entry(index);
        let mut out = Vec::new();
        match entry.kind {
            186 => {
                let before = *total;
                if self.solid(index, &mut out, total).is_err() && *total == before {
                    *total += 1;
                }
            }
            514 => {
                let pointer = i64::try_from(2 * index + 1)?;
                let before = *total;
                if self.shell(pointer, true, None, &mut out, total).is_err() && *total == before {
                    *total += 1;
                }
            }
            kind => {
                *total += 1;
                let patch = match kind {
                    510 => self.brep_face(index, true),
                    144 => self.trimmed(index),
                    143 => self.bounded(index),
                    k if UNREAD.contains(&k) => return Ok(out),
                    _ => self.free(index),
                };
                if let Ok(patch) = patch {
                    let color = self.color(index).or_else(|| self.surface_color(index));
                    out.push(Shown { patch, color });
                }
            }
        }
        // the matrix of a solid, shell, face or trimmed surface moves all of
        // it (IGES 5.3 §3.2.3); those of planes and surfaces are read with them
        if matches!(entry.kind, 186 | 514 | 510 | 144 | 143) && entry.matrix > 0 {
            match Affine::of(&self.file, entry.matrix) {
                Ok(matrix) => {
                    for shown in &mut out {
                        for p in &mut shown.patch.points {
                            *p = matrix.point(*p);
                        }
                        if matrix.mirrors() {
                            for t in &mut shown.patch.triangles {
                                t.swap(1, 2);
                            }
                        }
                    }
                }
                Err(_) => out.clear(),
            }
        }
        Ok(out)
    }

    /// The entities named by others, so that they are not shown on their own.
    fn references(&self) -> Items {
        let mut items = Items {
            list: Vec::new(),
            members: HashSet::new(),
            used: HashSet::new(),
            visits: 0,
        };
        for (index, entry) in self.file.entries.iter().enumerate() {
            // (first pointer, distance between pointers, how many)
            let at: fn(&Params) -> Result<Vec<usize>> = match entry.kind {
                186 => |p| {
                    Ok([0]
                        .into_iter()
                        .chain((0..p.count(2, 2)?).map(|i| 3 + 2 * i))
                        .collect())
                },
                514 => |p| Ok((0..p.count(0, 2)?).map(|i| 1 + 2 * i).collect()),
                510 | 144 => |_| Ok(vec![0]),
                143 => |_| Ok(vec![1]),
                308 => |p| Ok((0..p.count(2, 1)?).map(|i| 3 + i).collect()),
                _ => continue,
            };
            let Ok(p) = self.file.params(index) else {
                continue;
            };
            let Ok(positions) = at(&p) else { continue };
            let named = positions
                .into_iter()
                .filter_map(|i| self.file.index(p.int(i).ok()?).ok());
            if entry.kind == 308 {
                items.members.extend(named);
            } else {
                items.used.extend(named);
            }
        }
        items
    }

    /// Adds `index` to the items, following subfigure instances (408).
    fn place(&self, items: &mut Items, index: usize, outer: &Affine, depth: usize) -> Result<()> {
        items.visits += 1;
        if items.visits > MAX_ENTITIES {
            bail!("IGES subfigures repeat too often.");
        }
        let entry = self.file.entry(index);
        if entry.kind == 408 {
            if depth >= MAX_DEPTH {
                bail!("IGES subfigures are nested too deeply.");
            }
            // definition, position, scale
            let p = self.file.params(index)?;
            let definition = self.file.index(p.int(0)?)?;
            if self.file.entry(definition).kind != 308 {
                return Ok(());
            }
            let scale = p.0.get(4).copied().filter(|&s| s != 0.0).unwrap_or(1.0);
            // IGES 5.3 §3.6.2: the definition's matrix, the scale, the
            // instance's matrix, then the position, which no matrix turns
            let place = Affine::of(&self.file, self.file.entry(definition).matrix)?
                .then(&Affine::scaled(scale, [0.0; 3]))
                .then(&Affine::of(&self.file, entry.matrix)?)
                .then(&Affine::scaled(1.0, p.point(1)?))
                .then(outer);
            let definition = self.file.params(definition)?;
            for i in 0..definition.count(2, 1)? {
                let member = self.file.index(definition.int(3 + i)?)?;
                self.place(items, member, &place, depth + 1)?;
            }
            return Ok(());
        }
        let shows = match entry.kind {
            186 | 514 | 510 | 144 | 143 => true,
            118 | 120 | 122 | 128 | 190 | 192 | 194 | 196 | 198 => depth > 0 || !entry.dependent,
            // a plane is a face only where a curve bounds it
            // form -1 is a hole, no face of its own
            108 => {
                self.file.params(index)?.int(4)? != 0
                    && entry.form >= 0
                    && (depth > 0 || !entry.dependent)
            }
            k => UNREAD.contains(&k) && (depth > 0 || !entry.dependent),
        };
        if shows && !items.used.contains(&index) {
            items.list.push((index, *outer));
            if items.list.len() > MAX_FACES {
                bail!("The IGES file has too many faces to preview.");
            }
        }
        Ok(())
    }

    /// The curves that lie in the parameters of a surface (boundaries 141,
    /// 142 and 508): their numbers are no lengths, angles in degrees for
    /// example.
    fn parameter_curves(&self) -> HashSet<usize> {
        let mut open = Vec::new();
        for (index, entry) in self.file.entries.iter().enumerate() {
            if !matches!(entry.kind, 141 | 142 | 508) {
                continue;
            }
            let Ok(p) = self.file.params(index) else {
                continue;
            };
            // (number of curves, first pointer, distance between pointers)
            let mut take = |count: usize, first: usize, step: usize| {
                let pointers = (0..count).filter_map(|i| p.int(first + step * i).ok());
                open.extend(pointers.filter_map(|at| self.file.index(at).ok()));
            };
            match entry.kind {
                142 => take(1, 2, 1),
                141 => {
                    let mut at = 4;
                    for _ in 0..p.count(3, 3).unwrap_or(0) {
                        let curves = p.count(at + 2, 1).unwrap_or(0);
                        take(curves, at + 3, 1);
                        at += 3 + curves;
                    }
                }
                _ => {
                    let mut at = 1;
                    for _ in 0..p.count(0, 5).unwrap_or(0) {
                        let curves = p.count(at + 4, 2).unwrap_or(0);
                        take(curves, at + 6, 2);
                        at += 5 + 2 * curves;
                    }
                }
            }
        }
        // the parts of composite curves (102) as well
        let mut found = HashSet::new();
        while let Some(index) = open.pop() {
            if !found.insert(index) || self.file.entry(index).kind != 102 {
                continue;
            }
            if let Ok(p) = self.file.params(index) {
                let parts = (0..p.count(0, 1).unwrap_or(0)).filter_map(|i| p.int(1 + i).ok());
                open.extend(parts.filter_map(|at| self.file.index(at).ok()));
            }
        }
        found
    }

    /// The size of the model from its vertices, curves and control points.
    fn size(&mut self) -> f64 {
        let flat = self.parameter_curves();
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        let mut grow = |p: P3| {
            if p.iter().all(|v| v.is_finite()) {
                for ((lo, hi), v) in lo.iter_mut().zip(hi.iter_mut()).zip(p) {
                    *lo = lo.min(v);
                    *hi = hi.max(v);
                }
            }
        };
        for index in 0..self.file.entries.len() {
            let entry = self.file.entry(index);
            let Ok(pointer) = i64::try_from(2 * index + 1) else {
                continue;
            };
            match entry.kind {
                100 | 110 | 126 if !flat.contains(&index) => {
                    if let Ok(curve) = Curve::read(&self.file, pointer, &mut self.budget, 0) {
                        curve.extent().into_iter().for_each(&mut grow);
                    }
                }
                128 => {
                    if let Ok(surface) = Surface::read(&self.file, pointer, &mut self.budget) {
                        if let [Some([u0, u1]), Some([v0, v1])] = surface.domain {
                            for (u, v) in [(u0, v0), (u1, v0), (u0, v1), (u1, v1)] {
                                grow(surface.eval([u, v]));
                                grow(surface.eval([0.5 * (u0 + u1), v]));
                                grow(surface.eval([u, 0.5 * (v0 + v1)]));
                            }
                        }
                    }
                }
                502 => {
                    let Ok((_, p)) = self.list(pointer, 502) else {
                        continue;
                    };
                    for v in p.0.get(1..).unwrap_or_default().chunks_exact(3) {
                        if let &[x, y, z] = v {
                            grow([x, y, z]);
                        }
                    }
                }
                // radius of spheres and tori, which may have no curve at all
                196 | 198 => {
                    if let Ok(p) = self.file.params(index) {
                        let at = if entry.kind == 196 { 1 } else { 2 };
                        if let Ok(r) = p.real(at) {
                            grow([r, r, r]);
                            grow([-r, -r, -r]);
                        }
                    }
                }
                _ => {}
            }
        }
        let size = len(sub(hi, lo));
        if size.is_finite() && size > 0.0 {
            size
        } else {
            1.0
        }
    }
}

impl<'a> Reader<'a> {
    /// The tolerances follow from the size.
    fn new(data: &'a [u8]) -> Result<Reader<'a>> {
        Ok(Reader {
            file: File::parse(data)?,
            lists: HashMap::new(),
            edges: HashMap::new(),
            budget: MAX_GEOMETRY,
            tol: 0.0,
            reach: 0.0,
        })
    }
}

pub fn read(data: &[u8]) -> Result<Mesh> {
    let mut reader = Reader::new(data)?;
    let size = reader.size();
    reader.budget = MAX_GEOMETRY;
    reader.tol = CHORD * size;
    reader.reach = 5.0 * CHORD * size;

    let mut items = reader.references();
    for index in 0..reader.file.entries.len() {
        if !items.members.contains(&index) && !reader.file.entry(index).blanked {
            // an instance or surface that cannot be followed is left out
            let _ = reader.place(&mut items, index, &Affine::IDENTITY, 0);
        }
    }

    let unit = reader.file.unit_mm;
    let mut mesh = Mesh::default();
    let mut colors: Vec<(usize, usize, Option<[u8; 4]>)> = Vec::new();
    let (mut shown, mut total) = (0usize, 0usize);
    for (index, place) in &items.list {
        let faces = reader.item(*index, &mut total)?;
        if faces.is_empty() {
            continue;
        }
        mesh.parts += 1;
        for face in faces {
            shown += 1;
            let offset = u32::try_from(mesh.vertex_count())?;
            for &p in &face.patch.points {
                let p = place.point(p);
                mesh.vertex([p[0] * unit, p[1] * unit, p[2] * unit]);
            }
            mesh.indices
                .extend(face.patch.triangles.iter().flatten().map(|k| k + offset));
            colors.push((
                face.patch.points.len(),
                face.patch.triangles.len(),
                face.color,
            ));
            check_triangles(mesh.triangle_count())?;
            if mesh.vertex_count() > MAX_TRIANGLES {
                bail!("The model has too many points to preview.");
            }
        }
    }
    if mesh.indices.is_empty() {
        if total > 0 {
            bail!("None of the {total} face(s) of this IGES file can be shown (entities the preview does not read, or damaged geometry).");
        }
        bail!("The IGES file contains no solids or surfaces the preview can show.");
    }
    if shown < total {
        mesh.faces = Some((u32::try_from(shown)?, u32::try_from(total)?));
    }
    mesh.set_face_sizes(colors.iter().map(|c| c.1));
    let first = colors.first().and_then(|c| c.2);
    match first {
        Some(look) if colors.iter().all(|c| c.2 == first) => mesh.set_look(look),
        _ if colors.iter().any(|c| c.2.is_some()) => {
            mesh.colors = colors
                .iter()
                .flat_map(|&(points, _, color)| {
                    let rgb = color.map_or(NEUTRAL, |[r, g, b, _]| [r, g, b]);
                    rgb.repeat(points)
                })
                .collect();
            mesh.set_paint(colors.iter().map(|c| (c.1, c.2)));
        }
        _ => {}
    }
    Ok(mesh)
}

#[cfg(test)]
mod tests;
