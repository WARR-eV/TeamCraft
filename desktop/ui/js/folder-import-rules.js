// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – what *Import a CAD folder* creates: the items, their
// files and folders, and what an earlier run did already. No imports and no
// DOM: scripts/desktop-folder-import-rules.test.mjs tests it with plain
// Node.js. Used by folder-import.js.

export var IMPORT_NUMBER = /^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$/;
/** Kinds that become an item of their own (grouped by base name). */
export var GROUPED_KINDS = ["part", "assembly", "model", "drawing", "exchange", "mesh", "visualization", "electronics"];

/** Kinds that are a part next to an assembly of the same name (NX: "model"). */
var PART_KINDS = ["part", "model"];

export function splitName(name) {
  var dot = name.lastIndexOf(".");
  return dot > 0 ? { stem: name.slice(0, dot), ext: name.slice(dot + 1).toLowerCase() } : { stem: name, ext: "" };
}
export function folderOf(rel) { return rel.split("/").slice(0, -1).join("/"); }

/** File name → folder in the project group for the upload of imported
 * files: the scanned folder and the subfolders below it, so the working
 * folder mirrors the original structure (<group>/Rover/Parts/Wheel.ipt). */
export function importFolders(files, top) {
  var out = {};
  files.forEach(function (f) {
    var sub = folderOf(f.rel);
    out[f.name] = sub ? top + "/" + sub : top;
  });
  return out;
}

/** An assembly and a part of the same name: two items, the part first. A
 * drawing or export goes with the part when it is in the part's folder and
 * not in the assembly's, else with the assembly, which also keeps the number
 * from the file name. `before`: the key under which earlier versions imported
 * both as one item (importDone). */
function splitModels(key, g, number) {
  var foldersOf = function (files) { return files.map(function (f) { return folderOf(f.rel); }); };
  var ofPart = foldersOf(g.parts), ofAssembly = foldersOf(g.assemblies);
  var part = g.files.filter(function (f) {
    if (g.parts.indexOf(f) >= 0) return true;
    return g.assemblies.indexOf(f) < 0 && ofPart.indexOf(folderOf(f.rel)) >= 0 && ofAssembly.indexOf(folderOf(f.rel)) < 0;
  });
  return [
    { key: key + "\u0000part", before: key, name: g.name, files: part, type: "part", number: null },
    { key: key + "\u0000assembly", before: key, name: g.name, files: g.files.filter(function (f) { return part.indexOf(f) < 0; }),
      type: "assembly", number: number }
  ];
}

/** What the import will create: one item per part/assembly file with the
 * drawings and exports of the same base name; the rest in one document item.
 * An assembly and a part of the same name (`Motor.iam`, `Motor.ipt`) are two
 * items (splitModels). */
export function planImport(scan, kinds, opts) {
  var byName = {}, duplicates = [];
  scan.files.forEach(function (f) {
    // Creo: only the newest iteration, under its logical name (bracket.prt.7 → bracket.prt)
    var logical = f.name, iteration = 0;
    var m = /^(.+\.([a-z0-9]+))\.(\d+)$/i.exec(f.name);
    if (m && kinds[m[2].toLowerCase()]) { logical = m[1]; iteration = Number(m[3]); }
    var key = logical.toLowerCase(), seen = byName[key];
    if (!seen) { byName[key] = { file: f, logical: logical, iteration: iteration }; return; }
    if (folderOf(seen.file.rel) === folderOf(f.rel)) {
      if (iteration > seen.iteration) byName[key] = { file: f, logical: logical, iteration: iteration };
    } else {
      duplicates.push(f.rel + " – same name as " + seen.file.rel);
    }
  });
  var entries = Object.keys(byName).map(function (k) { return byName[k]; })
    .sort(function (a, b) { return a.file.rel.localeCompare(b.file.rel); });
  var groups = {}, order = [], extras = [];
  entries.forEach(function (e) {
    var n = splitName(e.logical), kind = kinds[n.ext];
    if (GROUPED_KINDS.indexOf(kind) < 0) return;
    var key = n.stem.toLowerCase();
    if (!groups[key]) { groups[key] = { name: n.stem, files: [], kinds: [], assemblies: [], parts: [] }; order.push(key); }
    groups[key].files.push(e.file);
    groups[key].kinds.push(kind);
    if (kind === "assembly") groups[key].assemblies.push(e.file);
    else if (PART_KINDS.indexOf(kind) >= 0) groups[key].parts.push(e.file);
  });
  entries.forEach(function (e) {
    var n = splitName(e.logical);
    if (GROUPED_KINDS.indexOf(kinds[n.ext]) >= 0) return;
    var g = groups[n.stem.toLowerCase()];
    if (g) g.files.push(e.file); else extras.push(e.file);
  });
  var items = [];
  order.forEach(function (key) {
    var g = groups[key];
    var number = opts.numbersFromNames && IMPORT_NUMBER.test(g.name) ? g.name.toUpperCase() : null;
    if (g.assemblies.length && g.parts.length) {
      items = items.concat(splitModels(key, g, number));
      return;
    }
    items.push({
      key: key, name: g.name, files: g.files,
      type: g.kinds.indexOf("assembly") >= 0 ? "assembly"
        : g.kinds.some(function (k) { return k !== "drawing"; }) ? "part" : "document",
      number: number
    });
  });
  if (extras.length && opts.extras) {
    items.push({ key: "\u0000project-files", name: "Project files – " + scan.folder_name, type: "document", files: extras, number: null });
  }
  return { items: items, duplicates: duplicates, extras: extras.length, ignored: scan.ignored, files: scan.files.length };
}

/** An entry of the import log: the item number (done) or
 * `{ number, pending: true }` – created, but its files did not arrive yet;
 * the next run checks it out again and completes it instead of skipping it. */
export function loggedNumber(entry) { return typeof entry === "string" ? entry : entry && entry.number; }
export function loggedPending(entry) { return !!(entry && typeof entry === "object" && entry.pending); }
/** The key under which the log knows the planned item `it`, else its own. An
 * item that was one of two of the same name (splitModels) and is now alone –
 * the other file left the folder – is under its key of then. A drawing left
 * without both models belongs to either. */
export function logKey(log, it) {
  if (log[it.key]) return it.key;
  var types = it.type === "document" ? ["part", "assembly"] : [it.type];
  return types.map(function (t) { return it.key + "\u0000" + t; })
    .filter(function (k) { return !!log[k]; })[0] || it.key;
}
/** Whether an earlier run imported the planned item `it` with its files. */
export function importDone(log, it) {
  return [logKey(log, it), it.before].some(function (k) { return !!k && !!log[k] && !loggedPending(log[k]); });
}
