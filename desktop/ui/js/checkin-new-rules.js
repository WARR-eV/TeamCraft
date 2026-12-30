// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – new files in a check-in (#561): the pure part (no DOM,
// no server calls, no imports), so it can be checked on its own
// (scripts/desktop-checkin-new.test.mjs). checkin-new.js shows the step and
// creates the items.
//
// The everyday case: a designer checks out an assembly, makes new parts and a
// new sub-assembly in the CAD program and saves. The new files are under *New
// on this computer*, the assembly under *Local changes*. Checked in first,
// the assembly's *Update the BOM from the CAD file* cannot find the new
// files – so *Check in all*, *Check in selected* and *Check in…* offer them
// first: ticked when a file being checked in uses them (or a new file that
// is used, and so on), unticked otherwise. Items are created in an order
// where every file comes after the new files it uses (parts first), then
// the check-ins run.
//
// The answer of the desktop command `new_files_used_by` (src/newrefs.rs): for
// each source file the indices of the names it uses.

/** The plural of a count: `1 new file`, `3 new files`. */
function count(n, one, many) { return n + " " + (n === 1 ? one : many); }

/** The model file of a suggestion of *New on this computer* (its first file,
 *  planNewFiles puts the model first). */
function modelFile(s) { return (s.files && s.files[0]) || { name: s.name, rel: "" }; }

/** The name a row shows for a suggestion: its model file's name. */
export function newFileName(s) { return modelFile(s).name; }

/**
 * What `new_files_used_by` is asked: `checkins` are the files being checked
 * in (`{rel, name}`), `suggestions` those of *New on this computer*. Every
 * new assembly is read as well (the parts a new sub-assembly uses). Returns
 * `{sources: [rel], names: [name], from: [{checkin}|{key}], keys: [key]}` –
 * `from[i]` says what `sources[i]` is, `keys[j]` the suggestion of `names[j]`.
 */
export function usedByRequest(checkins, suggestions) {
  var out = { sources: [], names: [], from: [], keys: [] };
  (checkins || []).forEach(function (c) {
    if (!c || !c.rel) return;
    out.sources.push(c.rel);
    out.from.push({ checkin: c.name || c.rel.split("/").pop() });
  });
  (suggestions || []).forEach(function (s) {
    var m = modelFile(s);
    out.names.push(m.name);
    out.keys.push(s.key);
    if (s.type === "assembly" && m.rel) {
      out.sources.push(m.rel);
      out.from.push({ key: s.key });
    }
  });
  return out;
}

/**
 * The offer of the step: one row per suggestion, `{s, ticked, usedBy}` –
 * `usedBy` the name of the file that uses it (a file being checked in, or a
 * new file that is ticked itself), null when nothing being checked in uses
 * it. Ticked rows first, in the order they were found (directly used ones
 * first), then the others by name. `uses` maps a suggestion key to the keys
 * of the new files it uses (for creationOrder). `answer` is the answer of
 * `new_files_used_by` (null when it failed: nothing ticked).
 */
export function newFilesOffer(suggestions, request, answer) {
  var byKey = {}, uses = {}, direct = [], usedBy = {};
  (suggestions || []).forEach(function (s) { byKey[s.key] = s; uses[s.key] = []; });
  (answer || []).forEach(function (found, i) {
    var from = request.from[i];
    if (!from) return;
    (found || []).forEach(function (j) {
      var key = request.keys[j];
      if (!key || !byKey[key]) return;
      if (from.checkin != null) {
        if (!(key in usedBy)) { usedBy[key] = from.checkin; direct.push(key); }
      } else if (from.key !== key && uses[from.key] && uses[from.key].indexOf(key) < 0) {
        uses[from.key].push(key);
      }
    });
  });
  // what the directly used new files use, and so on (breadth first)
  var order = direct.slice();
  for (var i = 0; i < order.length; i++) {
    uses[order[i]].forEach(function (key) {
      if (key in usedBy) return;
      usedBy[key] = newFileName(byKey[order[i]]);
      order.push(key);
    });
  }
  var rows = order.map(function (key) { return { s: byKey[key], ticked: true, usedBy: usedBy[key] }; });
  var rest = (suggestions || []).filter(function (s) { return !(s.key in usedBy); }).sort(function (a, b) {
    return newFileName(a).toLowerCase().localeCompare(newFileName(b).toLowerCase());
  });
  rest.forEach(function (s) { rows.push({ s: s, ticked: false, usedBy: null }); });
  return { rows: rows, uses: uses };
}

/**
 * The order the chosen suggestions become items in: every one after the new
 * files it uses (so the BOM of a new sub-assembly finds its new parts), parts
 * before assemblies where nothing else decides, otherwise as chosen. A cycle
 * (two files naming each other) is broken where it is met.
 */
