// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – 3D viewer, workspace, check-out/in, edit, release, revise.
// Part of the desktop UI (ES modules, no build step; js/main.js starts it).

import { $, api, badge, beginTransfer, call, clear, confirmDialog, dialog, enc, errorNotice, errorText, field, h, invoke, lockBadge, materialField, rememberError, reportLink, run, setStatus, state, toast, tool } from "./core.js";
import { fmtDate, fmtSize, label } from "/static/shared/js/format.js";
import { canEdit, canEditProject, isCancelled, refreshWorklistCount, rescanLocalChanges, uploadLine } from "./shell.js";
import { reloadActive, renderActive, table } from "./tabs.js";
import { PROGRAM_LABEL, cadPrograms, dd, exportProgram, exportStep, loadRevision, noteLoopStep, openRevision, previewFormat, revisionAbilities } from "./revision.js";
import { openChange } from "./change.js";
import { reviewerProblem } from "./release-rules.js";
import { requestChangeDialog } from "./requests.js";
import { refreshStructure } from "./navigator.js";
import { fileFamily, openWithCad } from "./cad-open.js";
import { stateNames } from "./cad-open-rules.js";
import { previewRequests } from "./preview-request-rules.js";
import { previewTimer } from "./preview-timing.js";
import { previewParts } from "./preview-parts.js";
import { spaceMouseOptions } from "./space-mouse.js";
import { checkoutSummary, downloadParts, downloadSummary, incompleteGet, notOpenedText, unknownCopies, unknownCopiesText } from "./get-rules.js";
import { dropWaiting, holdScope, queueTask, removeIfWaiting, taskStateOf, whenTasksIdle, withScope } from "./tasks.js";
import { ALL_SCOPE, isAbort, revScope, revsScope, taskKey } from "./task-rules.js";
import { formatKinds } from "./folder-import.js";
import { isNewModelOfItsOwn, kindOf, workspacePath } from "./new-files.js";
import { createForCheckin, newFilesStep, noticeMissingNewFiles } from "./checkin-new.js";
import { goneFiles, goneText } from "./checkin-new-rules.js";
import { addDeletedAgain, deleteDeletedLocally } from "./deleted.js";
import { creationOrder, ownItemSuggestion, ownItemTexts } from "./checkin-new-rules.js";
import { offerBomUpdate, checkinBomText } from "./checkin-bom.js";
import { revisionInputs } from "./report-inputs.js";
import { otherStateLine, otherStatePath, otherStateRest } from "./other-state-rules.js";
import { planStepExports } from "./export-rules.js";
import { t } from "/static/shared/js/i18n.js";
import { markLock } from "./browser.js";
import { locksChanged } from "./lock-overview.js";
import { tabRevision } from "./lock-rules.js";

// ---------------------------------------------------------------- 3D viewer

// the mesh request of the viewer on screen: given up with the viewer
var preview = previewRequests(function (command, args) { return invoke(command, args); }, Date.now());

/** Whether the preview of `name` can place parts (as may_be_assembly of the server). */
function mayBeAssembly(name) {
  return /\.(iam|sldasm|asm|prt|catproduct|kicad_pcb)(\.\d+)?$/i.test(name || "");
}

// the time measuring of a preview load, when switched on (preview-timing.js)
function timePreview(what) {
  return previewTimer({
    storage: window.localStorage,
    now: function () { return performance.now(); },
    log: function (text) { console.info(text); },
    record: window.__previewTiming || (window.__previewTiming = [])
  }, what);
}

/**
 * Follows a measured load until its first picture: the answer is split into
 * the request to the server (`headers`, `body` from the Rust side) and the
 * rest (`ipc`), parsing is measured once more by itself, `shown` is parsing
 * and uploading, `frame` the first picture drawn to the end.
 */
function followPreview(timer, canvas, bytes) {
  return invoke("preview_timing").catch(function () { return null; }).then(function (rust) {
    if (rust) {
      timer.note("headers", rust.headers_ms);
      timer.note("body", rust.body_ms);
    }
    timer.note("bytes", bytes.byteLength);
    var before = performance.now();
    window.TeamCraftViewer.parseMesh(bytes);
    timer.note("parse", Math.round(performance.now() - before));
    timer.skip();
    var seen = new MutationObserver(function () {
      var ready = canvas.getAttribute("data-ready");
      if (!ready) return;
      seen.disconnect();
      if (ready !== "true") return;
      timer.step("shown");
      requestAnimationFrame(function () {
        var gl = canvas.getContext("webgl2");
        // waits until the graphics processor has drawn it
        if (gl) gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array(4));
        timer.step("frame");
        timer.done();
      });
    });
    seen.observe(canvas, { attributes: true, attributeFilter: ["data-ready"] });
    return bytes;
  });
}

export function disposeViewer() {
  preview.abandon();
  if (state.drawing) {
    state.drawing.dispose();
    state.drawing = null;
  }
  if (state.viewer) {
    try { state.viewer.dispose(); } catch (e) { /* already gone */ }
    state.viewer = null;
  }
}

// ---------------------------------------------------------------- 2D viewer

/** The 2D preview of a revision's drawings (shared/js/drawing.js). */
export function revDrawing(tab, el) {
  var files = tab.data.files.filter(function (f) { return f.format_info && f.format_info.drawing; });
  if (!files.length) {
    el.appendChild(h("p.empty", { text: "No DXF drawings or board files." }));
    return;
  }
  var hasBoard = files.some(function (f) { return f.format === "gerber" || f.format === "excellon"; });
  var board = hasBoard && tab.drawingFile === "board";
  var current = board ? { id: "board", filename: "board view" }
    : files.filter(function (f) { return f.id === tab.drawingFile; })[0] || files[0];
  if (current.id !== tab.drawingFile) tab.drawingVersion = null;
  tab.drawingFile = current.id;
  var version = tab.drawingVersion;
  if (files.length > 1 || hasBoard) {
    el.appendChild(h("div.row", null, files.map(function (f) {
      return h("button.small" + (f.id === current.id ? ".active" : ""), {
        type: "button",
        on: { click: function () { tab.drawingFile = f.id; tab.drawingVersion = null; renderActive(); } }
      }, f.filename);
    }).concat(hasBoard ? [h("button.small" + (board ? ".active" : ""), {
      type: "button",
      on: { click: function () { tab.drawingFile = "board"; renderActive(); } }
    }, "Board view")] : [])));
  }
  if (version) {
    el.appendChild(h("p.small.muted", null, [
      "An older version of " + current.filename + " is shown. ",
      h("button.link", { type: "button", on: { click: function () { tab.drawingVersion = null; renderActive(); } } }, "Show the current version")
    ]));
  }
  var host = h("div.drawing-view");
  el.appendChild(host);
  state.drawing = window.TeamCraftDrawing.mount(host, {
    name: current.filename,
    load: function () {
      var kind = board ? "board" : version ? "version-drawing" : "drawing";
      return invoke("file_bytes", { kind: kind, id: board ? tab.data.rev.id : version || current.id }).then(function (bytes) {
        return JSON.parse(new TextDecoder().decode(new Uint8Array(bytes)));
      }, function (e) { throw new Error(errorText(e)); });
    }
  });
}

