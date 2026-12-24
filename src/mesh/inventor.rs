//! Autodesk Inventor parts: the display tessellation Inventor stores in the
//! segment `PmGraphicsSegment` (see `crate::invpart` and
//! `docs/src/research/inventor-display-preview.md`).
//!
//! One section of class `D79AD3F3` per B-rep face (the simpler `A79EACD2`
//! in a few files) holds, after a 26-byte header with the owning face's key
//! at offset 18:
//!
//! ```text
//! array of points   f32 xyz, centimetres, part coordinates
//! array of u32      triangle list, counter-clockwise around the outside
//! array of vectors  unit surface normal per vertex (may be empty)
//! array of 2D points, …  (uv, edge flags: not needed)
//! ```
//!
//! The faces come in body groups, each opened by a record of class
//! `B32BF6A6` whose flag is 1 for solid bodies and 0 for surface bodies and
//! construction copies. The preview takes the solid bodies (or every face
//! of a part without one). Neighbouring faces share their boundary
//! vertices bit for bit, so the vertices are welded on their exact values,
//! and the mesh is refined along the stored normals with PN triangles, only
//! where its edges are curved (flat faces stay whole, [`super::pn::refine_adaptive`]).

use std::collections::HashMap;
use std::io::Cursor;

use anyhow::{anyhow, bail, Result};

use super::{Mesh, MAX_TRIANGLES};
use crate::invpart::{self, Segment, POINT3F, VECTOR3F};

mod appearance;
pub(crate) mod exact;

/// A part file opened as a compound file.
type Ole<'a> = cfb::CompoundFile<Cursor<&'a [u8]>>;

/// The segment with the display tessellation of a part.
pub(crate) const PART_GRAPHICS: &str = "PmGraphicsSegment";
/// Largest graphics segment inflated (the biggest seen: about 8 MiB).
const MAX_SEGMENT: u64 = 256 * 1024 * 1024;
/// Inventor lengths are centimetres.
const TO_MM: f64 = 10.0;
/// Face mesh (one per B-rep face).
const FACE_MESH: u32 = 0xD79A_D3F3;
/// Simple triangle set: work planes, second triangulations, and the face
/// meshes of some files.
const TRIANGLES: u32 = 0xA79E_ACD2;
/// B-rep face nodes that own face meshes.
const FACE_NODES: [u32; 2] = [0x37DB_9D1E, 0x03E3_D90B];
/// A list of references to other sections (1-based).
const REFERENCES: u32 = 0x48EB_8607;
/// The colour a face has of its own: 94 bytes, the diffuse colour (red,
/// green, blue, opacity, each an `f32` from 0 to 1) at [`DIFFUSE_AT`].
const FACE_COLOUR: u32 = 0xAF48_560F;
/// The colour a body is drawn with, directly behind its [`BODY_KIND`]: 89
/// bytes, the diffuse colour at [`DIFFUSE_AT`] as in [`FACE_COLOUR`].
const BODY_COLOUR: u32 = 0x48EB_8608;
const DIFFUSE_AT: usize = 36;
/// Opens a body group: `u32 version, u8 solid`.
const BODY_KIND: u32 = 0xB32B_F6A6;
/// Offset of the owner key in a mesh header.
const OWNER_AT: usize = 0x12;
/// Size of a mesh header.
const HEADER: usize = 0x1A;

type P = [f64; 3];

/// One face mesh: positions (cm, exact `f32`), triangles, normals.
#[derive(Clone, Debug, Default)]
struct Face {
    points: Vec<[f32; 3]>,
    triangles: Vec<[u32; 3]>,
    normals: Vec<P>,
    solid: bool,
    /// Red, green, blue, opacity of a face with a colour of its own.
    colour: Option<[u8; 4]>,
    /// The colour the display mesh gives the face's body.
    body: Option<[u8; 4]>,
}

/// The preview mesh of an Inventor part (bytes of the whole file).
pub(crate) fn read_part(data: &[u8]) -> Result<Mesh> {
    read_document(data, "")
}

