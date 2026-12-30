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
  when no document is open, in four groups:
  - *This file*: *Check out*, *Save and check in*, *Get latest*, *Show in
    TeamCraft*, *New item*;
  - *Several files*: *Check in all my files*, *Check out several*, *Get
    outdated*;
  - *Model*: *Check assembly*, *Show states in the model*, *Update
    properties*;
  - *View*: *Panel* and *Options*.

  A button is grey when it does not apply; its tooltip says why. The icons
  follow Inventor's light or dark theme.
- A panel **TeamCraft**, docked on the right the first time you start
  Inventor; *Panel* shows or hides it. From top to bottom:
  - the connection (*Connected* with your name, or what is wrong);
  - a card for the active document: file name, item and name, its state (for
    example *Yours*, *Not checked out*, *Locked by …*, *Released*,
    *Outdated*), why, and the next step as the large button;
  - every open document, its referenced parts included. *Needs attention*
    shows only those you have to do something about: changed without a
    check-out, not saved, outdated, to be loaded again, in conflict or not in
    TeamCraft yet. A right-click on a document offers its actions;
  - below, buttons for several files at once (*Get … outdated*, *Reload …*,
    *Check in all my files*) when there is something to do for them. *Check out …
    selected* appears when you have selected several documents in the list:
    nothing is locked that you did not pick.

The longer texts about a file come from the desktop app, so they follow its
language.

## Warnings when you change a file

When you change a file that you cannot check in, a dialog **TeamCraft** says
so, **once** per file. Files that one action changed come in one dialog, each
with the reason: not checked out, checked out by someone else, released, or
your check-out was released meanwhile. Files that only Inventor updated
while opening them are listed apart.

- *Check out …* asks the TeamCraft window to check out the ticked files.
  Nothing is checked out without your click there.
- *Continue* lets you go on.
- *Don't show again for these files while Inventor is open* mutes it.

The dialog ignores *Enter* and *Space* for the first moment, so a key you are
still typing does not answer it.

Files outside your TeamCraft working folder and new files that are not in
TeamCraft yet get no warning.

Files you have not checked out are **read-only** in the working folder, and
Inventor itself watches that: before the first change it may ask *Component …
is read-only or in use. Continue with edit?* (the TeamCraft warning follows
on *Yes*).

## Saving

*Save* and *Save All* write only the files that are yours to save. The others
are **left out**: their changes stay in the open window. When the save is over,
**one** message names them. *Check out and save* there asks TeamCraft; once you
have confirmed, they are saved right away. A file that cannot be checked out
now can be kept with *Save Copy As*. Parts from the project's libraries and the
Content Center are not saved along: they are not yours to save.

Leaving a file out can end Inventor's whole save, so some of your own files may
still be unsaved. After *Save All*, or *Save* of an assembly, the message then
offers them with *Save N files* and *Not now*. The add-in saves nothing by
itself: you may have left files out on purpose. A file whose save was stopped
is not ticked, nor is one you have not checked out. *Save As* and closing a
file offer nothing.

Files you did not change do not stop a *Save All*. One exception: Inventor
rewrites a file from an older major release when it saves it, even a read-only
one. With the protection below on, the add-in prevents that for files that are
not yours, also while TeamCraft is not running, and says that the older files
were left as they are.

You can turn this protection off with *Options* → *Leave out files that are
not checked out when saving*. Then every file is saved, and a message says
afterwards which ones you cannot check in.

One case is never saved, also with the protection off: TeamCraft fetched a
**newer version** of a file while Inventor still shows the old one. Saving it
would undo what others checked in. Load it again first.

When TeamCraft is not running, the add-in cannot know every state; it then
says after the save which files may not be checked out by you.

## The buttons

