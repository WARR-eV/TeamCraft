//! The edges of the exact solid for *Measure*: how long an edge is, the circle
//! it lies on, and points along it to show it and to click it.
//!
//! The curve stored for an edge can be longer than the edge. So its part
//! between the two corners is looked for, and has to run through the three
//! points the reader gives inside the edge; otherwise the edge has no length.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use autodesk_brep::brep::{Curve, Solid};
use serde::{Deserialize, Serialize};

use super::{add, beside, cross, dot, edges_of, length, mul, sub, tenth_micron, tidy};
use super::{EDGE_OFF, P, TOLERANCE};

/// How far an edge may bend away from the straight pieces drawn for it (mm),
/// and the most pieces between two knots or in a quarter of a turn.
const DRAWN_OFF: f64 = 0.02;
const MAX_PIECES: u32 = 64;
/// Points of all edges of a part together at most (each about 25 bytes as
/// JSON); the shortest edges are left out.
const MAX_POINTS: usize = 200_000;
/// How sure a length is (mm).
const LENGTH_OFF: f64 = 1e-6;
/// Steps between two knots at most to get there.
const MAX_STEPS: u32 = 4096;
/// Steps between two knots to find a point on a spline.
const SEARCH_STEPS: u32 = 16;
/// How far a corner may be off the curve that ends there, and the curve off
/// the points inside the edge (mm): to draw the edge along it, and to give
/// the edge a length and a circle.
const LIMIT: f64 = TOLERANCE + EDGE_OFF;
const SURE: f64 = TOLERANCE;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeKind {
    Line,
    /// All around.
    Circle,
    /// A part of a circle.
    Arc,
    Curve,
}

/// The circle of an edge.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Round {
    pub centre: P,
    pub axis: P,
    pub radius: f64,
}

/// An edge of the part, in millimetres.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EdgeLine {
    pub kind: EdgeKind,
    /// `x, y, z` of points along the edge; the first and the last are its
    /// corners, on a circle the same one.
    pub points: Vec<f64>,
    /// The point halfway along an arc.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub middle: Option<P>,
    /// Along the edge; `None` when it cannot be told for sure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<f64>,
    #[serde(flatten)]
    pub round: Option<Round>,
    /// The faces it bounds, as indices into [`super::Surfaces::faces`].
    pub faces: Vec<usize>,
}

/// The edges of the solid, and how many are left out for their number.
/// `places`: per face of the solid its index in [`super::Surfaces::faces`].
pub(super) fn lines(solid: &Solid, places: &[Option<usize>]) -> (Vec<EdgeLine>, usize) {
    let mut faces: Vec<Vec<usize>> = vec![Vec::new(); solid.edges.len()];
    for (face, place) in solid.faces.iter().zip(places) {
        let Some(place) = *place else { continue };
        for edge in edges_of(face) {
            if let Some(faces) = faces.get_mut(edge) {
                faces.push(place);
            }
        }
    }
    let lines = faces.into_iter().enumerate().filter_map(|(e, faces)| {
        // with one face on both sides it is a seam, which nobody sees
        let seam = matches!(faces.as_slice(), [a, b] if a == b);
        if faces.is_empty() || seam {
            return None;
        }
        Some(EdgeLine {
            faces,
            ..line(solid, e)?
        })
    });
    limited(lines.collect(), MAX_POINTS)
}

/// The longest edges that have at most `most` points together, and the number
/// of the others.
fn limited(mut lines: Vec<EdgeLine>, most: usize) -> (Vec<EdgeLine>, usize) {
    let points = |line: &EdgeLine| line.points.len() / 3;
    if lines.iter().map(points).sum::<usize>() <= most {
        return (lines, 0);
    }
    let long = |line: &EdgeLine| line.length.unwrap_or_default();
    lines.sort_by(|a, b| long(b).total_cmp(&long(a)));
    let mut sum = 0;
    let kept = lines.iter().take_while(|line| {
        sum += points(line);
        sum <= most
    });
    let kept = kept.count();
    let left_out = lines.len() - kept;
    lines.truncate(kept);
    (lines, left_out)
}

