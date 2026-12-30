# Fixtures of the 2D drawing previews (`src/drawing/`)

Each file from elsewhere keeps the licence of its project (the `LICENSE-*`
files next to it); the others are TeamCraft's own work.

| File | Source | Author, licence |
| --- | --- | --- |
| `dxf/arrayed-holes.dxf` | <https://github.com/bjnortier/dxf>, `test/resources/` (written by a CAD program, `$ACADVER` AC1021) | Ben Nortier, MIT |
| `dxf/bin_dxf_r12.dxf`, `dxf/bin_dxf_r14.dxf` | source distribution of [ezdxf](https://github.com/mozman/ezdxf) 1.4.5 (PyPI), `integration_tests/data/` | Manfred Moitzi, MIT |

`kicad-board/` is TeamCraft's own small board (`board.kicad_pcb`, written by
hand) and what `kicad-cli pcb export gerbers`, `drill` and `dxf` of KiCad
7.0.11 made of it: outline 40 × 30 mm with one 5 mm corner, four plated 1.0 mm
holes, one plated slot 1.0 × 2.5 mm, two unplated 3.2 mm holes. The
`*-inch*` drill files are the same holes in inches with leading zeros left out,
the slot drilled (`G85`) or routed.
