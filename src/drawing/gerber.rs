//! Gerber layer files (RS-274X, X2 and X3), after the Gerber Layer Format
//! Specification; see `docs/src/research/gerber-preview.md`. One file gives
//! one layer in millimetres (in the units of the file when it names none).
//! What is not understood is counted, and what would move or invert the whole
//! image (negative image, incremental coordinates, offsets) is refused.

use std::collections::HashMap;
use std::f64::consts::TAU;

use anyhow::{bail, Result};

use super::aperture::{self, Aperture};
use super::{board, Drawing, Layer, Shape, MAX_POINTS};

const MAX_APERTURES: usize = 10_000;
const MAX_MACROS: usize = 1_000;
const MAX_REPEATS: u32 = 10_000;
/// Longest distance of an arc from its polyline, in millimetres.
const ARC_TOLERANCE: f64 = 0.005;

#[derive(Clone, Copy, PartialEq)]
enum Plot {
    Linear,
    Clockwise,
    Counterclockwise,
}

#[derive(Clone, Copy)]
struct Format {
    integer: u32,
    decimal: u32,
    trailing_omitted: bool,
}

struct Reader {
    /// Millimetres per unit of the file; `None` while it names no unit.
    scale: Option<f64>,
    format: Option<Format>,
    at: [f64; 2],
    plot: Plot,
    /// `G75` given (`Some(true)`) or `G74` (`Some(false)`).
    multi_quadrant: Option<bool>,
    /// Contours of the open region statement.
    region: Option<Vec<Vec<[f64; 2]>>>,
    clear: bool,
    mirror: [f64; 2],
    rotation: f64,
    scaling: f64,
    aperture: Option<u32>,
    apertures: HashMap<u32, Aperture>,
    macros: HashMap<String, Vec<String>>,
    /// Start of the open step and repeat block and its repetitions.
    repeat: Option<(usize, u32, u32, f64, f64)>,
    /// Depth of block aperture definitions, which are not read.
    block: u32,
    /// The last operation was a plot (`D01`).
    plotted: bool,
    ended: bool,
    shapes: Vec<Shape>,
    points: usize,
    skipped: u32,
    function: Vec<String>,
    negative: bool,
}

pub(super) fn read(data: &[u8]) -> Result<Drawing> {
    let text = String::from_utf8_lossy(data);
    let mut r = Reader {
        scale: None,
        format: None,
        at: [0.0; 2],
        plot: Plot::Linear,
        multi_quadrant: None,
        region: None,
        clear: false,
        mirror: [1.0, 1.0],
        rotation: 0.0,
        scaling: 1.0,
        aperture: None,
        apertures: HashMap::new(),
        macros: HashMap::new(),
        repeat: None,
        block: 0,
        plotted: false,
        ended: false,
        shapes: Vec::new(),
        points: 0,
        skipped: 0,
        function: Vec::new(),
        negative: false,
    };
    let mut rest: &str = &text;
    while !r.ended {
        rest = rest.trim_start();
        if let Some(after) = rest.strip_prefix('%') {
            let Some(end) = after.find('%') else { break };
            r.extended(after.get(..end).unwrap_or_default())?;
            rest = after.get(end + 1..).unwrap_or_default();
        } else {
            let Some(end) = rest.find('*') else { break };
            r.word(rest.get(..end).unwrap_or_default())?;
            rest = rest.get(end + 1..).unwrap_or_default();
        }
    }
    r.finish()
}

impl Reader {
    /// The commands between two `%`.
    fn extended(&mut self, body: &str) -> Result<()> {
        let body: String = body.chars().filter(|c| *c != '\r' && *c != '\n').collect();
        let blocks: Vec<&str> = body
            .split('*')
            .map(str::trim)
            .filter(|b| !b.is_empty())
            .collect();
        let Some(first) = blocks.first().copied() else {
            return Ok(());
        };
        if let Some(name) = first.strip_prefix("AM") {
            if self.macros.len() >= MAX_MACROS {
                bail!("The Gerber file has too many aperture macros.");
            }
            let body = blocks.iter().skip(1).map(|b| (*b).to_string()).collect();
            self.macros.insert(name.to_string(), body);
            return Ok(());
        }
        for command in blocks {
            self.parameter(command)?;
        }
        Ok(())
    }

