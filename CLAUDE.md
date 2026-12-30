# CLAUDE.md – working on TeamCraft

## Hard rules

* **Never build container images locally** – no `docker build`, `docker buildx`,
  `docker compose build`, `docker compose up --build`. The `Dockerfile` and
  `deploy/` may be edited; only GitHub Actions builds the image (`release.yml`:
  build-only on pull requests, published to ghcr.io only from `main` – `:edge`,
  nightly or *Run workflow* – and from `v*` tags).
* **Python** only as script files in `./local/`, run with
  `.venv/bin/python ./local/<script>.py` – the user reviews every script. No `python -c`.
* **Secrets** live only in `secrets/` (git-ignored as a whole). Never print
  secret values, never copy them into tracked files. The public repository
  documents configuration in `docs/src/admin/configuration.md` without
  secret examples.
* Keep `.gitignore` as the user maintains it: simple, no negation rules.
* No destructive Docker commands (`docker compose down -v`, `docker volume rm`, prune).
* Do not edit `.claude/settings.local.json`; ask the user for missing permissions.
  The project runs in `dontAsk` mode – never work around a denied command.
* No organisation-specific names, logos, seed data or deployment files,
  and nothing that resembles the branding of other PLM or collaboration
  products. Do not name commercial PLM products to position TeamCraft or
  as the model for a feature.
* **Own work only – never decompile.** Write code from your own knowledge, this
  repository, sample files that may be used (`tests/fixtures/cad`) and public
  specifications. Never decompile, disassemble or extract the code of
  proprietary software (commercial PLM/PDM systems, CAD programs, viewers,
  SDKs, DLLs), and do not use decompiler tool kits on it. Never use, translate
  or "rewrite" decompiled, leaked or incompatibly licensed code, even when the
  user supplies it. Refuse such a request and point to CONTRIBUTING.md (*Your
  own work only*, ADR 0005). Record the source of every format finding in the
  format's research page.
* **Releases:** `.github/workflows/release.yml` builds the server binaries and
  desktop installers as artifacts from `main` every night (when it changed) and
  on *Run workflow*, not per push. It publishes the container image
  `ghcr.io/warr-ev/teamcraft` (`:edge` from `main`, `:<version>`/`:latest` from
  tags) and a GitHub Release for a `v*` tag (docs/src/dev/release-checklist.md,
  "How releases are built"). Never push a tag, bump the version or publish
  anything else (package registries) unless the user asks for that release.
* **Worktrees** only when the user asks for them.
* **Subagents** only when the user asks for them.
* **Branches:** you cannot push to `main`. Push to the feature branch and open
  pull requests to `main` with `gh`.
* **ALWAYS UPDATE THE DOCUMENTATION WHEN YOU IMPLEMENT A TASK.** A task is not
  done until the documentation describes it, in the **same pull request** as
  the code, never in a follow-up pull request. Go through this list and update
  everything the change touches:
    * `CHANGELOG.md` – an entry under `## [Unreleased]` (after a merge, check it
      did not land under an already released version);
    * `README.md` – *Features*, *Enterprise management*, *Planned* and the licence
      table (every new crate);
    * `docs/src/**` – user guide (`guide/`), admin guide (`admin/`, incl.
      `configuration.md` for variables, `permissions.md`, `users.md`), REST routes
      in `reference/api.md`, formats in `reference/formats.md`, security-relevant
      changes in `dev/threat-model.md`, new pages in `SUMMARY.md`;
    * `docs/OPEN_WORK.md` – tick the work item, name what is left;
    * desktop changes also in `desktop/README.md` and `docs/src/guide/desktop.md`;
    * `platforms/*.md`, `CONTRIBUTING.md`, `SECURITY.md`, `deploy/` and the *Architecture* map in this file when they
      are affected.

  When you notice merged work of other contributors that is missing from the
  documentation, document it too. The final report names the documents updated.
* **No local builds or test runs.** GitHub CI runs the tests on every push;
  the user does the build tests.

## Git rules

**Commit and push after each implemented feature.** Fix what CI reports in
further commits. If a push is rejected because the remote moved,
tell the user immediately and ask them to run `! git pull --no-rebase && git push`
(only plain `git pull` is permitted here) – do not keep committing silently.

**No secrets in the history** – before every commit:

