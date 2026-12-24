# CAD archive and trash requests

Old parts, abandoned variants and test models clutter a project group: they
show up in lists and in the search, and a *Get* of the whole group copies
them to every computer. The **CAD archive** takes such items out of the daily
work without deleting anything.

## What the archive does to an item

An item goes to the archive as a whole, with all its revisions. It keeps its
revisions, files, BOM, history and audit log, but:

- the item list, the search, the suggestions of the search field and of
  *Add line…*, the file browser (vault explorer, *Files* view), the top level
  of the *Structure* view and the size of a group *Get* leave it out. A part
  that only archived assemblies use is then at the top level itself;
- a *Get* of a whole project group no longer copies its files (desktop app);
- its file names are free: a new item can have a file of the same name in the
  same folder, and an assembly that names the file finds that new item (in its
  references, *BOM from CAD references*, its 3D preview and *Get*). As long as
  no other item has the file, it counts as not in TeamCraft. The archived item
  is still found where the BOM of the assembly has a line with it, and by an
  assembly that is archived itself;
- nothing of it can be changed: no check-out, no new revision, no new BOM
  line that uses it, no new change order, no move to another group or folder
  (the server answers 409 and says who can restore it);
- nobody is asked to check it: when a part it uses is released or becomes
  obsolete, the check is not in the worklist and sends no notification. After
  a *Restore* it is in the worklist. The impact analysis of a change order
  leaves archived items out.

The item page still opens (from a link, the audit log or an assembly that
uses it) and shows a grey *archived* notice with who archived it, when and
why. To find archived items on purpose, choose *Only archived items* (or
*Also archived items*) in the *Archive* filter of the web item list
(`GET /api/v1/items?archived=only|include`); they carry an *archived* badge.
**Archive** above the item list opens `/archive`: the trash requests and a
link to all archived items.

### Archived items in the file browser

The file browser – the folders of the vault (`/vault`) and the *Files* view of
the desktop app – leaves archived items out for everybody. The **managers of a
project group** (in the groups they manage) and **administrators** (also for
items without a group) can show them, for example to look at an old part next
to its successor or to restore it:

- web: **Show archived items** next to *Filter*. The choice is part of the page
  address: it goes along from folder to folder, and the next visit starts
  without archived items again;
- desktop: the box **Show archived items** next to the order of the *Files*
  view. It is off after every start of the app and after a new sign-in.

Archived items are then listed greyed out with the *archived* badge, and the
numbers of the folders and groups count them too. They stay read-only: no
check-out, no *Move to…*. Opened, the item shows its archive notice with the
button that restores it. A filter across all groups and the *Favorites* folder
(web) show a manager the archived items of their own groups only.

Everybody else has no such switch, and the server ignores it if a program asks
anyway. This keeps the daily file browser tidy; it is no secret: whoever may
read an item still finds it with the *Archive* filter of the item list.

## Send to trash

The red **trash** button (the bin icon) is in the toolbar of an item: in the
desktop app in the *Lifecycle* group after *Revise*, in the web UI in the
*More* menu of the revision page. Its tooltip says what it does for you:

| You are | *Send to trash* | Shown as |
|---|---|---|
| A manager of the item's project group, or an administrator | moves the item to the archive **at once** | *Send to trash – moves … to the archive at once* |
| Another CAD editor who is a member of the group | sends a **trash request**: a manager decides | *Send to trash – a manager of the group decides* |
| A viewer, or not a member of the group | not possible: the desktop button is greyed out, the web menu leaves it out | *Send to trash – only CAD editors of … can send its items to the trash* |

You can give a reason (optional, at most 2000 characters). It is shown to
the managers and stays on the item when it is archived.

Items without a project group are archived by administrators; other editors
send a request that the administrators decide.

## Trash requests in the worklist

A trash request does not change the item yet. It waits in the worklist of
the group's managers (without an active manager: of the administrators), and
they get a notification.

- **Trash requests to decide** (managers, administrators): each request is a
  red row with the item, **who pressed the trash button**, when and why. A
  warning triangle shows when items that are not archived still use it.
  Two icon buttons decide – hover them for their meaning:
  - the archive box (red): **Archive** – the item goes to the archive. It is
    greyed out while the item is checked out; its tooltip says by whom;
  - the arrow back: **Keep** – the item stays.

  Both open a short dialog with an optional note to the requester (and, for
  a used item, the confirmation).

  The requester is notified of either decision. A requester who has since
  been deactivated is shown with *(deactivated)*; the request can still be
  decided.