export function revViewer(tab, el) {
  var files = tab.data.files.filter(function (f) { return previewFormat(f); });
  if (files.length) call("usage_count", { action: "open_3d_preview" }).catch(function () {});
  if (!files.length) {
    el.appendChild(h("p.empty", { text: "No 3D files (STEP, STL, OBJ, 3MF, glTF, PLY, point clouds, simulation results, …) – native CAD files (SolidWorks, NX, Creo, CATIA, …) are shown in 3D through a STEP export next to them." }));
    return;
  }
  var current = files.filter(function (f) { return f.id === tab.viewerFile; })[0] || files[0];
  tab.viewerFile = current.id;
  var canvas = h("canvas.viewer-canvas", { tabindex: "0", "aria-label": "3D view of " + current.filename });
  var status = h("p.small.muted", { role: "status", text: "Loading" });
  // "Loading …" and every error on the canvas itself: the status line below
  // can be out of view, which left a failed preview a silent black canvas (#290)
  var overlay = h("div.viewer-overlay.is-busy", null, h("span", { text: "Loading the 3D model …" }));
  var resetBtn = h("button.small", { type: "button", title: "Back to the initial view (double-click)" }, "Reset view");
  var upBtn = h("button.small.viewer-up", { type: "button", title: "Switch between Z-up and Y-up models" }, "Z up");
  // STL export of STEP/3MF/… models (e.g. for 3D printing); saved through a native dialog in Rust.
  var noExport = ["stl", "pts", "xyz", "las", "e57"].indexOf(previewFormat(current)) !== -1;
  // what an STL of this preview lacks (parts of an assembly left out)
  var stlNote = "";
  var stlBtn = noExport ? null : h("button.small", {
    type: "button", disabled: true, title: "Save the tessellated model as STL (units as in the file, usually mm)",
    on: {
      click: function () {
        var name = current.filename.replace(/\.[^.]+$/, "") + ".stl";
        var data;
        try { data = new Uint8Array(state.viewer.exportStl()); } catch (e) { toast(errorText(e), "error", "Exporting " + name, previewInputs); return; }
        invoke("save_stl", data, { headers: { "x-file-name": encodeURIComponent(name) } }).then(function (path) {
          if (path) toast("Saved " + path + (stlNote ? " – " + stlNote : ""));
        }, function (e) { toast(errorText(e), "error", "Saving " + name, previewInputs); });
      }
    }
  }, "Export STL…");
  // the exact shape of an Inventor part, made by the server (desktop/src/stepexport.rs)
  var stepBtn = previewFormat(current) === "inventor-part" ? h("button.small", {
    type: "button", title: "Save the exact shape as a STEP file for other CAD programs – the server makes it, Inventor is not needed",
    on: {
      click: function () {
        var name = current.filename.replace(/\.[^.]+$/, "") + ".step";
        stepBtn.disabled = true;
        invoke("save_step", { id: tab.viewerVersion || current.id, version: !!tab.viewerVersion, name: name }).then(function (saved) {
          if (!saved) return;
          toast("Saved " + saved.path);
          if (saved.note) toast(saved.note, "info");
        }, function (e) { toast(errorText(e), "error", "Exporting " + name, previewInputs); }).then(function () { stepBtn.disabled = false; });
      }
    }
  }, "Export STEP…") : null;
  // Inventor assemblies: the design views to switch between (filled in once
  // the server names them; an older server or a file without views: none)
  var viewSel = previewFormat(current) === "inventor-assembly" ? h("select.small", {
    hidden: true, "aria-label": "Design view of the assembly",
    title: "Design view (Inventor): which components are shown. Sub-assemblies show the view the chosen one sets for them.",
    on: { change: function () { tab.viewerView = viewSel.value || null; renderActive(); } }
  }) : null;
  // and its model states
  var stateSel = viewSel ? h("select.small", {
    hidden: true, "aria-label": "Model state of the assembly",
    title: "Model state (Inventor): which components are suppressed and which shape parts have.",
    on: { change: function () { tab.viewerState = stateSel.value || null; renderActive(); } }
  }) : null;
  // which components the note "may be shown in another model state" means;
  // asked for when opened (the server plans the preview once more for it)
  var otherBody = h("div");
  var otherAsked = false;
  var otherBox = h("details.viewer-other.small", { hidden: true, on: { toggle: function () {
    if (!otherBox.open || otherAsked) return;
    otherAsked = true;
    clear(otherBody);
    otherBody.appendChild(h("p.loading", { text: "Loading" }));
    api("GET", otherStatePath(tab.viewerVersion, current.id, tab.viewerView, tab.viewerState)).then(function (r) {
      clear(otherBody);
      otherBody.appendChild(h("ul", null, ((r && r.parts) || []).map(function (p) {
        var line = otherStateLine(p);
        return h("li", null, [line.times,
          h("button.link.mono", { type: "button", on: { click: function () { setLarge(false); openRevision(p.number, p.code); } } }, line.link),
          line.text]);
      })));
      var rest = otherStateRest(r);
      if (rest) otherBody.appendChild(h("p.hint", { text: rest }));
    }, function (e) {
      otherAsked = false; // closing and opening tries again
      clear(otherBody);
      otherBody.appendChild(errorNotice("p.hint", errorText(e), "Asking which model states may show other components"));
    });
  } } }, [h("summary", { text: "Which components may be shown in another model state?" }), otherBody]);
  if (tab.viewerViewOf !== current.id + "/" + (tab.viewerVersion || "")) tab.viewerView = tab.viewerState = null;
  tab.viewerViewOf = current.id + "/" + (tab.viewerVersion || "");
  // *Large view*: the view and its controls over the whole window, Esc back
  var largeBtn = h("button.small.viewer-large", { type: "button", title: "Show the model over the whole window (Esc: back)",
    on: { click: function () { setLarge(!tab.viewerLarge); } } }, "Large view");
  // hidden until the viewer finds WebHID without a permitted 3D mouse (#380)
  var spaceBtn = h("button.small", { type: "button", hidden: true, title: "Allow the app to use a 3D mouse (6-axis controller)" }, "Connect 3D mouse");
  var main;
  function setLarge(on) {
    tab.viewerLarge = on;
    main.classList.toggle("is-large", on);
    largeBtn.setAttribute("aria-pressed", on ? "true" : "false");
    document.removeEventListener("keydown", leaveByKey);
    document.removeEventListener("focusin", leaveByFocus);
    if (on) {
      document.addEventListener("keydown", leaveByKey);
      document.addEventListener("focusin", leaveByFocus);
    }
    if (state.viewer && state.viewer.resized) state.viewer.resized();
  }
  function gone() {
    if (main.isConnected) return false;
    document.removeEventListener("keydown", leaveByKey);
    document.removeEventListener("focusin", leaveByFocus);
    return true;
  }
  function leaveByKey(e) {
    // a dialog on top, or a list that used the Esc itself, comes first
    if (e.key !== "Escape" || e.defaultPrevented || gone() || $("dialog-root").lastElementChild) return;
    e.preventDefault();
    setLarge(false);
    largeBtn.focus({ preventScroll: true });
  }
  // Ctrl+F and the like put the focus behind the large view: give it up
  function leaveByFocus(e) {
    if (!gone() && !main.contains(e.target) && !$("dialog-root").contains(e.target)) setLarge(false);
  }
  el.appendChild(h("div.viewer-layout" + (files.length === 1 ? ".single" : ""), null, [
    h("div.viewer-files", null, [h("h3", { text: "Models" })].concat(files.map(function (f) {
      return h("button" + (f.id === current.id ? ".active" : ""), {
        type: "button", title: f.filename,
        on: { click: function () { tab.viewerFile = f.id; tab.viewerVersion = null; renderActive(); } }
      }, f.filename + "  v" + f.version);
    }))),
    // the lists of an assembly above the view: below it they are outside a small window
    main = h("div.viewer-main", null, [h("div.row.viewer-selects", null, [stateSel, viewSel, largeBtn]), h("div.viewer-stage", null, [canvas, overlay]),
      h("div.viewer-bar", null, [status, h("div.row", null, [upBtn, resetBtn, spaceBtn, stlBtn, stepBtn])]),
      otherBox,
      stateSel && tab.viewerState ? h("p.hint", { text: "Components are where they were when this model state was last used in Inventor; Inventor may move some when it is activated." }) : null,
      h("p.hint", { text: "Drag to rotate, right-drag or Shift + drag to pan (other buttons: the mouse setting below the view), wheel to zoom, arrow keys to turn, double-click to reset." })])
  ]));
  largeBtn.setAttribute("aria-pressed", "false");
  // the server converts the file into a mesh (pure Rust) – the app only draws it
  var versionId = tab.viewerVersion;
  if (viewSel) {
    api("GET", versionId ? "/file-versions/" + enc(versionId) + "/design-views" : "/files/" + enc(current.id) + "/design-views").then(function (r) {
      if (!viewSel.isConnected) return;
      var states = stateNames(r && r.model_states);
      if (states.length > 1) {
        var active = r.active_model_state;
        var shownState = tab.viewerState || active || "";
        if (!active) stateSel.appendChild(h("option", { value: "", selected: !shownState, text: "Model state as saved" }));
        states.forEach(function (name) {
          stateSel.appendChild(h("option", { value: name === active ? "" : name, selected: name === shownState,
            text: name + (name === active ? " (active)" : "") }));
        });
        stateSel.hidden = false;
      }
      var views = (r && r.views) || [];
      if (views.length < 2) return;
      var chosen = tab.viewerView || r.active;
      views.forEach(function (v) {
        viewSel.appendChild(h("option", { value: v.name === r.active ? "" : v.name, selected: v.name === chosen,
          text: v.name + (v.name === r.active ? " (active)" : "") }));
      });
      viewSel.hidden = false;
    }, function () { /* an older server: no design views */ });
  }
  // *Report…* of a failed preview (#381): the file, its format and version
  var previewInputs = revisionInputs(tab.data.rev, [["file", current.filename], ["format", previewFormat(current)],
    ["version", versionId ? "older version" : "v" + current.version]]);
  // a load failure is toasted (and so already kept for the report's recent messages)
  var toastedLoad = false;
  try {
    var viewer = state.viewer = window.TeamCraftViewer.mount(canvas, {
      statusEl: status,
      overlayEl: overlay,
      resetBtn: resetBtn,
      upBtn: upBtn,
      shading: previewParts.shading,
      spaceMouse: spaceMouseOptions(spaceBtn),
      // Inventor models are in millimetres; of other formats nothing says it
      unit: /\.(ipt|iam)$/i.test(current.filename) ? "mm" : "",
      // the exact dimensions of an Inventor part, for *Measure*; in an
      // assembly those of the part that was picked
      exactParts: true,
      exact: stepBtn || /\.iam$/i.test(current.filename) ? function (part) {
        if (!part && !stepBtn) return Promise.resolve(null);
        // of one part of an assembly, with what picked the mesh
        var query = part ? "?part=" + part.index + "&key=" + enc(part.key) +
          (tab.viewerView ? "&view=" + enc(tab.viewerView) : "") +
          (tab.viewerState ? "&model_state=" + enc(tab.viewerState) : "") : "";
        // of the version shown, not of one checked in since; the viewer
        // compares the mesh as well
        var shown = versionId ? Promise.resolve(versionId) : api("GET", "/files/" + enc(current.id) + "/versions").then(function (versions) {
          var found = versions.filter(function (v) { return v.version === current.version; })[0];
          return found ? found.id : null;
        });
        return shown.then(function (id) {
          return id ? api("GET", "/file-versions/" + enc(id) + "/surfaces" + query) : null;
        }).catch(function (e) {
          // an older server does not know them: the mesh is measured as before
          if (e && e.status === 404) return null;
          throw new Error(errorText(e));
        });
      } : null,
      onReady: function (info) {
        stlNote = (info && info.stlNote) || "";
        otherBox.hidden = !(info && info.otherState);
        window.TeamCraftViewer.showStlButton(stlBtn, info);
      },
      // the error on the canvas (parse, graphics memory, driver) offers
      // *Report…* in place (#471)
      onError: function (text) {
        // the errors only shown on the canvas (unreadable mesh, graphics
        // memory, lost context, driver) are kept for the report too
        if (toastedLoad) toastedLoad = false; else rememberError("Showing the 3D preview of " + current.filename + ": " + text);
        var link = reportLink("Showing the 3D preview of " + current.filename, text, previewInputs);
        var box = overlay.querySelector("span");
        if (link && box) box.append(" ", link);
      },
      load: function () {
        // a viewer replaced before its load started asks for nothing
        if (state.viewer !== viewer) return Promise.reject(new Error("The preview was closed."));
        var view = tab.viewerView || null, modelState = tab.viewerState || null;
        var timer = timePreview((view ? "view " : "") + (modelState ? "state " : "") + "mesh");
        // the parts already here are not sent again (preview-parts.js)
        var kept = previewParts.request();
        function ask(have) {
          return preview.fetch({ kind: versionId ? "version-mesh" : "mesh", id: versionId || current.id, view: view, modelState: modelState, have: have });
        }
        // only an assembly has parts to leave out
        return ask(mayBeAssembly(current.filename) ? kept.have : [])
          .then(function (answer) {
            if (timer) { timer.step("answer"); timer.note("received", answer.byteLength); }
            try {
              return kept.complete(answer);
            } catch (e) {
              // once more, whole
              previewParts.clear();
              return ask([]).then(previewParts.request().complete);
            }
          })
          .then(function (bytes) {
            if (!timer) return bytes;
            timer.step("parts");
            return followPreview(timer, canvas, bytes);
          })
          .catch(function (e) {
            // only while this viewer is still on screen: a late failure of a viewer already
            // replaced or disposed is not about the preview the user sees
            if (state.viewer === viewer) { toastedLoad = true; toast(errorText(e), "error", "Loading the 3D preview of " + current.filename, previewInputs); }
            throw e;
          });
      }
    });
  } catch (err) {
    // the viewer script itself failed: still no silent canvas
    clear(overlay);
    overlay.className = "viewer-overlay is-error";
    overlay.appendChild(h("span", { text: "The 3D view could not start: " + errorText(err) }));
    status.textContent = errorText(err);
  }
  // another design view or model state draws anew: stay large
  if (tab.viewerLarge) setLarge(true);
}

// ---------------------------------------------------------------- workspace

