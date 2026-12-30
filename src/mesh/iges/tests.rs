use super::*;
use crate::massprops;

const BOX: &[u8] = include_bytes!("../../../tests/fixtures/cad/iges/box-solid-inch.igs");
const CYLINDER: &[u8] = include_bytes!("../../../tests/fixtures/cad/iges/cylinder-solid.igs");
const PLATE: &[u8] = include_bytes!("../../../tests/fixtures/cad/iges/plate-surface.igs");

const FREE: &str = "00000000";
const DEPENDENT: &str = "00010000";

/// An IGES file in millimetres of `(type, status, parameters)`; entity `i`
/// (from 0) has the directory pointer `2 i + 1`.
fn iges(entities: &[(u32, &str, &str)]) -> Vec<u8> {
    let mut out = format!("{:<72}S{:>7}\n", "test", 1);
    let global = "1H,,1H;,1Ha,1Ha,1Ha,1Ha,32,38,6,308,15,1Ha,1.0,2,2HMM;";
    out += &format!("{global:<72}G{:>7}\n", 1);
    let mut directory = String::new();
    let mut parameters = String::new();
    let mut line = 1;
    for (i, (kind, status, params)) in entities.iter().enumerate() {
        let pointer = 2 * i + 1;
        let data = format!("{kind},{params};");
        let chunks: Vec<&[u8]> = data.as_bytes().chunks(64).collect();
        directory += &format!(
            "{kind:>8}{line:>8}{0:>8}{0:>8}{0:>8}{0:>8}{0:>8}{0:>8}{status}D{pointer:>7}\n",
            0
        );
        directory += &format!(
            "{kind:>8}{0:>8}{0:>8}{1:>8}{0:>8}{2:32}D{3:>7}\n",
            0,
            chunks.len(),
            "",
            pointer + 1
        );
        for chunk in chunks {
            let chunk = String::from_utf8_lossy(chunk);
            parameters += &format!("{chunk:<64} {pointer:>7}P{line:>7}\n");
            line += 1;
        }
    }
    out += &directory;
    out += &parameters;
    out.into_bytes()
}

fn area(mesh: &Mesh) -> f64 {
    let p = |i: u32| {
        let at = i as usize * 3;
        [0, 1, 2].map(|k| f64::from(mesh.positions[at + k]))
    };
    mesh.indices
        .chunks_exact(3)
        .map(|t| 0.5 * len(cross(sub(p(t[1]), p(t[0])), sub(p(t[2]), p(t[0])))))
        .sum()
}

fn close(value: f64, expected: f64, part: f64) {
    assert!(
        (value - expected).abs() <= part * expected.abs(),
        "{value} instead of {expected}"
    );
}

fn size(mesh: &Mesh) -> [f32; 3] {
    let b = mesh.bounds();
    [b[3] - b[0], b[4] - b[1], b[5] - b[2]]
}

#[test]
fn a_box_solid_in_inches_has_its_size_volume_and_colour() {
    let mesh = crate::mesh::read("iges", BOX).unwrap();
    assert_eq!(mesh.faces, None);
    assert_eq!(mesh.parts, 1);
    assert_eq!(mesh.triangle_count(), 12);
    for (got, expected) in size(&mesh).into_iter().zip([25.4, 50.8, 76.2]) {
        close(f64::from(got), expected, 1e-5);
    }
    let geometry = massprops::compute(&mesh).unwrap();
    assert!(geometry.closed);
    close(geometry.volume, 25.4 * 50.8 * 76.2, 1e-5);
    let [r, g, b, _] = mesh.look.unwrap();
    assert!(r == 255 && (127..=128).contains(&g) && b == 0);
}

#[test]
fn a_cylinder_solid_closes_across_its_seam() {
    let mesh = read(CYLINDER).unwrap();
    assert_eq!(mesh.faces, None);
    for got in size(&mesh) {
        close(f64::from(got), 10.0, 2e-3);
    }
    let geometry = massprops::compute(&mesh).unwrap();
    assert!(geometry.closed, "open edges: {}", geometry.open_edges);
    close(geometry.volume, std::f64::consts::PI * 250.0, 0.01);
    assert_eq!(mesh.look, Some([0, 0, 255, 255]));
}

#[test]
fn a_trimmed_surface_keeps_its_hole() {
    let mesh = read(PLATE).unwrap();
    assert_eq!(mesh.faces, None);
    close(area(&mesh), 200.0 - 4.0 * std::f64::consts::PI, 2e-3);
    assert_eq!(mesh.look, Some([255, 0, 0, 255]));
}

#[test]
fn whole_analytic_surfaces() {
    let pi = std::f64::consts::PI;
    let sphere = read(&iges(&[(116, FREE, "0,0,0,0"), (196, FREE, "1,5.0")])).unwrap();
    close(area(&sphere), 100.0 * pi, 0.02);
    for got in size(&sphere) {
        close(f64::from(got), 10.0, 0.01);
    }
}

