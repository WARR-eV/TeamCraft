// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – *Settings → CAD add-ins*: what is shown for the status
// src/cadaddin.rs answers – the state per Inventor version, the buttons and
// the notes. The pure part (no DOM, no imports):
// scripts/desktop-cad-addin-setup-rules.test.mjs tests it;
// cad-addin-setup.js shows it.

var UPDATE = { action: "install", label: "Update" };
var REMOVE = { action: "remove", label: "Remove" };

/** The add-in as it is installed for this user: `{text, level, buttons}`,
 *  buttons as far as the files of this build and the policy allow. */
export function addinState(status) {
  var there = status.installed_version ? " " + status.installed_version : "";
  var here = status.bundled_version ? " " + status.bundled_version : "";
  var canInstall = status.bundled && !status.turned_off;
  function view(text, level, install) {
    var buttons = install && canInstall ? [install] : [];
    if (status.installed !== "none" && !status.required) buttons = buttons.concat([REMOVE]);
    return { text: text, level: level, buttons: buttons };
  }
  switch (status.installed) {
    case "current": return view("Installed" + there, "ok", null);
    case "different":
      return view(status.installed_version && status.installed_version === status.bundled_version
        ? "Installed" + there + " – another build than this app's"
        : "Installed" + there + " – this app has" + (here || " another one"), "warn", UPDATE);
    case "newer":
      return view("Installed" + there + " – newer than this app's" + here, "warn", { action: "install", label: "Replace" });
    case "incomplete": return view("Installed incompletely", "warn", UPDATE);
    case "unknown": return view("Installed" + there, "", null);
    default: return view("Not installed", "", { action: "install", label: "Install" });
  }
}

/**
 * The view of the section. Returns `{rows: [{name, text, level, buttons:
 * [{action, label}]}], notes: [{level: "warn"|"note", text}]}`.
 */
export function cadAddinView(status) {
  status = status || {};
  if (!status.available) {
    return { rows: [], notes: [{ level: "note", text: "Not available on this system: the Inventor add-in exists only for Windows." }] };
  }
  var inventors = status.inventors || [];
  var supported = inventors.filter(function (i) { return i.supported; });
  var state = addinState(status);
  var rows = inventors.map(function (i) {
    if (!i.supported) return { name: i.label, text: "Not supported – the add-in needs Inventor 2025 or later", level: "", buttons: [] };
    return { name: i.label, text: state.text, level: state.level, buttons: state.buttons };
  });
  // installed although no Inventor takes it (uninstalled since): removable
  if (!supported.length && status.installed !== "none") {
    rows.push({ name: "Installed add-in", text: state.text, level: state.level, buttons: status.required ? [] : [REMOVE] });
  }
  var notes = [];
  if (status.turned_off) {
    notes.push({ level: "warn", text: "Your organization turned off the TeamCraft add-ins: they cannot be installed or updated here, and an installed one does not connect." });
  }
  if (status.required) {
    notes.push({ level: "note", text: "Your organization requires the add-in: TeamCraft installs and updates it when it starts while Inventor is closed, and it cannot be removed here." });
  }
  if (!inventors.length) notes.push({ level: "note", text: "No Autodesk Inventor was found on this computer." });
  if (!status.bundled) {
    notes.push({ level: "note", text: "This build of TeamCraft does not carry the add-in files, so it cannot install or update the add-in. The guide Inventor add-in says how to build and install it." });
  }
  if (supported.length > 1) {
    notes.push({ level: "note", text: "One installation serves every Inventor version from 2025 of your Windows user: Install, Update and Remove apply to all of them." });
  }
  if (supported.some(function (i) { return parseInt(i.version, 10) >= 2027; })) {
    notes.push({ level: "note", text: "Inventor 2027 blocks the add-in at first, because it is not signed. You lift that yourself: Tools → Add-Ins, select TeamCraft, untick Block, tick Loaded/Unloaded and Load Automatically. TeamCraft never changes this setting." });
  }
  return { rows: rows, notes: notes };
}

/** What a finished action is told with. */
export function addinDone(action, before, after) {
  if (action === "remove") {
    return after.installed === "none" ? "The Inventor add-in was removed." : "The add-in was not removed.";
  }
  return (before.installed === "none" ? "The Inventor add-in is installed." : "The Inventor add-in is updated.") +
    " Start Inventor to load it.";
}
