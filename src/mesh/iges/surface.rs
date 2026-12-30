//! The surface entities 108, 118, 120, 122, 128 and the analytic surfaces
//! 190–198, with the way back from a point to its parameters.

use std::f64::consts::{FRAC_PI_2, TAU};

use anyhow::{anyhow, bail, Result};

use super::curve::{add, cross, dot, len, mul, project, sub, unit, Affine, Basis, Curve, P3};
use super::file::{File, Params};

/// Samples per direction from which the search for parameters starts.
const GRID: usize = 32;

/// Local axes of an analytic surface.
#[derive(Clone, Copy, Debug)]
struct Axes {
    o: P3,
    x: P3,
    y: P3,
    z: P3,
}

impl Axes {
    fn new(o: P3, z: P3, reference: Option<P3>) -> Result<Axes> {
        let z = unit(z)?;
        let hint = reference.unwrap_or(if z[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        });
        let x = unit(sub(hint, mul(z, dot(hint, z))))?;
        Ok(Axes {
            o,
            x,
            y: cross(z, x),
            z,
        })
    }

    /// Coordinates of `p` in these axes.
    fn local(&self, p: P3) -> P3 {
        let d = sub(p, self.o);
        [dot(d, self.x), dot(d, self.y), dot(d, self.z)]
    }

    /// The point at distance `r` from the axis, turned by `u`, at height `h`.
    fn at(&self, r: f64, u: f64, h: f64) -> P3 {
        let radial = add(mul(self.x, u.cos()), mul(self.y, u.sin()));
        add(self.o, add(mul(radial, r), mul(self.z, h)))
    }
}

#[derive(Debug)]
enum Form {
    Plane(Axes),
    Cylinder(Axes, f64),
    /// Radius at the location point and the tangent of the semi-angle.
    Cone(Axes, f64, f64),
    Sphere(Axes, f64),
    /// Major and minor radius.
    Torus(Axes, f64, f64),
    Spline(Box<Patch>),
    /// Generatrix turned about an axis: parameters (curve, angle).
    Revolution(Axes, Box<Curve>),
    /// Directrix swept along a vector: parameters in [0, 1].
    Sweep(Box<Curve>, P3),
    /// Lines between two curves; each with its parameter by arc length.
    Ruled(Box<Ruling>),
}

#[derive(Debug)]
struct Patch {
    u: Basis,
    v: Basis,
    /// Homogeneous control points, the first index running fastest.
    control: Vec<[f64; 4]>,
}

#[derive(Debug)]
struct Ruling {
    first: Curve,
    second: Curve,
    /// Arc length so far at even steps of the parameter (form 0), else empty.
    lengths: [Vec<f64>; 2],
    reversed: bool,
}

impl Ruling {
    fn point(curve: &Curve, lengths: &[f64], s: f64) -> P3 {
        let mut f = s.clamp(0.0, 1.0);
        let total = lengths.last().copied().unwrap_or(0.0);
        if total > 0.0 {
            let want = f * total;
            let n = lengths.len() - 1;
            let i = lengths.partition_point(|&l| l < want).clamp(1, n.max(1));
            let a = lengths.get(i - 1).copied().unwrap_or(0.0);
            let b = lengths.get(i).copied().unwrap_or(total);
            let part = if b > a { (want - a) / (b - a) } else { 0.0 };
            f = ((i - 1) as f64 + part) / n.max(1) as f64;
        }
        curve.eval(curve.from + (curve.to - curve.from) * f)
    }
}

fn lengths(curve: &Curve) -> Vec<f64> {
    let mut out = vec![0.0];
    let mut total = 0.0;
    let mut last = curve.start();
    for i in 1..=64 {
        let p = curve.eval(curve.from + (curve.to - curve.from) * f64::from(i) / 64.0);
        total += len(sub(p, last));
        out.push(total);
        last = p;
    }
    out
}

#[derive(Debug)]
pub(super) struct Surface {
    form: Form,
    place: Affine,
    /// Natural parameter bounds; `None` where the surface has none.
    pub domain: [Option<[f64; 2]>; 2],
    pub period: [Option<f64>; 2],
    /// Samples (u, v, point) of the forms without a closed way back.
    grid: Vec<([f64; 2], P3)>,
}

