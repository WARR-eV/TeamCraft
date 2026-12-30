//! DXF → [`Drawing`]. What each entity and group code means is taken from
//! the openly licensed ezdxf (MIT), listed in
//! `docs/src/research/dxf-preview.md`; anything else is counted as skipped.

use std::collections::{HashMap, HashSet};

use anyhow::{bail, Result};

use super::{
    aci::ACI,
    cut::{self, Curve},
    tags::{self, Tag},
    Drawing, Layer, Shape, Text, FOREGROUND, MAX_POINTS,
};

/// Entities drawn after blocks and arrays are written out.
const MAX_ENTITIES: usize = 500_000;
/// Blocks inside blocks.
const MAX_DEPTH: usize = 16;
const MAX_TEXTS: usize = 20_000;
const MAX_TEXT_CHARS: usize = 500;
const MAX_LAYERS: usize = 2_000;
/// Degrees of arc per polyline segment.
const ARC_STEP: f64 = 3.0;

/// Affine map of the plane: `x' = a x + c y + e`, `y' = b x + d y + f`.
#[derive(Clone, Copy, Debug)]
pub(super) struct Affine {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    e: f64,
    f: f64,
}

impl Affine {
    fn scale(sx: f64, sy: f64) -> Self {
        Affine {
            a: sx,
            b: 0.0,
            c: 0.0,
            d: sy,
            e: 0.0,
            f: 0.0,
        }
    }

    /// `self` after `inner`.
    fn then_of(&self, inner: &Affine) -> Affine {
        let (e, f) = (inner.e, inner.f);
        Affine {
            a: self.a * inner.a + self.c * inner.b,
            b: self.b * inner.a + self.d * inner.b,
            c: self.a * inner.c + self.c * inner.d,
            d: self.b * inner.c + self.d * inner.d,
            e: self.a * e + self.c * f + self.e,
            f: self.b * e + self.d * f + self.f,
        }
    }

    pub(super) fn point(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        [
            self.a * x + self.c * y + self.e,
            self.b * x + self.d * y + self.f,
        ]
    }

    fn vector(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        [self.a * x + self.c * y, self.b * x + self.d * y]
    }

    /// Rotation, uniform scale and mirroring only: lengths scale by one factor.
    fn similarity(&self) -> Option<f64> {
        let x = self.a.hypot(self.b);
        let y = self.c.hypot(self.d);
        let dot = self.a * self.c + self.b * self.d;
        (x > 0.0 && (x - y).abs() <= 1e-9 * x && dot.abs() <= 1e-9 * x * x).then_some(x)
    }
}

#[derive(Clone, Copy)]
struct Entity<'a, 'd> {
    kind: &'d [u8],
    tags: &'a [Tag<'d>],
}

impl<'d> Entity<'_, 'd> {
    fn tag(&self, code: i32) -> Option<&Tag<'d>> {
        self.tags.iter().find(|t| t.code == code)
    }

    fn number(&self, code: i32) -> Option<f64> {
        self.tag(code).and_then(Tag::number)
    }

    fn or(&self, code: i32, default: f64) -> f64 {
        self.number(code).unwrap_or(default)
    }

    fn int(&self, code: i32) -> i64 {
        self.tag(code).and_then(Tag::int).unwrap_or(0)
    }

    fn string(&self, code: i32) -> Option<String> {
        self.tag(code).map(Tag::string)
    }

    /// The point with x in group `code` and y in group `code + 10`.
    fn point(&self, code: i32) -> Option<[f64; 2]> {
        Some([self.number(code)?, self.number(code + 10)?])
    }
}

/// The pairs of an entity without an embedded object (group 101), whose groups
/// repeat the ordinary codes with other meanings.
fn own_tags<'a, 'd>(tags: &'a [Tag<'d>]) -> &'a [Tag<'d>] {
    match tags.iter().position(|t| t.code == 101) {
        Some(end) => tags.get(..end).unwrap_or_default(),
        None => tags,
    }
}