/// The edge `e` without its faces; `None` when the file has no such edge.
fn line(solid: &Solid, e: usize) -> Option<EdgeLine> {
    let edge = solid.edges.get(e)?;
    let ends = [*solid.points.get(edge.start)?, *solid.points.get(edge.end)?];
    let inner = *solid.inner.get(e)?;
    if !ends.iter().chain(&inner).flatten().all(|c| c.is_finite()) {
        return None;
    }
    let curve = solid.curves.get(edge.curve)?;
    let all_around = edge.start == edge.end;
    let found = match curve {
        Curve::Line { .. } => {
            let points = ends.to_vec();
            return Some(edge_line(
                EdgeKind::Line,
                points,
                Some(length(sub(ends[1], ends[0]))),
                None,
            ));
        }
        Curve::Ellipse { .. } => on_ellipse(curve, ends, inner, all_around),
        Curve::Spline { .. } => on_spline(curve, ends, inner),
    };
    Some(found.unwrap_or_else(|| {
        let [a, b, c] = inner;
        let points = vec![ends[0], a, b, c, ends[1]];
        edge_line(EdgeKind::Curve, points, None, None)
    }))
}

fn edge_line(kind: EdgeKind, points: Vec<P>, long: Option<f64>, round: Option<Round>) -> EdgeLine {
    let last = points.len().saturating_sub(1);
    let points = points.into_iter().enumerate();
    EdgeLine {
        kind,
        // the corners are measured, the points between them only drawn
        points: points
            .flat_map(|(k, p)| {
                if k == 0 || k == last {
                    tidy(p)
                } else {
                    p.map(tenth_micron)
                }
            })
            .collect(),
        middle: None,
        length: long.filter(|l| l.is_finite()).map(super::round),
        round,
        faces: Vec::new(),
    }
}

/// An edge on a circle or ellipse, given by the angles of its points.
fn on_ellipse(curve: &Curve, ends: [P; 2], inner: [P; 3], all_around: bool) -> Option<EdgeLine> {
    let &Curve::Ellipse {
        centre,
        normal,
        major,
        radius,
        ratio,
    } = curve
    else {
        return None;
    };
    let minor = cross(normal, major);
    let at = |angle: f64| {
        let (sin, cos) = angle.sin_cos();
        let across = add(mul(major, radius * cos), mul(minor, radius * ratio * sin));
        add(centre, across)
    };
    let angle = |p: P| {
        let from = sub(p, centre);
        (dot(from, minor) / ratio).atan2(dot(from, major))
    };
    let [start, end] = ends;
    let [a, b, c] = inner;
    let way = [start, a, b, c, end];
    let off = way.map(|p| length(sub(at(angle(p)), p)));
    let off = off.into_iter().fold(0.0, f64::max);
    if off > LIMIT {
        return None;
    }
    // each of the four pieces is a quarter of the way, so at most of a turn
    let mut turn = 0.0;
    for pair in way.windows(2) {
        let &[from, to] = pair else { continue };
        let step = (angle(to) - angle(from) + PI).rem_euclid(TAU) - PI;
        if step.abs() > FRAC_PI_2 + 0.01 {
            return None;
        }
        turn += step;
    }
    if all_around {
        if (turn.abs() - TAU).abs() > 0.01 {
            return None;
        }
        turn = TAU.copysign(turn);
    }
    let from = angle(start);
    let breaks = [0.0, 0.25, 0.5, 0.75, 1.0].map(|k| from + turn * k);
    let mut points = drawn(&at, &breaks);
    set_ends(&mut points, ends);
    if off > SURE {
        return Some(edge_line(EdgeKind::Curve, points, None, None));
    }
    if (ratio - 1.0).abs() > 1e-9 {
        return Some(edge_line(EdgeKind::Curve, points, long(&at, &breaks), None));
    }
    let kind = if all_around {
        EdgeKind::Circle
    } else {
        EdgeKind::Arc
    };
    let round = Round {
        centre: tidy(centre),
        axis: normal,
        radius: super::round(radius),
    };
    let long = radius.abs() * turn.abs();
    let middle = (!all_around).then(|| tidy(at(from + turn / 2.0)));
    Some(EdgeLine {
        middle,
        ..edge_line(kind, points, Some(long), Some(round))
    })
}

