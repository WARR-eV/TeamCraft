---
id: file-parsers
name: Readers of uploaded files
paths:
  - "src/mesh.rs"
  - "src/mesh/**"
  - "src/simmesh.rs"
  - "src/simmesh/**"
  - "src/preview.rs"
  - "src/pdftext.rs"
  - "src/htmltext.rs"
  - "src/textindex.rs"
  - "src/thumbnail.rs"
  - "src/cadrefs.rs"
  - "src/cadformat.rs"
  - "src/bomtable.rs"
  - "src/stepbom.rs"
  - "src/scbom.rs"
  - "src/scdesign.rs"
  - "src/fusion.rs"
  - "src/nxpart.rs"
  - "src/nxasm.rs"
  - "src/swpart.rs"
  - "src/invpart.rs"
  - "src/invplace.rs"
  - "src/invasm.rs"
  - "src/catprod.rs"
  - "src/resultscan.rs"
  - "src/vault.rs"
  - "src/services/uploads.rs"
  - "fuzz/**"
---

Every byte of an uploaded file is hostile (attacker A3, boundary B3).

- **Bounded reads:** lengths, counts and offsets from the file are checked
  against the data left before allocating or indexing; no capacity or loop
  bound taken from the file unchecked.
- **No panics:** the readers deny `unwrap`, `expect`, indexing, `panic` and
  `unreachable`. Flag a new `#[allow]` of these, `as` casts that can wrap
  and arithmetic on file values without `checked_*` / `saturating_*`.
- **Compressed data:** declared and real unpacked sizes are checked (ZIP
  bombs); CRCs are verified where the format has them.
- **XML:** no DTDs, no entity expansion, limits on depth and elements.
- **Isolation:** heavy work stays in the child process (`preview-mesh`,
  `text-extract`) with its time and memory limits and a cleared environment.
  Flag a parser moved into the server process or a limit raised without a
  reason.
- Names inside files (references, paths, URLs) are data: never opened,
  fetched or used as file system paths.
- Vault object paths come only from 64 hex characters; staging names are
  UUIDs.
- A new reader gets a fuzz target in `fuzz/` and seed files.
- **Own work only:** a new format reader is built from sample files and
  public specifications, with the source of each finding in its research
  page (`docs/src/research/`). Flag code that looks decompiled or copied
  (vendor identifiers, long magic tables without a stated source).
