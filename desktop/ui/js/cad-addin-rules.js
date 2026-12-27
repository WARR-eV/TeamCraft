// SPDX-License-Identifier: MPL-2.0
// What a request of a CAD add-in comes to (cad-addin.js), without the
// screen: tested by scripts/desktop-cad-addin.test.mjs.

/** "Inventor" for `inventor` (the add-in's `cad` in its hello). */
export function cadProgramName(program) {
  if (program === "inventor") return "Inventor";
  if (!program) return "The CAD program";
  return program.charAt(0).toUpperCase() + program.slice(1);
}

/** A path as compared: `\` read as `/`, case and Unicode form ignored. */
function key(p) {
  return String(p || "").normalize("NFC").replace(/\\/g, "/").toLowerCase();
}

/** The revisions of a `check_out_many`, each once: `[{project, item, code,
 *  file}]` – `file` is the name of its first file. */
export function checkOutPicks(items) {
  var seen = {}, out = [];
  (items || []).forEach(function (i) {
    if (!i || !i.item || !i.revision) return;
    var k = key(i.item + "/" + i.revision);
    if (seen[k]) return;
    seen[k] = true;
    out.push({ project: i.project || null, item: i.item, code: i.revision, file: String(i.file || "").split("/").pop() });
  });
  return out;
}

/** The Gets of *Get all N outdated files* (`gets`, local-changes.js
 *  outdatedGets – only unchanged outdated copies) cut down to the files the
 *  add-in watches (`items` of a `get_outdated`). */
export function watchedGets(gets, items) {
  var watched = {};
  (items || []).forEach(function (i) { watched[key(i.file)] = true; });
  return (gets || []).map(function (g) {
    return { project: g.project, item: g.item, code: g.code, only: g.only.filter(function (p) { return watched[key(p)]; }) };
  }).filter(function (g) { return g.only.length; });
}

/** Where *New on this computer* (`newFiles` = state.newFiles) has the file
 *  at `file` of the working folder: `{suggestion}` – the New dialog with its
 *  files –, `{file}` – listed, but no suggestion of its own (a drawing alone)
 *  –, `{addition}` – it belongs to an item already –, or null. */
export function newFileTarget(newFiles, file) {
  var wanted = key(file);
  var is = function (f) { return key(f.rel) === wanted; };
  var plan = (newFiles && newFiles.plan) || {};
  var suggestion = (plan.suggestions || []).filter(function (s) { return s.files.some(is); })[0];
  if (suggestion) return { suggestion: suggestion };
  var other = (plan.other || []).filter(is)[0];
  if (other) return { file: other };
  var addition = (plan.additions || []).filter(function (a) { return is(a.file); })[0];
  return addition ? { addition: addition } : null;
}

/** The file of a revision that *Place in Inventor* puts into the assembly
 *  `target` (`cad_place_target`): its Inventor assembly, else its part, by
 *  name. null – no button – without a target (no add-in, no active
 *  assembly), without such a file, and for the target assembly itself. */
export function placeFile(target, files) {
  if (!target) return null;
  var rank = function (f) { return /\.iam$/i.test(f.filename) ? 0 : /\.ipt$/i.test(f.filename) ? 1 : 2; };
  var file = (files || []).filter(function (f) { return f && f.filename && rank(f) < 2; })
    .sort(function (a, b) { return rank(a) - rank(b) || a.filename.localeCompare(b.filename); })[0];
  return file && key(file.filename) !== key(target.name) ? file.filename : null;
}

/** A request that waited, without what is done with meanwhile; null when
 *  nothing is left. `mine`: the revisions (`PRT-1/A`) checked out by the
 *  user now. */
export function stillWanted(r, mine) {
  var has = function (i) { return !!mine[i.item + "/" + i.revision]; };
  if (r.action === "check_out") return has(r) ? null : r;
  if (r.action === "check_in") return has(r) ? r : null;
  if (r.action !== "check_out_many") return r;
  var left = (r.items || []).filter(function (i) { return !has(i); });
  return left.length ? Object.assign({}, r, { items: left }) : null;
}
