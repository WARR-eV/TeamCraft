# SEE Electrical files

**Question:** issue #558 asks for support of *SEE Electrical* files (the
issue calls the program "Schneider SEE electrical"). Which files does the
program write, what is documented about them, and what can TeamCraft do with
them – recognise them, read them, show a preview? Investigated on
2026-12-11.

Only public documentation was used: the program's tutorials and installation
guide as published by its maker, file-extension directories, the
documentation of the open-source Access reader mdbtools and the format
registry PRONOM. No program was decompiled or analysed, and no SEE
Electrical file was available (ADR 0005, CONTRIBUTING.md *Your own work
only*). Facts marked *(verify)* come from search-engine excerpts or are
inferences, and must be checked with a real file (see *Manual test*).

## Summary

* SEE Electrical is an electrical schematic CAD program of IGE+XAO (part of
  the Schneider Electric group). A **workspace** (project) is **one file**
  with the extension **`.sep`**; symbol databases are **`.ses`**, page
  templates `.tdw` [I1, I2].
* The workspace is a **Microsoft Access database**: the tutorials say so,
  and the V8R1 installation guide describes a converter of older CADdy
  `.cpj` projects into files "in Access 2000 format" [I1, I3] *(verify for
  V8R3 and later)*.
* An Access database is recognised by its first bytes, documented by
  mdbtools and PRONOM: `00 01 00 00`, then `Standard Jet DB` (Access 97 to
  2003, Jet 3/4) or `Standard ACE DB` (Access 2007 and later) at offset 4,
  the version at offset `0x14` [D1, D2].
* `.sep` and `.ses` are also used by other programs (TIFF sub-files,
  ChemSep; Specctra/Freerouting session files) [X1, X2] – so the content
  decides, not the extension alone.
* The table layout inside the workspace is not documented. Reading pages,
  devices or cables would mean guessing a vendor schema from sample files
  TeamCraft does not have – not now.

## What the files are

| File | What | Source |
|---|---|---|
| `.sep` | workspace (project): "a single file within the Windows file system with a `.sep` extension"; workspace templates use `.sep` too | [I1, I2] |
| `.ses` | symbol database | [I2] |
| `.tdw` | page template | [I2] |
| `.dat` | fonts | [I2] |
| `TRANSLATIONNEW.MDB` | translation database of the *advanced* level | [I2] |
| `.cpj` | projects of the predecessor CADdy++, converted by `CADdy2SEP.EXE` | [I3] |

The default folder for workspaces is
`C:\Users\Public\Documents\IGE+XAO\SEE Electrical\<version>\Projects`
[I1]. A free 30-day trial with sample projects is offered by the maker [I4].

## The Access database header

* Bytes 0–3: `00 01 00 00`.
* Bytes 4–18: the 15 ASCII characters `Standard Jet DB` (Jet 3 and 4: Access
  97, 2000, 2002/2003 `.mdb`) or `Standard ACE DB` (ACE: Access 2007 and
  later `.accdb`), then `00`.
* Byte `0x14`: the version (`00` Jet 3, `01` Jet 4, `02` and higher ACE)
  [D1, D2].

An "Access 2000" workspace therefore starts with
`00 01 00 00 53 74 61 6E 64 61 72 64 20 4A 65 74 20 44 42 00 01`. TeamCraft
looks at the first 1024 bytes of every upload (`cadformat::HEAD_LEN`), so the
check is cheap.

## Other programs with the same extensions

* `.sep`: listed for several programs by file-extension directories – among
  them bitmaps saved as sub-files of a TIFF container and ChemSep
  simulation files [X1].
* `.ses`: Specctra session files, which autorouters such as Freerouting
  write for KiCad and other PCB programs (text, starting with
  `(session`) [X2] *(own knowledge of the KiCad workflow, verify)*.

None of them is an Access database.

## Decision

1. **Recognise** `.sep` as *SEE Electrical workspace (project)* and `.ses` as
   *SEE Electrical symbol database* – a new program `see-electrical`
   ("SEE Electrical", vendor IGE+XAO, kind *Electronics*). When the content
   is known it must start with the Access header; a `.sep` or `.ses` without
   it is left unclassified, like the other shared extensions. With the name
   only, the extension decides (as for every format).
   Consequences: the file list shows what the file is, the search filter and
   the free-text search find "SEE Electrical" and "IGE+XAO", and a project
   group can name SEE Electrical as its default program.
