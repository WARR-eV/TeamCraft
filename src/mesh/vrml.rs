//! VRML 2.0 (VRML97, ISO/IEC 14772-1) `.wrl` files: the indexed face sets
//! with their transforms and diffuse colours. Other geometry nodes, textures,
//! prototypes and `Inline` are not read.
//!
//! Coordinates are the file's own units.

use std::collections::HashMap;

use anyhow::{bail, Context, Result};

use super::*;

const MAX_DEPTH: usize = 64;
const MAX_NODES: usize = 200_000;
const MAX_NUMBERS: usize = 30_000_000;
/// Nodes walked, instances of `USE`d ones counted again.
const MAX_VISITS: usize = 500_000;

enum Value {
    Numbers(Vec<f64>),
    Nodes(Vec<usize>),
    Flag(bool),
    Other,
}

struct Node<'a> {
    kind: &'a str,
    fields: Vec<(&'a str, Value)>,
}

impl Node<'_> {
    fn field(&self, name: &str) -> Option<&Value> {
        self.fields.iter().find(|(n, _)| *n == name).map(|(_, v)| v)
    }

    fn numbers(&self, name: &str) -> &[f64] {
        match self.field(name) {
            Some(Value::Numbers(n)) => n,
            _ => &[],
        }
    }

    fn nodes(&self, name: &str) -> &[usize] {
        match self.field(name) {
            Some(Value::Nodes(n)) => n,
            _ => &[],
        }
    }

    fn vector(&self, name: &str, default: [f64; 3]) -> [f64; 3] {
        match self.numbers(name) {
            &[x, y, z, ..] => [x, y, z],
            _ => default,
        }
    }
}

struct Parser<'a> {
    text: &'a str,
    at: usize,
    nodes: Vec<Node<'a>>,
    names: HashMap<&'a str, usize>,
    numbers: usize,
}

