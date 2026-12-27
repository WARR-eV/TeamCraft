//! The colour of an Inventor part: that of its active appearance, read from
//! the part file (`autodesk-appearance`, unchanged third-party code, see
//! `vendor/README.md`). Runs with the mesh reader, in the preview process.
//!
//! Colours of single faces and of bodies come from the display mesh (`super`,
//! flag 128 of the mesh); [`Look::body`] says which body colours count. Not
//! looked at, so the preview can differ from Inventor's picture: appearances
//! given in an assembly or a design view, images (textures, decals).

use std::panic::{self, AssertUnwindSafe};
use std::path::PathBuf;

use autodesk_appearance::appearance::{self, Found, ROOT_NODE, SEGMENT, STYLE_NODE};
use autodesk_appearance::container::RawNode;
use autodesk_appearance::layouts::StyleLayout;

use super::{Ole, MAX_SEGMENT};
use crate::invpart;

/// Classes (`time_low`) of the two nodes the reader looks at.
const CLASSES: [(u32, &str); 2] = [(0x11FB_ECCD, ROOT_NODE), (0x6759_D86F, STYLE_NODE)];
/// Largest database header read, and the most storages looked at for it.
const MAX_STREAM: u64 = 8 * 1024 * 1024;
const MAX_DATABASES: usize = 16;
/// Most property streams of a storage looked at, and the largest one (the
/// biggest seen: 210 KiB).
const MAX_PROPERTY_STREAMS: usize = 16;
const MAX_PROPERTY_STREAM: u64 = 1024 * 1024;
/// Most bytes the reader may copy out of one property stream: it makes a copy
/// of every property's value, and many may point at the same long one.
const MAX_PROPERTY_COPIES: u64 = 64 * 1024 * 1024;

/// Colours that stand in for images laid over an appearance, by the image's
/// file name. The images are not in the part file (and are not ours to ship),
/// so these are approximations: measured on screen on a flat face in Inventor
/// and divided by 0.88, what the viewer's light makes of a face turned to the
/// camera. Another image leaves the part neutral.
const TEXTURES: [(&str, [u8; 3]); 3] = [
    // carbon fibre weave, mean over a large plate
    ("Carbon_03.png", [74, 74, 66]),
    // steel plate; measured on a face of a few square millimetres only
    ("Steelplt.png", [61, 65, 60]),
    (
        "Doors - Windows.Metal Doors - Frames.Steel.Galvanized.jpg",
        [132, 132, 132],
    ),
];

/// The colour that stands in for the image `name` (a name or a path).
fn texture_colour(name: &str) -> Option<[u8; 3]> {
    let file = name.rsplit(['\\', '/']).next()?;
    let known = TEXTURES
        .iter()
        .find(|(t, _)| t.eq_ignore_ascii_case(file))?;
    Some(known.1)
}

/// What the appearances of a part say about its colours.
#[derive(Default)]
pub(super) struct Look {
    /// Red, green, blue, opacity (1 to 255) of the part; `None` when it
    /// cannot be said for sure.
    pub part: Option<[u8; 4]>,
    /// `None`: no body colour can be trusted.
    bodies: Option<Bodies>,
}

struct Bodies {
    /// The colour of the part's appearance, as the file has it.
    part: [u8; 3],
    /// Every appearance of the file.
    styles: Vec<Style>,
}

struct Style {
    colour: [u8; 3],
    image: Option<String>,
    /// One Inventor gives a material, not one a user picked for a body.
    of_a_material: bool,
}

/// How the library key of Inventor's classic metal styles begins, which its
/// materials bring along (`1:Metal-Steel` of the steels).
const MATERIAL_KEY: &str = "1:Metal-";

/// Equal but for the rounding of a float to a byte.
fn near(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(&x, y)| x.abs_diff(y) <= 1)
}

