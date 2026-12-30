// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – the pure rules of the *Check in all* dialog
// (checkin-all.js): its rows (check-outs with changes, the ones that stay
// checked out, the ones without changes), the grey suggestion of each
// *Describe change* field, the comment a row checks in with and how wide the
// dialog grows while the user types. No DOM, no server – unit-tested by
// scripts/desktop-checkin-all-rules.test.mjs.
// Part of the desktop UI (ES modules, no build step; js/main.js starts it).

/** The longest comment a row checks in with (the single *Check in…* field takes as much). */
export const COMMENT_MAX = 2000;

/** The comment of a check-in without a suggestion of its own. */
export const DEFAULT_COMMENT = "Checked in with Check in all";

/** The widest a growing dialog gets, as width : height. */
export const MAX_ASPECT = 16 / 9;

function baseName(p) {
  var s = String(p || "");
  var i = Math.max(s.lastIndexOf("/"), s.lastIndexOf("\\"));
  return i >= 0 ? s.slice(i + 1) : s;
}

/** "a.ipt", "a.ipt and b.ipt", "a.ipt, b.ipt and c.ipt", "a.ipt and 3 more files". */
export function nameList(list) {
  return joinNames((list || []).map(baseName).filter(function (n) { return n; }));
}

function joinNames(names) {
  if (names.length <= 2) return names.join(" and ");
  if (names.length === 3) return names[0] + ", " + names[1] + " and " + names[2];
  return names[0] + " and " + (names.length - 1) + " more files";
}

/**
 * The grey suggestion of a check-out with local changes (a row of the
 * `workspace_local_changes` report: `upload`, with `added` and `moved` the
 * new and the moved files among them): "Updated a.ipt, added b.ipt, moved
 * c.ipt". The modified files are the uploads that are neither.
 */
export function changeSuggestion(change) {
  var c = change || {};
  var added = c.added || [];
  var moved = c.moved || [];
  var modified = (c.upload || []).filter(function (n) { return added.indexOf(n) < 0 && moved.indexOf(n) < 0; });
  var parts = [];
  [["Updated", modified], ["Added", added], ["Moved", moved]].forEach(function (p) {
    if (!p[1].length) return;
    parts.push((parts.length ? p[0].toLowerCase() : p[0]) + " " + nameList(p[1]));
  });
  return parts.length ? parts.join(", ") : DEFAULT_COMMENT;
}

/** The comment a row checks in with: what the user typed (one line), else its suggestion. */
export function commentFor(typed, suggestion) {
  var text = String(typed || "").replace(/\s*[\r\n]+\s*/g, " ").trim();
  return (text || String(suggestion || "") || DEFAULT_COMMENT).slice(0, COMMENT_MAX);
}

/**
 * The rows of the dialog, from the worklist's check-outs (`checkouts`: name,
 * item_number, code, thumbnail fields) and the comparison with the working
 * folder (`report`: changed, clean, unreadable – each with the revision `id`):
 *
 * - `changed`: check-outs whose modified, new or moved files are checked in –
 *   with the grey `suggestion` of their *Describe change* field;
 * - `kept`: changed check-outs that stay checked out – a conflict (merge it
 *   first) or a working folder that could not be compared – with a `note`;
 * - `clean`: check-outs without local changes (their locks are released).
 *
 * Each row: `{id, number, code, name, title, entry}` – `entry` the worklist
 * row (its picture), `title` the tooltip with the full name, `gone` the files
 * that are not in the working folder any more (`report.gone`: `{name, path}`),
 * `deleted` the changed files that were deleted on the server
 * (`report.deleted`, #716).
 */