/// Boundaries also come as curves in the parameters of their surface, often
/// in degrees: they do not make the model larger and its triangles coarser.
#[test]
fn parameter_curves_do_not_count_for_the_size() {
    let sphere = [(116, FREE, "0,0,0,0"), (196, FREE, "1,5.0")];
    let model = |entities: &[(u32, &str, &str)]| Reader::new(&iges(entities)).unwrap().size();
    close(model(&sphere), 300.0_f64.sqrt(), 1e-9);
    let line = (110, DEPENDENT, "0,0,0,360,180,0");
    let chain = (102, DEPENDENT, "1,5");
    for boundary in [
        (142, DEPENDENT, "0,0,7,0,1"),
        (141, DEPENDENT, "1,3,0,1,0,1,1,7"),
        (508, DEPENDENT, "1,0,0,1,1,1,0,7"),
    ] {
        let mut entities = sphere.to_vec();
        entities.extend([line, chain, boundary]);
        close(model(&entities), 300.0_f64.sqrt(), 1e-9);
    }
    // a line that belongs to no boundary is part of the model
    close(model(&[line]), 162_000.0_f64.sqrt(), 1e-9);
}

#[test]
fn a_whole_torus() {
    let pi = std::f64::consts::PI;
    let torus = read(&iges(&[
        (116, FREE, "0,0,0,0"),
        (123, FREE, "0,0,1"),
        (198, FREE, "1,3,10.0,2.0"),
    ]))
    .unwrap();
    close(area(&torus), 80.0 * pi * pi, 0.02);
}

#[test]
fn swept_surfaces() {
    let expected = 100.0 * std::f64::consts::PI;
    let revolution = read(&iges(&[
        (110, FREE, "0,0,0,0,0,1"),
        (110, FREE, "5,0,0,5,0,10"),
        (120, FREE, "1,3,0.0,6.283185307179586"),
    ]))
    .unwrap();
    close(area(&revolution), expected, 0.01);
    let tabulated = read(&iges(&[
        (100, FREE, "0,0,0,5,0,5,0"),
        (122, FREE, "1,5,0,10"),
    ]))
    .unwrap();
    close(area(&tabulated), expected, 0.01);
    let ruled = read(&iges(&[
        (100, FREE, "0,0,0,5,0,5,0"),
        (100, FREE, "10,0,0,5,0,5,0"),
        (118, FREE, "1,3,0,0"),
    ]))
    .unwrap();
    close(area(&ruled), expected, 0.01);
}

#[test]
fn bounds_that_go_around_a_closed_surface() {
    let pi = std::f64::consts::PI;
    // a cylinder between two circles, without a seam edge
    let band = read(&iges(&[
        (116, FREE, "0,0,0,0"),
        (123, FREE, "0,0,1"),
        (192, DEPENDENT, "1,3,5.0"),
        (100, FREE, "0,0,0,5,0,5,0"),
        (100, FREE, "10,0,0,5,0,5,0"),
        (141, DEPENDENT, "0,0,5,1,7,1,0"),
        (141, DEPENDENT, "0,0,5,1,9,1,0"),
        (143, FREE, "0,5,2,11,13"),
    ]))
    .unwrap();
    assert_eq!(band.faces, None);
    close(area(&band), 100.0 * pi, 0.01);
    // one circle on a sphere: the half that reaches the pole on its left
    let half = read(&iges(&[
        (116, FREE, "0,0,0,0"),
        (196, DEPENDENT, "1,5.0"),
        (100, FREE, "0,0,0,5,0,5,0"),
        (141, DEPENDENT, "0,0,3,1,5,1,0"),
        (143, FREE, "0,3,1,7"),
    ]))
    .unwrap();
    close(area(&half), 50.0 * pi, 0.02);
    let b = half.bounds();
    assert!(b[2] > -0.01 && (b[5] - 5.0).abs() < 0.05, "{b:?}");
}

#[test]
fn subfigure_instances_are_placed() {
    let mesh = read(&iges(&[
        (116, FREE, "0,0,0,0"),
        (196, DEPENDENT, "1,5.0"),
        (308, FREE, "0,3HSUB,1,3"),
        (408, FREE, "5,100.0,0,0,1.0"),
    ]))
    .unwrap();
    let b = mesh.bounds();
    assert!(
        (b[0] - 95.0).abs() < 0.1 && (b[3] - 105.0).abs() < 0.1,
        "{b:?}"
    );
    assert_eq!(mesh.parts, 1);
}

#[test]
fn what_is_not_read_is_counted() {
    let mesh = read(&iges(&[
        (116, FREE, "0,0,0,0"),
        (196, FREE, "1,5.0"),
        (114, FREE, "0"),
    ]))
    .unwrap();
    assert_eq!(mesh.faces, Some((1, 2)));
    let err = read(&iges(&[(114, FREE, "0")])).unwrap_err().to_string();
    assert!(err.contains("None of the 1 face(s)"), "{err}");
    let err = read(&iges(&[(110, FREE, "0,0,0,1,0,0")]))
        .unwrap_err()
        .to_string();
    assert!(err.contains("no solids or surfaces"), "{err}");
}

#[test]
fn other_files_are_refused() {
    assert!(read(b"").is_err());
    assert!(read(b"solid x\nendsolid x\n").is_err());
    let compressed = format!("{:<72}C{:>7}\n", "", 1);
    let err = read(compressed.as_bytes()).unwrap_err().to_string();
    assert!(err.contains("Compressed"), "{err}");
}

#[test]
fn damaged_files_never_panic() {
    for file in [BOX, CYLINDER, PLATE] {
        for cut in (0..file.len()).step_by(211) {
            let _ = read(&file[..cut]);
        }
        for (at, byte) in (0..file.len()).step_by(61).zip(b"9-;".iter().cycle()) {
            let mut copy = file.to_vec();
            copy[at] = *byte;
            if let Ok(mesh) = read(&copy) {
                let _ = mesh.check();
            }
        }
    }
}