/// Splits pairs at every group code 0.
fn entities<'a, 'd>(tags: &'a [Tag<'d>]) -> Vec<Entity<'a, 'd>> {
    let mut out = Vec::new();
    let mut start: Option<(usize, &'d [u8])> = None;
    for (i, tag) in tags.iter().enumerate() {
        if tag.code == 0 {
            if let Some((from, kind)) = start {
                out.push(Entity {
                    kind,
                    tags: own_tags(tags.get(from..i).unwrap_or_default()),
                });
            }
            start = Some((i + 1, tag.bytes().trim_ascii()));
        }
    }
    if let Some((from, kind)) = start {
        out.push(Entity {
            kind,
            tags: own_tags(tags.get(from..).unwrap_or_default()),
        });
    }
    out
}

struct Block<'a, 'd> {
    base: [f64; 2],
    xref: bool,
    entities: Vec<Entity<'a, 'd>>,
}

#[derive(Default)]
struct File<'a, 'd> {
    insunits: i64,
    layers: Vec<Layer>,
    frozen: HashSet<String>,
    blocks: HashMap<String, Block<'a, 'd>>,
    model: Vec<Entity<'a, 'd>>,
}

/// What an entity inherits from the INSERT it is drawn by.
#[derive(Clone)]
struct Context {
    at: Affine,
    /// Layer of the INSERT, for entities on layer "0".
    layer: Option<String>,
    /// Colour for "by block".
    color: Option<i32>,
    /// The INSERT sits on a frozen layer: everything goes there.
    forced: Option<String>,
    depth: usize,
}

struct Builder {
    drawing: Drawing,
    index: HashMap<String, usize>,
    frozen: HashSet<String>,
    curves: Vec<Curve>,
    points: usize,
    entities: usize,
    texts: usize,
    dimensions: bool,
    approximated: bool,
    z_values: Option<(f64, f64)>,
}

fn layer_key(name: &str) -> String {
    name.to_lowercase()
}

impl Builder {
    fn layer(&mut self, name: &str) -> Result<usize> {
        if let Some(&i) = self.index.get(&layer_key(name)) {
            return Ok(i);
        }
        if self.drawing.layers.len() >= MAX_LAYERS {
            bail!("The drawing has too many layers to preview.");
        }
        let i = self.drawing.layers.len();
        self.drawing.layers.push(Layer {
            name: name.to_string(),
            color: FOREGROUND,
            visible: true,
            ..Layer::default()
        });
        self.index.insert(layer_key(name), i);
        Ok(i)
    }

    fn shape(&mut self, layer: usize, color: Option<i32>, points: &[[f64; 2]]) -> Result<()> {
        self.points += points.len();
        if self.points > MAX_POINTS {
            bail!("The drawing is too complex to preview.");
        }
        if points
            .iter()
            .any(|p| !p[0].is_finite() || !p[1].is_finite())
        {
            self.drawing.skipped += 1;
            return Ok(());
        }
        if let Some(l) = self.drawing.layers.get_mut(layer) {
            l.shapes.push(Shape {
                p: points
                    .iter()
                    .flat_map(|p| [round(p[0]), round(p[1])])
                    .collect(),
                c: color,
                ..Shape::default()
            });
        }
        Ok(())
    }

    /// A line of a part: drawn, and counted for the cut length.
    fn curve(&mut self, layer: usize, color: Option<i32>, curve: Curve) -> Result<()> {
        self.shape(layer, color, &curve.points)?;
        self.curves.push(Curve { layer, ..curve });
        Ok(())
    }

    fn z(&mut self, z: f64) {
        let (lo, hi) = self.z_values.unwrap_or((z, z));
        self.z_values = Some((lo.min(z), hi.max(z)));
    }

    fn text(&mut self, layer: usize, text: Text) {
        if self.texts >= MAX_TEXTS
            || !(text.x.is_finite() && text.y.is_finite() && text.h.is_finite())
            || text.h <= 0.0
        {
            self.drawing.skipped += 1;
            return;
        }
        self.texts += 1;
        if let Some(l) = self.drawing.layers.get_mut(layer) {
            l.texts.push(text);
        }
    }
}

fn round(v: f64) -> f64 {
    (v * 1e5).round() / 1e5
}

/// The `$INSUNITS` values with their name and millimetres per unit
/// (`ezdxf/units.py`).
fn unit_of(insunits: i64) -> Option<(&'static str, f64)> {
    Some(match insunits {
        1 => ("inch", 25.4),
        2 => ("foot", 304.8),
        3 => ("mile", 1_609_344.0),
        4 => ("mm", 1.0),
        5 => ("cm", 10.0),
        6 => ("m", 1000.0),
        7 => ("km", 1_000_000.0),
        8 => ("microinch", 0.000_025_4),
        9 => ("mil", 0.0254),
        10 => ("yard", 914.4),
        11 => ("angstrom", 1e-7),
        12 => ("nm", 1e-6),
        13 => ("µm", 0.001),
        14 => ("dm", 100.0),
        15 => ("dam", 10_000.0),
        16 => ("hm", 100_000.0),
        21 => ("US survey foot", 1_200_000.0 / 3937.0),
        22 => ("US survey inch", 100_000.0 / 3937.0),
        23 => ("US survey yard", 3_600_000.0 / 3937.0),
        24 => ("US survey mile", 6_336_000_000.0 / 3937.0),
        _ => return None,
    })
}

fn parse<'a, 'd>(all: &[Entity<'a, 'd>]) -> Result<File<'a, 'd>> {
    let mut file = File::default();
    let mut section: Vec<u8> = Vec::new();
    let mut block: Option<(String, Block<'a, 'd>)> = None;
    let mut sections = 0usize;
    for &entity in all {
        match entity.kind {
            b"SECTION" => {
                sections += 1;
                section = entity
                    .tag(2)
                    .map(|t| t.bytes().trim_ascii().to_vec())
                    .unwrap_or_default();
                if section == b"HEADER" {
                    let mut variable: &[u8] = b"";
                    for tag in entity.tags {
                        if tag.code == 9 {
                            variable = tag.bytes().trim_ascii();
                        } else if variable == b"$INSUNITS" && tag.code == 70 {
                            file.insunits = tag.int().unwrap_or(0);
                        }
                    }
                }
            }
            b"ENDSEC" => section.clear(),
            b"LAYER" if section == b"TABLES" => {
                let Some(name) = entity.string(2) else {
                    continue;
                };
                if file.layers.len() >= MAX_LAYERS {
                    bail!("The drawing has too many layers to preview.");
                }
                let aci = entity.tag(62).and_then(Tag::int).unwrap_or(7);
                let frozen = entity.int(70) & 1 != 0;
                let color = match entity.tag(420).and_then(Tag::int) {
                    Some(rgb) => (rgb & 0x00FF_FFFF) as i32,
                    None => aci_color(aci.saturating_abs()),
                };
                if frozen {
                    file.frozen.insert(layer_key(&name));
                }
                file.layers.push(Layer {
                    name,
                    color,
                    visible: !frozen && aci >= 0,
                    ..Layer::default()
                });
            }
            b"BLOCK" if section == b"BLOCKS" => {
                if let Some(name) = entity.string(2) {
                    block = Some((
                        layer_key(&name),
                        Block {
                            base: entity.point(10).unwrap_or([0.0, 0.0]),
                            // 4: external reference, 8: xref overlay
                            xref: entity.int(70) & 12 != 0,
                            entities: Vec::new(),
                        },
                    ));
                }
            }
            b"ENDBLK" => {
                if let Some((name, b)) = block.take() {
                    file.blocks.insert(name, b);
                }
            }
            _ if section == b"BLOCKS" => {
                if let Some((_, b)) = block.as_mut() {
                    b.entities.push(entity);
                }
            }
            _ if section == b"ENTITIES" => file.model.push(entity),
            _ => {}
        }
    }
    if sections == 0 {
        bail!("This is not a DXF file (no sections).");
    }
    Ok(file)
}

fn aci_color(index: i64) -> i32 {
    let color = usize::try_from(index)
        .ok()
        .and_then(|i| ACI.get(i))
        .copied();
    match color {
        // black and white follow the page
        Some(0x0000_0000 | 0x00FF_FFFF) | None => FOREGROUND,
        Some(c) => c,
    }
}

pub(super) fn read(data: &[u8]) -> Result<Drawing> {
    let tags = tags::read(data)?;
    let all = entities(&tags);
    let file = parse(&all)?;
    let unit = unit_of(file.insunits);
    let scale = unit.map_or(1.0, |u| u.1);
    let mut b = Builder {
        drawing: Drawing {
            unit: unit.map_or_else(String::new, |u| u.0.to_string()),
            ..Drawing::default()
        },
        index: HashMap::new(),
        frozen: file.frozen.clone(),
        curves: Vec::new(),
        points: 0,
        entities: 0,
        texts: 0,
        dimensions: false,
        approximated: false,
        z_values: None,
    };
    for layer in &file.layers {
        let i = b.layer(&layer.name)?;
        if let Some(l) = b.drawing.layers.get_mut(i) {
            l.color = layer.color;
            l.visible = layer.visible;
        }
    }
    let context = Context {
        at: Affine::scale(scale, scale),
        layer: None,
        color: None,
        forced: None,
        depth: 0,
    };
    // paper space (group 67) is not the part
    let model: Vec<_> = file
        .model
        .iter()
        .copied()
        .filter(|e| e.int(67) != 1)
        .collect();
    draw(&file, &model, &context, &mut b)?;
    finish(b, unit.is_some())
}

/// Draws a list of entities (model space or a block).
fn draw<'a, 'd>(
    file: &File<'a, 'd>,
    list: &[Entity<'a, 'd>],
    context: &Context,
    b: &mut Builder,
) -> Result<()> {
    let mut rest = list.iter();
    while let Some(entity) = rest.next() {
        b.entities += 1;
        if b.entities > MAX_ENTITIES {
            bail!("The drawing is too large to preview.");
        }
        // vertices and attributes that follow their owner
        let mut followers = Vec::new();
        let has_followers =
            entity.kind == b"POLYLINE" || (entity.kind == b"INSERT" && entity.int(66) == 1);
        if has_followers {
            for next in rest.by_ref() {
                if next.kind == b"SEQEND" {
                    break;
                }
                b.entities += 1;
                if b.entities > MAX_ENTITIES {
                    bail!("The drawing is too large to preview.");
                }
                followers.push(*next);
            }
        }
        // invisible
        if entity.int(60) == 1 {
            continue;
        }
        let own_layer = entity.string(8).unwrap_or_else(|| "0".into());
        let layer_name = match (&context.forced, &context.layer) {
            (Some(forced), _) => forced.clone(),
            (None, Some(outer)) if own_layer == "0" => outer.clone(),
            _ => own_layer,
        };
        let layer = b.layer(&layer_name)?;
        let color = match (
            entity.tag(420).and_then(Tag::int),
            entity.tag(62).and_then(Tag::int),
        ) {
            (Some(rgb), _) => Some((rgb & 0x00FF_FFFF) as i32),
            (None, Some(0)) => context.color,
            (None, Some(256) | None) => None,
            (None, Some(aci)) => Some(aci_color(aci.saturating_abs())),
        };
        match entity.kind {
            b"INSERT" => {
                insert(file, entity, &followers, context, &layer_name, color, b)?;
            }
            b"DIMENSION" => {
                b.dimensions = true;
                let found = entity
                    .string(2)
                    .and_then(|name| file.blocks.get(&layer_key(&name)));
                match found {
                    Some(block) if context.depth < MAX_DEPTH => {
                        let inner = Context {
                            at: context.at.then_of(&Affine {
                                e: -block.base[0],
                                f: -block.base[1],
                                ..Affine::scale(1.0, 1.0)
                            }),
                            layer: Some(layer_name.clone()),
                            color,
                            forced: b
                                .frozen
                                .contains(&layer_key(&layer_name))
                                .then(|| layer_name.clone()),
                            depth: context.depth + 1,
                        };
                        // dimension lines are not part of the contour
                        let curves = b.curves.len();
                        draw(file, &block.entities, &inner, b)?;
                        b.curves.truncate(curves);
                    }
                    _ => b.drawing.skipped += 1,
                }
            }
            _ => simple(entity, &followers, &context.at, layer, color, b)?,
        }
    }
    Ok(())
}

/// The transformation of the object coordinate system of an entity: `None`
/// for a tilted one, which a plan view cannot show.
fn ocs(entity: &Entity) -> Option<Affine> {
    let x = entity.or(210, 0.0);
    let y = entity.or(220, 0.0);
    let z = entity.or(230, 1.0);
    if x.abs() > 1e-9 || y.abs() > 1e-9 || z == 0.0 {
        return None;
    }
    // arbitrary axis algorithm for (0, 0, -1): x is mirrored, y stays
    Some(Affine::scale(if z < 0.0 { -1.0 } else { 1.0 }, 1.0))
}

fn insert<'a, 'd>(
    file: &File<'a, 'd>,
    entity: &Entity<'a, 'd>,
    attributes: &[Entity<'a, 'd>],
    context: &Context,
    layer_name: &str,
    color: Option<i32>,
    b: &mut Builder,
) -> Result<()> {
    // attributes are stored where they are shown, not in block coordinates
    for attribute in attributes {
        if attribute.kind == b"ATTRIB" && attribute.int(70) & 1 == 0 {
            let name = match &context.forced {
                Some(forced) => forced.clone(),
                None => attribute.string(8).unwrap_or_else(|| "0".into()),
            };
            let layer = b.layer(&name)?;
            text(attribute, &context.at, layer, color, b);
        }
    }
    let found = entity
        .string(2)
        .and_then(|name| file.blocks.get(&layer_key(&name)));
    let (Some(block), Some(mirror)) = (found, ocs(entity)) else {
        b.drawing.skipped += 1;
        return Ok(());
    };
    if block.xref || context.depth >= MAX_DEPTH {
        b.drawing.skipped += 1;
        return Ok(());
    }
    let at = entity.point(10).unwrap_or([0.0, 0.0]);
    let (sx, sy) = (entity.or(41, 1.0), entity.or(42, 1.0));
    let (sin, cos) = entity.or(50, 0.0).to_radians().sin_cos();
    let columns = entity.int(70).max(1);
    let rows = entity.int(71).max(1);
    let (column_spacing, row_spacing) = (entity.or(44, 0.0), entity.or(45, 0.0));
    let copies = columns.saturating_mul(rows);
    if copies > MAX_ENTITIES as i64 {
        bail!("The drawing is too large to preview.");
    }
    for row in 0..rows {
        for column in 0..columns {
            b.entities += 1;
            if b.entities > MAX_ENTITIES {
                bail!("The drawing is too large to preview.");
            }
            // the array is rotated with the block, not scaled
            let (dx, dy) = (column as f64 * column_spacing, row as f64 * row_spacing);
            let placed = Affine {
                a: cos * sx,
                b: sin * sx,
                c: -sin * sy,
                d: cos * sy,
                e: at[0] + cos * dx - sin * dy,
                f: at[1] + sin * dx + cos * dy,
            };
            let base = Affine {
                e: -block.base[0],
                f: -block.base[1],
                ..Affine::scale(1.0, 1.0)
            };
            let inner = Context {
                at: context.at.then_of(&mirror).then_of(&placed).then_of(&base),
                layer: Some(layer_name.to_string()),
                color: color.or_else(|| {
                    let i = b.index.get(&layer_key(layer_name))?;
                    b.drawing.layers.get(*i).map(|l| l.color)
                }),
                forced: context.forced.clone().or_else(|| {
                    b.frozen
                        .contains(&layer_key(layer_name))
                        .then(|| layer_name.to_string())
                }),
                depth: context.depth + 1,
            };
            draw(file, &block.entities, &inner, b)?;
        }
    }
    Ok(())
}

/// An entity without content of its own blocks.
fn simple(
    entity: &Entity,
    followers: &[Entity],
    at: &Affine,
    layer: usize,
    color: Option<i32>,
    b: &mut Builder,
) -> Result<()> {
    match entity.kind {
        // LINE, ELLIPSE, SPLINE, POINT and MTEXT are in world coordinates
        b"LINE" => match (entity.point(10), entity.point(11)) {
            (Some(from), Some(to)) => {
                b.z(entity.or(30, 0.0));
                b.z(entity.or(31, 0.0));
                let curve = Curve::line(at.point(from), at.point(to));
                b.curve(layer, color, curve)?;
            }
            _ => b.drawing.skipped += 1,
        },
        b"CIRCLE" | b"ARC" => {
            let (Some(o), Some(center), Some(r)) =
                (ocs(entity), entity.point(10), entity.number(40))
            else {
                b.drawing.skipped += 1;
                return Ok(());
            };
            let (start, sweep) = if entity.kind == b"ARC" {
                let start = entity.or(50, 0.0);
                let mut sweep = (entity.or(51, 360.0) - start).rem_euclid(360.0);
                if sweep == 0.0 {
                    sweep = 360.0;
                }
                (start, sweep)
            } else {
                (0.0, 360.0)
            };
            b.z(entity.or(30, 0.0));
            let curve = ellipse(
                &at.then_of(&o),
                center,
                [r, 0.0],
                [0.0, r],
                start.to_radians(),
                sweep.to_radians(),
                true,
            );
            b.curve(layer, color, curve)?;
        }
        b"ELLIPSE" => {
            let (Some(center), Some(major), Some(ratio)) =
                (entity.point(10), entity.point(11), entity.number(40))
            else {
                b.drawing.skipped += 1;
                return Ok(());
            };
            let (Some(o), true) = (ocs(entity), entity.or(31, 0.0).abs() <= 1e-9) else {
                b.drawing.skipped += 1;
                return Ok(());
            };
            // minor axis = extrusion × major axis
            let n = if o.a < 0.0 { -1.0 } else { 1.0 };
            let minor = [-n * major[1] * ratio, n * major[0] * ratio];
            let start = entity.or(41, 0.0);
            let mut sweep =
                (entity.or(42, std::f64::consts::TAU) - start).rem_euclid(std::f64::consts::TAU);
            if sweep < 1e-9 {
                sweep = std::f64::consts::TAU;
            }
            b.z(entity.or(30, 0.0));
            let curve = ellipse(at, center, major, minor, start, sweep, false);
            b.curve(layer, color, curve)?;
        }
        b"LWPOLYLINE" => {
            let Some(o) = ocs(entity) else {
                b.drawing.skipped += 1;
                return Ok(());
            };
            let mut vertices: Vec<([f64; 2], f64)> = Vec::new();
            let mut x = None;
            for tag in entity.tags {
                match tag.code {
                    10 => x = tag.number(),
                    20 => {
                        if let (Some(x), Some(y)) = (x.take(), tag.number()) {
                            vertices.push(([x, y], 0.0));
                        }
                    }
                    42 => {
                        if let (Some(last), Some(bulge)) = (vertices.last_mut(), tag.number()) {
                            last.1 = bulge;
                        }
                    }
                    _ => {}
                }
            }
            b.z(entity.or(38, 0.0));
            polyline(
                &at.then_of(&o),
                &vertices,
                entity.int(70) & 1 != 0,
                layer,
                color,
                b,
            )?;
        }
        b"POLYLINE" => {
            let flags = entity.int(70);
            // 16: polygon mesh, 64: polyface mesh
            let Some(o) = ocs(entity).filter(|_| flags & (16 | 64) == 0) else {
                b.drawing.skipped += 1;
                return Ok(());
            };
            let mut vertices = Vec::new();
            for v in followers {
                // 16: control point of the spline frame, not on the curve
                if v.kind != b"VERTEX" || v.int(70) & 16 != 0 {
                    continue;
                }
                if let Some(p) = v.point(10) {
                    vertices.push((p, v.or(42, 0.0)));
                }
            }
            // a fitted curve is stored as the segments that approximate it
            if flags & (2 | 4) != 0 {
                b.approximated = true;
            }
            // 3D polylines are in world coordinates and have no bulges
            let place = if flags & 8 != 0 { *at } else { at.then_of(&o) };
            if flags & 8 != 0 {
                for v in followers {
                    b.z(v.or(30, 0.0));
                }
            } else {
                b.z(entity.or(30, 0.0));
            }
            polyline(&place, &vertices, flags & 1 != 0, layer, color, b)?;
        }
        b"SPLINE" => spline(entity, at, layer, color, b)?,
        b"POINT" => match entity.point(10) {
            Some(p) => b.shape(layer, color, &[at.point(p)])?,
            None => b.drawing.skipped += 1,
        },
        b"SOLID" | b"TRACE" | b"3DFACE" => {
            let flat = if entity.kind == b"3DFACE" {
                Some(Affine::scale(1.0, 1.0))
            } else {
                ocs(entity)
            };
            let mut corners: Vec<[f64; 2]> = [10, 11, 12, 13]
                .iter()
                .filter_map(|&c| entity.point(c))
                .collect();
            // the fourth corner of a triangle repeats the third
            if let [_, _, third] = corners.as_slice() {
                let third = *third;
                corners.push(third);
            }
            match (flat, corners.as_slice()) {
                (Some(o), &[p1, p2, p3, p4]) => {
                    let place = at.then_of(&o);
                    // SOLID and TRACE store the last two corners crossed
                    let order = if entity.kind == b"3DFACE" {
                        [p1, p2, p3, p4, p1]
                    } else {
                        [p1, p2, p4, p3, p1]
                    };
                    let points = order.map(|p| place.point(p));
                    b.shape(layer, color, &points)?;
                }
                _ => b.drawing.skipped += 1,
            }
        }
        b"HATCH" => match (ocs(entity), hatch(entity.tags)) {
            (Some(o), Some(paths)) => {
                let place = at.then_of(&o);
                for path in paths {
                    let points: Vec<_> = path.into_iter().map(|p| place.point(p)).collect();
                    if points.len() > 1 {
                        b.shape(layer, color, &points)?;
                    }
                }
            }
            _ => b.drawing.skipped += 1,
        },
        b"LEADER" => leader(entity, at, layer, color, b)?,
        b"TEXT" => text(entity, at, layer, color, b),
        b"MTEXT" => mtext(entity, at, layer, color, b),
        // attribute definitions show nothing where a block is inserted
        b"ATTDEF" | b"VIEWPORT" | b"SEQEND" => {}
        _ => b.drawing.skipped += 1,
    }
    Ok(())
}

/// The part of an ellipse (or circle) from parameter `start` over `sweep`,
/// counter-clockwise in its own system.
fn ellipse(
    at: &Affine,
    center: [f64; 2],
    major: [f64; 2],
    minor: [f64; 2],
    start: f64,
    sweep: f64,
    circular: bool,
) -> Curve {
    let c = at.point(center);
    let u = at.vector(major);
    let v = at.vector(minor);
    // exact for circles under a similarity, else from a finer polyline
    let exact = at.similarity().filter(|_| circular);
    let step = if exact.is_some() { ARC_STEP } else { 1.0 };
    let n = ((sweep.abs().to_degrees() / step).ceil() as usize).clamp(1, 720);
    let d = sweep / n as f64;
    let points: Vec<[f64; 2]> = (0..=n)
        .map(|i| {
            let (sin, cos) = (start + d * i as f64).sin_cos();
            [
                c[0] + u[0] * cos + v[0] * sin,
                c[1] + u[1] * cos + v[1] * sin,
            ]
        })
        .collect();
    let length = match exact {
        Some(scale) => major[0].hypot(major[1]) * scale * sweep.abs(),
        None => cut::polyline_length(&points),
    };
    // what the chords cut off, so that areas are those of the curve
    let extra = n as f64 * (u[0] * v[1] - u[1] * v[0]) / 2.0 * (d - d.sin());
    Curve {
        points,
        length,
        extra,
        layer: 0,
    }
}

/// Vertices with bulges: `tan(angle / 4)`, positive counter-clockwise, of the
/// segment that starts at the vertex.
fn polyline(
    at: &Affine,
    vertices: &[([f64; 2], f64)],
    closed: bool,
    layer: usize,
    color: Option<i32>,
    b: &mut Builder,
) -> Result<()> {
    let count = vertices.len();
    if count < 2 {
        b.drawing.skipped += 1;
        return Ok(());
    }
    let segments = if closed { count } else { count - 1 };
    for (i, &(from, bulge)) in vertices.iter().enumerate().take(segments) {
        let Some(&(to, _)) = vertices.get((i + 1) % count) else {
            break;
        };
        let curve = segment(at, from, to, bulge);
        b.curve(layer, color, curve)?;
    }
    Ok(())
}

fn segment(at: &Affine, from: [f64; 2], to: [f64; 2], bulge: f64) -> Curve {
    let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
    if bulge.abs() < 1e-9 || dx.hypot(dy) == 0.0 {
        return Curve::line(at.point(from), at.point(to));
    }
    let k = (1.0 - bulge * bulge) / (4.0 * bulge);
    let center = [from[0] + dx / 2.0 - dy * k, from[1] + dy / 2.0 + dx * k];
    let r = (from[0] - center[0]).hypot(from[1] - center[1]);
    let start = (from[1] - center[1]).atan2(from[0] - center[0]);
    ellipse(
        at,
        center,
        [r, 0.0],
        [0.0, r],
        start,
        4.0 * bulge.atan(),
        true,
    )
}

/// The line of a leader (its arrow head is not drawn). It annotates a drawing,
/// which is then not read as a part to cut.
fn leader(
    entity: &Entity,
    at: &Affine,
    layer: usize,
    color: Option<i32>,
    b: &mut Builder,
) -> Result<()> {
    let mut points = Vec::new();
    let mut x = None;
    for tag in entity.tags {
        match tag.code {
            10 => x = tag.number(),
            20 => {
                if let (Some(x), Some(y)) = (x.take(), tag.number()) {
                    points.push(at.point([x, y]));
                }
            }
            _ => {}
        }
    }
    // 72 = 1: a spline through the vertices
    if entity.int(72) != 0 || points.len() < 2 {
        b.drawing.skipped += 1;
        return Ok(());
    }
    b.dimensions = true;
    b.shape(layer, color, &points)
}

/// De Boor's algorithm for a (rational) B-spline at `u` in knot span `k`.
fn de_boor(
    degree: usize,
    knots: &[f64],
    control: &[[f64; 3]],
    k: usize,
    u: f64,
) -> Option<[f64; 2]> {
    let mut d: Vec<[f64; 3]> = control.get(k.checked_sub(degree)?..=k)?.to_vec();
    for r in 1..=degree {
        for j in (r..=degree).rev() {
            let i = j + k - degree;
            let low = *knots.get(i)?;
            let high = *knots.get(i + degree - r + 1)?;
            let alpha = if high > low {
                (u - low) / (high - low)
            } else {
                0.0
            };
            let before = *d.get(j - 1)?;
            let here = d.get_mut(j)?;
            for (h, b) in here.iter_mut().zip(before) {
                *h = (1.0 - alpha) * b + alpha * *h;
            }
        }
    }
    let [x, y, w] = *d.get(degree)?;
    (w.abs() > 1e-12).then_some([x / w, y / w])
}

fn spline(
    entity: &Entity,
    at: &Affine,
    layer: usize,
    color: Option<i32>,
    b: &mut Builder,
) -> Result<()> {
    let mut knots = Vec::new();
    let mut weights = Vec::new();
    let mut control: Vec<[f64; 2]> = Vec::new();
    let mut fit: Vec<[f64; 2]> = Vec::new();
    let (mut cx, mut fx) = (None, None);
    for tag in entity.tags {
        let v = tag.number();
        match tag.code {
            40 => knots.extend(v),
            41 => weights.extend(v),
            10 => cx = v,
            20 => {
                if let (Some(x), Some(y)) = (cx.take(), v) {
                    control.push([x, y]);
                }
            }
            11 => fx = v,
            21 => {
                if let (Some(x), Some(y)) = (fx.take(), v) {
                    fit.push([x, y]);
                }
            }
            30 | 31 => {
                if let Some(z) = v {
                    b.z(z);
                }
            }
            _ => {}
        }
    }
    let degree = usize::try_from(entity.int(71)).unwrap_or(0);
    let count = control.len();
    let valid = (1..=11).contains(&degree)
        && count > degree
        && count <= 10_000
        && knots.len() == count + degree + 1
        && knots.windows(2).all(|w| w.first() <= w.last());
    let mut points = Vec::new();
    if valid {
        let homogeneous: Vec<[f64; 3]> = control
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let w = if weights.len() == count {
                    weights.get(i).copied().unwrap_or(1.0)
                } else {
                    1.0
                };
                [p[0] * w, p[1] * w, w]
            })
            .collect();
        let steps = (8_000 / count).clamp(8, 32);
        for k in degree..count {
            let (Some(&low), Some(&high)) = (knots.get(k), knots.get(k + 1)) else {
                continue;
            };
            if high <= low {
                continue;
            }
            for i in 0..=steps {
                let u = low + (high - low) * i as f64 / steps as f64;
                if let Some(p) = de_boor(degree, &knots, &homogeneous, k, u) {
                    let p = at.point(p);
                    if points.last() != Some(&p) {
                        points.push(p);
                    }
                }
            }
        }
    } else {
        // only the points the curve goes through: an approximation
        points = fit.iter().map(|&p| at.point(p)).collect();
        b.approximated = true;
    }
    if points.len() < 2 {
        b.drawing.skipped += 1;
        return Ok(());
    }
    let length = cut::polyline_length(&points);
    b.curve(
        layer,
        color,
        Curve {
            points,
            length,
            extra: 0.0,
            layer,
        },
    )
}