export function revWorkspace(tab, el) {
  var rev = tab.data.rev, can = revisionAbilities(tab.data);
  return Promise.all([call("workspace_status", { project: rev.project_code, item: rev.item_number, code: rev.code }), cadPrograms()]).then(function (r) {
    var ws = r[0], programs = r[1];
    var changed = ws.files.filter(function (f) { return f.state === "modified" || f.state === "new" || f.state === "moved_locally"; });
    var byHand = ws.files.filter(function (f) { return f.state === "moved_locally"; });
    var outdated = ws.files.filter(function (f) { return f.state === "outdated"; });
    var conflicts = ws.files.filter(function (f) { return f.state === "conflict"; });
    var clashes = ws.files.filter(function (f) { return f.state === "clash"; });
    var moved = ws.files.filter(function (f) { return f.state === "moved"; });
    var busy = ws.files.filter(function (f) { return f.state === "in_use"; });
    var deleted = ws.files.filter(function (f) { return f.state === "deleted"; });
    var ref = { project: rev.project_code, item: rev.item_number, code: rev.code };
    // #716: the two actions on a file deleted on the server
    function deletedButtons(f) {
      return [
        h("button.small", { type: "button", title: "Delete the copy on this computer (a changed one moves to .teamcraft/recovered)",
          on: { click: function () { deleteDeletedLocally(ref, f.name, f.path).then(reloadActive); } } }, "Delete locally"),
        can.checkin ? h("button.small", { type: "button", title: "Upload this file to the revision again – the check-out stays",
          on: { click: function () { addDeletedAgain(ref, f.name).then(reloadActive); } } }, "Add again") : null
      ];
    }
    var lockedByOther = rev.checked_out_by && rev.checked_out_by !== state.me.id;
    // STEP for the 3D preview, written by the CAD program installed here
    function stepButton(f) {
      var program = isHere(f) && exportProgram(f.name, programs);
      if (!program) return null;
      return h("button.small", {
        type: "button", title: "Create a STEP export with " + PROGRAM_LABEL[program] + " next to the file – check it in with the model for the 3D preview",
        on: { click: function () {
          run("Exporting " + f.name + " to STEP with " + PROGRAM_LABEL[program], function () { return exportStep(rev, f.name); },
            revisionInputs(rev, [["file", f.name], ["program", program]]))
            .then(function (step) { toast("Created " + step + " – check it in together with " + f.name); renderActive(); }, function () {});
        } }
      }, "STEP");
    }
    // SolidCraft designs of my check-out: the item number, revision and name
    // into the design's properties (solidcraft-cli, #369)
    function itemDataButton(f) {
      if (!rev.checked_out_by || lockedByOther || exportProgram(f.name, programs) !== "solidcraft") return null;
      if (!isHere(f)) return null;
      return h("button.small", {
        type: "button", title: "Write " + rev.item_number + ", revision " + rev.code + " and the item name into the design's properties in SolidCraft",
        on: { click: function () {
          run("Writing the item data into " + f.name, function () {
            return call("solidcraft_write_item_data", { project: rev.project_code, item: rev.item_number, code: rev.code, file: f.name,
              data: { item_number: rev.item_number, revision: rev.code, name: rev.name, item_id: String(rev.item_id || ""), revision_id: String(rev.id) } });
          }, revisionInputs(rev, [["file", f.name]])).then(function () { toast(f.name + " now carries " + rev.item_number + "/" + rev.code + " – check it in to keep it"); renderActive(); }, function () {});
        } }
      }, "Item data");
    }
    el.appendChild(h("section.panel", null, [
      h("div.panel-head", null, [
        h("h2", { text: "Working folder" }),
        h("div.row", null, [
          tool("Open folder", "folder", function () { openWorkspaceFolder(tab); }),
          tool("Get files", "download", function () { getRevisionFiles(rev); },
            { title: "Copy the current files of this revision into the working folder without checking out (read-only)" }),
          tool("Get with structure…", "download", function () { getStructureDialog(rev); },
            { title: "Copy this item and everything it consists of (BOM and referenced CAD files) into the working folder" }),
          can.checkin && changed.length ? tool("Park…", "upload", function () { checkinDialog(tab, true); },
            { title: "Upload your changes as new versions and keep the check-out – safe on the server if this computer is lost" }) : null,
          can.checkin ? tool("Check in…", "checkin", function () { checkinDialog(tab); }, { primary: changed.length > 0 }) : null
        ])
      ]),
      h("p.small.muted", null, ["Folder: ", h("span.mono", { text: ws.dir }),
        " · files you have not checked out are read-only; check out to change them."]),
      ws.released ? releasedNotice(ws.released, changed.length + conflicts.length) : null,
      rev.checked_out_by ? h("p.small", null, [lockBadge(lockedByOther ? rev.checked_out_by_name : "You", !lockedByOther),
        " checked out " + fmtDate(rev.checked_out_at) + " (" + lockAge(rev.checked_out_at) + ")" +
        (lockedByOther ? " – locked by " + rev.checked_out_by_name + ": only they can check in right now; your local changes stay in the working folder." : "")]) : null,
      !ws.exists ? h("p.empty", { text: "Not in your working folder yet – check out (or “Get files”) to copy the files." }) :
        ws.files.length ? table(["File", "Local state", "Server version", "Size", "On disk", ""], ws.files.map(function (f) {
          var version = f.server_version ? "v" + f.server_version : "—";
          if (f.base_version && f.server_version && f.base_version !== f.server_version) version += " (yours: v" + f.base_version + ")";
          if (f.base_version && !f.server_version && f.state !== "new") version = "removed (yours: v" + f.base_version + ")";
          var stateBadge = badge(f.state, SYNC_LABEL[f.state] || label(f.state));
          if (f.state === "clash") stateBadge.title = "Another file is at this place: " + f.clash_with + " – it is never overwritten.";
          if (f.state === "moved") stateBadge.title = "Moved or renamed on the server since you got it – your copy is at " + f.moved_from + ". “Get files” moves it here; your changes stay.";
          if (unknownCopies([f]).length) stateBadge.title = "Differs from the server; not copied here by TeamCraft, so its version is unknown.";
          if (f.state === "moved_locally") stateBadge.title = "You moved it here from " + f.moved_locally_from + " – the check-in moves it on the server too.";
          if (f.state === "in_use") stateBadge.title = f.problem;
          if (f.state === "deleted") stateBadge.title = "Deleted on the server – your " + (f.changed_locally ? "changed " : "") +
            "copy is still here. A check-in does not bring it back.";
          if (lockedByOther && isOnDisk(f)) stateBadge = h("span", null, [stateBadge, " ", badge("lock", "Locked by " + rev.checked_out_by_name)]);
          if (f.open_in) {
            var openBadge = badge("pending", "Open in " + f.open_in.program);
            openBadge.title = openInText(f) + " – save there before checking in.";
            stateBadge = h("span", null, [stateBadge, " ", openBadge]);
          }
          return {
            cls: f.state === "conflict" ? "row-conflict" : f.state === "clash" ? "row-clash" : null,
            cells: [h("span", null, [
              f.name,
              f.local_name ? h("span.dim.small", { text: " ← " + f.local_name, title: "Newest Creo iteration in the working folder; it is checked in as " + f.name }) : null,
              h("span.ws-path.mono", { text: f.path, title: "Place in the working folder" }),
              f.moved_from ? h("span.ws-path.mono.dim", { text: "your copy: " + f.moved_from, title: "Where your copy is – its old place" }) : null,
              f.moved_locally_from ? h("span.ws-path.mono.dim", { text: "moved from: " + f.moved_locally_from, title: "Its place on the server until you check it in" }) : null
            ]),
              stateBadge, version, !isOnDisk(f) ? "—" : fmtSize(f.size),
              !isOnDisk(f) ? "—" : h("span.ro-flag", { text: f.read_only ? "read-only" : "writable" }),
              h("span.row", null, [
                isHere(f) ? h("button.small", { type: "button", on: { click: function () { openLocalFile(tab, f); } } }, "Open") : null,
                isHere(f) ? stepButton(f) : null,
                itemDataButton(f),
                f.state === "deleted" ? deletedButtons(f) :
                  h("button.small", { type: "button", title: "Request a change to " + f.name + " (change request)", on: { click: function () { requestChangeDialog(rev, f.name); } } }, "Request…")
              ])]
          };
        }), { numeric: [3] }) : h("p.empty", { text: t(workspaceEmptyText(can)) }),
      clashes.length ? h("p.notice.error", { text: clashes.length + " file(s) cannot be placed because another item's file with the same folder and name is there: " +
        clashes.map(function (f) { return f.path + " (" + f.clash_with + ")"; }).join(", ") + ". Nothing was overwritten – give one of them another folder on the revision page." }) : null,
      conflicts.length ? h("p.notice.error", { text: conflicts.length + " file(s) changed here and on the server since you got them: " +
        conflicts.map(function (f) { return f.name; }).join(", ") + ". A check-in would overwrite the newer version, so the server refuses it – rename your copy, get the current files and merge your changes." }) : null,
      busy.length ? h("p.notice.warn", { text: busy.map(function (f) { return f.problem; }).join(" ") }) : null,
      deleted.length ? h("p.notice", { text: deleted.length + " file(s) were deleted on the server; your copies are still here: " +
        deleted.map(function (f) { return f.name + (f.changed_locally ? " (changed by you)" : ""); }).join(", ") + "." }) : null,
      outdated.length ? h("p.notice", { text: outdated.length + " file(s) have a newer version on the server: " +
        outdated.map(function (f) { return f.name; }).join(", ") + " – “Get files” replaces them (your unchanged copies)." }) : null,
      moved.length ? h("p.notice", { text: moved.length + " file(s) were moved or renamed on the server since you got them; your copies are still at their old place: " +
        moved.map(function (f) { return f.moved_from + " → " + f.path; }).join(", ") + ". “Get files” moves them here – your changes stay." }) : null,
      byHand.length ? h("p.notice", { text: byHand.length + " file(s) moved to another folder on this computer: " +
        byHand.map(function (f) { return f.moved_locally_from + " → " + f.path; }).join(", ") + ". Check them in – the server moves them too (with a new version only when you changed them)." }) : null,
      changed.length && !can.checkin ? h("p.notice", { text: changed.length + " local change(s), but you have not checked out this revision – " +
        (lockedByOther ? rev.checked_out_by_name + " holds the lock; check in after they released it." : "check out first, then check in.") }) : null
    ]));
  });
}

/** The line of an empty working folder of a revision, by what the user may
 *  do (#423): the holder of the check-out saves and checks in, who may check
 *  out is told to, everyone else only that it has no files yet. */
function workspaceEmptyText(can) {
  return can.checkin ? "empty.workspace_folder.mine" : can.checkout ? "empty.workspace_folder" : "empty.workspace_folder.none";
}

/** After somebody else released my check-out (issue #173, step 10): who,
 * when, why – and that the local changes stay but need a new check-out. */
export function releasedNotice(released, localChanges) {
  var text = localChanges ? released.message : "Your check-out was released by " + released.by_name + ".";
  return h("p.notice" + (localChanges ? ".error" : ""), { role: "status" }, [
    h("strong", { text: text }),
    " " + fmtDate(released.at) + (released.reason ? " – reason: " + released.reason.replace(/[.!?]?$/, ".") : ".") +
      (localChanges ? " Check the revision out again, then check in or park your changes." : "")
  ]);
}

/** "Get": an item with everything it consists of – BOM under a revision
 * rule and the CAD files it references – into the working folder. */
export function getStructureDialog(rev, guard) {
  var rule = h("select", null, [
    h("option", { value: "latest", text: "Latest revision of every part, also in work" }),
    h("option", { value: "released", text: "Latest released revision – parts without a release are listed" })
  ]);
  if (rev.state === "released") rule.value = "released";
  dialog("Get " + rev.item_number + "/" + rev.code + " with its structure", h("div.stack", null, [
    h("p", { text: "Copies the files of this revision, of every item in its BOM and of the parts its CAD files reference into your working folder, " +
      "each in its folder of the project group – so the assembly opens in the CAD program. Only missing and outdated files are downloaded; " +
      "files you changed are kept, and nothing is overwritten that belongs to another item." }),
    field("Revision rule", rule),
    h("p.small.muted", { text: "Files you have not checked out are read-only. The Get runs in the task list at the bottom right: Stop there ends it after the current part of a file – the next Get continues." })
  ]), [
    { label: "Cancel", onClick: function (d) { d.close(); } },
    { label: "Get files", primary: true, submit: true, onClick: function (d) {
      d.close();
      var ref = rev.item_number + "/" + rev.code;
      // a structure reaches into other revisions: the whole working folder
      folderTask("Get " + ref + " with its structure", "workspace_get", { item: rev.item_number, code: rev.code, rule: rule.value },
        { key: taskKey("get-structure", rev.item_number, rev.code, rule.value), scope: ALL_SCOPE })
        .then(function (r) { reportDownload(r, true); renderActive(); }, function (e) {
          if (!isAbort(e)) toast(errorText(e), "error", "Getting " + ref + " with its structure", revisionInputs(rev, [["rule", rule.value]]));
        });
    } }
  ], { guardKeys: guard && guard.guardKeys });
}

/**
 * A Get-family command of the desktop backend (`workspace_download`,
 * `workspace_get`, `workspace_checkout`, `workspace_checkout_many`) as a task
 * of the status bar's list (tasks.js): it waits for its turn – the Gets run
 * one at a time and after whatever touches the same revisions –, shows its
 * progress and *Stop*, and returns the promise of its result (an AbortError
 * when it never ran: removed from the list, or the same task waits or runs
 * already). Once the list is idle *Local changes* looks again (#416).
 * `opts`: `{ key, scope, describe }` (task-rules.js taskKey, revScope …).
 */
export function folderTask(title, command, args, opts) {
  var p = queueTask({
    title: title, key: opts.key, scope: opts.scope, progress: "get", cancel: stopGet,
    describe: opts.describe || downloadSummary,
    run: function () { return call(command, args); }
  });
  whenTasksIdle("local-changes", rescanLocalChanges);
  return p;
}

/** Changes the working folder (Settings, the first-start wizard) once no
 *  task of the list waits or runs before it – a hold of the whole working
 *  folder (tasks.js). Tasks asked for while it waited do not run: they were
 *  meant for the old folder. Resolves once the folder changed. */
export function changeWorkspaceDir(dir) {
  return withScope({ title: "Change the working folder", key: "workspace-dir", scope: ALL_SCOPE }, function () {
    return call("set_workspace_dir", { dir: dir }).then(function () {
      state.session.workspace_dir = dir;
      var status = $("status-ws");
      if (status) status.textContent = "Workspace: " + dir;
      dropWaiting("The working folder changed – it did not run");
    });
  });
}

