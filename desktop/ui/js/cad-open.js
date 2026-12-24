// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – "Check out and open": the CAD program that opens a file.
// Part of the desktop UI (ES modules, no build step; js/main.js starts it).
//
// The choice is made in Rust (desktop/src/cadlaunch.rs): the project group's
// default CAD program and version, else the newest installed version of the
// program that fits the file, else the operating system's default application.
//
// An Inventor assembly also opens in a model state and a design view (#656):
// what one click opens and what *Open in…* offers are the rules of
// cad-open-rules.js; the add-in in a running Inventor does it (src/cadlink.rs).

import { api, call, dialog, enc, errorText, field, h, toast } from "./core.js";
import { projectById } from "./shell.js";
import { serverUrl } from "./navigator.js";
import { canChoose, choiceRows, choiceText, hasOpenChoice, openChoice, openOptions, pickOf, rememberPick } from "./cad-open-rules.js";

export var cadFormatsPromise = null;
/** From the server's format list: `byExt` = extension → format family (only
 * extensions of one program; `.prt`, `.asm` … are ambiguous and left out),
 * `names` = family → program name ("Autodesk Inventor"). */
export function cadFormats() {
  if (!cadFormatsPromise) {
    cadFormatsPromise = api("GET", "/formats").then(function (r) {
      var byExt = {}, names = {};
      r.systems.forEach(function (s) {
        s.formats.forEach(function (f) {
          if (!f.family || f.ambiguous) return;
          names[f.family] = names[f.family] || s.name;
          f.extensions.forEach(function (e) { if (!byExt[e]) byExt[e] = f.family; });
        });
      });
      return { byExt: byExt, names: names };
    }, function (err) { cadFormatsPromise = null; throw err; });
  }
  return cadFormatsPromise;
}

var installedCadPromise = null;
/** The CAD programs found on this computer (`cad_installed`, src/cadlaunch.rs:
 *  `{family, version, label, path}`), asked once per start; [] when the
 *  search fails. Getting started names them (onboarding.js). */
export function installedCad() {
  if (!installedCadPromise) installedCadPromise = call("cad_installed").catch(function () { return []; });
  return installedCadPromise;
}

/** The format family of a file of a revision ("" = neutral: STEP, PDF …). */
export function fileFamily(f) {
  return (f && f.format_info && f.format_info.family) || "";
}

/** The project group's default CAD program of a revision. */
export function groupDefault(rev) {
  var p = rev && projectById(rev.project_id);
  return { family: (p && p.default_cad) || "", version: (p && p.default_cad_version) || "" };
}

/** What the Rust side needs to choose the program (`cadlaunch::Wish`). */
export function cadWish(rev, file) {
  var g = groupDefault(rev);
  return { file_family: fileFamily(file), group_family: g.family, group_version: g.version };
}

var KIND_RANK = { assembly: 0, model: 1, part: 1, drawing: 2 };

/**
 * The file "Check out and open" opens: a native CAD file (one with a format
 * family), of the group's default program when there is one – the assembly
 * before the part before the drawing, then by name. null without one.
 */
export function mainCadFile(files, groupFamily) {
  var natives = (files || []).filter(function (f) {
    return fileFamily(f) && KIND_RANK[f.format_info.kind] !== undefined;
  });
  var own = natives.filter(function (f) { return fileFamily(f) === groupFamily; });
  var pool = own.length ? own : natives;
  pool = pool.slice().sort(function (a, b) {
    return (KIND_RANK[a.format_info.kind] - KIND_RANK[b.format_info.kind]) || a.filename.localeCompare(b.filename);
  });
  return pool[0] || null;
}

/** How a file would be opened (`cadlaunch::OpenPlan`). */
export function openPlan(rev, file) {
  return call("cad_open_plan", { wish: cadWish(rev, file) });
}

/** How a file of a group's default program would be opened – the same
 *  rule as the chip (Getting started names the program with it, #422). */
export function groupOpenPlan(family, version) {
  return call("cad_open_plan", { wish: { file_family: family, group_family: family, group_version: version || "" } });
}

// ---------------------------------------------- model state and design view (#656)

/** Opening waits at most this long (ms) for what the file offers. */
var CHOICE_WAIT = 4000;

var choicesOf = {};
/** The model states and design views of an Inventor assembly
 *  (cad-open-rules.js openOptions), asked once per version; null when the
 *  server does not tell. */
function fileChoices(file) {
  var key = file.id + ":" + file.version;
  if (!choicesOf[key]) {
    choicesOf[key] = api("GET", "/files/" + enc(file.id) + "/design-views").then(openOptions, function () {
      // no connection, an older server: asked again next time
      delete choicesOf[key];
      return null;
    });
  }
  return choicesOf[key];
}

function picksKey() { return "tc.openIn:" + serverUrl(); }

// what was picked since the start: also where the storage is off
var picks = null;
function storedPicks() {
  if (!picks || picks.key !== picksKey()) {
    var list = [];
    try { list = JSON.parse(window.localStorage.getItem(picksKey()) || "[]"); } catch (e) { list = []; }
    picks = { key: picksKey(), list: list };
  }
  return picks.list;
}

function storePick(item, pick) {
  picks = { key: picksKey(), list: rememberPick(storedPicks(), item, pick) };
  try { window.localStorage.setItem(picks.key, JSON.stringify(picks.list)); } catch (e) { /* storage off: until the app ends */ }
}

/** What `file` opens in with one click (openChoice): the last pick for the
 *  item, else as the file was saved; null = nothing to pass on. Never fails
 *  and never holds the opening up for long. */
function choiceNow(rev, file) {
  if (!hasOpenChoice(file)) return Promise.resolve(null);
  var late = new Promise(function (resolve) { setTimeout(function () { resolve(null); }, CHOICE_WAIT); });
  return Promise.race([fileChoices(file), late]).then(function (options) {
    return openChoice(options, pickOf(storedPicks(), rev.item_number));
  });
}

