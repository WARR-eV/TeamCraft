//! STL, ASCII and binary, and the binary STL files the server exports.

use std::collections::HashMap;

use anyhow::{bail, Context, Result};

use super::*;

pub(super) fn read(data: &[u8]) -> Result<Mesh> {
    if let Ok(n) = u32_le(data, 80).map(|n| n as usize) {
        if n.checked_mul(50).and_then(|b| b.checked_add(84)) == Some(data.len()) {
            if n == 0 {
                bail!("The STL file contains no triangles.");
            }
            check_triangles(n)?;
            let mut w = Welder::new(n);
            for t in 0..n {
                let o = 84 + t * 50 + 12;
                for v in 0..3 {
                    let at = o + v * 12;
                    let f = |k: usize| f32_le(data, at + k * 4);
                    w.push([f(0)?, f(1)?, f(2)?]);
                }
            }
            return Ok(w.mesh);
        }
    }
    let text = text(data);
    if !text.trim_start().starts_with("solid") {
        bail!("Not an STL file (neither binary nor ASCII).");
    }
    let mut w = Welder::new(data.len() / 200);
    let mut tokens = text.split_ascii_whitespace();
    while let Some(token) = tokens.next() {
        if token == "vertex" {
            let mut p = [0f32; 3];
            for c in &mut p {
                *c = float(tokens.next().context("incomplete vertex")?)? as f32;
            }
            w.push(p);
            check_triangles(w.mesh.indices.len() / 3)?;
        }
    }
    let len = w.mesh.indices.len();
    w.mesh.indices.truncate(len - len % 3);
    if w.mesh.indices.is_empty() {
        bail!("The STL file contains no triangles.");
    }
    Ok(w.mesh)
}

/// The first bytes of the 80-byte header of an exported file; never "solid",
/// which some programs take for an ASCII file.
const HEADER: &[u8] = b"TeamCraft STL export, millimetres";

/// Writes the triangles of `mesh` as binary STL, every coordinate times
/// `scale` (millimetres per unit of the mesh): the header, the number of
/// triangles, then the normal and the three corners of each as `f32` and two
/// zero bytes, all little endian. A triangle without an area keeps its place
/// with the normal 0 0 0.
pub fn write(mesh: &Mesh, scale: f64, out: &mut impl std::io::Write) -> Result<()> {
    let count = u32::try_from(mesh.triangle_count()).context("too many triangles for STL")?;
    let mut header = [b' '; 80];
    for (to, from) in header.iter_mut().zip(HEADER) {
        *to = *from;
    }
    out.write_all(&header)?;
    out.write_all(&count.to_le_bytes())?;
    let corner = |index: u32| -> Result<[f64; 3]> {
        let at = index as usize * 3;
        let Some(&[x, y, z]) = mesh.positions.get(at..at + 3) else {
            bail!("Internal error: triangle index out of range.");
        };
        Ok([x, y, z].map(|c| f64::from(c) * scale))
    };
    let mut record = Vec::with_capacity(50);
    for triangle in mesh.indices.chunks_exact(3) {
        let &[a, b, c] = triangle else {
            continue;
        };
        let (a, b, c) = (corner(a)?, corner(b)?, corner(c)?);
        record.clear();
        for v in [normal(a, b, c), a, b, c] {
            for x in v {
                record.extend_from_slice(&(x as f32).to_le_bytes());
            }
        }
        record.extend_from_slice(&[0, 0]);
        out.write_all(&record)?;
    }
    Ok(())
}