2. **No content reading, no 3D preview, no thumbnail.** The schema is not
   documented and there is no openly licensed sample. Store the PDF export
   of the schematics next to the workspace: PDFs are previewed and
   full-text indexed.
3. **Desktop:** no program layout for SEE Electrical (its install folder is
   not documented here) – *Check out and open* hands the workspace to the
   operating system, which opens it with the program registered for `.sep`.
4. `.tdw` is **not** classified: its format is unknown.

## Manual test

1. With a real workspace of each version at hand (V8R2, V8R3, a current
   release): the first 32 bytes, e.g. `Format-Hex -Path project.sep -Count
   32` in PowerShell or `xxd -l 32 project.sep` – do they start with
   `00 01 00 00` and `Standard Jet DB` or `Standard ACE DB`?
2. The same for a symbol database (`.ses`) and a page template (`.tdw`).
3. Upload them: the file list should say *SEE Electrical workspace
   (project)* / *SEE Electrical symbol database*.

If a current version writes a different container, the detection must
change – record the bytes in the issue.

## Sources

Read in December 2026 through search-engine excerpts; the PDFs are to be
re-read before an implementation relies on a detail.

| # | Source | Used for |
|---|--------|----------|
| I1 | IGE+XAO, *SEE Electrical V8R2 – Getting Started Tutorial* – <https://www.ige-xao.com/wp-content/uploads/Tutorial_SEE-Electrical_V8R2_En.pdf>; *SEE Electrical V8R2 IEC Tutorial* – <https://www.ige-xao.com/wp-content/uploads/SEE_Electrical_V8R2_IEC_Tutorial.pdf>; *SEE Electrical FREE V8R2 US* – <https://www.ige-xao.com/wp-content/uploads/SEE-Electrical_FREE_V8R2_US.pdf> | workspace = one `.sep` file, default folder, MS Access database |
| I2 | IGE+XAO, *SEE Electrical Tutorial* (2013) – <https://www.ige-xao.com/images/en/uk/pdf/products/see_electrical/Tutorial_SEE-Electrical.pdf> | `.sep`, `.ses`, `.tdw`, `.dat`, `TRANSLATIONNEW.MDB` |
| I3 | IGE+XAO, *SEE Electrical V8R1 Installation Guide* – <https://www.ige-xao.com/images/client_area/patch/en/Installation_Guide_SEE_Electrical_V8R1_EN.pdf> | Access 2000 format, `CADdy2SEP.EXE`, `.cpj` → `.sep` |
| I4 | SEE Electrical product page – <https://ige-xao.com/en/us/see-electrical>; ETAP product page – <https://etap.com/en/product/see-electrical> | free 30-day trial with sample projects |
| D1 | mdbtools, *HACKING.md* (file format notes) – <https://github.com/mdbtools/mdbtools/blob/dev/HACKING.md> | header, version byte at `0x14` |
| D2 | The National Archives, PRONOM – Microsoft Access 2000 <https://www.nationalarchives.gov.uk/PRONOM/x-fmt/241>, Access 97 <https://www.nationalarchives.gov.uk/PRONOM/x-fmt/240>; Library of Congress, *Sustainability of Digital Formats* – <https://loc.gov/preservation/digital/formats/fdd/fdd000462.shtml> | `Standard Jet DB` signature |
| X1 | file-extensions.org, *SEP file* – <https://www.file-extensions.org/sep-file-extension-see-electrical-project>; FILExt – <https://filext.com/file-extension/SEP> | other uses of `.sep` |
| X2 | Freerouting (Specctra DSN/SES autorouter) – <https://github.com/freerouting/freerouting> | `.ses` session files |

No commercial PDM or PLM client was studied.

## Status

Implemented as decided (#558): `src/cadformat.rs` – system `see-electrical`,
formats `see-electrical-project` (`.sep`) and `see-electrical-symbols`
(`.ses`), the content check `is_access_database`, test
`see_electrical_files_are_access_databases`. Not verified with a real SEE
Electrical file – see *Manual test*.
