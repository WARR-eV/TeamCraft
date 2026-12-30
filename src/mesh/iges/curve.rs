//! Vector arithmetic, transformation matrices (124) and the curve entities
//! 100, 102, 104, 110 and 126.

use anyhow::{anyhow, bail, Result};

use super::file::{File, Params};

pub(super) type P3 = [f64; 3];

/// Deepest nesting of curves, matrices and subfigures.
pub(super) const MAX_DEPTH: usize = 16;
/// Highest degree of a B-spline.
const MAX_DEGREE: usize = 24;
/// Most points of one sampled curve.
const MAX_SAMPLES: usize = 20_000;
/// Largest turn between two pieces of a sampled curve (cosine of 12°).
const MIN_COS: f64 = 0.978;

pub(super) fn add(a: P3, b: P3) -> P3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub(super) fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(super) fn mul(a: P3, s: f64) -> P3 {
    [a[0] * s, a[1] * s, a[2] * s]
}

pub(super) fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(super) fn cross(a: P3, b: P3) -> P3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub(super) fn len(a: P3) -> f64 {
    dot(a, a).sqrt()
}

pub(super) fn unit(a: P3) -> Result<P3> {
    let l = len(a);
    if l.is_finite() && l > 1e-12 {
        Ok(mul(a, 1.0 / l))
    } else {
        bail!("An IGES direction has no length.")
    }
}

/// `p' = R p + t`, `rows` holding R.
#[derive(Clone, Copy, Debug)]
pub(super) struct Affine {
    rows: [P3; 3],
    shift: P3,
}

impl Affine {
    pub const IDENTITY: Affine = Affine {
        rows: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        shift: [0.0; 3],
    };

    /// Uniform scale, then a move.
    pub fn scaled(scale: f64, shift: P3) -> Affine {
        Affine {
            rows: [[scale, 0.0, 0.0], [0.0, scale, 0.0], [0.0, 0.0, scale]],
            shift,
        }
    }

    pub fn vector(&self, v: P3) -> P3 {
        let [a, b, c] = self.rows;
        [dot(a, v), dot(b, v), dot(c, v)]
    }

    pub fn point(&self, p: P3) -> P3 {
        add(self.vector(p), self.shift)
    }

    /// `self` first, then `outer`.
    pub fn then(&self, outer: &Affine) -> Affine {
        let column = |i: usize| {
            let [a, b, c] = self.rows;
            outer.vector([
                a.get(i).copied().unwrap_or(0.0),
                b.get(i).copied().unwrap_or(0.0),
                c.get(i).copied().unwrap_or(0.0),
            ])
        };
        let (x, y, z) = (column(0), column(1), column(2));
        Affine {
            rows: [[x[0], y[0], z[0]], [x[1], y[1], z[1]], [x[2], y[2], z[2]]],
            shift: outer.point(self.shift),
        }
    }

    /// Whether the matrix turns a right hand into a left one (form 1 of 124).
    pub fn mirrors(&self) -> bool {
        let [a, b, c] = self.rows;
        dot(a, cross(b, c)) < 0.0
    }

    /// The matrix the directory entry of an entity names, with the matrices
    /// that one is placed by.
    pub fn of(file: &File<'_>, pointer: i64) -> Result<Affine> {
        let mut out = Affine::IDENTITY;
        let mut next = pointer;
        for _ in 0..MAX_DEPTH {
            if next <= 0 {
                return Ok(out);
            }
            let index = file.index(next)?;
            if file.entry(index).kind != 124 {
                bail!("An IGES transformation pointer names no matrix.");
            }
            let p = file.params(index)?;
            let row = |i: usize| -> Result<(P3, f64)> { Ok((p.point(i)?, p.real(i + 3)?)) };
            let ((a, x), (b, y), (c, z)) = (row(0)?, row(4)?, row(8)?);
            out = out.then(&Affine {
                rows: [a, b, c],
                shift: [x, y, z],
            });
            next = file.entry(index).matrix;
        }
        bail!("IGES transformation matrices are nested too deeply.")
    }
}

