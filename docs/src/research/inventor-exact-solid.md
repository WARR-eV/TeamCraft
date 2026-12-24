# Inventor previews from the exact solid

*2026-12-24* – issue #655

## Question

The 3D preview of `.ipt` and `.iam` files reads the **display mesh** that
Inventor stores in every part
([3D preview of Inventor files](inventor-display-preview.md)). A part also
stores its **exact solid**. The public project `solidcraft-autodesk-import`
reads that solid ([Public readers of Inventor files](inventor-public-readers.md)).
Could TeamCraft use it on the server for better previews, exact volumes, a
check of the placements in assemblies and a STEP export?

**Short answer:** yes, but beside the display mesh, not instead of it. The
display mesh stays what the preview shows. The exact solid says what is under
it: the diameter of a bore, the angle of a cone, a STEP file without Inventor.
Both are compared first, and where they differ nothing exact is shown.

The first version of this page (from reading only) said *not now*. The
[trial](#trial) changed that.

## What was looked at

| What | State | How |
|---|---|---|
| [solidcraft-autodesk-import](https://github.com/patrickiel/solidcraft-autodesk-import), called *the project* below | version 0.5.1, commit `023f506` of 2026-12-24 | README, licences, `docs/` and the code of `crates/inventor-core` and `crates/autodesk-core` read; nothing built, run or copied |
| [SolidCraft](https://github.com/tangency-labs/solidcraft), the program the project is written for | commit `f009b4f`, read on 2026-12-24 | only the manifests, notices and overview pages of its geometry kernel in `solidcore/`, and the kernel's entry on crates.io |
| TeamCraft | commit `eb4011e` | `src/mesh/inventor.rs`, `src/mesh/step.rs`, `src/preview.rs` |

The [findings](#findings) come from reading the project. The numbers from its
`docs/RESULTS.md` and its other documents are **its own claims**. The
[trial](#trial) was run afterwards with commit `517b5d6`, also version 0.5.1.

File names in brackets are files of the project unless TeamCraft is named.

## Findings

### Licence and provenance

* The code is MIT OR Apache-2.0, the documents are CC-BY-4.0 (`LICENSE-MIT`,
  `LICENSE-APACHE`, `docs/LICENSE.md`). Both can be used in TeamCraft
  (MPL-2.0). Text taken from the documents has to name the project and say
  what was changed.
* `docs/PROVENANCE.md` says the reader was written from the project's own
  format notes and from sample files: no Autodesk source code, SDK or header,
  no disassembled program, no code of other projects. That meets *Your own
  work only* in CONTRIBUTING.md. It is the project's statement and cannot be
  proven from outside.
* The 87 crates it is built with (`THIRD-PARTY-NOTICES.md`) all have licences
  that TeamCraft's `deny.toml` allows.
* It is not on crates.io, and `deny.toml` refuses git dependencies. Using it
  means a copy in `vendor/`, with an entry in `vendor/README.md` and in the
  licence table of the README, like `openskp`.

### Which part would be used

* `inventor-core` needs more than the issue says. Besides `miniz_oxide`,
  `ruzstd` and `serde_json` it builds on `autodesk-core` from the same
  repository, and that is where the reader of the solid and the STEP writer
  are (`crates/autodesk-core/src/brep.rs`, `step.rs`).
* Both crates together have about 64,000 lines with their tests. The twelve
  files that deal with the solid have about 16,000. Whether these build
  alone was not tried.
* A trap: taken as a whole, both crates switch on the `preserve_order` feature
  of `serde_json`. Cargo would then use it for the whole server, and the order
  of the keys in its JSON would change. They also bring a second version of
  `ruzstd` (0.8 beside 0.9). The twelve files do not use `serde_json`.
* Two calls are enough: `inventor_core::stored_solid` returns the solid, or
  the reasons why it cannot be carried over, and `autodesk_core::step::write`
  turns it into STEP text (AP214, millimetres). **Neither needs a geometry
  kernel, and neither makes triangles.**
* It is all or nothing: one record that cannot be carried over exactly
  refuses the whole part (`docs/inventor/MAPPING.md`, *The stored solid as
  STEP*).
* Claimed reach (`docs/RESULTS.md`, run 77 of 2026-12-23): 17,716 parts, 768
  of them without a solid. Of the other 16,948, 16,418 (96.9 %, own sum) have
  a solid that was read and that SolidCraft accepted; 449 have none that could
  be used as a reference, 81 failed in another way. The 99.5 % named in the
  issue is not in the project's documents at this commit.

### From the solid to triangles

The project hands the STEP text to SolidCraft, whose kernel reads, draws and
measures it (`docs/inventor/MAPPING.md`, *Checking a rebuild*). TeamCraft
would have to do this step itself. There are three ways:

| Way | What it takes | State |
|---|---|---|
| `truck`, as for STEP files today | the STEP text goes into TeamCraft's `src/mesh/step.rs` | ready, but some faces would be missing or wrong (table below) |
| `solidcore`, SolidCraft's kernel | its STEP reader `solidcore-step` and its mesher `solidcore-tess` | the way SolidCraft shows these solids; no normal dependency today |
| an own mesher like the one for Creo parts (TeamCraft's `src/mesh/creo/`) | the edges of a face in the face's own parameters. Creo stores them; the project does not decode Inventor's `pcurve` records (`docs/inventor/FORMAT.md`, line 2086) | weeks of work |

About `solidcore`:

* It is pure Rust without `unsafe`, under Apache-2.0. It is a port of SMLib
  from NVIDIA's *USD BRep* 1.0.1, which is Apache-2.0 too
  (`solidcore/NOTICE`, `solidcore/ATTRIBUTION.md` in the SolidCraft
  repository).
* It is available outside SolidCraft only in part. The crate `solidcore`
  1.0.1 is on crates.io (2026-10-30, about 448,000 lines of Rust). The mesher
  and the STEP reader are marked `publish = false`. Whether the published
  crate can make triangles without them was not checked.
* Its README calls the API experimental and says that deferred paths still
  limit coverage. `solidcore-tess` needs Rust 1.88, TeamCraft states 1.82.
* What it promises fits: every edge is sampled once, so neighbouring faces
  meet exactly, and its lints refuse panics and unchecked indexing.

What `truck` would get. *Read* means that the entity is on the list which
`src/mesh/step.rs` hands to `truck`; how well the face comes out is a
question for the trial.

| In the stored solid | How often, by the project's count | STEP entity | Read |
|---|---|---|---|
| plane, cylinder, cone, sphere | – | `PLANE`, `CYLINDRICAL_SURFACE`, `CONICAL_SURFACE`, `SPHERICAL_SURFACE` | yes |
| elliptical cylinder or cone | 5 % of the cone records | `SURFACE_OF_LINEAR_EXTRUSION`, rational B-spline | yes |
| ring torus | 95 % of the torus records | `TOROIDAL_SURFACE` | yes |
| torus that crosses its own axis | 4.5 % of the torus records | `DEGENERATE_TOROIDAL_SURFACE` | **no** |
| spline surface (fillets, sweeps, lofts) | 17 % of the parts | `B_SPLINE_SURFACE_WITH_KNOTS` | yes |
| helix surface (springs, threads) | 37 parts | a spline surface made for it | yes |
| corner patch between fillets (`VBL_SURF`) | 5 of 4985 parts | none, the part is refused | – |
| line, circle, ellipse, spline curve | splines in 32 % of the parts | `LINE`, `CIRCLE`, `ELLIPSE`, `B_SPLINE_CURVE_WITH_KNOTS` | yes |
| a loop that is a single point (tip of a cone, pole of a sphere) | – | `VERTEX_LOOP` | **no**, the loop is ignored |

(`docs/inventor/FORMAT.md` section 6; `docs/inventor/MAPPING.md`, table
*Stored / STEP* from line 2516.)

What this means, from reading `truck-stepio` 0.3.0, `truck-meshalgo` 0.4.0
and TeamCraft's reader (not tried):

* **A torus that crosses its axis** is left out, and the viewer says *partial
  preview: N of M faces*.
* **A loop that is a single point** is ignored, and the face keeps its other
  loops. The tip of a cone then probably comes out wrong; the trial has to show
  it.
* **Whole balls and rings** are written as a face without any edge. `truck`
  fills the area between the edges of a face, so these faces are probably
  missing.
* **Hollows inside a solid** (`BREP_WITH_VOIDS`) are written as an
  `ORIENTED_CLOSED_SHELL` that turns the inner shell over. TeamCraft reads this
  turn since #608 (`src/mesh/step.rs`), so the volume of the hollow is taken
  off.

### Safety

* Limits that are there: 512 MiB per stream and per unpacked segment
  (`crates/inventor-core/src/cfb.rs`, `container.rs`), guards against circular
  chains in the compound file, nested groups counted in a loop instead of by
  recursion. A search through the calls of the twelve files found no function
  that can call itself.
* Limits that are missing: the window of a Zstandard frame (TeamCraft's own
  reader allows 32 MiB) and the amount of work. The counter in
  `crates/autodesk-core/src/budget.rs` only counts.
* Neither crate contains `unsafe`. But about 230 lines of the solid reader and
  100 of the STEP writer index directly, so a damaged file can make them
  panic. TeamCraft's own readers refuse such code by lint
  ([Fuzzing](../dev/fuzzing.md)). The project tests with damaged copies of its
  own files (`tests/test_damaged.py`) but has no fuzz target.
* So it could only run in the preview child with its sandbox, time and memory
  limits, inside `catch_unwind`, and with a fuzz target of its own.

### Speed and memory

Nothing was measured here. From the project's notes:

* The cost follows the spline faces, not the file size. The search grids of
  one spring, a file of 0.3 to 1.6 MB, took 117 MiB
  (`docs/inventor/MAPPING.md`, *No limit of the plugin's own*). One part with
  a solid of 37 MB peaked at 171 MiB (`docs/WORKING-NOTES.md`, line 924).
* Reading the solid is the small part. SolidCraft's import of the STEP text
  took 0.2 to 4.6 s for each megabyte of it (`docs/WORKING-NOTES.md`,
  *Assemblies in the plugin*). Single parts took more than a minute until the
  STEP writer worked around it.

In TeamCraft:

* An Inventor part has 60 s and 1 GiB for its conversion. STEP files have
  180 s; `truck` needs several times the file size in memory.
* Each different part of an assembly is converted once, kept, and then
  placed. The extra cost would count per different part, not per occurrence.
  But the first view of a large assembly would wait for all of them.

### Compared with today's preview

| | Display mesh (today) | Exact solid |
|---|---|---|
| Parts read | all 873 parts of the Inventor 2022 sample set; 137 of 137 parts with a body saved by Inventor 2027 | 96.9 % of the parts with a solid (claim), less what the kernel cannot turn into triangles |
| Faces shown | all | with `truck` some can be missing |
| Fineness | Inventor's display quality with exact normals, refined with PN triangles | free to choose; `truck` runs with 0.2 % of the part's size today |
| Parts made of surfaces only | shown | no solid, nothing to show |
| Releases | checked with 2019, 2021, 2022 and 2027 | 2008 and later (claim) |
| Volume and area | measured on the mesh, close but not exact | exact shape, but a kernel still has to measure it |
| Cost | small | meshing of the exact faces |
| Code | 500 own lines | 16,000 to 64,000 lines of a young project (version 0.5.1), plus a kernel |

In these sets no part with a body lacked a readable display mesh. So there is
no known file for which the exact solid would show something that is missing
today.

### Volume, STEP export, placements

* **Exact volume:** reading the solid gives no volume; the project lets
  SolidCraft measure it. There is a cheaper lead: Inventor stores such numbers
  in the file. In the property set *Design Tracking Properties*, id 61 is the
  density, and id 59 agreed with the area SolidCraft measured on eight parts to
  within 6.3e-6 (`docs/inventor/FORMAT.md` section 7;
  `docs/inventor/MAPPING.md`, *Elliptical cones*). Ids 58 and 60 are numbers of
  the same kind. The three are filled in 6278 of 10,711 parts. Which of them
  is the mass and which the volume, in which unit, and whether they are up to
  date at every save is open.
* **STEP export on the server** needs no kernel: reader and writer turn an
  `.ipt` into an exact STEP file, or refuse it with the reason. Today a STEP
  file from an Inventor part needs the user's own Inventor. This is the
  cheapest useful piece of the project.
* **Placements:** the project reads the same section (`232792BC`) and the same
  matrix as TeamCraft's `src/invplace.rs`. It does not know flexible
  sub-assemblies or components moved inside a sub-assembly
  (`docs/inventor/FORMAT.md`, line 2903), which TeamCraft applies. As a
  cross-check it would add nothing: it would differ exactly there.

### Model states and design views

`docs/inventor/FORMAT.md` (*What a design view hides*, *Which occurrences a
view hides*) compared with issues #649 to #651 and #654. The project counted
over 8572 assemblies of the releases 2012 to 2027 but could not ask Inventor.
The issues looked at few files of Inventor 2027 and compared them with
Inventor. The two agree on the basics and complete each other:

| Topic | The project's description | The issues | Meaning for TeamCraft |
|---|---|---|---|
| `71C22321` | path of **one** occurrence, then a byte: 0 hidden, **1 shown**. Of 16,035 entries up to 2023, 1877 are 1, nearly all in deeper levels | paths of hidden occurrences | the show flag exists. A reader that ignores it hides what the view shows |
| Where the path is | up to 2023 in a node of its own (`216B3A55`) that the entry refers to; from 2024 inside the entry | inside the entry | needed to read design views of older files |
| `D4DDE1F5` | path of a sub-assembly and the name of a view of its file; from 2014 also child entries with full paths, and a last byte (1 in 7707, 0 in 157) with an unknown meaning | path and name | hidden and shown entries can also sit below a link |
| View of a sub-assembly without a link | open, not applied | its primary view, nothing hidden (checked with Inventor) | the issues settle it |
| Active view that is no view of the file | `Master`, `[Primary]` or empty; with the files that have no view segment 669 of 8572: nothing is hidden | the text is the name of the model state (#649) | show everything instead of guessing |
| Records without a title | 71 % of the records over all releases | taken as the mark of Inventor 2027 (#649) | the release has to come from the file's version, not from titles |
| Flag `0x40` of a record | not understood; set in 125 of 49,469 records from 2015 on, while the active views hide 1089 occurrences at the top level alone | *not visible* in older files, something else in 2027 files (`src/invplace.rs`) | where a file has a view segment, the view is the better source, in older files too |
| Suppressed occurrences | also a flag `0x100` in `AmDcSegment`, node `90874D61` | ids per model state in `UFRxDoc` | a second source for the state that was active at the last save |
| Model state table, `/MemberDocs/` | not decoded, not mentioned | read | the project cannot help here |

The project reads only the main document of a file. The exact solid of
another model state would need TeamCraft's own reading of the member
documents first.

## Trial

2026-12-24, with the command line tool of the project at commit `517b5d6`: the
two NIST parts of `tests/fixtures/cad/nist` and a local check of 360 parts
saved by Inventor. Only the reader and the STEP writer were used.

| Question | Result |
|---|---|
| How many solids can be read? | 348 of the 356 parts with a solid body |
| Why not the others? | the solid is not in the stream (5), an edge or corner off its surface or not closed (3) |
| How long do reading and writing STEP take? | median 8 ms, nine of ten parts under 43 ms, the largest 2.0 s |
| Do the faces of the display mesh and of the solid belong together? | 30,939 of 31,039 faces (99.7 %) lie on exactly one surface; 48 fit more than one, 52 none |
| And per part? | all faces in 322 of 339 parts (nine very large ones were left out) |
| For how many parts is every face accounted for on both sides? | about 332 of 339 |
| How good is the volume of the preview mesh? | against the exact solid (83 parts) 0.02 % off in the median, 0.23 % at most |
| Does another program read the STEP files? | SolidCraft read 83 of 86 as a closed solid |

What follows from it:

* The volume and the look of today's preview are good. Replacing the mesh
  would gain little and could lose faces.
* What the mesh cannot give is a **size**. A radius measured on triangles is
  close, but it is not the number in the drawing. The solid has that number,
  and the faces can be matched almost completely.
* The solid can differ from the mesh. One part has 126 faces in the mesh and
  128 in the solid. Without the comparison its STEP file would have been another
  part than the one shown. (The number of faces in a STEP file says less: the
  writer cuts a winding face into pieces, and so one part with 10 faces on both
  sides has 44 there.)
* **The surface alone is not enough.** A bore in the left wall and one in the
  right wall can lie on the same cylinder. So the border counts too: the open
  sides of the triangles of a face have to run along the edges of its partner
  in the solid, and along all of them. A second run with this rule, one to one
  between all faces, accepted 320 of the same 339 parts with 0.005 mm for the
  edges and 328 with 0.05 mm; no face had a choice between two partners at
  0.005 mm. (Run with a prototype on the STEP files of the first run.)
* The mesh is far more exact than 0.005 mm. In 22,000 faces that were surely
  paired, the middle one of the distances of the points was under 0.000005 mm
  (for each 100 mm of size) in 99 of 100 faces, and that of the angles of the
  normals under 0.00002 radians in 999 of 1000. So a radius that is 0.004 mm
  off shows.
* Spline surfaces are stored as exactly as the others. In 303 paired spline
  faces the points inside a face were within 0.000005 mm of the net wherever
  all of them were measured. Only points on the border were up to 0.008 mm off:
  they lie on a tolerant edge. So a spline face is held to 0.005 mm inside and
  to its normals, and has the tolerance of an edge on its border only.
* **A strict rule has to measure well itself.** The first version of the
  program gave 332 of the 360 parts a STEP file and refused 16 that the
  comparison by surfaces alone had accepted. One of them is really another
  part (126 faces in the mesh, 128 in the solid). The other 15 fit:
  * in most of them a long bent spline edge was replaced by straight pieces
    that were up to 0.08 mm off it; measured on the curve itself the points of
    the mesh are within 0.000001 mm;
  * in three the points on the border of a face lie up to 0.0085 mm off its
    surface – as far as the solid's own edge there;
  * in one a point of the mesh lies exactly on a corner of the solid, and the
    stored curve of the edge ends 0.007 mm beside that corner;
  * one part has the same body twice in the same place, so every face has two
    partners that are alike. Its STEP file has the body twice too, and says so.
* **The count with the program** (2026-12-24, all 360 parts): 344 get a STEP
  file and exact measures, none only one of the two. In each of them every face
  shown has its partner. 53,472 of their 56,666 faces have a measure (a
  diameter, a radius, a plane), in 299 parts all of them; the others are
  free-form faces for the most part. Of the 16 other parts
  * seven have no solid where the reader looks for it, and two no body at all;
  * three have a spline surface the reader does not know or finds damaged;
  * four differ from the mesh in 1 to 20 faces. One is the part with 126 and
    128 faces. One fits and is refused all the same: four of its spline
    surfaces run into a point, where a surface has no sure normal.
* The numbers Inventor stores for mass and volume (ids 58 and 60) are no
  help: 239 of the 360 parts have none, and in 36 of the other 121 the volume
  is more than 2 % off, so it was not updated at the last save. The density (id
  61) is there in all of them.

**Checked in Inventor** (2026-12-24, five of the parts, two of them with spline
surfaces): all five STEP files open as closed solids without a message. Volume
and centre of gravity are those of the original – three volumes to all digits
shown, the two parts with spline surfaces within 0.004 %. Ten exact measures
(diameters, radii, distances, the angles of a chamfer and a cone) are the
numbers Inventor has for the same faces. Colours and the look of threads are
not in the STEP files.

## Decision

1. **The display mesh stays the preview.** It has every face, needs no kernel
   and is there for every part with a body.
2. **The exact solid is read beside it**, by `src/mesh/inventor/exact.rs` with
   the reader and the STEP writer of the project as the vendored crate
   `autodesk-brep` (nine files, no dependency, see `vendor/README.md`).
3. **Nothing exact without a match.** The solid has to be closed, and every
   face of the mesh needs exactly one partner in it: the same surface (all
   points within 0.005 mm, the middle one within 0.0002 mm, the same normals)
   and the same border. Where the solid's own edge is off the surface, by up to
   0.05 mm, the points on this edge may be so too. If one face on either side
   has no partner, there is neither a STEP file nor a single exact measure, but
   the reason. Several faces that all fit each other – two bodies in the same
   place, the halves of a ball – are on one surface with one border, so it makes
   no difference which is which; there only have to be as many on both sides.
   The upper half of a ball twice is still not taken for both halves: the halves
   run along their circle in opposite directions, and a closed solid uses every
   edge once in each direction. So the faces next to them are turned the other
   way, and do not fit.
4. **Few words when a measure is not sure.** A nearly flat strip of a cylinder
   fits many radii; it gets none. Faces on one cylinder are one bore only when
   they share an edge, so the bores of two lugs are two. A bore has a length
   only when both ends are cut off straight.
5. **Model states are said, not detected.** The mesh and the solid of the main
   document both belong to the state that was active at the last save. They fit
   each other in every state, so the comparison cannot notice one that is not
   `[Primary]`. The file mostly says whether `[Primary]` was active
   ([Model states and design views](inventor-model-states.md)); if not, the
   preview page and the STEP file carry a note. The number of the state in the
   file could not be matched with a name in the two parts with several states
   that were looked at, so the note does not name it.
6. **Only in the preview process.** The reader indexes without checks, and a
   damaged file can make it panic or work for long. The child process has the
   sandbox, the time and the memory limit of every preview, and a panic is
   caught there. A failure of the exact solid never touches the preview.

A mesh made from the solid would become interesting when real files turn up
whose display mesh is missing or visibly too coarse, and a mesher with a
compatible licence is on crates.io.

## Open

* Whether other CAD programs than Inventor open the STEP files as the same
  closed solid.
* Parts saved by Inventor 2008 to 2010, whose body nodes are four bytes
  longer, are read by the project's description only.
* Whether the published crate `solidcore` can mesh a solid on its own, and how
  long it takes to build.
* The meaning of the last byte of `D4DDE1F5`.

## Sources

* [patrickiel/solidcraft-autodesk-import](https://github.com/patrickiel/solidcraft-autodesk-import/tree/023f5061ae2a07cbb3956929248d50dc081cfc27)
  at commit `023f506`: `README.md`, `LICENSE-MIT`, `LICENSE-APACHE`,
  `THIRD-PARTY-NOTICES.md`, `docs/LICENSE.md`, `docs/PROVENANCE.md`,
  `docs/RESULTS.md`, `docs/STATUS.md`, `docs/VERSIONS.md`, `docs/ROADMAP.md`,
  `docs/WORKING-NOTES.md`, `docs/inventor/FORMAT.md`,
  `docs/inventor/MAPPING.md` (documents CC-BY-4.0), `crates/inventor-core`,
  `crates/autodesk-core`. Facts restated in own words.
* [tangency-labs/solidcraft, `solidcore/`](https://github.com/tangency-labs/solidcraft/tree/f009b4f13e8edd3edf868e122e2a02acb9405598/solidcore)
  at commit `f009b4f`: `README.md`, `NOTICE`, `ATTRIBUTION.md`, the
  `Cargo.toml` files; [solidcore on crates.io](https://crates.io/crates/solidcore).
  It names [NVIDIA-Omniverse/usd-brep](https://github.com/NVIDIA-Omniverse/usd-brep)
  as its origin; that repository was not looked at.
* `truck-stepio` 0.3.0 and `truck-meshalgo` 0.4.0 (Apache-2.0, the versions in
  `Cargo.lock`), read from crates.io: how loops, tori and shells are handled.
* TeamCraft: [3D preview of Inventor files](inventor-display-preview.md),
  [Inventor 2026 and later](inventor-zstd-streams.md),
  [Model states and design views](inventor-model-states.md),
  [3D preview of Creo parts](creo-brep-preview.md),
  [Previews of native CAD files](cad-previews.md); issues #649, #650, #651,
  #654 and #655.
* "Inventor" is a trademark of Autodesk. It is named only to say which files
  are read.