/// Rational B-spline surface (128): K1, K2, M1, M2, five flags, both knot
/// sequences, weights, control points, U0, U1, V0, V1.
fn patch(p: &Params) -> Result<(Form, [f64; 2], [f64; 2])> {
    let (nu, du) = Basis::sizes(p.int(0)?, p.int(2)?)?;
    let (nv, dv) = Basis::sizes(p.int(1)?, p.int(3)?)?;
    let count = nu
        .checked_mul(nv)
        .filter(|&n| n <= p.0.len())
        .ok_or_else(|| anyhow!("An IGES entity counts more items than it holds."))?;
    let (ku, kv) = (nu + du + 1, nv + dv + 1);
    let u = Basis::new(p.reals(9, ku)?, du, nu)?;
    let v = Basis::new(p.reals(9 + ku, kv)?, dv, nv)?;
    let weights = p.reals(9 + ku + kv, count)?;
    let points = p.reals(9 + ku + kv + count, count * 3)?;
    let mut control = Vec::with_capacity(count);
    for (xyz, &w) in points.chunks_exact(3).zip(weights) {
        let &[x, y, z] = xyz else { continue };
        if w <= 0.0 {
            bail!("An IGES B-spline has a weight that is not positive.");
        }
        control.push([x * w, y * w, z * w, w]);
    }
    let end = 9 + ku + kv + count * 4;
    let bounds = |from: usize, basis: &Basis| -> Result<[f64; 2]> {
        let [lo, hi] = basis.range();
        let a = p.real(from)?.clamp(lo, hi.max(lo));
        let b = p.real(from + 1)?.clamp(lo, hi.max(lo));
        Ok(if b > a { [a, b] } else { [lo, hi] })
    };
    let (ub, vb) = (bounds(end, &u)?, bounds(end + 2, &v)?);
    Ok((Form::Spline(Box::new(Patch { u, v, control })), ub, vb))
}

/// The point (116) or direction (123) a pointer names.
fn triple(file: &File<'_>, pointer: i64, kind: i64) -> Result<P3> {
    let index = file.index(pointer)?;
    let entry = file.entry(index);
    if entry.kind != kind {
        bail!("An IGES analytic surface names the wrong entity.");
    }
    let v = file.params(index)?.point(0)?;
    let place = Affine::of(file, entry.matrix)?;
    Ok(if kind == 116 {
        place.point(v)
    } else {
        place.vector(v)
    })
}

/// A positive length.
fn radius(v: f64) -> Result<f64> {
    if v > 0.0 {
        Ok(v)
    } else {
        bail!("An IGES surface has a radius that is not positive.")
    }
}

