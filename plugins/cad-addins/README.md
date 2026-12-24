# TeamCraft add-ins for CAD programs

Add-ins that show the TeamCraft state of the open files **inside the CAD
program** and pass the user's requests to the TeamCraft desktop app:
*Check out*, *Save and check in*, *Get latest*, *Show in TeamCraft*, *New
item* and the same for several open files, a warning when a file that is not
checked out is changed, and a save that leaves such files out. Autodesk
Inventor 2025 and later is the first program; the design and the other
programs are in
[docs/src/research/cad-addins.md](../../docs/src/research/cad-addins.md), the
user guide is [docs/src/guide/inventor-addin.md](../../docs/src/guide/inventor-addin.md).

An add-in holds **no token** and never talks to the server. It talks to the
desktop app over a per-user local channel (protocol `teamcraft.cad`,
[protocol/README.md](protocol/README.md)); the desktop app decides what the
add-in shows and checks every request, and nothing happens without the user
confirming it in the TeamCraft window. When the user opens an assembly from
the desktop app, the add-in opens it in the chosen model state and design
view (only files of the working folder, `core/OpenRules.cs`).

## Projects

| Folder | What | Builds on |
|--------|------|-----------|
| `protocol/` | the protocol's description and its test vectors (`vectors.json`, also read by `desktop/src/cadlink.rs`) | – |
| `core/` | `TeamCraft.Cad.Core` (netstandard2.0 + net8.0): protocol codec, document states, the session with every decision (warn, buttons, what a save writes, reload, reconnect) over `ICadHost` and `ICadTransport` | any system |
| `core.tests/` | xunit: a fake host and transport, every case of `vectors.json` | any system |
| `windows/` | `TeamCraft.Cad.Windows` (net8.0-windows, WinForms): named-pipe transport, status panel, dialogs, log | any system (`EnableWindowsTargeting`) |
| `inventor/` | `TeamCraft.Inventor` (net8.0-windows): the add-in class, ribbon, dockable panel, document events; `TeamCraft.Inventor.addin`, `install.ps1` | Windows with Inventor 2025+ |

```sh
cd plugins/cad-addins
dotnet test core.tests                 # any system
dotnet build windows                   # any system
dotnet build -c Release inventor       # Windows with Inventor installed
```

CI (`.github/workflows/cad-addins.yml`) builds and tests `core`,
`core.tests` and `windows` on Linux and builds `preview`, `preview-dialogs` and
`inventor/Icon.tests`; the Inventor shell needs Inventor's API assembly, which
CI does not have, so it is built and checked on a licensed machine.

### Before every pull request

- [ ] `dotnet test core.tests`
- [ ] `dotnet build windows`, `preview`, `preview-dialogs`, `inventor/Icon.tests`
- [ ] **build `inventor/` on a computer with Inventor**
  (`dotnet build -c Release inventor`) – CI cannot, a green CI says nothing
  about it
