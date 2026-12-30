# Supported file formats

TeamCraft accepts files of any type. The formats below are **recognised**:
labelled with program and kind, searchable by program, delivered with their
registered content type. **3D** marks the formats the preview shows; **refs** the formats scanned for referenced files.
The complete, current
list is on every server at `/formats` and `GET /api/v1/formats`
(source: `src/cadformat.rs`).

## Mechanical CAD (native)

| Program                      | Extensions                                                                                                                   |
|------------------------------|------------------------------------------------------------------------------------------------------------------------------|
| SolidWorks                   | `.sldprt` `.sldasm` (refs) `.slddrw` (refs), templates `.prtdot` `.asmdot` `.drwdot` `.slddrt`, `.sldlfp` `.sldblk`          |
| Siemens NX                   | `.prt` (parts, assemblies and drawings, refs), `.sim` `.fem` `.afm`                                                          |
| Siemens Solid Edge           | `.par` `.psm` `.asm` (refs) `.pwd` `.dft` (refs)                                                                             |
| Autodesk Inventor            | `.ipt` `.iam` (refs) `.idw` (refs) `.ipn` `.ipj`                                                                             |
| Autodesk Fusion              | `.f3d` `.f3z` (refs) `.f2d`                                                                                                  |
| AutoCAD                      | `.dwg` `.dxf` `.dwt`                                                                                                         |
| PTC Creo                     | `.prt` `.asm` (refs) `.drw` (refs) `.frm` `.lay` `.sec` `.mfg` `.neu` `.pvz` `.pvs`; iterations `name.prt.7` become versions |
| CATIA V5                     | `.CATPart` (3D) `.CATProduct` (3D) `.CATDrawing` (refs) `.cgr` `.CATAnalysis` `.CATProcess` `.CATMaterial` `.3dxml`          |
| Ansys SpaceClaim / Discovery | `.scdoc`                                                                                                                     |
| FreeCAD, OpenSCAD            | `.FCStd`, `.scad`                                                                                                            |
| SolidCraft, FieldCraft       | `.sc` `.solidcraft`, `.fieldcraft` – see [FieldCraft and SolidCraft](interop.md)                                             |
| Rhino, Alias                 | `.3dm`, `.wire`                                                                                                              |

SketchUp models (`.skp`) of SketchUp 2021 and later are a ZIP archive behind
a UTF-16 header; `src/mesh/sketchup.rs` reads its `model.dat`, a tree of
tag–length–value records (vertices, edges, faces with their loops, component
definitions, instances with a 13-value transform, layers), triangulates every
face with an earcut port (`src/mesh/earcut.rs`, holes and loops touching
themselves included), places nested components and groups (up to 32 levels,
mirrored ones with reversed triangles) and converts inches to millimetres.
Hidden faces and instances, hidden layers and image entities are left out.
Files of SketchUp 3 to 2020 (one MFC object stream) are read by the Rust
port of OpenSKP (MIT), vendored unchanged in `vendor/openskp`, and placed and
triangulated the same way. The thumbnail is rendered from the 3D preview.

NX parts (NX 1980 and later) are read through their stream container (`SPLMSSTR`, `src/nxpart.rs`): the referenced
component files come only from
its reference streams (not from the save history), the preview image from
`/Root/images/preview`, and the 3D preview of parts from
`/Root/FastLoad/JT`: a JT 9 file whose finest level of detail (topologically compressed tri-strip sets,
`src/mesh/jt.rs`) is refined
along its stored surface normals up to 3 × 3 (`src/mesh/pn.rs`, at most
about 500 000 triangles) and shown in millimetres. Assemblies carry no
such stream: their 3D preview is put together from the previews of their
part files (`src/nxasm.rs` reads the components and placements from
`/Root/FastLoad/Structure`, `src/services/assemblies.rs` places the parts).
Components are found by file name, like file references – in the
assembly's revision first, otherwise in the latest revision of another
item – and sub-assemblies are followed up to 8 levels deep; components
that are not in TeamCraft are left out, and so are components on a layer
the assembly's layer settings hide (read from `/Root/UG_PART/UG_PART`), as
in NX. Drawings have no 3D preview.

Stand-alone `.jt` files (PLM visualisation, exports of NX, CATIA,
Creo):

- **JT 10** (`src/mesh/jt10.rs`) carries parts and assembly in one file. The
  scene graph (an LZMA-compressed segment) gives every shape occurrence with
  its transform, the units of the model and the nodes NX marks hidden (section and trace-line geometry). Each shape's
  finest level of detail is
  decoded with the JT 9 topology coder plus the newer integer codecs, its
  hash checked, refined along the stored normals within the same budget as
  NX parts and placed per instance.
