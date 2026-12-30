//! The shapes a Gerber aperture leaves when it is flashed: the standard
//! templates (C, R, O, P) and aperture macros, after sections 4.3 to 4.5 of
//! the Gerber Layer Format Specification. Coordinates are relative to the
//! origin of the aperture, in the unit of the file.

use std::f64::consts::TAU;

use super::Shape;

/// Sides of a circle turned into a polyline.
const SEGMENTS: usize = 64;
const MAX_MACRO_PRIMITIVES: usize = 1_000;
const MAX_OUTLINE: usize = 5_001;
const MAX_EXPRESSION_DEPTH: usize = 32;

pub(super) enum Aperture {
    /// A solid or holed circle of this diameter: also draws lines.
    Circle { d: f64, hole: f64 },
    /// A solid rectangle may draw straight lines.
    Rect { w: f64, h: f64, hole: f64 },
    /// Any other shape: flashed only.
    Flash(Vec<Shape>),
    /// Defined in a way that is not read; uses of it are counted.
    Unsupported,
}

impl Aperture {
    /// The shapes of one flash at the origin.
    pub(super) fn flash(&self) -> Option<Vec<Shape>> {
        match *self {
            Aperture::Circle { d, hole } if hole <= 0.0 => Some(if d > 0.0 {
                vec![dot(0.0, 0.0, d)]
            } else {
                Vec::new()
            }),
            Aperture::Circle { d, hole } => Some(vec![filled(with_hole(
                circle(0.0, 0.0, d / 2.0, SEGMENTS),
                hole,
            ))]),
            Aperture::Rect { w, h, hole } => {
                Some(vec![filled(with_hole(rectangle(0.0, 0.0, w, h), hole))])
            }
            Aperture::Flash(ref shapes) => Some(shapes.clone()),
            Aperture::Unsupported => None,
        }
    }
}

pub(super) fn dot(x: f64, y: f64, d: f64) -> Shape {
    Shape {
        p: vec![x, y],
        w: Some(d),
        ..Shape::default()
    }
}

fn filled(points: Vec<[f64; 2]>) -> Shape {
    Shape {
        p: points.into_iter().flatten().collect(),
        f: true,
        ..Shape::default()
    }
}

/// A closed circle as `n` segments, counter-clockwise from angle 0.
fn circle(x: f64, y: f64, r: f64, n: usize) -> Vec<[f64; 2]> {
    (0..=n)
        .map(|i| {
            let a = TAU * (i % n) as f64 / n as f64;
            [x + r * a.cos(), y + r * a.sin()]
        })
        .collect()
}

/// A closed rectangle around `x, y`, counter-clockwise.
fn rectangle(x: f64, y: f64, w: f64, h: f64) -> Vec<[f64; 2]> {
    let (a, b) = (w / 2.0, h / 2.0);
    [[a, -b], [a, b], [-a, b], [-a, -b], [a, -b]]
        .map(|[px, py]| [x + px, y + py])
        .to_vec()
}

/// Cuts a round hole around the origin out of a closed counter-clockwise
/// outline: a cut-in from the first point to the circle, walked clockwise.
fn with_hole(mut outline: Vec<[f64; 2]>, hole: f64) -> Vec<[f64; 2]> {
    if hole <= 0.0 {
        return outline;
    }
    let Some(&[x, y]) = outline.first() else {
        return outline;
    };
    let start = y.atan2(x);
    for i in 0..=SEGMENTS {
        let a = start - TAU * i as f64 / SEGMENTS as f64;
        outline.push([hole / 2.0 * a.cos(), hole / 2.0 * a.sin()]);
    }
    outline.push([x, y]);
    outline
}

/// A standard aperture: `template` is `C`, `R`, `O` or `P`.
pub(super) fn standard(template: &str, p: &[f64]) -> Aperture {
    let at = |i: usize| p.get(i).copied().unwrap_or(0.0);
    let valid = p.iter().all(|v| v.is_finite()) && !p.is_empty() && at(0) >= 0.0;
    // a second hole size is the deprecated rectangular hole
    match template {
        "C" if valid && p.len() <= 2 => Aperture::Circle {
            d: at(0),
            hole: at(1),
        },
        "R" if valid && (2..=3).contains(&p.len()) => Aperture::Rect {
            w: at(0),
            h: at(1),
            hole: at(2),
        },
        "O" if valid && (2..=3).contains(&p.len()) => {
            let (w, h, hole) = (at(0), at(1), at(2));
            let d = w.min(h);
            let (dx, dy) = ((w - d) / 2.0, (h - d) / 2.0);
            if hole <= 0.0 {
                let mut shape = dot(-dx, -dy, d);
                if dx > 0.0 || dy > 0.0 {
                    shape.p.extend([dx, dy]);
                }
                Aperture::Flash(vec![shape])
            } else {
                // two half circles around the ends
                let from = if w >= h { -TAU / 4.0 } else { 0.0 };
                let mut outline: Vec<[f64; 2]> = Vec::new();
                for (sign, turn) in [(1.0, 0.0), (-1.0, TAU / 2.0)] {
                    for i in 0..=SEGMENTS / 2 {
                        let a = from + turn + TAU * i as f64 / SEGMENTS as f64;
                        outline
                            .push([sign * dx + d / 2.0 * a.cos(), sign * dy + d / 2.0 * a.sin()]);
                    }
                }
                if let Some(&first) = outline.first() {
                    outline.push(first);
                }
                Aperture::Flash(vec![filled(with_hole(outline, hole))])
            }
        }
        "P" if valid && (2..=4).contains(&p.len()) => {
            let n = at(1);
            if !(3.0..=12.0).contains(&n) || n.fract() != 0.0 {
                return Aperture::Unsupported;
            }
            let mut outline = circle(0.0, 0.0, at(0) / 2.0, n as usize);
            rotate(&mut outline, at(2));
            Aperture::Flash(vec![filled(with_hole(outline, at(3)))])
        }
        _ => Aperture::Unsupported,
    }
}

