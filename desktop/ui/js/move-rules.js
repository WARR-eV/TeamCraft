// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – the pure rules of *Move to…* (move-dialog.js): the
// request of POST /files/move, the texts of its preview, the button, Undo
// and the local copies that follow (workspace_follow_moves). No DOM, no
// server – unit-tested by scripts/desktop-move-rules.test.mjs.
// Part of the desktop UI (ES modules, no build step; js/main.js starts it).

/**
 * A folder as typed, made like the server stores it: `\` → `/`, no empty
 * segments, no spaces around a segment, no leading or trailing `/`.
 * (The server checks the rest – `..`, drive letters, names Windows refuses.)
 */
export function moveFolderClean(text) {
  return String(text || "")
    .replace(/\\/g, "/")
    .split("/")
    .map(function (s) { return s.trim(); })
    .filter(function (s) { return s; })
    .join("/");
}

/** Where a folder is, for a sentence: `the top of the group` or the path. */
export function movePlaceText(folder) {
  return folder ? folder : "the top of the group";
}

/** `n file(s)` */
export function moveCount(n) {
  return n + (n === 1 ? " file" : " files");
}

/** The body of POST /files/move: every file (`{file_id}`) to `folder`. */
export function moveRequest(files, folder, dryRun) {
  var to = moveFolderClean(folder);
  return {
    files: (files || []).map(function (f) { return { file: f.file_id, folder: to }; }),
    dry_run: !!dryRun
  };
}

/** The request that moves only what the preview `plan` showed as movable. */
export function moveMovable(plan) {
  return {
    files: ((plan && plan.lines) || [])
      .filter(function (l) { return l.status === "move"; })
      .map(function (l) { return { file: l.file_id, folder: l.to }; }),
    dry_run: false
  };
}

/** Undo of an applied move: the moved files back to the folders they left. */
export function moveUndo(plan) {
  return {
    files: ((plan && plan.lines) || [])
      .filter(function (l) { return l.status === "move"; })
      .map(function (l) { return { file: l.file_id, folder: l.from }; }),
    dry_run: false
  };
}

/** The moved files for workspace_follow_moves (their copies on this computer). */
export function moveFollowList(plan) {
  return ((plan && plan.lines) || [])
    .filter(function (l) { return l.status === "move"; })
    .map(function (l) {
      return { file_id: l.file_id, project_code: l.project_code || null, filename: l.filename, from: l.from, to: l.to };
    });
}

/**
 * The state of the dialog's main button for the preview `plan` of the
 * folder `folder` (as typed): `{ enabled, label, note }`. It is enabled only
 * for a preview of exactly that folder with something to move – so the move
 * that runs is always the one that was shown.
 */
export function moveButton(plan, folder, previewedFor) {
  var to = moveFolderClean(folder);
  if (!plan || previewedFor !== to) return { enabled: false, label: "Move", note: "" };
  var moving = plan.moving || 0, refused = plan.refused || 0;
  if (!moving) {
    return {
      enabled: false, label: "Move",
      note: refused ? "None of these files can move – see the reasons above." : "Everything is in " + movePlaceText(to) + " already."
    };
  }
  return {
    enabled: true,
    label: "Move " + moveCount(moving),
    note: refused ? moveCount(refused) + " cannot move and stay" + (refused === 1 ? "s" : "") + " where " + (refused === 1 ? "it is" : "they are") + "." : ""
  };
}

/** One line of the preview: `{ text, kind, reason, usedBy }`. */
export function moveLineText(l) {
  if (l.status === "refused") {
    return { text: l.filename + " stays in " + movePlaceText(l.from), kind: "refused", reason: l.reason || "", usedBy: "" };
  }
  if (l.status === "unchanged") {
    return { text: l.filename + " is in " + movePlaceText(l.to) + " already", kind: "unchanged", reason: "", usedBy: "" };
  }
  var used = l.used_by || [];
  return {
    text: l.filename + ": " + movePlaceText(l.from) + " → " + movePlaceText(l.to),
    kind: "move",
    reason: "",
    usedBy: used.length ? "Used by " + used.join(", ") + " – open " + (used.length === 1 ? "it" : "them") +
      " once after the move and save if your CAD program asks for the new place." : ""
  };
}

/** The toast after a move: `Moved 3 files to Design/Brake.` */
export function moveDoneText(plan) {
  var lines = (plan && plan.lines) || [];
  var moved = lines.filter(function (l) { return l.status === "move"; });
  var targets = moved.map(function (l) { return l.to; }).filter(function (t, i, all) { return all.indexOf(t) === i; });
  var where = targets.length === 1 ? " to " + movePlaceText(targets[0]) : "";
  return "Moved " + moveCount(moved.length) + where + ".";
}

/**
 * What happened to the copies on this computer (`outcomes` of
 * workspace_follow_moves): a sentence, or "" when there was nothing to do
 * and nothing was kept.
 */
export function moveFollowText(outcomes) {
  var list = outcomes || [];
  var moved = list.filter(function (o) { return o.result === "moved"; }).length;
  var kept = list.filter(function (o) { return o.result !== "moved" && o.result !== "not_here"; });
  var parts = [];
  if (moved) parts.push(moved === 1 ? "Your copy moved too." : "Your " + moved + " copies moved too.");
  if (kept.length === 1) parts.push(kept[0].message || (kept[0].filename + " stayed at its old place on this computer."));
  else if (kept.length) parts.push(kept.length + " copies stayed at their old place on this computer: " + kept.map(function (o) { return o.filename; }).join(", ") + ".");
  return parts.join(" ");
}

/**
 * The folders of the group (`all`, sorted) that fit what was typed: those
 * that start with it first, then those that contain it; at most `limit`.
 */
export function moveFolderMatches(all, text, limit) {
  var t = moveFolderClean(text).toLowerCase();
  var list = all || [];
  if (!t) return list.slice(0, limit);
  var starts = [], has = [];
  list.forEach(function (f) {
    var low = f.toLowerCase();
    if (low.indexOf(t) === 0) starts.push(f);
    else if (low.indexOf(t) > 0) has.push(f);
  });
  return starts.concat(has).slice(0, limit);
}

/** Whether `folder` (as typed) is a folder the group has already (`all`). */
export function moveFolderKnown(all, folder) {
  var t = moveFolderClean(folder).toLowerCase();
  if (!t) return true;
  return (all || []).some(function (f) { return f.toLowerCase() === t; });
}

/** The text of a failed preview or move. An older server has no
 *  `POST /files/move`: the path then matches `/files/{id}`, which takes no
 *  POST (405). */
export function moveErrorText(err) {
  if (err && err.status === 405) return "This server cannot move files yet – it needs TeamCraft 0.2.18 or later. Ask your administrator to update it.";
  if (!err) return "Unknown error";
  if (typeof err === "string") return err;
  return err.message || JSON.stringify(err);
}