/** *Stop* of the running Get: it ends after the current part of the file;
 *  the files copied so far stay, the next Get continues. */
export function stopGet() {
  call("workspace_cancel").catch(function () {});
}

/** The scope of a check-out: with *Check out with parts* (Settings, on by
 *  default) its Get reaches into the parts – the whole working folder. */
export function checkoutScope(refs) {
  return state.session && state.session.checkout_parts === false ? revsScope(refs) : ALL_SCOPE;
}

/** *Get files* of a revision as a task; problems open the result dialog. */
function getRevisionFiles(rev) {
  var ref = rev.item_number + "/" + rev.code;
  folderTask("Get " + ref, "workspace_download", { project: rev.project_code, item: rev.item_number, code: rev.code },
    { key: taskKey("get", rev.item_number, rev.code), scope: revScope(rev.item_number, rev.code) })
    .then(function (r) { reportDownload(r, true); renderActive(); }, function (e) {
      if (!isAbort(e)) toast(errorText(e), "error", "Getting the files of " + ref, revisionInputs(rev));
    });
}

/** The result of a Get: a toast, or a dialog with its problems (name
 *  clashes, failures, missing parts). `quiet`: the task list shows the
 *  result already – a toast only for local changes that were kept. */
export function reportDownload(r, quiet) {
  var parts = downloadParts(r);
  var problems = r.clashes.length || r.failed.length || r.unresolved.length || r.missing_references.length;
  if (!problems) {
    if (quiet && !r.kept.length) return;
    toast((parts.length ? parts.join(" · ") : "The working folder is up to date.") + (r.kept.length ? ": " + r.kept.join(", ") : ""), r.kept.length ? "info" : null);
    return;
  }
  function list(title, items) {
    if (!items.length) return null;
    return h("div", null, [h("h3", { text: title }), h("ul.small", null, items.slice(0, 100).map(function (t) { return h("li", { text: t }); })),
      items.length > 100 ? h("p.small.dim", { text: "… and " + (items.length - 100) + " more" }) : null]);
  }
  dialog(r.cancelled ? "Get stopped" : "Get finished with notes", h("div.stack", null, [
    h("p", { text: parts.join(" · ") + "." }),
    h("p.small.muted", null, ["Working folder: ", h("span.mono", { text: r.dir })]),
    list("Name clashes – nothing was overwritten", r.clashes.map(function (c) { return c.path + ": " + c.file + " – the place is taken by " + c.with; })),
    list("Kept (changed locally)", r.kept),
    list("Moved to their new place (moved on the server)", r.moved || []),
    list("Failed", r.failed),
    list("No revision for the rule", r.unresolved),
    list("Referenced in CAD files, not in TeamCraft", r.missing_references),
    r.failed.length ? reportLink("Getting files", r.failed.join("; "), [["failed", String(r.failed.length)]]) : null
  ]), [{ label: "Close", primary: true, submit: true, onClick: function (d) { d.close(); } }], { wide: true });
}

export function openWorkspaceFolder(tab) {
  var rev = tab && tab.data && tab.data.rev;
  call("workspace_open", rev ? { project: rev.project_code, item: rev.item_number, code: rev.code, file: null } : { project: null, item: null, code: null, file: null })
    .catch(function (e) { toast(errorText(e), "error"); });
}

/** A file of the Workspace status that is at its place on this computer:
 *  not missing and not left at an old place (`moved`, #593). */
function isOnDisk(f) {
  return f.state !== "missing" && f.state !== "moved";
}

/** …and is this revision's own file there (no clash, not deleted on the
 *  server): it can be opened. */
function isHere(f) {
  return isOnDisk(f) && f.state !== "clash" && f.state !== "deleted";
}

/** Labels of the sync states of working-folder files. */
export var SYNC_LABEL = {
  up_to_date: "Up to date", unchanged: "Up to date", modified: "Modified", outdated: "Outdated", conflict: "Conflict",
  "new": "New", missing: "Not in working folder", clash: "Name clash", moved: "Moved on the server", moved_locally: "Moved by you",
  in_use: "In use", deleted: "Deleted on the server",
  // the server answers "not found": a restricted project group the user left
  inaccessible: "No longer accessible – local copy only"
};

/** Offers to move a workspace of the old layout <group>/<item>/<revision>/
 * into the working-folder layout (asked after the sign-in). Resolves when
 * the question is answered (at once without one) – Getting started waits
 * for it (shell.js). */
export function checkWorkspaceLayout() {
  return call("workspace_migration_plan").then(function (plan) {
    if (!(plan.moves || plan.identical)) return null;
    return new Promise(function (resolve) { migrationDialog(plan, resolve); });
  }, function () { /* offline or no permission: asked again next time */ });
}

/** The migration question; `answered` runs after *Later*, or once the move
 *  has run (the dialog is modal: only its buttons close it). */
export function migrationDialog(plan, answered) {
  answered = answered || function () {};
  function describe(s) {
    if (s.action === "move") return s.from + " → " + s.to + (s.modified ? " (changed locally, moved along)" : "");
    if (s.action === "already_there") return s.from + " – the same file is already at " + s.to + " (old copy removed)";
    return s.from + " – stays: " + s.reason;
  }
  dialog("Move your workspace to the working-folder layout", h("div.stack", null, [
    h("p", { text: "Your workspace still has folders of the old layout <group>/<item>/<revision>/. TeamCraft now keeps one working folder per project group " +
      "that mirrors the folder structure of the files (<group>/<folder>/<file>), so CAD programs find the parts of an assembly." }),
    h("p", { text: plan.moves + " file(s) move, " + plan.identical + " identical cop" + (plan.identical === 1 ? "y is" : "ies are") + " removed, " +
      plan.kept + " stay where they are. Nothing is overwritten – files whose place is taken stay in the old folder and are listed." }),
    h("ul.small", null, plan.steps.slice(0, 200).map(function (s) { return h("li", { text: describe(s) }); })),
    plan.steps.length > 200 ? h("p.small.dim", { text: "… and " + (plan.steps.length - 200) + " more" }) : null,
    h("p.small.muted", null, ["Every step is written to ", h("span.mono", { text: plan.log })])
  ]), [
    { label: "Later", onClick: function (d) { d.close(); answered(); } },
    { label: "Move files", primary: true, submit: true, onClick: function (d) {
      d.close();
      // the whole working folder: everything else waits until the files are in place
      queueTask({ title: "Move the workspace to the working-folder layout", key: "migrate", lane: "free", scope: ALL_SCOPE, detail: "Moving files …",
        describe: function (r) { return r.moves + " file(s) moved"; },
        run: function () { return call("workspace_migrate"); } }).then(function (r) {
        var kept = r.steps.filter(function (s) { return s.action === "keep"; });
        dialog("Workspace moved", h("div.stack", null, [
          h("p", { text: r.moves + " file(s) moved, " + r.identical + " identical copies removed, " + r.kept + " kept in the old folders." }),
          kept.length ? h("ul.small", null, kept.slice(0, 200).map(function (s) { return h("li", { text: describe(s) }); })) : null,
          h("p.small.muted", null, ["Log: ", h("span.mono", { text: r.log })])
        ]), [{ label: "Close", primary: true, submit: true, onClick: function (dd) { dd.close(); renderActive(); } }], { wide: true });
        answered();
      }, function (err) {
        if (!isAbort(err)) toast(errorText(err), "error", "Moving the workspace");
        answered();
      });
    } }
  ], { wide: true, modal: true });
}


/** How long ago a lock was taken: "3 days", "5 h", "12 min", "just now". */
export function lockAge(iso) {
  var s = Math.max(0, Math.floor((Date.now() - Date.parse(iso)) / 1000));
  if (!isFinite(s)) return "—";
  if (s < 60) return "just now";
  if (s < 3600) return Math.floor(s / 60) + " min";
  if (s < 86400) return Math.floor(s / 3600) + " h";
  if (s < 172800) return "1 day";
  return Math.floor(s / 86400) + " days";
}

/** Warning before opening a file someone else has checked out, or null. */
export function foreignLockText(rev) {
  if (!rev.checked_out_by || rev.checked_out_by === state.me.id) return null;
  return rev.checked_out_by_name + " has checked out " + rev.item_number + "/" + rev.code + " (for " + lockAge(rev.checked_out_at) +
    ") and may be changing it – you can look at the files, but changes you make cannot be checked in until they release it.";
}

/** Opens a file of the workspace tab – with a warning if it is outdated,
 * in conflict or checked out by somebody else. */
export function openLocalFile(tab, f) {
  var rev = tab.data.rev;
  var lockText = foreignLockText(rev);
  function open(got) { openFile(tab, f.name, true, true, got); }
  if (f.state === "outdated") {
    dialog("Newer version on the server", h("div.stack", null, [
      h("p", { text: f.name + " in your workspace is v" + (f.base_version || "?") + "; the server has " +
        (f.server_version ? "v" + f.server_version : "removed it") + ". Get the current files first, so you do not work on an old version." }),
      lockText ? h("p.notice", { text: lockText }) : null
    ]), [
      { label: "Cancel", onClick: function (d) { d.close(); } },
      { label: "Open my copy", onClick: function (d) { d.close(); open(); } },
      { label: "Get latest and open", primary: true, submit: true, onClick: function (d) {
        d.close();
        folderTask("Get " + rev.item_number + "/" + rev.code + " and open " + f.name, "workspace_download",
          { project: rev.project_code, item: rev.item_number, code: rev.code },
          { key: taskKey("open", rev.item_number, rev.code, f.name), scope: revScope(rev.item_number, rev.code) })
          .then(function (r) { reportDownload(r, true); open(r); renderActive(); }, function (e) {
            if (!isAbort(e)) toast(errorText(e), "error", "Getting the latest files to open " + f.name, revisionInputs(rev, [["file", f.name]]));
          });
      } }
    ]);
    return;
  }
  var warnings = [];
  if (f.state === "conflict") warnings.push(f.name + " was changed here and on the server since you got it (yours: v" + (f.base_version || "?") +
    ", server: " + (f.server_version ? "v" + f.server_version : "removed") + "). Save your work under another name before you get the current version.");
  if (lockText) warnings.push(lockText);
  if (!warnings.length) { open(); return; }
  dialog(f.state === "conflict" ? "Conflicting file" : "Checked out by " + rev.checked_out_by_name,
    h("div.stack", null, warnings.map(function (w) { return h("p", { text: w }); })), [
      { label: "Cancel", onClick: function (d) { d.close(); } },
      { label: "Open anyway", primary: true, submit: true, onClick: function (d) { d.close(); open(); } }
    ]);
}

/** Opens a file of a revision: `local` = it is in the working folder already
 * (`got`: the Get that just brought it, if any), else it is fetched first. */
export function openFile(tab, filename, local, warned, got) {
  var rev = tab.data.rev;
  // taken now: the Get may wait in the task list while the tab loads again
  var files = tab.data.files || [];
  var lockText = warned ? null : foreignLockText(rev);
  var asked = lockText ? confirmDialog("Checked out by " + rev.checked_out_by_name, lockText, "Open anyway") : Promise.resolve(true);
  asked.then(function (ok) {
    if (!ok) return;
    // its own key: a Get of the same revision already in the list does not
    // swallow the opening; a second click on Open opens once
    var ready = local ? Promise.resolve(got) :
      folderTask("Get " + rev.item_number + "/" + rev.code + " to open " + filename, "workspace_download",
        { project: rev.project_code, item: rev.item_number, code: rev.code },
        { key: taskKey("open", rev.item_number, rev.code, filename), scope: revScope(rev.item_number, rev.code) });
    return ready.then(function (r) {
      // a native CAD file: in the CAD program chosen for it (cad-open.js) –
      // not after a stopped or failed Get, an assembly would open without
      // its parts (#348)
      var file = files.filter(function (f) { return f.filename === filename; })[0];
      if (fileFamily(file)) {
        var why = incompleteGet(r);
        if (why) { toast(notOpenedText(filename, why), "info"); return; }
        return openWithCad(rev, file);
      }
      return call("workspace_open", { project: rev.project_code, item: rev.item_number, code: rev.code, file: filename });
    });
  }).catch(function (e) { if (e && !isAbort(e)) toast(errorText(e), "error", "Opening " + filename, revisionInputs(rev, [["file", filename]])); });
}