* `git status --short` – nothing under `secrets/`, no `.env`, no dumps, no vault data;
* `git diff --cached` – no tokens (`tc_pat_…`, `tc_sess_…`), passwords, client
  secrets, webhook URLs or private keys;
* never print real secret values in commit messages.

If a secret was committed anyway: stop, tell the user, and have it rotated.

**Research findings** (how other systems solve something, licences,
feasibility for an open-source project) get their own page in
`docs/src/research/` (listed in `index.md` and `docs/src/SUMMARY.md`) and are
committed and pushed right away – before the implementation starts.

## Architecture

```text
src/main.rs        CLI (clap): serve (default), local (test installation, src/localserver.rs), migrate, user, vault check, assistant check, rescan-references, healthcheck, mcp (stdio bridge), preview-mesh, text-extract, preview-drawing, scan-refs and parse-file (hidden)
src/localserver.rs `teamcraft local`: private PostgreSQL cluster (bundled postgresql/bin, --pg-bin or installed; initdb with a random
                   scram password, 127.0.0.1 + free port, no socket) + the server on 127.0.0.1 via a config overlay; stops PostgreSQL
                   after the server, port file against a second instance, --exit-with-stdin for the desktop app
src/lib.rs         AppState, router (healthz/readyz, /api/v1, web UI), security headers, request ids (x-request-id,
                   outermost layer; RequestId extension read by web::html_errors), tracing
src/i18n.rs        message catalogs shared/i18n (t(), plural, numbers and dates); error_message(): English AppError sentences → the
                   reader's language by the msg.* / term.* templates (JS twin errorMessage in shared/js/i18n.js; guard: every
                   msg.* template is a literal of src/); error::localized rewrites API/JSON error answers by Accept-Language
src/ids.rs         typed ids (ItemId, RevisionId, ChangeId, ProjectId, UserId): newtypes over Uuid, transparent for serde/sqlx, no From<Uuid>;
                   the kind is given where an id is made (`ItemId(id)` from a path, `row.typed_id()`, `Actor::user_id()`)
src/config.rs      env configuration; every variable also as NAME_FILE; all optional for local use
src/domain.rs      pure rules: Role, ItemType, LifecycleState, ChangeStatus, revision letters, numbering schemes, skins, validation
src/services/      business logic – the only code that writes to the database
                   (explorer.rs: vault explorer listing; projects.rs: self-service groups with managers;
                    references.rs: item and CAD file references; impacts.rs: change propagation to dependents;
                    feed.rs: the live change feed of #603 – what changed since a snapshot cursor, read from the audit log;
                    notifications.rs: in-app notifications, watch lists, settings – created in the event's transaction;
                    imports.rs: BOM import – one plan for preview and import, one transaction; staged_imports for the web flow;
                    insights.rs: read-only BOM health check and duplicate files;
                    thumbnails.rs: the main thumbnail of a revision – one rule (revision page, lists) and one
                    batched query per list page (#420);
                    people.rs: people found by the desktop's search and the overview of one person – latest check-ins,
                    current check-outs, with the reader's visibility (#608);
                    step_export.rs: an Inventor part as STEP from its exact solid (mesh/inventor/exact.rs), refused when it is not what the preview shows,
                    exact_surfaces.rs: the exact surfaces under a part's preview mesh, for *Measure* (shared/js/exact-measure.js),
                    stl_export.rs: a single part as binary STL in millimetres – bounds of the deviation, length unit,
                    refusals (#608);
                    file_check.rs: duplicates of new files – read-only check per group and the upload guard (#359);
                    moves.rs: files to other folders without a check-out – preview, all or nothing, item folder follows;
                    attributes.rs: custom attribute definitions (admins), values per revision in revisions.attributes;
                    mass_properties.rs: material library, mass settings of revisions/files, mass/CG/inertia roll-up;
                    usage.rs: usage statistics – desktop reports, admin overview, sharing with the developers (#383);
                    archive.rs: the CAD archive – Send to trash, trash requests (decide, withdraw), restore, the desktop lookup;
                    browse_rights = who may show archived items in the file browser, per group (#652);
                    archived items are left out of lists by domain::ArchivedFilter and read-only via revisions::ensure_not_archived;
                    offboarding (#173): offboarding.rs = holdings report per user + idle SSO users, checkouts.rs =
                    check in all / release_held, deactivation.rs = *Offboard and deactivate* (hand-over, token
                    revocation, releases), ownership.rs = item owner + hand_over, manager_gaps.rs = groups without an
                    active manager, season.rs = season handover per group;
                    save_as.rs: a new item from a revision – files one folder down in the same group, mass settings without
                    the measured values;
                    restricted_content.rs = is a file, version, revision or attachment in a restricted group; account_alerts.rs =
                    notices on password reset and e-mail change of members of need-to-know groups)
src/web/           HTML handlers (cookie sessions, flash messages, CSRF origin check, error pages,
                   explorer.rs = /vault, auth_pages.rs incl. first-start /setup, imports.rs = BOM import,
                   live_updates.rs = /live/feed + /live/stream + /live/matches of the live pages; WebCtx takes the page's feed cursor
                   first, before anything of the page is read)
src/api/           JSON REST API (bearer tokens only, never cookies)
src/mcp/           MCP server at POST /api/v1/mcp (stateless JSON-RPC, bearer PAT); tools.rs = tool table, results,
                   dispatch; tools/*.rs = handlers per area, schemas, args, prompts – over services::* (read-mostly,
                   writes only draft changes); tests/mcp_contract.rs snapshots the tool list, schemas and prompts
                   (tests/fixtures/mcp/contract.json); `teamcraft mcp` = stdio bridge in main.rs
src/auth.rs        Argon2 passwords, tokens, cookies, WebUser/ApiUser extractors, client_address (X-Forwarded-For only from
                   TEAMCRAFT_TRUSTED_PROXIES, read from the right)
src/oidc.rs        OIDC authorization code + PKCE (any provider), group → role mapping; ID tokens and back-channel logout
                   tokens checked against the provider's jwks_uri (RS/PS/ES via ring, HS* ID tokens with the client secret;
                   verified_payload), https endpoints except loopback (secure_endpoint); POST /auth/oidc/backchannel-logout
                   (mounted in lib.rs outside the web CSRF guard)
src/llm/           provider-neutral LLM layer (no TeamCraft types): Turn/ToolCall/Reply/Usage/LlmError, pure Provider trait
                   (encode/decode/error table), Transport trait; http.rs = the one reqwest client (no redirects),
                   anthropic.rs = Messages API, openai.rs = Chat Completions (OpenAI, Azure, Mistral, Ollama, vLLM …)
src/assistant.rs   built-in assistant ("Ask TeamCraft"): tool loop over src/llm with the MCP tools,
                   Tools trait (fake in tests), markdown-lite → safe HTML, "Open 3D preview" links from the
                   open hints of open_3d_preview (mcp/tools/preview_tools.rs; URL checked: own viewer page only);
                   services/assistant.rs runs it for a user and writes the audit record (no content); resolves the page
                   context with the user's rights; services/assistant_threads.rs = the per-user conversation (text only)
src/pagecontext.rs the page the user is on (kind, ids, view, rule, query, rows shown): parsing and caps only – ids are hints
src/vault.rs       content-addressed file storage (objects/ab/cd/<sha256>)
src/httprange.rs   Range / If-Range of file downloads (ETag = SHA-256, 206 / 416): resumable downloads
src/filecache.rs   no-store for files, previews and exports of restricted groups (route table, a test checks it against the routers; #438)
src/mesh.rs        pure-Rust 3D readers (STL, OBJ, PLY, OFF, 3MF, AMF, glTF, 3DS, PTS/XYZ/LAS, E57 scans placed by their pose with page CRCs checked: mesh/e57.rs, STEP via truck, NX parts via their JT stream: mesh/jt.rs, SOLIDWORKS parts via their display lists: mesh/sw.rs, Inventor parts via their graphics segment: mesh/inventor.rs (exact solid beside it, compared face by face: mesh/inventor/exact.rs), CATIA V5 parts via their CGR data: mesh/catia.rs, Creo parts tessellated from their B-rep: mesh/creo/ (assemblies: mesh/creo/asm.rs, NeuAsmSld), Fusion designs via their display scene: mesh/f3d.rs, all + PN refinement mesh/pn.rs,
                   Rhino .3dm: stored meshes, SubD subdivided, blocks placed: mesh/rhino.rs,
                   SketchUp .skp: faces triangulated (mesh/earcut.rs), components placed: mesh/sketchup.rs, 3–2020 files via vendor/openskp,
                   stand-alone JT 10 files with their scene graph: mesh/jt10.rs, JT 9.5 assemblies through the same
                   scene graph; STEP: mesh/step.rs (`read_part` = one part with a chosen deviation, for STL), mesh/p21.rs,
                   mesh/tessellated.rs), IGES: mesh/iges/ (file = records, curve, surface, tess = own trimming in the parameter plane),
                   KiCad boards: mesh/kicad.rs over mesh/sexpr.rs (board from Edge.Cuts; model placements composed by
                   services/assemblies.rs), VRML models: mesh/vrml.rs → TCMESH01;
                   mesh.rs = read() dispatch only; mesh/model.rs = Mesh, fields, TCMESH01 encode/decode;
                   mesh/helpers.rs = bounded byte access and limits; one file per simple format with its own tests
                   (stl = also writes binary STL, obj, ply, off, three_mf = 3MF+AMF, gltf, three_ds, points = PTS/XYZ/LAS)
vendor/            vendored third-party crates as path dependencies, unchanged, with their licences (vendor/README.md): openskp (MIT),
                   autodesk-brep (MIT OR Apache-2.0: exact solid of Inventor parts, STEP writer; only in the preview process),
                   autodesk-appearance (MIT OR Apache-2.0: colour of Inventor parts, called by mesh/inventor/appearance.rs)
src/simmesh.rs     simulation results with fields: simmesh/vtk_legacy.rs, vtk_xml.rs, frd.rs over simmesh/grid.rs (cells → outer surface) and numbers.rs
src/preview.rs     preview cache (vault/previews/), isolated conversion in a child process with time limit
                   (also the shape signatures and the mass integrals, cached per content hash; STL exports of single parts
                   per content hash, deviation and unit, newest four kept)
src/sandbox.rs     sandbox of the parser children on Linux: `confine` (Landlock: only input and outputs; seccomp: no programs, sockets,
                   other processes), called in main.rs / preview::confine_job before the file is read; the server's `protect_secrets`
src/isolated.rs    the hidden `teamcraft parse-file` child: every parser of uploads the server needs an answer from at once (search
                   text, export name, design properties, thumbnails, BOM files, assembly structures), JSON answer; a new parser of
                   uploaded content goes here as a `Job`, never into `spawn_blocking`
src/massprops.rs   pure mass properties of closed meshes (Eberly), edge check, inverted-mesh fix, parallel axis
src/textindex.rs   text extraction from uploads for the full-text search (plain text with its numbers, STEP/IGES strings;
                   PDF via pdftext, HTML via htmltext – both in the isolated `text-extract` child)
src/pdftext.rs     text layer of PDF reports and the isolated `teamcraft text-extract [--format pdf|html|sheet]` child
                   (sheet = spreadsheets of BOM and result imports, see bomtable::read_grid_isolated)
                   (size, page, time, memory limits; MAX_CHARS of the extracted text)
src/htmltext.rs    text of HTML reports (FEA/CFD report generators): own bounded tokenizer, table rows as ` | ` lines,
                   scripts/styles/hidden elements skipped, charset sniffing; run in `text-extract --format html`
src/resultscan.rs result values from `teamcraft-results.json|csv` and per-group extraction templates (pure, bounded)
src/cadformat.rs   file formats of CAD/BIM/DCC/mesh/point-cloud programs, stored in files.format
src/drawing.rs     2D previews (DXF, Gerber, Excellon): layered model, drawing/{tags,dxf,cut}.rs (DXF, area and cut length only when
                   certain), drawing/{gerber,aperture,excellon,board}.rs (board layers, roles, stacked board view), drawing/png.rs
                   (thumbnail); preview/drawing.rs = cache + isolated `teamcraft preview-drawing` child; viewer shared/js/drawing.js
src/cadrefs.rs     file names referenced inside CAD files (assemblies, drawings, STEP, KiCad) for reference tracking
src/nxpart.rs      NX part stream container (SPLMSSTR): directory, reference streams, preview stream – read with seeks
src/nxasm.rs       NX assemblies: components + placements from /Root/FastLoad/Structure (OM objects, hash map instance→record);
                   services/assemblies.rs composes the assembly preview from the parts' previews (found by file name)
src/fusion.rs      Fusion design archives (.f3d): ZIP with Zstandard entries (ruzstd), size/CRC-checked; sample archives for tests
src/scdesign.rs    SolidCraft designs (.sc): ZIP design container (bounded, size/CRC-checked, unknown versions = nothing found), embedded thumbnail,
                   document of ZIP or JSON designs, linked designs with placement counts (cadrefs),
                   design properties (metadata text keys → file_versions.properties, mismatches with the item, #367)
src/scbom.rs       BOM of a SolidCraft assembly from its design (components, placements, BOM types) → BomTable for the BOM import
src/swpart.rs      SOLIDWORKS 2015+ section container: Deflate sections (bounded, CRC-checked), PreviewPNG, component tree (COMPINSTANCETREE):
                   referenced files and placements (assembly previews, also via services/assemblies.rs)
src/invpart.rs     Inventor files: OLE storage RSeStorage, zlib or Zstandard segments (meta stream: section lengths + class UUID table),
                   sections, typed arrays; src/invplace.rs: assembly components (UFRxDoc: files, visibility) + placements
                   (AmRxSegment) + design views (DesignViewSegment, `?view=` of the mesh routes; `ViewRules` = paths of hidden and shown
                   components and the view each sub-assembly shows, the outermost assembly counts), composed by
                   services/assemblies.rs (a change of these rules needs a new number in INVENTOR_RULES there); src/invasm.rs: occurrence counts per referenced
                   file (BOM quantities, suppressed occurrences left out)
src/catprod.rs     CATIA V5 products: container table (document UUIDs), CATProdCont object stream → instances, part numbers,
                   placements; components found by document UUID or part number in services/assemblies.rs
src/thumbnail.rs   preview images stored in Inventor / Solid Edge / SolidWorks / NX files (OLE via cfb, PNG, DIB → BMP, JPEG), cached in previews/;
                   NX, SOLIDWORKS and Inventor parts/assemblies, CATIA parts/products, Creo parts/assemblies, Rhino and SketchUp models, Fusion designs: a PNG rendered from the 3D preview instead (mesh/render.rs, software z-buffer)
src/bomtable.rs    BOM tables exported by CAD programs (CSV/TSV, Excel, ODS): header synonyms, levels, units – heuristic;
                   the server reads spreadsheets only through read_isolated (text-extract child, ZIP unpacked-size check)
src/stepbom.rs     product structure of STEP assemblies (own Part 21 reader: PRODUCT … NEXT_ASSEMBLY_USAGE_OCCURRENCE) → BomTable
src/assets.rs      embedded CSS/JS/logos/fonts, cache busting (?v=<asset hash>, ETag)
src/notify.rs      Mattermost error webhook (rate limited)
src/delivery.rs    e-mail (SMTP via lettre) and Mattermost delivery of notifications from the outbox
src/mattermost.rs Mattermost bot client: direct messages only (user lookup, direct channel, post), failure classification
src/webhooks.rs    outgoing event webhooks: outbox worker (SKIP LOCKED), HMAC signature, backoff, SSRF guard;
                   services/webhooks.rs = admin CRUD + emit() inside the event's transaction
src/live.rs        live updates (#603): one watcher per instance (audit log every 250 ms while a stream is open) and the
                   event stream GET /api/v1/feed/stream (ready/change/keep-alive, no data; limits per user and instance);
                   services/feed.rs = the feed GET /api/v1/feed?since= (snapshot cursor over audit_log.writer_xid, the
                   reader's rights, subjects only); the web pages follow it with static/live.js
templates/         MiniJinja templates, embedded via include_str!
static/            web-only CSS (style.css) / JS (app.js, live.js = live pages: one stream per browser over Web Locks +
                   BroadcastChannel, reload or a *Reload* line; rules tested by scripts/web-live-rules.test.mjs), embedded
shared/            UI files of web UI and desktop app (css/skins.css, css/assistant.css, fonts/, js/viewer.js, js/exact-measure.js, js/assistant.js,
                   js/space-mouse.js = 3D mouse: reports, axes, camera arithmetic, WebHID (scripts/viewer-space-mouse.test.mjs),
                   js/format.js + states.js + markdown.js + dom.js; rules and drift guards in shared/README.md):
                   served at /static/shared/… via a build.rs asset table (scripts under /static/shared/v/<version>/),
                   mirrored into desktop/ui/static/shared by desktop/build.rs; SPDX MPL-2.0 header on every file;
                   test-vectors/*.json pin the Rust twins (src/ui_vectors.rs) and the JS (scripts/shared-vectors.test.mjs)
migrations/        sqlx migrations, embedded, applied on start
tests/             end-to-end tests; tests/common creates a temporary database (with fixture project groups) per test
tests/fixtures/cad openly licensed NIST CAD files (Inventor, NX, SolidWorks, Creo, CATIA V5, STEP) with manifest.tsv, checked by tests/cad_fixtures.rs
docs/              mdBook documentation (Doxygen-style theme in docs/theme/), published with rustdoc via GitHub Pages
platforms/         short build-and-test guides: linux.md, macos.md, windows.md
Dockerfile         server image (rust builder → distroless/cc, non-root, HEALTHCHECK), built by CI only
deploy/            production Docker install: docker-compose.yml (teamcraft + postgres), teamcraft.env.example, install.sh;
                   desktop-policies/ = ADMX/ADML, macOS profile and Linux JSON of the desktop policies (#378);
                   demo/demo.sh = snapshot, nightly update (newest image + reset) and reseed of a hosted live demo
                   (TEAMCRAFT_DEMO_USER: read-only public account, auth::refuse_demo_write; data from
                   scripts/seed-demo.sh over screenshots.sh seed_* plus its own demo_* – data no screenshot shows)
.coderabbit.yaml   CodeRabbit (AI review, security first, short comments; automatic for outside contributors only,
                   maintainers in reviews.auto_review.ignore_usernames); .coderabbit/instructions/ = review rules per area,
                   .coderabbit/pre-merge-checks/ = checks (warning) – Markdown with front matter; forks are reviewed with main's copy
.github/workflows/ ci.yml (fmt, clippy, tests on PostgreSQL 16/18, macOS/Windows builds), docs.yml, desktop.yml, scale.yml (manual/weekly scale check, tests/scale.rs),
                   security-review.yml (Claude security review of same-repo PRs, CLAUDE_API_KEY, rules in .github/security-scan-instructions.txt
                   plus the PR's open CodeQL alerts and the Dependabot alerts of its changed manifests, read in a separate job –
                   the action's job only reads code and comments), dependency-review.yml (vulnerable new dependencies),
                   coderabbit-guard.yml (fails an outside PR whose description says `@coderabbitai ignore`),
                   dependabot-merge.yml (squash-merges Dependabot PRs whose checks are all green, CI result among them;
                   config in .github/dependabot.yml, 5-day cooldown),
                   mutants.yml (cargo-mutants: PR diff report-only, weekly sharded full run; .cargo/mutants.toml),
                   release.yml (binaries, installers, image + Docker install smoke test; the *with local server* installers and the
                   Windows/macOS server builds are paused for the next releases (since 2026-11-22, to make releases faster) – job local-server off;
                   the macOS desktop installer is paused since 0.2.17 – its desktop matrix row commented out);
                   scripts/ci-changes.sh = the one table from changed files to the jobs of ci/desktop/codeql/docs.yml
                   (self-test in every `changes` job) – a test that reads a new file outside its area adds it there
desktop/           TeamCraft Desktop (Tauri 2, own Cargo project – never part of the server build); UI in desktop/ui/js
                   (plain ES modules, no build step): tasks.js + task-rules.js = the task list of the status bar: every slow
                   action on the working folder is a task (a click returns at once); scopes (revisions / whole folder),
                   lanes get + upload (one at a time) and free, holds for dialog flows, duplicates refused
                   (scripts/desktop-task-rules.test.mjs); graph.js = the *Graph* tab (navigable BOM/reference graph, SVG +
                   HTML card layer, checked by scripts/desktop-graph-check.mjs = desktop.yml job graph; graph-rules.js = which neighbours it draws,
                   scripts/desktop-graph-rules.test.mjs), state-bom.js = *Components per model state* under the BOM of the *Structure* tab
                   (read-only, `GET /files/{id}/components`, #654), files-view.js = the *Files* view (rail entry, #513),
                   home-rules.js = the pinned *Home* tab (recently opened, worklist counts; tabs.js renderWelcome, #513),
                   list-thumbs.js = row pictures of the *Files* view and the search (lazy, IntersectionObserver, #420),
                   quick-search.js + quick-search-rules.js = live suggestions under the title bar's search field (#583),
                   person.js + person-rules.js = the page of a person (tab kind `person`, opened from the search, #608),
                   stl-export.js + desktop/src/stlexport.rs = *Export STL…* on it: a task that writes one STL file per part
                   into a folder chosen in the native dialog (scripts/desktop-person-rules.test.mjs),
                   desktop/src/stepexport.rs = *Export STEP…* of the 3D viewer (Inventor parts, made by the server),
                   desktop/src/spacemouse.rs + space-mouse.js = 3D mouse (#380): hidraw reader on Linux, source and settings,
                   connect.js + connect-rules.js = connect and sign-in screen; signed in but no answer of the server: tries again,
                   live-tabs.js = open revision tabs follow the server (stamps of POST /revisions/stamps, timer in shell.js),
                   live-rules.js + desktop/src/live.rs = live updates (#603): the app holds the server's event stream, asks the
                   feed and sends `live`; lock marks, tabs, worklist, bell and the CAD add-ins follow (fallback: the feed every 10 s),
                   move-dialog.js + move-rules.js + desktop/src/follow.rs = *Move to…* (files to another folder, preview, Undo; own copies follow, copies moved elsewhere at the next Get – #593),
                   desktop/src/localmove.rs = files of the own check-out moved by hand in the working folder (state moved_locally; the check-in moves them on the server – Move to… refuses checked-out files),
                   desktop/src/update.rs = the update window: release check, checksum-verified download, in-place swap, signature of
                   SHA256SUMS.txt against desktop/release-key.pub (empty = unsigned, #467),
                   crash.js = crash reports; desktop/src/commands.rs `blocking` = command work that can wait (keychain,
                   working folder, browser/opener, crash store, settings readers) on the blocking pool – only the instant,
                   click-ordered commands of tests::MAIN_THREAD_COMMANDS run on the main thread (guard test);
                   desktop/src/workspace.rs + layout.rs = working folder, park, local changes;
                   desktop/src/deleted.rs + deleted.js = files deleted on the server (#716): listed, *Delete locally*, *Add again*;
                   folder-import.js + folder-import-rules.js = *Import a CAD folder* (what it creates:
                   scripts/desktop-folder-import-rules.test.mjs),
                   new-files.js + desktop/src/newfiles.rs = new items from local files, worklist *New on this computer* (#359);
                   local-changes.js + desktop/src/localchanges.rs = worklist *Local changes* over the whole working folder (#416);
                   drafts.js = text typed into a change or request tab stays until it is sent (scripts/desktop-drafts.test.mjs),
                   checkin-all.js + checkin-all-rules.js = the one dialog of *Check in all* (a line per check-out: picture, name,
                   *Describe change* with a grey suggestion; the ones without changes below; grows up to 16:9, then wraps);
                   archive.js + archive-rules.js + desktop/src/archived.rs = the CAD archive: trash button, worklist sections
                   *Trash requests to decide*, *My trash requests*, *Archived, still on this computer* (Delete locally),
                   the question about old local copies (startArchivedPrompt, archivedPromptStep, #652);
                   drop.js + drop-rules.js = files dropped from the file manager → *New* / *Add files…* (#418, dragDropEnabled);
                   key-rules.js = the menu's shortcuts while the page has the focus (Windows: F5 must not reload the page;
                   scripts/desktop-key-rules.test.mjs compares them with the accelerators in desktop/src/main.rs),
                   desktop/src/localserver.rs = *Try TeamCraft on this computer* (starts the bundled teamcraft-server local);
                   late-rules.js = answers that arrive late: only the newest load of a view or tab shows (scripts/desktop-late-rules.test.mjs),
                   desktop/src/policy.rs = managed deployment policies (registry / macOS profile / /etc/teamcraft, #378);
                   submit-rules.js = a dialog's action that returns its promise is sent once (core.js dialog; scripts/desktop-submit-rules.test.mjs),
                   dialog-rules.js = a dialog with changed fields is not closed by a click beside it, Esc asks first (#689,
                   scripts/desktop-dialog-rules.test.mjs); core.js also puts open dialogs aside while an expired sign-in is
                   renewed (#687),
                   desktop/src/cadlink.rs + cad-addin.js = the link to the CAD add-ins (per-user named pipe / Unix socket,
                   protocol teamcraft.cad, states and untrusted intents; plugins/cad-addins/protocol/vectors.json; the app's own
                   request `open` = an Inventor assembly in a model state and design view, `open_chosen`, #656);
                   cad-open.js + cad-open-rules.js = *Open in CAD* and *Open in…* (what one click opens, the picks per item;
                   scripts/desktop-cad-open-rules.test.mjs);
                   picture-rules.js = preview images kept, a lost one asked for again (scripts/desktop-picture-rules.test.mjs),
                   tauri.local-server.conf.json = the *with local server* installers (externalBin teamcraft-server + postgresql/)
plugins/solidcraft TeamCraft plugin for SolidCraft: WebAssembly component (craft:plugin@0.2.0, wit/plugin.wit = SolidCraft's
                   interface, MIT), own Cargo project; src/logic.rs = status, check, link, unlink over SolidCraft's commands
                   (fake host in tests); build.sh → target/package/teamcraft; workflow solidcraft-plugin.yml
plugins/cad-addins add-ins for CAD programs (C#, .NET 8; Autodesk Inventor 2025+ first): core/ = protocol, states and every
                   decision behind ICadHost/ICadTransport (OpenRules.cs = which `open` the add-in takes; netstandard2.0, xunit tests in core.tests/ with a fake host),
                   windows/ = named-pipe transport + WinForms panel and warning, inventor/ = the thin add-in shell (references
                   the INSTALLED Autodesk.Inventor.Interop.dll, never copied; install.ps1); workflow cad-addins.yml (no Inventor
                   in CI: manual test script in plugins/cad-addins/README.md)
```

