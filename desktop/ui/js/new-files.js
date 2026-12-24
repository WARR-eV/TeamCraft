// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – new items from files on this computer (#359): the pure
// part (no DOM, no server calls), so it can be checked on its own.
// dialogs.js (*New*) and navigator.js (the worklist section *New on this
// computer*) use it.
//
// A file created in the CAD program inside the working folder already has
// its place: `<working folder>/<group>/<folder>/<file>`. *New* takes group and
// folder from there instead of asking, so the item lands on the server where
// the assemblies of everybody else expect it. Before anything is created the
// duplicates are refused: a file that belongs to an item already, a file
// another item has at the same place, the same file name elsewhere in the
// group (CAD programs find parts by file name) – the last one can be
// overridden, a file with the same content is only a warning.

/** Format kinds (from GET /formats) that make a file the model of an item. */
export var MODEL_KINDS = ["part", "assembly", "model"];
/** Kinds that join the model of the same name as one item (drawing, STEP …). */
export var COMPANION_KINDS = ["drawing", "exchange", "mesh", "visualization", "electronics"];

/** `Bracket.ipt` → {stem: "Bracket", ext: "ipt"}. */
export function nameParts(name) {
  var dot = (name || "").lastIndexOf(".");
  return dot > 0 ? { stem: name.slice(0, dot), ext: name.slice(dot + 1).toLowerCase() } : { stem: name || "", ext: "" };
}

/** The format kind of a file name, from the extension → kind map. */
export function kindOf(name, kinds) {
  return (kinds && kinds[nameParts(name).ext]) || "";
}

/** `Design/Struktur` → shown as is; the top of a group gets a name. */
export function folderText(folder) {
  return folder ? folder : "the top of the group";
}

/**
 * Where a new item goes, from the places of its picked files (the answer of
 * the command `new_item_places`). Files in the working folder decide group
 * and folder themselves (`inside`): the item's folder is the folder of its
 * first model file, every file keeps its own folder, files picked from
 * elsewhere are copied into the item's folder. Without a file in the working
 * folder the dialog's group and folder decide (`inside` false).
 *
 * Returns {inside, project, folder, targets: [folder per place], main, problems};
 * `main` is the index of the file that names the item (its first model file).
 */
export function newItemPlacement(places, kinds) {
  var out = { inside: false, project: null, folder: "", targets: [], main: -1, problems: [] };
  places = places || [];
  if (!places.length) return out;
  function isModel(p) { return MODEL_KINDS.indexOf(kindOf(p.name, kinds)) >= 0; }
  var seen = {};
  places.forEach(function (p) {
    var key = (p.name || "").toLowerCase();
    if (seen[key]) out.problems.push("Two of the chosen files are called " + p.name + " – an item has one file of a name.");
    seen[key] = true;
  });
  var inside = places.filter(function (p) { return p.inside && p.project; });
  if (!inside.length) {
    out.targets = places.map(function () { return null; });
    out.main = Math.max(0, places.findIndex(isModel));
    return out;
  }
  var groups = [];
  inside.forEach(function (p) {
    if (!groups.some(function (g) { return g.toLowerCase() === p.project.toLowerCase(); })) groups.push(p.project);
  });
  if (groups.length > 1) {
    out.problems.push("The files are in the folders of different project groups (" + groups.join(", ") +
      ") – an item belongs to one group.");
  }
  var main = inside.filter(isModel)[0] || inside[0];
  out.main = places.indexOf(main);
  out.inside = true;
  out.project = main.project;
  out.folder = main.folder || "";
  out.targets = places.map(function (p) { return p.inside && p.project ? (p.folder || "") : out.folder; });
  return out;
}

function itemText(m) {
  return m.item_number + "/" + m.code;
}

/**
 * What the duplicate checks found. `places` and `targets` as above, `check`
 * the server's answer of POST /projects/{code}/file-check (its `files`, in
 * the same order; null when the server is older and has no such check).
 *
 * Returns {blocking: [text], sameName: [text], warnings: [text]}: blocking
 * findings stop the creation, `sameName` stops it unless the user confirms
 * *Create anyway*, warnings are only shown.
 */
