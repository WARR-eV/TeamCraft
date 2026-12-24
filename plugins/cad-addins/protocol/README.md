# Protocol `teamcraft.cad`, version 1

How a TeamCraft add-in inside a CAD program talks to the TeamCraft desktop
app on the same computer. The desktop side is `desktop/src/cadlink.rs`, the
add-in side `plugins/cad-addins/core` (`Protocol.cs`, `CadSession.cs`).
`vectors.json` pins both: the lines an add-in sends, the lines the desktop
app refuses, the state it sends for given facts and what the add-in decides
from it, and the names an `open` may carry. **Change both sides and the
vectors together.**

The rule behind it: the add-in holds **no token** and never talks to the
server. It reports what happens in the CAD program and asks; the desktop app
decides what the add-in shows and checks every request, and nothing happens
on a request alone (threat model, *CAD add-ins*).

The other way round the desktop app asks an add-in for one thing: to open an
assembly of the working folder in a chosen model state and design view
([`open`](#open)). The add-in checks that request itself.

## Channel

| System | Channel | Who can connect |
|--------|---------|-----------------|
| Windows | named pipe `\\.\pipe\teamcraft-cad-<user SID>` | the DACL `D:P(A;;GA;;;<SID>)`: only this user; remote clients rejected; the desktop app takes the name as first instance. The add-in connects with `CurrentUserOnly` and checks that the pipe's owner is the user |
| Linux, macOS | Unix socket `cad.sock` in `$XDG_RUNTIME_DIR/teamcraft`, else `<temp>/teamcraft-<uid>` | the folder is `0700` and the user's own |

No TCP port, no secret on disk. One desktop app serves at most 8 add-ins at
once (several CAD programs or versions); a second TeamCraft window of the
same user finds the name taken and leaves it to the first.

Each message is **one line of JSON** (UTF-8, `\n`; a `\r` before it is
ignored), at most **16 KiB** with the newline. Every message has `t`, its
type. Unknown fields are ignored on both sides, so a minor addition needs no
new version.

## Add-in → desktop app

| `t` | Fields | Meaning |
|-----|--------|---------|
| `hello` | `schema` `"teamcraft.cad"`, `version` `1`, `cad` (`"inventor"`), `cad_version`, `addin_version`, `capabilities` (list, missing in older add-ins) | first line of every connection; resets the watch list. `capabilities` names what the add-in does for the desktop app: `"open"` |
| `watch` | `add`, `remove`: lists of paths, together at most **64** | the documents open in the CAD program, **incremental**; an assembly that loads hundreds of parts sends several lines. At most 4096 watched paths per connection |
| `event` | `kind`, `path`, `old_path` for `saved_as` and `renamed` | `opened`, `first_change` (the user's first change of a document after it was opened; a change the CAD program makes by itself, such as Inventor updating an assembly as it opens it, is not one), `saved`, `saved_as`, `renamed`, `closed`. Only refreshes the state – the desktop app never acts on an event |
| `intent` | `id` (number, unique per connection), `action`, `path` | the user asks for `check_out`, `check_in`, `get_latest` or `show` |
| `open_ack` | `id` of the `open`, `ok`, `text`, `window` (number or `null`) | the answer to an `open`, **before** the CAD program loads the file: taken (`window` is the handle of its main window, which the desktop app brings to the front; `text` is empty or a remark for the user: the assembly was open already) or refused (`text` says why) |
| `open_done` | `id`, `result`, `text` | the file of a taken `open` is loaded `as_asked`, `plain` (without the choice) or `failed` to open; `text` says the last two |
| `ping` | – | answered by `pong` |

Paths are the CAD program's own spelling (absolute, at most 2048 bytes, no
NUL); the desktop app sends them back unchanged in `state`, so the add-in
can match them as strings.

## Desktop app → add-in

| `t` | Fields | Meaning |
|-----|--------|---------|
| `welcome` | `schema`, `version`, `signed_in`, `user` (display name or `null`), `server_reachable` | answer to `hello` |
| `state` | see below | the state of one watched path; sent after `watch`, after events, after the desktop app changed something, and every 60 s for all watched paths |
| `intent_ack` | `id`, `ok`, `text` | the intent was taken (`ok`, `text` says where to go on: *Confirm the check-out in the TeamCraft window.*) or refused (`text` says why) |
| `open` | `id` (number), `path`, `folder`, and each of these or `null`: `project`, `model_state`, `design_view` | open this assembly in this model state and design view; sent only to an add-in whose `hello` names `open` |
| `error` | `text`, `fatal` | a line was refused; `fatal` ends the connection (wrong schema or version, too many add-ins or watched files) |
| `pong` | – | |

### `state`

A file of a revision in the working folder:

```json
{"t":"state","path":"C:\\…\\ROVER\\bracket.ipt",
 "item":"PRT-000042","revision":"A","name":"Bracket","project":"ROVER",
 "lifecycle":"in_work","lock":{"me":true,"by":"Sam Example"},
 "file":"modified","latest":null,"offline":false,
 "edit":{"ok":true,"why":null,"check_out":false},
 "summary":"WIP · Checked out by you · Changed on this computer"}
```

- `lock`: `null` when nobody holds the check-out; `by` is a display name.
- `file`: `up_to_date`, `modified`, `outdated`, `conflict`, `new`,
  `missing`, `clash`, `moved`, `moved_locally` or `null` (unknown). `moved`:
  somebody moved the file to another folder on the server (*Move to…*) and
  this copy is still at the old place – the `summary` names the new place;
  *Get latest* moves the copy once no program has it open. `moved_locally`:
  a file of the user's check-out that the user moved to another folder of
  the working folder (in the file manager) – `path` is its new place, and
  the check-in moves it on the server too. An add-in shows an unknown state
  as no file state; the `summary` says it in words.
- `latest`: the code of a newer revision, else `null`.
- `offline`: the desktop app could not ask the server; the facts are this
  computer's.
- `edit`: **may the user change this file?** `ok`; else `why` (the text to
  show) and `check_out` (a check-out would help). The desktop app decides
  it (`cadlink.rs` `edit_rule`): only a check-out of the user's own, not
  released by someone else, on a *WIP* revision is `ok`.
- `summary`: one line for the status display. Texts come from the desktop
  app, so add-ins carry no texts of their own about states.

A file that did not come from TeamCraft: `{"t":"state","path":…,
"unmanaged":"outside"|"new","summary":…,"edit":{"ok":true,…}}` – outside
the working folder, or in it but not in TeamCraft yet. Nothing to protect.

### What the add-in decides

From `state` alone (`DocState.cs`, pinned by `states[].add_in` in the
vectors):

- **warn on change**: managed and `edit.ok` is false – once per document,
  and once more when a `state` turns a safe document unsafe while it is
  open (its check-out ended); changes the CAD program makes by itself
  (`CadChanges.cs`) do not warn.
- **buttons**: for a managed file *Get latest* and *Show* always, *Check
  out* when `edit.check_out`, *Save and check in* when `lock.me`; none for
  an unmanaged file.
- **save guard**: a save of a file it would warn about asks first; without
  a connection a read-only file counts as one.

### `open`

```json
{"t":"open","id":3,"path":"C:\\…\\TeamCraft\\ROVER\\chassis.iam",
 "folder":"C:\\…\\TeamCraft","project":"C:\\…\\TeamCraft\\ROVER\\Rover.ipj",
 "model_state":"Lightweight","design_view":"Without covers"}
```

The user chose a model state and a design view in the desktop app (*Open
in…*), or the file was saved in them. The add-in takes the request only when
(`OpenRules.cs`):

- `path` is the absolute path of an `.iam` file below `folder`, the desktop
  app's working folder: compared part by part, without `..`, without a part
  that has one of `< > : " | ? *` or ends in a dot or a space, and not in
  `.teamcraft`;
- `model_state` and `design_view` are `null` or names of 1 to 512 bytes
  without control characters, `<` and `>`: a full document name is
  `chassis.iam<Model state>`. The desktop app checks the same before it asks;
  `open_names` in the vectors pins both;
- the CAD program works with `project`, when it is not `null` – the add-in
  never changes the project;
- it is not still opening an earlier one.

It answers first and loads then: a large assembly blocks the CAD program for
minutes. Refused, or without a capable add-in, the desktop app opens the file
as always and says why the choice was not used. No `open_ack` within
8 seconds means that the CAD program is busy: the request stays with the
add-in, and the desktop app does not open the file a second time. When the
CAD program does not open the file as chosen, the add-in opens it without the
choice and says so (`plain`), in its panel too.

## Versions

`version` is the major version. The desktop app refuses a `hello` with
another major (`error`, fatal, *update TeamCraft* or *update the add-in*);
the add-in refuses a `welcome` with another one. New fields and new `event`
kinds that old sides can ignore keep version 1; a new `intent` action or a
changed meaning needs version 2. A request of the desktop app that an add-in
has to know (`open`) keeps version 1 as well: the add-in announces it in
`capabilities`, and the desktop app sends it to no other.

## `cad-link.json`

The desktop app writes `%LOCALAPPDATA%\TeamCraft\cad-link.json` (Windows;
elsewhere `cad-link.json` next to the socket) at every start:
`{"schema":"teamcraft.cad.desktop","version":1,"exe":"<full path>","cad_addins":true}`.
When the pipe is missing, the add-in offers *Start TeamCraft* with that
program – only an existing `.exe` with an absolute path, file at most
64 KiB. `cad_addins` is `false` when the desktop policy `CadAddins` turned
the link off: the desktop app then opens no channel, and the add-in says
that the organization turned it off instead of offering to start TeamCraft
(missing = on, as written by older desktop apps). Pinned by
`vectors.json` `cad_link_json`.