/// The preview mesh of one document of an Inventor part: `""` the file itself,
/// else the storage of a model state (`/MemberDocs/<key>`,
/// `invstates::part_states`).
pub(crate) fn read_document(data: &[u8], document: &str) -> Result<Mesh> {
    let mut ole = open(data)?;
    let faces = shown_faces(&mut ole, document)?;
    let (mut mesh, counts) = build(&faces)?;
    let look = appearance::look(&mut ole, document);
    if let Some(part) = look.part {
        mesh.set_look(part);
    }
    mesh.set_face_sizes(counts.iter().copied());
    // a face's own colour before its body's, that before the part's
    // a body colour is looked up once, however many faces have it
    let mut known = HashMap::new();
    let colours = faces.iter().map(|f| {
        f.colour.or_else(|| {
            let body = f.body?;
            *known.entry(body).or_insert_with(|| look.body(body))
        })
    });
    mesh.set_paint(counts.into_iter().zip(colours));
    Ok(mesh)
}

fn open(data: &[u8]) -> Result<Ole<'_>> {
    cfb::CompoundFile::open(Cursor::new(data))
        .map_err(|_| anyhow!("This is no Inventor file (no OLE compound file)."))
}

/// The face meshes the preview of a document shows, in the order of its
/// triangles: those of the solid bodies, or all of a part without one.
fn shown_faces(ole: &mut Ole<'_>, document: &str) -> Result<Vec<Face>> {
    let found = invpart::segment_in(ole, document, PART_GRAPHICS, MAX_SEGMENT)?;
    let segment = found.ok_or_else(|| {
        anyhow!("This Inventor file stores no display tessellation – the preview image is shown instead.")
    })?;
    let mut faces = faces(&segment)?;
    if faces.iter().any(|f| f.solid) {
        faces.retain(|f| f.solid);
    }
    if faces.iter().all(|f| f.triangles.is_empty()) {
        bail!("The Inventor part has no body (only sketches or work features).");
    }
    Ok(faces)
}

/// A mesh section: (section index, class, in a solid body, the body's colour,
/// payload).
type Candidate<'a> = (usize, u32, bool, Option<[u8; 4]>, &'a [u8]);

/// The face meshes of a graphics segment, in file order.
fn faces(segment: &Segment) -> Result<Vec<Face>> {
    let mut meshes: HashMap<u32, Vec<Candidate>> = HashMap::new();
    let mut face_keys = std::collections::HashSet::new();
    let mut solid = true;
    let mut body = None;
    let sections = segment.sections().collect::<std::io::Result<Vec<_>>>()?;
    // per owner key the colour of its face; `None` when two say different ones
    let mut colours: HashMap<u32, Option<[u8; 4]>> = HashMap::new();
    let mut before: Option<&invpart::Section> = None;
    for s in &sections {
        let previous = before.replace(s);
        let list = previous.filter(|b| b.class == REFERENCES);
        match s.class {
            BODY_KIND => {
                solid = s.payload.get(4).is_some_and(|&b| b != 0);
                body = None;
            }
            BODY_COLOUR if previous.is_some_and(|p| p.class == BODY_KIND) => {
                // surface bodies and construction copies carry a grey of
                // their own there
                body = (solid && s.payload.len() == 89)
                    .then(|| diffuse(s.payload))
                    .flatten();
            }
            c if FACE_NODES.contains(&c) => {
                if let Some(key) = invpart::u32_at(s.payload, 0) {
                    face_keys.insert(key);
                    let found = list.and_then(|l| face_colour(segment, &sections, l.payload));
                    if let Some(colour) = found {
                        let known = colours.entry(key).or_insert(Some(colour));
                        *known = known.filter(|&k| k == colour);
                    }
                }
            }
            FACE_MESH | TRIANGLES => {
                if let Some(owner) = invpart::u32_at(s.payload, OWNER_AT) {
                    meshes
                        .entry(owner)
                        .or_default()
                        .push((s.index, s.class, solid, body, s.payload));
                }
            }
            _ => {}
        }
    }
    // per owner: its face mesh, else a simple triangle set owned by a face
    // node (other triangle sets are work planes and labels)
    let mut chosen = Vec::new();
    for (owner, list) in &meshes {
        let pick = list
            .iter()
            .find(|m| m.1 == FACE_MESH)
            .or_else(|| face_keys.contains(owner).then(|| list.first()).flatten());
        if let Some(&(index, _, solid, body, payload)) = pick {
            let colour = colours.get(owner).copied().flatten();
            chosen.push((index, solid, payload, colour, body));
        }
    }
    chosen.sort_by_key(|c| c.0);
    let mut out = Vec::with_capacity(chosen.len());
    let mut triangles = 0usize;
    for (_, solid, payload, colour, body) in chosen {
        let mut face = face(segment, payload, solid).ok_or_else(|| {
            anyhow!("The Inventor part is damaged (a face mesh does not check out).")
        })?;
        face.colour = colour;
        face.body = body;
        triangles += face.triangles.len();
        if triangles > MAX_TRIANGLES {
            bail!(
                "The model has more than {MAX_TRIANGLES} triangles – more than the preview shows."
            );
        }
        out.push(face);
    }
    Ok(out)
}