/**
 * A check-out of one revision as a task (`args` = `{ project, item, code }`
 * of `workspace_checkout`). The lock is the user's at the click: a task that
 * has to wait for its turn takes it at once (the server keeps a lock for its
 * holder, so the task's own request later changes nothing); only the Get of
 * the files waits. Refused – someone else holds it –: the waiting task leaves
 * the list with the reason and a message says it; a task that already runs
 * reports the refusal itself.
 */
export function checkoutTask(title, args, opts) {
  var key = taskKey("checkout", args.item, args.code), ref = args.item + "/" + args.code;
  var asked = taskStateOf(key) !== null;
  var p = folderTask(title, "workspace_checkout", args, { key: key, scope: checkoutScope([args]), describe: opts && opts.describe });
  if (!asked && taskStateOf(key) === "waiting") {
    api("POST", "/items/" + enc(args.item) + "/revisions/" + enc(args.code) + "/checkout").then(function () {
      refreshWorklistCount();
    }, function (err) {
      if (removeIfWaiting(key, errorText(err))) toast("Checking out " + ref + ": " + errorText(err), "error", "Checking out " + ref);
    });
  }
  return p;
}

/** Check out: a task of the list (checkoutTask: the lock at once, then the
 *  Get of its files); its line says the result. `then(result)` runs once it
 *  is done (Check out and open) – never when it did not run or failed; asked
 *  for again while it waits or runs, a message says so. */
export function doCheckout(tab, then) {
  var rev = tab.data.rev, ref = rev.item_number + "/" + rev.code;
  checkoutTask("Check out " + ref, { project: rev.project_code, item: rev.item_number, code: rev.code }, { describe: checkoutSummary })
    .then(function (r) {
      // with structure: the parts came read-only, local files were never overwritten
      if (r.kept.length || r.clashes.length || r.failed.length || r.unresolved.length) reportDownload(r);
      refreshStructure();
      tab.sub = "workspace";
      reloadActive();
      refreshWorklistCount();
      // Check out and open: the files are in the working folder now
      if (then) then(r);
    }, function (err) {
      // the open waits for nothing that will come: say so
      if (err && err.duplicate && then) toast(ref + " is being checked out already – open it from its Workspace tab when it is done.", "info");
      if (isAbort(err)) return;
      // the lock may be taken although the Get failed: the worklist shows it
      refreshWorklistCount();
      toast(errorText(err), "error", "Checking out " + ref, revisionInputs(rev));
    });
}

/** Why a part of the structure cannot be ticked in *Check out parts…*, or
 * null; `info` is its revision in the working set (state, lock, group). */
export function checkoutBlocker(info) {
  if (!info) return "Not in the working set";
  if (info.locked_by_me) return "Already checked out by you";
  if (!canEdit()) return "Viewers cannot check out";
  // the group by its code; one the app does not know is left to the server
  var group = info.project_code ? state.projects.filter(function (p) { return p.code === info.project_code; })[0] : null;
  if (group && !canEditProject(group.id)) return "Not a member of project group " + info.project_code;
  if (info.state === "released") return "Released – revise it first";
  if (info.state === "in_review") return "In review";
  if (info.state !== "in_work") return label(info.state) + " – cannot be checked out";
  if (info.locked_by) return "Checked out by " + (info.locked_by_name || "another user");
  return null;
}

/** "Check out parts…" (#415): the parts of an assembly as a tree with
 * check boxes – state and lock holder per part, the ones that cannot be
 * checked out disabled with the reason. One step checks out the ticked
 * revisions (`POST /checkouts`, one transaction), makes their files in the
 * working folder writable and lists what the server refused. */
export function checkoutPartsDialog(tab) {
  var rev = tab.data.rev;
  var path = "/items/" + enc(rev.item_number) + "/revisions/" + enc(rev.code);
  run("Loading the structure of " + rev.item_number + "/" + rev.code, function () {
    return Promise.all([api("GET", path + "/bom?expand=true&rule=latest"), api("GET", path + "/workset?rule=latest")]);
  }).then(function (r) { showCheckoutParts(tab, r[0], r[1]); }, function () {});
}

function showCheckoutParts(tab, tree, set) {
  var rev = tab.data.rev;
  var byId = {};
  (set.revisions || []).forEach(function (w) { byId[w.revision_id] = w; });
  var seen = {}, rows = [], boxes = [];
  function row(depth, itemNumber, revision, name, note) {
    var info = revision ? byId[revision.id] : null;
    var blocker = revision ? checkoutBlocker(info) : note;
    var box = h("input", { type: "checkbox", disabled: !!blocker, checked: !!(info && info.locked_by_me),
      "aria-label": "Check out " + itemNumber + (revision ? "/" + revision.code : "") });
    if (!blocker) boxes.push({ input: box, pick: { project: info.project_code || null, item: itemNumber, code: revision.code } });
    var indent = h("span.indent");
    indent.style.width = (depth * 1.2) + "rem";
    rows.push({
      cells: [
        h("span", null, [indent, box, " ", h("span.mono", { text: itemNumber + (revision ? "/" + revision.code : "") })]),
        name,
        revision ? badge(revision.state) : "",
        h("span" + (blocker ? ".muted" : ""), { text: blocker || (info && info.via === "reference" ? "Referenced by a CAD file" : "Can be checked out") })
      ]
    });
  }
  row(0, tree.root_item_number, tree.root, tree.root.name, null);
  seen[tree.root.id] = true;
  function walk(nodes, depth) {
    (nodes || []).forEach(function (n) {
      var r = n.revision;
      if (n.restricted) { row(depth, "—", null, h("span.muted", { text: "Restricted item" }), "In a project group you are not a member of"); return; }
      if (!r) { row(depth, n.item_number, null, "", "No revision"); return; }
      // a part used more than once is offered at its first place only
      if (seen[r.id]) return;
      seen[r.id] = true;
      row(depth, n.item_number, r, r.name, null);
      walk(n.children, depth + 1);
    });
  }
  walk(tree.children, 1);
  // parts the CAD files reference without a BOM line
  (set.revisions || []).forEach(function (w) {
    if (seen[w.revision_id]) return;
    seen[w.revision_id] = true;
    row(1, w.item_number, { id: w.revision_id, code: w.code, state: w.state }, w.name, null);
  });
  function tickAll(on) { boxes.forEach(function (b) { b.input.checked = on; }); }
  var body = h("div.stack", null, [
    h("p", { text: "Tick the parts you want to change in the context of the assembly. They are checked out in one step and their files in your working folder become writable; " +
      "the others stay read-only. Parts that are released, in review or checked out by someone else cannot be ticked." }),
    boxes.length ? h("div.row", null, [
      h("button.small", { type: "button", on: { click: function () { tickAll(true); } } }, "Tick all"),
      h("button.small", { type: "button", on: { click: function () { tickAll(false); } } }, "Tick none")
    ]) : h("p.notice", { text: "Nothing in this structure can be checked out by you right now." }),
    table(["Item", "Name", "State", "Check-out"], rows)
  ]);
  dialog("Check out parts of " + rev.item_number + "/" + rev.code, body, [
    { label: "Cancel", onClick: function (d) { d.close(); } },
    { label: "Check out", primary: true, submit: true, onClick: function (d) {
      var picks = boxes.filter(function (b) { return b.input.checked; }).map(function (b) { return b.pick; });
      if (!picks.length) { d.fail("Tick at least one part."); return; }
      d.close();
      doCheckoutMany(picks);
    } }
  ], { wide: true });
}

/** Checks out `picks` ({project, item, code}) in one step – a task of the
 * list – and reports the refused revisions with the server's reason. */
export function doCheckoutMany(picks) {
  var keys = picks.map(function (p) { return taskKey(p.item, p.code); }).sort();
  folderTask("Check out " + picks.length + (picks.length === 1 ? " revision" : " revisions"), "workspace_checkout_many", { revisions: picks },
    { key: "checkout-many|" + keys.join(","), scope: revsScope(picks), describe: function (r) { return r.summary; } }).then(function (r) {
    var f = r.files;
    if (r.refused.length) {
      dialog("Some parts were not checked out", h("div.stack", null, [
        h("p", { text: r.summary }),
        h("ul.small", null, r.refused.map(function (o) {
          return h("li", null, [h("span.mono", { text: o.item ? o.item + "/" + o.code : (o.revision_id || "?") }), " – " + (o.message || o.reason || "refused")]);
        })),
        f.kept.length || f.clashes.length || f.failed.length
          ? h("p.small.muted", { text: "Files: " + f.kept.length + " kept (your local changes), " + f.clashes.length + " name clash(es), " + f.failed.length + " failed." }) : null
      ]), [{ label: "Close", primary: true, submit: true, onClick: function (d) { d.close(); } }], { wide: true });
    } else if (f.kept.length || f.clashes.length || f.failed.length) {
      reportDownload(f);
    }
    refreshStructure();
    reloadActive();
    refreshWorklistCount();
  }, function (err) {
    if (!isAbort(err)) toast(errorText(err), "error", "Checking out " + picks.length + " revisions", [["revisions", String(picks.length)]]);
  });
}

// Cancelling one's own check-out takes effect at once (the local files stay
// in the workspace); releasing someone else's lock is confirmed first. A task
// of the list (free lane: it waits only for what touches this revision – a
// check-out still waiting runs first).
export function doCancelCheckout(tab) {
  var rev = tab.data.rev, ref = rev.item_number + "/" + rev.code;
  var other = rev.checked_out_by !== state.me.id;
  function release() {
    queueTask({
      title: (other ? "Force unlock " : "Cancel check-out of ") + ref, key: taskKey("cancel-checkout", rev.item_number, rev.code),
      detail: other ? "Releasing the lock …" : "Releasing the check-out …",
      scope: revScope(rev.item_number, rev.code), lane: "free",
      run: function () {
        return api("POST", "/items/" + enc(rev.item_number) + "/revisions/" + enc(rev.code) + "/cancel-checkout").then(function () {
          // the unchanged local files become read-only again
          return call("workspace_status", { project: rev.project_code, item: rev.item_number, code: rev.code }).catch(function () {});
        });
      },
      describe: function () { return "The check-out is released"; }
    }).then(function () {
      // someone else's lock: the own worklist does not change, so fetchWorklist
      // marks nothing – Home's row and the Check-outs tabs follow here (#451)
      if (other) { markLock(rev.item_number, rev.code, null, null); locksChanged(); }
      if (!other) noteLoopStep("cancel");
      call("usage_count", { action: "cancel_checkout" }).catch(function () {});
      reloadActive(); refreshWorklistCount(); rescanLocalChanges();
    }, function (err) {
      if (!isAbort(err)) toast(errorText(err), "error", "Releasing the check-out", revisionInputs(rev));
    });
  }
  if (!other) { release(); return; }
  confirmDialog("Force unlock",
    "Release the check-out of " + ref + " held by " + rev.checked_out_by_name + "?",
    "Force unlock", true).then(function (ok) { if (ok) release(); });
}

/** Follows the check-in upload of the open check-in dialog (`upload-progress`). */
export var uploadWatcher = null;

/** "bracket.sc is open in SolidCraft on WS-12 (kim)" – from the lock file the program keeps (cadlock.rs). */
function openInText(f) {
  var o = f.open_in;
  return f.name + " is open in " + o.program + " on " + o.computer + (o.user ? " (" + o.user + ")" : "");
}

/** "Check in…" (`park` false) or "Park…" (`park` true, issue #173 step 10):
 * the same dialog with both buttons; `park` only decides the default one.
 * The revision is held (tasks.js holdScope) from the click until the dialog
 * is closed: it opens once the Gets, check-outs and discards of the revision
 * before it are done – so it lists the files as they are then –, and a Get
 * or discard of the revision asked for meanwhile waits until the check-in
 * ended. Tasks of other revisions go on – except uploads, which run one at
 * a time (the upload lane, task-rules.js). A tab without data (it was just
 * reloaded) reads its revision first (#612). */