| Button | What happens |
|--------|--------------|
| *Check out* | The TeamCraft window comes to the front and asks you to confirm. |
| *Save and check in* | Inventor saves the document and the changed files it uses, then TeamCraft's usual check-in dialog opens for that revision. |
| *Get latest* | TeamCraft's *Get* dialog of the revision opens. Afterwards the add-in offers to load the file again. |
| *Show in TeamCraft* | Opens the revision in the TeamCraft window. |
| *New item* | For a file in the working folder that is not in TeamCraft yet: saves it and opens *New item* in TeamCraft. |
| *Check out several* | A list of the open files that can be checked out, none of them ticked. Tick those you are going to change; then TeamCraft asks you once to confirm. |
| *Check in all my files* | Everything you have checked out, also files that are not open in Inventor: Inventor saves the open ones, then *Check in all* opens in TeamCraft and lists your check-outs before anything is checked in. Check-outs without changes are released. |
| *Get outdated* | TeamCraft lists the outdated open files and gets them after you confirm. Files you changed are left alone. |

*Save and check in* and *Check in all my files* check **nothing** in when something
would be missing: a changed file of yours cannot be saved (for example because
it has to be loaded again), or a part that a checked-out file uses was never
saved. The add-in names the file; save or reload it and try again.

The last three and *New item* need a desktop app that offers them; with an
older one they are grey.

**Loading again.** When TeamCraft got newer versions of open files, a dialog
lists them. *Reload* loads them from disk: it closes the windows that use these
files and opens them again. Files with unsaved changes are
marked, and the button then reads *Discard changes and reload*. *Not now*
keeps what Inventor shows – such a file cannot be saved until you have loaded
it again, also after you closed its window while Inventor still holds it. While
a part that was never saved uses one of these files, nothing is closed; the
add-in asks you to save that part first.

After each action the panel shows the new state within a few seconds. What
others do – a check-out, a check-in, a new version of a file you have open –
shows within about two seconds too; with a server older than the app, within
a minute.

When someone moves an open file to another folder in TeamCraft (*Move to…*),
the panel says so. Close the file in Inventor, then *Get latest* moves your
copy there, with any changes you made to it. A checked-out file cannot be
moved in TeamCraft; move your own checked-out files in the working folder
instead (close them in Inventor first; see *TeamCraft Desktop*). The check-in
then moves them on the server too. Open the assemblies and drawings that use
such a file once and save them, so they find it at its new place.

Without a sign-in in the desktop app, TeamCraft only says *sign in first,
then try again*.

**Inventor asks something while it opens** (for example *Would you like to
update the assembly now?*). Opening from the desktop app brings Inventor to
the front; answer the question there – TeamCraft never answers or hides it.
Until Inventor is done, the desktop app says that Inventor is opening the file
and may be waiting for an answer, and *Opened* only afterwards. Opening
another assembly meanwhile says the same and brings Inventor to the front.

## Model, placing and search

**Check assembly.** With an assembly active, choose *Check assembly*.
*Problems* lists, worst first, each file that needs attention and what to do.
*Parts list* shows the structure with the quantity per assembly and in total;
suppressed and reference components do not count, phantom assemblies pass
their parts up. A file used in more than one model state has one line per
state, named after it. *Copy parts list* puts it on the clipboard as a table.
Double-click a line to open the file. The check changes nothing; without
TeamCraft running, states show as unknown.

**Show states in the model** colors the parts of the active assembly: blue –
checked out by you; orange – checked out by somebody else; pink – outdated;
yellow – not in TeamCraft. Free, current parts keep their look, as do library
and Content Center parts outside TeamCraft. The legend shows how many parts
each color has; untick an entry to hide that color. Click the button again or
close the legend to switch the colors off. The colors are display only and are
not saved with the file. If a color is out of date after replacing components,
switch the colors off and on again. The legend opens at the top left of the
drawing area; move it where you like – it opens there again until Inventor is
closed.

**Update properties** compares Part Number, Revision Number, Description,
Title and Project of the active document, or all open documents, with
TeamCraft. Tick what to write; a description, title or project that already
has a text is not ticked for you. Only files you have checked out and that are
up to date can be changed. Library parts, iParts, iAssemblies and files with
several model states are left alone. Nothing is saved: save the files to keep
the values. *Undo* takes one step per file.

