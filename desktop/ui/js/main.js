// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – user interface (plain JavaScript, no build step).
//
// Layout in the style of classic PLM rich clients: a global navigation rail
// (Home, Worklist, Changes, Search), a navigator tree, object tabs with
// sub-tabs (Overview, Files, Structure, Where used, Changes, History,
// 3D viewer, Workspace), a context toolbar and a status bar.
//
// Every server call goes through the Rust commands (src/commands.rs); data
// from the server is only ever inserted as text, never as HTML.
//
// Modules: core.js, skins.js, connect.js, shell.js, navigator.js, tabs.js, tasks.js, task-rules.js, assistant.js, agent.js, revision.js, references.js, workspace.js, change.js, requests.js, dialogs.js, bom-import.js, bom-lines.js, group-sync.js, folder-import.js, settings.js, onboarding-rules.js, onboarding.js, crash.js, drop.js, key-rules.js, submit-rules.js, picture-rules.js, space-mouse.js, main.js.

import { $, TAURI, call, errorNotice, errorText, h, invoke, setStatus, state, toast, withBuild } from "./core.js";
import { applySkin } from "./skins.js";
import { checkServerVersion, initConnect, showConnect, startLocalServer, tryLocalServer } from "./connect.js";
import { checkUpdateNow, enterShell, initShell, onLive, onPackageProgress, refreshWorklistCount, uploadLine } from "./shell.js";
import { selectView } from "./navigator.js";
import { activeTab, reloadActive } from "./tabs.js";
import { agent, onAgentEvent, openAgent } from "./agent.js";
import { openWorkspaceFolder, uploadWatcher } from "./workspace.js";
import { initTasks, onGetProgress } from "./tasks.js";
import { newItemDialog } from "./dialogs.js";
import { importBomDialog } from "./bom-import.js";
import { getProjectsDialog } from "./group-sync.js";
import { importFolderDialog, importTutorial } from "./folder-import.js";
import { openAbout, openSettings, preferredLanguage, signOut } from "./settings.js";
import { loadLanguage } from "/static/shared/js/i18n.js";
import { reportDialog } from "./report.js";
import { checkCrashReports, initCrashWatch } from "./crash.js";
import { onSolidcraftRequest } from "./solidcraft-bridge.js";
import { onCadGone, onCadPlaceEnded, onCadPlaces, onCadRequest } from "./cad-addin.js";
import { initItemMenu } from "./item-menu.js";
import { initDrop } from "./drop.js";
import { openOnboarding } from "./onboarding.js";
import { keyAction, onePerPress } from "./key-rules.js";

// ======================================================================
// Zoom: Ctrl + mouse wheel (trackpads: pinch), Ctrl/Cmd + + / - / 0
// ======================================================================

export var ZOOM_MIN = 0.5, ZOOM_MAX = 2.5;

export function setZoom(level) {
  level = Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, level));
  if (Math.abs(level - state.zoom) < 0.0005) return;
  state.zoom = level;
  showZoom();
  invoke("set_zoom", { level: level }).catch(function (e) { toast(errorText(e), "error"); });
}

export function showZoom() {
  var el = $("status-zoom");
  el.textContent = Math.round(state.zoom * 100) + " %";
  el.classList.toggle("hidden", Math.abs(state.zoom - 1) < 0.005);
}

/** The version of this app above the logo in the rail, always visible
 *  (#357): which app runs is one look at a screenshot away. */
function showAppVersion(version, build) {
  var el = $("rail-version");
  if (!el || !version) return;
  el.textContent = version;
  // the rail is narrow: one word there, the whole label in the tooltip
  if (build) el.appendChild(h("span.rail-testing", { text: "Testing" }));
  el.title = "TeamCraft Desktop " + withBuild(version, build);
}