- **My trash requests**: your own open requests. **Withdraw** (arrow back)
  takes one back.

There is one open request per item: a second *Send to trash* says who sent
the first one. After a decision (or a withdrawal) a new request is possible.
A manager who presses the trash button on an item with an open request
archives it and so approves the request.

The web UI shows the same requests on `/archive` and on the revision page of
the item, with *Archive*, *Keep* and *Withdraw*.

## What stops an item from going to the archive

- **A checked-out revision.** It has to be checked in (or the check-out
  cancelled) first. A request is possible, but *Archive* waits.
- **An open change order** (draft, in review or rejected) that contains one
  of its revisions. Remove it from the change or finish the change first. A
  change order you cannot see is mentioned without its number.
- **Items that still use it.** When the latest revision of an item that is
  not archived uses it (a BOM line or an item reference), archiving needs a
  confirmation (*Archive although it is still used*); the answer names the
  items you may see and counts the others. The assemblies keep their BOM
  lines: a *Get* of such an assembly's structure still copies the archived
  part, so the assembly opens in CAD.

Released items can be archived; their released revisions stay released.

## Restore

A manager of the group (or an administrator) restores an item: **Restore
from the archive** on its page (web) or in its notice (desktop). It is listed,
found and copied by *Get* again, and can be changed as before. The audit log
keeps who archived it and when. If a new item took one of its file names
meanwhile, both items have a file of that name. CAD programs find referenced
files by name, so archive the item you do not need.

## Local copies of archived items (desktop app)

Archiving does not touch anyone's computer. The worklist section **Archived,
still on this computer** lists the archived items whose files are still in
your working folder (it asks the server about the items you have files of,
at most 5000):

- each row says how many files are there and whether you **changed** any of
  them since you got them;
- the trash icon **Delete locally** removes the unchanged files and forgets
  them in the working folder; **Delete all locally** does it for every
  listed item;
- **changed files are never deleted**: they stay where they are unless you
  tick *Also move my changed files to .teamcraft/recovered*, which moves
  them to `.teamcraft/recovered/<date>/` (a file whose original version is
  unknown counts as changed);
- the folder icon opens the item's folder in the file manager;
- items that an assembly that is not archived still uses are listed, but not
  suggested for deletion (the assembly's structure *Get* needs them);
- before it deletes anything the app asks the server again: an item that was
  restored meanwhile is left alone.

**The app asks by itself.** Old copies are how somebody goes on working with a
part that is out of use, so while such files are left the desktop app asks
everybody who has them – viewers, editors, managers and administrators – to
delete them: shortly after the start, when another item is archived whose
files you have (noticed within about ten minutes), and every 4 hours. The
question says how many files of which items are here and how many of them you
changed:

- **Delete all** does what *Delete all locally* does: it deletes unchanged
  files only; changed files stay, or move to `.teamcraft/recovered/<date>/`
  when you tick the box;
- **Review…** shows the items in the worklist;
- **Later** (or `Esc`) closes the question until the next occasion.

Items that an assembly which is not archived still uses are not part of it. The
question never opens over another dialog, while a task works on the working
folder or while you are typing: it waits for a better moment. It also comes
when the working folder is not watched in the background. It cannot be
switched off yet, neither in the settings nor by a
[managed policy](../admin/desktop-deployment.md).

The rail badge of the worklist counts the requests you decide and the
archived items suggested for deletion.

## Mixed versions

- An older desktop app on a server with the archive: archived items are left
  out of its lists and of *Get* of a group (the server leaves them out by
  default); a check-out of an archived item is refused with the reason. It has
  no trash button and no archive sections.
- A new desktop app on an older server: no trash button and no archive
  sections; nothing else changes. On a server that has the archive but not yet
  the switch of the file browser, the box *Show archived items* does not
  appear.

## Who may do what

See [Read permissions and restricted groups](../admin/permissions.md#cad-archive).
Every step is in the audit log: `item.archive_request`, `item.archive`,
`item.archive_keep`, `item.archive_withdraw`, `item.restore`.
