# Model states and design views of Inventor files

*2026-12-16, completed 2026-12-24 (#649, #650, #651, #654)*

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
  33 assemblies in the index). **No public file with two or more model states
  was found**, and `tests/fixtures/cad` has none (the two NIST parts are
  Inventor 2021, before model states).
* Real assemblies of Inventor 2027 with up to four model states, compared
  with what Inventor 2027.1 and 2027.2 report through their documented COM
  API: #649, #650 and #651, summed up in #654 (2026-12). The files belong to
  a project and cannot be shared; only numbers and layouts were written down.
  Findings that rest on them name the issue.
* A public description of the format: `docs/inventor/FORMAT.md` of
  [solidcraft-autodesk-import](https://github.com/patrickiel/solidcraft-autodesk-import),
  commit `023f506`, CC-BY-4.0. Facts only, no code. Its counts over 8572
  assemblies of the releases 2012 to 2027 are that project's own.
* The files were read with a small read-only script (compound file,
  inflated segment streams, text search). No Autodesk software or SDK was
  used to read them and nothing was decompiled.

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

What the leading `u32 1` counts cannot be told from files with one model
state.

### Several model states (#650)

The table holds **every** model state, one after the other:

1. its name, with the key of its member document;
2. pairs *occurrence id → model state of the component it places*;
3. the ids of the occurrences **suppressed** in this state.

Ids are decimal text. Compared with Inventor for an assembly with four model
states (72 occurrences at the top level; 14, 14, 4 and 12 suppressed; 1, 1, 3
and 2 pairs): both lists agree for all four.

* `___LODFactoryRep` is an extra entry and no model state: it repeats the
  pairs and the list of the state activated last.
* `/MemberDocs/<key>/` (a key of 27 characters) holds a **complete document**
  with its own `RSeStorage` and its own streams. Inventor writes one for a
  state other than `[Primary]` once that state was used, so a state without
  a member document is normal; the table lists it all the same.
* The records of the main document are not the whole list of occurrences: 8
  of the suppressed ids are not among its 70 records. They belong to
  components added later; the member documents have 59 and 72 placements.
* The flag `07` of the occurrence records is set for **none** of the
  suppressed occurrences of this file. So nothing is taken off its counts,
  and they fit no model state.
* **Not written down in the issues:** the bytes between these parts. See
  *The bytes of the table*.

### Which model state an occurrence places

The pairs of the table (#650). They were followed one level down: the assembly
places a sub-assembly in its state X, and the table of the sub-assembly says
that in X its occurrence 1 places a part in a state of the part. Inventor
reports the same.

### Design views

`DesignViewSegment` holds every design view of an assembly
([Inventor 2026 and later](inventor-zstd-streams.md), *Assemblies*): the list
of views (`328FC2EA`) with the name of the active one, and per view
(`9DC2A241`) its name and refs to what it says. Two classes matter for the
visibility:

* **`71C22321`, one component hidden or shown:** 6 bytes, the path of the
  component, one byte. The path is the list of occurrence ids from the top of
  the assembly: `[41]` is the occurrence 41, `[120, 129]` the occurrence 129
  inside the sub-assembly 120 (#651, compared with Inventor). Ids of deleted
  occurrences stay in the file. The byte is **0 = hidden, 1 = shown**; 1 is
  found almost only in deeper paths (public description; the issues did not
  look at it).
* **`D4DDE1F5`, the design view a component shows:** 6 bytes, the path, the
  name of a design view of the component's own file (#651, compared with
  Inventor); then refs to further sections of both classes, whose paths start
  at the top of the assembly too, and one byte of unknown meaning (public
  description).
* A component **without** such a link shows its primary view, nothing hidden
  – not the view that was active when its own file was saved (#651, compared
  with Inventor).

Up to release 2023 the path is a section of its own (`216B3A55`) and the entry
holds a ref to it; from 2024 it is part of the entry (public description).
Other classes a view refers to are the camera (`08823621`) and `EBA31E2E`,
`8902B593`, `D9980532`, `9B043321`, `47C98A81`; they hide no component (#651).

`[Primary]` is a real, locked design view that hides nothing (#649). The list
of stored views does not name it, but it can be the active one: in three
assemblies the name stored as active was `[Primary]`. That name is in the
language of the program and may be none of the file's views (public
description: about 188 of 7978 assemblies with views); then nothing is
hidden.

The two views the main document lists are the same in all model states (#651).
Every member document keeps a copy; a copy can lag behind (5 instead of 7
paths in one), and one member document has a view the main document does not
list (#650).

**The title of an occurrence record says nothing about the release.** #649 met
assemblies with 68 records without and 2 with a title, and with 65 and 2. By
the public description 71 % of the records have none, in all releases.

### The BOM before the table was read

Until the table was read, the occurrence counts left out only the occurrences
with the flag `07` of the occurrence records, which follows the model state
active at the last save. With several model states even that was not certain:
in the file of #650 the flag was set for no occurrence. See *Decision*.

## Is it possible?

| What                                                             | Possible?                                                       | Basis                                                                  |
|------------------------------------------------------------------|-----------------------------------------------------------------|------------------------------------------------------------------------|
| Names of the model states of a file                              | **done** (2026-12-24)                                           | the table in `UFRxDoc`; content compared with Inventor (#650)          |
| Suppressed components per model state → BOM per model state      | **done** (BOM from CAD: saved state; other states: shown, not stored) | the list of each state; equal to Inventor in four states (#650)        |
| Which model state each occurrence places (BOM row = file + state)| **done**                                                        | the pairs of the table; equal to Inventor, one level down too (#650)   |
| Part number / iProperties per model state                        | open                                                            | stored somewhere else than the shared iProperty streams; not looked at |
| Suppressed features of a part per model state (3D preview)       | hard                                                            | the display tessellation is stored for the active state only (likely) |
| Design views of an assembly: switch in the 3D viewer             | **done** for files of Inventor 2024 and later                   | paths and links in `DesignViewSegment`; switch in the viewer (2026-12-19, sub-assemblies 2026-12-24) |
| Design views of older files (Inventor 2019–2025)                 | publicly described                                                            | see [Public readers](inventor-public-readers.md)                                                           |

## The bytes of the table (2026-12-24)

Read off the project's own assemblies with several model states, integers
little endian, a string as `u32` length + UTF-16LE:

```text
u32 number of states
per state:
  u8 2 | name (empty for [Primary] in some files) | u32 0 | u8 4
  | 16 bytes | u32 0 | u32 entries
  per entry:  occurrence id in decimal (string) | u8 flags | u16
              | u16 names | names × string | u16 0
  4 bytes
```

Flag 1 means suppressed, flag 2 that the component is placed in the state
named; only such entries have a name. `___LODFactoryRep` is followed by eight
bytes and a list of the same form: it equals the list of the state active at
the last save. Compared with what Inventor reports for one assembly in four states
× four design views (occurrence by occurrence, with the state of each
component) and for every other assembly of the project (number of visible
parts).

* **Which document counts** (2026-12-24, an assembly with five model states,
  three member documents, saved in a state other than `[Primary]`; compared
  with Inventor occurrence by occurrence). Only the document of the state
  active at the last save is up to date. The main document still held six
  deleted components and lacked eleven new ones; the 75 occurrences of the
  saved member document are those Inventor lists in every state.
* Behind the main document `UFRxDoc` holds one section per state other than
  `[Primary]`: name, `u16` number, `u16 1`, the key of the member document,
  `u32 0`, the entries of the state, then a file table and occurrence records
  like those of the main document. The number plus 2 is the id of the state
  (next section). Entries of a state not used since can lag behind the table.
* **Placements differ from state to state** (a constraint with another offset
  moved six components by 10 mm). The preview takes those of the state's own
  document, unless that lacks a component the state shows: then it is older
  than the component, and the main document counts. What is missing there comes
  from the document saved last. Compared with Inventor: exact in the saved
  state; in the four others one or two of about 60 components were 1.5 to
  9 mm off, because Inventor solves the constraints again when a state is
  activated.
* A state that would show an occurrence the document saved last does not place
  is not offered.
* The file references are those of the document saved last; files only the main
  document names are listed with the quantity 0.
* The design views of the document saved last apply in every model state (the
  main document lacked one of four).
* `[Primary]` is the first state of the table. Its name is empty or
  `[Primary]` in the files seen; any reserved name in brackets is taken too
  (assumption: an Inventor in another language may write its own word).
* A state the file does not offer is never replaced silently: the preview
  shows what was saved and counts the parts as possibly shown in another
  model state.
* A table with more than 150 000 entries over all states is not read; the
  quantities from it are then "not known", never wrong.
* The table is searched with a fixed budget of bytes read for the whole file.
  A state that names an occurrence twice makes the table unreadable.
* A part's shape in a state other than `[Primary]` is in its member document.
  Its main document need not be `[Primary]`, so the file has to say which
  state was active when it was saved (next section). Without that, the
  preview warns for a `[Primary]` part that has member documents.
  Comparing the main graphics segment with the members' was tried as a sharper
  sign and dropped: it does not tell the saved state.

### Which state was active at the last save

In a file with several states, `UFRxDoc` holds once, in front of the package
appended to it:

```text
03 00 90 00 00 00 | u32 state id | u32 0 | u32 length | package ("PK…")
```

Id 1 is `[Primary]`; other states have higher ids, which are not their place
in the table. TeamCraft only asks whether the id is 1.

Checked (2026-12-24):

* 18 saved versions of three assemblies of one project, each with two to four
  states. The active state is known without this field, from the list
  repeated under `___LODFactoryRep`: 8 had `[Primary]` active, all with id 1;
  10 had another state active, none with id 1.
* Test files made with Inventor 2027.2: one part saved three times with
  `[Primary]`, another state and `[Primary]` active (ids 1, 2, 1), and one
  assembly saved with its second state active (id 2). The part saved with the
  other state active kept the `[Primary]` shape in its main document.
* A file whose only other state was deleted has neither the table nor member
  documents nor the field.

Not checked: which releases wrote the project's files and whether older ones
write the field (without it the preview warns); deleting one of several
states; parts from a real project with `[Primary]` active (the two with member
documents there have other ids).

## Open

A long table moves the list of references that follows it. The preview looks
for that list in the first 64 KiB of `UFRxDoc` (`TABLE_WITHIN` in
`src/invplace.rs`); this was never too little so far.

**A second source, to check the first one:** the public description names a
flag for suppressed occurrences in the segment `AmDcSegment` – class
`90874D61`: 6 bytes, a ref, then `u32` flags at offset 10, bit `0x100` =
suppressed. The occurrence id is in class `90874D60` (or `06DCEFA9`), counted
from the end of the section: the ref to the `90874D61` section at −26, the id
at −16. It is the state of that document only: the main document has its
own, every member document too.

Test files that may be published are still wanted, for `tests/fixtures/cad`:
an assembly with two model states (one occurrence suppressed, one component
placed in another state) and two design views, saved once with each state
active.

## Decision

**Model states: read** (`src/invstates.rs`, `src/invplace.rs`,
`services/assemblies.rs`; 2026-12-24, #650, #654):

* The preview, the file references and the BOM from CAD follow the state that
  was active at the last save. Suppressed occurrences are left out; a part that
  is placed but suppressed counts 0.
* `?model_state=` shows another state: a list in the 3D viewer, the lists of
  the desktop app's *Graph* tab, and *Components per model state* below the BOM
  in its *Structure* tab. A sub-assembly is followed in the state its parent
  places it in.
* The stored BOM stays one per revision; choosing a state never changes it.
* A table that does not add up is not used.

**What the tests prove.** No file with two or more model states may be
published, so the tests build small files to the layout written above
(`src/invstates.rs`, `src/invplace.rs`, `tests/api_flow.rs`). They show that
the reader matches this description, not that the description matches
Inventor. That was compared by hand, with the files and versions named under
*Test data* and *The bytes of the table*.

**Left for model states:** part numbers and iProperties per state, features
suppressed in a part without a member document, and a model state switch for
the BOM in the web UI.

**Design views: done** (`src/invplace.rs`, `services/assemblies.rs`;
2026-12-19, completed 2026-12-24):

* An assembly saved by Inventor 2024 or later (layout 15 of `UFRxDoc`) takes
  the visibility from its design views, and so does any other as soon as
  **one** occurrence record has no title. An older assembly whose records all
  have a title keeps the flag `0x40`: that was checked with files of Inventor
  2019 to 2022.
* The paths are kept: a path of one id hides that occurrence, a longer one a
  component inside the sub-assembly. Paths that start at an occurrence the
  assembly no longer has are left out. An entry that says *shown* never
  hides; one that is cut before this byte is not read.
* A sub-assembly shows the design view it is linked to, with everything
  that view says, and so on downwards; without a link its primary view.
* When several say something about the same component, the outermost
  assembly counts: its entries before the linked view of the sub-assembly,
  that one before *nothing hidden*. **This order is a conclusion** from the
  show flag and #651; it was not compared with Inventor. A sub-assembly that
  is hidden is not shown in part either.
* `[Primary]` is offered first, and a view is given as active only when it
  is one of the views offered.
* Limits against damaged files: 1000 views and 32 ids per path (more are
  ignored), 16 MiB of entries and links (with more, no design view is offered
  and nothing is hidden).

**Left for design views:**

* Assemblies whose records all have a title: they offer no design view, and as
  a sub-assembly they show the view they were saved in, whatever the assembly
  above links them to. The public description covers these files too; none was
  at hand to compare.
* The copies in the member documents, with the views only they have.
* The last byte of a link, and a shown component inside a hidden sub-assembly.

## Sources

* Autodesk Inventor Help, [About Model States](https://help.autodesk.com/cloudhelp/2025/ENU/Inventor-Help/files/GUID-8E771DBE-1107-4AE8-BE3E-AF3A7977F3C6.htm)
  (read through a search result)
* Autodesk Vault Help, [Working with Model States and Vault Files](https://help.autodesk.com/cloudhelp/2026/ENU/Vault-General/files/GUID-A6C34246-4C97-4EC9-B3CD-79B4DCB68A52.htm)
  (part numbers and BOMs per model state; read through a search result)
* Autodesk Community, [Model State – Inventor 2022](https://forums.autodesk.com/t5/inventor-forum/model-state-inventor-2022/m-p/10232449)
  (BOM structure per model state)
* Issues #649, #650, #651 and #654 of TeamCraft: own files compared with
  Inventor 2027.1 and 2027.2 through the documented COM API (`ModelStates`,
  `DesignViewRepresentations`, `Occurrence.Suppressed`, `Occurrence.Visible`)
* [solidcraft-autodesk-import](https://github.com/patrickiel/solidcraft-autodesk-import/tree/023f5061ae2a07cbb3956929248d50dc081cfc27),
  `docs/inventor/FORMAT.md` at commit `023f506` (CC-BY-4.0): show flag, place
  of the path per release, further sections of a link, names of the active
  view, `AmDcSegment`; facts only, no code
* Autodesk Inventor API Help, [Model States](https://help.autodesk.com/cloudhelp/2025/ENU/Inventor-API/files/ModelStates_Overview.htm)
  (member documents are written when a state is used; named in #650)
* [Oblikovati/Corliss](https://github.com/Oblikovati/Corliss): test corpus
  `tests/fixtures` with `models.json` (GPL-2.0-only; used as test data only)
* "Inventor" and "Vault" are trademarks of Autodesk; they are named only to
  say which files are read and how their model states behave.
