# 3D preview of IGES files

Issue #372. IGES is still a common exchange format of suppliers and older CAD
installations; TeamCraft recognised it but showed no preview.

## Sources

The **IGES 5.3** specification (Initial Graphics Exchange Specification, US PRO,
1996, the public PDF copy at
<https://paulbourke.net/dataformats/iges/IGES.pdf>). It is copyrighted: nothing
is copied from it into the repository. No other program's code was copied.

Sections used:

| Section | Subject |
|---|---|
| 2.2.2.3, 2.2.4.3 (.1, .2, .13–.15) | strings, global section: delimiters, scale, units |
| 2.2.4.4, 2.2.4.5 | directory entry (status, colour, form), parameter data |
| 3.2.3 (Table 4), 3.6.2 | matrices of parents, order of subfigure placement |
| 4.3, 4.4, 4.5, 4.13, 4.23 | curves 100, 102, 104, 110, 126 |
| 4.12, 4.16–4.21, 4.24 | 108, 116, 118, 120, 122, 123, 124, 128 |
| 4.31–4.34 | 141, 142, 143, 144 |
| 4.49–4.54 | 186 and the analytic surfaces 190–198 |
| 4.73, 4.76, 4.111, 4.133 | 308, 314, 406 form 15, 408 |
| 4.143–4.147 | 502, 504, 508, 510, 514 |

The specification marks 123, 186, 190–198 and 502–514 as not tested.

## Checked against files

`tests/fixtures/cad/iges` holds B-rep solids written with OpenCASCADE 7.6 and a
SolidWorks 2010 export (277 trimmed surfaces). The export was checked with a
separate script (not the reader): for every curve on a surface (142) the point
surface(parameter curve(t)) against the curve in space.

| What | File | Result |
|---|---|---|
| 120, direction of the angle, radians | SolidWorks, 30 boundaries | at most 0.0025 mm off; turned the other way 58 mm |
| 128, order of control points and knots | SolidWorks, 247 surfaces | curves in space lie on the surfaces within 2·10⁻⁷ mm |
| 100, 102, 110, 124, 126 | SolidWorks, 279 boundaries | the same check: no curve leaves its surface |
| parameter curves against curves in space | SolidWorks | up to 0.23 mm apart (OpenCASCADE reads the file with edge tolerances up to 0.16 mm); the reader uses the curve in space |
| 186, 502–514, 190, 192, 194 (degrees), 196, 198, unit flag 1 | OpenCASCADE | solids of known size; OpenCASCADE reads them back as valid with the exact volume and area |
| loops run counterclockwise against the **surface** normal, whatever the shell's face flag | OpenCASCADE, planar faces | as §4.145 says |

Not confirmed by any file, read by the specification only: 104, 108, 118, 122,
141/143, 308/408, the form numbers of 124, unit flags other than 1 and 2,
colour numbers 1–8, B-rep files of another program than OpenCASCADE. Compiled
and run for the first time by CI.

## Entities used

| Part of the file | What is read |
|---|---|
| Global section | delimiters (1, 2), units flag and name (14, 15) |
| Directory entry | type, parameter lines, matrix, form, colour, blank and subordinate status |
| 186, 514, 510, 508, 504, 502 | manifold solid B-rep: shells, faces, loops, edges, vertices |
| 144, 142 | trimmed surface and curve on a surface |
| 143, 141 | bounded surface and boundary |
| 108, 118, 120, 122, 128, 190, 192, 194, 196, 198, 116, 123 | surfaces |
| 100, 102, 104, 110, 126 | curves |
| 124, 308, 408, 314 | matrices, subfigures, colour definitions |

## Decisions

* **Own tessellator, not `truck`.** The kernel is fed through a STEP table;
  IGES brings other entities, analytic surfaces and trimming curves. A face is
  triangulated in the parameters of its surface (ear clipping, as for Creo
  parts) and interior edges are halved until they lie within 0.1 % of the model
  size of the surface. Edges of a solid are sampled once for both faces, so a
  solid comes out closed. Curves in the parameter plane do not count for the
  model size: OpenCASCADE writes those of a sphere in degrees, up to 360.
* **Curves in space first.** A trimming curve in space is projected onto the
  surface; the curve in the parameter plane is used only where there is none.
* **Model space is shown.** The model space scale (global parameter 13) is not
  applied: the coordinates are the model, in the unit of parameters 14 and 15.
* **Partial is said.** Faces that are not read are counted ("partial preview:
  N of M faces").
* **Names are left out,** as for STEP: the preview mesh carries no names of
  parts for any format.

## Not read

Offset surfaces and curves (130, 140), parametric spline curves and surfaces
(112, 114), CSG solids (150–184), copious data (106), arrays of subfigures
(412, 414), names (406 form 15, entity labels), the compressed and binary
forms.
