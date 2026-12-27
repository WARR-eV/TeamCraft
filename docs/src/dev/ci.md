# Checks, CI and merging

What the maintainers run and what CI checks. The setup and the basic
commands are in the README under
[Development](https://github.com/WARR-eV/TeamCraft#development), the rules
for contributors in
[CONTRIBUTING.md](https://github.com/WARR-eV/TeamCraft/blob/main/CONTRIBUTING.md);
this page is the detail behind both.

## Checks before a pull request

```sh
cargo fmt --all
cargo clippy --all-targets -- -D warnings
cargo test                  # unit tests and end-to-end tests
```

The end-to-end tests in `tests/` create and drop their own temporary
`teamcraft_test_*` databases on the configured server, or on
`TEAMCRAFT_TEST_DATABASE_URL`. Without a reachable database they are
skipped; with `TEAMCRAFT_REQUIRE_DB_TESTS=1` that is a failure. `cargo test
--lib` runs only the unit tests and needs no database. CI runs the tests with
`cargo nextest run`, which enforces the limits in `.config/nextest.toml`: a
unit test fails after **1 second** (slow tests on purpose are listed there
with a reason; database tests get a minute) and is retried twice, so a test
caught by a stalled runner shows up as `FLAKY`. `tests/backup_restore.rs`
also needs `pg_dump` / `pg_restore` on `PATH` (required in CI with
`TEAMCRAFT_REQUIRE_PG_TOOLS=1`).

Each test binary keeps at most 6 test databases open (5 connections each;
`TEAMCRAFT_TEST_DB_SLOTS`); several test runs against one server can still
reach PostgreSQL's `max_connections`, and the harness then waits. A server
whose `lc_messages` is not English sends errors sqlx cannot read –
`lc_messages = 'C'` helps. A failing test prints the server's warnings and
errors (`RUST_LOG` selects more).

| If you changed …                       | also run                                                                                                                         |
|----------------------------------------|----------------------------------------------------------------------------------------------------------------------------------|
| the desktop app                        | `cargo fmt/clippy/test --manifest-path desktop/Cargo.toml`                                                                       |
| the documentation                      | `mdbook build docs` (mdBook 0.5) and `scripts/check-doc-links.sh`                                                                |
| the web UI                             | check the changed pages in a browser (no CSP errors in the console)                                                              |
| the CAD add-ins, `plugins/cad-addins/` | `dotnet test core.tests` and `dotnet build windows` there; after a change of the Inventor shell or the Windows parts, the manual test in `plugins/cad-addins/README.md` on a licensed machine |
| a pure module in `.cargo/mutants.toml` | `cargo mutants -F '^src/<module>\.rs:'` – every missed mutant gets a unit test or a reason ([mutation testing](mutation-testing.md)) |

## What the guard tests check

Several tests read the sources instead of running them, and fail with the
rule that was broken:

* **Architecture guards** (`tests/architecture_guards.rs`, no database):
  `sqlx` in `src/web`, `src/api` or `src/mcp`; a public service function
  that writes without an audit entry (itself or through the services it
  calls – personal data, caches and housekeeping go on its `NOT_AUDITED`
  list with a reason); a service function that queries items, revisions,
  files or a table that copies their content (`COPY_TABLES`: BOM lines,
  references, simulation values, notifications, the logs, assistant threads,
  …) without a visibility guard in its body – one that takes an actor, or one
  without an actor that a handler calls (an `access::*` fragment,
  `ensure_visible`, `ensure_editable` or a guarded getter such as
  `revisions::get` or `files::get_version` – reviewed exceptions are on
  `NOT_GUARDED` with a reason, #312); a template that is not in `TEMPLATES` or not rendered by
  `every_template_renders`; a `TEAMCRAFT_*` variable missing from
  [Configuration](../admin/configuration.md); a language file of the desktop
  Group Policy template whose IDs differ from `en-US`; a desktop policy that
  one of the templates or the deployment guide lacks or adds; an ADMX that
  names an ADMX file it does not use; Group Policy texts that give another
  update check interval than the app.
* **Hidden data:** `tests/no_unchecked_in_handlers.rs` fails when a
  `*_unchecked` getter (for background and system code) is called from
  `src/web`, `src/api` or `src/mcp`. The leak test `tests/read_permissions.rs`
  reads the router sources and exercises every route and MCP tool; a route
  with a new kind of path parameter needs a placeholder rule in its
  `fill()` – a fixture of the hidden group, or a place on its list of ids
  without repository data. It fails for a router built in a file it does not
  read (`the_route_table_reads_every_router`) and for an MCP tool or prompt
  argument the outsiders' probe does not fill or name in
  `MCP_PLAIN_ARGUMENTS` (`every_mcp_argument_has_a_probe_value`, #312).
* **One transaction:** `tests/atomic_processes.rs` puts a trigger on a table
  that makes one step of a multi-step mutation fail (an error or a lost
  connection), and the snapshot before and after must be equal – add a case
  for a new multi-step mutation.
* **Migrations:** `tests/migrations.rs` upgrades a v0.1.0 database with data
  (`tests/fixtures/migrations/v0.1.0-seed.sql`) and fails when a migration
  loses rows, changes old values or narrows a `CHECK` list that old rows
  still use – a new enum value is fine, removing one needs a data migration.
* **Shared UI and design tokens:** see [Shared UI](shared-ui.md#what-ci-checks).

## What CI runs for a change

A job runs only when a file it compiles, tests or reads changed. One table
decides it for the workflows CI, Desktop app, CodeQL and Docs:
`scripts/ci-changes.sh`. Each workflow's `changes` job runs its self-test
first, then compares the pull request with its base (a push to `main` with
the previous `main`, a merge-queue entry with its base) and starts only the
jobs that need it.

| Changed files                                                                                                                                                                                               | Jobs that run                                                                                  |
|-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|------------------------------------------------------------------------------------------------|
| server: `src/`, `tests/`, `migrations/`, `templates/`, `static/`, `shared/`, `vendor/`, `media/logos/`, `media/icons/`, `fuzz/seeds/`, `Cargo.toml`/`Cargo.lock`, `build.rs`, lint and nextest configuration | CI: fmt and clippy, tests on PostgreSQL 16 and 18, Windows build (weekly: also macOS)          |
| the desktop files server tests compare with: `desktop/ui/app.css`, `desktop/ui/index.html`, `desktop/ui/js/{core,settings,shell}.js`, `desktop/src/compat.rs`                                               | the server jobs as well                                                                        |
| `docs/src/`, `deploy/teamcraft.env.example`, `deploy/docker-compose.yml`, `deploy/desktop-policies/`, `packaging/linux/teamcraft.env`, `desktop/src/policy.rs`, `desktop/src/update.rs`                     | CI: *docs and config guards* – `config::tests` and `tests/architecture_guards.rs`, no database |
| `Cargo.toml`/`Cargo.lock`, `desktop/Cargo.*`, `deny.toml`, `vendor/`                                                                                                                                        | CI: `cargo deny` for the lock file concerned                                                   |
| the desktop app's Rust code and configuration, `shared/`, `media/logos/`, `media/icons/`, `tests/fixtures/cad/nist/`, `plugins/cad-addins/protocol/`                                                         | Desktop app: fmt, clippy, tests, build and start-up test on Linux and Windows (weekly: also macOS) |
| `desktop/ui/`, `static/`, `shared/`, `scripts/*.mjs`                                                                                                                                                        | Desktop app: *desktop UI* (syntax, imports, the Node tests)                                    |
| `*.rs` and Cargo files / `*.js`, `*.mjs`, `*.html` / workflows                                                                                                                                              | CodeQL: the Rust / JavaScript / Actions analysis                                               |
| `docs/`, `src/`, the Cargo files                                                                                                                                                                            | Docs: build of the book and the API reference (on `main`: deploy); the links check runs always |

**Documentation only runs nothing.** When every changed file is Markdown
(`*.md` anywhere – the READMEs, `CHANGELOG.md`, the book pages), something
else under `docs/` or `LICENSE`, a pull request (and a merge-queue entry)
runs none of the jobs above – not the guards, not the book build – only the
`changes` jobs, *CI result* and the links check of Docs (seconds, no build).
The guards read the book, so a page that drops a documented setting is
caught by the next code change or the weekly full run. A push of such a
change to `main` still builds and publishes the book. The two plugin
workflows skip Markdown in their folders the same way (`!…/*.md` in their
path filters). As soon as one other file changes, the table above applies
to the whole change.

A change of a workflow runs its own jobs; a change of `scripts/ci-changes.sh`
runs everything. Scheduled runs (CI and Desktop app weekly, CodeQL weekly)
and *Run workflow* run everything, so a file the table misses is caught
within a week. **When a test starts to read a file outside its area, add the
file to the table** (and a line to the self-test). To see what a branch
would run:

```sh
git diff --name-only origin/main... | bash scripts/ci-changes.sh --files
bash scripts/ci-changes.sh --self-test
```

Mutation testing, the release builds, the screenshots, the dependency review
and the two plugin workflows keep their own path filters
(`.github/workflows/mutants.yml`, `release.yml`, `screenshots.yml`,
`dependency-review.yml`; `solidcraft-plugin.yml` for
`plugins/solidcraft/`, `cad-addins.yml` for `plugins/cad-addins/` – the
add-ins' core and Windows parts built and tested with the .NET 8 SDK on
Linux, the Inventor shell not, since CI has no Inventor);
fuzzing and the scale check run on a schedule only.

## Automated security review

Two AI reviewers check pull requests, security first, and read the results
of CodeQL and the dependency review. They add to the
maintainers' review, CodeQL, `cargo deny` and the guard tests; they replace
none of them.

* **CodeRabbit** (GitHub app) reviews every pull request of an outside
  contributor that is not a draft, in short comments (a summary of a few
  bullet points, a few lines per finding, no diagrams). Pull requests of the
  people with write access (`reviews.auto_review.ignore_usernames`, kept in
  step with the collaborators) get no automatic review and no notice: a
  comment `@coderabbitai review` starts one. Settings: `.coderabbit.yaml`.
  Review rules per area:
  `.coderabbit/instructions/` (security first, SQL, assistant and MCP, web
  and API, file readers, outbound requests, desktop and add-ins, CI and
  dependencies). Pre-merge checks, all *warning* for now:
  `.coderabbit/pre-merge-checks/` (no secrets, security guards intact, no
  injection, no prompt injection, no hidden changes, workflows and
  dependencies). Both are Markdown files with front matter
  ([CodeRabbit: instruction and check documents](https://docs.coderabbit.ai/configuration/documents)).
  Scanners run beside it: Gitleaks, TruffleHog, Semgrep, OSV-Scanner,
  actionlint, ShellCheck, Hadolint and Checkov. It waits for the GitHub
  checks and reads their results and logs, so a failing *CodeQL*,
  *Dependency review* or `cargo deny` check is part of its review. A pull
  request from a fork is reviewed with the configuration on `main`, never
  with its own copy, so it cannot add its author to the list. The words
  `@coderabbitai ignore` in a pull request's description skip the automatic
  review, and CodeRabbit has no setting against it: the *CodeRabbit guard*
  check (`.github/workflows/coderabbit-guard.yml`) fails an outside pull
  request whose description holds them, also inside an HTML comment that
  the page does not show. Anyone can talk to CodeRabbit in comments –
  `chat.allow_non_org_members: false` only works for repositories of an
  organisation, and `WARR-eV` is a personal account – so an outsider's
  replies to CodeRabbit do not settle a finding. An outside pull request
  without a CodeRabbit review gets a `@coderabbitai review` from a
  maintainer.
* **Claude security review** (`.github/workflows/security-review.yml`,
  [claude-code-security-review](https://github.com/anthropics/claude-code-security-review))
  runs for pull requests from branches of this
  repository only: GitHub gives fork pull requests no secrets. The project
  rules it adds to its own: `.github/security-scan-instructions.txt`, plus
  the open CodeQL alerts of the pull request and the open Dependabot alerts
  of the dependency files it changes – by number, rule or package and place
  only, and Claude names them by number only, since its comments are
  public. A separate job reads the alerts (it waits up to 25 minutes for the
  CodeQL run of the commit); the job that runs the action – pinned to
  a commit, with the key – can only read the code and comment, never
  read the alerts itself. It needs the repository secret `CLAUDE_API_KEY` – an Anthropic
  API key used for this repository only, with a low monthly spend limit,
  since anyone with write access can read the secret through a workflow.
  Without the secret the job skips its steps and stays green, with a notice.
* **Dependency review** (`.github/workflows/dependency-review.yml`,
  [dependency-review-action](https://github.com/actions/dependency-review-action))
  fails a pull request that adds a dependency with a known vulnerability –
  the GitHub Advisory Database that Dependabot uses. It runs when Cargo
  files, workflows or the add-ins' project files change; licences stay
  `cargo deny`'s job. It needs the dependency graph (*Settings → Code
  security*, on by default for public repositories).

A change to these files changes what the reviewers look for, and both flag
it. Their comments are public: a serious finding moves to a private
advisory ([SECURITY.md](https://github.com/WARR-eV/TeamCraft/blob/main/SECURITY.md)).
Repository settings that go with them: *Actions → General → Require
approval for all external contributors*, and under *Code security* secret
scanning with push protection, Dependabot alerts and private vulnerability
reporting.

## Dependency updates

Dependabot (`.github/dependabot.yml`) proposes updates once a week: the Rust
dependencies of the server (`/`), the desktop app (`/desktop`) and the
SolidCraft plugin (`/plugins/solidcraft`), minor and patch updates grouped
in one pull request, plus the GitHub Actions in one group. A release is
proposed only once it is 5 days old (`cooldown`), so a hijacked or broken
release is usually found and yanked before it can merge itself; security
updates are not held back.

Actions of third parties are pinned to a commit hash with the version as a
comment (`uses: owner/action@<hash> # v2.1.0`): a tag or branch can be moved to
other code, a hash cannot. Only GitHub's own (`actions/*`, `github/*`) use
version tags. A new workflow follows the same rule.

Its pull requests merge themselves (`.github/workflows/dependabot-merge.yml`,
squash merge): when every check on the pull request's latest commit has
passed or was skipped, *CI result* among them. The workflow runs when a
workflow of a Dependabot pull request finishes, and every hour for a check
that finished last (CodeRabbit); it never checks out the pull request's code.
Left to a maintainer: a pull request with a commit by anyone else, a draft,
one with a failing or cancelled check (also an advisory one – re-run it), a
merge conflict (Dependabot rebases its pull request by itself) and possibly
updates of the GitHub Actions, which the workflow token may not be allowed to
merge since they change workflow files. A merge by the workflow token starts
no workflow on `main`: the next push or the weekly run checks that commit.
An update is an outside change like any other – a new release of a crate can
carry a vulnerability or worse; CI, `cargo deny`, CodeQL and the dependency
review are the gate.

## Scale check

After changing queries, indexes or pages that list many rows, run the scale
check: an ignored test that seeds a large synthetic vault (~100k items, ~1M
BOM lines, 2M audit rows; see
[Operations → Scale check](../admin/operations.md#scale-check)) and times the
hot paths through the router.

```sh
docker compose up -d db
cargo test --release --test scale -- --ignored --nocapture
```

The seed (a few minutes, ~1.6 GB) stays in the database `teamcraft_scale`;
`DROP DATABASE teamcraft_scale` starts over. The report lands in
`target/scale-report/` (`report.md`, `plans.md` with the `EXPLAIN (ANALYZE,
BUFFERS)` plans, `results.json`); `TEAMCRAFT_SCALE_BASELINE=<earlier
results.json>` adds a before/after column. On GitHub, run the **Scale check**
workflow by hand (`gh workflow run scale.yml --ref <branch>`) and download the
`scale-report` artifact.

## Merging

* Pull requests are **squash-merged**: each lands on `main` as one commit
  with the pull request's title, whatever its branch history looked like.
* **CI must be green for a merge** (since 2026-12-19). The ruleset *Protect*
  on the default branch requires the check *CI result* and forbids deleting
  `main` and force-pushing to it. Contributors, Dependabot and agents reach
  `main` only with a green *CI result*, a direct push included. The repository
  administrator may bypass the rule for an urgent merge; a bypass skips the
  check, not the tests, so watch CI on `main` afterwards and fix a red run
  before anything else is merged. Before a **release**,
  the other workflows on `main` must pass too (see the
  [Release checklist](release-checklist.md)).
* **CI result** is the one check that sums up the CI workflow: green when
  every job passed or was skipped on purpose (a job runs only for the files
  it checks, see [above](#what-ci-runs-for-a-change)), red when one failed or
  was cancelled. The macOS server build runs only weekly and on *Run
  workflow* and is advisory: GitHub's macOS runners are often unavailable,
  and a job that never got a runner is cancelled – no fault of the code
  (#358); the nightly Release run builds the server for macOS anyway. The
  macOS leg of the Desktop app workflow runs the same way, weekly and on *Run
  workflow* only (since 2026-12-27): it was cancelled after about 15 minutes
  in the queue ("The job was not acquired by Runner of type hosted even after
  multiple attempts") and turned pull requests, commits on `main` and the
  Dependabot merge red. A change to macOS-only code of the app (the
  `target_os = "macos"` parts of `desktop/src`) is therefore checked by the
  next weekly run, or by starting the workflow by hand on its branch
  (`gh workflow run desktop.yml --ref <branch>`). CI
  also runs on `merge_group`, so a merge queue (*Settings → Rules*) tests
  each pull request against the `main` it lands on.
* Security review is strict for contributions from outside the maintainers;
  a pull request that tries to sneak in a vulnerability is closed without
  discussion (CONTRIBUTING.md, *Commits and pull requests*).
