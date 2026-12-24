# Inventor add-in

The TeamCraft add-in for Autodesk Inventor shows the TeamCraft state of the
files you have open **inside Inventor**: item, revision, lifecycle state, who
has them checked out, and whether they are up to date. You can *check out*,
*save and check in*, *get latest* and *show in TeamCraft* without leaving
Inventor. The add-in warns you **before** you change or save a file that you
cannot check in.

It is a first version, for **Windows** and **Inventor 2025 and later**. The
desktop app installs it when its installer carries the add-in; otherwise you
build it from the source (see [Install](#install)). The design
behind it, and the plans for other CAD programs, are in the research page
[CAD add-ins: Inventor and Siemens NX first](../research/cad-addins.md).

The add-in needs the [desktop app](desktop.md), running and signed in, on
the same computer and under the same Windows user. It does nothing on its
own: it asks the desktop app, and every request it makes is confirmed or
completed **in the TeamCraft window**.

## What you see

- A ribbon tab **TeamCraft** on the part, assembly and drawing ribbons, and
  when no document is open. It has the buttons *Check out*, *Save and check
  in*, *Get latest*, *Show in TeamCraft* and *Panel*. A button is greyed out
  when it does not apply to the active document, for example *Check out*
  when you already have the file checked out.
- A panel **TeamCraft**, docked on the right the first time you start
  Inventor; *Panel* shows or hides it. It shows:
  - whether TeamCraft is connected (*TeamCraft: signed in as …*);
  - for the active document: item and revision with name, one line such as
    *WIP · Checked out by you* or *Released · Revision B is newer*, and in
    red why you should not change it;
  - the same four buttons;
  - every open document, its referenced parts included, with a sign:

    | Sign | Meaning |
    |------|---------|
    | ● green | checked out by you – change it |
    | ○ yellow | not checked out – check it out before you change it |
    | ■ red | checked out by someone else |
    | ◆ grey | released or frozen – make a new revision in TeamCraft to change it |
    | – | not a TeamCraft file (outside the working folder, or new) |
    | ? | state not known yet |

The texts come from the desktop app, so they follow its language.

## Warnings before a change or a save

The first time you change a document that you cannot check in, the add-in
warns you **once** for that document and says why:

- *… is not checked out. Check it out before you change it …* –
  with **Check out…**, which asks in the TeamCraft window;
- *… is checked out by Dana …*;
- *… is Released and cannot be changed …* (or another state than
  *WIP*);
- *Dana released your check-out of …* – your changes stay on this
  computer, check the file out again;
- *… not checked out by you, as far as this computer knows* – when the
  desktop app has no connection to the server.

*Continue* lets you go on. Files outside your TeamCraft working folder and
new files that are not in TeamCraft yet get no warning. An edit in place
(a part changed inside its assembly) names the part. Inventor's own update
of an assembly when it opens (its parts changed on disk) is not your change
and does not warn; saving that assembly still asks (below).

When the check-out of an open document ends – you checked it in, discarded
it, or someone released it – while it stays open in Inventor, the add-in
warns again at your **next** change and asks again before the next save:
what you change now cannot be checked in.

Files you have not checked out are **read-only** in the working folder, and
Inventor itself watches that: before the first change it asks *Component …
is read-only or in use. Continue with edit?* (the TeamCraft warning follows
on *Yes*), and it does not save over such a file – *Save* opens *Save Copy
As* instead (seen in Inventor 2027).

**Saving** a file you cannot check in that is *not* read-only – you cleared
the flag, or someone released your check-out – asks again: *Cancel* (the
default) cancels the save, *Save anyway* saves, *Check out…* cancels the
save and asks for the check-out in the TeamCraft window.

## The buttons

| Button | What happens |
|--------|--------------|
| *Check out* | The TeamCraft window comes to the front and asks *Check it out now?* – nothing is checked out without your click there. |
| *Save and check in* | Inventor saves the document and the changed files it uses, then TeamCraft's usual check-in dialog opens for that revision. |
| *Get latest* | TeamCraft's *Get* dialog of the revision opens. When the file was outdated and is up to date afterwards, Inventor offers to load it again. Your own changes to a checked-out file are kept – Inventor's document stays as it is. |
| *Show in TeamCraft* | Opens the revision in the TeamCraft window. |

After each action the panel shows the new state within a few seconds.
What others do – a check-out, a check-in, a new version of a file you have
open – shows in the panel within about two seconds too (the desktop app's
live updates, see *TeamCraft Desktop*); with a server older than the app,
within a minute.

When someone moves an open file to another folder in TeamCraft (*Move to…*),
the panel says *Moved on the server to …* with the new place. Close the
file in Inventor, then *Get latest* moves your copy there – with any changes
you made to it. A checked-out file cannot be moved in TeamCraft; move your
own checked-out files in the working folder instead (see *TeamCraft Desktop*). While Inventor has it open, TeamCraft
leaves the copy where it is, so Inventor's next save is not lost.

A file of your own check-out cannot be moved with *Move to…* – move it in
Explorer instead (close it in Inventor first). The panel then says *Moved on
this computer – the check-in moves it on the server too*; *Save and check
in* moves it on the server as well. Open the assemblies and drawings that use
it once and save them, so they find it at its new place.
Without a sign-in in the desktop app, TeamCraft only says *sign in first,
then try again*.

## Opening an assembly from TeamCraft

When you open an assembly from the desktop app (*Check out and open*, *Open in
CAD*), the add-in opens it in the **design view** the file was saved with, or
in the one you chose with *Open in…* there – see
[Check out and open](desktop.md#check-out-and-open). By itself Inventor opens
the design view *[Primary]*, which is locked: what you show or hide in it is
not saved. The add-in opens a chosen **model state** the same way; the desktop
app offers them once the server reads their names from the file, which it does
not do yet.

For that Inventor has to be running, with the panel saying *signed in as …*,
and work with the project file of your working folder. If Inventor cannot open
the assembly as chosen – the name was changed or deleted on this computer, for
example –, the add-in opens it without the choice, and the panel and TeamCraft
say so.

## When TeamCraft is not running

The panel says *TeamCraft is not running.* and offers **Start TeamCraft**
(the desktop app that was started last on this computer). Until it runs, the
states are unknown; a change to a read-only file warns *… is read-only …
TeamCraft is not running* and also offers *Start TeamCraft*. The add-in
retries the connection by itself and never stops Inventor from working.

The same happens with a desktop app that is too old to know the add-in. When
the add-in and the desktop app speak different protocol versions, the panel
says which one to update.

When your organization **turned the add-ins off** (the desktop policy
`CadAddins`, [Deploying the desktop app](../admin/desktop-deployment.md)),
the panel says *Your organization turned off the TeamCraft add-ins …* and
offers no *Start TeamCraft*: the desktop app runs, but does not talk to
CAD programs. Check files out and in in the TeamCraft window; a read-only
file still warns before you change it.

## Install

The add-in is installed once per Windows user, without administrator rights.
Which way you take depends on your desktop app: *Settings → CAD add-ins* either
offers **Install**, or says *This build of TeamCraft does not carry the add-in
files*. The official downloads do not carry them yet; then build the add-in
[from the source](#build-it-from-the-source).

### From the desktop app

1. Close Inventor – it keeps a loaded add-in's files open, and TeamCraft
   changes nothing while it runs.
2. In TeamCraft open *Settings → CAD add-ins*. It lists the Inventor versions
   on this computer with the state of the add-in: *Not installed*,
   *Installed 0.1.0*, or that it differs from the one the app carries.
3. Click **Install** (later **Update**). The files go to
   `%APPDATA%\Autodesk\ApplicationPlugins\TeamCraft\`; one installation serves
   every Inventor version from 2025, so the buttons of each version act on the
   same folder.
4. Start Inventor and open any document. For Inventor 2027 see
   [the blocked add-in](#inventor-2027-blocks-the-add-in) below – TeamCraft
   never lifts that block for you.

**Remove** deletes the add-in's own files; other files you put into that folder
stay. After an update of the desktop app, look there again: it says when the
installed add-in is not the one it carries. An add-in installed with the script
shows up there too.

When your organization turned the add-ins off (policy `CadAddins` = 0),
*Install* and *Update* are not offered; *Remove* still is.

### Build it from the source

The script builds against the Inventor on your computer – Inventor's API
assembly is never shipped with TeamCraft.

#### What you need

- Windows with **Inventor 2025 or later** (one installation is enough; the
  add-in then works in every installed version from 2025).
- The **TeamCraft desktop app** in a version that knows the add-in – the
  first release after 0.2.17. With an older one the panel only says
  *TeamCraft is not running*.
- The **.NET 8 SDK**, to build the add-in:

  ```powershell
  winget install --id Microsoft.DotNet.SDK.8 -e --source winget
  ```

- The **TeamCraft source**: with Git, `git clone
  https://github.com/WARR-eV/TeamCraft.git`, or *Code → Download ZIP* on
  GitHub and unpack it.

#### Install it

1. Close Inventor – it keeps a loaded add-in's files open, and the script
   refuses to run while Inventor is running.
2. In PowerShell, in the folder of the TeamCraft source:

   ```powershell
   powershell -ExecutionPolicy Bypass -File plugins\cad-addins\inventor\install.ps1
   ```

   It builds the add-in and copies it to
   `%APPDATA%\Autodesk\ApplicationPlugins\TeamCraft\`: the manifest
   `TeamCraft.Inventor.addin` and the add-in's own DLLs, nothing else. It
   ends with *Installed to …*.
3. Start TeamCraft and sign in, then start Inventor and open any document.
   The ribbon gets the tab **TeamCraft**, and the panel **TeamCraft** docks
   on the right with *TeamCraft: signed in as …*.
4. In Inventor 2027 lift the block as below.

### Inventor 2027 blocks the add-in

**Inventor 2027 blocks the add-in at first**, because it is not signed yet: no
TeamCraft tab appears. Open *Tools → Add-Ins* (the *Add-In Manager*), select
**TeamCraft** (*Publisher: Unknown*, *No signature was present in the file*),
untick **Block**, tick **Loaded/Unloaded** and **Load Automatically**, and click
*OK*. The tab and the panel appear at once, and Inventor remembers the choice.

The *Add-In Manager* lists the add-in as **TeamCraft**; there you can also
unload it for a session or stop it from loading.

### Update or remove a build of your own

Get the new source (`git pull`, or a new ZIP), close Inventor and run the
same command again: it replaces the files. Use a desktop app of the same
version – a different protocol version makes the panel say which one to
update.

To remove it, use *Settings → CAD add-ins*, or close Inventor and run:

```powershell
powershell -ExecutionPolicy Bypass -File plugins\cad-addins\inventor\install.ps1 -Uninstall
```

It deletes `%APPDATA%\Autodesk\ApplicationPlugins\TeamCraft\`. The add-in
writes no registry entries; what stays is its log in
`%LOCALAPPDATA%\TeamCraft\` and Inventor's own memory of your *Add-In
Manager* choices.

### On a computer without the SDK

The installed folder works on any computer with Inventor 2025 or later. Who
has built it can give the folder
`%APPDATA%\Autodesk\ApplicationPlugins\TeamCraft\` (all its files) to a
colleague, who copies it to the same place under their own Windows user,
with Inventor closed, and unblocks it in Inventor 2027 as above. Take it
only from someone you trust: an add-in runs inside Inventor with your
rights.

### When something does not work

The add-in writes a log to `%LOCALAPPDATA%\TeamCraft\cad-addin.log` (at
most 1 MiB, then it starts a new one) – the first line of each start reads
*TeamCraft add-in … in Inventor …*. No log at all means Inventor did not
start the add-in: check the *Add-In Manager* (blocked, not loaded) and that
the folder above holds `TeamCraft.Inventor.addin`. Attach the log when you
report a problem.

## Security and privacy

- The add-in holds **no password or token** and never talks to the TeamCraft
  server. It talks only to the desktop app, over a channel that only your
  Windows user can open (a named pipe, `\\.\pipe\teamcraft-cad-<your SID>`).
- It tells the desktop app which files are open in Inventor and when one is
  changed, saved, saved under a new name or closed – nothing else, and only
  the paths. The desktop app answers with what it shows.
- A request from the add-in is a request, not an order: the desktop app
  checks that the file is in your working folder and came from TeamCraft,
  and you decide in the TeamCraft window.
- The desktop app can ask the add-in for one thing: to open an assembly. The
  add-in opens only `.iam` files inside your TeamCraft working folder, and
  never changes Inventor's project.

Details for administrators and reviewers:
[threat model](../dev/threat-model.md#cad-add-ins), protocol:
`plugins/cad-addins/protocol/README.md` in the source.

## Not yet

- the add-in in the official downloads of the desktop app;
- an add-in for Siemens NX, SOLIDWORKS or Solid Edge;
- machine-wide installation for all users of a computer;
- *Check out* of a whole assembly from Inventor – use the desktop app;
- another design view in an assembly that is open already – switch it in
  Inventor;
- a hint while you work in the locked design view *[Primary]*, and a warning
  at the check-in when a model state of the assembly is older than its parts.