export function creationOrder(chosen, uses) {
  var keys = {}, done = {}, out = [];
  (chosen || []).forEach(function (s) { keys[s.key] = s; });
  function visit(s, path) {
    if (done[s.key] || path[s.key]) return;
    path[s.key] = true;
    ((uses && uses[s.key]) || []).forEach(function (k) { if (keys[k]) visit(keys[k], path); });
    done[s.key] = true;
    out.push(s);
  }
  var parts = (chosen || []).filter(function (s) { return s.type !== "assembly"; });
  var assemblies = (chosen || []).filter(function (s) { return s.type === "assembly"; });
  parts.concat(assemblies).forEach(function (s) { visit(s, {}); });
  return out;
}

/** The folder of a `/`-separated path and the extension of its file, lower case. */
function folderOf(rel) { return String(rel || "").toLowerCase().split("/").slice(0, -1).join("/"); }
function extensionOf(rel) { var m = /\.[^./]+$/.exec(String(rel || "").toLowerCase()); return m ? m[0] : ""; }

/**
 * The files of the revision this computer had that are not in the working
 * folder any more – deleted or renamed by hand. `files` are those of
 * `workspace_status` (a file that was never fetched has no `base_version`),
 * `loose` those of `new_files_scan`: a new file with the same extension in
 * the same folder may be the renamed one. Returns `[{name, maybe: [name]}]`.
 */
export function goneFiles(files, loose) {
  return (files || []).filter(function (f) { return f.state === "missing" && f.base_version != null; }).map(function (f) {
    return { name: f.name, maybe: possibleNewNames(f.path, loose) };
  });
}

/** The new files (`new_files_scan`) that the file which was at `path` may be
 *  renamed to: same folder, same extension, at most three. */
export function possibleNewNames(path, loose) {
  return (loose || []).filter(function (l) {
    return folderOf(l.rel) === folderOf(path) && extensionOf(l.rel) === extensionOf(path);
  }).map(function (l) { return l.name; }).slice(0, 3);
}

/** The notice of the *Check in…* dialog about them; "" for none. */
export function goneText(gone) {
  if (!gone || !gone.length) return "";
  return "Not in the working folder: " + gone.map(function (g) {
    return g.name + (g.maybe.length ? " (renamed to " + g.maybe.join(" or ") + "?)" : "");
  }).join(", ") + ". The server keeps its version of " + (gone.length === 1 ? "it" : "them") +
    ". Changes in a renamed file are not checked in – give the file its old name back first.";
}

/** Where a suggestion is: `ROVER / Design/Brake`. */
function placeText(s) { return s.project + (s.folder ? " / " + s.folder : ""); }

/** One row of the step: `Baseplate.ipt` and what it is – "new part in ROVER /
 *  Design/Brake, used by Break_assembly.iam" or "…, not used by anything you
 *  check in". */
export function offerRowText(row) {
  var what = "new " + (row.s.type === "assembly" ? "assembly" : "part") + " in " + placeText(row.s);
  return {
    name: newFileName(row.s),
    detail: what + (row.usedBy ? ", used by " + row.usedBy : ", not used by anything you check in")
  };
}

/**
 * The texts of the step: `title`, the `lead` paragraph and the button that
 * goes on (`go`; `then` names what follows the creation – "check in" for
 * *Check in all*, "continue" before the *Check in…* dialog).
 */
export function offerTexts(offer, then) {
  var rows = offer.rows || [];
  var used = rows.filter(function (r) { return r.ticked; });
  var title = count(rows.length, "new file is", "new files are") + " not in TeamCraft yet";
  var lead;
  if (!used.length) {
    lead = "None of them is used by a file you are checking in. Tick the ones to create items for – or check in without them; " +
      "they stay under New on this computer.";
  } else {
    var first = used[0], one = used.length === 1;
    lead = newFileName(first.s) + " is used by " + first.usedBy + ", which you are checking in. Create " +
      (one ? "an item for it" : "items for the " + used.length + " ticked files") + " first, so the BOM of " +
      first.usedBy + " includes " + (one ? "it" : "them") + "?";
  }
  return {
    title: title,
    lead: lead,
    go: (used.length ? "Create items and " : "Create the ticked items and ") + (then || "check in"),
    without: then === "continue" ? "Continue without them" : "Check in without them",
    order: "Parts are created first, then the assemblies that use them; each item gets its model file with the drawings and exports of the same name, in the folder it is in."
  };
}

/** What *Check in without them* leaves behind, for the result: "3 new files
 *  are still only on this computer – Create items… in the worklist adds
 *  them." Empty for none. */