export function newItemFindings(places, targets, check) {
  var out = { blocking: [], sameName: [], warnings: [] };
  (places || []).forEach(function (p, i) {
    var where = folderText(targets && targets[i] != null ? targets[i] : p.folder);
    if (p.tracked) {
      out.blocking.push(p.name + " belongs to " + p.tracked + " already – open that item and check it out instead.");
      return;
    }
    if (p.pending) {
      out.blocking.push(p.name + " was added to " + p.pending + " with Add files… – check it in there.");
      return;
    }
    var c = check && check[i];
    if (!c) return;
    if (c.same_place) {
      out.blocking.push(p.name + " in " + where + " belongs to " + itemText(c.same_place) +
        " already – open that item instead of creating a duplicate.");
      return;
    }
    (c.same_name || []).forEach(function (m) {
      out.sameName.push(p.name + " exists in " + folderText(m.folder) + " (" + itemText(m) +
        ") – CAD programs find parts by file name, a second file of that name can break assemblies.");
    });
    (c.same_content || []).forEach(function (m) {
      out.warnings.push(p.name + " has the same content as " + m.filename + " in " + folderText(m.folder) +
        " (" + itemText(m) + ") – a copy?");
    });
  });
  return out;
}

/** The text an idempotency key of a new item is made of: one key per file
 *  content at its place, so repeating *Create* after a lost answer or a
 *  failed upload finds the item made the first time instead of a second. */
export function newItemKeyText(project, folder, name, sha256) {
  return ["new-item", project || "", folder || "", (name || "").toLowerCase(), sha256 || ""].join("\u0000");
}

/** The text of the idempotency key of a new item without files: `nonce` is
 *  random per dialog, `body` what is sent. The same dialog sent again with the
 *  same fields (the answer was lost) finds the item made the first time; a
 *  changed field, or a new dialog, makes a new one. */
export function newItemOnceText(nonce, body) {
  return ["new-item-once", nonce, JSON.stringify(body)].join("\u0000");
}

/** One line before *Create*: what will happen. */
export function newItemSummary(project, folder, files, copies) {
  var n = files || 0;
  var text = "Creates a new item in " + (project || "?") + (folder ? " / " + folder : "") +
    (n ? ", uploads " + n + (n === 1 ? " file" : " files") : ", without files") +
    (copies ? " (" + copies + (copies === 1 ? " copy" : " copies") + " into the working folder first)" : "") +
    " – it stays checked out to you.";
  return text;
}

// ------------------------------------------------ the worklist suggestions

/** The files `g` of one name: an assembly and a part of that name
 *  (`Motor.iam`, `Motor.ipt`) are two items. The drawings and exports go with
 *  the assembly, the downloads of the part (`partFiles`) with the part. */
function splitModels(g, partFiles, kinds) {
  function isPart(f) { var k = kindOf(f.name, kinds); return MODEL_KINDS.indexOf(k) >= 0 && k !== "assembly"; }
  if (g.kinds.indexOf("assembly") < 0 || !g.files.some(isPart)) return [g];
  function half(key, files) {
    return {
      key: key, project: g.project, folder: g.folder, name: g.name, files: files,
      kinds: files.map(function (f) { return kindOf(f.name, kinds) || "exchange"; }),
      modified_ms: Math.max.apply(null, files.map(function (f) { return f.modified_ms || 0; })),
      reasons: g.reasons.filter(function (r) { return files.some(function (f) { return f.name === r.name; }); })
    };
  }
  function ofPart(f) { return isPart(f) || partFiles.indexOf(f) >= 0; }
  return [half(g.key + "\u0000part", g.files.filter(ofPart)),
    half(g.key, g.files.filter(function (f) { return !ofPart(f); }))];
}

/**
 * The worklist suggestions from the scan of the working folder (command
 * `new_files_scan`): one suggestion per model file, with the drawings and
 * exports of the same name in the same folder (`Bracket.ipt` +
 * `Bracket.idw` + `Bracket.step` → one item, see also splitModels), the
 * files that belong to no model under `other`. Only groups the user may create items in
 * (`editable(code)`). Assemblies referenced by the user's check-outs are not
 * known here; the order is: newest first.
 *
 * Returns {suggestions: [{key, project, folder, name, type, files, modified_ms}], other: [file]}.
 */
