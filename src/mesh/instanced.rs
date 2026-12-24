//! An assembly with every part mesh once and a placement per occurrence:
//! [`Instanced`], and its `TCMESH02` wire format for the viewer.

use anyhow::{bail, Context, Result};

use super::*;

const MAGIC: &[u8; 8] = b"TCMESH02";
/// Colour of parts without own colour when others have one (as
/// [`Mesh::append_placed`] fills them).
const NEUTRAL: [u8; 3] = [176, 188, 200];
/// Most triangles drawn, all occurrences counted: what the viewer still
/// turns smoothly with a graphics processor (the distinct triangles, which
/// take the memory, are limited by [`MAX_TRIANGLES`]).
pub const MAX_DRAWN_TRIANGLES: usize = 30_000_000;

/// One occurrence: a point `p` of part `part` lands at `p · rotation + translation`.
#[derive(Clone, Debug, PartialEq)]
pub struct Instance {
    pub part: u32,
    pub rotation: [[f64; 3]; 3],
    pub translation: [f64; 3],
}

impl Instance {
    pub fn place(&self, p: [f64; 3]) -> [f64; 3] {
        let r = &self.rotation;
        let t = &self.translation;
        [
            p[0] * r[0][0] + p[1] * r[1][0] + p[2] * r[2][0] + t[0],
            p[0] * r[0][1] + p[1] * r[1][1] + p[2] * r[2][1] + t[1],
            p[0] * r[0][2] + p[1] * r[1][2] + p[2] * r[2][2] + t[2],
        ]
    }

    /// A mirrored occurrence: its triangles turn the other way round.
    pub fn mirrored(&self) -> bool {
        let [[a, b, c], [d, e, f], [g, h, i]] = self.rotation;
        a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g) < 0.0
    }
}

/// Parts once, occurrences in the order of the assembly.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Instanced {
    pub parts: Vec<Mesh>,
    pub instances: Vec<Instance>,
    pub left_out: Option<LeftOut>,
}

impl Instanced {
    /// Whether `data` starts like [`Instanced::encode`] output.
    pub fn is(data: &[u8]) -> bool {
        data.starts_with(MAGIC)
    }

    fn part(&self, instance: &Instance) -> Option<&Mesh> {
        self.parts.get(instance.part as usize)
    }

    /// Triangles drawn, every occurrence counted.
    pub fn drawn_triangles(&self) -> usize {
        self.instances
            .iter()
            .filter_map(|i| self.part(i))
            .map(Mesh::triangle_count)
            .sum()
    }

    /// Bounding box of all occurrences.
    pub fn bounds(&self) -> [f32; 6] {
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for instance in &self.instances {
            let Some(part) = self.part(instance) else {
                continue;
            };
            for p in part.positions.chunks_exact(3) {
                let [x, y, z] = *p else { continue };
                let q = instance.place([f64::from(x), f64::from(y), f64::from(z)]);
                for ((lo, hi), c) in lo.iter_mut().zip(hi.iter_mut()).zip(q) {
                    *lo = lo.min(c as f32);
                    *hi = hi.max(c as f32);
                }
            }
        }
        let [x0, y0, z0] = lo;
        let [x1, y1, z1] = hi;
        [x0, y0, z0, x1, y1, z1]
    }

    /// The one mesh with every occurrence written out (`TCMESH01`, for older
    /// viewers). A part's own mesh is given up with its last occurrence.
    pub fn flatten(mut self) -> Mesh {
        let mut last = vec![0; self.parts.len()];
        for (at, instance) in self.instances.iter().enumerate() {
            if let Some(last) = last.get_mut(instance.part as usize) {
                *last = at;
            }
        }
        let mut out = Mesh::default();
        for (at, instance) in self.instances.iter().enumerate() {
            let slot = instance.part as usize;
            if let Some(part) = self.parts.get_mut(slot) {
                out.append_placed(part, |p| instance.place(p));
                if last.get(slot) == Some(&at) {
                    *part = Mesh::default();
                }
            }
        }
        out.left_out = self.left_out;
        out
    }

    /// Validates like [`Mesh::check`]: each part, the occurrences and both
    /// triangle limits.
    pub fn check(&self) -> Result<()> {
        if self.instances.is_empty() || self.parts.is_empty() {
            bail!("The file contains no geometry.");
        }
        for part in &self.parts {
            part.check()?;
        }
        if self.instances.iter().any(|i| {
            self.part(i).is_none()
                || !i
                    .rotation
                    .iter()
                    .flatten()
                    .chain(&i.translation)
                    .all(|v| v.is_finite())
        }) {
            bail!("Internal error: invalid placement.");
        }
        let distinct: usize = self.parts.iter().map(Mesh::triangle_count).sum();
        if distinct > MAX_TRIANGLES || self.drawn_triangles() > MAX_DRAWN_TRIANGLES {
            bail!("The model has more triangles than the preview shows.");
        }
        Ok(())
    }