/// The boundary paths of a hatch as closed polylines; `None` when they are
/// not understood (spline edges, unexpected order of the groups).
fn hatch(tags: &[Tag]) -> Option<Vec<Vec<[f64; 2]>>> {
    let start = tags.iter().position(|t| t.code == 91)?;
    let count = tags.get(start)?.int()?;
    let mut rest = tags.get(start + 1..)?.iter().peekable();
    let mut next = |code: i32| -> Option<f64> {
        let tag = rest.next()?;
        (tag.code == code).then(|| tag.number()).flatten()
    };
    let identity = Affine::scale(1.0, 1.0);
    let mut paths = Vec::new();
    let mut total = 0usize;
    for _ in 0..count.clamp(0, 10_000) {
        let flags = next(92)? as i64;
        let mut points: Vec<[f64; 2]> = Vec::new();
        if flags & 2 != 0 {
            let has_bulge = next(72)? != 0.0;
            let closed = next(73)? != 0.0;
            let n = next(93)? as usize;
            if n > 100_000 {
                return None;
            }
            let mut vertices = Vec::new();
            for _ in 0..n {
                let p = [next(10)?, next(20)?];
                let bulge = if has_bulge { next(42)? } else { 0.0 };
                vertices.push((p, bulge));
            }
            let segments = if closed { n } else { n.saturating_sub(1) };
            for (i, &(from, bulge)) in vertices.iter().enumerate().take(segments) {
                let &(to, _) = vertices.get((i + 1) % n)?;
                points.extend(segment(&identity, from, to, bulge).points);
                if points.len() > 100_000 {
                    return None;
                }
            }
        } else {
            let edges = next(93)? as usize;
            if edges > 100_000 {
                return None;
            }
            for _ in 0..edges {
                match next(72)? as i64 {
                    1 => {
                        points.push([next(10)?, next(20)?]);
                        points.push([next(11)?, next(21)?]);
                    }
                    kind @ (2 | 3) => {
                        let center = [next(10)?, next(20)?];
                        let (major, ratio) = if kind == 2 {
                            ([next(40)?, 0.0], 1.0)
                        } else {
                            ([next(11)?, next(21)?], next(40)?)
                        };
                        let mut from = next(50)?;
                        let mut to = next(51)?;
                        let ccw = next(73)? != 0.0;
                        // clockwise edges store 360° minus the angle
                        if !ccw {
                            (from, to) = (360.0 - to, 360.0 - from);
                        }
                        // of an ellipse the angles are true angles, not
                        // parameters
                        let parameter = |deg: f64| {
                            let (sin, cos) = deg.to_radians().sin_cos();
                            (sin / ratio).atan2(cos)
                        };
                        let a = parameter(from);
                        let mut sweep = (parameter(to) - a).rem_euclid(std::f64::consts::TAU);
                        if sweep < 1e-9 {
                            sweep = std::f64::consts::TAU;
                        }
                        let minor = [-major[1] * ratio, major[0] * ratio];
                        let mut arc =
                            ellipse(&identity, center, major, minor, a, sweep, false).points;
                        if !ccw {
                            arc.reverse();
                        }
                        points.extend(arc);
                    }
                    _ => return None,
                }
                if points.len() > 100_000 {
                    return None;
                }
            }
        }
        // the objects the boundary was made from
        let sources = next(97)? as usize;
        if sources > 100_000 {
            return None;
        }
        for _ in 0..sources {
            next(330)?;
        }
        total += points.len();
        if total > 200_000 {
            return None;
        }
        paths.push(points);
    }
    Some(paths)
}

