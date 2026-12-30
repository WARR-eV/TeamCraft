//! NC drill and rout files (Excellon): the XNC subset after its
//! specification, plus what CAD programs commonly write beyond it (inch or
//! metric with zero suppression, drilled slots `G85`); see
//! `docs/src/research/gerber-preview.md`. Coordinates without a decimal point
//! are only placed when the file states both its number format and which
//! zeros it leaves out – otherwise only the tools are reported.

use std::collections::BTreeMap;

use anyhow::{bail, Result};

use super::aperture::dot;
use super::{board, Drawing, Layer, Shape, MAX_POINTS};

const MAX_LINES: usize = 2_000_000;

#[derive(Default)]
struct Reader {
    /// Millimetres per unit.
    scale: Option<f64>,
    /// `true`: trailing zeros are left out (`LZ`: leading zeros are kept).
    keeps_leading: Option<bool>,
    format: Option<(u32, u32)>,
    header: bool,
    /// Diameters in file units and how often each tool made a hole.
    tools: BTreeMap<u32, (f64, u32)>,
    tool: Option<u32>,
    routing: bool,
    down: bool,
    /// Position in file units.
    at: [f64; 2],
    rout: Vec<[f64; 2]>,
    shapes: Vec<Shape>,
    points: usize,
    holes: u32,
    slots: u32,
    skipped: u32,
    /// Why positions cannot be read.
    unplaced: Option<&'static str>,
    function: Vec<String>,
    ended: bool,
    recognised: bool,
}

pub(super) fn read(data: &[u8]) -> Result<Drawing> {
    let text = String::from_utf8_lossy(data);
    let mut r = Reader::default();
    for (i, line) in text.lines().enumerate() {
        if i >= MAX_LINES {
            bail!("The drill file is too long to preview.");
        }
        r.line(line.trim())?;
        if r.ended {
            break;
        }
    }
    r.finish()
}

/// `i:d` as in `;FILE_FORMAT=4:4` and `; FORMAT={2:4/ …`.
fn digits(text: &str) -> Option<(u32, u32)> {
    let (i, rest) = text.trim_start().split_once(':')?;
    let d: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let pair = (i.trim().parse().ok()?, d.parse().ok()?);
    (pair.0 <= 6 && pair.1 <= 6).then_some(pair)
}

impl Reader {
    fn line(&mut self, line: &str) -> Result<()> {
        if line.is_empty() {
            return Ok(());
        }
        if let Some(comment) = line.strip_prefix(';') {
            let comment = comment.trim();
            if let Some(value) = comment.strip_prefix("#@! TF.FileFunction,") {
                self.function = value.split(',').map(|s| s.trim().to_string()).collect();
            } else if let Some(value) = comment.strip_prefix("FILE_FORMAT=") {
                self.format = digits(value).or(self.format);
            } else if let Some(value) = comment.strip_prefix("FORMAT={") {
                self.format = digits(value).or(self.format);
            }
            return Ok(());
        }
        let line = line.split(';').next().unwrap_or_default().trim();
        let mut words = line.split(',').map(str::trim);
        let first = words.next().unwrap_or_default();
        match first {
            "M48" => {
                self.header = true;
                self.recognised = true;
            }
            "%" | "M95" => self.header = false,
            "METRIC" | "INCH" => {
                self.scale = Some(if first == "INCH" { 25.4 } else { 1.0 });
                for word in words {
                    match word {
                        "LZ" => self.keeps_leading = Some(true),
                        "TZ" => self.keeps_leading = Some(false),
                        // a template such as 000.000
                        _ => {
                            if let Some((i, d)) = word.split_once('.') {
                                let zeros = |s: &str| !s.is_empty() && s.bytes().all(|b| b == b'0');
                                if zeros(i) && zeros(d) && i.len() <= 6 && d.len() <= 6 {
                                    self.format = Some((i.len() as u32, d.len() as u32));
                                }
                            }
                        }
                    }
                }
            }
            "M71" => self.scale = Some(1.0),
            "M72" => self.scale = Some(25.4),
            "M30" | "M00" => {
                self.end_rout()?;
                self.ended = true;
            }
            "G90" | "G05" | "G81" => {
                self.end_rout()?;
                self.routing = false;
            }
            "G91" => self.unplaced = Some("it uses incremental coordinates"),
            "M15" => {
                self.down = true;
                self.rout = vec![self.at];
            }
            "M16" | "M17" => self.end_rout()?,
            "ICI" if words.next() != Some("OFF") => {
                self.unplaced = Some("it uses incremental coordinates");
            }
            _ => self.command(line)?,
        }
        Ok(())
    }