/// Knots, degree and the check of both against the number of control points.
#[derive(Debug)]
pub(super) struct Basis {
    knots: Vec<f64>,
    degree: usize,
    pub count: usize,
}

impl Basis {
    /// `last` is the index of the last control point (K), `degree` is M.
    pub fn sizes(last: i64, degree: i64) -> Result<(usize, usize)> {
        let degree = usize::try_from(degree)
            .ok()
            .filter(|d| (1..=MAX_DEGREE).contains(d));
        let count = usize::try_from(last)
            .ok()
            .filter(|&k| k < 1_000_000)
            .map(|k| k + 1);
        match (count, degree) {
            (Some(count), Some(degree)) if count > degree => Ok((count, degree)),
            _ => bail!("An IGES B-spline has an impossible degree or size."),
        }
    }

    pub fn new(knots: &[f64], degree: usize, count: usize) -> Result<Basis> {
        let ordered = knots.windows(2).all(|w| matches!(w, [a, b] if a <= b));
        if knots.len() != count + degree + 1 || !ordered {
            bail!("An IGES B-spline has a damaged knot sequence.");
        }
        Ok(Basis {
            knots: knots.to_vec(),
            degree,
            count,
        })
    }

    fn knot(&self, i: usize) -> f64 {
        self.knots.get(i).copied().unwrap_or(0.0)
    }

    /// The knot values inside which the spline is defined.
    pub fn range(&self) -> [f64; 2] {
        [self.knot(self.degree), self.knot(self.count)]
    }

    /// The distinct knots inside `[from, to]`.
    pub fn breaks(&self, from: f64, to: f64) -> Vec<f64> {
        let mut out = vec![from];
        for &k in &self.knots {
            if k > from.min(to) && k < from.max(to) && out.last() != Some(&k) {
                out.push(k);
            }
        }
        out.push(to);
        out
    }

    /// The point at `t` (de Boor); `control(i)` is control point `i` in
    /// homogeneous coordinates.
    pub fn eval(&self, t: f64, control: impl Fn(usize) -> [f64; 4]) -> [f64; 4] {
        let [lo, hi] = self.range();
        let t = t.clamp(lo, hi.max(lo));
        let inner = self
            .knots
            .get(self.degree + 1..self.count)
            .unwrap_or_default();
        let span = self.degree + inner.partition_point(|&k| k <= t);
        let first = span - self.degree;
        let mut d = [[0.0; 4]; MAX_DEGREE + 1];
        for (j, v) in d.iter_mut().enumerate().take(self.degree + 1) {
            *v = control(first + j);
        }
        for r in 1..=self.degree {
            for j in (r..=self.degree).rev() {
                let a = self.knot(first + j);
                let width = self.knot(j + 1 + span - r) - a;
                let alpha = if width > 0.0 { (t - a) / width } else { 0.0 };
                let before = d.get(j - 1).copied().unwrap_or_default();
                if let Some(v) = d.get_mut(j) {
                    for (v, b) in v.iter_mut().zip(before) {
                        *v = (1.0 - alpha) * b + alpha * *v;
                    }
                }
            }
        }
        d.get(self.degree).copied().unwrap_or_default()
    }
}

/// From homogeneous to space coordinates.
pub(super) fn project(h: [f64; 4]) -> P3 {
    let [x, y, z, w] = h;
    let w = if w.abs() > 1e-300 { w } else { 1.0 };
    [x / w, y / w, z / w]
}

#[derive(Debug)]
enum Shape {
    Line(P3, P3),
    /// `c + u cos t + v sin t`: circular arcs and ellipses.
    Ellipse(P3, P3, P3),
    /// `c + u cosh t + v sinh t`.
    Hyperbola(P3, P3, P3),
    /// `a + b t + c t²`.
    Parabola(P3, P3, P3),
    Spline(Basis, Vec<[f64; 4]>),
    /// Composite curve: its parameter runs through the parts one by one.
    Chain(Vec<Curve>),
}

