//! The edge between a plane and a torus, written nearer to both than the file keeps it
//! (docs/inventor/MAPPING.md "The edge of a plane and a torus").
//!
//! A stored solid keeps such an edge as a spline with a fit tolerance of some µm. The two
//! surfaces are exact, so the curve they meet in can be had as near as wished; it is taken
//! only where the stored spline proves to be that curve within its own tolerance.

use std::borrow::Cow;

use crate::brep::{Curve, Loop, Solid, Surface};
use crate::geom::{add, cross, dot, mul, sub, unit, V3};
use crate::winding::Spline;

/// How far (mm) the spline written may be from the curve the two surfaces meet in.
const FINE: f64 = 1e-6;
/// Into how many pieces a span of the stored spline is cut at most.
const PIECES_MOST: usize = 64;
/// A point this near (mm) to both surfaces is on their curve as it is, also where they touch
/// and no direction leads from one to the other: a double number holds no less.
const ON_BOTH: f64 = 1e-12;
/// The sine of the angle between the surfaces below which they touch at such a point.
const TOUCH: f64 = 1e-6;
/// How far (mm) a vertex may lie from the finer curve of its edge: the uncertainty of a file
/// whose edges lie on their faces ([`crate::step::UNCERTAINTY`]).
const VERTEX_OFF: f64 = crate::step::UNCERTAINTY;
/// The step the derivative of the curve is taken with, as a part of the piece's length.
const STEP: f64 = 1e-3;
/// Two derivatives that differ by less, relatively, are one: the knot between is smooth.
const SAME: f64 = 1e-6;

/// How many points the finer curves of one solid may add to its text, some 27 MB: a tenth of
/// the design file SolidCraft opens by default ([`crate::design::OPEN_LIMIT_BYTES`]).
const POINTS_MOST: usize = 250_000;

/// A plane and a torus that an edge lies on.
#[derive(Clone, Copy, PartialEq)]
struct Pair {
    origin: V3,
    normal: V3,
    centre: V3,
    axis: V3,
    major: f64,
    minor: f64,
}

impl Pair {
    fn of(a: &Surface, b: &Surface) -> Option<Pair> {
        match (a, b) {
            (
                &Surface::Plane { origin, normal, .. },
                &Surface::Torus {
                    centre,
                    axis,
                    major,
                    minor,
                    ..
                },
            ) => Some(Pair {
                origin,
                normal,
                centre,
                axis,
                major,
                minor,
            }),
            (Surface::Torus { .. }, Surface::Plane { .. }) => Pair::of(b, a),
            _ => None,
        }
    }

    /// The signed distance of `p` from the torus (its outer part, or with a negative `major`
    /// its inner part), the direction it grows in, and the most that direction turns per mm.
    fn torus(&self, p: V3) -> Option<(f64, V3, f64)> {
        let d = sub(p, self.centre);
        let h = dot(d, self.axis);
        let across = sub(d, mul(self.axis, h));
        let out = unit(across)?;
        let radius = dot(across, out);
        let from_tube = add(mul(out, radius - self.major), mul(self.axis, h));
        let tube = length(from_tube);
        let turn = (1.0 / tube).max(1.0 / radius);
        Some((tube - self.minor, unit(from_tube)?, turn))
    }

    /// The point near `p` on both surfaces: Newton's steps, each the shortest that meets both
    /// to first order. `None` where the first step does not prove by its length that there is
    /// just one such point about `p` (Kantorovich's condition: the step times the turn of the
    /// normal small beside the sine of the angle between the surfaces). So `p` never lands on
    /// another branch of the curve, however near the surfaces come to touching.
    fn onto(&self, mut p: V3) -> Option<V3> {
        for i in 0..12 {
            let f = dot(sub(p, self.origin), self.normal);
            let (g, n, turn) = self.torus(p)?;
            let sine = length(cross(self.normal, n));
            if sine < TOUCH && f.abs() <= ON_BOTH && g.abs() <= ON_BOTH {
                return Some(p);
            }
            let c = dot(self.normal, n);
            let step = mul(
                add(mul(self.normal, c * g - f), mul(n, c * f - g)),
                1.0 / (sine * sine),
            );
            let far = length(step);
            // (written so that no number, from a sine of 0, fails it)
            if i == 0 && !(4.0 * far * turn <= sine) {
                return None;
            }
            p = add(p, step);
            if far < 1e-11 {
                return Some(p);
            }
        }
        None
    }