/// The colour a face's list of references (`list`) names; `None` without
/// one, or with several that differ.
fn face_colour(segment: &Segment, sections: &[invpart::Section], list: &[u8]) -> Option<[u8; 4]> {
    let references = invpart::Cursor::new(list, 0).array(segment)?;
    let mut found = None;
    for r in references.bytes.chunks_exact(4) {
        let number = invpart::u32_at(r, 0)? & 0x7FFF_FFFF;
        let target = sections.get(usize::try_from(number).ok()?.checked_sub(1)?)?;
        if target.class != FACE_COLOUR || target.payload.len() != 94 {
            continue;
        }
        let colour = diffuse(target.payload)?;
        if found.is_some_and(|f| f != colour) {
            return None;
        }
        found = Some(colour);
    }
    found
}

/// The diffuse colour of a colour section; `None` when it is none that shows.
fn diffuse(payload: &[u8]) -> Option<[u8; 4]> {
    let mut colour = [0u8; 4];
    for (k, out) in colour.iter_mut().enumerate() {
        let bytes = payload.get(DIFFUSE_AT + 4 * k..DIFFUSE_AT + 4 * k + 4)?;
        let v = f32::from_le_bytes(bytes.try_into().ok()?);
        if !(0.0..=1.0).contains(&v) {
            return None;
        }
        *out = (v * 255.0).round() as u8;
    }
    (colour[3] > 0).then_some(colour)
}

/// The arrays of one face mesh (`None` when they do not check out).
fn face(segment: &Segment, payload: &[u8], solid: bool) -> Option<Face> {
    let mut c = invpart::Cursor::new(payload, HEADER);
    let positions = c.array(segment)?;
    let indices = c.array(segment)?;
    let normals = c.array(segment)?;
    if positions.count == 0 {
        return Some(Face::default());
    }
    if segment.element_class(positions.elem)? != POINT3F
        || !invpart::is_u32(indices.elem)
        || indices.count % 3 != 0
        || (normals.count != 0
            && (segment.element_class(normals.elem)? != VECTOR3F
                || normals.count != positions.count))
    {
        return None;
    }
    let f32s = |b: &[u8]| -> Option<Vec<[f32; 3]>> {
        b.chunks_exact(12)
            .map(|v| {
                let f = |k: usize| -> Option<f32> {
                    let x = f32::from_le_bytes(v.get(k..k + 4)?.try_into().ok()?);
                    x.is_finite().then_some(x)
                };
                Some([f(0)?, f(4)?, f(8)?])
            })
            .collect()
    };
    let points = f32s(positions.bytes)?;
    let normals: Vec<P> = f32s(normals.bytes)?
        .into_iter()
        .map(|n| unit(n.map(f64::from)))
        .collect();
    let n = u32::try_from(points.len()).ok()?;
    let triangles = indices
        .bytes
        .chunks_exact(12)
        .map(|t| {
            let i = |k: usize| invpart::u32_at(t, k).filter(|&v| v < n);
            Some([i(0)?, i(4)?, i(8)?])
        })
        .collect::<Option<Vec<[u32; 3]>>>()?;
    Some(Face {
        points,
        triangles,
        normals,
        solid,
        colour: None,
        body: None,
    })
}

