# Public readers of Inventor files

*2026-12-17*

## Question

What has already been worked out in public about reading Autodesk Inventor
files (`.ipt`, `.iam`) without Inventor: the feature history (Extrude,
Revolve, Hole …), materials, linked spreadsheets, model states and design
views? What may TeamCraft use of it, and how well does the most complete
reader work on real files?

## Projects

Found by web search; licences as GitHub and crates.io state them on
2026-12-17. Facts about a file format are not protected and may be used with
the source named; **code** only under a licence compatible with TeamCraft's
MPL-2.0 – GPL code never (CONTRIBUTING.md, *Your own work only*).

| Project | Licence | What it reads | Notes |
|---|---|---|---|
| [solidcraft-autodesk-import](https://github.com/patrickiel/solidcraft-autodesk-import) | code MIT OR Apache-2.0, docs CC-BY-4.0 | parts with parameters, sketches and **features (editable history)**, assemblies with every part placed; also Fusion designs | active; format description `docs/inventor/FORMAT.md` and `MAPPING.md`; `docs/PROVENANCE.md`: worked out from sample files only, no Inventor binary disassembled; command line `autodesk2sc` |
| [cadmpeg](https://github.com/cadmpeg/cadmpeg) (crate `cadmpeg-codec-inventor`) | Apache-2.0 | compound file, RSe layer, OLE properties, design records (read-only) | active; part of a converter for many CAD formats; a loss report names what it skips |
| [InventorLoader](https://github.com/jmplonka/InventorLoader) | **GPL-2.0** | parts (Inventor 2010+) into FreeCAD: features, or the stored ACIS solid, or STEP; iProperties, embedded workbooks | since 2017; format notes `Docu/FileFormat.odt`. Facts only – no code into TeamCraft |
| [ExtrabbitCode.Inventor.MetaReader](https://github.com/TWiesendanger/ExtrabbitCode.Inventor.MetaReader) | MIT | metadata of `.ipt/.iam/.idw/.ipn` (OLE property sets) | `docs/INVENTOR-FILE-FORMAT.md` |
| [inventor-kit](https://github.com/monozukuri-ai/inventor-kit) | PolyForm Noncommercial (not open source) | metadata, the stored ACIS (SAB) solid | facts only |
| [iptreader](https://github.com/SamDecrock/iptreader) | none stated | licence data of parts | 2015, small |

Every Inventor file also stores its finished solid as ACIS (SAB); several
readers fall back to it when the history cannot be rebuilt. TeamCraft's 3D
preview reads the display tessellation instead
([3D preview of Inventor files](inventor-display-preview.md)).

## What `solidcraft-autodesk-import` covers

From its documentation (`docs/inventor/FORMAT.md`, `MAPPING.md`, `STATUS.md`)
and a trial (below).

### Feature history

Sketches with their constraints, parameters (Inventor's names and
expressions, `d0 = 4 mm`, `d6 = d0`), Extrude, Revolve, Hole, Fillet,
Chamfer, Mirror, Pattern, Shell, Sweep, Loft, Split. Each rebuilt part is
checked against the solid the file stores; where they differ, the exact solid
is used and a report names every loss. The project reports editable history
for 64 % of the 17 716 parts of its corpus (2026-11-28). **Sheet metal**
(Plate, Bend …) is not carried over.

### Materials

* The material's **name** and the density come from the iProperties, as text
  (the component's `material` field, as parts lists show it). The body's
  physical material is not set, the values of the material node are not read.
* The **appearance** (colour, opacity) is read from the file and set on the
  part; textures, appearances of single faces and appearances set only in an
  assembly are not.

### Linked spreadsheets

Not supported. An assembly's list of linked "other files" can name a
spreadsheet (described in `FORMAT.md`); the importer does not follow it.
Parameters arrive with the values stored in the file. A parameter driven by a
linked workbook therefore most likely arrives as a fixed value (not tried: no
such test file).

### Design views

**Well decoded**, for releases **2012 to 2027**, checked on about 8 500
corpus assemblies (`FORMAT.md`, *What a design view hides*):

| Node (class) | Holds |
|---|---|
| root `328fc2ea` | the list of views, then the name of the **active** view |
| view `9dc2a241` | its name, a list of its member nodes, a tail |
| `71c22321` | an occurrence the view shows or hides |
| `d9980532`, form `0x0501` | an item switched off (work planes, axes …) |
| `8902b593` | a kind of object the view hides (*Object Visibility*) |
| `d4dde1f5` | the view of a sub-assembly that an occurrence shows |
| `08823621` | the camera |

The class ids agree with what TeamCraft reads in Inventor 2027 files
([Model states and design views](inventor-model-states.md)). The importer
uses only the **active** view; it does not switch between views. For files
whose view root names no view (`Master`, `[Primary]`, empty), nothing is
hidden.

### Model states and positional representations

**Not covered.** Model states appear only as a name (`Master`, `[Primary]`)
in the view root. Nothing on suppression or the BOM per model state, or on the
model state an occurrence places. Positional representations are not read.

## Trial on real files

`autodesk2sc` (commit `de2eb02`, built locally) on one real assembly of a
student team: 7 parts and the assembly, saved by Inventor 2027.2 (the tool
reads them as 2024, newer than it knows). The files are not in this
repository.

* **Parts:** 5 of 7 rebuilt with history **exactly** like the stored solid
  (25 to 196 commands each). The rest: one sheet-metal part (Plate and Bend
  not carried over, −88 % volume) and one part where no body was built.
  Typical losses of the exact parts are mild: a sketch placed on a face
  becomes a free plane at the same place; projected edges no longer follow
  the model.
* **Assembly:** 9 of 9 occurrences placed, 7 parts, 0.5 s; opened in
  SolidCraft, it looks right.
* Materials came over as names (`Generic`) with the iProperties.

## What it means for TeamCraft

* **Design views of older files** (open in
  [Model states and design views](inventor-model-states.md)): the public
  description covers releases 2012–2027 and agrees with what TeamCraft reads
  in 2027 files. With it, the design view reader (#615) can be extended to
  older files – written from the description, not from the code.
* **Feature list** (types, names, order, suppressed) of a part: described in
  public. TeamCraft could show it on the revision page. Alternatively the
  Inventor add-in reads it through Inventor's documented API.
* **Converting** `.ipt`/`.iam` to SolidCraft designs exists already
  (`autodesk2sc`, MIT OR Apache-2.0); TeamCraft need not build it.
* **Model states** stay open: no public work; the controlled test files of
  [Model states and design views](inventor-model-states.md) are still needed.
* **Materials:** the name is in the iProperties TeamCraft already reads; the
  physical values are not decoded in public.

## Decision

* Nothing implemented with this page. Next steps, each its own task:
  1. Extend the design view reader to releases 2012–2026 from the public
     description (with test files that may be used).
  2. Show a part's feature list on the revision page (read from the file,
     from the description; or through the add-in).
* No code from these projects is copied; GPL and non-commercial projects are
  read for facts only.

## Sources

* [patrickiel/solidcraft-autodesk-import](https://github.com/patrickiel/solidcraft-autodesk-import):
  `README.md`, `docs/PROVENANCE.md`, `docs/inventor/FORMAT.md`,
  `docs/inventor/MAPPING.md`, `docs/STATUS.md` (read 2026-12-17, commit
  `de2eb02`), and the trial above
* [cadmpeg/cadmpeg](https://github.com/cadmpeg/cadmpeg),
  [cadmpeg-codec-inventor on crates.io](https://crates.io/crates/cadmpeg-codec-inventor)
* [jmplonka/InventorLoader](https://github.com/jmplonka/InventorLoader) (GPL-2.0, README only)
* [TWiesendanger/ExtrabbitCode.Inventor.MetaReader](https://github.com/TWiesendanger/ExtrabbitCode.Inventor.MetaReader)
* [monozukuri-ai/inventor-kit](https://github.com/monozukuri-ai/inventor-kit)
* [SamDecrock/iptreader](https://github.com/SamDecrock/iptreader)
* "Inventor" is a trademark of Autodesk; it is named only to say which files
  are read.
