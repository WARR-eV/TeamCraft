// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – *Local changes* (#416): the pure part (no DOM, no
// server calls, no imports), so it can be checked on its own
// (scripts/desktop-local-changes.test.mjs). navigator.js draws the worklist
// section *Local changes* from it, shell.js counts it into the rail badge.
//
// The scan (`local_changes_scan`, desktop/src/localchanges.rs) lists the
// files of every revision in the working folder that are modified, outdated,
// in conflict, new (a companion of a tracked file, e.g. a STEP export) or
// missing. This module groups them by item and says which actions each file
// and each selection allows – all of them the commands of the Workspace tab:
//
// * Check out (keep my file) – a file changed without a check-out (its
//   read-only flag cleared): `workspace_checkout` keeps locally modified
//   files and makes the revision mine;
// * Get latest – outdated or missing files: `workspace_download` replaces
//   unchanged copies and never overwrites a local change; a file moved or
//   renamed on the server since it was fetched (*moved*, #593: the copy is
//   at `moved_from`) – the Get moves the copy to its new place first;
//   a file of my check-out moved to another folder by hand (*moved_locally*:
//   now at `path`, it left `moved_locally_from`) is left alone by a Get;
// * Get all N outdated files – a button at the top of the worklist, shown
//   only while outdated files exist, and once at the start of the app: the same `workspace_download`, per revision with `only` =
//   the places of its outdated rows (outdatedGets), so nothing else of the
//   revision is touched and a local change is never overwritten;
// * Check in – modified and new files of my own check-outs, and the ones
//   moved by hand (the check-in moves them on the server too): the Check in all
//   flow (`sendLocalChanges` in shell.js) for the selection – always every
//   changed file of a revision, since the check-in releases its check-out;
// * Merge – a conflict (changed here and on the server) is opened in its
//   Workspace tab, a check-in would be refused;
// * Discard my changes (↶, #559) – a modified file: `workspace_discard` puts
//   the server version it was copied from back (from the CAD program's backup
//   folder when a copy there matches byte for byte, else downloaded) and moves
//   the user's copy to `.teamcraft/recovered/<date>`;
// * Open folder – every row.

/** The states the list shows, in the order of their urgency. */
export var LOCAL_STATES = ["conflict", "in_use", "modified", "new", "moved_locally", "outdated", "moved", "deleted", "missing"];

/** Labels of the states in the list. */
export var LOCAL_LABEL = {
  conflict: "Conflict", modified: "Modified", "new": "New", outdated: "Outdated", moved: "Moved on the server",
  moved_locally: "Moved by you", in_use: "In use", deleted: "Deleted on the server",
  missing: "Not in working folder"
};

/**
 * How a row shows its state, outside the file name so a long name never hides
 * it: a modified file is a wrench in the colour of local changes (never the
 * lock colour), the other states keep their badge. `notCheckedOut` adds a
 * small warning triangle: the file was changed although it is locked here
 * (not checked out) – a warning, not a state, so neither a lock nor words
 * that take the name's room. `title` is the tooltip, `label` what a screen
 * reader says; `warning` is both for the triangle.
 */
export var WITHOUT_CHECKOUT_WARNING = "Changed although you have not checked it out – your CAD program saved it anyway. Check out keeps your file.";

export function localStateMark(file) {
  var label = LOCAL_LABEL[file.state] || file.state;
  var title = label;
  if (file.state === "modified") {
    title = file.without_checkout ? "Modified on this computer" : "Modified on this computer – check it in to store it on the server";
  }
  if (file.state === "moved_locally") {
    title = "Moved here on this computer from " + (file.moved_locally_from || "its old place") +
      ". Check it in: the server moves it here too.";
  }
  if (file.state === "moved") {
    title = "Moved or renamed on the server since you got it – your copy is still at " + (file.moved_from || "its old place") +
      ". Get latest moves it here; your changes stay.";
  }
  if (file.state === "in_use") title = "Cannot be read – close it in the program that holds it.";
  if (file.state === "deleted") title = "Deleted on the server – your copy is still here. Delete it, or add it again.";
  return {
    kind: file.state === "modified" ? "wrench" : "badge", label: label, title: title,
    notCheckedOut: !!file.without_checkout, warning: file.without_checkout ? WITHOUT_CHECKOUT_WARNING : null
  };
}

