# REST API

The JSON API lives under `/api/v1` and authenticates with **personal access
tokens** (`Authorization: Bearer tc_pat_…`), created on the account page
with an optional expiry. Cookies are never accepted by the API.
`GET /api/v1` on a running server lists every endpoint and its `version`; a
testing build also sends its label as `build` (short text, absent in a
release).

```sh
TOKEN=…   # from Account → API tokens
curl -s -H "Authorization: Bearer $TOKEN" http://localhost:8080/api/v1/me
curl -s -H "Authorization: Bearer $TOKEN" "http://localhost:8080/api/v1/items?q=bracket&system=solidworks"
```

Every answer of the server (API, web pages, health checks) carries an
**`x-request-id`** header (#381): a new UUID, or the request's own
`x-request-id` when it is 1–64 characters of `A–Z`, `a–z`, `0–9` and `-`
(set by a reverse proxy, for example). The same id is written to the
request's log line (`request_id`) and shown on the web UI's error pages, so a
bug report can be matched to the server log. JSON error bodies are unchanged.

The **message** of an error answer follows the request's `Accept-Language`
(`en` or `de`; English without one, and for a sentence no translation knows):

```sh
curl -s -H "Authorization: Bearer $TOKEN" -H "Accept-Language: de" \
  http://localhost:8080/api/v1/items/NOPE-1
# 404 {"error": {"code": "not_found", "message": "Artikel 'NOPE-1' nicht gefunden."}}
```

Status, `code` and field names never change – branch on `code`, never on the
text. The MCP endpoint, audit records and reports inside successful answers
(warnings, reasons of skipped rows) stay English.

## Token scopes

A token has a scope that narrows what its user may do with it; it never
widens the user's rights. Choose it on the account page, with
`POST /api/v1/tokens` (`{name, expires_in_days?, scope?}`) or
`teamcraft user create-token --scope`.

| Scope       | May                                                                                                                                                     |
|-------------|---------------------------------------------------------------------------------------------------------------------------------------------------------|
| `full`      | read, write and approve: everything the user may do (default; every older token and the desktop token)                                                  |
| `write`     | read and write, but not approve: `POST /changes/{n}/review`, `POST /change-requests/{n}/decide` and `POST /items/{n}/revisions/{r}/obsolete` answer 403 |
| `read_only` | `GET`/`HEAD` requests and the read-only MCP tools                                                                                                       |
| `mcp_only`  | only `POST /api/v1/mcp` (all tools)                                                                                                                     |

A refused request answers `403` and changes nothing. A `write` token cannot
create a `full` token. `GET /api/v1/me` shows the `token_scope`. A token
with an idle lifetime (the desktop app's) expires after that many days
without use. With `TEAMCRAFT_OIDC_TOKEN_IDLE_DAYS`, `POST /api/v1/tokens`
gives a single sign-on user a token with that idle lifetime when
`expires_in_days` is missing or longer (the answer's `expires_at` and
`idle_days` show it; the default is 90 days). `TEAMCRAFT_TOKEN_MAX_DAYS`
(default 365, `0` = no limit) shortens a missing or longer
`expires_in_days` of every account to that many days; a value outside 1 to
3650 is still refused (400).

## Read permissions

Every answer contains only what the token's user may read (see
[Read permissions and restricted groups](../admin/permissions.md)):

* An item, revision, file, file version, change order, change request,
  attachment or project group the user may not read answers **404 with the
  same message as an unknown one** (`{"error": {"code": "not_found", …}}`),
  never 403. Lists and their `total` leave such objects out.
* Rows that link a visible object to a hidden item are **placeholders**:
  `"restricted": true`, the identity fields (number, name, type, revision,
  state) empty and the ids the nil UUID; structural fields (find number,
  quantity, kind of a reference, role of a simulation basis) stay. Notes
  are emptied (they describe the hidden item), a hidden simulation basis
  has `out_of_date: null`, and placeholders come after the visible rows of
  their kind. This applies to BOM lines and trees, item references,
  simulation bases, change order and change request items and readiness
  blockers and warnings; impacts get `"source_restricted": true` with the
  source removed. The releasing change order of an impact (`change_id`, `change_number`) is left out, and another open
  change in
  readiness (`other_change`) reads "another open change order", when the
  user may not see that change.
* Creating an item whose generated number is already held by an item the
  user cannot see answers 409 ("already in use; change the scheme or enter
  a number") instead of skipping to the next number.
* Expanded BOMs (`?expand=true`) carry `restricted_lines` and
  `rollup_incomplete`; a working set carries `restricted_lines`; the Pack and
  Go `manifest.json` carries `restricted_lines`.
* Lists that leave entries out say how many: `where-used`,
  `/items/{number}/simulations` and `/changes/{number}/impact` return the
  usual array plus the header `x-hidden-count`; the revision answer has
  `hidden_changes`, references have `hidden_incoming`, a change request
  has `hidden_changes`. CAD file-name matches (`file_referrers`) in groups
  the user cannot see are left out without a count.
* `GET /api/v1/me` lists the user's own memberships in `projects` and,
  in `restricted_projects`, those of them that are restricted, and in
  `managed_projects` the groups the user manages (administrators manage
  every group without being listed; #428). It never
  names groups the user is not a member of. `auth_source` is `local` or
  `oidc`; only local accounts have a password to change.
  `preferred_cad` is the user's preferred CAD program (a format family such
  as `nx` or `solidworks`, `""` = all alike; set on the account page). File
  lists are never filtered by it – each file's `format_info.family` names
  its family (`null` for neutral formats), and clients group by it.
  `language` is the language of the web UI chosen on the account: `system`
  (the browser's `Accept-Language`), `en` or `de`.
  `capabilities` says what the server offers: `assistant` (Ask TeamCraft
  is configured), `mcp` and `local_agents` (both `false` when the
  administrator set `TEAMCRAFT_LOCAL_AGENTS=off`: `POST /api/v1/mcp` then
  refuses every token and clients offer no local agent).
* `GET /api/v1/projects` lists only the groups the user may see; projects
  carry `visibility` (`internal` or `restricted`). `POST /api/v1/projects`
  takes an optional `visibility`; `PUT /api/v1/projects/{code}/visibility`
  `{"visibility": "restricted"}` restricts a group (managers of the group
  and admins). `GET`/`PUT /api/v1/projects/{code}/policy`
  (`{"admin_read": "implicit"|"with_reason"|"none"}`, managers and admins)
  read and set how administrators read a restricted group;
  `POST /api/v1/projects/{code}/elevations` `{"reason"}` (admins, policy
  `with_reason`) opens 60 minutes of access, `DELETE` on it ends it.;
  `GET /api/v1/projects/{code}/access-review` (`?format=csv`) is the access report of a
  restricted group, `POST` confirms the review `{"note"}`, `GET …/access-review/{id}` is the
  member list at that review (managers and admins). See
  [Read permissions](../admin/permissions.md#need-to-know-administrator-access).

## Creating items, safely repeated

For a simulation, `POST /items` also takes `basis: {item, revision?, role?}`
(role `geometry` by default, `mesh`, `material`, `load_case`, `other`): the item
is created with the basis link in one transaction, `name` and `description`
default from the basis and the current version of its STEP (else first CAD) file
is pinned. A hidden or unknown basis is 404, an invalid role 400, `basis` on
another item type or together with `idempotency_key` 400.

`POST /items` takes `{item_type, name, project, number?, unit?, description?,
material?, mass_kg?, unit_cost?, classification?, attributes?, folder?}` and answers **201** with the new revision `A`
(`item_folder` = the item's folder, see [Working folder](#working-folder-folders-and-the-working-set)). A client
that lost the answer (timeout,
crash) cannot tell whether the item exists. With the optional **`idempotency_key`** (1 to 255 printable ASCII characters
without spaces,
chosen by the client) the request can be repeated safely:

| Request                                  | Answer                                                                                                      |
|------------------------------------------|-------------------------------------------------------------------------------------------------------------|
| first request with a key                 | **201**, the item is created                                                                                |
| same key, same user, same fields again   | **200** with the original item (current state) and the header `Idempotent-Replay: true`; nothing is created |
| same key, same user, any field different | **409**; nothing is created                                                                                 |
| simultaneous identical requests          | exactly one **201**, all others **200** with that item                                                      |
| same key from another user               | independent: keys belong to the user                                                                        |
| invalid key                              | **400**                                                                                                     |

The key is stored in the transaction that creates the item, so a refused
request (403, 409, 400 …) leaves no key behind and may be repeated with the
same key once it is valid. Without a key every request creates an item. The
desktop's *Import CAD Folder…* sends a stable key per source item (group,
folder and item), so a run after a lost answer finds the items it created.

## The check-out / check-in cycle

```sh
API=http://localhost:8080/api/v1; H="Authorization: Bearer $TOKEN"
curl -s -X POST -H "$H" $API/items/PRT-000001/revisions/A/checkout
curl -s -H "$H" -o hub.step $API/files/<file id>/content
# … edit …
curl -s -X POST -H "$H" -F file=@hub.step -F comment="wall 2 → 2.5 mm" \
     $API/items/PRT-000001/revisions/A/checkin          # stores and releases in one step
curl -s -X POST -H "$H" $API/items/PRT-000001/revisions/A/cancel-checkout
# a group manager releasing an active member's lock names a reason (10–500 characters)
curl -s -X POST -H "$H" -H "Content-Type: application/json" \
     -d '{"reason": "Lena is away until March; Tom finishes the bracket."}' \
     $API/items/PRT-000001/revisions/A/cancel-checkout
```

### Updating the BOM from the CAD file at check-in

The multipart field `bom_from_references=true` on `POST …/checkin` (and
`"bom_from_references": true` next to `"check_in": true` in the body of
`POST /uploads/{id}/finish`) also updates the BOM of the revision from the
CAD references of the version being checked in, **in the check-in's
transaction** (#407; the plan of `GET …/bom/from-references`, see the
[structure guide](../guide/structure.md#at-check-in-update-the-bom-from-the-cad-file)):
new children are added, quantities that differ are corrected where the CAD
file counts them (never from an *assumed 1*), circular children are refused,
no line is removed. It is off by default, so clients that do not send it
behave as before; a refused upload (409) changes neither files nor BOM. The
answer adds `bom`:

```sh
curl -s -X POST -H "$H" -F file=@pump.stp -F bom_from_references=true \
     $API/items/ASM-000001/revisions/A/checkin
# {"revision": {…}, "files": […],
#  "bom": {"added": ["PRT-000007"], "updated": ["PRT-000004"], "differs": [], "being_read": false,
#          "kept_not_in_cad": ["PRT-000012"], "not_in_teamcraft": ["Lager.ipt"],
#          "refused": [{"child": "ASM-000002", "reason": "Adding … would create a circular BOM structure."}]}}
```

A part with several lines is never changed at check-in; where it differs it
is listed in `differs`; `being_read` says that no quantity was compared
because a CAD file still waits to be read. `added`, `updated`, `differs`, `kept_not_in_cad`
(lines whose child the CAD files no longer reference – kept) and
`refused[].child` are item numbers,
`not_in_teamcraft` referenced file names. `bom` is `null` without the field
and when the revision has no file whose references describe a structure
(an assembly, an NX part or SolidCraft design with component instances, a
STEP assembly with external part files).

### Checking out several revisions at once

`POST /checkouts` checks out several revisions in one step – the parts of
an assembly a CAD user wants to change in the assembly's context (#415).
Each entry names a revision by `id`, or by `item` and `code` (`latest` = the
newest revision); at most 500 entries, duplicates are answered once.

```sh
curl -s -X POST -H "$H" -H "Content-Type: application/json" \
     -d '{"revisions": [{"item": "PRT-000011", "code": "A"}, {"item": "PRT-000012", "code": "B"}]}' \
     $API/checkouts
```

The answer has **a result per revision**, not all-or-nothing: the revisions
that can be taken are checked out, the others are reported, so one released
part or a part somebody else holds does not stop the rest. It is `200` with
`checked_out`, `refused`, a `summary` sentence and `revisions`, each with
`revision_id`, `item`, `code`, `name`, `ok`, `already` (you held it before:
no change, no audit record), `reason`, `message` and `checked_out_by_name`
(you when `ok`, the holder when `locked`). The reasons:

| `reason`    | Meaning                                                                       |
|-------------|-------------------------------------------------------------------------------|
| `not_found` | Missing, or in a group you may not read – the same answer, without its name; only what you sent (`item` and `code`, or `revision_id` when you sent an id) comes back |
| `released`  | Released or obsolete: revise it first                                         |
| `in_review` | In review: it can be checked out again once the change returns it to in work |
| `locked`    | Checked out by someone else (`checked_out_by_name`)                          |
| `forbidden` | You are not a member of the item's project group                              |

The whole batch is one transaction: the rows are locked in a fixed order
(by id), so two batches over overlapping parts cannot deadlock – the second
waits, then reports what the first took as `locked`; every revision has one
winner. Each revision whose lock changed gets its own `revision.checkout`
audit record. Viewers get `403` for the whole request, more than 500 entries
or an entry without an id or an item and a code `400`. The choice of a server
batch over one `checkout` call per revision: one round trip, one consistent
moment for the whole set, and the per-revision rules stay those of
`revisions::checkout` in one place.

### Concurrency: base versions and file status

A check-in or upload can name the version each file is **based on** in the
multipart field `bases`, a JSON object from file name to the version number (`0` = a new file that must not exist yet)
or the SHA-256 of the content the
client checked out. If a file moved on since (e.g. after an administrator
broke the lock and someone else checked in), the request is refused with **409 Conflict** and nothing is stored;
identical content is never a
conflict, and files without a base are stored as before. Several uploads of
one name in a request (Creo iterations `housing.prt.6`, `housing.prt.7`)
share the base: the first is checked against it, the others build on it.

```sh
curl -s -X POST -H "$H" -F file=@hub.step -F 'bases={"hub.step": 3}' \
     $API/items/PRT-000001/revisions/A/checkin
# 409 {"error": {"code": "conflict", "message": "hub.step changed on the server since you got it: …"}}
```

`GET …/revisions/{code}/file-status` returns every file with its current
`version`, `sha256`, uploader and the lock (`locked_by`, `locked_by_name`,
`locked_at`, `locked_by_me`, `locked_by_other`). `bom_structure` is `true` when a
current file of the revision describes its structure by what the reference
scan stored (an assembly, or an NX part, STEP file or SolidCraft design whose
references carry instance counts) – the desktop app then offers *Update the
BOM from the CAD file* at check-in. When somebody else released *your* check-out of the revision and nobody
has checked it out since,
`released` says so (`by_name`, `at`, `reason` and the `message` *Released by
X; your local changes are kept and need a new check-out.*); otherwise it is
`null`. `POST` the same path with the client's files to get the sync state of
each local copy:

```sh
curl -s -X POST -H "$H" -H 'Content-Type: application/json' \
     -d '{"files": [{"filename": "hub.step", "sha256": "9f86d0…", "base_version": 3}]}' \
     $API/items/PRT-000001/revisions/A/file-status
```

`state` is `up_to_date`, `modified` (the server still has the base),
`outdated` (the local content is an older version – `local_version` says
which), `conflict` (changed locally and on the server since the base), `new`
(only local) or `missing` (only on the server). Without a base, unknown local
content counts as `modified`.

`POST /revisions/stamps` tells **whether open revisions changed** – the
desktop app asks for the stamps of all its open revision tabs in one request
every 20 s while its window is visible, and loads a tab again when its stamp
changed:

```sh
curl -s -X POST -H "$H" -H 'Content-Type: application/json' \
     -d '{"ids": ["0190…", "0190…"]}' $API/revisions/stamps
# {"stamps": [{"id": "0190…", "stamp": "5d41402abc4b2a76b9719d911017c592"}]}
```

A `stamp` is an opaque string (an MD5 today) that changes when the
revision's lock, state or release changes, when a file is added, checked in,
moved, renamed or removed, when a BOM line changes, when the item gets a new
revision or changes the state of one, and when the item is archived or
restored. Change orders and requests are not part of it. Only revisions the
caller may read are answered, ordered by id; unknown ones and those of hidden
project groups are left out (a revision missing from the answer was deleted
or is hidden now). At most 200 ids (400 beyond). Unlike opening a revision,
this is **not logged** in the read log of restricted groups – it shows
nothing of the revision. `GET /items/{number}/revisions/{code}` carries the
same `stamp` (computed before the rest of the answer is read, so a change
during the request makes the next comparison differ instead of being missed).

`POST /files/current` checks **many files for newer versions at once** – the
desktop app sends every file of its working folder with each scan of *Local
changes* (#593) instead of comparing each revision on its own:

```sh
curl -s -X POST -H "$H" -H 'Content-Type: application/json' \
     -d '{"ids": ["0190…", "0190…"]}' $API/files/current
# {"files": [{"id": "0190…", "version": 4, "sha256": "9f86d0…",
#             "folder": "Electronics", "filename": "GCU_Plate.ipt"}]}
```

`files` holds the current `version`, `sha256`, `folder` and `filename` of each
file the caller may read, ordered by id; unknown files and files of hidden
project groups are left out (a hidden file looks like a missing one). At
most 5000 ids per request (400 beyond); the desktop app sends more in
several requests. A local copy whose content is the base the client got
(`sha256` in its state) is **outdated** when the server's `sha256` differs
and its `version` is newer, in **conflict** when the copy was changed as
well. A copy at another place than `folder`/`filename` say was **moved or
renamed** on the server since it was fetched; the desktop app lists it as
*Moved on the server* and its next Get moves the copy there. Read-only, but a
`POST`: `read_only` tokens and the account of a live demo are refused (403)
like every `POST`; the desktop app then compares revision by revision only.

### Live updates: the feed and its event stream

`GET /feed?since=<cursor>` names **what changed since an earlier answer**
(#603). The first call, without `since`, only returns the cursor to start
from; each answer carries the cursor for the next call:

```sh
curl -s -H "$H" $API/feed
# {"cursor": "48211:48213:48211", "reset": false, "subjects": []}
curl -s -H "$H" "$API/feed?since=48211:48213:48211"
# {"cursor": "48230:48230:", "reset": false, "subjects": [
#   {"kind": "revision", "id": "0190…", "actions": ["revision.checkout"],
#    "item_id": "0190…", "item_number": "PRT-000042", "revision_code": "A",
#    "project_code": "ROVER", "number": null,
#    "checked_out_by": "0190…", "checked_out_by_name": "Erika"},
#   {"kind": "change", "id": "0190…", "actions": ["change.submit"],
#    "item_id": null, "item_number": null, "revision_code": null,
#    "project_code": null, "number": "ECO-000007",
#    "checked_out_by": null, "checked_out_by_name": null}]}
```

A **subject** is one thing that changed, once per answer, in the order it
first changed: `kind` is the audit log's entity type (`revision`, `item`,
`change`, `change_request`, `project`; an administrator also sees `user`,
`webhook` and the like), `actions` what happened (at most 10, each once),
`number` the change order's or request's number, for an item or revision
the code of its item's group (`project_code`, `null` outside a group), and
for a revision its item, code and the **current** lock holder. A step of a change order
that gives its revisions another state (submit, withdraw, rejection, reopen, cancel, release) names those
revisions too, each with the change's action, as far as the caller may see their items. The feed never carries an
entry's summary or details, and it follows the audit log's read rules: a
subject of a need-to-know group the caller is not in, a change order or
request the caller may not see, another user's account entries are left
out. Not logged as a read.

The `cursor` is a PostgreSQL snapshot (`xmin:xmax:xip,…`, opaque for
clients): an entry written by a transaction that commits late comes with
the next answer, none comes twice, and a long-running transaction delays
only its own entries. `reset: true` (with no subjects) means *load what you
show once*: the cursor is not a snapshot of this database (another server, a
restored backup), it is older than about 100 000 transactions, or more than
500 entries changed since.

`GET /feed/stream` is an **event stream** (`text/event-stream`, server-sent
events) that tells when to ask the feed:

```text
retry: 5000
event: ready
data: {}

event: change
data: {}

: keep-alive
```

`ready` comes first (ask the feed then: what changed while connecting),
`change` within about a quarter of a second of a commit that wrote an audit
entry anywhere (several close together come as one), a `: keep-alive`
comment every 20 seconds. It carries **no data** – everything comes from the
feed with the caller's rights. A stream ends after about 15 minutes (with a
little jitter) and at a server restart; the client opens it again and asks
the feed with its cursor, so nothing is missed. At most **16 streams per
user** (429 with `Retry-After`) and **2 000 per server instance** (503);
clients then ask the feed on a timer instead. The response carries
`Cache-Control: no-cache` and `X-Accel-Buffering: no`; a reverse proxy must
not buffer it ([Docker installation](../admin/docker.md#live-updates-behind-a-reverse-proxy)).
The desktop app holds one stream while signed in and asks the feed every
10 seconds when the stream cannot be held.

The **web UI** reads the same feed and stream with its cookie session (not
part of `/api/v1`; GET only): `GET /live/feed?since=<cursor>` answers like
`/api/v1/feed` plus `bell` – the unread notification count and the bell's
title and label in the browser's language – with `Cache-Control: no-store`,
and `GET /live/stream` is the event stream above, with the same limits.
`GET /live/matches?page=<path and query>&ids=<item ids>` answers
`{"matches": [<item id>, …]}`: which of the items (at most 50,
comma-separated) the list page `page` – `/items?…` or `/vault?…` as the
browser shows it, nothing else – lists now on that very page, with the
user's read rights and the page's own query (`items::search` with its filters
and page number, the vault folder or search with its limit of 500 rows and
its archived items where the user may show them); a filter the page itself would refuse matches nothing, a hidden group
answers `404`. A list bound to no group asks it for the items the feed named
that it does not show yet. Signed out, all three answer `401` with a JSON
error instead of the sign-in page. Every signed-in page carries the cursor
the server took before it read the page (`<meta name="tc-live">`), so a page
asks from its own state and the user's own action is never reported back as
a change.

### Large files: chunked, resumable uploads

Files of several GB go up in chunks that survive broken connections (similar to the tus protocol;
see [Large files](../guide/vault.md#large-files-chunked-resumable-uploads)):

```sh
SIZE=$(stat -c %s results.op2); SHA=$(sha256sum results.op2 | cut -d' ' -f1)
curl -s -X POST -H "$H" -H 'Content-Type: application/json' \
     -d "{\"item\": \"PRT-000001\", \"revision\": \"A\", \"filename\": \"results.op2\",
          \"size\": $SIZE, \"sha256\": \"$SHA\", \"base\": 3}" $API/uploads
# 201 {"id": "…", "offset": 0, "size": …, "chunk_bytes": 16777216, "location": "/api/v1/uploads/…", …}
split -b 16M -d results.op2 part.; OFFSET=0
for p in part.*; do
  curl -s -X PATCH -H "$H" -H "Upload-Offset: $OFFSET" --data-binary @$p $API/uploads/$ID
  OFFSET=$((OFFSET + $(stat -c %s $p)))
done
curl -sI -H "$H" $API/uploads/$ID                      # Upload-Offset / Upload-Length: where to resume
curl -s -X POST -H "$H" -H 'Content-Type: application/json' \
     -d '{"comment": "run 7", "check_in": true}' $API/uploads/$ID/finish
```

| Request                     | Meaning                                                                                                                                                                                                                                                                                              |
|-----------------------------|------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|
| `POST /uploads`             | `{item, revision, filename, size, sha256?, content_type?, base?, folder?, refuse_clash?, refuse_same_name?}` → **201** with the session (`folder` = place in the project group, see below; omitted = keep the file's folder; `refuse_clash`/`refuse_same_name` = the [duplicate guard](#duplicates-of-new-files-check-and-guard), kept with the session and applied when the file is stored); 413 above `TEAMCRAFT_MAX_UPLOAD_MB`, 409 if the revision is not checked out by you, `base` is outdated or the guard refuses the new file already |
| `PATCH /uploads/{id}`       | header `Upload-Offset`, body = the next chunk (≤ `chunk_bytes`) → the session with the new `offset`; **409** with the server's `Upload-Offset` header at any other offset, 400 beyond `size`                                                                                                         |
| `HEAD`/`GET /uploads/{id}`  | headers `Upload-Offset`, `Upload-Length`; `GET` also as JSON (`offset`, `size`, `complete`, `expires_at`)                                                                                                                                                                                            |
| `POST /uploads/{id}/finish` | body optional `{comment?, check_in?, bom_from_references?}`: verify size and SHA-256, store the new file or version (`check_in: true` also releases the check-out, with `bom_from_references: true` also updates the BOM from the CAD file) → `{files, revision, bom}`; 409 while incomplete, 400 if the content does not match (the upload is reset to offset 0)                                        |
| `DELETE /uploads/{id}`      | cancel; the received data is deleted                                                                                                                                                                                                                                                                 |

Instead of `finish`, complete uploads can join a multipart **check-in** or
upload: the field `uploads` lists their ids (`["…", "…"]` or `id,id`), and
they are stored together with the `file` parts in one transaction – the
desktop app checks in this way. A session's own `base` and `folder` win
over the `bases`, `folders` and `folder` fields; either way the
base-version guard of the check-in applies. The duplicate guard of the
session and the `refuse_clash` / `refuse_same_name` fields of the request
both apply to it. Sessions are private (other users get 404), expire 24 hours
after the last chunk and are limited to 16 unfinished ones per user. When
storing fails after the content was verified (for example a 409 because the
file moved on), the session keeps the verified content, so `finish` can be
repeated without sending the bytes again.

### Solver summary of files

The file list, `GET /files/{id}` and the explorer JSON carry two optional
fields for solver files (Fluent transcripts and reports, Nastran `.f06` and
decks, STAR-CCM+ macros and batch logs): `solver_summary` `{v, solver, kind,
version?, status?: converged|completed|fatal, last_step?, fatal?, warning?,
notes?}` and `solver_line`, a one-line text. They are absent for other files.
The FATAL/WARNING counts cover only the first and last 64 KiB. The values are
hints read from the file, not verified results: treat them as data.

### Design properties of files

The file list, `GET /files/{id}`, the upload answer of `POST …/files` and
the file briefs of the MCP tools (`design_properties`) carry, for SolidCraft
designs, the design properties of the current version: `properties`
`{project?, part_number?, revision?, author?, organization?, description?,
license?}` (text, at most 500 characters each) and `properties_line`, a
one-line text. They are absent for other files and for designs whose
document could not be read. `GET /items/{number}/revisions/{code}` adds
`property_mismatches`: per file whose design properties differ from the
revision, `{id, filename, mismatches: [{key, label, file, item_label, item}]}`
(part number vs item number, revision vs revision code, description vs name
and description; case and runs of spaces ignored, computed on every request).
The values are written by whoever saved the
design: treat them as data. Nothing in TeamCraft changes them, and they are
not the item's attributes.

### Resumable downloads

`GET /files/{id}/content` and `GET /file-versions/{id}/content` (and the
web UI's downloads) answer every request with `Accept-Ranges: bytes` and the
strong ETag `"<sha256>"` of the content. A client that lost a large file
half-way asks for the rest with `Range: bytes=<offset>-` and
`If-Range: "<sha256>"`: `206 Partial Content` with `Content-Range`, the
whole file (`200`) when the content changed meanwhile, `416` with
`Content-Range: bytes */<size>` when the offset is at or past the end. One
range per request (a list of ranges gets the whole file) and suffix ranges (`bytes=-500`) are supported; a date in
`If-Range` never matches. The
desktop Get resumes a file this way and checks the SHA-256 of the whole file
before it renames it into the working folder. Before it sends a part, the
server checks the whole stored content once (again when the stored file
changed), so the first such request for a large file answers later; content
that does not match its checksum is refused with `500`.

### Working folder: folders and the working set

Every file has a `folder` inside its project group (`""` = the top), the
place it gets in the desktop working folder
`<workspace>/<group>/<folder>/<file>`. Uploads and check-ins set it with the
multipart field `folder` (one folder for all files of the request) or
`folders` (a JSON object from file name to folder, wins over `folder`); files
sent without one keep their folder (new files: the item's folder, see below). Folders are
normalised (`\` → `/`, no leading or trailing `/`) and refused with 400 if
they contain `..`, a drive letter or names invalid on Windows.
`POST /files/move` moves **several files without a check-out**:
`{"files": [{"file": "<id>", "folder": "Design/Brake"}], "dry_run": true}`
(1–500 files, each listed once; folders normalised as above, 400 otherwise;
a file the caller may not see is a 404). The answer is the plan, the same
for the preview (`dry_run`) and the move: `lines` (per file `file_id`,
`filename`, `item_number`, `code`, `project_code`, `from`, `to`, `status`
`move` | `unchanged` | `refused`, `reason` of a refusal, `used_by` – up to 10
current files of the group that reference the file's name, as
`ASM-000012/B Frame.iam`), `moving`, `refused`, `new_folders` (`CODE/folder`
the group does not have yet), `items_following` (items whose folder followed
their files) and `applied`. A file is refused when its revision is not the
latest of its item, is not in work, is checked out – by somebody else or
by the caller (the reason then says to move the file in the working folder:
the desktop app's check-in moves it with `PATCH /files/{id}` and `folder`,
which stays allowed inside one's own check-out) – or the caller is no CAD
editor of its group, or when another current file of the
group already has that folder and name (case-insensitive; also another file
of the same request). Without `dry_run` the move is **all or nothing**: one
refused line answers 409 and nothing moves – send the lines the preview
showed as `move`. Each moved file is recorded as `file.folder` in its
revision's history; *Undo* is the same call with the `from` folders. An
item whose latest revision has all its files in one folder afterwards, and
whose own folder was a folder one of them left, gets that folder too
(`item.update`).

`PATCH /files/{id}` with `{"folder": "chassis/brackets"}` moves a file while
you hold the check-out (no new version; recorded in the history);
`{"retention": "latest"}` (or `"all"`) lets the housekeeping remove superseded
versions of that file after a grace period, see
[Data retention](../admin/operations.md#data-retention). File lists
and `file-status` return the `folder`.

A folder can also exist **while it is empty**: `POST /projects/{code}/folders`
with `{"path": "chassis/brackets/new-subassembly"}` creates it (editors of the
group; normalised like the `folder` of an upload; **201** created, **200** it
existed already – as a created folder or as the folder of a file or item;
audited as `folder.create`). It is listed in the file browser like any other
folder, with `files: 0`, until files arrive. `DELETE
/projects/{code}/folders?path=` removes a created folder and the created ones
below it (files are never touched; a folder with files stays listed through
them; `folder.remove`). `GET /projects/{code}/folders` answers `{folders}`:
every folder of the group – of files, of items and the created ones, with the
folders above them, sorted, at most 20 000 – which the desktop app compares
new local folders with.

An **item** has a folder too (`""` = the top): `POST /items` takes it as
`folder`, `PATCH /items/{number}` changes it with
`{"folder": "chassis/brackets"}` (the files keep theirs), and items and
revisions return it (`folder` on the item, `item_folder` on a revision and in
`file-status`). The file browser lists an item without files in that folder,
and a new file whose upload names no folder goes there – so the files of an
item created "in" a folder land there too. It is normalised and refused like
the folder of a file; an idempotent `POST /items` counts it as one of its
fields.

```sh
curl -s -X POST -H "$H" -F file=@bracket.prt -F file=@chassis.asm \
     -F 'folders={"bracket.prt": "chassis/brackets", "chassis.asm": "chassis"}' \
     $API/items/ASM-000001/revisions/A/checkin
```

`GET …/revisions/{code}/workset?rule=latest|released|as_released` is what
the desktop *Get* downloads: the revision, its multi-level BOM under the
rule and the items holding the CAD files those files reference (`references=false` leaves them out), each revision with
`via`
(`root`/`bom`/`reference`), `project_code`, lock (`locked_by_name`,
`locked_by_me`) and its files (`file_id`, `filename`, `folder`, `version`,
`sha256`, `size_bytes`); plus `unresolved` (items without a revision for the
rule), `missing_references` (names not in the vault), `file_count` and
`total_bytes`.

The desktop *Structure* view of the navigator reads one level at a time:
`GET /projects/{code}/structure?limit=&offset=` lists the top-level items of a
group (not archived, and no BOM line of an item of the group that is not
archived uses them) and
`GET …/revisions/{code}/structure?rule=latest|released&limit=` the BOM lines of
one revision. Both answer `{nodes, total}`; a node has `item_number`,
`item_type`, `name`, the revision the rule resolves to (`code`, `state`, both
`null` when there is none, e.g. not released yet), `checked_out_by` (the
holder's user id) and `checked_out_by_name`,
`used_in` (assemblies that use it), `bom_lines` (more than 0 = expandable) and,
for BOM lines, `find_number` and `quantity`. A child in a restricted group the
caller cannot read is a placeholder (`restricted: true`, no identity); hidden
assemblies are not counted in `used_in`.

The desktop file browser (*Home*, *Files*) reads one folder of a group at a
time: `GET /projects/{code}/files?folder=&archived=&limit=&offset=` answers
`{folder, folders, entries, total}` for the folder (`chassis/brackets`; empty
= the top of the group; normalised like the `folder` of an upload). `folders`
are the folders directly below it (`name`, `path` to ask for, `files` = files
in it at any depth, an item without files counted as one; a folder created on
purpose and still empty is listed with `files: 0`). `entries` are its files by name, each with the item it
belongs to: `file_id`, `filename`, `size_bytes`, `format`, `format_label`,
`format_kind` (`part`, `assembly`, `drawing`, …; `null` if unknown),
`item_number`, `item_type`, and `name`, `code`, `state`, `checked_out_by`
(the holder's user id) and `checked_out_by_name` of the item's latest revision – the browser shows the
files of the latest revision of every item. The items without files follow
the files in their own folder (`file_id` and `filename` are `null`; the top of
the group unless the item was given a folder), so every item of the group is
in the browser. `total` counts the entries of the
folder; `limit` is at most 500. `project_folders` names, at the top of the
group only (empty below it), the folders that hold an Inventor project file
(`.ipj`; at most 20, by path, not the top itself) – the desktop suggests them
as the favourite folder Home starts in.

Archived items are left out of the entries and of every count.
`archived=include` adds them for the managers of the group and
administrators; for everybody else it is ignored, not refused, so the answer
says what it holds: `archived_shown` (archived items are included) and
`can_show_archived` (the caller may ask for them in this group). Every entry
has `archived_at` (`null` when the item is not archived); an archived one is
read-only. `project_folders` never comes from an archived item. An older server
sends none of these fields and never lists archived items.

Two read-only summaries of a group, also for the desktop (#422; a hidden
group answers 404, items of hidden groups are never counted):

* `GET /projects/{code}/size` – what a whole-group *Get* copies at most:
  `items` (visible items), `latest_files` and `latest_bytes` (the files of
  their latest revisions), `released_items` (items with a released
  revision), `released_files` and `released_bytes` (the files of their latest
  released revisions). *Get project groups* shows it before it starts.
* `GET /projects/{code}/cad-setup` – what the group keeps for its CAD
  programs: `default_cad` and `default_cad_version` (as on the group),
  `project_files` (every Inventor project file `.ipj` of a latest revision,
  also at the top of the group: `filename`, `folder`, `item_number`, `code`,
  `state`; by folder, at most 50) and `more` (the list was cut). The desktop's
  Projects page shows it to the group's managers.

`POST /worklist/checkin-all` (body optional: `{"revisions": [id, …]}`) checks
in all of my check-outs – or the listed ones – **without new files**, one
transaction and one audit record per revision. The answer lists every
revision with `ok` and `error`, plus `checked_in`, `failed` and a `summary`.
A listed revision I have not checked out is reported once with an error;
ids of revisions that do not exist or that I may not see are left out.

### Duplicates of new files: check and guard

Before TeamCraft Desktop creates an item from a file of the working folder,
it asks what the project group already has (`POST /projects/{code}/file-check`):

```sh
curl -s -X POST -H "$H" -H 'Content-Type: application/json' \
     -d '{"files": [{"folder": "Design/Frame", "filename": "Bracket.ipt", "sha256": "9f86d0…"}]}' \
     $API/projects/ROVER/file-check
# {"files": [{"folder": "Design/Frame", "filename": "Bracket.ipt",
#   "same_place": {"item_number": "PRT-000042", "code": "A", "name": "Bracket"},
#   "same_name": [{"item_number": "PRT-000017", "code": "B", "folder": "Standard parts", "filename": "bracket.ipt"}],
#   "same_content": [{"item_number": "PRT-000031", "code": "A", "folder": "Archive", "filename": "Bracket_old.ipt"}]}]}
```

The request lists 1 to 200 `files` with `folder` (empty, null or absent =
the top of the group), `filename` and `sha256` (64 hexadecimal digits, or
null). The answer has one entry per file, in request order, with the
normalised `folder`, the `filename` as sent (in NFC) and:

| Field          | Meaning                                                                                                                                                  |
|----------------|----------------------------------------------------------------------------------------------------------------------------------------------------------|
| `same_place`   | the item with a current file in that folder with that name: `item_number`, and `code` and `name` of its latest revision; `null` if there is none         |
| `same_name`    | current files of that name in other folders of the group                                                                                                 |
| `same_content` | current files with that SHA-256, the `same_place` file left out; empty without `sha256`                                                                  |

`same_name` and `same_content` hold at most 20 entries each (`item_number`,
`code`, `folder`, `filename`), by folder, file name and item number. Only
**current** files count: the files of the latest revision of every item, as
in the file browser – items in the CAD archive do not count. Folders and names
are compared case-insensitively and in Unicode NFC – the folder normalised like
the `folder` of an upload, the name as an upload would store it. The route only
reads: viewers may call it (with
a token that may send a `POST`; a `read_only` token may not), and a group the
caller cannot read answers 404 like an unknown code. A bad folder, a file name
that is empty, contains `/`, `\` or control characters or is longer than 200
characters, a malformed `sha256`, no file or more than 200 files are a 400.

The check is advice. The binding rule is the **duplicate guard** an upload
can ask for, off by default: the multipart fields `refuse_clash=true` and
`refuse_same_name=true` of `POST …/files` and `POST …/checkin` (they also
cover the chunked sessions listed in the `uploads` field), and the same
fields of `POST /uploads`, which the session keeps until the file is stored
(by `finish` or in the `uploads` field; a duplicate is refused when the
session starts already). With `refuse_clash`, a file that is **new in the
revision** is refused with **409** when another item of the group has a
current file with the same name in the folder the file really gets (the
item's folder when the upload names none):

```text
409 {"error": {"code": "conflict", "message": "Bracket.ipt in Design/Frame already belongs to PRT-000042/A – open that item instead of creating a duplicate. Nothing was stored."}}
```

`refuse_same_name` also refuses the name when it is a current file of
another item in any other folder of the group (CAD programs find referenced
files by name; the message names the item and the folder); it includes
`refuse_clash`. The check runs in the transaction that stores the files,
under a transaction-scoped advisory lock of the group, so of two people
creating the same new file at the same time one gets the 409; nothing of a
refused request is stored. A new version of a file the revision already has
is never refused, items without a group have no guard, and uploads without
the fields are stored as before.

### Dependents to check (impacts)

`GET /worklist` lists the open impacts flat (`impacts`) and grouped by the
dependent revision (`impact_groups`): each group has the dependent (`item_number`, `item_name`, `revision_id`,
`revision_code`,
`revision_state`, `project_id`, `project_code`), `latest_at` and its
`impacts`, ordered by source item number. Groups are ordered by their newest
impact. Impacts on items in the CAD archive are left out until the item is restored.

`GET /worklist` also says whether the caller has ever stored a file version
on this server (`has_checked_in`: a check-in or an upload) – the desktop app
does not offer *Getting started* to a user who already worked here.

Each row of `checkouts` carries the main thumbnail of the revision when it has
one (`thumbnail_file_id`, `thumbnail_sha256` – the same fields and rule as the
item lists, one query for all rows); the desktop's *Check in all* shows it.

`POST /impacts/{id}/acknowledge` (`{"note": "…"}`) resolves one impact;
`POST /items/{number}/revisions/{code}/impacts/acknowledge`
(`{"note": "…", "impacts": [id, …]}`) resolves all open impacts on that
dependent revision – or only the listed ones, the ones the user saw – with
one note, in one transaction, with an audit record per impact. Both need a
CAD editor of the dependent's project group (or an admin) and a note.
The list must not be empty and may only name impacts on that revision (`400` otherwise). Listed impacts that were
resolved in the meantime are
skipped; the answer
has `acknowledged` (the resolved impacts) and `skipped`. If nothing is left
to acknowledge the answer is `409 Conflict`. Acknowledging stays a human
decision: the MCP server only reads impacts.

### Where-used over several levels

`GET /items/{number}/where-used` lists the parent revisions whose BOM uses
the item. With `?levels=N` (1–25) it walks up further – parents of the
parents – and every row also carries `level` (1 = direct parent) and
`child_number` (the item used on that line). Each item is reported on the
lowest level it is reached on. Both reports stop at 2000 rows.

### Custom attributes and classification

Administrators define attributes once; values are set per revision by key,
as text, number, `true`/`false` or one of the choices (`null` or `""`
removes a value, keys not sent keep theirs):

```sh
curl -s -X POST -H "$H" -H 'Content-Type: application/json' \
     -d '{"key": "length_mm", "data_type": "number", "label": "Length", "unit": "mm"}' $API/attributes
curl -s -X PATCH -H "$H" -H 'Content-Type: application/json' \
     -d '{"attributes": {"length_mm": 120.5, "vendor": null}}' $API/items/PRT-000001/revisions/A
curl -s -X PATCH -H "$H" -H 'Content-Type: application/json' \
     -d '{"classification": "purchased"}' $API/items/PRT-000001
curl -s -H "$H" "$API/items?class=purchased&attr=length_mm&value=100..200"
# simulations with a failed value whose name contains "stress"
curl -s -H "$H" "$API/items?type=simulation&result=failed&result_name=stress"
```

`value` matches text and choices as a part (case-insensitive), yes/no
attributes with `yes`/`no`, numbers with `12`, `>=10`, `<=20` or `10..20`; an
empty `value` finds every item that has the attribute. Revisions and the
item search return `attributes` (object by key) and `classification`.

### Alternates, supersession and replace in assemblies

| Request                                         | Body / answer                                                                                          |
|-------------------------------------------------|--------------------------------------------------------------------------------------------------------|
| `GET /items/{number}/interchange`               | `alternates` (with `two_way`), `alternate_for` (one-way), `successor` (or `null`), `predecessors`      |
| `POST /items/{number}/alternates`               | `{item, note?, two_way? = true}` → `201` with the interchange data                                     |
| `DELETE /items/{number}/alternates/{alternate}` | `204`; both directions when you may edit the alternate's group                                         |
| `PUT /items/{number}/supersession`              | `{item, note?}` – superseded by `item` (replaces an earlier successor; `409` for a circle)             |
| `DELETE /items/{number}/supersession`           | `204`                                                                                                  |
| `GET /items/{number}/replace?with=NUMBER`       | preview: `rows` (one per BOM line of the latest parent revisions, with `action`), `replaced`, `hidden` |
| `POST /items/{number}/replace`                  | `{with}` – applies the rows with `action = replace` in one transaction; `409` if there are none        |

Both `replace` routes leave archived assemblies out and answer `409` when
`with` is archived.

`action` is `replace`, `checked_out` (by somebody else), `no_permission`,
`in_review`, `needs_revision` (released) or `cycle`. Linked items in groups
the caller cannot read are left out; a successor there is a placeholder with
`restricted: true`. The preview and the replacement carry `X-Hidden-Count`.

### CAD archive and trash requests

Archived items are left out of `GET /items` (and its search, `similar`,
`/items/suggest` and `GET /projects/{code}/size`) unless `archived=only` or
`archived=include` is given (`exclude` is the default; unknown values count as
`exclude`). The file browser `GET /projects/{code}/files` leaves them out too
and knows `archived=include` only, for managers of the group and
administrators. An item carries `archived_at`, `archived_by_name` and
`archive_reason`; a list row `archived_at` (also in `GET /favorites`, which
keeps archived favorites). An archived item answers `409` to every change
(check-out, check-in, revise, BOM line that uses it, change order,
`PATCH /items/{number}`) until it is restored. See [CAD archive](../guide/archive.md) and
[who may do what](../admin/permissions.md#cad-archive).

| Request | Body / answer |
|---|---|
| `GET /items/{number}/archive` | the state for the caller: `archived_at`, `archived_by_name`, `reason`, `request` (the open trash request or `null`), `trash_action` (`archive` \| `request` \| `refuse` – what *Send to trash* does for the caller), `can_decide`, `can_withdraw`, `blockers` (sentences: checked out, open change order), `used_in` (first 10 visible numbers of non-archived items whose latest revision uses it), `used_in_total`, `history` (all requests, newest first) |
| `POST /items/{number}/trash` | `{reason?, confirm_used?}` – managers of the group and administrators archive at once (`{"outcome": "archived", "item"}`), other CAD editors of the group send a request (`{"outcome": "requested", "item", "request"}`). `409`: archived already, an open request (names its requester), a blocker, or still used without `confirm_used` (names the users) |
| `POST /items/{number}/restore` | managers and administrators; answers the item; `409` when it is not archived |
| `GET /archive/requests` | `{to_decide, mine}` – the open requests the caller decides (groups they manage, all for administrators) and their own; only items the caller can read, at most 200 each |
| `POST /archive/requests/{id}/decide` | `{decision: "archive" \| "keep", note?, confirm_used?}` – managers and administrators; answers the request (`status` `approved` or `rejected`); `409` when it was decided already |
| `POST /archive/requests/{id}/withdraw` | the requester; `status` `withdrawn` |
| `POST /archive/lookup` | `{numbers: [item number]}` (at most 5000, else `400`) → `{"archived": [{number, project_code, archived_at, archived_by_name, used_in}]}` – which of them are archived items the caller can read; the desktop app asks for the items it has files of |

A trash request is `{id, item_id, item_number, item_type, name, latest_code,
latest_state, project_id, project_code, requested_by, requested_by_name,
requester_active, requested_at, reason, status, decided_by, decided_by_name,
decided_at, decision_note, checked_out ("B by Jane Doe" or null), used_in}`.
`GET /worklist` has the same lists as `archive_requests_to_decide` and
`my_archive_requests`. A hidden item answers `404`, also for a request id.

## Main resources

| Resource                | Endpoints                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
|-------------------------|----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|
| Items                   | `GET/POST /items` (`archived=exclude\|only\|include`, `class=`, `attr=` + `value=`, `result=` + `result_name=` filters; a search text alone that finds nothing adds `similar`: up to 25 readable items whose number or name is close to the text – pg_trgm word similarity ≥ 0.5, from 4 characters, the rows of `/items/suggest`, #583), `GET /items/duplicates?name=&type=` (likely duplicates by name, before creating), `GET /items/suggest?q=&limit=` (component picker of the BOM, #419, and the search field of web and desktop, #583: readable items whose number, name, description, attributes or file name match – at most 10, nothing for fewer than 2 characters – ranked: the exact number, a number or a name or word of it that starts with the text, the rest; fewer than the limit are filled up with items whose number or name is similar, from 4 characters, `similar: true` – as `{"items": [{id, number, item_type, unit, name, latest_code, latest_state, project_code, matched_file, thumbnail_file_id, thumbnail_sha256, similar}]}`; `thumbnail_file_id` is a file for `GET /files/{id}/thumbnail`; the web UI has the same list at `/items/suggest` for its session), `POST /items/bulk` (`{"action": "revise"\|"obsolete", "items": [number]}`: the latest revision of up to 200 items, each in its own transaction, outcome per item), `GET/PATCH /items/{number}` (classification, unit, project, folder), `where-used` (`levels=1…25` for parents of parents), `interchange`, `alternates`, `supersession`, `replace`, history, impacts, watch |
| Attributes              | `GET /attributes` (`all=true`: also inactive), `POST /attributes`, `PATCH /attributes/{key}` (admins); values in `attributes` of a revision                                                                                                                                                                                                                                                                                                                                                                                                  |
| Revisions               | `GET/PATCH /items/{number}/revisions/{code\|latest}`, `checkout`, `checkin`, `cancel-checkout`, `file-status`, `revise`, `obsolete`; `POST /checkouts` (several at once, a result per revision); `POST /revisions/stamps` (whether open revisions changed, see above); `GET /revisions/{id}/thumbnail` – the picture of the main model (see below)                                                                                                                                                                                                                                                                                                                                                                                                        |
| Worklist                | `GET /worklist` (check-outs, reviews, impacts and `impact_groups`, statistics, `archive_requests_to_decide`, `my_archive_requests`), `POST /worklist/checkin-all`; `GET /activity?limit=&exclude_self=&include=&exclude=` – the recent activity the caller may see (audit entries, newest first, 1–50, default 15, redacted like the web dashboard's *Recent activity*; the desktop Home tab, #513); `exclude_self=true` leaves out the caller's own entries, `include=` / `exclude=` take comma-separated user ids (only / never these people, at most 50 each, `400` for a malformed id) – without them everyone, also for administrators and managers (only the web dashboard hides their own entries by default); the web UI has the same rows as an HTML fragment at `/dashboard/activity` (without `exclude_self` the reader's default) and its people picker at `/users/suggest?q=` (`{"people": [{id, username, display_name, active}]}`, at most 10; deactivated users only for administrators)                                                                                                                                                                                                                                 |
| Live feed               | `GET /feed?since=` (what changed since a cursor, with the caller's rights), `GET /feed/stream` (server-sent events: `ready`, `change`) – see above                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| Users                   | `GET /users/suggest?q=` (active people by username or display name) and `GET /users/{id}/overview` (their latest check-ins and current check-outs, as far as the caller may see them), #608, see [People](#people); `GET /users/{id}/holdings` – what a user still holds (check-outs, open change orders, pending reviews, change requests, owned items, memberships, tokens), as the caller may see it: administrators, and group managers for the groups they manage; `POST /users/{id}/offboard` `{hand_over_to?: username, release_checkouts?, revoke_tokens?, confirm_no_manager?}` – administrators deactivate a leaver in one step (see [When someone leaves](../admin/users.md#when-someone-leaves))                                                     |
| Files                   | `POST …/files` (multipart, `folder`/`folders`, duplicate guard `refuse_clash`/`refuse_same_name`), `GET/PATCH /files/{id}` (metadata, folder), `POST /files/current` (current version of many files, see above), `/content`, `/versions`, `/restore`, `/mesh` (gzip-compressed for `Accept-Encoding: gzip`, `Vary: Accept-Encoding`, #574; `?view=<name>`: a design view of an Inventor assembly, see below), `/drawing` (the 2D preview of a DXF file as JSON, also `/file-versions/{id}/drawing`, see [below](#the-2d-preview-of-a-drawing)), `/stl` (a part as binary STL, #608, see [below](#a-part-as-an-stl-file)), `/step` (an Inventor part as STEP, see [below](#an-inventor-part-as-a-step-file)), `/surfaces` (its exact dimensions, see [below](#the-exact-surfaces-of-an-inventor-part)), `/design-views`, `/thumbnail`, `…/workset`, `GET/POST /file-versions/{id}/annotations` + `DELETE /annotations/{id}` (3D notes)                                                                                                                                                                                                                                                                                           |
| Uploads                 | `POST /uploads`, `PATCH/HEAD/GET/DELETE /uploads/{id}`, `POST /uploads/{id}/finish` – chunked, resumable uploads of large files                                                                                                                                                                                                                                                                                                                                                                                                              |
| BOM                     | `GET/POST …/bom` (`rule=latest\|released\|as_released`, `expand=true`), `PATCH/DELETE /bom-lines/{id}`, `…/package` (Pack and Go ZIP); the expanded tree has `project_id` per line (`null` for restricted placeholders)                                                                                                                                                                                                                                                                                                                      |
| BOM import              | `POST /bom-imports` (new assembly), `POST …/bom/import` (into a checked-out revision); multipart `file` = CSV/Excel table or STEP assembly, `dry_run=true` returns the plan (with `attribute_columns`, `unused_columns`, per item `classification` and `attributes`)                                                                                                                                                                                                                                                                         |
| BOM from CAD references | `GET …/bom/from-references` (plan: children with instance-count quantities, status `new`/`already_in_bom`/`differs`/`circular`, `to_remove` (lines the CAD files count as 0, each with `line_id`, `state` and, for Inventor, `model_states`), `not_in_teamcraft`, `hidden`, `being_read` (a CAD file waits to be read again after an update: nothing is offered to remove and no quantity changes)), `POST …/bom/from-references` `{children, update_quantities?, remove?: [{line_id, state}]}` (revision checked out by the caller; one transaction; `added`/`updated`/`removed`/`changed`/`skipped`/`refused`); at check-in: `bom_from_references` (see above)                                                                                                                                                                                                                    |
| References              | `GET/POST …/references`, `DELETE /references/{id}`, `GET /impacts`, `POST /impacts/{id}/acknowledge`, `POST …/impacts/acknowledge`                                                                                                                                                                                                                                                                                                                                                                                                           |
| Change requests         | `GET/POST /change-requests`, `GET/PATCH /change-requests/{number}`, `comments`, `items`, `triage`, `assign`, `decide`, `reopen`, `withdraw`, `create-change`, `link-change`, `attachments`, `watch`                                                                                                                                                                                                                                                                                                                                          |
| Simulations             | `GET/POST /projects/{code}/result-templates`, `PUT/DELETE /result-templates/{id}`, `GET …/simulation`, `GET/POST …/simulation/bases`, `DELETE /simulation-bases/{id}`, `GET/POST/PUT …/simulation/results`, `…/results/import`, `PATCH/DELETE /simulation-results/{id}`, `…/simulation/compare`, `GET /items/{number}/simulations`                                                                                                                                                                                                           |
| As-built                | `GET …/as-built`, `PUT …/as-built/record`, `GET/POST …/as-built/deviations`, `PATCH/DELETE /as-built-deviations/{id}`, `GET /items/{number}/built-units`, `POST …/revisions/{code}/built-units`                                                                                                                                                                                                                                                                                                                                              |
| Changes                 | `GET/POST /changes`, items (`{item, revision?, action?: release\|obsolete\|supersede, successor?}`), reviewers (`POST {username}`; `DELETE /changes/{n}/reviewers/{username}` on a draft), `suggested-reviewers`, `readiness`, `dependencies` (add all unreleased), `submit`, `review`, `withdraw`, `cancel` (a draft or rejected change; its revisions are free again), `impact`                                                                                                                                                            |
| Projects                | `GET/POST /projects`, `GET /projects/manager-gaps` (admins), `GET/POST /projects/{code}/members`, `GET/PUT /projects/{code}/numbering` (`?scheme=` previews), `PUT /projects/{code}/default-cad` (`{program, version?}`, managers and admins), `POST /projects/{code}/file-check` (duplicates of new files, read-only), `GET/POST/DELETE /projects/{code}/folders` (every folder; create or remove a folder that is listed while empty), `GET /projects/{code}/size` and `GET /projects/{code}/cad-setup` (read-only summaries, #422), `GET /projects/{code}/checkouts` (who holds which lock, grouped per holder: `total`, `holders[]` with `name`, `active`, `locks[]` – `revision_id`, `item_number`, `code`, `name`, `item_type`, `checked_out_at`; managers and admins, #428)                                                                                                                                                                                                                                                                                                                                                                                 |
| Notifications           | `GET /notifications`, `POST /notifications/read`, settings, watches; a review request is marked read by itself once the reviewer has decided or the change has left review (#513)                                                                                                                                                                                                                                                                                                                                                            |
| Personal                | `GET /favorites`, `POST/DELETE /items/{number}/favorite`, `GET/POST /searches`, `DELETE /searches/{id}`                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| Audit log               | `GET /audit?entity_type=&username=&action=&format=json\|csv` – administrators; the filtered log as a download (at most 100 000 entries, `x-truncated`), recorded as `audit.export`; every entry has `username` (the login name when it was written) and `user_display_name` (the current display name, `null` for a deleted user); see [Operations](../admin/operations.md)                                                                                                                                                                                                            |
| Save As, compare        | `POST …/revisions/{code}/save-as` `{number?, name?, project?, files?, bom?}` (files in the same group go into a sub-folder named after the new item; mass settings without the measured values), `GET …/revisions/{code}/bom/compare?with={code}`                                                                                                                                                                                                                                                                                                                                                                                                               |
| Similar parts           | `GET …/revisions/{code}/similar` (`limit`, `ignore_scale`, `file`, `wait`) – parts of similar 3D shape, see below                                                                                                                                                                                                                                                                                                                                                                                                                            |
| Mass properties         | `GET …/revisions/{code}/mass-properties?rule=&ref=x,y,z` – mass, CG, inertia about the CG and the reference point (m), source per line (`geometry_ambiguous` when a revision has 3D files of several parts and none is chosen; `geometry` lists the candidates); `GET /materials` – the material library. See [Mass properties](../guide/mass-properties.md)                                                                                                                                                                                 |
| Formats                 | `GET /formats` – the recognised CAD programs and formats                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| Password                | `POST /me/password` `{current_password, new_password}` – change the own password (204; throttled; web sessions end, tokens stay)                                                                                                                                                                                                                                                                                                                                                                                                             |
| Usage report            | `POST /usage` – a desktop app's anonymous daily report (#383): exactly `{v: 1, install_id, day, version, os, arch, package, server_version, active_minutes, actions, cad_exports}`, a day of the last 7; other fields are refused (400), unknown action names dropped; a second report of the same installation and day replaces the first (204). Any signed-in caller; nothing in it names the user – see [Privacy](../admin/privacy.md) |
| Branding                | `GET /branding` – replaced logos `{wide, square}` (version token or `null`) and `{wide_type, square_type}` (content type); `GET /branding/{wide\|square}` – the image (404 = built-in logo)                                                                                                                                                                                                                                                                                                                                                  |
| MCP                     | `POST /mcp` – Model Context Protocol for AI assistants, see [MCP server](mcp.md)                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| Assistant               | `GET/POST /assistant` – the built-in assistant (optional), `context` = the page the caller is on, `thread: true` = ask in the caller's conversation; `GET/DELETE /assistant/thread` – the conversation. See [Ask TeamCraft](../guide/assistant.md#api)                                                                                                                                                                                                                                                                                       |

The BOM comparison is also available as an Excel workbook of the same lines (same `with` query):
`GET …/revisions/{code}/bom/compare.xlsx?with={code}`.
Both compare the direct lines; `depth=all` compares every level, with the
children resolved by `rule=latest|released|as_released` (default
`as_released` when one of the revisions is released, else `latest`; each
line then has
its `level` and the resolved `revision` on both sides). The expanded BOM
itself downloads as Excel workbook: `GET …/revisions/{code}/bom.xlsx?rule=`.

### Thumbnails in lists

`GET /revisions/{id}/thumbnail` (#420) answers the picture that stands for a
revision: the preview image of its main CAD file – the assembly before the
part before a model file before the drawing before a JT file, the first by
name on a tie (the picture at the top of the revision page). It is the
image of `GET /files/{id}/thumbnail` of that file (PNG, BMP or JPEG) with
`ETag: "<sha256>-thumb<N>"` (`<N>` changes when pictures are drawn
anew); a request with that `If-None-Match` answers
`304 Not Modified` (also on `/files/{id}/thumbnail`) – except for assemblies
whose picture may be put together from their parts' previews (it changes
with a component while the assembly file stays the same). 404 when no file has a
picture, and when the revision is unknown or in a project group the caller
may not read.

The lists name the picture of each row, so a client needs no request per
row (the server fills them for the whole page in one query):

| List                                                              | Fields                                                                                  |
|-------------------------------------------------------------------|-----------------------------------------------------------------------------------------|
| `GET /items` (also the search), `GET /favorites`                  | `thumbnail_file_id`, `thumbnail_sha256` of the latest revision (`null`: no picture)     |
| `GET /projects/{code}/structure`, `GET …/revisions/{code}/structure` | `thumbnail_file_id`, `thumbnail_sha256` of the resolved revision (`null` for restricted lines) |
| `GET /projects/{code}/files`                                      | per file `thumbnail` (its format has a picture) and `sha256` (current version)          |

The image is `GET /files/{thumbnail_file_id}/thumbnail`; `thumbnail_sha256`
is the cache key (the web pages add it as `?v=`).

### Design views of Inventor assemblies

An Inventor assembly keeps its design views (*View representations*) with
the components each of them hides. `GET /files/{id}/design-views` and
`GET /file-versions/{id}/design-views` (scope `read`, the file's read
permission) list them:

```json
{
  "active": "Default",
  "views": [
    { "name": "[Primary]", "hidden": 0 },
    { "name": "Default", "hidden": 0 },
    { "name": "Front", "hidden": 3 }
  ],
  "model_states": [],
  "active_model_state": null
}
```

* `views`: the primary view `[Primary]` first – Inventor's built-in view that
  hides nothing –, then the stored ones. `hidden` is the number of components
  the view hides at the top level.
* `active`: the view active at the last save, or `null` when the file names
  none of its views; the preview then shows the primary view.
* `model_states`, `active_model_state`: the model states (`{ "name": … }`,
  `[Primary]` first) of an assembly with several, and the one active at the
  last save. `active_model_state` is `null` when two states suppress the same
  and it cannot be told which was active. An empty list means *one state, or
  not read* ([how](../research/inventor-model-states.md)). The mesh routes
  take `?model_state=<name>`; without it they show the state of the last save,
  a name that is not listed is refused (400).

A file with no readable views (any other format, older Inventor assemblies)
answers `active: null` and an empty `views`.

`GET /files/{id}/mesh` (and `/file-versions/{id}/mesh`) answers the binary
preview mesh `TCMESH01`: of an assembly, every occurrence written out. With
`?instances=1` an assembly comes as `TCMESH02` instead: every part once and a
placement per occurrence (layout in `src/mesh/instanced.rs`); other files are
`TCMESH01` either way. The mesh of an Inventor part says where its faces begin
(flag 256; layout in `src/mesh/model.rs`): a program can light the face under a
click without guessing it from the angles between triangles.

`GET /files/{id}/components` (and `/file-versions/{id}/components`, scope
`read`, the file's read permission, `?view=` and `?model_state=` as for the
mesh) lists what an Inventor assembly places on its top level in that model
state, and what the design view hides of it:

```json
{ "read": true, "exact": true, "missing": 1, "not_placed": ["PRT-000014"],
  "components": [
    { "number": "ASM-000007", "code": "A", "state": "in_work",
      "item_type": "assembly", "name": "Gripper", "file_id": "…",
      "filename": "gripper.iam", "model_state": "Open",
      "design_view": "[Primary]", "count": 2, "hidden": 1 }
  ] }
```

* `components`: one entry for every file, model state and design view it is
  placed in; `count` instances, of which the design view hides `hidden`. The
  files are found like those of the preview: in the revision itself, otherwise
  in the latest revision of an item. `model_state` is `null` when the file does
  not say it for certain.
* `not_placed`: items whose files the assembly names but does not place in this
  model state. `missing`: components without a file the caller may see.
* `exact` is `false` when the file has model states that cannot be read; the
  list is then that of the last save. `read` is `false`, with empty lists, for
  other formats and for files whose components cannot be read.

`GET /files/{id}/other-state` (and `/file-versions/{id}/other-state`, scope
`read`, the file's read permission, `?view=` and `?model_state=` as for the
mesh) names what the preview may show in another model state:

```json
{ "total": 4, "parts": [
  { "number": "PRT-000012", "code": "A", "name": "Cover",
    "component": "cover.ipt", "count": 3 }
] }
```

`total` counts every occurrence; `parts` lists at most 100, the most frequent
first. Only files the caller may see are in a preview, so only those are named.
The server plans the preview again for it, in a plan slot and within its time
limit; nothing of the list is cached.

A `TCMESH02` ends with an 8-byte key per part (flag 64). A viewer that keeps
part meshes may name the keys it has, each as 16 hex digits, comma separated,
in the header `X-Teamcraft-Have` (several headers are fine): the parts named
then come with 0 vertices and 0 indices in the part table and without their
meshes. The assembly is planned and checked for the request's user all the
same, so a part that user may no longer see is not placed. Up to 4000 keys
are read.

`GET /files/{id}/mesh?view=<name>` (and `/file-versions/{id}/mesh?view=`)
returns the assembly as that view shows it, also inside its sub-assemblies: a
sub-assembly shows the design view the chosen one sets for it, otherwise its
primary view. The name must be one of the file's views: an empty name, one
longer than 512 bytes, a view the file does not have or a file that is no
Inventor assembly answer `400` – a preview is composed and cached only for
the file's own views. Without `view`, or with the active view, the answer
is the usual preview (`active: null`: the primary view).

### The 2D preview of a drawing

`GET /files/{id}/drawing` (and `/file-versions/{id}/drawing`) answers the 2D
preview of a DXF, Gerber or Excellon file; other formats are refused with 400.
The rights are those of reading the file.

`GET /revisions/{id}/board` answers the Gerber and drill files of a revision in
the same form, stacked from the bottom up: one layer per file, named like the
file, with `role` (`copper-top`, `copper-inner`, `copper-bottom`, `mask-*`,
`silk-*`, `paste-*`, `outline`, `drill`, `drill-npth`, or absent). `size_mm` is
the size of the outline layer, `holes` and `slots` count the drilled ones; at
most 64 files. 404 when the revision has no such file. Shapes of board files
may carry `w` (line width with round ends), `f` (filled area), `e` (erases
within its layer) and `g` (an object composed of parts).

```json
{ "unit": "mm", "bounds": [0, 0, 100, 50], "size_mm": [100, 50],
  "cut": { "outer_area_mm2": 5000, "length_mm": 331.4, "contours": 2 },
  "layers": [ { "name": "OUTLINE", "color": -1, "visible": true,
                "shapes": [ { "p": [0, 0, 100, 0] } ],
                "texts": [] } ],
  "skipped": 0, "notes": [] }
```

Coordinates are millimetres when `unit` is set, else those of the file
(`unit` empty). `p` is a polyline as flat x, y pairs (one pair = a point);
`color` is `0xRRGGBB` or -1 for the text colour (a shape or text may carry its
own `c`); a text has `x`, `y`, `h` (height), `a` (degrees), `ax` (0 left, 1
centre, 2 right), `ay` (0 baseline, 1 bottom, 2 middle, 3 top) and `s`.
`size_mm` and `cut` are `null` unless certain, `outer_area_mm2` also when there
are several outer contours ([how](../research/dxf-preview.md#when-numbers-are-shown)).
The answer has the ETag `"<sha256>-2d<N>"`.

### A part as an STL file

`GET /files/{id}/stl?deviation=<mm>` (scope `read`, the file's read
permission) answers the current version of a single part as binary STL in
millimetres (`model/stl`, named like the file with the ending `.stl`).

`deviation` is the largest distance between the triangles and the real
surface in millimetres: a number from `0.001` to `10`, `0.01` without the
parameter. It applies to STEP files, which are tessellated anew; all other
files are answered with the triangles of their 3D preview – see
[Parts as STL files](../guide/files.md#parts-as-stl-files). The first request
of a file and deviation waits for the conversion (up to three minutes for a
large STEP part), later ones are answered from the cache.

`400` with the reason: a deviation outside the bounds, an assembly, a point
cloud, a simulation result, a file without 3D preview, or a STEP part that
cannot be tessellated completely. `404`: no such file, or one the caller may
not see. In a restricted group with a read log the request is logged like a
download of the file.

### An Inventor part as a STEP file

`GET /files/{id}/step` and `GET /file-versions/{id}/step` (scope `read`, the
file's read permission) answer an Inventor part (`.ipt`) as a STEP file: AP214
in millimetres, `model/step`, named like the file with the ending `.step` (a
version: `bracket.v2.step`). It is made from the exact solid in the file, see
[Inventor parts as STEP files](../guide/files.md#inventor-parts-as-step-files).
The first request waits for the conversion (usually well under a second, at
most one minute), later ones are answered from the cache. When the part has
model states and may not have been saved in *[Primary]*, the header
`X-TeamCraft-Note` says so in a sentence, and ` (model state as saved)` stands
behind the name of the file and of the part in it. The same goes for a part
that has one body more than once in the same place, with ` (same body more than
once)`.

`400` with the reason: no Inventor part, no solid body, a solid that is not
closed or cannot be read, or one that differs from the 3D preview. `404`: no
such file, or one the caller may not see. In a restricted group with a read log
the request is logged like a download of the file.

### The exact surfaces of an Inventor part

`GET /files/{id}/surfaces` and `GET /file-versions/{id}/surfaces` (scope `read`,
the file's read permission) name the exact surfaces under the triangles of the
preview mesh of an Inventor part (`.ipt`) and the edges between them, in
millimetres:

```json
{
  "version": 12,
  "triangles": 1536,
  "mesh": 2750558417,
  "shown": 8,
  "faces": [[0, 256, 0], [256, 128, 1]],
  "shapes": [
    { "kind": "cylinder", "origin": [0, 0, 0], "axis": [0, 0, 1], "radius": 16.0,
      "length": 1.5, "turn": 360.0, "hollow": true },
    { "kind": "plane", "origin": [0, 0, 1.5], "normal": [0, 0, 1] }
  ],
  "edges": [
    { "kind": "circle", "points": [16, 0, 1.5, 15.9, 1.6, 1.5, …, 16, 0, 1.5],
      "length": 100.530964915, "centre": [0, 0, 1.5], "axis": [0, 0, 1],
      "radius": 16.0, "faces": [0, 1] }
  ],
  "edges_left_out": 0
}
```

* `faces`: `[first triangle, number of triangles, index into shapes]` in the
  order of the mesh of the same version (`…/mesh`), without gaps. The index is
  `null` for a face without a sure dimension, as a free-form one. `shown` counts
  all.
* `mesh`: a fingerprint of that mesh, MurmurHash3 (32 bit, seed 0) of the bytes
  of its vertices and triangles. Compare it before use: another version of the
  file can have as many `triangles`.
* `kind`: `plane`, `cylinder` (`turn` in degrees of the full turn, `length` is
  `null` without two straight ends), `cone` (`half_angle` in degrees, `radius`
  at `origin`), `sphere`, `torus` (`major`, `minor`). `hollow`: the material is
  outside, as around a bore.
* `edges`: `kind` is `line`, `circle` (all around), `arc` or `curve`; `faces`
  are the faces it bounds, as places in the list `faces`. `points` are `x, y, z`
  in turn along the edge, close enough to draw it (0.02 mm, less close on very
  large ones); only the first and the last are exact, the corners. `length` is
  missing when it is not sure. Circles and arcs have `centre`, `axis` and
  `radius`, arcs also `middle`, the exact point halfway.
* `edges_left_out`: a part gets at most 200,000 points of edges together. With
  more, the shortest edges are missing, and this is their number.

`400` with the reason: no Inventor part, no solid body, or a solid that is not
the one of the 3D preview. `404`: no such file, or one the caller may not see.

**A part of an assembly.** With the id of the assembly and
`?part=<place>&key=<key>` the same routes answer the surfaces of one part of
its preview with `?instances=1` (`TCMESH02`): its place there, counted from 0,
and its key as 16 hex digits. Add the `view` and `model_state` the mesh was
asked with. The answer is in the coordinates of the part; the placement of the
clicked occurrence turns and moves them.

The server plans the preview anew for this request and its user, in a plan slot
and within its time limit, so ask only when somebody clicks a part, and keep
the answer. `409`: this part is not in the preview as it is now. The assembly or
the part has a new version, or the caller may not see the part (any more); the
answer does not say which. `x-content-sha256` is the hash of the assembly. A
part shown as last saved, because the shape of its model state cannot be read,
is answered as last saved too.

### People

`GET /users/suggest?q=` (scope `read`) finds active users whose username or
display name contains the text, at most five, for every signed-in user:

```json
{ "people": [ { "id": "…", "username": "jdoe", "display_name": "Jane Doe" } ] }
```

An empty text finds nobody. E-mail address, role and sign-in data are never
part of the answer, for administrators either.

`GET /users/{id}/overview` (scope `read`) answers what this person checked in
last and holds now:

```json
{
  "person": { "id": "…", "username": "jdoe", "display_name": "Jane Doe" },
  "checkins": [ {
    "revision_id": "…", "item_number": "PRT-000012", "code": "B", "name": "Bracket", "item_type": "part",
    "state": "in_work", "project_code": "ROVER", "checked_in_at": "2026-12-24T01:12:00Z",
    "files": [ { "id": "…", "filename": "bracket.step", "format": "step", "size_bytes": 48213,
                 "version": 3, "current_version": 3, "checked_in_at": "2026-12-24T01:12:00Z", "stl": "tessellated" } ],
    "file_count": 1
  } ],
  "checkouts": [ {
    "revision_id": "…", "item_number": "PRT-000015", "code": "A", "name": "Plate", "item_type": "part",
    "state": "in_work", "project_code": "ROVER", "checked_out_at": "2026-12-23T16:40:00Z"
  } ]
}
```

`checkins` holds the last 50 revisions the person stored files in, the newest
first, each with at most 100 of these files (`file_count` counts all):
`version` is the person's newest version, a higher `current_version` means
that somebody else changed the file since. Files a new revision took over are
no check-ins, and archived items are left out. `stl` says how the file can be
exported: `tessellated` (a deviation applies), `preview` (the triangles of its
3D preview) or `null`. `checkouts` lists up to 200 check-outs, the longest
held first. Revisions the caller may not see are left out of both lists
without a hint. An unknown or deactivated person answers `404`.

### Similar parts

`GET /items/{number}/revisions/{code|latest}/similar` compares the shape of
the revision's 3D model (its STEP file, else its first mesh, or `file=name`)
with the latest revisions of all other items – see
[Finding similar parts](../guide/similar-parts.md) for the method.

| Parameter      | Default | Meaning                                                                  |
|----------------|---------|--------------------------------------------------------------------------|
| `limit`        | 10      | most hits (1–50)                                                         |
| `ignore_scale` | false   | compare proportions and shape only (a scaled copy scores 100)            |
| `file`         | –       | file name of the 3D model to compare by                                  |
| `wait`         | 30      | seconds to wait (at most 200) when the shape signature is still computed |

```json
{
  "item": "PRT-000012", "revision": "A",
  "status": "ready",
  "source": { "file_id": "…", "filename": "bracket.step", "sha256": "…", "format": "step" },
  "signature": { "extents": [120.0, 40.0, 8.0], "area": 12160.0, "volume": 38400.0, "closed": true, "triangles": 1234 },
  "ignore_scale": false,
  "candidates": [{
    "item_number": "PRT-000007", "revision_code": "B", "name": "Bracket", "state": "released",
    "revision_id": "…", "file_id": "…", "filename": "bracket-old.stl", "identical": false,
    "score": 91, "shape": 94, "size": 97, "extents": [118.0, 40.0, 8.0],
    "explanation": "extents 118 × 40 × 8 vs 120 × 40 × 8, shape distribution 94 % similar, volume 37760 vs 38400",
    "thumbnail_file_id": null
  }]
}
```

`status` is `ready`, `pending` (call again shortly), `no_shape_file` (no STEP
or mesh file) or `failed` (`message` says why, e.g. the model could not be
read). `volume` is `null` when the mesh is not watertight.

### Impact analysis

`GET /changes/{number}/impact` lists the items outside the change that depend
on its revisions (BOM, references, CAD file references, simulation bases) –
directly (`level` 1) or through other dependents, up to 12 levels. Each
dependent is listed **once**, on the lowest level it is reached on, with its
latest revision (`item_number`, `item_name`, `revision_id`, `revision_code`,
`revision_state`) and `paths`: every item it depends on at that level as
`{"via_number", "relation"}` (`bom`, `drawing`, `specification`, `reference`,
`simulation` or `file`), sorted by number. `relation` and `via_number` repeat
the first path. `root_item_ids` are the items of the change it is reached
from on that level (sorted; one row can merge several walks), `root_item_id`
is the first of them. Items that are part of the change are not listed – the walk
goes on through them (#525) – and neither are items in the CAD archive. Dependents in groups the caller cannot see are
left out and counted in `x-hidden-count`.

### Suggested reviewers

`GET /changes/{number}/suggested-reviewers?limit=5` (1–20) answers *who
should review this?* from the history of the affected items:
`{"change": "ECO-000004", "suggestions": [{"user_id", "username",
"display_name", "role", "score", "reasons": ["edited PRT-000005 3 times in
the last 90 days", "manager of ROVER"]}]}`, highest score first, ties by
name. Only active CAD editors and admins are suggested; the author and the
assigned reviewers never are. Users who changed the affected revisions come
last with `"cannot_review": true` (four-eyes): show them, do not add them. It only reads – add a suggestion with
`POST /changes/{number}/reviewers`. See
[Suggested reviewers](../guide/changes.md#suggested-reviewers) for the
sources and points.

### Review decisions and their sign-off

`POST /changes/{number}/review` with `{"decision": "approve"|"reject",
"comment": "…", "meaning": "…"}` needs a token with the `approve` scope.
Each entry of `reviews` and `earlier_rounds` carries `sign_off_method`
(`session`, `password`, `sso`, `token`; `null` while pending) and
`sign_off_meaning`. In the browser, `TEAMCRAFT_APPROVAL_REAUTH` asks for the
password or a fresh single sign-on (see
[Configuration](../admin/configuration.md)).

### Review rounds and absent reviewers

`GET /changes/{number}` returns `review_round`, `earlier_rounds` (reviews of
the rounds before) and, per entry of `reviews`, `absent` (`deactivated`,
`not_editor`, `cannot_see_items` or `null`; set only for a pending reviewer
who cannot decide). `POST /changes/{number}/reviewers/{old_username}/replace`
with `{"username": "<substitute>"}` replaces a pending reviewer while the
change is in review (author or admin; 409 when it is not in review or the
reviewer has decided).

## Change requests (ECR)

Every signed-in user – viewers included – raises change requests and
comments on them; CAD editors of the project groups of the affected items (and admins) triage and decide.
`GET /change-requests/{number}` returns the
request with its `items`, `comments`, `attachments`, linked `changes`,
`history` and `can` (the actions the caller may take). A request names at
most 100 affected `items` (an item named twice is listed once; more distinct items are refused with 400
before any item is looked up). See
[Change requests](../guide/changes.md) for the flow.

```sh
curl -s -X POST -H "$H" -H "Content-Type: application/json" $API/change-requests -d '{
  "title": "Weld seam cracks", "reason": "manufacturing", "priority": "high",
  "description": "Seen on 3 of 10 parts. Proposal: 4 mm fillet.", "due_date": "2026-12-01",
  "items": [{"item": "PRT-000001", "revision": "A", "note": "File: bracket.step"}]}'
curl -s -X POST -H "$H" -F file=@crack.png $API/change-requests/ECR-000001/attachments
curl -s -X POST -H "$H" $API/change-requests/ECR-000001/triage                     # new → in triage
curl -s -X POST -H "$H" -H "Content-Type: application/json" \
     $API/change-requests/ECR-000001/decide -d '{"decision": "accept"}'           # or reject / defer + comment
curl -s -X POST -H "$H" $API/change-requests/ECR-000001/create-change              # draft CHG with the in-work revisions
```

`create-change` answers with the new `change`, the revisions it `added` and
the affected items it `skipped` (no revision in work, already in another
open change, no access). `link-change` (`{"change": "CHG-000004"}`) links an
existing open change order instead. A repeated `create-change` makes no empty
drafts: when no affected item could be added and an open change order is linked
already, it answers 409 naming that one (this holds for a request without items
too, and for calls at the same time). When a linked change order is released,
the request becomes `implemented`. Lists filter with
`?status=open|all|new|in_triage|accepted|rejected|deferred|implemented|withdrawn`,
`scope=mine|assigned` and `item={number}`; `GET /worklist` contains
`requests_assigned` and `my_requests`, `GET …/revisions/{code}` the
`open_requests` of the item.

## Simulations

A simulation revision (item type `simulation`) links the revisions it was
computed with and stores its key result values (see
[Simulations](../guide/simulation.md)). Writes need the simulation revision
checked out by the caller.

| Endpoint                                                | Body / result                                                                                                                                                                                                                                                                                  |
|---------------------------------------------------------|------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|
| `GET …/revisions/{code}/simulation`                     | `{revision, out_of_date, summary, bases, results}`; every basis has `out_of_date` (reason or `null`), every result `status`                                                                                                                                                                    |
| `GET/POST …/revisions/{code}/simulation/bases`          | `{item, revision?, file? \| file_version_id?, role: geometry\|mesh\|material\|load_case\|other, note?}` – default: latest revision                                                                                                                                                             |
| `DELETE /simulation-bases/{id}`                         | removes a basis link                                                                                                                                                                                                                                                                           |
| `GET/POST …/revisions/{code}/simulation/results`        | `{name, value, unit?, lower_limit?, upper_limit?, load_case?, solver?, solver_version?, note?}` (`limit_low`/`limit_high` too)                                                                                                                                                                 |
| `PUT …/revisions/{code}/simulation/results`             | `{results: [...], replace?: true}` – the result set of a solver run in one transaction; same name and load case = update                                                                                                                                                                       |
| `POST …/revisions/{code}/simulation/results/import`     | multipart `file` (CSV/TSV/Excel `name,value,unit,limit_low,limit_high,load_case`), `replace=true` optional                                                                                                                                                                                     |
| `PATCH/DELETE /simulation-results/{id}`                 | change any field (`null` clears a limit) or remove                                                                                                                                                                                                                                             |
| `GET …/revisions/{code}/simulation/compare?with={code}` | `{before, after, summary, diffs}` – matched by name and load case, with `delta` and `delta_percent`                                                                                                                                                                                            |
| `GET /items/{number}/simulations`                       | simulations whose latest revision is based on the item, with `out_of_date` and `open_impact_id`                                                                                                                                                                                                |
| `GET/POST /projects/{code}/result-templates`            | extraction templates of a group (read: whoever sees the group; write: its managers and admins): `{name, file_pattern, method: regex\|csv\|table, pattern \| csv_column [csv_key_column, csv_key_value], pick?: first\|last, unit?, lower_limit?, upper_limit?, load_case?, solver?, enabled?}` |
| `PUT/DELETE /result-templates/{id}`                     | replace (same fields) or remove a template                                                                                                                                                                                                                                                     |
| `GET …/revisions/{code}/simulation/proposals?status=`   | values the assistant proposed from reports (`pending` default, `accepted`, `rejected`, `all`): `{proposals: [{name, value, unit, limits, load_case, source_file, source_version, quote, status, proposed_by_name}]}`                                                                           |
| `POST /simulation-proposals/{id}/accept`, `…/reject`    | CAD editors of the group; accepting makes it a result value (same name and load case = update) and needs the revision checked out                                                                                                                                                              |

A solver script after a run:

```sh
curl -s -X POST -H "$H" $API/items/SIM-000003/revisions/B/checkout
curl -s -X PUT -H "$H" -H 'Content-Type: application/json' \
     -d '{"results": [{"name": "Max. von Mises stress", "value": 182.5, "unit": "MPa",
                       "upper_limit": 250, "load_case": "LC1", "solver": "CalculiX", "solver_version": "2.21"}]}' \
     $API/items/SIM-000003/revisions/B/simulation/results
curl -s -X POST -H "$H" -F file=@job.frd $API/items/SIM-000003/revisions/B/checkin
```

## As-built records

An as-built revision (item type `as_built`, numbers `AB-…`) records one
physical unit: the design revision it was built to, serial number, build
date, deviations and – as its regular BOM – what was really installed (see
[As-built records](../guide/as-built.md)). Writes need the as-built revision
checked out by the caller; a revision checked out by somebody else answers
`409`, a viewer or a non-member of the group `403`, and a revision or
deviation the caller may not read `404`.

| Endpoint                                            | Body / result                                                                                                                                                                                                   |
|-----------------------------------------------------|-----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|
| `GET …/revisions/{code}/as-built`                   | `{revision, record, summary, deviations}`; `record` is `null` until entered, has `newer_design` (text or `null`) and `restricted: true` with a placeholder when the design is hidden                            |
| `PUT …/revisions/{code}/as-built/record`            | `{design, design_revision?, serial_number?, built_on?: YYYY-MM-DD, note?}` – default: latest design revision; `409` when the serial number is taken for that design item, `400` for an obsolete design revision |
| `GET/POST …/revisions/{code}/as-built/deviations`   | `{kind: dimension\|material\|component\|process\|other, feature, designed?, built?, disposition?: open\|use_as_is\|rework\|repair\|scrap, note?}` → `201`; at most 1000 per revision                            |
| `PATCH /as-built-deviations/{id}`                   | any of the deviation fields, e.g. `{"disposition": "use_as_is"}`; the others are kept                                                                                                                           |
| `DELETE /as-built-deviations/{id}`                  | removes a deviation → `204`                                                                                                                                                                                     |
| `POST /as-built-deviations/{id}/confirm`            | a reviewer of the change order in review confirms a "use as is" deviation (not the person who recorded it); needed before approving when the group's review policy has `concessions_need_review`                |
| `GET /items/{number}/built-units`                   | units built to any revision of the design item (latest revision of each unit, at most 500); hidden units are counted in `X-Hidden-Count`                                                                        |
| `POST /items/{number}/revisions/{code}/built-units` | `{serial_number?, built_on?, number?, name?, note?, project?, with_bom?: true}` → `201` with the new as-built revision (A, checked out by the caller)                                                           |

A change order with an as-built revision cannot be submitted (`409`) while
that revision has no build record or an `open` deviation.

## Webhooks (administrators)

Outgoing event webhooks – payloads, signature and retries are described in
[Event webhooks](../admin/webhooks.md). Every endpoint needs an
administrator's token; secrets are returned only by `POST /webhooks` and
`rotate-secret`.

| Endpoint                               | Body / result                                                                                        |
|----------------------------------------|------------------------------------------------------------------------------------------------------|
| `GET /webhooks`                        | `{webhooks, events}` – every webhook with `secret_hint`, `pending`, `failed_recently`, `last_status` |
| `POST /webhooks`                       | `{name, url, events: [...], project?, active?}` → `201 {webhook, secret}`                            |
| `GET/PATCH/DELETE /webhooks/{id}`      | `PATCH` changes the given fields; `"project": null` = all project groups                             |
| `POST /webhooks/{id}/rotate-secret`    | `{webhook, secret}` – the new secret applies at once                                                 |
| `POST /webhooks/{id}/test`             | sends a `ping` now and returns the delivery (`status`, `last_status_code`, `last_error`)             |
| `GET /webhooks/{id}/deliveries?limit=` | latest deliveries (default 50, at most 200) with `payload`, `status`, `attempts`, `next_attempt_at`  |
| `POST /webhook-deliveries/{id}/retry`  | schedules a failed delivery again with fresh attempts and tries it at once                           |

```sh
curl -s -X POST -H "$H" -H "Content-Type: application/json" $API/webhooks -d '{
  "name": "ERP BOM export", "url": "https://erp.example.org/teamcraft/events",
  "events": ["revision.released", "change.released"], "project": "ROVER"}'
```

Errors are JSON: `{"error": {"code": "conflict", "message": "…"}}` with the
matching HTTP status (400, 401, 403, 404, 409, 413, 500).

Texts are stored trimmed and composed (Unicode NFC), so an answer can differ in
form from a text sent decomposed; search texts are composed as well. A text
with a NUL character is refused with 400.

JSON request bodies are at most 2 MB; the optional bodies the server reads
itself – `cancel-checkout`, `worklist/checkin-all`, `file-status`,
`uploads/{id}/finish`, `notifications/read`,
`change-requests/{number}/create-change` and the MCP endpoint – at most
1 MiB, checked before they are parsed (413 `payload_too_large`; on the MCP
endpoint a JSON-RPC error). File uploads (`TEAMCRAFT_MAX_UPLOAD_MB`), imports
and attachments have their own limits.