/// Height and baseline direction of a text after the transformation.
fn text_frame(at: &Affine, height: f64, degrees: f64) -> (f64, f64) {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let along = at.vector([cos, sin]);
    let up = at.vector([-sin * height, cos * height]);
    let angle = along[1].atan2(along[0]).to_degrees();
    (up[0].hypot(up[1]), angle)
}

/// `%%c`, `%%d`, `%%p`, the other `%%` codes and `\U+XXXX`.
fn special_characters(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        if let Some(tail) = rest.strip_prefix("%%") {
            let code = tail.chars().next();
            let code = code.map(|c| c.to_ascii_lowercase());
            match code {
                Some('c') => out.push('Ø'),
                Some('d') => out.push('°'),
                Some('p') => out.push('±'),
                Some('%') => out.push('%'),
                // underline, overline, strike-through
                Some('u' | 'o' | 'k') | None => {}
                Some(_) => out.push_str("%%"),
            }
            let used = usize::from(matches!(
                code,
                Some('c' | 'd' | 'p' | '%' | 'u' | 'o' | 'k')
            ));
            rest = tail.get(used..).unwrap_or_default();
            continue;
        }
        if let Some(tail) = rest.strip_prefix("\\U+") {
            let decoded = tail
                .get(..4)
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .and_then(char::from_u32);
            if let Some(d) = decoded {
                out.push(d);
                rest = tail.get(4..).unwrap_or_default();
                continue;
            }
        }
        out.push(c);
        rest = rest.get(c.len_utf8()..).unwrap_or_default();
    }
    out
}

