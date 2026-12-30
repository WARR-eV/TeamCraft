# Changelog

All notable changes to TeamCraft are recorded in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and the version numbers follow [Semantic Versioning](https://semver.org/).
While the version is `0.x`, any release may contain breaking changes. The
policy for supported versions is in the
[support policy](https://warr-ev.github.io/TeamCraft/admin/support-policy.html).

TeamCraft has no stable release yet. The project status is work in progress:
see the notices in the README.

## [Unreleased]

### Added

- **Problem report: attach the affected file** (#470). *Report a problem* can
  take one file of your own check-outs along: off until ticked, shown with name,
  size and a warning that it leaves the organisation; *Save report…* copies it
  into a new folder beside the report. The app takes no screenshot.
- *Settings → Privacy → Show what is sent* has **Reset id**, a new random
  installation id (#383).
- **Desktop app: the update download can check a signature of the release's
  checksum list** (#467). With a public key in `desktop/release-key.pub` the app
  installs only a release whose `SHA256SUMS.txt` carries a valid Ed25519
  signature naming that release (`SHA256SUMS.txt.sig`); the release workflow
  signs when the secret `RELEASE_SIGNING_KEY` exists. **No key is set yet:**
  releases are unsigned and the app behaves as before.
- **Desktop app: a file deleted on the server is no longer invisible** (#716).
  Its copy in the working folder is listed as *Deleted on the server* in the
  *Workspace* tab, in *Local changes* and in the check-in dialog. *Delete
  locally* removes an unchanged copy and moves a changed one to
  `.teamcraft/recovered/<date>`; *Add again* uploads it once more and is never
  ticked by itself. *Check in all* names the changed ones.
- **Desktop app: components per model state** (#654). Below the BOM, the
  *Structure* tab of a revision with an Inventor assembly of several model
  states lists what the CAD file places in a chosen state, with quantities and
  the model state of each component; a sub-assembly opens in the state it is
  placed in. Read-only: the stored BOM does not change.
- **Desktop app: policy to require the Inventor add-in** (#433). With
  `CadAddinsRequired` = 1 the app installs and updates the add-in it carries
  when it starts while Inventor is closed, and *Settings → CAD add-ins* offers
  no *Remove*. ADMX/ADML, the macOS profile and the Linux example have the new
  setting. The released installers do not carry the add-in yet, so there it
  does nothing so far. Not tried on a computer with Inventor.
- **Need-to-know groups, first part** (#438). When somebody else resets a
  member's password or changes a member's e-mail address, or a manager or
  member is added, removed, demoted or gets another end date, the managers of
  a group with a need-to-know policy get an access alert; the old e-mail
  address is told about its replacement. Database migration 0085.
- `TEAMCRAFT_LOG_ROUTE_TEMPLATES=true`: the request log names the route, not
  item numbers or file ids (#438).
- `TEAMCRAFT_WEBHOOK_SECRET_KEY`: webhook secrets created or rotated with it are
  stored encrypted; secrets stored before keep working (#659).
- **3D preview of IGES files** (`.igs`, `.iges`, #372): an own pure-Rust reader
  of the fixed ASCII form – B-rep solids, trimmed and bounded surfaces, analytic
  and B-spline surfaces, colours, units and subfigures. Faces that are not read
  are counted in the viewer; IGES files get a rendered thumbnail and can serve
  as geometry for the mass properties. Checked against the IGES 5.3
  specification, B-rep solids written with OpenCASCADE and a SolidWorks 2010
  export. The names of parts are not shown. The full-text search now finds the
  names inside IGES files.
- **3D preview of KiCad boards** (`.kicad_pcb`, and from the `.kicad_pro` of the
  same name, #374): the board from its `Edge.Cuts` outline with cut-outs and
  drilled pad holes, the STEP and VRML models of the footprints of the same
  revision (or found by file name) placed on it, and a note on what is not
  shown. VRML 2.0 files (`.wrl`) have a 3D preview too, and the 3D models of a
  board are listed under *Found in the CAD files*. No copper or silkscreen
  layers yet.
- **2D preview of Gerber and drill files with a board view** (#375): Gerber
  layers (RS-274X, X2, X3) and Excellon drill files in a zoomable view with
  thumbnail, and a board view of a revision that stacks them with layer
  switches, board size, copper layers, hole and slot counts
  (`GET /api/v1/files/{id}/drawing`, `/file-versions/{id}/drawing`,
  `/revisions/{id}/board`). Common Gerber extensions (`.gtl`, `.gbl`, `.gts`, …,
  `.gm1`, `.gko`) are now recognised. Checked with a KiCad 7 board only.
- **2D preview of DXF drawings** (part of #376): ASCII and binary DXF files in
  the same view with layer switches, in the browser (*2D view*) and the desktop
  app (*2D viewer*), and as a thumbnail. The size in millimetres and, for flat
  parts with closed contours, the area inside the outer contour and the cut
  length are shown only when they are certain. Not yet tried with a flat
  pattern of a CAD program.
- **3D viewer: a 3D mouse (6-axis controller) moves the view** (#380) – in
  browsers with WebHID (*Connect 3D mouse*) and in the desktop app on Windows
  (WebHID) and Linux (hidraw, needs a udev rule), not yet on macOS. Settings per
  user (web: *Account → 3D mouse*, desktop: *Settings → 3D mouse*): speed,
  direction and speed per axis, turning around the view centre or the point of
  the model, no zoom through the model; buttons for *Fit* and the standard
  views. **Built from public descriptions of the devices, not yet tried with a
  real one.** Database migration 0086.
- **The web pages in German** (#475). They follow the chosen language (English
  and German), including status, type and role words and the fixed choices of
  lists. Texts that `static/app.js` and `live.js` put into a page, some
  sentences written by the server and the views of the desktop app are still
  English.
- **Error messages in German** (#476, #477, part of #379): the error messages of
  the web UI (red messages, form errors, error pages), of TeamCraft Desktop for
  answers of the server, and of the REST API (`Accept-Language`) follow the
  chosen language. Status, error codes and field names are unchanged, and so
  are audit records, MCP answers and the warnings inside import and mass
  reports. A message without a translation stays English.

### Changed

- **Desktop app: a file another program holds no longer stops the *Workspace*
  tab** (#683). It is listed as *In use*, the other files stay usable and a
  *Get* skips it. While there is one, only *Park* is possible, and *Check in
  all* leaves that check-out checked out.
- **The server process no longer parses uploaded files itself** (#659). The
  search text, the name of a STEP export, the properties of SolidCraft designs,
  embedded thumbnails, BOM imports from STEP, SolidCraft and CSV files and
  assembly structures are read in the confined `parse-file` child, with memory
  and time limits.
- A download of a part of a file (`Range`) checks the stored content once
  before it answers, and again when the stored file changed; changed content is
  refused and audited (#659).
- The error webhook (`MATTERMOST_ERROR_WEBHOOK`) sends only the kind of error
  and the request id, no longer the error text (#438).

### Fixed

- **Change requests: repeating *Create change order* leaves no empty drafts**
  (#679). When nothing could be taken over and an open change order is linked
  already, the call answers 409 and names it, also for calls at the same time.
- **Expanded BOM:** a line whose total mass or cost is too large for a number
  is marked incomplete (values stored before the upper limit) (#678).
- ***Save as…* no longer puts two items on one place in the working folder**
  (#713). With files, and in the source's project group, the copy goes into a
  sub-folder named after the new item number; the file names stay. The desktop
  *Get* reports a copy of another item's file as a name clash also when the
  content is the same, as the *Workspace* tab does.
- ***Save as…* keeps the mass settings** (#725): the density override, and with
  the files the length unit, the units shown and the geometry file. Measured
  mass, centre of gravity and inertia are not copied.
- The desktop app obeys `DO_NOT_TRACK` and `TEAMCRAFT_NO_TELEMETRY`: the usage
  report is then off (#383).
- *Report…* is now also offered on the errors of the connect screen, the *Agent*
  view, the settings, the results of a *Get*, of *Get project groups* and of a
  CAD folder import, and on a few more that are shown in place (#381).
- *Report a problem* shows its text at once, without waiting for the server
  (#381).
- **Live updates: a step of a change order** (submit, withdraw, rejection,
  reopen, cancel, release) reaches open revision pages and tabs and the CAD
  add-in panel at once (#603). The live feed names the revisions of the change
  too, not only the change order.
- Desktop app: the *Home* tab fills its counts and recent activity again while it
  is shown, and the worklist follows trash requests and acknowledged dependents
  of others (#603).
- Desktop *Settings → Updates* no longer says that the app never downloads or
  installs anything (the update window does, after a click).
- **Desktop app: *Check in all* also names the new file that a missing one may
  have been renamed to** (#691), and *Check in…* looks for new files at that
  moment instead of using the last scan in the background.
- **Desktop app: a sign-in that expires while a dialog is open** (#687). The
  dialog no longer covers the sign-in: it is put aside with what was typed and
  comes back after signing in again as the same user.
- **Desktop app: a click beside a dialog no longer discards what was typed**
  (#689). *Esc* with changed fields asks *Discard what you typed?* first.
  Dialogs that only show something close as before.
- Files, thumbnails, previews and exports of restricted project groups are sent
  with `Cache-Control: private, no-store` (#438).
- Desktop app: *Open in CAD* refuses files the system would run (scripts,
  programs), as *Open* did (#659).

### Security

- Desktop app on Linux: `zbus` 5.19.2 and `zvariant` 5.15.2 fix
  RUSTSEC-2026-0724, RUSTSEC-2026-0740 and RUSTSEC-2026-0741 (a message on the
  D-Bus session bus cuts the app off from the bus, fills its memory or ends it)
  for *Show in folder*. The keychain access still needs `zbus` 4, which gets no
  fix: `deny.toml` ignores the three advisories for it with the reason, and the
  threat model accepts them – only the user's own programs reach that bus.

### Documentation

- **Live demo runbook: moving a demo to the next release.** The installer
  writes the newest release into `.env` when no `--version` is given, and the
  nightly `demo.sh update` only pulls that version again, so such a demo never
  reaches a new release by itself. The runbook now shows the step: the
  installer of a checkout of the new tag with `--version`, the new `demo.sh`,
  then `demo.sh reseed`. It also says that a demo set up before 0.3.2 still
  runs the image of its first day (its cron line runs `reset`, which never
  pulls), needs the new `demo.sh` and the cron line switched to `update`, and
  gets `TEAMCRAFT_TRUSTED_PROXIES` from the installer.
- The table of what is sent on the *Privacy* page is whole again (a row had
  slipped above the title).
- *Deploying the desktop app*: where IT copies the Inventor add-in for all users
  of a computer (not tried yet).
- The add-in guide and the research pages no longer say that the model states
  of Inventor files are not read; the page *Model states and design views of
  Inventor files* names what the synthetic tests prove and what is left.
- *Permissions*: setting up a need-to-know group and the accepted limits; threat
  model: the adversaries of need-to-know groups (#438).

## [0.4.0] - 2026-12-27

0.4.0 is 0.3.2 with updated dependencies, among them MiniJinja 3 for the web
pages and zip 9.10. It has no new feature, no database migration and no new
setting, and the REST API is the same as in 0.3.2. As a new middle number it
starts the 0.4 series: a 0.3 desktop app and a 0.4 server show each other the
version notice (see *Mixed versions*), so upgrade the server first.

The installers do not contain the Inventor add-in; it is built from the source
on a computer with Inventor, unchanged since 0.3.2.

### Changed

- **Dependency updates** (#738 – #742): in the server MiniJinja 3.1 (the
  templates of the web pages), quick-xml 0.43, rust_xlsxwriter 0.106, zip
  9.10, tokio 1.55, rand 0.10.5, sha2 0.11.3 and libc 0.2.192; in the desktop
  app gethostname 1.1, tokio 1.55, rand 0.10.5 and libc 0.2.192.
- **CI: the desktop app is built on macOS only weekly and on *Run
  workflow*,** no longer for every pull request and push to `main`, like the
  macOS server build (#358). GitHub's hosted macOS arm64 runners were often
  not available: the job was cancelled after about 15 minutes in the queue
  ("The job was not acquired by Runner of type hosted even after multiple
  attempts") and turned the Desktop app check red without a fault in the code,
  which also held up the Dependabot merge. No macOS desktop installer is
  shipped since 0.2.17.

### Fixed

- `main` builds again after the dependency updates to zip 9.10 and MiniJinja 3
  (#738, #740). zip 9.10 deprecated `by_name_raw`; Fusion archives
  (`src/fusion.rs`) now use `get_raw_by_raw_name`, which reads the same
  still-compressed entry. MiniJinja 3 no longer takes any serde value as a
  page context: serde became the optional feature `serde`, which TeamCraft
  now turns on, and the pages pass their context as
  `minijinja::value::Serde` – the same conversion as before.

### Security

- Desktop app on Linux: RUSTSEC-2026-0724 (zbus 4 and 5 stop reading a D-Bus
  connection at a message header with an unknown field or flag) failed the
  `cargo deny` check of `desktop/Cargo.lock`. The app reaches D-Bus through
  keyring (Secret Service) and Tauri's opener (*Show in folder*), which have
  no release with a fixed zbus yet. The advisory is ignored with its reason in
  `deny.toml` and accepted in the threat model: only the user's own programs
  can reach the session bus, and the app then behaves as without a keychain.

### Mixed versions

- **This server, a 0.3 desktop app:** it works as against a 0.3.2 server, but
  shows the version notice once per server (0.3 and 0.4 differ; signing in
  stays possible). Its update window offers 0.4.0 and says that it fits the
  server. A 0.3.0 or 0.3.1 app lacks what 0.3.2 added (0.3.2, *Mixed
  versions*).
- **0.4.0 desktop app, a 0.3 server:** the same notice. Against a 0.3.2 server
  everything works; against 0.3.0 or 0.3.1 what needs the 0.3.2 server is
  missing, as for a 0.3.2 app.
- **A 0.3 desktop app on a 0.3 server** is offered 0.4.0 as an update with the
  advice to keep its version until the administrator upgrades the server.
- **Inventor add-in:** unchanged; the add-in of 0.3.2 works with the 0.4.0
  desktop app.

## [0.3.2] - 2026-12-24

0.3.2 is mostly about Autodesk Inventor: model states and design views in the
3D preview, parts in their colours, exact dimensions, STEP files without
Inventor and a new add-in, with many fixes of the desktop app. Unlike other
releases that raise only the last number, it has new features and three
database migrations (0082 to 0084): back up before the upgrade.

The installers do not contain the Inventor add-in; it is built from the source
on a computer with Inventor.

### Added

- **The 3D viewer of the desktop app names the components that may be shown
  in another model state**, with a link to each item
  (`GET /files/{id}/other-state`).
- **Model states and design views in the Graph tab of the desktop app.** Of an
  Inventor assembly the tab shows the components of the chosen model state with
  their number of instances, marks what the design view hides with a
  crossed-out eye, and names the state and view a component is placed in when
  they are not *[Primary]*. A click on a sub-assembly opens it in that state and
  view (`GET /files/{id}/components`).
- **The BOM says when it differs from the CAD file.** The revision and BOM
  pages show how many lines do, and for an Inventor assembly with model
  states which state the quantities are of. *Create BOM from CAD references*
  also lists lines the CAD file counts as 0, to remove by ticking them;
  nothing is changed on its own. A line of a part that other model states of
  an Inventor assembly use says so. The desktop app's *Quantities from CAD…*
  lists these lines too. The quantities are those stored with the
  files; Inventor assemblies are read again in the background after the
  update, and until then no line is changed or offered for removal.
- *Create BOM from CAD references* compares a part that has several lines by
  the line made from the CAD file, or without one by their sum, and changes
  only that line (before: one of the lines, chosen by chance). A check-in
  never changes a part with several lines.
- **Measuring shows in the model**: the face under the pointer lights up, the
  picked faces stay lit, and the distance of the two points (of parallel faces:
  of the faces) stands on a line in the view. Several measurements stay, each to
  copy or delete. Without a saved choice *Measure* shows two decimals (it showed
  none), and values from the CAD file as many as they have, up to three. No value has
  zeros at the end (15 mm, not 15.0000 mm). What the CAD file says about one picked face stands at the point.
  *Escape* drops the selection.
- **3D viewer display**: rounded faces are shaded smooth and sharp edges stay
  sharp. A list chooses *Shaded*, *Shaded with edges*, *Wireframe* or
  *Transparent*, and a second one the colours of the CAD file or a neutral one,
  where the preview has colours. The choice is kept per browser. In very large
  assemblies the parts with very many triangles for their size stay flat and
  without edges, as does a model the graphics card cannot take.
- **Inventor parts in their colour.** The 3D preview shows a part, alone or in
  an assembly, in the colour of its Inventor appearance, and bodies and single
  faces in a colour of their own, all read from the part's file. Not every face
  colour of an older Inventor release is found. Colours given in an
  assembly or in a design view, and images such as textures and decals are not
  read, so the preview can differ from Inventor. A part with a textured
  appearance (carbon fibre, steel) is shown in one colour that stands in for
  the image; other textures leave the part neutral.
- **Inventor parts as STEP files, without Inventor.** *Export STEP* in the 3D
  viewer (browser and desktop app) and `GET /api/v1/files/{id}/step` give an
  `.ipt` as a STEP file with its exact shape. The server reads the solid that
  Inventor stored in the file and compares it with the 3D preview first: when
  they differ, or the solid is not closed, you get the reason instead of a
  wrong file. A part that was not saved in its model state *[Primary]*, or that
  has the same body twice in one place, says so in a note and in the name of the
  file.
- **Exact dimensions in the 3D viewer.** In an Inventor part *Measure* names the
  diameter and length of a bore, the radius of a fillet, the distance of two
  faces or axes and the angle between them as they stand in the CAD file
  (browser and desktop app; `GET /api/v1/files/{id}/surfaces`). Every value says
  where it comes from: *from the CAD file* or *measured on the mesh*. The answer
  of the server also has the edges of the part with their exact length, radius
  and centre, and it is given for a single part of an assembly preview as well
  (`?part=` and `?key=`), only for the parts shown to who asks.
- Assembly previews: the server can leave out the part meshes a viewer already
  has (`X-Teamcraft-Have` on the mesh routes with `instances=1`), so that
  changing the design view or model state does not send the same parts again.
  The desktop app keeps up to 192 MB of part meshes in memory until it signs
  out.
- Desktop app: the time of each 3D preview load can be measured. With
  `localStorage.setItem("teamcraft-preview-timing", "1")` the app writes the
  steps (server, download, parsing, upload, first picture) to the console.
- **Testing builds say that they are one.** A server or desktop app built with
  `TEAMCRAFT_BUILD_LABEL` (a short text such as
  `Testing build, 24 Dec 2026, 15:10`) shows it beside the version number:
  the web footer, the app's left rail (*Testing*, the whole text in the
  tooltip), *About*, `teamcraft --version` and crash reports. `GET /api/v1`
  adds it as `build`. Version numbers, update checks and releases are
  unchanged.
- **Inventor model states** (#650, #654): the preview of an assembly shows the
  model state it was saved in – suppressed components are left out, every
  component has the state the assembly gives it – and the BOM from the CAD
  file counts the same (0 for a part that is placed but suppressed).
  `?model_state=` on the mesh routes shows another one; the design-views
  answer lists them, so *Open in…* of the desktop app offers them, and the
  3D viewer (browser and desktop app) has a list to switch between them. A part
  is drawn in the shape of its model state; where that may not be what is
  drawn, the viewer says so.
  Files already stored are read again in the background after the update.
- **Inventor add-in: Show states in the model** colors the parts of an
  assembly by their TeamCraft state (checked out by you, by others, outdated,
  not in TeamCraft), with a legend. The document is not changed.
- **Inventor add-in and desktop app: Place in Inventor** puts a part or
  assembly into the assembly you are editing. TeamCraft gets missing or
  outdated files first; nothing is checked out.
- **Inventor panel:** search by file name, number, name or who has it; a
  *Mine* tab; select a file's components in the model (double-click), open it
  or its drawing; shorter tooltips.
- **Inventor add-in: *Update properties*** writes item number, revision, name
  and project from TeamCraft into the iProperties of files you have checked
  out, after showing every change.
- **Inventor add-in: *Check assembly*** lists what will cause trouble at
  check-in (missing, unsaved, outdated or not checked-out files, duplicate or
  empty part numbers) and shows a parts list with quantities that can be
  copied into a spreadsheet.
- **Desktop app: outdated files are updated at the start.** When TeamCraft
  starts and the working folder holds outdated copies, it gets their latest
  versions by itself – only unchanged copies; modified files, conflicts and
  files changed without a check-out are never touched. Not in the run of the
  first sign-in. *Settings → Workspace* switches it off. The button for the
  same, now **Get all N outdated files**, stands prominently at the top of the
  worklist instead of inside *Local changes*.
- **Numbers and dates in the chosen language** (#477, part of #379): with
  German, the web UI and TeamCraft Desktop show a decimal comma (`1,5 KiB`,
  `0,125 kg`) and German dates (`24.12.2026`), also in the 3D viewer; lists
  of numbers are separated by `;`. Units stay as they are. Input fields, the
  API, CSV exports and stored texts (history, messages) keep the point and
  their format. Desktop quantities in the structure view and the graph now
  use the same number format as the tables.
- **Language of the web UI on your account (#476, #379):** *My account →
  Language* chooses English, German or *As the browser* (the default). A
  saved language goes before the browser's `Accept-Language`. The messages
  after an action in the web UI (*Saved …*, *Checked in …*, the summaries of
  *Check in all*, offboarding and season handover) are now English and
  German. Error messages and most pages are still English only. `GET
  /api/v1/me` gains `language`. Migration 0083 adds `users.language`.
- **Inventor add-in: a new user interface.** The ribbon tab **TeamCraft** has
  icons, three groups (*This file*, *Several files*, *View*) and tooltips
  that say why a button is grey, in Inventor's light or dark theme. The panel
  shows a card for the active document with the next step, and a searchable
  list of the open documents with what needs attention. *Check out several*
  lets you pick the files; *Check in all my files* takes all your check-outs,
  also files that are not open. A save leaves out files that are not checked out
  and says so in one message (*Options* turns this off). If that ends
  *Save All* early, the message offers to save the rest of your files. Files of
  an older Inventor release that are not yours are not rewritten. Newer versions
  fetched by TeamCraft are loaded again after you confirm.
- **CAD add-ins:** the TeamCraft window can now be asked from Inventor to
  check out several parts at once, to check in all your check-outs, to get the
  outdated files of what is open, and to add a new file to TeamCraft. Each one
  asks or opens its usual dialog first. After a Get or a new item, Inventor
  shows the new state at once. The dialogs never pile up: while one is open, the
  next request waits its turn, and the same one is shown once.
- **Desktop app: *Settings → CAD add-ins*** installs, updates and removes the
  TeamCraft add-in for Autodesk Inventor 2025 and later for the Windows user,
  without administrator rights, and shows its state per found Inventor. It
  writes and deletes only the add-in's own files, changes nothing while
  Inventor runs, and follows the policy `CadAddins` = 0 (no install or update).
  It needs an installer that carries the add-in files; **the released
  installers do not yet** – there the app says so and the install script stays
  the way. `install.ps1 -StageTo <folder>` and `tauri.cad-addins.conf.json`
  build such an installer on a computer with Inventor.
- **Design views of Inventor assemblies in the 3D viewer:** an Inventor
  assembly with design views (*View representations*) gets a *Design view*
  list in the toolbar of the 3D viewer – in the browser and in the desktop
  app. Choosing a view shows the assembly without the components that view
  hides, also inside sub-assemblies; *[Primary]*, Inventor's own view, hides
  nothing; the view active at the last save stays the default. A sub-assembly
  shows the design view the chosen one sets for it, otherwise everything. New
  routes `GET /api/v1/files/{id}/design-views` and
  `GET /api/v1/file-versions/{id}/design-views`; the mesh routes take
  `?view=<name>`. A name the file does not have is refused (400), so no
  preview is composed or cached for it. Assemblies of older Inventor releases whose
  components all have a stored title offer no list yet; a desktop app
  connected to an older server shows none.
- **Desktop app: the file list follows the server (#603).** The *Files* view –
  also as *All items* and *Structure* – shows files and items that others add,
  move, rename, archive or delete, new revisions and new states within about
  two seconds, without *Refresh*. The open folders, the scroll position and the
  keyboard focus stay. Search results still load again on *Refresh*.
- **Show archived items in the file browser (#652):** managers of a project
  group (in the groups they manage) and administrators can list the archived
  items in the folders of the vault and in the *Files* view of the desktop
  app: **Show archived items**. They appear greyed out with the *archived*
  badge and stay read-only; the numbers of the folders count them too; the
  detail pane of the vault has *Restore from the archive*. It is off on every
  new visit and after every start of the app. For everybody else nothing
  changes: archived items stay out of the file browser. API:
  `GET /api/v1/projects/{code}/files?archived=include`, with
  `archived_shown`, `can_show_archived` and, per entry, `archived_at` in the
  answer.
- **Desktop app: a question about old copies of archived items (#652).** While
  files of archived items are still in the working folder, the app asks to
  delete them – every role, shortly after the start, when another item is
  archived and every 4 hours: *Delete all*, *Review…* or *Later*. As before,
  changed files are never deleted, items that a non-archived assembly still
  uses are left out, and the server is asked again first. The question waits
  while another dialog is open, a task works on the folder or you are typing.
- **Desktop app and Inventor add-in: open an assembly in its design view
  (#656).** *Open in CAD* and *Check out and open* opened every Inventor
  assembly in the locked design view *[Primary]*, where nothing you show or
  hide is saved. With the add-in in a running Inventor the assembly now opens
  in the design view it was saved with, when TeamCraft can read the design
  views of the file. *Open in…* in the drop-down next to the button chooses
  another one, and the app remembers the choice for the item on this computer.
  Model states work the same way. Without the add-in, or with an older
  one, the file opens as before and the app says in one line what the choice
  needs. The add-in opens only `.iam` files inside the TeamCraft working
  folder; new messages `open`, `open_ack` and `open_done` of the local
  protocol `teamcraft.cad` (still version 1, announced in `capabilities`).
  Update the add-in (`install.ps1`) to use it.
- **Find people in the desktop app's search (#608):** the suggestions under
  the search field of the title bar also list up to five people whose name or
  username matches. A click opens the **page of a person** in a tab: the
  revisions they hold now and since when, and the last 50 revisions they
  checked files into, with files, versions and times – as far as you may see
  them. Of a person only the display name and the username are shown. New
  routes `GET /api/v1/users/suggest?q=` and `GET /api/v1/users/{id}/overview`.
- **Parts as STL files for printing (#608):** *Export STL…* on the page of a
  person writes the parts of their latest check-ins into a folder, one STL
  file per part, as a background task with progress and *Stop*. The deviation
  (0.001 to 10 mm, 0.01 mm by default) applies to STEP parts, which are
  tessellated anew; other files are exported with the triangles of their 3D
  preview. New route `GET /api/v1/files/{id}/stl?deviation=<mm>`: binary STL
  in millimetres, for single parts – assemblies are refused.
- **Live demo: today's features and a one-step refresh.** `scripts/seed-demo.sh`
  adds what only the demo shows: a material library and the STEP geometry of
  the bracket and the clamp (the mass properties of the sensor mast come from
  the 3D files), custom attributes with values, make/buy/standard classes and
  ROVER's default CAD program, an alternate of the hex nut, a superseded
  prototype in the CAD archive, an open trash request, the internal group
  *CAD format gallery* (CATIA V5, Creo, STEP AP242, Rhino and SketchUp models,
  its own numbering scheme) and a change order waiting for the demo
  account's review; at the end it converts every 3D preview and thumbnail
  once. `deploy/demo/demo.sh` has two new commands: `update` pulls the newest
  image and resets (the nightly job now), `reseed <checkout>` empties the
  database, seeds it again and takes a new snapshot.

### Changed

- 3D previews of Inventor parts and assemblies leave flat faces and straight
  edges uncut. They are smaller and load faster; rounded surfaces, areas,
  volumes and STL files are as before.
- **3D viewer: more room for the model.** A model opens filling the view (web
  and desktop). The desktop app has a *Large view* button (Esc goes back) and
  uses the full width when the revision has only one model.
- The *Favorites* folder of the vault leaves archived items out like the other
  folders; managers and administrators see them with *Show archived items*
  (#652). `GET /api/v1/favorites` still answers all favorites, now with
  `archived_at`.
- **UI review #513, smaller points:** the "not found" page of a signed-in user
  says that the object does not exist or belongs to a project group you are not
  a member of – in the same words for both, so it reveals nothing. Withdrawing
  somebody else's change request now asks first, and withdrawing somebody
  else's change from review names its creator. The note of a rejected change in
  the desktop app has an *Open in browser* link. A search hint too long for the
  web top bar ends with "…" instead of being cut off.

### Fixed

- **Inventor assemblies last saved in another model state than *[Primary]***
  offered no model states, and could show deleted components and miss new ones,
  in the 3D preview, the design views and the file references. All of it now
  comes from the document of the state saved last. Another model state shows
  its components where that state has them.
- **Inventor assemblies whose components all have a name of their own**
  offered no design views, and the 3D preview left out components with the BOM
  structure *Reference*. The design views now decide in every assembly saved
  by Inventor 2024 or later.
- **References of Inventor assemblies** are the files the assembly's file
  table lists. Old names, report text and names read wrongly from elsewhere
  in the file no longer appear; quantities of files listed after an iPart
  member are read again; a component that is placed nowhere counts 0
  instead of "not known". Run *Rescan references* for files already stored.
- **Desktop app: 3D preview requests** end when the viewer is closed or shows
  something else (another design view or model state), instead of being
  transferred to the end.
- Desktop: the lines of the *Structure* tab are low again in a small window.
  Narrow columns were squeezed and wrapped word by word, so only two or
  three lines fitted on a 1366 × 768 screen.
- Desktop: the suggestions under the search field no longer open by
  themselves when you come back to the window, where they lay over the toolbar
  and took the first click. A click into the field, typing or ↓ opens them.
- **Desktop app and Inventor add-in: a question Inventor asks while opening is
  no longer hidden** (#656). Opening an assembly from the desktop app brings
  Inventor to the front. The app says *Opened* only once Inventor is done;
  until then that Inventor is opening the file and may be waiting for an
  answer, and the same on a second attempt.
- **Inventor assemblies: names stored across two sectors are found.** A file
  name that lay across two sectors of the assembly file was not found, so the
  part was missing under *References* and in the BOM from the CAD file. The
  names now also come from the assembly's file table. Files already stored
  are read again in the background after the update; then use *Create BOM
  from CAD references* on the affected assemblies.
- **Desktop app: the window stays above the taskbar.** On a small screen
  (1366×768, or 1920×1080 at 150 %) the window reached behind the taskbar and
  hid the buttons of dialogs. At the start, and when a CAD add-in brings it to
  the front, it now fits into the usable part of its screen.
- **Large assemblies lost parts in the 3D preview without a word:** once the
  next part would have gone over 8 million triangles, it and every part after
  it were missing – also depending on the design view. The viewer (browser and
  desktop app) now gets every part once and draws it wherever it is used: 8
  million triangles count for the different parts only, all occurrences may
  have 30 million. Beyond that, the parts with the fewest triangles are placed
  first and the viewer says *N of M parts shown – the assembly is too large for
  the preview*, and separately how many parts could not be converted. *Export
  STL* writes the occurrences out, mirrored ones with their faces turned
  outwards. Assembly previews are composed again on their next view. An older
  desktop app gets the written-out mesh as before, up to 8 million triangles.
- **Archived items free their file names (#653):** an item in the CAD archive
  no longer counts where TeamCraft looks for a file by its name. The duplicate
  check of new files, the upload guard and *Move to…* let another item have
  the same name in the same folder. References, *BOM from CAD references*, the
  3D preview of an assembly, *Get* and the release check use the item that is
  not archived; without one, the file counts as not in TeamCraft. A part that
  is still in the BOM of an assembly, and the parts of an archived assembly,
  are found as before.
- **Desktop app: *Add files… → Check in now* (#612)** opens the check-in
  dialog on the first click. It stopped with "Cannot read properties of null
  (reading 'rev')".
- **3D preview of Inventor assemblies: the right components are hidden (#649,
  #651).** A part hidden inside a sub-assembly no longer hides the whole
  sub-assembly or another component with the same number, and what a design
  view still says about deleted components is ignored. A sub-assembly shows
  the design view its assembly sets for it, otherwise everything – no longer
  the view it was saved in. An assembly in which only some components have a
  stored title is read like other files of Inventor 2027.
- **Hollows inside STEP solids** (`BREP_WITH_VOIDS`) count as hollow: their
  volume was added to the mass properties instead of taken off, and an STL
  export would have been printed solid. Every 3D preview is converted once
  more after the update.
- **Desktop app: folders and searches with two dots work.** A folder such as
  `v1..2` could be created but not opened, and a search for `a..b` or the
  filter `value=10..20` ended in "Invalid API path". Only a whole `..`
  segment of the path is refused now, also in its encoded form `%2e%2e`.
- **Desktop app on Windows: the menu's keyboard shortcuts work, and `F5` no
  longer throws the open work away.** With the focus in the page, `Ctrl+N`,
  `Ctrl+F`, `Ctrl+,` and `Ctrl+1` to `Ctrl+5` did nothing, and `F5` or
  `Ctrl+R` reloaded the whole user interface: every open tab was gone, and a
  half-filled dialog without a question. The page now handles these keys
  itself; `F5` and `Ctrl+R` refresh the view and the open tab. While a dialog
  is open they do nothing.
- **REST API: two `PATCH` requests at once both stay.** Requests that changed
  different fields of the same revision, BOM line, change request or
  simulation result at the same moment were both answered with 200, but one
  change was lost: each wrote back all fields as they were when it came in.
  The fields a request does not name are now read after the row is locked.
- **Desktop app: the notification settings can be saved.** Saving them ended
  in "Unsupported method PUT", and *Import CAD folder…* could not set the
  default CAD program of the group: the app's command for API calls did not
  know `PUT`.
- **Desktop app on a slow server: late answers no longer replace what is
  shown.** The answer of an earlier search, of a filter of *Changes* or of a
  view already left could paint over the current one, its error could wipe
  the current view, and a revision tab loaded again right after a check-out
  could fall back to "not checked out" or end in "Cannot read properties of
  null". An older answer never replaces a newer one now.
- **Desktop app: closing a tab in the background leaves the one in front
  alone.** It was drawn again: a comment typed but not sent was gone, the 3D
  view started over.
- **Desktop app, *Files*:** a double click on *Show … more* no longer ends
  the list early.
- **Desktop app: a second click on a slow server no longer creates things
  twice.** *Raise request*, *Add comment*, *Create change*, *Add line*,
  *New project group* and other dialogs sent a request per click until the
  first answer came: three clicks made three change requests. The button now
  waits for the answer.
- **Desktop app, *New item* without files:** when the server created the item
  but its answer was lost, *Create* once more made a second one. The app
  sends an idempotency key now, as it already did for items with files.
- **Desktop app: an error after the dialog was closed is shown.** Closing a
  dialog with *Escape* while it was saving hid a refusal (409); it appears as
  a message now.
- **A NUL character in a text is refused with 400** and names the field. It
  ended in "Internal server error" and reported an incident, in searches as
  well.
- **The search finds umlauts in both Unicode forms.** Names, descriptions and
  the other texts are stored composed (NFC) now, like file and folder names,
  and search texts are composed too: "Zähne" typed on a Mac or pasted from a
  file name there finds the item from Windows and the other way round. Texts
  stored decomposed before keep their form until they are saved again.
- **REST API, wrong input gets a proper answer:**
  - a BOM line without a find number after the line 2147483647 answers 409
    instead of "Internal server error";
  - `reopen` takes up *deferred* change requests only, as documented; a new
    one went into triage without an assignee;
  - `items/bulk`, 3D notes and `usage` answer a missing field with the
    documented JSON error (400) instead of plain text (422);
  - mass and cost of an item are at most 1,000,000,000. A larger sum in a BOM
    was `null` and still marked complete; it is marked incomplete now.
- **Desktop app on a slow server, feedback:**
  - a double click on *New* opens one *New item* dialog, and the status bar
    says what it waits for;
  - the right-click menu no longer opens late over what one does meanwhile:
    a click, a key or another window cancels it;
  - *Where used*, *History*, *Workspace* and the other sub-tabs of a revision
    show *Loading …* instead of an empty area;
  - a preview image or attachment that was lost to a network error is asked
    for again; it stayed away until the app was restarted.
- **Desktop app on Windows: a file another program keeps to itself is named.**
  *Workspace*, *Check in…* and the check-in stopped with "The process cannot
  access the file because it is being used by another process" and left open
  which one; the message names the file and says to close it there.
- **Desktop app with the keyboard:** `Tab` left an open dialog for the window
  behind it, where `Enter` opened *Settings* over the dialog. It stays in the
  dialog now, and after the dialog it goes on from where one was before.
  The rows of the worklist, *Changes*, *Projects*, the structure, the archive
  and the tables of a tab could only be opened with the mouse; `Tab` reaches
  them, `Enter` or `Space` opens them.
- **Desktop app, sign-in screen:**
  - started without a network, or while the server restarted, the app asked to
    sign in again although the sign-in was still good, and stayed there. It
    says that the server does not answer now, tries again by itself and opens;
  - after an expired sign-in, requests in the background reset the screen: an
    address typed under *change* and the *cancel* of a running browser sign-in
    disappeared.
- **Desktop check-in, renamed files:** after a file of a check-out was renamed
  in the file manager, *Check in…* said *No modified or new files* and ended
  the check-out; the changes stayed on the computer unnoticed. *Check in…*
  and *Check in all* name files that are gone from the working folder and the
  new file next to them that may be the renamed one.
- **Desktop toolbar, items without a CAD file:** *Check out and open* was
  greyed out and the only way to check out was the drop-down next to it, whose
  arrow could not be seen on the blue button. *Check out* is the button itself
  now, and the arrow has the color of the button's text.
- **Desktop tab strip:** a scrolled tab no longer shows through left of *Home*.
- **Desktop, false conflict after your own check-in:** a status or a *Get* that
  ran while a check-in finished could write the old version of the file back
  into the state of the working folder. A later check-in was then refused:
  *your change is based on v2, the server has v3 by* yourself. They no longer
  replace an entry that changed since they read it.
- **BOM import from CSV:** a semicolon file with commas in a name could be
  taken for a comma file (*No header row found*). TeamCraft's own CSV export
  lost the part numbers when it was imported again, so new items were planned
  instead of the existing ones. Masses such as `5,2E-05`, as Excel writes them,
  were left empty.
- **Desktop, dialogs on a small screen:** the buttons of a long dialog (*New
  item*, *Settings*) were below the edge of the window. They stay in view while
  the dialog scrolls, and an error is scrolled into view.
- **Desktop, a file saved again while its check-in runs:** the newer content
  counted as checked in, became read-only, and the next Get replaced it. It
  now stays on this computer as a local change, based on the version that was
  just checked in.
- **Desktop, *All items* of a group with more than 500 items:** the list had
  only the first 500 by number, so the newest parts were missing. It now has
  every item. A search with more than 200 results says that it shows the first
  200.
- **Desktop, *Import a CAD folder* and *New on this computer*:** an assembly and
  a part of the same name (`Motor.iam`, `Motor.ipt`) became one item, so the
  part was missing in the assembly's BOM. They are two items now. A folder
  imported before is not imported again.
- **Desktop, *Add files…*:** the copy of a read-only file, e.g. of an item that
  is not checked out, stayed read-only in the working folder and could not be
  saved in the CAD program. A file name with umlauts picked on a Mac is
  recognised as a new version of the file on the server.
- **Desktop, changes and change requests:** a review comment, decision comment
  or discussion comment that was typed but not sent was gone after a look at
  another tab, *Refresh* or an attachment. It stays until it is sent or the tab
  is closed.
- **Archived items ask for no checks:** when a part was released or became
  obsolete, an assembly in the CAD archive that uses it was listed under the
  dependents to check, although nobody can change it. These checks are now
  left out of the worklist, the notifications and the impact analysis of a
  change order. After a *Restore* the check is in the worklist.
- **Desktop app: *Try again* after a failed load:** when a view, a list or a
  tab could not be loaded, the error offered only *Report…*. It now also has
  *Try again*.
- **Desktop app: files TeamCraft did not copy here** (copied in by hand, or in
  the way when a file moved on the server) were offered for the check-in like
  own changes, without a word that they replace a version nobody compared
  them with. The check-in dialog now names them.
- **Archived items in the *Structure* view:** the navigator of the desktop app
  still listed items of the CAD archive at the top level of a project group.
  They are now left out, as in *Files* and *All items*. A part that only
  archived assemblies use is listed at the top level.
- ***Replace in assemblies* and the CAD archive:** the replacement could put an
  archived item into an assembly, and it changed the BOM of archived
  assemblies. An archived item is now refused, as for a new BOM line, and
  archived assemblies are left out.
- **Thousands separators in imported simulation results:** `1.250` in a CSV
  table with decimal commas was read as 1.25, so a value above its limit could pass.
  It is now 1250; the same goes for `1,250` in a table with decimal points.
  A table with only two columns (`name;value`) and decimal commas is read at
  all: the comma counted as the separator before.
- **Saved searches keep every filter:** *Save this search* dropped the filters
  *Archive* and *Result* of the item list, so the saved search listed other
  items. With only these filters set there was no button.
  `POST /api/v1/searches` takes them too.
- **Desktop app: the state of the working folder survives a blocked file.** When
  another program (a virus scanner, a sync client) held `.teamcraft/state.json`
  open for a moment, the app took it for empty and wrote it back that way: the
  base versions of all files were lost. It now waits a moment, and otherwise
  reports an error instead of writing.

### Security

- **Sandbox for the file parsers (threat model F21, Linux):** the child
  processes that read uploaded files (3D preview, text of PDF, HTML and
  spreadsheets) can no longer reach anything but their own input and output:
  no other file, no program, no network, no other process (Landlock and
  seccomp). The server's memory and environment are closed to other processes
  of its user, and it writes no core dumps. The log says at start what the
  kernel offers. Nothing to configure.
- **SSO sign-in belongs to the browser that started it (F23):** a prepared
  callback link no longer signs someone in as another person, and a fresh
  sign-in for an approval counts only in the browser that asked for it. A
  sign-in started under another address than `TEAMCRAFT_PUBLIC_URL` now has
  to be repeated on the page that appears.
- **Redirects after the sign-in (F22)** refuse control characters, which
  browsers drop: `/<tab>/evil.example` led to another site.
- **CSV exports (F24):** the mass properties report defuses names that start
  a formula, like the other exports; all of them also after white space.
- **Desktop app (F25):** *Open* refuses programs, scripts, installers and
  links from the working folder (`drawing.pdf.exe`); *Show in folder* still
  shows them. A new or changed command of a local agent is saved only after a
  dialog of the operating system confirmed it.
- **Headers:** every answer carries `Cross-Origin-Opener-Policy` and
  `Cross-Origin-Resource-Policy: same-origin`. A page of another site can no
  longer embed images of TeamCraft, for example its logo.
- **Docker install:** the database container also runs with
  `no-new-privileges`. An existing `docker-compose.yml` is not changed; add
  `security_opt: ["no-new-privileges:true"]` to `db` by hand.
- **CI (F26):** third-party GitHub Actions are pinned to commit hashes.
- **Change requests (#659):** triaging, assigning, deciding, reopening and
  creating or linking the change order need the view on every affected item, as
  change orders do. Before, membership in one affected group was enough, so a
  request could be decided without seeing all of it. This holds for
  administrators too where a group is hidden from them.
- **Back-channel logout tokens are accepted once (#659):** a repeated token id
  (`jti`) is refused, so a captured token cannot end a later sign-in; a token
  without one is refused (the specification requires it). Database migration
  0082.
- **Downloads re-check the file (threat model F8, F10):** a download hashes
  the blob while it streams and compares the SHA-256 at the end. A blob
  changed on disk ends the answer with an error (the client sees a cut-off
  download, never a wrong file) and is written to the audit log. Downloads
  carry the Content-Type of the file format, or a passive document type; HTML,
  SVG, scripts and unknown types a client sent are served as
  `application/octet-stream`, also for files stored before.
- **`teamcraft mcp` bridge (F17):** it follows no redirects (a `3xx` answer is
  an error that names the target) and refuses `http://` to another machine
  unless `--allow-http` is given, then with a warning.
- **Fuzzing (F14):** new `cargo fuzz` targets `simmesh` and `pdftext` with
  seeds; `pdftext` is under the no-panic lints.

### Mixed versions

- **This server, a 0.3.1 desktop app:** it works, no version notice (both are
  0.3), and the app offers 0.3.2 as an update. It does not have the new
  functions. Assembly previews show the model state and design view of the
  last save; the app has no list to choose others and gets the written-out
  mesh as before, up to 8 million triangles. It never lists archived items in
  *Files*. Change requests whose affected items somebody cannot all see can
  no longer be triaged or decided by them, in any app.
- **0.3.2 desktop app, a 0.3.1 server:** it works, no notice; what needs the
  new server is missing: the lists of design views and model states (in the
  *Graph* tab too, which then shows the BOM), *Show archived items*, the difference between BOM and CAD file, and people in the
  search (and with them *Export STL…* on their page). *Measure* measures on
  the mesh. *Export STEP…* is there but ends in an error. The question about
  old copies of archived items works.
- **Inventor add-in:** *Open in…* needs the desktop app and the add-in of this
  version; with an older add-in the file opens as before.

### Documentation

- **Research page *Inventor previews from the exact solid* (#655):** the
  public project `solidcraft-autodesk-import` reads the exact solid of an
  Inventor part but makes no triangles, so the 3D preview stays with the
  stored display mesh. The page compares its description of design views with
  #649 to #651, names what would change the decision and lists the steps of a
  trial; no trial was run.

## [0.3.1] - 2026-12-19

0.3.1 is the fix release of 0.3.0: the release workflow of 0.3.0 pushed its
container images but stopped before the GitHub Release, so 0.3.1 is the first
0.3 version with installers and release notes. The server and the desktop app
are the same as in 0.3.0 – read the 0.3.0 notes below for what changed since
0.2.20.

### Mixed versions

- **This server, a 0.3.0 desktop app:** works as before, no version notice
  (both are 0.3). There is no 0.3.0 desktop installer, so this case only
  arises with a build of the `v0.3.0` tag.
- **This server, a 0.2 desktop app:** as for 0.3.0 – it works, but shows the
  version notice (0.2 and 0.3 differ; the sign-in is not blocked). Apps from
  0.2.14 on offer 0.3.1 as an update.
- **0.3.1 desktop app, an older server:** with a 0.3.0 server it works as
  before, no notice; with a 0.2 server see 0.3.0 – the notice, and a type
  icon instead of each check-out's picture in *Check in all*.

### Fixed

- Release workflow: the job *image manifest* read the new image tag back
  0.5 s after pushing it, and ghcr.io answered "not found" – for v0.3.0 the
  image tags were pushed, but the job failed and the GitHub Release was not
  made. It now asks again every 5 seconds for up to a minute before it fails.
  The release checklist says how to finish such a release: re-run the failed
  jobs of the tag's run, without a new tag.
- Desktop policies on Windows: umlauts and other non-ASCII characters in
  `OrganizationName`, `WorkspaceRoot` and the other texts from the registry
  were garbled, so the app showed a wrong name or used a wrong folder. The
  registry is now read directly; policies that cannot be read are written to
  `policy-error.log` in the app's configuration folder.
- Desktop policy templates: the German Group Policy text said that the update
  check runs daily (it runs hourly), and `TeamCraft.admx` named Microsoft's
  `Windows.admx` without using it, which an Intune import would ask for first.
  The deployment guide no longer calls a per-machine MSI open (the `.msi`
  installs for all users) and says that the Flatpak does not read
  `/etc/teamcraft/policies.json`.

### Changed

- Docs: the repository administrator may bypass the ruleset *Protect* on
  `main` for an urgent merge; everyone else needs a green *CI result*
  (*Checks, CI and merging*, "Merging").
- Docs: the release checklist has the manual test of the desktop policies on
  Windows (registry, ADMX), macOS and Linux and of the silent MSI install for
  all users, step by step (#474).

## [0.3.0] - 2026-12-19

0.3.0 closes the first stage of the road map, *Proofing*, and starts the new
version numbers: from now on every release raises the middle number.
*Its container images were published, but its release run stopped before the
GitHub Release – there are no 0.3.0 installers; install 0.3.1.*

### Mixed versions

- **This server, a 0.2 desktop app:** works as before, but the app shows its
  version notice once per server: before 1.0, app and server must share
  `0.MINOR`, so a 0.2 app says *"This desktop app is version 0.2.x, the
  server runs 0.3.0. They may not work together. Install TeamCraft Desktop
  0.3.x …"* – the sign-in is not blocked. No route was removed or changed
  meaning; `GET /api/v1/worklist` only gains the thumbnail fields, and the
  1 MiB limit of the JSON bodies the server reads itself is far above what
  the app sends. Apps from 0.2.14 on offer 0.3.0 as an update.
- **0.3.0 desktop app, a 0.2 server:** works, with the same notice the other
  way round (it asks for a server upgrade or a 0.2 app). *Check in all* shows
  a type icon instead of each check-out's picture; the comment per
  check-out, the task list and *Get latest for N outdated files* need nothing
  new from the server.

### Added

- **Automated security review of pull requests.** CodeRabbit reviews the
  pull requests of outside contributors with security first (maintainers
  start it with `@coderabbitai review`): `.coderabbit.yaml`, review rules per
  area in `.coderabbit/instructions/` (SQL injection, prompt injection,
  access control, file readers, SSRF, desktop, CI and dependencies) and six
  pre-merge checks in `.coderabbit/pre-merge-checks/` (warnings for now),
  with Gitleaks, TruffleHog, Semgrep, OSV-Scanner and other scanners beside
  it. A Claude security review (`.github/workflows/security-review.yml`,
  project rules in `.github/security-scan-instructions.txt`) runs for pull
  requests from branches of this repository once the secret
  `CLAUDE_API_KEY` is set (without it, it skips quietly). Both read CodeQL:
  CodeRabbit the results of the checks, Claude the open CodeQL alerts of the
  pull request and the open Dependabot alerts of the dependency files it
  changes, read in a separate job and named by number only in its public
  comments. A new *Dependency review*
  check (`.github/workflows/dependency-review.yml`) fails a pull request that
  adds a dependency with a known vulnerability, and the *CodeRabbit guard*
  check (`.github/workflows/coderabbit-guard.yml`) fails an outside pull
  request whose description skips CodeRabbit's review with
  `@coderabbitai ignore`. Forks are reviewed with the configuration on
  `main`. Details: *Checks, CI and merging*, "Automated security review".
- **Dependency updates merge themselves.** Dependabot proposes Rust (server,
  desktop app, SolidCraft plugin) and GitHub Actions updates once a week,
  each release only once it is 5 days old (security updates at once);
  `.github/workflows/dependabot-merge.yml` squash-merges its pull requests
  once every check has passed, *CI result* among them, and leaves anything
  else – a commit by someone else, a failing check, a conflict – to a
  maintainer. Details: *Checks, CI and merging*, "Dependency updates".
- Desktop app: a **task list** in the status bar. Every slow action on the
  working folder – Get, check-out, check-in, park, *Discard changes*, *Cancel check-out*, *Add files…*, *Get project
  groups*, *Add to item*, the
  local copies following *Move to…*, *Delete locally* – is a task: the click
  answers at once and the work runs in the background. The status bar shows
  the running task with its progress, *Stop* and how many wait; the list
  above it shows every task in order – running with *Stop*, waiting with
  what it waits for and × to take it out, finished with its result for a
  few seconds (never while the pointer is on the list). Tasks on the same
  revision run in the order of the clicks; one Get and one upload run at a
  time; tasks on the whole working folder wait for the tasks before them;
  everything else runs side by side. A task that waits or runs already is
  not added again – its line flashes. Changing the working folder, signing
  out and switching the server or account wait for the running tasks and
  then drop the ones still waiting. *Check out* takes the lock at the click,
  also when its files have to wait for their turn. *Import CAD Folder…* and
  a check-in no longer run their uploads at the same time, so *Cancel* in
  the check-in dialog always stops its own upload.
- Desktop app: **Get latest for N outdated files** in the worklist section
  *Local changes*. The button is shown only while the working folder holds
  outdated copies and names how many. One click replaces all of them with the
  current version from the server, through the same *Get latest* as each row
  (`workspace_download`, now with an optional `only` list of places, so the
  other files of a revision are not touched). Only unchanged copies are
  replaced: modified files, conflicts and files changed without a check-out
  are never named, and a file changed in the meantime is kept. Each revision
  is a *Get* in the task list; the outdated rows leave the list at the
  click. A failure of one file or revision is collected in one message, its
  rows come back and the others run on; the folder is checked again after
  the last Get. There is no confirmation, since nothing of the user's is
  overwritten.

### Changed

- **New version numbers.** Every release raises MINOR (0.3.0, 0.4.0, …);
  PATCH (0.3.1) is only for a fix of the latest release. 1.0.0 will be the
  first release without the work-in-progress notices, with Semantic
  Versioning in full from then on. No `-rc` or `-beta` suffixes: the Windows
  installer takes numeric versions only. The road map
  (`docs/OPEN_WORK.md`) names stages instead of reserving version numbers;
  0.3.0 completes the first one, *Proofing*. Because two releases in a row
  now differ in MINOR, a desktop app one release behind or ahead of its
  server shows the version notice. Details: *Support policy*, the release
  checklist and the research page *Version numbers until 1.0 and after*.
- **`main` requires the check *CI result*:** a ruleset on the default branch
  lets a pull request merge only when every CI job passed or was skipped on
  purpose, and forbids deleting `main` or force-pushing to it. Before, CI
  did not have to be green for a merge.
- Desktop *Check in all* opens one dialog with every check-out in a line:
  its picture, its name and, for each one with changed files, a *Describe
  change* field with a grey suggestion (*Updated a.ipt, added a.step*) – an
  empty field checks in with it. Longer text widens the dialog up to 16:9,
  then the field wraps. The check-outs without changes are listed below,
  smaller and grey; the list scrolls. Each changed check-out is checked in
  with its own comment (before, all got "Checked in with Check in all");
  when everything went through a toast replaces the result dialog. *Only
  the others* is gone – *Check in selected* keeps changed check-outs
  checked out. While the dialog is open, *Check in all* waits in the task
  list for the answer; *Cancel* checks nothing in.
- The box *Update the BOM from the CAD file* of *Check in all* and *Check in
  selected* reads **BOM Update all** when several assemblies are checked in;
  its tooltip names them and says what it does (one assembly: the label
  names it, as before).
- `GET /api/v1/worklist`: each check-out carries its main thumbnail
  (`thumbnail_file_id`, `thumbnail_sha256`). The new desktop app shows a type
  icon instead with an older server.
- Desktop crash reports (the report the app offers after a crash, an
  uncaught UI error or a session that ended unexpectedly) name the server
  version next to the desktop version (*Desktop version*, *Server version*
  in the header). An unexpected exit names the server of the session that
  ended. *Report a problem* already named both.
- Desktop app: *Discard changes* in *Local changes* takes the rows out at
  the click, before the files are put back – the next row moves up, so ↶ in
  the same place discards the next file, however fast you click; if putting
  back fails, the rows come back. Before, quick clicks while a discard was
  still running could hit the same row again and show errors.
- Desktop app: *Get project groups* can be closed while it runs; the Get
  goes on in the task list and its result comes as a message.
- Desktop app: the update check runs more often. The app asks GitHub for a
  newer release at most once an hour instead of once a day (a running app
  looks again every 30 minutes instead of every 6 hours, from the last
  answer). It is still off with *Settings → Updates* or the policy
  `CheckForUpdates = 0`, and one request an hour stays far below GitHub's
  limit for requests without a token.
- Desktop app: the window no longer stops while the app waits for the
  operating system. Signing out and switching, adding or removing a
  connection (the keychain, which can wait for the answer to a prompt),
  opening a page in the browser or a file or folder with its program, reading
  the session at start (also with the working folder on a network drive that
  does not answer), choosing the working folder, ignoring new files, the usage
  counts and the crash reports run beside the window, without holding up a
  running Get. Settings switches and *Stop* stay as they were, in the order of
  the clicks; a settings switch made while a keychain prompt is open still
  waits for it.

### Fixed

- **SOLIDWORKS no longer starts a second time** on a computer where an older
  SOLIDWORKS version was uninstalled (#557 follow-up). The script that asks
  the running SOLIDWORKS read its members through PowerShell's COM binding,
  which needs the type library the registry names; a registry entry left by
  the uninstalled version points to a missing one, and every member then
  read as empty, without an error – `Visible` too, so the running SOLIDWORKS
  looked like none and *Check out and open* started another one without a
  message. The script now calls SOLIDWORKS late-bound through `IDispatch`
  (`InvokeMember`), which needs no type library, and takes the window to
  bring to the front from the SOLIDWORKS process instead of `Frame()`, which
  cannot be called that way. Tried with SOLIDWORKS 2023 (leftover registry
  keys of 2021, 2022 and 2025): a running SOLIDWORKS opens the part, and a
  part that is already open comes to the front.
- Desktop app: *Getting started*, step 3 (*Your first assembly*) was laid out
  wrongly. The preview picture of an assembly in the list was shown at its
  full size and pushed the dialog wider than the window (scroll bars, the
  buttons out of reach), and a long working-folder path did not wrap. The
  picture is now the small row thumbnail and long paths wrap.
- Threat model: the row *STEP export ends the wrong process or leaks the
  export log* sat under the page title since #396 and is back in the table
  *Desktop app ↔ server*; the older copies of *Parsers that run inside the
  server process* and *Panics on hostile bytes* are gone.
- Security (CodeQL #70–#75): *Check in all* (`POST /api/v1/worklist/checkin-all`)
  looked up every listed revision id on its own, so one 2 MB body could make
  the server run about 50 000 queries. The list is now deduplicated and looked
  up in one query. The optional JSON bodies the API and the MCP endpoint read
  themselves (release a check-out, check in all, file status, upload finish,
  mark read, create a change order from a change request, MCP) are limited to
  1 MiB before they are parsed (413).
- `main` builds again after the dependency updates to rand 0.10 (#632, #637).
  rand 0.10 removed `OsRng` and `RngCore`; tokens, password salts, backup
  salts and nonces, the password of `teamcraft local`, the desktop sign-in
  and the installation id now come from rand's `SysRng` – still the
  operating system's random source (`auth::os_random` on the server). The
  Argon2 salt is 16 random bytes encoded with `SaltString::encode_b64`,
  because argon2's own salt generator needs an older rand. The jitter of the
  live stream's lifetime uses `rand::random_range`.
- `main` builds again after the update to sqlx 0.9 (#635). sqlx 0.9 takes only
  SQL written as a literal unless the text is marked as audited
  (`SqlSafeStr`). SQL that TeamCraft puts together at run time from its own
  parts (the shared column lists, the `services::access` filters, placeholder
  numbers) is now built with the `sql!` macro (`src/lib.rs`), and SQL held in a
  variable is wrapped in `sqlx::AssertSqlSafe` where it is used. Request data
  still goes in only as bind parameters. The tests that build a partial
  migrator copy the migrator's new fields (`table_name`, `create_schemas`), and
  the test hash helper uses `hex::encode` (sha2 0.11 digests no longer format
  with `{:x}`).
- The architecture guard *every read for an actor applies the visibility
  guard* failed on `main` since *Check in all* shows a picture per check-out
  (#613): the worklist handler calls `thumbnails::main_for_revisions`
  directly. It passes only the actor's own check-outs, read through
  `access::item_visible`, and the picture route checks the file again; the
  function is now listed in the guard's `NOT_GUARDED` with that reason.

## [0.2.20] - 2026-12-17

### Mixed versions

- **This server, an older desktop app:** works as before. The server only
  gains `POST /revisions/stamps` and a `stamp` field in
  `GET /items/{number}/revisions/{code}`; no route or field was removed or
  changed meaning. The older app's open revision tabs keep showing what they
  loaded until they are reloaded by hand.
- **New desktop app, an older server:** works; the revision answer has no
  `stamp`, so open revision tabs are not followed – as before.
- **Inventor add-in with an older desktop app:** the add-in finds no
  TeamCraft to talk to and says *TeamCraft is not running*; Inventor works
  as before. Add-in and desktop app of different protocol versions say
  which one to update.
- **Older desktop app, this server:** its *Move to…* is still offered for
  checked-out files; the preview lists them as refused (*checked out by
  you – move the file in your working folder*). An older app does not
  notice files moved by hand: they read *missing* and *new* there.
- **Live updates (#603):** an older desktop app does not open the event
  stream and follows the server as before (open revision tabs every 20 s,
  worklist and bell every minute). A new desktop app with an older server
  finds no `GET /api/v1/feed` and stays with those timers; it asks again
  every 5 minutes, so an updated server is found without a restart.
- **Web pages, live (#603):** the feed answer of `GET /api/v1/feed` gains
  `project_code` on item and revision subjects – a field added, none changed.
  Pages loaded before the update have no live script; they follow after the
  next page load.

### Added

- **Live updates in TeamCraft Desktop and the CAD add-ins (#603).** What
  others do shows within about two seconds, without reloading: a check-out,
  check-in or release on another computer updates the lock marks in the *Files* view at once, and the open revision
  tabs, change order and change
  request tabs, the *Check-outs* tab, the worklist count and the bell follow (the tab in front reloads – without the
  notice when it was loaded only
  moments before, usually by your own action in it – unless you are typing, a dialog is open or the
  3D viewer or graph is shown – then *Reload* appears). A file that someone
  checks out loses its *Move to…* button. Your own check-out released
  elsewhere (another computer, an administrator) makes its unchanged files
  in the working folder read-only again. The Inventor panel shows the new
  state of the open files within a second or two. The app holds one event
  stream to the server while signed in; behind a proxy that cuts it, it
  asks every 10 seconds instead. Design and alternatives:
  [research page](docs/src/research/live-updates.md).
- **Live updates in the web UI (#603).** A page in the browser follows the
  server too: when someone else checks out, checks in, releases or changes
  what the page shows – a revision, a BOM, a change order, a change request,
  a row of a list, a vault folder, a group's check-outs, the dashboard –
  the page loads again within about a second, and says so for a moment (*Updated from the server*). While a form holds
  text you typed, a dialog,
  menu or the assistant is open, the 3D view was turned or text is
  selected, it shows *Changed on the server since this page was loaded*
  with a *Reload* button instead; while a form is being sent or a file
  uploaded it waits. A tab in the background loads when you return to it;
  the dashboard loads at most every 10 seconds. The bell in the header follows every change. Your
  own actions never count as a change. Lists bound to no group – *Items*
  with its filters and search, the vault's search, *Favorites* and *Items
  without project group* – also show a new item, or one a change brought
  into the filter (a release for *State: Released*), when it lands on the
  page you see: the page asks the server whether the changed items fall
  into its own filter and page, with your read rights. All tabs of a browser share one connection to the server; over
  plain HTTP (no Web Locks in the browser) each visible page asks every 10
  seconds instead.
- **API – live feed (#603):** `GET /api/v1/feed?since=<cursor>` names what
  changed since an earlier answer's `cursor`, with the caller's read rights (kind, ids, numbers and the current lock
  holder of a revision – never an
  entry's summary or details); `reset: true` when the cursor is unknown,
  older than about 100 000 transactions or more than 500 entries behind.
  `GET /api/v1/feed/stream` is a `text/event-stream` that says `ready` and
  `change` (and a keep-alive comment every 20 s) and carries no data; at
  most 16 streams per user and 2 000 per server instance, each ends after
  about 15 minutes. Migration 0081 adds `audit_log.writer_xid`. Item and
  revision subjects name their item's group (`project_code`). The web UI
  reads the same feed and stream with its cookie session at
  `GET /live/feed` (plus the bell's unread count) and `GET /live/stream`;
  `GET /live/matches?page=&ids=` says which of up to 50 items a list page (`/items?…`, `/vault?…`) shows now.

- **Move the files of your own check-out in the file manager.** Move or drag
  a checked-out file into another folder of its group in Explorer, Finder or
  your file manager: TeamCraft Desktop notices it (one file of your
  check-out is gone from its place, exactly one folder of the group holds an
  untracked file of that name – Creo iterations count as one file). The
  Workspace tab and *Local changes* list it as *Moved by you* at its new
  place (with *moved from …*), *New on this computer* does not offer it as a
  new file, and *Get* puts no second copy at the old place. The check-in –
  the dialog ticks it, *Check in all* and *Local changes* include it – moves
  it on the server too and uploads a new version only when its content
  changed; *Park* does the same and keeps the check-out. Two missing files
  of one name, the name in two folders, a folder name the server would
  refuse or a very large group folder are not guessed at: the file stays *missing* and the copy *new*, as before. The
  Inventor add-in shows such a
  file as *Moved on this computer – the check-in moves it on the server
  too* (new file state `moved_locally` in the `teamcraft.cad` protocol; the
  line comes from the desktop app, so the first add-in version shows it
  too).
- **API – `POST /api/v1/revisions/stamps`:** `{ids: [revision id]}` (at most
    200) returns a stamp per revision the caller may read; it changes with the
         revision's lock, state and release, its files (version, folder, name), its
         BOM lines, the item's revisions and its archive mark. Unknown revisions and
         those of hidden groups are left out. Not logged as a read.
         `GET /items/{number}/revisions/{code}` carries the same `stamp`.
- **Inventor add-in (first version, Windows, Inventor 2025 and later).** A *TeamCraft* ribbon tab and a docked panel
  inside Inventor show the state
  of every open file – item, revision, lifecycle state, who has it checked
  out, whether it is up to date – with *Check out*, *Save and check in*, *Get latest* and *Show in TeamCraft*. Changing
  or saving a file you cannot
  check in (not checked out, checked out by someone else, released) warns
  first, once per file, with the reason and *Check out…*; a save asks again.
  The add-in holds no token and talks only to the desktop app over a
  channel only your Windows user can open; the desktop app checks every
  request and asks in its own window (check-out) or opens its own dialog (check-in, Get). Installed by hand for now
  (`plugins/cad-addins/inventor/install.ps1`); Inventor 2027 blocks the
  unsigned add-in until you untick *Block* in its Add-In Manager. Guide:
  *Inventor add-in*.
    - Desktop app: the link (`desktop/src/cadlink.rs`, protocol
      `teamcraft.cad` v1 with shared test vectors) – a per-user named pipe on
      Windows, a socket in a private folder on Linux and macOS; it writes
      `cad-link.json` so the add-in can offer *Start TeamCraft*.
    - `plugins/cad-addins`: a CAD-independent C# core (netstandard2.0, tested
      with a fake host in CI), the Windows parts, and the thin Inventor shell,
      which references the Inventor API assembly where Inventor installed it
      and never ships it. New workflow *CAD add-ins*.
    - Warnings after the first Inventor test: Inventor's own update of an
      assembly as it opens it (its parts changed on disk) no longer warns as if
      you had changed it – saving it still asks; and a document whose
      check-out ended while it stayed open in Inventor (checked in, discarded,
      released) warns again at the next change and asks again before the next
      save – before, it stayed silent once it had warned or been changed.
    - Large assemblies in Inventor get their states much sooner: the
      desktop app asks the server about six revisions at once instead of one
      after the other, and the queue to an add-in holds a whole round, so
      the states of an assembly with more than about a thousand open files
      no longer wait for the next minute's refresh.
    - A file the server moved to another folder (*Move to…*, #593) while it
      is open in Inventor says *Moved on the server to …* in the panel – close
      it, then *Get latest* moves your copy there; before, it showed no file
      state. The add-in's states also refresh after *Move to…* moved your
      copies and after *Delete locally* of an archived item.
    - **Desktop policy `CadAddins`** (ADMX/ADML, macOS profile, Linux JSON):
      `0` turns the link to the CAD add-ins off – the desktop app opens no
      pipe or socket, and the add-in says *Your organization turned off the
      TeamCraft add-ins …* instead of offering *Start TeamCraft* (`cad-link.json`
      gets `cad_addins: false`; older add-ins ignore it). Admin guide:
      *Deploying the desktop app*, where the `ShowDonateTag` row also moved
      back into the policy table from above the page title.

### Changed

- **Files of a checked-out revision no longer move on the server – not even
  your own.** *Move to…* (desktop app, `POST /api/v1/files/move`) and the
  web UI's *Move to folder* refuse a file whose revision anybody has checked
  out, the one who holds the check-out included: the server moved the file,
  but the changed copy stayed at its old place in the working folder, and
  the next check-in left those changes out while it still ended the
  check-out. The desktop app shows no *Move to…* for such files and the web
  UI no *Move to folder*; the refusal says *checked out by you – move the
  file in your working folder*. Moving a file inside your own check-out with
  `PATCH /api/v1/files/{id}` (`folder`) still works – the desktop app's
  check-in uses it.
- Development: a pull request that changes only documentation (`*.md`,
  `docs/`, `LICENSE`) no longer starts builds or tests – no guards, no book
  build, no desktop or server jobs; only the links check and the CI gates
  run (`scripts/ci-changes.sh`, `docs_only`; *What CI runs for a change* in
  the CI page). The plugin workflows skip Markdown in their folders too.
- **Desktop – *Local changes*:** for a file changed without a check-out, the
  ↶ *Discard my changes* beside its state is now framed and a little larger,
  and *Check out* beside it is only a link. A full *Check out* button next to
  a faint ↶ led people to take the lock when putting the server version back
  was what they wanted.

### Fixed

- **Desktop – *Check out and open* uses the working folder's Inventor
  project (#607):** a working folder without the group's `.ipj` (one where
  only this item was checked out) now gets it from the server first, so
  Inventor no longer opens the file with whatever project it had. A running
  Inventor with another project and no file open is switched to the working
  folder's project; with files open the file is not opened and the message
  says why (before, a second Inventor started – with the same, wrong
  project). With no Inventor running, `Inventor.exe` starts alone and the
  project is set through the API: `ipj.exe <project>` showed the *Inventor
  Project Editor* window instead of starting Inventor.

- **Desktop – open revision tabs follow the server:** a tab kept what it had
  loaded, so a check-in, check-out, release or new revision made by someone
  else on another computer stayed invisible until the tab was reloaded by
  hand – the tab showed an old version or "not checked out" as the current
  state. Now the app asks for the stamps of all open revision tabs in one
  request every 20 s while its window is visible, and when the window gets
  the focus back. The tab in front loads again at once (a short notice says
  so); while a dialog is open, the user types in the tab, or the 3D viewer
  or the graph is shown, a notice with *Reload* appears instead. Tabs behind
  it load again when they come to the front.
- Development: `node scripts/check-desktop-modules.mjs` passes on a Windows
  checkout. With CRLF line ends (`core.autocrlf`) it took no import line
  for one and reported every desktop module as *not reachable from
  main.js*; it now reads every file with LF line ends. CI on Linux was not
  affected. New test `scripts/check-desktop-modules.test.mjs` runs the check
  on a small tree with LF and with CRLF.
- **Desktop – *Check out and open* with no Inventor running:** Inventor
  started with whatever project was active last, so a file could open in the
  wrong project (references not found, or found in another folder). Now,
  when the working folder has an Inventor project file (`.ipj`), Inventor
  starts with that project – through `ipj.exe`, the program a double-click
  on the `.ipj` runs – and the file opens as soon as Inventor is ready. If
  Inventor still comes up with another project and nothing open, the app
  switches it to the right one through Inventor's API first. A problem after
  the start shows as a message. An Inventor that already runs is handled as
  before.

## [0.2.19] - 2026-12-14

### Mixed versions

- **Server update:** no migration and no new setting since 0.2.18, so the
  database is not touched. A server still on 0.2.17 or older applies the
  migrations of the releases in between at its first start (0.2.18: 0080);
  see the upgrade table in the admin guide.
- **This server, an older desktop app:** works as before. The server only
  gains `POST /files/current`; no route or field was removed or changed
  meaning. There is no version notice (same 0.2), and apps from 0.2.14 on
  offer the update in their update window (older apps never did, #493:
  install it by hand once). Until it is updated, the app keeps both
  symptoms of #593: in a larger working folder an outdated file can drop
  out of *Local changes* at the next scan, and a file someone else moved or
  renamed shows as *Not in working folder* while the copy is at its old
  place (its *Get* then fetches a second copy at the new place). An app
  older than 0.2.18 also meets what the 0.2.18 notes below say about
  archived items and moved files.
- **New desktop app, an older server:** works, without the version check of
  every file: the older server answers `POST /files/current` with 405, and
  the app goes on without it (checked by a desktop test against a fake
  server). *Local changes* still remembers what each comparison found, and
  the line under the list says how many revisions were not compared yet;
  the section then stays open instead of reading *Local changes 0*. A file
  moved on the server is still recognised in the revisions the scan
  compares and in the Workspace tab (*Moved on the server*), and *Get*
  moves the copy – that needs no new route. No version notice.
- **Which side first:** either order works; nothing breaks real work in
  between. Updating the server first gives every new app the full check at
  once.
- **No macOS installer:** like 0.2.17 and 0.2.18, this release has no
  `.dmg` or `.app.zip` (paused, no macOS runner). A Mac app is told about
  the release and its update window offers the release page.

### Added

- **API – `POST /api/v1/files/current` (#593):** `{ids: [file id]}` (at
  most 5000) returns the current `version`, `sha256`, `folder` and
  `filename` of each file the caller may read; unknown files and files of
  hidden groups are left out.

### Fixed

- **Desktop – outdated files no longer vanish from *Local changes*
  (#593):** one scan compares at most 100 revisions with the server and
  moves on to the next ones with every scan, so in a larger working folder a
  file found *outdated* dropped out of the list at the next scan – bringing
  the window to the front was enough – and the list could say *Local
  changes 0* while files were outdated. Now every scan also checks every
  file of the working folder for a newer version on the server in one
  request (`POST /files/current`), so an outdated file – or a conflict, when
  it was changed here as well – is listed wherever it is. The app also
  keeps what the server said about each revision and uses it in the scans
  that do not compare that revision again, as long as its files are
  unchanged (a *Get latest*, a check-in, a check-out or a change on the disk
  drops it; the next comparison replaces it). Such a revision says when it
  was compared (*as of 14:05*). The line under the list counts the
  revisions not compared yet and is shown even when the list is empty.
- **Desktop – a file moved or renamed on the server is no longer *Not in
  working folder* (#593):** when someone else moved or renamed a file (with *Move to…* on their computer or in the web
  UI), the copy here stayed at
  its old place, and *Local changes* and the Workspace tab looked for it
  only at the new place – the file was listed as *Not in working folder*
  although it was there (`GCU_Plate.ipt` in #593), and *Get* fetched a
  second copy beside it. Now the copy is found by its file id and listed as **Moved on the server**, with the place it
  is at; *Get latest* (or *Get
  files*) moves it to its new place first – with any change made to it,
  never overwriting anything – and only then fetches what is newer. A copy
  open in a CAD program stays where it is and the Get says so, without a
  second copy. The version check names every file's place, so this is found
  in every scan, also for revisions the scan does not compare; and an old
  entry left beside a copy at the new place is no longer listed as outdated
  or missing.

## [0.2.18] - 2026-12-13

### Mixed versions

- **Server update:** 0.2.18 applies migration 0080 (the CAD archive) at its
  first start; see the upgrade table in the admin guide.
- **No macOS installer:** like 0.2.17, this release has no `.dmg` or
  `.app.zip` (paused, no macOS runner). A Mac app is told about 0.2.18 and
  its update window offers the release page.
- **New desktop app, any older server:** the fixed *Get* (a copy of a file
  that is no longer at its place on the server is no name clash) works
  with every server – it asks `GET /files/{id}`, which older servers have.
- **This server, an older desktop app:** archived items are left out of its
  lists, its search and a *Get* of a whole group, because the server's item
  list leaves them out by default. A check-out of an archived item is refused
  with the reason. The old app has no trash button and no archive sections in
  its worklist; its users send items to the trash in the web UI.
- **New desktop app, an older server:** no trash button and no archive
  sections (the server has no archive routes); everything else works as
  before.
- **New desktop app, an older server – *Move to…*:** the dialog says that
  the server cannot move files yet (it needs 0.2.18); nothing else changes. **An older desktop app** has no *Move to…*;
  moves made by others show there
  as described below.

### Added

- **CAD archive with trash requests.** Old parts and abandoned variants
  leave the daily work without being deleted:
    - The red **trash** button (*Send to trash*: desktop toolbar, *Lifecycle*
      group after *Revise*; web *More* menu of a revision) archives an item at
      once for the managers of its project group and administrators. Other CAD
      editors of the group send a **trash request** instead; the tooltip says
      which, or why it is greyed out.
    - Trash requests wait in the worklist of the group's managers (without
      one: of the administrators), who are notified: red rows with **who pressed
      the button**, when and why, and the icon buttons *Archive* and *Keep*.
      The requester sees *My trash requests* with *Withdraw* and is told the
      decision. The web UI has the same on `/archive` and on the revision page.
    - An archived item keeps its revisions, files and history, but lists, the
      search, the suggestions, the file browser, the group size and a *Get* of a
      whole group leave it out (`GET /items?archived=only|include` finds it on
      purpose), and nothing of it changes until a manager restores it (409).
    - Not while a revision is checked out or in an open change order; an item
      that non-archived assemblies still use only with a confirmation that
      names them.
    - Desktop worklist **Archived, still on this computer**: archived items
      whose files are still in the working folder, with *Delete locally*. It
      deletes only files unchanged since they were copied, asks the server
      again first, and moves changed files to `.teamcraft/recovered/` only when
      you tick it – never deletes them.
    - REST: `GET /items/{number}/archive`, `POST /items/{number}/trash`,
      `POST /items/{number}/restore`, `GET /archive/requests`,
      `POST /archive/requests/{id}/decide`, `…/withdraw`,
      `POST /archive/lookup`; `GET /worklist` gains
      `archive_requests_to_decide` and `my_archive_requests`. Migration 0080.
      Audited as `item.archive_request`, `item.archive`, `item.archive_keep`,
      `item.archive_withdraw` and `item.restore`.
- **Move files to another folder** without a check-out. In the desktop *Files* view every file row has a *Move to…* icon
  (shown when the pointer
  is on the row); `Ctrl/Cmd+click` picks several files and a bar above the
  list offers *Move to…* for all of them. The dialog suggests the group's
  folders as you type and shows the preview of exactly that folder: per
  file from → to, the files that cannot move and why (released, checked out
  by somebody else, no CAD editor of the group, another file of that name
  already there), and the assemblies that use a file. Its button names how
  many files move and works only for the preview shown – nothing moves by
  accident; the toast afterwards has *Undo*. Your copies in the working
  folder follow at once (renamed, never overwritten; a file open in a CAD
  program stays and says so), and an item whose files all moved gets the
  new folder too. Server: `POST /api/v1/files/move` (`{files: [{file,
  folder}], dry_run}`, all or nothing, `services::moves`). On the other
  computers of the group the copy does not follow yet: there the file shows
  as missing at its new place until *Get latest*, and the old copy stays (`docs/OPEN_WORK.md`).
- **SEE Electrical files are recognised** (#558): workspaces (projects,
  `.sep`) and symbol databases (`.ses`) of SEE Electrical (IGE+XAO) get their
  format, the program family *SEE Electrical* and the kind *Electronics*;
  searching for "SEE Electrical" or "IGE+XAO" finds them. Both are Microsoft
  Access databases, and only files with Access' header count – a TIFF `.sep`
  or a Specctra `.ses` session file of a PCB autorouter stays unknown. No
  preview or thumbnail; the desktop app opens them with the system's default
  application. Files uploaded before are classified when the server starts.

### Fixed

- Desktop *Get*: a copy of a file that is **no longer at its place on the
  server** – its item was deleted, the file moved, renamed or removed – no
  longer blocks the place as a name clash. Get asks the server about each
  copy of another item's file at the place of a file it gets (`GET /files/{id}`); an unchanged copy is replaced, a
  changed one is kept
  and named (*your changed copy of … – move or rename it*). Before, a part
  created anew after its old item was deleted could not be got (*… taken by PRT-…*).
- Desktop *Get project groups* and *CAD setup*: the dialogs no longer show a
  stray "null" line (a `null` passed to `replaceChildren` became text).
- **SOLIDWORKS no longer starts a second time** for every *Check out and
  open* (#557). The desktop app started `SLDWORKS.exe <file>` each time,
  which always opens a new SOLIDWORKS session – SOLIDWORKS then complained
  about its log file. On Windows a running SOLIDWORKS is now asked to open
  the file, as a running Inventor already was (#350): the installation the
  group asks for, or any one when the group's default names no version; a
  file that is already open, or loaded with an open assembly, comes to the
  front. When SOLIDWORKS cannot be asked (started as administrator, still
  starting, a dialog open) a new instance starts and the message says why.
- **SketchUp 2019 and 2020 files whose tags have line styles** get their 3D
  preview (#577) – before, the preview said *This SketchUp 2019 file cannot
  be read: legacy .skp parse failed*. The vendored SketchUp reader OpenSKP is
  updated from 1.5.0 to 1.8.0 (MIT, unchanged copy, `vendor/README.md`),
  which also reads SketchUp 3 files and more of the classic format.
  OpenSKP's colours are linear since 1.7.0; TeamCraft's preview uses none,
  so nothing else changes.

- Desktop worklist, *New on this computer*: the rows of **new empty
  folders** no longer break in the narrow navigator. Their text buttons *Create in TeamCraft* and *Delete* wrapped
  inside the row and covered the
  rows below; now each folder is one line with three small icons – a folder
  with a plus (*Create in TeamCraft*), a bin (*Delete*) and × (ignore), each
  with its name as tooltip and for screen readers. The section's count now
  counts the empty folders and the supplier downloads too, as the rail does
  – it said 0 above a list of folders.

### Security

- `lettre` (e-mail delivery of notifications) 0.11.24 → 0.11.26 with
  `email-encoding` 0.4.4, for RUSTSEC-2026-0665 to RUSTSEC-2026-0669 (header
  and SMTP command injection through line breaks, a quadratic line-ending
  conversion, among others). TeamCraft uses only the SMTP transport of
  `lettre` (no file transport).

## [0.2.17] - 2026-12-09

### Mixed versions

- **This server, desktop app 0.2.16 or 0.2.15 still installed:** works as
  before. The old app's search field has no live suggestions, and its Search
  view shows *Nothing found.* where the new one offers similar items. Its *Add line…* picker gets the new ranking and,
  with fewer than 10 matches,
  similar items at the end – without the *Similar* hint.
- **New desktop app on a 0.2.13–0.2.16 server:** the live suggestions work
  with the old `GET /items/suggest` – ordered by text rank, no similar items –
  and the Search view offers no *Did you mean*. Before 0.2.13 the suggestions
  come from the item search (`GET /items?q=`).
- **No macOS installer:** 0.2.17 has no `.dmg` or `.app.zip` (see *Changed*).
  A Mac app is told about 0.2.17; its update window shows the notes and the
  release page, but no *Update now*.
- **0.2.16 has no GitHub Release:** its tag and its image (`ghcr.io/warr-ev/teamcraft:0.2.16`) exist, but its release
  was not
  published (no macOS runner). Apps of 0.2.15 are offered 0.2.17 directly; the
  notes of 0.2.16 are below.

### Added

- **Live suggestions in the search field (#583).** As you type in the search
  field at the top – web header and desktop title bar – a list opens under it
  with the matching items and their preview pictures, like the search of an
  operating system: the exact item number first, then numbers and names that
  start with the text, then other matches (description, attributes, file
  name). A click or ↑/↓ and Enter opens the item; Enter without a chosen row
  runs the full search as before (the desktop list ends with *Search
  everything for …*). Esc closes the list.
- **Search forgives typing errors (#583).** A text of 4 or more characters
  also finds items whose number or name is *similar* – a letter missing, added
  or swapped (`brackt` finds *Bracket*): in the suggestions after the matches
  when fewer than 10 matched, marked *Similar number or name*, and in the
  item search as *Did you mean one of these?* when it found nothing (web
  item list, desktop Search view, `similar` in `GET /api/v1/items`). Only
  items you may read; pg_trgm word similarity over the existing trigram
  indexes, no new migration.

### Changed

- **Suggestions are ranked (#583).** `GET /items/suggest` (also the BOM
  component picker) orders its rows by the exact number, a number or a word of
  the name that starts with the text, then the rest – no longer by text rank
  alone – and each row says whether it is `similar` and gives
  `thumbnail_sha256`.
- **The macOS desktop installer is paused.** GitHub had no macOS arm64 runner
  for the release of 0.2.16, so its GitHub Release was never published.
  `release.yml` no longer builds the `.dmg` and `.app.zip` until macOS runners
  are reliable again; on a Mac, build the app from source ([platforms/macos.md](platforms/macos.md)).

### Fixed

- **Release build on Windows on ARM.** The `windows-11-arm` runner image lost
  `unzip`, so installing the Tauri CLI through `cargo-binstall` failed and
  would have kept this release from being published. That runner now builds
  the Tauri CLI with `cargo install` (cached).

## [0.2.16] - 2026-12-09

### Mixed versions

- **This server, desktop app 0.2.15 still installed:** works as before. The
  group size line and the *CAD setup* dialog come only with the new app. *Files* also lists the folders created on
  purpose while they are empty,
  with 0 files, because the existing folder listing now includes them. The
  old app shows them like any other folder. It cannot create or remove them,
  and it does not offer the empty folders of the working folder.
  The old app asks for the preview meshes without `Accept-Encoding: gzip`
  and gets them uncompressed, as before.
- **New desktop app, server still 0.2.15:** works. *Get project groups*
  shows no size line (no `GET /projects/{code}/size`). *CAD setup* says that
  the server is too old to list it (no `GET /projects/{code}/cad-setup`). *New on this computer* offers no empty
  folders: there is no
  `GET /projects/{code}/folders`, and the app offers nothing it cannot
  compare. The app asks for gzip-compressed meshes; the older server sends
  them uncompressed, which the app reads as before. The background watch,
  the new *Local changes* tools and the item tabs that follow a check-in
  need nothing from the server.
- **Version notice:** none in either direction, since both are 0.2. The
  update notice of a 0.2.15 app offers 0.2.16.

### Added

- **Empty folders** in a project group: a folder can be created on purpose
  and is listed for everyone in the group while it holds nothing yet – for
  example a sub-folder prepared for a team member's sub-assembly.
  `POST/DELETE /api/v1/projects/{code}/folders` (editors of the group,
  audited as `folder.create` / `folder.remove`), `GET …/folders` (every
  folder of the group); the file browser (web vault explorer, desktop *Files*) lists created folders with 0 files;
  migration `0079`
  (`project_folders`). The desktop app finds empty folders made in the
  working folder and lists the ones TeamCraft does not know yet under *New
  on this computer*: **Create in TeamCraft**, **Delete** (only while it is
  empty) or ignore.

- Desktop: the working folder is **watched in the background**. Every 15 s
  the app takes a cheap stamp of the files it tracks (size, time, read-only
  flag and the times of their folders – no content, no server;
  `working_folder_stamp`, `desktop/src/folderwatch.rs`); when it changed and
  settled, *Local changes* and *New on this computer* are scanned again, and
  every 10 minutes anyway. Files a CAD program saved without a check-out (Inventor's *Save All*) are told at once, with
  *Show in the worklist*. *Settings → Watch the working folder in the background* (on by default).
  No operating-system file watcher: the crates for it are not under a licence
  of the allow list, and network shares and virtual-machine folders often
  send no events.

- Desktop, *Get project groups*: before it starts, a line says what the
  ticked groups hold at most – *Up to 2.3 GiB: 3 410 files of 1 240 items*,
  for the released rule with the items without a release that are skipped (#422). New `GET /api/v1/projects/{code}/size`
  (`items`, files and bytes of
  the latest and of the latest released revisions, visible items only).
- Desktop, Projects page: **CAD setup** of a group for its managers and
  administrators (#422) – read-only: the default CAD program, the group's
  Inventor project files, what breaks the rules of the admin guide *Set up
  CAD programs* (none while Inventor is the default, two in one folder, none
  at the top, nested ones) and what each user sets once. New
  `GET /api/v1/projects/{code}/cad-setup` (`default_cad`,
  `default_cad_version`, `project_files`, `more`).

- Desktop worklist, **Local changes** (#578, #576): **Find in local
  changes** filters by file name, folder, item number or state; a box on
  every item and revision line ticks all its files; **Tick…** ticks the
  files of one kind among the ones shown (*Changed without a check-out*, *Ready to check in*, *Outdated or missing*,
  *Conflicts*, *All shown*, *None*); **Tick all changed without a check-out** next to the summary, so *Discard changes*
  puts every file saved without a check-out back at once.
- Desktop worklist: a line under the heading says whether the working
  folder is **still being checked** (*Checking the working folder – the
  lists below may still change*) or when it was checked last (#572).

### Changed

- Release checklist: every release says what happens with **mixed
  versions**. It covers the new server with the previous desktop app (people
  who have not updated yet) and the new desktop app with the previous server.
  The note goes in the changelog, the GitHub Release notes and the upgrade
  guide. Added after the fact for 0.2.14 and 0.2.15.
- 3D previews (#574): the server converts **one file per CPU core but one**
  at a time (at least 1, at most 8) instead of two – the first preview of a
  large assembly, where every part is converted once, no longer leaves most
  cores idle. New variable `TEAMCRAFT_PREVIEW_PARALLEL` (`0` = this default,
  up to 64); `teamcraft vault signatures --jobs` follows it.
- 3D previews (#574): preview meshes (`/files/{id}/mesh`,
  `/file-versions/{id}/mesh`, web and API) are sent **gzip-compressed** to
  clients that send `Accept-Encoding: gzip` – the browser, and the desktop
  app from this version on. Compressed while sent (fast level), no extra
  cache files; other clients get the mesh as before.
- Desktop worklist: after a check-in, park or *Discard changes* the files
  it took care of **leave *Local changes* at once** – in a large working
  folder the scan that follows took long enough to look as if the check-in
  had not worked (#578).

### Fixed

- Desktop: an **item tab that was open** kept showing *Checked out by you*
  after the revision was checked in from the worklist or with *Check in all*;
  it now loads again – the one in front at once, the others when they come
  to the front (#579).
- Scheduled CI runs of `main`:
    - **Mutation testing:** the weekly full run never finished. Each of its
      16 shards ran into the 4-hour job limit and was cancelled without
      results. It now uses 32 shards of about 300 mutants each. A shard that
      is still running after 225 minutes stops with a warning and uploads
      what it found so far.
    - **A flaky unit test** (`backupcrypt::tests::roundtrips_at_chunk_boundaries`)
      compared the first ciphertext byte of a 1-byte backup with the plain
      byte. With a random nonce the two are equal once in 256 runs, and that
      happened in the weekly run. The check now needs 16 bytes.
    - **Fuzzing:** a regression test for the `bomtable` crash (a sector chain
      past the FAT inside an `.xls`). The crash itself is fixed by calamine
      0.40, see *Security*.

### Security

- `serde_json` 1.0.154 → 1.0.157 in the server, the desktop app and the
  SolidCraft plugin (RUSTSEC-2026-0649: a `RawValue` read from a map could
  hold more than one JSON value; RUSTSEC-2026-0650: nested `RawValue`
  input could overflow the stack past the depth limit; RUSTSEC-2026-0659:
  a non-UTF-8 error message for a `bool` map key). TeamCraft reads no
  `RawValue`, but the advisories turned `cargo deny` red.
- `calamine` 0.38 → 0.40 for the BOM import from spreadsheets (RUSTSEC-2026-0628: crafted `.xls`, `.xlsb` and `.ods`
  files could panic
  the reader or make it allocate without bound). The server already reads
  spreadsheets only in the isolated `text-extract` child with memory and time
  limits, so such a file failed the import without affecting the server.
  0.40 rejects these files outright, and it reads ODS error cells (`#DIV/0!`) as errors; their text in the import stays
  the same.

## [0.2.15] - 2026-11-29

### Mixed versions

- **Server 0.2.15, desktop app 0.2.14 still installed:** works as before.
  The app shows no version notice (same 0.2 line), and its update notice
  offers 0.2.15. Every app gets the server-side changes with the upgrade:
  review requests leave the bell once they are answered, and searches that
  name a file format are faster. What 0.2.15 adds on the desktop – *Recent
  activity* on Home, new files in *Check in all*, the server version under
  the app version – comes only with the 0.2.15 app.
- **Desktop app 0.2.15, server still 0.2.14:** works, without one panel.
  Home has no *Recent activity* panel, because the server has no
  `GET /api/v1/activity` and the app leaves the panel out. New files in a
  check-in and the server version line work against 0.2.14 as well. No
  version notice appears.

### Added

- Desktop: **new files in a check-in** (#561). *Check in all*, *Check in
  selected* and *Check in…* first show the parts and assemblies under *New on
  this computer* – ticked when a file being checked in uses them (or a new
  sub-assembly that is used uses them), unticked otherwise; *Check in…* of
  one revision shows only the used ones. *Create items and check in* creates
  them as *Create items…* does (folder from where the file is, the duplicate
  checks of #359), parts first and every sub-assembly after the new files it
  uses, fills the BOM of each new assembly from its CAD file, checks them in,
  then runs the check-ins – so *Update the BOM from the CAD file* finds every
  new component. *Check in without them* keeps the old behaviour, and the
  result says what is still only on this computer. After a check-in whose
  BOM step names a new file as *not in TeamCraft*, a notice offers *Create
  items and update the BOM* (the new files and what they use; the assembly is
  checked out, its BOM updated and checked in again). *New on this computer*
  has a one-line hint about the order; the worklist's *Create items…* also
  creates parts first. New desktop command `new_files_used_by`
  (`desktop/src/newrefs.rs`): which of the given file names a CAD file in the
  working folder contains as a whole file name (ASCII/UTF-8 and UTF-16LE, as
  the server's reference scan reads them); `workspace_local_changes` reports
  the paths of the files to check in.
- Desktop: the **server's version** small below the app's version in the
  rail (#554), read from `GET /api/v1` after the sign-in; the tooltip names
  the server's address.

- Dashboard, *Recent activity*: **whose activity** on the heading's line. *Only others* hides your own entries – on by
  default for administrators
  and group managers, off for everybody else (unchanged). A people search
  adds chips: ticked = only the ticked people, unticked = never this
  person. One line, nothing wraps; the choice is kept per account in the
  browser (`localStorage`). The filter runs on the server (`audit::ActivityFilter`), visibility and redaction stay as
  they were.
  New web routes `/dashboard/activity` (the rows as a fragment) and
  `/users/suggest?q=` (people picker); `GET /api/v1/activity` takes
  `exclude_self=`, `include=` and `exclude=` (comma-separated user ids), its
  default stays *everyone*.
- Desktop, *New on this computer*: **supplier downloads** (#564). A STEP,
  IGES, Parasolid, ACIS or JT file goes with the native part saved from it –
  one item for both – also one folder apart or with a download time stamp in
  its name; matched when the part names the download (the import source a
  CAD program keeps, searched as ASCII and UTF-16LE) or by the same name
  without download additions, exactly one candidate. A download whose part
  is an item already is offered as **Add to item** (checked out for this
  and checked in again, after a confirmation that says which item and why);
  so is a new part saved from a download that is an item already.
  `desktop/src/companions.rs`.
- Desktop worklist, *Local changes*: **Discard my changes** (#559) – a small
  ↶ beside a modified file (and *Discard changes* for the ticked rows) puts
  back the server version the file was copied from. A byte-identical copy in
  the CAD program's backup folder (Inventor's `OldVersions`) is used first,
  otherwise that version is downloaded; the user's copies move to
  `.teamcraft/recovered/<date>`, and the restored file is read-only again
  unless it is checked out. A confirmation explains it in plain words – also
  why a file can change without a check-out (Inventor's *Save All*).
  `desktop/src/discard.rs`, command `workspace_discard`.
- `GET /api/v1/activity?limit=`: the recent activity the caller may see (the web dashboard's *Recent activity*, redacted
  the same way), newest
  first, 1–50 entries. The desktop Home tab shows it (#513 T9).
- Audit entries carry `user_display_name` (the user's current display name)
  next to `username` in the REST API and the CSV export's JSON (#513 T25).
- Guard test for read permissions, wider (#312): `tests/architecture_guards.rs`
  also scans the tables that copy item, revision and file content (`COPY_TABLES`: BOM lines, references, impacts,
  simulation values, bases
  and proposals, 3D notes, as-built data, change and request items,
  notifications, audit and access log, assistant threads, staged imports,
  upload sessions, webhook deliveries, favourites, watches, …) and service
  functions without an actor that a handler calls; guarded getters such as
  `files::get_version` and `lock_editable` count as guards. The 27 new
  findings were reviewed and are on `NOT_GUARDED` with their reasons; none
  leaked. `tests/read_permissions.rs` gives every kind of id a fixture of the
  hidden group or a listed reason (new: a 3D note, a deviation, a simulation
  basis, a member's upload session, a member for `/users/{id}`), and fails
  for a router source it does not read and for an MCP tool or prompt
  argument the outsiders' probe does not fill. PostgreSQL row-level security
  as a second layer is evaluated on a research page: not now.
- **Getting started card on Home** (desktop, #422): after the wizard was
  closed with *Don't show again*, Home shows its three steps as a card that
  ticks itself – *Where your files go* once the working folder exists, is set
  by the organization or a Get or own check-out used it; *Your project group*
  once one of your groups is in the working folder, with how to get a group
  when you have none; *Your first assembly* begun with your first check-out
  and done with your first check-in, which ends the loop (skipped for
  viewers). When everything is ticked it says so once and stays away on that
  connection; *Open Getting started…* reopens the wizard, *Hide* removes the
  card. Read-only, no new endpoint: it stores only the wizard's `done` mark
  per saved connection.

### Changed

- Desktop, *Check in…*: a new part or assembly next to the revision's files (same name, other format) is no longer a
  tick box but a choice – **New
  item** (the default: created in its folder before the check-in), *Add to
  ITEM/REV* (with the warning that a second model file of an item is usually
  wrong) or *Leave it on this computer* (#561). The link *New item from this
  file* is gone.
- Desktop worklist, *Local changes*: the state of a row no longer hides behind
  a long file name – only the name is cut with "…", the state always shows, and the row's buttons stay on its one line
  (they
  wrapped and spilled over the next rows). A modified file is marked with a
  small wrench instead of the *Modified* badge; a file changed without a
  check-out gets a small warning triangle (tooltip explains it) instead of the
  words *not checked out*. Locally changed files have their own colour (violet;
  cyan in the EndeavourOS skin) in the row and in the *Modified* badge, so they
  are no longer the amber of a check-out on the Home tab (`--st-local-*` in
  `shared/css/skins.css`).

UI review #513 – the decided themes:

- Web: one *Vault* entry in the main nav for the folder explorer and the
  item list; both pages switch between *Folders* and *List* above their
  title (T13).
- Web on phones (under 600 px): a bottom bar with *Dashboard*, *Changes*, *Requests* and *Search* replaces the
  sideways-scrolling nav; *Vault* and *Projects* are in the account menu, the primary action comes first and *Open
  review* stays on the review rows (T7).
- Web dashboard: the product counts are one slim line below the personal
  cards; *Get TeamCraft Desktop* moved into the account menu (T9).
- Web change page: the *Your review* card comes after the details, the
  affected revisions and the impact analysis, with a "Your review is pending"
  notice at the top; the request page decides after the discussion (T3).
- Web revision page: the section row is real tabs – one section at a time,
  linkable by `#hash` (`/revisions/{id}#bom` opens the Structure tab), links
  that do not fit move into *More ▾*; Lifecycle and Revisions are the cards
  beside the attributes on Overview, no tabs of their own (T5).
- Web revision page: *Edit revision attributes*, *Edit item* and *Change
  owner* say what they edit (T23).
- *Dependents to check*: the fix is a button (*Revise ASM-…*); dismissing a
  single row is *Acknowledge only this one…* in its row menu; the time shows
  once per group (T24).
- History tables show people by display name (login name as tooltip) and
  link only the record number in the sentence; review requests are marked
  read once the reviewer has decided or the change left review; a
  notification can be marked read on its own; notifications are grouped by
  day (T25).
- Secondary links (the BOM's group column, the change that released a
  dependent's source) are plain text-coloured links (T17).
- Desktop: the rail entry *Home* is now *Files* (Ctrl+1); *Home* is a pinned
  first tab that cannot be closed – the worklist as counts that open the
  Worklist, the product counts, *Recently opened* on this computer and the
  server's *Recent activity* (T1, T9).
- Desktop Worklist: sections with something in them come first, an empty
  one is one line that opens its explanation; the link from *Local changes*
  to the section below it is gone (T10).
- Desktop revision toolbar in one row: *Check out and open ▾* holds plain *Check out* and *Check out parts…*, *Open in
  CAD ▾* names the program and
  leads to the group's default; *Request change…*, *Watch* and *Agent* are in *More ▾*; the folder button is labelled
  *Show in folder* (T8).
- Desktop revision sub-tabs in the web UI's order, Graph, 3D viewer and
  Workspace last (T15).
- Desktop change tab: *Approve change* and *Reject* under the comment in *Your review*, with the meaning of the sign-off
  as on the web (T3).
- Desktop status bar: the server indicator says *Connected*, *Unencrypted*
  or *Offline*; the bell shows a dot for unread notifications and is pressed
  while they are open; the Worklist badge's tooltip says what it counts (T21).
- Desktop, *Check out and open* with Inventor already running (#483): with
  several Inventor versions installed and a project group that names no
  version, the Inventor you run opens the file – before, a second instance
  of the newest version started; the message names the version. The app now
  brings Inventor's window to the front itself (restored when minimized),
  because Windows lets only the program you clicked in raise a window, not
  the background script; an Inventor that is still starting is waited for;
  when the running Inventor cannot be asked, the message says why (Inventor
  or TeamCraft running as administrator, PowerShell restricted by a policy,
  still starting, busy, or the reason PowerShell gave for not running the
  script). Research page *Opening a file in the running CAD program*.
- Desktop Home draws again when nothing was opened on the computer yet or
  the server has no recent activity: a first sign-in no longer ends on the
  connect screen with "Cannot read properties of undefined (reading
  'filter')" (T9, #422).

Other changes:

- Item search: a query that names a file format (`solidworks`, `step`)
  checks the format of the latest revision's files first, before the
  substring and full-text conditions (#316). Such a query can match most of
  a vault (73 % of the items in the scale check); the results and the total
  are the same as before. Tested in `tests/search_listing.rs`
  (`a_format_name_matches_files_of_that_format`).
- Release checklist: a manual test of the daily CAD loop without the guide (#408) – someone who has not used TeamCraft
  before gets a project group,
  opens an assembly in Inventor, changes one of its parts in the context of
  the assembly and checks in both, and every step where they needed help is
  written down as a finding.
- Items without a project group (#310): `tests/ungrouped_items.rs` pins the
  rules the permissions guide describes – new items and master-data changes
  need a group (400), administrators see the count with the link to *Vault →
  Without group* on *Project groups*, other users do not, and such an item is
  readable by every user until it is moved into a group.

### Fixed

- Dashboard, *Recent activity*: *Only others* and the people chips did not
  narrow the feed for administrators – the visibility rule of
  `audit::recent` ended in `admins OR others` without parentheses, so the
  filter after it applied to the second branch only (`AND` binds first).
  The rule is one parenthesised expression now (unit test
  `the_visibility_clause_is_one_parenthesised_expression`; the database test
  `managers_and_admins_see_only_the_others_by_default` failed on `main`).
- Desktop worklist, *Local changes*: in the navigator's default width a row
  showed no file name at all and its buttons were cut off at the right edge (#556) – the state, the versions and the
  buttons left the name no room.
  A row now has two lines: the name and its state, then the versions and the
  buttons under the name.
- Desktop worklist: "Loading" no longer waits for the scans of the working
  folder (#555). The server's worklist shows at once; *Local changes* and *New on this computer* say "Comparing …" /
  "Looking …" until their scan is
  done (a rescan keeps the last result meanwhile), and a worklist that
  answers after the user moved on no longer replaces the other view. The
  scan of *Local changes* asks the server about 6 revisions at a time instead
  of one after the other (`localchanges::SERVER_CONCURRENCY`).
- Desktop: the last rules of the style sheet never applied – an unclosed
  block (`pre.usage-json`, *Show what is sent*) swallowed them, so the
  problem report's text and recent messages, the links in toasts and error
  lines, the update window's release notes, the busy cursor of the
  right-click menu and the quantity field of BOM lines had no style.
  `scripts/check-desktop-modules.mjs` now checks that every block of the
  style sheets of both apps is closed.
- Desktop: *Check in all*, *Check in selected* and *Check in and sign out*
  never sent *Update the BOM from the CAD file* (#407) – an assembly checked
  in that way kept its old BOM. Their dialogs now show the box (ticked by
  default every time, naming the assembly files) when a check-in includes an
  assembly file; *Check in and sign out* uses the default. The result lists
  the BOM changes per assembly. Park never updates the BOM.
- Desktop Home, *Files*: the favourite-folder banner is one line (★, the
  path with its last folder always visible, *Whole group*, *Remove
  favourite*) instead of three; what it means is in its tooltip and for
  screen readers.

## [0.2.14] - 2026-11-24

### Mixed versions

- **Server 0.2.14, desktop app 0.2.13 still installed:** works, but the
  0.2.13 app never offers the update (#493), so each person installs 0.2.14
  by hand once. The impact analysis of a change looks different in the old
  app. The change's own revisions are no longer listed as dependents, so
  there are no *in this change* rows any more. Each dependent shows only the
  first item it depends on (`relation`, `via_number`), not all of them (`paths`, #525). No version notice appears.
- **Desktop app 0.2.14, server still 0.2.13:** works, with three
  differences. Without `checked_out_by` in folder entries and structure
  nodes, the app recognises the user's own locks by display name. Two people
  with the same display name therefore both see a lock as their own in *Files* and the structure. The server does not
  say whether the user has
  checked in before (no `has_checked_in`). Someone who has worked on the
  server but holds no check-out right now therefore gets the first-start
  wizard again when they sign in on a new computer. Closing it once is
  enough; it is remembered for that connection. The impact analysis lists the change's own
  revisions as dependents, marked *in this change*, one link each. No
  version notice appears.

### Security

- Desktop: `cookie` 0.18.2 → 0.18.3 (RUSTSEC-2026-0594, private-cookie
  nonces can repeat after `fork()`; pulled in by Tauri). The app does not
  fork or use private cookies, but the advisory turned the weekly
  `cargo deny` check of `main` red.

### Fixed

- README screenshots replaced with the run of #545 (all 24, checked one by
  one): the desktop Home shows the files of the active group, the Graph and
  dark captures are right, and the images show the fixes of today (vault
  table in its card, full card headings, numbered lists, the 3D viewer
  controls, *Withdraw* in *More* for an administrator reviewer).
- Desktop: the STEP export at check-in exports parts and small assemblies
  only; an assembly file (`.iam`, Solid Edge `.asm`) larger than 5 MB is
  skipped, named in the check-in dialog and the result, and its 3D preview
  comes from the parts. An Inventor export of a 12 MB assembly had not
  finished after nine minutes (#342).
- Screenshots: the dark desktop run has its own profile. The light run is
  ended with kill, and the app reported that at its next start as a session
  that ended unexpectedly – the dialog took the first click of the dark run,
  so `desktop-home-dark.png` showed Home without a group (#424). The *Unreleased* section of this changelog has one
  *Fixed* heading again.
- Web: the *Items* table of the vault explorer fits its card at 1280 and
  1440 px – the name column takes the room that is left and ends in an
  ellipsis, and the table scrolls inside the card instead of running past
  its edge (#521).
- Web: a section link (revision page, simulation results, as-built) lands
  below the sticky top bar and section nav. Anchors clear the top bar on every
  page and, below a section nav, also the nav by its measured height (app.js
  sets `--section-nav-h`, so a taller nav – larger fonts, zoom, a classic
  scrollbar under its list – is cleared too); the screenshot script scrolls
  with `scrollIntoView` and so the same way (#523).
- Web: error pages offer *Details for a bug report* only for server errors (5xx); a 404 – also an object hidden by
  need-to-know – is no bug. A
  signed-in user's 404 or 403 is shown inside the app with the top bar, *Back* and *Dashboard* (#524).
- Web: *Built on* of an as-built unit (card and *Built units* list) is shown
  in the viewer's date format like the other dates of the card, the same day
  in every time zone, instead of as an ISO date (#527).
- Desktop, *Get project groups* (#449): *Stop* keeps the dialog open (*Stopping…*) and shows the *Stopped* step instead
  of closing it; while the
- Desktop, *Get project groups* (#449): *Stop* keeps the dialog open and
  shows the *Stopped* step instead of closing it, once the file being copied
  has ended; until then *Close* may hide the dialog (the result comes as a
  message, and a new Get waits until the stopped one has ended); while the
  Get runs the dialog is modal, so Escape or a click beside it no longer
  hides it with the Get still running – a second Get could then run at the
  same time (#498); the revision rule and the groups are locked and the rule
  is taken once, so switching it midway no longer mixes revisions or marks
  the groups as fully fetched (#499); an earlier error of the dialog is
  cleared when a new run starts (#500); a name clash is listed once, among
  the problems, in the singular for one clash (#501); "everything was up to date" shows only when items
  were got and nothing failed or stopped, and a run where every item was
  skipped says *Nothing to get*.
- Desktop, *Report…* (#471): the worklist's "Could not compare with the
  server" is kept for the report's recent messages once per scan, not on
  every redraw (window focus, refresh), and a message equal to one of the
  last five is not kept again, so repeats no longer push older errors out;
  the 3D viewer's errors on the canvas and the problems of *Check in all*
  are kept for the recent messages too; Escape in the report dialog opened
  from a dialog's error closes only the report, not the dialog underneath
  with its input (#502).
- Desktop: follow-ups of the lock refresh (#451). The *Check-outs* tab keeps
  polling after a failed reload, an older answer (a slow poll after *Refresh*) no longer paints over a newer one, a tab
  that comes to the
  front because its neighbour was closed loads again, and a repaint keeps
  the keyboard focus on the revision it was on. *Force unlock* of someone
  else's lock clears the Home row's marker at once, and a re-marked row's
  tooltip names the new holder.
- Desktop: whether a lock is yours is decided by your account, not your
  display name – a colleague with the same name no longer shows as you, and
  a rename no longer turns your locks into someone else's.
  `GET /projects/{code}/files` and the structure endpoints send the
  holder's id (`checked_out_by`) for it (#503).
- Desktop: after signing out and in again (another user or server), Home
  no longer shows the previous user's worklist, and the first worklist of
  the new session no longer marks the previous user's locks as released (#504). A worklist answer or a scan of the
  working folder (*New on this
  computer*, *Local changes*) still on its way at the sign-out is dropped
  instead of being drawn for the next user.
- Desktop: worklist answers that arrive out of order no longer leave a
  stale worklist (rail count, *Check in all*, Home) or mark a released row
  as checked out (#505).
- Desktop update check: versions compare by SemVer precedence, so a tester
  on `0.3.0-rc.1` is told about `0.3.0-rc.2` (and `rc.10` beats `rc.9`,
  whatever GitHub's order) instead of hearing "up to date" (#529); build
  metadata with a hyphen (`0.3.0+build-1`) no longer makes a release a
  pre-release (#530).
- Desktop update window: when the offered version does not fit the
  connected server, *Update now* asks first and the release button reads *All releases* and opens the release list
  instead of the page of the
  version just warned of (#468).
- Desktop update window: *Update now* waits for every running transfer –
  also the check-ins of *Local changes*, *Check in all* and sign-out, the
  new-item upload, *Get project groups*, the folder import, *Add files…*,
  the move of the workspace and every Get or check-out (two at once each
  count, not only the shared progress bar), counted
  explicitly – and no longer refuses because a dialog shows an idle status
  line; the check is repeated before the swap, the restart and the
  installer start (#531, #532).
- Desktop update window: closing *Replace TeamCraft and restart?* or *Close
  TeamCraft and install?* with Esc or a click beside it counts as *Not now*
  instead of leaving *Update now* disabled, and Esc closes only the dialog
  on top (#534).
- Desktop update window: when the files were replaced but the new version
  does not start, the window says so and offers *Restart now* and *Close
  TeamCraft* instead of a second *Update now* that cannot work – also when
  the window is opened again; two overlapping swaps are refused (#466).
- Desktop in-place update (#466): only a folder unpacked from the portable
  zip (its `README.txt` or the new `.teamcraft-portable` marker) is updated
  in place – an MSI installed into a folder of one's choice or a
  `TeamCraft.exe` copied elsewhere gets no *Update now* – the window points to the release page (#533); a
  `README.txt`/`LICENSE.txt` of the user's own next to the app is left
  alone, an existing `*.old` is never renamed over, and the next start
  removes only the files the swap listed; each instance unpacks into its own
  staging folder, which a second instance's start no longer deletes; a
  failed AppImage copy leaves no partial `<name>.new`.
- Desktop: the highlighted next step of a revision you have just checked out (nothing changed yet) is *Open in CAD*, no
  longer *Release…*. Local
  changes, versions parked since the check-out or an unreadable working
  folder highlight *Check in…*; *Release…* is highlighted only when the
  revision is checked in, can be released and the newest upload made in this
  revision is your own – files *Revise* carried over from the previous
  revision and a cancelled check-out do not count. The rule is a pure module (`desktop/ui/js/next-step.js`) tested by
  `scripts/desktop-next-step.test.mjs`
  in the CI job `ui` (#536, UI review #513 T2).
- Desktop: a disabled primary button (e.g. *Start* in the Agent navigator
  while it starts) looked enabled – `button.primary` came after
  `button:disabled`. Disabled primary and danger buttons, and primary ones
  with `aria-disabled="true"`, are now greyed out in every skin (#516).
- Desktop change tab: an administrator who is a reviewer but not the creator
  saw *Withdraw* enabled next to *Approve change*. *Withdraw* is the
  creator's action in the toolbar; the administrator's override is *Withdraw (administrator)* in *More ▾* and asks for a
  confirmation first (`withdrawAction` in `release-rules.js`, tested) (#517).
- Desktop: the two *Check in all* buttons (Worklist navigator, Home card *Checked out by me*) had contradicting
  tooltips; both now use one text
  that says what the button does: check-outs without local changes are
  checked in, the ones with modified or new files are listed first to check
  them in with their files, conflicts stay checked out (#520).
- Assistant (web and desktop): a numbered list whose items are separated by
  blank lines (a "loose" list) stays one list instead of showing "1." on
  every item, and a list that starts at another number keeps it (`<ol start>`); fixed in `shared/js/markdown.js` and its
  Rust twin
  `assistant::render_markdown`, pinned by new cases in
  `shared/test-vectors/markdown.json` (#514). As in CommonMark, two numbered
  lists with only a blank line between them are now one list (a vector pins
  it); text or a heading between them still starts a new list.
- Web and desktop: an element hidden with the `hidden` attribute stays
  hidden – `button { display: inline-flex }` showed the web assistant's *Cancel* button while idle; `[hidden]` now
  always wins (`shared/css/components.css`, #515); a guard test fails on any
  `display: … !important` in the stylesheets of both apps that does not hide.
- Web: the standalone assistant page (`/assistant`) no longer marks *Dashboard* as the current section, and the current
  entry of the main nav
  and the Admin menu carries `aria-current="page"` for screen readers (#522).
- Desktop: the *Graph* tab draws the assemblies whose BOM uses the item
  above it (the where-used parents that *At a glance* counts); before, only
  items that reference it were drawn, so a part's graph showed the part
  alone (#518). While that list loads, a loading line stands above the
  canvas instead of an empty pane.
- `scripts/desktop-graph-check.mjs` serves every module `graph.js` imports (it served a fixed list, so `graph-rules.js`
  and
  `/static/shared/js/format.js` were missing and the check failed at its
  first wait), and a new CI job `graph` in `.github/workflows/desktop.yml`
  runs it in WebKit and Chromium with a pinned Playwright.
- `scripts/screenshots.sh` stops when the click into the mast's graph
  missed (`desktop-graph` the same image as `desktop-graph-nav`, #528).
- Desktop: the note of a graph with nothing around the item (and the one
  about neighbours shown without preview) sits above the canvas instead of
  at its bottom edge, which was out of view on smaller windows (#519).
- `scripts/screenshots.sh`: the demo agent quotes the change order and the
  change request the run created – `DEMO_ECO`/`DEMO_ECR` are exported
  before the desktop app starts, which hands them to the agent (#528).

- Impact analysis of a change (web, desktop, `GET /changes/{number}/impact`,
  MCP `get_change`): an assembly reached through several revisions of the
  change appeared once per level (e.g. on level 1 and level 2 for the same
  link), and the change's own revisions were listed as dependents. Now each
  dependent appears once, on its nearest level, with every item it depends
  on there (`paths`, the page shows up to three and a count), and the
  change's own revisions are left out (the walk still goes on through them);
  the `in_change` field is gone, and `root_item_ids` names every item of
  the change a row is reached from (`root_item_id` is the first of them).
  The desktop app still marks rows *in this change* from older servers (#525).
- 3D viewer (web and desktop): the *flip* label of the section plane no
  longer wraps under its checkbox; the *Z up* toggle keeps its text (its
  accessible name) and shows its state with `aria-pressed` and a pressed
  style instead of switching to *Y up*; *Export STL* is not
  offered for simulation results with a result field, which STL would drop (#526).
- Desktop: a check-out or check-in from Home marks the row (lock colour and
  icon) at once instead of after leaving Home and coming back; the *Check-outs* tab of a group is loaded again each time
  it comes to the
  front and, while in front, every 30 seconds and when the window gets the
  focus back, so it shows the current state and other people's check-outs
  without *Refresh* (#451).
- Desktop: *Get project groups* ends with a clear result instead of a status
  line under the progress bar – *Done* with a tick and the counts, or *Finished with problems* / *Stopped* with every
  problem listed, *Open
  working folder* and *Close*; while it copies, *Get files* is disabled and *Close* reads *Stop* (#449).
- `desktop/README.md`: the *Ko-fi tag* row stood above the title instead of
  in the feature table, and *Revision tabs* was in the table twice with
  different details; one merged row now (#486).
- Desktop: *Check out and open* reuses a running Inventor again when the
  working folder has no Inventor project file (`.ipj`) – Inventor always has
  a project active (Default at least), so the check compared it with nothing
  and always started a second instance. Calls Inventor rejects while busy
  are retried for 10 seconds, and an Inventor that runs but cannot be asked (started as administrator) gives a note
  instead of silently starting a new
  instance (#483).
- Desktop, reusing a running Inventor (#483): an Inventor that keeps the
  script waiting past the 20-second limit gives the *did not answer* note
  too, instead of a silent new instance (the questions before the answer
  stop after 14 seconds); an Inventor of another Windows session (another
  user on a remote desktop server, fast user switching) or a hidden
  automation run no longer gives the *started as administrator* note – only
  a visible Inventor in the user's own session counts. Every call to Inventor, also
  reading the active project and looking up the open documents, is asked
  again while Inventor is busy.
- Desktop: when a running Inventor took the file but could not open it (locked or broken file, Inventor busy, a part
  already loaded as a hidden
  reference of an open assembly), the app now shows an error with the
  reason instead of nothing; a part loaded only as a reference is opened in
  its own window (#508).
- Desktop: the update window no longer tells you to install the desktop
  version you already have – when this app fits the server and the offered
  update does not, it says to keep this version until the server is
  upgraded (#468).
- Desktop usage report (#473): a report sent while you switched the report
  off is no longer written back into the settings; a newer day's report that
  became due during the send is kept instead of deleted (#509); *Show what
  is sent* says the report is switched off instead of showing an empty
  report; the error of the switch has *Report…* with its inputs like the
  other settings.
- Desktop: a setting that could not be saved (read-only or full settings
  folder) no longer stays changed in memory while the window shows the old
  value – e.g. a usage report switched back on that was counted and sent
  while the box showed it off (#510). What is already in effect is still
  remembered for the session when the save fails: the started local server (*Try TeamCraft on this computer*), the
  started agent and its model.
- Desktop: the update check never found a release – it asked GitHub for
  `releases/latest`, which leaves out pre-releases, and every 0.x release is
  published as one. It reads the list of releases now and offers the newest
  plain version (a release candidate only to an app that is one); *Release
  page* opens the offered version's page (#493).
- CI: the comment of the shared component picker named its issue as
  "#419", which the no-literal-colours guard of `shared/css/` reads as a
  hex colour; it says "issue 419" now.
- CI on `main` is green again (after #419, #420, #407, #459):
    - the BOM component picker (`.picker-*`) and `.visually-hidden` were styled
      in both app stylesheets; they are shared components now (`shared/css/components.css`), the web keeps its popup as
      a context rule;
    - the thumbnail link of the item list has an accessible name;
    - the module docs of `services::bom_references` linked a private function;
    - `bom_references::load_files` is named in the visibility guard's
      `NOT_GUARDED` list (both callers check the revision first);
    - the viewer's mouse-scheme test compared an array of the sandbox with
      `assert.deepEqual`.
- Screenshots: `scripts/screenshots.sh` clicked the old places in the desktop
  app. The worklist gained the sections *Local changes* and *New on this
  computer* and the action bar of a revision wraps to two rows at 1440 px, so
  the change order and the Graph tab were never opened and `desktop-change`,
  `desktop-graph` and `desktop-graph-nav` showed the revision tab. The click
  positions follow the new layout; the change order and the Graph tab open
  again. Still open: `desktop-graph` – the graph of the mounting bracket shows
  no card of the assembly above it to click, so it repeats `desktop-graph-nav`
  (neither image is used in the README).

- CI: the import check of the desktop modules (`scripts/check-desktop-modules.mjs`)
  reported uses that are none – a `$` inside a regular expression (`/^\d+$/`)
  as a use of `core.js`'s `$`, and the start of `else` as a use of
  `shared/js/dom.js`'s `el` – and failed the *desktop UI* job. It now skips
  regex contents and compares whole names.
- Desktop: `desktop/ui/js/revision.js` started with three stray lines (a
  copy of its data block, left by a merge), so the file did not parse – the
  Revision tab could not load, and the *desktop UI* check failed on `main`.
- CI: `tests/checkin_bom.rs` (#407) compared with one-element arrays built
  by `[x.clone()]`, which clippy refuses (`cloned_ref_to_slice_refs`); it
  uses `std::slice::from_ref` now. Server and desktop are clippy-clean on
  all targets.

### Changed

- **Getting started opens your first assembly** (desktop, #422, #478): the
  first-start wizard has one job now – bring you to a real assembly of your
  project group with *Check out and open* in front of you. At most three
  read-only steps: *Where your files go* (working folder, *Change…*, *Open
  folder* – only for a folder that exists –, the CAD programs found on this
  computer), *Your project group* (only with several groups; without one it
  says how to get one – *Create a project group* for CAD editors, *Copy user
  name* for viewers) and *Your first assembly* (what *Check out and open*
  does, naming the program for files of the group's program by the same
  rule as the chip next to the button;
  up to five assemblies of the group with their picture and **Show**
  *number* – for CAD editors only free assemblies in work (with a message
  when none is), so the revision tab opens with *Check out and open* highlighted;
  viewers get the group's assemblies in any state and no check-out promise; *Finish and show <group> in Home*). The
  server, sign-in, CAD setup and
  daily-loop pages are gone: the connection is one header line, the daily
  loop a one-time tip on the revision tab until your first check-in or
  cancelled check-out. The wizard creates no file or folder, gets and checks
  out nothing, writes nothing to the server, changes no other preference (the navigator shows *Files* for this run only)
  and has no step for any
  one CAD program; how a group sets up its CAD programs is the new admin
  page *Set up CAD programs for a project group*. It is remembered **per
  saved connection** (the old app-wide value moves onto the connection that
  was active), does not open for accounts that already have check-outs or
  have checked in before on that server (`has_checked_in`, new in
  `GET /api/v1/worklist`: a file version of theirs is stored), and the update notice, *Support us* tag and keychain
  warning wait until it is closed. Texts in
  the shared catalogs (English, German). Research page *The first start of
  the desktop app*. Rules tested by `scripts/desktop-onboarding-rules.test.mjs`.
  The nodes of `GET /projects/{code}/structure` and `…/revisions/{code}/structure`
  carry the lock holder's user id (`checked_out_by`) next to the name, so
  clients decide "checked out by me" by id, not by the display name.
- `CONTRIBUTING.md` is short now: ways to contribute, bug reports, the
  screenshots, the main code conventions, dependencies and branding, *Your own
  work only*, pull requests and the licence. New pull request policy: every
  pull request is squash-merged into one commit, its size is up to the
  contributor, CI does not have to be green for a merge but must be before a
  release, and contributions from outside the maintainers get a strict
  security review – one that tries to sneak in a vulnerability is closed
  without discussion. The development setup moved into the README's new *Development* section, below the features and
  screenshots; the checks, the
  CI table, the guard tests, the scale check and merging into the new book
  page *Checks, CI and merging* (`docs/src/dev/ci.md`); how releases are built
  into the *Release checklist*; the design rules and the translated UI into *Shared UI*.
- Desktop: the *Support us on Ko-fi* tag and the update notice in the status
  bar are pills now – one rounded shape around the label and its *×*, orange
  for Ko-fi, green for a new version. They sit side by side and never
  overlap; in a narrow window the workspace path shortens first, then the
  pill labels end in an ellipsis. The update pill says *TeamCraft x.y.z is
  available*; the installed version moved into its tooltip.
- README: seven more screenshots (revision page, STEP in 3D, change request,
  FEA result, notifications, review policy, desktop worklist) in a collapsed *More screenshots* block at the end of
  *Features*.
- README: fresh screenshots of the web UI and the desktop app at 0.2.13 (the desktop change order after the script fix
  below).
- README: restructured in place. *Who it is for* comes first, the screenshots
  sit beside the feature groups they show instead of in one gallery at the
  end, single sign-on, offboarding, audit log, branding, monitoring, webhooks
  and backups are described once under *Enterprise management*, *Planned* is
  a section of its own, *Quick start* and *Download* no longer lead with the
  paused *with local server* installer, and the download details and the
  third-party licence table fold into collapsible blocks. No feature text
  moved out of the README.

### Added

- **Desktop: the version a server needs** (#468). When this app or the offered
  update does not fit the connected server, the update window says which
  desktop version the server needs (*Your server runs 0.3.0 and needs
  TeamCraft Desktop 0.3.x*) and whether the update is it; the notice after
  connecting to a server that does not fit names that version too, instead
  of "the matching desktop app version".
- **Desktop: *Report…* on the errors shown in place** (#471): a list or tab
  that could not be loaded, the new-item file check, *No BOM lines found* in
  the BOM import preview, the error on the 3D view (unreadable model,
  graphics memory) and the problems of *Check in all* now offer *Report…*
  like the toasts. Reports from change orders, change requests and settings
  name their key inputs (number and status, reviewer or decision, the
  setting and its new value).
- **Desktop: switch off the usage report** (#473): *Settings → Privacy →
  Send an anonymous usage report*. Off, nothing is counted, kept or sent and
  the counts not sent yet are deleted. The desktop policy `UsageStatistics`
  now fixes the switch either way (`0` off, `1` on, *Set by your
  organization*); without it each user chooses.
- **Release checklist: desktop update test** (#469): a manual script per install
  type (Windows `.msi`, `-setup.exe` and portable zip, macOS `.dmg`,
  AppImage, Flatpak, `.deb`/`.rpm`) for each release candidate – the notice,
  the update window, *Skip this version*, *Remind me later*, the download,
  checksum and policy cases; linked from `CONTRIBUTING.md`.
- **Desktop: the portable zip and the AppImage update themselves** (#466):
  *Update now* in the update window replaces the running copy in place after *Replace and restart* and starts the new
  version. The old files are moved
  aside and removed at the next start; a folder the app may not write into,
  or any failed step, changes nothing and offers the verified file instead.
- **Panning in the 3D viewer** (#459), in the browser and the desktop app:
  every drag only rotated before. Right or middle drag, Shift or Ctrl + drag,
  a drag with both buttons, two fingers on a touch screen and Shift + arrow
  keys move the model sideways; *Reset view* centres it again. The new **mouse setting** below the view chooses which
  button rotates and which
  pans (left, right or middle drag rotates; Shift + middle pans or rotates),
  kept per browser and app. Right and middle drags no longer open the
  context menu or start autoscroll on the canvas.

## [0.2.13] - 2026-11-22

### Fixed

- CI: the self-test of `scripts/ci-changes.sh` expected a desktop UI script (`desktop/ui/js/local-changes.js`, #416) to
  skip the desktop Rust jobs,
  but the table now runs them for every desktop UI script (#448); the
  `changes` job of every workflow failed on `main`.
- CI: the desktop tests of *Local changes* (#416) built one-element slices
  with `&[x.clone()]`, which clippy 1.100 refuses (`cloned_ref_to_slice_refs`); they use `std::slice::from_ref` now.

### Added

- **Desktop: "Support us on Ko-fi" tag** (#403). Once per start of the app the
  status bar shows a small tag; a click opens the Ko-fi page of the
  association that develops TeamCraft (`https://ko-fi.com/warr_ev`, fixed in
  the app) in the browser and hides it, *×* only hides it. Reconnecting,
  switching server or reloading the window does not show it again (held in
  memory only). Nothing is loaded from ko-fi.com and nothing is sent or
  counted before the click. *Settings → Support TeamCraft* switches it off (`donate_tag` in the settings file); the new
  desktop policy `ShowDonateTag`
  turns it off (`0`) or keeps it on (`1`) – in the ADMX with English and
  German ADML, the macOS profile and the Linux `policies.json`. Texts in
  English and German.

- **3D preview of E57 point clouds** (#373). Laser-scanner exports (`.e57`,
  ASTM E2807) open in the viewer like LAS: every scan is placed by its pose (rotation and translation), so multi-station
  scans line up; cartesian or
  spherical coordinates, float or scaled-integer values, colours scaled by
  `colorLimits`, otherwise the intensity as a colour-mapped field; points
  marked invalid, embedded images and unknown fields are left out; metres
  become millimetres. The CRC-32C of every 1 KiB page is checked first, so a
  damaged file is refused with a message instead of shown wrong. Own bounded
  reader in the isolated preview process (`src/mesh/e57.rs`, no new crate),
  fuzz target `e57`; research page *3D preview of E57 point clouds*.
- **Thinned point clouds say so.** A cloud with more points than the preview
  shows (3 million) is thinned evenly, and the line below the viewer now says *thinned for the preview from N points* –
  E57, LAS, PTS/XYZ and point-only
  OFF files (flag 8 of the `TCMESH01` mesh). Previews cached before keep
  their old line until the cache is rebuilt.
- **E57 and large scans:** E57 shares `TEAMCRAFT_PREVIEW_MAX_MESH_MB`
  (256 MB); the admin guide now says to raise it, and the preview memory limit
  to about the file size plus 100 MB, to preview larger scans.

### Fixed

- PTS/XYZ files whose point count was underestimated from their first lines
  failed with *point cloud not thinned out*; the reader now drops every second
  kept point and doubles its stride when it reaches the budget, so the kept
  points stay evenly spread over the whole file.
- **Desktop: one *Local changes* list for the whole working folder** (#416):
  a worklist section next to *New on this computer* lists every file of the
  working folder that is modified, outdated, in conflict, new (a companion
  such as a STEP export) or missing, grouped by item – also a file changed
  after clearing its read-only flag without a check-out, and files outdated
  because somebody checked in a newer version, without opening their item.
  Each row and each selection offers *Check out (keep my file)*, *Get latest*, *Check in selected* (the *Check in all*
  flow), *Merge…* for a conflict and *Folder*. The count joins the worklist badge on the rail. The scan
  (`local_changes_scan`, `desktop/src/localchanges.rs`) compares
  `state.json` with the disk first (no network; unchanged files are never
  read, at most 512 MiB hashed per scan) and then the Workspace status of at
  most 100 revisions (local changes first, then own check-outs, then a window
  over the rest that moves on with every scan, so outdated files anywhere in
  the folder are found over successive scans). The scan only compares: it
  sets no read-only flags and writes no state. A check-in from the list takes
  every changed file of the revision along (the check-in releases the
  check-out; the dialog names the unticked ones and offers *Park* instead).
  It runs when the worklist opens or is refreshed and when the window gets
  the focus back (at most every 15 s), and at once after a check-out,
  check-in, park, cancelled check-out or Get. The list rules are in
  `desktop/ui/js/local-changes.js`, tested by
  `scripts/desktop-local-changes.test.mjs`.
- **Check-in: *Update the BOM from the CAD file*** (#407): a box in the web
  check-in form and the desktop app's *Check in…*, ticked by default every
  time, shown when the revision has an assembly whose references are read (an
  assembly item, an assembly file, or an NX part, STEP file or SolidCraft
  design with counted instances – `bom_structure` in `file-status` for the
  desktop app; not for a plain part check-in). The plan of *Create BOM from
  CAD references…* is applied to the version being checked in, in the
  check-in's transaction: new children added, quantities the CAD file counts
  corrected (never from an *assumed 1*), circular children refused, no line
  removed – lines the CAD file no longer uses are kept and reported, as are
  referenced files TeamCraft does not have. The result says what changed (*BOM: 4 lines added, 1 quantity changed · …*).
  REST API: the multipart
  field `bom_from_references` on `POST …/checkin` and in the body of
  `POST /uploads/{id}/finish` (off by default), the answer adds `bom`;
  audit `bom.from_references` with `"source": "checkin"`. *Park* never
  changes the BOM. Parts still in the assembly but only excluded from its BOM
  there are not reported as *no longer in the CAD file*; the manual plan no
  longer holds a database connection while it reads the CAD files.

- CI on `main` is green again: the comment of the shared text-selection rule (#436) quoted two hex colours, which the
  no-literal-colours guard of
  `shared/css/` counts as colours in the stylesheet.

### Changed

- BOM from CAD references: SolidCraft designs with linked designs count as
  structure files (their placements are the quantities); the guides now name
  Inventor and SolidCraft as sources of instance counts too.
- Desktop: drag and drop of files from Explorer, Finder or the file manager onto the window (#418). On a revision tab
  you have checked out (or that *Add files…* would check out) the drop opens *Add files…*; elsewhere it opens *New item*
  with the files. A frame shows what the drop does; frozen revisions, revisions checked out by someone else, viewers and
  editors without a group are refused with the reason. Only regular files are taken (folders are skipped), with the same
  checks as the file dialog. Tab reordering keeps working (pointer events, not HTML5 drag and drop).
- **Getting started in the desktop app** (#422): after the first sign-in
  TeamCraft Desktop opens a short wizard – server (skipped when a policy fixes
  it), sign-in, the working folder (*Change…*, *Open folder*), *Get project
  groups…* for your groups (latest revision, also in work; skipped without
  groups or when they are already fetched), the CAD setup for information (the Inventor `.ipj`, NX load options and
  Solid Edge search paths a later
  version will create – nothing is created now) and the daily loop *Check out
  and open* → save in CAD → *Check in…*, ending in *Finish and open* with
  one of your groups: its files open in Home, ready for *Check out and open*
  on the assembly. Every step but the last can be skipped; *Finish*
  or *Don't show again* is kept in the settings (`onboarding`), and *Help →
  Getting Started…* opens it again. The wizard creates no file or folder by
  itself. Step rules in `desktop/ui/js/onboarding-rules.js`, tested by
  `scripts/desktop-onboarding-rules.test.mjs`.
- **Check out several parts of an assembly at once** (#415): `POST /api/v1/checkouts`
  takes a list of revisions (by id, or item and code) and checks them out in one
  transaction with a result per revision – the ones that can be taken are checked
  out, the rest are reported with a reason (`not_found`, `released`, `in_review`,
  `locked`, `forbidden`), so one released or locked part does not stop the others.
  The rows are locked in a fixed order, so overlapping batches cannot deadlock and
  every revision has one winner; each changed revision gets its own
  `revision.checkout` audit record. A server batch rather than one call per part:
  one round trip and one consistent moment for the whole set, with the rules of
  the single check-out in one place. TeamCraft Desktop: *Check out parts…* on an
  assembly (revision toolbar and *Structure* tab) shows the structure as a tree
  with check boxes, state and lock holder (parts that cannot be checked out are
  disabled with the reason), checks out the ticked ones in one step, makes their
  files in the working folder writable and lists what was refused.
- **BOM components picked by search** (#419, UX B5 of #408): *Add component*
  on the web BOM card lists matching items as you type part of their number,
  name or file name – with the preview image from the CAD file, latest
  revision, state, project group and the file name that matched; ↑/↓, Enter
  and Esc work, and without JavaScript the field still takes the exact item
  number. The desktop app's *Structure* tab gets *Add line…* with the same
  picker, an editable quantity and *Remove* on every first-level line of an
  own check-out. New routes: `GET /items/suggest` (web session) and
  `GET /api/v1/items/suggest`; both use the item search with the user's read
  rights, so items of restricted groups the user is not in never appear (at
  most 10 rows, nothing for fewer than 2 characters).
- **Request ids** (#381): every answer of the server carries an
  `x-request-id` header (a new UUID, or a reverse proxy's own id of 1–64
  characters `[A-Za-z0-9-]`), the request's log line records it as
  `request_id`, and the web UI's error pages show it under *Details for a bug
  report* and in *Copy details*.
- **Desktop: key inputs in problem reports** (#381): *Report…* on an error
  now names what the action worked on – project group, item, revision, file
  and format, the ticked files of a check-in, the options of a BOM or folder
  import – for check-out, check-in and park, *Get files*, opening files, the
  3D preview and STL export, STEP exports, new items, adding files, BOM and
  folder imports and request attachments. Names and short values only (a path
  is reduced to its file name, at most 12 values of 200 characters); a 3D
  preview that cannot be loaded from the server now also shows an error
  message with *Report…*.
- SolidCraft design properties (#367): part number, revision, description, project, author, organisation and licence are
  read from `.sc` designs at upload and check-in (bounded, text values only, migration `0078_file_properties`), listed
  under the file on the revision page and in the desktop app, returned as `properties`/`properties_line` with the file
  in the REST API (and `design_properties` in the MCP file briefs), and found by the full-text search. The revision
  page – web and desktop – shows a notice when they differ from the item number, revision code or name
  (`property_mismatches` of `GET /api/v1/items/{n}/revisions/{c}`) – worked out on every view, nothing is changed
  automatically. A new item created in the web UI with a design and no name takes the design's description; the
  desktop's *New item* (and *Create items…* of the worklist) and *Import a CAD folder* fill an empty description from
  it.
- **Thumbnails in lists** (#420): the picture of a revision's main model (the
  rule of the revision page, now in `services::thumbnails`; a stand-alone JT
  file after the native files) heads every row of the web item list and its
  search results, the vault explorer, and the desktop app's Home *Files*, *All items*, *Structure* and the search. The
  list answers carry
  `thumbnail_file_id` / `thumbnail_sha256` (`GET /items`, `/favorites`, the
  structure levels) or per file `thumbnail` / `sha256` (`GET
  /projects/{code}/files`), filled for the whole page in one query; the
  images load lazily (web `loading="lazy"`, desktop only for rows in view)
  and are cached by content hash. New: `GET /revisions/{id}/thumbnail` on
  web and REST API (404 without a picture or read access); thumbnail
  responses answer `If-None-Match` with 304 (not for assemblies composed from
  their parts' previews, whose picture changes with a component). Similar-part hits use the same
  picture rule.

- **Usage statistics: the desktop app counts every listed action** (#383).
  Besides check-out, check-in, park, get files, open in CAD, 3D preview and
  STEP exports, the daily report now also counts BOM imports (not the
  preview), folder imports that created items, new items, releases (a change
  created from *Release…*), cancelled check-outs, submitted searches and
  answered assistant questions – still only counts, never names, numbers or
  search terms. A test checks that every name of the fixed list has a place
  in the app that counts it.

## [0.2.12] - 2026-11-22

### Security

- Client address: `X-Forwarded-For` is read only from trusted proxies (`TEAMCRAFT_TRUSTED_PROXIES`, default loopback;
  the Docker install trusts the Docker networks while the port is published on loopback), walked from the right
  (GHSA-98v7-pm3r-5934, F20).
- OIDC: the ID token signature is checked against the provider's `jwks_uri` (RS/PS 256–512, ES256/ES384, HS256–512 with
  the client secret); `http://` issuers and provider endpoints are refused except on loopback (GHSA-864x-fmpf-4p73, F6).
- BOM and result imports: spreadsheets are read in the isolated `text-extract` child (`--format sheet`) with memory and
  time limits, ZIP containers capped at 256 MiB unpacked; CSV, STEP and designs on a blocking thread
  (GHSA-54vc-vgp2-8whr, F13).
- Windows: parser children get a memory limit through a job object (GHSA-7q9q-g6rr-pc58, F11).
- Malware scan: files larger than `TEAMCRAFT_CLAMD_MAX_MB` are refused (413, chunked uploads at the start) unless
  `TEAMCRAFT_CLAMD_OVERSIZE=store` (GHSA-qw27-m6gj-m6wm).
- Dependencies: `url` 2.5.9 in the server and the desktop app (RUSTSEC-2026-0592, stack overflow in `Url::origin()` on
  nested `blob:` URLs).

### Added

- **Empty states that name the next step** (#423, part of #408): no project
  group → *Create a project group* for CAD editors, "ask a manager of a group
  to add you" for viewers (vault, *Projects*, desktop *Home* and *Projects*);
  an empty project group → *New item* / *Import BOM* in the vault and *Import CAD folder…* / *New item* on desktop
  *Home* for those who may create
  items in it (CAD editors outside the group are asked to have a manager add
  them); *New on this computer* without suggestions → *Get…* with the active
  group ticked; the empty review, check-out and change lists of the dashboard,
  the desktop *Home* tab and the desktop worklist say how work arrives there;
  an empty working folder of a revision names the next step by check-out.
  Viewer accounts see a note on the dashboard, the desktop *Home* tab and atop
  the desktop worklist
  that editing needs the CAD editor role and that a server administrator
  grants it. The texts are in the i18n catalogs (`empty.*`, English and
  German); the desktop app loads its catalog before the first view draws.
  Tests: `every_template_renders` renders the dashboard and the vault as
  editor and viewer, `scripts/desktop-empty-rules.test.mjs` checks the
  desktop rules (`ui/js/empty-rules.js`).
- **Check-outs of a project group as a graph** (#428): administrators and
  the group's managers see who has what checked out right now – *Check-outs*
  on the group page (`/projects/{id}/checkouts`) and a lock button next to
  the group under *Projects* in the desktop app (a *Check-outs* tab). The
  graph puts the people on the left and the revisions they hold on the right,
  one line per check-out, coloured by how long it has been held (today,
  1–7 days, longer); a deactivated holder is marked. A list per person
  follows; a click opens the revision. `GET /api/v1/projects/{code}/checkouts`
  gives the same data, `GET /api/v1/me` names the groups a user manages (`managed_projects`). Web and desktop draw the
  same layout (`services::lock_overview::graph`, `desktop/ui/js/lock-layout.js`), styled
  once in `shared/css/components.css`.

- **UX for CAD users, first quick wins** (#408):
    - **Preview at the top of the revision page** (#412): the picture of the
      main model – the assembly before the part before a model file before the
      drawing – stands next to the title block and opens its 3D view.
    - **Revision and version explained in place** (#414): a **?** next to *Revision* and *Version* (web UI and desktop
      app) says in one sentence
      what each level is – on hover and on keyboard focus.
    - **Glossary** (#410): `docs/src/guide/glossary.md` explains items,
      revisions, versions, states, check out / get / park / check in, change
      requests and change orders in CAD terms.
    - **Desktop: right-click menu on items** (#417): items and files in the
      navigator, Home *Files* / *All items* / *Structure*, the worklist's
      check-outs and the Graph cards open a menu – *Check out and open* (or *Open in CAD* and *Check in…* for your own
      check-out), *Check out*, *Get…*, *Show in folder*, *Copy number*, *Where used*, *Request change…*, *Open in
      browser*. Same rules as the toolbar: a greyed-out entry says why
      in its tooltip. Shift+F10 and the context-menu key open it on the row
      that has the focus.
    - **Section nav on the revision page** (#421): a bar under the title block
      links every card of the page – Overview, Lifecycle, Revisions, Files,
      Structure, References, Where used, Changes, History and the cards only
      some items have – with counts; it stays under the top bar while you
      scroll and marks the section in view.
    - **Get TeamCraft Desktop** (#411): the dashboard and the revision page link
      the desktop app; `TEAMCRAFT_DESKTOP_DOWNLOAD_URL` points the links at
      your own download page (`off` hides them; default: the project's release
      page).

- **SolidCraft plugin: answers you can see.** SolidCraft shows the result of a
  plugin entry only for read entries, so *TeamCraft status*, *Check for
  TeamCraft* and *TeamCraft live status* are read entries again, over
  `document.inspect`; until now their answers never appeared in SolidCraft's
  dialog. *check* and *live* also say when the design has unsaved changes.
  The BOM and linked-design checks moved to *Check assembly for TeamCraft*
  (an edit entry: its findings go to the CLI, MCP and the assistant).
  Requests now have one file per revision and action, so asking twice does
  not ask twice, and *live* shows requests the desktop app has not taken yet.
  16 cases pass on SolidCraft 0.45.0.
- **Desktop: the problem-report tracker as a policy** (#378, #381). The
  managed-deployment policy `ReportUrl` (registry, macOS profile,
  `/etc/teamcraft/policies.json`; ADMX/ADML and examples updated) names the
  help desk's issue form *Report a problem* opens; *Settings → Report problems
  to* then shows *Set by your organization*. Only http(s) addresses count.
- **SolidCraft plugin ↔ desktop app** (research page *Talking to the desktop
  app from inside SolidCraft*). SolidCraft plugins have no network, so the
  plugin and the desktop app share `<working folder>/.teamcraft/solidcraft`:
  the app writes a heartbeat and the state of each revision it shows, the
  plugin's new entries read it and leave requests – *TeamCraft live status*, *Check out in TeamCraft*, *Check in with
  TeamCraft*, *Open in TeamCraft*.
  The app checks each request (a revision of its working folder, a known
  action, fresh, small, a regular file), asks before a check-out and opens its
  check-in dialog for a check-in. The app not running is never an error: the
  plugin says so and shows what the app last knew; a request waits 10 minutes.
  The old entries need no folder. 14 cases in `plugins/solidcraft/tests/` run
  on the real SolidCraft (`solidcraft-cli plugin test --require-cases`), and
  `build.sh` also makes the `.zip` SolidCraft installs.
- **SolidCraft designs show their picture** (#364). The preview image of a
  `.sc` design is the PNG SolidCraft embeds when saving with its model, read
  from the ZIP container with size and CRC checks and shown only when its key
  names the SHA-256 of this document and of the picture; unknown versions or
  damaged archives simply show none (`src/scdesign.rs`).
- **SolidCraft assemblies reference their linked designs** (#365). The
  designs an assembly links (*Insert Design*) are its file references, with
  the number of placements as instance count, so where-used, *Create BOM
  from CAD references* and the desktop's dependent files work for SolidCraft;
  read from the ZIP or JSON document, unknown fields ignored. New fuzz target
  `scdesign`. Run `teamcraft rescan-references --format solidcraft-design`
  once for designs stored before.
- **Desktop: designs open in SolidCraft** (#370). The Workspace tab marks a
  SolidCraft design that SolidCraft has open (its `.~<file>.lock`, stale
  locks ignored) with the computer and user, and the check-in dialog warns
  that unsaved changes there are not checked in.
- **Desktop: STEP export of SolidCraft designs** (#368). *STEP* in the
  Workspace tab and *Create STEP exports … first* at check-in export `.sc`
  designs through SolidCraft's `solidcraft-cli` on Windows, macOS and Linux (`SOLIDCRAFT_CLI`, `PATH` or the default
  install folders). A failed export
  – any program – no longer stops the check-in: the file is checked in
  without its STEP and the result says why.
- **Desktop: item data into SolidCraft designs** (#369). *Item data* in the
  Workspace tab writes the item number, revision and name into a checked-out
  SolidCraft design's properties (and TeamCraft's ids and server under
  `teamcraft.pdm`) through `solidcraft-cli`; refused while the design is
  read-only or open in SolidCraft.
- **TeamCraft plugin for SolidCraft** (`plugins/solidcraft`). A WebAssembly
  component for SolidCraft's plugin runtime: *TeamCraft status*, *Check for
  TeamCraft* (part numbers, BOM rows, linked designs), *Link to TeamCraft
  item* and *Unlink*; works offline on the open design. Built and tested by
  the new workflow *SolidCraft plugin*.
- **SolidCraft BOM CSV import** (part of #366). *Import BOM* recognises the
  CSV SolidCraft's bill of materials writes: `definition` is the name, and
  its counts – counted in all – become quantities per parent row (a count
  that does not divide evenly is kept and reported); `revision` and the
  amount column `quantity` are extra columns.
- **BOM import from a SolidCraft design** (#366). *Import BOM* (web and
  desktop) also takes a `.sc` assembly: its components and placements become
  the lines – part properties, placement counts, purchased/standard parts not
  expanded, phantoms passed through, reference components left out (`src/scbom.rs`, fuzzed by the `scdesign` target).
- **Translated UI, first part: English and German** (#379). Message
  catalogs in `shared/i18n/` (stable IDs, whole sentences with named
  placeholders, plural forms), read by the server (`src/i18n.rs`, `t()` in
  templates) and the desktop app (`shared/js/i18n.js`). The web header
  follows the browser's `Accept-Language` (exactly, then by base language,
  then English); the desktop app has *Settings → Language*. Guard tests check
  IDs, placeholders and plural forms. Translated so far: the web header and
  the desktop *Settings* dialog.
- **Usage statistics** (#383). The desktop apps send their own TeamCraft
  server one anonymous report per day of use (`POST /api/v1/usage`: a random
  installation id, versions, system, package, active minutes, counts of fixed
  actions and STEP exports – never content; *Settings → Privacy → Show what is
  sent*). *Admin → Usage statistics* shows installations and action counts
  and can share an aggregate (sizes in classes, features on/off) with the
  TeamCraft developers once a day – **off by default**, sent only to
  `TEAMCRAFT_USAGE_STATISTICS_URL`; `TEAMCRAFT_USAGE_STATISTICS`,
  `DO_NOT_TRACK` and `TEAMCRAFT_NO_TELEMETRY` fix it, `teamcraft local` and
  live demos never send. New page *Privacy: what TeamCraft sends*.
- **Desktop: report a problem from any error** (#381). Every error message (and *Help → Report a Problem…*) opens one
  review dialog, prefilled with
  the action, its key inputs, the error and the versions, optionally the
  session's recent error messages – redacted like crash reports. Nothing is
  sent without a click: *Open issue form* (GitHub or the tracker under *Settings → Report problems to*), *Copy report*,
  *Save report…*. Web error
  pages get *Copy details*.
- **Desktop: update window with verified downloads** (#377). The update
  notice opens a window with the release notes, *Update now* / *Download*, *Skip this version*, *Remind me later* (three
  days) and the release page. *Update now* downloads this installation's file (MSI, setup.exe, portable
  zip, dmg, AppImage) and checks it against the release's `SHA256SUMS.txt` –
  a mismatch or missing line deletes it; a verified Windows installer starts
  after a question and the app closes, a `.dmg` opens. Package installations
  get the package-manager way. *Help → Check for Updates…* checks at once.
- **Desktop: managed deployment policies** (#378). IT departments preset
  `ServerUrl` (+ `AllowOtherServers`), `CheckForUpdates`,
  `CrashReportPrompt`, `WorkspaceRoot`, `OrganizationName` and
  `UsageStatistics` per computer or user: Windows registry (`Software\Policies\TeamCraft`, HKLM wins; ADMX/ADML
  templates for Group
  Policy and Intune), a macOS configuration profile, or
  `/etc/teamcraft/policies.json` on Linux. Read once at start, never sent;
  wrong types count as not set; fixed settings show *Set by your
  organization*, and *Managed by …* appears in Settings and About. The
  templates ship with each release as
  `teamcraft-desktop-policies-<version>.zip`.
- **German Group Policy texts** (#378): `deploy/desktop-policies/windows/de-DE/TeamCraft.adml`
  shows the TeamCraft Desktop policies in German in the Group Policy editor (same string and presentation IDs as
  `en-US`, checked by
  `tests/architecture_guards.rs`); it ships in the policy zip.

### Fixed

- **Selected text is visible in every skin**, in the desktop app and on the
  web: a selection now takes the skin's primary colour with its text colour.
  It used the background of selected rows before, which in the dark skins is
  barely lighter than a text field – in the CachyOS skin, Ctrl+A in the
  server address of *Switch server…* selected the text but showed nothing.
  One rule in `shared/css/components.css` instead of one per app.
- **`url` 2.5.9 (RUSTSEC-2026-0592)**: `url` 2.5.8 overflowed the stack in
  `Url::origin()` on nested `blob:` URLs; `cargo deny` refuses it. Server and
  desktop lockfiles now take `url` 2.5.9 and the `form_urlencoded` 1.2.3 it
  needs (same dependencies otherwise).

- **Same words in the web UI and the desktop app** (#410): the desktop
  toolbar says *Edit attributes* like the web UI, the web UI's *More* menu
  says *Release…* like the desktop toolbar (was *Release via new change…*),
  and both search fields read *Search numbers, names, files …*.
- **Web check-out says that it copies no files** (#411): the notice and the
  button's tooltip explain that the browser only takes the lock, and that
  TeamCraft Desktop's *Check out and open* copies the files and opens them.
- **Desktop: the check-in icon no longer looks like the download icon**
  (#409): *Check in…* and *Check in all* show an arrow up out of the tray; *Get…* keeps the arrow down into it.
- **No SHA-256 column in the file lists** (#413): the hash moved into the
  tooltip of the version and *⋯ → Copy SHA-256* (web), into the tooltip of
  the version (desktop) – the space goes to file name and folder.
- **Stale tooltips and broken doc passages** (#426): the desktop update
  notice (it opens the update window, not the release page), the worklist's *Check in all* (it offers to check in local
  changes first), the roles table
  of *Concepts* (one *Viewer* row, renders as a table again) and a garbled
  sentence in the desktop guide.
- **Desktop: problem reports name the server version** (#381). *Report a
  problem* always left it out (nothing set it); the app now asks the server (`GET /api/v1`) once per run and per server
  switch.

- **CI on `main` is green again.** The usage statistics page (#383) gives
  its table headers a `scope` (accessibility check), its background and
  reporting functions are named in the audit guard's `NOT_AUDITED` list with
  their reasons, the web module list is in rustfmt's order, and the error
  page test expects the escaped `/` MiniJinja writes (#381).
- **SolidCraft plugin: *status* and *check* run again, and each button has
  its own label.** SolidCraft refused both with *permission denied: edit
  command document.metadata from read entry*, because it classes the
  commands they read with as edit commands, so they are now declared `edit`
  (they still change nothing). The four ribbon buttons, all labelled *TeamCraft* before, now read *TeamCraft status*,
  *Check for TeamCraft*, *Link to TeamCraft item* and *Unlink from TeamCraft*.
  Failures explain themselves: bad input names the field, damaged TeamCraft
  data in a design is reported with the fix, and *check* never reports *ready* when it could not read the BOM or the
  linked designs. All four
  entries were run on SolidCraft 0.45.0 (flatpak) through `solidcraft-cli`.
- **Desktop: a slow STEP export no longer holds the check-in hostage**
  (#342). With *Create STEP exports* ticked, the files are uploaded first (parked), then exported, then checked in with
  the STEP files. *Cancel*
  during an export skips it and ends the Inventor or Solid Edge the export
  started; the progress shows how long the export has taken. Calls Inventor
  rejects while busy are retried for a minute, and the whole error output of
  a failed export is kept in `export-logs/` (named in the message).

### Changed

- **Releases without the installers *with local server*** (paused, to make
  releases faster): `release.yml` no longer builds the desktop installers *with local server*
  (`TeamCraft-with-local-server_…`, job `local-server`
  switched off) nor the server builds only they needed – the Windows x64
  server archive (no longer a release download) and the macOS sidecar. The
  next releases have the Linux server archives and the regular desktop
  installers. To try TeamCraft, use `teamcraft local` or the live demo; how to
  switch the job on again is in CONTRIBUTING.md ("Releases"). An installed *TeamCraft Local* finds no matching file in
  these releases – its update
  window offers the release page instead.
- **Pull requests that still need work are opened as drafts** (CLAUDE.md, *Git rules*).

- **Desktop: checked-out files stand out in Home** (#362). A checked-out row
  in the *Files* view and the *Structure* tree gets one marker in the lock
  colour – a bar at its left edge and a light tint of the row – whoever holds
  the lock; the text colour is unchanged.

### Documentation

- **Research page *CAD add-ins: Inventor and Siemens NX first*** (#425):
  extension mechanism and runtime (Inventor 2025–2026 on .NET 8, 2027 on
  .NET 10 templates; NX Open journals vs signed startup applications and the
  author licence), events, UI, licences (vendor assemblies referenced, never
  redistributed), build and tests (a CAD-independent core with a fake host,
  FreeCAD as the reference add-in for CI), install and update (*Settings →
  CAD add-ins*, a `CadAddins` policy). Decision: an Inventor MVP, an NX MVP
  after the licence check, both talking to the desktop app over per-user
  local IPC (protocol `teamcraft.cad` v1, no token in the add-in, requests are
  untrusted intents). Nothing of it is built yet.

## [0.2.11] - 2026-11-21

### Added

- **New items from files on this computer** (#359). *New* in the desktop app
  takes group and folder from where a file is in the working folder
  (`<working folder>/GRAKSLER/Design/Struktur/Bracket.ipt` → group
  `GRAKSLER`, folder `Design/Struktur`; every file keeps its own folder, files
  picked from elsewhere are copied into the item's folder, never moved, and
  nothing in the working folder is overwritten), so the item lands on the
  server where the assemblies of everybody else expect it – before, the
  files of a new item went to the top of the group. Duplicates are refused
  before anything is created: a file that belongs to an item already (tracked, or added with *Add files…*), a file
  another item has at the same
  place, and – unless *Create anyway* – the same file name in another folder
  of the group; the same content is a warning. The new read-only endpoint
  `POST /api/v1/projects/{code}/file-check` answers per file with
  `same_place`, `same_name` and `same_content` (the current files – the
  latest revision of every item –, compared case-insensitively and in NFC; up
  to 200 files; a hidden group answers 404 like an unknown one). The upload's
  new flags `refuse_clash` and `refuse_same_name` (multipart fields of
  `POST …/revisions/{code}/files` and `…/checkin`, also covering the chunked
  sessions listed in `uploads`; JSON fields of `POST /api/v1/uploads`, kept
  with the session, migration `0076_upload_session_clash_guard`) let the
  server check the same again while it stores the files, under an advisory
  lock of the group: a file new in the revision is refused with 409 when
  another item of the group has it in that folder (the item's folder when the
  upload names none) – with `refuse_same_name` also under that name in any
  other folder –, and nothing of a refused request is stored, so of two
  people creating the same new file at once one gets the 409. New versions
  are never refused; without the flags nothing changes for other clients. The
  item is created with an idempotency key from its main file, so *Create*
  after a lost answer or a failed upload finds the item made the first time,
  and the uploaded files are recorded in `state.json`. The worklist gets a
  section **New on this computer**: the parts and assemblies in the working
  folder that belong to no item yet, one suggestion per model file with its
  drawing and exports of the same name, counted on the rail; a click opens *New* prefilled, *Create items…* creates the
  ticked ones after a summary of
  what is created and what is refused, *×* ignores a file (`.teamcraft/ignored.json`, *Show ignored*; the entries of
  files that are
  gone are dropped after a scan that read the whole working folder). The scan (`desktop/src/newfiles.rs`) skips tracked
  and added files, companions of
  tracked files, lock, backup and temporary files, `OldVersions` and hidden
  folders, visits at most 50 000 entries and reports at most 2 000 files, and
  runs when the worklist opens or the window gets the focus back (at most
  every 15 s); nothing is uploaded without the dialog or the summary. In *Check in…* a new part or assembly file next to
  a revision that has a model
  already is offered unticked, with *New item from this file*.
- **The app version above the logo** in the rail of the desktop app, always
  visible (#357) – which app runs is one look at a screenshot away.

- **Create an item in a folder.** An item now has a folder in its project
  group (migration `0075_item_folder`; empty = the top, as for every existing
  item). It is chosen when the item is created: the new *Folder* field of the
  web *New item* form (prefilled by `?folder=` and by *More → New item in this
  folder…* on a revision page), the *Folder* field of the desktop *New*
  dialog (prefilled with the folder last opened in Home → *Files*), the new **+** (*New item here*) on every folder row
  of the desktop *Files* view, and
  `folder` in `POST /api/v1/items`. The files uploaded with the item go
  there, later new files uploaded without a folder too, and the file browser (`GET /projects/{code}/files`, desktop
  *Files*) lists an item without files
  in its folder instead of at the top of the group – before, a file-less item
  could not be placed at all and every file had to be moved one by one. *Edit master data* and
  `PATCH /api/v1/items/{number}` change it (the files
  keep theirs); revisions and `file-status` return it as `item_folder`, so
  the desktop *Add files…* of a revision without files starts in it.

### Changed

- **Get project groups takes the latest revision by default** (#355): the
  desktop dialog preselects *Latest revision, also in work*; *Latest released
  revision* stays the second choice. In a team that releases only before
  manufacturing most items are in work, and *released* left the working
  folder almost empty and the assemblies without their parts.
- **CI: the macOS server build runs weekly and on *Run workflow* only** (#358),
  no longer per push to `main`. GitHub's hosted macOS runners are often
  unavailable; a job that never got a runner is cancelled after 15 minutes,
  and a cancelled job turned the whole run – and the commit on `main` – red
  although nothing was wrong with the code. The nightly Release run builds the
  server for macOS anyway, so a real macOS compile failure still shows within
  a day.
- **Database pool** (#317): `TEAMCRAFT_DB_MAX_CONNECTIONS` defaults to 20
  instead of 10 – requests and background jobs share the pool, and long
  imports made requests wait. A request that finds no free connection within
  10 seconds now answers **503** *The server is busy* (it was a 500 reported
  as a defect), logs a warning and counts in the new gauge
  `teamcraft_db_pool_timeouts`; `teamcraft_db_pool_max_connections` shows the
  limit. The operations guide has a section on sizing the pool.
- **Token lifetimes are limited by default** (#313).
  `TEAMCRAFT_TOKEN_MAX_DAYS` (new, default `365`, `0` = no limit) gives a
  new personal token without an expiry, or with a longer one, that many
  days – on the account page and through `POST /api/v1/tokens`; the account
  page no longer offers *never expires* while the limit is on. Tokens that
  renew on use (the desktop app's) keep renewing. `TEAMCRAFT_OIDC_TOKEN_IDLE_DAYS`
  now defaults to `90` instead of off: new tokens of single sign-on users
  expire after 90 days without use. Existing tokens keep their lifetime;
  `teamcraft user create-token` on the server is not limited. Set either
  variable to `0` for the old behaviour.

- **CI runs only the jobs a change needs.** One table,
  `scripts/ci-changes.sh`, maps the changed files to the jobs of the CI,
  Desktop app, CodeQL and Docs workflows (CONTRIBUTING.md, *What CI runs for
  a change*); pushes to `main` and merge-queue entries are compared with
  their base like pull requests. A desktop UI change no longer runs the
  server test suite or the six-platform desktop build, a change without Rust
  skips the CodeQL Rust analysis, `cargo deny` checks only the lock file that
  changed, and the book and API reference are rebuilt only when their
  sources changed. A documentation change now runs the new *docs and config
  guards* job (the configuration and documentation tests, no database),
  which docs-only pull requests used to skip. CI and the desktop workflow run
  everything once a week, so a file the table misses is caught within a
  week. Also removed: a stray line in the desktop workflow that ran an extra
  clippy pass and format check on every platform.
- **Check out and open reuses a running Inventor** (#350, Windows). If
  Inventor already runs – the installation chosen for the file, with the
  working folder's Inventor project (`.ipj`) active – the file opens there as
  a new document window instead of in a second instance. A new instance
  still starts when no Inventor runs, another version runs or another
  project is active; the message after opening says why. The running
  instance is asked through Inventor's COM interface by a short Windows
  PowerShell script (`desktop/src/cadlaunch.rs`).

### Fixed

- Desktop: *Settings → Connections* showed the active connection as *not
  signed in yet* when the sign-in was kept from an app version before the
  connections (#356). The account is now noted the first time the server
  confirms the stored sign-in at the start (`GET /me`; the settings are
  written only when it changed), and the list falls back to the signed-in
  account for the active connection.
- Desktop: *Check out and open* no longer opens the assembly after *Cancel*
  during the download, or when files could not be copied (#348) – it would
  open without the parts that were still to come. The check-out stays and
  the message says to get the files first. *Open* in the Files tab and *Get
  latest and open* follow the same rule for CAD files (`desktop/ui/js/get-rules.js`,
  tested by `scripts/desktop-get-rules.test.mjs`).
- Desktop: the worklist in the navigator updates at once after cancelling a
  check-out (or checking out, checking in, acknowledging a dependent) in a
  tab, instead of only after *Refresh* (#347).

## [0.2.10] - 2026-11-19

### Security

- E-mail delivery: `lettre` 0.11.24 fixes six SMTP advisories (RUSTSEC-2026-0560
  to 0565: STARTTLS reply injection, missing dot-stuffing after a bare LF/CR,
  wrong recipient for quoted local parts, panics on a blank `EHLO` line or a
  CR/LF in a display name, unbounded reply buffering). The unmaintained notice
  for `chrono` (RUSTSEC-2026-0543, not a vulnerability) is ignored in
  `deny.toml` until the move to `jiff` or `time` (`docs/OPEN_WORK.md`).
- **Daily quota of the built-in assistant** per user (#306, F16): at most
  `TEAMCRAFT_ASSISTANT_DAILY_RUNS` questions (default 200) and
  `TEAMCRAFT_ASSISTANT_DAILY_TOKENS` model tokens (default 2 000 000) in the
  last 24 hours, counted from the `assistant.run` audit entries; beyond that
  a question answers 429 with `Retry-After` before anything is sent to the
  provider. `0` turns a limit off. MCP requests cost no model tokens of the
  server and stay unlimited.
- Operations guide: **Data at rest** (#314) – TeamCraft does not encrypt the
  vault, the preview cache or the database; for sensitive data, disk
  encryption of the server is a requirement and backups that leave the
  server are written with `--encrypt`. `teamcraft backup` without
  `--encrypt` now prints a note saying so. **Checking the vault
  regularly** (#315) – downloads are not re-hashed, so a weekly
  `teamcraft vault check --verify-hashes` (systemd timer and cron examples)
  finds changed or damaged blobs. **When to run `vault gc --apply`** (#318) –
  in a quiet period right after a backup, with the default grace period.
- Single sign-on without `TEAMCRAFT_OIDC_VIEWER_GROUP` is pointed out (#311): every account of the identity provider can
  then sign in as a
  viewer. The server logs a warning at every start (`Config::warnings`) and *Admin → Users* says so; the behaviour
  itself is unchanged. The users
  guide recommends a viewer group for shared identity providers.
- Backups are owner-only (#307, F19): `teamcraft backup` sets the target
  folder to `0700` before writing into it and, once the backup is complete,
  every folder in it to `0700` and every file to `0600`, whatever the umask (vault copies kept the vault's own modes
  before). Only the account that
  ran the backup and root can read it. Windows keeps the folder's ACL.

### Added

- **Favourite folder** in TeamCraft Desktop's *Home* (#352): the ☆ of a
  folder in the *Files* view makes it the group's favourite folder, and Home
  starts there instead of at the top of the group – no clicking through
  sub-folders each time. A banner in the accent colour names the folder (`ROVER / Design / Rover`) and says it is not
  the top of the group; *Whole group* shows the top (with a way back), *Remove favourite* ends it.
  The folder of the group's Inventor project file (`.ipj`) is suggested (*Start there* / *No, thanks*). Kept per
  computer, server and group.
  `GET /projects/{code}/files` names those folders at the top of a group in
  the new field `project_folders`.

- Guard test for read permissions (#312): `tests/architecture_guards.rs`
  fails when a service function takes an actor and queries items, revisions
  or files without a visibility guard in its body – an `access::*` SQL
  fragment, `ensure_visible`, `ensure_editable` or a guarded getter. The
  twelve functions that do so on purpose (writes inside an already checked
  transaction, change propagation, notifications filtered by recipient,
  management counts) were reviewed and are listed with their reasons on
  `NOT_GUARDED`; none leaked. Row-level security in PostgreSQL as a second
  layer is not part of this.
- **Check out and open** in TeamCraft Desktop: one button on the revision
  toolbar takes the lock, gets the files and opens the main CAD file in the
  CAD program; the chip next to it names the program (e.g. *Inventor 2026*).
  The program is the project group's default CAD program in its version,
  else its newest installed version; without a default (or for a file of
  another program) the newest installed version of the program that fits the
  file type; else the system's default application. Installed programs are
  found by their install folders (Windows, SOLIDWORKS via the registry,
  macOS, FreeCAD on Linux). *Open* in the Files tab uses the same choice. *Import CAD folder* detects the folder's CAD
  program – Inventor with the
  release year read from the files' properties – and offers to set it as the
  group's default.
- **Default CAD program per project group** (*Project groups → the group →
  Default CAD program*, managers and administrators; `PUT
  /api/v1/projects/{code}/default-cad` with `{program, version?}`): the
  program and version, e.g. Autodesk Inventor 2026 or SolidWorks 2025, that *Check out and open* uses. Audited as
  `project.default_cad`; the group's JSON carries
  `default_cad` and `default_cad_version`; `GET /api/v1/formats` names each
  format's `family`. Migration 0074.
- **TeamCraft Desktop: several servers and accounts** (#322, #323). *Settings → Connections* lists the saved connections
  (server, account,
  working folder) with *Switch* and *Remove*; *Add another account…* signs in
  a second account on the same server; *Switch server…* and the connect
  screen change the server without signing out. The sign-in of the
  connection left behind is parked in the keychain (`api-token@<id>`, or a
  private `token-<id>` file without one) and returns on switching back.
  Every connection after the first gets its own working folder next to the
  default one (`TeamCraft-<server>`), so files of servers with the same item
  numbers never mix; existing installations keep their folder. Before this,
  changing the server signed out and threw the sign-in away.
- **TeamCraft Desktop on the live demo** (#325): the public demo account may
  now confirm the desktop sign-in in the browser (it was refused as a
  write). Visitors share that account, so their computer name is replaced by
  a random `demo-computer-…` before the confirmation page, the one-time code,
  the token name or the audit log see it. The app reads what the browser
  reads; every change stays refused, and the token goes with the nightly
  reset.
- **Items without a project group** are pointed out to administrators (#310): *Project groups* shows how many there
  are – everyone can read
  them and every CAD editor change them – with a link to *Vault → Without
  group*. New items and moves already require a group, so these are items
  from older versions. The permissions guide warns that visibility is a deny
  list and that sensitive data belongs in a restricted group from the start.
- The **live demo** is online: <https://teamcraft-demo.tailc7ef5b.ts.net>
  (sign in as `demo` / `try-teamcraft`, read-only, reset every night), linked
  from the top of the README and the documentation's start page. The runbook (*Admin guide → Live demo*) now also
  describes Tailscale Funnel as the TLS
  front for a server behind NAT or without an own domain.
- 3D preview of files saved by **Inventor 2027** (#271, on top of the
  Zstandard segments read since 0.2.8): typed arrays with the new element
  types (4, 8, 14, 16 for `u32` numbers, `invpart::is_u32`) are read, so
  parts give their meshes; in assemblies without occurrence titles the
  hidden components come from the active design view (`DesignViewSegment`), and flag `0x40`, which marks *Reference*
  components there, no longer hides them. Older files read as before.
  Checked by hand against 229 files saved by Inventor 2027 (137 of 137 parts
  with a body, 33 of 33 assemblies), see the research page *Inventor 2026
  and later: Zstandard streams*.
- Contribution rule **own work only – no decompiled code**: code
  decompiled, disassembled or rewritten from proprietary software, a "clean
  room" through decompilation, and leaked or incompatibly licensed code are not accepted,
  from people or from AI agents. Formats are decoded from sample files and
  public specifications, and each finding's source is recorded in its
  research page. The rule is in CONTRIBUTING.md (full), README and the book's
  start page (short), CODE_OF_CONDUCT.md (with enforcement), ADR 0005,
  CLAUDE.md and a new pull request template with a confirmation checkbox.
- Everything for a hosted **live demo** (runbook: *Live demo* in the admin
  guide). `TEAMCRAFT_DEMO_USER` and `TEAMCRAFT_DEMO_PASSWORD` make one local
  account public and read-only: the login page shows it, every page carries a *Live demo* banner, and every request of
  that account that is not
  `GET`/`HEAD` is refused (403, sign-out excepted) in the web UI and the REST
  API; wrong passwords for it count per client address only, so it cannot be
  locked. `scripts/seed-demo.sh` loads the demo data of the README
  screenshots (now reusable: `scripts/screenshots.sh` seeds in its own
  `seed_*` functions and takes an existing administrator through
  `ADMIN_PASSWORD_FILE`) and creates the account; `deploy/demo/demo.sh`
  snapshots the seeded database and resets it to the snapshot every night.

### Changed

- **Shared UI rules with drift guards.** The web UI and the desktop app now
  share their labels, number, size and age formats, state glyphs and the
  assistant's markdown-lite through `shared/js/` (`format.js`, `states.js`,
  `markdown.js`, `dom.js`). The desktop app no longer has its own copies, and
  its separate markdown parser is gone. The rules the server renders in Rust
  are pinned to the same test vectors in `shared/test-vectors/`
  (`src/ui_vectors.rs` and `scripts/shared-vectors.test.mjs`). New CI guards:
  a desktop module or `static/app.js` may not re-declare a shared function;
  an app stylesheet may not restyle a class that `shared/css/` owns; a new
  component styled in both app stylesheets fails `cargo test` (today's list of
  duplicates may only shrink); and shared stylesheets contain no literal
  colours. Visible in the desktop app: numbers have no thousands separators (`1234.5`, as on the web), and sizes read
  `1 KiB` instead of `1.0 KiB` and
  go up to TiB. On the web, the states `unchanged`, `modified`, `outdated`,
  `conflict`, `clash` and `missing` get the desktop's glyphs. See
  [Shared UI](https://warr-ev.github.io/TeamCraft/dev/shared-ui.html).
- The check-in button is called **Check in** (desktop check-in dialog, revision
  page and vault explorer of the web UI) instead of *Check in and release*: it
  ends the check-out, the revision stays in work – "release" read like the
  lifecycle *Release…* that freezes a revision for manufacturing. The tooltips
  say so too (*end your check-out*).
- The desktop check-in option **Create STEP exports with … first** is off by
  default (#342): the export through Inventor did not finish for a large
  assembly, and because the exports run before the upload, the whole check-in
  failed with it. Tick it for a check-in that should bring a 3D preview.
- The preview cache is limited to **10 GiB by default** (#309):
  `TEAMCRAFT_PREVIEW_CACHE_MAX_MB` defaults to `10240` instead of `0`, so the
  hourly housekeeping trims `<vault>/previews` (least recently used first)
  instead of letting it grow until the disk is full. Trimmed previews are
  made again when needed; `0` keeps the cache unlimited.
- CI: the macOS build (`build (macos-latest)`, on `main` only) is advisory
  and no longer part of **CI result**. GitHub's hosted macOS arm64 runners
  often stay unavailable ("The job was not acquired by Runner of type hosted
  even after multiple attempts"); the cancelled job had turned every commit
  on `main` red since 2026-11-18 although the code was fine.
- The repository moved from `rudalabs/TeamCraft` to **`WARR-eV/TeamCraft`**:
  every link, the install command, the documentation at
  <https://warr-ev.github.io/TeamCraft/> and the container image **`ghcr.io/warr-ev/teamcraft`** use the new names, and
  the release
  workflow publishes `:edge` and versions from the new repository again (its
  publish guard still named the old one). `deploy/install.sh` accepts
  compose files with either image name, so installations made before and the
  deploy files of release tags up to v0.2.9 keep working; an installation
  moves to the new image name with the first release after the move (or
  with `edge`) when the installer runs again. The
  desktop app's update check and crash reports point to the new repository.
  The app ID `io.github.rudalabs.teamcraft` stays, so settings and the
  keychain entry are kept.
- TeamCraft no longer presents itself as an alternative to a particular
  commercial product: the README tagline now says only that the project is a
  work in progress. The desktop import tutorial, the user guide and code
  comments describe features without comparing them to one vendor's PLM
  system. The research page is now *Popular features of commercial PLM
  systems* (`research/plm-working-features.md`), and the other research
  pages compare with "enterprise PLM" in general.
- File formats: JT (`jt`) now belongs to *Visualisation formats* and PLM XML (`plmxml`, label *PLM XML (product
  structure)*) to *Neutral exchange
  formats*. The separate CAD-program entry for them is gone, so the
  system id `teamcenter` no longer exists in `/formats`, the search filter
  or the API's format list. A saved web search with that filter shows all
  items; `GET /api/v1/items?system=teamcenter` answers 400 like any other
  unknown program. Format ids and stored files are unchanged, and both
  formats stay neutral (never collapsed). The comments of migrations 0007 and
  0012 were edited (`db::EDITED_BEFORE_RELEASE`, no schema change).
- Release workflow about 10 minutes shorter (29 → about 18): the macOS
  installer *with local server* compiled its server itself, but only after
  the slowest `server` build (Windows, 12 minutes) had finished, because the
  job waits for the `server` job. The `server` job now builds the macOS server
  in parallel with the others, as an artifact that is not released (there is
  still no macOS server download), and the installer job reuses it like on
  Linux and Windows.
- CI: test and dev builds with line tables only (`CARGO_PROFILE_*_DEBUG`),
  the CLI smoke test runs the binary the test run built instead of building
  it again with `cargo run`, and the disk clean-up of the Linux test job runs
  in the background while the toolchain and cache are set up.
- Guide *Try it on your computer*: the Windows `initdb` error of 0.2.8 names
  0.2.9 as the release that fixes it (confirmed on Windows) instead of "the
  next release".

### Fixed

- **Umlauts from a Mac broke Inventor assemblies on Windows.** macOS hands
  out file names decomposed (Unicode NFD, `a` + U+0308 for `ä`), Windows and
  its CAD programs write them composed (NFC); NTFS and ext4 see two different
  names. A CAD folder imported from a Mac was stored decomposed, the desktop
  app on Windows wrote the parts under those names, and an assembly asked for
  every part with an umlaut. Now every file and folder name is composed: on
  upload and check-in (server), in the folder import, the working folder and
  its state (desktop); CAD references stored decomposed are recognised too.
  Migration 0073 composes the names stored before (files, folders, references
  and the item names the folder import took from such file names). A Get or
  the Workspace tab gives a file the app wrote under a decomposed name its
  composed name, and the import log of an earlier Mac import still skips the
  items it created.
- Live demo, desktop sign-in (#325, #336): the confirmation page still held
  the visitor's real computer name – the appearance forms in the header
  repeat the page's address as their `back` target, `device=…` included. For
  the demo account they now return to the address with the random name.
- Trigram indexes of the item search could be missing without anyone
  noticing (#308): migrations 0023 and 0031 swallowed *every* error while
  creating them. Migration 0072 creates the six indexes again where they are
  missing; only an unavailable or forbidden `pg_trgm` extension is
  tolerated, any other error stops the migration. The server logs a warning
  at every start that names missing search indexes (`db::check_search_indexes`).

## [0.2.9] - 2026-11-15

Changes since the `v0.2.8` tag.

### Fixed

- **TeamCraft Local on Windows (0.2.8): "Try TeamCraft on this computer"
  failed** with `initdb: error: program "postgres" is needed by initdb but was
  not found` (*Das System kann den angegebenen Pfad nicht finden*). The app
  passed its resource folder as Tauri gives it on Windows, a verbatim path (`\\?\C:\…`), and PostgreSQL cannot use
  those. The app and `teamcraft
  local` now strip the prefix (`localserver::without_verbatim_prefix`). The
  installer smoke test passed a plain path and so missed it; on Windows it now
  passes the folder the way the app does.
- Logs written to a file or a service log carry no colour codes any more (they showed up as `[2m…[0m` in the app's error
  message): colours only
  when the output is a terminal.

## [0.2.8] - 2026-11-15

Changes since the `v0.2.7` tag.

### Added

- **Try TeamCraft on a laptop with one download.** The release adds desktop
  installers *with local server* (`TeamCraft-with-local-server_…`: Windows
  x64 setup, macOS `.dmg`, Linux x86_64 AppImage) – the app plus the server (as `teamcraft-server`) and PostgreSQL's
  programs. Their connect screen
  offers *Try TeamCraft on this computer*: the app starts a private
  PostgreSQL cluster and the server, both only on 127.0.0.1, opens the
  browser to create the administrator and signs in; the server stops with
  the app, also after a crash (`desktop/src/localserver.rs`). New command
  `teamcraft local [--port] [--data-dir] [--pg-bin]` does the same with an
  installed PostgreSQL: initdb with a random scram password on the first
  start, a free port and no Unix socket at every start, data in the per-user
  data directory, a second instance on the same data refused (`src/localserver.rs`, `tests/local_server.rs`). Release
  job
  `local-server` bundles the newest PostgreSQL 18 build of
  theseus-rs/postgresql-binaries (checksum-checked, with PostgreSQL's
  licence) and smoke-tests every installer's bundled server
  ([guide](https://warr-ev.github.io/TeamCraft/guide/local-server.html),
  `docs/src/research/local-test-server.md`).
- REST: `POST /api/v1/changes/{number}/cancel` cancels a draft or rejected
  change (its revisions are free for another change), and
  `DELETE /api/v1/changes/{number}/reviewers/{username}` removes a reviewer
  from a draft – what the web UI could do already (#291).
- 3D preview of PTC Creo assemblies (`.asm.N`), put together from the
  previews of their parts and sub-assemblies like NX, SOLIDWORKS, Inventor
  and CATIA assemblies. The direct components – model name, part or
  sub-assembly, axes and origin – are read from the section `NeuAsmSld`
  (`src/mesh/creo/asm.rs`) and found as `<name>.prt` / `<name>.asm`. The
  assembly's thumbnail is rendered from it. Decoded on public samples
  without a licence (kept out of the repository); the tests build
  synthetic assemblies around the NIST part ctc-01 (`docs/src/research/creo-assembly-preview.md`).

- 3D preview of CATIA V5 products (`.CATProduct`), put together from the
  previews of their parts and sub-products like NX, SOLIDWORKS and Inventor
  assemblies. A product stores no file names: its instances, part numbers
  and placements are read from its `CATProdCont` object stream (`src/catprod.rs`), and a component is the CATIA file
  whose document UUID
  it refers to (among the files of the product's revision and those found
  by name), otherwise `<part number>.CATPart` / `.CATProduct`. The
  product's thumbnail is rendered from it. Hidden components are not
  recognised yet.

- 3D preview of PTC Creo parts (`.prt.N`): the exact B-rep stored in the
  file (`VisibGeom`) is read – text table of contents, LZW sections, the
  self-describing tagged format with its compressed numbers – and
  tessellated: planes, cylinders, cones, tori, bicubic splines, rolling-ball
  fillets and ruled surfaces with their contours, edges sampled in both
  faces' parameter spaces, ear clipping per face region, welding and PN
  refinement along the analytic normals (`src/mesh/creo/`). The thumbnail is
  rendered from the preview (thumbnail cache version 8: every cached
  thumbnail is made again once). New fuzz target `creopart`
  (`docs/src/research/creo-brep-preview.md`).
- 3D preview of Autodesk Fusion designs (`.f3d`) from the display mesh
  Fusion stores in the file, refined along its exact normals like NX parts;
  the thumbnail is rendered from it (the PNG Fusion stored is the fallback).
- Offboarding (#173, step 9) – leavers removed only at the identity
  provider: **OpenID Connect Back-Channel Logout** at
  `/auth/oidc/backchannel-logout` – a logout token signed by the provider (checked against its `jwks_uri`, RS256 or
  ES256) ends every browser
  session of that user at once, audited as `user.idp_logout`;
  `TEAMCRAFT_OIDC_TOKEN_IDLE_DAYS` gives the new API and desktop tokens of
  SSO users an idle lifetime (off by default); *Users* lists **SSO users
  without sign-in** – active SSO users without a sign-in or token use for
  90 days who still hold memberships, tokens or check-outs. Migration 0071 (`users.idp_logout_at`). Automatic
  deprovisioning through SCIM is not
  built; see the research note *Deprovisioning through the identity
  provider*.
- Offboarding (#173, step 10), desktop app: *Check in all* and *Sign out*
  list the check-outs with local changes and offer to check them in first (sign-out also to park them); **Park…**
  uploads work in progress as new
  versions and keeps the check-out, so it survives a lost laptop; after a
  forced release the *Workspace* tab says *Released by X; your local changes
  are kept and need a new check-out*.
- 3D preview of Inventor parts (`.ipt`) from the display tessellation
  Inventor stores in the file, welded and refined along its exact surface
  normals like NX and SOLIDWORKS parts. Inventor assemblies (`.iam`) are
  put together from the previews of their part and sub-assembly files, with
  the placements stored in the assembly (re-posed flexible sub-assemblies
  included); hidden and suppressed components are left out. The
  thumbnails of Inventor parts and assemblies are rendered from the 3D
  preview. New fuzz target `invpart`.
- 3D preview of SketchUp models (`.skp`, SketchUp 3 to 2026): the faces are
  triangulated (earcut port, holes included), components and groups placed
  with their transforms, nested and scaled ones too, in millimetres; hidden
  faces, hidden components, hidden tags (layers) and images are left out. The
  thumbnail is rendered from the 3D preview; a file without faces keeps its
  stored picture. SketchUp 2021+ files are read by an own reader, older ones
  by the Rust port of OpenSKP (MIT), vendored unchanged in `vendor/openskp`.
  39 test files of OpenSKP in `tests/fixtures/cad/openskp`. Research:
  `docs/src/research/sketchup-preview.md`.
- BOM quantities from the CAD instance counts (#247): the reference scan
  stores how often an NX or SOLIDWORKS 2015+ assembly, and a STEP assembly
  with external part files, places each referenced file (`file_references.instances`, `GET …/references`; migrations
  0064 and
  0065 rescan the current files). The desktop *Import CAD Folder…* uses them
  as BOM quantities; *Quantities from CAD…* in the desktop app adds missing
  lines and corrects the quantity 1 of assemblies imported before.
- Desktop app: **crash reports** – a panic, an uncaught UI error or a
  session that ended unexpectedly is written locally (redacted); at the next
  start the user sees the report and opens a prefilled GitHub issue, copies
  or discards it. Nothing is sent on its own. Research:
  `docs/src/research/crash-reporting.md`.
- Desktop app, *Graph* tab: every BOM child shows a small **×n chip** – how
  many instances of it the assembly contains, summed over its BOM lines –
  and a drag that starts on a card pans the graph instead of opening it.
- JT 9.5 assemblies in the 3D preview: a stand-alone JT 9 file with several
  shapes (or a placed one) is put together through its scene graph like JT
  10 – instances, transforms, units, hidden nodes – instead of showing its
  parts piled up at the origin. Single-part JT 9 files and the JT inside NX
  parts read exactly as before. Tested with JT 9.5 files built around the
  real NIST hex nut (no openly licensed JT 9.5 assembly exists).
- 3D preview of stand-alone JT 10 files (`.jt`, ISO 14306): parts and whole
  assemblies from one file – the scene graph (LZMA via the pure-Rust
  `lzma-rs`, MIT) with transforms, units and hidden nodes, each shape's
  finest level of detail through the JT 9 topology coder plus the JT 10
  integer codecs, hash-checked and refined along its normals. The thumbnail
  is rendered from the 3D preview. Verified with the NIST box assembly (36
  placements equal to NX, sizes equal to NIST's STEP files). JT 9 files
  keep the reader of #200.
- Offboarding (#173, step 8): **Season handover** of a project group (`/projects/{id}/season`, managers and
  administrators): tick the members
  who leave – or let the page tick those inactive since a date or past their
  new *member until* date – and run one plan: make the new lead a manager,
  release check-outs with a reason, set *member until*, remove members and
  demote the old managers. Every step is checked and audited on its own.
  Migration 0070 (`project_members.expires_at`, a flag only).
- Offboarding (#173, step 7): **groups without an active manager** – or
  whose managers have neither signed in nor used a token for 90 days – are
  listed for administrators on *Project groups* and at
  `GET /api/v1/projects/manager-gaps`; the hourly housekeeping notifies the
  administrators once per gap (audited as `project.manager_gap_alert`).
- Offboarding (#173, step 6): a group manager can release the check-out of
  an **active** member with a reason (*Release with reason* on the revision
  page, `{"reason": …}` on `cancel-checkout`). The reason is audited and told
  to the holder; without one the release is still refused.
- Offboarding (#173, step 4): **Offboard and deactivate** on the admin user
  page, `POST /api/v1/users/{id}/offboard` and `teamcraft user deactivate`
  deactivate a leaver in one step – hand over the work and the manager roles
  to a successor, delete the API tokens (so a reactivation does not bring
  them back), release the check-outs. Deactivating the only active manager of
  a group without a successor needs a confirmation; every step is audited.
  Audit entries of the command line are recorded as `system` without a user.
- Desktop app, *Home* (#255): a **Files** view, the one Home starts with –
  the folders of the active project group and the files in them, as in its
  working folder: folders first, then the files by name as a file manager
  orders them (`Part2` before `Part10`), the file name first in every row.
  One folder is loaded at a time (`GET /api/v1/projects/{code}/files`: the
  sub-folders with their file counts and the files of the latest revision of
  every item, by name, 500 per request), so a group with more than 500 items
  is listed completely – *All items* shows the first 500 by number. Items
  without files follow the files at the top of the group. *New* and *Import
  CAD Folder…* start with the active group. With an older server Home shows *All items*.
- Desktop app (#255): a **Projects** page (rail, `Ctrl/Cmd+5`) to choose the
  active project group, create one, get groups into the workspace and import
  a CAD folder. **Home** becomes a file browser of the active group: names
  first with the number dimmed after them (long number prefixes no longer cut
  the file names off), sorted by name by default, or by number, type or
  state.
- Offboarding (#173, step 1): **what a user still holds**, in one place –
  check-outs with their age, open change orders they wrote, reviews waiting
  for them, change requests assigned to and raised by them, owned items,
  memberships (flagging groups where they are the only active manager) and
  API tokens. *Users → user → Everything … still holds*
  (`/users/{id}/holdings`), `GET /api/v1/users/{id}/holdings` and
  `teamcraft user holdings --username`. Filtered by the reader's rights, not
  the leaver's; group managers see the same report for the groups they
  manage (*holds…* in the member list).
- BOM quantities from Inventor assemblies (#247): the reference scan reads
  how often an `.iam` places each referenced file from the file descriptor
  table of its `UFRxDoc` stream (`src/invasm.rs`, checked against Inventor's
  own API on 32 real assemblies: 190 of 190 files), so the folder import, *Quantities from CAD…* and the
  BOM-from-references page get real
  quantities instead of 1. Suppressed occurrences are left out, as in
  Inventor's BOM (from the occurrence records in the same stream); a part
  with only suppressed occurrences counts 0 – it stays referenced but gets
  no BOM line. When the records do not add up, the counts include the
  suppressed ones instead of guessing. *Quantities from CAD…* reads the counts from the stored file, so it works
  for assemblies imported before; `teamcraft rescan-references --format
  inventor-assembly` also refreshes the stored counts of those files.

- Two optional rules of a project group's review policy (#152 step 9, both
  off by default): *Requesters do not decide their own change requests*, and *A reviewer confirms each "use as is"
  deviation* – a reviewer of the change
  order confirms every concession of an as-built revision on its own (`POST /api/v1/as-built-deviations/{id}/confirm`)
  before approving.
  Migration 0062.
- The Pack and Go manifest names, for every released revision, the change
  order that released it and its approvers (`released_by`), and
  administrators export the audit log as CSV or JSON (*Admin → Audit log*,
  `GET /api/v1/audit`); each export is recorded (#152 step 8).
- Sign-off of review decisions (#152 step 4): `TEAMCRAFT_APPROVAL_REAUTH`
  (`off` by default, `release`, `every_decision`) asks for the password – or
  a fresh single sign-on (`prompt=login`, *Sign in again*) – to decide in the
  browser. Every decision records how it was signed off and an optional
  meaning ("approved as design owner"). Migration 0063.
- The read log of need-to-know groups (#151, step 4) also records the read
  tools of MCP clients and the built-in assistant that name an item (channel
  `mcp` / `assistant`, the tool as detail) and the desktop app's Get (channel
  `desktop`, kind `workset`); the assistant's own taint comparisons are not
  logged. *The whole log, with filters* (`/projects/{id}/access-log`)
  filters by user, kind, channel, object and dates and pages through the log;
  `GET /api/v1/projects/{code}/access-log` takes the same filters and pages
  with `next` / `before`. Migration 0066.
- Periodic access review of need-to-know groups (#151, step 5): *Review the
  access every (days)* flags a group "access review due" (group list, group
  page, review page, evidence report) when no review was confirmed within the
  interval, and the hourly housekeeping reminds the managers once it is due
  and again after each further interval (audited). Migration 0067.
- Conditions on membership of need-to-know groups (#151, step 2): required
  identity-provider claims (from the last single sign-on; only the claims a
  condition names are kept), allowed networks (client address ranges) and a
  maximum sign-in age. A reader who does not meet them – administrators
  included – sees the group as "not found"; a refused member is audited once
  per session; a manager cannot set conditions that would hide the group from
  themselves; administrators limited by the policy may tighten but not
  loosen. The access review shows the conditions and whether each member met
  them. The assistant applies the request's conditions (and, for a token, the
  `api_tokens` switch) at every tool step. Migration 0068.
- 3D preview of CATIA V5 parts (`.CATPart`) from the visualisation (CGR)
  data CATIA stores in the file, refined along its exact surface normals
  like NX parts. Their thumbnail is rendered from it. Products are not
  previewed yet.

### Changed

- Release workflow: the installers *with local server* reuse the server
  binaries of the `server` job (Linux x86_64, Windows x64) instead of building
  them a second time (about 20 minutes on Windows), and the desktop jobs
  install a prebuilt Tauri CLI instead of compiling it (9 minutes without a
  cache).
- README: the *Download* section moved up, right below the work-in-progress
  notice, and starts with a link to the Releases page and which download to
  pick; a *Download TeamCraft* line sits under the badges.
- The first-start page (*Create the administrator*) continues where the
  login was going – e.g. the desktop app's sign-in confirmation – instead of
  always at the project groups (`next` kept through `POST /setup`).
- The conversion workers (`preview-mesh`, `text-extract`) also run isolated
  when the server binary is called `teamcraft-server`.
- Performance: a request with a personal access token (REST API, MCP, the
  desktop app) is authenticated with one query instead of three; the use of
  the token is still recorded once a minute.
- Performance: the 3D preview of an NX, SOLIDWORKS or Inventor assembly
  converts its parts two at a time instead of one after the other and places
  the instances without copying the part for each of them (less memory, the
  same mesh).
- Performance: thumbnails drawn from the 3D preview and assembly previews are
  made once however many requests ask for them at the same time, and at most
  two at a time; images already in the cache are answered without waiting.
- Notification delivery serves three recipients at the same time (each
  recipient's notifications in order, e-mail and chat side by side): a slow
  mail server no longer holds up the whole run or the chat messages.

### Fixed

- **Security – first-start setup behind a reverse proxy.** *Create the
  administrator* was offered to every request while no account existed and
  the server listened on 127.0.0.1 – also to requests through a reverse proxy
  on the same computer (the Linux packages bind 127.0.0.1:8080; nginx without
  explicit settings sends `Host: 127.0.0.1` and no `X-Forwarded-*`), so anyone
  reaching the proxy before the administrator could take the server over. The
  page now needs the one-time code of the setup link the server logs at start
  (`no administrator yet: open http://localhost:8080/login?setup=…`, new at
  every start); without it the login page says where to find the link.
  `teamcraft local` (and the desktop app *TeamCraft Local*) needs no code.
  `scripts/screenshots.sh` takes the code in `SETUP_CODE`.
- Desktop installers *with local server*: they install **TeamCraft Local**, an
  app of its own next to the desktop app (identifier
  `io.github.rudalabs.teamcraft.local`, own settings folder and keychain
  entry). The first test build shared the desktop app's identity, so it
  opened with the server and sign-in configured in the desktop app instead
  of the local server. With no server configured TeamCraft Local now starts
  its local server by itself.
- Desktop installers *with local server*: PostgreSQL is bundled with only
  the programs TeamCraft uses (`initdb`, `pg_ctl`, `postgres`) and the client
  tools `psql`, `pg_dump`, `pg_restore`, `pg_isready`. The Windows build no
  longer ships PL/Python's Python (Windows: `python.exe`, `Lib/`, `DLLs/`;
  Linux: `lib/python3.x`), PostgreSQL's test program and about 35 unused tools; a browser
  had reported the Windows installer as a virus. The release job fails if
  one of the needed programs or `pg_trgm` is missing.
- 3D viewer (web and desktop, #290): a preview that could not be shown could
  end as a silently black canvas – in the desktop app the status line with
  the reason sits below a canvas that fills the window, so it was often out of
  view. *Loading* and every error now appear on the canvas itself, and the
  viewer reports what it used to swallow: a shader program that did not link,
  a lost WebGL context (a model too large for the graphics process), an
  upload that ran out of graphics memory, and empty, cut-off or invalid (NaN) models. The mesh check is tested by
  `scripts/viewer-mesh.test.mjs`.
- Desktop: releasing with your own user name as reviewer left a draft change
  behind that could not be finished in the app (#291). The *Release…* dialog
  now refuses the own name before anything is created, says when nobody else
  in the project group can review (a single account can never release –
  four-eyes principle, no administrator override) and creates a draft
  instead, and cancels the half-made draft again when a revision or reviewer
  is refused – no orphaned drafts from failed attempts. The change tab
  disables *Submit for review* with the reason while the draft has no
  revision or reviewer (no more piles of error toasts) and has *Cancel
  change*, *Add reviewer* by user name and *Remove* per reviewer.
- Creo parts stored in inches (9 of the 16 NIST Creo parts, e.g. ftc-09)
  are shown in millimetres: the length unit is read from the section
  `UnitSystemDef` (they were 25.4 times too small). Turned Creo parts without
  a plane in the identity frame no longer fall apart: their face
  parametrisations are resolved from a seeded face (rocket body closed, nose
  from 102 to 9 open edges). Preview cache version 4, thumbnail cache
  version 9, shape signatures version 4.
- Documentation site: the search box in the tab bar searched for ever ("searching" never ended). mdBook 0.5 loads its
  search index only when its
  own search toggle opens the search, and the Doxygen theme hides that
  toggle; the theme now opens the search through it at the first focus, so
  the index loads and what was typed meanwhile is searched. A link with
  `?search=…` keeps its results open. The book's title and footer show the
  current version (0.2.7) instead of 0.1.0.
- Inventor 3D preview (#271): parts and assemblies whose segments are
  compressed with Zstandard instead of zlib (seen in newer Inventor files;
  every part failed with *damaged compressed data*) get their preview and
  rendered thumbnail again. The compression is told by its magic bytes; the
  Zstandard output is capped like the zlib output (pure-Rust `ruzstd`).
  Preview cache version 3, thumbnail cache version 7 and shape signature
  version 3: the failures cached before are converted again.
- Desktop, *Graph* tab (#254): a click on a sub-assembly now turns the tab
  into that sub-assembly – tab title, header, toolbar and graph are its own –
  instead of re-centring the graph inside the tab of the assembly above it;
  a part opens its overview the same way. *← Back* leads back one step per
  click, and a click on the assembly one came from is that same step. A click
  on the item in the middle opens its overview and no longer adds a step:
  each click used to add one, so the back control appeared although nothing
  had changed. `Ctrl`/`⌘`+click opens a node in a tab of its own.
- Desktop, *Graph* tab on macOS and Linux (#242): WebKit ignored the
  transforms of the SVG groups for the cards, so they landed away from their
  edges; the cards now sit in an HTML layer above the SVG with the same zoom
  and pan.
- Every web page starts with a *Skip to the main content* link (visible
  while it has the keyboard focus), and the 17 empty column headers (action
  columns, the corner of the inertia tensor) have a name for screen readers.
  The page accessibility test now requires both.
- An administrator revoking somebody else's API token is recorded in the
  token owner's history ("Revoked API token 'x' of lena"), no longer in the
  administrator's own (#173).
- CI: a unit test killed at its 1 s limit because the runner stalled no
  longer fails the run – failed unit tests get two more attempts (nextest
  `retries`); a hang still fails every attempt, a stall is reported as
  `FLAKY`. The 8-million-triangle limit test runs alone, and the vault tests (a disk flush per stored file) get 10 s on
  Windows.

## [0.2.7] - 2026-11-10

Changes since the `v0.2.6` tag.

### Added

- The *Material* field (*New item*, *Edit revision*, desktop app) suggests the
  materials of the library with their density while you type (a `<datalist>`,
  also without JavaScript); a name that is not in the library gets a hint.
  Free text stays allowed.
- Desktop: rearrange the object tabs by dragging (insertion marker, scrolling
  at the edge of the strip) or with `Ctrl+Shift+PageUp/PageDown`; switch tabs
  with `Ctrl+PageUp/PageDown` or `Ctrl+Tab`; arrow keys between tabs (WAI-ARIA
  tabs); right-click menu (move to start/end, close, close others, close tabs
  to the right).
- Desktop: a *Graph* tab on the revision view, a navigable graph of the
  item's neighbourhood (BOM children and references below, the assemblies
  that use it above). Colour shows the lifecycle state, size the item's own
  BOM complexity; every node carries the preview image and the file name.
  The view is kept while you move through the graph and it scales to large
  assemblies.
- Mattermost notifications as direct messages of a bot account, never into a
  channel (#230): `TEAMCRAFT_MATTERMOST_URL` and `TEAMCRAFT_MATTERMOST_BOT_TOKEN`
  (also `…_FILE`). TeamCraft looks the user up by username (cached), opens the
  direct channel and posts through the Mattermost REST API, with the full text
  also for restricted project groups (unless the group switched notification
  content off). An unknown or deactivated Mattermost user fails the chat
  delivery at once with a reason shown under *Notifications*
  (`chat_error` in `GET /api/v1/notifications`); there is no channel fallback.
  Outbox, retries and backoff are unchanged. The notification settings
  response has `mattermost_legacy_webhook`. No migration.

### Deprecated

- `TEAMCRAFT_MATTERMOST_WEBHOOK` and `TEAMCRAFT_MATTERMOST_DIRECT` for
  notifications (channel mentions leak personal notifications to everybody in
  the channel). They keep working when no bot is configured, log a warning at
  start-up and the account page says so; switch as described in
  [Upgrading](docs/src/admin/upgrade.md). `MATTERMOST_ERROR_WEBHOOK` is
  unchanged.

### Changed

- Mass properties (#227): the geometry file of a revision is picked
  automatically only when its 3D files are one model (same normalised name,
  e.g. `box.stl`, `box.prt`, `Box_rev-B.SLDPRT`), and the page, the exports
  and the MCP tool say so. Files of several different parts (an assembly
  attached as one item) are no longer reduced to the alphabetically first
  part: the revision gets the new source *geometry ambiguous*, adds nothing
  and flags the totals incomplete until a file is chosen. The likely whole
  assembly (root of the file references, or a name matching the item) is
  suggested with a one-click *Use …*; the file selector in *Mass settings*
  is grouped by model. REST, JSON, MCP (`geometry`, `root_geometry`) and the
  CSV (`geometry_file`, `geometry_choice`) carry the candidates and whether a
  file was chosen automatically or by hand. The preferred CAD program breaks
  ties between native formats.

## [0.2.6] - 2026-11-08

Changes since the `v0.2.5` tag.

### Added

- Mass properties of assemblies: total mass, centre of gravity and inertia
  tensor (about the CG and a reference point, principal moments) from the
  exported 3D files of the parts in the common assembly frame, the densities
  of an admin-managed material library or a per-revision override, and
  measured masses (with optional CG and inertia) that win over everything
  computed. Per-file length unit (mm, m, in) and number of units shown; open,
  non-manifold and inverted meshes are reported (fully inverted ones fixed).
  The mesh integrals run in the isolated preview process and are cached per
  content. Page per revision with CSV and JSON export,
  `GET /api/v1/items/{number}/revisions/{code}/mass-properties`,
  `GET /api/v1/materials` and the read-only MCP tool `get_mass_properties`.
  Migration 0061.
- Preferred CAD program (*Account → Preferred CAD program*): when a revision
  has files of the chosen program (e.g. NX), the native files of other CAD
  programs are listed in a collapsed group on the revision page, in the vault
  explorer and in the desktop app's Files tab. Neutral formats (STEP, JT, STL,
  PDF, …) always stay visible; display only. `GET /api/v1/me` returns
  `preferred_cad`, file formats carry `format_info.family`.
- 3D preview of Rhino models (`.3dm`, Rhino 1 to 8) from the meshes Rhino
  stores (mesh objects, render meshes of polysurfaces and extrusions, block
  instances placed); SubD objects are refined from their control net (Catmull-Clark with creases). Hidden objects and
  layers are left out. The
  thumbnail is rendered from the 3D preview; models saved without meshes
  show the picture Rhino stored.
- Branding (#184): administrators rename the header name and subtitle ("TeamCraft PLM") under *Admin → Branding*;
  effective at once in the web
  header, page titles, sign-in page, notification e-mails and the desktop
  title bar. `GET /api/v1/branding` returns `display_name` and `subtitle`,
  `PUT /api/v1/branding/name` sets them (admins). The footer, About, version
  and licence notices stay TeamCraft. `TEAMCRAFT_INSTANCE_NAME` is now only
  the default.
- Need-to-know project groups, step 5 (#151): access review of a restricted
  group (migration 0053, `project_access_reviews`). Page `/projects/{id}/access-review` for managers and
  administrators: members with role, group role, source (manual or identity
  provider), account state and last sign-in (stale after 90 days), the
  administrator policy and elevations, and a "reviewed" confirmation with an
  optional note that is dated and audited (`project.access_review`) and keeps
  the member list as it was. Evidence for auditors as CSV (page and
  `GET /api/v1/projects/{code}/access-review?format=csv`) or JSON, plus
  `POST` to confirm and `GET .../access-review/{id}` for the stored member list.
  The shorter session age for restricted groups (step 2) is not part of this.
- Data retention and cleanup: the hourly housekeeping now also removes the
  blobs of expired staged imports and upload sessions, trims the preview
  cache (`TEAMCRAFT_PREVIEW_CACHE_MAX_MB`, default no limit) and applies an
  optional audit log retention (`TEAMCRAFT_AUDIT_RETENTION_DAYS`, default
  keep for ever; one `audit.purge` entry per removal). New command
  `teamcraft vault gc` (dry run unless `--apply`) lists and removes vault
  blobs nothing refers to.
- Retention for large result files: a file can be set to *keep only the
  latest version* (`files.retention = 'latest'`, migration 0052; revision
  page menu, `PATCH /api/v1/files/{id}` `{"retention"}`, audit
  `file.retention`). Superseded versions are removed after
  `TEAMCRAFT_RETENTION_LATEST_GRACE_DAYS` (default 7) by the housekeeping and
  by `teamcraft vault purge-versions` (dry run unless `--apply`) – never the
  newest version and never anything of a revision that is not in work;
  audited as `file.purge_versions`. The default stays `all`.

- Item owner and hand-over (#152 step 7, migration 0050): `items.owner_id`
  (default: the creator) is shown on the item page and changed by the
  managers of the group and administrators (`item.owner`). Administrators
  hand over a leaving user's item ownerships, draft and rejected change
  orders, open change requests and pending reviews to another user in one
  transaction on *Users* → user → *Hand over work*; a message after the
  redirect gives the counts and the first objects that stayed (restricted
  group, already a reviewer, four-eyes); numbers the acting administrator
  may not read (need-to-know) are shown as "restricted item"; every object
  has its own audit entry.
- Reviewer suggestions show people who changed the affected revisions as *knows the item, cannot review*
  (`cannot_review` in the REST and MCP
  answers, desktop app, change page) instead of hiding them.
- Result values in the item search and on the dashboard: filters
  `result` (`failed`, `passed`, `above_limit`, `below_limit`) and
  `result_name` on the item list, `GET /api/v1/items` and the web filter bar,
  and a dashboard card *Simulations to check* (failed values or out-of-date
  basis). Restricted groups stay out of results and totals. No migration.
- Solver summary per file version, step 3 of `docs/src/research/solver-files.md`
  (migration 0049, nullable `file_versions.solver_summary`): for Fluent transcripts and report files, Nastran `.f06`
  and decks, STAR-CCM+ macros and batch logs, one line with solver, version, how
  the run ended, last iteration and FATAL/WARNING counts of the first and last
  64 KiB. Shown on the file row and the simulation page, in the REST file list and
  the MCP `get_revision` files (marked untrusted). The rules are unverified
  against real files.
- Review rounds and absent reviewers (#152, steps 5 and 6): withdrawing or
  reopening a change after decisions keeps them as an earlier round (`change_review_rounds`, `changes.review_round`,
  migration 0048). The change page and
  `GET /api/v1/changes/{number}` show earlier rounds and flag pending
  reviewers who cannot decide (deactivated, demoted, blind to an item). The
  author or an administrator replaces a pending reviewer while the change is in
  review (`POST /api/v1/changes/{number}/reviewers/{old}/replace`, audited
  `change.replace_reviewer`); other decisions are kept.
- Review policy per project group, step 2 of #152 (migration 0047): minimum approvals (default all), required reviewers
  and
  an optional role group (e.g. QA) whose member must approve. `submit` refuses a
  change that cannot meet the policy of every affected group; the review outcome
  uses it. Form on the group page, `GET`/`PUT /api/v1/projects/{code}/review-policy`.
  Nothing changes for groups without a policy.
  Review fixes: admins maintain a group hidden by need-to-know, a role group the
  reader cannot see is not named, only the parts of the policy the assigned
  reviewers can meet count after submit, a required person who is the author
  gets a specific message, ungrouped items count as "all reviewers".
- Scoped personal access tokens (threat model F2, #151 step 6, #152 step 4):
  a token gets a scope when it is created (account page, `POST /api/v1/tokens`,
  `teamcraft user create-token --scope`). `full` = read, write and approve (what every token had before; existing tokens
  and the desktop app's token
  stay `full`), `write` = read and write but no approving (reviewing a change
  order, deciding a change request, making a revision obsolete), `read_only` =
  GET/HEAD and the read-only MCP tools, `mcp_only` = only `POST /api/v1/mcp`.
  Refusals are 403 and write nothing; a token cannot mint a token with more
  rights than its own. The desktop app's new tokens now expire after 30 days
  without use (renewed on every use) instead of a fixed 90 days; existing
  desktop tokens keep their fixed expiry.
  Migration `0046`.
- The web *New item* form sends files above 32 MiB in chunks too (resumable, like the revision page); the
  upload sessions may now have no revision and only join the creation of an item. Without JavaScript the form still
  submits all files in one request.
- Need-to-know project groups, step 1 (#151): a restricted group can limit
  administrator access (`project_policies`, migration 0043): `with_reason`
  (time-limited, audited elevation with a written reason; managers are
  notified) or `none` (administrators manage but do not read). Web form on
  the group page and `GET`/`PUT /api/v1/projects/{code}/policy`,
  `POST`/`DELETE /api/v1/projects/{code}/elevations`. Nothing changes for
  groups without a policy. Migration 0044 keeps the elevation history when an
  account is deleted. While a policy is in force an administrator who is no
  manager member cannot loosen it, open the group, link an IdP group or add
  themselves; `/admin/audit` and webhooks honour the rule.
- Need-to-know project groups, steps 3 and 4 (#151; migration 0051): interface switches per restricted group
  (`api_tokens`, `mcp`,
  `assistant`, `webhooks`, `packages`; a switched-off interface sees the group
  as non-existent), a read and download log (`access_log`: views, file
  downloads, Pack and Go, BOM exports with channel and client address, one
  entry per object and user within five minutes) with a retention per group,
  `teamcraft access-log purge` (audited), `GET /api/v1/projects/{code}/access-log`
  and a form and table on the group page. `tests/interface_switches.rs` fails
  when an interface has no switch or no code applies it. Everything is allowed
  and nothing is logged by default.

- Wider separation of duties (#152, step 1): a reviewer must not have created
  the change, submitted it (an administrator acting for the author) or changed
  the revisions under review (revision creator, file uploader, logged edits).
  Checked when adding a reviewer, on submit and on every decision. The
  reviewer suggestions never offer such users. An administrator who prepared
  the draft for the author (items, reviewers, edits, submit; read from the
  audit log) cannot review it either. Migrations `0041`/`0042` add
  `changes.submitted_by` and `changes.four_eyes`. Upgrade: changes already in
  review keep working (only the author is refused); the editor and preparer
  checks apply to drafts and to every later submit.

- Company AI instead of shadow AI (data-loss prevention):
  `TEAMCRAFT_LOCAL_AGENTS=off` lets administrators turn off local AI agents (the desktop app's *Agent* view, ACP), so
  that AI use goes through the
  server-side assistant *Ask TeamCraft* with the provider and key the
  organisation configured (Anthropic, OpenAI/Azure, or a local
  OpenAI-compatible server), its per-question audit and its limits; the key
  never reaches a client. `GET /api/v1/me` reports
  `capabilities.local_agents`; the desktop app ends a running agent (it
  asks again when the Agent view opens, every minute and before every
  message) and refuses to start one, and its *Agent* view (`Ctrl/Cmd+4`) runs on the
  company AI automatically, with no local option (or, without a configured
  assistant, shows that AI is switched off by the administrator). When the
  server offers both, *Company AI* / *Local agent* in the Agent toolbar
  switches between them, remembered per server and user;
  `POST /api/v1/mcp` refuses every call with `403`, for every token (also
  the `teamcraft mcp` bridge, agents set up by hand and older desktop apps;
  the built-in assistant calls the tools inside the server and is not
  affected), and `capabilities.mcp` turns `false`. The default `allowed`
  changes nothing. The REST API stays open to a user's own token (scoped
  tokens, F2, are the complement): cooperative enforcement, not a barrier.
- **Admin → AI** (`/admin/ai`): the local-agent setting, the MCP endpoint's
  state and the configured assistant (provider, model, host, limits, whether
  a key is set – never the key).
- HTML reports of FEA/CFD tools (`.html`, `.htm`) are read as text for the
  search, `read_file_text` and `propose_result_values` (#141): table rows as
  lines with ` | ` between the cells, numbers and units as written, entities
  decoded; scripts, styles, comments, embedded images and hidden elements are
  skipped and nothing is fetched. An own bounded reader (`src/htmltext.rs`)
  runs in the isolated `teamcraft text-extract` child (`--format html`) with
  the limits of the PDF reader; new fuzz target `htmltext`.
- Files of ANSYS Fluent, STAR-CCM+ and Simcenter 3D are recognised more
  precisely: NX `.sim`/`.fem`/`.afm` by their `SPLMSSTR` container, text
  `.fem` as OptiStruct deck, `.dat` Nastran decks written by Simcenter 3D,
  `.f04`/`.pch`, Fluent meshes (`.msh`, `.msh.h5`), gzip-compressed and HDF5
  case/data/mesh files (checked by signature), projects (`.flprj`), `.cdat`,
  journals (`.jou`), transcripts (`.trn`) and report files (`report-file-*.out`), STAR-CCM+ solution histories (`.simh`)
  and macros (`.java` naming STAR-CCM+), Gmsh meshes. Transcripts, journals, macros and
  Nastran text output are indexed as text; a large plain-text file keeps its
  last 64 KiB in the search text and `read_file_text`.
- Extraction templates: a new method `table` for whitespace-separated tables
  with quoted column names (Fluent report files; migration 0040), and
  `pick = last` reads the last 2 MB of a file larger than 2 MB first. New
  fuzz targets `cadformat` and `resultscan`.
- 3D preview of SOLIDWORKS parts (`.sldprt`, 2015 and later) from the
  display tessellation SOLIDWORKS stores in the file, refined along its
  exact surface normals like NX parts. SOLIDWORKS assemblies are put
  together from the previews of their part files, with the placements of
  their component tree; suppressed and hidden components are left out. The
  thumbnails of SOLIDWORKS parts and assemblies are rendered from the 3D
  preview.
- 3D preview of standalone JT files (JT 9 with topologically compressed
  triangle LODs; other versions report their version), graphical revision
  comparison (*Compare with …* lays another version or revision over the
  model) and 3D notes pinned to a picked point of a file version (#200).
- Storage quotas per user and for the whole vault (a refused
  upload gets 413 and stores nothing), optional malware scanning with ClamAV (`TEAMCRAFT_CLAMD_ADDR`; infected files are
  refused and never stored),
  likely duplicates by name (`GET /api/v1/items/duplicates`, a hint after
  creating an item), bulk revise and obsolete (`POST /api/v1/items/bulk`, up to
  200 items, one transaction each), and a section plane and point-to-point
  measuring in the 3D viewer (web and desktop) (#199).
- One-click copy of item numbers, printable QR labels of a revision (the QR
  code of the short link `/i/<number>`), and a warning before removing a
  file that CAD files of other items still reference (#202).
- New item form: chunked, resumable uploads of large files, as on the
  revision page (#164).
- Create a BOM from the CAD references the server found (#180): a preview with
  instance counts as quantities (NX placed instances, SOLIDWORKS component
  tree; otherwise 1, flagged as assumed), unmatched names and hidden items
  counted, then the chosen lines in one audited transaction. Web UI and
  `GET`/`POST /api/v1/items/{n}/revisions/{code}/bom/from-references`.
- Desktop: a structure view of assemblies in the navigator, and checking out
  an assembly gets its parts – missing parts are downloaded read-only, parts
  changed locally are never overwritten and are listed (#183).
- Adding files to an existing item (#181): the Files card says how (check out
  and add, locked by someone else, in review, frozen – revise), offers *Check
  out and add files* and takes dropped files; the desktop app has *Add files…*
  (copies into the working folder, checks out first if needed).
- New simulation from an item (#178): the form is prefilled from the item and
  the item is linked as the basis in the same transaction; `POST /items`
  takes `basis`.
- Simulation results: *Fill with AI…* on the Results card with a box to say
  which numbers to extract and which limits apply; the assistant proposes
  values that a person accepts (#177).
- Offboarding (#173, minimum fix): managers release the check-outs of
  deactivated members (also in bulk), demote managers (at least one active
  manager stays), take over the change orders of a deactivated author; a
  change with a deactivated reviewer cannot be submitted; runbook *When
  someone leaves* in the admin guide.
- Obsolete and supersede through a change order (#152 step 3): a group
  setting `obsolete_requires_change`, change order lines with the action
  `obsolete` or `supersede` applied on release, and watchers are notified of
  a supersede.
- Need-to-know groups (#151): the switches `notification_content`,
  `external_llm` (with `TEAMCRAFT_ASSISTANT_INTERNAL_URLS`) and
  `desktop_sync`.
- Mutation testing with cargo-mutants (#170): configuration, a report-only
  check on pull requests and a weekly run; the gaps of the first
  whole-repository run are closed with unit tests (#207).

### Changed

- Desktop app, local agents: calls of TeamCraft's own read-only MCP tools (by the server's `tools/list` annotations) are
  allowed once without a
  permission prompt and marked *Allowed automatically (read-only)* in the
  tool list; the server still answers with the user's rights only. Write
  tools, other servers' tools, the agent's own tools and every request the
  app cannot identify for certain still ask. *Settings → Agents… → Ask
  before read-only TeamCraft tools* restores a prompt for every call.
- Desktop: *Ask TeamCraft* and *Agent* are one view. The company AI (the
  server's assistant, with page context, quick actions, the drafts checkbox
  and the conversation kept on the server) is a backend of the *Agent* view (`Ctrl/Cmd+4`, the *Agent* button of
  revision and change tabs); the *Ask*
  rail button, the drawer beside the tabs, *View → Ask TeamCraft*
  (`Ctrl/Cmd+5`) and the *Ask…* toolbar buttons are gone. The web UI keeps
  its sidebar.
- Extraction templates for `.html` files run on the extracted text instead of
  the raw markup.
- Text and CSV files keep their lines and decimal numbers in the stored text,
  so `read_file_text` shows the real text (only ASCII STL, OBJ and KiCad files
  still drop decimal numbers for the search). Files uploaded before keep their
  old text until a new version is uploaded.
- Admin → Attributes: the field "Order" is called "Position in forms" (#179).
- CI runs the tests with `cargo nextest`, and a unit test fails after 1 s
  unless it is slow on purpose (#209).

### Fixed

- The sign-in and error pages showed the logo twice in dark mode (#182).
- After a refused migration (changed checksum, dirty version) the next start
  no longer waits forever for the migration lock (#209).
- `POST /api/v1/change-requests` checks the 100-item limit before looking up
  the items (#163).
- Tests and CI on `main` after merges: audit guard exemptions, the
  `file_versions_solver_summary_object` check is validated,
  unique migration numbers with a guard test, rustdoc links and test
  fixtures (#196, #204, #208).

## [0.2.5] - 2026-11-07

Changes since the `v0.2.0` tag.

### Added

- The desktop app tells the user when its version does not fit the server (version handshake, see the support policy).
- The desktop settings dialog has the notification settings of the web account
  page (what to be told about, e-mail, Mattermost, send a test);
  `GET /api/v1/notifications/settings` also returns the form description.
- The desktop settings have *Change password…* (`POST /api/v1/me/password`;
  hidden for single-sign-on accounts, `GET /api/v1/me` has `auth_source`).
  Wrong current passwords of the own password change, in the web form and over
  REST, count like failed sign-ins (429 with `Retry-After`) and are audited as
  `user.password_failed`.
- Administrators can replace the wide logo (top left) and the square logo (bottom left, tab icon) under *Admin →
  Branding*; the desktop app shows them
  too. See [Branding](https://warr-ev.github.io/TeamCraft/admin/branding.html).
- `GET /metrics` in the Prometheus text format (request counts and latency,
  database pool, outbox backlogs, 3D preview queue), enabled by
  `TEAMCRAFT_METRICS_TOKEN`.
- As-built records: an item type `as_built` for one physical unit (or lot) with
  the design revision it was built to, serial number, as-built BOM and
  deviations from the design with a disposition; REST, MCP and web UI. Units
  are not recorded against obsolete design revisions; build records are not
  part of the Pack and Go ZIP.
- Sign-in, failed sign-in and sign-out are recorded in the audit log, with how
  the user signed in (password, SSO or first-start setup).
- A sign-in throttle slows down repeated failed sign-ins.
- 3D preview of NX parts (`.prt`) from the JT tessellation NX stores in the
  file, refined along its exact surface normals so round faces stay round.
  The thumbnail of an NX part is rendered from it instead of the small JPEG
  stored in the file.
- 3D preview and thumbnail of NX assemblies, put together from the previews
  of their part files (found by file name, sub-assemblies included);
  components on layers the assembly hides are left out, as in NX.
- Desktop app: an update notice. At most once a day the app asks GitHub for
  the latest release and shows a link to it in the status bar; it never
  downloads or installs anything. *Settings → Updates* switches it off.

### Changed

- Accessibility: an automated check runs on every rendered page; keyboard
  flows were completed and the Escape key closes panels.
- The MCP tools are split by area (`src/mcp/tools.rs`); no behaviour change.
- The desktop UI is split into ES modules per view (`desktop/ui/js/`, no build
  step) instead of one 5,000-line `app.js`; CI checks that every module's
  imports are complete (`scripts/check-desktop-modules.mjs`). No behaviour change.
- The service functions for requests are split into smaller modules; no
  behaviour change.
- The invariants of the remaining mutating service functions are documented.

### Fixed

- Desktop app: the assistant answer hung when a whole line looked like an item
  number to the folder import (two variables of the same name), and item
  numbers in answers were never links. Simulation numbers (`SIM-…`) are links
  now as well, in the web UI too.

- The reference scan records the names of STEP exports as a second name, and
  no longer reports noise for JT files.
- The duplicate-files report counts the files of a hidden revision correctly.
- Two administrators can no longer remove each other at the same time.
- The command line commands write their log output to standard error.

### Security

- Web requests that change data are refused when they carry the session cookie
  but neither an `Origin` nor a `Referer` header (cross-site request forgery).
- `Strict-Transport-Security` is sent when the public URL uses `https://`.
- Changing one's own password ends the other sessions of the user.
- The file readers for untrusted uploads (CAD, mesh, point-cloud and BOM
  table files) no longer panic on malformed input.
- The child processes that convert files start with a cleared environment.
- Desktop app: the sign-in token is kept in the OS keychain (Windows
  Credential Manager, macOS Keychain, Secret Service on Linux); the token file
  of earlier versions moves there at the next start. Without a keychain the
  app keeps the private file and shows a warning. Server addresses with plain
  `http://` to another computer get a warning.

[Unreleased]: https://github.com/WARR-eV/TeamCraft/compare/v0.4.0...HEAD
[0.4.0]: https://github.com/WARR-eV/TeamCraft/compare/v0.3.2...v0.4.0
[0.3.2]: https://github.com/WARR-eV/TeamCraft/compare/v0.3.1...v0.3.2
[0.3.1]: https://github.com/WARR-eV/TeamCraft/compare/v0.3.0...v0.3.1
[0.3.0]: https://github.com/WARR-eV/TeamCraft/compare/v0.2.20...v0.3.0
[0.2.20]: https://github.com/WARR-eV/TeamCraft/compare/v0.2.19...v0.2.20
[0.2.19]: https://github.com/WARR-eV/TeamCraft/compare/v0.2.18...v0.2.19
[0.2.18]: https://github.com/WARR-eV/TeamCraft/compare/v0.2.17...v0.2.18
[0.2.17]: https://github.com/WARR-eV/TeamCraft/compare/v0.2.16...v0.2.17
[0.2.16]: https://github.com/WARR-eV/TeamCraft/compare/v0.2.15...v0.2.16
[0.2.15]: https://github.com/WARR-eV/TeamCraft/compare/v0.2.14...v0.2.15
[0.2.14]: https://github.com/WARR-eV/TeamCraft/compare/v0.2.13...v0.2.14
[0.2.13]: https://github.com/WARR-eV/TeamCraft/compare/v0.2.12...v0.2.13
[0.2.12]: https://github.com/WARR-eV/TeamCraft/compare/v0.2.11...v0.2.12
[0.2.11]: https://github.com/WARR-eV/TeamCraft/compare/v0.2.10...v0.2.11
[0.2.10]: https://github.com/WARR-eV/TeamCraft/compare/v0.2.9...v0.2.10
[0.2.9]: https://github.com/WARR-eV/TeamCraft/compare/v0.2.8...v0.2.9
[0.2.8]: https://github.com/WARR-eV/TeamCraft/compare/v0.2.7...v0.2.8
[0.2.7]: https://github.com/WARR-eV/TeamCraft/compare/v0.2.6...v0.2.7
[0.2.6]: https://github.com/WARR-eV/TeamCraft/compare/v0.2.5...v0.2.6
[0.2.5]: https://github.com/WARR-eV/TeamCraft/compare/v0.2.0...v0.2.5