/** One file's key: unique over the whole scan (selection, ticks). */
export function localRowKey(rev, file) {
  return [rev.project || "", rev.item, rev.code, file.path || file.name].join("|").toLowerCase();
}

/** A revision's key: `project|item|code`, ignoring case. */
export function localRevKey(rev) {
  return [rev.project || "", rev.item, rev.code].join("|").toLowerCase();
}

/** The actions a file allows (in the order the row shows them). */
export function localRowActions(rev, file) {
  var out = [];
  if (rev.inaccessible) return ["folder"];
  var changed = file.state === "modified" || file.state === "new";
  if (file.state === "conflict") out.push("merge");
  // #716: the check-in never brings a deleted file back by itself
  if (file.state === "deleted") return [rev.checked_out ? "addagain" : "checkout", "delete", "folder"];
  if (changed && !rev.checked_out) out.push("checkout");
  // moved by hand: only ever a file of my check-out
  if ((changed || file.state === "moved_locally") && rev.checked_out) out.push("checkin");
  if (file.state === "outdated" || file.state === "missing" || file.state === "moved") out.push("get");
  if (file.state === "modified") out.push("discard");
  out.push("folder");
  return out;
}

/**
 * How a row shows its actions: `buttons` – the text buttons under the name,
 * in order; `quiet` – those drawn as a plain link instead of a button;
 * `undoIcon` – the ↶ *Discard my changes* beside the state, `undoStrong` – drawn
 * a little more visible. For a file changed **without a check-out** the ↶ is
 * the stronger one and *Check out* the quieter: the usual answer to a file
 * saved by mistake is to put the server version back, and a full *Check out*
 * button beside a faint ↶ led people to take the lock instead. `editor`: may
 * check out and in.
 */
export function localRowButtons(file, actions, editor) {
  var undo = actions.indexOf("discard") >= 0;
  var loose = !!file.without_checkout && undo;
  var buttons = actions.filter(function (a) {
    return a !== "discard" && (editor || (a !== "checkout" && a !== "checkin" && a !== "addagain"));
  });
  return {
    buttons: buttons,
    quiet: loose ? buttons.filter(function (a) { return a === "checkout"; }) : [],
    undoIcon: undo,
    undoStrong: loose
  };
}

/** A short line of the file's versions: "v4 on the server, yours v2"; a
 *  moved file (#593) first names where its copy is. */
export function localVersionText(file) {
  if (file.state === "moved_locally" && file.moved_locally_from) return "moved here from " + file.moved_locally_from;
  if (file.state === "moved" && file.moved_from) {
    var versions = localVersionText({ server_version: file.server_version, base_version: file.base_version });
    return "your copy at " + file.moved_from + (versions ? " · " + versions : "");
  }
  if (file.server_version && file.base_version && file.server_version !== file.base_version) {
    return "v" + file.server_version + " on the server, yours v" + file.base_version;
  }
  if (file.server_version) return "v" + file.server_version;
  if (file.base_version) return "yours v" + file.base_version;
  return "";
}

/** Sort order of the rows of a revision: urgency, then path. */
function localRowOrder(a, b) {
  var d = LOCAL_STATES.indexOf(a.state) - LOCAL_STATES.indexOf(b.state);
  if (d) return d;
  var pa = (a.path || a.name).toLowerCase(), pb = (b.path || b.name).toLowerCase();
  return pa < pb ? -1 : pa > pb ? 1 : 0;
}

/**
 * Groups the scan by item and attaches the actions.
 *
 * Returns `{items: [{item, project, revisions: [{…revision, key, rows:
 * [{…file, key, actions}]}]}], count, counts: {state → files}, withoutCheckout,
 * errors: ["PRT-1/A: …"], truncated, compared, remembered, tracked,
 * uncompared, versionsChecked}`. `count` is the number of files the rail
 * badge adds; `remembered` counts the revisions whose comparison is from an
 * earlier scan (#593), `uncompared` the ones no scan compared since their
 * files last changed. `versionsChecked`: every file was checked for a newer
 * version on the server (newer servers), so an outdated file is listed even
 * in a revision not compared – else it is not known yet.
 */