impl Look {
    /// What to paint the faces of a body with, whose display mesh gives it
    /// `colour`; `None`: the colour of the part.
    ///
    /// The display mesh gives every body a colour, also one without an
    /// appearance of its own. Only a colour that is not the part's says
    /// something, and nothing when the part's appearance has an image: parts
    /// were seen whose display mesh then holds another colour altogether.
    pub fn body(&self, colour: [u8; 4]) -> Option<[u8; 4]> {
        let bodies = self.bodies.as_ref()?;
        let [r, g, b, opacity] = colour;
        let colour = [r, g, b];
        // see-through bodies are not understood well enough
        if opacity != 255 || near(colour, bodies.part) {
            return None;
        }
        let same: Vec<_> = bodies
            .styles
            .iter()
            .filter(|s| near(s.colour, colour))
            .collect();
        // parts were seen whose display mesh gives a body the colour of the
        // part's material, though the body has no appearance of its own
        if same.iter().any(|s| s.of_a_material) {
            return None;
        }
        // a colour that no appearance of the file has may mean anything
        if same.iter().any(|s| s.image.is_none()) {
            return Some([r, g, b, opacity]);
        }
        // else only appearances with an image have it, if any at all
        let mut stand_ins = same.iter().map(|s| texture_colour(s.image.as_deref()?));
        let first = stand_ins.next()??;
        let [r, g, b] = stand_ins.all(|s| s == Some(first)).then_some(first)?;
        Some([r, g, b, opacity])
    }
}

/// The colours of the document `document` (see [`invpart::segment_in`]). A
/// damaged file only loses them.
pub(super) fn look(ole: &mut Ole<'_>, document: &str) -> Look {
    panic::catch_unwind(AssertUnwindSafe(|| read(ole, document)))
        .ok()
        .flatten()
        .unwrap_or_default()
}

fn read(ole: &mut Ole<'_>, document: &str) -> Option<Look> {
    let year = year(ole, document).or_else(|| year(ole, ""))?;
    let segment = invpart::segment_in(ole, document, SEGMENT, MAX_SEGMENT).ok()??;
    // node properties: from Inventor 2015
    let nodes: Vec<RawNode> = segment
        .nodes(year >= 2015)?
        .into_iter()
        .zip(1..)
        .map(|((class, payload), number)| {
            let known = CLASSES.iter().find(|(c, _)| *c == class);
            let type_id = known.map_or("", |&(_, id)| id).to_string();
            // only the nodes looked at are copied
            let data = known.map_or_else(Vec::new, |_| payload.to_vec());
            RawNode {
                number,
                type_id,
                data,
            }
        })
        .collect();
    let mut streams = property_streams(ole, document);
    if streams.is_empty() {
        streams = property_streams(ole, "");
    }
    let active = appearance::active(&streams);
    let Found::Look(look) = appearance::read(Ok(Some(&nodes)), year, active.as_ref()) else {
        return None;
    };
    let bodies = look.texture.is_none().then(|| Bodies {
        part: look.color,
        styles: styles(&nodes, year),
    });
    // an image covers the colour (carbon fibre: a nearly white colour under a
    // dark weave)
    let shown = match &look.texture {
        Some(image) => texture_colour(image),
        None => Some(look.color),
    };
    let opacity = (look.opacity * 255.0).round().clamp(0.0, 255.0) as u8;
    let part = shown
        .filter(|_| opacity > 0)
        .map(|[r, g, b]| [r, g, b, opacity]);
    Some(Look { part, bodies })
}

/// Colour and image of every appearance among `nodes`: each is read as the
/// one a segment of its own refers to.
fn styles(nodes: &[RawNode], year: u32) -> Vec<Style> {
    let at = StyleLayout::for_year(year).root_style_at;
    nodes
        .iter()
        .filter(|n| n.type_id == STYLE_NODE)
        .filter_map(|n| {
            let mut root = vec![0; at];
            root.extend(n.number.to_le_bytes());
            let pair = [
                RawNode {
                    number: 0,
                    type_id: ROOT_NODE.to_string(),
                    data: root,
                },
                RawNode {
                    number: n.number,
                    type_id: STYLE_NODE.to_string(),
                    data: n.data.clone(),
                },
            ];
            match appearance::read(Ok(Some(&pair)), year, None) {
                Found::Look(look) => Some(Style {
                    colour: look.color,
                    image: look.texture,
                    of_a_material: has_text(&n.data, MATERIAL_KEY),
                }),
                Found::Unknown { .. } => None,
            }
        })
        .collect()
}

/// Whether `data` holds `text` as the file writes its texts (UTF-16).
fn has_text(data: &[u8], text: &str) -> bool {
    let text: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    data.windows(text.len()).any(|w| w == text)
}