- **JT 9** with topologically compressed triangle LODs, as NX writes them:
  an assembly (several shapes, or a placed one) is put together through its
  scene graph like JT 10 – the JT 9.5 field widths (`I16` versions, `F32`
  transforms), zlib instead of LZMA, metres unless the file names its units;
  a single part goes through the reader of NX parts as before.
- Other versions report their version. Not read: files that keep their parts
  in other `.jt` files ("shattered"), colours, PMI and the B-rep segments.

SOLIDWORKS files from 2015 on are read through their section container (`src/swpart.rs`). The 3D preview of a part is
the display tessellation
SOLIDWORKS stores in `Contents/DisplayLists` (`src/mesh/sw.rs`):

- each face is stored as triangle strips with a unit surface normal per
  vertex;
- the per-face vertices are welded on a 1 µm grid;
- the result is refined along the normals like NX parts and shown in
  millimetres.

An assembly is put together from the previews of its part files. The
placements come from the component tree `swXmlContents/COMPINSTANCETREE`
(`swpart::placements`), using the configuration that was active when the
file was saved, with sub-assemblies resolved. Suppressed, hidden and
virtual components are left out, and components are found by the file
name of their stored path. Files saved before 2015 (OLE compound files) and
drawings have no 3D preview.

CATIA V5 parts (`.CATPart`, container `V5_CFV2`) are previewed from the
visualisation data CATIA saves with them (`src/mesh/catia.rs`). That data is
the container `CATCGRCont`, a `V5_CFV2` document nested in the file; its
scene graph holds one uncompressed mesh per body. The reader takes:

* the vertices in millimetres, stored with prefix sharing;
* the exact surface normals of the curved faces;
* the triangle lists, strips and fans of each B-rep face.

The mesh is refined along the stored normals like an NX part. A part saved
without visualisation data has no 3D preview, nor do drawings. Details are in
[Research: 3D preview of CATIA V5 parts](../research/catia-cgr-preview.md).

CATIA V5 products (`.CATProduct`) are put together from their parts (`src/catprod.rs`, `services/assemblies.rs`). A
product names no files.
The object stream of its container `CATProdCont` holds per instance:

* the part number and the instance name (`_InstanceName`);
* a link to the UUID of the referenced document's `CATProdCont`, which
  every CATIA file lists in the container table at its start;
* the placement (`_Position`): X, Y and Z axis and origin in millimetres.

A component is the CATIA file of the product's revision (or a file found by
name) with that UUID, otherwise `<part number>.CATPart` or `.CATProduct`.
Sub-products are entered, hidden components are not recognised yet. Details
are in
[Research: 3D preview of CATIA V5 products](../research/catia-product-structure.md).

Rhino models (`.3dm`, versions 1 to 8) are read as openNURBS archives (`src/mesh/rhino.rs`): nested chunks, the object,
layer, block-definition
and settings tables. The 3D preview shows what Rhino stored for display –
mesh objects, the render meshes of polysurfaces (one per face, welded at
1 µm), the mesh cache of extrusions (Rhino 6 and later) and the quantised
meshes of Rhino 1 files – and refines SubD objects, which store only their
control net, by Catmull-Clark subdivision (crease edges and corners kept,
up to about 200 000 quads per SubD) onto the limit surface. Block
instances place the objects of their definition with the stored 4 × 4
transform (nested up to 8 levels). Hidden objects, objects on hidden layers
and block-definition objects themselves are left out; coordinates are
converted from the model unit to millimetres. Polysurfaces, extrusions and
NURBS surfaces saved without render meshes, curves, points, annotations,
linked blocks and colours are not shown; such a model keeps the preview
bitmap Rhino stored as its thumbnail.
Fusion designs (`.f3d`) are ZIP archives whose entries are mostly
compressed with Zstandard (read by `src/fusion.rs` with the pure-Rust
`ruzstd`, sizes capped and checked against the stored CRC-32). Their 3D
preview is the display scene Fusion stores for fast opening (`OGS.BlobFolder/OGS/DefaultScene/world` and
`stream_mesh_NNN`,
`src/mesh/f3d.rs`): the triangles of every body face, welded per body,
refined along their stored normals like NX parts and converted from
centimetres to millimetres. Sketches, edges, dimensions and work geometry
are left out. The thumbnail is rendered from the 3D preview; a file
without a display scene shows `Previews/big.png`, the image Fusion
stored. The exact B-rep (ShapeManager `.smb`) is not read. See
[Research: 3D preview of Fusion designs](../research/fusion-ogs-preview.md).