/// A curve of the file between the parameters `from` and `to`.
#[derive(Debug)]
pub(super) struct Curve {
    shape: Shape,
    place: Affine,
    pub from: f64,
    pub to: f64,
}

/// Angle from `from` counterclockwise to `to`; equal angles are a full turn.
fn sweep(from: f64, to: f64) -> f64 {
    let s = (to - from).rem_euclid(std::f64::consts::TAU);
    if s < 1e-9 {
        std::f64::consts::TAU
    } else {
        s
    }
}

/// Conic arc (104): `A x² + B xy + C y² + D x + E y + F = 0` at height ZT.
fn conic(p: &Params) -> Result<(Shape, f64, f64)> {
    let k = p.reals(0, 6)?;
    let &[a, b, c, d, e, f] = k else {
        bail!("An IGES conic has too few coefficients.");
    };
    let z = p.real(6)?;
    let ends = [[p.real(7)?, p.real(8)?], [p.real(9)?, p.real(10)?]];
    // turn the axes so that the mixed term goes
    let angle = 0.5 * b.atan2(a - c);
    let (s, co) = angle.sin_cos();
    let a2 = a * co * co + b * co * s + c * s * s;
    let c2 = a * s * s - b * co * s + c * co * co;
    let d2 = d * co + e * s;
    let e2 = -d * s + e * co;
    let out = |x: f64, y: f64| [co * x - s * y, s * x + co * y, z];
    let dir = |x: f64, y: f64| [co * x - s * y, s * x + co * y, 0.0];
    let [p1, p2] = ends.map(|[x, y]| [co * x + s * y, -s * x + co * y]);
    let zero = 1e-9 * a.abs().max(b.abs()).max(c.abs());
    if a2.abs() <= zero && c2.abs() > zero && d2 != 0.0 {
        let shape = Shape::Parabola(out(-f / d2, 0.0), dir(-e2 / d2, 1.0), dir(-c2 / d2, 0.0));
        return Ok((shape, p1[1], p2[1]));
    }
    if c2.abs() <= zero && a2.abs() > zero && e2 != 0.0 {
        let shape = Shape::Parabola(out(0.0, -f / e2), dir(1.0, -d2 / e2), dir(0.0, -a2 / e2));
        return Ok((shape, p1[0], p2[0]));
    }
    if a2.abs() <= zero || c2.abs() <= zero {
        bail!("An IGES conic is degenerate.");
    }
    let (x0, y0) = (-d2 / (2.0 * a2), -e2 / (2.0 * c2));
    let rest = f - d2 * d2 / (4.0 * a2) - e2 * e2 / (4.0 * c2);
    let (xx, yy) = (-rest / a2, -rest / c2);
    let center = out(x0, y0);
    if xx > 0.0 && yy > 0.0 {
        let (rx, ry) = (xx.sqrt(), yy.sqrt());
        let at = |q: [f64; 2]| ((q[1] - y0) / ry).atan2((q[0] - x0) / rx);
        let from = at(p1);
        let shape = Shape::Ellipse(center, dir(rx, 0.0), dir(0.0, ry));
        Ok((shape, from, from + sweep(from, at(p2))))
    } else if xx > 0.0 && yy < 0.0 {
        let (rx, ry) = (xx.sqrt(), (-yy).sqrt());
        let side = if p1[0] < x0 { -1.0 } else { 1.0 };
        let shape = Shape::Hyperbola(center, dir(side * rx, 0.0), dir(0.0, ry));
        Ok((
            shape,
            ((p1[1] - y0) / ry).asinh(),
            ((p2[1] - y0) / ry).asinh(),
        ))
    } else if yy > 0.0 && xx < 0.0 {
        let (rx, ry) = ((-xx).sqrt(), yy.sqrt());
        let side = if p1[1] < y0 { -1.0 } else { 1.0 };
        let shape = Shape::Hyperbola(center, dir(0.0, side * ry), dir(rx, 0.0));
        Ok((
            shape,
            ((p1[0] - x0) / rx).asinh(),
            ((p2[0] - x0) / rx).asinh(),
        ))
    } else {
        bail!("An IGES conic has no real points.")
    }
}