/// The unit normal of a counter-clockwise triangle, zero without an area.
fn normal(a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> [f64; 3] {
    let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let n = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    let length = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if length.is_finite() && length > 0.0 {
        n.map(|x| x / length)
    } else {
        [0.0; 3]
    }
}

/// Welds identical vertices of a triangle soup (STL, SketchUp).
pub(super) struct Welder {
    map: HashMap<[u32; 3], u32>,
    pub(super) mesh: Mesh,
}

impl Welder {
    pub(super) fn new(triangles: usize) -> Welder {
        Welder {
            map: HashMap::with_capacity(triangles / 2),
            mesh: Mesh {
                parts: 1,
                indices: Vec::with_capacity(triangles * 3),
                ..Mesh::default()
            },
        }
    }

    pub(super) fn push(&mut self, p: [f32; 3]) {
        let key = [p[0].to_bits(), p[1].to_bits(), p[2].to_bits()];
        let next = self.mesh.vertex_count() as u32;
        let index = *self.map.entry(key).or_insert_with(|| {
            self.mesh.positions.extend(p);
            next
        });
        self.mesh.indices.push(index);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::test_support::cube_stl_ascii;

    #[test]
    fn stl_ascii_and_binary_are_welded() {
        let mesh = crate::mesh::read("stl", cube_stl_ascii().as_bytes()).unwrap();
        assert_eq!(mesh.triangle_count(), 4);
        assert_eq!(mesh.vertex_count(), 8, "shared corners are welded");

        let mut bin = vec![0u8; 80];
        bin.extend_from_slice(&2u32.to_le_bytes());
        for tri in [
            [[0f32, 0., 0.], [1., 0., 0.], [0., 1., 0.]],
            [[1., 0., 0.], [1., 1., 0.], [0., 1., 0.]],
        ] {
            bin.extend_from_slice(&[0u8; 12]);
            for p in tri {
                for c in p {
                    bin.extend_from_slice(&c.to_le_bytes());
                }
            }
            bin.extend_from_slice(&[0, 0]);
        }
        let mesh = crate::mesh::read("stl", &bin).unwrap();
        assert_eq!((mesh.triangle_count(), mesh.vertex_count()), (2, 4));
        assert!(crate::mesh::read("stl", b"garbage").is_err());
        let mut empty = vec![0u8; 80];
        empty.extend_from_slice(&0u32.to_le_bytes());
        assert!(crate::mesh::read("stl", &empty).is_err());
    }

    #[test]
    fn written_stl_files_are_read_back_in_millimetres() {
        // one triangle in inches and one without an area
        let mesh = Mesh {
            positions: vec![0., 0., 0., 1., 0., 0., 0., 2., 0.],
            indices: vec![0, 1, 2, 0, 1, 1],
            parts: 1,
            ..Mesh::default()
        };
        let mut out = Vec::new();
        write(&mesh, 25.4, &mut out).unwrap();
        assert_eq!(out.len(), 84 + 2 * 50);
        assert!(out.starts_with(b"TeamCraft"), "never taken for ASCII");
        let number = |at: usize| f32_le(&out, at).unwrap();
        // the normal of the first triangle: +z; none for the second one
        assert_eq!([number(84), number(88), number(92)], [0.0, 0.0, 1.0]);
        assert_eq!([number(134), number(138), number(142)], [0.0, 0.0, 0.0]);
        let back = read(&out).unwrap();
        assert_eq!((back.triangle_count(), back.vertex_count()), (2, 3));
        let b = back.bounds();
        assert!(
            (b[3] - 25.4).abs() < 1e-4 && (b[4] - 50.8).abs() < 1e-4,
            "{b:?}"
        );
        // an index outside the vertices is an error
        let bad = Mesh {
            indices: vec![0, 1, 3],
            ..mesh
        };
        assert!(write(&bad, 1.0, &mut Vec::new()).is_err());
    }

    #[test]
    fn stl_edge_cases() {
        // binary with the size of zero triangles
        let mut empty = vec![0u8; 80];
        empty.extend_from_slice(&0u32.to_le_bytes());
        let err = read(&empty).unwrap_err().to_string();
        assert!(err.contains("no triangles"), "{err}");
        // ASCII with a vertex that has only two coordinates
        let err = read(b"solid x\nfacet\nouter loop\nvertex 0 0").unwrap_err();
        assert!(format!("{err:#}").contains("incomplete vertex"), "{err:#}");
        // a binary file whose 80-byte header starts with "solid" is still binary
        let mut bin = b"solid but binary".to_vec();
        bin.resize(80, b' ');
        bin.extend_from_slice(&1u32.to_le_bytes());
        bin.extend_from_slice(&[0u8; 12]);
        for c in [0f32, 0., 0., 1., 0., 0., 0., 1., 0.] {
            bin.extend_from_slice(&c.to_le_bytes());
        }
        bin.extend_from_slice(&[0, 0]);
        assert_eq!(read(&bin).unwrap().triangle_count(), 1);
        // the welded cube from the shared fixture is one part
        let mesh = read(cube_stl_ascii().as_bytes()).unwrap();
        assert_eq!(mesh.parts, 1);
    }
}
