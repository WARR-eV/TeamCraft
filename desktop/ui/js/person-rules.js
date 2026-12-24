// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – rules of the page of a person and of its STL export
// (#608): pure functions, no DOM, no server; tested by
// scripts/desktop-person-rules.test.mjs. js/person.js and js/stl-export.js
// draw them.

/** The chord deviation offered first, the smallest and the largest one (mm):
 *  the bounds of the server (src/services/stl_export.rs). */
export var STL_DEVIATION_DEFAULT = 0.01;
export var STL_DEVIATION_MIN = 0.001;
export var STL_DEVIATION_MAX = 10;

/** The longest the server works on one file (seconds). */
var STL_TIME_LIMIT = 180;

/** Files named in one cell of the check-ins, the others as a number. */
export var PERSON_FILES_SHOWN = 4;

/** One or two letters for a person without a picture: the first letters of
 *  the first and the last word of the name. */
export function personInitials(person) {
  var words = String((person && (person.display_name || person.username)) || "")
    .split(/[^\p{L}\p{N}]+/u).filter(function (w) { return w; });
  if (!words.length) return "?";
  var letters = Array.from(words[0])[0];
  if (words.length > 1) letters += Array.from(words[words.length - 1])[0];
  return letters.toUpperCase();
}

/** The files of a check-in as text: `bracket.step v3, notes.txt v1 and 2 more`. */
export function checkinFilesText(checkin) {
  var files = (checkin && checkin.files) || [];
  var shown = files.slice(0, PERSON_FILES_SHOWN);
  var more = Math.max(Number(checkin && checkin.file_count) || 0, files.length) - shown.length;
  return shown.map(function (f) { return f.filename + " v" + f.version; }).join(", ") + (more > 0 ? " and " + more + " more" : "");
}

/**
 * The files of the check-ins that can be exported as STL, in their order:
 * `{ id, filename, item_number, code, size_bytes, tessellated, newer, ticked }`.
 * `tessellated`: the deviation applies. `newer`: somebody stored a newer
 * version since. `ticked`: ticked at first – not a newer version of somebody
 * else (the export takes the current one), and of a CAD file with its STEP
 * export only the STEP file, which gives the finer result.
 */
export function stlFiles(checkins) {
  var files = [];
  function stem(f) { return stlStem(f.filename).toLowerCase(); }
  (Array.isArray(checkins) ? checkins : []).forEach(function (c) {
    var parts = ((c && c.files) || []).filter(function (f) { return f.stl; }).map(function (f) {
      return {
        id: f.id, filename: f.filename, item_number: c.item_number, code: c.code, size_bytes: f.size_bytes,
        tessellated: f.stl === "tessellated", newer: f.current_version > f.version
      };
    });
    var exact = parts.filter(function (f) { return f.tessellated && !f.newer; }).map(stem);
    parts.forEach(function (f) {
      f.ticked = !f.newer && (f.tessellated || exact.indexOf(stem(f)) < 0);
      files.push(f);
    });
  });
  return files;
}

/** The typed deviation in millimetres (a comma counts as the point), or null
 *  when it is no number within the bounds. */
export function parseDeviation(text) {
  var t = String(text == null ? "" : text).trim().replace(",", ".");
  if (!/^(\d+\.?\d*|\.\d+)$/.test(t)) return null;
  var mm = Number(t);
  return mm >= STL_DEVIATION_MIN && mm <= STL_DEVIATION_MAX ? mm : null;
}

/** `bracket.step` → `bracket`, `bracket.prt.3` (Creo) → `bracket`. */
function stlStem(filename) {
  var name = String(filename || "part").replace(/(\.[^.]+)\.\d+$/, "$1");
  var dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(0, dot) : name;
}

/** The names of the STL files, in the order of `files`: a name that is taken
 *  gets a number. Upper and lower case are the same name, as on Windows. */
export function stlNames(files) {
  var taken = {};
  return files.map(function (f) {
    var stem = stlStem(f.filename), name = stem + ".stl";
    for (var n = 2; taken["=" + name.toLowerCase()]; n++) name = stem + " (" + n + ").stl";
    taken["=" + name.toLowerCase()] = true;
    return name;
  });
}

/**
 * Roughly how long the export takes, in seconds: one file after another. A
 * STEP part is tessellated anew – longer with its size and with a finer
 * deviation, at most the time limit of the server; the other files only need
 * their 3D preview. A rule of thumb, no measurement of this server.
 */
export function estimateSeconds(files, deviation) {
  var finer = Math.sqrt(STL_DEVIATION_DEFAULT / (deviation || STL_DEVIATION_DEFAULT));
  finer = Math.min(3, Math.max(0.5, finer));
  return files.reduce(function (sum, f) {
    var mib = Math.max(0, Number(f.size_bytes) || 0) / (1024 * 1024);
    return sum + (f.tessellated ? Math.min(STL_TIME_LIMIT, (1 + 4 * mib) * finer) : 0.5 + 0.2 * mib);
  }, 0);
}

/** An estimate as text: `a few seconds`, `about 40 s`, `about 5 min`. */
export function estimateText(seconds) {
  if (!(seconds > 0)) return "";
  if (seconds < 10) return "a few seconds";
  if (seconds <= 50) return "about " + Math.ceil(seconds / 10) * 10 + " s";
  if (seconds < 3600) return "about " + Math.max(1, Math.round(seconds / 60)) + " min";
  return "about " + Math.round(seconds / 3600) + " h";
}

/** The line under the list: how many files, their size, the estimate.
 *  `fmtSize` formats bytes (shared/js/format.js). */
export function stlSummary(files, deviation, fmtSize) {
  if (!files.length) return "No file is ticked.";
  var bytes = files.reduce(function (sum, f) { return sum + (Number(f.size_bytes) || 0); }, 0);
  return files.length + (files.length === 1 ? " file" : " files") + ", " + fmtSize(bytes) +
    (deviation ? " – estimated time: " + estimateText(estimateSeconds(files, deviation)) : "");
}

/**
 * The result of an export `{ total, done: [name], failed: [{ filename,
 * message }], stopped }` as `{ title, problems }`: every file that failed is
 * named with its reason.
 */
export function stlResult(r) {
  var n = r.done.length;
  var title = (r.stopped ? "Stopped – " : "") + (n === r.total ? "" : n + " of ") +
    r.total + " STL file" + (r.total === 1 ? "" : "s") + " written";
  if (r.failed.length) title += ", " + r.failed.length + " failed";
  return { title: title, problems: r.failed.map(function (f) { return f.filename + ": " + f.message; }) };
}