    fn command(&mut self, line: &str) -> Result<()> {
        if let Some(rest) = line.strip_prefix('T') {
            return self.tool(rest);
        }
        if let Some(rest) = line.strip_prefix("G93") {
            if rest.bytes().any(|b| (b'1'..=b'9').contains(&b)) {
                self.unplaced = Some("it moves its origin (G93)");
            }
            return Ok(());
        }
        let starts = |p: &str| line.starts_with(p);
        if starts("X") || starts("Y") {
            if let Some((from, to)) = line.split_once("G85") {
                return self.slot(from, to);
            }
            if self.routing {
                // rout moves are only read with their code
                self.skipped += 1;
                return Ok(());
            }
            let Some(at) = self.position(line)? else {
                return Ok(());
            };
            return self.hole(at);
        }
        if let Some(rest) = line.strip_prefix("G00") {
            self.end_rout()?;
            self.routing = true;
            self.position(rest)?;
        } else if let Some(rest) = line.strip_prefix("G01") {
            if let Some(at) = self.position(rest)? {
                if self.down {
                    self.rout.push(at);
                }
            }
        } else if let Some(rest) = line.strip_prefix("G02") {
            self.arc(rest, false)?;
        } else if let Some(rest) = line.strip_prefix("G03") {
            self.arc(rest, true)?;
        } else if !self.header {
            // repeats, patterns and everything else
            self.skipped += 1;
        }
        Ok(())
    }

    /// `T<n>` selects, `T<n>…C<diameter>` declares a tool.
    fn tool(&mut self, rest: &str) -> Result<()> {
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        let Ok(number) = digits.parse::<u32>() else {
            return Ok(());
        };
        let after = rest.get(digits.len()..).unwrap_or_default();
        let diameter = after.split_once('C').and_then(|(_, d)| {
            let d: String = d
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            // without a point the size would have to be guessed
            d.contains('.').then(|| d.parse::<f64>().ok()).flatten()
        });
        if let Some(d) = diameter.filter(|d| *d > 0.0 && d.is_finite()) {
            if self.tools.len() < 10_000 {
                self.tools.insert(number, (d, 0));
                self.recognised = true;
            }
        }
        if !self.header {
            self.end_rout()?;
            self.tool = (number > 0).then_some(number);
        }
        Ok(())
    }

    fn number(&mut self, text: &str) -> Option<f64> {
        let (sign, digits) = match text.strip_prefix('-') {
            Some(digits) => (-1.0, digits),
            None => (1.0, text.strip_prefix('+').unwrap_or(text)),
        };
        if digits.is_empty()
            || digits.len() > 15
            || !digits.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        {
            self.skipped += 1;
            return None;
        }
        if digits.contains('.') {
            return digits.parse::<f64>().ok().map(|v| sign * v);
        }
        let (Some((integer, decimal)), Some(keeps_leading)) = (self.format, self.keeps_leading)
        else {
            self.unplaced = Some(
                "it gives coordinates without a decimal point and does not state their format",
            );
            return None;
        };
        let mut digits = digits.to_string();
        if keeps_leading {
            while digits.len() < (integer + decimal) as usize {
                digits.push('0');
            }
        }
        let value: f64 = digits.parse().ok()?;
        Some(sign * value / 10f64.powi(decimal as i32))
    }

    /// Reads `X…Y…` and moves there; a missing axis stays.
    fn position(&mut self, text: &str) -> Result<Option<[f64; 2]>> {
        let mut at = self.at;
        let mut rest = text;
        while !rest.is_empty() {
            let axis = match rest.chars().next() {
                Some('X') => 0,
                Some('Y') => 1,
                _ => {
                    self.skipped += 1;
                    return Ok(None);
                }
            };
            let value = rest.get(1..).unwrap_or_default();
            let end = value.find(['X', 'Y']).unwrap_or(value.len());
            let Some(v) = self.number(value.get(..end).unwrap_or_default()) else {
                return Ok(None);
            };
            if let Some(slot) = at.get_mut(axis) {
                *slot = v;
            }
            rest = value.get(end..).unwrap_or_default();
        }
        self.at = at;
        Ok(Some(at))
    }

    /// The diameter in millimetres of the selected tool, counting one use.
    fn used(&mut self) -> Option<f64> {
        let scale = self.scale.unwrap_or(1.0);
        match self.tool.and_then(|t| self.tools.get_mut(&t)) {
            Some((d, uses)) => {
                *uses += 1;
                Some(*d * scale)
            }
            None => {
                self.skipped += 1;
                None
            }
        }
    }

    fn millimetres(&self, p: [f64; 2]) -> [f64; 2] {
        let scale = self.scale.unwrap_or(1.0);
        [p[0] * scale, p[1] * scale]
    }

    fn push(&mut self, shape: Shape) -> Result<()> {
        self.points += shape.points();
        if self.points > MAX_POINTS {
            bail!("The drawing is too complex to preview.");
        }
        self.shapes.push(shape);
        Ok(())
    }