export function checkinDialog(tab, park, guard) {
  return tabRevision(tab, loadRevision).then(function (rev) { return startCheckin(tab, park, rev, guard); }, function (err) {
    toast(errorText(err), "error", "Checking in " + tab.number + "/" + tab.code);
  });
}

function startCheckin(tab, park, rev, guard) {
  // the upload lane: the dialog's Cancel stops the upload started last (desktop cancel_upload)
  return holdScope({ title: (park ? "Park " : "Check in ") + rev.item_number + "/" + rev.code, key: taskKey("checkin", rev.item_number, rev.code),
    lane: "upload", scope: revScope(rev.item_number, rev.code) }).then(function (hold) {
    // the revision as the tab knows it now: released while this waited (a
    // Cancel check-out before it in the list), there is nothing to check in
    var now = tab.data && tab.data.rev && tab.data.rev.id === rev.id ? tab.data.rev : rev;
    if (now.checked_out_by !== state.me.id) {
      hold.release("dropped");
      toast(rev.item_number + "/" + rev.code + " is no longer checked out to you – nothing to check in.", "info");
      return;
    }
    // a throw before the dialog's own error handling still frees the revision
    try { return checkinFlow(tab, park, now, hold, guard); } catch (e) { hold.release("failed", errorText(e)); throw e; }
  }, function (err) {
    if (!isAbort(err)) toast(errorText(err), "error", "Checking in " + rev.item_number + "/" + rev.code, revisionInputs(rev));
  });
}

/** The check-in dialog of checkinDialog, with the revision held: every way
 *  out releases `hold` (once – release ignores a second call). */
function checkinFlow(tab, park, rev, hold, guard) {
  return Promise.all([call("workspace_status", { project: rev.project_code, item: rev.item_number, code: rev.code }), cadPrograms(),
    formatKinds().catch(function () { return {}; })]).then(function (r) {
    // #561: new files (New on this computer) that the files to check in use
    // become items first, so *Update the BOM from the CAD file* finds them
    var sending = r[0].files.filter(function (f) { return f.state === "modified" || f.state === "new" || f.state === "moved_locally"; })
      .map(function (f) { return { rel: f.path, name: f.name }; });
    return newFilesStep(sending, { then: "continue", usedOnly: true, guardKeys: guard && guard.guardKeys }).then(function (step) { return step ? r.concat([step]) : null; });
  }).then(function (r) {
    // #691: a file that is gone may have been renamed – look at the new files
    // as they are now, not as the last background scan saw them
    if (!r || !goneFiles(r[0].files, []).length) return r;
    return call("new_files_scan").then(function (scan) { return r.concat([scan.files]); }, function () { return r; });
  }).then(function (r) {
    if (!r) { hold.release("cancelled"); return; } // the new-files step was cancelled
    var ws = r[0], programs = r[1], kinds = r[2] || {}, step = r[3], loose = r[4] || [];
    // #683: a file that cannot be read may hold changes – no check-in until
    // it is closed (Park keeps the check-out and takes the others)
    var busy = ws.files.filter(function (f) { return f.state === "in_use"; });
    var busyText = busy.map(function (f) { return f.problem; }).join(" ");
    // #716: deleted on the server – added again only when the user ticks it
    var again = ws.files.filter(function (f) { return f.state === "deleted"; }).map(function (f) {
      return { name: f.name, changed: f.changed_locally, input: h("input", { type: "checkbox", checked: false }) };
    });
    // a file moved to another folder by hand: the check-in moves it on the
    // server too (and uploads it only when it changed)
    var candidates = ws.files.filter(function (f) {
      return f.state === "modified" || f.state === "new" || f.state === "moved_locally" || f.state === "conflict";
    });
    var own = ownItemTexts(rev);
    // conflicting files are offered, but not ticked: the server refuses them
    // anyway. A second model file is usually a new item of its own (#359):
    // its choice is *New item* unless the user deliberately adds it (#561);
    // `input` then only mirrors "add" for the code that reads the ticks.
    var boxes = candidates.map(function (f) {
      var ownItem = isNewModelOfItsOwn(f, ws.files, kinds);
      var b = { name: f.name, path: f.path, size: f.size, ownItem: ownItem, state: f.state,
        input: ownItem ? { checked: false } : h("input", { type: "checkbox", checked: f.state !== "conflict" }) };
      if (ownItem) {
        b.choice = h("select", { "aria-label": "What happens with " + f.name }, own.options.map(function (o) { return h("option", { value: o.value, text: o.label }); }));
        b.warning = h("p.small.notice.hidden", { text: own.warning });
        b.choice.addEventListener("change", function () {
          b.input.checked = b.choice.value === "add";
          b.warning.classList.toggle("hidden", b.choice.value !== "add");
        });
      }
      return b;
    });
    var strangers = unknownCopiesText(unknownCopies(candidates));
    var itemsMade = null; // the result of *New item* for such files (createForCheckin)
    var comment = h("input", { type: "text", maxlength: "2000", placeholder: "What changed, e.g. wall thickness 2 → 2.5 mm" });
    var progressLine = h("p.small.muted.hidden", { role: "status" });
    // Like the CAD add-ins of PDM systems: viewables at check-in.
    var exportable = boxes.filter(function (b) { return exportProgram(b.name, programs); });
    // large assemblies are never exported at check-in (#342): parts only
    function exportPlan(list) {
      return planStepExports(list.map(function (b) { return { name: b.name, program: exportProgram(b.name, programs), size: b.size }; }));
    }
    var firstPlan = exportPlan(exportable), largeSkipped = firstPlan.skipped, exportCount = firstPlan.export.length;
    // off by default (#342): an export through the CAD program can take many
    // minutes for a large assembly; the files are uploaded before it runs
    var withStep = h("input", { type: "checkbox", checked: false });
    var stepNote = exportCount ? h("label.check", null, [withStep,
      "Create STEP exports with " + exportable.map(function (b) { return PROGRAM_LABEL[exportProgram(b.name, programs)]; })
        .filter(function (v, i, a) { return a.indexOf(v) === i; }).join(" / ") +
      " for the 3D preview (" + exportCount + (exportCount === 1 ? " file" : " files") +
      ") – your files are uploaded first, a slow export can be skipped" +
      (largeSkipped.length ? "; not for " + largeSkipped.map(function (s) { return s.name; }).join(", ") + " (large assembly – its preview comes from the parts)" : "")])
      : largeSkipped.length ? h("p.small.muted", { text: "No STEP export at check-in for " + largeSkipped.map(function (s) { return s.name; }).join(", ") +
        " – large assemblies are not exported (their preview comes from the parts)." }) : null;
    // #407: on by default every time (the choice is not remembered); only on
    // a check-in – Park keeps the revision checked out, nothing is final yet
    var withBom = h("input", { type: "checkbox", checked: true });
    var bomNote = offerBomUpdate(ws, rev, kinds) ? h("label.check", null, [withBom,
      "Update the BOM from the CAD file – adds the parts the assembly uses and corrects counted quantities, never removes a line (not when parking)"]) : null;
    // renamed or deleted by hand: the check-in would end without a word of them
    var gone = goneText(goneFiles(ws.files, loose));
    var body = h("div.stack", null, [
      h("p.small.muted", null, ["From ", h("span.mono", { text: ws.dir })]),
      gone ? h("p.notice.warn", { role: "status", text: gone }) : null,
      candidates.length ? h("div.stack", null, boxes.map(function (b) {
        if (!b.ownItem) return h("label.check", null, [b.input, b.name, " ", badge(b.state, SYNC_LABEL[b.state])]);
        return h("div.stack.own-item", null, [
          h("div.row", null, [h("span", null, [b.name, " ", badge(b.state, SYNC_LABEL[b.state])]), b.choice]),
          h("p.small.muted", { text: own.note }),
          b.warning
        ]);
      })) : busy.length ? null : h("p.empty", { text: "No modified or new files – checking in only ends your check-out; the revision stays in work." }),
      busy.length ? h("p.notice.error", { role: "status", text: busyText + " Until then only Park is possible (it keeps your check-out)." }) : null,
      again.length ? h("div.stack", null, [h("p.small.muted", { text: "Deleted on the server – your copy is still here. Tick to add a file again:" })]
        .concat(again.map(function (b) {
          return h("label.check", null, [b.input, "Add again: " + b.name + (b.changed ? " (changed by you)" : "")]);
        }))) : null,
      step && step.text ? h("p.small.muted", { text: step.text }) : null,
      strangers ? h("p.notice.warn", { text: strangers }) : null,
      candidates.some(function (f) { return f.open_in; }) ? h("p.notice", { text: "Still open: " +
        candidates.filter(function (f) { return f.open_in; }).map(openInText).join("; ") +
        ". Unsaved changes there are not checked in – save first, or check in anyway." }) : null,
      boxes.some(function (b) { return b.state === "conflict"; }) ? h("p.notice.error", { text: "Conflict: these files changed on the server since you got them. " +
        "The server refuses to overwrite the newer version (nothing is stored) – save your copy under another name, get the current files and merge." }) : null,
      stepNote,
      bomNote,
      field("Comment", comment, "stored with every new version"),
      progressLine
    ]);
    // While the check-in runs the dialog stays open (no Escape, no backdrop).
    // Without STEP exports Cancel stops it between two chunks of a large file
    // or half-way through the request with the small files – nothing is
    // stored, the revision stays checked out. Once every byte is sent the
    // server finishes the check-in; the dialog then says so.
    // With STEP exports (#342) the ticked files go to the server first,
    // parked (the lock stays), so a slow or failed export never costs the
    // check-in; during an export Cancel skips it (the CAD program it started
    // is ended), and the check-in follows with the STEP files written so far.
    var running = false, cancelled = false, phase = "", skipping = false;
    // *Report…* of a failure (#381): the revision, the ticked file names, STEP
    function ticked() { return boxes.concat(again).filter(function (b) { return b.input.checked; }).map(function (b) { return b.name; }); }
    function checkinInputs() {
      return revisionInputs(rev, [["files", ticked().join(", ")], ["park", park ? "yes" : ""],
        ["step exports", stepNote && withStep.checked ? "yes" : ""]]);
    }
    // closed without a check-in (Cancel, Escape, a click beside it): the
    // revision is free again; after a check-in the release came first
    var opts = { wide: true, guardKeys: guard && guard.guardKeys, inputs: checkinInputs, onClose: function () { hold.release("cancelled", "Closed"); } };
    function stopped() { return { status: 499, message: "Cancelled." }; }
    dialog((park ? "Park " : "Check in ") + rev.item_number + "/" + rev.code, body, [
      { label: "Cancel", onClick: function (d) {
        if (!running) { d.close(); return; }
        if (phase === "export") {
          if (skipping) return;
          skipping = true;
          progressLine.textContent = "Skipping the STEP exports …";
          call("cad_export_cancel").catch(function () {});
          return;
        }
        if (cancelled) return;
        cancelled = true;
        progressLine.textContent = "Stopping …";
        progressLine.classList.remove("hidden");
        call("cancel_upload").catch(function () {});
      } },
      // Park: the same upload, but the lock stays (issue #173, step 10) –
      // the work is safe on the server, the revision stays yours.
      { label: "Park (keep checked out)", primary: !!park, submit: !!park, onClick: function (d) { send(d, true); } },
      { label: "Check in", primary: !park, submit: !park, onClick: function (d) { send(d, false); } }
    ], opts);
    function send(d, parking) {
      if (running) return;
      // #561: a new part next to the revision left at *New item* becomes an
      // item of its own first (checked in, its BOM from its CAD file); the
      // check-in follows without it
      var picks = boxes.filter(function (b) { return b.choice && b.choice.value === "new"; });
      if (picks.length && !itemsMade) {
        // modal like the upload: closed now, the check-in would follow
        // without its hold of the revision
        running = true; cancelled = false; opts.modal = true;
        progressLine.textContent = "Creating " + (picks.length === 1 ? "an item" : picks.length + " items") + " for the new " +
          (picks.length === 1 ? "file" : "files") + " …";
        progressLine.classList.remove("hidden");
        // from here the check-in has a line in the task list
        hold.progress({ detail: progressLine.textContent, fraction: null });
        var list = picks.map(function (b) {
          return ownItemSuggestion({ name: b.name, path: b.path }, workspacePath(state.session.workspace_dir, b.path), kindOf(b.name, kinds));
        });
        createForCheckin(creationOrder(list, {})).then(function (made) {
          running = false; opts.modal = false;
          itemsMade = made;
          picks.forEach(function (b) { b.choice.disabled = true; });
          // Cancel while the items were made: they stay, the check-in does not start
          if (cancelled) {
            cancelled = false;
            progressLine.textContent = "The new items were made; the check-in did not start.";
            hold.progress({ detail: "Waiting for your answer …", fraction: null, idle: true });
            return;
          }
          send(d, parking);
        }, function (err) {
          running = false; cancelled = false; opts.modal = false;
          progressLine.classList.add("hidden");
          hold.progress({ detail: "Failed – the dialog says why", fraction: null, idle: true });
          d.fail(err);
        });
        return;
      }
      var files = ticked();
      if (!parking && busy.length) { d.fail(busyText + " Then open Check in again – or park the other files."); return; }
      if (parking && !files.length) { d.fail("Tick the files to park – parking keeps the check-out and uploads only those."); return; }
      running = true; cancelled = false; skipping = false; opts.modal = true;
      // a counted transfer: the update window does not replace the app meanwhile (#466)
      var endTransfer = beginTransfer();
      var plan = stepNote && withStep.checked
        ? exportPlan(boxes.filter(function (b) { return files.indexOf(b.name) !== -1; }))
        : { export: [], skipped: [] };
      var toExport = plan.export;
      var ref = rev.item_number + "/" + rev.code;
      var args = { project: rev.project_code, item: rev.item_number, code: rev.code, comment: comment.value };
      // the dialog's line and the check-in's line in the task list
      function show(text, fraction) {
        if (cancelled) return;
        progressLine.textContent = text;
        progressLine.classList.remove("hidden");
        hold.progress({ detail: text, fraction: typeof fraction === "number" ? fraction : null });
      }
      var bomResult = null; // the `bom` part of the check-in answer (#407)
      function upload(command, names, text) {
        phase = "upload";
        show(text);
        uploadWatcher = function (p) { show(uploadLine(p), p.total ? (p.sent || 0) / p.total : null); };
        var extra = { files: names };
        if (command === "workspace_checkin") extra.bomFromReferences = !!(bomNote && withBom.checked);
        return call(command, Object.assign({}, args, extra)).then(function (r) {
          uploadWatcher = null;
          if (command === "workspace_checkin" && r) bomResult = r.bom || null;
          return r;
        });
      }
      var steps = [], stored = false;
      // a large assembly skipped by the rule is named in the result (#342)
      var exportFailures = plan.skipped.map(function (s) { return s.name + ": " + s.why; });
      // one export after the other: the CAD program handles one document at a
      // time. A failed or skipped export never stops the check-in (#342,
      // #368): the file goes without its STEP and the result says why.
      function exportAll() {
        phase = "export";
        return toExport.reduce(function (chain, name) {
          return chain.then(function () {
            if (skipping) { exportFailures.push(name + ": skipped"); return; }
            var started = Date.now();
            var what = "Exporting " + name + " to STEP with " + PROGRAM_LABEL[exportProgram(name, programs)];
            function tick() { show(what + " … " + elapsedText(Date.now() - started) + " – your files are on the server; Cancel skips the export"); }
            tick();
            var timer = setInterval(tick, 1000);
            return exportStep(rev, name).then(function (step) {
              clearInterval(timer);
              if (steps.indexOf(step) < 0 && files.indexOf(step) < 0) steps.push(step);
            }, function (e) {
              clearInterval(timer);
              exportFailures.push(name + ": " + (skipping ? "skipped" : errorText(e)));
            });
          });
        }, Promise.resolve());
      }
      var done;
      if (!toExport.length) {
        done = upload(parking ? "workspace_park" : "workspace_checkin", files, parking ? "Parking …" : "Checking in …");
      } else {
        done = upload("workspace_park", files, "Uploading " + files.join(", ") + " …").then(function () {
          stored = true;
          if (cancelled) throw stopped();
          return exportAll();
        }).then(function () {
          if (cancelled) throw stopped();
          if (parking && !steps.length) return null;
          return upload(parking ? "workspace_park" : "workspace_checkin", steps, parking ? "Parking the STEP exports …" : "Checking in …");
        });
      }
      done.then(function () {
        endTransfer();
        running = false; uploadWatcher = null; phase = "";
        setStatus("");
        var all = files.concat(steps);
        hold.release("done", parking ? "Parked " + all.length + " file(s) – still checked out to you" : "Checked in" + (all.length ? " with " + all.length + " file(s)" : ""));
        d.close();
        var bomLine = parking ? "" : checkinBomText(bomResult);
        if (!parking) noteLoopStep("checkin");
        toast((parking ? "Parked " + all.join(", ") + " on the server – " + ref + " stays checked out to you"
          : "Checked in " + ref + (all.length ? " with " + all.join(", ") : "")) +
          (bomLine ? ". " + bomLine : "") +
          (cancelled ? " – the server already had every file when you cancelled" : "") +
          (exportFailures.length ? ". No STEP export for " + exportFailures.join("; ") : "") +
          (itemsMade ? ". " + itemsMade.text : ""),
          cancelled || exportFailures.length || (itemsMade && itemsMade.failed) ? "info" : null);
        reloadActive();
        refreshWorklistCount(); rescanLocalChanges();
        // new files the assembly uses that its BOM did not find (#561)
        if (!parking && bomResult) {
          noticeMissingNewFiles([{ ref: ref, bom: bomResult, rev: { project_code: rev.project_code, item_number: rev.item_number, code: rev.code } }]);
        }
      }, function (err) {
        endTransfer();
        running = false; uploadWatcher = null; opts.modal = false; phase = "";
        setStatus("");
        if (stored) {
          // the chosen files are on the server already: never offer to send them again
          hold.release(cancelled || isCancelled(err) ? "cancelled" : "failed", "Parked – the check-in " + (cancelled || isCancelled(err) ? "was cancelled" : "failed"));
          d.close();
          toast(files.join(", ") + " are on the server (parked) and " + ref + " is still checked out to you – " +
            (cancelled || isCancelled(err) ? "the check-in was cancelled." : "the check-in failed: " + errorText(err)), cancelled || isCancelled(err) ? "info" : "error",
            "Checking in " + ref, checkinInputs);
          reloadActive();
          refreshWorklistCount(); rescanLocalChanges();
          return;
        }
        if (cancelled || isCancelled(err)) {
          hold.release("cancelled", "Nothing was stored");
          d.close();
          toast("Check-in of " + ref + " cancelled – nothing was stored; the revision is still checked out to you.", "info");
          reloadActive();
          return;
        }
        progressLine.classList.add("hidden");
        // the dialog stays open for another try; closing it frees the revision
        hold.progress({ detail: "Failed – the dialog says why", fraction: null, idle: true });
        d.fail(err);
      });
    }
  }, function (err) {
    hold.release("failed", errorText(err));
    toast(errorText(err), "error", "Comparing the working folder of " + rev.item_number + "/" + rev.code, revisionInputs(rev));
  }).catch(function (err) {
    // a fault while the dialog was built: never leave the revision held
    hold.release("failed", errorText(err));
    console.error(err);
  });
}