/// An edge on a spline.
fn on_spline(curve: &Curve, ends: [P; 2], inner: [P; 3]) -> Option<EdgeLine> {
    let Curve::Spline {
        knots, tolerance, ..
    } = curve
    else {
        return None;
    };
    // within the knots there is always a point
    let at = |t: f64| curve.spline_point(t).unwrap_or([f64::NAN; 3]);
    let off = |p: P, t: f64| length(sub(at(t), p));
    let near = |p: P, t: f64| off(p, t) <= LIMIT;
    let [starts, ends_at] = ends.map(|p| {
        let mut places: Vec<f64> = nearest(&at, knots, p).into_iter().collect();
        // a closed spline begins and ends in one place
        places.extend(knots.first().into_iter().chain(knots.last()));
        places.retain(|&t| near(p, t));
        places
    });
    let mut runs = starts
        .iter()
        .flat_map(|&from| ends_at.iter().map(move |&to| [from, to]));
    let [from, to] = runs.find(|&[from, to]| {
        let on = |k: f64, p: P| near(p, from + (to - from) * k);
        let [a, b, c] = inner;
        from != to && on(0.25, a) && on(0.5, b) && on(0.75, c)
    })?;
    let mut breaks = vec![from];
    let between = knots
        .iter()
        .copied()
        .filter(|&t| t > from.min(to) && t < from.max(to));
    if from < to {
        breaks.extend(between);
    } else {
        breaks.extend(between.rev());
    }
    breaks.push(to);
    let mut points = drawn(&at, &breaks);
    set_ends(&mut points, ends);
    let [start, end] = ends;
    // the spline can stand for another curve, which it follows only so closely
    let sure = off(start, from).max(off(end, to)) <= SURE && *tolerance <= SURE;
    let long = sure.then(|| long(&at, &breaks)).flatten();
    Some(edge_line(EdgeKind::Curve, points, long, None))
}

/// Where a spline comes closest to `p`.
fn nearest(at: &dyn Fn(f64) -> P, knots: &[f64], p: P) -> Option<f64> {
    let off = |t: f64| length(sub(at(t), p));
    let mut best: Option<(f64, f64, f64)> = None;
    for pair in knots.windows(2) {
        let &[a, b] = pair else { continue };
        let step = (b - a) / f64::from(SEARCH_STEPS);
        for k in 0..=SEARCH_STEPS {
            let t = a + step * f64::from(k);
            let d = off(t);
            let closer = match best {
                Some((least, ..)) => d < least,
                None => true,
            };
            if closer {
                best = Some((d, t, step));
            }
        }
    }
    let (_, t, step) = best?;
    let (mut low, mut high) = (t - step, t + step);
    for _ in 0..60 {
        let third = (high - low) / 3.0;
        if off(low + third) <= off(high - third) {
            high -= third;
        } else {
            low += third;
        }
    }
    // outside the knots the curve stands still
    let within = ((low + high) / 2.0).min(*knots.last()?);
    Some(within.max(*knots.first()?))
}