export function leftOutText(n) {
  if (!n) return "";
  return count(n, "new file is", "new files are") + " still only on this computer – Create items… under New on this computer adds " +
    (n === 1 ? "it" : "them") + ".";
}

/** The result of the creation: "Created 3 items: PRT-000010/A, …" with what
 *  failed or was refused. */
export function createdText(made, refused, failed) {
  var parts = [];
  if (made.length) parts.push("Created " + count(made.length, "item", "items") + ": " + made.join(", "));
  else parts.push("No item created");
  if (refused.length) parts.push("not created: " + refused.join("; "));
  if (failed.length) parts.push("failed: " + failed.join("; "));
  return parts.join(" · ") + ".";
}

/** A file name compared as assemblies name it: lower case, without a Creo
 *  iteration number. */
function nameKey(name) {
  var n = String(name || "").toLowerCase();
  return n.replace(/(\.[^.]+)\.\d+$/, "$1");
}

/**
 * After the check-ins: the new files a checked-in assembly uses that are
 * still only on this computer – the BOM step named them *not in TeamCraft*
 * (`checkins`: `[{ref, bom}]`, `bom` the answer of the check-in). Each
 * `{s, parent}` once, in the order of the check-ins.
 */
export function missingAfterCheckin(checkins, suggestions) {
  var byName = {}, out = [], seen = {};
  (suggestions || []).forEach(function (s) { byName[nameKey(newFileName(s))] = s; });
  (checkins || []).forEach(function (c) {
    ((c.bom && c.bom.not_in_teamcraft) || []).forEach(function (name) {
      var s = byName[nameKey(name)];
      if (!s || seen[s.key]) return;
      seen[s.key] = true;
      out.push({ s: s, parent: c.ref });
    });
  });
  return out;
}

/** The notice for missingAfterCheckin: "Break_assembly.iam is used by
 *  ASM-000001/A but is not in TeamCraft yet." */
export function missingText(missing) {
  if (!missing.length) return "";
  var first = missing[0];
  if (missing.length === 1) return newFileName(first.s) + " is used by " + first.parent + " but is not in TeamCraft yet.";
  return newFileName(first.s) + " and " + count(missing.length - 1, "more new file", "more new files") +
    " are used by what you checked in (" + first.parent + ") but are not in TeamCraft yet.";
}

/** The parents whose BOM is updated after items for `missing` were created:
 *  each revision once, as `ITEM/CODE`. */
export function missingParents(missing) {
  var out = [];
  missing.forEach(function (m) { if (out.indexOf(m.parent) < 0) out.push(m.parent); });
  return out;
}

// ------------------------------------------------ a new part next to a revision

/**
 * In *Check in…* of a revision: the choice for a new part or assembly that
 * sits next to its files (isNewModelOfItsOwn in new-files.js). *New item* is
 * the default; adding it to the revision is a deliberate choice that says
 * why it is usually wrong (#561).
 */
export function ownItemTexts(rev) {
  var ref = rev.item_number + "/" + rev.code;
  return {
    options: [
      { value: "new", label: "New item (recommended)" },
      { value: "add", label: "Add to " + ref },
      { value: "skip", label: "Leave it on this computer" }
    ],
    note: "A new part or assembly – usually an item of its own, not a file of " + rev.item_number +
      ". New item creates it in its folder before the check-in.",
    warning: "Adds the file as a second file of " + rev.item_number + (rev.name ? " " + rev.name : "") + " – usually wrong for a new part."
  };
}

/** A new file of the *Check in…* dialog (`f`: `{name, path}`, `path` below
 *  the working folder) as a suggestion of *New on this computer*, for
 *  createForCheckin: `abs` its absolute path, `type` "part" or "assembly". */
export function ownItemSuggestion(f, abs, type) {
  var parts = String(f.path || "").split("/").filter(Boolean);
  var name = f.name || parts[parts.length - 1] || "";
  var dot = name.lastIndexOf(".");
  return {
    key: "own:" + String(f.path || name).toLowerCase(),
    project: parts.length > 1 ? parts[0] : "",
    folder: parts.slice(1, -1).join("/"),
    name: dot > 0 ? name.slice(0, dot) : name,
    type: type === "assembly" ? "assembly" : "part",
    files: [{ name: name, path: abs, rel: f.path }]
  };
}

/** `keys` and every new file they use, and so on (`uses` of newFilesOffer),
 *  each once, breadth first. */
export function withUsedFiles(keys, uses) {
  var out = (keys || []).slice();
  for (var i = 0; i < out.length; i++) {
    ((uses && uses[out[i]]) || []).forEach(function (k) { if (out.indexOf(k) < 0) out.push(k); });
  }
  return out;
}