/** `0:07`, `12:34` – how long an export has been running. */
export function elapsedText(ms) {
  var s = Math.max(0, Math.floor(ms / 1000));
  return Math.floor(s / 60) + ":" + String(s % 60).padStart(2, "0");
}

export function editDialog(tab) {
  var rev = tab.data.rev;
  var name = h("input", { type: "text", value: rev.name, maxlength: "200", required: true });
  var materialF = materialField(rev.material), material = materialF.input;
  var mass = h("input", { type: "text", inputmode: "decimal", value: rev.mass_kg === null ? "" : String(rev.mass_kg) });
  var cost = h("input", { type: "text", inputmode: "decimal", value: rev.unit_cost === null ? "" : String(rev.unit_cost) });
  var desc = h("textarea", { maxlength: "10000" });
  desc.value = rev.description || "";
  function num(input) {
    var v = input.value.trim().replace(",", ".");
    if (!v) return null;
    var n = Number(v);
    if (!isFinite(n)) throw new Error("'" + input.value + "' is not a number.");
    return n;
  }
  dialog("Edit " + rev.item_number + "/" + rev.code, h("div.stack", null, [
    field("Name", name), materialF.el,
    h("div.grid-2", null, [field("Mass per unit (kg)", mass), field("Unit cost (€)", cost)]),
    field("Description", desc)
  ]), [
    { label: "Cancel", onClick: function (d) { d.close(); } },
    {
      label: "Save", primary: true, submit: true, onClick: function (d) {
        var body;
        try {
          body = { name: name.value, material: material.value, description: desc.value, mass_kg: num(mass), unit_cost: num(cost) };
        } catch (e) { d.fail(e.message); return; }
        return api("PATCH", "/items/" + enc(rev.item_number) + "/revisions/" + enc(rev.code), body).then(function () {
          d.close(); toast("Saved " + rev.item_number + "/" + rev.code); reloadActive();
        }, function (err) { d.fail(err); });
      }
    }
  ], { wide: true });
}

/**
 * Release workflow: creates a change order for this revision, assigns the
 * reviewers (CAD editors of the project group are offered) and submits it.
 */
