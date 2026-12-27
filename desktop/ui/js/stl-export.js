// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – *Export STL…* of the page of a person (#608): the part
// files of the latest check-ins with ticks, the deviation, an estimate of the
// time and the folder. The export is one task of the task list (js/tasks.js):
// one file after another, with progress and *Stop*; a file that fails is
// named and the others go on. The server makes the files (GET
// /files/{id}/stl), desktop/src/stlexport.rs writes them; the rules are in
// js/person-rules.js.
// Part of the desktop UI (ES modules, no build step; js/main.js starts it).

import { call, dialog, errorText, field, h, toast } from "./core.js";
import { fmtSize } from "/static/shared/js/format.js";
import { queueTask } from "./tasks.js";
import { isAbort, revsScope, taskKey } from "./task-rules.js";
import { STL_DEVIATION_DEFAULT, STL_DEVIATION_MAX, STL_DEVIATION_MIN, parseDeviation, stlNames, stlResult, stlSummary } from "./person-rules.js";

/** The folder of the last export since the start, offered again:
 *  `{ id, path }` of the desktop backend. */
var lastStlFolder = null;

/** Asks what to export; `files` as of person-rules.js stlFiles. */
export function stlExportDialog(person, files) {
  var folder = lastStlFolder;
  var boxes = files.map(function (f) {
    return h("input", { type: "checkbox", checked: f.ticked, on: { change: showSummary } });
  });
  var deviation = h("input", { type: "text", inputmode: "decimal", autocomplete: "off", value: String(STL_DEVIATION_DEFAULT), on: { input: showSummary } });
  var place = h("span.stl-folder", { text: folder ? folder.path : "No folder chosen" });
  var choose = h("button", { type: "button", on: { click: chooseFolder } }, "Choose folder…");
  var summary = h("p.hint", { role: "status" });

  function ticked() { return files.filter(function (f, i) { return boxes[i].checked; }); }
  function tickAll(on) {
    boxes.forEach(function (b) { b.checked = on; });
    showSummary();
  }
  function showSummary() { summary.textContent = stlSummary(ticked(), parseDeviation(deviation.value), fmtSize); }
  function chooseFolder() {
    call("stl_export_folder").then(function (chosen) {
      if (!chosen) return;
      folder = lastStlFolder = chosen;
      place.textContent = chosen.path;
      dlg.clear();
    }, function (err) { dlg.fail(err); });
  }

  // the title goes into a problem report (#381), so it names no person
  var dlg = dialog("Export STL files", h("div.stack", null, [
    h("div.stl-files", { role: "group", "aria-label": "Files to export" }, files.map(function (f, i) {
      return h("label.check", null, [boxes[i], h("span", null, [
        f.filename + " ",
        h("span.hint", { text: f.item_number + "/" + f.code + " · " + fmtSize(f.size_bytes) +
          (f.tessellated ? "" : " · as stored in the file") +
          (f.newer ? " · somebody checked in a newer version, which is exported" : "") })
      ])]);
    })),
    h("p", null, [
      h("button.link", { type: "button", on: { click: function () { tickAll(true); } } }, "All"), " ",
      h("button.link", { type: "button", on: { click: function () { tickAll(false); } } }, "None")
    ]),
    field("Deviation (mm)", deviation, "the largest distance between the triangles and the surface, for STEP parts; smaller is finer and slower"),
    h("p.hint", { text: "Other files are exported with the triangles they store; where a part has a STEP file too, only that one is ticked. The result is one binary STL file per part, in millimetres." }),
    h("div.stl-target", null, [choose, place]),
    summary
  ]), [
    { label: "Cancel", onClick: function (d) { d.close(); } },
    { label: "Export", primary: true, submit: true, onClick: function (d) {
      var chosen = ticked(), mm = parseDeviation(deviation.value);
      if (!chosen.length) { d.fail("Tick at least one file."); return; }
      if (mm === null) { d.fail("The deviation must be a number from " + STL_DEVIATION_MIN + " to " + STL_DEVIATION_MAX + " mm."); return; }
      if (!folder) { d.fail("Choose the folder for the STL files."); return; }
      d.close();
      exportStlFiles(person, chosen, mm, folder);
    } }
  ], { wide: true });
  showSummary();
}

/** The export as a task of the list. It touches no revision of the working
 *  folder: only tasks on the whole folder (and signing out) wait for it. */
function exportStlFiles(person, files, deviation, folder) {
  var job = Date.now(), names = stlNames(files), stopped = false;
  var result = { total: files.length, done: [], failed: [], stopped: false };
  function exportOne(f, i) {
    return call("stl_export_file", { job: job, folder: folder.id, id: f.id, name: names[i], deviation: f.tessellated ? deviation : null })
      .then(function (name) { result.done.push(name); }, function (err) {
        // a stop ends the file being made with an error of its own
        if (!stopped) result.failed.push({ filename: f.filename, message: errorText(err) });
      });
  }
  queueTask({
    title: "Export STL files of " + person.display_name,
    key: taskKey("stl-export", person.id), lane: "free", scope: revsScope([]),
    cancel: function () { stopped = true; call("stl_export_cancel", { job: job }).catch(function () {}); },
    describe: function () { return stlResult(result).title; },
    run: function (ctl) {
      return files.reduce(function (chain, f, i) {
        return chain.then(function () {
          if (stopped) return null;
          ctl.progress({ fraction: i / files.length, detail: (i + 1) + " of " + files.length + ": " + f.filename });
          return exportOne(f, i);
        });
      }, Promise.resolve()).then(function () {
        result.stopped = stopped;
        return { cancelled: stopped };
      });
    }
  }).then(function () {
    var r = stlResult(result);
    toast(r.title + (r.problems.length ? " – " + r.problems.slice(0, 3).join("; ") + (r.problems.length > 3 ? " (+" + (r.problems.length - 3) + " more)" : "")
      : result.done.length ? " to " + folder.path : ""), r.problems.length ? "error" : null, r.problems.length ? "Exporting STL files" : undefined);
  }, function (err) {
    if (!isAbort(err)) toast(errorText(err), "error", "Exporting STL files");
    else if (err.duplicate) toast("An STL export of " + person.display_name + " is in the list of tasks already.");
  });
}
