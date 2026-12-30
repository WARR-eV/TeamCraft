//! Contour area and cut length of a flat part. A number is only given when
//! there is nothing to guess: every line of a cut layer belongs to a closed
//! contour, no contour branches, doubles another or crosses one.

use std::collections::{HashMap, HashSet};

use super::{Cut, Layer};

/// Endpoints closer than this (millimetres) are one point.
const JOIN: f64 = 0.01;
/// Comparisons of the crossing check at most.
const MAX_COMPARISONS: usize = 5_000_000;

/// Layers whose lines are not cut, by the words in their name: bend and
/// tangent lines and arc centre marks of flat pattern exports.
const NOT_CUT: [&str; 3] = ["bend", "tangent", "arc_cent"];

#[derive(Clone, Debug)]
pub(super) struct Curve {
    pub points: Vec<[f64; 2]>,
    pub length: f64,
    /// Area between the chords and the curve, signed like the shoelace sum.
    pub extra: f64,
    pub layer: usize,
}

impl Curve {
    pub fn line(from: [f64; 2], to: [f64; 2]) -> Curve {
        Curve {
            points: vec![from, to],
            length: (to[0] - from[0]).hypot(to[1] - from[1]),
            extra: 0.0,
            layer: 0,
        }
    }
}

pub(super) fn polyline_length(points: &[[f64; 2]]) -> f64 {
    points
        .iter()
        .zip(points.iter().skip(1))
        .map(|(a, b)| (b[0] - a[0]).hypot(b[1] - a[1]))
        .sum()
}

/// Twice the signed area below a polyline (terms of the shoelace formula).
fn shoelace(points: &[[f64; 2]], origin: [f64; 2]) -> f64 {
    points
        .iter()
        .zip(points.iter().skip(1))
        .map(|(a, b)| {
            (a[0] - origin[0]) * (b[1] - origin[1]) - (b[0] - origin[0]) * (a[1] - origin[1])
        })
        .sum()
}

#[derive(Default)]
pub(super) struct Analysis {
    pub cut: Option<Cut>,
    pub notes: Vec<String>,
}

fn refused(mut notes: Vec<String>, why: &str) -> Analysis {
    notes.push(format!("{why}, so no area or cut length is given."));
    Analysis { cut: None, notes }
}

/// Points that are one within [`JOIN`].
#[derive(Default)]
struct Nodes {
    grid: HashMap<(i64, i64), Vec<usize>>,
    points: Vec<[f64; 2]>,
}

impl Nodes {
    fn id(&mut self, p: [f64; 2]) -> usize {
        let cell = |v: f64| (v / JOIN).floor() as i64;
        let (x, y) = (cell(p[0]), cell(p[1]));
        for dx in -1..=1 {
            for dy in -1..=1 {
                let key = (x.saturating_add(dx), y.saturating_add(dy));
                for &i in self.grid.get(&key).into_iter().flatten() {
                    let near = self
                        .points
                        .get(i)
                        .is_some_and(|q| (q[0] - p[0]).hypot(q[1] - p[1]) <= JOIN);
                    if near {
                        return i;
                    }
                }
            }
        }
        let i = self.points.len();
        self.points.push(p);
        self.grid.entry((x, y)).or_default().push(i);
        i
    }
}

