//! The thumbnail of a drawing: the lines and areas of the visible layers on a
//! transparent background. Texts are not drawn.

use super::{Drawing, Layer, Shape, FOREGROUND};

const SS: usize = 2;
/// Pixels written at most; a drawing that needs more stays unfinished.
const BUDGET: usize = 100_000_000;
/// The foreground on light and dark pages alike.
const NEUTRAL: [u8; 3] = [128, 138, 150];

/// A `size` × `size` PNG, or `None` when there is no line to draw.
pub fn png(drawing: &Drawing, size: u32) -> Option<Vec<u8>> {
    let side = usize::try_from(size)
        .ok()
        .filter(|s| (16..=4096).contains(s))?;
    let visible: Vec<Layer> = drawing
        .layers
        .iter()
        .filter(|l| l.visible)
        .cloned()
        .collect();
    let bounds = super::board::bounds(&visible, true);
    let [x0, y0, x1, y1] = bounds?;
    let w = side * SS;
    let span = (x1 - x0).max(y1 - y0).max(1e-9);
    let scale = w as f64 * 0.94 / span;
    let place = move |x: f64, y: f64| {
        [
            w as f64 / 2.0 + (x - (x0 + x1) / 2.0) * scale,
            w as f64 / 2.0 - (y - (y0 + y1) / 2.0) * scale,
        ]
    };
    let mut canvas = Canvas::new(w, BUDGET);
    for layer in &visible {
        // a layer is composed on its own, so that what erases stays within it
        let mut own = Canvas::new(w, canvas.budget);
        for shape in &layer.shapes {
            paint(&mut own, shape, layer.color, scale, &place);
        }
        canvas.budget = own.budget;
        canvas.cover(&own);
    }
    let mut rgba = Vec::with_capacity(side * side * 4);
    for y in 0..side {
        for x in 0..side {
            let (mut sum, mut covered) = ([0u32; 3], 0u32);
            for dy in 0..SS {
                for dx in 0..SS {
                    let i = (y * SS + dy) * w + x * SS + dx;
                    if let Some(Some(c)) = canvas.pixels.get(i) {
                        for (s, &v) in sum.iter_mut().zip(c) {
                            *s += u32::from(v);
                        }
                        covered += 1;
                    }
                }
            }
            if covered == 0 {
                rgba.extend([0, 0, 0, 0]);
            } else {
                rgba.extend(sum.map(|s| (s / covered) as u8));
                // thin lines stay readable when scaled down
                rgba.push((covered * 510 / (SS * SS) as u32).min(255) as u8);
            }
        }
    }
    Some(crate::mesh::render::encode_png(size, size, &rgba))
}

fn paint(
    canvas: &mut Canvas,
    shape: &Shape,
    color: i32,
    scale: f64,
    place: &impl Fn(f64, f64) -> [f64; 2],
) {
    if !shape.g.is_empty() {
        // each object composed on its own costs a canvas
        let Some(left) = canvas.budget.checked_sub(canvas.w * canvas.w) else {
            return;
        };
        let mut own = Canvas::new(canvas.w, left);
        for part in &shape.g {
            paint(&mut own, part, color, scale, place);
        }
        canvas.budget = own.budget;
        if shape.e {
            canvas.cut(&own);
        } else {
            canvas.cover(&own);
        }
        return;
    }
    let color = (!shape.e).then(|| match shape.c.unwrap_or(color) {
        FOREGROUND => NEUTRAL,
        c => {
            let [_, r, g, b] = c.to_be_bytes();
            [r, g, b]
        }
    });
    let points: Vec<[f64; 2]> = shape
        .p
        .chunks_exact(2)
        .filter_map(|c| match *c {
            [x, y] => Some(place(x, y)),
            _ => None,
        })
        .collect();
    if shape.f {
        canvas.fill(&points, color);
        return;
    }
    let width = shape.w.map_or(0.0, |w| w * scale);
    if let [p] = points.as_slice() {
        canvas.line(*p, *p, width, color);
    }
    for (a, b) in points.iter().zip(points.iter().skip(1)) {
        canvas.line(*a, *b, width, color);
    }
}