impl<'a> Parser<'a> {
    /// The next token without taking it; "" at the end. Commas are white
    /// space, `#` starts a comment.
    fn peek(&mut self) -> &'a str {
        let text = self.text;
        loop {
            let rest = text.get(self.at..).unwrap_or_default();
            let trimmed = rest.trim_start_matches(|c: char| c.is_whitespace() || c == ',');
            self.at += rest.len() - trimmed.len();
            if !trimmed.starts_with('#') {
                break;
            }
            self.at += trimmed.find(['\n', '\r']).unwrap_or(trimmed.len());
        }
        let rest = text.get(self.at..).unwrap_or_default();
        let length = match rest.chars().next() {
            None => 0,
            Some('{' | '}' | '[' | ']') => 1,
            Some('"') => {
                let mut escaped = false;
                rest.char_indices()
                    .skip(1)
                    .find(|&(_, c)| {
                        let end = c == '"' && !escaped;
                        escaped = c == '\\' && !escaped;
                        end
                    })
                    .map_or(rest.len(), |(i, _)| i + 1)
            }
            Some(_) => rest
                .find(|c: char| c.is_whitespace() || ",{}[]\"#".contains(c))
                .unwrap_or(rest.len()),
        };
        rest.get(..length).unwrap_or_default()
    }

    fn take(&mut self) -> &'a str {
        let token = self.peek();
        self.at += token.len();
        token
    }

    fn number(token: &str) -> Option<f64> {
        if let Some(hex) = token
            .strip_prefix("0x")
            .or_else(|| token.strip_prefix("0X"))
        {
            return u32::from_str_radix(hex, 16).ok().map(f64::from);
        }
        token.parse::<f64>().ok().filter(|v| v.is_finite())
    }

    /// The node that starts with the next token (`DEF`, `USE` or a type).
    fn node(&mut self, depth: usize) -> Result<usize> {
        if depth >= MAX_DEPTH {
            bail!("The VRML file nests its nodes too deeply.");
        }
        let mut kind = self.take();
        let mut name = None;
        if kind == "USE" {
            let used = self.take();
            return self
                .names
                .get(used)
                .copied()
                .context("The VRML file uses a node it has not defined.");
        }
        if kind == "DEF" {
            name = Some(self.take());
            kind = self.take();
        }
        if kind == "PROTO" || kind == "EXTERNPROTO" {
            bail!("VRML prototypes are not read.");
        }
        if self.take() != "{" {
            bail!("The VRML file is damaged: a node has no braces.");
        }
        let mut fields = Vec::new();
        loop {
            let field = self.take();
            match field {
                "}" => break,
                "" => bail!("The VRML file ends early."),
                "ROUTE" => {
                    for _ in 0..3 {
                        self.take();
                    }
                }
                _ => fields.push((field, self.value(depth)?)),
            }
        }
        if self.nodes.len() >= MAX_NODES {
            bail!("The VRML file has too many nodes.");
        }
        let index = self.nodes.len();
        self.nodes.push(Node { kind, fields });
        if let Some(name) = name {
            self.names.insert(name, index);
        }
        Ok(index)
    }

    fn value(&mut self, depth: usize) -> Result<Value> {
        let first = self.peek();
        if first == "[" {
            self.take();
            let (mut numbers, mut nodes) = (Vec::new(), Vec::new());
            loop {
                let token = self.peek();
                match token {
                    "]" => {
                        self.take();
                        break;
                    }
                    "" => bail!("The VRML file ends early."),
                    "NULL" | "TRUE" | "FALSE" => {
                        self.take();
                    }
                    _ if token.starts_with('"') => {
                        self.take();
                    }
                    _ => match Self::number(token) {
                        Some(v) => {
                            self.take();
                            self.count()?;
                            numbers.push(v);
                        }
                        None => nodes.push(self.node(depth + 1)?),
                    },
                }
            }
            return Ok(if nodes.is_empty() {
                Value::Numbers(numbers)
            } else {
                Value::Nodes(nodes)
            });
        }
        if Self::number(first).is_some() {
            let mut numbers = Vec::new();
            while let Some(v) = Self::number(self.peek()) {
                self.take();
                self.count()?;
                numbers.push(v);
            }
            return Ok(Value::Numbers(numbers));
        }
        Ok(match first {
            "TRUE" | "FALSE" => Value::Flag(self.take() == "TRUE"),
            "NULL" => {
                self.take();
                Value::Other
            }
            _ if first.starts_with('"') => {
                self.take();
                Value::Other
            }
            _ => Value::Nodes(vec![self.node(depth + 1)?]),
        })
    }

    fn count(&mut self) -> Result<()> {
        self.numbers += 1;
        if self.numbers > MAX_NUMBERS {
            bail!("The VRML file is too large for a 3D preview.");
        }
        Ok(())
    }
}

type Place = dyn Fn([f64; 3]) -> [f64; 3];

/// `p` turned by `angle` (radians) about `axis`.
fn turn(p: [f64; 3], axis: [f64; 3], angle: f64) -> [f64; 3] {
    let [x, y, z] = axis;
    let length = (x * x + y * y + z * z).sqrt();
    if length < 1e-12 || angle == 0.0 {
        return p;
    }
    let [x, y, z] = [x / length, y / length, z / length];
    let (s, c) = angle.sin_cos();
    let dot = (x * p[0] + y * p[1] + z * p[2]) * (1.0 - c);
    [
        p[0] * c + (y * p[2] - z * p[1]) * s + x * dot,
        p[1] * c + (z * p[0] - x * p[2]) * s + y * dot,
        p[2] * c + (x * p[1] - y * p[0]) * s + z * dot,
    ]
}