export function checkinAllRows(checkouts, report) {
  var byId = {};
  (checkouts || []).forEach(function (r) { if (r && r.id) byId[r.id] = r; });
  var r = report || {};
  var gone = {};
  (r.gone || []).forEach(function (g) { gone[g[0]] = g[1]; });
  var deleted = {};
  (r.deleted || []).forEach(function (d) { deleted[d[0]] = d[1]; });
  function row(ref, extra) {
    var entry = byId[ref.id] || null;
    var number = ref.item || (entry && entry.item_number) || "";
    var code = ref.code || (entry && entry.code) || "";
    var name = (entry && entry.name) || number;
    var out = {
      id: ref.id, number: number, code: code, name: name, entry: entry,
      title: number + (code ? "/" + code : "") + (name && name !== number ? " – " + name : ""),
      gone: gone[ref.id] || [],
      deleted: deleted[ref.id] || []
    };
    Object.keys(extra || {}).forEach(function (k) { out[k] = extra[k]; });
    return out;
  }
  var changed = [];
  var kept = [];
  (r.changed || []).forEach(function (c) {
    var files = c.upload || [];
    if ((c.conflicts || []).length) {
      kept.push(row(c, { note: "Conflict in " + nameList(c.conflicts) + " – stays checked out, merge it in its Workspace tab first" }));
      return;
    }
    var out = row(c, { suggestion: changeSuggestion(c), change: c });
    out.title += " – " + nameList(files);
    changed.push(out);
  });
  (r.unreadable || []).forEach(function (u) {
    kept.push(row(u[0] || {}, { note: "Could not be compared – stays checked out (" + u[1] + ")" }));
  });
  var clean = (r.clean || []).map(function (c) { return row(c); });
  return { changed: changed, kept: kept, clean: clean };
}

function plural(n, one, many) { return n + " " + (n === 1 ? one : many); }

/** The text on top of the dialog. */
export function checkinAllIntro(rows) {
  var changed = rows.changed.length;
  var kept = rows.kept.length;
  var clean = rows.clean.length;
  var parts = [];
  if (changed) {
    parts.push(plural(changed, "checked-out item has", "checked-out items have") + " changed files. Describe each change – " +
      "a field you leave empty checks in with its grey suggestion.");
  }
  if (kept) parts.push(plural(kept, "item stays", "items stay") + " checked out (see the note in its row).");
  if (clean) {
    parts.push((changed || kept ? "" : "None of your check-outs has changed files. ") +
      plural(clean, "check-out without changes is", "check-outs without changes are") + " checked in too – this releases " +
      (clean === 1 ? "its lock." : "their locks."));
  }
  return parts.join(" ");
}

/** The notice about files that were deleted or renamed by hand in a check-out
 *  that is checked in: "Not in the working folder: a.stp (PRT-3/A)."; "" for none. `newNames(path)`
 *  names the new files one may have been renamed to (checkin-new-rules.js
 *  possibleNewNames). */
export function goneNotice(rows, newNames) {
  var list = [];
  rows.changed.concat(rows.clean).forEach(function (r) {
    if (!r.gone || !r.gone.length) return;
    var names = r.gone.map(function (g) {
      if (typeof g === "string") return g;
      var maybe = newNames ? newNames(g.path) : [];
      return baseName(g.name) + (maybe.length ? " (renamed to " + maybe.join(" or ") + "?)" : "");
    });
    list.push(joinNames(names) + " (" + r.number + (r.code ? "/" + r.code : "") + ")");
  });
  return list.length ? "Not in the working folder: " + list.join(", ") + ". The server keeps its version. Changes in a renamed file are " +
    "not checked in – give the file its old name back first." : "";
}

/** The notice about changed files that were deleted on the server (#716):
 *  the check-in does not bring them back; "" for none. */
export function deletedNotice(rows) {
  var list = [];
  rows.changed.concat(rows.clean).forEach(function (r) {
    if (r.deleted && r.deleted.length) list.push(nameList(r.deleted) + " (" + r.number + (r.code ? "/" + r.code : "") + ")");
  });
  return list.length ? "Deleted on the server, your changes stay on this computer: " + list.join(", ") +
    ". A check-in does not bring them back – tick Add again in Check in… of that item." : "";
}

/**
 * How wide the dialog is while the user types: its width when it opened
 * (`base`) plus what the longest *Describe change* text needs beyond the
 * field (`needed` – the text's width – minus `field`, the field's width
 * when the dialog opened), at most as wide as 16:9 of the dialog's height
 * (`height`) and never wider than the window allows (`viewport`) – nor ever
 * narrower than `base`. Beyond that the field wraps: its row grows by a line.
 */
export function dialogWidth(m) {
  var base = Math.max(0, m.base || 0);
  var max = Math.max(base, Math.min(m.viewport || base, Math.floor((m.height || 0) * MAX_ASPECT)));
  var want = base + Math.max(0, Math.ceil((m.needed || 0) - (m.field || 0)));
  return Math.min(want, max);
}

/** The result line when everything went through (a toast, no second dialog). */
export function checkedInText(count, extra) {
  return plural(count, "check-out", "check-outs") + " checked in" + (extra ? " – " + extra : "");
}
