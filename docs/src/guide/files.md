# Files, versions and 3D preview

## Versions and rollback

Every upload of a file name is a new **version** with an optional comment
(the **?** next to *Version* says it in one sentence; versions are the history
inside a [revision](glossary.md)). The SHA-256 of a version is in the tooltip
of its version number and under *⋯ → Copy SHA-256*.
The revision page lists the version history of every file; any version can
be downloaded (`name.v2.ext`), previewed, or **restored** – a rollback that
stores the old content as a new version, so history is never rewritten.

**Large result files.** A file can be set to *keep only the latest version*
(*⋯ → Keep only the latest version*, while you hold the check-out): older
versions are then removed after a grace period (default 7 days) as long as the
revision is in work – released revisions keep all of their versions. See
[Data retention](../admin/operations.md#data-retention).

The vault is content-addressed (SHA-256): identical files are stored once,
and `teamcraft vault check --verify-hashes` proves that nothing was altered.

## File formats

TeamCraft stores files of any type and recognises the native and exchange
formats of the common CAD, BIM, 3D and electronics programs – see
[Supported file formats](../reference/formats.md). Recognised files are
labelled with program and kind, get their registered content type, are
searchable by program (*Items → CAD program*) and, where readable, scanned
for the files they reference.

### Preferred CAD program

When a part is kept in several CAD programs – an NX model next to a
SOLIDWORKS and an Inventor copy, say – choose your program under *Account →
Preferred CAD program*. On the revision page, in the detail pane of the vault
explorer and in the Files tab of the desktop app, the native files of the **other** programs then move into a collapsed
group below the list, e.g. *2 files in other CAD formats (SolidWorks, Inventor)*; one click opens it.

* A family is everything one program writes natively: for NX its parts,
  assemblies, drawings and simulation files (`.prt`, `.sim`, `.fem`, `.afm`);
  for Creo also its neutral and Creo View files; for CATIA also CGR and 3D
  XML. The families: SolidWorks, NX, Solid Edge, Inventor, Fusion, AutoCAD (DWG), Creo, CATIA, SpaceClaim, FreeCAD,
  SolidCraft, Rhino, Alias,
  OpenSCAD, Revit, Navisworks, MicroStation, Archicad, SketchUp, Blender,
  Maya, 3ds Max, Cinema 4D, Modo, Houdini, KiCad, Altium, Eagle and SEE
  Electrical.
* Neutral and exchange formats are never collapsed: STEP, IGES, Parasolid,
  JT and PLM XML, DXF, meshes (STL, 3MF, 3DS, …), visualisation formats,
  point clouds, IFC, Gerber, simulation decks and results, documents and
  images.
* Only a revision that has at least one file of your program is grouped;
  any other revision lists its files as before.
* It is display only and personal: nothing is hidden from the search,
  downloads, *Pack and Go*, the REST API or other users. The default, *All
  CAD programs alike*, keeps the plain list. The REST API returns the setting
  as `preferred_cad` on `GET /api/v1/me` and each file's family as
  `format_info.family`.

## 3D preview

Meshes, point clouds, STEP and IGES models open in a WebGL viewer in the browser
and in the desktop app. Drag to rotate, wheel or pinch to zoom, arrow keys to
turn, double-click to reset; the *Z up* toggle switches the convention
(pressed: Z up, not pressed: Y up). A model opens fitted to the view; *Reset
view*, double-click and *Z up* fit it to the view again.
**Panning** (moving the model sideways): right or middle drag, Shift or Ctrl +
drag, both buttons held, two fingers on a touch screen, or Shift + arrow
keys; *Reset view* centres the model again. Which button rotates and which
pans is the **mouse setting** below the view, kept per browser and app:

| Setting                                    | Rotate             | Pan                                     |
|--------------------------------------------|--------------------|-----------------------------------------|
| *Left drag rotates · right or middle pans* (default) | left drag | right or middle drag                  |
| *Right drag rotates · middle pans*         | right or left drag | middle drag                             |
| *Middle drag rotates · Shift + middle pans* | middle or left drag | Shift + middle drag, right drag        |
| *Middle drag pans · Shift + middle rotates* | Shift + middle or left drag | middle or right drag           |

Shift or Ctrl + left drag and a drag with both buttons always pan.

Rounded faces are shaded smooth, and an edge stays sharp where two triangles
meet at more than 35°. The first list below the model chooses *Shaded*,
*Shaded with edges*, *Wireframe* (those sharp edges over a faint body) or
*Transparent*. Where the preview has colours of the CAD file, a second list
switches between them and a neutral colour; simulation results keep their
colour scale. Both choices are kept in the browser, the desktop app has its
own. The smooth shading and the edges are computed in the browser and appear a
moment after a large model. Up to 6 million triangles
(each part counted once) are smoothed; in a larger assembly the parts with very
many triangles for their size stay flat and without edges, as does the whole
model when the graphics card cannot take the data. Smoothing pauses while the
view is moved. The colours can differ from the CAD program: of an Inventor
file the colours of parts and of single faces are read, not those given in an
assembly or a design view, nor textures and decals.

Below the model, *Section X / Y / Z* cuts it open along a plane: the slider moves the
plane through the model (its position is shown in model units), *flip* keeps
the other side – for a look inside housings and assemblies. *Measure* picks
two points on the model (click, don't drag) and shows their distance and its
X, Y and Z parts in model units; the decimal places (0–6) are remembered in
the browser and apply to the section position too. Measured points are on the
visible surface, so a section shows inner distances such as wall thickness. The
face under the pointer lights up, the two picked faces stay lit (orange, then
violet) and the distance of the two points is written on a line between them in
the view, marked *(mesh)*; between two parallel flat faces it is their distance.
Lengths are in millimetres for Inventor files. Finished measurements stay in the
view and are listed below it, each with *Copy* and *Delete*; *Delete all*
removes them. *Escape* drops the running selection. Where the exact data of a
part has them, its edges, corners, edge midpoints and circle centres can be
picked too. A very large face is
not lit, only the point is marked. For one picked face of an Inventor part its
exact size from the CAD file stands at the point, marked *(CAD)*. In an Inventor part *Measure* also knows the
[exact dimensions](#exact-dimensions-of-inventor-parts). *Compare with …* (on the preview page, when
there is something to compare)
lays another version of the file – or the file of the same name in another
revision of the item – over the model as a translucent red ghost: red shows
where the other model sticks out, so added and removed material is visible at
a glance; sections and measuring work on both.

**Design views of Inventor assemblies:** an Inventor assembly with design
views (*View representations*) has a *Design view* list in the toolbar on the
view, in the browser and in the desktop app. It starts with the view that was
active when the file was saved, marked *(active)*; another view shows the
assembly without the components that view hides, also inside sub-assemblies.
*[Primary]* is Inventor's own view that hides nothing. A sub-assembly shows the
design view the chosen one sets for it, otherwise everything. The BOM does not
change – design views only change what is visible. Many assemblies of older
Inventor releases show only the view active at the last save, without the
list.

The preview of an Inventor assembly with several **model states** shows the one
that was active when the file was saved: suppressed components are left out,
and every component has the state the assembly gives it. The BOM counts the
same. A list beside the design views switches to another model state (the chosen
design view stays); it is there only when the file has more than one. The API
takes `?model_state=` ([API](../reference/api.md)), and **Open in…** of the
desktop app offers the states too. Components can be in another place from state
to state. Those of the state active at the last save are exact; of another
state they are where they were when it was last used, and Inventor may move
some when it is activated – a line below the viewer says so. A part whose shape in its model state cannot
be read is drawn as last saved. The `[Primary]` shape of a part with several
states is taken from its main document, which is sure only when the file says
that `[Primary]` was active at its last save. A sub-assembly may also not offer the state
asked of it. Where the shape may be wrong, the line below the viewer
says **N components may be shown in another model state**. Is the table of
model states of an assembly not readable, the BOM from the CAD file has no
quantities for it rather than wrong ones.
In the desktop app, *Which components may be shown in another model state?*
below the viewer names them, the same ones together (*3 ×*), each with a link
to its item; at most 100 are listed.

*Add note* pins a note to a point of the model for a design review: click
the point, write the note. Notes belong to the shown version of the file,
appear as blue points with a list below the model, and everyone who may read
the file sees them and adds their own – also viewers. A note is removed by
its author or an administrator; adding and removing are recorded in the
revision's history (`annotation.add` / `annotation.remove`). The REST API
has the same notes under `/api/v1/file-versions/{id}/annotations`.

| Previewed           | Formats                                                                                                                                                |
|---------------------|--------------------------------------------------------------------------------------------------------------------------------------------------------|
| B-rep (tessellated) | STEP (`.step`, `.stp`, `.p21`), IGES (`.igs`, `.iges`; solids and surfaces)                                                                                          |
| Native CAD          | NX parts (`.prt`), SOLIDWORKS parts (`.sldprt`, 2015+), Inventor parts (`.ipt`) – the tessellation stored in the file; their assemblies from the parts |
| Native CAD          | CATIA V5 parts (`.CATPart`) – the visualisation data stored in the file; products (`.CATProduct`) from the parts                                       |
| Native CAD          | Rhino models (`.3dm`) – the meshes stored in the file, SubD objects refined from their control net                                                     |
| Native CAD          | SketchUp models (`.skp`, SketchUp 3 to today) – their faces, components and groups in place                                                            |
| Native CAD          | Creo parts (`.prt.N`) – tessellated from the exact faces stored in the file; assemblies (`.asm.N`) from the parts                                      |
|                     | Fusion designs (`.f3d`) – the display mesh Fusion stores                                                                                               |
| Visualisation       | JT (`.jt`): JT 10 parts and whole assemblies, placed; JT 9 as NX writes it                                                                             |
| Meshes              | STL, OBJ, PLY, OFF, 3MF (incl. components), AMF, glTF / GLB, 3DS                                                                                       |
| Point clouds        | PTS, XYZ, LAS (uncompressed), E57 (every scan placed by its pose, colour or intensity), PLY and OBJ without faces                                      |
| Simulation results  | VTK (`.vtk`), VTU, VTP, CalculiX FRD – coloured by result fields                                                                                       |

The server converts a file **once**, in a separate process with a time limit,
and caches the result next to the vault; uploads start the conversion in the
background so the first viewer does not wait. Everything is pure Rust: STEP
is read and tessellated with the [truck](https://github.com/ricosjp/truck)
B-rep kernel (or from the tessellated geometry of AP242 files), the mesh
readers are part of TeamCraft. *Export STL* (in the toolbar on the view) saves the shown triangles, e.g.
for 3D printing; it is not offered for simulation results with a result field (STL keeps only the
shape) – download the result file instead. *Z up* switches between Z-up and Y-up models (a toggle
button, pressed while Z is up). The same conversion computes the shape signature of the
[similar part search](similar-parts.md).

While the model loads, the canvas says so, and when there is nothing to show
the reason appears **on the canvas** (and in the line below it) – in the web
UI and in the desktop app alike: the server's conversion error (for example a
damaged or unsupported file), an empty, cut-off or invalid model, a graphics
driver without WebGL 2 or one that could not compile the shaders, a model too
large for the graphics memory, or a 3D view the graphics driver stopped (WebGL context lost). A preview never ends as a
silently empty canvas.

When a STEP preview shows only part of the model, the line below the viewer
says **partial preview: N of M faces** – the missing faces use geometry the
kernel cannot tessellate. Details: [STEP in the 3D preview](../reference/formats.md#step-in-the-3d-preview).
IGES files say the same for entities the preview does not read ([IGES in the
3D preview](../reference/formats.md#iges-in-the-3d-preview)); their names are
not shown.

The preview of an assembly takes every part once and draws it wherever it is
used. The different parts together may have 8 million triangles, and all
occurrences together 30 million. Above that, the parts with the fewest
triangles are shown first, and the line below the viewer says **N of M parts
shown – the assembly is too large for the preview**. Parts whose file could not
be converted are counted there too (**N parts could not be converted**). Both
counts cover the components found in TeamCraft; components that are not in
TeamCraft are not counted. *Export STL* writes every occurrence shown; it is
not offered above 15 million triangles. A desktop app of an older version gets
every occurrence written out and shows at most 8 million triangles in all.

Point clouds with more than 3 million points are thinned out evenly (over all
scans of an E57 file); the line below the viewer then says **thinned for the
preview from N points**. An E57 file whose page checksums do not match is
refused with a message instead of being shown wrong. Details:
[E57 in the 3D preview](../reference/formats.md#e57-in-the-3d-preview).

Simulation results show the outer surface of the mesh with a colour scale (viridis), the range of the field above the
canvas and, when the file has
several fields, a selector – see [Simulations](simulation.md#results-in-3d).

### 3D mouse

A 6-axis controller (SpaceNavigator, SpaceMouse and the other devices of the
[research page](../research/3d-mouse.md)) moves the 3D viewer: push the cap to
move the model, pull or push it to zoom, tilt and twist it to turn the model.
Mouse, touch and keyboard work as before, and without a device nothing moves.
**Not yet tried with a real device** – please report what moves the wrong way.

* **Browser:** needs WebHID (Chrome, Edge; Firefox and Safari have none, and the
  button is hidden there). Click **Connect 3D mouse** above the model and pick
  the device once. An installed vendor driver may keep the device to itself
  (not checked).
* **Desktop app:** see [Desktop](desktop.md#3d-mouse).
* **Settings** (web: *Account → 3D mouse*; desktop: *Settings → 3D mouse*): on or
  off, speed, per axis invert and speed, whether the view turns around its
  centre or around the model point in the middle of the view (marked with a
  small ball while turning), and *Stop zooming in at the model*.
* **Buttons:** two-button devices: left = fit, right = the next of iso, front,
  top, right. Devices with view keys: *Fit*, *Top*, *Right*, *Front* and *ISO*
  (Pro models: *Menu* shows iso). *Reset view* also undoes a sideways roll.

### Parts as STL files

*Export STL* in the viewer saves the triangles you see. For printing, the
server makes an STL file of a part in a precision you choose (#608): with
*Export STL…* on the [page of a person](desktop.md#the-page-of-a-person) in
the desktop app, or with `GET /api/v1/files/{id}/stl`
([REST API](../reference/api.md#a-part-as-an-stl-file)).

* **STEP parts** are tessellated anew with the **deviation** of the export:
  the largest distance between the triangles and the real surface, 0.001 to
  10 mm, 0.01 mm unless you say otherwise. There is no second setting for the
  angle between neighbouring triangles, as slicers offer it: the kernel only
  knows the distance. Small radii get smoother with a smaller deviation.
* **All other parts** – meshes and native CAD files (Inventor, SOLIDWORKS, NX,
  CATIA V5, Creo, Fusion, …) – are exported with the triangles of their 3D
  preview. The deviation does not change them; add a STEP export next to the
  native file for a finer STL.
* The file is a binary STL **in millimetres**. The length unit set for the
  file (see [Mass properties](mass-properties.md)) counts first, then the unit
  a STEP file names, then the usual one of the format (metres for glTF,
  millimetres for all others).
* A hollow inside a solid stays a hollow.
* **Not exported:** assemblies, point clouds, simulation results, and STEP
  parts with faces the kernel cannot tessellate – the export would have holes.

The conversion runs like that of a preview: in the isolated process with its
time and memory limits, once per file content and deviation. Whoever may see
the 3D preview may export the part; the export is a download in the
[read log](../admin/permissions.md#interface-switches-and-the-read-log-need-to-know-steps-3-and-4)
of a restricted group.

### Exact dimensions of Inventor parts

The 3D preview consists of flat triangles, so a distance between two clicked
points is only as good as the clicks. In an Inventor part (`.ipt`) *Measure*
also names what stands in the CAD file, marked *from the CAD file*:

| Click                         | Shown                                                        |
|-------------------------------|--------------------------------------------------------------|
| into a bore, on a pin         | diameter, and the length when both ends are cut off straight |
| on a fillet, a cone, a ball   | radius, full angle, diameter                                 |
| on two parallel faces         | their distance                                               |
| on two parallel bores or pins | the distance of their axes                                   |
| on a bore and a face          | the distance of the axis from the face                       |
| on two that are not parallel  | the angle between them (up to 90°)                           |

Edges, corners, edge midpoints and circle centres of the face under the pointer
can be clicked as well; a mark shows what a click takes. A value from the CAD
file has up to three decimals unless you chose a number of them; zeros at the
end are left out.

The distance of the two points follows as before, marked *measured on the
mesh*. Where there is no exact dimension you see only that one:

* on free-form surfaces, and on strips of a cylinder that are nearly flat (many
  radii would fit);
* when the exact shape in the file is not the one of the 3D preview. The line
  below the view says why. Saving the part again in Inventor often helps;
* when the dimensions are about another version of the file than the one shown;
* in other formats than those of Inventor.

The exact dimensions are read when *Measure* is switched on for the first time,
so showing the part does not wait for them. In an assembly they are read when
you first click a part, which can take a moment; until then the values are
those of the mesh.

### Inventor parts as STEP files

*Export STEP* in the viewer (*Export STEP…* in the desktop app) saves an
Inventor part (`.ipt`) as a STEP file for another CAD program. **Nobody needs
Inventor for it**: the server reads the exact shape that Inventor stored in the
file. Cylinders stay cylinders and radii stay exact, unlike in an STL file.

* The file is AP214 in millimetres and holds the solid bodies: no colours,
  sketches, features or surface bodies.
* The server compares the exact shape with the 3D preview first, face by face:
  the surface and its border. When they differ, or when the part has no closed
  solid, there is **no file but the reason**. So you never get another shape
  than the one on the screen. Saving the part again in Inventor often helps;
  otherwise export it there.
* **Model states:** the preview and the STEP file show the state the part was
  last saved in. If that was not *[Primary]*, or the file does not say which
  one it was, a note over the viewer says so (the desktop app shows it after
  saving), and the file is called `bracket (model state as saved).step`.
  TeamCraft cannot name the state. To export *[Primary]*, activate it in
  Inventor and save the part.
* **The same body twice:** a part can hold one body more than once in exactly
  the same place, which nobody sees on the screen. The STEP file then has it as
  often, says so in a note, and is called `bracket (same body more than
  once).step`: other programs would count its volume more than once.
* Other formats and assemblies are not exported this way.

Like an STL file it is made in the isolated preview process, kept in the
cache, and recorded as a download in the read log of a restricted group. REST
API: [`GET /api/v1/files/{id}/step`](../reference/api.md#an-inventor-part-as-a-step-file).

## 2D preview of DXF drawings

A DXF file has a *2D view* on the revision page, in the vault explorer and, in
the desktop app, in the *2D viewer* tab (and *2D* in the *Files* tab). Drag to
pan, wheel to zoom at the pointer, double-click or *Fit to view* to see the
whole drawing, and switch layers on and off with their boxes (the keyboard works
too: arrows, + and -, 0).

Above the drawing you see what TeamCraft could measure: the unit of the file,
the size and, for a flat part with closed contours, the area inside the outer
contour (holes are not subtracted), the total cut length and the number of
contours. A value that is not certain is not shown, and a line of text says why
(no unit in the file, entities that are not shown, an open or crossing contour,
dimensions in the drawing). Check the numbers against your CAD program before
you order from them; details in
[Supported file formats](../reference/formats.md#dxf-in-the-2d-preview).

## Board files (Gerber and drill files)

Gerber layers and Excellon drill files have the same *2D view*. A revision that
holds some also has **Board view** at the head of its *Files* list: all layers
on top of each other in fixed colours, each switched on and off with its box,
with the board size, the number of copper layers, holes and slots. It says when
no outline or drill file is among them, or when a layer is not recognised by its
attributes or name. Upload the Gerber and drill files of one fabrication data
set to one revision. Check sizes and holes in your CAD program before you
order; see
[Supported file formats](../reference/formats.md#gerber-and-drill-files-in-the-2d-preview).

## Previews of native CAD files

**At the top of the revision page** (#412) stands the picture of the
revision's main model next to the title block: the preview image of a native
file – the assembly before the part before a model file (NX, Fusion …)
before the drawing, the first by name when there are several. A click opens
its 3D view (or the picture itself when the file has no 3D preview).
Revisions with only neutral files (STEP, PDF) show no picture there.

**In the lists** (#420) the same picture heads each row: the item list and
its search results, the vault explorer and, in the desktop app, Home
(*Files*, *All items*, *Structure*) and the search. A stand-alone JT file
comes after the native files. A revision with only neutral files (STEP, STL,
glTF …) has no list picture yet, even when it has a 3D view: rendering one
from the 3D preview is left as a follow-up. The list answer names the picture of every row
(one query for the whole page, never one per row); the images load lazily,
only for the rows in view, and are cached by the file's content hash (ETag,
a repeated request answers *304 Not Modified*; not for an assembly whose
picture is put together from its parts, which changes with them). A row without a picture
keeps its place and shows nothing (web) or the type icon (desktop). The
picture of a revision on its own is `GET /revisions/{id}/thumbnail` (web)
and `GET /api/v1/revisions/{id}/thumbnail` (REST API) – 404 when it has
none or when the revision is in a project group the caller may not read.

Native CAD files (Inventor, Solid Edge, SolidWorks, NX, Creo, CATIA, …) are
proprietary; TeamCraft does not build its preview from their exact geometry (see
[Research: previews of native CAD files](../research/cad-previews.md)).
The exceptions are **NX**, **SOLIDWORKS**, **Inventor**, **CATIA V5** and **Creo**. The first four save a tessellation
of every part into the file: NX
in a documented format (JT 9), SOLIDWORKS (2015 and later) as the display
lists it draws the part with, Inventor as the triangle lists of its graphics
segment, and CATIA as the visualisation data it draws on screen (see
[Research: 3D preview of CATIA V5 parts](../research/catia-cgr-preview.md)).
Creo stores no tessellation, but its exact faces with every edge already
sampled; TeamCraft triangulates those faces itself – planes, cylinders,
cones, tori, spline, fillet and ruled faces (see
[Research: 3D preview of Creo parts](../research/creo-brep-preview.md)),
and puts Creo assemblies together from their parts (see
[Research: 3D preview of Creo assemblies](../research/creo-assembly-preview.md)).

TeamCraft shows that tessellation in the 3D viewer, refined along the
exact surface normals stored with it, so round faces stay round.

An **assembly** of NX, SOLIDWORKS or Inventor and a **CATIA product** are
put together from their part files.
Check the parts in, under their file names, either in the assembly's
revision or as items of their own. The assembly then shows every component
in its place, sub-assemblies included (see
[Research: 3D preview of NX parts](../research/nx-jt-preview.md),
[3D preview of SOLIDWORKS files](../research/solidworks-display-preview.md),
[3D preview of Inventor files](../research/inventor-display-preview.md)).

A CATIA product stores no file names, only an id of each component's
document. TeamCraft finds the component among the CATIA files of the
product's revision by that id, whatever the file is called now; a renamed
or copied part is still found. Otherwise it looks for
`<part number>.CATPart` (or `.CATProduct`) by name, as above (see
[Research: 3D preview of CATIA V5 products](../research/catia-product-structure.md)).
Keep parts whose part number differs from their file name in the
product's revision.

These components are left out:

* components that are not in TeamCraft;
* NX components on layers the assembly hides;
* SOLIDWORKS components that are suppressed or hidden;
* Inventor components that are hidden or suppressed in the assembly.

CATIA products show hidden components, too: TeamCraft does not recognise
them yet.

**Rhino** models (`.3dm`, Rhino 1 to 8) are shown from the meshes Rhino
saves with them: mesh objects, the render meshes of polysurfaces and
extrusions, block instances in their places; SubD objects are refined
from their control net. Hidden objects and hidden layers are left out. A
model saved without render meshes (*Save Small*, or very old files) has
no 3D preview and shows the picture Rhino stored instead (see
[Research: 3D preview of Rhino models](../research/rhino-3dm-preview.md)). **Fusion** designs (`.f3d`) carry the
triangles Fusion draws on screen;
TeamCraft shows them, refined the same way (see
[Research: 3D preview of Fusion designs](../research/fusion-ogs-preview.md)).

**SketchUp** models (`.skp`, SketchUp 3 to the current version) open in the
3D viewer as well: SketchUp stores plain polygons, so TeamCraft triangulates
the faces (holes included) and places every component and group, nested ones
too, in millimetres. Hidden faces, hidden components and everything on a
hidden tag (layer) are left out; colours and textures are not shown. A file
with only edges and no faces keeps its stored picture (see
[Research: 3D preview of SketchUp models](../research/sketchup-preview.md)).

For the rest TeamCraft shows what other PLM systems show:

* **JT files** (`.jt`, version 10) carry parts and assembly in one file:
  the 3D preview shows every instance in its place, and the file's picture
  is rendered from it (see
  [Research: 3D preview of stand-alone JT files](../research/jt10-preview.md)).
* **A picture of the 3D preview** for NX, SOLIDWORKS and Inventor parts and
  assemblies, CATIA parts and products, Creo parts and assemblies, Rhino and SketchUp models and Fusion
  designs. It replaces the image stored in the file and is a 512 × 512 PNG
  with a transparent background, drawn once and cached. An assembly's
  picture is drawn again when one of its parts changes. Drawings, and
  assemblies none of whose parts are in TeamCraft, keep the stored image.
* **The preview image stored in the file.** Inventor drawings and
  presentations (`.idw`, `.ipn`), Solid Edge (`.par`, `.psm`, `.asm`, `.pwd`, `.dft`), NX assemblies and drawings
  (`.prt`, a JPEG), SolidCraft designs (`.sc`, the picture SolidCraft keeps in the
  design when it was saved with its model – shown only while it still belongs to the
  saved design) and
  SolidWorks files (up to 2014 in their OLE container, from 2015 on in a
  compressed section that TeamCraft inflates) carry a picture the CAD program wrote when saving. It
  appears next to the file on the revision page and in the desktop app (`GET /api/v1/files/{id}/thumbnail`). Only the
  image is read; files saved
  without one simply show none.
* **3D from a STEP export.** Attach a STEP export next to the native file.
  The desktop app on Windows creates it with your own Inventor or Solid Edge
  – the *STEP* button in the workspace or the option at check-in, like the
  CAD add-ins of other PDM systems. It uses your licence (student licences included, within their
  terms); TeamCraft contains no Autodesk or Siemens software.
  SolidCraft designs are exported on every system through SolidCraft's own
  command-line tool (`solidcraft-cli`), when SolidCraft is installed.

## Full-text search

The item search ranks matches in numbers, names, materials, descriptions and
file names, and in the text inside STEP and IGES files (product names,
authors, organisations), plain-text files (with their decimal numbers), the
text layer of PDF reports, the text of HTML reports (table rows as lines;
scripts, styles and hidden elements skipped) and the design properties of
SolidCraft designs (see below). PDFs and HTML files are read in an
isolated child process with size, time and memory limits; scanned PDFs have no
text layer (there is no OCR).

### Suggestions while you type

The search field at the top (`/`, `Ctrl+K` or `⌘K` in the browser, `Ctrl+F` or
`⌘F` in the desktop app) suggests items as you type, from 2 characters: up to
10 items you may read, each with its preview picture, revision, state and
group. The exact item number comes first, then numbers and names that start
with the text (or a word of the name that does), then the other matches (the
description, an attribute or a file name – the file is named). Click a row,
or choose it with ↑/↓ and Enter, to open the item; Enter without a chosen row
runs the full search, as before; Esc closes the list. The *Add component*
picker of the BOM uses the same suggestions.

### Typing errors

From 4 characters on, the search also finds items whose number or name is
*similar* to the text – a letter missing, added or swapped: `brackt` finds
*Bracket*, `gegenrole` finds *Gegenrolle*, but `bolt` does not find *Belt*.
They fill up the suggestions after the matches, marked *Similar number or
name*, and when the item search finds nothing for a text without other
filters, the list offers them as *Did you mean one of these?* (up to 25). The
measure is the trigram word similarity of PostgreSQL's `pg_trgm`: at least
half of the three-letter pieces of the text must appear in one place of the
number or name. Descriptions, attributes and file names are not compared this
way.

## Design properties of SolidCraft designs

SolidCraft keeps *design properties* in every design: project, part number,
revision, author, organisation, description and licence. TeamCraft reads them
when a `.sc` design is uploaded or checked in (ZIP and JSON designs; only
these text values, each cut at 500 characters – other tools' data and values
that are not text are left out) and stores them with the file version:

* They are listed under the file name on the revision page and in the desktop
  app (*Part number BR-7731 · Revision B · Description Mounting bracket …*),
  and returned as `properties` with the file in the REST API.
* They are found by the full-text search, like the text inside other files.
  Only the current version counts.
* When the part number differs from the item number, the revision from the
  revision code, or the description from the revision's name (and its
  description), the revision page (web and desktop app) shows a notice *Design properties differ
  from this revision*. Case and runs of spaces do not count. The notice is
  worked out on every view, so it disappears as soon as the revision or the
  design is changed. Nothing is changed automatically – edit the revision, or
  the design (the desktop app can write the item number and revision into
  it).
* A new item created with a design and no name takes the design's
  description as its name; with a name but no description, the description
  is filled in. In the desktop app, *New item* from local files (also
  *Create items…* of the worklist) and *Import a CAD folder* fill an empty
  description the same way (the name stays the file name).

A design whose document cannot be read (an unknown container, a damaged
archive, a document above 16 MiB) is stored like any other file, without
properties. Designs stored before TeamCraft read the properties get them with
their next version. The properties come from the file and are data – they
are not the item's attributes.