export function planNewFiles(files, kinds, editable) {
  var groups = {}, order = [], loose = [], additions = [], joining = [], keyOfRel = {}, partFiles = [];
  (files || []).forEach(function (f) {
    if (editable && !editable(f.project)) return;
    // #564: a supplier download that belongs to an item already – *Add to item*
    if (f.belongs_to) { additions.push({ file: f, owner: f.belongs_to, reason: f.reason || null }); return; }
    // #564: a supplier download of a new native part elsewhere – joins its group below
    if (f.companion_of) { joining.push(f); return; }
    var kind = kindOf(f.name, kinds);
    var stem = nameParts(f.name).stem;
    var key = [f.project, f.folder || "", stem].join("\u0000").toLowerCase();
    if (MODEL_KINDS.indexOf(kind) >= 0 || COMPANION_KINDS.indexOf(kind) >= 0) {
      if (!groups[key]) { groups[key] = { key: key, project: f.project, folder: f.folder || "", name: stem, files: [], kinds: [], modified_ms: 0, reasons: [] }; order.push(key); }
      keyOfRel[(f.rel || "").toLowerCase()] = key;
      groups[key].files.push(f);
      groups[key].kinds.push(kind);
      groups[key].modified_ms = Math.max(groups[key].modified_ms, f.modified_ms || 0);
    } else {
      loose.push(f);
    }
  });
  joining.forEach(function (f) {
    var g = groups[keyOfRel[(f.companion_of || "").toLowerCase()]];
    if (!g) { loose.push(f); return; }
    if (kindOf(f.companion_of, kinds) !== "assembly") partFiles.push(f);
    g.files.push(f);
    g.kinds.push(kindOf(f.name, kinds) || "exchange");
    g.reasons.push({ name: f.name, reason: f.reason || null });
    g.modified_ms = Math.max(g.modified_ms, f.modified_ms || 0);
  });
  var suggestions = [], other = loose.slice();
  var found = order.reduce(function (list, key) { return list.concat(splitModels(groups[key], partFiles, kinds)); }, []);
  found.forEach(function (g) {
    var models = g.kinds.filter(function (k) { return MODEL_KINDS.indexOf(k) >= 0; });
    if (!models.length) { other = other.concat(g.files); return; }
    // the model file first: it names the item and decides its type
    g.files.sort(function (a, b) {
      var am = MODEL_KINDS.indexOf(kindOf(a.name, kinds)) >= 0 ? 0 : 1;
      var bm = MODEL_KINDS.indexOf(kindOf(b.name, kinds)) >= 0 ? 0 : 1;
      return am - bm || a.name.localeCompare(b.name);
    });
    suggestions.push({
      key: g.key, project: g.project, folder: g.folder, name: g.name,
      type: models.indexOf("assembly") >= 0 ? "assembly" : "part",
      files: g.files, modified_ms: g.modified_ms, reasons: g.reasons
    });
  });
  suggestions.sort(function (a, b) { return (b.modified_ms - a.modified_ms) || a.key.localeCompare(b.key); });
  other.sort(function (a, b) { return (a.rel || "").localeCompare(b.rel || ""); });
  additions.sort(function (a, b) { return (a.file.rel || "").localeCompare(b.file.rel || ""); });
  return { suggestions: suggestions, other: other, additions: additions };
}

/** Why a supplier download was matched to a native part (#564), in words for
 *  the user: `saved_from`, `same_name`, `same_name_above`, `same_name_below`. */
export function companionReasonText(reason) {
  if (reason === "saved_from") return "the part was saved from the download (the part names it)";
  if (reason === "same_name_above") return "same name – the part is in the folder above";
  if (reason === "same_name_below") return "same name – the part is in a folder below";
  if (reason === "same_name") return "same name, same folder";
  return "it belongs to the part";
}

/** The tooltip of a suggestion that took supplier downloads along (#564):
 *  "ISWB25-64.step goes along – the part was saved from this file". */
export function companionNote(suggestion) {
  return ((suggestion && suggestion.reasons) || []).map(function (r) {
    return r.name + " goes along – " + companionReasonText(r.reason);
  }).join("; ");
}

/** *Add to item* (#564): the row text and the confirmation, for someone who
 *  has never seen it. `a` is an entry of `planNewFiles(...).additions`. */
export function additionPrompt(a) {
  var target = a.owner.item + "/" + a.owner.revision;
  var part = (a.owner.file || "").split("/").pop();
  var folder = a.file.project + (a.file.folder ? " / " + a.file.folder : "");
  return {
    row: a.file.name + " → " + target,
    title: "Add " + a.file.name + " to " + target + "?",
    lines: [
      a.file.name + " belongs to " + part + " of " + target + ": " + companionReasonText(a.reason) + ".",
      "It is added to that item as a file of its own, in its folder (" + folder + ") – a supplier download is kept as the original next to the part.",
      "If you have not checked out " + target + ", TeamCraft checks it out for this and checks it in again right after; nothing else of the item changes."
    ],
    button: "Add to " + a.owner.item
  };
}

/** The summary of a batch *Create items…* before anything is created:
 *  how many items go into which folders, and which are refused (with why). */
