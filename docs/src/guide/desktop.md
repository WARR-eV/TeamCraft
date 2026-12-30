# Desktop app

TeamCraft Desktop (`desktop/`, Tauri 2) is a rich client for Linux, macOS and
Windows: a navigator tree of the project groups, object tabs (overview,
files, structure, references, where used, changes, history – in the web UI's order – then graph, 3D viewer and workspace), a worklist with
check-outs and reviews, and a **local working folder**:

* **Home** is the pinned first tab (#513): it cannot be closed or moved, and
  a click on it (or closing the last tab) brings it back. It shows what the
  navigator beside it cannot – the worklist as one line of counts (*1
  check-out · 2 reviews waiting · 1 dependent to check*) that opens the
  Worklist, the product counts, **Recently opened** (the revisions, changes
  and requests you opened on this computer, per server) and the server's
  **Recent activity** (`GET /api/v1/activity`, the same entries as on the web
  dashboard). After *Getting started* was closed with *Don't show again*, a
  **Getting started** card above the counts ticks its steps as you work
  ([The card on Home](#getting-started)). The rail entry for the files of the
  active group is **Files** (`Ctrl/Cmd+1`, *View → Files*);
* the **Worklist** navigator lists the sections with something in them
  first; an empty section is one line (*My open changes 0 ⓘ*) whose
  explanation – and its action, such as *Get…* – opens on a click (#513);
* the **status bar** names the connection in a word before the address:
  *Connected*, *Unencrypted* (plain `http://` to another computer) or
  *Offline* (the last poll did not reach the server). The bell shows a dot
  for unread notifications (the number is in its tooltip) and stays pressed
  while the notifications are in the navigator; the number on the
  *Worklist* rail button counts work to do, its tooltip says what (#513).
  While a Get, check-in, *Discard changes* or other work on the working
  folder waits or runs, the status bar shows it and the **Tasks** list above
  it shows every task in order – see [Tasks](#tasks);
* *New* (`Ctrl/Cmd+N`) creates an item together with its files: choose the
  CAD files first, name and type follow from the first one. Files in the
  working folder bring their place (#359): a part saved in the CAD program as
  `<working folder>/GRAKSLER/Design/Struktur/Bracket.ipt` becomes an item of
  the group `GRAKSLER` in the folder `Design/Struktur`, every file keeps its
  own folder (a drawing in `Zeichnungen/`, a STEP export next to the model),
  and group and folder are shown, not typed – to put the item elsewhere, save
  its files there. Files picked from elsewhere are **copied** into the item's
  folder (the originals stay untouched; an existing file is never
  overwritten). Before anything is created the dialog refuses duplicates – a
  file that belongs to an item already (tracked, or added with *Add files…*),
  a file another item has at the same place in the group – and asks before a
  file name that exists in another folder of the group (CAD programs find
  parts by file name; *Create anyway* for the rare intended case, such as
  standard parts in two languages); the same content as a stored file is a
  warning. A summary says what will happen (*Creates a new item in GRAKSLER /
  Design/Struktur, uploads 2 files – it stays checked out to you*). The
  server checks the same group, folder and name again while it stores the
  files, so two people creating the same new file at the same moment cannot
  both succeed, and *Create* after a lost answer or a failed upload finds the
  item made the first time (an idempotency key from the main file) instead of
  creating a second one. The uploaded files are recorded in the working
  folder, so no other check-out and no worklist suggestion offers them again;
* *Check out* takes the lock, copies the files into the working folder and
  makes them writable. For an assembly it also downloads every part of its
  structure that is missing (latest version, read-only) – only the assembly is
  locked; parts you changed locally, or whose place is taken by another file,
  are never overwritten and are listed in the report (*Settings → Workspace*
  switches this off);
* *Check out parts…* on an assembly (revision toolbar: the drop-down of *Check out and open*, or group **Lock** while checked out; and
  the *Structure* tab) checks out several of its parts at once, to change
  them in the context of the assembly – see
  [Check out parts of an assembly](#check-out-parts-of-an-assembly);
* *Files / All items / Structure* in the navigator head: *Files* shows the
  folders and files of the project group as in its working folder (see
  below); *Structure* shows, per project
  group, the assemblies and the parts no BOM uses; an assembly expands into its
  parts one level at a time with quantity, state, lock owner and ⧉ N for a part
  used in several assemblies;
* *Get…* on a revision copies the item **with everything it consists of** –
  its BOM resolved with a revision rule and the parts its CAD files
  reference – so the assembly opens in the CAD program (see below);
* the download icon next to *Projects* in the navigator (*Tools → Get Project Groups…*) copies the files of every item
  of
  chosen project groups into the working folder – for new team members. It
  takes the **latest revision, also in work**, unless *Latest released
  revision* is chosen (#355): most items of a team that releases only before
  manufacturing are in work, and *released* would leave the working folder
  almost empty and the assemblies without their parts. Before it starts, a
  line under the revision choice says what the ticked groups hold (#422):
  *Up to 2.3 GiB: 3 410 files of 1 240 items* – for the released rule with
  the items that have no release and are skipped; files already up to date on
  this computer are skipped, so the Get copies at most that much. The Get is
  a task of the [Tasks](#tasks) list: the dialog shows its progress and
  *Stop*, and *Close* hides it at any time – the Get goes on in the list and
  the result comes as a message;
* the folder icon next to it (*Tools → Import CAD Folder…*) brings an existing CAD folder in:
  scan first (nothing is uploaded), then one item per part or assembly with
  its drawings and exports (an assembly and a part of the same name are two
  items); every file keeps its folder, so the working
  folder later looks like the original tree. An interrupted import continues
  where it stopped – an item whose files did not arrive is completed, none is
  created twice; the app remembers per project group what it imported, so
  the same folder can also be imported into another group. BOM lines come
  from the references in the assembly files – for NX also from `.prt` files (such an assembly is imported as a part
  item, NX does not tell parts and
  assemblies apart by the file type). Their quantity is how often the
  assembly places the part where the file tells it (SOLIDWORKS 2015+, NX,
  Inventor and STEP assemblies with external part files; instances excluded
  from the BOM and suppressed Inventor occurrences do not count, a part that
  is only placed that way gets no BOM line but stays referenced); for other
  formats (Solid Edge, …) it is 1
  with the note *check the quantity* – set the real quantities with *Import
  BOM…* from the CAD program's BOM export. *Help → How to
  Import a CAD Folder* is the step-by-step tutorial (Pack and Go, unique file
  names, check and release);
* *Import BOM…* (in the *Structure* tab and the *More* menu of a revision you
  have checked out, or *Tools → Import BOM as New Assembly…*) reads a BOM
  exported by the CAD program – CSV, Excel, ODS, a STEP assembly or a SolidCraft
  design (`.sc`, its components and part properties) – with the
  same column recognition as the web import: the preview shows the lines,
  how many items are new or existing and the notes (for example a quantity
  that is not a number); *Import* adds the lines in one step, creating the
  missing items. *Part numbers from the file* or *New numbers* (the group's
  numbering scheme), and whether items with the same number are reused, are
  chosen in the dialog;
* *Quantities from CAD…* (next to *Import BOM…*) compares the BOM with the
  instances counted in the revision's CAD files (SOLIDWORKS 2015+, NX,
  Inventor, SolidCraft, STEP assemblies with external part files): missing lines and lines whose
  quantity differs – such as the quantity 1 of an assembly imported before
  the counts existed – are ticked; *Apply* adds and corrects them in one step (the same plan as *Create BOM from CAD
  references…* in the web UI). A
  quantity the CAD file does not tell never replaces an existing one;
* *Add line…* (also in the *Structure* tab of a revision you have checked
  out) adds a single component: type part of its number, name or file name
  and choose one of the matching items – shown with the preview image from
  the CAD file, revision, state and project group (↑/↓ and Enter work too, Esc closes the list);
  enter quantity, find number (empty = next free one) and notes, *Add*. An
  exact item number works without choosing. Only items you may read are
  offered (restricted groups you are not in stay hidden). Under your
  check-out the quantity of every first-level line is an input – a change is
  saved when you leave it or press Enter (Esc restores it) – and *Remove*
  deletes a line after a confirmation; the tab reloads after each change.
  These use the same REST routes as the web UI (`GET /items/suggest`,
  `POST …/bom`, `PATCH`/`DELETE /bom-lines/{id}`); an older server without
  the suggest route is searched through `GET /items?q=`;
* below the BOM, the *Structure* tab of a revision with an Inventor assembly
  that has several **model states** shows *Components per model state*: a list
  chooses the state (the one saved as active first), and the table lists what
  the file places in it, with quantities and the model state of each component;
  what the state suppresses is left out. A sub-assembly opens in the model
  state it is placed in. It is read from the CAD file and changes nothing: the
  BOM above stays as it is. Components that are not in TeamCraft, or that you
  may not see, are only counted;
* the *Graph* tab draws a navigable reference and BOM graph around the
  revision: the focused item in the middle, its BOM children and references
  below (*ref*), the assemblies whose BOM uses it and the items that reference
  it above (*uses*). Every node is a
  card with the item's preview image, file name and number. Node colour is
  the lifecycle state (the legend names them),
  node size (and the ⚙ badge) the item's own BOM complexity; the small ×n in
  the top-left corner of a child is how many instances of it the assembly
  contains (summed over its BOM lines, ×1 included). Click a node to go to it: the tab
  becomes that item – a sub-assembly shows its own graph, anything else its
  overview – and *← Back*, always in the same place (left of the tab row),
  leads back the way you came, one step per click; clicking the assembly you
  came from is the same step back. A click on the item in the middle opens
  its own overview. `Ctrl`+click (`⌘`+click on macOS) opens a node in a tab
  of its own instead. The mouse wheel zooms on the cursor, dragging pans –
  also when the drag starts on a card, which then does not open – and a
  double-click on the background fits the graph again; while previews are
  still loading the view fits itself until you zoom or pan. Large
  assemblies (more than 8 neighbours on a side) are laid out in rows, and
  only the first 48 neighbours get a preview and their complexity (one
  request each), the rest keep a basic card. The graph is drawn by the app
  itself (SVG with an HTML layer for the cards, no external engine), in the
  colours of the chosen skin. While the assemblies that use the item are
  still loading, a line above the graph says so; when nothing is around the
  item, a note in the same place says that.
  Above the graph of an Inventor assembly are the lists *Model state* and
  *Design view*, as in the 3D viewer (what you choose holds for both). The
  model state decides which components are drawn and how many instances ×n
  counts; what it suppresses is left out. A component the design view hides
  stays and has a red, crossed-out eye, with a number when only some of its
  instances are hidden. The names above a card are the model state and the
  design view the component is placed in, unless they are *[Primary]*; long
  names are cut, the tooltip has them whole. A component placed in several
  states or views has one card for each. Clicking a sub-assembly opens it in
  the model state and design view it is placed in, and *← Back* returns to
  what you had chosen. A dashed line leads to a component that is not in the
  BOM. A note says how many components are not in TeamCraft or not visible to
  you. An older server names no components: the graph then shows the BOM;
* the *Workspace* tab shows per file where it is, whether it is up to date,
  modified, outdated, in conflict, new, missing or a name clash, whether it
  is read-only, and who holds the lock for how long; opening an outdated
  file or one somebody else has checked out asks first. A file that cannot be
  read, because another program holds it, is **In use**: the other files stay
  usable, *Get files* leaves that one alone, and the message names it – close
  it there and try again. A file that was **Deleted on the server** stays
  listed while its copy is on this computer: **Delete locally** removes an
  unchanged copy and moves a changed one to `.teamcraft/recovered`, **Add
  again** (with your check-out) uploads it to the revision once more;
* *Check in…* uploads the selected files as new versions and releases the
  lock – based on the versions they were copied from, so a version somebody
  else checked in meanwhile is never overwritten (see
  [Concurrency](vault.md#concurrency-nothing-is-overwritten-silently)) –
  and makes the files read-only again; files above 32 MiB are sent in
  resumable chunks – a dropped connection resumes where it stopped (see
  [Large files](vault.md#large-files-chunked-resumable-uploads)). The dialog
  stays open with the progress while the check-in runs, and **Cancel** stops
  it at any point until the last byte is sent: between two chunks of a large file (the chunks on the server are
  discarded – a cancelled upload starts over next time) or half-way through
  the request with the small files. Nothing is stored then, the revision
  stays checked out to you and your local files are untouched. Once every
  byte is sent the server finishes the check-in on its own; the dialog says
  so (*too late to cancel*). A file you save again while the check-in runs keeps
  that newer content as a local change: it is not part of the new version. A new
  file that is a part or assembly while the
  revision has a model already (a new `Bracket.iam` next to the checked-out
  `Bracket.ipt` – the same name stem makes it a candidate) is usually an
  item of its own (#359): instead of a tick box it has a choice, **New item**
  by default – created in its folder before the check-in, with its BOM from
  the CAD file, and checked in – or *Add to ITEM/REV*, which warns that a
  second model file of an item is usually wrong, or *Leave it on this
  computer* (#561). A file you **renamed or deleted** in the working folder is
  named in the dialog (also in *Check in all*), with a new file next to it
  that may be the renamed one: the server keeps its version, and changes
  under the new name are not checked in – give the file its old name back
  first. While a file is **In use**, the dialog names it and only **Park** is
  possible (it keeps the check-out), so a check-out never ends with changes
  nobody saw; *Check in all* leaves such a check-out checked out. A file
  **deleted on the server** is listed with an *Add again* box that is never
  ticked by itself, so a check-in does not bring deleted files back; *Check
  in all* names the changed ones. New parts and assemblies elsewhere in the working folder
  that the files you check in use are offered before the dialog opens (see
  [New parts in a checked-out assembly](#new-parts-in-a-checked-out-assembly));
* **Update the BOM from the CAD file** (#407) – a box in *Check in…*,
  **ticked by default** every time (the choice is not remembered) and shown
  when the revision has an assembly whose references are read: the server
  knows a structure file of it (`bom_structure` of `file-status` – an
  assembly, or an NX part, STEP file or SolidCraft design with counted
  instances), the item is an assembly, or a file is an assembly (Inventor
  `.iam`, SOLIDWORKS, Creo `.asm`) or a SolidCraft `.sc` / `.solidcraft`
  design. A plain part check-in (an NX or Creo part, its STEP export) shows
  no box. The
  server applies the plan of *Quantities from CAD…* to the version being
  checked in, in the same transaction: missing children are added, a
  quantity the CAD file counts (*CAD instances*) is corrected – an *assumed
  1* never replaces an existing quantity –, circular children are refused,
  and **no line is removed**: lines whose part the assembly no longer uses
  (glue, cable ties, bought parts) are kept and reported. The result says
  what changed, e.g. *BOM: 4 lines added, 1 quantity changed · not in
  TeamCraft: Lager.ipt · no longer in the CAD file: PRT-000012 (kept)*;
  nothing changed – no line. Unticking it keeps the BOM as it is for that
  one check-in; *Park* never changes the BOM;
* the worklist in the navigator follows what you do in the tabs: checking
  out, cancelling a check-out, checking in or acknowledging a dependent
  updates it at once, while it stays open on the left;
* **New on this computer** (worklist, #359) lists the parts and assemblies in
  the working folder that belong to no item yet – typically the ones just
  created in the CAD program – one suggestion per model file with its
  drawing and exports of the same name in the same folder (an assembly and a
  part of the same name are two), newest first, the
  count is part of the worklist count on the rail. A click opens *New*
  prefilled; *Create items…* creates one item for each ticked suggestion in
  its folder, after a summary that names what is refused and why (a refused
  file can still be created one by one with *New*, where a duplicate name can
  be confirmed); *×* ignores a file for good (`.teamcraft/ignored.json`,
  *Show ignored* brings it back; the entries of files that are gone –
  deleted, moved or part of an item meanwhile – are dropped after a scan that
  read the whole working folder). Left out: files that are tracked, added
  with *Add files…*, a companion of a tracked file (the STEP export next to
  a tracked model goes into that item's check-in), lock, backup and
  temporary files, `OldVersions` and hidden folders, files directly in the
  working folder and other files than CAD models (under *Other new files*).
  **Supplier downloads** (#564): a STEP, IGES, Parasolid, ACIS or JT file
  you downloaded and saved a native part from goes **with that part** – one
  item for both, the download kept as the supplier's original – also when the
  part is one folder up or down or the download has a time stamp in its name
  (`ISWB25-64_20261128191413491.step`). The app knows they belong together
  when the part names the download (a CAD program keeps the import source in
  the part) or by the same name without download additions; hover a
  suggestion to see why. When the part is an item already, the download is
  listed under *Belong to an item already* with **Add to item**: it is added
  to that item in its own folder – checked out for this and checked in again
  right after, unless you hold the check-out – after a confirmation that
  says which item and why. A part saved from a download that is an item
  already is offered the same way.
  **Empty folders**: a folder you make in the working folder and leave empty
  – say, a sub-folder for a team member's sub-assembly – is listed under
  *New empty folders* as long as TeamCraft does not know it, one line per
  folder with three icons at its right. **Create in TeamCraft** (a folder
  with a plus) makes it a folder of the group that everyone sees in *Files*
  and the web vault, also while it is empty; **Delete** (a bin) removes it
  from your working folder (only while it is still empty); *×* ignores it. A
  folder only counts as empty when it holds nothing but lock or system
  files and the CAD program's backup folder.
  A line above the list says the order that keeps a BOM complete: create
  items for new files before checking in the assembly that uses them;
  *Create items…* creates parts before assemblies.
  The folder is looked at when the worklist opens or is refreshed and when
  the app window gets the focus back (at most every 15 s), and **in the
  background**: every 15 s the app looks at the size, time and read-only flag
  of the files it got for you (no content is read, the server is not asked);
  when something changed and the saving is done, *Local changes* and *New on
  this computer* are scanned again, and every 10 minutes anyway. Files a CAD
  program saved although you had not checked them out – Inventor's *Save
  All* does that – are told at once in a notice with *Show in the worklist*.
  *Settings → Watch the working folder in the background* switches this off.
  One scan visits at
  most 50 000 entries and reports at most 2 000 files, so a huge folder never
  blocks the app. Nothing is uploaded from the worklist without the dialog or
  the confirmed summary. Viewers do not see the section;
* the worklist shows the server's part (check-outs, reviews, changes) as
  soon as the server answers; *Local changes* and *New on this computer* say
  *Comparing the working folder with the server …* and *Looking for new
  files …* until their scan is done, and a later scan keeps showing the last
  result until the new one is there (#555). A line under the heading says
  whether the folder is still being checked – *Checking the working folder –
  the lists below may still change …* – or when it was checked last
  (*Working folder checked 3 min ago*, #572). An item tab that is open follows
  a check-in or check-out made elsewhere – in the worklist, with *Check in
  all* or in another tab: it shows the new state as soon as it comes to the
  front, instead of *Checked out by you* from before (#579);
* **Local changes** (worklist, #416) lists every file of the working folder
  that is not the same as on the server, across all project groups and
  grouped by item: **modified**, **outdated** (somebody checked in a newer
  version), **conflict** (changed here and on the server), **new** (a file
  next to a tracked one, such as a STEP export), **moved on the server**
  (someone moved or renamed the file since you got it: your copy is still at
  its old place, which the row names – *Get latest* moves it, #593),
  **missing**, **in use** (another program holds the file so that it cannot
  be read) and **deleted on the server** (your copy is still here: *Delete
  locally*, or *Add again* with your check-out, as in the Workspace tab). A
  modified file is marked with a small violet wrench (hover it for what it
  means) – violet so it is never mistaken for the amber of a check-out; the
  other states keep their badge, and the state always shows, also beside a
  long file name. A file changed without a check-out shows up too, with a small warning
  triangle beside the wrench (hover it: *Changed although you have not checked
  it out*) – you do not have to open its item first. This happens
  when a CAD program saves a file you have not checked out: Inventor's *Save
  All*, for example, saves every file it considers changed, and it replaces
  read-only files instead of writing into them, so the read-only flag does
  not stop it. Each row has its actions,
  and the ticked rows take the ones above the list: **Check out** (keep my
  file) for a file changed without a check-out – your file stays as it is and
  the revision becomes yours to check in; **Get latest** for outdated, moved and
  missing files (a changed file is never overwritten); **Check in selected**
  for the changed files of your own check-outs (a comment, then the same flow
  as *Check in all*; a revision with a conflict stays checked out). A
  check-in releases the check-out, so it always takes **every** changed file
  of the revision along – the dialog names the ones you did not tick, and
  **Park** uploads them instead and keeps the check-out;
  **Merge…** opens the Workspace tab of a conflict; **Folder** opens the
  folder. A row has two lines – the file name and its state, then the
  versions and the buttons under the name – so the name always shows in the
  narrow navigator (#556). To work through a long list (#578): **Find in
  local changes** filters by file name, folder, item number or state (every
  word must match); the box in front of an item or revision ticks all its
  files (half filled when only some are ticked); **Tick…** ticks the files of
  one kind among the ones shown – *Changed without a check-out*, *Ready to
  check in*, *Outdated, moved or missing*, *Conflicts*, *All shown* or *None*. When
  files were saved without a check-out, **Tick all changed without a
  check-out** next to the summary ticks them in one click, so *Discard
  changes* puts all of them back at once (#576). After a check-in, park or
  *Discard changes* the files it took care of leave the list at once; the
  scan of the folder that follows confirms it (#578). *Discard changes*
  takes its rows out **at the click**, before the files are put back: the
  next row moves up, so ↶ in the same place discards the next file, however
  fast you click – the files are put back in the background
  ([Tasks](#tasks)); if that fails, the rows come back and a message says
  why. While the working folder holds outdated copies, **Get all 7
  outdated files** (with the actual count) stands at the top of the worklist: one
  click replaces every outdated copy with the current version from the
  server – the same *Get latest* as on each row, but only for the outdated
  files, not for other files of their revisions. It never touches a
  modified file, a conflict or a file changed without a check-out, and a
  file you changed in the meantime is kept, which is why it asks for no
  confirmation. The outdated files leave the list at the click; each
  revision is a *Get* in the [Tasks](#tasks) list. If a file cannot be
  replaced, it comes back, the message names it and the others are still
  done; the folder is checked again afterwards. The button is not shown
  when nothing is outdated. **When TeamCraft starts** it does the same once
  by itself, but not in the run in which you first sign in. Switch it off with
  *Settings → When TeamCraft starts, get the latest version of outdated
  files*. **Discard my changes** – the small ↶ beside the wrench
  (for a file changed without a check-out it has a frame and is a little
  larger, and *Check out* beside it is only a link: putting the server
  version back is the usual answer to a file saved by mistake), or
  *Discard changes* above the list for the ticked rows (#559) – puts back
  exactly the version you got from the server. It first looks in your CAD
  program's backup folder (Inventor's *OldVersions*): a copy there that
  matches the server version byte for byte is used, otherwise that version is
  downloaded – the version your copy came from, not a newer one. Nothing is
  lost: your current copies move to `.teamcraft/recovered/<date>` in the
  working folder, and the confirmation says so before anything happens. Close
  the files in your CAD program first, or it may save them again. A click on a revision (a button, also by keyboard) opens its Workspace tab. The count is part of
  the worklist count on the rail. Files that belong to no item yet stay in
  *New on this computer* (the link under the list jumps there). The list is
  made in two steps: the working folder is compared with what TeamCraft
  copied there (no network; unchanged files are not read again), then up to
  100 revisions per scan are compared with the server – the ones with local
  changes first, then your check-outs, then the others in turns. Besides,
  every file of the working folder is checked for a **newer version** on the
  server in one request per scan, so an outdated file shows up wherever it
  is, also in a revision this scan did not compare (#593). What the server
  said about a revision is **remembered**: an outdated file stays in the list
  until you get it or a later comparison says it is up to date, instead of
  disappearing when the app turns to other revisions. A revision whose
  result comes from an earlier check says when (*as of 14:05*); it holds as
  long as its files did not change – a *Get latest*, check-in, check-out or a
  file changed on your computer drops it. The note under the list says how
  many revisions were not compared yet. With a server older than this app
  (no newer-version check) the note says that outdated files among them are
  not listed yet, and the section stays open instead of reading *Local
  changes 0*. The scan only compares – it changes no read-only flags and no
  files. It runs when the worklist opens or is refreshed, when the app window
  gets the focus back (at most every 15 s) and right after a check-out,
  check-in, park, cancelled check-out or Get. Viewers see the list with *Get latest* and *Folder* only;
* *Check in all* in the worklist opens one dialog with every check-out in
  a line: its picture, its name (shortened when long) and, for each one with
  changed files (modified, new or moved), a **Describe change** field with a
  grey suggestion (*Updated Bracket.ipt, added Bracket.step*). A field you
  leave empty checks in with its suggestion; a longer text makes the dialog
  wider, up to 16:9, then its line grows to two. *Enter* goes to the next
  field, *Ctrl+Enter* checks in. Below them, smaller and grey, are the
  check-outs without changes – their locks are released too. The list
  scrolls when it is longer than the window. **Check In** checks in each
  changed check-out with its files and its own comment, then the others;
  when everything went through, a short message says so instead of a second
  dialog (a problem or a check-out that stayed checked out still shows the
  result). Check-outs with a conflict, or whose folder could not be compared,
  stay checked out – their line says why; merge them in their Workspace tab.
  To keep changed check-outs checked out, use *Check in selected* under
  *Local changes* instead. When one of them checks in an assembly file,
  the dialog shows **Update the BOM from the CAD file** with the assembly
  name â with several assemblies the short **BOM Update all**; its tooltip
  names them and explains the box â, ticked by default every time (the same box as in *Check in…*;
  *Check in selected* has it too, *Check in and sign out* uses the
  default), and the result lists what changed in each BOM. Before all that,
  *Check in all* and *Check in selected* offer the new parts and assemblies
  of *New on this computer* (see
  [New parts in a checked-out assembly](#new-parts-in-a-checked-out-assembly)). *Sign out* (and *Change server*) asks the
  same before it signs you out: *Check in and sign out*, *Park and sign
  out* or *Sign out anyway*;
* **Park…** (Workspace tab, *More ▾*, and a button of the check-in dialog)
  uploads the ticked files as new versions but **keeps your check-out** –
  work in progress is on the server even if your computer is lost, and
  nobody else can change the revision meanwhile. Same conflict check as a
  check-in; an empty comment is stored as *Work in progress (parked, still
  checked out)*;
* when somebody else released your check-out (an administrator, or a
  manager of the group with a reason), the Workspace tab says *Released by
  X; your local changes are kept and need a new check-out*, with the date
  and the reason – until the revision is checked out again;
* *Dependents to check* (worklist) shows one line per dependent revision
  with the number of changes it has to be checked against; the arrow lists
  them (a click opens the item that changed). The revision tab of a
  dependent shows its checks with **Acknowledge all…** (one note for all of
  them, see [Change propagation](structure.md#change-propagation)) and an
  **Acknowledge…** per change;
* *Request change…* on a revision tab and *Request…* on a file (Files and
  Workspace tabs) raise a [change request](changes.md) with the item,
  revision and file name filled in and an optional screenshot or PDF; the
  worklist lists the requests assigned to you and your open ones;
* the red **trash** icon (*Lifecycle*, after *Revise*) sends the item to the
  [CAD archive](archive.md): a manager of its group (or an administrator)
  archives it at once, another CAD editor of the group sends a **trash
  request**. Its tooltip says which, or why it is greyed out (checked out, in
  an open change order, already requested, not your group). An archived item
  shows an *archived* badge and a notice with *Restore* (managers); an item
  with an open request shows a red notice with the requester, *Archive* and
  *Keep* (managers) or *Withdraw* (the requester). Archived items are
  read-only: *Check out*, *Edit attributes* and the other changes are greyed
  out;
* worklist, three archive sections, each row one line with icon buttons
  whose tooltips say what they do: **Trash requests to decide** (managers and
  administrators – red rows with the requester, the date and the reason; the
  archive box archives, the arrow back keeps; a warning triangle when items
  that are not archived still use it), **My trash requests** (the arrow back
  withdraws) and **Archived, still on this computer** – archived items whose
  files are still in your working folder, with the number of changed files,
  a folder icon and the trash icon *Delete locally*. It deletes only files
  that are unchanged since you got them; changed files stay unless you tick
  *Also move my changed files to .teamcraft/recovered* (moved, never
  deleted). The app asks the server again before it deletes anything. Items
  that a non-archived assembly still uses are listed but not suggested; the
  rail badge counts the requests to decide and the suggested items. While
  such files are left, the app **asks** to delete them – shortly after the
  start, when another item is archived and every 4 hours: *Delete all*,
  *Review…* (this section) or *Later*; see
  [Local copies of archived items](archive.md#local-copies-of-archived-items-desktop-app);
* *Get…* of a whole project group leaves archived items out (the server's
  item list does); a structure *Get* of an assembly still copies archived
  parts it uses, so the assembly opens in CAD;
* on Windows with Inventor or Solid Edge installed, *STEP* (workspace) and
  the check-in option (off by default) create STEP exports for the 3D preview with that
  program; the Files tab shows the preview image stored in native files. At
  check-in only parts and small assemblies are exported: an assembly file
  (`.iam`, Solid Edge `.asm`) larger than 5 MB is skipped and named in the
  dialog and the result – its 3D preview is composed from the parts (#342).
  The *STEP* button of the Workspace tab still exports any file on request.
* on every system with SolidCraft installed, the same *STEP* button and
  check-in option export SolidCraft designs (`.sc`) through SolidCraft's
  command-line tool `solidcraft-cli` (set `SOLIDCRAFT_CLI` to its path if it
  is not found); a design with a failing feature is not exported. An export
  that fails or is not possible never stops the check-in – the file is
  checked in without its STEP and the result names the reason.
* with the check-in option ticked, the ticked files are **uploaded first**
  (parked – the revision stays checked out), then the exports run one after
  the other with the time each has taken so far, then the check-in follows
  with the STEP files (#342). An export of a large assembly can take many
  minutes: **Cancel** during an export skips it (and the remaining ones) and
  ends an Inventor or Solid Edge the export started – your files are already
  on the server. Calls Inventor rejects while it is busy are tried again for
  up to a minute. The whole error output of a failed export is kept in
  `export-logs/` in the app's configuration folder (the newest 20, on this
  computer only); the error message names the log.
* for a SolidCraft design of your own check-out, *Item data* (Workspace tab)
  writes the item number, the revision and the item name into the design's
  properties (*Part number*, *Revision*, *Description* in SolidCraft), plus
  TeamCraft's ids and server under the key `teamcraft.pdm`, through
  `solidcraft-cli`. Refused while the design is read-only or open in
  SolidCraft. The design changes and is checked in like any other change.
  The Files tab of a revision lists the design properties TeamCraft read
  from a design under its name (*Part number … · Revision … · Description …*),
  with the notice *Design properties differ from this revision* when they
  do not match the item; *New item* from local files and *Import a CAD
  folder* fill an empty description from them, the name stays the file name
  (see [Files](files.md#design-properties-of-solidcraft-designs)).
* with a *Preferred CAD program* set on your account page in the web UI, the
  Files tab of a revision collapses the native files of other CAD programs
  (see [Files](files.md#preferred-cad-program)); the app reads the setting at
  sign-in.
* *Agent* (rail, *View → Agent*, `Ctrl/Cmd+4`, or *Agent* in a revision or
  change tab) is the app's one place for AI. It runs on one of two
  backends, decided by the server's policy and your choice:
    * **Company AI** – the server's assistant, configured by the
      administrator (the key stays on the server). It is the
      [Ask TeamCraft](assistant.md) conversation of the web UI, inline in the
      Agent tab: it knows the last revision (and its section, BOM with
      revision rule), change order or change request tab you opened, offers
      quick actions that fit it (*Draft release notes*, *Check before
      release*, *Brief me for this review* …), has the *Allow drafting*
      checkbox, *Cancel* (shown only while an answer is on its way) and
      *New conversation*, and keeps one conversation on the server that
      survives restarts. Numbered lists in its answers keep their numbers,
      also when the items are separated by blank lines.
    * **Local agent** – an AI agent on your computer that you set up under *Settings → Agents…*, for example Claude Code
      through its ACP adapter
      or Gemini CLI. None is set up by default. The app starts the agent in
      the workspace folder and gives it TeamCraft's tools with your rights.
      The conversation streams in the tab, with tool calls, the agent's plan,
      permission prompts (*Allow once* / *Reject*), *Cancel* and quick
      prompts (release notes, release check, change review, worklist triage).
      Through the app the agent may only read text files in the workspace
      folder; it gets no write access and no terminal.

  When the server offers both, *Company AI* / *Local agent* in the Agent
  toolbar switches between them (each keeps its own conversation); the app
  remembers the choice per server and user, and starts with the local agent
  if you have set one up, otherwise with the company AI. If the
  administrator turned local agents off (`TEAMCRAFT_LOCAL_AGENTS=off`), the
  Agent view runs on the company AI only, the app ends a running agent and
  refuses to start one; with no company AI configured either, the view
  says that AI is switched off by the administrator. The app asks the
  server again when the Agent view opens, every minute and before every
  message to a local agent, so a changed setting takes effect without a
  restart. See
  [ACP agents](assistant.md#acp-agents-in-the-desktop-app).

When the app starts and the server does not answer – no network yet, a server
that restarts – you stay signed in: the app says so, asks again every few
seconds (*Try again* does it at once) and opens by itself. *Sign in again* is
there for a server that answers everybody but you.

When your sign-in expires or is revoked while the app runs, the sign-in screen
shows once; what still runs in the background does not reset an address you are
typing or a sign-in waiting for your browser. An open dialog is put aside with
everything you typed into it and comes back when you sign in again as the same
user on the same server; with another user or server it is closed.

Sign-in runs through the browser (single sign-on or password, confirmed on a
TeamCraft page) or with a personal access token. The app keeps the token in
the system keychain (Windows Credential Manager, macOS Keychain, GNOME Keyring
or KWallet on Linux). Where there is none, it uses a file only your user
account can read and says so at the start and in *Settings*. An address with
plain `http://` to another computer gets a warning when you connect: the token
and all data would cross the network unencrypted – use the `https://` address
of the server. On a hosted live demo the app signs in to the public
account under a random computer name and can look at everything but change
nothing. The app uses the same skins
and 3D viewer as the web interface; the models are converted by the server,
and *Loading* or the reason a model cannot be shown appears on the canvas of
the *3D viewer* tab (see [Files](files.md), also for rotating, panning and
the mouse setting below the view); point clouds (PTS, XYZ, LAS, E57) and simulation results with a result field have no
*Export STL*, and a thinned cloud says so below the view. *Large view* shows
the model and its controls over the whole window; Esc goes back. An Inventor part has *Export STEP…* for its
[exact shape](files.md#inventor-parts-as-step-files). An Inventor assembly with design views gets the *Design
view* list next to *Reset view* (see [Files](files.md)); with a server older than this version the list is
not shown. *Settings → Appearance*: *TeamCraft* (the
default) follows the light or dark
appearance of the operating system and switches with it, *TeamCraft Light*
and *TeamCraft Dark* stay fixed, the distribution skins are dark. *Settings → Language*: *As the system* (the
default: your operating system's language if TeamCraft has it, else English),
*English* or *Deutsch* – from the next start; the header of the web UI
follows your browser's language (#379, more views follow). Numbers and dates
follow the same language in both (German: `1,5 KiB`, `24.12.2026`); units,
input fields, CSV exports and the API keep their format. Your data – item
names, comments, file names – is never translated. *Settings → Change password…* changes the password of
a local account (it
asks for the current one; wrong ones count like failed sign-ins, and your web
sessions end); single-sign-on accounts do not see it.

**Several servers and accounts.** *Settings → Connections* lists every
server and account the app keeps a sign-in for, with its working folder.
*Switch* changes to another one, and the window reloads; *Add another
account…* signs in a second account on the same server; *Switch server…*
(also the connect screen) goes to another server **without signing you
out** – the sign-in you leave stays in the keychain and is back when you
switch again. Each connection after the first gets a **working folder of its
own** next to the default one (`TeamCraft-plm.example.org`, numbered for a
second account there), never inside another one, because two servers can use
the same item numbers and project codes; the first connection keeps the
folder it had. *Remove* forgets a connection and its sign-in; its working
folder stays on your disk. Check-outs belong to the connection they were made
in – switch back to check them in. The list names the account of every
connection; a sign-in kept from an app version before the connections gets
its account the first time the server confirms it at the start (#356).

The window is built for daily work: object tabs on top, under them the
toolbar of the open object with its one next step filled (see
[The toolbar](#the-toolbar)) and the rare tools under *More*. The navigator shows a state as its symbol (a check:
released, a ring: in review, a half-filled ring: in work, – obsolete, the
name in the tooltip); the search field is `Ctrl+F` (`⌘F`). Above the logo
at the bottom of the rail the app shows its own version (`0.2.10`), always –
which app runs is one look at a screenshot away (#357). Below it, smaller
and under the word *Server*, the version of the server you are connected to
(#554; the tooltip names its address) – the desktop app should match the
server's version.

**Suggestions while you type** (#583). The search field in the title bar opens
a list under it from the second character: the matching items with their
picture, number/revision, state and group – the exact number first, then
numbers and names that start with the text, then the rest; items with a
*similar* number or name (a typing error, from 4 characters) follow under
*Similar numbers or names*. In between, under *People*, are up to five people
whose username or name matches; a click opens
[their page](#the-page-of-a-person). Click a row, or ↑/↓ and Enter, to open the item in
a tab; the last row, *Search everything for …*, or Enter without a chosen row
shows all results in the Search view (also the text inside files); Esc closes
the list, as does leaving the window. It opens again when you click into the
field, type or press ↓ – not by itself when you come back to the window. When the full search finds nothing, the Search view offers the
similar items under *Did you mean one of these?* (see
[Full-text search](files.md#full-text-search)).

**Moving tabs:** drag an object tab to a new place (a bar shows where it
lands; the tab keeps its state, and a plain click still just selects it).
Without a mouse: `Ctrl+Shift+PageUp` / `PageDown` move the active tab left or
right, `Ctrl+PageUp` / `PageDown` (or `Ctrl+Tab` / `Ctrl+Shift+Tab`) switch
to the previous or next tab, and the arrow keys move between the tabs when
the tab strip has the focus. The right-click menu of a tab offers *Move to
start*, *Move to end*, *Close*, *Close others* and *Close tabs to the right*.

**TeamCraft Desktop is live.** When someone else checks a revision in or
out, releases it, changes its files or BOM, makes a new revision of the item,
or works on a change order or a change request – on another computer, in the
web UI or in a CAD add-in – the app shows it within about two seconds,
without *Refresh*:

* the lock marks of the files in the *Files* view and the *Check-outs* tabs
  (a file someone checked out loses its *Move to…* button);
* the rows of the *Files* view, also as *All items* and *Structure*: a file or
  item that is new, moved, renamed, archived or deleted, a new revision,
  another state. The folders you opened stay open and the list stays where you
  scrolled it;
* open revision, change order and change request tabs;
* *My Worklist* and its count, and the bell;
* the counts and *Recent activity* of the *Home* tab while it is in front;
* the Inventor add-in's panel;
* when your own check-out was cancelled elsewhere (on another computer or by
  an administrator), the files of it in your working folder become read-only
  again.

The tab in front loads again at once and a short notice says *… – updated
from the server* (not when the tab was loaded less than three seconds before –
that is usually your own action in it). If that would disturb
you – a dialog is open, you are typing in the tab, or the 3D viewer or the
graph is shown – a line *Changed on the server since this tab was loaded*
with **Reload** appears at the top of the tab instead. Tabs behind it load
again when you bring them to the front. Search results, and a folder you
extended with *show … more*, load again on *Refresh*.

The app learns about changes over one open connection to the server, which
carries only a wake-up signal: what changed it then asks with your sign-in,
so you only ever see what you may see. If that connection cannot be held – a
proxy in your network cuts it, or the server is busy – the app asks every
10 seconds instead and keeps trying to connect. Open revision tabs are also
checked every 20 seconds and when the window gets the focus back. With a
server older than this app version only these checks run (as before).

## 3D mouse

The *3D viewer* tab can be moved with a 3D mouse, as in the browser (see
[Files](files.md#3d-mouse), also for the settings under *Settings → 3D mouse*).
**Not yet tried with a real device.**

* **Windows:** click **Connect 3D mouse** below the model and pick the device
  (WebHID of the system's web view; if the button is missing, the web view does
  not offer it).
* **Linux:** the app reads the device itself. Your user needs the right to read
  its `/dev/hidraw*` node; a udev rule grants it, for example in
  `/etc/udev/rules.d/70-3d-mouse.rules` (then plug the device in again):

  ```text
  KERNEL=="hidraw*", ATTRS{idVendor}=="256f", TAG+="uaccess"
  KERNEL=="hidraw*", ATTRS{idVendor}=="046d", ATTRS{idProduct}=="c6[0-9a-f][0-9a-f]", TAG+="uaccess"
  ```

* **macOS:** not supported in the app yet.

## DXF drawings and board files

A revision with DXF, Gerber or drill files has the tab *2D viewer* (and *2D* in the *Files* tab
and in the version list): the same view as in the browser, with pan, zoom, layer
switches and the measured size, area and cut length (see
[2D preview of DXF drawings](files.md#2d-preview-of-dxf-drawings)). With Gerber
or drill files the tab also has **Board view**
([Board files](files.md#board-files-gerber-and-drill-files)). It needs a server
of this version.

## The toolbar

The toolbar sits right below the tab strip and acts on the active tab. Its
buttons are grouped, and they keep their place whatever state the object is
in; a button that does not apply right now is greyed out, and its tooltip
says why (for example *Check out first* or *Already in change order
CHG-000002*). The **one highlighted button is the most likely next step**:

| Revision                                                                                                                   | Highlighted          |
|----------------------------------------------------------------------------------------------------------------------------|----------------------|
| checked out by you, no local changes yet                                                                                   | *Open in CAD*        |
| checked out by you, with local changes, versions parked since the check-out, or the workspace could not be read            | *Check in…*          |
| checked out by you, no native CAD file to open                                                                             | *Check in…*          |
| in work, not checked out, the newest file uploaded in this revision is yours and it can be released (no open change order) | *Release…*           |
| in work, not checked out, otherwise                                                                                        | *Check out and open* |
| in work, not checked out, no native CAD file to open                                                                       | *Check out*          |
| in review, obsolete, or checked out by somebody else                                                                       | nothing              |
| released                                                                                                                   | *Revise*             |

*Release…* is never the highlighted step while the revision is checked out:
an unchanged revision is not sent to review – the CAD step comes first. The
working folder of your check-out is looked at again whenever the tab is
shown or the app window gets the focus back – save in the CAD program, switch
back, and the highlight moves from *Open in CAD* to *Check in…*. After the
check-in, *Release…* is highlighted when the revision can be released. Only
files uploaded in this revision count: the files *Revise* takes over from the
previous revision keep their old uploader and time, so a revision you revised
and left unchanged – also after a cancelled check-out – highlights *Check out
and open*, not *Release…*.

The revision toolbar fits in one row at 1440 px (#513):

* revision tab: **Lock** (*Check in…* and *Cancel check-out* / *Force
  unlock* while checked out; *Check out parts…* on an assembly) · **Open**:
  one split button – *Check out and open ▾* (only *Check out* when the
  revision has no native CAD file) with *Check out without opening*,
  *Check out parts…* (assembly) and the CAD program in its drop-down, or
  *Open in CAD ▾* for your own check-out, whose drop-down names the program
  that will open the file (*Opens with Inventor 2025*) and leads to the
  group's default CAD program; an Inventor assembly with several design views
  has *Open in…* there too – see
  [Check out and open](#check-out-and-open)
  · **Work** (*Edit attributes*, *Get…*, *Show in folder*) · **Lifecycle**
  (*Release…*, *Revise*, the red trash icon *Send to trash* – see
  [CAD archive](archive.md)) · **More ▾**, starting with *Request change…*,
  *Watch* and *Agent*;
* change tab: **Review** (*Approve change* highlighted, *Reject*) while your
  review is pending – the same two buttons are under the comment in *Your
  review*, with *Meaning of your sign-off* as on the web; the comment is
  required for a rejection · **Lifecycle** (*Submit for review*, highlighted
  on your draft – disabled with the reason as tooltip while the draft has no
  revision or no reviewer –, *Withdraw* on your change in review, *Cancel
  change* for a draft or rejected change, at once) · **Collaborate**. An
  administrator who did not create the change finds *Withdraw
  (administrator)* in **More ▾** instead – never next to *Approve change* –
  and confirms it first. On your draft the *Reviewers* panel has *Add
  reviewer* (user names, any CAD editor or administrator – not you), *Remove*
  per reviewer and the suggested reviewers;
* change request tab: **Triage** (*Start triage* or *Create change order*
  highlighted, *Take up again*) · **Requester** (*Attach…*, *Withdraw*) · **Collaborate**.

*Release…* creates a change order for the revision – with its unreleased
dependencies by default – assigns the reviewers you tick (the other CAD
editors of the project group) or type under *Other reviewers* (user names of
any CAD editor or administrator) and submits it. Your own user name is
refused before anything is created (four-eyes principle). When nobody else in
the group can review, the dialog says so and creates a draft instead of
submitting – a release always needs a second person, so a server with a
single account cannot release (see [Separation of
duties](changes.md#separation-of-duties)). If a revision or a reviewer is
refused, the half-made draft is cancelled again and nothing is left behind;
only a refused submit (for example an unreleased dependency) keeps the
complete draft and opens it.

*Check in…* (and *Check in all* in the worklist) shows an arrow **up out of
the tray** – your files go to the server; *Get…* keeps the arrow down into
it (#409). A **?** next to *Revision* (Overview) and *Version* (Files tab)
explains the two levels in one sentence, on hover and on keyboard focus
(#414; the words are in the [Glossary](glossary.md)); the SHA-256 of a file
is in the tooltip of its version.

**Right-click menu** (#417): a right-click on an item or file – in the
navigator, the *Files* view (*Files* / *All items* / *Structure*), the worklist's
check-outs and the cards of the *Graph* tab – opens *Check out and open*
(for your own check-out *Open in CAD* and *Check in…*), *Check out*, *Get…*,
*Show in folder*, *Copy number*, *Where used*, *Request change…* and *Open in
browser*, without opening the item first. The entries follow the toolbar's
rules: one that does not apply is greyed out and its tooltip says why
(*Checked out by Mia*, *no native CAD file*). Shift+F10 or the context-menu
key opens it on the row that has the focus; the arrow keys move, `Esc`
closes.

Rare actions are in **More ▾** at the end: on a revision *Request change…*, *Watch* and *Agent* first, then *Pack and Go…*, *Add files…*, *Park…*, *Import BOM…*, *Quantities from CAD…*, *Open in browser*, *Refresh* (`F5`) and *Mark obsolete…*. The
menu works with the keyboard:
`Enter`, `Space` or `↓` opens it, `↑`/`↓`, `Home`/`End` move, `Enter` runs
the action, `Esc` closes it and returns to the button; a click outside closes
it too.

The **Overview** of a revision shows *At a glance* next to the properties:
the preview image stored in an Inventor, Solid Edge, SolidWorks or NX file (with the way into the 3D viewer) and the
number of files, BOM lines, where
used, references, change orders and open change requests – a click opens the
matching sub-tab.

**Projects** (the rail button below *Agent*, `Ctrl/Cmd+5`) is where you
choose the **active project group**: your groups first, then the others.
Administrators and the managers of a group see a lock button next to it:
*Check-outs* opens a tab with the graph of who has what checked out in that
group – the people on the left, their revisions on the right, the line
coloured by how long the lock is held – and a list per person; a click on a
revision opens it (#428, the same overview as on the group page in the web
UI, *Open in browser*). The tab is loaded again each time it comes to the
front, and while it is in front it looks again every 30 seconds and when the
window gets the focus back, so a check-out by someone else shows up without
*Refresh*. A failed look is tried again at the next one; the keyboard focus
stays on the revision it was on when the overview is painted again.
The same people see a wrench next to it: **CAD setup** shows, read-only,
what the group keeps for its CAD programs (#422) – its default CAD program,
its Inventor project files (`.ipj`) and where they are – and checks them
against the rules of [Set up CAD programs for a project group](../admin/cad-setup.md):
no project file while Inventor is the default program, two project files in
one folder (they compete), project files only below the top of the group or
nested ones. It also names what each user sets once in the default program;
*Set up CAD programs* opens the admin guide. Nothing is changed there.
CAD editors create a new group there (*New* – you become its manager; tick *Restricted* to keep it to its members), and
the page offers *Get…* (copy
groups into your workspace) and *Import CAD folder…*. While *Get…* copies,
its dialog shows the progress, the groups and the revision rule cannot be
changed, and the dialog stays open (Escape does not close it); *Stop* cancels
the copy once the file being copied has ended, and the dialog then shows
*Stopped* – meanwhile *Close* hides the dialog and the result comes as a
message (a new Get starts only once the stopped one has ended). At the
end the dialog turns into a result: **Done** with a tick and the counts
(items, files copied, local changes kept, items skipped – *Nothing to get*
when no item has a released revision), or *Finished with problems* /
*Stopped* with every problem listed (a name clash among them, nothing
overwritten), and *Open working folder* next to *Close*. A copy of a file
that is no longer at its place on the server (its item was deleted, the
file moved or renamed) is no name clash: Get replaces it when you did not
change it, and names it when you did – move or rename your copy, then get
again. The choice of the
group is kept on this computer.

**Files** (the rail entry, `Ctrl/Cmd+1`; called *Home* before #513) is a file browser of the active group, in three views:

* *Files* (the view it starts with): the **folders** of the group and the **files** in them, as in its working
  folder – folders first, then the files
  by name the way a file manager orders them (without regard to case, `Part2`
  before `Part10`), each with the state and the lock of its item. A checked-out file is marked
  with a bar in the lock colour at the left edge of its row and a light tint
  of the row (the same for your check-outs and other people's; also in
  *Structure*). Your own check-out or check-in, and a lock of someone else you
  release (*Force unlock*), show at once, in place, with the row's tooltip; other
  people's locks, new and moved files show within about two seconds
  (*TeamCraft Desktop is live* above). Whether a
  lock is yours is decided by your account, not your display name, so a
  colleague with the same name is never shown as you. The file
  name comes first and the number and revision after it, so a narrow navigator
  cuts the number, not the name. A folder opens its own level – a large group
  is never loaded as a whole, and a folder with more than 500 files offers *show … more*. The files are those of the
  latest revision of every item;
  items without files are listed below the files of their own folder (the top
  of the group unless the item was given a folder).
  The number next to the order is the rows of the whole group. Archived items
  are left out; managers of the group and administrators have the box
  **Show archived items** next to the order: it lists them greyed out and
  read-only, with the *archived* badge, and is off again after the next start
  (see [CAD archive](archive.md#archived-items-in-the-file-browser)). A click on a
  file opens its item. The **+** on a folder row (shown when the pointer is on
  it) is **New item here**: the *New* dialog opens with the group and that
  folder filled in. The folder with an arrow on a file row is
  **Move to…** (see below);
* *All items*: every item in one list, the name first;
* *Structure*: the assemblies with their parts.

**Pictures in the rows** (#420). In all three views and in the search, a
row shows a small picture of its model in place of the type icon: in
*Files* the preview image of the file itself, in *All items*, *Structure*
and the search the picture of the item's main model (the assembly before the
part before the drawing, as at the top of the revision page). The server
names the picture in the list, and the app fetches it only when the row
scrolls into view, once per file content; rows without a picture keep the
type icon.

**Move files to another folder.** Point at a file in *Files* and click the
folder with an arrow (*Move to…*). To move several files at once,
`Ctrl+click` (`Cmd+click` on a Mac) picks them – picked rows are marked, a
bar above the list counts them and has *Move to…* and *Clear*. You need no
check-out: a file can move when you are a CAD editor of its group and its
revision is in work and **not checked out** – by anybody, you included. A
file of a checked-out revision has no *Move to…*; whoever holds the
check-out moves it in the working folder instead (see *Moving the files of
your own check-out* below).

The dialog starts with the folder the files are in. Type the new folder
(`Design/Brake`, empty = the top of the group) – the group's folders are
suggested as you type, and a folder that does not exist yet is named
(*New folder … – it appears with the move*). Below, the **preview** of
exactly that folder lists every file: *from → to*, files that are there
already, and in red the files that **cannot move** and why – released or in
review, checked out (by somebody else or by you), not your group, another file of that
name already in that folder (two files of one name in one folder would
overwrite each other in the working folders). A file that assemblies or
drawings use names them: CAD programs find a part by its name and place, so
open them once after the move and save if the program asks for the new
place.

Nothing moves by accident: the button says how many files move
(*Move 2 files*) and only works for the preview on screen – while you type,
it is off until the preview of the new folder has arrived. Files that cannot
move stay where they are. Afterwards a message says what moved, with
**Undo** for a few seconds. The move is the same for everybody in the group
(it is recorded in each revision's history); an item whose files all moved
gets the new folder too, so its next new files go there.

**Your copies follow.** The files in your working folder move with it at
once – renamed, the content (also your unsaved changes in a checked-out
file) stays. A copy stays at its old place when it is open in a CAD program
(close it there; *Get latest* then puts the server's version at the new
place) or when something is at the new place already – nothing is
overwritten. Emptied old folders are removed. On **other computers** – and
on yours when someone else moved or renamed a file, also in the web UI – the
copy follows at the next Get: *Local changes* and the Workspace tab list the
file as **Moved on the server**, with the place your copy is at, and *Get
latest* (or *Get files*) moves it to the new place first, with any change
you made to it, before it fetches what is newer (#593). A copy open in a CAD
program stays where it is and the Get says so; close it there and get again.

**Moving the files of your own check-out.** While you have a revision checked
out, move its files in the working folder itself – in Explorer, Finder or
your file manager, into another folder of the same group (`ROVER/chassis/`
→ `ROVER/frame/`). TeamCraft notices it: the Workspace tab and *Local
changes* list the file as **Moved by you** at its new place, with *moved
from …*, and the check-in moves it on the server too – with a new version
only when you changed it; *Park* moves it as well and keeps the check-out.
The check-in dialog ticks it, and *Check in all* counts it as a local change,
so a check-out is never released without the move. *Get* leaves it where you
put it, and *New on this computer* does not offer it as a new file.
TeamCraft only takes a move it can be sure of: one file of your check-out is
gone from its place and exactly one folder of the group holds a file of that
name that TeamCraft does not know yet (Creo iterations such as
`bracket.prt.7` count as one file). Otherwise – two missing files of one name,
the name in two folders, a folder name the server would refuse (`..`,
characters invalid on Windows) – the file reads *Not in working folder* and
the copy *New*, as without the move; move it back, or check in and use
*Move to…* afterwards. Assemblies and drawings find a moved part by its new
place only after you open them once and save. In Inventor the TeamCraft panel
shows *Moved on this computer – the check-in moves it on the server too*.

**Favourite folder.** When your work is several folders down, make that
folder the group's favourite: point at the folder in *Files* and click its
☆. *Files* then starts in that folder instead of at the top of the group. A
one-line banner in the accent colour above the list shows where you are
(★ `ROVER / Design / Rover` – the last folder always visible, the way there
shortened with "…" when the list is narrow); its tooltip says that this is
*not the top of the group*;
*Whole group* shows the top (*Back to the favourite folder* returns), and
*Remove favourite* (or the filled ★ of the folder) lets *Files* start at the
top again. If the group holds an Inventor project file (`.ipj`) in a
folder, *Files* suggests that folder – *Start there*, or *No, thanks* to stop
the suggestion for this group. The favourite is kept on this computer, for
each server and group; the count next to the order then counts the rows
below the favourite folder.

*Files* and *All items* are sorted by name (or by number, type or state – the
choice is kept). *Change…* goes back to *Projects*. *New* and *Import CAD
Folder…* start with the active group. *New* (and `Ctrl/Cmd+N`) also starts
with the folder you last opened or clicked in in *Files*; its *Folder* field
(e.g. `chassis/brackets`, empty = the top) is where the item and the files
chosen in the dialog go – type a new path to start a new folder. With a
server older than the *Files* view, *Files* shows *All items* instead.

*Files*, *Projects*, *Refresh* and the dialogs that offer project groups (*New*, *Get Project Groups…*, *Import CAD
Folder…*) load the groups and your
memberships from the server again, so a group created or joined in the web UI
shows without restarting the app.

Keyboard: `Ctrl/Cmd+N` new item, `Ctrl/Cmd+F` search, `F5` refresh (on
Windows and Linux also `Ctrl+R`), `Ctrl/Cmd+,` settings,
`Ctrl/Cmd+1/2/3/4/5` Files, Worklist, Changes, Agent, Projects, `Ctrl/Cmd+W` close the tab,
`Ctrl/Cmd` + `+` / `-` / `0` (or `Ctrl` + mouse wheel) zoom. While a dialog is
open, the shortcuts of the menu do nothing on Windows, so nothing you typed is lost.

`Tab` reaches every row that opens something – in *Files*, the worklist,
*Changes*, *Projects*, the structure and the tables of a tab; `Enter` or
`Space` opens it, Shift+F10 its menu. While a dialog is open, `Tab` stays in
it. After `Esc` the focus is back where it was; after a button of the dialog
the next `Tab` goes on from there.

A dialog that only shows something closes with `Esc` or a click beside it. Once
you changed something in it – typed text, ticked a box, chose a file – a click
beside it does nothing, and `Esc` first asks *Discard what you typed?*
(*Keep editing*, also `Enter` or `Esc` again, returns to the dialog). *Cancel*
closes it at once. Search fields, and settings that are saved as soon as you
change them, do not count.

## New parts in a checked-out assembly

The most common way new CAD data is made: you check out an assembly, create
new parts and a sub-assembly in the CAD program, place them in the assembly
and save. The assembly is then under *Local changes*, the new files under
*New on this computer* – they belong to no item yet (#561).

Click **Check in all** (or *Check in selected*, or *Check in…* of the
assembly). Before anything is checked in, the app shows the new files:

> **3 new files are not in TeamCraft yet**
> *Break_assembly.iam* is used by *Main assembly.iam*, which you are checking
> in. Create items for the 2 ticked files first, so the BOM of *Main
> assembly.iam* includes them?
> ☑ Break_assembly.iam – new assembly in ROVER / Design/Brake, used by Main assembly.iam
> ☑ Baseplate.ipt – new part in ROVER / Design/Brake, used by Break_assembly.iam
> ☐ Sketch_test.ipt – new part in ROVER / Design, not used by anything you check in

* A new file is **ticked** when a file you are checking in uses it – or a
  new sub-assembly that is used uses it, and so on. The app looks for the new
  file's name inside the CAD file, the way the server reads references
  (Inventor, Solid Edge and other programs that keep their component paths as
  text). A program that keeps its references compressed (NX, SOLIDWORKS 2015
  or newer) gives no tick – tick the files yourself, or use the notice after
  the check-in (below). *Check in…* of one revision shows only the ticked
  ones.
* **Create items and check in** creates an item for every ticked file the
  way *Create items…* does: in the folder the file is in, with the drawings
  and exports of the same name, refused when the file name is taken in the
  group. Parts come first, then every sub-assembly after the new files it
  uses; each new assembly gets its BOM from its CAD file, and the new items
  are checked in. Then the check-ins run, and *Update the BOM from the CAD
  file* of the assembly finds every new component.
* **Check in without them** checks in as before; the result says how many
  new files are still only on this computer.
* **Cancel** stops before anything happens.

After the check-in, when the BOM step of an assembly names a file that is
still under *New on this computer* (*not in TeamCraft*), a notice offers
**Create items and update the BOM**: the new files and the new files they
use become items, then the assembly is checked out, its BOM updated from the
CAD file and checked in again. *Later* leaves everything as it is.

In *Check in…*, a new part with the same name as the checked-out one in
another format (a new `Bracket.iam` next to `Bracket.ipt`) is offered as
**New item** by default; adding it as a second file of the revision needs a
deliberate *Add to …*, which says why that is usually wrong.

## Check out parts of an assembly

CAD users change parts **in the context of the assembly**. *Check out
parts…* (revision toolbar, group **Lock**, on an assembly, and the
*Structure* tab) shows the assembly's structure as a tree with check boxes:
every part with its state and who holds it. Parts that cannot be checked
out are greyed out with the reason – *Not a member of project group …*,
*Released – revise it first*, *In review*, *Checked out by …*, or
*Already checked out by you* (ticked). A
part used several times is offered once; parts the CAD files reference
without a BOM line follow at the end. *Tick all* / *Tick none* help with
large assemblies.

*Check out* takes the locks of all ticked parts in **one step** on the
server (`POST /api/v1/checkouts`) and makes their files in the working
folder writable – missing or outdated files are downloaded, an unchanged
copy only loses its read-only flag, a copy you changed is kept – so the CAD
program can save them. What the server refused (someone took a part a
moment earlier, a part was released meanwhile, you are not a member of its
project group) is listed with the reason; the rest is checked out anyway.
The other parts stay read-only.

## Check out and open

*Check out and open* (revision toolbar, group **Open**) takes the lock,
copies the files into your working folder and opens the main CAD file in the
CAD program – in one click. For your own check-out the button is *Open in
CAD*. The chip right next to the button names the program, for example
*Inventor 2026*; its tooltip says why, and a click shows the project group's
setting in the web UI.

* **Which file:** a native CAD file of the revision (one CAD program's
  part, assembly or drawing), of the group's default program when there is
  one – the assembly before the part before the drawing.
* **Which program:** the project group's **default CAD program** (set by
  its managers on the group page in the web UI, see
  [Concepts](concepts.md#default-cad-program)) in its version; is that
  version not installed, the newest installed version of the program. A
  group without a default, and a file of another program, open in the
  **newest installed version of the program that fits the file type**.
  Without such a program – and for neutral files such as STEP or PDF – the
  operating system opens the file with its default application. A dashed
  chip means the program asked for is not the one used.
* **Where the programs are looked for:** on Windows the install folders
  below *Program Files* (`Autodesk\Inventor 2026`, `Siemens\Solid Edge
  2025`, `Siemens\NX2312`, `PTC\Creo 10.0.0.0`, `Dassault Systemes\B33`,
  `FreeCAD 1.0`, `Rhino 8`, `SketchUp\SketchUp 2024`) and for SOLIDWORKS the
  versions its installer registers; on macOS the apps in `/Applications`
  (FreeCAD, Rhino, SketchUp, Fusion); on Linux FreeCAD on the `PATH`. The
  app looks once per start – restart it after installing a CAD program.
* **A running Inventor is reused** (Windows): when Inventor is already
  running – the installation chosen above, or any installed version when
  the project group's default CAD program names no version (with Inventor
  2025 and 2026 installed and 2025 running, 2025 opens the file; the message
  names it, #483) – the file opens there as a new document window, and the
  app brings Inventor's window to the front (restored when it was
  minimized), instead of starting a second instance. If the working folder has an Inventor project file
  (`.ipj`: the one in the nearest folder from the file's own up to the
  working folder root; a folder with several makes it unknown), the running
  Inventor must have that project active. **A working folder without the
  group's project file gets it first** (#607): *Check out and open* gets
  the item and what it uses, and the `.ipj` usually belongs to another item
  (the top assembly). The app asks the group's CAD setup for its project
  files, picks the one a local copy would be chosen as, gets just that file
  and says *Got the group's Inventor project file …*; a place taken by
  another file is left alone, as in every Get. **If the running Inventor has
  another project active and no file open**, the app switches it to the
  working folder's project and opens the file there; the message says
  which project it had. **With files open in another project the file is
  not opened** (#607): Inventor changes its project only with every file
  closed, and a second Inventor would start with that same project – close
  the files (or Inventor) and open it again; the check-out stays. Without a
  project file anywhere the running Inventor is reused whatever project it
  has – a new instance would start with that same, last active project
  anyway (#483). An Inventor that is still starting is waited for (up to
  about 14 seconds). **When no Inventor runs and the working folder has a
  project file**, Inventor starts without a window of its own in between
  (`Inventor.exe` alone – not `ipj.exe`, which shows the *Inventor Project
  Editor*, #607), the app switches it to that project as soon as it is
  ready and opens the file. The message says *Inventor starts with the
  project …*; if the file cannot be opened in the started Inventor (it did
  not start within four minutes, or already had files open with another
  project), a message says so and you open it there yourself. A new
  instance starts when no Inventor runs and the working folder has no
  project file, when another version runs and the group asks for a
  version, or when the running one cannot be asked; the message
  after opening says which – *Inventor is running as administrator* (start it
  normally), *TeamCraft runs as administrator* (start TeamCraft without *Run
  as administrator*), *Windows PowerShell may only run in Constrained
  Language mode* (a policy of your organization), *Inventor is still
  starting*, *did not answer* (busy with a dialog; the app waits at most 20
  seconds), or the reason Windows PowerShell gave for not running the script
  at all (an execution policy, for example). Only a visible Inventor in your own Windows session
  counts: another user's on the same computer (remote desktop, fast user
  switching) or a hidden one of a STEP export is not asked. Inventor is
  asked through its COM interface by a short Windows PowerShell script, as
  for the STEP export. The app does not wait for a large assembly to load:
  if the running Inventor then cannot open the file (locked or broken file,
  Inventor busy), an error with the reason appears (#508). A part already
  loaded as a hidden reference of an open assembly opens in its own window.
* **A running SOLIDWORKS is reused** (Windows, #557): before, every *Check
  out and open* started another SOLIDWORKS, which then complained about its
  log file. Now, when SOLIDWORKS is already running – the installation
  chosen above, or any installed version when the group's default names no
  version – the file opens there, and the app brings SOLIDWORKS' window to
  the front. A file that is already open, or loaded as a part of an open
  assembly, is brought to the front instead of being opened again.
  SOLIDWORKS has no project files, so nothing else is compared. The same
  rules as for Inventor apply: only a visible SOLIDWORKS in your own Windows
  session counts, one that is still starting (add-ins loading) is waited for
  up to about 14 seconds, and when it cannot be asked a new instance starts
  with a message that says why – *SolidWorks is running as administrator*,
  *TeamCraft runs as administrator*, *Constrained Language mode*, *still
  starting*, *did not answer* (a dialog is open in SOLIDWORKS), or *SolidWorks
  in C:\…\SOLIDWORKS is running, not SolidWorks 2025* (another installation,
  and the group asks for 2025). If the running SOLIDWORKS then cannot open
  the file, an error appears with its load error code (`swFileLoadError_e`,
  for example 2 = file not found). SOLIDWORKS is asked through its API by a
  short Windows PowerShell script, like Inventor.
* **Design view and model state of an Inventor assembly** (Windows, with the
  [Inventor add-in](inventor-addin.md)): by itself Inventor opens an
  assembly in the model state *[Primary]* and in the design view *[Primary]*,
  which is locked – what you show or hide there is not saved. With the add-in in
  a running Inventor, TeamCraft opens the assembly **as the file was saved**
  instead, in the design view that was active then. For another one choose
  **Open in…** in the drop-down next to *Open in CAD* or *Check out and open*;
  it is there when TeamCraft can read the file's design views (not in many
  assemblies of older Inventor releases). The app remembers the choice for the
  item on this computer, so the next click on the button opens it the same way,
  and the drop-down shows it: *Open in… (Front)*. *As saved in the file*
  forgets it, and a name the file no longer has is dropped. An assembly with
  several model states offers them in the same window.

  The message after opening says *As chosen: …*, or in one line why the choice
  was not used: *that needs the TeamCraft add-in in a running Inventor* (it is
  not installed, older than this, or Inventor is only starting now), or
  Inventor works with another project file. The assembly then opens as before.
  If Inventor cannot open it as chosen, it opens without the choice and a
  message says so. The list, and the design view the file was saved with, come
  from the version on the server: what you changed on this computer counts
  after your check-in. An assembly that is already open in Inventor may only
  come to the front as it is; the message says so, and you switch the design
  view there.
* **Only a complete Get opens:** if you press *Cancel* next to the progress
  bar while the files are copied, or files could not be copied, the file is
  not opened – an assembly would open without the parts that were still to
  come. The check-out stays; use *Get…* and then *Open in CAD*. The same
  applies to *Open* in the Files tab and *Get latest and open* for CAD files
  (other files, such as a PDF, still open).
* Programs, scripts, installers and links (`.exe`, `.bat`, `.ps1`, `.py`,
  `.lnk`, `.command` …) are not opened, neither by *Open* nor by *Open in CAD*: files in the working folder come from
  other people. *Show in folder* shows them, and you start them yourself if you
  trust them.
* *Open* in the Files tab uses the same choice for CAD files.

**Inside Inventor:** with the [Inventor add-in](inventor-addin.md)
(Windows, Inventor 2025 and later) Inventor shows the TeamCraft state of
every open file and warns before you change a file you cannot check in. Its
*Check out*, *Save and check in*, *Get latest* and *Show in TeamCraft* bring
this app to the front: a check-out asks *Check out from Inventor*, a
check-in opens the usual *Check in…* dialog, *Get latest* the *Get* dialog
of the revision. The app must be running and signed in; nothing happens
without your click here.

*Import CAD folder* shows the CAD program the folder belongs to – for
Inventor with the version read from the files (*Detected CAD program:
Autodesk Inventor 2021*) – and offers to make it the group's default
program (managers of the group and administrators; the import report says
whether it was set).

## The page of a person

Type a name or a username into the search field of the title bar and choose
the person under *People* (#608). A tab opens with

* **Checked out now** – the revisions they hold, the longest held first, and
  since when;
* **Latest check-ins** – the last 50 revisions they checked files into, the
  newest first, with the files, their versions and the time.

A click on a number, or a double-click on a row, opens the revision. The page
loads again whenever its tab comes to the front, and with *Refresh*.

You see what you may see everywhere else: revisions of a restricted project
group you are not in are left out, and nothing says so. Everybody signed in
sees the name and the username of a person here, never the e-mail address or
the role. Deactivated accounts are not found, and items in the CAD archive
are not listed.

### Export STL files of a person

**Export STL…** on the page writes the parts of these check-ins as STL files
into a folder, for example to print what a colleague has just finished:

1. **Files.** Every part that can be exported is listed with a tick. Without
   one are files somebody else has checked in again since – the export always
   takes the newest version – and CAD files whose STEP export is in the same
   check-in: the STEP file gives the finer result. *All* and *None* tick or
   clear the list. Assemblies are not listed; an assembly in a STEP file is,
   and the export refuses it.
2. **Deviation** – the largest distance between the triangles and the real
   surface in millimetres, from 0.001 to 10. 0.01 is a good value for
   printing; smaller is finer, slower and makes larger files. It applies to
   **STEP parts** only. All other files say *as stored in the file*: they are
   exported with the triangles of their 3D preview.
3. **Folder.** *Choose folder…*; the app offers the last one again until you
   close it.

Under the list are the number of files, their size and a rough estimate of the
time. *Export* starts one [task](#tasks): it makes one file after another,
shows which one and stops with *Stop* – the files written before stay. Each
part becomes `<file name>.stl`; a name that is taken in the folder gets a
number (`bracket (2).stl`), nothing is overwritten. A file that cannot be
exported is named with the reason, and the others go on. What is exported and
in which unit: [Parts as STL files](files.md#parts-as-stl-files). There is no
ZIP file of all parts.

## Tasks

The work on the working folder that takes a while – Get, check-out,
check-in, park, *Discard changes*, *Cancel check-out*, *Add files…*, *Get
project groups*, the local copies following *Move to…*, *Delete locally* –
and *Export STL…* on the page of a person run as a **task**. A click answers
at once: the rows leave the worklist, the dialog closes, the task joins the
list. The slow part goes on in the background, and you can go on clicking.

**The list.** While a task waits or runs, the status bar shows the running
one with its progress (and *Stop* when it can stop) and how many wait.
Above it, at the bottom right, the **Tasks** list has one line per task, in
the order they run:

* a running task shows its progress and *Stop*: a Get stops after the part
  of the file it is copying; what was copied stays, and the next Get
  continues there;
* a waiting task says what it waits for – the task before it that touches
  the same files (*Waiting for Get PRT-1/A*, *Waiting for Check in PRT-1/A
  and 1 more*, also an open check-in dialog), or *Waiting for the Get that
  runs*; × takes it out before it starts;
* a finished task shows ✓ and its result, – when it was stopped, ! and the
  reason when it failed. Finished lines leave after a few seconds (a failure
  after 20 seconds) – but not while the pointer is on the list, so the line
  under the pointer stays the one you aimed at. × closes one at once.

A click on the line in the status bar, or the arrow in the list's head,
hides or shows the list. The list never covers a dialog, and messages appear
above it. A pointer resting on the list for ten seconds no longer keeps the
finished lines. While stopping, *Stop* stays where it is but does nothing, so
the keyboard focus stays on it.

**What waits for what.** Tasks run side by side unless they would get in
each other's way:

* tasks on the **same revision** run one after the other, in the order of
  your clicks – a *Discard changes* clicked during the Get of its revision
  waits for that Get;
* **one Get at a time** – Get, Get with the structure, check-out, *Add
  files…* with its check-out, *Get project groups*: they share the download
  and its *Stop*;
* **one upload at a time** – check-in, park, *Check in all*, *Check in
  selected*, *Add to item* of a supplier file in *New on this computer*;
* a task on the **whole working folder** – *Get project groups*, the local
  copies following *Move to…*, *Delete locally*, moving the workspace to the
  working-folder layout – waits for the tasks before it, and the tasks after
  it wait for it;
* everything else runs beside them: *Discard changes* or *Cancel check-out*
  of one revision does not wait for the Get of another one, and an STL export
  waits only for work on the whole working folder.
* *Import CAD Folder…* holds the upload lane while it imports: a check-in
  asked for meanwhile waits for it (and the other way round), so *Cancel* in
  the check-in dialog always stops its own upload.

**Check out** takes the lock at the click, also when its task has to wait:
only the Get of the files waits for its turn. If someone else holds the
revision, the task leaves the list with the reason and a message says so.
A task that has waited looks again when its turn comes: *Add files…* checks
the check-out on the server, *Check in all* leaves out a check-out that was
cancelled meanwhile, and a check-in dialog does not open for a revision that
is no longer checked out to you.

The check-in dialog holds its revision from the click: it opens once the
tasks of the revision before it have ended, so it lists the files as they
are then, and a Get or *Discard changes* of that revision asked for
meanwhile waits until the check-in has ended. While it creates items for new
files or uploads, the dialog cannot be closed beside its buttons; *Cancel*
while the items are made keeps them and does not start the check-in. An open
dialog does not stop the background check of the working folder.

**Clicked twice.** A task that waits or runs already is not added a second
time – its line flashes instead. Pressing a button three times does what one
press does.

**Working folder, sign-out, server.** Changing the working folder, signing
out and switching the server or the account wait until the tasks before
them have ended (the list shows the change waiting), then happen; tasks
still waiting are not run – they were meant for the old folder or account –
and the list says so. The update window does not replace the app while a
task waits or runs.

## How files appear on your computer

There is **one working folder per project group**, and inside it the files
sit in the **same folders as in the original CAD tree** – one copy of each
file. The revision is information TeamCraft keeps about the file, not a
folder level:

```text
Documents/TeamCraft/                     ← the workspace (Settings → Workspace)
├── ROVER/                               ← project group
│   ├── chassis/
│   │   ├── chassis.asm                  ← ASM-000001 rev. B, checked out by you (writable)
│   │   └── brackets/
│   │       ├── bracket.prt              ← PRT-000001 rev. A (read-only)
│   │       └── bracket.step             ← new STEP export next to it
│   └── drawings/
│       └── chassis.drw
├── LANDER/
│   └── …
└── .teamcraft/
    ├── state.json                       ← per file: item, revision, file id, version, SHA-256, checked out
    └── migration.log                    ← what the move from the old layout did
```

The folder of a file is stored with it on the server (*Folder* on the
revision page, `folder` in the API). The folder import sets it from the
scanned tree; uploads without a folder put new files into the item's folder
(chosen in *New*, the top of the group by default), and a file keeps its
folder when new versions arrive. While a revision is checked out, the
revision page can move a file to another folder.

**Umlauts and accents.** macOS hands out file names *decomposed* (Unicode
NFD: `a` followed by a combining diaeresis for `ä`), Windows and the CAD
programs there write them *composed* (NFC). The two look the same, but on
Windows and Linux they are different files, and an assembly saved on Windows
does not find a part whose name came through a Mac. TeamCraft therefore keeps
every file and folder name composed: the server composes what it receives,
the folder import and the working folder use composed names on every system,
and a file an older app version wrote under a decomposed name is renamed at
the next Get or when the Workspace tab looks at it.

**Files open in SolidCraft.** While SolidCraft has a design of the working
folder open, the Workspace tab marks it *Open in SolidCraft* and names the
computer and user (from the lock file SolidCraft keeps next to the design;
locks not refreshed for three minutes are ignored). The check-in dialog warns
about such files: changes not saved in SolidCraft are not checked in. You can
check in anyway.

**TeamCraft inside SolidCraft.** The TeamCraft plugin for SolidCraft
(`plugins/solidcraft`) shows a design's TeamCraft item, checks it before
check-in and links it to an item – offline, from the design itself. With the
desktop app running it also shows the live state (*TeamCraft live status*:
checked out by whom, local changes, whether the app reaches the server) and
sends requests to the app: *Check out in TeamCraft*, *Check in with
TeamCraft*, *Open in TeamCraft*. SolidCraft plugins have no network, so the
two share the folder `.teamcraft/solidcraft` in your working folder; grant it
to the plugin as `teamcraft` (reading and writing) when you install it. The
app asks before a check-out the plugin requests and opens its usual check-in
dialog for a check-in – a request never acts on its own. When the app is not
running, the plugin says so and shows what the app knew when it last ran; a
request waits 10 minutes for the app to start.

**Read-only rule.** Files you have **not** checked out are read-only on disk (the read-only attribute on Windows, no
write permission on Linux and macOS).
CAD programs then open them read-only, and nobody edits a file that cannot be
checked in. *Check out* makes the files of the revision writable; *Check in*
uploads the changed ones and makes them read-only again; *Cancel check-out*
does the same without uploading. Files you changed are never made read-only
or overwritten by TeamCraft.

**Check-out of an assembly.** The lock is taken on the assembly only; its
structure is then fetched like *Get* does under the *latest* rule, in the same
progress dialog. Per file: missing – downloaded read-only; up to date –
skipped; an unchanged older copy – updated; changed here, checked out by you,
or a different file at the same place – kept untouched and listed (*kept – your
local changes*, *name clash*). Cancelling leaves no partial file. **Add files.** *Add files…* (Files section and *More
▾* of a revision) takes
files from a file picker, checks the revision out first if you have not,
and **copies** them into its working folder – the originals are never moved
or changed, and the copy can be saved also when the original is read-only. New files go into the revision's main folder (for a revision
without files yet: the item's folder) or a sub-folder of it. A file with the name of an existing file becomes its next version and
asks first (unticked files are not added). The copies appear as *new*
files in *Check in…* – also files with an unrelated name, which TeamCraft
remembers in `.teamcraft/added.json` until they are checked in – or tick *Check in now*. The Files section explains why
the button is disabled:
checked out by someone else (add after check-in), in review, or released (frozen: *Revise* and add the files to the new
revision).

**Drop files.** Drag CAD files from Explorer, Finder or your file manager
onto the window. A frame shows what the drop does before you let go:

* on an open revision tab that you have checked out, or that *Add files…*
  would check out for you, the files go into *Add files…* (with the same
  dialog, sub-folder and confirmations as picked files);
* anywhere else (the start page, a change, a request) the drop opens
  *New item* with the files already chosen – name, type, group and folder
  follow from them like from picked files, and the duplicate check runs;
* a revision that takes no files (released, in review, checked out by
  someone else) refuses the drop with the same reason the Files section
  gives, and so does the app for viewers and for editors without a project
  group to create items in. While a dialog is open, close it first.

Only files are taken: dropped folders are skipped, with a note. The files
are copied, never moved, and nothing in the working folder is overwritten
without asking – a drop has exactly the checks of the file dialog. Tabs are
still reordered by dragging them.

**Get.** *Get…* on a revision resolves its structure on the server – the
multi-level BOM with the revision rule you choose (*latest*: the newest
revision of every part, also in work; *released*: the newest released
revision) plus the items whose files its CAD files reference (an assembly
names its parts, a drawing its model) – and downloads **only what is
missing or outdated**, compared by SHA-256. Every file is checked against
its SHA-256 after the download and recorded at once, so a Get that was
cancelled or interrupted continues where it stopped – also inside a large file:
the bytes already received stay next to the file (`<name>.<sha>.teamcraft-download`, ignored by the working folder), the
next
Get asks the server only for the rest and checks the SHA-256 of the whole
file before it puts it in place. A file that changed on the server
meanwhile is downloaded completely again. The status bar and the
[Tasks](#tasks) list show the progress with a *Stop* button.

**Nothing is overwritten.**

* A file you changed locally is kept (and listed) when the server has a
  newer version – *conflict* in the Workspace tab.
* Two items with a file of the same folder and name (`chassis/bolt.prt` in
  two items) cannot share one place: the second is reported as a **name
  clash** and not downloaded. Give one of them another folder on the
  revision page. The same holds when the file already on your disk belongs
  to the other item and has the same content: it stays that item's file.
  (*Save as…* puts its copy into a sub-folder, see
  [Save As](vault.md#favorites-saved-searches-save-as).)
* A file in the way that did not come from TeamCraft is reported the same
  way. In the Workspace tab it is *Modified*. The check-in dialog names it:
  its version is unknown, so the check-in replaces the server version without
  the check for conflicts.

**Why not the browser?** A browser download saves single files into the
Downloads folder: no folder structure, so the CAD program cannot find the
parts of an assembly; no record of which version a file is, so changes
cannot be checked in safely; and no read-only protection. Browser downloads
are fine for one file or for looking at something – CAD work goes through
the desktop working folder. *Pack and Go* (ZIP) is for sending a structure
to someone outside TeamCraft: after the save dialog a progress dialog shows
how much has arrived, and **Cancel** stops it – also while the server is
still packing. The ZIP is written under a temporary name next to the target
and renamed only when it is complete, so a cancelled or failed Pack and Go
never leaves a half ZIP behind.

**Moving an older workspace.** Earlier versions of the app kept one folder
per revision, `<group>/<item>/<revision>/` (and before that
`<item>/<revision>/`). After the sign-in the app finds these folders and
offers to move the files to their places in the new layout. Files whose
place is already taken by a different file, and older revisions of an item
whose newer revision takes the place, stay where they are; files you
changed are moved first. Identical copies are removed, emptied old folders
too, and every step is written to `.teamcraft/migration.log`.

## Getting started

After the **first sign-in** the app opens a short wizard, *Getting
started*; *Help → Getting Started…* opens it again at any time. It has one
job: bring you to a real assembly of your project group, with *Check out
and open* in front of you. A line at the top says which server and account
you are connected with (change them in *Settings → Account*). It has at
most three steps:

1. **Where your files go** – your CAD files live in the working folder,
   each project group in its own folder
   (`<working folder>/<group>/<folder>/<file>`). *Change…* picks another
   folder (the same setting as *Settings → Workspace*), *Open folder* shows
   it in the file manager – only once the folder exists; before that the
   button is off and a line says that the first *Get* or check-out creates
   it. Below, one line names the CAD programs found on
   this computer – or says that none was found and you can still open files
   yourself from the working folder. Skipped when your organization set
   where working folders go ([Managed computers](#managed-computers)) or a
   *Get* already used the folder; the header then shows the folder.
2. **Your project group** – with several groups: *Which group do you work in
   first?*, one row per group with its default CAD program and *already in
   your working folder* where that is so. Skipped with exactly one group.
   **Without a group** this is the last step: CAD editors get *Create a
   project group* (the wizard closes and *Projects → New* opens), viewers
   *Copy user name* to send to a group manager who adds them.
3. **Your first assembly** – what *Check out and open* will do: lock the
   assembly, copy it with its parts into `<working folder>/<group>/` and
   open it in the group's CAD program – for files of that program the same
   rule as the chip next to *Check out and open* (a STEP or other neutral
   file opens as the chip of its tab says): the group's version when it is installed,
   else the newest installed version (the line then says that the group's
   version is missing), else *not installed on this computer*. Below, up
   to five assemblies of the group – top-level ones that are **in work** and
   free, the largest first – with their picture and **Show** *number*. A
   released, in-review or checked-out assembly is not offered (one you hold
   already is in your worklist); when none is free and in work, the step
   says so – open one in *Files* and revise it to work on it. An empty group shows *Import CAD folder…* and
   *New item* (see [Empty views](#empty-views)); a viewer reads that
   *Get…* copies an item with its parts and gets the group's assemblies in
   any state, with no check-out promise. A link leads to
   how a group sets up its CAD programs
   ([Set up CAD programs](../admin/cad-setup.md)).

**Show** *number* makes that group your active one, closes the wizard and
opens the revision tab of the assembly, where – for a CAD editor – **Check
out and open** is the highlighted next step: your next click is real work. *Finish and show
<group> in Files* instead makes the group active and shows its files in the
navigator (*Files*). The group you pick in step 2 only counts with one of
these clicks: *Back* and *Don't show again* change nothing.

The wizard **creates no file or folder**, gets and checks out nothing and
writes nothing to the server; it is the same whichever CAD program you use.
It stores only that you finished it (or chose *Don't show again*) – **per
saved connection**, so a second server or account offers it once more – the
working folder if you pick one with *Change…*, and the active group. Other
preferences stay as they are: *Finish and show <group> in Files* switches the
navigator to *Files* for this run only. It does not open by itself for an
app that starts already signed in (an update, a reload), nor for an account
that already has check-outs or has checked in (or uploaded) a file on that
server before (a new computer, an expired sign-in). The update
notice, the *Support us* tag and the keychain warning wait until it is
closed; the question to move a workspace of the old layout comes first.

**The card on Home.** If you close the wizard with *Don't show again*, Home
shows a *Getting started* card above the counts instead: the same three
steps, each with a mark and a word – *done*, *to do*, *begun* or
*skipped* – and one line on what it still needs. The steps tick by
themselves as you work:

* **Where your files go** – once the working folder exists, your
  organization set it, or a *Get* or a check-out of yours used it;
* **Your project group** – once one of your groups is in the working
  folder: fetched with *Get…* under *Projects*, or through a check-out of
  yours in it. Without a group the step says how to get one (CAD editors
  create one, viewers ask a group manager, with their user name);
* **Your first assembly** – *begun* with a check-out of yours (the line is
  the daily-loop tip: save in your CAD program, then *Check in…*), done with
  your first check-in. That is the end of the loop and ticks all three
  steps. Viewers cannot check out: for them the step is skipped, and their
  card is done with the first two.

When every step is ticked, the card says so once and does not come back on
this connection; a loop finished before or elsewhere (another computer, the
web UI) ends it without a card. *Open Getting started…* opens the wizard, as
*Help → Getting Started…* does – finishing it ends the card too. *Hide*
removes the card for this connection; the wizard stays in the Help menu.
The card reads only what the app already knows (the working folder, the
groups fetched into it, your groups, your check-outs and whether you have
checked in before – `GET /worklist`) and stores only the same *finished*
mark as the wizard, per saved connection; it writes nothing to the server.

**The daily loop, where it happens.** While a revision's next step is
*Check out and open*, *Open in CAD* or *Check in…*, its tab shows one tip: a
check-out only locks it – *Cancel check-out* undoes it without a new
version; save in your CAD program as usual, then *Check in…* there or in
your worklist. After your first check-in or cancelled check-out the tip
goes, and one line says *This is your daily loop* (once per computer).

## Empty views

An empty list says what to do next, and the answer depends on your role
(#423):

* **No project group yet** – CAD editors get *Create a project group* (you
  become its manager and add the others); viewers are asked to have a
  manager of a group add them.
* **An empty project group** in *Files* (*Files*, *All items* and
  *Structure*) – *Import CAD folder…* and *New item*, for CAD editors who may
  create items in the group; CAD editors who are not members of it are asked
  to have a manager of the group add them; viewers learn that the group's CAD
  editors add the items.
* **New on this computer** in the worklist without suggestions – *Get…*
  copies the files of a project group into your working folder; the dialog
  starts with the active group ticked.
* **Checked out by me**, **Waiting for my review** and **My open changes**
  say in one line how work gets there – in the worklist, where an empty
  section is one line that opens this explanation (#513).
* A **viewer account** sees a note at the top of the worklist and of the
  *Home* tab: editing –
  items, check-outs, changes – needs the CAD editor role; ask an
  administrator of the server.

An empty working folder on a revision tells the holder of the check-out to
save the CAD files there and check them in, tells who may check the revision
out to do so, and everyone else only that it has no files yet.

The texts follow *Settings → Language*.

## Install or run it

The installers of every version are on the
[Releases page](https://github.com/WARR-eV/TeamCraft/releases) (see *Download* in the README for the file of each
system). The macOS installer is paused since 0.2.17 (no macOS runner was available for
0.2.16): on a Mac, build the app from source. From source:

```sh
cd desktop
cargo run            # Linux needs the WebKitGTK development packages
```

The platform guides list the system packages.

## Try TeamCraft on this computer

The downloads **with local server** (Windows x64 `-setup.exe`, macOS `.dmg`,
Linux `.AppImage`, named `TeamCraft-with-local-server_…`) also contain the
server, as `teamcraft-server`, and PostgreSQL's programs. They install **TeamCraft Local**, an app of its own
(identifier
`io.github.rudalabs.teamcraft.local`, own settings folder and keychain entry)
next to the desktop app, which keeps its own server and sign-in. With no
server configured – its first start – TeamCraft Local starts the local server
by itself; later its connect screen offers **Try TeamCraft on this
computer** below the server address:

1. The app starts `teamcraft-server local` – a private PostgreSQL cluster and
   the server, both only on `127.0.0.1` – and waits until it is ready (the
   first start creates the database).
2. The server's address `http://127.0.0.1:<port>` becomes the app's server,
   and the browser sign-in opens. On the first start the browser shows *Create the administrator*; afterwards it
   continues to the confirmation of
   the app's sign-in.
3. While the local server is the configured server, the app starts it again
   at every launch (the splash says *Starting the local TeamCraft server …*).
   It keeps the port, so the address and the token stay the same; if another
   program took the port meanwhile, the app picks a free one and follows.

The server stops when the app ends – also when it crashes: the app keeps a
pipe to the server's standard input open, and the server shuts itself and
PostgreSQL down when it closes. Its output goes to `local-server.log` in the
app's settings folder; the data is in the per-user data folder shared with
`teamcraft local` – see [Try it on your computer](local-server.md). The
regular installers do not show the button.

## Update notice

Once an hour at most, the app asks GitHub for the latest TeamCraft release. If
it is newer than your version, the status bar shows a green pill *TeamCraft
x.y.z is available* (the tooltip names the version you have). A click opens
the **update window** with the release notes and:

* **What your server needs:** when this app or the offered version does not
  fit the server you are connected to (before 1.0 app and server must share
  the first two numbers of the version, 0.3.x with 0.3.x), the window names
  the desktop version the server needs – *Your server runs 0.3.0 and needs
  TeamCraft Desktop 0.3.x* – and whether the update is it. When this app
  fits the server and the update does not, it says so and to keep this
  version until the administrator upgrades the server. The same version
  is named in the notice after connecting to a server that does not fit.

* **Update now** (Windows installers and portable zip, macOS, AppImage):
  downloads the file for your installation into your Downloads
  folder and checks it against the release's published checksums
  (`SHA256SUMS.txt`); once the project signs its releases, the list must also
  carry a valid signature for that release. A file that does not match is deleted and nothing
  changes. A Windows installer then starts after you confirm – TeamCraft
  closes, your working folder, sign-in and settings stay; on macOS the disk
  image opens and you drag TeamCraft to *Applications*. The Windows portable
  zip and the AppImage replace your copy in place after you confirm
  (*Replace and restart*): the new version goes into the app's folder, the
  old files are removed at the next start, and TeamCraft restarts (#466).
  Only a folder unpacked from the portable zip is updated in place (it holds
  the zip's `README.txt` or `.teamcraft-portable`); for a `TeamCraft.exe`
  copied somewhere else, or an MSI installed into a folder of your choice,
  the window has no *Update now* – it says to download the new version from
  the release page (*Release page*). A `README.txt` or `LICENSE.txt`
  of your own next to the app is left alone, and only the files the update
  moved aside are removed at the next start. A
  folder the app may not write into, or any other failure, changes nothing –
  the window says why and *Show the file* shows the verified download. If
  the files were replaced but the new version does not start, the window
  says so and offers *Restart now* and *Close TeamCraft* – also when you
  open it again – never a second download. Installed with Flatpak or a
  `.deb`/`.rpm` package, the window names the package-manager way instead.
  Not while a check-in, park, upload, Get or check-out, *Get project
  groups*, folder import, *Add files…*, the move of the workspace or Pack
  and Go runs – also one started from *Local changes* or *Check in all*.
* When the offered version does not fit your server, *Update now* asks
  first (*Update anyway?*), and the release button reads **All releases**:
  it opens the list of releases, where you find the version your server
  needs.
* **Skip this version** (or *×* in the status bar): no notice until a newer
  version.
* **Remind me later**: the notice comes back in three days.
* **Release page**: the release on GitHub in your browser.

Closing a confirmation (*Replace and restart?*, *Close TeamCraft and
install?*) with *Esc* or a click beside it counts as *Not now*; *Esc* closes
only the dialog on top.

*Help → Check for Updates…* asks at once – also when the regular check is off –
and says whether you are up to date. A tester's release candidate is told
about the next candidate of the same version (0.3.0-rc.1 → 0.3.0-rc.2);
versions are compared by Semantic Versioning, build metadata (`+…`) never
counts. *Settings → Updates* switches the regular
check off (for example on computers without internet access).

## Support us on Ko-fi

TeamCraft is free software, developed by a non-profit association. Once per
start of the app, the status bar shows a small orange **Support us on Ko-fi**
pill. When the update notice shows too, the two pills sit side by side; in a
narrow window the workspace path shortens first, then the pill labels end in
an ellipsis – they never overlap.
A click opens the association's Ko-fi page (`https://ko-fi.com/warr_ev`) in
your browser and hides the pill; *×* only hides it. It does not come back
until the app starts again – reconnecting or switching server does not show
it again. Nothing is loaded from ko-fi.com inside the app and nothing is
sent or counted; only your click opens the page.

*Settings → Support TeamCraft* switches the tag off for good on this
computer. On a managed computer your organization may have switched it off
(or on) with the `ShowDonateTag` policy; the switch then shows *Set by your
organization*.

## Report a problem

Every error message has a **Report…** link – the messages at the bottom,
the errors in a dialog, and the errors shown in place: a list or tab that
could not be loaded, the new-item file check, *No BOM lines found* in the BOM
import preview, the error on the 3D view (also when the model cannot be read
or the graphics memory runs out), the problems of *Check in all*, of a Get, of
*Get project groups* and of a CAD folder import, errors of the *Agent* view and
of the settings, and the connect screen. These
errors are also among the session's error messages a later report can add –
each once, even when the list showing it is drawn again. Where a view, a
list or a tab could not be loaded, **Try again** next to the error loads it once
more. Escape in the report
dialog closes only the report, not the dialog it was opened from. *Help →
Report a Problem…* opens the same dialog without one. It shows the report before anything
leaves the app: a title (what you did and the error), the action, its key
inputs, the error and the versions; add what
you were trying to do (left out if empty) and, if you like, the error
messages of this session. Your home folder, server addresses and tokens are
removed. Edit the text as you like, then:

* *Open issue form* opens a new issue at the TeamCraft repository on GitHub –
  or your help desk's form, if *Settings → Report problems to* names one (or
  your organization set one with the `ReportUrl` policy). A
  long report is cut in the link and copied to the clipboard in full;
* *Copy report* puts it on the clipboard;
* *Save report…* writes it to a file (both work without a network).

### Attaching the affected file

*Attach the affected file* is off until you tick it. It offers only files of
your own check-outs that are in the working folder (when the report comes from
an error that names one of them, that one is preselected). Ticked, the dialog
shows the file's name, size, item, revision and place, and warns that the file
leaves your organisation once it is attached: its content is sent as it is,
nothing is removed from it. The report then names the file and its size.
*Save report…* copies the file into a new folder beside the report
(`<report name>-files`); GitHub's issue form takes no attachment from a link, so
you add that file to the issue yourself. *Open issue form* and *Copy report*
never send or copy the file.

The app takes no screenshot: attach one made with your system's own tool if it
helps, after checking what it shows.

The key inputs are what the action worked on, for example the project group,
item number and revision of a check-out or check-in, the names of the ticked
files, the file and format of a 3D preview, or the file name and options of a
BOM or folder import, the number and status of a change order or change
request with the reviewer or decision, or the name and new value of a setting
that could not be saved. They are names and short values only: a path is
reduced to the file name, and file contents, item names, descriptions and
BOM lines are never included.

The web UI's pages for server errors have *Details for a bug report* with
*Copy details* (status, message, page, time, version and the request id); a
page that was not found has none – a missing or hidden object is no bug. The
request id is also in the server log, so your administrator can find the
error there.

## Usage report

Once a day of use, the app sends your TeamCraft server an anonymous report of
the day before: a random id of this installation, the app version, system,
package type, the minutes the window was in front, and how often fixed
actions were used (check-out, check-in, cancel check-out, get files, open in
CAD, 3D preview, BOM and folder imports, new items, releases, searches and
assistant questions, STEP exports per CAD program) – never names,
numbers, paths, search terms or anything you type, and not who you are.
*Settings → Privacy → Show what is sent* shows the exact report, and *Send an
anonymous usage report* switches it off: nothing is then counted, kept or
sent, the counts not sent yet are deleted, and *Show what is sent* says that
the report is switched off (#473). *Reset id* under *Show
what is sent* makes a new random installation id. With `DO_NOT_TRACK` or
`TEAMCRAFT_NO_TELEMETRY` set (to anything but `0`, `false`, `no`, `off`) in the
computer's environment the report is always off. If your organisation
set the `UsageStatistics` policy, the switch shows *Set by your organization*.
The report stays with your organisation; your administrator decides whether the server
shares a summary with the TeamCraft developers (off unless they turn it on) –
see [Privacy](../admin/privacy.md).

## Crash reports

When the app crashes – a panic in the app, an uncaught error in its user
interface, or a session that ended without closing normally (for example the
web view crashed, the app hung and was force-quit, or the computer lost
power) – it writes a report into the `crash-reports` folder of its settings
directory. Before the report is written, the home folder (and with it your
user name), server addresses and sign-in tokens are removed. The report names
the version of the app and of the server it was connected to (for a session
that ended unexpectedly: the server of that session), and holds no item data
and no files.

At the next start a dialog shows the whole report:

* *Report on GitHub…* opens a new issue at the TeamCraft repository in your
  browser, prefilled with the report. You read it, add what you were doing,
  and submit it yourself; a GitHub account is needed. The full text is also
  copied to the clipboard, in case the link had to shorten it.
* *Copy* puts the report on the clipboard, for example for an e-mail.
* *Delete report* removes it without sharing.

Nothing is ever sent without that choice. Closing the dialog keeps the report
for the next start. *Don't ask again* (or *Settings → Crash reports*) stops
the question; the reports then stay on the computer only. Background and the
alternatives that were considered: [Crash reports from the desktop
app](../research/crash-reporting.md).

## Managed computers

On a computer your IT department manages, some settings can be fixed by
*policies* (see [Deploying the desktop app](../admin/desktop-deployment.md)):
the server, the update check, the question after a crash, the default
working folder and the *Support us on Ko-fi* tag. *Settings* then shows *Managed by …* at the top, and a fixed
setting is marked **Set by your organization** and cannot be changed. With a
fixed server, the connect screen shows that server only, *Switch server…* is
hidden and saved connections to other servers cannot be switched to.
