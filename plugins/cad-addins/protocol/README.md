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
([`open`](#open)), and to put a part or an assembly into the assembly being
edited ([`place`](#place)). The add-in checks both requests itself.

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
| `hello` | `schema` `"teamcraft.cad"`, `version` `1`, `cad` (`"inventor"`), `cad_version`, `addin_version`, `capabilities` (list, missing in older add-ins) | first line of every connection; resets the watch list. `capabilities` names what the add-in does for the desktop app: `"open"`, `"place"` |
| `watch` | `add`, `remove`: lists of paths, together at most **64** | the documents open in the CAD program, **incremental**; an assembly that loads hundreds of parts sends several lines. At most 4096 watched paths per connection |
| `event` | `kind`, `path`, `old_path` for `saved_as` and `renamed` | `opened`, `first_change` (the user's first change of a document after it was opened; a change the CAD program makes by itself, such as Inventor updating an assembly as it opens it, is not one), `saved`, `saved_as`, `renamed`, `closed`. Only refreshes the state – the desktop app never acts on an event |
| `intent` | `id` (number, unique per connection), `action`, `path`; `paths` for `check_out_many` | the user asks for an [action](#actions) |
| `open_ack` | `id` of the `open`, `ok`, `text`, `window` (number or `null`) | the answer to an `open`, **before** the CAD program loads the file: taken (`window` is the handle of its main window, which the desktop app brings to the front; `text` is empty or a remark for the user: the assembly was open already) or refused (`text` says why; `busy`, only when `true`: because an earlier file is still opening) |
| `open_done` | `id`, `result`, `text` | the file of a taken `open` is loaded `as_asked`, `plain` (without the choice) or `failed` to open; `text` says the last two |
| `active` | `path` (string or `null`) | the assembly being edited now, `null` when none is; sent on every change, and after `welcome`, only to an app whose `welcome` names `place`. The app uses it for nothing but showing *Place in Inventor* |
| `place_ack` | `id` of the `place`, `ok`, `text`, `window` (number or `null`) | the answer to a `place`, before anything is loaded: taken or refused (`text` says why) |
| `place_done` | `id`, `result`, `text` | a taken `place`: `picking` (the user clicks the spot now), `placed` (at the origin) or `failed`; `text` says it in words |
| `ping` | – | answered by `pong` |

Paths are the CAD program's own spelling (absolute, at most 2048 bytes, no
NUL); the desktop app sends them back unchanged in `state`, so the add-in
can match them as strings.

## Desktop app → add-in

| `t` | Fields | Meaning |
|-----|--------|---------|
| `welcome` | `schema`, `version`, `signed_in`, `user` (display name or `null`), `server_reachable`, `capabilities` (list, missing in older apps) | answer to `hello`. `capabilities` names the [actions](#actions) the app takes beyond the first four, and `"place"` when it wants `active` |
| `state` | see below | the state of one watched path; sent after `watch`, after events, after the desktop app changed something, and every 60 s for all watched paths |
| `intent_ack` | `id`, `ok`, `text` | the intent was taken (`ok`, `text` says where to go on: *Confirm the check-out in the TeamCraft window.*) or refused (`text` says why) |
| `open` | `id` (number), `path`, `folder`, and each of these or `null`: `project`, `model_state`, `design_view` | open this assembly in this model state and design view; sent only to an add-in whose `hello` names `open` |
| `place` | `id` (number), `path`, `folder`, `into` | put this part or assembly into the assembly being edited; sent only to an add-in whose `hello` names `place` and that has named an assembly in `active` |
| `error` | `text`, `fatal` | a line was refused; `fatal` ends the connection (wrong schema or version, too many add-ins or watched files) |
| `pong` | – | |

### Actions

`intent.action`. The first four work with every desktop app. An add-in sends
one of the others only when the app's `welcome` names it in `capabilities`,
which today is `["check_out_many","check_in_all","get_outdated","new_item","place"]`
(`place` is no action: see [`place`](#place)).

| `action` | `path` | What the user gets in the TeamCraft window |
|----------|--------|--------------------------------------------|
| `check_out` | a file from TeamCraft | a question, then the check-out |
| `check_in` | a file from TeamCraft | the check-in dialog of its revision |
| `get_latest` | a file from TeamCraft | the Get dialog of its revision |
| `show` | a file from TeamCraft | its revision |
| `check_out_many` | the file it is about first; `paths`: 1 to 64 paths, `path` among them, all files from TeamCraft | one question that lists the revisions (each once), *Check out N*. No tab per part. The ones that fail are named with the reason, the others are checked out |
| `check_in_all` | a file in the working folder; empty when none is open | the dialog *Check in all* |
| `get_outdated` | a file in the working folder | a question that lists the outdated copies among the files **this add-in watches**, then *Get* for those only. Changed files and conflicts are never touched |
| `new_item` | a saved file in the working folder that is not from TeamCraft | the dialog of *New on this computer* for it |

`intent_ack` says what to do next in the TeamCraft window, or why the request
was refused: a file outside the working folder (or in `.teamcraft`), a file
the action is not for (the text names it; `new_item` of a file from
TeamCraft: *bracket.ipt is in TeamCraft already.*), a `new_item` of a file
not saved yet, or a `get_outdated` with no file from TeamCraft open.
A line that does not fit is answered with `error` instead: an unknown action,
or a `check_out_many` without `paths`, with more than 64, with an unusable
path or without `path` among them. The 16 KiB limit holds for the whole line:
an add-in with very long paths sends fewer files.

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
- **buttons**: none without a connection. For a managed file *Get latest* and
  *Show* always, *Check out* when `edit.check_out`, *Save and check in* when
  `lock.me`; for an unmanaged file only *New item*, when it is `new`. Actions
  for several files and *New item* only when `welcome.capabilities` names them.
- **what a save writes**: nothing is asked before a save. A file it would warn
  about is **left out** (the save of that file is cancelled), and one message
  after the save operation lists what was left out. Without a `state` yet, a
  read-only file is left out while connected. Without a connection nothing is
  known: the save goes through (the CAD program itself does not write a
  read-only file) and a message names the files that may not be checked out by
  the user. With the user's option off, files are saved and listed afterwards.
  A file replaced on disk since the program loaded it (a newer version) is
  **never** written, whatever the option says.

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
- it is not still opening an earlier one. This refusal carries
  `"busy": true`: the desktop app then opens nothing else either.

The click that asks for the file is the user's: before it sends `open`, the
desktop app allows the add-in's process (on Windows, the one at the other end
of the pipe) to take the foreground, and the add-in brings the CAD program to
the front – also for a refusal with `busy`. A question the CAD program asks
while it loads is then visible; neither side answers or suppresses it. The
desktop app says *Opened* only with `open_done`; until then, after a few
seconds, that the program is opening the file and may be waiting for an
answer.

It answers first and loads then: a large assembly blocks the CAD program for
minutes. Refused, or without a capable add-in, the desktop app opens the file
as always and says why the choice was not used. No `open_ack` within
8 seconds means that the CAD program is busy: the request stays with the
add-in, and the desktop app does not open the file a second time. When the
CAD program does not open the file as chosen, the add-in opens it without the
choice and says so (`plain`), in its panel too.

### `place`

```json
{"t":"place","id":5,"path":"C:\\…\\TeamCraft\\ROVER\\bracket.ipt","folder":"C:\\…\\TeamCraft",
 "into":"C:\\…\\TeamCraft\\ROVER\\chassis.iam"}
```

The user clicked *Place in Inventor* in the desktop app, which first got the
missing and outdated files (nothing is checked out). The add-in takes the
request only when (`PlaceRules.cs`):

- `path` is an `.ipt` or `.iam` file below `folder`, by the rules of
  [`open`](#open);
- the assembly being edited is `into`, the one the user chose in the app (as
  `active` named it) – another one takes nothing, and the answer names both;
- it is not the file itself, nor used by the file (an assembly cannot contain
  itself). The add-in looks only into a file the CAD program has loaded
  already; for any other the CAD program's own check holds;
- that assembly is checked out by the user, or new in the working folder;
- its file is not behind the server (*Get latest first*) and not replaced
  since the CAD program loaded it (*Reload it first*);
- no command runs and no dialog is open.

A request the add-in cannot carry out within 20 seconds of receiving it (the
CAD program's thread is busy) is dropped, with that reason.

The add-in starts the CAD program's own place command, so the user clicks the
spot. Where that is not possible it asks, then places at the origin as one
undo step. No `place_ack` within 8 seconds means that the CAD program is busy.
The newest `active` decides which of several add-ins is asked.

## Versions

`version` is the major version. The desktop app refuses a `hello` with
another major (`error`, fatal, *update TeamCraft* or *update the add-in*);
the add-in refuses a `welcome` with another one. New fields and new `event`
kinds that old sides can ignore keep version 1; a changed meaning needs
version 2. What the other side has to know keeps version 1 as well when it is
announced in `capabilities` and sent to no other: a request of the desktop
app (`open`, `place`, named in `hello`), a new `intent` action (named in `welcome`).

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