    /// `curve`, a spline that stands for the curve of the two surfaces within its tolerance,
    /// as one within [`FINE`] of it in the same parameters.
    fn finer(&self, curve: &Curve) -> Option<Curve> {
        let Curve::Spline {
            knots,
            closed,
            tolerance,
            ..
        } = curve
        else {
            return None;
        };
        let stored = Spline::of(curve)?;
        let at = |t: f64| {
            let s = stored.at(t);
            let p = self.onto(s)?;
            (length(sub(p, s)) <= *tolerance).then_some(p)
        };
        // the derivative at `t`, seen from the side `h` points to (`h`: the piece's length)
        let slope = |t: f64, h: f64| {
            let d = h * STEP;
            let (a, b, c) = (at(t)?, at(t + d)?, at(t + 2.0 * d)?);
            Some(mul(sub(mul(sub(b, a), 4.0), sub(c, a)), 0.5 / d))
        };
        // cubic pieces: [parameter, end], [point, third, third, point]
        let mut pieces: Vec<([f64; 2], [V3; 4])> = Vec::new();
        for span in knots.windows(2) {
            let mut n = 1;
            let cut = loop {
                let h = (span[1] - span[0]) / n as f64;
                let mut cut = Vec::with_capacity(n);
                let mut off: f64 = 0.0;
                for i in 0..n {
                    let a = span[0] + h * i as f64;
                    let b = if i + 1 == n { span[1] } else { a + h };
                    let (from, to) = (at(a)?, at(b)?);
                    let net = [
                        from,
                        add(from, mul(slope(a, h)?, h / 3.0)),
                        sub(to, mul(slope(b, -h)?, h / 3.0)),
                        to,
                    ];
                    for s in [0.25, 0.5, 0.75] {
                        let p = bezier(&net, s);
                        off = off.max(length(sub(self.onto(p)?, p)));
                    }
                    cut.push(([a, b], net));
                }
                if off <= FINE {
                    break cut;
                }
                n *= 2;
                if n > PIECES_MOST {
                    return None;
                }
            };
            pieces.extend(cut);
        }
        let (first, last) = (pieces.first()?, pieces.last()?);
        let mut knots = vec![first.0[0]];
        let mut multiplicities = vec![4];
        let mut points = vec![first.1[0], first.1[1]];
        for pair in pieces.windows(2) {
            let ([a, b], net) = pair[0];
            let ([_, c], next) = pair[1];
            let (before, after) = (
                mul(sub(net[3], net[2]), 1.0 / (b - a)),
                mul(sub(next[1], next[0]), 1.0 / (c - b)),
            );
            points.push(net[2]);
            let smooth = length(sub(before, after)) <= SAME * length(before);
            if !smooth {
                points.push(net[3]);
            }
            points.push(next[1]);
            knots.push(b);
            multiplicities.push(if smooth { 2 } else { 3 });
        }
        points.extend([last.1[2], last.1[3]]);
        knots.push(last.0[1]);
        multiplicities.push(4);
        Some(Curve::Spline {
            degree: 3,
            knots,
            multiplicities,
            points,
            weights: None,
            closed: *closed,
            tolerance: FINE,
        })
    }
}

fn net_points(curve: &Curve) -> usize {
    match curve {
        Curve::Spline { points, .. } => points.len(),
        _ => 0,
    }
}

fn length(v: V3) -> f64 {
    dot(v, v).sqrt()
}

fn bezier(net: &[V3; 4], s: f64) -> V3 {
    let r = 1.0 - s;
    add(
        add(mul(net[0], r * r * r), mul(net[1], 3.0 * r * r * s)),
        add(mul(net[2], 3.0 * r * s * s), mul(net[3], s * s * s)),
    )
}

/// `solid` with every edge between a plane and a torus on a curve within [`FINE`] of both, or
/// as it is where there is none to be written so, or where they would take more than
/// [`POINTS_MOST`] points. Its faces, vertices and other edges stay.
pub fn refined(solid: &Solid) -> Cow<'_, Solid> {
    within(solid, POINTS_MOST)
}