    fn parameter(&mut self, command: &str) -> Result<()> {
        let code = command.get(..2).unwrap_or_default();
        let value = command.get(2..).unwrap_or_default();
        match code {
            "FS" => self.format_specification(value)?,
            "MO" => match value {
                "MM" => self.scale = Some(1.0),
                "IN" => self.scale = Some(25.4),
                _ => bail!("The Gerber file names an unknown unit."),
            },
            "AD" => self.define(value)?,
            "LP" => self.clear = value == "C",
            "LM" => {
                self.mirror = [
                    if value.contains('X') { -1.0 } else { 1.0 },
                    if value.contains('Y') { -1.0 } else { 1.0 },
                ];
            }
            "LR" => {
                self.rotation = value
                    .parse()
                    .ok()
                    .filter(|v: &f64| v.is_finite())
                    .unwrap_or(0.0)
            }
            "LS" => {
                self.scaling = value
                    .parse()
                    .ok()
                    .filter(|v: &f64| v.is_finite() && *v > 0.0)
                    .unwrap_or(1.0);
            }
            "AB" => {
                if let Some(number) = value.strip_prefix('D') {
                    self.block += 1;
                    if let Ok(number) = number.parse() {
                        self.insert(number, Aperture::Unsupported)?;
                    }
                } else {
                    self.block = self.block.saturating_sub(1);
                }
            }
            "SR" if self.block == 0 => self.step_and_repeat(value)?,
            "TF" => {
                if let Some(value) = value.strip_prefix(".FileFunction,") {
                    self.function = value.split(',').map(str::to_string).collect();
                } else if value == ".FilePolarity,Negative" {
                    self.negative = true;
                }
            }
            "IP" if value != "POS" => {
                bail!("The Gerber file is a negative image, which is not shown.")
            }
            "OF" | "SF" | "MI" | "AS" | "IR" => {
                // each has a default that changes nothing
                let neutral = ["A0B0", "A1B1", "A1.0B1.0", "AXBY", "0", ""];
                if !neutral.contains(&value) {
                    bail!(
                        "The Gerber file moves or turns its image with a command that is not read."
                    );
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn format_specification(&mut self, value: &str) -> Result<()> {
        let trailing_omitted = value.starts_with('T');
        if value.get(..2).is_none_or(|v| v.ends_with('I')) {
            bail!("The Gerber file uses incremental coordinates, which are not read.");
        }
        let digits = |axis: char| {
            let at = value.find(axis)?;
            let mut d = value.get(at + 1..)?.chars().map(|c| c.to_digit(10));
            Some((d.next()??, d.next()??))
        };
        match (digits('X'), digits('Y')) {
            (Some(x), Some(y)) if x == y && x.0 <= 6 && x.1 <= 6 => {
                self.format = Some(Format {
                    integer: x.0,
                    decimal: x.1,
                    trailing_omitted,
                });
                Ok(())
            }
            _ => bail!("The Gerber file does not state a readable coordinate format."),
        }
    }

    fn insert(&mut self, number: u32, aperture: Aperture) -> Result<()> {
        if self.apertures.len() >= MAX_APERTURES {
            bail!("The Gerber file has too many apertures.");
        }
        self.apertures.insert(number, aperture);
        Ok(())
    }

    /// `ADD<number><template>[,p1Xp2…]`, without the `AD`.
    fn define(&mut self, value: &str) -> Result<()> {
        let Some(value) = value.strip_prefix('D') else {
            return Ok(());
        };
        let digits = value.len() - value.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let Ok(number) = value.get(..digits).unwrap_or_default().parse() else {
            return Ok(());
        };
        let call = value.get(digits..).unwrap_or_default();
        let (name, parameters) = call.split_once(',').unwrap_or((call, ""));
        let parameters: Option<Vec<f64>> = parameters
            .split('X')
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(|p| p.parse().ok().filter(|v: &f64| v.is_finite()))
            .collect();
        let aperture = match (parameters, self.macros.get(name)) {
            (Some(p), Some(body)) => aperture::macro_aperture(body, &p),
            (Some(p), None) => aperture::standard(name, &p),
            (None, _) => Aperture::Unsupported,
        };
        self.insert(number, aperture)
    }

    fn step_and_repeat(&mut self, value: &str) -> Result<()> {
        self.close_repeat()?;
        if value.is_empty() {
            return Ok(());
        }
        let field = |letter: char| {
            let at = value.find(letter)? + 1;
            let rest = value.get(at..)?;
            let end = rest.find(['X', 'Y', 'I', 'J']).unwrap_or(rest.len());
            rest.get(..end)?.parse::<f64>().ok()
        };
        let count = |v: Option<f64>| v.filter(|v| *v >= 1.0).map(|v| v.min(1e6) as u32);
        let (Some(x), Some(y)) = (count(field('X')), count(field('Y'))) else {
            self.skipped += 1;
            return Ok(());
        };
        if x.saturating_mul(y) > MAX_REPEATS {
            bail!("The Gerber file repeats a block too often to preview.");
        }
        let scale = self.scale.unwrap_or(1.0);
        let (i, j) = (field('I').unwrap_or(0.0), field('J').unwrap_or(0.0));
        self.repeat = Some((self.shapes.len(), x, y, i * scale, j * scale));
        Ok(())
    }

    /// Copies the block: along Y first, then along X.
    fn close_repeat(&mut self) -> Result<()> {
        let Some((start, nx, ny, dx, dy)) = self.repeat.take() else {
            return Ok(());
        };
        let block: Vec<Shape> = self.shapes.split_off(start.min(self.shapes.len()));
        let points: usize = block.iter().map(Shape::points).sum();
        let total = points.saturating_mul(nx as usize * ny as usize);
        self.points = self.points.saturating_sub(points).saturating_add(total);
        if self.points > MAX_POINTS {
            bail!("The drawing is too complex to preview.");
        }
        if block.is_empty() {
            return Ok(());
        }
        for x in 0..nx {
            for y in 0..ny {
                let (ox, oy) = (f64::from(x) * dx, f64::from(y) * dy);
                for shape in &block {
                    let mut copy = shape.clone();
                    copy.apply(&|[px, py]| [px + ox, py + oy], 1.0);
                    self.shapes.push(copy);
                }
            }
        }
        Ok(())
    }

    /// A command ending in `*`.
    fn word(&mut self, word: &str) -> Result<()> {
        let word = word.trim();
        if let Some(comment) = word
            .strip_prefix("G04")
            .or_else(|| word.strip_prefix("G4 "))
        {
            // attributes written as comments, for readers without them
            if let Some(value) = comment.trim().strip_prefix("#@! TF.FileFunction,") {
                self.function = value.split(',').map(|s| s.trim().to_string()).collect();
            }
            return Ok(());
        }
        let mut fields = Vec::new();
        let mut chars = word.chars().filter(|c| !c.is_whitespace()).peekable();
        while let Some(letter) = chars.next() {
            let mut number = String::new();
            while let Some(&c) = chars.peek() {
                if !(c.is_ascii_digit() || c == '+' || c == '-' || c == '.') {
                    break;
                }
                number.push(c);
                chars.next();
            }
            fields.push((letter, number));
        }
        let mut coordinates: [Option<String>; 4] = [None, None, None, None];
        let mut operation = None;
        for (letter, number) in fields {
            let code = || number.parse::<u32>().ok();
            match letter {
                'G' => match code() {
                    Some(1) => self.plot = Plot::Linear,
                    Some(2) => self.plot = Plot::Clockwise,
                    Some(3) => self.plot = Plot::Counterclockwise,
                    Some(36) => self.region = Some(Vec::new()),
                    Some(37) => self.close_region()?,
                    Some(70) => self.scale = Some(25.4),
                    Some(71) => self.scale = Some(1.0),
                    Some(74) => self.multi_quadrant = Some(false),
                    Some(75) => self.multi_quadrant = Some(true),
                    Some(91) => {
                        bail!("The Gerber file uses incremental coordinates, which are not read.")
                    }
                    Some(54 | 55 | 90) => {}
                    _ => self.skipped += 1,
                },
                'M' => match code() {
                    Some(0 | 2) => self.ended = true,
                    Some(1) => {}
                    _ => self.skipped += 1,
                },
                'D' => match code() {
                    Some(n @ 1..=3) => operation = Some(n),
                    Some(n) if n >= 10 => self.aperture = Some(n),
                    _ => self.skipped += 1,
                },
                'X' => coordinates[0] = Some(number),
                'Y' => coordinates[1] = Some(number),
                'I' => coordinates[2] = Some(number),
                'J' => coordinates[3] = Some(number),
                _ => self.skipped += 1,
            }
        }
        // coordinates without an operation repeat a plot (deprecated)
        if operation.is_none() && coordinates.iter().any(Option::is_some) {
            if self.plotted {
                operation = Some(1);
            } else {
                self.skipped += 1;
            }
        }
        let Some(operation) = operation else {
            return Ok(());
        };
        if self.block > 0 {
            return Ok(());
        }
        self.operate(operation, &coordinates)
    }

    fn number(&self, text: &str) -> Result<f64> {
        let Some(format) = self.format else {
            bail!("The Gerber file states no coordinate format before its first coordinate.");
        };
        let (sign, digits) = match text.strip_prefix('-') {
            Some(digits) => (-1.0, digits),
            None => (1.0, text.strip_prefix('+').unwrap_or(text)),
        };
        let width = (format.integer + format.decimal) as usize;
        if digits.is_empty() || digits.len() > 15 || !digits.bytes().all(|b| b.is_ascii_digit()) {
            bail!("The Gerber file has a coordinate that is not a whole number.");
        }
        let mut digits = digits.to_string();
        if format.trailing_omitted {
            while digits.len() < width {
                digits.push('0');
            }
        }
        let value: f64 = digits.parse()?;
        Ok(sign * value / 10f64.powi(format.decimal as i32) * self.scale.unwrap_or(1.0))
    }

    fn operate(&mut self, operation: u32, c: &[Option<String>; 4]) -> Result<()> {
        let value = |i: usize| {
            c.get(i)
                .and_then(Option::as_deref)
                .map(|t| self.number(t))
                .transpose()
        };
        let from = self.at;
        let to = [value(0)?.unwrap_or(from[0]), value(1)?.unwrap_or(from[1])];
        let offset = [value(2)?.unwrap_or(0.0), value(3)?.unwrap_or(0.0)];
        self.at = to;
        self.plotted = operation == 1;
        match operation {
            1 => self.draw(from, to, offset),
            2 => {
                if let Some(region) = &mut self.region {
                    region.push(vec![to]);
                }
                Ok(())
            }
            _ => self.flash(to),
        }
    }

    /// How far an arc turns from `from` to `to` around `centre`, 0 to 360°.
    fn sweep(&self, from: [f64; 2], to: [f64; 2], centre: [f64; 2]) -> f64 {
        let angle = |p: [f64; 2]| (p[1] - centre[1]).atan2(p[0] - centre[0]);
        let turned = if self.plot == Plot::Counterclockwise {
            angle(to) - angle(from)
        } else {
            angle(from) - angle(to)
        };
        turned.rem_euclid(TAU)
    }

    /// The centre of a single quadrant arc, whose offsets have no sign: of the
    /// four candidates the one with the least deviation that turns at most 90°.
    fn quadrant_centre(&self, from: [f64; 2], to: [f64; 2], offset: [f64; 2]) -> Option<[f64; 2]> {
        let [i, j] = offset.map(f64::abs);
        [[i, j], [i, -j], [-i, j], [-i, -j]]
            .into_iter()
            .map(|[i, j]| [from[0] + i, from[1] + j])
            .filter(|&centre| self.sweep(from, to, centre) <= TAU / 4.0 + 0.01)
            .map(|centre| {
                let radius = |p: [f64; 2]| (p[0] - centre[0]).hypot(p[1] - centre[1]);
                ((radius(from) - radius(to)).abs(), centre)
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, centre)| centre)
    }

    /// The points of a plot from `from` to `to`; `None` for an arc without a
    /// centre or without a stated quadrant mode.
    fn path(&self, from: [f64; 2], to: [f64; 2], offset: [f64; 2]) -> Option<Vec<[f64; 2]>> {
        if self.plot == Plot::Linear {
            return Some(vec![from, to]);
        }
        let centre = match self.multi_quadrant? {
            true => [from[0] + offset[0], from[1] + offset[1]],
            // an arc of 0°, not a circle as in multi quadrant mode
            false if from == to => return Some(vec![from, to]),
            false => self.quadrant_centre(from, to, offset)?,
        };
        let radius = |p: [f64; 2]| (p[0] - centre[0]).hypot(p[1] - centre[1]);
        let angle = |p: [f64; 2]| (p[1] - centre[1]).atan2(p[0] - centre[0]);
        let (r0, r1) = (radius(from), radius(to));
        if !(r0 > 0.0 && r0.is_finite() && r1.is_finite()) {
            return None;
        }
        let ccw = self.plot == Plot::Counterclockwise;
        let sweep = if from == to {
            TAU
        } else {
            self.sweep(from, to, centre)
        };
        let step = 2.0 * (1.0 - ARC_TOLERANCE / r0.max(ARC_TOLERANCE)).acos();
        let n = (sweep / step.max(1e-3)).ceil().clamp(1.0, 2048.0) as usize;
        let n = n.max((sweep / (TAU / 16.0)).ceil() as usize);
        let direction = if ccw { 1.0 } else { -1.0 };
        let mut points: Vec<[f64; 2]> = (0..n)
            .map(|i| {
                let t = i as f64 / n as f64;
                let a = angle(from) + direction * sweep * t;
                let r = r0 + (r1 - r0) * t;
                [centre[0] + r * a.cos(), centre[1] + r * a.sin()]
            })
            .collect();
        points.push(to);
        Some(points)
    }

    fn draw(&mut self, from: [f64; 2], to: [f64; 2], offset: [f64; 2]) -> Result<()> {
        let path = self.path(from, to, offset);
        if let Some(region) = &mut self.region {
            let Some(path) = path else {
                self.skipped += 1;
                return Ok(());
            };
            if region.is_empty() {
                region.push(vec![from]);
            }
            if let Some(contour) = region.last_mut() {
                self.points += path.len();
                contour.extend(path.into_iter().skip(1));
            }
            if self.points > MAX_POINTS {
                bail!("The drawing is too complex to preview.");
            }
            return Ok(());
        }
        let scale = self.scale.unwrap_or(1.0) * self.scaling;
        let shape = match (path, self.aperture.and_then(|n| self.apertures.get(&n))) {
            (Some(path), Some(&Aperture::Circle { d, .. })) => Shape {
                p: path.into_iter().flatten().collect(),
                w: Some(d * scale),
                ..Shape::default()
            },
            (Some(path), Some(&Aperture::Rect { w, h, hole }))
                if hole <= 0.0 && self.rotation == 0.0 && self.plot == Plot::Linear =>
            {
                Shape {
                    p: swept_rectangle(from, to, w * scale, h * scale),
                    f: true,
                    ..Shape::default()
                }
            }
            _ => {
                self.skipped += 1;
                return Ok(());
            }
        };
        self.push(shape)
    }

    fn close_region(&mut self) -> Result<()> {
        for contour in self.region.take().unwrap_or_default() {
            if contour.len() < 2 {
                continue;
            }
            let (Some(first), Some(last)) = (contour.first(), contour.last()) else {
                continue;
            };
            // closed to the file's resolution
            if (first[0] - last[0]).hypot(first[1] - last[1]) > 1e-4 {
                self.skipped += 1;
                continue;
            }
            self.points = self.points.saturating_sub(contour.len());
            self.push(Shape {
                p: contour.into_iter().flatten().collect(),
                f: true,
                ..Shape::default()
            })?;
        }
        Ok(())
    }

    fn flash(&mut self, at: [f64; 2]) -> Result<()> {
        let scale = self.scale.unwrap_or(1.0);
        let shapes = self
            .aperture
            .and_then(|n| self.apertures.get(&n))
            .and_then(Aperture::flash);
        let (Some(shapes), None) = (shapes, &self.region) else {
            self.skipped += 1;
            return Ok(());
        };
        let factor = scale * self.scaling;
        let [mx, my] = self.mirror;
        let (sin, cos) = self.rotation.to_radians().sin_cos();
        // scaled and mirrored, then turned, then put at the flash point
        let place = |[x, y]: [f64; 2]| {
            let (x, y) = (x * factor * mx, y * factor * my);
            [at[0] + x * cos - y * sin, at[1] + x * sin + y * cos]
        };
        for mut shape in shapes {
            shape.apply(&place, factor);
            self.push(shape)?;
        }
        Ok(())
    }

    fn push(&mut self, mut shape: Shape) -> Result<()> {
        self.points = self.points.saturating_add(shape.points());
        if self.points > MAX_POINTS {
            bail!("The drawing is too complex to preview.");
        }
        // inside a flashed object `e` erases within it; the object itself
        // erases from the layer when the polarity is clear
        shape.e = self.clear;
        self.shapes.push(shape);
        Ok(())
    }

    fn finish(mut self) -> Result<Drawing> {
        if self.format.is_none() {
            bail!("This is not a readable Gerber file (no coordinate format).");
        }
        self.close_repeat()?;
        let role = board::role_of_function(&self.function);
        let mut notes = Vec::new();
        if self.scale.is_none() {
            notes.push("The file names no unit, so no size is given.".to_string());
        }
        if !self.ended {
            notes.push("The file does not end with M02; it may be cut off.".to_string());
        }
        if self.negative {
            notes.push(
                "The file is marked as a negative: its image is where material is left out."
                    .to_string(),
            );
        }
        let layer = Layer {
            name: if role.is_empty() { "Gerber" } else { role }.to_string(),
            color: board::color(role),
            visible: true,
            role: role.to_string(),
            shapes: self.shapes,
            texts: Vec::new(),
        };
        let mut drawing = Drawing {
            unit: if self.scale.is_some() { "mm" } else { "" }.to_string(),
            layers: vec![layer],
            skipped: self.skipped,
            notes,
            ..Drawing::default()
        };
        // the board ends on the centre line of its outline
        drawing.bounds = board::bounds(&drawing.layers, role != "outline");
        if self.scale.is_some() && self.ended && self.skipped == 0 {
            drawing.size_mm = drawing.bounds.map(|[x0, y0, x1, y1]| [x1 - x0, y1 - y0]);
        }
        Ok(drawing)
    }
}

/// The area a `w` × `h` rectangle covers when moved from `a` to `b`: the
/// convex hull of the rectangle at both ends.
fn swept_rectangle(a: [f64; 2], b: [f64; 2], w: f64, h: f64) -> Vec<f64> {
    let mut points = Vec::with_capacity(8);
    for [x, y] in [a, b] {
        for [dx, dy] in [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]] {
            points.push([x + dx * w / 2.0, y + dy * h / 2.0]);
        }
    }
    points.sort_by(|p, q| p[0].total_cmp(&q[0]).then(p[1].total_cmp(&q[1])));
    let cross = |o: [f64; 2], p: [f64; 2], q: [f64; 2]| {
        (p[0] - o[0]) * (q[1] - o[1]) - (p[1] - o[1]) * (q[0] - o[0])
    };
    let mut hull: Vec<[f64; 2]> = Vec::new();
    for pass in 0..2 {
        let start = hull.len();
        for i in 0..points.len() {
            let i = if pass == 0 { i } else { points.len() - 1 - i };
            let Some(&p) = points.get(i) else { continue };
            while let [.., o, q] = hull.as_slice() {
                if hull.len() - start < 2 || cross(*o, *q, p) > 0.0 {
                    break;
                }
                hull.pop();
            }
            hull.push(p);
        }
        hull.pop();
    }
    if let Some(&first) = hull.first() {
        hull.push(first);
    }
    hull.into_iter().flatten().collect()
}