/// Rational B-spline curve (126): K, M, four flags, knots, weights, control
/// points, V0, V1.
fn spline(p: &Params) -> Result<(Shape, f64, f64)> {
    let (count, degree) = Basis::sizes(p.int(0)?, p.int(1)?)?;
    let knots = count + degree + 1;
    let basis = Basis::new(p.reals(6, knots)?, degree, count)?;
    let weights = p.reals(6 + knots, count)?;
    let points = p.reals(6 + knots + count, count * 3)?;
    let mut control = Vec::with_capacity(count);
    for (xyz, &w) in points.chunks_exact(3).zip(weights) {
        let &[x, y, z] = xyz else { continue };
        if w <= 0.0 {
            bail!("An IGES B-spline has a weight that is not positive.");
        }
        control.push([x * w, y * w, z * w, w]);
    }
    let end = 6 + knots + count * 4;
    let [lo, hi] = basis.range();
    let from = p.real(end)?.clamp(lo, hi.max(lo));
    let to = p.real(end + 1)?.clamp(lo, hi.max(lo));
    Ok((Shape::Spline(basis, control), from, to))
}

impl Curve {
    /// The curve a directory pointer names; `budget` counts every curve read.
    pub fn read(file: &File<'_>, pointer: i64, budget: &mut usize, depth: usize) -> Result<Curve> {
        if depth > MAX_DEPTH {
            bail!("IGES curves are nested too deeply.");
        }
        *budget = budget
            .checked_sub(1)
            .ok_or_else(|| anyhow!("The IGES file is too complex to preview."))?;
        let index = file.index(pointer)?;
        let entry = file.entry(index);
        let p = file.params(index)?;
        let (shape, from, to) = match entry.kind {
            110 => (Shape::Line(p.point(0)?, p.point(3)?), 0.0, 1.0),
            // ZT, centre, start, end: counterclockwise
            100 => {
                let z = p.real(0)?;
                let (cx, cy) = (p.real(1)?, p.real(2)?);
                let (sx, sy) = (p.real(3)? - cx, p.real(4)? - cy);
                let (ex, ey) = (p.real(5)? - cx, p.real(6)? - cy);
                let r = sx.hypot(sy);
                if r <= 0.0 {
                    bail!("An IGES arc has no radius.");
                }
                let from = sy.atan2(sx);
                let shape = Shape::Ellipse([cx, cy, z], [r, 0.0, 0.0], [0.0, r, 0.0]);
                (shape, from, from + sweep(from, ey.atan2(ex)))
            }
            104 => conic(&p)?,
            126 => spline(&p)?,
            102 => {
                let n = p.count(0, 1)?;
                let mut parts = Vec::new();
                let mut length = 0.0;
                for i in 0..n {
                    let pointer = p.int(1 + i)?;
                    // points may stand between the curves (IGES 5.3 §4.4)
                    if matches!(file.entry(file.index(pointer)?).kind, 116 | 132) {
                        continue;
                    }
                    let part = Curve::read(file, pointer, budget, depth + 1)?;
                    length += (part.to - part.from).abs();
                    parts.push(part);
                }
                if parts.is_empty() {
                    bail!("An IGES composite curve is empty.");
                }
                (Shape::Chain(parts), 0.0, length)
            }
            other => bail!("The IGES curve entity {other} is not read."),
        };
        Ok(Curve {
            shape,
            place: Affine::of(file, entry.matrix)?,
            from,
            to,
        })
    }

