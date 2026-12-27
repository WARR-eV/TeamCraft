# Upgrading and rolling back

TeamCraft upgrades itself: **the server applies every missing database
migration when it starts** (`teamcraft migrate` does the same without
starting the server; `teamcraft serve --no-migrate` skips it). There is no
downgrade migration. The way back is a **restore of a backup taken before the
upgrade**. Take that backup every time – while TeamCraft is 0.x any release
may contain breaking changes ([How releases are
built](../dev/release-checklist.md#how-releases-are-built)).

## Before the upgrade

1. **Read the release notes** of the GitHub Release you upgrade to, and the
   [breaking changes](#breaking-changes-per-version) below.
2. **Check PostgreSQL.** The server refuses to start on a PostgreSQL older
   than 16 (it names the version it found). Upgrade the database server
   first if needed (`pg_upgrade`, or dump and restore).
3. **Stop the server** so that the backup is one point in time.
4. **Back up database and vault** and keep the directory until the new
   version has proven itself:

   ```sh
   teamcraft backup /srv/backups/before-0.3.0     # db.dump + vault/objects + manifest.json
   ```

   The Docker installation backs up through the database container
   instead ([Install with Docker → Backup and
   restore](docker.md#backup-and-restore)). Details, requirements (`pg_dump` in the server's major version or newer) and
   what the backup
   verifies: [Operations → Backups](operations.md#backups).
5. Optional: `teamcraft vault check --verify-hashes` – a backup stops at a
   corrupt or missing blob anyway, this finds it earlier.

## Upgrade

| Installation        | How                                                                                                             |
|---------------------|-----------------------------------------------------------------------------------------------------------------|
| Docker installation | run the installer again (`… \| bash`, or `-s -- --version X.Y.Z`); see [Install with Docker](docker.md#upgrade) |
| Binary              | replace the `teamcraft` binary and start it                                                                     |
| From source         | `git pull`, `cargo run --release`                                                                               |

On start the server

* waits for PostgreSQL, checks its version, then runs the migrations in
  order. **Every migration runs in its own transaction**: if one fails, it is
  rolled back completely, nothing of it stays (no half-added column, no
  half-converted rows), the server does not start, and the log names the
  migration. A database that is several versions behind applies all missing
  migrations one after the other, in one start; a migration that is missing *below* the newest applied one (as 0021 on a
  database that already has
    0022) is applied too.
* does **not** touch rows of tables that are only extended: new columns get a
  default, new tables start empty.
* afterwards runs the background scans of the current version (for example
  reading the export names of STEP files, migration 0036). They fill in
  derived data and can be interrupted and repeated; the web interface is
  usable meanwhile.

If a migration fails, fix the cause named in the log (disk full, a missing
permission, a database edited by hand) and start again – the migrations that
succeeded are not repeated. If you cannot fix it, [roll back](#rolling-back).

### Refusals that protect the data

* **A changed migration is refused.** The checksum of every applied
  migration is stored. If the text of an applied migration differs from the
  stored checksum, start-up stops with "was previously applied but has been
  modified". Only five migrations that were edited before the first release (0002, 0003, 0005, 0011, 0012; comments and
  seed data only) are accepted
  with the new text. Never edit a migration of a database you keep.
* **A half-applied migration is refused** (`success = false` in
  `_sqlx_migrations`, which normal operation never leaves behind).
* **An older server refuses a newer database.** If the database has
  migrations the binary does not know, start-up stops with "migration N was
  previously applied but is missing in the resolved migrations". Starting the
  old binary again after an upgrade therefore does not work: restore the
  backup first.

## After the upgrade

* `curl -s http://localhost:8080/healthz` and `/readyz` answer `ok`
  (`teamcraft healthcheck` does the same for a container).
* Sign in, open an item with files and a BOM, open a change order.
* Optional: `teamcraft vault check` – every file the database refers to is in
  the vault.
* Read the log of the first minutes: the start-up scans (file formats, CAD
  file references) log how many files they handled, or a warning if they
  failed; they run in the background and do not stop the server.

Keep the backup for a while: the upgrade is only reversible by restore while
the database has not been written to by users – everything entered after the
upgrade is lost by a rollback (the vault keeps the new files, which is
harmless: it is append-only and content-addressed).

## Rolling back

A rollback is a restore of the backup into a **fresh, empty database**,
followed by starting the **old** version:

```sh
# as the PostgreSQL superuser
createdb -O teamcraft teamcraft_old
# the server is stopped; point TEAMCRAFT_DATABASE_URL at teamcraft_old, then
teamcraft restore /srv/backups/before-0.3.0
# start the old binary or image
```

* The restored database has exactly the migrations of the backup. The old
  version starts on it. Starting the *new* version on it again applies the
  newer migrations again (tested: a backup taken before the newest
  migrations is restored and migrated without loss).
* `teamcraft restore` verifies the manifest, the checksum of `db.dump`
  and every vault object first; a damaged backup is refused before the
  database is touched, and `pg_restore` runs in one transaction, so a failing
  restore leaves the database unchanged.
* Restoring over the **already upgraded** database needs `--force`.
  It replaces the tables contained in the backup but not tables of the newer
  version. When such a table depends on a restored one (a foreign key), the
  restore fails as a whole and changes nothing; where it does not fail, the
  newer tables stay while the migration table says they were never created,
  and the next upgrade stops with "relation already exists". Use a fresh
  database.
* Sessions and API tokens are part of the database: they are as old as the
  backup.
* Configuration and secrets are not part of the backup. Keep the
  configuration of the old version next to the backup.

## Mattermost: switch from the webhook to a bot

Mattermost notifications are now direct messages of a bot account (`TEAMCRAFT_MATTERMOST_URL` and
`TEAMCRAFT_MATTERMOST_BOT_TOKEN`, see
[Configuration](configuration.md#mattermost-a-bot-account-for-direct-messages)).
An installation with only `TEAMCRAFT_MATTERMOST_WEBHOOK` keeps working, but
logs a deprecation warning at start-up and the account page says so; the
webhook mode will be removed in a later version. To switch:

1. Create the bot account and its token in Mattermost.
2. Set `TEAMCRAFT_MATTERMOST_URL` and `TEAMCRAFT_MATTERMOST_BOT_TOKEN`
   (or `…_FILE`); remove `TEAMCRAFT_MATTERMOST_WEBHOOK` and
   `TEAMCRAFT_MATTERMOST_DIRECT`. The bot wins when both are set.
3. Restart and send a test notification from *Account → Notifications*.

Differences users notice: nothing is posted into the channel any more, the
messages come from the *TeamCraft* bot, and notifications about restricted
project groups carry their full text (unless the group switched notification
content off). A wrong Mattermost username now shows as a failed delivery
with a reason instead of a post that vanishes. No database change is needed.
`MATTERMOST_ERROR_WEBHOOK` is not affected.

## Breaking changes per version

What changed in each version is in
[`CHANGELOG.md`](https://github.com/WARR-eV/TeamCraft/blob/main/CHANGELOG.md)
and the notes of its GitHub Release. What the database upgrade itself does,
per released version (a migration is additive unless it says otherwise; a
last row `main` lists what is not released yet, when there is any):

| Upgrade         | Migrations  | What changes                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
|-----------------|-------------|-----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|
| v0.1.0 → v0.2.0 | 0032 – 0035 | New tables for the assistant conversation (0032), result templates and a `source` column (0033), result proposals (0034) and request digests (0035). 0035 replaces the CHECK constraint of notification kinds with a longer list (adds `request_digest`). No data is converted or removed.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| v0.2.0 → v0.2.5 | 0036 – 0039 | `file_versions.export_name` and `export_name_scanned` (default FALSE; the start-up scan reads the STEP header of the stored files once) (0036); new tables for idempotency keys of item creation (0037), custom logos (0038) and as-built records with their deviations (0039). 0039 replaces the CHECK constraint of item types with a longer list (adds `as_built`). No data is converted or removed.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| v0.2.5 → v0.2.6 | 0040 – 0061 | New tables and columns for review policies, review rounds, need-to-know policies with elevations, interface switches and the read log, access reviews, token scopes, file retention, item owners, solver summaries, branding names, storage quotas, 3D notes and change order line actions. Data is filled in, not removed: 0040 replaces the CHECK constraint of result template methods (adds `table`); 0041 sets `changes.submitted_by` to the author of submitted changes; 0042 turns the new four-eyes check off for changes already in review; 0044 keeps elevations of deleted users (copies the username, `user_id` may be NULL); 0045 lets upload sessions exist without a revision; 0050 sets `items.owner_id` to the creator; 0059 validates the solver summary CHECK of 0049; 0060 adds `users.preferred_cad` (default empty = show all); 0061 adds the tables `materials`, `revision_mass` and `file_mass_settings` for the mass properties. |
| v0.2.6 → v0.2.7 | none        | No migration: nothing changes in the database. New settings: `TEAMCRAFT_MATTERMOST_URL` and `TEAMCRAFT_MATTERMOST_BOT_TOKEN` (optional, see below).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| v0.2.7 → v0.2.8 | 0062 – 0071 | New columns for the review rules (0062), sign-off of review decisions (0063: `sessions.reauth_at`, `change_reviews.sign_off_method`, …), instance counts of CAD references (0064, 0065), access review intervals (0067), membership conditions (0068), manager gap alerts (0069), *member until* (0070: `project_members.expires_at`) and the identity provider's back-channel logout (0071: `users.idp_logout_at`). Data is converted, not lost: 0064 and 0065 delete the stored references of the current NX part, SOLIDWORKS assembly and referencing STEP file versions and mark them unscanned, so the start-up scan reads them again with their instance counts; 0066 replaces the CHECK constraints of the read log's channel (adds `mcp`, `assistant`, `desktop`) and kind (adds `workset`). New optional settings: `TEAMCRAFT_APPROVAL_REAUTH`, `TEAMCRAFT_OIDC_TOKEN_IDLE_DAYS`. |
| v0.2.8 → v0.2.9 | none | No migration: nothing changes in the database (a fix of the Windows installer with local server). |
| v0.2.9 → v0.2.10 | 0073 – 0074 | 0073 composes decomposed (Unicode NFD) file, folder, reference and item names to NFC – names change only in their encoding, nothing is removed; a version that lists a reference in both forms keeps one row. 0074 adds `projects.default_cad` and `projects.default_cad_version` (default empty = no default CAD program). |
| v0.2.10 → v0.2.11 | 0075 – 0076 | 0075 adds `items.folder` (default empty = the top of the project group, what every existing item had): the folder of an item, where file-less items are listed and new files without a folder go. 0076 adds `upload_sessions.refuse_clash` and `upload_sessions.refuse_same_name` (default false = no guard, what every existing session gets): the duplicate guard of chunked uploads. |
| v0.2.11 → v0.2.12 | 0077 | 0077 adds `usage_reports` (anonymous daily counts of the desktop apps, #383). Security fixes that change behaviour: **client address** – `X-Forwarded-For` is read only from `TEAMCRAFT_TRUSTED_PROXIES` (default loopback); a proxy on another computer must be listed, or every user seems to come from the proxy (one sign-in counter for all). The Docker install writes the value into `.env` when `install.sh` runs again. **Single sign-on** – the issuer and the provider's endpoints must be `https://` (plain HTTP only on loopback; the server refuses to start with an `http://` issuer), and ID tokens must carry a valid signature from the provider's `jwks_uri`, which the server must be able to reach. **Malware scan** – with `TEAMCRAFT_CLAMD_ADDR`, files above `TEAMCRAFT_CLAMD_MAX_MB` are refused (413); `TEAMCRAFT_CLAMD_OVERSIZE=store` keeps the old behaviour. |
| v0.2.12 → v0.2.13 | 0078 | 0078 adds `file_versions.properties` (JSONB, default `{}` = no properties, what every existing version gets): the properties read from a file version – for SolidCraft designs the known text keys of their metadata (#367). |
| v0.2.13 → v0.2.14 | none | No migration: nothing changes in the database and no setting is new. The desktop app finds releases again (#493) – older apps never offered an update, so install 0.2.14 by hand once; the API sends `checked_out_by` (the lock holder's user id) with folder entries and structure nodes and `has_checked_in` in `GET /api/v1/worklist`, both added fields. Mixed versions: 0.2.13 apps work against this server, but their impact analysis shows one link per dependent and no longer lists the change's own revisions. A 0.2.14 app against a 0.2.13 server recognises own locks by display name and may show the first-start wizard again on a new computer (CHANGELOG, *Mixed versions*). |
| v0.2.14 → v0.2.15 | none | No migration: nothing changes in the database and no setting is new. The REST API only gains fields and routes: `GET /api/v1/activity` (the recent activity the caller may see, with `exclude_self=`, `include=` and `exclude=`), `user_display_name` on audit entries. The desktop app 0.2.15 shows the server's version below its own and creates the new parts of a checked-out assembly before *Check in all*; older desktop apps keep working against this server. Mixed versions: 0.2.14 apps work as before; a 0.2.15 app against a 0.2.14 server works, but Home has no *Recent activity* panel (CHANGELOG, *Mixed versions*). |
| v0.2.15 → v0.2.16 | 0079 | 0079 adds `project_folders`: folders created on purpose in a project group, listed while they are empty. Preview conversions now run one per CPU core but one at a time (at least 1, at most 8; before, a fixed 2). Each conversion may use up to `TEAMCRAFT_PREVIEW_MAX_MEMORY_MB`, so a server short of memory sets the new `TEAMCRAFT_PREVIEW_PARALLEL=2` to keep the old load. Preview meshes are sent gzip-compressed to clients that accept it. The REST API only gains routes: `GET/POST/DELETE /api/v1/projects/{code}/folders`, `GET …/size`, `GET …/cad-setup`. Mixed versions: 0.2.15 apps work as before and list the created empty folders with 0 files. A 0.2.16 app against a 0.2.15 server works, but without the size line, the CAD setup list and the empty-folder suggestions (CHANGELOG, *Mixed versions*). |
| v0.2.16 → v0.2.17 | none | No migration: nothing changes in the database and no setting is new. The search field suggests items as you type and forgives typing errors through pg_trgm word similarity on the existing trigram indexes (#583); the REST API only gains fields: `similar` and `thumbnail_sha256` on `GET /api/v1/items/suggest` rows, `similar` in `GET /api/v1/items` when a plain text search found nothing. No macOS installer in this release (paused, no macOS runner); 0.2.16 has its tag and image but no GitHub Release. Mixed versions: an older app works without the live suggestions; the new app on an older server gets unranked suggestions without similar items. |
| v0.2.17 → v0.2.18 | 0080 | 0080 adds the CAD archive: `items.archived_at`, `archived_by`, `archive_reason` (every existing item stays unarchived: `archived_at` NULL, reason empty) and the table `archive_requests` (trash requests, one open request per item). No data is converted or removed. The REST API gains routes (`GET /items/{number}/archive`, `POST /items/{number}/trash`, `POST /items/{number}/restore`, `GET /archive/requests`, `POST /archive/requests/{id}/decide`, `…/withdraw`, `POST /archive/lookup`), the filter `archived=` of `GET /items` and fields; `GET /items`, the suggestions, the file browser and the group size leave archived items out by default. Mixed versions: an older desktop app skips archived items in a group *Get* (the server's list leaves them out) and is refused a check-out of one with the reason; it has no trash button. A new desktop app on an older server has no trash button and no archive sections. |
| v0.2.18 → v0.2.19 | none | No migration: nothing changes in the database and no setting is new. The REST API only gains `POST /api/v1/files/current` (the current version, SHA-256, folder and file name of up to 5000 files the caller may read, #593). Mixed versions: older desktop apps work as before (until they are updated, their *Local changes* can still drop an outdated file at the next scan and show a file moved by someone else as *Not in working folder*); a new desktop app on an older server gets 405 for the new route and works without the version check of every file, and its *Local changes* says how many revisions were not compared yet (CHANGELOG, *Mixed versions*). |
| v0.2.19 → v0.2.20 | 0081 | 0081 adds `audit_log.writer_xid` (`xid8`, the transaction that wrote an entry) and its index, for the live feed (#603). The column is added without a default first, so a large audit log is not rewritten; existing entries keep NULL and are never part of a feed. After a restore of a backup from another database cluster the server clears ids from that cluster's future at start (one line in the log). No setting is new. The REST API gains `GET /api/v1/feed` and `GET /api/v1/feed/stream` (server-sent events); a reverse proxy should not buffer the stream ([Live updates behind a reverse proxy](docker.md#live-updates-behind-a-reverse-proxy)). Mixed versions: an older desktop app follows the server on its timers as before; a new desktop app on an older server does too and looks for the feed again every 5 minutes. |
| v0.2.20 → v0.3.0 | none | No migration: nothing changes in the database and no setting is new. New version numbers: every release now raises the middle number, so 0.3.0 follows 0.2.20 ([support policy](support-policy.md#version-numbers)). The JSON bodies the server reads itself (release a check-out, *Check in all*, file status, upload finish, mark read, change order from a request, MCP) are limited to 1 MiB (413); `GET /api/v1/worklist` gains `thumbnail_file_id` and `thumbnail_sha256` per check-out. Mixed versions: a 0.2 desktop app works against this server but shows the version notice (0.2 and 0.3 differ; it does not block the sign-in); a 0.3 app against a 0.2 server shows the same notice and a type icon instead of each check-out's picture in *Check in all*. |
| v0.3.0 → v0.3.1 | none | No migration and no new setting; server and desktop app are unchanged. A fix of the release workflow: 0.3.0 published its images but no GitHub Release, so 0.3.1 is the first 0.3 version with installers. From 0.2.20, read the row above. Mixed versions: 0.3.0 and 0.3.1 fit each other without a notice. |
| v0.3.1 → v0.3.2 | 0082 – 0084 | 0082 adds `oidc_logout_tokens`: the ids of accepted back-channel logout tokens, kept for a few minutes against replay (#659). Logout tokens without a `jti` are now refused (the OpenID specification requires one), and CAD editors and administrators who cannot see every affected item of a change request can no longer triage or decide it. 0083 adds `users.language` (default `system` = the browser's `Accept-Language`, what every existing user gets): the language of the web UI chosen on the account (#476). `GET /api/v1/me` gains `language`. 0084 marks the stored Inventor assemblies to be read again: the server does that in the background after the start and replaces their CAD references and quantities; BOM lines stay as they are. No setting has to be changed. Every 3D preview is converted once more on its next view. Mixed versions: 0.3.1 and 0.3.2 fit each other without a notice; a 0.3.1 app has no lists of design views and model states, and a 0.3.2 app on a 0.3.1 server lacks what needs the new server. |
| v0.3.2 → v0.4.0 | none | No migration and no new setting; the REST API is the same as in 0.3.2. Only dependencies were updated (MiniJinja 3 for the web pages, zip 9.10 and others). Mixed versions: a 0.3 desktop app works against this server but shows the version notice (0.3 and 0.4 differ; it does not block the sign-in), and a 0.4.0 app against a 0.3 server shows the same notice – upgrade the server first. |

An older published release first needs the steps of the releases between: a
database of the **first v0.1.0 tag** (0001 – 0014, 0016 – 0020, 0022) gets
0021 and 0023 – 0031 first, then the rows above. Of these, the
read-permission migrations 0024 – 0028 change behaviour for everybody:
see [Read permissions → Upgrading](permissions.md#upgrading).

The proof behind these statements is in `tests/migrations.rs` (an empty
database, every migration one at a time, a database of the published v0.1.0 and one of the first v0.1.0 tag, both with data) and
`tests/upgrade_restore.rs` (a seeded database one and several migrations
behind head, a migration that fails and rolls back, an older server on a newer
database, a backup from before the newest migrations restored and migrated, a
damaged backup refused). When a release adds a migration that converts or
removes data, its row in the table above says so before the release.