/**
 * The entry *Open in…* beside the button `main` (*Open in CAD*, *Check out and
 * open*): picks another model state or design view for `file`, then does what
 * the button does. Hidden while there is nothing to choose; null for a file
 * that never has a choice.
 */
export function openInEntry(rev, file, main) {
  if (!hasOpenChoice(file)) return null;
  var options = null;
  fileChoices(file).then(function (o) { options = o; });
  var title = "Choose the model state and the design view " + file.filename + " opens in (Inventor)";
  return {
    label: "Open in…", icon: "launch", title: title,
    run: function () { openInDialog(rev, file, options, main); },
    sync: function (b, it) {
      b.classList.toggle("hidden", !canChoose(options));
      it.disabled = main.disabled;
      if (it.disabled) b.setAttribute("aria-disabled", "true"); else b.removeAttribute("aria-disabled");
      b.title = it.disabled ? main.title : title;
      // what the user picked last, as long as the file has it
      var now = openChoice(options, pickOf(storedPicks(), rev.item_number));
      b.querySelector(".menu-label").textContent = "Open in…" + (now && now.picked ? " (" + choiceText(now) + ")" : "");
    }
  };
}

function openInDialog(rev, file, options, main) {
  var pick = pickOf(storedPicks(), rev.item_number) || {};
  var select = function (names, active, picked) {
    return names.length < 2 ? null : h("select", null, choiceRows(names, active, picked).map(function (row) {
      return h("option", { value: row.value, selected: row.selected, text: row.text });
    }));
  };
  var states = select(options.states, options.state, pick.model_state);
  var views = select(options.views, options.view, pick.design_view);
  dialog("Open " + file.filename + " in…", h("div.stack", null, [
    states ? field("Model state", states) : null,
    views ? field("Design view", views) : null,
    h("p.hint", { text: "Remembered for " + rev.item_number + " on this computer. Inventor has to be running with the TeamCraft add-in; without it the file opens as Inventor decides." })
  ]), [
    { label: "Cancel", onClick: function (d) { d.close(); } },
    { label: main.textContent, primary: true, submit: true, onClick: function (d) {
      storePick(rev.item_number, { model_state: states && states.value, design_view: views && views.value });
      d.close();
      main.click();
    } }
  ]);
}

/** Opens a file of the working folder with the chosen program (an Inventor
 * that already runs with the working folder's project, #350, or a SOLIDWORKS
 * that already runs, #557) and says with which – an Inventor assembly in the
 * model state and design view picked for it (#656). */
export function openWithCad(rev, file) {
  return choiceNow(rev, file).then(function (choice) {
    return call("workspace_open_cad", {
      project: rev.project_code, item: rev.item_number, code: rev.code, file: file.filename, wish: cadWish(rev, file), choice: choice
    });
  }).then(function (plan) {
    // reused: the running Inventor with the working folder's project (#350)
    // or the running SOLIDWORKS (#557) opened it; note: why a running one
    // was not used, the chosen model state and design view or why not (#656)
    // pending: the program is not done with the file yet, maybe because it
    // asks something – "Opened" follows with the event cad-open-ended
    var said = plan.pending || "Opened " + file.filename + " in " + (plan.program ? plan.label : "the default application") +
      (plan.reused ? " (the instance that was already running)" : "");
    var more = [plan.fallback ? plan.reason : "", plan.note].filter(Boolean).join(" – ");
    toast(said + (more ? " – " + more : ""), plan.note || plan.pending ? "info" : null);
    return plan;
  });
}

/** The chip next to "Check out and open": the program that will open the
 * file; a click opens the group's setting in the web UI. */
export function cadTargetChip(rev, file) {
  var chip = h("button.cad-target", {
    type: "button", text: "…", title: "Looking for the CAD program on this computer",
    disabled: !file,
    on: {
      click: function () {
        if (!rev.project_id) return;
        call("open_web", { path: "/projects/" + rev.project_id + "#default-cad" }).catch(function (e) { toast(errorText(e), "error"); });
      }
    }
  });
  if (!file) {
    chip.textContent = "No CAD file";
    chip.title = "This revision has no native CAD file (part, assembly or drawing of one CAD program).";
    return chip;
  }
  openPlan(rev, file).then(function (p) {
    chip.textContent = p.label;
    chip.title = file.filename + ": " + p.reason + (rev.project_id ? " Click to see the project group's default CAD program (web UI)." : "");
    chip.classList.toggle("is-fallback", !!p.fallback);
  }, function () {
    chip.textContent = "Default app";
    chip.title = "The program could not be chosen – the operating system opens the file.";
  });
  return chip;
}

/**
 * The CAD program of a scanned folder (Import CAD folder): the format family
 * with the most files, with the newest version the scan read from the files
 * (`scan.versions`, Inventor only). null without native CAD files.
 */
export function detectFolderProgram(scan, formats) {
  var counts = {}, total = 0;
  scan.files.forEach(function (f) {
    var dot = f.name.lastIndexOf(".");
    var fam = dot > 0 ? formats.byExt[f.name.slice(dot + 1).toLowerCase()] : null;
    if (!fam) return;
    counts[fam] = (counts[fam] || 0) + 1;
    total++;
  });
  var best = Object.keys(counts).sort(function (a, b) { return counts[b] - counts[a] || a.localeCompare(b); })[0];
  if (!best) return null;
  var version = (scan.versions || []).filter(function (v) { return v.family === best; })[0];
  return {
    family: best, version: version ? version.version : "", files: counts[best], total: total,
    name: (formats.names[best] || best) + (version ? " " + version.version : "")
  };
}
