// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – the CAD setup of a project group, read-only (#422):
// what the group keeps for its CAD programs – its default CAD program and
// its Inventor project files – checked against the rules of the admin guide
// *Set up CAD programs for a project group* (one shared project file per
// folder tree, at the top of the group), and what each user sets once in
// their own program. The pure part (no DOM, no imports):
// scripts/desktop-cad-setup-rules.test.mjs tests it; cad-setup.js shows it.

/** What each user sets once in the program, by format family (the admin
 *  guide's *What each user sets*). */
export var USER_STEPS = {
  "inventor": "Activate the group's project file once (Inventor asks, or Projects).",
  "solidworks": "Add the group's folder to Referenced Documents (with Include sub-folders) and switch on Search file locations for external references.",
  "solid-edge": "Nothing as long as links resolve; if they break, the group's folder as a search path in the link management file (Options → File Locations → Link Management).",
  "nx": "Assembly Load Options → From Search Folders with the group's folder followed by ..., saved as the default.",
  "creo": "Open the group's assemblies with its folder as the working directory, or add the folder as a search_path in the user's configuration.",
  "catia": "The relative strategies first in the search order of Linked Documents Localization, and the group's folder under Other folders if needed."
};

/** A folder of the group as text: the top has a name. */
function where(folder) { return folder ? folder : "the top of the group"; }

/** "Design/arm and tools" – a list of folders as text. */
function folderList(folders) {
  var shown = folders.map(where);
  if (shown.length <= 1) return shown.join("");
  return shown.slice(0, -1).join(", ") + " and " + shown[shown.length - 1];
}

/**
 * The view of a group's CAD setup. `setup` is the answer of `GET
 * /projects/{code}/cad-setup` (`default_cad`, `project_files`, `more`),
 * `program` the default CAD program as text ("Autodesk Inventor 2026", ""
 * without one). Returns `{program, files: [{name, where, item}], findings:
 * [{level: "ok"|"warn"|"note", text}], userStep}`.
 */
export function cadSetupView(setup, program) {
  setup = setup || {};
  var list = setup.project_files || [];
  var files = list.map(function (f) {
    return { name: f.filename, where: where(f.folder), item: f.item_number + "/" + f.code };
  });
  // project files by folder (case-blind, as the file systems of Windows and macOS)
  var byFolder = {}, order = [];
  list.forEach(function (f) {
    var key = String(f.folder || "").toLowerCase();
    if (!byFolder[key]) { byFolder[key] = []; order.push(key); }
    byFolder[key].push(f);
  });
  var findings = [];
  if (!list.length) {
    findings.push(setup.default_cad === "inventor"
      ? { level: "warn", text: "No Inventor project file in this group yet. Make one in Inventor (Projects → New) with its workspace at the group's folder, save it at the top of the group's folder and add it to the group – everyone gets it with their first Get or Check out and open." }
      : { level: "note", text: "No Inventor project file in this group – only Inventor needs one; the other programs keep nothing program-specific in the group." });
  }
  order.forEach(function (key) {
    var here = byFolder[key];
    if (here.length > 1) {
      findings.push({ level: "warn", text: here.length + " project files " + (here[0].folder ? "in " + here[0].folder : "at the top of the group") + " (" +
        here.map(function (f) { return f.filename; }).join(", ") + ") – Inventor and TeamCraft cannot tell which one applies. Keep one per folder tree." });
    }
  });
  var top = byFolder[""];
  var below = order.filter(function (k) { return k !== ""; }).map(function (k) { return byFolder[k][0].folder; });
  if (list.length && !top) {
    findings.push({ level: "note", text: "No project file at the top of the group: files outside " + folderList(below) + " open without a project." });
  }
  if (top && below.length) {
    findings.push({ level: "note", text: folderList(below) + (below.length === 1 ? " has a project file of its own" : " have project files of their own") +
      " – files below " + (below.length === 1 ? "it use that one" : "them use those") + ", the rest of the group uses " + top[0].filename + "." });
  }
  if (top && top.length === 1 && !below.length) {
    findings.push({ level: "ok", text: "One project file at the top of the group – Inventor finds every part of the group with it." });
  }
  if (setup.more) findings.push({ level: "note", text: "Only the first " + list.length + " project files are listed." });
  return { program: program || "", files: files, findings: findings, userStep: USER_STEPS[setup.default_cad] || "" };
}
