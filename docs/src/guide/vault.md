# Vault, check-out and check-in

TeamCraft works like an engineering vault: files are never edited in place.
You **check out** a revision (take the exclusive lock), change attributes,
files and the BOM, and **check in** – the new file versions are stored and
the lock is released in **one transaction**. If anything fails, nothing
changes.

## The vault explorer

*Vault* in the top bar opens the vault in one of two views, switched by
*Folders* and *List* above the title (#513): **Folders** is the three-pane
explorer below, **List** the item list with search and filters (type,
project group, state, result values) – the stat counts of the dashboard open
it filtered. The top-bar search lands in the list as well.

The folder view:

| Pane    | Shows                                                                                                            |
|---------|------------------------------------------------------------------------------------------------------------------|
| Folders | **My check-outs**, **★ Favorites**, **All check-outs**, every project group (items, locks), items without group |
| Items   | picture of the main model (#420), number, revision, name, state and **who holds the lock** – filterable           |
| Detail  | files with version, size, format and a 3D button; *Check out*, *Check in*, *Cancel check-out*                    |

Items in the [CAD archive](archive.md) are left out. The managers of a group
and administrators list them with **Show archived items** next to *Filter* –
greyed out, read-only, until the next visit – see
[Archived items in the file browser](archive.md#archived-items-in-the-file-browser).

Every action returns to the explorer, so a typical session is: pick the
folder, select the item, *Check out*, download the files, work in your CAD
program, drop the changed files into *Check in*, done.

> **Browser downloads are for single files and for viewing.** A browser
> saves files one by one into *Downloads* – without the folder structure an
> assembly needs, without knowing which version a file is and without
> read-only protection. For CAD work (assemblies, drawings, anything you
> will change and check in) use the **desktop working folder**: one folder
> per project group with the original folder structure, *Get* for whole
> assemblies, read-only files until you check out – see
> [How files appear on your computer](desktop.md#how-files-appear-on-your-computer).
> *Check out* in the browser therefore only takes the lock – no files are
> copied; the revision page says so and links *Get TeamCraft Desktop*
> (`TEAMCRAFT_DESKTOP_DOWNLOAD_URL`, see
> [Configuration](../admin/configuration.md)), whose *Check out and open*
> takes the lock, copies the files and opens them in the CAD program (#411).

## Adding files to an existing item

The *Files* card of a revision always says how to add files:

* **Free revision in work:** *To add or replace files, check out this
  revision* with a **Check out and add files** button – it checks out and
  returns to the card with the upload form.
* **Checked out by you:** the upload form; files can also be **dropped onto
  the card** (large files use the resumable chunked upload).
* **Checked out by someone else:** who and since when; files can be added
  after check-in (administrators can force-unlock).
* **In review, released or obsolete:** frozen. *Revise* (for editors) creates
  the next revision, which takes the files.
* Viewers and users outside the project group see no way in.

Simulations and parts show what typically belongs there (solver input,
results, reports; CAD model, drawing, STEP). The desktop app has *Add files…*
(see [How files appear on your computer](desktop.md#how-files-appear-on-your-computer)).

## Rules

* Only revisions **in work** can be checked out, and only by CAD editors of
  the item's project group.
* A new item and a new revision (*Revise*) are checked out to their author.
* **Check in** with files: files with the same name become the next version (Creo's iteration suffixes `bracket.prt.7`
  are folded into versions);
  identical content is recognised and not stored again.
  For an assembly, *Update the BOM from the CAD file* (ticked by default)
  also adds the parts it uses to the BOM in the same step – see
  [Structure](structure.md#at-check-in-update-the-bom-from-the-cad-file).
* Every file has a **folder** inside its project group (`chassis/brackets`;
  empty = the top of the group). It is the file's place in the desktop
  working folder, so assemblies find their parts. The folder import sets it
  from the scanned tree, uploads and check-ins may send it (`folder`,
  `folders` in the API), new versions keep it, and while the revision is
  checked out the desktop app's check-in moves a file you moved in your
  working folder (`PATCH /api/v1/files/{id}` with `folder`, inside your own
  check-out). Without a check-out, *Move to folder* on the revision page
  moves one file, and TeamCraft Desktop's **Move to…** one or many after a
  preview, with *Undo* ([Desktop app](desktop.md), `POST /api/v1/files/move`): the
  revision must be in work and checked out by nobody – you included – and no
  other file of that name may be in the new folder.
  Folders are relative: `..`, drive letters and names that are invalid on
  Windows are refused.
* An **item has a folder** as well, chosen when it is created: the *Folder*
  field of the *New item* form (*More → New item in this folder…* on a
  revision page fills it in with the folder of that revision's first file, or
  of the item when it has none), *New item here* on a
  folder of the desktop *Files* view, or `folder` in the API. The files
  uploaded with the item go there, so do later new files that are uploaded
  without a folder, and the file browser lists the item in that folder while
  it has no file. *Edit master data* changes it; the files keep their own
  folder (*Move to folder*). Empty = the top of the group, as for every item
  created before.
* **Cancel check-out** releases your lock at once – no dialog, nothing is
  uploaded. **Force unlock** (admins) releases someone else's lock after a
  confirmation, is recorded in the audit log and **notifies the owner**
  (notification kind *unlock*).
* The revision page and the dashboard show **how long** a lock has been
  held (*🔒 Max for 3 days*), so forgotten check-outs stand out.
* **Check in all** (dashboard, *Checked out by me*) checks in every revision
  you hold **without new files** – the locks are released, the revisions keep
  their current files. Each revision is checked in on its own (own
  transaction, own audit record), so one failure does not block the others;
  the message lists what failed and why. Upload changed files with the
  revision's own *Check in* first.

## Concurrency: nothing is overwritten silently

The lock keeps two people from changing a revision at the same time. When a
lock was broken (*Force unlock*) and someone else checked in meanwhile, the
original owner's files are out of date – checking them in would throw away
the newer version. TeamCraft therefore checks every upload against the
version it was **based on** (optimistic concurrency, as the clients of other
PDM systems do):

* The forms of the revision page send the versions the page showed; the
  desktop app sends the SHA-256 of the version each file was copied from;
  API clients send `bases` (see the [REST API](../reference/api.md)).
* If a file moved on since, the check-in or upload is **refused with 409**
  and a message such as *hub.step changed on the server since you got it:
  your change is based on v1, the server has v2 by Erika (…). Nothing was
  stored* – the whole check-in is rolled back, the lock stays yours. Get the
  current version, merge your changes and check in again.
* Identical content is never a conflict, and uploads without a base keep the
  plain last-writer-wins behaviour.

Per file, a workspace is in one of these states (desktop Workspace tab,
`…/file-status` in the API):

| State        | Meaning                                                                         |
|--------------|---------------------------------------------------------------------------------|
| *up to date* | the local file is the current version                                           |
| *modified*   | changed locally, the server still has the version it was based on – check it in |
| *outdated*   | unchanged locally, the server has a newer version – get the current files       |
| *conflict*   | changed locally **and** on the server since – a check-in would be refused       |
| *new*        | only local                                                                      |
| *missing*    | only on the server                                                              |

* Uploads show a progress bar; **Cancel upload** stops the transfer
  immediately and nothing changes on the server.

## Live pages: what others do shows at once

The pages of the web UI follow the server (#603). When someone else checks
out, checks in, releases or changes what a page shows, the page loads again
by itself within about a second and says *Updated from the server* for a
moment:

| Page | Follows |
|------|---------|
| Revision, BOM, mass, where-used, compare | the item and every item in its rows |
| Vault folder, project group | every item of the group – new ones too |
| Vault *My check-outs*, *All check-outs* | every check-out and check-in |
| A group's *Check-outs* | the items listed and every item of the group |
| *Items* (with its filters and search), the vault's search, *Favorites*, *Items without project group* | the items listed, and every changed item that now lands on the page you see – a new one, or one a release brought into *State: Released* |
| Change order, change request | the change order or request and its affected items |
| Change orders, Change requests, Project groups | every change of that kind |
| Dashboard | items, revisions, change orders, requests and groups in *Recent activity* – at most every 10 seconds |
| Notifications | a new or read notification |

The bell in the header follows every change, on every page.

A page never loads again under your hands: while a form holds text you
typed (a search or filter field does not count), a dialog, menu or the
assistant is open, you turned the 3D view or you selected text, it shows
*Changed on the server since this page was loaded* with **Reload** instead.
While a form is being sent or a file uploaded it waits – the page that
follows shows the change. A tab in the background loads when you come back
to it. Your own actions never count as
a change – the page after your click already shows them.

All tabs of a browser share one connection to the server. Over plain HTTP
(no HTTPS) browsers cannot share it; each visible page then asks every
10 seconds, so a change takes up to 10 seconds to show. Behind a proxy that
cuts long connections the same holds; see
[Docker installation](../admin/docker.md#live-updates-behind-a-reverse-proxy).

## Large files: chunked, resumable uploads

CAD assemblies and simulation results reach several gigabytes. Sending them
in one request means starting over after every network hiccup, so API
clients – and the desktop app and the web UI for files above 32 MiB – upload
them in **chunks**:

1. `POST /api/v1/uploads` announces the file (revision, name, size,
   optionally its SHA-256, the base version and its folder in the project
   group – the desktop app sends the folder of the working folder, so the
   file keeps its place there). The server refuses at once
   what it would refuse later: a file larger than `TEAMCRAFT_MAX_UPLOAD_MB`,
   a revision you have not checked out, or a base the server file has moved
   on from.
2. `PATCH /api/v1/uploads/{id}` appends one chunk (at most
   `TEAMCRAFT_UPLOAD_CHUNK_MB`) at the offset the server confirmed last. A
   chunk at any other offset is refused with **409** and the server's offset,
   so after a broken connection the client asks (`HEAD`/`GET`) and resumes
   there – bytes of an interrupted chunk that were never confirmed are cut
   off. Each chunk is on disk before its offset is confirmed.
3. `POST /api/v1/uploads/{id}/finish` – or the upload id in the `uploads`
   field of a multipart check-in – hashes the received file, checks size and
   SHA-256 (a mismatch resets the upload to offset 0), moves it into the
   content-addressed vault and stores the version through the same code as
   every other upload: check-out required, base-version guard, audit log,
   notifications, one transaction with the other files of the check-in.

The chunks are collected in `uploads/` below the vault directory (the same
file system as `objects/`, so the finished file is moved, not copied); only
one chunk per request is held in memory, which is why
`TEAMCRAFT_MAX_UPLOAD_MB` can be raised for large files without more memory.
Uploads are private to the user who started them. An unfinished upload
expires 24 hours after its last chunk; the server removes expired uploads and
their data at start-up and every hour. Each user may have at most 16
unfinished uploads at a time, so the space they reserve stays bounded (16 × `TEAMCRAFT_MAX_UPLOAD_MB` per user).
`DELETE /api/v1/uploads/{id}`
cancels one at once.

**In the browser** the upload and check-in forms of the revision page and
the vault explorer, and the *New item* form (its uploads have no revision yet
and can only join the creation of an item), do the same on their own: files above 32 MiB go first in
chunks (to `/uploads`, the same sessions, signed in with the browser
session), the progress bar counts all files, and the form then stores them
together with the small files and the comment in one step. A dropped chunk
is sent again after a short wait (up to six times); if the connection stays
away, or the page was closed or reloaded, choose the same files again and
submit – the upload continues where the server stopped, the browser
remembers the unfinished uploads per revision and file. **Cancel upload**
removes them on the server. The *New item* form still sends its files in one
request, within `TEAMCRAFT_MAX_UPLOAD_MB`; attach large files to the new
revision afterwards.

## Favorites, saved searches, Save As

* The **star** next to the title of a revision page keeps the item in **Vault → Favorites**.
  Favorites are personal.
* **Saved searches:** filter the item list, then *Save this search* – all
  its filters are kept (also *Archive* and the simulation results), and the
  named search appears above the list for one-click reuse.
* **More → Save as…** on a revision page creates a new item from it: the attributes
  and, optionally, the current files and the BOM. The new item starts with
  revision A, checked out to you; the source does not change.
  * **Folders:** in the project group of the source, the copied files go into a
    sub-folder named after the new item number (`chassis/bracket.prt` becomes
    `chassis/PRT-000043/bracket.prt`), and so does the new item. Both items
    would otherwise claim one place in the desktop working folder. The file
    names stay, so the references inside the copied CAD files keep their names.
    A copied assembly is one folder further from parts that were next to the
    source; its CAD program may ask where they are. In another group, and
    without the files, the folders stay as they are.
  * **Mass settings:** the density override is copied; with the files also the
    length unit and the units shown per file and the chosen geometry file.
    **Measured** mass, centre of gravity and inertia (with their note) are not
    copied: they were measured on a part of the source item. Enter them again
    once the new part has been measured. *Revise* keeps them, because it is the
    same item.

## Desktop working folder

The desktop app keeps a local working folder: **one folder per project
group that mirrors the folder structure of the files**, one copy of each
file (`TeamCraft/ROVER/chassis/brackets/bracket.prt`); the revision is
metadata, not a folder level.

A folder usually exists because files are in it. To prepare a folder before
anything is in it – a sub-folder for a team member's sub-assembly – create
it in your working folder and use *Create in TeamCraft* (the folder with a
plus in its row) under *New on this computer* in the desktop worklist (or
`POST /api/v1/projects/{code}/folders`).
Everyone in the group then sees it in the vault explorer and in the desktop
*Files*, also while it is empty.

* *Get* copies an item with its BOM (revision rule *latest* or *released*)
  and the parts its CAD files reference; only missing and outdated files
  are downloaded, checked by SHA-256, with progress and cancel.
* *Add files…* (Files section, *More ▾*) copies picked files into the working
  folder of a revision (checking it out first) and lists them as new files
  in *Check in…*.
* Files you have not checked out are **read-only**; *Check out* makes them
  writable, *Check in* uploads the changed ones and makes them read-only
  again.
* The workspace tab shows which files you changed, which are outdated or in
  conflict, name clashes (two items with the same folder and file name –
  never overwritten; an unchanged copy of a file that is no longer at that
  place on the server is replaced by a Get) and who holds the lock; *Check in* uploads exactly the
  changed files – based on the versions they were copied from. Opening an
  outdated file or one somebody else has checked out asks first.
* *Check in all* in the worklist checks in every check-out without local
  changes and lists the ones that still have changes.
* Items in the [CAD archive](archive.md) are not copied by a *Get* of a
  whole group; the worklist section *Archived, still on this computer*
  offers to delete their unchanged local files, and the app
  [asks for it](archive.md#local-copies-of-archived-items-desktop-app) while
  some are left.

See [How files appear on your computer](desktop.md#how-files-appear-on-your-computer).
