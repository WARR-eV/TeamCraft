//! An assembly with every part mesh once and a placement per occurrence:
//! [`Instanced`], and its `TCMESH02` wire format for the viewer.

use std::collections::{HashSet, VecDeque};
use std::io::{self, Read, Seek, SeekFrom};
use std::ops::Range;

use anyhow::{bail, Context, Result};
use sha2::{Digest, Sha256};

use super::*;

const MAGIC: &[u8; 8] = b"TCMESH02";
/// Flag: the last 8 bytes per part are its [`PartKey`].
const KEYED: u32 = 64;
/// What a part's mesh is: a hash of its points, triangles and colours. A
/// viewer that has the mesh of a key need not be sent it again
/// ([`Instanced::without_parts`]).
pub type PartKey = [u8; 8];

/// Reads a key as it is written in a request: 16 hex digits.
pub fn read_part_key(text: &str) -> Option<PartKey> {
    if text.len() != 16 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u64::from_str_radix(text, 16).ok().map(u64::to_be_bytes)
}

/// The key of a part's mesh.
pub fn part_key(part: &Mesh) -> PartKey {
    let mut hasher = Sha256::new();
    for n in [part.vertex_count(), part.indices.len(), part.colors.len()] {
        hasher.update((n as u64).to_le_bytes());
    }
    for v in &part.positions {
        hasher.update(v.to_le_bytes());
    }
    for v in &part.indices {
        hasher.update(v.to_le_bytes());
    }
    hasher.update(&part.colors);
    let digest = hasher.finalize();
    let mut key = PartKey::default();
    for (key, byte) in key.iter_mut().zip(digest) {
        *key = byte;
    }
    key
}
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
    /// 20  u32 flags (1 = colours, 16 = parts of the assembly left out,
    ///                32 = looks of the parts, 64 = keys of the parts,
    ///                128 = faces with their own colour, 256 = the faces)
    /// 24  f32 × 6 bounding box of all occurrences
    /// 48  u32 parts P, u32 occurrences N
    /// 56  P × (u32 first vertex, u32 vertices, u32 first index, u32 indices)
    ///     N × (u32 part, f32 × 9 rotation rows, f32 × 3 translation), grouped by part
    ///     f32 × 3·vertices, u32 × indices (counted from the part's first vertex),
    ///     u8 × 3·vertices (colours, padded to 4 bytes)
    ///     with flag 16: u32 placed parts, u32 left out as too large, u32 not converted,
    ///                   u32 drawn in the shape of another model state
    ///     with flag 32: P × (u8 red, green, blue, opacity); opacity 0 = the
    ///                   part has no look of its own
    ///     with flag 128: P × (u32 n, n × (u32 first triangle of the part,
    ///                   u32 triangles, u8 red, green, blue, opacity))
    ///     with flag 256: P × (u32 n, n × u32 triangles of each face), one after
    ///                   the other and together all of the part; n = 0: the
    ///                   faces of this part are not known
    ///     with flag 64, as the last bytes: P × 8 bytes, the key of each part
    /// ```
    ///
    /// A part with a look needs no colours: they are only written (for all
    /// parts) when another part has colours without a look.
    ///
    /// A new magic, not a flag: a viewer that knows only `TCMESH01` would
    /// draw every part once, at its own origin. The server sends this form
    /// only when asked (`?instances=1`).
    pub fn encode(&self) -> Vec<u8> {
        let vertices: usize = self.parts.iter().map(Mesh::vertex_count).sum();
        let indices: usize = self.parts.iter().map(|p| p.indices.len()).sum();
        // looks say the colour once per part; vertex colours are written only
        // for colours they cannot say
        let coloured = self
            .parts
            .iter()
            .any(|p| !p.colors.is_empty() && p.look.is_none());
        let looks = self.parts.iter().any(|p| p.look.is_some());
        let painted = self.parts.iter().any(|p| !p.paint.is_empty());
        let faced = self.parts.iter().any(|p| !p.face_sizes.is_empty());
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
        let flags = u32::from(coloured)
            | (u32::from(self.left_out.is_some()) << 4)
            | (u32::from(looks) << 5)
            | (u32::from(painted) << 7)
            | (u32::from(faced) << 8)
            | KEYED;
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
        if looks {
            for part in &self.parts {
                out.extend_from_slice(&part.look.unwrap_or_default());
            }
        }
        if painted {
            for part in &self.parts {
                write_paint(&mut out, &part.paint);
            }
        }
        if faced {
            for part in &self.parts {
                write_face_sizes(&mut out, &part.face_sizes);
            }
        }
        // last, so that they are found from the end whatever comes before
        for part in &self.parts {
            out.extend_from_slice(&part_key(part));
        }
        out
    }

    /// `source` ([`Instanced::encode`] output of `len` bytes) without the
    /// meshes of the parts in `have`: those keep their place in the part
    /// table, with 0 vertices and 0 indices. Only the header, the part table
    /// and the keys are read here; the rest is read from `source` while the
    /// answer is read, so that a request holds no mesh in memory. `None` when
    /// there is nothing to leave out or `source` is not a keyed assembly.
    pub fn without_parts<R: Read + Seek>(
        mut source: R,
        len: u64,
        have: &HashSet<PartKey>,
    ) -> Option<PartialMesh<R>> {
        let mut head = [0u8; 56];
        source.seek(SeekFrom::Start(0)).ok()?;
        source.read_exact(&mut head).ok()?;
        if !Self::is(&head) || u32_le(&head, 20).ok()? & KEYED == 0 {
            return None;
        }
        let u = |data: &[u8], at: usize| u32_le(data, at).ok().map(u64::from);
        let (vertices, indices, flags) = (u(&head, 8)?, u(&head, 12)?, u(&head, 20)?);
        let (part_count, instance_count) = (u(&head, 48)?, u(&head, 52)?);
        let colour_size = if flags & 1 == 1 { 3 } else { 0 };
        // 32-bit counts: none of these sums overflows 64 bits
        let placements = 56 + part_count * 16;
        let positions = placements + instance_count * 52;
        let index_values = positions + vertices * 12;
        let colour_values = index_values + indices * 4;
        let rest = (colour_values + vertices * colour_size).div_ceil(4) * 4;
        let keys = len.checked_sub(part_count * 8)?;
        if keys < rest {
            return None;
        }
        // both fit, the file is longer than they are
        let mut table = vec![0u8; usize::try_from(part_count * 16).ok()?];
        source.read_exact(&mut table).ok()?;
        let mut names = vec![0u8; usize::try_from(part_count * 8).ok()?];
        source.seek(SeekFrom::Start(keys)).ok()?;
        source.read_exact(&mut names).ok()?;
        // (first vertex, vertices, first index, indices, kept)
        let mut parts = Vec::with_capacity(table.len() / 16);
        for (entry, key) in table.chunks_exact(16).zip(names.chunks_exact(8)) {
            let key = PartKey::try_from(key).ok()?;
            let part = (u(entry, 0)?, u(entry, 4)?, u(entry, 8)?, u(entry, 12)?);
            if part.0 + part.1 > vertices || part.2 + part.3 > indices {
                return None;
            }
            parts.push((part, !have.contains(&key)));
        }
        if parts.iter().all(|(_, kept)| *kept) {
            return None;
        }
        let kept = || parts.iter().filter(|(_, kept)| *kept).map(|(p, _)| *p);
        let new_vertices: u64 = kept().map(|p| p.1).sum();
        let new_indices: u64 = kept().map(|p| p.3).sum();
        // parts that overlap would make the answer larger than the file
        if new_vertices > vertices || new_indices > indices {
            return None;
        }
        head[8..12].copy_from_slice(&(new_vertices as u32).to_le_bytes());
        head[12..16].copy_from_slice(&(new_indices as u32).to_le_bytes());
        let mut start = head.to_vec();
        let (mut first_vertex, mut first_index) = (0, 0);
        for ((_, v, _, i), kept) in &parts {
            let (v, i) = if *kept { (*v, *i) } else { (0, 0) };
            for n in [first_vertex, v, first_index, i] {
                start.extend_from_slice(&(n as u32).to_le_bytes());
            }
            first_vertex += v;
            first_index += i;
        }
        let mut pieces = VecDeque::from([Piece::Bytes(start)]);
        let mut range = |from: u64, to: u64| match pieces.back_mut() {
            Some(Piece::File(before)) if before.end == from => before.end = to,
            _ if from < to => pieces.push_back(Piece::File(from..to)),
            _ => {}
        };
        range(placements, positions);
        for (first, v, _, _) in kept() {
            range(positions + first * 12, positions + (first + v) * 12);
        }
        for (_, _, first, i) in kept() {
            range(index_values + first * 4, index_values + (first + i) * 4);
        }
        for (first, v, _, _) in kept() {
            let first = colour_values + first * colour_size;
            range(first, first + v * colour_size);
        }
        let padding = (4 - new_vertices * colour_size % 4) % 4;
        pieces.push_back(Piece::Bytes(vec![0; padding as usize]));
        pieces.push_back(Piece::File(rest..len));
        let len = pieces.iter().map(Piece::len).sum();
        Some(PartialMesh {
            source,
            pieces,
            len,
        })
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
        // what follows: the counts left out and, at the very end, the keys
        let tail = if flags & 16 == 16 { 16 } else { 0 }
            + if flags & 32 == 32 { part_count * 4 } else { 0 }
            + if flags & KEYED as usize != 0 {
                part_count * 8
            } else {
                0
            };
        if data.len() < end + tail {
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
        if flags & 32 == 32 {
            let from = end + if flags & 16 == 16 { 16 } else { 0 };
            let looks = range(data, from, from + part_count * 4)?;
            for (part, look) in parts.iter_mut().zip(looks.chunks_exact(4)) {
                let [r, g, b, opacity] = <[u8; 4]>::try_from(look).context("truncated mesh")?;
                if opacity > 0 {
                    part.set_look([r, g, b, opacity]);
                }
            }
        }
        let mut at = end
            + if flags & 16 == 16 { 16 } else { 0 }
            + if flags & 32 == 32 { part_count * 4 } else { 0 };
        if flags & 128 == 128 {
            for part in &mut parts {
                part.paint = read_paint(data, &mut at, part.indices.len() / 3)?;
            }
        }
        if flags & 256 == 256 {
            for part in &mut parts {
                part.face_sizes = read_face_sizes(data, &mut at, part.indices.len() / 3)?;
            }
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

/// A mesh file without some of its parts ([`Instanced::without_parts`]),
/// read piece by piece from the file.
pub struct PartialMesh<R> {
    source: R,
    pieces: VecDeque<Piece>,
    len: u64,
}

enum Piece {
    Bytes(Vec<u8>),
    File(Range<u64>),
}

impl Piece {
    fn len(&self) -> u64 {
        match self {
            Piece::Bytes(bytes) => bytes.len() as u64,
            Piece::File(range) => range.end - range.start,
        }
    }
}

impl<R> PartialMesh<R> {
    /// The bytes of the whole answer.
    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> u64 {
        self.len
    }
}

impl<R: Read + Seek> Read for PartialMesh<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        while let Some(piece) = self.pieces.front_mut() {
            if piece.len() == 0 {
                self.pieces.pop_front();
                continue;
            }
            let most = out
                .len()
                .min(usize::try_from(piece.len()).unwrap_or(usize::MAX));
            let Some(out) = out.get_mut(..most) else {
                return Ok(0);
            };
            return match piece {
                Piece::Bytes(bytes) => {
                    for (to, from) in out.iter_mut().zip(bytes.drain(..most)) {
                        *to = from;
                    }
                    Ok(most)
                }
                Piece::File(range) => {
                    self.source.seek(SeekFrom::Start(range.start))?;
                    let read = self.source.read(out)?;
                    if read == 0 && most > 0 {
                        return Err(io::ErrorKind::UnexpectedEof.into());
                    }
                    range.start += read as u64;
                    Ok(read)
                }
            };
        }
        Ok(0)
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
    fn looks_are_written_once_per_part() {
        let mut scene = scene();
        scene.parts[1] = triangle(Vec::new());
        let plain = scene.encode();
        scene.parts[1].set_look([1, 2, 3, 4]);
        let bytes = scene.encode();
        // no vertex colours, four bytes per part
        assert_eq!(bytes.len(), plain.len() + 8);
        // the table comes before the two keys
        let at = bytes.len() - 16 - 8;
        assert_eq!(bytes[at..at + 8], [0, 0, 0, 0, 1, 2, 3, 4]);
        let back = Instanced::decode(&bytes).unwrap();
        assert_eq!(back.parts, scene.parts);
        assert!(Instanced::decode(&bytes[..bytes.len() - 4]).is_err());
        // with vertex colours of another part and parts left out
        scene.parts[0] = triangle(vec![9; 9]);
        scene.left_out = Some(LeftOut {
            total: 4,
            too_large: 0,
            failed: 1,
            other_state: 0,
        });
        let back = Instanced::decode(&scene.encode()).unwrap();
        assert_eq!(back.parts, scene.parts);
        assert_eq!(back.left_out, scene.left_out);
        // face colours come with every answer, also for a part left out
        scene.parts[1].set_paint([(1, Some([9, 8, 7, 6]))]);
        let bytes = scene.encode();
        assert_eq!(Instanced::decode(&bytes).unwrap().parts, scene.parts);
        let have = scene.parts.iter().map(part_key).collect();
        let small = without(&bytes, &have).unwrap();
        // the counts left out, the looks, the face colours and the keys
        let tail = bytes.len() - (16 + 2 * 4 + (4 + 4 + 12) + 2 * 8);
        assert!(small.ends_with(&bytes[tail..]));
        // the faces too, behind the colours; the first part has none noted
        scene.parts[1].set_face_sizes([1]);
        let faced = scene.encode();
        assert_eq!(Instanced::decode(&faced).unwrap().parts, scene.parts);
        let keys = bytes.len() - 2 * 8;
        assert_eq!(faced[24..keys], bytes[24..keys]);
        let sizes = [0u32, 1, 1].map(u32::to_le_bytes).concat();
        assert_eq!(faced[keys..], [&sizes[..], &bytes[keys..]].concat());
        assert!(without(&faced, &have).unwrap().ends_with(&faced[keys..]));
        // written out they are gone
        assert!(scene.flatten().face_sizes.is_empty());
    }

    fn without(bytes: &[u8], have: &HashSet<PartKey>) -> Option<Vec<u8>> {
        let source = io::Cursor::new(bytes);
        let mut partial = Instanced::without_parts(source, bytes.len() as u64, have)?;
        let len = partial.len();
        let mut out = Vec::new();
        partial.read_to_end(&mut out).unwrap();
        assert_eq!(out.len() as u64, len);
        Some(out)
    }

    #[test]
    fn parts_the_viewer_has_are_left_out_and_nothing_else() {
        let mut scene = scene();
        scene.left_out = Some(LeftOut {
            total: 4,
            too_large: 0,
            failed: 1,
            other_state: 0,
        });
        let bytes = scene.encode();
        let keys: Vec<PartKey> = scene.parts.iter().map(part_key).collect();
        assert_ne!(keys[0], keys[1]);
        assert!(bytes.ends_with(&[keys[0], keys[1]].concat()));
        assert_eq!(without(&bytes, &HashSet::new()), None);
        assert_eq!(without(&bytes[..60], &HashSet::from([keys[0]])), None);

        let small = without(&bytes, &HashSet::from([keys[0]])).unwrap();
        // header: only the second part's 3 vertices and 3 indices
        assert_eq!(&small[8..16], &[3, 0, 0, 0, 3, 0, 0, 0]);
        // 36 bytes of points, 12 of indices and 9 of colours less (padded)
        assert_eq!(bytes.len() - small.len(), 56);
        // placements, the counts left out and the keys are the same
        let placements = 56 + 2 * 16..56 + 2 * 16 + 3 * 52;
        assert_eq!(small[placements.clone()], bytes[placements]);
        assert!(small.ends_with(&bytes[bytes.len() - 32..]));

        let none = without(&bytes, &keys.into_iter().collect()).unwrap();
        assert_eq!(&none[8..16], &[0; 8]);
        assert_eq!(none.len(), 56 + 2 * 16 + 3 * 52 + 16 + 16);
    }

    #[test]
    fn mirrored_placements_are_recognised() {
        assert!(!at(0, 0.).mirrored());
        let mut mirrored = at(0, 0.);
        mirrored.rotation[2] = [0., 0., -1.];
        assert!(mirrored.mirrored());
    }
}