    /// The binary form read by `shared/js/viewer.js` (little endian):
    ///
    /// ```text
    /// 0   "TCMESH02"
    /// 8   u32 vertices (of the distinct parts)   12  u32 indices (of the distinct parts)
    /// 16  u32 bodies drawn
    /// 20  u32 flags (1 = colours, 16 = parts of the assembly left out)
    /// 24  f32 × 6 bounding box of all occurrences
    /// 48  u32 parts P, u32 occurrences N
    /// 56  P × (u32 first vertex, u32 vertices, u32 first index, u32 indices)
    ///     N × (u32 part, f32 × 9 rotation rows, f32 × 3 translation), grouped by part
    ///     f32 × 3·vertices, u32 × indices (counted from the part's first vertex),
    ///     u8 × 3·vertices (colours, padded to 4 bytes)
    ///     with flag 16: u32 placed parts, u32 left out as too large, u32 not converted,
    ///                   u32 drawn in the shape of another model state
    /// ```
    ///
    /// A new magic, not a flag: a viewer that knows only `TCMESH01` would
    /// draw every part once, at its own origin. The server sends this form
    /// only when asked (`?instances=1`).
    pub fn encode(&self) -> Vec<u8> {
        let vertices: usize = self.parts.iter().map(Mesh::vertex_count).sum();
        let indices: usize = self.parts.iter().map(|p| p.indices.len()).sum();
        let coloured = self.parts.iter().any(|p| !p.colors.is_empty());
        let mut out = Vec::with_capacity(
            56 + self.parts.len() * 16
                + self.instances.len() * 52
                + vertices * 15
                + indices * 4
                + 16,
        );
        out.extend_from_slice(MAGIC);
        let bodies: u32 = self
            .instances
            .iter()
            .filter_map(|i| self.part(i))
            .map(|p| p.parts.max(1))
            .sum();
        let flags = u32::from(coloured) | (u32::from(self.left_out.is_some()) << 4);
        for v in [vertices as u32, indices as u32, bodies.max(1), flags] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for v in self.bounds() {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for v in [self.parts.len() as u32, self.instances.len() as u32] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        let (mut first_vertex, mut first_index) = (0u32, 0u32);
        for part in &self.parts {
            let (v, i) = (part.vertex_count() as u32, part.indices.len() as u32);
            for n in [first_vertex, v, first_index, i] {
                out.extend_from_slice(&n.to_le_bytes());
            }
            first_vertex += v;
            first_index += i;
        }
        let mut grouped: Vec<&Instance> = self.instances.iter().collect();
        grouped.sort_by_key(|i| i.part);
        for instance in grouped {
            out.extend_from_slice(&instance.part.to_le_bytes());
            for v in instance
                .rotation
                .iter()
                .flatten()
                .chain(&instance.translation)
            {
                out.extend_from_slice(&(*v as f32).to_le_bytes());
            }
        }
        for v in self.parts.iter().flat_map(|p| &p.positions) {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for v in self.parts.iter().flat_map(|p| &p.indices) {
            out.extend_from_slice(&v.to_le_bytes());
        }
        if coloured {
            for part in &self.parts {
                if part.colors.is_empty() {
                    out.extend_from_slice(&NEUTRAL.repeat(part.vertex_count()));
                } else {
                    out.extend_from_slice(&part.colors);
                }
            }
        }
        while out.len() % 4 != 0 {
            out.push(0);
        }
        if let Some(left) = self.left_out {
            for v in [left.total, left.too_large, left.failed, left.other_state] {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
        out
    }

    /// Reads [`Instanced::encode`] output (thumbnails, tests). Every size is
    /// checked, so a damaged cache file is an error, not a panic. The bodies
    /// of each part are not kept in the file and read back as one.
    pub fn decode(data: &[u8]) -> Result<Instanced> {
        if data.len() < 56 || !Self::is(data) {
            bail!("not a TeamCraft assembly mesh");
        }
        let u = |at: usize| -> Result<usize> {
            Ok(u32_le(data, at).context("truncated mesh")? as usize)
        };
        let (vertices, indices, flags) = (u(8)?, u(12)?, u(20)?);
        let (part_count, instance_count) = (u(48)?, u(52)?);
        let colours = if flags & 1 == 1 { vertices * 3 } else { 0 };
        let table = 56;
        let placements = table + part_count * 16;
        let positions = placements + instance_count * 52;
        let index_values = positions + vertices * 12;
        let colour_values = index_values + indices * 4;
        let end = (colour_values + colours).div_ceil(4) * 4;
        if data.len() < end {
            bail!("truncated mesh");
        }
        let floats = |from: usize, to: usize| -> Result<Vec<f32>> {
            Ok(quads(range(data, from, to)?)
                .map(f32::from_le_bytes)
                .collect())
        };
        let mut parts = Vec::with_capacity(part_count);
        let (mut used_vertices, mut used_indices) = (0, 0);
        for k in 0..part_count {
            let at = table + k * 16;
            let (first_vertex, v, first_index, i) = (u(at)?, u(at + 4)?, u(at + 8)?, u(at + 12)?);
            // the parts follow one another, so that none is read twice
            if first_vertex != used_vertices || first_index != used_indices {
                bail!("damaged mesh: the parts overlap or leave gaps");
            }
            used_vertices += v;
            used_indices += i;
            if used_vertices > vertices || used_indices > indices {
                bail!("damaged mesh: a part lies outside the data");
            }
            let from = positions + first_vertex * 12;
            let index_from = index_values + first_index * 4;
            let colors = if colours == 0 {
                Vec::new()
            } else {
                let from = colour_values + first_vertex * 3;
                range(data, from, from + v * 3)?.to_vec()
            };
            parts.push(Mesh {
                positions: floats(from, from + v * 12)?,
                indices: quads(range(data, index_from, index_from + i * 4)?)
                    .map(u32::from_le_bytes)
                    .collect(),
                colors,
                parts: 1,
                ..Mesh::default()
            });
        }
        let mut instances = Vec::with_capacity(instance_count);
        for k in 0..instance_count {
            let at = placements + k * 52;
            let part = u(at)?;
            if part >= part_count {
                bail!("damaged mesh: unknown part");
            }
            let m = floats(at + 4, at + 52)?;
            let [a, b, c, d, e, f, g, h, i, x, y, z] =
                <[f32; 12]>::try_from(m).ok().context("truncated mesh")?;
            let row = |a: f32, b: f32, c: f32| [f64::from(a), f64::from(b), f64::from(c)];
            instances.push(Instance {
                part: part as u32,
                rotation: [row(a, b, c), row(d, e, f), row(g, h, i)],
                translation: row(x, y, z),
            });
        }
        let left_out = if flags & 16 == 16 {
            Some(LeftOut {
                total: u(end)? as u32,
                too_large: u(end + 4)? as u32,
                failed: u(end + 8)? as u32,
                other_state: u(end + 12)? as u32,
            })
        } else {
            None
        };
        Ok(Instanced {
            parts,
            instances,
            left_out,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn triangle(colors: Vec<u8>) -> Mesh {
        Mesh {
            positions: vec![0., 0., 0., 1., 0., 0., 0., 1., 0.],
            indices: vec![0, 1, 2],
            colors,
            parts: 1,
            ..Mesh::default()
        }
    }

    fn at(part: u32, x: f64) -> Instance {
        Instance {
            part,
            // a quarter turn about z
            rotation: [[0., 1., 0.], [-1., 0., 0.], [0., 0., 1.]],
            translation: [x, 0., 0.],
        }
    }

    fn scene() -> Instanced {
        Instanced {
            parts: vec![triangle(Vec::new()), triangle(vec![9; 9])],
            instances: vec![at(0, 0.), at(1, 5.), at(0, 10.)],
            left_out: None,
        }
    }

    #[test]
    fn written_out_the_instances_are_the_geometry_of_one_mesh() {
        let scene = scene();
        let mut expected = Mesh::default();
        for i in &scene.instances {
            expected.append_placed(&scene.parts[i.part as usize], |p| i.place(p));
        }
        assert_eq!(scene.bounds(), expected.bounds());
        assert_eq!(scene.drawn_triangles(), expected.triangle_count());
        assert_eq!(scene.flatten(), expected);
    }

    #[test]
    fn encode_round_trip() {
        let mut scene = scene();
        scene.left_out = Some(LeftOut {
            total: 4,
            too_large: 0,
            failed: 1,
            other_state: 0,
        });
        scene.check().unwrap();
        let bytes = scene.encode();
        assert_eq!(bytes.len() % 4, 0);
        assert!(Instanced::is(&bytes) && Mesh::decode(&bytes).is_err());
        let back = Instanced::decode(&bytes).unwrap();
        // grouped by part; the uncoloured part got the neutral colour
        assert_eq!(back.instances, [at(0, 0.), at(0, 10.), at(1, 5.)]);
        assert_eq!(back.parts[0].colors, NEUTRAL.repeat(3));
        assert_eq!(back.parts[1], scene.parts[1]);
        assert_eq!(back.left_out, scene.left_out);
        for cut in [40, bytes.len() - 4] {
            assert!(Instanced::decode(&bytes[..cut]).is_err(), "cut at {cut}");
        }
    }

    #[test]
    fn mirrored_placements_are_recognised() {
        assert!(!at(0, 0.).mirrored());
        let mut mirrored = at(0, 0.);
        mirrored.rotation[2] = [0., 0., -1.];
        assert!(mirrored.mirrored());
    }
}
