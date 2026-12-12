# Inventor add-in

The TeamCraft add-in for Autodesk Inventor shows the TeamCraft state of the
files you have open **inside Inventor**: item, revision, lifecycle state, who
has them checked out, and whether they are up to date. You can *check out*,
*save and check in*, *get latest* and *show in TeamCraft* without leaving
Inventor. The add-in warns you **before** you change or save a file that you
cannot check in.

It is a first version, for **Windows** and **Inventor 2025 and later**. For
now you install it by hand from the source (see [Install](#install)); the
desktop app does not install it yet. The design behind it, and the plans for
other CAD programs, are in the research page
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
of an assembly when it opens counts as a change too, so the warning for an
assembly you have not checked out can come right after opening it.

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
Without a sign-in in the desktop app, TeamCraft only says *sign in first,
then try again*.

## When TeamCraft is not running

The panel says *TeamCraft is not running.* and offers **Start TeamCraft**
(the desktop app that was started last on this computer). Until it runs, the
states are unknown; a change to a read-only file warns *… is read-only …
TeamCraft is not running* and also offers *Start TeamCraft*. The add-in
retries the connection by itself and never stops Inventor from working.

The same happens with a desktop app that is too old to know the add-in. When
the add-in and the desktop app speak different protocol versions, the panel
says which one to update.

## Install

Needs the .NET 8 SDK (`winget install --id Microsoft.DotNet.SDK.8 -e`) and
Inventor 2025 or later; close Inventor first. In a copy of the TeamCraft
source:

```powershell
powershell -ExecutionPolicy Bypass -File plugins\cad-addins\inventor\install.ps1
```

It builds the add-in against the Inventor installed on this computer and
copies it to `%APPDATA%\Autodesk\ApplicationPlugins\TeamCraft\` – for your
Windows user, for every Inventor version from 2025. Inventor loads it with
the first document; the *Add-In Manager* (*Tools → Add-Ins*) lists it as
**TeamCraft**, where you can unload it.

**Inventor 2027 blocks it at first**, because the add-in is not signed yet
(*Publisher: Unknown*, *No signature was present in the file*): no TeamCraft
tab appears. In the *Add-In Manager*, select **TeamCraft**, untick
**Block**, tick **Loaded/Unloaded** and **Load Automatically**, and click
*OK* – the tab and the panel appear at once, and Inventor remembers it.

To remove it:

```powershell
powershell -ExecutionPolicy Bypass -File plugins\cad-addins\inventor\install.ps1 -Uninstall
```

The add-in writes a log to `%LOCALAPPDATA%\TeamCraft\cad-addin.log` (at most
1 MiB, then it starts a new one). Attach it when you report a problem.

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

Details for administrators and reviewers:
[threat model](../dev/threat-model.md#cad-add-ins), protocol:
`plugins/cad-addins/protocol/README.md` in the source.

## Not yet

- installing and updating from the desktop app (*Settings → CAD add-ins*)
  and an organization policy for it;
- an add-in for Siemens NX, SOLIDWORKS or Solid Edge;
- machine-wide installation for all users of a computer;
- *Check out* of a whole assembly from Inventor – use the desktop app.