export function planLocalChanges(scan) {
  var out = {
    items: [], count: 0, counts: {}, withoutCheckout: 0, errors: [],
    truncated: !!(scan && scan.truncated), compared: (scan && scan.compared) || 0, tracked: (scan && scan.tracked) || 0,
    remembered: (scan && scan.remembered) || 0, versionsChecked: !!(scan && scan.versions_checked)
  };
  out.uncompared = Math.max(0, out.tracked - out.compared - out.remembered);
  LOCAL_STATES.forEach(function (s) { out.counts[s] = 0; });
  var byItem = {};
  ((scan && scan.revisions) || []).forEach(function (rev) {
    var rows = (rev.files || []).filter(function (f) { return LOCAL_STATES.indexOf(f.state) >= 0; }).map(function (f) {
      out.count++;
      out.counts[f.state]++;
      if (f.without_checkout) out.withoutCheckout++;
      return Object.assign({}, f, { key: localRowKey(rev, f), actions: localRowActions(rev, f) });
    }).sort(localRowOrder);
    if (rev.error) out.errors.push(rev.item + "/" + rev.code + ": " + rev.error);
    if (!rows.length) return;
    var itemKey = ((rev.project || "") + "|" + rev.item).toLowerCase();
    if (!byItem[itemKey]) {
      byItem[itemKey] = { item: rev.item, project: rev.project || null, revisions: [] };
      out.items.push(byItem[itemKey]);
    }
    byItem[itemKey].revisions.push(Object.assign({}, rev, { key: localRevKey(rev), rows: rows }));
  });
  out.items.sort(function (a, b) {
    var x = a.item.toLowerCase(), y = b.item.toLowerCase();
    return x < y ? -1 : x > y ? 1 : 0;
  });
  return out;
}

/**
 * The check-in of one revision when `chosen` (rows of `rev`) holds a file
 * to check in, else null. A check-in releases the check-out, so every
 * changed file of the revision goes up – not only the chosen ones – or the
 * others would be left changed without a check-out; `added` names the ones
 * that were not chosen (the dialog shows them). Conflicts are never checked
 * in: they are named in `conflicts` so the flow keeps the revision checked
 * out.
 */
export function revisionCheckin(rev, chosen) {
  function can(r) { return r.actions.indexOf("checkin") >= 0; }
  if (!chosen.some(can)) return null;
  var picked = {};
  chosen.forEach(function (r) { picked[r.key] = true; });
  var all = rev.rows.filter(can);
  return {
    project: rev.project || null, item: rev.item, code: rev.code,
    upload: all.map(function (r) { return r.name; }),
    added: all.filter(function (r) { return !picked[r.key]; }).map(function (r) { return r.name; }),
    conflicts: rev.rows.filter(function (r) { return r.state === "conflict"; }).map(function (r) { return r.name; }),
    // where the files to check in are: read for the new files they use (#561)
    paths: all.map(function (r) { return r.path; })
  };
}

/**
 * What a selection (`ticked`: row key → true) allows, one entry per
 * revision: `checkout` (revisions to check out, keeping the files), `get`
 * (revisions to get), `discard` (the rows to put back) with `discardRevs`
 * (their revisions), and `checkin` in the shape of the Check in all report
 * (`{changed: [{project, item, code, upload, added, conflicts}], unreadable:
 * []}`, for `sendLocalChanges`; see revisionCheckin – a chosen file takes
 * every changed file of its revision along).
 */
export function selectionActions(plan, ticked) {
  var out = { checkout: [], get: [], checkin: { changed: [], unreadable: [] }, discard: [], discardRevs: [], rows: 0 };
  plan.items.forEach(function (it) {
    it.revisions.forEach(function (rev) {
      var chosen = rev.rows.filter(function (r) { return ticked && ticked[r.key]; });
      if (!chosen.length) return;
      out.rows += chosen.length;
      var ref = { project: rev.project || null, item: rev.item, code: rev.code };
      if (chosen.some(function (r) { return r.actions.indexOf("checkout") >= 0; })) out.checkout.push(ref);
      if (chosen.some(function (r) { return r.actions.indexOf("get") >= 0; })) out.get.push(ref);
      var discard = chosen.filter(function (r) { return r.actions.indexOf("discard") >= 0; });
      out.discard = out.discard.concat(discard);
      if (discard.length) out.discardRevs.push(ref);
      var c = revisionCheckin(rev, chosen);
      if (c) out.checkin.changed.push(c);
    });
  });
  return out;
}

