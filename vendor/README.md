# Vendored third-party code

Code of other projects kept in this repository because it is not available
from crates.io in the form TeamCraft needs. Every folder keeps its own licence
file; nothing here is under TeamCraft's MPL-2.0.

## `openskp/` – SketchUp file reader

* **What:** the pure-Rust port of OpenSKP (crate `openskp` 1.8.0, no
  dependencies): a reader and writer of SketchUp `.skp` files.
* **Origin:** <https://github.com/iamahsanmehmood/openskp>, folder
  `packages/rust` (`Cargo.toml`, `LICENSE`, `README.md`, `src/`) at tag
  `v1.8.0`, commit `fe47a09662e7847621a5752e514fe03f1b692d8a` (released
  2026-12-04; before: 1.5.0 at `e7b4674`, #577). The files are
  **unchanged** copies; the tests, the viewer and the examples of that
  folder are left out. The new exporters of 1.6–1.8 (glTF, OBJ, STL, PLY,
  DXF, IFC, JSON) are compiled but not called – TeamCraft uses only
  `parse_skp` and the model. Checked on update: no `unsafe`, no network, no
  `build.rs`, no environment variables, no embedded files.
* **Licence:** MIT, Copyright (c) 2024-2026 Ahsan Mehmood – see
  [`openskp/LICENSE`](openskp/LICENSE).
* **Used for:** the 3D preview of SketchUp files of version 3 to 2020 (the
  classic MFC container), see `src/mesh/sketchup.rs` and
  `docs/src/research/sketchup-preview.md`. Files of SketchUp 2021 and later
  are read by TeamCraft's own reader.
* **Not to be confused with** the crates.io package `openskp` 0.5.0
  (`hew3d/openskp`, GPL-3.0), which TeamCraft does not use.
* **Updating:** replace `openskp/src` as a whole (files are removed
  between releases), `openskp/Cargo.toml`, `openskp/LICENSE` and
  `openskp/README.md` with the files of a newer release, update the commit
  above, the version in TeamCraft's `Cargo.toml` **and** in `Cargo.lock`
  (CI builds with `--locked`), then run `cargo test --test cad_fixtures`.
  Since 1.7.0 `baseColorFactor` in OpenSKP's glTF is linear; TeamCraft's
  preview reads no colours, so nothing of its own converts them.

## `autodesk-brep/` – exact solid of Autodesk Inventor parts, STEP writer

* **What:** the reader of the exact solid (B-rep) that Inventor stores in a
  part, and a writer that turns this solid into a STEP file (AP214,
  millimetres). No geometry kernel, no triangles, no dependencies.
* **Origin:** <https://github.com/patrickiel/solidcraft-autodesk-import>,
  version 0.5.1, commit `517b5d6fcba1a10c8c0b4279d519ba1b46c42737`
  (2026-12-24), folder `crates/autodesk-core/src`. Nine files are
  **unchanged** copies: `brep.rs`, `budget.rs`, `curve.rs`, `geom.rs`,
  `helix.rs`, `intersect.rs`, `layouts.rs`, `step.rs`, `winding.rs`.
  TeamCraft's own are `src/lib.rs` (it only names the modules),
  `Cargo.toml` and `rustfmt.toml` (the copies stay as they are formatted).
* **Left out on purpose:** the other modules of that crate. They need
  `serde_json` with `preserve_order`, which Cargo would switch on for the
  whole server. The tests inside the copied files are never compiled here
  (they need the project's other crates and sample files).
* **Checked:** no `unsafe`, no `build.rs`, no network; files and environment
  variables only in tests. The project states in its `docs/PROVENANCE.md`
  that the format was learned from sample files alone, without Autodesk code,
  SDK or disassembly.
* **Licence:** MIT OR Apache-2.0, Copyright (c) 2026 Patrick Demichiel – see
  [`autodesk-brep/LICENSE-MIT`](autodesk-brep/LICENSE-MIT) and
  [`autodesk-brep/LICENSE-APACHE`](autodesk-brep/LICENSE-APACHE).
* **Used for:** the STEP export of Inventor parts and the exact dimensions of
  their faces, see `src/mesh/inventor/exact.rs` and
  `docs/src/research/inventor-exact-solid.md`. The code indexes without
  checks, so a damaged file can make it panic: TeamCraft calls it only in the
  isolated preview process, with a time and memory limit, and catches the
  panic.
* **Updating:** copy the nine files of a newer commit, update the commit and
  version above, `autodesk-brep/Cargo.toml`, TeamCraft's `Cargo.toml` **and**
  `Cargo.lock`, then run `cargo test --lib exact` and
  `cargo test --test parser_corpus`.

## `autodesk-appearance/` – colour of Autodesk Inventor parts

* **What:** the reader of a part's active appearance (diffuse colour, opacity,
  name of the image laid over it). No geometry.
* **Origin:** <https://github.com/patrickiel/solidcraft-autodesk-import>,
  version 0.5.1, commit `517b5d6fcba1a10c8c0b4279d519ba1b46c42737`
  (2026-12-24), folder `crates/inventor-core/src`. Three files are
  **unchanged** copies: `appearance.rs`, `iprops.rs` (the property sets that
  name the active appearance), `layouts.rs` (the release-dependent offsets).
  TeamCraft's own are `src/lib.rs` (it names the modules and holds the few
  items the copies use: a byte cursor, a node, two plain types), `Cargo.toml`
  and `rustfmt.toml`.
* **Left out on purpose:** the container reader and the rest of the crate.
  TeamCraft reads the file and its segments itself (`src/invpart.rs`). The
  tests inside the copied files are never compiled here.
* **Dependencies:** `autodesk-brep` (for three items `layouts.rs` re-exports)
  and `serde_json`, without `preserve_order`. No new crate.
* **Checked:** no `unsafe`, no `build.rs`, no network; files and environment
  variables only in tests.
* **Licence:** MIT OR Apache-2.0, Copyright (c) 2026 Patrick Demichiel – see
  [`autodesk-appearance/LICENSE-MIT`](autodesk-appearance/LICENSE-MIT) and
  [`autodesk-appearance/LICENSE-APACHE`](autodesk-appearance/LICENSE-APACHE).
* **Used for:** the colour of Inventor parts in the 3D preview, see
  `src/mesh/inventor/appearance.rs`. It runs with the mesh reader in the
  isolated preview process, and a panic in it only loses the colour.
* **Updating:** copy the three files of a newer commit, update the commit and
  version above, `autodesk-appearance/Cargo.toml`, TeamCraft's `Cargo.toml`
  **and** `Cargo.lock`, then run `cargo test --lib appearance`.