/// Points along a curve through its parameters `breaks`, so many that it
/// bends at most [`DRAWN_OFF`] away from the pieces between them.
fn drawn(at: &dyn Fn(f64) -> P, breaks: &[f64]) -> Vec<P> {
    let mut out: Vec<P> = breaks.first().map(|&t| at(t)).into_iter().collect();
    for pair in breaks.windows(2) {
        let &[a, b] = pair else { continue };
        let points = |pieces: u32| -> Vec<P> {
            (0..=pieces)
                .map(|k| at(a + (b - a) * f64::from(k) / f64::from(pieces)))
                .collect()
        };
        let mut pieces = 1;
        let mut found = points(pieces);
        while pieces < MAX_PIECES {
            let finer = points(2 * pieces);
            let bent = finer.windows(3).step_by(2).map(|three| match three {
                &[a, p, b] => beside(p, a, b),
                _ => 0.0,
            });
            // a bend to both sides can go through the middle of a piece
            let straight = bent.fold(0.0, f64::max) <= DRAWN_OFF;
            if straight && pieces > 1 {
                break;
            }
            (pieces, found) = (2 * pieces, finer);
        }
        out.extend(found.into_iter().skip(1));
    }
    out
}

fn set_ends(points: &mut [P], [start, end]: [P; 2]) {
    if let Some(p) = points.first_mut() {
        *p = start;
    }
    if let Some(p) = points.last_mut() {
        *p = end;
    }
}

/// The length of a curve through its parameters `breaks`: that of chords,
/// ever more of them. Their error is a quarter with half the step, so two
/// lengths tell the rest of it.
fn long(at: &dyn Fn(f64) -> P, breaks: &[f64]) -> Option<f64> {
    let mut sum = 0.0;
    for pair in breaks.windows(2) {
        let &[a, b] = pair else { continue };
        let chords = |steps: u32| {
            let mut last = at(a);
            let mut sum = 0.0;
            for k in 1..=steps {
                let next = at(a + (b - a) * f64::from(k) / f64::from(steps));
                sum += length(sub(next, last));
                last = next;
            }
            sum
        };
        let mut steps = 8;
        let mut coarse = chords(steps);
        let mut before = f64::NAN;
        loop {
            steps *= 2;
            let fine = chords(steps);
            let better = fine + (fine - coarse) / 3.0;
            if (better - before).abs() <= LENGTH_OFF {
                sum += better;
                break;
            }
            if steps >= MAX_STEPS {
                return None;
            }
            (coarse, before) = (fine, better);
        }
    }
    Some(sum)
}

#[cfg(test)]
mod tests {
    use std::f64::consts::FRAC_1_SQRT_2;

    use autodesk_brep::brep;

    use super::*;

    /// A solid with nothing but one edge; `inner` are its points inside.
    fn one(curve: Curve, ends: [P; 2], inner: [P; 3]) -> Solid {
        let all_around = ends[0] == ends[1];
        let mut solid = Solid::default();
        solid.points.extend(ends);
        solid.curves.push(curve);
        solid.inner.push(inner);
        solid.edges.push(brep::Edge {
            start: 0,
            end: usize::from(!all_around),
            curve: 0,
            forward: true,
        });
        solid
    }

    fn ellipse(radius: f64, ratio: f64) -> Curve {
        Curve::Ellipse {
            centre: [1.0, 2.0, 3.0],
            normal: [0.0, 0.0, 1.0],
            major: [1.0, 0.0, 0.0],
            radius,
            ratio,
        }
    }

