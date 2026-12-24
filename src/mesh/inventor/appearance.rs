//! The colour of an Inventor part: that of its active appearance, read from
//! the part file (`autodesk-appearance`, unchanged third-party code, see
//! `vendor/README.md`). Runs with the mesh reader, in the preview process.
//!
//! Colours of single faces come from the display mesh (`super`, flag 128 of the
//! mesh). Not looked at, so the preview can differ from Inventor's picture:
//! appearances given in an assembly or a design view, images (textures,
//! decals).

use std::panic::{self, AssertUnwindSafe};
use std::path::PathBuf;

use autodesk_appearance::appearance::{self, Found, ROOT_NODE, SEGMENT, STYLE_NODE};
use autodesk_appearance::container::RawNode;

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

/// Red, green, blue, opacity (1 to 255) of the document `document` (see
/// [`invpart::segment_in`]); `None` when it cannot be said for sure. A
/// damaged file only loses the colour.
pub(super) fn look(ole: &mut Ole<'_>, document: &str) -> Option<[u8; 4]> {
    panic::catch_unwind(AssertUnwindSafe(|| read(ole, document))).ok()?
}

fn read(ole: &mut Ole<'_>, document: &str) -> Option<[u8; 4]> {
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
    // an image covers the colour (carbon fibre: a nearly white colour under a
    // dark weave)
    let [r, g, b] = match &look.texture {
        Some(image) => texture_colour(image)?,
        None => look.color,
    };
    let opacity = (look.opacity * 255.0).round().clamp(0.0, 255.0) as u8;
    (opacity > 0).then_some([r, g, b, opacity])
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
        fn text(out: &mut Vec<u8>, t: &str) {
            out.extend((t.encode_utf16().count() as u32).to_le_bytes());
            out.extend(t.encode_utf16().flat_map(u16::to_le_bytes));
        }
        let mut out = vec![0; 27];
        text(&mut out, "Paint");
        text(&mut out, "Plastic");
        out.extend([0; 2]);
        for t in ["key", "library", "Lib-001", "more"] {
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
        // the first node names node 2 as the part's style
        let mut root = vec![0; 14];
        root[10..14].copy_from_slice(&2u32.to_le_bytes());
        let mut header = vec![0; 23];
        header[22] = 31;
        file(
            &[(
                SEGMENT,
                &[ROOT, STYLE],
                vec![(0, root), (1, style(diffuse, texture))],
            )],
            // where Inventor keeps it: in a numbered storage
            &[("/RSeStorage/V3/RSeDb", header)],
        )
    }

    fn of(data: &[u8]) -> Option<[u8; 4]> {
        let mut ole = super::super::open(data).ok()?;
        look(&mut ole, "")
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
