# 3D preview of KiCad boards

Issue #374, 2026-12-30. Question: can a `.kicad_pcb` be shown as a board with
its components, in pure Rust, without KiCad?

## Decision

An own bounded s-expression reader and board reader (`src/mesh/sexpr.rs`,
`src/mesh/kicad.rs`) and an own reader for VRML 2.0 models
(`src/mesh/vrml.rs`). STEP models go through the existing STEP reader. The
board and its models are composed like an assembly
(`src/services/assemblies.rs`). No code of KiCad (GPL) was used or translated.
Placement and board were compared with KiCad's own STEP export (below).

## Sources

Read in their published source form:

* KiCad developer documentation, file formats: the pages *S-Expression Format*,
  *Board File Format* and *Footprint File Format*
  (<https://gitlab.com/kicad/services/kicad-dev-docs>, `content/file-formats/`):
  millimetres, `(at X Y [ANGLE])`, `footprint`/`module`, pad types and `drill`,
  the graphic items `gr_*` and `fp_*`, board thickness, the `model` entry.
* KiCad manual (<https://gitlab.com/kicad/services/kicad-doc>,
  `src/pcbnew/`): *Footprints and libraries* (3D models in STEP and VRML, path
  variables such as `${KIPRJMOD}`), *Generating outputs* (STEP export takes an
  identically named STEP file for a VRML model).
* KiCad library convention M2.2, revision `a7b0607c`
  (<https://gitlab.com/kicad/libraries/klc>): one VRML unit is 0.1 inch.

The VRML reader follows the node definitions of VRML97 (ISO/IEC 14772-1) from
general knowledge; the standard's text was not consulted.

## Placement of models

The documentation does not define signs and order. They were first derived from
the demo boards that ship with KiCad (`demos/` of
<https://gitlab.com/kicad/code/kicad>: `cm5_minima`,
`kit-dev-coldfire-xilinx_5213`, `interf_u`; read only, not copied), then
compared with KiCad's own STEP export: `kicad-cli pcb export step
--subst-models` (KiCad 7.0.11) of a hand-written board
(`tests/fixtures/cad/kicad`) with ten components on both sides, rotations about
X, Y and Z, uneven scales and offsets. A model point `v` (millimetres) lands at

`footprint(Rz(-rz) Ry(-ry) Rx(-rx) scale(v) + offset)`

with `footprint` = turned 180° about X on the back side, then by the footprint's
angle, then moved to its position; 0.05 mm above the top or below the bottom
face of the board. All ten parts agree corner by corner: the largest deviation
is 6·10⁻¹² mm, the rounding of the STEP file.

* `offset` is in millimetres and not scaled; the older `(at (xyz …))` is in inches
  (checked the same way);
* a hidden model is left out;
* **STEP and WRL:** KiCad's export takes STEP models only; with `--subst-models`
  a STEP file of the same name stands in for a `.wrl`, with the footprint's scale
  as it is. The `.wrl` itself is in units of 0.1 inch (2.54 mm, library
  convention M2.2), so TeamCraft multiplies a `.wrl` by 2.54 and a STEP file by
  nothing. STEP models are scaled by KiCad's export like any other. How KiCad's
  3D viewer draws a `.wrl` was not run here;
* **board:** outline, cut-outs, the piece inside a footprint, the gap of 0.005 mm
  and the holes and slot agree with `--board-only`: every vertex of KiCad's board
  lies within 0.01 mm of the preview's outline (the gap is 0.005 mm, the chords
  of the preview's slot ends 0.004 mm);
* without a layer stack KiCad 7.0.11's export made the board 1.6 mm thick
  whatever `(general (thickness …))` said; TeamCraft takes the file's value.

## Boards saved by KiCad 7, 8 and 9

30 demo boards of KiCad's branches 7.0, 8.0 and 9.0 (<https://gitlab.com/kicad/code/kicad>, `demos/`) were run
through a script with the reader's rules (2026-12-30): every outline closes, and the same project gives the same
board in each version. For the nine boards of 7.0 the size equals that of KiCad 7.0.11's `--board-only` export, and in
the eight with holes all 1,924 holes lie where the export has them. It cuts no vias either. The project *ecc83* of
all three versions is a test fixture.

One board (*RoyalBlue54L-Feather*, saved by an early KiCad 9) misses an opening parenthesis in each pad's teardrops:
`(curved_edges no)filter_ratio 0.9)`. The other KiCad 9 boards have it. The reader adds it, otherwise the board would
end after the first footprint.

## Not done

* copper and silkscreen layers;
* holes of vias (only pads with `drill` are cut, as in KiCad 7's export);
* outline arcs of the form `(angle …)` before KiCad 6;
* models embedded in the board file.