/// Welds the faces on their exact coordinates and refines them along the
/// normals. Also returns how many triangles of the mesh each face has: they
/// follow each other in the order of the faces.
fn build(faces: &[Face]) -> Result<(Mesh, Vec<usize>)> {
    let mut points: Vec<P> = Vec::new();
    let mut welded: HashMap<[u32; 3], u32> = HashMap::new();
    let mut normals: Vec<P> = Vec::new();
    let mut triangles: Vec<[u32; 3]> = Vec::new();
    let mut normal_triangles: Vec<[u32; 3]> = Vec::new();
    let mut counts = Vec::with_capacity(faces.len());
    for face in faces {
        let before = triangles.len();
        let mut index = Vec::with_capacity(face.points.len());
        for p in &face.points {
            // -0.0 and 0.0 are the same vertex
            let key = p.map(|c| (c + 0.0).to_bits());
            let next = u32::try_from(points.len()).map_err(|_| anyhow!("too many vertices"))?;
            index.push(*welded.entry(key).or_insert_with(|| {
                points.push(p.map(f64::from));
                next
            }));
        }
        for t in &face.triangles {
            let w = t.map(|k| index.get(k as usize).copied().unwrap_or(u32::MAX));
            if w[0] == w[1] || w[1] == w[2] || w[0] == w[2] || w.contains(&u32::MAX) {
                continue;
            }
            let n = if face.normals.is_empty() {
                // no stored normals: the flat normal of the triangle
                let g = flat(&points, w);
                let base = u32::try_from(normals.len()).map_err(|_| anyhow!("too many normals"))?;
                normals.extend([g; 3]);
                [base, base + 1, base + 2]
            } else {
                let base = normals.len();
                t.map(|k| u32::try_from(base + k as usize).unwrap_or(u32::MAX))
            };
            triangles.push(w);
            normal_triangles.push(n);
        }
        if !face.normals.is_empty() {
            normals.extend(&face.normals);
        }
        counts.push(triangles.len() - before);
    }
    // flat faces and straight edges stay uncut: an assembly of these parts has
    // to be sent and drawn (the points are centimetres here)
    let level = super::pn::refine_level(triangles.len());
    let (points, triangles, made) =
        super::pn::refine_adaptive(&points, &triangles, &normals, &normal_triangles, level);
    let mut made = made.into_iter();
    for n in &mut counts {
        *n = made.by_ref().take(*n).sum();
    }
    if triangles.len() > MAX_TRIANGLES {
        bail!("The model has more than {MAX_TRIANGLES} triangles – more than the preview shows.");
    }
    let mut mesh = Mesh {
        parts: 1,
        ..Mesh::default()
    };
    for p in &points {
        mesh.vertex([p[0] * TO_MM, p[1] * TO_MM, p[2] * TO_MM]);
    }
    mesh.indices.extend(triangles.iter().flatten());
    Ok((mesh, counts))
}

fn unit(n: P) -> P {
    let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if l > 1e-12 {
        n.map(|c| c / l)
    } else {
        [0.0; 3]
    }
}