/** "3 modified · 1 conflict · 2 outdated" – the summary under the heading. */
export function localSummaryText(plan) {
  var parts = LOCAL_STATES.filter(function (s) { return plan.counts[s]; }).map(function (s) {
    return plan.counts[s] + " " + (s === "missing" ? "missing" : LOCAL_LABEL[s].toLowerCase());
  });
  if (plan.withoutCheckout) parts.push(plan.withoutCheckout + " changed without a check-out");
  return parts.join(" · ");
}

/**
 * How much of the working folder the server compared (#593), for the line
 * under *Local changes* – also when the list is empty, so "0" never reads as
 * "everything is up to date" while revisions are still unchecked. One scan
 * compares at most 100 revisions with the server; the others keep the result
 * of an earlier scan while their files are unchanged (`remembered`). Null
 * when every revision is covered.
 */
export function localCoverageText(plan) {
  if (!plan || !plan.uncompared) return null;
  var n = plan.uncompared;
  if (plan.versionsChecked) {
    return n + " of " + plan.tracked + " revisions not compared in full yet – every file was checked for a newer version";
  }
  return n + " of " + plan.tracked + " revisions not compared with the server yet – " +
    (n === 1 ? "an outdated file of it is not listed until the next checks reach it"
      : "outdated files among them are not listed until the next checks reach them");
}

/**
 * Whether an empty list may not mean "up to date" (#593): revisions were
 * not compared and their files were not checked for newer versions (an
 * older server). The worklist then keeps the section open with the line of
 * localCoverageText instead of folding it into "Local changes 0".
 */
export function localUnsure(plan) {
  return !!(plan && plan.uncompared && !plan.versionsChecked);
}

/** What a revision line says about how it was compared: "" (this scan
 *  compared it, or an earlier one – see localAsOfText), "checked for newer
 *  versions only" or "not compared with the server". */
export function localComparedText(rev) {
  if (!rev || rev.compared) return "";
  return rev.versions_checked ? "checked for newer versions only" : "not compared with the server";
}

/**
 * "as of 14:05" (or "as of 12 Dec 14:05" on another day): when an earlier
 * scan compared the revision `rev` (#593, `as_of` in ms); "" when the last
 * scan compared it. `now` is the clock (ms).
 */
export function localAsOfText(rev, now) {
  if (!rev || typeof rev.as_of !== "number") return "";
  var d = new Date(rev.as_of), today = new Date(now);
  var pad = function (n) { return (n < 10 ? "0" : "") + n; };
  var time = pad(d.getHours()) + ":" + pad(d.getMinutes());
  if (d.toDateString() === today.toDateString()) return "as of " + time;
  var months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
  return "as of " + d.getDate() + " " + months[d.getMonth()] + " " + time;
}

/** The tooltip of the ↶ button of a modified row. */
export var DISCARD_TITLE = "Discard my changes – put back the version from the server (your copy is kept)";

/**
 * The confirmation of *Discard my changes* for `rows` (rows of the plan):
 * what happens, in words for someone who has never seen it. `{ title, lines,
 * names, more, button }` – at most 8 names, `more` counts the rest.
 */
export function discardPrompt(rows) {
  var n = rows.length, loose = rows.filter(function (r) { return r.without_checkout; }).length;
  var lines = [
    "This puts back the version from the server for " + (n === 1 ? "this file" : "these " + n + " files") +
      " – exactly the version you got, byte for byte."
  ];
  if (loose) {
    lines.push((loose === n ? (n === 1 ? "It was" : "They were") : loose + " of them were") +
      " saved although you had not checked " + (loose === 1 ? "it" : "them") + " out – usually by your CAD program " +
      "(Inventor's Save All saves every file it considers changed).");
  }
  lines.push("Nothing is lost: your current " + (n === 1 ? "copy moves" : "copies move") +
    " to the folder .teamcraft/recovered in your working folder.");
  lines.push("Close " + (n === 1 ? "the file" : "these files") + " in your CAD program first, or it may save " +
    (n === 1 ? "it" : "them") + " again.");
  return {
    title: n === 1 ? "Discard your changes?" : "Discard your changes to " + n + " files?",
    lines: lines,
    names: rows.slice(0, 8).map(function (r) { return r.name; }),
    more: Math.max(0, n - 8),
    button: n === 1 ? "Discard changes" : "Discard changes to " + n + " files"
  };
}

// ------------------------------------------------ finding and ticking (#578, #576)