/// The lines of an MTEXT without its formatting codes.
fn plain_mtext(s: &str) -> Vec<String> {
    let mut lines = vec![String::new()];
    let mut chars = s.chars();
    let push = |lines: &mut Vec<String>, c: char| {
        if let Some(line) = lines.last_mut() {
            line.push(c);
        }
    };
    while let Some(c) = chars.next() {
        match c {
            '{' | '}' => {}
            '\\' => match chars.next() {
                Some('P' | 'N' | 'X') => lines.push(String::new()),
                Some('~') => push(&mut lines, ' '),
                Some(c @ ('\\' | '{' | '}')) => push(&mut lines, c),
                Some('L' | 'l' | 'O' | 'o' | 'K' | 'k') | None => {}
                // stacked fraction: `1^2;`, `1/2;`, `1#2;`
                Some('S') => {
                    for c in chars.by_ref().take_while(|&c| c != ';') {
                        push(&mut lines, if matches!(c, '^' | '#') { '/' } else { c });
                    }
                }
                Some('A' | 'C' | 'c' | 'H' | 'W' | 'Q' | 'T' | 'p' | 'f' | 'F') => {
                    for _ in chars.by_ref().take_while(|&c| c != ';') {}
                }
                Some(other) => {
                    push(&mut lines, '\\');
                    push(&mut lines, other);
                }
            },
            c => push(&mut lines, c),
        }
    }
    lines
}