impl Surface {
    pub fn read(file: &File<'_>, pointer: i64, budget: &mut usize) -> Result<Surface> {
        *budget = budget
            .checked_sub(1)
            .ok_or_else(|| anyhow!("The IGES file is too complex to preview."))?;
        let index = file.index(pointer)?;
        let entry = file.entry(index);
        let p = file.params(index)?;
        let point = |i: usize| -> Result<P3> { triple(file, p.int(i)?, 116) };
        let direction = |i: usize| -> Result<P3> { triple(file, p.int(i)?, 123) };
        // the parameterised forms (form 1) end with a reference direction
        let reference = |i: usize| -> Result<Option<P3>> {
            match p.0.get(i) {
                Some(&v) if entry.form == 1 && v != 0.0 => direction(i).map(Some),
                _ => Ok(None),
            }
        };
        let whole = Some([0.0, TAU]);
        let (form, domain, period) = match entry.kind {
            // A x + B y + C z = D
            108 => {
                let n = p.point(0)?;
                let d = p.real(3)?;
                let square = dot(n, n);
                if square <= 0.0 {
                    bail!("An IGES plane has no normal.");
                }
                let axes = Axes::new(mul(n, d / square), n, None)?;
                (Form::Plane(axes), [None, None], [None, None])
            }
            190 => {
                let axes = Axes::new(point(0)?, direction(1)?, reference(2)?)?;
                (Form::Plane(axes), [None, None], [None, None])
            }
            192 => {
                let axes = Axes::new(point(0)?, direction(1)?, reference(3)?)?;
                let r = radius(p.real(2)?)?;
                (Form::Cylinder(axes, r), [whole, None], [Some(TAU), None])
            }
            194 => {
                let axes = Axes::new(point(0)?, direction(1)?, reference(4)?)?;
                let r = p.real(2)?;
                // the semi-angle is given in degrees
                let angle = p.real(3)?;
                if r < 0.0 || !(angle > 0.0 && angle < 90.0) {
                    bail!("An IGES cone has an impossible radius or angle.");
                }
                let form = Form::Cone(axes, r, angle.to_radians().tan());
                (form, [whole, None], [Some(TAU), None])
            }
            196 => {
                let center = point(0)?;
                let r = radius(p.real(1)?)?;
                let axis = match p.0.get(2) {
                    Some(&v) if entry.form == 1 && v != 0.0 => direction(2)?,
                    _ => [0.0, 0.0, 1.0],
                };
                let axes = Axes::new(center, axis, reference(3)?)?;
                (
                    Form::Sphere(axes, r),
                    [whole, Some([-FRAC_PI_2, FRAC_PI_2])],
                    [Some(TAU), None],
                )
            }
            198 => {
                let axes = Axes::new(point(0)?, direction(1)?, reference(4)?)?;
                let (major, minor) = (radius(p.real(2)?)?, radius(p.real(3)?)?);
                (
                    Form::Torus(axes, major, minor),
                    [whole, whole],
                    [Some(TAU), Some(TAU)],
                )
            }
            128 => {
                let (form, u, v) = patch(&p)?;
                (form, [Some(u), Some(v)], [None, None])
            }
            // axis line, generatrix, start and terminate angle
            120 => {
                let axis = Curve::read(file, p.int(0)?, budget, 0)?;
                let generatrix = Curve::read(file, p.int(1)?, budget, 0)?;
                let start = axis.start();
                let axes = Axes::new(start, sub(axis.eval(axis.to), start), None)?;
                let (from, to) = (p.real(2)?, p.real(3)?);
                if !(to > from && to - from <= TAU + 1e-6) {
                    bail!("An IGES surface of revolution has impossible angles.");
                }
                let u = [generatrix.from, generatrix.to];
                (
                    Form::Revolution(axes, Box::new(generatrix)),
                    [Some(u), Some([from, to])],
                    [None, None],
                )
            }
            // directrix and the end point of the first generator
            122 => {
                let directrix = Curve::read(file, p.int(0)?, budget, 0)?;
                let along = sub(p.point(1)?, directrix.start());
                (
                    Form::Sweep(Box::new(directrix), along),
                    [Some([0.0, 1.0]), Some([0.0, 1.0])],
                    [None, None],
                )
            }
            // two curves, direction flag; form 0: by arc length
            118 => {
                let first = Curve::read(file, p.int(0)?, budget, 0)?;
                let second = Curve::read(file, p.int(1)?, budget, 0)?;
                let measured = if entry.form == 0 {
                    [lengths(&first), lengths(&second)]
                } else {
                    [Vec::new(), Vec::new()]
                };
                let ruling = Ruling {
                    first,
                    second,
                    lengths: measured,
                    reversed: p.int(2)? == 1,
                };
                (
                    Form::Ruled(Box::new(ruling)),
                    [Some([0.0, 1.0]), Some([0.0, 1.0])],
                    [None, None],
                )
            }
            other => bail!("The IGES surface entity {other} is not read."),
        };
        let mut surface = Surface {
            form,
            place: Affine::of(file, entry.matrix)?,
            domain,
            period,
            grid: Vec::new(),
        };
        if surface.is_numeric() {
            surface.sample_grid();
        }
        Ok(surface)
    }

    /// Whether the parameters of a point are searched for.
    fn is_numeric(&self) -> bool {
        matches!(
            self.form,
            Form::Spline(_) | Form::Revolution(..) | Form::Sweep(..) | Form::Ruled(_)
        )
    }

    /// Whether the parameters of this surface are the ones the file's curves
    /// in the parameter plane are drawn in.
    pub fn takes_parameter_curves(&self) -> bool {
        self.is_numeric()
    }

    pub fn is_plane(&self) -> bool {
        matches!(self.form, Form::Plane(_))
    }