/// The affine map of a `Transform` node: `T · C · R · SR · S · SR⁻¹ · C⁻¹`,
/// as three images of the unit vectors and of the origin.
fn transform(node: &Node<'_>) -> [[f64; 3]; 4] {
    let translation = node.vector("translation", [0.0; 3]);
    let centre = node.vector("center", [0.0; 3]);
    let scale = node.vector("scale", [1.0; 3]);
    let rotation = |name: &str| match node.numbers(name) {
        &[x, y, z, angle, ..] => ([x, y, z], angle),
        _ => ([0.0, 0.0, 1.0], 0.0),
    };
    let (axis, angle) = rotation("rotation");
    let (stretch_axis, stretch_angle) = rotation("scaleOrientation");
    let apply = |p: [f64; 3]| {
        let p = [p[0] - centre[0], p[1] - centre[1], p[2] - centre[2]];
        let p = turn(p, stretch_axis, -stretch_angle);
        let p = [p[0] * scale[0], p[1] * scale[1], p[2] * scale[2]];
        let p = turn(turn(p, stretch_axis, stretch_angle), axis, angle);
        [0, 1, 2].map(|k| {
            let of = |v: [f64; 3]| v.get(k).copied().unwrap_or(0.0);
            of(p) + of(centre) + of(translation)
        })
    };
    let origin = apply([0.0; 3]);
    let image = |unit: [f64; 3]| {
        let p = apply(unit);
        [p[0] - origin[0], p[1] - origin[1], p[2] - origin[2]]
    };
    [
        image([1.0, 0.0, 0.0]),
        image([0.0, 1.0, 0.0]),
        image([0.0, 0.0, 1.0]),
        origin,
    ]
}

struct Walk<'a, 'n> {
    nodes: &'n [Node<'a>],
    mesh: Mesh,
    visits: usize,
}

impl Walk<'_, '_> {
    fn visit(&mut self, index: usize, place: &Place, depth: usize) -> Result<()> {
        self.visits += 1;
        if self.visits > MAX_VISITS || depth > MAX_DEPTH {
            bail!("The VRML file is too large for a 3D preview.");
        }
        let nodes = self.nodes;
        let Some(node) = nodes.get(index) else {
            return Ok(());
        };
        match node.kind {
            "Shape" => self.shape(node, place)?,
            "Transform" => {
                let [x, y, z, o] = transform(node);
                // composed once, so that a child costs the same at any depth
                let origin = place(o);
                let [x, y, z] = [x, y, z].map(|v| {
                    let p = place([v[0] + o[0], v[1] + o[1], v[2] + o[2]]);
                    [p[0] - origin[0], p[1] - origin[1], p[2] - origin[2]]
                });
                let inner = move |p: [f64; 3]| {
                    [0, 1, 2].map(|k| {
                        let of = |v: [f64; 3]| v.get(k).copied().unwrap_or(0.0);
                        p[0] * of(x) + p[1] * of(y) + p[2] * of(z) + of(origin)
                    })
                };
                for &child in node.nodes("children") {
                    self.visit(child, &inner, depth + 1)?;
                }
            }
            "Switch" => {
                let chosen = node
                    .numbers("whichChoice")
                    .first()
                    .filter(|v| **v >= 0.0)
                    .and_then(|v| node.nodes("choice").get(*v as usize));
                if let Some(&child) = chosen {
                    self.visit(child, place, depth + 1)?;
                }
            }
            "LOD" => {
                if let Some(&child) = node.nodes("level").first() {
                    self.visit(child, place, depth + 1)?;
                }
            }
            _ => {
                for &child in node.nodes("children") {
                    self.visit(child, place, depth + 1)?;
                }
            }
        }
        Ok(())
    }

    fn child(&self, node: &Node<'_>, field: &str) -> Option<usize> {
        node.nodes(field).first().copied()
    }

