# 2D preview of DXF drawings

Laser-cut and waterjet parts, flat patterns and gaskets are released as DXF.
TeamCraft shows them in a zoomable 2D view, draws a thumbnail and, where it
is certain, gives the size, the area inside the outer contour and the cut
length (#376).

## Sources

The reference is Autodesk's **AutoCAD 2014 DXF Reference** (March 2013),
<https://images.autodesk.com/adsk/files/autocad_2014_pdf_dxf_reference_enu.pdf>.
Consulted there: the HEADER variable `$INSUNITS`; the group codes of ARC,
ELLIPSE, HATCH and its boundary path data, INSERT, LEADER, the LAYER table
record, LWPOLYLINE, MTEXT, POLYLINE, SOLID, SPLINE, TEXT and VERTEX (bulge);
and *About Binary DXF Files*. The document is copyrighted and not part of the
repository.

The openly licensed Python library [ezdxf](https://github.com/mozman/ezdxf)
(MIT licence, © Manfred Moitzi), version 1.4.5 and its repository, was the
second source, for what the reference leaves open:

| Topic | File in `src/ezdxf/` |
| --- | --- |
| Value types of binary group codes | `lldxf/tagger.py`, `lldxf/types.py`, `lldxf/const.py` |
| `$INSUNITS` 21–24 (US survey units, newer than the reference) and the lengths of the units | `units.py` |
| Colour index (ACI) table | `colors.py` (`DXF_DEFAULT_COLORS`, copied) |
| Object coordinate system (arbitrary axis algorithm) | `math/ucs.py`, `math/_vector.py` |
| Bulge to arc, ellipse axes | `math/bulge.py`, `math/ellipse.py`, `entities/ellipse.py` |
| Order of block scaling, rotation and array offsets | `entities/insert.py` |
| Layers, texts, hatch boundaries, clockwise hatch angles | `entities/layer.py`, `lwpolyline.py`, `polyline.py`, `spline.py`, `text.py`, `mtext.py`, `boundary_paths.py`, `leader.py`, `tools/text.py` |

Where the two differ: the reference says that group 50 of MTEXT is in radians,
ezdxf that this is an error and the value is in degrees. TeamCraft reads
degrees, which is what the files looked at contain; the direction vector
(group 11) is preferred when present.

Files used to check the rules: `tests/fixtures/drawing/dxf` (one drawing with a
block array and two binary files, see the README there), drawings from the test
data of ezdxf and of [bjnortier/dxf](https://github.com/bjnortier/dxf) (MIT),
and a board outline exported by KiCad 7.0.11. For the files with block arrays,
nested blocks, lines and layers, the model space computed by these rules matches
the `$EXTMIN`/`$EXTMAX` the writing program stored. **Not yet verified:** a
sheet-metal flat pattern with a bend layer – no openly licensed one exported
by a CAD program was found.

## Design

* One small model (`src/drawing.rs`): layers with name, colour and visibility,
  polylines in millimetres (curves are tessellated on the server), texts,
  overall size, the number of entities not shown and notes. Another 2D format
  can fill the same model.
* Converted in an isolated child (`teamcraft preview-drawing`, sandbox,
  memory and time limit) and cached as `previews/ab/<sha256>.2d.v<N>.json`.
  Inputs up to 64 MiB.
* One viewer for web and desktop (`shared/js/drawing.js`, canvas); texts are
  drawn with `fillText`, never as markup. The thumbnail is drawn in Rust
  (lines only, no texts).

## What is shown

`LINE`, `ARC`, `CIRCLE`, `ELLIPSE`, `LWPOLYLINE` and `POLYLINE` with bulges,
`SPLINE`, `POINT`, `TEXT`, `ATTRIB`, `MTEXT` (plain text), `SOLID`, `TRACE`,
`3DFACE` and `HATCH` (outlines only, no fill), straight `LEADER` lines (without
arrow head), `INSERT` (nested, scaled,
rotated, arrays) and `DIMENSION` (the block stored for it). Paper space,
invisible entities and attribute definitions are left out without a word;
every other entity is counted as *not shown*, as are tilted entities (an
extrusion that is not ±Z), polygon and polyface meshes, external references
and hatches with spline boundaries.

## When numbers are shown

A wrong number is worse than none: people order parts by them.

* **Size** (box around the lines of the visible layers, texts left out): only
  with a unit in `$INSUNITS` and no entity missing.
* **Cut length and area** need in addition: no dimensions or leaders (a drawing with
  them is not a part outline), no curve known only by fit points or a
  fitted polyline, all lines at one height, every line part of a closed
  contour without branches (ends closer than 0.01 mm are joined), no line
  twice and no contours crossing. The area is that inside the outer contour
  (holes are not subtracted) and is left out when there are several outer
  contours.
* Layers whose names contain `bend`, `tangent` or `arc_cent` are not counted
  as cut lines, and the view names them.
* Circular arcs are exact; the length of ellipses and splines comes from a
  fine polyline.

## Not covered

DWG (proprietary), line types and widths, text styles and fonts, hatch fill,
paper space layouts, `MLEADER`, tables. Gerber and Excellon board files have
their own page: [Gerber and Excellon preview](gerber-preview.md).