export function batchSummary(planned, refused) {
  var byFolder = {};
  (planned || []).forEach(function (s) {
    var f = s.project + (s.folder ? " / " + s.folder : "");
    byFolder[f] = (byFolder[f] || 0) + 1;
  });
  var parts = Object.keys(byFolder).sort().map(function (f) { return f + " (" + byFolder[f] + ")"; });
  var n = (planned || []).length;
  var text = "Creates " + n + (n === 1 ? " item" : " items") + (parts.length ? " in " + parts.join(", ") : "") + ".";
  if (refused && refused.length) text += " " + refused.length + " refused: " + refused.join("; ");
  return text;
}

/** How old a file is, for the worklist row (`3 min`, `2 h`, `5 d`). */
export function ageText(modifiedMs, nowMs) {
  if (!modifiedMs) return "";
  var s = Math.max(0, Math.round(((nowMs || Date.now()) - modifiedMs) / 1000));
  if (s < 60) return "just now";
  if (s < 3600) return Math.floor(s / 60) + " min";
  if (s < 86400) return Math.floor(s / 3600) + " h";
  return Math.floor(s / 86400) + " d";
}

// ------------------------------------------------ check-in of another item

/** In *Check in…* of a revision: is the untracked file `f` a new part or
 *  assembly of its own rather than a file of this revision? A revision that
 *  has a model already gets a second model file only by mistake – e.g. a new
 *  `Bracket.iam` next to the checked-out `Bracket.ipt` (the same name stem
 *  makes it a candidate). Such a file is offered unticked, with *New item
 *  from this file*. Drawings and exports of the same name stay ticked. */
export function isNewModelOfItsOwn(f, files, kinds) {
  if (!f || f.state !== "new" || MODEL_KINDS.indexOf(kindOf(f.name, kinds)) < 0) return false;
  return (files || []).some(function (o) {
    return o !== f && o.state !== "new" && MODEL_KINDS.indexOf(kindOf(o.name, kinds)) >= 0;
  });
}

/** The absolute path of a working-folder file from the folder and its
 *  `/`-separated relative path, with the separator the folder uses. */
export function workspacePath(root, rel) {
  var base = String(root || "");
  var sep = base.indexOf("\\") >= 0 ? "\\" : "/";
  while (base.length > 1 && (base.charAt(base.length - 1) === "/" || base.charAt(base.length - 1) === "\\")) base = base.slice(0, -1);
  return base + sep + String(rel || "").split("/").filter(Boolean).join(sep);
}

// ------------------------------------------------ empty folders

/**
 * The empty folders of the scan (`scan.folders`: `{rel, project, folder,
 * modified_ms}`) that TeamCraft does not know yet: `known` maps a group's
 * code (any case) to its folders (GET /projects/{code}/folders); a group
 * missing there was not asked (its folders are left out, nothing is
 * offered blindly). `editable(code)` as in planNewFiles. Newest first.
 */
export function planNewFolders(folders, known, editable) {
  var byGroup = {};
  Object.keys(known || {}).forEach(function (code) {
    var set = {};
    (known[code] || []).forEach(function (p) { set[String(p).normalize("NFC").toLowerCase()] = true; });
    byGroup[code.toLowerCase()] = set;
  });
  return (folders || []).filter(function (f) {
    if (editable && !editable(f.project)) return false;
    var set = byGroup[(f.project || "").toLowerCase()];
    return !!set && !set[String(f.folder || "").normalize("NFC").toLowerCase()];
  }).sort(function (a, b) { return (b.modified_ms || 0) - (a.modified_ms || 0) || a.rel.localeCompare(b.rel); });
}

/** The groups whose folder lists a scan needs (the groups of its empty
 *  folders that the user may edit), each once. */
export function folderGroups(folders, editable) {
  var seen = {}, out = [];
  (folders || []).forEach(function (f) {
    var code = f.project || "";
    if (!code || seen[code.toLowerCase()] || (editable && !editable(code))) return;
    seen[code.toLowerCase()] = true;
    out.push(code);
  });
  return out;
}

/** The texts of an empty-folder row, for someone who has never seen it. */
export function newFolderText(f) {
  var where = f.project + " / " + f.folder;
  return {
    name: f.folder.split("/").pop(),
    where: f.project + (f.folder.indexOf("/") >= 0 ? " / " + f.folder.slice(0, f.folder.lastIndexOf("/")) : ""),
    title: "An empty folder you made on this computer (" + where + "). Create it in TeamCraft so everyone in " +
      f.project + " sees it, for example to prepare a sub-assembly for a team member – or delete it here.",
    created: "Created the folder " + where + " in TeamCraft – everyone in " + f.project + " sees it now, also while it is empty."
  };
}