/// The release that saved the document, from its database header: the
/// stream `RSeDb` of a storage `V<n>` of `RSeStorage`.
fn year(ole: &mut Ole<'_>, document: &str) -> Option<u32> {
    let databases: Vec<PathBuf> = ole
        .read_storage(format!("{document}/RSeStorage"))
        .ok()?
        .filter(|e| e.is_storage() && e.name().starts_with('V'))
        .take(MAX_DATABASES)
        .map(|e| e.path().join("RSeDb"))
        .collect();
    let header = databases
        .iter()
        .find_map(|p| invpart::read_stream(ole, p, MAX_STREAM).ok())?;
    Some(u32::from(*header.get(22)?) + 1996)
}

/// The property-set streams of the document's storage (names start with 0x05).
fn property_streams(ole: &mut Ole<'_>, document: &str) -> Vec<Vec<u8>> {
    let storage = if document.is_empty() { "/" } else { document };
    let Ok(entries) = ole.read_storage(storage) else {
        return Vec::new();
    };
    let paths: Vec<PathBuf> = entries
        .filter(|e| e.is_stream() && e.name().starts_with('\u{5}'))
        .take(MAX_PROPERTY_STREAMS)
        .map(|e| e.path().to_path_buf())
        .collect();
    paths
        .iter()
        .filter_map(|p| invpart::read_stream(ole, p, MAX_PROPERTY_STREAM).ok())
        .filter(|s| copies(s).is_some_and(|bytes| bytes <= MAX_PROPERTY_COPIES))
        .collect()
}

