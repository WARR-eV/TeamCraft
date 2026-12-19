# Model states and design views of Inventor files

*2026-12-16*

## Question

An Autodesk Inventor part or assembly (Inventor 2022 and later) can hold
several **model states**. Each one can suppress components or features, set
other parameters and iProperties (part number, description) and its own BOM
structure. The BOM of an assembly therefore belongs to a model state, not to
the file. **Design views** (*View representations*) only change what is
visible, colours and the camera.

TeamCraft reads one BOM per file today: the occurrence counts of the model
state that was active when the file was saved
([Instance counts of Inventor assemblies](inventor-instance-counts.md)). Can
TeamCraft read the model states (and design views) from `.iam` and `.ipt`
files without Inventor, and show them, for example with a switch?

## What Inventor stores, from Autodesk's documentation

* Every file of Inventor 2022 and later has at least the model state
  **`[Primary]`**; model states replace the *Level of Detail*
  representations of earlier releases.
* Each model state can have its own parameters, iProperties and BOM.
  Suppressed components are not in the BOM. The BOM structure of a
  component (*Normal*, *Reference* …) can differ per model state.
* An occurrence in an assembly places a **model state of its component**
  (a *member*). The same part file can be placed with two model states, and
  the two can carry different part numbers.
* Autodesk's own PDM groups model states by part number: model states with
  the same part number share one item and BOM, different part numbers make
  separate items.
* Design views and positional representations do not change the BOM.

## Test data

