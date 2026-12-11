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