/**
 * Whether a row matches the search `query`: every word of it (case ignored)
 * is somewhere in the file name, its path, the item number, the group or the
 * state's label. An empty query matches every row.
 */
export function localMatches(rev, row, query) {
  var words = String(query || "").toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return true;
  var hay = [row.name, row.path, rev.item, rev.code, rev.project, LOCAL_LABEL[row.state], row.without_checkout ? "without check-out" : ""]
    .join(" ").toLowerCase();
  return words.every(function (w) { return hay.indexOf(w) >= 0; });
}

/**
 * The plan as the search shows it: the same shape as `plan.items`, with only
 * the rows that match `query`; revisions and items without a match left out.
 * `shown` counts the rows left.
 */
export function filterLocalPlan(plan, query) {
  var shown = 0;
  var items = [];
  plan.items.forEach(function (it) {
    var revisions = [];
    it.revisions.forEach(function (rev) {
      var rows = rev.rows.filter(function (r) { return localMatches(rev, r, query); });
      if (!rows.length) return;
      shown += rows.length;
      revisions.push(Object.assign({}, rev, { rows: rows }));
    });
    if (revisions.length) items.push(Object.assign({}, it, { revisions: revisions }));
  });
  return { items: items, shown: shown };
}

/**
 * The quick selections of *Local changes* – by what a row is, not one at a
 * time (#578). `loose` is #576: every file changed without a check-out, so
 * *Discard changes* can put all of them back at once.
 */
export var LOCAL_PICKS = [
  { id: "loose", label: "Changed without a check-out" },
  { id: "checkin", label: "Ready to check in" },
  { id: "get", label: "Outdated, moved or missing" },
  { id: "conflict", label: "Conflicts" },
  { id: "all", label: "All shown" },
  { id: "none", label: "None" }
];

function picked(id, row) {
  if (id === "loose") return row.state === "modified" && !!row.without_checkout;
  if (id === "checkin") return row.actions.indexOf("checkin") >= 0;
  if (id === "get") return row.actions.indexOf("get") >= 0;
  if (id === "conflict") return row.state === "conflict";
  return id === "all";
}

/** The keys of the rows of `items` (plan.items or a filtered view) that the
 *  quick selection `id` ticks. */
export function pickKeys(items, id) {
  var out = [];
  items.forEach(function (it) {
    it.revisions.forEach(function (rev) {
      rev.rows.forEach(function (r) { if (picked(id, r)) out.push(r.key); });
    });
  });
  return out;
}

/** How many rows of `items` each quick selection ticks (`{id → n}`); the
 *  menu names the count and leaves out the empty ones. */
export function pickCounts(items) {
  var out = {};
  LOCAL_PICKS.forEach(function (p) { out[p.id] = p.id === "none" ? 0 : pickKeys(items, p.id).length; });
  return out;
}

/** The ticks after a quick selection: exactly the picked rows (`none`
 *  clears). Returns a new object. */
export function applyPick(items, id) {
  var out = {};
  pickKeys(items, id).forEach(function (k) { out[k] = true; });
  return out;
}

/** The box of an item or revision line: "all" its rows ticked, "some" or
 *  "none" (the box is shown indeterminate for "some"). */
export function groupTickState(rows, ticked) {
  var n = rows.filter(function (r) { return ticked && ticked[r.key]; }).length;
  return !n ? "none" : n === rows.length ? "all" : "some";
}

/** Ticking an item or revision line: all its rows on, or all off when they
 *  were all on already. Changes `ticked` in place and returns it. */
export function toggleGroup(rows, ticked) {
  var on = groupTickState(rows, ticked) !== "all";
  rows.forEach(function (r) { if (on) ticked[r.key] = true; else delete ticked[r.key]; });
  return ticked;
}

/**
 * The plan without the rows `drop(rev, row)` names, counted again – what the
 * list shows right after a check-in or *Discard changes*, before the next
 * scan of the working folder is done (#578: the list looked as if the
 * check-in had not worked).
 */