**Place in Inventor.** While an assembly is active in Inventor, parts and
assemblies in TeamCraft show *Place in Inventor*. TeamCraft gets the files
that are missing or outdated, then Inventor lets you click the spot. The
assembly has to be checked out by you (or be new in your working folder), and
no command or dialog may be open. Where Inventor's Place command is not
available, the add-in asks and places the file at the origin; one Undo removes
it.

**Search in the panel.** With ten or more files open, the panel has a search
box (Ctrl+F while the panel has the focus). It finds file names, TeamCraft
numbers, names and who has a file checked out. *Mine* lists what you have
checked out. Double-click or Enter selects the file's components in the active
assembly; if it is not used there, it shows the file in TeamCraft. The context
menu also has *Open* and *Open drawing* (an .idw or .dwg of the same name in
the same folder).

## Opening an assembly from TeamCraft

When you open an assembly from the desktop app (*Check out and open*, *Open in
CAD*), the add-in opens it in the **design view** the file was saved with, or
in the one you chose with *Open in…* there – see
[Check out and open](desktop.md#check-out-and-open). By itself Inventor opens
the design view *[Primary]*, which is locked: what you show or hide in it is
not saved. The add-in opens a chosen **model state** the same way; the desktop
app offers the model states of an assembly that has several.

For that Inventor has to be running, with the panel saying *Connected*,
and work with the project file of your working folder. If Inventor cannot open
the assembly as chosen – the name was changed or deleted on this computer, for
example –, the add-in opens it without the choice, and the panel and TeamCraft
say so.

## When TeamCraft is not running

The panel says *TeamCraft is not running* and offers **Start TeamCraft**
(the desktop app that was started last on this computer). Until it runs, the
states are unknown; a change to a read-only file still warns and also offers
*Start TeamCraft*. The add-in
retries the connection by itself and never stops Inventor from working.

The same happens with a desktop app that is too old to know the add-in.

When starting TeamCraft would not help, the panel's card says why and offers
no *Start TeamCraft*: the add-in and the desktop app speak different protocol
versions (it says which one to update), Inventor runs as administrator and
TeamCraft does not, or your organization turned the add-ins off.

When your organization **turned the add-ins off** (the desktop policy
`CadAddins`, [Deploying the desktop app](../admin/desktop-deployment.md)),
the panel says *Not connected to TeamCraft* and *Your organization turned off
the TeamCraft add-ins …*: the desktop app runs, but does not talk to CAD
programs. Check files out and in in the TeamCraft window; a read-only file
still warns before you change it.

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
   [the blocked add-in](#inventor-blocks-the-add-in-the-first-time) below – TeamCraft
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
   on the right. If no tab appears, see the next section.

Start both **normally, not as administrator**. If one of them runs with
administrator rights and the other does not, they cannot reach each other and
the panel does not connect.

### Inventor blocks the add-in the first time

The add-in is not signed yet, so **Inventor 2027 blocks it** after the first
installation: there is no TeamCraft tab and no panel. Unblock it once:

1. In Inventor, open *Tools* → *Add-Ins* (the *Add-In Manager*).
2. Select **TeamCraft**. It shows *Publisher: Unknown* and *No signature was
   present in the file*. Check that its location is
   `%APPDATA%\Autodesk\ApplicationPlugins\TeamCraft\`.
3. Untick **Block**, tick **Loaded/Unloaded** and **Load Automatically**.
4. Click *OK*.

The tab and the panel appear at once, and Inventor remembers the choice. Do
this only for an add-in you built yourself or got from someone you trust. If
your computer does not let you untick *Block*, ask your IT.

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
with Inventor closed, and
[unblocks it](#inventor-blocks-the-add-in-the-first-time) in Inventor 2027. Take it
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
- an installer for all users of a computer (IT can copy the add-in by hand,
  see [Deploying the desktop app](../admin/desktop-deployment.md#the-inventor-add-in-for-all-users-of-a-computer));
- *Check out* of parts of an assembly that are not open in Inventor – use the
  desktop app;
- another design view in an assembly that is open already – switch it in
  Inventor;
- a hint while you work in the locked design view *[Primary]*, and a warning
  at the check-in when a model state of the assembly is older than its parts.
