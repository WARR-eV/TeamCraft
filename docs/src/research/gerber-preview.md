# Gerber and Excellon preview

How TeamCraft reads the board files of a PCB for the 2D preview (#375):
single layers, their thumbnails and the stacked board view of a revision
(`src/drawing/`).

## Sources

* **The Gerber Layer Format Specification, revision 2026.05**, Ucamco
  (<https://www.ucamco.com>). Sections used: 4.2 (unit, format), 4.3 to 4.5
  (apertures, standard templates, macros), 4.6 to 4.8 (plot state, arcs,
  operations), 4.9 (polarity, mirroring, rotation, scaling), 4.10 (regions),
  4.12 (step and repeat), 4.13, 5.1 to 5.6.3 (attributes, `.FileFunction`,
  also as `G04 #@!` comments), 8 (deprecated commands: `G70`/`G71`, `G74`,
  `G54`, `IP`, `OF`, `SF`, trailing zero omission, incremental notation).
* **XNC format specification, revision 2021.11**, Ucamco: a strict subset of
  IPC-NC-349 ("Excellon"). Sections used: 3 (commands) and 4 (attributes).
* Both documents are copyrighted and not part of the repository.
* **Excellon beyond XNC.** IPC-NC-349 itself and Excellon's manuals were not
  read. `M71`/`M72`, `LZ`/`TZ`, the drilled slot `G85` and the comments that
  name the number format (`;FILE_FORMAT=i:d`, `; FORMAT={i:d/…`) are taken
  from files KiCad 7.0.11 writes (`LZ`: leading zeros are written, trailing
  ones left out; `TZ`: the reverse) – checked for `TZ` by comparing the inch
  and metric output of the same board.
* **File names** of layers without attributes: the rules of the MIT-licensed
  package [`whats-that-gerber`](https://github.com/tracespace/tracespace)
  4.2.7, reduced to the extensions and names listed in
  `src/drawing/board.rs`.

## What is read

Gerber: `FS`, `MO` (and `G70`/`G71`), `AD` with `C`, `R`, `O`, `P` and macros
(primitives 1, 2/20, 21, 4, 5, 7, variables and expressions), `D01` to `D03`,
`G01` to `G03` with `G74` or `G75`, `G36`/`G37`, `LP`, `LM`, `LR`, `LS`, `SR`, `TF.FileFunction`,
trailing zero omission.

Excellon: `M48` header, `METRIC`/`INCH`, tools, drill hits, `G85` slots,
routing with `G00`/`M15`/`G01`/`G02`/`G03` (radius `A`)/`M16`.

## What is not read

* Counted as not shown: block apertures (`AB`), arcs without a quadrant mode
  (`G74` or `G75`), draws with apertures other than circles (and straight ones with
  rectangles that are not turned), macro primitives 6 and 22, repeat codes and patterns, rout
  arcs given with `I`/`J`.
* Refused: incremental coordinates, negative images (`IPNEG`), and `OF`,
  `SF`, `MI`, `AS`, `IR` with other than their neutral values.

## Sizes are only given when certain

* The board size is the box around the **centre lines** of the outline layer,
  and only when that layer was read completely.
* A single file gets a size only with a stated unit, nothing skipped and its
  end command.
* Drill coordinates without a decimal point are placed only when the file
  states both the number of places and which zeros are left out; otherwise
  only the tool sizes are reported.
* A tool diameter without a decimal point is not used.

## How it was checked

`tests/fixtures/drawing/kicad-board` is a board made for this, exported by
KiCad 7.0.11; the tests compare outline size, hole and slot counts, positions
and aperture shapes with the values the board was written with.
**Not yet verified:** the rendered image against an independent Gerber viewer,
and files of other CAD programs.