/// The unit normal of a triangle (zero when degenerate).
fn flat(points: &[P], t: [u32; 3]) -> P {
    let p = |i: u32| points.get(i as usize).copied().unwrap_or_default();
    let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
    let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    unit([
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ])
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::invpart::tests::{array, file};

    const CLASSES: [u32; 7] = [
        POINT3F,
        VECTOR3F,
        FACE_MESH,
        TRIANGLES,
        BODY_KIND,
        0x37DB_9D1E,
        0x591E_9565,
    ];

    #[test]
    fn real_parts_have_the_colour_of_their_appearance() {
        for data in [
            &include_bytes!(
                "../../tests/fixtures/cad/nist/ctc-01/inventor-2021/INV_nist_ctc_01_asme1_2021.ipt"
            )[..],
            &include_bytes!(
                "../../tests/fixtures/cad/nist/ftc-11/inventor-2021/INV_nist_ftc_11_asme1_2021.ipt"
            )[..],
        ] {
            // the appearance "Default"
            assert_eq!(read_part(data).unwrap().look, Some([191, 191, 191, 255]));
        }
    }

    fn floats(v: &[[f32; 3]]) -> Vec<u8> {
        v.iter().flatten().flat_map(|c| c.to_le_bytes()).collect()
    }

    /// A face mesh section of class index `class` owned by `owner`.
    fn mesh(
        class: u8,
        owner: u32,
        pts: &[[f32; 3]],
        tris: &[[u32; 3]],
        normal: Option<[f32; 3]>,
    ) -> (u8, Vec<u8>) {
        let mut p = vec![0u8; HEADER];
        p[OWNER_AT..OWNER_AT + 4].copy_from_slice(&owner.to_le_bytes());
        p.extend(array(0x100, pts.len(), &floats(pts)));
        let idx: Vec<u8> = tris
            .iter()
            .flatten()
            .flat_map(|i| i.to_le_bytes())
            .collect();
        p.extend(array(invpart::ELEM_U32, 3 * tris.len(), &idx));
        match normal {
            Some(n) => p.extend(array(0x101, pts.len(), &floats(&vec![n; pts.len()]))),
            None => p.extend(array(0, 0, &[])),
        }
        p.extend(array(0, 0, &[]));
        (class, p)
    }

    fn body(solid: bool) -> (u8, Vec<u8>) {
        (4, vec![1, 0, 0, 0, u8::from(solid)])
    }

    fn node(key: u32) -> (u8, Vec<u8>) {
        (5, key.to_le_bytes().to_vec())
    }

    /// A colour node: ambient and diffuse colour at 20 and 36.
    fn colour(rgba: [f32; 4]) -> (u8, Vec<u8>) {
        let mut p = vec![0u8; 94];
        for (k, v) in rgba.iter().enumerate() {
            p[DIFFUSE_AT + 4 * k..DIFFUSE_AT + 4 * k + 4].copy_from_slice(&v.to_le_bytes());
        }
        (8, p)
    }

    #[test]
    fn faces_with_a_colour_of_their_own() {
        let classes = [&CLASSES[..], &[REFERENCES, FACE_COLOUR]].concat();
        let mut sections = cube();
        // a list in front of the node of the second face names the colour,
        // which is the last section
        let second = 1 + 2;
        let number = sections.len() as u32 + 2;
        sections.insert(
            second,
            (7, array(invpart::ELEM_KEYS, 1, &number.to_le_bytes())),
        );
        sections.push(colour([1.0, 0.0, 0.0, 1.0]));
        let data = file(&[(PART_GRAPHICS, &classes, sections.clone())], &[]);
        let mesh = read_part(&data).unwrap();
        assert_eq!(mesh.look, None);
        assert_eq!(
            mesh.paint,
            [crate::mesh::Paint {
                first: 2,
                triangles: 2,
                color: [255, 0, 0, 255],
            }]
        );
        // a reference that leads nowhere or elsewhere gives no colour
        for wrong in [0u32, 1, number + 1, u32::MAX] {
            sections[second] = (7, array(invpart::ELEM_KEYS, 1, &wrong.to_le_bytes()));
            let data = file(&[(PART_GRAPHICS, &classes, sections.clone())], &[]);
            assert_eq!(read_part(&data).unwrap().paint, [], "{wrong}");
        }
    }

    /// Built after the layout seen in real parts: none in the repository has a
    /// body with a colour of its own.
    #[test]
    fn a_body_colour_lies_between_the_faces_and_the_part() {
        let classes = [&CLASSES[..], &[REFERENCES, FACE_COLOUR, BODY_COLOUR]].concat();
        let mut sections = cube();
        let mut body_colour = vec![0u8; 89];
        for (k, v) in [0.0f32, 1.0, 0.0, 1.0].iter().enumerate() {
            body_colour[DIFFUSE_AT + 4 * k..DIFFUSE_AT + 4 * k + 4]
                .copy_from_slice(&v.to_le_bytes());
        }
        // directly behind the body, the first section
        sections.insert(1, (9, body_colour));
        let second = 2 + 2;
        let number = sections.len() as u32 + 2;
        sections.insert(
            second,
            (7, array(invpart::ELEM_KEYS, 1, &number.to_le_bytes())),
        );
        sections.push(colour([1.0, 0.0, 0.0, 1.0]));
        let faces = faces_of(&file(&[(PART_GRAPHICS, &classes, sections)], &[]));
        assert!(faces.iter().all(|f| f.body == Some([0, 255, 0, 255])));
        let own: Vec<_> = faces.iter().filter_map(|f| f.colour).collect();
        assert_eq!(own, [[255, 0, 0, 255]]);
    }

    #[test]
    fn only_solid_bodies_have_a_colour_and_each_its_own() {
        let classes = [&CLASSES[..], &[REFERENCES, FACE_COLOUR, BODY_COLOUR]].concat();
        let colour = |rgb: [f32; 3]| {
            let mut p = vec![0u8; 89];
            for (k, v) in rgb.iter().chain(&[1.0]).enumerate() {
                p[DIFFUSE_AT + 4 * k..DIFFUSE_AT + 4 * k + 4].copy_from_slice(&v.to_le_bytes());
            }
            (9, p)
        };
        let tri = [[0u32, 1, 2]];
        let pts = [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let bodies = |solid: [bool; 2]| {
            let sections = vec![
                body(solid[0]),
                colour([0.0, 1.0, 0.0]),
                node(1),
                mesh(2, 1, &pts, &tri, None),
                body(solid[1]),
                colour([0.0, 0.0, 1.0]),
                node(2),
                mesh(2, 2, &pts, &tri, None),
            ];
            let faces = faces_of(&file(&[(PART_GRAPHICS, &classes, sections)], &[]));
            faces.iter().map(|f| f.body).collect::<Vec<_>>()
        };
        let (green, blue) = (Some([0, 255, 0, 255]), Some([0, 0, 255, 255]));
        assert_eq!(bodies([true, true]), [green, blue]);
        // a part of surfaces only
        assert_eq!(bodies([false, false]), [None, None]);
    }

    fn faces_of(data: &[u8]) -> Vec<Face> {
        let mut ole = open(data).unwrap();
        shown_faces(&mut ole, "").unwrap()
    }

    /// A unit cube (cm) as six faces of two triangles each.
    fn cube() -> Vec<(u8, Vec<u8>)> {
        let c = |x: f32, y: f32, z: f32| [x, y, z];
        let quads: [([[f32; 3]; 4], [f32; 3]); 6] = [
            (
                [c(0., 0., 0.), c(0., 1., 0.), c(1., 1., 0.), c(1., 0., 0.)],
                [0., 0., -1.],
            ),
            (
                [c(0., 0., 1.), c(1., 0., 1.), c(1., 1., 1.), c(0., 1., 1.)],
                [0., 0., 1.],
            ),
            (
                [c(0., 0., 0.), c(1., 0., 0.), c(1., 0., 1.), c(0., 0., 1.)],
                [0., -1., 0.],
            ),
            (
                [c(0., 1., 0.), c(0., 1., 1.), c(1., 1., 1.), c(1., 1., 0.)],
                [0., 1., 0.],
            ),
            (
                [c(0., 0., 0.), c(0., 0., 1.), c(0., 1., 1.), c(0., 1., 0.)],
                [-1., 0., 0.],
            ),
            (
                [c(1., 0., 0.), c(1., 1., 0.), c(1., 1., 1.), c(1., 0., 1.)],
                [1., 0., 0.],
            ),
        ];
        let mut out = vec![body(true)];
        for (k, (q, n)) in quads.iter().enumerate() {
            let key = 0x8000_0100 + k as u32;
            out.push(node(key));
            out.push(mesh(2, key, q, &[[0, 1, 2], [0, 2, 3]], Some(*n)));
        }
        out
    }

    fn part(sections: Vec<(u8, Vec<u8>)>) -> Vec<u8> {
        file(&[(PART_GRAPHICS, &CLASSES, sections)], &[])
    }

    /// `data` with a member document holding the streams of `of`.
    pub(super) fn with_member(data: Vec<u8>, of: &[u8]) -> Vec<u8> {
        with_member_named(data, "x1", of)
    }

    /// [`with_member`] under the key `key`.
    pub(crate) fn with_member_named(data: Vec<u8>, key: &str, of: &[u8]) -> Vec<u8> {
        use std::io::{Read, Write};
        let mut source = cfb::CompoundFile::open(Cursor::new(of.to_vec())).unwrap();
        let streams: Vec<std::path::PathBuf> = source
            .walk_storage("/RSeStorage")
            .unwrap()
            .filter(|e| e.is_stream())
            .map(|e| e.path().to_path_buf())
            .collect();
        let mut out = cfb::CompoundFile::open(Cursor::new(data)).unwrap();
        out.create_storage_all(format!("/MemberDocs/{key}/RSeStorage"))
            .unwrap();
        for path in streams {
            let mut bytes = Vec::new();
            source
                .open_stream(&path)
                .unwrap()
                .read_to_end(&mut bytes)
                .unwrap();
            let to = format!("/MemberDocs/{key}{}", path.to_str().unwrap());
            out.create_storage_all(std::path::Path::new(&to).parent().unwrap())
                .unwrap();
            out.create_stream(to).unwrap().write_all(&bytes).unwrap();
        }
        out.flush().unwrap();
        out.into_inner().into_inner()
    }

    #[test]
    fn a_member_document_is_found_and_read() {
        let path =
            std::env::temp_dir().join(format!("tc-member-{}.ipt", uuid::Uuid::new_v4().simple()));
        let members = |data: &[u8]| {
            std::fs::write(&path, data).unwrap();
            // without a record of the saved state, `[Primary]` is unsure
            crate::invstates::part_states(&path).unwrap().primary_unsure
        };
        let solid = part(cube());
        let member = with_member(part(vec![body(false)]), &solid);
        assert!(!members(&solid), "no member");
        assert!(members(&member));
        assert!(!members(b"not a compound file"));
        assert!(read_document(&member, "/MemberDocs/x1").is_ok());
        assert!(read_document(&member, "/MemberDocs/none").is_err());
        std::fs::remove_file(&path).ok();
        assert!(crate::invstates::part_states(&path).is_err());
    }

    fn edges_used_twice(mesh: &Mesh) -> bool {
        let mut count: HashMap<(u32, u32), i32> = HashMap::new();
        for t in mesh.indices.chunks(3) {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                *count.entry((a.min(b), a.max(b))).or_default() += 1;
            }
        }
        count.values().all(|&c| c == 2)
    }

    #[test]
    fn a_cube_becomes_a_closed_mesh_in_millimetres() {
        let mesh = read_part(&part(cube())).unwrap();
        mesh.check().unwrap();
        // the faces store their corners separately: closed only when welded
        assert!(edges_used_twice(&mesh), "shared corners are welded");
        assert!(mesh.indices.len() >= 36, "refined, never coarser");
        let max = mesh.positions.iter().copied().fold(f32::MIN, f32::max);
        let min = mesh.positions.iter().copied().fold(f32::MAX, f32::min);
        assert!(
            (max - 10.0).abs() < 1e-6 && min.abs() < 1e-6,
            "cm to mm: {min}..{max}"
        );
    }

    #[test]
    fn surface_bodies_and_work_planes_are_left_out_when_there_is_a_solid() {
        let mut sections = vec![
            // a work plane before the bodies: a triangle set owned by no face
            mesh(
                3,
                0x8000_0001,
                &[[5., 5., 5.], [6., 5., 5.], [5., 6., 5.]],
                &[[0, 1, 2]],
                None,
            ),
        ];
        sections.extend(cube());
        // a surface body far away
        sections.push(body(false));
        sections.push(node(0x8000_0200));
        sections.push(mesh(
            2,
            0x8000_0200,
            &[[9., 9., 9.], [10., 9., 9.], [9., 10., 9.]],
            &[[0, 1, 2]],
            Some([0., 0., 1.]),
        ));
        let mesh = read_part(&part(sections)).unwrap();
        let max = mesh.positions.iter().copied().fold(f32::MIN, f32::max);
        assert!((max - 10.0).abs() < 1e-6, "only the cube: {max}");
    }

    #[test]
    fn a_surface_only_part_shows_its_surfaces() {
        let sections = vec![
            body(false),
            node(0x8000_0300),
            // a simple triangle set owned by a face node, without normals
            mesh(
                3,
                0x8000_0300,
                &[[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
                &[[0, 1, 2]],
                None,
            ),
        ];
        let mesh = read_part(&part(sections)).unwrap();
        mesh.check().unwrap();
        assert!(!mesh.indices.is_empty());
        // a flat triangle stays flat in z = 0, 10 mm wide
        assert!(mesh.positions.chunks(3).all(|p| p[2] == 0.0));
        let max = mesh.positions.iter().copied().fold(f32::MIN, f32::max);
        assert!((max - 10.0).abs() < 1e-6, "{max}");
    }

    #[test]
    fn parts_without_a_body_or_a_graphics_segment_are_refused() {
        assert!(read_part(&part(vec![body(true)])).is_err());
        assert!(read_part(&file(&[("PmAppSegment", &CLASSES, vec![])], &[])).is_err());
        assert!(read_part(b"ISO-10303-21;").is_err());
        assert!(read_part(&[]).is_err());
    }

    #[test]
    fn damaged_face_meshes_never_panic() {
        // indices beyond the vertices
        let bad = vec![
            body(true),
            mesh(2, 1, &[[0., 0., 0.]; 3], &[[0, 1, 7]], None),
        ];
        assert!(read_part(&part(bad)).is_err());
        // a NaN coordinate
        let nan = vec![
            body(true),
            mesh(
                2,
                1,
                &[[f32::NAN, 0., 0.], [1., 0., 0.], [0., 1., 0.]],
                &[[0, 1, 2]],
                None,
            ),
        ];
        assert!(read_part(&part(nan)).is_err());
        // every cut of a face payload
        let (_, payload) = mesh(
            2,
            1,
            &[[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
            &[[0, 1, 2]],
            Some([0., 0., 1.]),
        );
        for cut in 0..payload.len() {
            let _ = read_part(&part(vec![body(true), (2, payload[..cut].to_vec())]));
        }
    }

    /// A part whose segments are Zstandard (issue #271) gives the same
    /// preview as with zlib. The NIST parts repacked with Zstandard are
    /// compared segment by segment in `invpart` (fast: no mesh is built).
    #[test]
    fn zstandard_parts_give_the_same_preview_as_zlib_ones() {
        let zlib = part(cube());
        let zstd = crate::invpart::tests::as_zstd(&zlib, 0);
        let (a, b) = (read_part(&zlib).unwrap(), read_part(&zstd).unwrap());
        assert_eq!(a.positions, b.positions);
        assert_eq!(a.indices, b.indices);
        assert!(edges_used_twice(&b), "closed");
    }
}