/// What reading a property-set stream can copy at most: its properties times
/// its length. `None` for a stream without the known header.
fn copies(stream: &[u8]) -> Option<u64> {
    let sections = invpart::u32_at(stream, 24)?;
    let mut properties = 0u64;
    for i in 0..usize::try_from(sections).ok()?.min(16) {
        let start = usize::try_from(invpart::u32_at(stream, 44 + 20 * i)?).ok()?;
        properties += u64::from(invpart::u32_at(stream, start.checked_add(4)?)?);
    }
    properties.checked_mul(stream.len() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::invpart::tests::file;

    const ROOT: u32 = 0x11FB_ECCD;
    const STYLE: u32 = 0x6759_D86F;

    /// A style node as Inventor 2027 writes it.
    fn style(diffuse: [f32; 4], texture: &str) -> Vec<u8> {
        keyed_style(diffuse, texture, "key")
    }

    fn keyed_style(diffuse: [f32; 4], texture: &str, key: &str) -> Vec<u8> {
        fn text(out: &mut Vec<u8>, t: &str) {
            out.extend((t.encode_utf16().count() as u32).to_le_bytes());
            out.extend(t.encode_utf16().flat_map(u16::to_le_bytes));
        }
        let mut out = vec![0; 27];
        text(&mut out, "Paint");
        text(&mut out, "Plastic");
        out.extend([0; 2]);
        for t in [key, "library", "Lib-001", "more"] {
            text(&mut out, t);
        }
        out.extend([0; 20]);
        for color in [[0.0; 4], diffuse, [0.0; 4], [0.0; 4]] {
            out.extend(color.iter().flat_map(|c: &f32| c.to_le_bytes()));
        }
        out.extend(0f32.to_le_bytes());
        text(&mut out, texture);
        out
    }

    fn part(diffuse: [f32; 4], texture: &str) -> Vec<u8> {
        part_with(diffuse, texture, &[])
    }

    /// A part with that appearance and `others` besides it.
    fn part_with(diffuse: [f32; 4], texture: &str, others: &[Vec<u8>]) -> Vec<u8> {
        // the first node names node 2 as the part's style
        let mut root = vec![0; 14];
        root[10..14].copy_from_slice(&2u32.to_le_bytes());
        let mut header = vec![0; 23];
        header[22] = 31;
        let mut nodes = vec![(0, root), (1, style(diffuse, texture))];
        nodes.extend(others.iter().map(|s| (1, s.clone())));
        file(
            &[(SEGMENT, &[ROOT, STYLE], nodes)],
            // where Inventor keeps it: in a numbered storage
            &[("/RSeStorage/V3/RSeDb", header)],
        )
    }

    fn of(data: &[u8]) -> Option<[u8; 4]> {
        let mut ole = super::super::open(data).ok()?;
        look(&mut ole, "").part
    }

    #[test]
    fn the_colour_and_opacity_of_the_part() {
        let data = part([1.0, 0.5, 0.0, 1.0], "");
        assert_eq!(of(&data), Some([255, 128, 0, 255]));
        assert_eq!(of(&part([0.0, 0.0, 1.0, 0.2], "")), Some([0, 0, 255, 51]));
    }

    #[test]
    fn no_colour_that_is_not_sure() {
        assert_eq!(of(&part([1.0, 1.0, 1.0, 1.0], "weave.png")), None);
        assert_eq!(of(&part([1.0, 0.0, 0.0, 0.0], "")), None);
        assert_eq!(of(&part([2.0, 0.0, 0.0, 1.0], "")), None);
        assert_eq!(of(&file(&[], &[])), None);
    }

    #[test]
    fn a_body_colour_counts_when_it_is_not_the_parts() {
        // (parts of one name: the first style is the part's)
        let body = |texture: &str, colour| {
            let others = [
                style([0.2, 0.2, 0.2, 1.0], ""),
                style([0.0, 1.0, 0.0, 1.0], "Carbon_03.png"),
                style([1.0, 0.0, 0.0, 1.0], "weave.png"),
                keyed_style([0.0, 0.0, 1.0, 1.0], "", "1:Metal-Steel"),
            ];
            let data = part_with([1.0, 1.0, 1.0, 1.0], texture, &others);
            let mut ole = super::super::open(&data).ok()?;
            look(&mut ole, "").body(colour)
        };
        assert_eq!(body("", [51, 51, 51, 255]), Some([51, 51, 51, 255]));
        assert_eq!(body("", [254, 255, 255, 255]), None);
        assert_eq!(body("", [51, 51, 51, 128]), None);
        // of no appearance of the file
        assert_eq!(body("", [90, 90, 90, 255]), None);
        // only of an appearance with an image: the colour that stands in
        assert_eq!(body("", [0, 255, 0, 255]), Some([74, 74, 66, 255]));
        assert_eq!(body("", [255, 0, 0, 255]), None);
        // of a style that a material brings: the body may have none
        assert_eq!(body("", [0, 0, 255, 255]), None);
        // the display mesh of a part with an image says nothing sure
        assert_eq!(body("Carbon_03.png", [51, 51, 51, 255]), None);
    }

    #[test]
    fn a_known_image_has_a_colour_that_stands_in() {
        let white = [1.0, 1.0, 1.0, 1.0];
        assert_eq!(of(&part(white, "Carbon_03.png")), Some([74, 74, 66, 255]));
        assert_eq!(
            of(&part(white, "surfaces\\carbon_03.PNG")),
            Some([74, 74, 66, 255])
        );
        assert_eq!(of(&part(white, "Other_Carbon_03.png")), None);
    }

    #[test]
    fn node_properties_are_passed_over() {
        let mut data = Vec::new();
        data.extend(0u32.to_le_bytes()); // class index
        data.extend([7, 9]);
        data.extend(2u32.to_le_bytes());
        data.push(1); // properties follow
        data.extend(1u32.to_le_bytes()); // one
        data.extend(1u32.to_le_bytes());
        data.push(b'a');
        data.extend(3u32.to_le_bytes()); // of kind 3: 4 bytes
        data.extend([0; 4]);
        data.extend([0; 4]);
        data.extend(0u32.to_le_bytes()); // no named values
        let segment = |data: Vec<u8>| crate::invpart::tests::bare_segment(vec![2], data);
        assert_eq!(
            segment(data.clone()).nodes(true),
            Some(vec![(0, &[7u8, 9][..])])
        );
        for cut in 0..data.len() {
            assert_eq!(segment(data[..cut].to_vec()).nodes(true), None, "{cut}");
        }
    }

    #[test]
    fn a_property_stream_that_would_be_copied_over_and_over_is_left_out() {
        // one section at 48 that claims `n` properties
        let stream = |n: u32| {
            let mut s = vec![0u8; 100_000];
            s[24..28].copy_from_slice(&1u32.to_le_bytes());
            s[44..48].copy_from_slice(&48u32.to_le_bytes());
            s[52..56].copy_from_slice(&n.to_le_bytes());
            s
        };
        assert_eq!(copies(&stream(60)), Some(6_000_000));
        assert!(copies(&stream(10_000)).unwrap() > MAX_PROPERTY_COPIES);
        assert_eq!(copies(&[0; 10]), None);
    }

    #[test]
    fn damaged_and_truncated_files_only_lose_the_colour() {
        let good = part([1.0, 0.0, 0.0, 1.0], "");
        for cut in (0..good.len()).step_by(61) {
            of(&good[..cut]);
        }
        for at in (0..good.len()).step_by(7) {
            let mut bad = good.clone();
            bad[at] ^= 0xFF;
            of(&bad);
        }
    }
}
