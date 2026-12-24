# Icons of the Inventor add-in

Our own drawings, MPL-2.0 like the rest of the add-in: nothing from Autodesk or
from another icon set. Shapes follow the desktop app (`ICONS` in
`desktop/ui/js/core.js`), colours its tokens (`shared/css/skins.css`).

| Name | Shape | Meaning, use |
|------|-------|--------------|
| `action-check-out` | padlock outline | *Check out* |
| `action-check-in` | arrow up out of a tray | *Save and check in* |
| `action-get-latest` | arrow down to a line | *Get latest* |
| `action-get-all-outdated` | two arrows down to a line | *Get all outdated* |
| `action-show` | eye | *Show in TeamCraft* |
| `action-start` | window with a play mark | *Start TeamCraft* |
| `action-new-item` | page with a plus | *New item from file* |
| `action-refresh` | circular arrow | *Refresh* |
| `action-panel` | window with a side bar | *TeamCraft panel* |
| `action-check-assembly` | clipboard with a check mark | *Model* group: check the assembly |
| `action-show-states` | list with coloured marks | *Model* group: show the states |
| `action-update-properties` | page with a circular arrow | *Model* group: update the properties |
| `state-mine` | disc with a check mark | checked out by you (`DocMark.Mine`) |
| `state-locked-other` | solid closed padlock | checked out by somebody else (`DocMark.Other`) |
| `state-not-checked-out` | open padlock | not checked out (`DocMark.Free`) |
| `state-modified` | wrench | changed on this computer (`file`: `modified`) |
| `state-outdated` | clock | the server has a newer file (`outdated`) |
| `state-conflict` | solid triangle with "!" | changed here and on the server (`conflict`) |
| `state-new` | page with "?" | not a TeamCraft file, or state unknown (`DocMark.Unmanaged`, `Unknown`) |
| `state-released` | flag | released (`lifecycle`: `released`) |
| `state-not-running` | crossed-out window | TeamCraft is not running |

States differ by shape, not only by colour.

## Files

- `<name>.svg`: source on a 24 px grid, for 24, 32, 48 and 64 px.
- `small/<name>.svg`: simplified drawing on a 16 px grid, for 16 and 20 px.
- `png/<light|dark>/<name>-<size>.png`: generated, transparent background;
  `light` and `dark` are Inventor's UI themes.

After changing an SVG, run `python3 render.py` (needs `rsvg-convert` from
librsvg) and commit the PNGs with it. The sources carry the light colours; the
script swaps them for the dark ones (`DARK` in `render.py`), so use only those
colours. `python3 render.py --overview sheet.png` also draws all icons on one
sheet, with 16 px enlarged and in grey.