    fn sample_grid(&mut self) {
        let [Some(u), Some(v)] = self.domain else {
            return;
        };
        let at = |d: [f64; 2], i: usize| d[0] + (d[1] - d[0]) * i as f64 / GRID as f64;
        let mut grid = Vec::with_capacity((GRID + 1) * (GRID + 1));
        for i in 0..=GRID {
            for j in 0..=GRID {
                let uv = [at(u, i), at(v, j)];
                grid.push((uv, self.eval(uv)));
            }
        }
        // closed where opposite sides of the domain meet
        let size = grid.iter().fold(0.0_f64, |m, (_, p)| {
            m.max(len(sub(*p, grid.first().map_or([0.0; 3], |g| g.1))))
        });
        let near = 1e-6 * size.max(1e-12);
        let mut closed = [true, true];
        for k in 0..=8 {
            let f = k as f64 / 8.0;
            let vv = v[0] + (v[1] - v[0]) * f;
            let uu = u[0] + (u[1] - u[0]) * f;
            closed[0] &= len(sub(self.eval([u[0], vv]), self.eval([u[1], vv]))) <= near;
            closed[1] &= len(sub(self.eval([uu, v[0]]), self.eval([uu, v[1]]))) <= near;
        }
        if closed[0] {
            self.period[0] = Some(u[1] - u[0]);
        }
        if closed[1] {
            self.period[1] = Some(v[1] - v[0]);
        }
        self.grid = grid;
    }

    /// The parameter inside the domain: turned round where the surface is
    /// closed, else held at the border.
    fn inside(&self, uv: [f64; 2]) -> [f64; 2] {
        let one = |x: f64, domain: Option<[f64; 2]>, period: Option<f64>| match (domain, period) {
            (Some([a, _]), Some(p)) => a + (x - a).rem_euclid(p),
            (Some([a, b]), None) => x.clamp(a.min(b), a.max(b)),
            (None, _) => x,
        };
        [
            one(uv[0], self.domain[0], self.period[0]),
            one(uv[1], self.domain[1], self.period[1]),
        ]
    }

    pub fn eval(&self, uv: [f64; 2]) -> P3 {
        // the ends of a closed domain are kept as they are
        let [u, v] = if self.is_numeric() {
            self.inside(uv)
        } else {
            uv
        };
        let p = match &self.form {
            Form::Plane(a) => add(a.o, add(mul(a.x, u), mul(a.y, v))),
            Form::Cylinder(a, r) => a.at(*r, u, v),
            Form::Cone(a, r, tan) => a.at(r + v * tan, u, v),
            Form::Sphere(a, r) => a.at(r * v.cos(), u, r * v.sin()),
            Form::Torus(a, major, minor) => a.at(major + minor * v.cos(), u, minor * v.sin()),
            Form::Spline(s) => project(s.v.eval(v, |j| {
                s.u.eval(u, |i| {
                    s.control
                        .get(i + j * s.u.count)
                        .copied()
                        .unwrap_or_default()
                })
            })),
            Form::Revolution(a, curve) => {
                let [x, y, z] = a.local(curve.eval(u));
                let turned = [x * v.cos() - y * v.sin(), x * v.sin() + y * v.cos()];
                add(
                    a.o,
                    add(add(mul(a.x, turned[0]), mul(a.y, turned[1])), mul(a.z, z)),
                )
            }
            Form::Sweep(curve, along) => add(
                curve.eval(curve.from + (curve.to - curve.from) * u),
                mul(*along, v),
            ),
            Form::Ruled(r) => {
                let a = Ruling::point(&r.first, &r.lengths[0], u);
                let s = if r.reversed { 1.0 - u } else { u };
                let b = Ruling::point(&r.second, &r.lengths[1], s);
                add(mul(a, 1.0 - v), mul(b, v))
            }
        };
        self.place.point(p)
    }