## Conventions

* **Mutations** go through `services::*`: check permissions (`Actor::require`,
  `revisions::ensure_editable`), lock rows (`FOR UPDATE`), validate lifecycle
  transitions (`LifecycleState::can_transition_to`) and write `audit::record` in
  the same transaction. Web and API handlers stay thin and call the same functions.
* **SQL:** runtime queries (`sqlx::query_as::<_, T>` + `FromRow`), no `query!`
  macros. sqlx 0.9 takes a `&'static str` as is; SQL put together at run time
  from the crate's own parts uses `sql!("{ITEM_SELECT} WHERE …")` (src/lib.rs,
  `teamcraft::sql!` in tests), SQL in a variable `sqlx::AssertSqlSafe(sql)` –
  both are audit markers: nothing a user typed may reach the text, request
  data goes in with `.bind()`. Schema changes = a new numbered file in
  `migrations/`; never edit an existing migration (the user's dev database has
  applied them). Exceptions only when the user asks: the version then goes
  into `db::EDITED_BEFORE_RELEASE`, which updates the stored checksum.
* **Enums** are TEXT columns with CHECK constraints; Rust enums in `domain.rs`
  provide `as_str()` / `parse()`.
* **Errors:** `AppError` (`error.rs`). User errors are shown to users; internal
  errors are logged and reported.