    pub fn eval(&self, t: f64) -> P3 {
        let p = match &self.shape {
            Shape::Line(a, b) => add(*a, mul(sub(*b, *a), t)),
            Shape::Ellipse(c, u, v) => add(*c, add(mul(*u, t.cos()), mul(*v, t.sin()))),
            Shape::Hyperbola(c, u, v) => add(*c, add(mul(*u, t.cosh()), mul(*v, t.sinh()))),
            Shape::Parabola(a, b, c) => add(*a, add(mul(*b, t), mul(*c, t * t))),
            Shape::Spline(basis, control) => {
                project(basis.eval(t, |i| control.get(i).copied().unwrap_or_default()))
            }
            Shape::Chain(parts) => {
                let mut rest = t.max(0.0);
                let mut found = [0.0; 3];
                for (i, part) in parts.iter().enumerate() {
                    let length = (part.to - part.from).abs();
                    if rest <= length || i + 1 == parts.len() {
                        let sign = if part.to < part.from { -1.0 } else { 1.0 };
                        found = part.eval(part.from + sign * rest.min(length));
                        break;
                    }
                    rest -= length;
                }
                found
            }
        };
        self.place.point(p)
    }

    pub fn start(&self) -> P3 {
        self.eval(self.from)
    }

    /// The control points of a spline, the ends of anything else: for the
    /// estimate of the model size.
    pub fn extent(&self) -> Vec<P3> {
        match &self.shape {
            Shape::Spline(_, control) => control
                .iter()
                .map(|&h| self.place.point(project(h)))
                .collect(),
            _ => (0..=4)
                .map(|i| self.eval(self.from + (self.to - self.from) * f64::from(i) / 4.0))
                .collect(),
        }
    }

    /// Points along the curve from start to end, closer than `tol` to it.
    pub fn sample(&self, tol: f64) -> Result<Vec<P3>> {
        let mut out = vec![self.start()];
        self.sample_into(tol, &mut out)?;
        Ok(out)
    }

    fn sample_into(&self, tol: f64, out: &mut Vec<P3>) -> Result<()> {
        let pieces = |a: f64, b: f64, n: usize| -> Vec<f64> {
            (0..=n).map(|i| a + (b - a) * i as f64 / n as f64).collect()
        };
        let cuts = match &self.shape {
            Shape::Chain(parts) => {
                for part in parts {
                    let mut own = vec![part.start()];
                    part.sample_into(tol, &mut own)?;
                    out.extend(own.into_iter().skip(1).map(|p| self.place.point(p)));
                    if out.len() > MAX_SAMPLES {
                        bail!("An IGES curve needs too many points.");
                    }
                }
                return Ok(());
            }
            Shape::Line(..) => vec![self.from, self.to],
            Shape::Ellipse(..) => {
                let turn = (self.to - self.from).abs();
                let n = (turn / (std::f64::consts::PI / 8.0)).ceil() as usize;
                pieces(self.from, self.to, n.clamp(1, 16))
            }
            Shape::Spline(basis, _) => {
                let breaks = basis.breaks(self.from, self.to);
                if breaks.len() > MAX_SAMPLES / 4 {
                    bail!("An IGES curve needs too many points.");
                }
                let n = if basis.degree == 1 { 1 } else { 4 };
                let mut cuts = vec![self.from];
                for w in breaks.windows(2) {
                    if let [a, b] = *w {
                        cuts.extend(pieces(a, b, n).into_iter().skip(1));
                    }
                }
                cuts
            }
            Shape::Hyperbola(..) | Shape::Parabola(..) => pieces(self.from, self.to, 8),
        };
        for w in cuts.windows(2) {
            if let [a, b] = *w {
                self.refine(a, b, tol, 0, out)?;
            }
        }
        Ok(())
    }

    fn refine(&self, a: f64, b: f64, tol: f64, depth: usize, out: &mut Vec<P3>) -> Result<()> {
        let m = 0.5 * (a + b);
        let (pa, pm, pb) = (self.eval(a), self.eval(m), self.eval(b));
        let off = len(sub(pm, mul(add(pa, pb), 0.5)));
        let (u, v) = (sub(pm, pa), sub(pb, pm));
        let turns = dot(u, v) < MIN_COS * len(u) * len(v) && off > 0.05 * tol;
        if depth < 8 && (off > tol || turns) {
            self.refine(a, m, tol, depth + 1, out)?;
            self.refine(m, b, tol, depth + 1, out)?;
        } else {
            out.push(pb);
            if out.len() > MAX_SAMPLES {
                bail!("An IGES curve needs too many points.");
            }
        }
        Ok(())
    }
}
