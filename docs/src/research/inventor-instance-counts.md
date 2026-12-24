# Instance counts of Inventor assemblies

Question: can TeamCraft tell how often an Autodesk Inventor assembly (`.iam`)
places each part or sub-assembly – the BOM quantity – without Inventor, the
way it already does for SOLIDWORKS, NX and STEP assemblies (#247)? Until now
every Inventor BOM line from the CAD references had quantity 1 with the note *check the quantity*. Date: 2026-11-11.

## Test data

32 assemblies of one real Inventor project (not published), saved with
Inventor 2025 to 2027: 390 occurrences of 190 referenced files, among them
Content Center standard parts placed up to 10 times, Design Accelerator
assemblies, mirrored parts and suppressed occurrences. The expected counts
came from Inventor 2027 itself, read through its COM API (`ComponentDefinition.Occurrences`,
`ReferencedDocumentDescriptor`,
`Suppressed`, `BOMStructure`) with an invisible Inventor instance that
opened every assembly read-only. The files themselves cannot be published,
so the unit tests use synthetic files with the same layout.

## Findings

An `.iam` is a compound file (MS-CFB). The stream `UFRxDoc` holds a table
with one *file descriptor* per referenced file:

| Field                 | Content                                                                 |
|-----------------------|-------------------------------------------------------------------------|
| `u32 n`, `n` × UTF-16 | full path of the referenced file                                        |
| `u32`                 | kind of the path (`0x43` workspace, `0x4d` library, `0x2a` older paths) |
| `u32 m`, `m` × UTF-16 | workspace or library name (e.g. *Content Center Files*)                 |
| `u16`                 | flags (1 workspace, 3 library)                                          |
| `u32 k`, `k` × UTF-16 | display name, may be empty                                              |
| `u32 k`, `k` × 6 bytes | `k` = 0 in the files measured                                          |
| `u32`                 | a flag word (`0x2000` on files placed nowhere)                          |
| 2 × 16 bytes          | identifiers (not found anywhere else in the file)                       |
| `u32`                 | id of the file                                                          |
| `u16`                 | **number of occurrences of the file in this assembly**                  |
| 6 bytes               | unknown                                                                 |
| `u32`                 | flags: `0x20` iPart/iAssembly member, `0x10` placed nowhere             |
| (`0x20` only)         | member name (`u32 n`, `n` × UTF-16), `u32`; then the next descriptor    |

A member of a table-driven part and its factory (flags `0x10`, referenced but
placed nowhere; its count field is not an occurrence) used to end the reading
of the table, so the files behind them had no count (2026-12-24; checked on
92 local assemblies: every table is read to its end and the counts equal the
occurrence records).

* The last `u16` matched Inventor's own occurrence count for **all 190
  files** of the 32 assemblies, standard parts included.
* The stream also keeps copies of the table from earlier saves, some with
  older paths; within a table the descriptors follow each other at exactly
  10 bytes (214 of 214), between tables there is a large gap. Only the first
  table is current.
* The table does not tell suppressed occurrences apart: Inventor's BOM
  leaves them out, the count includes them. In the test data that changed 6
  of 190 counts (parts whose occurrences were all or partly suppressed).

### Suppressed occurrences (2026-11-11)

A controlled experiment told where the suppression is stored: a copy of an
assembly was saved by Inventor once unchanged and once with exactly one
occurrence suppressed, and the two `UFRxDoc` streams were compared.

* `UFRxDoc` also holds one **property record per occurrence**, in the order
  of the occurrences, as tagged properties `01 t 01 00 00 00 t value`:
  `05` the occurrence name (`u32` length + UTF-16; the base of `Bolt:3`),
  4 bytes, `02` an identifier (16 + 4 bytes), `07` **1 = suppressed**
  (`19` also changes, 1 → 5). Like the descriptors, the records repeat
  after earlier saves; the first ones – as many as the descriptors count –
  are current.
* The occurrence name is the descriptor's display name (Content Center
  parts: `DIN EN ISO 4762 M6 x 16`), otherwise the file name without
  extension. Identifiers of the referenced file (property `12`) are not in
  the assembly's descriptor, so the name is the link.
* The model state also lists the suppressed occurrences (after `[Primary]`:
  count and the occurrence ids as text) – not needed for the counts of a file
  with one model state.
* Checked: every suppressed record taken off the one file whose name it
  carries gives Inventor's active count for **all 190 files** of the 32
  assemblies (Inventor 2027 API, `Suppressed`); the two assemblies where an
  occurrence name fits no file or two files have no suppressed occurrences.

## Decision

`src/invasm.rs` reads the first descriptor table of `UFRxDoc` and returns (file name, occurrences);
`cadrefs::instance_counts` uses it for
`inventor-assembly` like the other formats, so the folder import, *Quantities
from CAD…* and the BOM-from-references page get Inventor quantities.
Anything that does not fit the layout is skipped, never guessed: a file
without a descriptor has no count (quantity 1, *check the quantity*), as
before. No migration: *Quantities from CAD…* reads the counts from the
stored file, so assemblies imported earlier get them at once; their stored
counts (`file_references.instances`) are refreshed by `teamcraft
rescan-references --format inventor-assembly` (a migration that marks them
for the startup scan would change v0.1.0 data, which the upgrade test
forbids).

The references of an assembly are the files of its file table (`n` records,
`invplace`), not the text found elsewhere in the file, which keeps old names
and paths. A file of the table that no occurrence record refers to is placed
nowhere and counts 0 (2026-12-24), when the records are complete.

Suppressed occurrences are left out (2026-11-11): each suppressed record is
taken off the file whose name it carries; a file with only suppressed
occurrences counts 0 – still referenced and tracked, but not in the BOM,
like SOLIDWORKS parts excluded from the BOM. When the records do not add up (fewer records than occurrences, a
suppressed record whose name fits no file
or several, more suppressed than placed) the descriptor counts stay as they
are, suppressed ones included – never guessed.

**Several model states (2026-12-24, #650).** The flags of the records do not
always follow them: in a real file with four states no record had the flag
`07`, although 4 to 14 of 72 occurrences are suppressed. For such a file the
counts come from the model state table of `UFRxDoc`: the occurrences the state
active at the last save suppresses are left out
([Model states and design views](inventor-model-states.md), *The bytes of the
table*). When the file has model states (it holds member documents) and the
table cannot be read, the counts are **not known**; the flags are not used
instead.

**Entries that start with 0.** By a public description of the format (source on
the same page) the first byte of a property is 1 on 87 % of the entries of the
first section of a record and 0 on all entries of its second section.
The 3D preview (`src/invplace.rs`) accepts both. `src/invasm.rs` still takes
only 1: a second name of an occurrence would shift the counts, and no file
with such an entry was seen. This is a conclusion from the description, not a
finding in a file.

Later, if needed: the counts of every model state, Inventor *Reference* and *Phantom* BOM structures, and
Solid Edge assemblies (no test
files yet).