    fn shape(&mut self, shape: &Node<'_>, place: &Place) -> Result<()> {
        let nodes = self.nodes;
        let get = |index: Option<usize>| index.and_then(|i| nodes.get(i));
        let Some(set) = get(self.child(shape, "geometry")).filter(|g| g.kind == "IndexedFaceSet")
        else {
            return Ok(());
        };
        let Some(points) = get(self.child(set, "coord")) else {
            return Ok(());
        };
        let colour = get(self.child(shape, "appearance"))
            .and_then(|a| get(self.child(a, "material")))
            .map_or([0.8; 3], |m| m.vector("diffuseColor", [0.8; 3]))
            .map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
        let points = points.numbers("point");
        let base = self.mesh.vertex_count();
        let count = points.len() / 3;
        if base + count > 3 * MAX_TRIANGLES {
            bail!("The VRML file is too large for a 3D preview.");
        }
        for p in points.chunks_exact(3) {
            if let &[x, y, z] = p {
                self.mesh.vertex(place([x, y, z]));
                self.mesh.colors.extend(colour);
            }
        }
        let clockwise = matches!(set.field("ccw"), Some(Value::Flag(false)));
        let mut face: Vec<u32> = Vec::new();
        let indices = set.numbers("coordIndex");
        for &index in indices.iter().chain(std::iter::once(&-1.0)) {
            if index >= 0.0 {
                if index as usize >= count {
                    bail!("The VRML file is damaged: a face names a point it does not have.");
                }
                face.push((base + index as usize) as u32);
                continue;
            }
            if clockwise {
                face.reverse();
            }
            fan(&mut self.mesh, &face);
            face.clear();
            check_triangles(self.mesh.triangle_count())?;
        }
        self.mesh.parts += 1;
        Ok(())
    }
}

pub fn read(data: &[u8]) -> Result<Mesh> {
    let text = String::from_utf8_lossy(data);
    if !text.starts_with("#VRML V2.0") {
        bail!("Only VRML 2.0 files are previewed.");
    }
    let mut parser = Parser {
        text: &text,
        at: 0,
        nodes: Vec::new(),
        names: HashMap::new(),
        numbers: 0,
    };
    let mut roots = Vec::new();
    loop {
        match parser.peek() {
            "" => break,
            "ROUTE" => {
                for _ in 0..4 {
                    parser.take();
                }
            }
            _ => roots.push(parser.node(0)?),
        }
    }
    let mut walk = Walk {
        nodes: &parser.nodes,
        mesh: Mesh::default(),
        visits: 0,
    };
    for root in roots {
        walk.visit(root, &|p| p, 0)?;
    }
    Ok(walk.mesh)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHAPES: &str = "#VRML V2.0 utf8
# two placed triangles sharing their material
Transform { translation 10 0 0 children [
  Shape {
    appearance Appearance { material DEF red Material { diffuseColor 1 0 0 } }
    geometry IndexedFaceSet {
      coordIndex [0, 1, 2, -1]
      coord Coordinate { point [0 0 0, 1 0 0, 0 1 0] }
    }
  }
] }
Transform { rotation 0 0 1 1.5707963267948966 scale 2 2 2 children
  Shape {
    appearance Appearance { material USE red }
    geometry IndexedFaceSet {
      ccw FALSE
      coord Coordinate { point [0 0 0, 1 0 0, 0 1 0] }
      coordIndex [0 1 2]
    }
  }
}
";

    #[test]
    fn faces_transforms_and_materials() {
        let mesh = read(SHAPES.as_bytes()).unwrap();
        assert_eq!(mesh.triangle_count(), 2);
        assert_eq!(mesh.indices, [0, 1, 2, 5, 4, 3]);
        assert_eq!(&mesh.positions[..3], &[10.0, 0.0, 0.0]);
        // scaled by 2, turned a quarter: +X becomes +Y
        assert!(
            (mesh.positions[13] - 2.0).abs() < 1e-5,
            "{:?}",
            mesh.positions
        );
        assert_eq!(&mesh.colors[9..12], &[255, 0, 0]);
        assert!(mesh.check().is_ok());
    }

    #[test]
    fn damaged_files_are_refused() {
        assert!(read(b"#VRML V1.0 ascii\n").is_err());
        assert!(read(b"#VRML V2.0 utf8\nShape {").is_err());
        assert!(read(b"#VRML V2.0 utf8\nGroup { children USE nothing }").is_err());
        let deep = format!("#VRML V2.0 utf8\n{}", "Group { children ".repeat(100));
        assert!(read(deep.as_bytes()).is_err());
    }
}