fn within(solid: &Solid, most: usize) -> Cow<'_, Solid> {
    let asked = |c: usize| matches!(solid.curves[c], Curve::Spline { tolerance, .. } if tolerance > FINE);
    if !solid.edges.iter().any(|e| asked(e.curve)) {
        return Cow::Borrowed(solid);
    }
    let mut sides: Vec<Vec<usize>> = vec![Vec::new(); solid.edges.len()];
    for face in &solid.faces {
        for l in &face.loops {
            if let Loop::Edges(uses) = l {
                for &(e, _) in uses {
                    sides[e].push(face.surface);
                }
            }
        }
    }
    // per curve what its edges lie on: one plane and one torus, the same for all of them
    let mut pairs: Vec<Option<Option<Pair>>> = vec![None; solid.curves.len()];
    for (edge, sides) in solid.edges.iter().zip(&sides) {
        if sides.is_empty() || !asked(edge.curve) {
            continue;
        }
        let pair = match sides[..] {
            [a, b] => Pair::of(&solid.surfaces[a], &solid.surfaces[b]),
            _ => None,
        };
        let known = &mut pairs[edge.curve];
        *known = match known {
            Some(other) if *other != pair => Some(None),
            _ => Some(pair),
        };
    }
    let mut finer: Vec<Option<Curve>> = vec![None; solid.curves.len()];
    let mut added = 0;
    for (c, pair) in pairs.iter().enumerate() {
        let Some(Some(pair)) = pair else { continue };
        let ends_on_it = solid
            .edges
            .iter()
            .filter(|e| e.curve == c)
            .flat_map(|e| [e.start, e.end])
            .all(|v| {
                let v = solid.points[v];
                pair.onto(v).is_some_and(|p| length(sub(p, v)) <= VERTEX_OFF)
            });
        if ends_on_it {
            finer[c] = pair.finer(&solid.curves[c]);
            if let (Some(new), old) = (&finer[c], &solid.curves[c]) {
                added += net_points(new).saturating_sub(net_points(old));
                if added > most {
                    return Cow::Borrowed(solid);
                }
            }
        }
    }
    if finer.iter().all(Option::is_none) {
        return Cow::Borrowed(solid);
    }
    let mut out = solid.clone();
    for (e, off) in out.edge_offs.iter_mut().enumerate() {
        if finer[solid.edges[e].curve].is_some() {
            let ends = [solid.edges[e].start, solid.edges[e].end].map(|v| solid.points[v]);
            *off = sides[e]
                .iter()
                .flat_map(|s| ends.map(|p| solid.surfaces[*s].distance(p).unwrap_or(0.0)))
                .fold(FINE, f64::max);
        }
    }
    out.edge_off = out.edge_offs.iter().copied().fold(0.0, f64::max);
    for (curve, finer) in out.curves.iter_mut().zip(finer) {
        if let Some(finer) = finer {
            *curve = finer;
        }
    }
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brep::{Edge, Face};

    const MAJOR: f64 = 3.0;
    const MINOR: f64 = 1.65;

    /// The height above the plane z = 0 at which the plane y = `a` cuts the torus about z,
    /// and its slope, by hand: h² = minor² − (√(x² + a²) − major)².
    fn height(a: f64, x: f64) -> f64 {
        let r = x.hypot(a) - MAJOR;
        (MINOR * MINOR - r * r).max(0.0).sqrt()
    }

    /// An edge of the plane y = `a` and the torus over `xs`, stored as cubic pieces between
    /// those places, with the tolerance the file states for it.
    fn solid(a: f64, xs: &[f64], tolerance: f64) -> Solid {
        let slope = |x: f64| {
            let r = x.hypot(a);
            if height(a, x) < 1e-6 {
                // the limit where the plane touches the torus at its waist (a = major − minor)
                return (MINOR / a).sqrt();
            }
            -(r - MAJOR) * x / r / height(a, x)
        };
        let at = |x: f64| [x, a, height(a, x)];
        let (n, mut points) = (xs.len(), vec![at(xs[0])]);
        for w in xs.windows(2) {
            let third = (w[1] - w[0]) / 3.0;
            points.push(add(at(w[0]), mul([1.0, 0.0, slope(w[0])], third)));
            points.push(sub(at(w[1]), mul([1.0, 0.0, slope(w[1])], third)));
            points.push(at(w[1]));
        }
        let mut multiplicities = vec![3; n];
        (multiplicities[0], multiplicities[n - 1]) = (4, 4);
        let face = |surface| Face {
            surface,
            forward: true,
            loops: vec![Loop::Edges(vec![(0, surface == 0)])],
            blends: Vec::new(),
            made: Vec::new(),
            matched: Vec::new(),
        };
        Solid {
            points: vec![at(xs[0]), at(xs[n - 1])],
            curves: vec![Curve::Spline {
                degree: 3,
                knots: xs.to_vec(),
                multiplicities,
                points,
                weights: None,
                closed: false,
                tolerance,
            }],
            edges: vec![Edge {
                start: 0,
                end: 1,
                curve: 0,
                forward: true,
            }],
            surfaces: vec![
                Surface::Plane {
                    origin: [0.0, a, 7.0],
                    normal: [0.0, 1.0, 0.0],
                    u: [1.0, 0.0, 0.0],
                },
                Surface::Torus {
                    centre: [0.0; 3],
                    axis: [0.0, 0.0, 1.0],
                    u: [1.0, 0.0, 0.0],
                    major: MAJOR,
                    minor: MINOR,
                    outward: true,
                },
            ],
            faces: vec![face(0), face(1)],
            edge_off: 0.004,
            edge_offs: vec![0.004],
            ..Solid::default()
        }
    }

    /// The largest distance of the edge's curve from the height calculated by hand, and the
    /// places of its ends.
    fn off(solid: &Solid, a: f64) -> f64 {
        let c = Spline::of(&solid.curves[0]).unwrap();
        let Curve::Spline { knots, .. } = &solid.curves[0] else {
            unreachable!()
        };
        let (lo, hi) = (knots[0], knots[knots.len() - 1]);
        (0..=1000)
            .map(|i| c.at(lo + (hi - lo) * i as f64 / 1000.0))
            .map(|p| (p[2] - height(a, p[0])).abs().max((p[1] - a).abs()))
            .fold(0.0, f64::max)
    }

    #[test]
    fn an_edge_of_a_plane_and_a_torus_is_written_on_both() {
        let (a, xs) = (3.175, [-1.8, 0.0, 1.8]);
        let stored = solid(a, &xs, 0.05);
        let before = off(&stored, a);
        assert!((1e-3..0.05).contains(&before), "{before}");
        let finer = refined(&stored);
        assert!(off(&finer, a) < 2e-6, "{}", off(&finer, a));
        // its ends and the vertices stay, and the file's uncertainty is that of the edges now
        assert_eq!(finer.points, stored.points);
        let c = Spline::of(&finer.curves[0]).unwrap();
        for (x, v) in [(xs[0], 0), (xs[2], 1)] {
            assert!(length(sub(c.at(x), stored.points[v])) < 1e-9);
        }
        assert_eq!(finer.edge_off, FINE);
        assert_eq!(crate::step::uncertainty(&stored), crate::step::UNCERTAINTY);
    }

    #[test]
    fn a_curve_further_off_than_its_tolerance_stays() {
        let a = 3.175;
        let stored = solid(a, &[-1.8, 0.0, 1.8], 1e-4);
        assert!(matches!(refined(&stored), Cow::Borrowed(_)));
        // an exact curve is not asked, nor one beside another kind of face
        assert!(matches!(
            refined(&solid(a, &[-1.8, 0.0, 1.8], 0.0)),
            Cow::Borrowed(_)
        ));
        let mut other = solid(a, &[-1.8, 0.0, 1.8], 0.05);
        other.faces[1].surface = 0;
        assert!(matches!(refined(&other), Cow::Borrowed(_)));
        // a vertex beside the curve
        let mut other = solid(a, &[-1.8, 0.0, 1.8], 0.05);
        other.points[1][2] += 1e-4;
        assert!(matches!(refined(&other), Cow::Borrowed(_)));
    }

    /// The plane touches the torus at its waist and the curve crosses itself there: the edge
    /// starts at that point, where no direction leads from one surface to the other.
    #[test]
    fn an_edge_from_the_point_where_the_surfaces_touch() {
        let a = MAJOR - MINOR;
        let stored = solid(a, &[0.0, 0.4, 0.8, 1.2, 1.6], 0.05);
        let before = off(&stored, a);
        assert!(before > 1e-5, "{before}");
        let finer = refined(&stored);
        assert!(off(&finer, a) < 2e-6, "{}", off(&finer, a));
        // across the touching point the two branches cannot be told apart by a point off both
        let across = solid(a, &[-0.3, 0.45], 0.5);
        assert!(matches!(refined(&across), Cow::Borrowed(_)));
    }

    #[test]
    fn a_solid_whose_finer_edges_take_too_many_points_stays() {
        let stored = solid(3.175, &[-1.8, 0.0, 1.8], 0.05);
        let added = net_points(&refined(&stored).curves[0]) - net_points(&stored.curves[0]);
        assert!(added > 0);
        assert!(matches!(within(&stored, added), Cow::Owned(_)));
        assert!(matches!(within(&stored, added - 1), Cow::Borrowed(_)));
    }
}