fn clip(s: &str) -> String {
    s.chars()
        .take(MAX_TEXT_CHARS)
        .filter(|c| !c.is_control())
        .collect()
}

/// TEXT and ATTRIB.
fn text(entity: &Entity, at: &Affine, layer: usize, color: Option<i32>, b: &mut Builder) {
    let Some(o) = ocs(entity) else {
        b.drawing.skipped += 1;
        return;
    };
    let (Some(first), Some(height), Some(value)) =
        (entity.point(10), entity.number(40), entity.string(1))
    else {
        b.drawing.skipped += 1;
        return;
    };
    let s = clip(&special_characters(&value));
    if s.trim().is_empty() {
        return;
    }
    let horizontal = entity.int(72);
    // ATTRIB keeps the vertical alignment in group 74
    let vertical = entity.int(if entity.kind == b"ATTRIB" { 74 } else { 73 });
    // group 11 is the anchor of everything but plain left/baseline text;
    // "aligned" (3) and "fit" (5) start at the first point
    let second = entity
        .point(11)
        .filter(|_| (horizontal != 0 || vertical != 0) && !matches!(horizontal, 3 | 5));
    let (ax, ay) = match (second, horizontal, vertical) {
        (None, _, _) => (0, 0),
        (Some(_), 4, _) => (1, 2),
        (Some(_), h, v) => (
            u8::try_from(h.clamp(0, 2)).unwrap_or(0),
            u8::try_from(v.clamp(0, 3)).unwrap_or(0),
        ),
    };
    let place = at.then_of(&o);
    let p = place.point(second.unwrap_or(first));
    let (h, a) = text_frame(&place, height, entity.or(50, 0.0));
    b.text(
        layer,
        Text {
            x: round(p[0]),
            y: round(p[1]),
            h,
            a,
            ax,
            ay,
            s,
            c: color,
        },
    );
}