/// Turns points around the origin, counter-clockwise, by degrees.
fn rotate(points: &mut [[f64; 2]], degrees: f64) {
    let (sin, cos) = degrees.to_radians().sin_cos();
    for p in points {
        let [x, y] = *p;
        *p = [x * cos - y * sin, x * sin + y * cos];
    }
}

/// The body of an aperture macro (without the `AM<name>*`), with the
/// parameters of the `AD` command.
pub(super) fn macro_aperture(body: &[String], parameters: &[f64]) -> Aperture {
    match composed(body, parameters) {
        Some(shapes) => Aperture::Flash(shapes),
        None => Aperture::Unsupported,
    }
}

fn composed(body: &[String], parameters: &[f64]) -> Option<Vec<Shape>> {
    if body.len() > MAX_MACRO_PRIMITIVES {
        return None;
    }
    let mut variables: Vec<(u32, f64)> = parameters
        .iter()
        .enumerate()
        .map(|(i, &v)| (i as u32 + 1, v))
        .collect();
    let mut shapes = Vec::new();
    let mut points = 0usize;
    for block in body {
        let block = block.trim();
        if let Some(rest) = block.strip_prefix('$') {
            let (n, value) = rest.split_once('=')?;
            let n: u32 = n.trim().parse().ok()?;
            let value = evaluate(value, &variables)?;
            variables.retain(|v| v.0 != n);
            variables.push((n, value));
            continue;
        }
        // a comment primitive: code 0, a space, any text
        if block.is_empty() || block == "0" || block.starts_with("0 ") {
            continue;
        }
        let v: Vec<f64> = block
            .split(',')
            .map(|field| evaluate(field, &variables))
            .collect::<Option<_>>()?;
        points += primitive(&v, &mut shapes)?;
        if points > MAX_OUTLINE * 8 {
            return None;
        }
    }
    // primitives with exposure off erase what the macro drew before them
    Some(if shapes.iter().any(|s| s.e) {
        vec![Shape {
            g: shapes,
            ..Shape::default()
        }]
    } else {
        shapes
    })
}

/// Adds one primitive and returns how many points it needed.
fn primitive(v: &[f64], shapes: &mut Vec<Shape>) -> Option<usize> {
    let at = |i: usize| v.get(i).copied();
    let code = at(0)?;
    if code.fract() != 0.0 {
        return None;
    }
    let off = |i: usize| at(i).map(|e| e == 0.0);
    let polygon = |mut outline: Vec<[f64; 2]>, degrees: f64, erase: bool| {
        rotate(&mut outline, degrees);
        let mut shape = filled(outline);
        shape.e = erase;
        shape
    };
    let before = shapes.len();
    match code as i64 {
        1 => {
            let d = at(2)?;
            let mut centre = [[at(3)?, at(4)?]];
            rotate(&mut centre, at(5).unwrap_or(0.0));
            let [[x, y]] = centre;
            if d > 0.0 {
                let mut shape = dot(x, y, d);
                shape.e = off(1)?;
                shapes.push(shape);
            }
        }
        // 2 is the deprecated name of 20
        2 | 20 => {
            let w = at(2)?;
            let (x1, y1, x2, y2) = (at(3)?, at(4)?, at(5)?, at(6)?);
            let length = (x2 - x1).hypot(y2 - y1);
            if length > 0.0 && w > 0.0 {
                let (nx, ny) = (-(y2 - y1) / length * w / 2.0, (x2 - x1) / length * w / 2.0);
                let outline = vec![
                    [x1 - nx, y1 - ny],
                    [x2 - nx, y2 - ny],
                    [x2 + nx, y2 + ny],
                    [x1 + nx, y1 + ny],
                    [x1 - nx, y1 - ny],
                ];
                shapes.push(polygon(outline, at(7)?, off(1)?));
            }
        }
        21 => {
            let outline = rectangle(at(4)?, at(5)?, at(2)?, at(3)?);
            shapes.push(polygon(outline, at(6)?, off(1)?));
        }
        4 => {
            let n = at(2)?;
            if n < 2.0 || n.fract() != 0.0 || n as usize >= MAX_OUTLINE {
                return None;
            }
            let n = n as usize;
            let outline = (0..=n)
                .map(|i| Some([at(3 + 2 * i)?, at(4 + 2 * i)?]))
                .collect::<Option<Vec<_>>>()?;
            shapes.push(polygon(outline, at(5 + 2 * n).unwrap_or(0.0), off(1)?));
        }
        5 => {
            let n = at(2)?;
            if !(3.0..=12.0).contains(&n) || n.fract() != 0.0 {
                return None;
            }
            let outline = circle(at(3)?, at(4)?, at(5)? / 2.0, n as usize);
            shapes.push(polygon(outline, at(6)?, off(1)?));
        }
        // thermal: a ring with four gaps along the axes, always exposed
        7 => {
            let (x, y, outer, inner) = (at(1)?, at(2)?, at(3)? / 2.0, at(4)? / 2.0);
            let (half, degrees) = (at(5)? / 2.0, at(6)?);
            if !(outer > inner && inner >= 0.0 && half >= 0.0) {
                return None;
            }
            if half < outer {
                for quadrant in 0..4 {
                    let mut piece = thermal_piece(outer, inner, half);
                    rotate(&mut piece, 90.0 * f64::from(quadrant));
                    for p in &mut piece {
                        *p = [p[0] + x, p[1] + y];
                    }
                    shapes.push(polygon(piece, degrees, false));
                }
            }
        }
        // the deprecated primitives 6 (moiré) and 22 are not read
        _ => return None,
    }
    Some(
        shapes
            .get(before..)
            .unwrap_or_default()
            .iter()
            .map(|s| s.p.len() / 2)
            .sum(),
    )
}