export function initZoom() {
  // capture phase: also above the 3D view, which zooms the model with the plain wheel
  window.addEventListener("wheel", function (e) {
    if (!e.ctrlKey) return;
    e.preventDefault();
    e.stopPropagation();
    // one mouse wheel notch ≈ 10 %; the small steps of trackpads zoom smoothly
    var delta = Math.max(-50, Math.min(50, e.deltaY));
    setZoom(state.zoom * Math.exp(-delta * 0.002));
  }, { passive: false, capture: true });
  document.addEventListener("keydown", function (e) {
    if (!(e.ctrlKey || e.metaKey) || e.altKey) return;
    if (e.key === "+" || e.key === "=") setZoom(state.zoom * 1.1);
    else if (e.key === "-" || e.key === "_") setZoom(state.zoom / 1.1);
    else if (e.key === "0") setZoom(1);
    else return;
    e.preventDefault();
  });
  $("status-zoom").addEventListener("click", function () { setZoom(1); });
}

// ======================================================================
// Menu
// ======================================================================

export function handleMenu(id) {
  var shellVisible = !$("shell").classList.contains("hidden");
  switch (id) {
    case "about": case "about-app": openAbout(); return;
    case "report-problem": reportDialog({}); return;
    case "check-updates": checkUpdateNow(); return;
    case "zoom-in": setZoom(state.zoom * 1.1); return;
    case "zoom-out": setZoom(state.zoom / 1.1); return;
    case "zoom-reset": setZoom(1); return;
  }
  if (!shellVisible) return;
  switch (id) {
    case "new-item": newItemDialog(); break;
    case "get-projects": getProjectsDialog(); break;
    case "import-folder": importFolderDialog(); break;
    case "import-bom": importBomDialog(null); break;
    case "import-help": importTutorial(); break;
    case "getting-started": openOnboarding(true); break;
    case "settings": case "settings-app": openSettings(); break;
    case "sign-out": signOut(); break;
    case "refresh": selectView(state.view); reloadActive(); refreshWorklistCount(); break;
    case "search": $("search-input").focus(); $("search-input").select(); break;
    case "go-home": selectView("home"); break;
    case "go-worklist": selectView("worklist"); break;
    case "go-changes": selectView("changes"); break;
    case "go-agent": openAgent(); break;
    case "go-projects": selectView("projects"); break;
    case "open-workspace": openWorkspaceFolder(activeTab() && activeTab().kind === "revision" ? activeTab() : null); break;
    case "open-web": {
      var t = activeTab();
      var path = !t || !t.data ? "/" : t.kind === "change" ? "/changes/" + t.data.change.id :
        t.kind === "request" ? "/requests/" + t.data.change_request.id : t.data.rev ? "/revisions/" + t.data.rev.id : "/";
      call("open_web", { path: path }).catch(function (e) { toast(errorText(e), "error"); });
      break;
    }
  }
}

var freshPress = onePerPress();

/** The menu's shortcuts while the page has the focus (key-rules.js): on
 *  Windows the web view gets the keys, and its F5 would reload the page. */
function initMenuKeys() {
  var mac = /Mac/.test(navigator.platform);
  // capture phase: no field and no 3D view keeps the key from us
  window.addEventListener("keydown", function (e) {
    var action = keyAction(e, { mac: mac, dialogOpen: !!$("dialog-root").lastElementChild });
    if (!action) return;
    e.preventDefault();
    if (action.run && freshPress(action.run, "page", Date.now())) handleMenu(action.run);
  }, true);
}

// ======================================================================
// Start
// ======================================================================