fn mtext(entity: &Entity, at: &Affine, layer: usize, color: Option<i32>, b: &mut Builder) {
    let (Some(position), Some(height)) = (entity.point(10), entity.number(40)) else {
        b.drawing.skipped += 1;
        return;
    };
    // long texts come in pieces (group 3) before the last one (group 1)
    let mut value = String::new();
    for code in [3, 1] {
        for tag in entity.tags.iter().filter(|t| t.code == code) {
            if value.len() < 20_000 {
                value.push_str(&tag.string());
            }
        }
    }
    let degrees = match entity.point(11) {
        Some([x, y]) => y.atan2(x).to_degrees(),
        // degrees, as ezdxf notes against the reference (which says radians);
        // after group 75 the code means column heights
        None => entity
            .tags
            .iter()
            .take_while(|t| t.code != 75)
            .find(|t| t.code == 50)
            .and_then(Tag::number)
            .unwrap_or(0.0),
    };
    let (h, a) = text_frame(at, height, degrees);
    let attachment = entity.int(71).clamp(1, 9) - 1;
    let ax = u8::try_from(attachment % 3).unwrap_or(0);
    let row = attachment / 3;
    let lines = plain_mtext(&special_characters(&value));
    let count = lines.len().min(200);
    let p = at.point(position);
    let (sin, cos) = a.to_radians().sin_cos();
    for (i, line) in lines.iter().take(count).enumerate() {
        let s = clip(line);
        if s.trim().is_empty() {
            continue;
        }
        // offset downwards from the anchor, in lines
        let (ay, offset) = match row {
            0 => (3, i as f64),
            1 => (2, i as f64 - (count - 1) as f64 / 2.0),
            _ => (1, i as f64 - (count - 1) as f64),
        };
        let down = offset * h * 5.0 / 3.0;
        b.text(
            layer,
            Text {
                x: round(p[0] + sin * down),
                y: round(p[1] - cos * down),
                h,
                a,
                ax,
                ay,
                s,
                c: color,
            },
        );
    }
}