    fn hole(&mut self, at: [f64; 2]) -> Result<()> {
        let [x, y] = self.millimetres(at);
        if let Some(d) = self.used() {
            self.holes += 1;
            self.push(dot(x, y, d))?;
        }
        Ok(())
    }

    fn slot(&mut self, from: &str, to: &str) -> Result<()> {
        let (Some(from), Some(to)) = (self.position(from)?, self.position(to)?) else {
            return Ok(());
        };
        let (a, b) = (self.millimetres(from), self.millimetres(to));
        if let Some(d) = self.used() {
            self.slots += 1;
            let mut shape = dot(a[0], a[1], d);
            shape.p.extend(b);
            self.push(shape)?;
        }
        Ok(())
    }

    /// A rout arc of at most 180° with the radius `A`.
    fn arc(&mut self, text: &str, counterclockwise: bool) -> Result<()> {
        let from = self.at;
        let Some((end, radius)) = text.split_once('A') else {
            // the older I and J form is not read
            self.skipped += 1;
            if let Some((end, _)) = text.split_once('I') {
                self.position(end)?;
                self.rout = vec![self.at];
            }
            return Ok(());
        };
        let (Some(to), Some(radius)) = (self.position(end)?, self.number(radius)) else {
            return Ok(());
        };
        if !self.down {
            return Ok(());
        }
        let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
        let chord = dx.hypot(dy);
        if !(chord > 0.0 && radius > 0.0 && chord <= 2.0 * radius * 1.001) {
            self.skipped += 1;
            self.rout.push(to);
            return Ok(());
        }
        // the centre lies left of the chord for counter-clockwise arcs
        let h = (radius * radius - chord * chord / 4.0).max(0.0).sqrt();
        let side = if counterclockwise { 1.0 } else { -1.0 };
        let centre = [
            (from[0] + to[0]) / 2.0 - side * h * dy / chord,
            (from[1] + to[1]) / 2.0 + side * h * dx / chord,
        ];
        let start = (from[1] - centre[1]).atan2(from[0] - centre[0]);
        let sweep = 2.0 * (chord / (2.0 * radius)).min(1.0).asin();
        for i in 1..32 {
            let a = start + side * sweep * f64::from(i) / 32.0;
            self.rout
                .push([centre[0] + radius * a.cos(), centre[1] + radius * a.sin()]);
        }
        self.rout.push(to);
        Ok(())
    }

    fn end_rout(&mut self) -> Result<()> {
        self.down = false;
        let path = std::mem::take(&mut self.rout);
        if path.len() < 2 {
            return Ok(());
        }
        if let Some(d) = self.used() {
            self.slots += 1;
            let p = path.into_iter().flat_map(|p| self.millimetres(p)).collect();
            self.push(Shape {
                p,
                w: Some(d),
                ..Shape::default()
            })?;
        }
        Ok(())
    }

    fn finish(mut self) -> Result<Drawing> {
        self.end_rout()?;
        if !self.recognised {
            bail!("This is not a readable drill file (no header and no tools).");
        }
        let function = board::role_of_function(&self.function);
        let role = if function.is_empty() {
            "drill"
        } else {
            function
        };
        let unit = self.scale.is_some() && self.unplaced.is_none();
        let mut notes = Vec::new();
        if self.scale.is_none() {
            notes.push("The file names no unit, so no sizes are given.".to_string());
        } else {
            let mm = self.scale.unwrap_or(1.0);
            let tools: Vec<String> = self
                .tools
                .values()
                .map(|(d, uses)| {
                    if self.unplaced.is_none() {
                        format!("{:.3} mm ({uses}×)", d * mm)
                    } else {
                        format!("{:.3} mm", d * mm)
                    }
                })
                .collect();
            if !tools.is_empty() {
                notes.push(format!("Drill sizes: {}", tools.join(", ")));
            }
        }
        if let Some(why) = self.unplaced {
            notes.push(format!("Positions are not shown: {why}."));
            self.shapes.clear();
            self.holes = 0;
            self.slots = 0;
        }
        if !self.ended {
            notes.push("The file does not end with M30; it may be cut off.".to_string());
        }
        let layer = Layer {
            name: role.to_string(),
            color: board::color(role),
            visible: true,
            role: role.to_string(),
            shapes: self.shapes,
            texts: Vec::new(),
        };
        let mut drawing = Drawing {
            unit: if unit { "mm" } else { "" }.to_string(),
            layers: vec![layer],
            skipped: self.skipped,
            holes: self.holes,
            slots: self.slots,
            notes,
            ..Drawing::default()
        };
        drawing.bounds = board::bounds(&drawing.layers, true);
        if unit && self.ended && self.skipped == 0 {
            drawing.size_mm = drawing.bounds.map(|[x0, y0, x1, y1]| [x1 - x0, y1 - y0]);
        }
        Ok(drawing)
    }
}