Inventor parts and assemblies are OLE compound files whose data lives in
zlib- or Zstandard-compressed segments below `RSeStorage` (`src/invpart.rs`;
Zstandard in newer files, told apart by the magic bytes). The 3D
preview of a part is the display tessellation in `PmGraphicsSegment`
(`src/mesh/inventor.rs`):

- each B-rep face is an indexed triangle list (centimetres) with a unit
  surface normal per vertex;
- the faces of solid bodies are taken (all faces of a part without a
  solid), welded on their exact coordinates and refined along the normals
  like NX parts, and shown in millimetres.

A part is shown in the diffuse colour and opacity of its active appearance
(`src/mesh/inventor/appearance.rs`, read by the vendored crate
`autodesk-appearance` from the property sets and `PmAppSegment`); a part whose
appearance lays an image over its colour gets a colour that stands in for the
image, for the few images in that module's table (an approximation; the images
are not in the file), and stays neutral for any other. A face with a colour
of its own has it in `PmGraphicsSegment`: a list of references (class
`48EB8607`) in front of the face node names a colour node (class `AF48560F`,
diffuse colour at byte 36). The colour of a body stands in the node (class
`48EB8608`) directly behind the node that opens the body. It is used for faces
without a colour of their own, when the body is a solid, an appearance of the
file has this colour, it is not the colour of the part's appearance and that
appearance has no image. The colour of one of Inventor's classic metal styles
(library key `1:Metal-…`) is not used either: materials bring these styles, and
the node can hold their colour for a body without an appearance of its own, so
a body that a user gave such a style stays in the part's colour. Not read: face
colours that only
an old render style of the file gives, appearances given in an assembly or a
design view, textures and decals.

The **exact solid** of a part lies beside it in `PmBRepSegment`
(`src/mesh/inventor/exact.rs`, read by the vendored crate `autodesk-brep`): one
section of class `F645595C` with all bodies, and one of class `CC0F7521` per
body with its kind (byte 10, 0 = solid) and its number (byte 15, `i32`). It is
compared face by face with the display tessellation, and used only where both
agree. See
[Research: Inventor previews from the exact solid](../research/inventor-exact-solid.md).

An assembly is put together from the previews of its part and
sub-assembly files (`src/invplace.rs`): the referenced files and the
visibility of each occurrence come from the stream `UFRxDoc`, the
placements from `AmRxSegment`, including the poses a parent gives the
children of flexible sub-assemblies. Hidden and suppressed components are
left out, and components are found by the file name of their stored path.
The typed arrays of Inventor 2027 name the kind of number (element types 4,
8, 14, 16 instead of 0); see
[Research: Inventor 2026 and later](../research/inventor-zstd-streams.md).

An assembly with at least one occurrence record without a title takes what is
hidden from its **design views** (`DesignViewSegment`), and flag `0x40` (there:
BOM structure *Reference*) is ignored:

- a view hides or shows components by their path of occurrence ids, also
  inside sub-assemblies (class `71C22321`; last byte 0 = hidden, 1 = shown);
- it links a component to a design view of the component's own file (class
  `D4DDE1F5`), which is then applied inside it; without a link the component
  shows its primary view, nothing hidden;
- the outermost assembly that says something about a component counts;
- the primary view `[Primary]` hides nothing. It is also shown when the name
  stored as active is none of the file's views.