* The test corpus of the [Corliss](https://github.com/Oblikovati/Corliss)
  project: 229 parts and assemblies saved by Inventor 2027, with an index
  (`models.json`) of what Inventor's API reports for every file, including
  its model states, design views and positional representations. As before
  ([Inventor 2026 and later](inventor-zstd-streams.md)), the files were used
  as test data only. Their GPL code was not read, and none of the files is in
  this repository.
* Every file of the corpus has **only the model state `[Primary]`** (33 of
  33 assemblies in the index). **No file with two or more model states was
  available** – neither public nor in `tests/fixtures/cad` (the two NIST
  parts are Inventor 2021, before model states).
* The files were read with a small read-only script (compound file,
  inflated segment streams, text search). No Autodesk software or SDK was
  used and nothing was decompiled.

## Findings

### Where the model state is stored

The name `[Primary]` (UTF-16) is in the stream **`UFRxDoc`**, not in a
segment of `RSeStorage`, in every file of the corpus. An assembly holds it
once, a part twice:

* **The model state table** (parts and assemblies): two copies of a 16-byte
  class identifier (one for assemblies, another for parts), then
  `u32 1`, a byte `0`, the name as `u32` length + UTF-16, then `u32 2` and
  further fields.
* **The suppressed occurrences of the model state** follow the name in an
  assembly: a count and the occurrence ids **as text**. In `as_suppress.iam`
  the one suppressed occurrence (id 4, `as_jrot:1`, suppressed according to
  the index) is stored as `u32 1`, `u32 1`, UTF-16 `"4"`; in assemblies
  without a suppressed occurrence the count is 0. This agrees with the
  earlier note on real files of Inventor 2025–2027
  ([Instance counts](inventor-instance-counts.md), *Suppressed
  occurrences*).
* **Parts** also list their representations in `UFRxDoc`: the design view
  names, each followed by the text `DesignView` (`Right`, `Top` …), then
  `[Primary]`.

What the leading `u32 1` counts, and how a second model state follows the
first, cannot be told from files with one model state: that needs files
with several (see *What is missing*).

### Which model state an occurrence places

Not found yet. With one model state per file there is nothing to tell
apart. The file descriptors and occurrence records of `UFRxDoc`
([Instance counts](inventor-instance-counts.md)) are the place to look in a
file that places a component with a model state other than `[Primary]`.

### Design views

Design views are better known:

* Assemblies of Inventor 2027 keep every design view in
  `DesignViewSegment`: the list of views with the name of the active one, and
  per view its name, its camera and the list of occurrence ids it hides
  ([Inventor 2026 and later](inventor-zstd-streams.md), *Assemblies*). The
  3D preview reads the active view today.
* In parts the list of design views holds `[Primary]` too (the name of the
  primary view) next to `Isometric`, `Front`, `Top` …
* Older files (titled occurrence records) store the visibility of the
  active view as flag `0x40`; whether they keep the other views in the same
  form is not verified.

### The BOM today

The occurrence counts TeamCraft reads leave out the occurrences suppressed
**in the model state that was active when the file was saved** – the flag
`07` of the occurrence records follows the active model state. When a user
saves an assembly with another model state active, the BOM TeamCraft reads
changes with it, without any notice. That is a gap in its own right: the
BOM shown should say which model state it is for.

## Is it possible?

| What                                                             | Possible?                                                       | Basis                                                                  |
|------------------------------------------------------------------|-----------------------------------------------------------------|------------------------------------------------------------------------|
| Names of the model states of a file                              | very likely                                                     | the table in `UFRxDoc`; seen only with one model state                 |
| Suppressed components per model state → BOM per model state      | very likely                                                     | the suppressed ids follow the model state's name; verified for one     |
| Which model state each occurrence places (BOM row = file + state)| open                                                            | not found; needs files that place other model states                   |
| Part number / iProperties per model state                        | open                                                            | stored somewhere else than the shared iProperty streams; not looked at |
| Suppressed features of a part per model state (3D preview)       | hard                                                            | the display tessellation is stored for the active state only (likely) |
| Design views of an assembly: switch in the 3D viewer             | **yes** for Inventor 2027 files                                  | names and hidden lists in `DesignViewSegment`, already read            |
| Design views of older files (Inventor 2019–2025)                 | publicly described                                                            | see [Public readers](inventor-public-readers.md)                                                           |

## What is missing: test files

The format of a second model state cannot be told from the files there are.
The next step is a controlled experiment like the one for suppressed
occurrences ([Instance counts](inventor-instance-counts.md)): files saved by
Inventor once with and once without a single change, and what Inventor's
API reports for them.

1. A part `MS_Plate.ipt` with model states `[Primary]`, `Lang` (one
   dimension changed) and `Ohne Bohrung` (one feature suppressed), with a
   different part number in `Lang`.
2. An assembly `MS_Asm.iam` placing three parts, one of them twice, with
   model states `[Primary]`, `Ohne A` (one occurrence suppressed) and
   `Referenz` (one occurrence with BOM structure *Reference*).
3. The same assembly saved once with `Ohne A` active.
4. An assembly placing `MS_Plate.ipt` twice: once `[Primary]`, once `Lang`.
5. An assembly with two design views that hide different components.

The files must be free to use as test data (best: under an open licence, so
they can go into `tests/fixtures/cad`). A small script on the computer with
Inventor can write down what the API reports for them (model state names,
suppressed occurrences, member per occurrence, part numbers).

## Decision

* Not implemented yet: reading a second model state would be guessing.
  TeamCraft never guesses a BOM.
* Once the test files are there: read the model state table of `UFRxDoc`
  (names, suppressed occurrences), give the BOM from CAD per model state
  with a switch (default: `[Primary]`), and name the model state the BOM is
  for. Rows by file **and** model state once the member per occurrence is
  found.
* Independent of that, possible now: switch between the design views of an
  Inventor 2027 assembly in the 3D viewer. First step (2026-12-17):
  `invplace::design_views` reads every view of `DesignViewSegment` (name,
  hidden occurrence ids, the active one) and `invplace::components_in_view`
  composes an assembly as a chosen view shows it. A file saved before
  Inventor 2027 (records with titles) gives no other view – its stored
  visibility is the active view only, and TeamCraft does not guess.

## Sources

* Autodesk Inventor Help, [About Model States](https://help.autodesk.com/cloudhelp/2025/ENU/Inventor-Help/files/GUID-8E771DBE-1107-4AE8-BE3E-AF3A7977F3C6.htm)
  (read through a search result)
* Autodesk Vault Help, [Working with Model States and Vault Files](https://help.autodesk.com/cloudhelp/2026/ENU/Vault-General/files/GUID-A6C34246-4C97-4EC9-B3CD-79B4DCB68A52.htm)
  (part numbers and BOMs per model state; read through a search result)
* Autodesk Community, [Model State – Inventor 2022](https://forums.autodesk.com/t5/inventor-forum/model-state-inventor-2022/m-p/10232449)
  (BOM structure per model state)
* [Oblikovati/Corliss](https://github.com/Oblikovati/Corliss): test corpus
  `tests/fixtures` with `models.json` (GPL-2.0-only; used as test data only)
* "Inventor" and "Vault" are trademarks of Autodesk; they are named only to
  say which files are read and how their model states behave.