- [ ] after a change of `inventor/` or `windows/`: the
  [test script](#manual-test-in-inventor) below

### Licences

All code here is our own, MPL-2.0. The Inventor shell references
`Autodesk.Inventor.Interop.dll` **where Inventor installed it**
(`C:\Program Files\Autodesk\Inventor 20xx\Bin\Public Assemblies\`, MSBuild
property `InventorInteropPath`, `Private=false`, no embedded interop types):
it is never copied into this repository, the build output or an installer –
the build fails if an Autodesk file lands in the output. The community NuGet
package `Autodesk.Inventor.Sdk` is not used. Nothing of Inventor or its
assemblies was decompiled; API facts come from Autodesk's API help and the
IntelliSense documentation installed with Inventor, each recorded with its
source in the research page (CONTRIBUTING.md *Your own work only*, ADR 0005).
NuGet packages (tests and netstandard2.0 only): xunit (Apache-2.0),
Microsoft.NET.Test.Sdk (MIT), System.Text.Json (MIT).

## Install the Inventor add-in

Needs the .NET 8 SDK and Inventor 2025 or later; Inventor must be closed.

```powershell
powershell -ExecutionPolicy Bypass -File plugins\cad-addins\inventor\install.ps1
```

It builds against the installed Inventor and copies the manifest and the
add-in's DLLs to `%APPDATA%\Autodesk\ApplicationPlugins\TeamCraft\` (this
user, every Inventor version from 2025). `-Uninstall` removes the folder,
`-NoBuild` installs what `bin\Release` holds, `-StageTo <folder>` only copies
the files there for a desktop installer that carries them. The add-in writes a
log to `%LOCALAPPDATA%\TeamCraft\cad-addin.log`. The released desktop installers
do not carry the add-in yet (`desktop/README.md`, *CAD add-in files in the
installer*); the step-by-step guide for users – what they need,
unblocking it in Inventor 2027, updating, removing, passing the built folder
on – is in
[docs/src/guide/inventor-addin.md](../../docs/src/guide/inventor-addin.md#install).

## Known limit: a file replaced while it is being opened

The add-in tells a document that is older than its file by the file's time of
last write and size, taken once Inventor has loaded it and after Inventor's own
saves. A file that TeamCraft replaces in the seconds Inventor is still loading
it (a large assembly and its parts) is stamped with the new content, so the old
document in memory is not told apart unless the file's state had said it was
behind. Closing and opening the document again loads the new content.

## Manual test in Inventor

Run on a licensed Windows machine after every change of the Inventor shell
or the Windows parts, with the TeamCraft desktop app of the same commit. Note
the Inventor version and its licence type (education, commercial) with the
result.

Preparation: two parts of one or two revisions in the working folder, one
**checked out** by you (writable) and one **not checked out** (read-only), an
assembly with many parts, and the desktop app signed in. Start the desktop app
and Inventor **normally, not as administrator** (both on the same level, or the
add-in does not connect). Note the SHA-256 of a file (`Get-FileHash`) before a
step that says it must not be written. Steps 21 to 30 need
an assembly whose design views TeamCraft reads (the 3D viewer has a *Design
view* list for it). As long as the server names no model states
(`model_states` of `GET /api/v1/files/{id}/design-views` is empty), *Open in…*
offers only design views – run them again with a model state when it does.

| # | Step | Expected |
|---|------|----------|
| 1 | `install.ps1`, start Inventor, open any document (Inventor 2027: in *Tools → Add-Ins* untick **Block** for TeamCraft, tick *Loaded/Unloaded*) | tab **TeamCraft** on the part, assembly and drawing ribbons (and without a document); panel **TeamCraft** docked right; log line *TeamCraft add-in … in Inventor …* |
| 2 | Desktop app running and signed in | panel: *Connected · (your name)* |
| 3 | Open the checked-out part | panel: item and name, *Yours*; it offers *Save and check in*, *Get latest*, *Show in TeamCraft*; ribbon *Check out* grey, its tooltip says why |
| 4 | Change it (e.g. a sketch dimension) | **no** warning |
| 5 | Open the not-checked-out part, change it | **one** dialog *(file) is not checked out* with *Check out* and *Continue* (Inventor may first ask *Continue with edit?*, the file being read-only); a second change warns no more; *Enter* held down while it appears answers nothing |
| 6 | *Check out* in that dialog (or the ribbon button) | the TeamCraft window comes to the front and asks to confirm; after confirming the panel shows *Yours* within seconds |
| 7 | Ribbon *Save and check in* on the checked-out part | Inventor saves, the TeamCraft check-in dialog opens; after the check-in the panel shows *Not checked out* within seconds |
| 8 | A part with a newer version on the server: *Get latest*, get it in TeamCraft; in Inventor's dialog choose *Not now*; turn *Options* → *Leave out files that are not checked out when saving* off, clear the read-only flag, change the part and save; then turn the option on again and reload | after the Get the dialog *TeamCraft got a newer version of 1 open file*; after *Not now* the save writes **nothing** (same hash), also with the option off, and a message says *… load it again first*; *Reload 1 file* shows the new version |
| 9 | *Save As* of a part to a new name in the working folder | panel follows the new name: *Not in TeamCraft*, with *New item from file* |
| 10 | Save a changed part that is not checked out: once read-only, once with the read-only flag cleared | read-only: Inventor itself does not write it (Inventor 2027: *Save Copy As*). Flag cleared: **no question before the save**; the file is not written (same hash), and one dialog *(file) was not saved* comes after it, with *Check out and save* and *Continue*; *Check out and save* and confirming in TeamCraft saves it |
| 11 | Close the desktop app | panel: *Not connected to TeamCraft*, card *TeamCraft is not running* with *Start TeamCraft*; the ribbon buttons for files are grey |
| 12 | Change a read-only (not checked-out) part now | dialog *(file) is not checked out*: read-only, TeamCraft is not running; with *Start TeamCraft* |
| 13 | *Start TeamCraft* | the desktop app starts (no console window, also for a debug build), the panel connects, shows the states again, and *Starting TeamCraft…* goes away |
| 14 | Open an assembly with many parts | every part appears in the panel's list with a state; no delay in Inventor; the desktop app's watch list follows (`watch` lines of at most 64 paths) |
| 15 | Edit a part in place in the assembly, change it | record whether the warning names the part (OnDocumentChange on the part) or the assembly – the log line *first change of …* says which |
| 16 | Unload the add-in (Add-In Manager) and load it again | tab and panel disappear and come back, no error |
| 17 | Change a part of an assembly outside Inventor (another computer checks in a new version, *Get* here), then open the assembly | Inventor updates it as it opens: **no** warning (log line *first change by Inventor itself (not warned)*, `CadChanges.cs`). *Save All* with the assembly not checked out: it is not written and nothing is asked before; if a message names it, it says that you did not change it and there is nothing to do, and it comes once |
| 18 | Check in (or *Discard my changes* of) a part while it stays open in Inventor, then change it again and save | the warning comes again at that change; the save leaves the part out and says so |
| 19 | In the desktop app (or another computer) *Move to…* a part that nobody has checked out and that is open in Inventor | within a minute the panel says *Moved on server*; the desktop app leaves the copy where it is; close the part, *Get latest*: the copy is in the new folder, changes kept |
| 20 | Policy `CadAddins` = 0 (registry `HKCU\Software\Policies\TeamCraft`), restart the desktop app | panel: *Not connected to TeamCraft*, pointing at that line shows *Your organization turned off the TeamCraft add-ins …*; no *Start TeamCraft*; a change of a read-only part warns with the same reason |
| 21 | An assembly with two or more model states and design views, checked in; Inventor running with the working folder's project. In the desktop app: the ▾ next to *Open in CAD* (or *Check out and open*) → *Open in…*, choose a model state and a design view | the app says *As chosen: model state … and design view …*; Inventor comes to the front with the assembly in both (browser: *Model States*, *Representations*); log without an *open …* line |
| 22 | Close it, then *Open in CAD* with one click; restart the desktop app and do it again | the same model state and design view, without a question; the menu entry reads *Open in… (… · …)* |
| 23 | *Open in…*: model state *[Primary]* with a design view; only a design view (model state *As saved in the file*); an assembly with several design views and one model state | each opens as chosen; the dialog shows only the list with something to choose |
| 24 | Delete or rename the chosen design view (then: model state) in Inventor, save **without** checking in, close, *Open in CAD* | the assembly opens without the choice; the panel and a message of the app say so; the log has Inventor's error (*open …*). **Record** whether Inventor refuses an unknown design view or ignores it |
| 25 | The assembly is already open in another design view: *Open in…* with a new one; the same with another model state | the app says *… was open in Inventor already – it may still show another model state or design view*; **record** what Inventor does: the open window comes to the front with its view unchanged, or a second document opens |
| 26 | Inventor with another project active, once without and once with files open | the app opens the file as before (switches the project, or does not open it) and says that Inventor works with another project file |
| 27 | Inventor minimized, then behind other windows | its window comes to the front, not only the taskbar button |
| 28 | *Open in CAD* on a large assembly, and again while it loads | the app answers at once the first time; the second time after 8 seconds *Inventor is busy – it opens the file as soon as it is free*; no second Inventor |
| 29 | *Open in CAD* while a dialog or a command is open in Inventor | **record**: the assembly opens, or the app and the panel say *… could not be opened – finish the running command and try again* |
| 30 | *Open in…* with Inventor closed, and with an add-in from before this step (no `open` in its `hello`) | the file opens as before; the app says *Not in …: that needs the TeamCraft add-in in a running Inventor* |
| 31 | Change several parts, some checked out, some not (read-only flag cleared), then *Save All* | the parts not checked out are never written (hashes); **one** dialog after the save names them, *Check out and save* lists them in TeamCraft once. A checked-out part that Inventor did not get to is offered with *Save N files* and is written only by that button |
| 32 | The same with *Options* → *Leave out files that are not checked out when saving* off | all are written, one message *… saved, but not checked out by you*; turn the option on again |
| 33 | *Check out several*; in the panel, select two documents | a list with **nothing ticked**, *Cancel* asks nothing; for the ticked files one question in TeamCraft. The panel offers *Check out 2 selected* only with a selection |
| 34 | *Check in all my files*, *Get outdated*, *New item* on a new file; then with a desktop app without these actions | each opens its dialog in TeamCraft and does nothing without the click there; with the older app the buttons are grey |
| 35 | Place a new part that was never saved in a checked-out assembly, then *Save and check in*; the same while the assembly has a newer version to reload | *Save … first – never saved …*, **nothing** is checked in; the reload closes nothing and asks to save the part first |
| 36 | Get the dialog of step 31 with checked-out parts still unsaved: *Not now*; again, then *Save N files*. Cancel Inventor's own *Save Copy As* during a *Save All*. Then *Save As* a part, and close a changed one | *Not now* writes nothing; *Save N files* writes the ticked ones only; files not checked out are not ticked; the cancelled *Save Copy As* leads to the same offer; *Save As* and closing offer nothing |
| 37 | An assembly with a read-only, unchanged part from an older major Inventor release: *Save All*; the same with the desktop app closed. Then a *Save All* with only unchanged read-only files of the current release | the older part is not written (hash), a message says *1 older file was left as it is.*; the unchanged current files cause no message and do not stop the save |

Results of the runs are recorded in the research page
(*Verified on Inventor*).