The view is chosen in the 3D viewer (`invplace::design_views`, `?view=` on the
mesh routes). An assembly whose records all have a title shows only its saved
view. Sources: own files compared with Inventor (#649, #651) and, for the show
flag and the place of the path in older releases, the public description
`docs/inventor/FORMAT.md` of
[solidcraft-autodesk-import](https://github.com/patrickiel/solidcraft-autodesk-import)
at commit `023f506` (CC-BY-4.0); details in
[Research: Model states and design views](../research/inventor-model-states.md).
**Model states** (assemblies with two or more) are read from the table in
`UFRxDoc` (`src/invstates.rs`): suppressed occurrences and the model state
each occurrence gives its component, applied level by level; a part in a state
with a member document (`/MemberDocs/<key>/`) is drawn from that document,
another is drawn as last saved and counted, as are the parts of a
sub-assembly that does not offer the state asked of it. The BOM counts the
state of the last save. A table that does not add up is not used, and the
counts of such a file are then not known. Not covered: features
suppressed in a part without a member document, part numbers and iProperties
per model state, weld beads, drawings and presentations.

Creo parts (`.prt.N`, `src/mesh/creo/`) store no display tessellation. The
3D preview is tessellated from the B-rep in the `VisibGeom` section: the
table of contents and the LZW-compressed sections (`container.rs`), the
self-describing tagged format with its compressed numbers (`tagged.rs`),
planes, cylinders, cones and tori with their contours and the edges sampled
in both faces' parameter spaces (`brep.rs`), interpolating bicubic splines,
rolling-ball fillets and ruled surfaces (`freeform.rs`), ear clipping of
every face region in the parameter plane with every edge evaluated once on
its most exact face, welding and PN refinement along the analytic normals (`tess.rs`). Lengths are converted to
millimetres with the unit of the
`UnitSystemDef` section (`mm`, `in`, …). Turned parts without a plane in
the identity frame get their face parametrisations from a seeded face (see
[Research: 3D preview of Creo parts](../research/creo-brep-preview.md)).

Creo assemblies (`.asm.N`, `src/mesh/creo/asm.rs`) are put together from
their parts like NX, SOLIDWORKS, Inventor and CATIA assemblies: the section
`NeuAsmSld` lists the direct components – model name, part or
sub-assembly, the images of the component's axes and its origin in the
assembly's unit – and each is found as `<name>.prt` / `<name>.asm` (the
iteration suffix is not part of the stored name). Family-table instances
show their generic; drawings keep their stored JPEG (see
[Research: 3D preview of Creo assemblies](../research/creo-assembly-preview.md)).

SOLIDWORKS files from 2015 on are no OLE files any more but a sequence of
Deflate-compressed sections (`src/swpart.rs`; verified with SOLIDWORKS 2018
files). TeamCraft inflates only the sections it needs, with a hard size
limit and a CRC check: the preview image from `PreviewPNG`, the component
files of an assembly from its component tree (`swXmlContents/COMPINSTANCETREE`: direct components, without virtual
components and without the old names of renamed parts that the rest of the
file still contains). Files without a component tree (drawings) use the
names in the document manager's section (`SwDocContentMgr/SwDocContentMgrInfo`);
this was not verified with a real drawing. SOLIDWORKS 2014 and older files
are OLE files and are read as before. Assemblies stored with an older
TeamCraft keep the references found then until the next check-in – or run
`teamcraft rescan-references` once (see [Operations](../admin/operations.md)).

Inventor assemblies are scanned as raw bytes, and the names of their file
descriptor table (stream `UFRxDoc`) are added: a name stored across two
sectors of the compound file is torn apart for the scan alone. Assemblies
stored before keep what was found then until the next check-in – or run
`teamcraft rescan-references --format inventor-assembly` once. The same table
is read from a drawing that holds one (not verified with a real `.idw`);
parts are not scanned for references.

**Instance counts.** For SOLIDWORKS 2015+ assemblies (component tree,
instances with *exclude from BOM* not counted), NX assemblies (placed
components, hidden layers left out) and STEP assemblies with external part
files (`NEXT_ASSEMBLY_USAGE_OCCURRENCE` per child whose definition is linked
to a `DOCUMENT_FILE` – through `APPLIED_DOCUMENT_REFERENCE`,
`PRODUCT_DEFINITION_WITH_ASSOCIATED_DOCUMENTS` or
`DOCUMENT_PRODUCT_EQUIVALENCE`; sub-assemblies inside the file count with
their own occurrences) and Inventor assemblies (the occurrences of each
referenced file from the file descriptor table in `UFRxDoc`, suppressed
occurrences left out – a file with only suppressed ones counts 0, see
[the research note](../research/inventor-instance-counts.md)) and SolidCraft assemblies (the
placements – `occurrences` – of the components linked to each design through
`links`; a linked component without a placement counts once, see
[the research note](../research/solidcraft-design.md))
the scan also stores how often each referenced file is
placed (`file_references.instances`, `instances` in `GET …/references`); the
desktop folder import uses it as the BOM quantity, *Quantities from CAD…*
corrects existing lines with it. Other formats – Solid Edge, Creo, CATIA, … –
store no count (`null`): their references are found by name only. The current
versions of SOLIDWORKS, NX and referencing STEP files stored before this are
read again once at the next start; for Inventor assemblies stored before run
`teamcraft rescan-references --format inventor-assembly` once (*Quantities
from CAD…* reads the counts from the file and works without it). SolidCraft designs
stored before are scanned again with
`teamcraft rescan-references --format solidcraft-design`.

`.prt` and `.asm` are told apart by content (Creo's `#UGC:` header, Solid
Edge's OLE container); `.sc` must be a SolidCraft ZIP or JSON design.
A SolidCraft ZIP design shows the picture it embeds (`cache/thumbnail.png`)
when its key (`cache/thumbnail.json`, `solidcraft-thumbnail/1`) names the
SHA-256 of this `document.json` and of the PNG; otherwise none.
Its design properties (the text keys of the document's `metadata`: part
number, revision, description, …) are stored with the file version, listed,
searchable and compared with the item – see
[Files](../guide/files.md#design-properties-of-solidcraft-designs).

## BIM / architecture

| Program              | Extensions                  |
|----------------------|-----------------------------|
| Autodesk Revit       | `.rvt` `.rfa` `.rte` `.rft` |
| Autodesk Navisworks  | `.nwd` `.nwc` `.nwf`        |
| Bentley MicroStation | `.dgn`                      |
| Graphisoft Archicad  | `.pln` `.pla`               |
| SketchUp             | `.skp`                      |
| IFC (open BIM)       | `.ifc` `.ifcxml` `.ifczip`  |

## 3D / DCC / animation

| Program                  | Extensions                               |
|--------------------------|------------------------------------------|
| Blender                  | `.blend`                                 |
| Autodesk Maya            | `.ma` `.mb`                              |
| Autodesk 3ds Max         | `.max`, `.3ds` (3D)                      |
| Cinema 4D, Modo, Houdini | `.c4d`, `.lxo`, `.hip` `.hipnc` `.hiplc` |

## Neutral exchange

| Format                   | Extensions                                    |
|--------------------------|-----------------------------------------------|
| STEP (ISO 10303)         | `.step` `.stp` `.p21` (3D, refs)              |
| IGES                     | `.iges` `.igs` (3D)                           |
| Parasolid                | `.x_t` `.xmt_txt` `.x_b` `.xmt_bin`           |
| ACIS                     | `.sat` `.sab`                                 |
| JT (ISO 14306), PLM XML  | `.jt` (3D, refs), `.plmxml`                   |
| OpenCascade BREP, VDA-FS | `.brep` `.brp`, `.vda`                        |
| 3D PDF (U3D / PRC)       | `.pdf` – recognised by its embedded 3D stream |

## Meshes, visualisation, 3D printing

| Format                     | Extensions                                             |
|----------------------------|--------------------------------------------------------|
| STL, OBJ, PLY, OFF         | `.stl` `.obj` `.ply` `.off` (3D)                       |
| 3MF, AMF                   | `.3mf` `.amf` (3D)                                     |
| glTF                       | `.gltf` `.glb` (3D)                                    |
| FBX, COLLADA, USD, Alembic | `.fbx`, `.dae`, `.usd` `.usda` `.usdc` `.usdz`, `.abc` |
| VRML, X3D                  | `.wrl` `.vrml` (3D, VRML 2.0), `.x3d`                  |

## Point clouds and scans

| Format             | Extensions                            |
|--------------------|---------------------------------------|
| ASTM E57           | `.e57` (3D)                           |
| LAS / LAZ          | `.las` (3D), `.laz`                   |
| PTS, PTX, XYZ, PCD | `.pts` (3D) `.ptx` `.xyz` (3D) `.pcd` |

## Electronics, simulation, manufacturing, documents

KiCad (`.kicad_pcb` (3D) `.kicad_sch` `.kicad_pro` `.kicad_sym` `.kicad_mod`,
refs), Altium, Eagle, SEE Electrical, Gerber and Excellon; OpenRocket,
RockSim, RASAero, motor curves (`.eng` `.rse`); ANSYS Workbench, Abaqus,
COMSOL; G-code; PDF, office documents, CSV, images and archives.

**SEE Electrical** (IGE+XAO, #558): the workspace (project) `.sep` and the
symbol database `.ses` are Microsoft Access databases. With the content at
hand they count only with Access' header (`00 01 00 00`, then
`Standard Jet DB` or `Standard ACE DB`) – other programs use both extensions
too (TIFF sub-files, Specctra session files of PCB autorouters); by name
alone the extension decides. Recognised and versioned only: no preview, no
thumbnail, no references, and the desktop app opens them with the
operating system's default application (SEE Electrical, when installed).
Page templates (`.tdw`) are not classified. Research page:
[SEE Electrical files](../research/see-electrical-files.md).

## Simulation models and results (FEA, CFD)

Recognised and versioned (see [Simulations](../guide/simulation.md)). *Model* = setup or solver deck, *result* = solver
output (kind *Simulation
result*). Legacy VTK (`.vtk`, unstructured grid and polydata), VTK XML
unstructured grids and polydata (`.vtu`, `.vtp`) and CalculiX `.frd`
(ASCII) are shown in the 3D viewer, coloured by their result fields; the
other result formats are stored, not parsed.

| Program / format      | Extensions                                                                                                                                                                                                              |
|-----------------------|-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|
| ANSYS                 | `.wbpj` (Workbench), `.db` (model), `.rst` `.rth` (results)                                                                                                                                                             |
| Abaqus                | `.cae` `.inp` (model), `.odb` `.sta` `.msg` (results)                                                                                                                                                                   |
| Nastran               | `.bdf` `.nas` `.dat` (input deck), `.op2` `.f06` `.f04` `.pch` (results)                                                                                                                                                |
| OptiStruct            | `.fem` (text input deck)                                                                                                                                                                                                |
| CalculiX              | `.inp` (Abaqus syntax), `.frd` (results)                                                                                                                                                                                |
| LS-DYNA               | `.k` (keyword deck), `d3plot`, `d3plot01`, … `.d3plot` (results)                                                                                                                                                        |
| COMSOL                | `.mph`                                                                                                                                                                                                                  |
| NX / Simcenter        | `.sim` `.fem` `.afm`                                                                                                                                                                                                    |
| OpenFOAM              | `controlDict` (marks the case), `.foam` (ParaView marker file)                                                                                                                                                          |
| Fluent                | `.cas` `.cas.gz` `.cas.h5` (case), `.dat` `.dat.gz` `.dat.h5` `.cdat` (data / results), `.msh` `.msh.gz` `.msh.h5` (mesh), `.flprj` (project), `.jou` (journal), `.trn` (transcript), `report-file-*.out` (report file) |
| STAR-CCM+             | `.sim`, `.simh` (solution history), `.java` (macro)                                                                                                                                                                     |
| VTK / ParaView        | `.vtk` (legacy), `.vtu` `.vtp` `.vts` `.vtr` `.vtm` (XML), `.pvd` (time-step collection)                                                                                                                                |
| CGNS, Exodus II, Gmsh | `.cgns`; `.exo` `.e`; `.msh`                                                                                                                                                                                            |

Extensions that other programs use too are decided by the file content:

* `.sim`, `.fem` and `.afm` starting with NX's `SPLMSSTR` container are NX
  simulation files. Any other `.sim` is a STAR-CCM+ simulation when the
  beginning of the file names STAR-CCM+, otherwise an NX simulation file (older NX releases have no container
  signature). A text `.fem` is an
  OptiStruct/HyperMesh deck, another binary `.fem` and a non-NX `.afm`
  (Adobe font metrics) stay unclassified. The STAR-CCM+ marker is a
  heuristic; it was not verified with files of every STAR-CCM+ version.
* `.dat` counts with Fluent's section syntax (`(0 "…")`, `(1 "…")`) as Fluent
  data, and as a Nastran deck when it is text with a line starting with
  `SOL `, `CEND`, `BEGIN BULK` or `INIT MASTER`, or a `$` comment naming
  Nastran or Simcenter (Simcenter 3D writes its decks as `.dat`); all other
  `.dat` files stay unclassified.
* `.msh` is a Fluent mesh with Fluent's sections (`(0 `, `(1 `, `(2 `,
  `(10 `) and a Gmsh mesh with `$MeshFormat`; otherwise, and by name alone,
  it stays unclassified.
* `.cas.h5`, `.dat.h5` and `.msh.h5` need the HDF5 signature (at offset 0 or
  512), `.cas.gz`, `.dat.gz` and `.msh.gz` the gzip magic. The HDF5 files are
  never opened as HDF5.
* `.out` is a Fluent report file when its first line is a quoted title and
  the second a header of quoted column names (by name alone:
  `report-file-*.out`); `.java` is a STAR-CCM+ macro only when its beginning
  names STAR-CCM+ or imports `star.common`; `.op2` must be binary, `.f04`,
  `.pch`, `.jou` and `.trn` must be text.
* `.e` is Exodus II only as netCDF or HDF5 file; `.db` is not ANSYS when it
  is an SQLite database, an OLE file (`Thumbs.db`) or text; `.rst` text files
  are reStructuredText; `.msg` and `.sta` must be text (Outlook mails are
  OLE files); `.odb` ZIP files are OpenDocument databases; `.bdf` files
  starting with `STARTFONT` are bitmap fonts; `.k` must be text.

Result files are never treated as CAD files referenced by assemblies.

## STEP in the 3D preview

STEP files (AP203, AP214, AP242; `.step`, `.stp`, `.p21`) are previewed from
one of two sources:

* **B-rep** – `CLOSED_SHELL` / `OPEN_SHELL` of `ADVANCED_FACE`s with planes,
  cylinders, cones, spheres, tori, B-spline and Bézier surfaces (also
  rational), extrusions and revolutions, tessellated with the
  [truck](https://github.com/ricosjp/truck) kernel. TeamCraft's own Part 21
  reader hands the kernel only the geometry and topology it understands, in
  a normalised form: PMI, presentation, product and unit data – where AP242
  exporters write empty lists, escaped quotes or binary values that the
  kernel's parser rejects – never reach it.
* **Tessellated geometry** of AP242 (`TRIANGULATED_FACE`,
  `COMPLEX_TRIANGULATED_FACE`, `TRIANGULATED_SURFACE_SET`,
  `COMPLEX_TRIANGULATED_SURFACE_SET` with their `COORDINATES_LIST`) when
  there is no B-rep or it is incomplete – no kernel needed. Tessellated PMI (dimensions and notes drawn as triangles,
  used by an
  `…ANNOTATION…OCCURRENCE`) is not shown.

Each shell is tessellated on its own; when the kernel fails on a face – an
unsupported surface type, broken trimming, or a panic inside the kernel – the
faces are tessellated one by one and only the bad ones are missing. The
viewer then says **partial preview: N of M faces**.

A hollow inside a solid (`BREP_WITH_VOIDS`) is a shell that the file turns
over (`ORIENTED_CLOSED_SHELL` with the orientation `.F.`); its triangles point
into the hollow, so the volume of the hollow is taken off in the mass
properties and in an STL export.

A part can be exported as STL with a chosen chord deviation (#608,
`GET /files/{id}/stl`, `mesh::read_step_part`): the solids are tessellated
anew and scaled to millimetres by the length unit the file names
(`LENGTH_UNIT`, SI or a conversion such as inch). An assembly, or a part with
a face the kernel cannot tessellate, is refused.

Not applied in the preview: length units (the viewer shows model units as in
the file) and assembly placements (`MAPPED_ITEM`, `CONTEXT_DEPENDENT_SHAPE_REPRESENTATION`
– every shell appears in its own coordinates). STEP files above 256 MB are
not previewed; the conversion has a time limit of 180 s and the usual
triangle limit.

## IGES in the 3D preview

IGES files (`.igs`, `.iges`; the fixed 80-column ASCII form of IGES 5.3) are
read by TeamCraft's own reader (`src/mesh/iges/`) and tessellated on the
server ([research](../research/iges-preview.md)).

| Read                                  | Entities |
|---------------------------------------|----------|
| Solids and shells                     | 186, 514, 510, 508, 504, 502 |
| Trimmed and bounded surfaces          | 144, 142, 143, 141 |
| Surfaces                              | plane 108 (bounded) and 190, B-spline 128, revolution 120, tabulated cylinder 122, ruled 118, cylinder 192, cone 194, sphere 196, torus 198 |
| Curves                                | line 110, circular arc 100, conic 104, B-spline 126, composite 102 |
| Placement, colour                     | matrix 124, subfigures 308 and 408, colour number and 314 |

The length unit of the global section (parameters 14 and 15) is applied, so
the preview is in millimetres. Faces that cannot be read (for example offset
surfaces 140, spline surfaces 114, CSG solids) are left out and the viewer
says **partial preview: N of M faces**; a partial preview has no mass
properties. A file with nothing to show says why. Mass properties need a
closed model: a solid (186), not surfaces that only touch.

Not read: names (406 form 15, entity labels – the preview mesh carries no
names), subfigure arrays, the compressed and binary forms, the model space scale, wireframe and
annotation entities. The files are limited to 256 MB like STEP files, with
the same time and triangle limits.

## E57 in the 3D preview

E57 files (ASTM E2807) are read by an own reader in the isolated preview
process (`src/mesh/e57.rs`; format notes in the research page
[3D preview of E57 point clouds](../research/e57-preview.md)):

* the **CRC-32C of every 1 KiB page** is checked before anything is read; a
  file with a damaged page is refused (*the checksum of page N … does not
  match*), never shown as a wrong cloud;
* every scan (`data3D` entry) is moved by its **pose** (rotation quaternion and
  translation), so the stations of a multi-scan file line up;
* positions from `cartesianX/Y/Z` or from `sphericalRange/Azimuth/Elevation`,
  stored as floats or as scaled integers; points marked invalid
  (`cartesianInvalidState`, `sphericalInvalidState`) are left out;
* colours from `colorRed/Green/Blue`, scaled by the scan's `colorLimits`;
  without colours the intensity (scaled by `intensityLimits`) colours the cloud
  as a field;
* metres are converted to millimetres;
* more than 3 million points are thinned evenly over all scans, and the
  viewer says so;
* embedded images (`images2D`), other point fields and extensions are
  ignored; `String` or `Blob` fields inside the points are refused.

The XML section may have at most 64 MiB and 1 000 000 elements, a file at most
4096 scans; the usual size and time limits of the preview apply. E57 shares
the size cap of meshes and point clouds (`TEAMCRAFT_PREVIEW_MAX_MESH_MB`,
default 256 MB), and real laser scans are often larger: such a file is refused
as too large before any thinning starts. To preview larger scans, raise
`TEAMCRAFT_PREVIEW_MAX_MESH_MB` and keep `TEAMCRAFT_PREVIEW_MAX_MEMORY_MB` at
least about the file size plus 100 MB – the reader holds the whole file in
memory to check the checksum of every page (see
[Configuration](../admin/configuration.md)).

## DXF in the 2D preview

ASCII and binary DXF files are read by an own reader in the isolated preview
process (`src/drawing/`; format notes in the research page
[2D preview of DXF drawings](../research/dxf-preview.md)), up to 64 MiB:

* shown: lines, arcs, circles, ellipses, polylines (with bulges), splines,
  points, texts and multiline texts (as plain text), solids, hatch outlines,
  block references (nested, arrays, attributes), leader lines and dimensions as drawn; layers
  with their colour, frozen and switched-off layers hidden; model space only;
* everything else is counted and named as *Entities not shown*;
* **size** in millimetres only with a unit (`$INSUNITS`) and nothing left out;
  **area inside the outer contour** and **cut length** only for a flat drawing
  without dimensions whose lines all form closed contours that neither branch,
  overlap nor cross; layers named like bend or tangent lines are not counted;
* the thumbnail is drawn from the preview (without texts).

Not yet tried with a flat pattern exported by a CAD program.

## Gerber and drill files in the 2D preview

Gerber layers (RS-274X, X2, X3: `.gbr`, `.ger`, `.gtl`, `.gbl`, `.gts`,
`.gbs`, `.gto`, `.gbo`, `.gtp`, `.gbp`, `.gko`, `.gm1`, `.g2`, `.g3`) and
Excellon drill files (`.drl`, `.xln`) have the same 2D preview and a
thumbnail, up to 64 MiB (research page
[Gerber and Excellon preview](../research/gerber-preview.md)):

* a revision with such files has a **board view** that stacks them in fixed
  colours, one switch per layer. A file's layer comes from its
  `.FileFunction` attribute, else from its name;
* **board size** from the centre lines of the outline layer, copper layer
  count, drilled holes and slots; a note when the outline or the drill file is
  missing;
* what is not read is counted and named as *Entities not shown* (block
  apertures, repeat codes of drill files); no size is
  given then;
* drill files without decimal points need a stated number format, else only
  the tool sizes are shown.

Checked with files of KiCad 7 only.

## KiCad boards in the 3D preview

The preview of a `.kicad_pcb` (and *3D view* on a `.kicad_pro` when the
revision has a board of the same name) is read by an own reader (research page
[3D preview of KiCad boards](../research/kicad-board-preview.md)), up to 64 MiB:

* the **board** is the outline on `Edge.Cuts` – lines, arcs, circles,
  rectangles, polygons and curves of the board and inside footprints – extruded
  to the board thickness (1.6 mm if the file names none). Ends up to 0.01 mm
  apart are joined; an outline inside another is a cut-out; drilled pad holes
  (round and oval) are cut;
* the footprints' **3D models** (`.step`/`.stp`, VRML 2.0 `.wrl`) are placed on
  their side of the board with their offset, scale and rotation. They are found
  by **file name** (folders and `${KIPRJMOD}` or library variables are ignored),
  first among the files of the board's revision, then in other items. A `.wrl`
  that is nowhere is replaced by a `.step`/`.stp` of the same name. Upload your
  project's models with the board; library models are not part of TeamCraft;
* what is **not shown** is named above the 3D view: models not found, outline
  parts that are not closed, holes on the board edge and models with a scale of
  zero;
* placement and board were compared with KiCad 7.0.11's own STEP export;
* **not read**: copper, silkscreen and solder mask, holes of vias, arcs in the
  pre-6 `(angle …)` form, models embedded in the board file, VRML prototypes;
* *mass properties* use the bare substrate; the components add nothing.

## Why not every format is previewed

Most native formats are proprietary and undocumented; reading their geometry
would need the vendors' kernels. TeamCraft stays pure Rust and previews the
open formats. For native CAD files keep a STEP export next to them – it is
previewed, searchable and scanned for references.