export function releaseDialog(tab) {
  var rev = tab.data.rev;
  var mine = rev.checked_out_by === state.me.id;
  var title = h("input", { type: "text", maxlength: "200", required: true, value: "Release " + rev.item_number + "/" + rev.code + " – " + rev.name });
  var priority = h("select", null, ["low", "normal", "high", "critical"].map(function (p) {
    return h("option", { value: p, text: label(p), selected: p === "normal" });
  }));
  var desc = h("textarea", { maxlength: "20000", placeholder: "What is released and why" });
  var others = h("input", { type: "text", placeholder: "user names, comma-separated" });
  var submitNow = h("input", { type: "checkbox", checked: true });
  // A change releases a whole product: unreleased BOM children, drawings and
  // specifications have to go with it (the server blocks the submit otherwise).
  var withDeps = h("input", { type: "checkbox", checked: true });
  var reviewerBox = h("div.stack", null, h("p.loading", { text: "Loading the members of " + (rev.project_code || "the project group") }));
  var boxes = [];
  if (rev.project_code) {
    api("GET", "/projects/" + enc(rev.project_code) + "/members").then(function (members) {
      clear(reviewerBox);
      var candidates = members.filter(function (m) {
        return m.active && m.user_id !== state.me.id && (m.role === "editor" || m.role === "admin");
      });
      if (!candidates.length) {
        // A release needs a second person (four-eyes principle): with nobody
        // else in the group, offer the draft first instead of a submit that
        // cannot work (a single-user test server never gets past it).
        submitNow.checked = false;
        reviewerBox.appendChild(h("p.notice", { text: "Nobody else in " + rev.project_code + " can review this change. " +
          "Name a CAD editor or administrator of another group below, or create the change as a draft – " +
          "a release always needs a second person (four-eyes principle)." }));
      }
      candidates.forEach(function (m) {
        var input = h("input", { type: "checkbox" });
        boxes.push({ username: m.username, input: input });
        reviewerBox.appendChild(h("label.check", null, [input, m.display_name, h("span.dim", { text: " " + m.username + " · " + label(m.role) })]));
      });
    }, function (err) { clear(reviewerBox); reviewerBox.appendChild(errorNotice("p.notice.error", errorText(err), "Loading the reviewers of " + rev.project_code, revisionInputs(rev))); });
  } else {
    clear(reviewerBox);
  }
  var body = h("div.stack", null, [
    mine ? h("p.notice", { text: "You still hold the check-out. Check in your workspace changes first – submitting releases the lock without uploading anything." }) : null,
    field("Title", title),
    h("div.grid-2", null, [field("Priority", priority), h("label.check", null, [submitNow, "Submit for review now"])]),
    h("label.check", null, [withDeps, "Include unreleased dependencies", h("span.dim", { text: " – BOM children, drawings and specifications in work, level by level" })]),
    field("Description", desc),
    h("h3", { text: "Reviewers" }),
    h("p.hint", { text: "All reviewers must approve; you cannot review your own change (four-eyes principle)." }),
    reviewerBox,
    field("Other reviewers", others, "optional")
  ]);
  dialog("Release " + rev.item_number + "/" + rev.code, body, [
    { label: "Cancel", onClick: function (d) { d.close(); } },
    {
      label: "Create change", primary: true, submit: true, onClick: function (d) {
        var problem = reviewerProblem(boxes.filter(function (b) { return b.input.checked; }).map(function (b) { return b.username; }),
          others.value, state.me.username, submitNow.checked);
        if (problem.error) { d.fail(problem.error); return; }
        var reviewers = problem.reviewers;
        var number = null, submitting = false;
        setStatus("Creating the change …");
        return api("POST", "/changes", { title: title.value, description: desc.value, priority: priority.value }).then(function (c) {
          number = c.number;
          return api("POST", "/changes/" + enc(number) + "/items", { item: rev.item_number, revision: rev.code });
        }).then(function () {
          return withDeps.checked ? api("POST", "/changes/" + enc(number) + "/dependencies") : null;
        }).then(function () {
          return reviewers.reduce(function (p, username) {
            return p.then(function () { return api("POST", "/changes/" + enc(number) + "/reviewers", { username: username }); });
          }, Promise.resolve());
        }).then(function () {
          submitting = true;
          return submitNow.checked ? api("POST", "/changes/" + enc(number) + "/submit") : null;
        }).then(function () {
          setStatus("");
          d.close();
          call("usage_count", { action: "release" }).catch(function () {});
          toast(number + (submitNow.checked ? " submitted for review – " + rev.item_number + "/" + rev.code + " is now In Review" : " created as draft"));
          tab.data = null;
          refreshWorklistCount();
          openChange(number);
        }, function (err) {
          if (!number) { setStatus(""); d.fail(err); return; }
          if (submitting) {
            // complete (revisions and reviewers) – the change tab finishes it
            setStatus("");
            d.fail(errorText(err) + " – " + number + " stays a draft; fix this and submit it in its tab.");
            tab.data = null;
            openChange(number);
            return;
          }
          // a revision, dependency or reviewer was refused: take the half-made
          // draft back, so no orphan blocks the revisions (#291)
          return api("POST", "/changes/" + enc(number) + "/cancel").then(function () {
            setStatus("");
            d.fail(errorText(err) + " – nothing was released; the draft " + number + " was cancelled.");
          }, function () {
            setStatus("");
            d.fail(errorText(err) + " – " + number + " exists as a draft; finish or cancel it in its tab.");
            tab.data = null;
            openChange(number);
          });
        });
      }
    }
  ], { wide: true });
}

export function doRevise(tab) {
  reviseRevision(tab.data.rev.item_number, tab.data.rev.code);
}

export function reviseRevision(number, code) {
  confirmDialog("Revise", "Create a new revision of " + number + " based on " + code + "? It is checked out to you.", "Revise").then(function (ok) {
    if (!ok) return;
    run("Creating the next revision", function () {
      return api("POST", "/items/" + enc(number) + "/revisions/" + enc(code) + "/revise");
    }, [["item", number], ["revision", code]]).then(function (nr) {
      toast("Created " + nr.item_number + "/" + nr.code + " (in work, checked out to you)");
      openRevision(nr.item_number, nr.code, "workspace");
      refreshWorklistCount();
    }, function () {});
  });
}

export function doObsolete(tab) {
  var rev = tab.data.rev;
  confirmDialog("Mark obsolete", "Mark " + rev.item_number + "/" + rev.code + " as obsolete? This cannot be undone.", "Mark obsolete", true).then(function (ok) {
    if (!ok) return;
    run("Marking obsolete", function () {
      return api("POST", "/items/" + enc(rev.item_number) + "/revisions/" + enc(rev.code) + "/obsolete");
    }, revisionInputs(rev)).then(function () { toast(rev.item_number + "/" + rev.code + " is now obsolete"); reloadActive(); }, function () {});
  });
}

// ---------------------------------------------------------------- add files

/** What the Files section says about adding files, by state: { text, ok }.
 * `ok` = Add files… works (it checks the revision out first if needed). */
export function filesHint(d) {
  var rev = d.rev, can = revisionAbilities(d), item = rev.item_number + "/" + rev.code;
  if (can.edit) return { ok: true, text: "Add files… copies files into your workspace; or edit the files there, then check in." };
  if (rev.state === "in_work" && rev.checked_out_by) {
    return { ok: false, text: "Checked out by " + rev.checked_out_by_name + " since " + fmtDate(rev.checked_out_at) + " – files can be added after check-in." };
  }
  if (rev.state === "in_work" && can.checkout) return { ok: true, text: "To add or replace files, check out this revision – Add files… does that for you." };
  if (rev.state === "released" || rev.state === "obsolete") {
    return { ok: false, text: label(rev.state) + " revisions are frozen – Revise to add files to a new revision" + (can.revise ? "." : " (editors of the project group can do that).") };
  }
  if (rev.state === "in_review") return { ok: false, text: item + " is in review and frozen – files can be added once the change is decided, or to a new revision." };
  return { ok: false, text: "Only editors of the project group can add files." };
}

/** The work of *Add files* as one task of the list: the check-out first
 *  when the revision is not checked out by the user (a Get – *Stop* ends
 *  it, then nothing is copied), then the copy into the working folder.
 *  Resolves with the result of `workspace_add_files` plus `checkout` (the
 *  check-out's Get, or null) – or `{ cancelled: true }` when it stopped. */
function addFilesTask(tab, rev, mineAtClick, where, args) {
  var stopped = false;
  var task = queueTask({
    title: "Add files to " + rev.item_number + "/" + rev.code,
    key: taskKey("add-files", rev.item_number, rev.code, args.paths.slice().sort().join("|"), args.subfolder),
    scope: mineAtClick ? revScope(rev.item_number, rev.code) : checkoutScope([{ item: rev.item_number, code: rev.code }]),
    progress: "get",
    cancel: mineAtClick ? undefined : function () { stopped = true; stopGet(); },
    describe: function (r) {
      if (r.cancelled) return "Stopped – nothing added";
      var n = r.copied.length;
      return (n ? "Added " + (n === 1 ? r.copied[0] : n + " files") : "Nothing added") +
        (r.skipped.length ? " · " + r.skipped.length + " not replaced" : "");
    },
    run: function (ctl) {
      // the lock as it is now, not as it was at the click: a check-out that
      // ended while this waited needs no second one; a cancelled one of a
      // revision that was the user's stops it (its scope is that revision
      // only – a check-out with its parts needs the wider one)
      ctl.progress({ fraction: null, detail: "Checking the check-out …" });
      var lock = api("GET", "/items/" + enc(rev.item_number) + "/revisions/" + enc(rev.code)).then(function (now) {
        if (now.revision.checked_out_by === state.me.id) return null;
        if (mineAtClick) throw new Error(rev.item_number + "/" + rev.code + " is no longer checked out to you – nothing was added. Check it out, then add the files again.");
        return call("workspace_checkout", where);
      });
      return lock.then(function (co) {
        if (stopped || (co && co.cancelled)) return { cancelled: true, checkout: co, copied: [], skipped: [] };
        ctl.progress({ fraction: null, detail: "Copying into the working folder …" });
        return call("workspace_add_files", args).then(function (r) { return Object.assign({ checkout: co }, r); });
      });
    }
  });
  whenTasksIdle("local-changes", rescanLocalChanges);
  return task;
}

/** "Add files…": pick files, copy them into the working folder of the
 * revision (checking it out first if needed), optionally check in now.
 * The originals stay where they are; a name that exists asks first.
 * `presetPaths`: files dropped on the window (#418, js/drop.js) – used
 * instead of the file dialog, with the same checks. */
export function addFilesDialog(tab, presetPaths) {
  var rev = tab.data.rev, hint = filesHint(tab.data);
  if (!hint.ok) { toast(hint.text, "error"); return; }
  var mine = rev.checked_out_by === state.me.id;
  var where = { project: rev.project_code, item: rev.item_number, code: rev.code };
  var chosen = presetPaths && presetPaths.length ? Promise.resolve(presetPaths.slice()) : call("pick_files");
  chosen.then(function (paths) {
    if (!paths.length) return;
    var subfolder = h("input", { type: "text", placeholder: "revision's main folder", spellcheck: "false" });
    var checkNow = h("input", { type: "checkbox" });
    var listing = h("div.stack");
    var ticks = [];
    function refresh() {
      call("workspace_add_plan", Object.assign({ paths: paths, subfolder: subfolder.value.trim() }, where)).then(function (items) {
        clear(listing);
        ticks = [];
        items.forEach(function (p) {
          var tick = null;
          if (p.new_version || p.exists_locally) {
            tick = h("input", { type: "checkbox" });
            ticks.push({ name: p.name, input: tick });
          }
          listing.appendChild(h("label.check", null, [tick, h("span", null, [p.name, " ",
            h("span.dim.small", { text: "→ " + p.rel }),
            p.new_version ? h("span.small", null, [" ", badge("modified", "new version"), " – replaces the copy in the working folder"]) :
              p.exists_locally ? h("span.small", null, [" ", badge("clash", "exists"), " – replaces the file that is there"]) : null])]));
        });
        if (ticks.length) listing.appendChild(h("p.small.muted", { text: "Tick the files that may replace what is there; unticked ones are not added." }));
      }, function (e) { clear(listing); listing.appendChild(errorNotice("p.error-text", errorText(e), "Listing the files to add", revisionInputs(rev))); });
    }
    subfolder.addEventListener("change", refresh);
    refresh();
    dialog("Add files to " + rev.item_number + "/" + rev.code, h("div.stack", null, [
      h("p.small.muted", { text: "The files are copied into your working folder – your originals are not moved or changed. Same name as an existing file means a new version." }),
      mine ? null : h("p.notice", { text: "This revision is not checked out by you: it is checked out first." }),
      listing,
      field("Sub-folder", subfolder, "optional, below the revision's main folder; ignored for files that are new versions"),
      h("label.check", null, [checkNow, "Check in now (otherwise they are listed as new files in Check in…)"])
    ]), [
      { label: "Cancel", onClick: function (d) { d.close(); } },
      { label: "Add files", primary: true, submit: true, onClick: function (d) {
        var confirmed = ticks.filter(function (t) { return t.input.checked; }).map(function (t) { return t.name; });
        var args = Object.assign({ paths: paths, subfolder: subfolder.value.trim(), confirmed: confirmed }, where);
        var thenCheckIn = checkNow.checked;
        d.close();
        addFilesTask(tab, rev, mine, where, args).then(function (r) {
          var co = r.checkout;
          if (co && (co.kept.length || co.clashes.length || co.failed.length || co.unresolved.length)) reportDownload(co);
          if (co) refreshStructure();
          refreshWorklistCount();
          if (r.cancelled) { reloadActive(); return; }
          if (r.skipped.length) toast("Not replaced: " + r.skipped.join(", "), "info");
          if (thenCheckIn && r.copied.length) {
            // the tab read its revision before the check-out: read it again,
            // also when another tab is in front by now (#612)
            tab.data = null;
            reloadActive();
            checkinDialog(tab);
          } else { tab.sub = "workspace"; reloadActive(); }
        }, function (e) {
          if (isAbort(e)) { reloadActive(); return; }
          // the check-out may have taken the lock before the copy failed
          refreshStructure();
          refreshWorklistCount();
          toast(errorText(e), "error", "Adding files to " + rev.item_number + "/" + rev.code, revisionInputs(rev));
          reloadActive();
        });
      } }
    ], { wide: true, inputs: function () { return revisionInputs(rev, [["files", paths.map(function (p) { return String(p).split(/[\\/]/).pop(); }).join(", ")]]); } });
  }, function (e) { toast(errorText(e), "error"); });
}