/// Bounds, size and cut of what was drawn.
fn finish(mut b: Builder, has_unit: bool) -> Result<Drawing> {
    let mut all: Option<[f64; 4]> = None;
    let mut visible: Option<[f64; 4]> = None;
    let grow = |bounds: &mut Option<[f64; 4]>, x: f64, y: f64| {
        let [x0, y0, x1, y1] = bounds.unwrap_or([x, y, x, y]);
        *bounds = Some([x0.min(x), y0.min(y), x1.max(x), y1.max(y)]);
    };
    for layer in &b.drawing.layers {
        for shape in &layer.shapes {
            for pair in shape.p.chunks_exact(2) {
                if let &[x, y] = pair {
                    grow(&mut all, x, y);
                    // a single point (an arc centre mark) is no outline
                    if layer.visible && shape.p.len() > 2 {
                        grow(&mut visible, x, y);
                    }
                }
            }
        }
        for t in &layer.texts {
            grow(&mut all, t.x, t.y);
        }
    }
    if all.is_none() {
        if b.drawing.skipped > 0 {
            bail!("The drawing has no entity the preview can show.");
        }
        bail!("The drawing is empty.");
    }
    b.drawing.bounds = all;
    // drop layers nothing is on
    let kept: Vec<usize> = b
        .drawing
        .layers
        .iter()
        .enumerate()
        .filter(|(_, l)| !l.shapes.is_empty() || !l.texts.is_empty())
        .map(|(i, _)| i)
        .collect();

    if !has_unit {
        b.drawing.notes.push(
            "The drawing states no unit ($INSUNITS), so no size, area or cut length is given."
                .into(),
        );
    } else if b.drawing.skipped > 0 {
        b.drawing
            .notes
            .push("Some entities are not shown, so no size, area or cut length is given.".into());
    } else {
        b.drawing.size_mm = visible.map(|[x0, y0, x1, y1]| [x1 - x0, y1 - y0]);
        let flat = b.z_values.is_none_or(|(lo, hi)| hi - lo <= 0.01);
        if b.dimensions {
            b.drawing.notes.push(
                "The drawing has dimensions or leaders, so it is not read as a part to cut: \
                 no area or cut length is given."
                    .into(),
            );
        } else if b.approximated {
            b.drawing.notes.push(
                "A curve is only stored approximately, so no area or cut length is given.".into(),
            );
        } else if !flat {
            b.drawing
                .notes
                .push("The drawing is not flat, so no area or cut length is given.".into());
        } else {
            let analysis = cut::analyse(&b.drawing.layers, &b.curves);
            b.drawing.cut = analysis.cut;
            b.drawing.notes.extend(analysis.notes);
        }
    }
    let mut index = 0;
    b.drawing.layers.retain(|_| {
        let keep = kept.contains(&index);
        index += 1;
        keep
    });
    Ok(b.drawing)
}