/// What makes two curves the same line, rounded and the same for a curve and
/// its reverse: for an open one its ends and the point half way, for a closed
/// one (wherever it starts) the centre of its points; both with the length.
fn same_line(curve: &Curve) -> [i64; 7] {
    let cell = |v: f64| (v / JOIN).round() as i64;
    let point = |p: [f64; 2]| (cell(p[0]), cell(p[1]));
    let length = cell(curve.length);
    let first = curve.points.first().copied().unwrap_or_default();
    let last = curve.points.last().copied().unwrap_or_default();
    if point(first) == point(last) {
        let count = curve.points.len().saturating_sub(1).max(1);
        let sum = curve
            .points
            .iter()
            .take(count)
            .fold([0.0, 0.0], |s, p| [s[0] + p[0], s[1] + p[1]]);
        let (x, y) = point([sum[0] / count as f64, sum[1] / count as f64]);
        return [x, y, x, y, x, y, length];
    }
    let (a, b) = (point(first), point(last));
    let ((ax, ay), (bx, by)) = if a <= b { (a, b) } else { (b, a) };
    let half = polyline_length(&curve.points) / 2.0;
    let mut walked = 0.0;
    let mut middle = a;
    for (a, b) in curve.points.iter().zip(curve.points.iter().skip(1)) {
        let step = (b[0] - a[0]).hypot(b[1] - a[1]);
        if walked + step >= half && step > 0.0 {
            let t = (half - walked) / step;
            middle = point([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
            break;
        }
        walked += step;
    }
    [ax, ay, bx, by, middle.0, middle.1, length]
}

/// A closed contour: its outline and its area.
struct Contour {
    outline: Vec<[f64; 2]>,
    area: f64,
}

/// Whether two segments cross inside both (touching does not count).
fn cross(a: [[f64; 2]; 2], b: [[f64; 2]; 2]) -> bool {
    let side = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| {
        let v = (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
        let scale = (q[0] - p[0]).hypot(q[1] - p[1]) * JOIN;
        if v > scale {
            1
        } else if v < -scale {
            -1
        } else {
            0
        }
    };
    side(a[0], a[1], b[0]) * side(a[0], a[1], b[1]) < 0
        && side(b[0], b[1], a[0]) * side(b[0], b[1], a[1]) < 0
}

/// Whether any two segments of the contours cross; `None` when there are too
/// many to tell.
fn crossing(contours: &[Contour]) -> Option<bool> {
    let mut segments: Vec<[[f64; 2]; 2]> = contours
        .iter()
        .flat_map(|c| {
            c.outline
                .iter()
                .zip(c.outline.iter().skip(1))
                .map(|(a, b)| [*a, *b])
        })
        .collect();
    let low = |s: &[[f64; 2]; 2]| s[0][0].min(s[1][0]);
    segments.sort_by(|a, b| low(a).total_cmp(&low(b)));
    let mut comparisons = 0usize;
    for (i, a) in segments.iter().enumerate() {
        let right = a[0][0].max(a[1][0]);
        for b in segments.iter().skip(i + 1) {
            if low(b) > right {
                break;
            }
            comparisons += 1;
            if comparisons > MAX_COMPARISONS {
                return None;
            }
            if cross(*a, *b) {
                return Some(true);
            }
        }
    }
    Some(false)
}

fn inside(point: [f64; 2], outline: &[[f64; 2]]) -> bool {
    let mut inside = false;
    for (a, b) in outline.iter().zip(outline.iter().skip(1)) {
        if (a[1] > point[1]) != (b[1] > point[1])
            && point[0] < a[0] + (point[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
        {
            inside = !inside;
        }
    }
    inside
}

pub(super) fn analyse(layers: &[Layer], curves: &[Curve]) -> Analysis {
    let mut notes = Vec::new();
    let mut left_out = Vec::new();
    let mut used = Vec::new();
    for curve in curves {
        let Some(layer) = layers.get(curve.layer) else {
            continue;
        };
        if !layer.visible {
            continue;
        }
        let name = layer.name.to_lowercase();
        if NOT_CUT.iter().any(|w| name.contains(w)) {
            if !left_out.contains(&layer.name) {
                left_out.push(layer.name.clone());
            }
            continue;
        }
        if curve.length > JOIN {
            used.push(curve);
        }
    }
    if used.is_empty() {
        return Analysis::default();
    }
    if !left_out.is_empty() {
        notes.push(format!(
            "Not counted as cut lines (by the layer name): {}.",
            left_out.join(", ")
        ));
    }

    let mut seen = HashSet::new();
    if !used.iter().all(|c| seen.insert(same_line(c))) {
        return refused(notes, "Lines lie on top of each other");
    }

    let mut nodes = Nodes::default();
    // ends of the curves that are not closed in themselves
    let mut edges: Vec<(usize, usize, &Curve)> = Vec::new();
    let mut at_node: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut contours = Vec::new();
    for curve in &used {
        let (Some(&first), Some(&last)) = (curve.points.first(), curve.points.last()) else {
            continue;
        };
        let (from, to) = (nodes.id(first), nodes.id(last));
        if from == to {
            let area = (shoelace(&curve.points, first) / 2.0 + curve.extra).abs();
            contours.push(Contour {
                outline: curve.points.clone(),
                area,
            });
        } else {
            let e = edges.len();
            edges.push((from, to, curve));
            at_node.entry(from).or_default().push(e);
            at_node.entry(to).or_default().push(e);
        }
    }
    if at_node.values().any(|e| e.len() != 2) {
        return refused(notes, "Not every line belongs to a closed contour");
    }
    let mut done = vec![false; edges.len()];
    for start in 0..edges.len() {
        if done.get(start).copied().unwrap_or(true) {
            continue;
        }
        let Some(&(first, _, _)) = edges.get(start) else {
            continue;
        };
        let mut node = first;
        let mut edge = start;
        let mut outline: Vec<[f64; 2]> = Vec::new();
        let mut extra = 0.0;
        loop {
            let Some(&(from, to, curve)) = edges.get(edge) else {
                break;
            };
            if let Some(d) = done.get_mut(edge) {
                *d = true;
            }
            if from == node {
                outline.extend(curve.points.iter().copied());
                extra += curve.extra;
                node = to;
            } else {
                outline.extend(curve.points.iter().rev().copied());
                extra -= curve.extra;
                node = from;
            }
            let next = at_node
                .get(&node)
                .into_iter()
                .flatten()
                .copied()
                .find(|&e| !done.get(e).copied().unwrap_or(true));
            match next {
                Some(e) => edge = e,
                None => break,
            }
        }
        let origin = outline.first().copied().unwrap_or_default();
        outline.push(origin);
        let area = (shoelace(&outline, origin) / 2.0 + extra).abs();
        contours.push(Contour { outline, area });
    }
    match crossing(&contours) {
        Some(false) => {}
        Some(true) => return refused(notes, "Contours cross"),
        None => return refused(notes, "The contours are too complex to check"),
    }
    let outer = contours
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.area.total_cmp(&b.1.area));
    let Some((outer_index, outer)) = outer else {
        return Analysis { cut: None, notes };
    };
    let all_inside = contours.iter().enumerate().all(|(i, c)| {
        i == outer_index
            || c.outline
                .first()
                .is_some_and(|&p| inside(p, &outer.outline))
    });
    if !all_inside {
        notes.push("There is more than one outer contour, so no area is given.".into());
    }
    Analysis {
        cut: Some(Cut {
            outer_area_mm2: all_inside.then_some(outer.area),
            length_mm: used.iter().map(|c| c.length).sum(),
            contours: u32::try_from(contours.len()).unwrap_or(u32::MAX),
        }),
        notes,
    }
}