    /// The derivatives by both parameters.
    pub fn tangents(&self, uv: [f64; 2]) -> [P3; 2] {
        let step = |k: usize| {
            let width = self
                .domain
                .get(k)
                .copied()
                .flatten()
                .map_or(1.0, |[a, b]| (b - a).abs());
            1e-6 * width.max(1e-9)
        };
        let diff = |k: usize| {
            let h = step(k);
            let (mut lo, mut hi) = (uv, uv);
            if let (Some(l), Some(r)) = (lo.get_mut(k), hi.get_mut(k)) {
                *l -= h;
                *r += h;
                // one-sided at the border of an open domain
                if let (Some(Some([a, b])), Some(None)) = (self.domain.get(k), self.period.get(k)) {
                    *l = l.max(*a);
                    *r = r.min(*b);
                }
            }
            let width = hi.get(k).copied().unwrap_or(0.0) - lo.get(k).copied().unwrap_or(0.0);
            if width > 0.0 {
                mul(sub(self.eval(hi), self.eval(lo)), 1.0 / width)
            } else {
                [0.0; 3]
            }
        };
        [diff(0), diff(1)]
    }

    /// The parameters of the point of the surface nearest to `p`; `hint`
    /// are those of a neighbouring point. `None` when the point is farther
    /// than `reach` from what was found.
    pub fn invert(&self, p: P3, hint: Option<[f64; 2]>, reach: f64) -> Option<[f64; 2]> {
        let uv = if self.is_numeric() {
            self.search(p, hint, reach)?
        } else {
            self.analytic(p)?
        };
        (len(sub(self.eval(uv), p)) <= reach).then_some(uv)
    }

    fn analytic(&self, p: P3) -> Option<[f64; 2]> {
        // placements of analytic surfaces are rigid motions: undo by
        // projecting on the moved axes
        let back = |a: &Axes| {
            let moved = Axes {
                o: self.place.point(a.o),
                x: self.place.vector(a.x),
                y: self.place.vector(a.y),
                z: self.place.vector(a.z),
            };
            moved.local(p)
        };
        let turn = |x: f64, y: f64| y.atan2(x).rem_euclid(TAU);
        Some(match &self.form {
            Form::Plane(a) => {
                let [x, y, _] = back(a);
                [x, y]
            }
            Form::Cylinder(a, _) | Form::Cone(a, _, _) => {
                let [x, y, z] = back(a);
                [turn(x, y), z]
            }
            Form::Sphere(a, _) => {
                let [x, y, z] = back(a);
                [turn(x, y), z.atan2(x.hypot(y))]
            }
            Form::Torus(a, major, _) => {
                let [x, y, z] = back(a);
                [turn(x, y), turn(x.hypot(y) - major, z)]
            }
            _ => return None,
        })
    }

    fn search(&self, p: P3, hint: Option<[f64; 2]>, reach: f64) -> Option<[f64; 2]> {
        let off = |uv: [f64; 2]| len(sub(self.eval(uv), p));
        if let Some(start) = hint {
            let found = self.newton(p, start);
            if off(found) <= 0.1 * reach {
                return Some(found);
            }
        }
        let distance = |q: P3| dot(sub(q, p), sub(q, p));
        let seed = self
            .grid
            .iter()
            .min_by(|a, b| distance(a.1).total_cmp(&distance(b.1)))?
            .0;
        let found = self.newton(p, seed);
        Some(if off(found) <= off(seed) { found } else { seed })
    }

    /// Gauss–Newton steps towards the nearest point.
    fn newton(&self, p: P3, start: [f64; 2]) -> [f64; 2] {
        let mut uv = self.inside(start);
        for _ in 0..24 {
            let r = sub(p, self.eval(uv));
            let [su, sv] = self.tangents(uv);
            let (a, b, c) = (dot(su, su), dot(su, sv), dot(sv, sv));
            let damp = 1e-12 * (a + c);
            let det = (a + damp) * (c + damp) - b * b;
            if det.is_nan() || det <= 0.0 {
                break;
            }
            let (x, y) = (dot(su, r), dot(sv, r));
            let step = [
                ((c + damp) * x - b * y) / det,
                ((a + damp) * y - b * x) / det,
            ];
            let next = self.inside([uv[0] + step[0], uv[1] + step[1]]);
            if !next.iter().all(|v| v.is_finite()) {
                break;
            }
            let moved = len(sub(self.eval(next), self.eval(uv)));
            uv = next;
            if moved <= 1e-10 * len(p).max(1.0) {
                break;
            }
        }
        uv
    }

    /// Radius of a cone's apex parameter, when the surface is a cone.
    pub fn apex(&self) -> Option<f64> {
        match &self.form {
            Form::Cone(_, r, tan) => Some(-r / tan),
            _ => None,
        }
    }
}