struct Canvas {
    w: usize,
    pixels: Vec<Option<[u8; 3]>>,
    budget: usize,
}

impl Canvas {
    fn new(w: usize, budget: usize) -> Self {
        Canvas {
            w,
            pixels: vec![None; w * w],
            budget,
        }
    }

    /// Paints what `other` covers.
    fn cover(&mut self, other: &Canvas) {
        for (p, o) in self.pixels.iter_mut().zip(&other.pixels) {
            if o.is_some() {
                *p = *o;
            }
        }
    }

    /// Clears what `other` covers.
    fn cut(&mut self, other: &Canvas) {
        for (p, o) in self.pixels.iter_mut().zip(&other.pixels) {
            if o.is_some() {
                *p = None;
            }
        }
    }

    /// Sets the pixels `from..to` of row `y`; `false` when the budget is spent.
    fn run(&mut self, y: usize, from: f64, to: f64, color: Option<[u8; 3]>) -> bool {
        let from = from.max(0.0) as usize;
        let to = (to.max(0.0) as usize).min(self.w);
        if y >= self.w || from >= to {
            return true;
        }
        let Some(left) = self.budget.checked_sub(to - from) else {
            self.budget = 0;
            return false;
        };
        self.budget = left;
        let start = y * self.w;
        if let Some(row) = self.pixels.get_mut(start + from..start + to) {
            row.fill(color);
        }
        true
    }

    /// Fills a closed polygon (non-zero winding), sampled at pixel centres.
    fn fill(&mut self, points: &[[f64; 2]], color: Option<[u8; 3]>) {
        let (low, high) = points
            .iter()
            .fold((f64::MAX, f64::MIN), |(l, h), p| (l.min(p[1]), h.max(p[1])));
        let first = (low - 0.5).ceil().max(0.0) as usize;
        let last = ((high - 0.5).floor().max(-1.0) + 1.0) as usize;
        let mut crossings: Vec<(f64, i32)> = Vec::new();
        for y in first..last.min(self.w) {
            let centre = y as f64 + 0.5;
            crossings.clear();
            for (a, b) in points.iter().zip(points.iter().skip(1)) {
                if (a[1] <= centre) != (b[1] <= centre) {
                    let x = a[0] + (b[0] - a[0]) * (centre - a[1]) / (b[1] - a[1]);
                    crossings.push((x, if b[1] > a[1] { 1 } else { -1 }));
                }
            }
            self.budget = self.budget.saturating_sub(points.len() / 8);
            crossings.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut winding = 0;
            let mut start = 0.0;
            for &(x, direction) in &crossings {
                if winding == 0 {
                    start = x;
                }
                winding += direction;
                if winding == 0 && !self.run(y, start + 0.5, x + 0.5, color) {
                    return;
                }
            }
        }
    }

    /// A line with round ends, at least about two supersampled pixels wide.
    fn line(&mut self, a: [f64; 2], b: [f64; 2], width: f64, color: Option<[u8; 3]>) {
        let r = (width / 2.0).max(1.0);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let length = dx.hypot(dy);
        // the ends
        for centre in [a, b] {
            let first = (centre[1] - r - 0.5).ceil().max(0.0) as usize;
            let last = (centre[1] + r + 0.5).max(0.0) as usize;
            for y in first..last.min(self.w) {
                let off = y as f64 + 0.5 - centre[1];
                let half = (r * r - off * off).max(0.0).sqrt();
                if half > 0.0 && !self.run(y, centre[0] - half + 0.5, centre[0] + half + 0.5, color)
                {
                    return;
                }
            }
        }
        if length > 0.0 {
            let (nx, ny) = (-dy / length * r, dx / length * r);
            let corners = [
                [a[0] + nx, a[1] + ny],
                [b[0] + nx, b[1] + ny],
                [b[0] - nx, b[1] - ny],
                [a[0] - nx, a[1] - ny],
                [a[0] + nx, a[1] + ny],
            ];
            self.fill(&corners, color);
        }
    }
}
