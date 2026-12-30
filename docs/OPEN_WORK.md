# Open work

The to-do list of TeamCraft, in order of priority, then what is done, then details on the open features.
Tick an entry (`[x]`) when it is done and move it to *Done*. Last update: 2026-12-19.

## Direction

TeamCraft has more features than proof that they hold up. The next effort – of contributors and of AI agents alike –
goes into **proofing and structure, not new features**. The first stage of the road map below, *Proofing*, is done
(0.3.0); the current one is *Real data* (section 3), and sections 1 and 2 keep what is left of proofing and
structure:

1. **Proofing** – tests that catch real regressions, above all in the processes that must never leave half a state
   behind (migrations, backup/restore, imports, multi-row mutations), fuzzing of every file parser, CI gates.
2. **Structure** – smaller modules with one job each, guard tests for the architecture rules, less duplication
   between web UI, REST API and MCP.
3. **Fixes and verification** – known bugs, checks with real CAD data and real servers.
4. **Parked features** – only finish what is already in progress (custom attributes #60, scale check #47) and fix
   bugs in existing features. A new feature needs an issue with a reason first.
5. **Feature demand** – the backlog of what users ask of PLM/PDM systems and TeamCraft lacks; candidates for such
   issues, not commitments.

Rules for every change, features included:

- Tests for the failure paths, not only the happy path: refused permission, conflict (409), rollback on error.
- Merge only with every check green – never "fix the tests later" (#65 was merged red, fixed in #67).
- Refactorings keep behaviour: no feature work and no behaviour change in the same PR as a move or split.
- AI agents pick their next task from sections 1 and 2 unless the maintainer asks for something else.

## Road to v1.0.0 (general availability)

**What 1.0 promises.** Teams can run TeamCraft in production and upgrade it without fear: data is never lost or
silently changed, upgrades between 1.x versions are automatic, the REST API, MCP tools, configuration and CLI are
stable (breaking changes only in 2.0), and security issues get fixed releases. 1.0 is a quality milestone, not a
feature milestone – the features in *What works* are enough; what is missing is proof, stability and operations.

**Version numbers.** Until 1.0 every release raises the middle number – 0.3.0, 0.4.0, 0.5.0, … – however long a
stage takes; the last number is only for a fix of the latest release (0.3.1). 1.0.0 is the first release without
the work-in-progress notices, and from then on the numbers follow Semantic Versioning: 2.0 for a breaking change,
1.1 for new features, 1.0.1 for fixes. No `-rc` or `-beta` suffixes. Why: research page
[Version numbers until 1.0 and after](src/research/version-numbers.md).

**Stages** – the road to 1.0 in order. A stage takes as many releases as it needs; the release that completes it
says so in its notes, and nothing moves to the next stage with an open blocker.

1. **Proofing** – *done, completed with 0.3.0.* Migration, backup, import and atomicity tests, fuzzing of every
   parser, `cargo deny`, coverage report, the large modules split, and `main` protected: a merge needs a green
   *CI result*.
2. **Real data** – *current stage.* The CAD-program checks of section 3 with real files (Inventor, Solid Edge,
   SOLIDWORKS, NX, STEP exports); the scale check (#47) with its targets met; e-mail and Mattermost against real
   servers.
3. **Frozen interfaces (beta)** – the assistant with OpenAI-compatible providers shipped (its configuration is part
   of the freeze); the REST API, MCP tools, configuration variables and CLI reviewed and frozen, deprecations marked;
   upgrades tested from 0.2 on; the first outside test teams.
4. **Release candidates** – no known data-loss or security bug, the docs complete. A candidate is a normal 0.x
   release; it becomes 1.0.0 when it has run two weeks without a blocker. A fix starts the two weeks again with the
   next release.
5. **1.0.0 – general availability** – every GA criterion below ticked, the work-in-progress notices removed (README,
   docs, web footer, desktop *About*), the support policy published.

**GA criteria** (all must be ticked before 1.0.0)

*Data safety and upgrades*

- [ ] Schema upgrades from every 0.x release since 0.2 and between all 1.x versions are automatic and tested in CI
  with seeded databases (see *Migrations* in section 1); no edited migrations from the stage *Frozen interfaces* on
  (`db::EDITED_BEFORE_RELEASE` empty and frozen)
- [ ] Backup/restore tested for every release in CI, including restore of an older version's backup; documented
  restore drill; `teamcraft vault check` finds and reports every inconsistency between database and vault
- [ ] All multi-row mutations proven all-or-nothing and safe under concurrency (section 1, *Atomic processes*)
- [x] Upgrade guide in the docs (`docs/src/admin/upgrade.md`): before/after steps, rollback by restore, breaking
  changes per version

*Stable interfaces*

- [ ] REST API `/api/v1` reviewed: consistent names, error shape, pagination and filters on every list; an OpenAPI
  description generated from the routes and checked in CI against the router; deprecation policy (an endpoint lives
  at least one minor version with a `Deprecation` header)
- [ ] MCP tools and prompts: names and argument schemas frozen and versioned, contract tests per tool
- [ ] Configuration: every variable documented and validated at start (unknown `TEAMCRAFT_*` variables warned),
  defaults reviewed; CLI commands and exit codes documented and frozen
- [x] Desktop app ↔ server compatibility: version handshake, the desktop tells the user when the server is too old
  or too new; a supported-versions table – done in #133 (`desktop/src/compat.rs`; table under *Desktop app and
  server versions* in [support policy](src/admin/support-policy.md))

*Assistant*

- [ ] One provider-neutral LLM API layer (`src/llm/`) with the Anthropic Messages backend and an OpenAI-compatible
  Chat Completions backend (OpenAI, Azure OpenAI, Mistral, OpenRouter, Groq, local Ollama/vLLM/LM Studio) – phases 1
  and 2 of [agent-interface](src/research/agent-interface.md): provider, base URL, model and key (`_FILE`) in the
  configuration, `teamcraft assistant check`, the loop tests run for every provider, recorded fixtures per server
- [ ] Per-user daily budget and admin feature switches for the assistant (phase 4), so that an operator can enable
  it with a bought key without surprises. Done: the daily quota per user (#306); left: the feature switches

*Security*

- Open findings of the [threat model](src/dev/threat-model.md) (F1–F26 there):
    - [x] First-start setup behind a reverse proxy on the same computer: `/setup` needs the one-time code of the setup
      link the server logs (`teamcraft local` excepted)
    - [x] F20: client address from `X-Forwarded-For` only from `TEAMCRAFT_TRUSTED_PROXIES` (default loopback), read
      from the right; `install.sh` trusts the Docker networks while the port is published on loopback
      (GHSA-98v7-pm3r-5934)
    - [x] F1: failed password sign-ins throttled per username and client address (`TEAMCRAFT_SIGNIN_MAX_FAILURES`,
      429 with `Retry-After`)
    - [x] F1 (rest): wrong current passwords of the own password change (web form and `POST /api/v1/me/password`)
      count like failed sign-ins (429 with `Retry-After`, audited as `user.password_failed`)
    - [x] F2: scoped PATs (`full` = read+write+approve, `write` = no approving, `read_only`, `mcp_only`;
      existing and desktop tokens stay `full`; a token cannot mint a wider one). Left: a narrower desktop token by
      default,
      per-group scopes, sign-off re-authentication (#152 step 4)
      (also the complement of `TEAMCRAFT_LOCAL_AGENTS=off`, which closes the MCP endpoint for every token but
      not the REST API: a read-only token would narrow what an agent holding a user's own token can do there)
    - [x] F3: sign-in, failed sign-in and sign-out in the audit log (`user.sign_in`, `user.sign_in_failed`,
      `user.sign_out`; no password, token or unknown typed name)
    - [x] F4: web posts without `Origin` and `Referer` are refused; install guide says the proxy must overwrite
      `X-Forwarded-Host`
    - [x] F5: `Strict-Transport-Security` when the public URL is https
    - [x] F6: ID token signatures verified against `jwks_uri` (HS* with the client secret); `http://` issuers and
      provider endpoints refused outside loopback (GHSA-864x-fmpf-4p73)
    - [x] F7: end TeamCraft sessions of users removed at the IdP – OpenID Connect back-channel logout
      (`/auth/oidc/backchannel-logout`, #173 step 9). Left: shorter SSO sessions for providers without back-channel
      logout (`TEAMCRAFT_OIDC_SESSION_HOURS`, unpublished `ga/oidc-hardening` work)
    - [x] #659 follow-ups: a logout token is accepted once (`jti`, migration 0082); triage and decision of a change
      request need the view on every affected item. Parsers moved to the `parse-file` child (F27),
      webhook secrets encrypted with `TEAMCRAFT_WEBHOOK_SECRET_KEY` (opt-in), `Range` answers check the blob,
      *Open in CAD* refuses programs. Left in #659: the discovery endpoints of the identity provider are not checked
      for origin or internal addresses (needs a decision on the default, self-hosted providers are internal)
    - [ ] Need-to-know groups (#438): Phase 0 done (leak fixes, notices, `no-store`, log route templates). Left: Phases 1
      to 4 and the open questions of the issue's section 8
    - [x] F8: a download hashes the blob while it streams and ends short on a mismatch (`vault::VerifiedBlob`, audit
      record `vault.checksum_mismatch`, `tests/download_integrity.rs`). `Range` answers check the blob once per size and
      modification time (`Vault::verify_once`, #659)
    - [x] F9: disk quota per user and in total for uploads (`services::quotas`, `teamcraft user quota` /
      `teamcraft vault quota`, `tests/quotas.rs`)
    - [x] F10: downloads are served with a Content-Type of the format or a passive document type, else `application/octet-stream` (`cadformat::served_content_type`; pinned in
      `tests/web_security.rs`)
    - [x] F11: a memory limit for the preview and text children on Windows (job object, GHSA-7q9q-g6rr-pc58). Left:
      a smaller cap for 3MF entries
    - [x] F12: start the parser children with a cleared environment (no database URL, no keys)
    - [x] F13: spreadsheets of BOM and result imports read in the isolated `text-extract` child after a 256 MiB
      unpacked-size check (GHSA-54vc-vgp2-8whr)
    - [x] Malware scan: files too large for clamd are refused unless `TEAMCRAFT_CLAMD_OVERSIZE=store`
      (GHSA-qw27-m6gj-m6wm). Left: mark files stored unscanned in the UI, API and webhooks
    - [x] F14: fuzz targets for `simmesh` and `pdftext` with seeds, `pdftext` under the no-panic lints (`resultscan` and `cadformat` have theirs since #156; the
      no-panic lints and the 3DS and Kelvin fixes are in `main` since #106/#108)
    - [ ] F15: prompt injection: confirmation of assistant drafts per write, or taint for MCP sessions as well
    - [x] F16: per-user daily quota for the assistant (`TEAMCRAFT_ASSISTANT_DAILY_RUNS` / `_TOKENS`, #306);
      left: a request rate limit for MCP (no model cost, load only)
    - [x] F17: `teamcraft mcp`: no redirects, `http://` to another machine refused unless `--allow-http` (then a warning) (`tests/mcp_bridge.rs`)
    - [x] F18: desktop token in the OS keychain (Windows Credential Manager, macOS Keychain, Secret Service); warn on
      `http://` server URLs – file fallback with a warning where there is no keychain
    - [ ] F19: backups written with mode 0600/0700, a signed manifest (optional encryption done:
      `teamcraft backup --encrypt`, `src/backupcrypt.rs`)
    - [x] F21: parser children in a sandbox on Linux (Landlock, seccomp: `src/sandbox.rs`, `tests/parser_sandbox.rs`).
      Left: a sandbox on Windows (restricted token or AppContainer) and macOS; the parsers that run inside the
      server process
    - [x] F22: redirect targets with control characters refused (`util::safe_redirect_target`)
    - [x] F23: the SSO `state` belongs to the browser that started the login (cookie `tc_oidc`)
    - [x] F24: formulas defused in the CSV of the mass properties
    - [x] F25: the desktop app does not open programs and scripts; agent commands confirmed in a native dialog
    - [x] F26: third-party GitHub Actions pinned to commit hashes
- [ ] External review or pentest of authentication, read permissions and file parsing; fuzzing of all parsers
  running continuously (section 1)
- [ ] `cargo deny`/`cargo audit` green in CI, SBOM (CycloneDX) attached to each release, release artifacts with
  build provenance (GitHub attestations); private vulnerability reporting enabled (`SECURITY.md`)
- [ ] Session, token and password policies reviewed (expiry, rotation, rate limiting of sign-in and API)

*Operations*

- [~] Metrics endpoint (Prometheus) for requests, latency, outbox backlogs (notifications, webhooks), preview
  queue, database pool; structured JSON logs; documented alerts
- [ ] Performance targets met and checked by the scale harness (#47): e.g. 1 M files, 100 k items, BOMs of 10 k
  lines, 50 concurrent users – page and API p95 times written down and guarded in a scheduled CI job
- [ ] Production install paths tested end to end per release: Docker Compose (`deploy/`), Linux packages (systemd
  unit), behind a reverse proxy with TLS; documented sizing and PostgreSQL versions (16–18)
- [x] Data retention and cleanup: old previews, staged uploads, expired sessions, audit log retention setting
- [x] Preview safety: size caps per kind and a memory limit for the preview process (`TEAMCRAFT_PREVIEW_MAX_*`); big
  result files are stored, never parsed

*Clients and packaging*

- [ ] Flatpak on Flathub with offline cargo sources; AUR packages published. Done: the desktop app's update notice
  (hourly GitHub release check, opt-out; an update window with a checksum-verified download, #377 – no silent
  auto-update). Binaries and installers stay **unsigned**
  (no code signing or notarisation): the checksums
  in `SHA256SUMS.txt` and the build provenance are the verification, and the docs explain the first start past
  SmartScreen and Gatekeeper
- [x] Usage statistics (#383): desktop → own server always (anonymous daily report, fixed fields, *Show what is
  sent*), *Admin → Usage statistics*, sharing an aggregate with the developers off by default
  (`TEAMCRAFT_USAGE_STATISTICS[_URL]`, `DO_NOT_TRACK`, `TEAMCRAFT_NO_TELEMETRY`); the desktop counts every
  listed action (guard test in `desktop/src/usage.rs`); a user switch *Send an anonymous usage report*, fixed by
  the desktop policy `UsageStatistics` (0 off, 1 on, #473), *Reset id*, `DO_NOT_TRACK` / `TEAMCRAFT_NO_TELEMETRY` also in
  the desktop app. Left: a collection service run by the project (where,
  who operates it, retention) and its published results (#472)
- [ ] Desktop: report a problem from any error (#381). Done: *Report…* on every toast and dialog error, *Help → Report a
  Problem…*, redacted prefilled report (`desktop/src/report.rs`), *Open issue form* / *Copy* / *Save*, own tracker
  setting, *Copy details* on web error pages, the server version in the report, the tracker as a desktop policy
  (`ReportUrl`), a request id on every answer and web error page (`x-request-id`, in the log line), the key inputs
  of the main actions (check-out/in, park, get, open, 3D preview, STEP/STL export, new item, add files, BOM and
  folder import, request attachments). The affected file of an own check-out can go with the
  report (*Save report…* copies it beside it, #470). Left: a screenshot of the window (#470) – the maintainers decide
  what it may show; the webview offers no window capture without a new dependency. Done since (#471): key inputs
  of change orders, requests and settings; *Report…* on the errors shown in place (lists and tabs that failed to load,
  the new-item file check, the BOM preview, the 3D viewer's overlay, *Check in all* problems)
- [ ] Desktop: one-click update (#377). Done: update window (release notes, *Skip this version*, *Remind me later*),
  *Help → Check for Updates…*, download of this installation's file verified against `SHA256SUMS.txt`, Windows
  installers started, `.dmg` opened, a portable zip or AppImage swapped in place with *Restart now* (#466). Left:
  signing is built and inactive (#467) – the maintainers decide signing method and key custody, create the key, set the
  secret `RELEASE_SIGNING_KEY` and add the public key to `desktop/release-key.pub` (release checklist, *Release signing
  key*). Done since: the update window and the connect
  notice name the desktop version the connected server needs (#468); the manual test script per install type for each
  RC (docs/src/dev/release-checklist.md, *Desktop update test*, #469)
- [x] Desktop: managed deployment policies (#378) – Windows registry with ADMX/ADML templates, macOS configuration
  profile, `/etc/teamcraft/policies.json`; fixed server, updates, crash prompts, working folder, organisation name,
  `UsageStatistics` (read for #383), `ReportUrl` (the problem-report tracker, #381), `ShowDonateTag` (the Ko-fi tag,
  #403), English and German ADML; the manual test per OS and of the silent per-machine MSI is written down
  (*Desktop policy and silent install test* in docs/src/dev/release-checklist.md, #474). Left: run it once (Group
  Policy, Intune, an MDM profile, the silent install); policies in the Flatpak, whose sandbox hides the computer's
  `/etc` (needs the permission `host-etc:ro` or stays unsupported)
- [x] Desktop: optional *Support us on Ko-fi* tag (#403) – once per start in the status bar, fixed link
  `https://ko-fi.com/warr_ev`, *Settings → Support TeamCraft*, policy `ShowDonateTag`, English and German texts. Left:
  a manual check on each OS that the click opens the system browser; the web UI has no such link (open question of the
  issue)
- [ ] Desktop app run and tested on Windows x64/ARM64, macOS and Linux for each RC (a short manual test script in
  `docs/src/dev/release-checklist.md`)
- [x] (**paused for the next releases since 2026-11-22**, to make releases faster: the installers below and the
  Windows/macOS server builds are switched off in `release.yml`; bring back before 1.0 or when testers ask)
  One download to try TeamCraft on a laptop: desktop installers *with local server* (Windows x64, macOS Apple
  silicon, Linux x86_64 AppImage) with the server and PostgreSQL, *Try TeamCraft on this computer*, and
  `teamcraft local` for an installed PostgreSQL ([research](src/research/local-test-server.md),
  [guide](src/guide/local-server.md)). Left: the manual check in section 3; Windows ARM64 and Linux ARM64 variants if
  testers ask
- [x] Accessibility: keyboard use and screen-reader labels on the main web flows checked (WCAG 2.2 AA for contrast
  is already tested) – `every_rendered_page_is_accessible` checks labels, accessible names, `alt`, `tabindex`,
  `lang`, heading levels and `<th scope>` on every rendered page; sign-in, new item, check-in, BOM and new change
  request done with the keyboard in Chromium; toggled panels now close with Escape ([docs](src/dev/accessibility.md))
- [x] Accessibility: a skip link to the main content (eight stops come before it on every page) – checked by
  `every_rendered_page_is_accessible`
- [ ] Accessibility: the HTML built by JavaScript (assistant sidebar, BOM tree controls, 3D viewer, upload progress)
  and the desktop app's UI under the same checks as the templates
- [x] Accessibility: a text (visually hidden) for the empty action column headers (`<th scope="col"></th>`) – 17
  found and fixed; every `<th>` needs a name now
- [ ] Accessibility: the main flows once with a screen reader (NVDA or VoiceOver)

*Documentation and project*

- [x] `CHANGELOG.md` (Keep a Changelog) from 0.2 on, written per PR; release notes from it
- [ ] User guide, admin guide and API/MCP reference complete and checked against the 1.0 behaviour; screenshots
  current
- [x] Support and versioning policy: SemVer from 1.0, which versions get security fixes (e.g. the latest minor and
  the previous one for 6 months), how to report bugs
- [x] Release checklist (`docs/src/dev/release-checklist.md`): green main, RC soak time, version bump in both
  `Cargo.toml` files, tag, verify assets and checksums, image tags, announcement
- [ ] Governance basics: maintainers, review rule (one approving review, green checks), code of conduct

**Not required for 1.0** – CAD add-ins, more 3D readers, the Jira connector, code-signed binaries, the assistant
features after the budget (threads, streaming, quick actions), the shared UI folder beyond what is already merged, i18n
of the UI (English only in 1.0; the
structure should not prevent translations later). They may land in 1.x minor releases.

## To-do

### 0. Priority 1: *Check out and open* with the project's CAD program

Requested by the user as the current top priority (before sections 1 and 2).

- [x] Server: default CAD program per project group (`projects.default_cad`, `default_cad_version`, migration 0074),
  set by managers and admins on the group page and with `PUT /api/v1/projects/{code}/default-cad`, audited
  (`project.default_cad`), in the group's JSON; `GET /api/v1/formats` names each format's `family`
  (`tests/project_default_cad.rs`).
- [x] Desktop: find the installed CAD programs and versions (Windows install folders and registry, macOS
  `/Applications`, FreeCAD on Linux) and choose: the group's program and version, else its newest installed version;
  without a default (or for files of another program) the newest installed program that fits the file type; else the
  operating system's program.
- [x] Desktop: *Check out and open* button on the revision toolbar with the chosen program shown next to it; *Open in
  …* for one's own check-out; the Files tab opens through the same choice.
- [x] Desktop: *Import CAD folder* detects the program of the folder (and the Inventor version from the files'
  properties, `2021 (Build …)` in the NIST samples) and offers to set it as the group's default.
- [x] Docs of the desktop part (`desktop/README.md`, `docs/src/guide/desktop.md`, threat model: starting local
  programs), research page entry for the Inventor version finding (`docs/src/research/cad-folder-import.md`).
- [x] Desktop: a running Inventor with the working folder's project (`.ipj`) opens the file as a new window instead
  of a second instance (#350, COM through Windows PowerShell); no opening after a cancelled or failed Get (#348); the
  worklist navigator follows actions in the tabs (#347).
- [x] Desktop: a running Inventor of any installed version opens the file when the group names no version; the app
  raises Inventor's window itself (`AllowSetForegroundWindow`, `MainFrameHWND`); a starting Inventor is waited for;
  the note says why a running one could not be asked (constrained PowerShell, elevation, starting, busy, a script that
  did not run) – research page *Opening a file in the running CAD program* (#483)
- [x] Desktop: *Check out and open* with **no Inventor running** starts Inventor with the working folder's project
  file instead of the last active one – `Bin\ipj.exe "<project>"` (the `.ipj` association; without it `Inventor.exe`
  alone), then `INVENTOR_START_SCRIPT` waits for that visible Inventor (up to `START_WAIT_SECS`), activates the
  project through `DesignProjectManager` when another one is active and nothing is open, and opens the file; a
  failure reaches the UI as `cad-open-failed` (`Reuse::StartWithProject`, `start_with_project` in
  `desktop/src/cadlaunch.rs`). Tests: `no_inventor_running_starts_one_with_the_working_folders_project`,
  `inventor_starts_through_ipj_exe_when_it_is_there`, `the_start_script_waits_activates_and_says_only_what_is_read`.
  **Left:** the start, the project switch through the API and the raised window are untested with a real Inventor;
  an Inventor already running with another project is still not switched (a new instance, as before)
- [ ] Left: try the reuse of a running Inventor (#350) with real Inventor installations – `InstallPath`, `Ready`,
  `ActiveDesignProject`, `MainFrameHWND`, `Documents.VisibleDocuments`, `Documents.Open` and the raised window are
  untested here, and so are the session/window check of an Inventor missing from the ROT, the elevation reasons and
  the `failed` report after `opening` – the manual test in the release checklist (#483, #508). Open decisions from the
  research page: no second instance behind a busy or starting Inventor (R4), switching the project of an Inventor
  without open documents (R5), the shell association as a fallback (R7), direct COM from Rust (R8)
- [x] Desktop: a running SOLIDWORKS opens the file instead of a second instance (#557): `cadlaunch::RUNNERS`, the
  SOLIDWORKS script over its API (`StartupProcessCompleted`, `GetExecutablePath`, the process window,
  `GetOpenDocumentByName`, `GetOpenDocSpec` + `OpenDoc7`, `ActivateDoc3`) – research page *Opening a file in the
  running CAD program*, section 8
- [x] Tried with SOLIDWORKS 2023 on Windows 11 (2026-12-19): `GetExecutablePath` names the folder; with registry keys
  left by uninstalled versions PowerShell's COM binding read every member as empty, so the script now calls
  SOLIDWORKS late-bound (`InvokeMember`) and takes the window from the process – opening a part in the running
  SOLIDWORKS and bringing an open part to the front work
- [ ] Left: try the reuse of a running SOLIDWORKS (#557) further – `ActivateDoc3` on a part loaded only as an
  assembly component, and SOLIDWORKS 2014 and older without `StartupProcessCompleted` – the manual test in the
  release checklist
- [ ] Left: try it on Windows with real installations (Inventor 2025/2026 side by side, SOLIDWORKS – the registry
  keys, Solid Edge, NX, Creo, CATIA) and on macOS; the install folders and the SOLIDWORKS registry keys are the
  installers' usual defaults, untested here. Versions of other programs than Inventor are not read from the files
  (SOLIDWORKS keeps them in compressed sections).

### 1. Proofing

**Tests** (priority: more unit tests)

The feature list is covered broadly since #65 (and #67); the weak spots are the processes that must never leave
half a state behind. Prefer tests that fail on a real regression over tests that restate the code.

- [x] **Import** – BOM import (`services::imports`, `bomtable.rs`, `stepbom.rs`): dry-run plan = import over generated
  tables, rollback, idempotent re-import, cycles, quantity/unit/position edge cases, malformed STEP
  (`tests/import_proofing.rs`, `tests/import_atomicity.rs`); desktop folder import per item and resumed after an
  interruption (`tests/folder_import.rs`, the requests of `desktop/ui/app.js` against the server): an item whose
  files did not arrive is completed by the next run instead of being skipped for good (fixed), none is created
  twice. Open: an item whose *creation* answer was lost (network gone between the server's commit and the app's
  log) is created again on the next run – fixed in code with an idempotency key for `POST /items`
  (`tests/item_idempotency.rs`) – the database tests pass in CI on PostgreSQL 16 and 18
- [ ] BOM import time grows faster than the number of lines: 1 000 lines 3.9 s, 10 000 lines 101 s on a developer
  machine (2026-11-12, debug build, `ten_thousand_lines_import_in_one_transaction`), about n^1.4. Find the step that
  grows (plan lookups, per-row statements, counters) and make it linear; then lower `MAX_TEN_FOLD_GROWTH` in
  `tests/import_scale_and_concurrency.rs` from 60 towards 20
- [x] **Atomic processes** – the folder import per item is covered too (see *Import*); the rest is done, see *Done*
- [x] Coverage map: keep the feature → tests table of #65 in `CONTRIBUTING.md` (or `docs/src/dev/`) up to date, and
  make CI fail when the integration tests are skipped (`TEAMCRAFT_REQUIRE_DB_TESTS=1`, already set) – #65 was merged
  with two failing integration tests; merge only with green checks. The table is *Feature to test map* in
  [docs/src/dev/coverage.md](src/dev/coverage.md#feature-to-test-map); `CONTRIBUTING.md` asks a pull request that adds a
  feature or a test file to update it

**Parsers and CI gates**

- [x] Fuzz targets (`cargo fuzz`, own `fuzz/` crate outside the server build) for every reader of untrusted files:
  `mesh` (STL, OBJ, PLY, OFF, 3MF, AMF, glTF, 3DS, point clouds), `simmesh` (VTK, VTU/VTP, FRD), `stepbom`, `swpart`,
  `nxpart`, `thumbnail`, `cadrefs`, `bomtable`, `textindex` – entry points in `src/fuzz_harness.rs`, the stable corpus
  test `tests/parser_corpus.rs` and the weekly *Fuzzing* workflow (`fuzz.yml`), merged with #94; crashes become
  regression unit tests with the minimised input ([docs](src/dev/fuzzing.md)) – open: watch the first scheduled runs
- [x] No `unwrap`/`expect`/indexing panics on file input outside tests: every reader of untrusted files – `swpart`,
  `mesh` (with `mesh::step`, `p21`, `tessellated`), `simmesh`, `stepbom`, `nxpart`, `thumbnail`, `cadrefs`,
  `bomtable`, `textindex`, `resultscan` – and `config` deny `clippy::unwrap_used`, `expect_used`, `indexing_slicing`,
  `panic` and `unreachable` (`#![deny]` in each module; `clippy.toml` allows them in tests); reads go through bounded
  helpers (`mesh::bytes_at`, `u32_le`, `range`, …) or `get`/slice patterns, also for `&str` cuts the lint does not
  see; one reviewed `#[allow]` (`mesh::compose`, fixed arrays). **Two bugs found and fixed**: a 3DS vertex or face
  list chunk of the minimum length at the end of the file read its count past the last byte (now skipped, test
  `three_ds_list_chunks_without_their_count`); the reference scan cut a name inside a character when the extension
  held a letter whose lower case is ASCII (the Kelvin sign `K` → `k`, test
  `a_non_ascii_letter_in_the_extension_does_not_panic`)
- [x] Property tests (`proptest`) for the pure rules in `domain.rs` (`domain::property_tests`): revision letters,
  lifecycle transitions, numbering scheme parsing, formatting and reading back – open: skin contrast
- [x] Coverage measured per PR (`cargo llvm-cov`, PostgreSQL 18 leg of the CI job *tests*, before 2026-11-07 its own job
  *coverage*: summary and HTML artifact, see [coverage map](src/dev/coverage.md)) with a floor that may not drop: the
  job fails below `.github/coverage-floor` (91.1 % of lines; `main` was at 91.48–91.65 % over four runs); the coverage
  map is refreshed from the CI numbers of `b4cf014`
- [ ] Mutation testing
  (`cargo mutants`, [research](src/research/mutation-testing.md), [how to](src/dev/mutation-testing.md)):
  `.cargo/mutants.toml` examines the pure modules with `cargo test --lib` (no PostgreSQL); workflow `mutants.yml`
  runs `--in-diff` on pull requests (report-only) and a weekly sharded full run (32 shards since 2026-12-09 – with 16
  every shard hit the 4-hour job limit, so no full report exists yet). Done: `httprange` (0 missed) and
  `util` (3 missed → 0, `byte_sizes_stop_at_tib`), plus the field mutants of `resultscan::TemplateInput::validated`
  (7 missed → 0, `template_input_is_stored_normalised`). Next, in this order: `pagecontext` (58 mutants, 5 tests),
  `src/domain/**` (~500, the rules – lifecycle, roles, revisions, validation; the unit tests sit in `domain/mod.rs`,
  several submodules have none of their own), `cadformat` (287), `htmltext` (263), `resultscan` (193), `cadrefs`
  (189), `bomtable` (166), `stepbom` (155) – read the first weekly report, fix or document every missed mutant per
  module. Then: make the PR job blocking once the examined modules are clean; add `llm/anthropic.rs`,
  `llm/openai.rs`, `mesh/*` readers and `simmesh`; decide whether services with database tests are worth a second,
  PostgreSQL-backed run (`--test-package`/integration tests – hours per run); speed up the slowest lib tests (18 s of
  each mutant's ~30 s is the lib test run)
- [x] `cargo deny` in CI (`deny.toml`, job *dependencies*): permissive licences only, security advisories, unknown
  registries and git sources; duplicate versions only warn. Three transitive "unmaintained" notices are ignored with
  reasons in `deny.toml` (cgmath, proc-macro-error, ttf-parser) – open: replace them when the parent crates move
- [ ] Move from `chrono` to `jiff` or `time`: chrono is unmaintained (RUSTSEC-2026-0543, ignored in `deny.toml`
  since 2026-11-18). TeamCraft uses it directly (timestamps in 40+ modules, `sqlx` feature `chrono`, `zip` feature
  `chrono`); sqlx and pdf_oxide pull it in too, so the ignore stays until they move as well
- [x] Branch protection on `main` (2026-12-19): the ruleset *Protect* on the default branch requires the check
  *CI result* (the summary of every CI job: green when each passed or was skipped on purpose), forbids deleting
  `main` and force-pushing to it. The repository administrator may bypass it for an urgent merge (the release
  pull request #641 was merged that way while its tests still ran); everyone else, Dependabot included, needs a
  green *CI result*. #65 and #137 were merged with red database tests before it existed
- [x] CI review (2026-11-07, every job checked against its run history, each cut challenged twice): runner minutes
  are free for this public repository, the scarce resource is concurrency (20 jobs, 5 macOS; PR jobs waited up to
  29 min). Done: `timeout-minutes` on every CI job (two runs held a runner for the 6 h default); coverage runs in the
  PostgreSQL 18 test leg instead of its own job (PostgreSQL 16 stays the plain leg with the CLI smoke test); the
  macOS server build runs on `main` only (no macOS server is shipped), Windows on every PR but without linking the
  63 integration-test binaries (`cargo check --all-targets`); PR runs read the Rust caches of `main` but no longer
  write their own (the cache was at 10.95 GB of 10 GB); `cargo deny` also checks `desktop/Cargo.lock` (report-only
  for now) and runs weekly; desktop PRs run one leg per release architecture (Ubuntu 24.04 x64 and ARM64, macOS,
  Windows x64 and ARM64 – the last report-only while the runner is a preview), `main`, a weekly run and manual runs
  add Ubuntu 26.04, and `cargo fmt` runs once
  instead of six times; screenshot-only commits no longer start desktop builds; superseded PR runs of the docs and
  CodeQL are cancelled, CodeQL skips docs-only PRs
- [x] `cargo deny` for `desktop/Cargo.lock`: the first run found three "unmaintained" notices (zvariant,
  zbus_names, zvariant_derive – merged into zbus 6, pulled in by keyring and Tauri through zbus 4/5), ignored with a
  reason in `deny.toml`; the job blocks like the server one
- [ ] Desktop: the vulnerabilities RUSTSEC-2026-0724, -0740 and -0741 (a message on the session bus cuts the app off
  from D-Bus or makes it panic) are fixed in zbus 5 (5.19.2, 2026-12-30) and ignored for zbus 4 / zvariant 4 in
  `deny.toml`, accepted in the threat model (*Desktop app ↔ server*) – these get no fixed release. Drop the ignores
  when `keyring` (3.6 needs zbus 4) is replaced by a version without it, and the three zbus "unmaintained" ones when
  Tauri moves to zbus 6 as well
- [ ] Flaky desktop test on macOS: `resume::tests::a_wrong_part_is_started_over_and_a_complete_one_only_renamed`
  (`desktop/src/resume.rs`, the assertion on the recorded `Range` headers) fails in about 2 of 15 runs – record the
  header before the test server answers, or compare the set of ranges instead of their order
- [x] Desktop app workflow: the macOS leg runs only weekly and on *Run workflow* (2026-12-27), like the macOS server
  build (#358). Every red run from 2026-12-24 to 2026-12-27 – pull requests, four commits on `main`, the Dependabot
  pull requests #738 and #742 – was `desktop (macos-latest)` cancelled after about 15 minutes in the queue ("The job
  was not acquired by Runner of type hosted even after multiple attempts"); none of its steps had run
- [ ] Desktop: check the macOS code on pull requests again without a macOS runner – e.g. `cargo clippy --target
  aarch64-apple-darwin` on Linux (not tried: build scripts that compile C may need the Apple SDK) – or bring the
  macOS leg back to pull requests when GitHub's macOS arm64 runners are reliable again; until then a macOS-only
  break of `desktop/src` shows in the weekly run
- [x] Release builds on `main` (#275): every push to `main` built all 14 release jobs (~110–170 runner-min) and
  a newer push cancelled the running build, so about half of the commits on `main` showed a red ✗ without a real
  failure. Now nightly (skipped when only documentation changed since the last good build), on `v*` tags and by
  hand; `:edge` follows `main` within a day. A pull request that changes `packaging/**` or
  `desktop/tauri.conf.json` builds everything before it is merged. CI, CodeQL and the desktop workflow no longer
  cancel or replace runs on `main` either
- [x] CI runs only the jobs a change needs (2026-11-19): one table, `scripts/ci-changes.sh` (with a self-test that
  every `changes` job runs first), maps the changed files to the jobs of CI, Desktop app, CodeQL and Docs; pushes to
  `main` and merge-queue entries compare with their base as pull requests do. A desktop UI change no longer runs the
  server suite (two PostgreSQL legs, Windows build, clippy – ~35 runner-min) or the six-platform desktop build; a
  Rust-free change skips the 12-minute CodeQL Rust analysis; `cargo deny` checks only the lock file that changed; a
  docs change runs the new *docs and config guards* job (the configuration and documentation tests, no database –
  before, docs-only pull requests ran no test at all although two tests read the book). CI and Desktop now run
  everything weekly as the safety net. Also removed: a stray `cargo clippy|` line in `desktop.yml` that piped a
  second clippy pass into an extra `cargo fmt --check` on every platform. Left: watch whether a pull request that
  skips a CodeQL language shows a "configuration not found" notice in *Code scanning results*; the release builds
  keep building server and desktop together (each nightly artifact is kept 14 days, so a part built less often
  would expire)
- [ ] Make a failing scheduled run of `scale.yml` open an issue instead of only an e-mail. The workflow itself runs:
  by hand on 2026-12-09 and on schedule on 2026-12-07 and 2026-12-14, all green
- [x] `fuzz.yml` had never built a single target: the prebuilt `cargo-fuzz` from `taiki-e/install-action` is a musl
  binary, so `cargo fuzz` defaulted `--target` to `x86_64-unknown-linux-musl` (not installed; its static libc the
  sanitizer refuses), and every target failed before fuzzing. The first scheduled run (2026-11-08) failed for this,
  not for a crash. Fixed by building for the GNU host triple (`fix/fuzz-build-target`); the targets themselves compile
  (`cargo +nightly check` on `fuzz/`). Still to do: make a failing scheduled run open an issue, not only an e-mail
- [x] Triage the open CodeQL alerts (2026-11-07, 32 alerts, each checked twice; `fix/codeql-triage`). One real
  finding, the rest false positives, all answered in code or configuration, none by a model row:
    - `rust/uncontrolled-allocation-size` #38 (`POST /api/v1/change-requests`) **real, low risk**: the handler
      resolved every listed item before the 100-item limit was checked, and that limit counted distinct rows, so a
      2 MB body of one repeated item ran ~150 000 lookups and inserts in one transaction and succeeded. Fixed:
      `requests::check_item_count` in the handler before any lookup and again in `requests::create`; test
      `too_many_items_are_rejected_before_any_is_resolved`; threat model row. #39 (`simulations::import_results`)
      was already bounded by `MAX_RESULTS` one line earlier – the pre-sized `Vec` is gone so the bound is plain.
    - `rust/hard-coded-cryptographic-value` #1–#5 (`src/auth.rs`): the timing-equaliser `DUMMY_HASH` and the round
      trip test now hash random values instead of literals; #49/#50 (`src/domain/mod.rs`): the password policy unit
      test is generated at the `MIN_PASSWORD_LEN` boundary; #8–#14 (`src/oidc.rs`, nonce literals in unit tests)
      and #15/#53/#54 (`tests/`): test fixtures – the OIDC unit tests moved to `src/oidc/tests.rs` and
      `.github/codeql/codeql-config.yml` leaves `tests/**` and `src/**/tests.rs` out of the analysis (Rust runs with
      build-mode none, where analysis `paths-ignore` applies).
    - `rust/cleartext-storage-database` #16 (`src/delivery.rs`) and #17 (`tests/`): the source was only the name of
      the SQL builder `notifications::confidential_now` (sensitive-name heuristic; it returns constant SQL text) –
      renamed `restricted_now_sql`; #52 (`tests/common`): test-only, excluded.
    - `rust/cleartext-logging` #21–#23 (`teamcraft user create|set-password|list`): the operator's own stdout shows
      account names, never a password. The report is now written with `writeln!` (a closed pipe such as
      `user list | head` is an error, not a panic); #18–#20, #41, #51: assertion messages in `tests/`, excluded.
- [x] After the first CodeQL run of `fix/codeql-triage` on `main`, check that all 32 alerts closed – no CodeQL alert
  is open on 2026-12-19
- [x] CodeQL `rust/unsafe-deserialization` #70–#75 (2026-12-19, branch `security`): the six places that parse
  request bytes themselves (release a check-out, check-in all, file status, upload finish, mark read, create change
  from a request, MCP) go through `api::bounded_json_body` (1 MiB, 413) – a barrier in
  `.github/codeql/extensions/teamcraft-models/models/json-body.model.yml`; one real finding: *Check in all* looked
  up every listed id on its own (~50 000 queries for a 2 MB body), now one query. The barrier row matched: CodeQL
  closed the six alerts as fixed on 2026-12-19. #76 (the fixed salt of the backup key test vector in
  `src/backupcrypt.rs`) was dismissed as a false positive
- [x] Dependabot for Cargo (server, desktop app, SolidCraft plugin) and GitHub Actions (`.github/dependabot.yml`,
  5-day cooldown), its pull requests squash-merged once all checks are green
  (`.github/workflows/dependabot-merge.yml`) – docs/src/dev/ci.md, "Dependency updates". Left: a `Cargo.lock` for
  `fuzz/` (and `fuzz/` in Dependabot); check that the first GitHub Actions update merges (workflow token and workflow
  files)
- [x] Automated security review of pull requests: CodeRabbit (`.coderabbit.yaml`, `.coderabbit/instructions/`,
  `.coderabbit/pre-merge-checks/`) and the Claude security review (`.github/workflows/security-review.yml`, branches of
  this repository only, with the PR's open CodeQL alerts and the Dependabot alerts of its changed manifests, read in a
  separate job), the *Dependency review* check (`.github/workflows/dependency-review.yml`), the *CodeRabbit guard*
  check against `@coderabbitai ignore` in outside pull requests (`.github/workflows/coderabbit-guard.yml`) –
  docs/src/dev/ci.md, "Automated security review". CodeRabbit app and `CLAUDE_API_KEY`: set up. Left: keep
  `ignore_usernames` in `.coderabbit.yaml` in step with the collaborators; *Require approval for all external
  contributors*; secret scanning with push protection (Dependabot alerts: on); the pre-merge checks from *warning* to
  *error* once they stay quiet

### 2. Structure

- [x] Split the largest modules by area, without behaviour changes, one PR each: `src/mcp/tools.rs` (~3000 lines →
  one file per area like `services/`) – mcp done (`src/mcp/tools/*.rs`; tool table, results and dispatch stay in
  `tools.rs`; `tests/mcp_contract.rs` snapshots tool list, schemas and prompts), `src/domain.rs` (~2600 → `domain/{roles,lifecycle,revision,numbering,
  skins,validation}.rs`) – domain done (`src/domain/*.rs`, re-exported), `src/api/mod.rs` (~2000 → route table +
  handlers per area, like `src/web/`) – api done (`src/api/*_api.rs`, route table stays in `mod.rs`),
  `src/services/requests.rs` (~1900) – requests done (`src/services/requests/*.rs`, re-exported;
  `tests/change_request_paths.rs` pins the REST paths), `desktop/ui/app.js` (~5000 → ES modules per view, no bundler) –
  desktop done (`desktop/ui/js/*.js`, `js/main.js` starts the app; `scripts/check-desktop-modules.mjs` in the CI job
  `ui` checks that every import resolves and every name of another module is imported)
- [ ] **Shared UI without drift** (web UI and desktop app, `docs/src/research/shared-ui.md`,
  `docs/src/dev/shared-ui.md`):
    - [x] guards: the test vectors in `shared/test-vectors/` are run against the Rust (`src/ui_vectors.rs`) and the JS
      side (`scripts/shared-vectors.test.mjs`); `check-desktop-modules.mjs` rejects a re-declared shared export; the CSS
      ownership test, the `STYLED_TWICE` ratchet and the no-literal-colour test cover the stylesheets
    - [x] labels, number, size and age formats, state glyphs and markdown-lite shared (`shared/js/format.js`,
      `states.js`, `markdown.js`, `dom.js`); the desktop's own copies and its second markdown parser are removed
    - [ ] `shared/css/components.css`, one family per PR, each shrinking `STYLED_TWICE`: badge/state glyph/lock/priority
      (the desktop takes the shared badge builder and drops its SVG state icons), tables and tree rows,
      card/stat/empty/notice, menu pop-up, lifecycle track (`done`/`current`/`future` on the desktop), thread/impact
      group, viewer bar and legend
    - [ ] the viewer as an ES module (`export function mount`), and the web's `<time>` rewrite via `format.js`
    - [ ] widgets `menu.js`, `tabs.js`, `tree.js` and the icon sprite `shared/icons/sprite.svg`
    - [ ] the component gallery: a hidden, admin-only `/dev/ui` page plus a debug-build desktop gallery
- [ ] One request/response contract for web, REST and MCP where they do the same thing (e.g. BOM, where-used,
  change requests): shared view structs in `services::*` instead of three hand-built JSON/HTML shapes
- [ ] Typed ids (`ItemId`, `RevisionId`, `ChangeId`, … as newtypes over `Uuid`) at the service boundary, so that ids
  cannot be swapped – started (stays open until the rest below is done): `src/ids.rs` (`ItemId`, `RevisionId`,
  `ChangeId`, `ProjectId`, `UserId`; transparent for serde and sqlx, no `From<Uuid>`), `typed_id()` on `Item`,
  `Revision`, `Change`, `User`, `Project`, `Actor::user_id()`. Typed: `changes::add_item`, `remove_item`,
  `remove_reviewer`, `submit`, `withdraw`; `interchange::remove_alternate`, `supersede`, `replace`,
  `clear_supersession`; `bom_compare::compare`; `bom::add`; `personal::is_favorite`; `projects::remove_member`,
  `get`; `notifications::is_watching`; `items::update_master`, `get`; `uploads::complete`; `revisions::get`; and the
  web routes `/changes/{id}/items/{revision_id}/remove`, `/changes/{id}/reviewers/{user_id}/remove`,
  `/projects/{id}/members/{user_id}/remove`. Next: the single-id services `src/mcp/` calls (`bom::lines`,
  `bom::tree`, `items::open_revision`, `items::revisions`, `files::list`, `changes::get`, `changes::items`, the
  `interchange` readers); `revisions::lock` and the other transaction helpers; `changes::add_item_in` and
  `services::requests`; `ImportOptions`; then the `id` fields of the models themselves
- [ ] Document the invariants per service function (permission check, rows locked, audit action, notifications and
  webhooks emitted) in its doc comment; `cargo doc` then is the reference for reviewers – started with an
  `# Invariants` section on `files::check_in`, `changes::review`, `interchange::replace`, `save_as::save_as`,
  `uploads::finish` and `projects::set_visibility`, then on every other function in `src/services/` that writes in
  a transaction or an audit record; still open: `services::requests` and `src/mcp/` (wait for their splits)
- [x] Architecture decision records in `docs/src/dev/adr/`: access model (deny list on the actor, 404 for hidden),
  outbox for notifications and webhooks, content-addressed vault, no Node.js – each with context, decision,
  consequences, alternatives (or "not documented") and the code and tests that hold it

### 3. Fixes and verification

**Fixes**

- [x] Desktop: the UI answers every click at once, also during slow work – a task list in the status bar
  (`desktop/ui/js/tasks.js`, rules in `task-rules.js`, `scripts/desktop-task-rules.test.mjs`): scopes per revision or
  the whole working folder, one Get and one upload at a time, holds for the dialog flows (check-in, *Check in all*,
  sign-out, working folder, server), duplicates refused; *Discard changes* takes its rows out at the click (`liveDrops`/
  `shownLocalPlan` in `local-changes.js`, `scripts/desktop-local-changes.test.mjs`). Left: the manual check
  in the installed app on each OS (quick ↶ clicks on many rows, Get + Discard of one revision, sign-out while a Get
  runs)
- [x] Desktop: the known waits for the operating system left the main thread – the keychain (sign-out,
  connections), the working folder (session, working folder, *Open folder*, ignore list), the browser and files
  opened with their program, the crash store, the settings readers and usage counts go through `blocking`
  (`desktop/src/commands.rs`, the blocking thread pool); the commands left on the main thread are instant and keep
  the click order (`MAIN_THREAD_COMMANDS`, guarded by `only_instant_commands_run_on_the_main_thread`). Left:
  a connection change (`profiles::switch/add/remove`, `Settings::save_token`) holds the settings lock while it
  talks to the keychain, so a settings switch on the main thread – and an async command that reads the settings
  (`snapshot`, `usage`) on a worker – waits for an open keychain prompt; do the keychain work outside the lock and
  commit the connection fields after it; the update hand-over (`update_install`) still opens the installer or the folder
  from the main thread; the settings switches write
  settings.json (a few KB in the config folder) on the main thread.

- [ ] Reference scan: false references in real files – NX parts fixed (stream container, `src/nxpart.rs`); noise in
  JT files fixed (binary bytes around a name, `tests/cad_fixtures.rs`); the STEP header export name (`FILE_NAME`) is
  a second name of the file for references of other files, used only where no file has the name itself (migration
  0036, `tests/step_export_names.rs`; impacts, reviewers, readiness and the desktop working set still match the file
  name only); open: the scan (`src/cadrefs.rs`) is a heuristic that was not tested with real files of the CAD programs
  yet (see the CAD sections)
- [x] Desktop: open revision tabs follow the server – a check-in, check-out, release, file or BOM change or new
  revision made by someone else shows without a reload by hand (`POST /api/v1/revisions/stamps`, `stamp` in the
  revision answer; `desktop/ui/js/live-tabs.js`, `checkLiveTabs` in `shell.js`: every 20 s while visible and on
  focus; the tab in front reloads at once or shows *Reload* while a dialog, typing, the 3D viewer or the graph would be
  disturbed). Tests: `tests/concurrency.rs` `revision_stamps_change_with_what_others_do`,
  `scripts/desktop-live-tabs.test.mjs`. The polling is now the fallback of the live updates below.
- [x] Live updates in under 2 s for the desktop app and the CAD add-ins (#603,
  [research](src/research/live-updates.md)): the server's change feed (`GET /api/v1/feed?since=`, `services::feed`,
  audit log + `writer_xid`, snapshot cursor, the reader's rights) and its event stream (`GET /api/v1/feed/stream`,
  `src/live.rs`: one watcher per instance, 16 streams per user, 2 000 per instance); the desktop app holds the stream
  (`desktop/src/live.rs`, fallback: the feed every 10 s) and follows it: lock marks, revision, change order, change
  request and check-out tabs, worklist, bell, own check-outs released elsewhere (read-only again), the Inventor panel
  (`Hub::item_changed`); a checked-out row loses *Move to…*. Tests: `tests/live_updates.rs`, the unit tests of
  `src/live.rs`, `src/services/feed.rs`, `desktop/src/live.rs`, `scripts/desktop-live-rules.test.mjs`. The list of the
  *Files* view follows too (new, moved, renamed, archived files and items, new revisions and states; `followLists` in
  `shell.js`, `refreshHome` in `navigator.js`). A step of a change order names its revisions in the feed, so tabs, web
  pages and the CAD panel follow it; the *Home* tab follows too. **Left:** search results load again only on *Refresh*; the swap of the
  list tried in the real app (`scripts/desktop-home-check.mjs` has a step for it); the latency measured on a real
  installation behind nginx or Caddy ("under 2 s" is not measured yet, desktop and Inventor panel); a load measurement
  with many idle streams (`tests/scale.rs`)
- [x] Desktop: people in the title bar's search, the page of a person (latest check-ins, current check-outs) and the STL
  export of their part files (#608; `services::people`, `services::stl_export`, `GET /api/v1/files/{id}/stl`,
  `person.js`, `stl-export.js`). Tests: `tests/people.rs`, `scripts/desktop-person-rules.test.mjs`. **Left:** a ZIP of
  all STL files; *Export STL…* with the deviation also on a revision and in the *Files* view (the route takes any part
  file); people in the web UI's search; an angle setting beside the chord deviation (the STEP kernel has none); a finer
  tessellation of Creo parts (their B-rep is read with the tolerance of the preview); a time estimate from measured
  times instead of a rule of thumb
- [x] Live pages in the web UI (#603): every signed-in page carries the feed cursor taken before it was read (`WebCtx`,
  `<meta name="tc-live">`); `static/live.js` holds one stream per browser (`GET /live/stream`, Web Locks +
  `BroadcastChannel`; plain HTTP: the feed every 10 s), asks `GET /live/feed` (`src/web/live_updates.rs`, plus the
  bell) and reloads a page whose item, change, request, rows, group (`project_code` of feed subjects) or kind changed –
  at once when nothing is disturbed, else a *Reload* line; the bell follows. Tests: `tests/live_updates.rs`
  `a_web_page_asks_the_feed_from_its_own_cursor`, `scripts/web-live-rules.test.mjs`. Lists bound to no group (*Items*,
  its
  search, the vault's search, favorites, items without a group) ask `GET /live/matches` whether changed items fall
  into their own filter (`items::matching` over `ItemFilter::only`, `explorer::matching`; tests:
  `a_list_page_asks_which_changed_items_fall_into_it`, `tests/read_permissions.rs`). **Left:** tried in a real browser
  with two users; the latency measured behind nginx
- [x] Archived items free their file names (#653): one rule for every lookup by file name
  (`references::stands_for_name`: file check and upload guard, moves, references, BOM from CAD references, assembly
  preview, working set, readiness); a BOM line keeps its archived part, an archived assembly the parts archived with
  it. Tests: `archived_items_free_the_names_of_their_files`, `archived_items_hold_no_place`,
  `archived_items_are_no_match_for_a_file_name`. **Left:** the duplicate check does not say that a name exists "only in
  the archive"
- [x] Archived items in the file browser for managers and administrators, question about local copies (#652): one
  rule per group (`archive::browse_rights` → `ArchivedBrowse`) for the vault page, its live updates
  (`explorer::matching`) and `GET /projects/{code}/files?archived=include` (`folders::level`: `archived_shown`,
  `can_show_archived`); the desktop's box is kept for the session (`archivedSwitch` in `browser.js`). The question
  comes after the start, for a new archived item and every 4 hours (`archivedPromptStep` in `archive-rules.js`,
  `startArchivedPrompt` in `archive.js`) and deletes on the way of *Delete locally*. Tests: `tests/archive.rs`
  (`the_file_browser_lists_archived_items_for_managers_on_request`,
  `the_vault_page_shows_archived_items_to_managers_on_request`,
  `an_archived_item_in_the_vault_is_read_only_until_a_manager_restores_it`,
  `archived_items_of_a_hidden_group_stay_hidden_from_an_administrator`), `scripts/desktop-archive-rules.test.mjs`,
  `scripts/desktop-files-view.test.mjs`. **Left:** a managed policy for the question (off or another interval, with
  #378); *All items* and *Structure* of the desktop app have no such box; the box and the question tried in the real
  app
- [x] Desktop: *Add files… → Check in now* crashed on the tab it had just reloaded (#612) – `tabRevision` in
  `lock-rules.js` reads the revision when the tab holds none; test in `scripts/desktop-lock-rules.test.mjs`
- [x] Desktop *Local changes*: *Get latest for N outdated files* – one click replaces every outdated, unchanged copy
  in the working folder, shown only while there are any. The per-row *Get latest* (`workspace_download`) with an
  optional `only` list (`workspace::only_files`), one task per revision (task list), rules `outdatedGets` /
  `outdatedRows` / `outdatedOutcome` in `desktop/ui/js/local-changes.js`. Tests: `scripts/desktop-local-changes.test.mjs`, `workspace.rs`
  `only_files_keeps_the_named_places`. **Left:** tried in the real app against a server with outdated files
- [x] Desktop *Local changes*: outdated files no longer vanish at the next scan (#593) – every scan checks every
  tracked file for a newer version (`POST /api/v1/files/current`, `desktop/src/localchanges.rs` `current_versions`,
  `by_version`) and remembers what the server said per revision while its files are unchanged (`remember`,
  `fingerprints`, *as of 14:05*); the line under the list counts the revisions not compared, also when it is empty.
  Tests: `tests/concurrency.rs` `current_versions_of_many_files_at_once`, the module tests of `localchanges.rs`,
  `scripts/desktop-local-changes.test.mjs`. The second symptom (`GCU_Plate.ipt` *Not in working folder* although a
  copy is there) is fixed too: a file moved or renamed on the server by someone else left the copy at its old place,
  and the comparison looked only at the server's place – now `follow::copy_elsewhere` finds the copy by its file id,
  the Workspace status and *Local changes* list it as *Moved on the server* (`moved_from`; `files/current` names
  `folder`/`filename`, `moved_to`), and Get moves it first (`follow::copies_elsewhere`). Tests: `follow.rs`
  `a_copy_left_behind_by_a_move_elsewhere_follows`, `localchanges.rs` `a_file_moved_on_the_server_is_listed_as_moved`.
  **Left:** the memory is not kept across restarts of the app; a stray copy left beside the copy at the new place by
  an earlier Get (before this fix) stays on disk – it is no longer listed, but nothing removes it
- [x] Desktop: the highlighted next step of a fresh own check-out is *Open in CAD*, not *Release…* (#536, UI review
  #513 T2) – pure rule `desktop/ui/js/next-step.js`, `scripts/desktop-next-step.test.mjs`. Left from T2: the web UI
  still highlights *Check in…* on any own check-out (it cannot see the working folder) and neither client says *why*
  in a "Next:" hint; the Lifecycle card's "through a change order" and the button *Release…* still use different
  words for the same step
- [x] UI review #513 – the themes the user decided (branch `ui-review-513`): T1 desktop *Files* rail + pinned *Home*
  tab; T3 decision after the evidence (web change and request pages; desktop buttons and sign-off meaning under the
  comment); T5 real tabs on the web revision page (`#hash`, *More ▾*); T7 phone bottom bar; T8 one-row desktop
  toolbar with split buttons; T9 dashboards (desktop Home: counts, *Recently opened*, `GET /activity`; web: slim stat
  line, *Get TeamCraft Desktop* in the account menu); T10 empty worklist sections folded, sorted last; T13 one *Vault*
  nav entry with *Folders* / *List*; T15 desktop sub-tabs in the web order; T17 quiet secondary links; T21 labelled
  connection, bell dot, worklist badge tooltip; T23 scope-named edit buttons; T24 *Revise …* button, per-row
  acknowledge in a row menu; T25 display names and number-only links in history, review requests read once answered,
  per-row *Mark as read*, notifications by day. **Left:** T19, T26, T27, T28, T29 (no decision yet), T16's
  second *Agents…* button and agent controls in the navigator (no decision recorded), T22 (kept as it
  is); from the decided themes – T7 hiding *Get TeamCraft Desktop* by "used the app" (it is in the account menu
  now), T9 a getting-started block on desktop Home, T13 the explorer's number link that opens (not chosen), T17 the
  amber of priority and impact (not chosen), T21 the Ko-fi pill (not chosen); screenshots of the new layouts
  (`scripts/screenshots.sh`) and a visual check of the desktop app (no Node.js or desktop build here)
- [x] UI review #513, smaller points: T20 the signed-in 404 has a neutral line and an `h1` (app shell and
  5xx-only report details came with #524); T12 web: confirmation when withdrawing somebody else's request, the
  creator named when withdrawing their change; T28 *Open in browser* link in the desktop note of a rejected change;
  T7 ellipsis on the web search hint. **Left:** those points checked by eye in the web UI and the desktop app

**Tests with real data**

- [ ] Solid Edge test files: none openly licensed found – create a part, a sheet metal part and an assembly with Solid
  Edge (Community Edition) and publish them under CC0
- [x] End-to-end test against the server with the fixtures: folder import of `tests/fixtures/cad/nist/mtc-assembly/nx`
  and `…/solidworks` → items, files and their folder, references, BOM lines, check-ins (`tests/folder_import.rs`);
  found and fixed: an NX folder got no BOM lines (NX assemblies are `.prt` files of the kind "model"); an NX
  assembly is still imported as an item of type part
- [ ] The same fixtures: preview images and the STEP preview of the imported files
- [ ] One real project with hundreds of files each from Inventor, Solid Edge, SOLIDWORKS and NX: folder import, preview
  images, STEP export, BOMs – including the heuristics (CAD reference scan, BOM table columns, embedded previews)

**Operations and repository**

- [x] Host the live demo (**maintainer action**): <https://teamcraft-demo.tailc7ef5b.ts.net> (`demo` /
  `try-teamcraft`), seeded with `scripts/seed-demo.sh`, snapshot and nightly reset with `deploy/demo/demo.sh`,
  HTTPS through Tailscale Funnel (no own domain yet); linked from the top of the README and from
  `docs/src/index.md`. Runbook: [docs/src/admin/live-demo.md](src/admin/live-demo.md). Demo data brought up to date
  (2026-12-21): mass properties, attributes, alternates, CAD archive, a CATIA/Creo/Rhino/SketchUp gallery, a review
  for the visitor; `demo.sh update` (nightly, newest image) and `demo.sh reseed`. Runbook for moving a demo to the
  next release (2026-12-29). Left: the hosted demo still runs a `main` build of 2026-11-18 (its `readyz` says 0.2.9,
  but the demo account came with 0.2.10; its cron line only resets, so it never pulled again) – move it to 0.4.0,
  reseed and switch the cron line to `update` (runbook, *Upgrades and new demo data*; **maintainer action**); confirm
  that wrong passwords for `demo` are counted per visitor behind Funnel (check in the runbook, step 3b); later an own
  domain with Caddy for more traffic.
- [ ] Test e-mail (SMTP) and Mattermost notifications against real servers (so far only against fakes)
- [ ] Enable private vulnerability reporting (*Settings → Code security → Private vulnerability reporting*), which
  `SECURITY.md` points to
- [ ] Run the desktop app once on macOS – CI runs the tests on Linux only, macOS and Windows are build checks (the
  server is no longer shipped for macOS); Windows 11 ARM64 was run by hand (Parallels VM, 2026-11-05, setup in
  [platforms/windows.md](../platforms/windows.md))
- [ ] Install and start the release Flatpak bundles (x86_64, aarch64) and the portable Windows zips (x64, arm64) once –
  built and checked as files only (#66); GNOME runtime 49 may be end of life on Flathub, move to the current one
- [ ] Install the three installers *with local server* once on real computers and click *Try TeamCraft on this
  computer* – CI starts each installer's bundled server (first start, setup page, clean stop) but not the app's
  button; on macOS check whether Gatekeeper lets the quarantined app start `teamcraft-server` and PostgreSQL
- [ ] Windows: a browser reported `TeamCraft-with-local-server_0.2.7_x64-setup.exe` (a CI artifact) as a virus –
  detection name unknown. The bundled PostgreSQL is now trimmed (no PL/Python interpreter, no test or extra programs);
  check the next build with VirusTotal and report remaining detections to the vendor (Microsoft: WDSI file submission)
  as false positives; code signing would be the lasting fix
- [ ] Release v0.1.0 again from the current `main` (re-tag), when asked – the published v0.1.0 is from `6f68f9a` and
  has no Flatpak, Windows ARM64 or portable builds

### 4. Parked features

**Need-to-know project groups (#151)** – done: step 1 (administrator access: policy, reason-based elevation,
`none`), step 2 (conditions on membership: IdP claims, allowed networks, maximum sign-in age;
`services::membership_conditions`, `tests/membership_conditions.rs`), step 3 (switches `api_tokens`, `mcp`,
`assistant`, `webhooks`, `packages`, `notification_content`, `external_llm`, `desktop_sync`), step 4 (read and
download log incl. MCP and assistant tool reads and desktop Get, log page with filters and paging, retention and
`teamcraft access-log purge`), step 5 (access review, evidence, review schedule with reminders and the review-due
flag), step 6 (token scopes). Left, optional: a PDF/image watermark of downloads; claims for local accounts (an
administrator-maintained attribute) – local accounts never meet a claim condition today. Open question 1 is
answered for now: `none` is allowed, but needs a member who is a manager.

Only finish what is in progress and fix bugs here; see *Direction*. The CAD-program entries are mostly checks with
real files and belong to section 3 once such files are at hand.

**Ownership and approval rules ([#152](https://github.com/WARR-eV/TeamCraft/issues/152))**

- [x] Step 1: wider separation of duties (editors and the acting admin cannot review; suggester excludes them).
- [x] Step 2: review policy per project group (min approvals, required reviewers, role group). Left: show the policy on
  the change page, notify when a role group has no eligible reviewer. (After submit only the parts the assigned
  reviewers can meet count, instead of a frozen snapshot.)
- [x] Step 3: obsolete and supersede through a change order (group setting `obsolete_requires_change`, obsolete and
  supersede lines on a change order applied on release, supersede notifies watchers). Left: an
  `obsolete_requires_change` toggle in the desktop app; lines from MCP and the desktop app.
- [x] Step 4: token scopes (`approve`: done, scope `write` cannot approve) and sign-off re-authentication
  (`TEAMCRAFT_APPROVAL_REAUTH` = `release` | `every_decision`: password or a fresh SSO sign-in with `prompt=login`,
  method and meaning stored per review; `tests/approval_sign_off.rs`, `tests/oidc_flow.rs`). The meaning is free
  text (open question 7: no fixed list yet).
- [x] Step 5: keep review rounds (`change_review_rounds`, `changes.review_round`; change page and API show earlier
  rounds).
- [x] Step 6: flag and replace absent reviewers (substitutes per user: still open).
- [x] Step 7: item owner and admin handover of a leaving user's work (owner on the item page; notifying the new owner
  and a CLI command are not done).
- [x] Step 8: approvals in the package manifest (`released_by`), audit log export (CSV/JSON, admin page and
  `GET /api/v1/audit`, `tests/approval_records.rs`). Hash chain: not done – open question 6 answered with the
  database grant (`REVOKE UPDATE, DELETE` on `audit_log`, documented in admin/operations.md).
- [x] Step 9: requester cannot decide own request; separate approval of *use as is* deviations (group settings
  `requester_cannot_decide`, `concessions_need_review`; `tests/review_rules.rs`).
- [x] Follow-up of step 1: show editors in the suggester as "knows the item, cannot review".

**Offboarding for high-turnover teams ([#173](https://github.com/WARR-eV/TeamCraft/issues/173))**

- [x] Step 0: runbook "When someone leaves" in `docs/src/admin/users.md`.
- [x] Step 1: holdings report per user (`services::offboarding::holdings`: page `/users/{id}/holdings` for admins and
  group managers, `GET /api/v1/users/{id}/holdings`, `teamcraft user holdings`), filtered by the viewer's rights. Left:
  show it as a confirmation list when an administrator unticks *Active* (with step 4).
- [x] Step 2: inactive lock holders count as gone, only active managers count, a deactivated user's IdP membership can
  be removed, submit refuses a deactivated reviewer, *Demote* manager.
- [x] Step 3: bulk release of another user's check-outs (`checkouts::release_held`; admin user page, group member list).
- [x] Step 4: deactivation as an offboarding step (`services::deactivation`: hand-over incl. manager roles, token
  revocation, release of check-outs; *Offboard and deactivate* on the user page, `POST /api/v1/users/{id}/offboard`,
  `teamcraft user deactivate`).
- [x] Step 5: managers of every affected group withdraw, reopen, cancel or take over a deactivated author's change.
- [x] Step 6: a manager releases an active member's check-out with a reason (`revisions::cancel_checkout` with
  `reason`: audited, told to the holder; *Release with reason* on the revision page, `{reason}` in REST). Lock age is
  shown in the explorer, on the revision page and in the holdings report. Open: a timed stale-lock rule
  (`TEAMCRAFT_STALE_CHECKOUT_DAYS`), issue question 3.
- [x] Step 7: groups without an active manager, or whose managers showed no activity for 90 days
  (`services::manager_gaps`: *Groups without an active manager* on the project overview of administrators,
  `GET /api/v1/projects/manager-gaps`; the hourly housekeeping tells the administrators once per gap).
- [x] Step 8: season handover per group (`services::season`, *Season handover* at `/projects/{id}/season` for managers
  and admins): tick members (or those inactive since a date / past "member until"), then one run makes the new lead a
  manager, releases check-outs with a reason, sets "member until" (`project_members.expires_at`, flag only), removes
  members and demotes the old managers – each step through its own service and audited. Left: the access review page
  for internal groups, ownership hand-over from the season page (today: *Hand over work* on the user page).
- [x] Step 9: IdP-driven offboarding – (a) *SSO users without sign-in* on the admin *Users* page
  (`services::offboarding::idle_sso_users`: no sign-in or token use for 90 days, still holding memberships, tokens or
  check-outs); (b) `TEAMCRAFT_OIDC_TOKEN_IDLE_DAYS` caps new tokens of SSO users (`users::token_lifetime_for`); (c)
  OpenID Connect Back-Channel Logout (`oidc::verify_logout_token`, `users::idp_logout`, migration 0071), tests
  in `tests/oidc_flow.rs` with a signed logout token of the fake provider; (d) SCIM: research page only
  (`docs/src/research/scim-deprovisioning.md`, not now). Left: a logout token with only `sid` (refused today), an
  API route for the idle report.
- [x] Step 10: desktop working folder – *Check in all* and *Sign out* list the check-outs with local changes
  (`layout::local_changes`) and offer to check them in first (sign-out also to park them); *Park…* uploads work in
  progress as new versions and keeps the lock (`POST …/files`, `files::attach`); after a forced release the
  Workspace tab says *Released by X; your local changes are kept and need a new check-out* (`released` of
  `…/file-status`, `checkouts::released_from`, read from the audit log).

**Desktop app**

- [x] #183: assemblies in the desktop – *Structure* view in the navigator (`GET …/structure`), check-out of an
  assembly gets its parts read-only and never overwrites local files. Open: size prompt for very large assemblies,
  the *No BOM – N parts referenced* hint node, the web vault explorer toggle, check in the real app
- [ ] Check #58 in the real app (Tauri build, Windows): project groups load again on *Home*, *Refresh* and in the
  dialogs; the same folder imported into a second project group (so far checked in Chromium with a stubbed Tauri)
- [ ] Decide and document what happens when the same CAD files are imported into two project groups: two independent
  items per file with different numbers, while CAD references are matched by file name (import tutorial, user guide)
- [ ] Check the desktop *Import BOM…* in the real app (native file dialog; so far checked in Chromium with a stubbed
  Tauri against a real server)
- [ ] Change requests: assign and link a change order from the desktop app (today: in the web UI)
- [ ] Screenshots and short GIFs of the desktop app for the README, and screenshots in the book (the web pages are
  captured in CI by `scripts/screenshots.sh`)

**Web UI and server**

- [ ] Browser check (no console errors, no overflow at 390 px) of `/requests`, `/requests/new` and `/requests/{id}`,
  and the desktop request tab
- [x] Chunked uploads from the *New item* form of the web UI: sessions without a revision (migration 0045) that only
  join the creation of an item; the attach and check-in forms use `/uploads` (feature 9)
- [ ] Custom attributes per file type (feature 5, items are done)
- [ ] Feature 6 leftovers: local substitutes per BOM line, a warning when a superseded item is added to a BOM in the
  desktop app
- [ ] Numbering schemes: a separate scheme per item type within a group, an instance-wide default other than
  `{TYPE}-{SEQ:6}` (feature 4)
- [ ] Jira connector for change requests and change orders, one-way first (TeamCraft → Jira) – design and order of
  work in [docs/src/research/jira-connector.md](src/research/jira-connector.md)

**BOM import from CAD**

- [ ] Try the STEP assembly import with real exports of Inventor, SolidWorks, Solid Edge, Fusion, CATIA and NX; not
  read yet: complex instances, the quantities of `QUANTIFIED_ASSEMBLY_COMPONENT_USAGE`; the geometry of the parts is
  not split into the new items, a STEP file imported *into* a checked-out revision is not attached to it (see *3c*)
- [ ] CSV/Excel BOM import: test the column recognition with real exports (per CAD program below, also Fusion and
  Creo); CATIA V5 *Bill of Material* text exports are not understood (see *3b*); this includes the *BOM structure*
  values and the attribute columns read since feature 5

**3D preview**

- [ ] Test real STEP exports of the CAD programs, assembly placements (`mapped_item` – parts of an assembly can
  overlap) and length units
- [x] E57 point clouds (#373): own bounded reader `src/mesh/e57.rs` – page CRC-32C checked first, every scan
  placed by its pose, cartesian/spherical, float/scaled integer, colour or intensity, invalid points dropped, thinned
  evenly with a note in the viewer. Open: an openly licensed real scan as a test file (the tests build synthetic
  files), per-scan grouping in the viewer, colours from embedded images
- [ ] 3D mouse in the 3D viewer (#380): built, not tried with a device (the list of manual tests is on the research page
  *3D mouse*, `docs/src/research/3d-mouse.md`). Left: that test, a reader for the desktop app on macOS
- [ ] IGES preview (#372, `src/mesh/iges/`) – read and shown; open: offset surfaces (140), spline surfaces (114), CSG
  solids, copious data (106), subfigure arrays (412, 414); B-rep exports of commercial CAD programs and the entities
  118, 122, 141, 143 and 408 are read by the specification only (no file yet)
- [ ] KiCad board preview (#374, `src/mesh/kicad.rs`) – read and shown; open: copper and silkscreen layers, via holes,
  embedded models, `(angle)` arcs from before KiCad 6, the notes in the desktop app
- [ ] Gerber and Excellon preview and board view (#375, `src/drawing/`) – shown; open: a comparison with an independent
  Gerber viewer, files of other CAD programs, block apertures (AB)
- [ ] 2D preview of DXF drawings (#376, `src/drawing/dxf.rs`) – shown; open: a real flat pattern with bend lines exported by
  a CAD program
- [ ] Readers for BREP, Parasolid, FBX, DAE and USD – recognised, not previewed (no pure-Rust readers
  yet). JT 9 and 10 are read with their scene graph (`src/mesh/jt10.rs`); open there: JT 8, shattered
  JT files (parts in other `.jt` files), a real JT 9.5 assembly as a test file (the tests build synthetic ones) – no
  openly licensed test files yet
- [x] Creo assemblies from their parts (`src/mesh/creo/asm.rs`, section `NeuAsmSld`, components by `<name>.prt` /
  `<name>.asm`; units read, parts in mm). Open: an openly licensed Creo assembly as a test file (the tests build
  synthetic ones; the decoding samples have no licence), family-table instances (shown as their generic), suppressed
  components and simplified representations, faces older Creo files store as stubs
- [x] CATIA V5 products from their parts (`src/catprod.rs`, components by document UUID or part number). Open: hidden
  components (`VPGlobal`?), components without a document of their own, V5-6R20xx products and an openly licensed
  product as a test file (the tests build synthetic ones)

**Simulation management (FEA/CFD)**

- [ ] OpenFOAM case summary (solver, time steps) from `controlDict` – the 3D preview of VTK and CalculiX results is
  done (#43)
- [ ] Fluent, STAR-CCM+ and Simcenter 3D files, plan of the research page *Fluent, STAR-CCM+ and Simcenter 3D files*
  ([#153](https://github.com/WARR-eV/TeamCraft/pull/153), `docs/src/research/solver-files.md`). Every byte-level
  rule is a hypothesis until it is checked with real files – the heads (1–4 KB) of STAR-CCM+ `.sim` files of two or
  three versions, NX 1980+ and older `.sim`/`.fem`/`.afm`, a Fluent `report-file-0.out` and `.trn`, a Simcenter 3D
  Nastran `.dat` and `.f06`, openly licensed or self-made, as fixtures
    - [x] Step 1 – detection (`src/cadformat.rs`, #156): `SPLMSSTR` as positive NX test for `.sim`/`.fem`/`.afm`,
      text `.fem` = OptiStruct deck, `.dat` with Nastran markers = Nastran deck, `.f04`/`.pch`, text `.op2` refused,
      Fluent `.msh`/`.msh.h5`/`.cas.gz`/`.dat.gz`/`.msh.gz` (HDF5 signature at 0 or 512, gzip magic), `.flprj`,
      `.cdat`, `.jou`, `.trn`, report files (`.out` with quoted title and header), STAR-CCM+ `.simh` and macros (`.java`
      naming STAR-CCM+), Gmsh `.msh`; fuzz target `cadformat`
    - [ ] Step 1, open question: label a `.sim` with neither marker as "uncertain" in the UI instead of the NX fallback
    - [ ] Files stored before #156 keep their old format and search text: a one-time re-detection of the
      changed extensions (`.sim` `.fem` `.afm` `.dat` `.msh` `.out` `.java` `.jou` `.trn` `.f04` `.pch`, the Fluent
      `.h5`/`.gz` names) and re-indexing at startup – not in a migration, `files.format` of v0.1.0 data must stay as it
      is
    - [x] Step 2 – text (#156): `trn`, `f06`, `f04`, `pch`, `jou`, `java` scannable and plain text (search,
      `read_file_text` – with the last 64 KiB of a larger file after a marker); templates with `pick = last` read the
      last 2 MB of a larger file first; new template method `table` (Fluent report files, migration 0040); fuzz target
      `resultscan`
    - [x] Step 3 (this PR, rules unverified against real files) – solver summary per file version: pure
      `src/solversummary.rs` over head and tail (64 KiB each):
      Fluent banner/convergence/last iteration, report file columns and last row, `.f06` version, `END OF JOB` and
      FATAL/WARNING window counts, Nastran `SOL`, STAR-CCM+ macro version and stopping criterion; a nullable JSONB
      column on file versions, one line on the file row and the simulation page, data (untrusted) for the MCP tools
    - [ ] Step 4 – references and basis proposals: `nxpart`'s `ExternalReferences` reader on `nx-simulation` files
      (first verify the streams exist in CAE parts); `cadrefs` for Fluent journals (`/file/read-case "x"`, …) and
      STAR-CCM+ macros (`resolvePath("x.sim")`); propose (never set) a *Geometry* basis along `.sim` → `.fem` →
      `_i.prt` → master `.prt`
    - [ ] Step 5 – desktop folder import: ignore `cleanup-fluent-*` and Nastran scratch files (`.MASTER`, `.DBALL`,
      `.SCRATCH`, …, verify the list), group the `.sim`/`.fem` chain, the Fluent case stem and the STAR-CCM+ `.sim`
      stem into one proposed simulation item, untick results above 64 MB and autosaves except the last step, hint
      for STAR-CCM+ *Clear Solution*; needs the retention rule (`files.retention = 'latest'`)
    - [ ] Step 6 – docs: tested snippets that write `teamcraft-results.csv` from a STAR-CCM+ Java macro, a Fluent
      journal/PyFluent script and a pyNastran post-script (in the simulation guide)
    - Not planned: parsing `.op2`, `.h5`, `.dat.h5`, `.cdat`, `.sim`, `.simh`; an HDF5 reader (revisit only in the
      isolated child); vendor tools on the server (later, desktop only: `starccm+ -info` with the user's licence)
- [x] Result values at check-in: `teamcraft-results.json|csv` exchange file and per-group extraction templates (bounded,
  audited, with source); never from big result files
- [x] Result values proposed by the assistant from PDF/text reports (`propose_result_values`, drafts with a quote,
  accepted or rejected by a CAD editor); PDF text layer in `read_file_text`
- [x] "Fill with AI…" on the Results card: a box with what to extract, limits and report files; drafts only, rights and
  the `assistant` switch respected (#177; open: desktop button, reusable requests per group, *Accept all*)
- [x] `read_file_text` of plain-text files shows the real text with its lines and decimal numbers (bounded; only
  geometry as text – ASCII STL, OBJ, KiCad – drops decimals for the search), so text and CSV reports work like PDFs
  (#141)
- [ ] Scanned PDF reports (OCR) – not planned; attach a PDF with a text layer or the numbers by hand
- [x] HTML reports of commercial FEA/CFD tools: own bounded HTML-to-text reader (`src/htmltext.rs`) in the isolated
  `text-extract` child, table rows as lines with ` | ` separators, scripts/styles/comments/hidden elements/embedded
  images skipped, nothing fetched; search, `read_file_text`, `propose_result_values` and the extraction templates use
  the extracted text ([#141](https://github.com/WARR-eV/TeamCraft/issues/141))
- [ ] HTML reports: MHTML (`.mht`) and ZIP-packed multi-file reports (unpacking needs its own caps, see F13); text
  hidden
  by a style sheet (not inline) is not detected
- [x] Result values in the item search (failed, passed, above/below limit, by name) and a dashboard card for failing or
  out-of-date simulations; left: an *out of date* search filter, the `result` filter in the MCP `search_items` tool and
  in saved searches
- [x] New simulation from a part/assembly revision in the web UI and `POST /items` with `basis`: prefilled form, basis
  linked in the same transaction ([#178](https://github.com/WARR-eV/TeamCraft/issues/178)); left: several bases at once
- [ ] Desktop: *New simulation from this revision…* on a part/assembly (creates the item with its basis), basis files
  checked out read-only into `basis/`, check-in of selected result time steps only
- [x] Retention for large result files (`files.retention = 'latest'`): per file, old versions removed after a grace
  period, never for released revisions (`teamcraft vault purge-versions`); left: a size-based default for new files
- [ ] Save As of a simulation: copy basis links and result values

**All CAD programs**

- [x] (research first) CAD add-ins through the official APIs (Inventor API, Solid Edge API, SolidWorks API, NX Open):
  check out, "save and check in", "get latest" inside the CAD program – also to report conflicts when a file is opened
  inside the CAD program (the desktop app already asks before opening). Research page *CAD add-ins: Inventor and
  Siemens NX first* (#425): Inventor MVP (.NET 8, registry-free `.addin`), NX MVP after the author-licence check, both
  over per-user local IPC to the desktop app (protocol `teamcraft.cad` v1); SOLIDWORKS/Solid Edge after Inventor,
  FreeCAD as the reference add-in for CI. **Inventor add-in, first version, built and briefly tested in Inventor** (2026-12-19, a short manual check, not the full test script; `plugins/cad-addins`, desktop link
  `desktop/src/cadlink.rs`, guide *Inventor add-in*, threat-model entry *CAD add-ins*). **Open in a design view and
  model state (#656), built, not tried in Inventor yet:** *Open in…* in the desktop app, `open` in the protocol,
  `OpenRules.cs` in the add-in's core. Left of #656: steps 21 to 30 of the test script in Inventor (what `Documents.OpenWithOptions` does with an
  assembly that is open already, whether it refuses or ignores an unknown design view), a hint while the locked design
  view *[Primary]* is active, a warning at the check-in when a model state is older than its components, the choice when
  Inventor is only started by the click. Left for Inventor: *Settings →
  CAD add-ins* (install, update, remove) is built but not tried on a computer with Inventor; the add-in files in the
  released installers (prepared: `pack-release.ps1` and `packaging/cad-addin-pin.json`, release checklist *The CAD
  add-in in the installers*; the pin stays empty until Autodesk confirms in writing that the built add-in may be
  passed on, or the project has fitting developer access), a note there about a machine-wide copy of IT, a machine-wide
  installer (copying by hand is documented, untried; the policies `CadAddins` and `CadAddinsRequired` are built), a **signed** add-in (Inventor 2027 blocks
  unsigned add-ins until *Block* is unticked in
  its Add-In Manager), a re-test in Inventor of the panel fixes of 2026-12-12 and of the follow-ups of 2026-12-14
  (Inventor's own update of an assembly on open no longer warns – `CadChanges.cs`; the warning comes back once a
  check-out
  ends while the document stays open; states of a large assembly six revisions at once; files moved on the server say
  so –
  steps 14 and 17–20 of the test script), a
  self-hosted Windows runner with Inventor (the
  shell is checked by hand), the FreeCAD reference add-in in CI; then the *NX add-in MVP* (licence check first)
- [ ] Check-in takes dependent files along automatically (from the reference scan)
- [ ] Create viewables (STEP) in the background without blocking the check-in
- [ ] Sync file properties with item attributes: part number, name, material, mass – SolidCraft designs done
  read-only (#367: shown, searchable, mismatches flagged, prefill of new items); left: other CAD formats, material
- [ ] Recognise standard and library parts (Content Center, Toolbox, Standard Parts) and treat them as purchased parts
  instead of importing them again and again
- [x] First-start wizard (#422): *Getting started* in the desktop app is a read-only, CAD-neutral hand-over – where
  your files go, your project group, your first assembly (*Show* opens its revision tab with *Check out and open*
  highlighted); it creates no file or folder, remembered per saved connection (research page *The first start of the
  desktop app*). Follow-ups: the self-ticking *Getting started* card on Home for users who closed the wizard early is
  done (`startCard`), and so
  are the size and file count of a whole-group *Get* before it starts (`GET /projects/{code}/size`, `group-sync.js`)
  and the read-only *CAD setup* of a group for its managers on the Projects page (`GET /projects/{code}/cad-setup`,
  `ui/js/cad-setup.js`); left: nothing in code – #478 needs the admin page checked with each CAD program
- [ ] CAD project setup without generated files (#478): team-owned project and configuration files of the CAD
  programs kept as ordinary vaulted files of the group, search paths set in each program's own dialogs, documented
  per CAD program at equal depth (admin page *Set up CAD programs for a project group*, public sources only).
  TeamCraft creates no CAD settings files. Left: check each program's section with the program itself and record
  what was confirmed

**Autodesk Inventor**

- [ ] Team project file (`.ipj`) as a vaulted file of the group (#478): made in Inventor by the group's manager,
  workspace at the group folder, checked in – documented on *Set up CAD programs for a project group*; TeamCraft
  generates none. Left: confirm the documented steps with Inventor
- [ ] Folder import: read the paths of an included `.ipj`; recognise Content Center and library folders
- [ ] Test the reference scan with real `.iam` files, also with derived parts, iParts/iAssemblies and Frame Generator
- [ ] Test the STEP export (built) with real files on Windows – the preview images are verified with the NIST Inventor
  2021 files. Inventor 2027 is registered for COM in the Windows 11 ARM64 test VM (`Inventor.Application`,
  `Inventor.exe /Automation`, found by the app's registry check); the export itself was not tried there yet
- [x] Desktop: a slow or failed STEP export never costs the check-in (#342): files uploaded first, exports skippable
  (the started Inventor is ended), busy COM calls retried, the whole error output in `export-logs/`; at check-in
  parts and small assemblies only, assemblies over 5 MB skipped with a note (`ui/js/export-rules.js`). Left
  (enhancements): STEP of large assemblies in the background after the check-in, `TranslatorAddIn.SaveCopyAs`
  with translator options; a manual test on Windows
- [ ] Test the BOM import with real exports of the BOM editor (structured and parts only); *Phantom* components are
  imported as normal sub-assemblies today (*Reference* components are skipped)
- [ ] Extend the Inventor part of the tutorial: Pack and Go, `.ipj`, Design Assistant for broken references

**Siemens Solid Edge**

- [ ] Folder import and tutorial: Pack and Go, Design Manager, part families
- [ ] Test preview images and the STEP export (built) with real `.par`/`.asm`/`.psm` files
- [ ] Test the reference scan and the BOM import with real files
- [ ] Use file properties such as the Document Number as item number

**SOLIDWORKS**

- [ ] STEP export through the locally installed SOLIDWORKS (API), like Inventor and Solid Edge
- [ ] Test preview images of SOLIDWORKS 2014 and older (OLE files) with real files – 2015 and newer: done
- [ ] Test the SOLIDWORKS 2015+ reader with drawings (`.slddrw`, also a real drawing for the document-manager
  fallback), nested sub-assemblies and other versions than 2018
- [x] Use the instance counts of the component tree (`swReference`, without `swExcludeFromBOM`) for BOM quantities
  (#180: Create BOM from CAD references)
- [ ] Take configurations and Toolbox parts into account in the import and the reference scan
- [ ] Test the BOM import with real BOM exports

**Siemens NX**

- [ ] (research first) How other PLMs connect NX (native vs. through a PLM integration), licences (student/academic) and
  what is feasible for an open-source project – the add-in part is answered in the research page *CAD add-ins: Inventor
  and Siemens NX first* (#425: NX Open journals vs signed startup applications, author licence, vendor assemblies never
  redistributed). Left: whether the team's academic NX licence includes an NX Open author licence (checked on a licensed
  machine, recorded on that page)
- [ ] Folder import for the master model concept: the drawing `*_dwg*.prt` belongs into the item of the model
- [ ] Test the BOM import with real NX BOM exports
- [ ] STEP export through the local NX (NX Open / journal), on Windows and Linux
- [ ] NX load options (#478): *From Search Folders* with the group folder, set by each user in NX's own dialog –
  documented on *Set up CAD programs for a project group*; TeamCraft writes no load options file. Left: confirm with
  NX; NX part of the tutorial

**SolidCraft** (research page *SolidCraft designs*)

- [x] Research page on the `.sc` design container and its sources (#363)
- [x] Preview image from the embedded thumbnail (#364); left: rendered pictures for designs saved without one (#368)
- [x] Linked designs as file references with quantities (#365); left: rewriting link paths after a rename (with #369)
- [x] BOM import from SolidCraft's BOM CSV and from the design (#366); left: lengths and expressions in `bom_quantity`,
  keeping the `.sc` with a new assembly (as STEP)
- [x] Design properties read, shown, searchable, mismatches with the item flagged (#367); left: reading the
  properties of designs stored before (next version), component properties (`material`) of assemblies
- [x] Desktop: STEP export through `solidcraft-cli` at check-in, all OSes (#368); left: a rendered thumbnail
  (`solidcraft-cli snapshot`) for designs saved without one
- [x] Desktop: item number and revision written into the design properties (#369); left: automatically at check-out (a
  setting), link paths after a rename
- [x] Desktop: designs open in SolidCraft (lock file) shown, warning at check-in (#370)
- [x] (research first) 3D preview from the `.sc` file alone (#371): research page *3D preview of SolidCraft designs
  without an export*; left: read `cache/preview.bin` when present, an SCBREP05 reader later
- [x] TeamCraft plugin for SolidCraft (`plugins/solidcraft`): status, check before check-in, link/unlink; tested
  in SolidCraft 0.45 (`tests/*.json`, `solidcraft-cli plugin test`); left: a release package
- [x] (research first) Plugin ↔ desktop app through a shared folder (research page *Talking to the desktop app from
  inside SolidCraft*): live status, check-out, check-in, open; left: the desktop side tried on a real machine, a live
  badge once SolidCraft has panels, the control channel (open and unsaved designs), installing the plugin with its
  folder from the desktop app

### 5. Feature demand (backlog)

What users ask of PLM/PDM systems (reviews of commercial and open-source PLM/PDM systems, vendor community
enhancement requests), reduced to what TeamCraft does not have yet; what is present or done is left out. Entries
that need the CAD programs themselves (add-ins, generated drawings) are listed too – they need a Windows machine
with licensed CAD software to build and test. Like section 4, these are candidates, not commitments: a feature
needs an issue with a reason first (see *Direction*).

#### Core data, CAD and vault

- [ ] Inventor **model states** (BOM per model state, with a switch) and **design views** (switch in the 3D viewer).
  Research: `docs/src/research/inventor-model-states.md`. **Design views: done** for assemblies with at least one
  occurrence record without a title (#649, #651): `src/invplace.rs` (`ViewRules`: paths of hidden and shown components,
  the view each sub-assembly shows, `[Primary]`), applied on the way down in `services/assemblies.rs`;
  `GET /api/v1/files/{id}/design-views`, `?view=` on the mesh routes. Left: files whose records all have a title, views
  that only a member document has, and a check in Inventor of the order "outermost assembly first" (a conclusion).
  **Model states: read** (#650, #654, `src/invstates.rs`): preview, `?model_state=`, design-views answer, instance counts
  (files stored before are read again, migration 0084), switches in the 3D viewer, the desktop *Graph* tab and
  *Components per model state* in the desktop *Structure* tab (not tried in a running app yet). Left: part numbers and
  iProperties per state, features suppressed in a part without a member document, a model state switch for the BOM in
  the web UI.
  Public prior work (`docs/src/research/inventor-public-readers.md`): design views of releases 2012–2027 are
  described in public (extend the reader to older files from it); model states are not. A comparison of that
  description with #649 to #651 is on the page *Inventor previews from the exact solid*.
- [ ] The exact solid of Inventor parts beside the preview (#655), research page *Inventor previews from the exact solid*
  (`docs/src/research/inventor-exact-solid.md`). Done: the reader (`src/mesh/inventor/exact.rs`, vendored
  `autodesk-brep`) that compares the solid with the display mesh; *Export STEP* without Inventor
  (`services::step_export`, `GET /api/v1/files/{id}/step`, web and desktop viewer). Left: a check of the results in Inventor itself, the
  exact solid of a model state other than the one of the file, and exact sizes for other CAD formats.
- [ ] Move files to other folders without a check-out. Done: desktop *Move to…* (file row icon, `Ctrl/Cmd+click` picks
  several, right-click menu) with the preview of exactly the folder typed, all or nothing, *Undo*, the own working
  folder follows (`desktop/src/follow.rs`), the item folder follows its files (`POST /api/v1/files/move`,
  `services::moves`), the copies on **other** computers follow at their next Get (#593: listed as *Moved on the
  server*, `follow::copies_elsewhere` in `workspace::fetch`). Checked-out files never move on the server, not even
  for the holder (a changed copy stayed behind and the check-in left it out); the holder moves them in the working
  folder instead and the check-in moves them on the server (`desktop/src/localmove.rs`, state *Moved by you*). Left:
  the copies elsewhere follow without a Get (in the background, as the own ones do), moving a **whole folder**
  (rename), *Move to…* in the web UI (vault explorer; the revision page moves one file, without a check-out only),
  and noticing a file moved by hand into **another group** or renamed by hand (both stay *missing* + *new*).
- [ ] Modern, quieter UI: fewer clicks, modal dialogs and legacy patterns on the common paths – the CAD-user
  review is #408. Done: the quick wins (#409 check-in icon, #410 one vocabulary + glossary, #411 web check-out
  wording and *Get TeamCraft Desktop*, #412 preview at the top of the revision page, #413 no hash column, #414
  revision vs version explained), #421 section nav of the revision page, #417 right-click menus in the desktop app,
  the daily CAD loop – #415 check out several parts of an assembly at once (`POST /api/v1/checkouts`, desktop *Check out
  parts…*), #416 *Local changes* over the whole working folder, #418 files dropped from the file
  manager, #419 BOM components picked by search (number, name, file name) in web and desktop with Add line /
  quantity / remove in the desktop *Structure* tab, #420 thumbnails in the item list, search, vault explorer and
  the desktop Home views, #583 live suggestions with pictures under the search field (web header, desktop
  title bar; ranked: exact number, then starts with, then the rest) and similar items for a typing error (pg_trgm
  word similarity, in the suggestions and as *Did you mean* when the search found nothing – left: similar items
  for a search with filters, and the attributes, descriptions and file names in the similarity), #407 *Update the BOM
  from the CAD file* at check-in – and onboarding: #422 the first-start
  wizard *Getting started*, #423 empty states that name the next step (web and desktop, by role, i18n catalogs),
  #424 the desktop screenshots retaken (`scripts/screenshots.sh`), #559 *Discard my changes* in *Local changes* (the
  base version back from Inventor's `OldVersions` or the server, the user's copy kept; the notice right after a CAD
  save changed files without a check-out comes from the background watch of the working folder, `src/folderwatch.rs`
  – left: an operating-system file watcher once a crate under an allowed licence fits), #564 supplier downloads go with
  the native part saved from them in *New on this computer* and *Add to item* (left: the supplier from the STEP
  header as the item's description, and a sample Inventor part saved from an imported STEP among the fixtures),
  empty folders created on purpose (`project_folders`, *Create in TeamCraft* for empty local folders – left: *New
  folder* in the web vault explorer and the desktop *Files* view, and Get creating the empty folders locally),
  #561 new files in a check-in (*Check in all*, *Check in selected* and *Check in…* create items for the new parts and
  sub-assemblies a checked-in assembly uses first – parts first, each new assembly's BOM from its CAD file –, a notice
  after a check-in whose BOM step did not find a new file, *New item* as the default for a new model next to a
  revision; left: the manual test of its *Done when* on Windows with Inventor, in the release checklist, and a
  reference check for programs that keep their references compressed – NX, SOLIDWORKS 2015+ – which only the notice
  after the check-in covers today), the worklist shown at once while the folder scans run (#555, the server pass 6
  revisions at a time) with two-line *Local changes* rows (#556), the server's version in the rail (#554), a line in the
  worklist
  whether the working folder is still being checked (#572), *Local changes* with search, ticks per item and revision,
  *Tick…* by kind and *Tick all changed without a check-out*, rows leaving the list right after a check-in (#578,
  #576), open item tabs that follow a check-in made elsewhere (#579),
  and the manual test of #408's *Done when* – someone
  new gets a group, opens an assembly in Inventor, changes a part in its context and checks in both without the guide
  – in the release checklist (*Desktop CAD loop without the guide*; to be run once on Windows with Inventor).
  Left: follow-ups – *Revise and check out* for released parts (#415), a list picture
  for revisions with only STEP or mesh files (#420: a fallback rendered from the 3D preview needs
  `thumbnail::supports` and `cadformat` widened), the *Getting started* follow-ups (#422: the Home card, the Get size
  preview and the managers'
  CAD-setup view are done), the other empty states (detail tabs, admin pages; still in English only), a *Get…* hint for
  viewers and a check
  whether the working folder really lacks the active group's files (#423)
- [ ] Responsive pages on large data (1M files, 100k items, 10k-line BOMs – see the scale targets)
- [ ] Faster opening of large CAD files and assemblies – #574: preview conversions one per CPU core but one
  (`TEAMCRAFT_PREVIEW_PARALLEL`) and gzip-compressed preview meshes are done, as is instancing (`TCMESH02`: each distinct
  part once plus its placements, drawn as instances by the viewer); left: thinning dense scan meshes for assembly previews
- [ ] Configurable lifecycle states and site-specific allowed transitions instead of one built-in state machine
- [ ] Electrical routing and harness data in the product definition
- [ ] Repair CAD references after a file is renamed or moved
- [ ] Central conversion queue for previews and derivatives with retries and a failure view
- [ ] 3D preview of more native formats; IFC geometry in the viewer
- [ ] PMI in the 3D preview, also PMI authored on assemblies
- [ ] Native CAD add-ins (research page *CAD add-ins: Inventor and Siemens NX first*, #425; a first Inventor add-in
  with state, check out, save and check in, get latest, opening in a design view and the change warning is built, see section 4; the NX MVP is a
  follow-up issue): search, revise, BOM and references inside
  SolidWorks, Inventor, Solid Edge (occurrence semantics), Creo, CATIA, AutoCAD (xrefs) and Revit/BIM; NX comparable
  to a managed mode (Save As, revise, structure, numbering)
- [ ] ECAD/EPLAN integration: electrical design files and their BOM connectivity as first-class data, not
  attachments. SEE Electrical workspaces (`.sep`) and symbol databases (`.ses`) are recognised by their Access
  header (#558); left: their content (pages, parts list) – they are Access databases without a public schema, see
  the research page *SEE Electrical files*; a real file to check the header against
- [ ] Derivatives generated on check-in or release – STEP, drawing PDF, DXF, Parasolid – through the CAD programs (the
  desktop app's Inventor/Solid Edge STEP export is a first step)
- [ ] Restore drills: back up and restore the data of each release in CI, not only the current one
- [ ] Mass properties, follow-ups of the first version (`services::mass_properties`, research page *Mass properties from
  exported meshes*): placements per BOM line instance (4×4 transforms, e.g. from the NX /
  SOLIDWORKS assembly placements the 3D preview reads) for parts exported in their own frame; a REST/MCP write
  for the mass settings and the material library; measured masses on released revisions (as-built units);
  the unit a 3MF or STEP file declares as the default unit; desktop view

#### Search, metadata and usability

- [ ] Search: proven fast at scale, Google-like for a known part, facets (type, state, group, owner, class), column
  filters in result grids, folder filters over all subfolders
- [ ] Personal search presets (filters, columns, defaults); configurable result columns with per-user layouts,
  classification attributes as columns
- [ ] Search across classification attributes; important metadata on the summary page; full long descriptions
- [ ] Richer custom attribute types (date, unit, reference, formula) with validation; full regex naming rules (negative
  lookahead)
- [ ] Hierarchical numbering (from parent or project), document numbering apart from parts, custom document types,
  generated cover sheets
- [ ] Administrator-configurable forms (hide unused fields), role-specific views, low-code validation rules
- [ ] Same search, commands and navigation in web UI and desktop app; one-click actions (revise, approve, open
  related objects)
- [ ] Keyboard-first operation, screen-reader checks, skip links and complete table headers. Translated UI (#379):
  catalogs in `shared/i18n/` (English, German), `t()` in templates (`src/i18n.rs`) and JS (`shared/js/i18n.js`),
  web language saved on the account (#476) or from `Accept-Language`, desktop *Settings → Language*, guard tests –
  done for the web templates, the web flash messages, the error messages of services, web handlers and the API
  (`msg.*` / `term.*`, `i18n::error_message`, #476, #477) and the desktop *Settings* dialog; numbers and dates per
  language (#477: `src/i18n.rs`, `shared/js/locale.js`). Left (#475): the views of the desktop app and its own (Rust)
  messages; texts set by `static/app.js` and `static/live.js` (upload progress, people filter, pickers, reload line);
  sentences the server writes into pages (hints, blockers, lifecycle, solver and property lines, the bug report of the
  error page); error messages without a catalog entry (mostly from readers of uploaded files); warnings in import, BOM
  and mass reports; notification and e-mail texts; proofreading of the German wording
- [ ] Native mobile app
- [ ] Finer notification rules per event and channel, digests for all notifications, Microsoft Teams and Slack
  delivery

#### BOM, configuration, change and release

- [ ] BOM: round-trip Excel edit and re-import that keeps identities, CAD BOM synchronisation, graphical BOM compare
- [ ] Multi-BOM: eBOM → mBOM with traceability, service BOM, several views on the same data without copies
- [ ] Effectivity by date, serial number and lot; variants with option rules and a 150 % BOM; user-defined revision
  rules
- [ ] Assembly flags: "newer revision exists", missing drawings
- [ ] Occurrence properties: per-line metadata, recursive reports and their export, "do not show at higher level",
  BOMs that include hidden or reference-only content, workflow expansion filters
- [ ] Dissolve/promote a subassembly, pack identical lines, substitutes per occurrence, supersession propagated to all
  assemblies, reference designators in electrical searches; proofing of quantity/unit edge cases
- [ ] Sourcing: supplier price breaks, currency conversion, inventory, distributor search and metadata import (DigiKey,
  Nexar)
- [ ] Workflows: NPI process, parallel and conditional routing, dynamic participants, notify earlier reviewers,
  target vs. reference attachments at submission, editable task names, templates, a no-code designer, versioned
  definitions, delegation, due dates and escalation
- [ ] Changes linked to quality documents (control plans, PFMEA, work instructions, inspection plans) and to the
  requirements that drove them

#### Requirements, manufacturing, quality, projects

- [ ] Requirements: hierarchy, derived and superseded requirements, links to parts and documents, references in
  Markdown; verification records and physical test management beyond simulation
- [ ] Manufacturing: process planning, bill of process, work instructions, line balancing, scheduling links, work
  packages traceable to the BOM
- [ ] As-maintained/service history, serial-number and lot traceability
- [ ] Quality: QMS links, CAPA, nonconformance, deviations/waivers with expiry, control-plan/PFMEA/inspection-plan
  links
- [ ] Materials: material records and levels, coatings, RoHS/REACH declarations, sustainability and carbon footprint
- [ ] Projects: task assignment with due dates, milestones, portfolio and KPI dashboards, change cycle-time and reuse
  metrics, self-service and ad-hoc reports, audit-ready report packages
- [ ] Electronic signatures with meaning; re-authentication at sign-off
- [ ] Suppliers: portal, collaboration with restricted external access, RFQs, approved manufacturer list, end-of-life
  alerts for purchased parts
- [ ] Connectors: ERP/SAP, MES, Jira and other issue trackers

#### Administration, security, platform

- [x] Check-out overview per project group for administrators and managers (#428): graph of holders and
  revisions coloured by age, list per person, web (`/projects/{id}/checkouts`), REST and desktop (*Check-outs*
  tab); left: releasing several locks from the overview, a filter by age, notifications for old locks
- [ ] Managed/SaaS and hybrid deployment (on-premises vault, cloud collaboration)
- [ ] Permissions per object, per attribute and per lifecycle state; external (supplier) users
- [ ] SAML, SCIM provisioning (research: *Deprovisioning through the identity provider*, not now), built-in MFA
- [ ] Token scopes per project group (F2), project API keys
- [ ] OpenAPI description, a stable versioned API, an event bus connector (Kafka/AMQP)
- [ ] AI: per-user budgets (F16), prompt-injection protection for writes, AI-assisted impact analysis, semantic search
- [ ] Code-signed installers, Flathub and AUR packages
- [ ] Operations: complete metrics, outbox/queue observability, documented alerts, dependency updates, SBOM and build
  provenance, fuzzing of the remaining parsers, preview limits (F11), hash re-check on download (F8)
- [ ] Upgrades: proven upgrade chain per release, restore-based rollback guide, a plugin/extension layer (design:
  research page *A sandboxed extension layer*, #382)
- [ ] CAD clone workflows: clone an assembly with selective reuse, Save As / revise per component over a whole
  structure, shown as an indented tree
- [ ] Interactive onboarding and contextual help – the desktop first-start wizard *Getting started* is done (#422,
  read-only, ends on the first assembly); the daily loop is taught as a one-time tip on the revision tab; empty
  states that name the next step are done too (#423); left: more contextual help
- [ ] Migration tooling from commercial PLM/PDM systems
- [ ] GA proofs: production readiness, migration and concurrency safety, scale validation, external security review,
  support and versioning policy

#### Product and community

- [ ] Staged adoption: start as a plain vault with versions and add changes, workflows and configuration later –
  simple defaults, enterprise depth switched on per installation or group; CAD-centric wording over database terms
- [ ] Documentation for every feature (user, admin, API, MCP), kept complete as features change
- [ ] Feature requests in the open with voting and a visible status (GitHub Discussions or issue reactions, linked
  from this roadmap), and a shorter path from request to release
- [ ] A commercial or priority support option for companies that need one (outside the code; a decision of the
  maintainers)

## Done

- [x] **CAD archive with trash requests:** *Send to trash* (red bin icon: desktop toolbar *Lifecycle*, web *More*)
  archives an item at once for managers of its group and administrators; other CAD editors of the group send a
  trash request that the managers decide in their worklist (red rows with the requester, *Archive* / *Keep*), the
  requester withdraws; *Restore* takes an item back. Archived items keep everything but leave lists, search,
  suggestions, file browser, group size and a group *Get*, and are read-only (409). Blockers: check-outs and open
  change orders; used items only with `confirm_used`. The desktop worklist lists archived items still in the
  working folder and deletes their unchanged files (changed files only moved to `.teamcraft/recovered`, after a
  fresh server check). `services/archive.rs`, migration `0080`, `desktop/src/archived.rs`, `desktop/ui/js/archive.js`;
  tests: `tests/archive.rs`, `scripts/desktop-archive-rules.test.mjs`, the module tests of `archived.rs`. Left:
  webhook events for archive steps, an own notification kind (now `item_update`), MCP tools to read the archive
  state, an own archive view in the desktop app (now *Show archived items* in *Files* and the web item list's *Only
  archived items*), archiving several items at once.
- [x] **New items from files on this computer (#359):** *New* takes group and folder from where a file is in the
  working folder (every file keeps its folder, files from elsewhere are copied into the item's folder), refuses
  duplicates before anything is created (tracked or added files, the same place – `POST /projects/{code}/file-check`
  –, the same name elsewhere unless *Create anyway*; the same content warns), uploads with the server's atomic guard
  (`refuse_clash`, `refuse_same_name`), repeats safely (idempotency key from the main file) and records the files in
  `state.json`; the worklist section *New on this computer* suggests untracked parts and assemblies
  (`desktop/src/newfiles.rs`, ignore list `.teamcraft/ignored.json`, *Create items…* after a summary); *Check in…*
  offers a second model file of a revision unticked. Tests: `scripts/desktop-new-files.test.mjs`, the module tests of
  `newfiles.rs`, `layout.rs` (`rel_below`), the server tests of the file check and the guard. The ignore list loses
  the entries of files that are gone after a complete scan. Left: ordering the suggestions by the assemblies of the
  user's check-outs that reference them (the references of a locally changed assembly are not on the server yet).
- [x] **Desktop: Get project groups defaults to the latest revision (#355)**, the app version above the logo in the
  rail (#357), the account of a kept sign-in in *Settings → Connections* (#356); CI: the macOS server build runs in
  the weekly run and on *Run workflow* only, no longer per push to `main` (#358).
- [x] **Create an item in a folder** (user report: no way to choose a folder when creating an item): `items.folder`
  (migration `0075`), set by the web *New item* form (*Folder*, `?folder=`, *More → New item in this folder…*), the
  desktop *New* dialog and *New item here* on the folders of Home → *Files*, `POST /items` `folder`; new files without
  a folder go there, the file browser lists file-less items in it, *Edit master data* / `PATCH /items/{number}` move
  it; `tests/project_files.rs` (`an_item_has_its_own_folder`), desktop `addfiles` unit test,
  `scripts/desktop-files-view.test.mjs`. Left: creating an empty folder without an item, and moving all files of an
  item together with its folder in one step.
- [x] **Desktop: favourite folder of a group (#352):** a folder's ☆ in *Home → Files* makes it the folder Home starts
  in, under an accent banner (*not the top of the group*, *Whole group*, *Remove favourite*); the folder of the group's
  Inventor project file is suggested (`project_folders` of `GET /projects/{code}/files`). Kept per computer, server
  and group (browser storage); left: other project file kinds (KiCad, Altium) could be suggested the same way
- [x] **From the feature demand list (#199):** storage quotas per user and for the vault (F9, `teamcraft user quota` /
  `vault quota`), malware scanning of uploads with ClamAV (`TEAMCRAFT_CLAMD_ADDR`), likely duplicates by name
  (`GET /items/duplicates`, hint after creating an item), bulk revise/obsolete (`POST /items/bulk`), section plane and
  point-to-point measuring with selectable decimals in the 3D viewer, encrypted backups (`teamcraft backup --encrypt`).
  In review (#200): standalone JT preview, graphical comparison of revisions/versions, 3D notes.
- [x] **Threat model** (`docs/src/dev/threat-model.md`): assets, attackers, trust boundaries and per threat the
  mitigation with code and test or *open*; vault, sessions, PATs, OIDC, uploads, file parsers, webhooks,
  MCP/assistant, desktop ↔ server, backup/restore. 19 open findings listed in section 2, *Security*; one fixed on
  the way: changing one's own password now signs out the user's other sessions
- [x] **BOM tree view** for large structures (web UI only): lines with children fold and unfold (progressive
  enhancement in `static/app.js`, all expanded without JavaScript), `?depth=n` shows the first n levels (a line at the
  cut counts what is hidden below it), a *Group* column links each line's project group (restricted placeholders show
  none), `?group=CODE` keeps the lines of a group with the path to them; roll-ups and totals always cover the whole
  structure, CSV/Excel exports stay complete. Pure `bom::view_rows` with unit tests, `tests/bom_tree_view.rs`.
  Not done: the desktop app's structure tab (own renderer in `desktop/ui/app.js`) has none of this yet
- [x] CI gate for the API reference: the `fmt and clippy` job also runs `cargo doc --no-deps` with
  `RUSTDOCFLAGS=-D warnings`; the 8 broken or private intra-doc links it found are fixed (doc comments only)
- [x] Guard tests for the architecture rules (`tests/architecture_guards.rs`, no database, walk directories so module
  splits do not break them): no `sqlx` in `src/web`, `src/api`, `src/mcp`; every public service function that
  writes (itself or through the services it calls) records an audit entry, exceptions listed with a reason
  (`NOT_AUDITED`: personal data, caches, sessions, staging, housekeeping); every template in `TEMPLATES` and rendered by
  `every_template_renders`; every `TEAMCRAFT_*` variable in `docs/src/admin/configuration.md` (found:
  `TEAMCRAFT_ENV_FILE`
  and the build-time `TEAMCRAFT_SYSTEM_CONFIG` were undocumented). A mutation check per rule made each guard fail once.
- [x] Read-permission guard test, wider (#312): the scanner also covers the tables that copy item content and
  actor-less service functions that handlers call (27 new reviewed `NOT_GUARDED` entries, no leak); the leak test has a
  fixture or a reason for every kind of id, reads every router source and probes every MCP argument; PostgreSQL
  row-level security evaluated (research page) – not now. Left: the scanner sees only top-level functions in
  `src/services`, follows no calls, counts a guard anywhere in a body, and misses SQL in constants and in the workers
  (`src/delivery.rs`, `src/webhooks.rs`, `src/assistant.rs`)
- [x] Item search with a format name (#316): the candidate branches were already index-backed (trigram and GIN
  indexes, `TEXT_CANDIDATES`); a query that names a file format now checks the format of the latest revision's files
  before the text conditions, same rows and total (`tests/search_listing.rs`)
- [x] Items without a project group (#310): new items and moves need a group, administrators see the count with a
  link on *Project groups*, the permissions guide warns; pinned by `tests/ungrouped_items.rs`
- [x] **Backup / restore** proofed (`tests/backup_proofing.rs`, `tests/backup_errors.rs`): a corrupt or missing vault
  object refuses the backup and nothing is left (two fixes: the backup now checks every object against its name and
  every content the database refers to, and a failed backup removes what it wrote; the manifest is renamed into
  place); a v0.1.0 backup with data restores into an empty database and migrates; a failing `restore --force`
  leaves database and vault untouched; credentials from a fully percent-encoded URL and from `_FILE`; large objects
  travel, the preview cache stays out and a target's cache is left alone; restore into a non-empty database needs
  `--force` (`tests/backup_restore.rs`)
- [x] **Atomic processes** proofed (`tests/atomic_processes.rs`): a trigger in the test database makes one step fail
  – with an error or by ending the connection (`pg_terminate_backend`) – and nothing is left (rows, counters, audit,
  notifications, webhook deliveries, check-out, review decision, visibility) for check-in, change order release,
  *Replace in assemblies*, Save As with files and BOM, chunked upload `finish` (repeatable afterwards) and the
  restricted-group visibility switch; two check-ins, two releases, two replacements and parallel numbering (also the
  same explicit number) give one winner and a 409. No atomicity bug found; a mutation check (check-in split into two
  transactions) makes the tests fail
- [x] **Migrations** proofed (`tests/migrations.rs`): numbering without duplicates and only the known gap (0015);
  every migration applied one at a time on an empty database, each step a version to upgrade from, ending at the
  schema of a fresh `migrate` (columns with type, nullability and default, constraints, indexes, triggers,
  functions); twice is a no-op; a changed checksum is refused unless in `db::EDITED_BEFORE_RELEASE`; a failed
  migration blocks the upgrade; a database of the published v0.1.0 (tag at `439724a`: 0001–0014, 0016–0031) with
  data (`tests/fixtures/migrations/v0.1.0-seed.sql` and `v0.1.0-seed-0021-0031.sql`) upgrades without loss – every
  table and every enum value of the schema in the seed (the test reads the CHECK lists and fails on an unused
  value), same row counts, same values in the old columns, every constraint validated and every CHECK true for
  every row, the API reads the old data; the same for a build of the first `v0.1.0` tag (`6f68f9a`, 0021 applied
  after 0022); the backup of a published-v0.1.0 database restores and migrates. The release lists
  (`tests/common/releases.rs`) are checked against `git ls-tree` of the tag commits where the clone has them. Mutation
  checks: a later migration that deletes rows, or that narrows `items.classification` (only the published start
  has such rows), makes the upgrade test fail
- [x] Desktop Get: resume a single large file half-way – the server answers `Range` / `If-Range` on file downloads
  (ETag = SHA-256, 206 / 416, `src/httprange.rs`); the desktop keeps the bytes received in
  `<name>.<sha>.teamcraft-download`, asks only for the rest and checks the SHA-256 of the whole file before the rename
  (`desktop/src/resume.rs`)
- [x] Tests across the feature list: functional and semantic unit and integration tests per feature (#65, two audit
  test expectations fixed in #67)
- [x] Release pipeline: Flatpak bundles (x86_64, aarch64), desktop installers for Windows ARM64, portable Windows
  zips (x64, arm64), no macOS server binary (#66); first pre-release v0.1.0 with explicit file modes (#49)
- [x] README *What works* as a concise feature list (#64)
- [x] Light and dark web and desktop design (#51, review fixes #53)
- [x] Read access control: restricted project groups on every read path (#52, review fixes #55)
- [x] Event webhooks: signed JSON with outbox, retries and SSRF guard (#46)
- [x] Folder import: items no longer stay in "My check-outs" – every item is checked in right after its files,
  assemblies are checked out once more for their BOM lines and always checked in again, and a run releases the
  check-outs an earlier, interrupted run of the same folder left behind
- [x] Desktop: project groups load again on *Home*, *Refresh* and in the dialogs; the import log is kept per project
  group, so the same folder can be imported into a second group (#58)
- [x] Bulk action "Check in all my check-outs" (desktop and web) – `POST /api/v1/worklist/checkin-all`
- [x] Desktop: cancel long operations (check-in upload, Pack and Go) half-way – *Cancel* in the check-in dialog stops
  before the next STEP export, between two chunks (upload sessions discarded, not resumable after a cancel) or
  half-way through the streamed multipart request: nothing stored, still checked out; Pack and Go has a progress
  dialog with *Cancel* (also while the server packs) and never leaves a half ZIP (`desktop/src/abortable.rs`)
- [x] SOLIDWORKS 2015+ files: preview image and component tree from the compressed sections (`src/swpart.rs`);
  `teamcraft rescan-references` updates assemblies stored before
- [x] NX `.prt` detection and the reference scan of an assembly verified with the NIST NX 1980 files
- [x] New item with files right away (web form and desktop dialog)
- [x] Previews of Inventor and Solid Edge files: embedded preview image on the server, STEP export through the user's
  own CAD installation in the desktop app – [docs/src/research/cad-previews.md](src/research/cad-previews.md)
- [x] Desktop: import of a CAD folder tree as items with files and BOM lines from the assembly references, with
  tutorial (feature 8)
- [x] Desktop workspace: one folder per project group mirroring the folder structure of the files, read-only files
  until check-out, *Get* of a structure, migration of the old layout; new members get whole project groups at once
- [x] Status per file (up to date, modified, locked, outdated, conflict), check-ins against the base version (409
  instead of overwriting); the desktop asks before opening an outdated, conflicting or foreign-locked file
- [x] STEP assembly import → items + BOM (feature 3c); browser check of `/import` and `/import/{id}` (2026-11-04)
- [x] Desktop: *Import BOM…* (CSV/Excel/ODS, STEP assembly) on a checked-out revision (*Structure* tab, *More* menu)
  and *Tools → Import BOM as New Assembly…*: native file dialog, dry run with counts, notes and the first lines,
  then the import through the server's BOM import (`desktop/src/bomimport.rs`, tested with a fake server)
- [x] 3D preview of real-world STEP files: own Part 21 pre-reader, face-by-face fallback, AP242 tessellated geometry,
  "partial preview: N of M faces"
- [x] Configurable numbering schemes per project group with preview (feature 4)
- [x] Custom attributes per item type (text, number, yes/no, choice list; versioned per revision), classification
  in-house/purchased/standard part, attribute search in the item list, REST API, saved searches and MCP (feature 5)
- [x] BOM import fills the classification (*BOM structure* / procurement column: Purchased, Kaufteil, Content Center …)
  and custom attributes (columns named like an attribute) of new items; values that do not fit are skipped with a
  warning (feature 5, second part)
- [x] Item copy ("Save as" with files and BOM), supersede/replace, alternate parts and multi-level where-used in API,
  MCP
  and web UI (feature 6) – alternates (two-way or one-way) and supersession per item, *Replace in assemblies* from the
  where-used page with a preview (in-work parents changed, released ones listed for a new revision), migration 0030
- [x] BOM comparison between revisions with Excel export, single level and over all levels (feature 7)
- [x] Chunked uploads from the web UI: `static/app.js` sends files above 32 MiB of the attach and check-in forms
  (revision page, vault explorer) in chunks to `/uploads` (the same sessions, signed in with the session cookie and
  covered by the same-origin check, `src/web/uploads.rs`), retries a dropped chunk, resumes after a reload when the
  same file is chosen again, and *Cancel upload* removes the sessions (tested in `tests/uploads.rs` and in Chromium,
  2026-11-05)
- [x] Engineering change requests before the change order (web, API, desktop, attachments, triage, *Create change
  order*); MCP tools `create_change_request`, `comment_change_request` and the `triage_requests` prompt
- [x] Change requests: e-mail digest of the new requests waiting for triage per project group – to its CAD editors
  every `TEAMCRAFT_REQUEST_DIGEST_HOURS` (default 24), muted per user like every kind (`request_digest`), only when
  something new came in, no second digest of a period after a restart (`request_digests`, migration 0035), checked
  again at sending time (restricted groups); tested in `tests/request_digests.rs` with a recording mailer
- [x] Simulation management v1 (item type `simulation`, basis links, out-of-date detection, result values, import,
  comparison, result file formats) and the 3D preview of VTK and CalculiX results (#43)
- [x] Chunked resumable uploads in the API and the desktop app (feature 9, part)
- [x] Backup/restore CLI (`teamcraft backup`, `teamcraft restore`), tested end to end with the real PostgreSQL client
  tools in `tests/backup_restore.rs` (CI, PostgreSQL 16 and 18)
- [x] README screenshots of the web pages, captured in CI by `scripts/screenshots.sh`
- [x] GitHub Pages for the docs; CI runs (`ci.yml`, `docs.yml`, `desktop.yml`) incl. the macOS and Windows builds
- [x] Openly licensed CAD test files in `tests/fixtures/cad` (NIST), checked by `tests/cad_fixtures.rs`

The history up to the open-source release is squashed into the first commit
`bac82b4`; later work has its own commits.

| #  | Feature                                                                                                                                                               | Commit               |
|----|-----------------------------------------------------------------------------------------------------------------------------------------------------------------------|----------------------|
| –  | File formats of all common CAD programs                                                                                                                               | `bac82b4`            |
| 1  | Assembly/reference tracking with change propagation                                                                                                                   | `bac82b4`            |
| 2  | Notifications: bell, page, API, e-mail (SMTP), Mattermost, watch lists, per-user opt-out, desktop                                                                     | `bac82b4`            |
| 3a | Pack and Go ZIP (files + `bom.csv` + `manifest.json`), STL export from the 3D viewer                                                                                  | `bac82b4`            |
| –  | Open-source release: pure-Rust 3D preview (`src/mesh.rs`, truck for STEP), 130+ formats, vendor-neutral, no GitLab, self-service project groups                       | `bac82b4`            |
| –  | Vault explorer (`/vault`), immediate cancel buttons, upload progress with cancel, no start-up hangs                                                                   | `bac82b4`            |
| –  | First start without configuration (create the administrator in the browser)                                                                                           | `bac82b4`            |
| –  | mdBook docs with Doxygen-style theme + rustdoc on GitHub Pages, `platforms/` guides, GitHub CI, new README                                                            | `bac82b4`            |
| 3b | CSV/Excel BOM import: reader (`src/bomtable.rs`), service (`src/services/imports.rs`), web UI (upload → preview → import), REST API, unit and integration tests, docs | `bac82b4`            |
| –  | Linux packages: AUR (server, desktop), snap (server), Flatpak (desktop)                                                                                               | `3632c0e`            |
| –  | Docs in the Doxygen layout with a high-contrast colour scheme                                                                                                         | `e4d29d4`            |
| –  | New item together with its files (web form and desktop dialog)                                                                                                        | `56c6da2`            |
| –  | Preview images of native Inventor, Solid Edge and SolidWorks files                                                                                                    | `457e03d`            |
| –  | Desktop: one workspace folder per project group; import of existing CAD folders                                                                                       | `8bf8e65`, `9557ffa` |
| –  | Skins without distribution logos                                                                                                                                      | `099737e`            |
| –  | Common PLM working features: favorites, saved searches, Save As, BOM comparison                                                                                       | `9289aa4`            |
| –  | Release readiness of change orders: unreleased BOM children and references block the submit, *Add all* (web, API, desktop)                                            | `5c5b3fd`            |
| –  | Work-in-progress / no-warranty notices (README, docs, web footer, desktop), `CONTRIBUTING.md`, `SECURITY.md`                                                          | `5c8eff3`            |
| –  | Similar part search by 3D shape signature                                                                                                                             | `03f94dd`            |
| –  | Simulation results in the 3D viewer (VTK, VTU/VTP, CalculiX FRD)                                                                                                      | `0c07a24`            |
| –  | Read access control: restricted project groups                                                                                                                        | `97423bd`, `11127fd` |
| 9  | Backup/restore end to end with the real PostgreSQL client tools                                                                                                       | `995c597`            |
| –  | Desktop: project groups load again; import log per project group                                                                                                      | `8a4b4ca`            |
| 6  | Supersede, replace and alternate parts; multi-level where-used in the web UI                                                                                          | `1274148`            |
| –  | Desktop: cancel the check-in upload and Pack and Go half-way                                                                                                          | `9ba6e52`            |
| 9  | Web UI: chunked, resumable uploads of large files                                                                                                                     | `671f277`            |
| 3b | Desktop: *Import BOM…* from CSV/Excel or a STEP assembly                                                                                                              | `c7a2592`            |
| –  | README feature list; release: Flatpak, Windows ARM64, portable Windows, no macOS server                                                                               | `bb649bf`, `a873920` |
| –  | Tests: functional and semantic coverage across the feature list                                                                                                       | `f8f5322`            |

## Details on the open features

### 3b – CSV/Excel BOM import, known limitations

Documented in the UI, keep in mind:

- the column recognition is a heuristic built from the documented export layouts; it was **not tested with real
  files** of Inventor, SolidWorks, Solid Edge, Fusion, Creo or NX;
- CATIA V5 *Bill of Material* text exports (one section per sub-assembly plus a *Recapitulation* block) are not
  understood – use a flat or indented export;
- Inventor *Phantom* components are imported as normal sub-assemblies (*Reference* components are skipped);
- the notes (warnings) of an import are shown in the preview only; the audit entry `import.bom` keeps their number,
  not their text.

### 3c – STEP assembly import (done, not tested with real exports)

- `src/stepbom.rs`: own minimal ISO 10303-21 (Part 21) reader for `PRODUCT`,
  `PRODUCT_DEFINITION_FORMATION(_WITH_SPECIFIED_SOURCE)`, `PRODUCT_DEFINITION` and `NEXT_ASSEMBLY_USAGE_OCCURRENCE`
  (quantity = number of occurrences below the same parent), turned into a `BomTable`; the plan/run code of
  `services::imports` is reused unchanged. Web form (`/import`) and REST API (`/bom-imports`, `…/bom/import`) take
  `.step`, `.stp` and `.p21` files up to 200 MiB.
- A new top-level assembly keeps the STEP file (3D preview of the whole assembly). Web uploads are staged in the vault
  (`staged_imports.kind = 'step'`, `sha256`); a discarded upload leaves its blob in the vault.
- Research result: `ruststep` 0.4 (Apache-2.0) rejected as a direct dependency – outdated dependencies (derive_more
  0.99, itertools 0.10, thiserror 1, unmaintained Inflector) and a heavy proc-macro schema layer. `truck-stepio`
  (3D preview) gives the shells but no product structure.
- **Known limitations:** tested with hand-written AP214 structures only, not with real exports of the CAD programs (the
  NIST STEP files in `tests/fixtures/cad` are single parts); complex instances and the quantities of
  `QUANTIFIED_ASSEMBLY_COMPONENT_USAGE` are not read; the geometry of the parts is not split into the new items; a
  STEP file imported *into* a checked-out revision is not attached to it.

### Features 4 to 9 – what is done

4. **Numbering schemes:** one scheme per project group (`projects.number_scheme`, `domain::NumberScheme`) with
   `{PROJECT}`, `{TYPE}`, `{YYYY}`, `{YY}`, `{MM}` and `{SEQ:n}`, preview of the next numbers on the group page and
   via `GET /api/v1/projects/{code}/numbering`; counters are named after the expansion without the sequence.
5. **Custom attributes:** done for items – definitions under *Admin → Attributes* (`attribute_defs`: key, label,
   text/number/yes-no/choice list, unit, item types, order, active), values per revision in `revisions.attributes`
   (JSONB; versioned, copied by revise and *Save as*, part of the full-text search), the classification
   in-house/purchased/standard part as item master data (`items.classification`), filters `class`, `attr` + `value`
   (text contains, yes/no, `12`, `>=10`, `10..20`) in the item list, the REST API, saved searches and the MCP search.
   The BOM import fills both for new items: the *BOM structure* / procurement column (Normal, Purchased,
   Phantom, Kaufteil, Normteil, Content Center …) sets the classification, other columns whose header is the key
   or label of an active attribute fill it (`bomtable` keeps unread columns in `extra_columns`); values that do
   not fit are left out with a warning, existing items stay unchanged, the preview lists the attribute columns and
   the columns that are not imported. Open: attributes per file type.
6. **Item copy** ("Save as" with files and BOM), supersede/replace, alternate parts, multi-level where-used: done.
   Alternates (`item_alternates`, two-way by default) and supersession (`item_supersessions`, one successor, no
   circles) are item-level relations (`services::interchange`); *Replace in assemblies* on `/items/{id}/where-used`
   (and `GET/POST /api/v1/items/{number}/replace`, MCP `replace_preview`) changes the parents whose latest revision
   is in work and not checked out by others, and lists the rest with the reason. Research:
   [supersede-alternates](src/research/supersede-alternates.md). Open: local substitutes per BOM line, a warning
   when a superseded item is added to a BOM in the desktop app.
7. **BOM comparison** with Excel export (`rust_xlsxwriter`, MIT/Apache-2.0): direct lines, and over all levels with a
   revision rule (`depth=all`); the expanded BOM itself exports as Excel too.
8. **Bulk import of a folder tree:** done in the desktop app (*Import CAD Folder…*).
9. **Chunked resumable uploads:** a tus-like protocol of our own without new dependencies (`POST /api/v1/uploads`,
   `PATCH` with `Upload-Offset`, 409 on a wrong offset, `HEAD` to resume, `finish` or the `uploads` field of a
   check-in), chunks staged in `<vault>/uploads/`, expired sessions removed hourly; used by the desktop app and the
   attach
   and check-in forms of the web UI (`/uploads` with the session cookie) for files above 32 MiB; only the *New
   item* form still sends one multipart request. **Backup/restore** with `pg_dump`/`pg_restore`:
   `tests/backup_restore.rs` (backup, restore into a
   fresh database and vault, identical row counts, file download and API token on the restored instance, `--force`,
   atomic failure) runs in CI, and the CLI smoke test runs `teamcraft backup`/`restore`. Found and fixed on the way: a
   percent-encoded password in `TEAMCRAFT_DATABASE_URL` reached `pg_dump` undecoded; a failed `restore --force` left a
   half-replaced database – `pg_restore` now runs with `--single-transaction`.

Rules for all of them: research open source first (licences compatible with MPL-2.0: MIT, Apache-2.0, BSD, ISC, Zlib,
MPL-2.0; LGPL only as a separately loaded component; no GPL/AGPL/SSPL, nothing proprietary), list used projects in the
README licence table, follow the definition of done in `CLAUDE.md`. The docs are live at
<https://warr-ev.github.io/TeamCraft/>.

## Pending verification (2026-11-07)

- The database tests of #122–#126 got their first real runs in CI: #137 and #138 fixed the failures (test bugs, plus
  one desktop bug – a folder import resumed after a lost creation answer re-uploaded files of an item that was already
  checked in). Tick the idempotency key and the upgrade tests above once `main` is green.
- #144 (as-built records, metrics endpoint, desktop notification settings and password change, desktop UI as ES
  modules – the squashed #132, #134, #135, #136, #143): its new database tests (`tests/as_built.rs`,
  `tests/api_password.rs`, `tests/notification_settings_api.rs`, the metrics tests) run for the first time in its CI.
- GA items started but not yet in a pull request (work kept in local worktrees): assistant budget (phase 4, F16),
  scoped tokens (F2), download hardening (F8, F10), retention and cleanup, parser hardening (F11,
  F13, F14), MCP hardening (F15, F17), backup hardening (F19: file modes, signed manifest), OIDC hardening (F6, F7
  session hours – back-channel logout is done),
  OpenAPI description; not
  started: MCP versioning, CLI and configuration freeze, accessibility leftovers, SBOM and attestations, upgrade
  proofs per release, scale targets, JSON logs.