* **Web UI:** POST → redirect → GET with a flash cookie (`web::finish`). New
  templates must be added to `TEMPLATES` in `src/templates.rs` **and** to the
  `every_template_renders` test. No inline JS or styles (CSP). Templates import
  macros inside blocks: `{% import "macros.html" as m %}`. Cancel buttons act
  immediately (no confirmation for one's own actions).
* **Pure Rust:** no Node.js, no downloaded engines; 3D conversion stays in `mesh.rs`.
* **Config:** a new variable goes into `config.rs` and `docs/src/admin/configuration.md`.
* **Docs to keep in sync:** the list in the hard rule *ALWAYS UPDATE THE
  DOCUMENTATION*. `CONTRIBUTING.md` holds the short rules for outside
  contributors; setup and commands are in the README's *Development*, the
  detail in `docs/src/dev/ci.md`.
* **Merging:** only with a green *CI result* against the current `main`; a red
  `main` is fixed before anything else is merged. The ruleset *Protect* on
  `main` requires *CI result*; only the repository administrator may bypass it
  (docs/src/dev/ci.md, "Merging": squash merges). An agent never uses that
  bypass, even though the user's token allows it.
* **What to work on:** `docs/OPEN_WORK.md`, section *Direction* – proofing (tests,
  fuzzing, CI gates) and structure (module splits, guard tests) before new features;
  without a request from the user, pick the next task from its sections 1 and 2.
* **Project status:** no stable release yet – only `0.x` pre-releases (`Cargo.toml` is at `0.4.0`). Until 1.0
  every release raises the middle number (0.3.0 → 0.4.0), a fix of the latest release the last one (0.3.1); no
  `-rc`/`-beta` suffixes (docs/src/dev/release-checklist.md). Keep the
  work-in-progress / no-warranty notices
  in the README, `docs/src/index.md`, the web footer and the desktop *About*
  dialog until the user asks for a stable release.