export function boot() {
  // first, so an error while starting up is recorded too
  initCrashWatch();
  initConnect();
  initShell();
  // the task list of the status bar: every Get, check-out, discard … in order
  initTasks();
  initItemMenu();
  initDrop();
  initZoom();
  initMenuKeys();
  TAURI.event.listen("menu", function (e) { if (freshPress(e.payload, "menu", Date.now())) handleMenu(e.payload); });
  // large files are sent in resumable chunks: show how far they are
  TAURI.event.listen("upload-progress", function (e) {
    var p = e.payload || {};
    setStatus(uploadLine(p));
    if (uploadWatcher) uploadWatcher(p);
  });
  // Pack and Go: progress dialog with Cancel
  TAURI.event.listen("package-progress", function (e) { onPackageProgress(e.payload || {}); });
  TAURI.event.listen("agent", function (e) { onAgentEvent(e.payload); });
  // live updates (#603): the server's feed named changes (src/live.rs) –
  // tabs, worklist, bell and lock marks follow within a second or two
  TAURI.event.listen("live", function (e) { onLive(e.payload); });
  TAURI.event.listen("workspace-progress", function (e) { onGetProgress(e.payload); });
  // a parallel instance found dead after the start (src/crash.rs)
  TAURI.event.listen("crash-reports", function () { checkCrashReports(); });
  // the SolidCraft plugin asks to open, check out or check in a revision (src/scbridge.rs)
  TAURI.event.listen("solidcraft-request", function (e) { onSolidcraftRequest(e.payload); });
  // an add-in inside a CAD program (Inventor) asks to show, check out, check
  // in or get a revision (src/cadlink.rs)
  TAURI.event.listen("cad-request", function (e) { onCadRequest(e.payload); });
  // an add-in disconnected: what it asked for and nobody saw yet goes too
  TAURI.event.listen("cad-gone", function (e) { onCadGone(e.payload); });
  // another assembly is active in a CAD program, or none: *Place in Inventor*
  // follows; then what became of a place
  TAURI.event.listen("cad-places", function () { onCadPlaces(); });
  TAURI.event.listen("cad-place-ended", function (e) { onCadPlaceEnded(e.payload); });
  // a running Inventor or SOLIDWORKS took the file but could not open it
  // (#483, #557): it answered before opening, so the failure comes on its own
  TAURI.event.listen("cad-open-failed", function (e) {
    var p = e.payload || {};
    toast((p.program || "The program") + " could not open " + (p.file || "the file") + (p.reason ? ": " + p.reason : "."), "error", "Opening in a running CAD program", [["program", p.program], ["file", p.file]]);
  });
  // an open through the CAD add-in ended after "… is opening" was shown, or
  // without the chosen model state or design view (#656, src/cadlink.rs)
  TAURI.event.listen("cad-open-ended", function (e) {
    var p = e.payload || {};
    if (p.text) toast(p.text, p.failed ? "error" : "info", "Opening in a running CAD program");
  });
  // translated UI (#379): the saved choice, else the system's language
  // – loaded before the first view draws, so the texts of the catalogs (the
  // empty states of #423) never show their IDs; a failure leaves English
  var languageReady = loadLanguage(preferredLanguage()).catch(function () {});
  languageReady.then(function () { return call("session"); }).then(function (s) {
    state.session = s;
    // signed in already: no first-start wizard (onboarding.js)
    state.signedInAtStart = !!s.signed_in;
    showAppVersion(s.version, s.build);
    state.zoom = s.zoom || 1;
    showZoom();
    applySkin(s.skin);
    var open = function () {
      // no server yet: TeamCraft Local (downloads with local server) starts
      // its own; the regular app asks for the address
      if (!s.server_url && s.local_server_available) tryLocalServer();
      else if (!s.server_url) showConnect("server");
      else if (!s.signed_in) { showConnect("signin"); checkServerVersion(); }
      else enterShell();
    };
    // the app's own local test server: start it first (src/localserver.rs)
    if (s.local_server_in_use) {
      startLocalServer().then(function (base) { s.server_url = base; open(); }, function (err) {
        showConnect("server", "The local TeamCraft server could not be started: " + errorText(err));
      });
    } else open();
    // what an earlier session left behind: the user decides whether to share it
    checkCrashReports();
  }, function (err) {
    document.body.appendChild(errorNotice("p.notice.error", "TeamCraft could not start: " + errorText(err), "Starting TeamCraft"));
  });
}

boot();