    /// Points of that ellipse at these degrees.
    fn at<const N: usize>(radius: f64, ratio: f64, degrees: [f64; N]) -> [P; N] {
        degrees.map(|d| {
            let (sin, cos) = d.to_radians().sin_cos();
            [1.0 + radius * cos, 2.0 + radius * ratio * sin, 3.0]
        })
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn a_straight_edge_and_circles() {
        let ends = [[0.0, 0.0, 0.0], [3.0, 4.0, 0.0]];
        let straight = Curve::Line {
            origin: [0.0; 3],
            direction: [0.6, 0.8, 0.0],
        };
        let found = line(&one(straight, ends, [ends[1]; 3]), 0).unwrap();
        assert_eq!((found.kind, found.length), (EdgeKind::Line, Some(5.0)));
        assert_eq!(found.points, [0.0, 0.0, 0.0, 3.0, 4.0, 0.0]);

        let [p] = at(5.0, 1.0, [20.0]);
        let around = one(
            ellipse(5.0, 1.0),
            [p, p],
            at(5.0, 1.0, [110.0, 200.0, 290.0]),
        );
        let found = line(&around, 0).unwrap();
        assert_eq!(found.kind, EdgeKind::Circle);
        assert!(close(found.length.unwrap(), TAU * 5.0));
        let round = found.round.unwrap();
        assert_eq!((round.centre, round.radius), ([1.0, 2.0, 3.0], 5.0));
        assert_eq!(found.middle, None);

        // over the place where the angles begin again, in both directions
        for (from, to) in [(300.0, 420.0), (60.0, -60.0)] {
            let part = |k: f64| from + (to - from) * k;
            let ends = at(5.0, 1.0, [from, to]);
            let inner = at(5.0, 1.0, [part(0.25), part(0.5), part(0.75)]);
            let found = line(&one(ellipse(5.0, 1.0), ends, inner), 0).unwrap();
            assert_eq!(found.kind, EdgeKind::Arc);
            assert!(close(found.length.unwrap(), 5.0 * TAU / 3.0));
            let [x, y, z] = found.middle.unwrap();
            assert!(close(x, 6.0) && close(y, 2.0) && close(z, 3.0));
        }
    }

    #[test]
    fn the_points_follow_the_edge() {
        let [p] = at(40.0, 1.0, [0.0]);
        let around = one(
            ellipse(40.0, 1.0),
            [p, p],
            at(40.0, 1.0, [90.0, 180.0, 270.0]),
        );
        let found = line(&around, 0).unwrap();
        for pair in found.points.windows(6).step_by(3) {
            let middle = [0, 1].map(|k| (pair[k] + pair[k + 3]) / 2.0);
            let radius = (middle[0] - 1.0).hypot(middle[1] - 2.0);
            assert!(40.0 - radius < DRAWN_OFF + 1e-3, "{radius}");
        }
        assert!(found.points.len() / 3 < 300);
    }

    #[test]
    fn the_length_of_an_ellipse() {
        // half axes 5 and 3: 25.526998863398...
        let [p] = at(5.0, 0.6, [0.0]);
        let around = one(
            ellipse(5.0, 0.6),
            [p, p],
            at(5.0, 0.6, [90.0, 180.0, 270.0]),
        );
        let found = line(&around, 0).unwrap();
        assert_eq!((found.kind, found.round), (EdgeKind::Curve, None));
        assert!((found.length.unwrap() - 25.526_998_863).abs() < 1e-5);
    }

    /// A quarter of a circle of 80 mm about the origin.
    fn quarter() -> Curve {
        Curve::Spline {
            degree: 2,
            knots: vec![0.0, 1.0],
            multiplicities: vec![3, 3],
            points: vec![[80.0, 0.0, 0.0], [80.0, 80.0, 0.0], [0.0, 80.0, 0.0]],
            weights: Some(vec![1.0, FRAC_1_SQRT_2, 1.0]),
            closed: false,
            tolerance: 0.0,
        }
    }

    #[test]
    fn a_spline_counts_only_between_the_corners() {
        let curve = quarter();
        let on = |t: f64| curve.spline_point(t).unwrap();
        let turn = |t: f64| on(t)[1].atan2(on(t)[0]);
        for [from, to] in [[0.0, 1.0], [0.2, 0.7], [0.7, 0.2]] {
            let inner = [0.25, 0.5, 0.75].map(|k| on(from + (to - from) * k));
            let solid = one(curve.clone(), [on(from), on(to)], inner);
            let found = line(&solid, 0).unwrap();
            let expected = 80.0 * (turn(to) - turn(from)).abs();
            assert!(close(found.length.unwrap(), expected), "{from} {to}");
            assert_eq!(found.points[..3], tidy(on(from)));
            assert_eq!(found.points[found.points.len() - 3..], tidy(on(to)));
        }
    }

    #[test]
    fn a_spline_that_only_comes_near_its_curve_has_no_length() {
        let mut curve = quarter();
        let on = |t: f64| quarter().spline_point(t).unwrap();
        for (off, sure) in [(0.004, true), (0.006, false), (f64::NAN, false)] {
            if let Curve::Spline { tolerance, .. } = &mut curve {
                *tolerance = off;
            }
            let inner = [0.25, 0.5, 0.75].map(on);
            let found = line(&one(curve.clone(), [on(0.0), on(1.0)], inner), 0).unwrap();
            assert_eq!(found.length.is_some(), sure, "{off}");
            assert!(found.points.len() > 15, "drawn along the spline");
        }
    }

    #[test]
    fn an_edge_that_does_not_fit_its_curve_has_no_length() {
        let curve = quarter();
        let on = |t: f64| curve.spline_point(t).unwrap();
        // a corner beside the curve, points inside on another part of it
        let inner = [0.3, 0.5, 0.7].map(on);
        for solid in [
            one(curve.clone(), [on(0.0), [0.0, 81.0, 0.0]], inner),
            one(curve.clone(), [on(0.0), on(0.4)], inner),
            one(
                ellipse(5.0, 1.0),
                at(6.0, 1.0, [0.0, 90.0]),
                at(6.0, 1.0, [22.5, 45.0, 67.5]),
            ),
        ] {
            let found = line(&solid, 0).unwrap();
            assert_eq!((found.kind, found.length), (EdgeKind::Curve, None));
            assert_eq!((found.points.len(), found.round), (15, None));
        }
        // close enough to draw the edge along its curve, not to measure it
        let beside = [0.0, 80.03, 0.0];
        let along = [0.25, 0.5, 0.75].map(on);
        let found = line(&one(curve.clone(), [on(0.0), beside], along), 0).unwrap();
        assert_eq!(found.length, None);
        assert!(found.points.len() > 15);
        let lost = one(curve, [[f64::NAN; 3], [0.0; 3]], inner);
        assert_eq!(line(&lost, 0), None);
    }

    #[test]
    fn with_too_many_points_the_shortest_are_left_out() {
        let edge = |long: Option<f64>| edge_line(EdgeKind::Line, vec![[0.0; 3]; 2], long, None);
        let lines = vec![
            edge(Some(1.0)),
            edge(None),
            edge(Some(3.0)),
            edge(Some(2.0)),
        ];
        assert_eq!(limited(lines.clone(), 8), (lines.clone(), 0));
        let (kept, left_out) = limited(lines, 5);
        let long: Vec<_> = kept.iter().map(|line| line.length).collect();
        assert_eq!((long, left_out), (vec![Some(3.0), Some(2.0)], 2));
    }

    #[test]
    fn circles_are_flat_in_json() {
        let [p] = at(5.0, 1.0, [0.0]);
        let around = one(
            ellipse(5.0, 1.0),
            [p, p],
            at(5.0, 1.0, [90.0, 180.0, 270.0]),
        );
        let found = line(&around, 0).unwrap();
        let json = serde_json::to_value(&found).unwrap();
        assert_eq!(json["kind"], "circle");
        assert_eq!(json["radius"], 5.0);
        assert_eq!(serde_json::from_value::<EdgeLine>(json).unwrap(), found);
        let straight = edge_line(EdgeKind::Line, vec![[0.0; 3]; 2], None, None);
        let json = serde_json::to_value(&straight).unwrap();
        assert!(json.get("length").is_none() && json.get("radius").is_none());
        assert_eq!(serde_json::from_value::<EdgeLine>(json).unwrap(), straight);
    }
}