export function withoutRows(plan, drop) {
  var out = Object.assign({}, plan, { items: [], count: 0, counts: {}, withoutCheckout: 0 });
  LOCAL_STATES.forEach(function (s) { out.counts[s] = 0; });
  plan.items.forEach(function (it) {
    var revisions = [];
    it.revisions.forEach(function (rev) {
      var rows = rev.rows.filter(function (r) { return !drop(rev, r); });
      rows.forEach(function (r) {
        out.count++;
        out.counts[r.state]++;
        if (r.without_checkout) out.withoutCheckout++;
      });
      if (rows.length) revisions.push(Object.assign({}, rev, { rows: rows }));
    });
    if (revisions.length) out.items.push(Object.assign({}, it, { revisions: revisions }));
  });
  return out;
}

/** The rows a successful check-in of the revisions `refs` (`{project, item,
 *  code}`) took care of: their modified and new files (`checkin` action). */
export function checkedInRows(refs) {
  var done = {};
  (refs || []).forEach(function (r) { done[localRevKey(r)] = true; });
  return function (rev, row) { return !!done[localRevKey(rev)] && row.actions.indexOf("checkin") >= 0; };
}

// ------------------------------------------------ Get latest for all outdated files

/** A path as the rules compare it: `\` read as `/`, case ignored. */
function pathKey(p) {
  return String(p || "").replace(/\\/g, "/").toLowerCase();
}

/**
 * *Get all N outdated files*: one `workspace_download` per revision,
 * each with `only` – the places of its **outdated** rows and nothing else.
 * A conflict, a modified or new file, a file changed without a check-out, a
 * missing or moved file is never named (the per-row *Get latest* covers
 * those); a revision no longer accessible has no Get. `[{project, item,
 * code, only: [path]}]` over the whole plan, not only the rows a search
 * shows: the button stands for the working folder.
 */
export function outdatedGets(plan) {
  var out = [];
  ((plan && plan.items) || []).forEach(function (it) {
    it.revisions.forEach(function (rev) {
      var only = rev.rows.filter(function (r) {
        return r.state === "outdated" && !r.without_checkout && r.actions.indexOf("get") >= 0;
      }).map(function (r) { return r.path; });
      if (only.length) out.push({ project: rev.project || null, item: rev.item, code: rev.code, only: only });
    });
  });
  return out;
}

/** How many files `gets` (outdatedGets) replace. */
export function outdatedCount(gets) {
  return (gets || []).reduce(function (n, g) { return n + g.only.length; }, 0);
}

/** The button's text – it names the count; null when there is nothing to
 *  get (the button is then not drawn at all). */
export function outdatedButtonText(n) {
  if (!n) return null;
  return n === 1 ? "Get 1 outdated file" : "Get all " + n + " outdated files";
}

/**
 * Whether the start of the app gets the outdated files by itself: once per
 * start (`done`), only when the app started signed in – the run of the first
 * sign-in shows the user around instead –, and not switched off in the
 * settings (`session.get_at_start`). The working folder needs no question of
 * its own: a copy is outdated only where the user got files before, which
 * *Getting started* takes as a chosen folder too.
 */
export function getsAtStart(session, ctx) {
  return !!(session && ctx && ctx.signedInAtStart === true && !ctx.done && session.get_at_start !== false);
}

/** `drop(rev, row)` for the outdated rows at the places `gets`
 *  (outdatedGets) names: they leave the list at the click, until the Gets
 *  ended (holdLocalRows in shell.js). */
export function outdatedRows(gets) {
  var named = {};
  (gets || []).forEach(function (g) {
    g.only.forEach(function (p) { named[localRevKey(g) + "|" + pathKey(p)] = true; });
  });
  return function (rev, row) { return row.state === "outdated" && !!named[localRevKey(rev) + "|" + pathKey(row.path)]; };
}

/**
 * The paths among `only` that a `workspace_download` answer `res` did not
 * bring up to date: kept (changed meanwhile – never overwritten), a place
 * taken by another file (`clashes`), failed (`"<path>: <reason>"`), or not
 * reached because the Get was stopped.
 */
function notGot(only, res) {
  var problems = {};
  (res.kept || []).forEach(function (k) { problems[pathKey(k)] = true; });
  (res.clashes || []).forEach(function (c) { problems[pathKey(c.path)] = true; });
  var failed = (res.failed || []).map(pathKey);
  var done = {};
  (res.downloaded || []).forEach(function (d) { done[pathKey(d)] = true; });
  return only.filter(function (p) {
    var k = pathKey(p);
    if (problems[k]) return true;
    if (failed.some(function (f) { return f === k || f.indexOf(k + ": ") === 0; })) return true;
    return !!res.cancelled && !done[k];
  });
}