/// The part of a thermal in the first quadrant: the ring of radii `inner` to
/// `outer`, further than `half` from both axes.
fn thermal_piece(outer: f64, inner: f64, half: f64) -> Vec<[f64; 2]> {
    const N: usize = 16;
    let arc = |r: f64, from: f64, to: f64| {
        (0..=N).map(move |i| {
            let a = from + (to - from) * i as f64 / N as f64;
            [r * a.cos(), r * a.sin()]
        })
    };
    let start = (half / outer).clamp(0.0, 1.0).asin();
    let end = TAU / 4.0 - start;
    if end <= start {
        return Vec::new();
    }
    let mut out: Vec<[f64; 2]> = arc(outer, start, end).collect();
    // with a wide gap the two gap edges meet before the inner circle
    if half * std::f64::consts::SQRT_2 >= inner {
        out.push([half, half]);
    } else {
        let start = (half / inner).asin();
        out.extend(arc(inner, TAU / 4.0 - start, start));
    }
    if let Some(&first) = out.first() {
        out.push(first);
    }
    out
}

/// A macro expression: `+ - x / ( )`, numbers and `$n` (unset: 0).
fn evaluate(text: &str, variables: &[(u32, f64)]) -> Option<f64> {
    let mut chars: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
    chars.reverse();
    let value = sum(&mut chars, variables, 0)?;
    (chars.is_empty() && value.is_finite()).then_some(value)
}

/// `rest` holds the remaining characters in reverse order.
fn sum(rest: &mut Vec<char>, v: &[(u32, f64)], depth: usize) -> Option<f64> {
    let mut value = product(rest, v, depth)?;
    while let Some(&op @ ('+' | '-')) = rest.last() {
        rest.pop();
        let next = product(rest, v, depth)?;
        value = if op == '+' {
            value + next
        } else {
            value - next
        };
    }
    Some(value)
}

fn product(rest: &mut Vec<char>, v: &[(u32, f64)], depth: usize) -> Option<f64> {
    let mut value = factor(rest, v, depth)?;
    while let Some(&op @ ('x' | 'X' | '/')) = rest.last() {
        rest.pop();
        let next = factor(rest, v, depth)?;
        value = if op == '/' {
            value / next
        } else {
            value * next
        };
    }
    Some(value)
}

fn factor(rest: &mut Vec<char>, v: &[(u32, f64)], depth: usize) -> Option<f64> {
    if depth > MAX_EXPRESSION_DEPTH {
        return None;
    }
    match rest.pop()? {
        '-' => Some(-factor(rest, v, depth + 1)?),
        '+' => factor(rest, v, depth + 1),
        '(' => {
            let value = sum(rest, v, depth + 1)?;
            (rest.pop()? == ')').then_some(value)
        }
        first => {
            let variable = first == '$';
            let mut number = String::new();
            if !variable {
                number.push(first);
            }
            while let Some(&c) = rest.last() {
                if !(c.is_ascii_digit() || (c == '.' && !variable)) {
                    break;
                }
                number.push(c);
                rest.pop();
            }
            if variable {
                let n: u32 = number.parse().ok()?;
                Some(v.iter().find(|e| e.0 == n).map_or(0.0, |e| e.1))
            } else {
                number.parse().ok()
            }
        }
    }
}