/**
 * What the run of outdatedGets did: `results` – one `{get, res}` per
 * revision that answered, `errors` – one `{get, error}` per revision whose
 * call failed as a whole. Returns `{got, total, problems: ["PRT-1/A: …"],
 * drop}`: `got` counts the files replaced, `problems` names every file or
 * revision that was not (the rest ran on), and `drop(rev, row)` names the
 * outdated rows that stay out of the list until the next scan confirms it
 * (outdatedRows; `hold.settle` of holdLocalRows in shell.js – the other rows
 * come back).
 */
export function outdatedOutcome(results, errors) {
  var gone = [], problems = [], total = 0, got = 0;
  (results || []).forEach(function (r) {
    var left = notGot(r.get.only, r.res || {});
    var leftKeys = {};
    left.forEach(function (p) { leftKeys[pathKey(p)] = true; });
    total += r.get.only.length;
    var replaced = r.get.only.filter(function (p) { return !leftKeys[pathKey(p)]; });
    got += replaced.length;
    gone.push({ project: r.get.project, item: r.get.item, code: r.get.code, only: replaced });
    var res = r.res || {};
    (res.kept || []).forEach(function (k) { problems.push(r.get.item + "/" + r.get.code + ": " + k + " – changed here, kept"); });
    (res.clashes || []).forEach(function (c) { problems.push(r.get.item + "/" + r.get.code + ": " + c.path + " – the place is taken by " + c.with); });
    (res.failed || []).forEach(function (f) { problems.push(r.get.item + "/" + r.get.code + ": " + f); });
    if (res.cancelled) problems.push(r.get.item + "/" + r.get.code + ": stopped");
  });
  (errors || []).forEach(function (e) {
    total += e.get.only.length;
    problems.push(e.get.item + "/" + e.get.code + ": " + e.error);
  });
  return {
    got: got, total: total, problems: problems,
    drop: outdatedRows(gone)
  };
}

/** The toast after the run: "Got the latest version of 7 outdated files."
 *  or "… of 5 of 7 outdated files. Not replaced: …". */
export function outdatedToastText(outcome) {
  var o = outcome;
  var head = o.got === o.total
    ? "Got the latest version of " + o.total + " outdated " + (o.total === 1 ? "file" : "files")
    : "Got the latest version of " + o.got + " of " + o.total + " outdated files";
  return head + (o.problems.length ? ". Not replaced: " + o.problems.join("; ") : ".");
}

/** The rows *Discard changes* put back: the paths of its `restored` and
 *  `unchanged` (case ignored, `\` read as `/`). */
export function discardedRows(paths) {
  var done = {};
  (paths || []).forEach(function (p) { done[String(p).replace(/\\/g, "/").toLowerCase()] = true; });
  return function (rev, row) { return !!done[String(row.path || "").replace(/\\/g, "/").toLowerCase()]; };
}

// ------------------------------------------------ rows taken out before the scan (#578)
//
// A click that takes care of rows (Discard changes, a check-in) takes them
// out of the list at once – long before the next scan of the working folder
// confirms it. Each such **drop** is `{ drop(rev, row), pending, at }`:
// `pending` while its work still runs (the rows are hidden, not yet gone),
// then settled with `at`, a number of the same counter as the start of a
// scan (shell.js). A scan that began before a drop settled may still have
// seen the files: the drop applies to it. A scan that began after it did not.

/** The drops a scan begun at `started` still needs: every pending one and
 *  every one settled after it began. */
export function liveDrops(drops, started) {
  return (drops || []).filter(function (d) { return d.pending || d.at > started; });
}

/** The plan *Local changes* shows: the scan's `base` (begun at `started`)
 *  without the rows of its live drops. */
export function shownLocalPlan(base, drops, started) {
  var live = liveDrops(drops, started);
  if (!live.length) return base;
  return withoutRows(base, function (rev, row) {
    return live.some(function (d) { return d.drop(rev, row); });
  });
}

/** The question before *Delete locally* of a file deleted on the server
 *  (#716). */
export function deleteDeletedPrompt(name) {
  return {
    title: "Delete the local copy?",
    text: name + " was deleted on the server. An unchanged copy is deleted; a changed one moves to the folder " +
      ".teamcraft/recovered in your working folder. Close the file in your CAD program first.",
    button: "Delete locally"
  };
}
