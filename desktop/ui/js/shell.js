// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – The main window: rail, navigator, status bar, update notice, notifications, long operations.
// Part of the desktop UI (ES modules, no build step; js/main.js starts it).

import { $, ICONS, api, append, badge, bringDialogsBack, call, clear, confirmDialog, dialog, enc, errorText, h, invoke, rememberError, reportLink, run, setStatus, state, svgIcon, toast, tool, transfer, withBuild } from "./core.js";
import { checkInAllFailure } from "./report-inputs.js";
import { bomBoxLabel, bomBoxTitle, bomCheckins, checkinBomText } from "./checkin-bom.js";
import { installText, misfitQuestion, releasePageArgs, releasePageLabel, serverNote, transferBusy, updateAction } from "./update-rules.js";
import { fmtDate, fmtSize, label } from "/static/shared/js/format.js";
import { t } from "/static/shared/js/i18n.js";
import { checkServerVersion, showConnect, showServerVersion } from "./connect.js";
import { failedStart } from "./connect-rules.js";
import { drawWorklist, homeView, localGetOutdated, navHead, redrawWorklist, refreshHome, selectView } from "./navigator.js";
import { activeTab, closeTab, homeOpen, reloadActive, renderActive, renderTabs, tabShortcut, updateHome } from "./tabs.js";
import { agent, agentProfiles, applyAiPolicy, localAgentsAllowed, openAgent, schedulePaint, updateAgentControls } from "./agent.js";
import { openRevision } from "./revision.js";
import { impactGroups } from "./references.js";
import { checkWorkspaceLayout } from "./workspace.js";
import { openChange } from "./change.js";
import { openRequest } from "./requests.js";
import { openSettings } from "./settings.js";
import { formatKinds } from "./folder-import.js";
import { markLock } from "./browser.js";
import { lockMarks } from "./files-view.js";
import { acceptSeq, dropPending, droppedAnswer, staleLockTabs, takeSeq } from "./lock-rules.js";
import { locksChanged } from "./lock-overview.js";
import { folderGroups, planNewFiles, planNewFolders } from "./new-files.js";
import { checkedInRows, getsAtStart, liveDrops, outdatedGets, planLocalChanges, shownLocalPlan } from "./local-changes.js";
import { tasksBusy, withScope } from "./tasks.js";
import { abortError, isAbort, revsScope } from "./task-rules.js";
import { TICK_MS, initialWatch, looseNoticeText, newlyLoose, scanStateText, watchStep } from "./background-scan.js";
import { maybeStartOnboarding } from "./onboarding.js";
import { newFilesStep, noticeMissingNewFiles } from "./checkin-new.js";
import { askCheckInAll } from "./checkin-all.js";
import { checkedInText } from "./checkin-all-rules.js";
import { initQuickSearch } from "./quick-search.js";
import { archiveCounts } from "./archive-rules.js";
import { startArchivedPrompt } from "./archive.js";
import { POLL_MS, changedTabs, focusDue, frontAction, shouldCheck, stampIds } from "./live-tabs.js";
import { GATHER_MS, LISTS_GAP_MS, freshlyLoaded, gatherLists, gatherTabs, listDelay, listTouched, planLive, staleTabs } from "./live-rules.js";

// ======================================================================
// Shell
// ======================================================================

export function canEdit() { return state.me && (state.me.role === "editor" || state.me.role === "admin"); }

export function canEditProject(projectId) {
  var me = state.me;
  if (!me) return false;
  if (me.role === "admin") return true;
  if (me.role !== "editor") return false;
  return !projectId || me.projects.indexOf(projectId) !== -1;
}

export function projectById(id) {
  return state.projects.filter(function (p) { return p.id === id; })[0];
}

/** Fetches the project groups and my account (role, memberships) again, so
 * a group created or joined in the web UI shows without restarting the app. */
export function reloadProjects() {
  return Promise.all([api("GET", "/me"), api("GET", "/projects")]).then(function (r) {
    state.me = r[0];
    state.projects = r[1] || [];
    $("user-name").textContent = state.me.display_name;
    var role = $("user-role");
    role.className = "badge badge-" + state.me.role;
    role.textContent = label(state.me.role);
  });
}

/** For the dialogs that offer the project groups: fresh lists, the cached
 * ones when the server cannot be reached (the dialog's request then fails). */
export function freshProjects() {
  return reloadProjects().catch(function () {});
}

export var brandingImages = {};
/** Blob URL of a replaced logo (cached per version token). The type is needed: an untyped SVG blob is not shown. */
export function brandingImage(kind, token, type) {
  var key = kind + ":" + token;
  if (!brandingImages[key]) {
    brandingImages[key] = invoke("file_bytes", { kind: "branding-" + kind, id: "" })
      .then(function (bytes) {
        return URL.createObjectURL(new Blob([bytes], { type: type || "application/octet-stream" }));
      }, function (err) {
        delete brandingImages[key]; // retry on the next sign-in, not only after a restart
        throw err;
      });
  }
  return brandingImages[key];
}

/** Title bar texts from GET /branding; an older server sends none: built-in TeamCraft / PLM. About and Settings stay TeamCraft. */
export function brandTexts(b) {
  var name = b && typeof b.display_name === "string" && b.display_name.trim() ? b.display_name.trim() : "TeamCraft";
  var sub = b && typeof b.subtitle === "string" ? b.subtitle : "PLM";
  return { name: name, subtitle: sub };
}

/** Shows the logos the administrators set: wide in the title bar, square in the rail; built-in ones otherwise. */
export function applyBranding() {
  var brand = document.querySelector(".titlebar .brand"), mark = document.querySelector(".rail-mark");
  if (!mark.dataset.builtin) mark.dataset.builtin = mark.getAttribute("src");
  function builtinWide() {
    brand.classList.remove("has-wide");
    var old = brand.querySelector(".brand-wide");
    if (old) old.remove();
  }
  api("GET", "/branding").then(function (b) {
    var texts = brandTexts(b);
    document.getElementById("brand-name").textContent = texts.name;
    document.getElementById("brand-sub").textContent = texts.subtitle;
    document.getElementById("brand-sub").hidden = !texts.subtitle;
    if (b.wide) {
      brandingImage("wide", b.wide, b.wide_type).then(function (url) {
        var img = brand.querySelector(".brand-wide");
        if (!img) { img = h("img.brand-wide", { alt: "Logo" }); brand.appendChild(img); }
        img.src = url;
        brand.classList.add("has-wide");
      }, builtinWide);
    } else { builtinWide(); }
    if (b.square) {
      brandingImage("square", b.square, b.square_type).then(function (url) { mark.src = url; }, function () { mark.src = mark.dataset.builtin; });
    } else { mark.src = mark.dataset.builtin; }
  }).catch(function () { /* an older server has no branding: built-in logos */ builtinWide(); mark.src = mark.dataset.builtin; });
}

export function enterShell() {
  // a sign-in after a sign-out (no page reload): nothing of the user before
  forgetWorklist();
  return reloadProjects().then(function () {
    $("connect").classList.add("hidden");
    $("shell").classList.remove("hidden");
    showConnection(true);
    $("status-ws").textContent = "Workspace: " + state.session.workspace_dir;
    checkServerVersion();
    showServerVersion();
    // usage statistics for the own server (#383): a finished day goes now
    call("usage_flush").catch(function () {});
    applyBranding();
    selectView(state.view);
    renderTabs();
    renderActive();
    // signed in again: the dialogs that were open when the sign-in expired
    bringDialogsBack();
    refreshWorklistCount();
    scanNewFiles(false).catch(function () {});
    // the working folder in the background: changes and loose files at once
    startFolderWatch();
    pollNotifications(true);
    // the Agent view's backend: the server's policy (TEAMCRAFT_LOCAL_AGENTS, the
    // company AI) and the user's pick; then an agent that kept running while
    // the window reloaded
    applyAiPolicy(true).then(function () {
      if (!localAgentsAllowed()) return null;
      return agentProfiles().then(function () { return call("agent_status"); });
    }).then(function (s) {
      if (s && !agent.running) { agent.running = s; agent.busy = s.busy; updateAgentControls(); schedulePaint(true); }
    }, function () {});
    // After the shell has drawn, one thing at a time: the workspace
    // migration question first, then – on the first start after the
    // sign-in – *Getting started* (#422); the keychain warning, the update
    // notice and the Ko-fi tag (#403, once per start unless switched off)
    // wait until it is closed, so nothing talks over the wizard.
    Promise.resolve(checkWorkspaceLayout()).then(function () {
      return maybeStartOnboarding();
    }).catch(function () {}).then(function () {
      checkTokenStorage();
      checkUpdate();
      checkDonateTag();
      getAtStart();
      // archived items still on this computer (#652)
      startArchivedPrompt();
    });
  }).catch(function (err) {
    var step = failedStart(err, state.session.signed_in);
    if (step) showConnect(step, errorText(err));
  });
}

var gotAtStart = false;
/** Once per start: gets the latest version of every outdated copy in the
 *  working folder, as *Get all N outdated files* of the worklist does – only
 *  unchanged copies, one task per revision with *Stop* in the task list.
 *  After the migration question and the wizard; getsAtStart
 *  (local-changes.js) says when. */
function getAtStart() {
  if (!getsAtStart(state.session, { signedInAtStart: state.signedInAtStart, done: gotAtStart })) return;
  gotAtStart = true;
  scanLocalChanges(false).then(function (found) {
    if (found) localGetOutdated(outdatedGets(found.plan));
  }).catch(function () { /* not reachable: the worklist offers the button */ });
}

/** Where the sign-in landed: without an OS keychain the token is in a file
 * (src/settings.rs) – say so once per start; Settings shows it too. */
export function checkTokenStorage() {
  invoke("session").then(function (s) {
    state.session.token_storage = s.token_storage;
    if (s.token_storage === "file" && !state.tokenFileWarned) {
      state.tokenFileWarned = true;
      toast("No keychain available: your sign-in is stored in a file only you can read. Details in Settings.", "error");
    }
  }, function () {});
}

// ======================================================================
// Update notice: a newer release on GitHub (src/update.rs) in the status bar;
// it opens the update window (#377) – nothing is downloaded without a click
// ======================================================================

export function checkUpdate() {
  if (!state.session.update_check) { showUpdate(null); return; }
  invoke("check_update").then(showUpdate, function () {});
}

export function showUpdate(notice) {
  state.update = notice || null;
  $("status-update").classList.toggle("hidden", !notice);
  if (notice) {
    // short in the pill; the installed version is in the tooltip
    var open = $("status-update-open");
    open.textContent = "TeamCraft " + notice.version + " is available";
    open.title = "You have " + notice.current + ". Opens the update window: what is new, and a download of the new version checked against the release checksums";
  }
}

export function initUpdateNotice() {
  $("status-update-open").addEventListener("click", function () {
    if (state.update) openUpdateWindow(state.update.version);
  });
  $("status-update-dismiss").addEventListener("click", function () {
    var notice = state.update;
    showUpdate(null);
    if (notice) call("dismiss_update", { version: notice.version }).catch(function (e) { toast(errorText(e), "error"); });
  });
  // the app may run for days: look again now and then (Rust asks GitHub
  // at most once an hour)
  setInterval(function () { if (state.me) checkUpdate(); }, 30 * 60 * 1000);
  // active minutes (#383): a minute counts when the window is in front
  setInterval(function () {
    if (state.me && document.hasFocus()) call("usage_tick").catch(function () {});
  }, 60 * 1000);
}

// ======================================================================
// Ko-fi tag (#403): "Support us on Ko-fi" in the status bar, once per start
// of the app (src/commands.rs donate_tag_due decides and remembers it in
// memory). A click opens the fixed Ko-fi page in the browser and hides the
// tag; × only hides it. Nothing is loaded from ko-fi.com inside the app.
// ======================================================================

export function checkDonateTag() {
  invoke("donate_tag_due").then(function (due) { if (due) showDonateTag(true); }, function () {});
}

export function showDonateTag(show) {
  if (show) {
    // the texts here, not at start: the catalogs are loaded by then
    var open = $("status-donate-open"), dismiss = $("status-donate-dismiss");
    open.textContent = t("donate.tag");
    open.title = t("donate.tag.title");
    dismiss.title = t("donate.dismiss");
    dismiss.setAttribute("aria-label", t("donate.dismiss"));
  }
  $("status-donate").classList.toggle("hidden", !show);
}

function initDonateTag() {
  $("status-donate-open").addEventListener("click", function () {
    showDonateTag(false);
    call("open_donate_page").catch(function (e) { toast(errorText(e), "error"); });
  });
  $("status-donate-dismiss").addEventListener("click", function () { showDonateTag(false); });
}

/** The update window (#377): the new version, its release notes and what to
 *  do – *Update now* (download, verify against SHA256SUMS.txt, start),
 *  *Skip this version*, *Remind me later* or the release page. Never while
 *  a check-in or download runs. */
export function openUpdateWindow(version) {
  var notes = h("pre.release-notes", { text: "Loading the release notes …" });
  var how = h("p.hint");
  var progress = h("p.small.muted.hidden", { role: "status" });
  var actions = h("div.row");
  var server = h("p.notice.hidden", { role: "note" });
  var body = h("div.stack", null, [
    h("p", { text: "TeamCraft " + version + " is available – you have " + withBuild(state.session.version, state.session.build) + "." }),
    server, notes, how, actions, progress
  ]);
  // which desktop version the connected server needs (#468); read at each
  // click – the answer may come after the buttons are built (null until then)
  var compat = null;
  call("server_compat", { offered: version }).then(function (c) {
    compat = c || null;
    var note = serverNote(c);
    if (!note) return;
    server.textContent = note.text;
    server.className = note.cls;
    pageBtn.textContent = releasePageLabel(compat);
  }, function () { /* no server: nothing to say */ });
  var dlg = dialog("Update TeamCraft", body, [
    { label: "Remind me later", onClick: function (d) {
      showUpdate(null);
      call("update_remind_later").catch(function (e) { toast(errorText(e), "error"); });
      d.close();
    } },
    { label: "Skip this version", onClick: function (d) {
      showUpdate(null);
      call("dismiss_update", { version: version }).catch(function (e) { toast(errorText(e), "error"); });
      d.close();
    } },
    { label: "Release page", onClick: function () {
      // a version that does not fit the server: the list of all releases,
      // where the fitting one is – not the page of the one just warned of
      call("open_release_page", releasePageArgs(compat, version)).catch(function (e) { toast(errorText(e), "error"); });
    } }
  ], { wide: true });
  var pageBtn = dlg.form.querySelector(".dialog-actions button:last-child");
  var BUSY = "A check-in or download is running – update when it has finished.";
  // replaced already in this session, the restart failed: the window
  // opened again offers the restart, never a second download – also when
  // the release cannot be loaded now
  if (swapped) {
    var held = h("span");
    actions.appendChild(held);
    progress.classList.remove("hidden");
    restartFailed(dlg, held, progress, "TeamCraft is updated already – restart it or close it and start it again.");
  }
  call("update_offer", { version: version }).then(function (offer) {
    notes.textContent = offer.notes || "No release notes.";
    how.textContent = installText(offer);
    if (swapped) return;
    if (!offer.asset) return;
    var action = updateAction(offer.install);
    var btn = h("button.primary", { type: "button", on: { click: function () {
      if (busyWithTransfer()) { dlg.fail(BUSY); return; }
      btn.disabled = true;
      // a version that does not fit the server (#468): asked first
      confirmMisfit(compat, version).then(function (go) {
        if (!go) { btn.disabled = false; return; }
        if (busyWithTransfer()) { btn.disabled = false; dlg.fail(BUSY); return; }
        progress.textContent = "Downloading " + offer.asset + " and checking it …";
        progress.classList.remove("hidden");
        return call("update_download", { version: version }).then(function (path) {
          progress.textContent = "Verified: " + path;
          // a portable zip or an AppImage is replaced in place (#466)
          if (action.mode === "swap") return swapAndRestart(dlg, btn, progress, BUSY);
          if (action.mode !== "installer") return call("update_install").then(function () { dlg.close(); });
          return confirmQuit().then(function (ok) {
            btn.disabled = false;
            if (!ok) return;
            if (busyWithTransfer()) { dlg.fail(BUSY); return; }
            return call("update_install");
          });
        });
      }).catch(function (e) {
        btn.disabled = false;
        progress.classList.add("hidden");
        dlg.fail(e);
      });
    } } }, action.label);
    actions.appendChild(btn);
  }, function (e) {
    var failed = "The release notes could not be loaded: " + errorText(e);
    rememberError(failed);
    notes.textContent = failed;
    var link = reportLink("Loading the release notes", errorText(e));
    if (link) notes.append(" ", link);
  });
}

/** The files of this copy were replaced in this session (`update_swap`
 *  succeeded) but the app still runs the old version: the update window
 *  offers *Restart now* / *Close TeamCraft* only (#466). */
var swapped = false;

/**
 * The portable zip or AppImage swap (#466): after a confirmation the new
 * version replaces this copy in its folder (`update_swap`), then *Restart
 * now* starts it. A folder the app may not write into, or any other failure,
 * changes nothing – the dialog says why and offers the verified file.
 */
function swapAndRestart(dlg, btn, progress, busyText) {
  return confirmSwap().then(function (ok) {
    btn.disabled = false;
    if (!ok) return;
    if (busyWithTransfer()) { dlg.fail(busyText); return; }
    btn.disabled = true;
    progress.textContent = "Replacing TeamCraft …";
    return call("update_swap").then(function () {
      swapped = true;
      progress.textContent = "TeamCraft is updated – it restarts now.";
      if (busyWithTransfer()) return restartFailed(dlg, btn, progress, busyText);
      // the files are replaced: a failed start never offers *Update now* again
      return call("update_restart").catch(function (e) { restartFailed(dlg, btn, progress, e); });
    }, function (e) {
      btn.disabled = false;
      progress.textContent = "Not replaced – the verified file is in your Downloads folder.";
      dlg.fail(e);
      btn.replaceWith(h("button", { type: "button", on: { click: function () {
        call("update_install").catch(function (err) { toast(errorText(err), "error"); });
      } } }, "Show the file"));
    });
  });
}

/** After the swap the new version could not be started (or a transfer
 *  began meanwhile): the files are replaced, so the window offers to try
 *  the restart again or to close TeamCraft – never a second download. */
function restartFailed(dlg, btn, progress, err) {
  progress.textContent = "TeamCraft is updated, but the new version was not started – restart it, or close TeamCraft and start it again.";
  dlg.fail(err);
  btn.replaceWith(h("span.row", null, [
    h("button.primary", { type: "button", on: { click: function () {
      if (busyWithTransfer()) { dlg.fail("A check-in or download is running – restart when it has finished."); return; }
      call("update_restart").catch(function (e) { dlg.fail(e); });
    } } }, "Restart now"),
    h("button", { type: "button", on: { click: function () {
      if (busyWithTransfer()) { dlg.fail("A check-in or download is running – close TeamCraft when it has finished."); return; }
      call("quit_app").catch(function (e) { dlg.fail(e); });
    } } }, "Close TeamCraft")
  ]));
}

/** Asks before installing a version that does not fit the server (#468);
 *  resolves true at once when there is nothing to ask. */
function confirmMisfit(compat, version) {
  var question = misfitQuestion(compat, version);
  if (!question) return Promise.resolve(true);
  return confirmDialog("Update anyway?", question, "Update anyway");
}

/** A yes/no question whose promise settles however the dialog closes – a
 *  click beside it or Escape is a *Not now* (#466). */
function askOnce(title, text, okLabel) {
  return new Promise(function (resolve) {
    dialog(title, h("p", { text: text }), [
      { label: "Not now", onClick: function (d) { resolve(false); d.close(); } },
      { label: okLabel, primary: true, submit: true, onClick: function (d) { resolve(true); d.close(); } }
    ], { onClose: function () { resolve(false); } });
  });
}

function confirmSwap() {
  return askOnce("Replace TeamCraft and restart?", "The new version replaces your copy of TeamCraft in its folder, and the app restarts. Your working folder, sign-in and settings stay. Check in or park unfinished work first if you want it on the server.", "Replace and restart");
}

/** Unfinished work before the installer replaces the app. */
function confirmQuit() {
  return askOnce("Close TeamCraft and install?", "The installer replaces TeamCraft – the app closes now. Your working folder, sign-in and settings stay. Check in or park unfinished work first if you want it on the server.", "Close and install");
}

/** A check-in, park, upload or download is running: counted ones (core.js
 *  beginTransfer), the task list of the status bar (tasks.js) and Pack and Go. */
function busyWithTransfer() {
  return transferBusy({ transfers: state.transfers, tasks: tasksBusy(), packing: !!packing });
}

/** *Help → Check for updates*: asks now, also when the regular check is off,
 *  and says the result. */
export function checkUpdateNow() {
  setStatus("Looking for a new version …");
  call("check_update_now").then(function (r) {
    setStatus("");
    if (r.newer) { showUpdate({ version: r.latest, current: r.current }); openUpdateWindow(r.latest); return; }
    toast(r.latest ? "TeamCraft " + r.current + " is up to date." : "No release is published yet.");
  }, function (e) { setStatus(""); toast(errorText(e), "error"); });
}

export function initShell() {
  initUpdateNotice();
  initDonateTag();
  if (/Mac/.test(navigator.platform)) $("search-kbd").textContent = "⌘F"; // the View → Search shortcut
  document.querySelectorAll(".rail button[data-view]").forEach(function (btn) {
    btn.addEventListener("click", function () {
      var view = btn.getAttribute("data-view");
      if (view === "agent") openAgent();
      else selectView(view);
    });
  });
  $("search-form").addEventListener("submit", function (e) {
    e.preventDefault();
    state.query = $("search-input").value.trim();
    // usage statistics (#383): one per submitted search, never the terms
    if (state.query) call("usage_count", { action: "search" }).catch(function () {});
    selectView("search");
  });
  initQuickSearch();
  $("open-settings").addEventListener("click", openSettings);
  $("open-notifications").addEventListener("click", function () { selectView("notifications"); });
  // New notifications: bell count and a toast, every minute while signed in;
  // and the server's AI policy, so a changed TEAMCRAFT_LOCAL_AGENTS or
  // company AI reaches the Agent view (and ends a local agent) without a restart.
  setInterval(function () {
    if (!state.me || !state.session.signed_in) return;
    pollNotifications(false);
    applyAiPolicy().catch(function () {});
  }, 60000);
  initSplitter();
  // open revision tabs follow the server: what others check in, check out
  // or release on another computer shows without a reload by hand
  setInterval(function () { checkLiveTabs(false); }, POLL_MS);
  // back from the CAD program: is the next step of my check-out still right?
  // and which files did it create (worklist, #359; at most every 15 s)
  window.addEventListener("focus", function () {
    checkLiveTabs(true);
    var t = activeTab();
    if (t && t.data && t.recheckLocal) t.recheckLocal();
    if (state.me && state.session.signed_in) {
      Promise.all([scanNewFiles(false).catch(function () {}), scanLocalChanges(false).catch(function () {})]).then(function () {
        if (state.view === "worklist" && state.worklist) drawWorklist(state.worklist);
      });
    }
  });
  document.addEventListener("keydown", function (e) {
    var mod = e.ctrlKey || e.metaKey;
    if (tabShortcut(e)) return;
    if (mod && e.key.toLowerCase() === "w" && state.active) {
      e.preventDefault();
      closeTab(state.active);
    }
  });
}

export function initSplitter() {
  var splitter = $("splitter");
  var startX = 0, startW = 0;
  function move(e) {
    var w = Math.max(220, Math.min(640, startW + e.clientX - startX));
    document.documentElement.style.setProperty("--nav-width", w + "px");
  }
  function up() {
    splitter.classList.remove("dragging");
    document.removeEventListener("pointermove", move);
    document.removeEventListener("pointerup", up);
  }
  splitter.addEventListener("pointerdown", function (e) {
    startX = e.clientX;
    startW = $("navigator").getBoundingClientRect().width;
    splitter.classList.add("dragging");
    document.addEventListener("pointermove", move);
    document.addEventListener("pointerup", up);
  });
}

// ---------------------------------------------------------------- connection

/**
 * The server indicator of the status bar (#513 T21): a word for the state
 * before the address – *Connected*, *Unencrypted* (plain http:// to another
 * computer) or *Offline* (the last poll did not reach the server). Plain
 * http:// to this computer (a local server) counts as connected.
 */
export function connectionState(url, online) {
  if (!online) return { word: "Offline", cls: "offline", title: "The server did not answer the last request – TeamCraft keeps trying." };
  var plain = /^http:\/\//i.test(url || "");
  var local = /^http:\/\/(localhost|127\.\d+\.\d+\.\d+|\[::1\])(:\d+)?(\/|$)/i.test(url || "");
  if (plain && !local) return { word: "Unencrypted", cls: "plain", title: "Plain http:// – your token and all data cross the network unencrypted. Ask for an https:// address." };
  return { word: "Connected", cls: "ok", title: local ? "Connected to the server on this computer" : "Connected over https://" };
}

export function showConnection(online) {
  var el = $("status-server");
  if (!el || !state.session) return;
  var s = connectionState(state.session.server_url, online);
  el.className = "status-server conn-" + s.cls;
  el.title = s.title;
  clear(el);
  append(el, [h("strong", { text: s.word }), " " + state.session.server_url]);
}

// ---------------------------------------------------------------- notifications

/** Updates the bell; on later polls new unread notifications show as a toast. */
export function pollNotifications(first) {
  return api("GET", "/notifications?unread=true&limit=20").then(function (r) {
    showConnection(true);
    var el = $("bell-count");
    el.textContent = r.unread > 99 ? "99+" : String(r.unread);
    el.classList.toggle("hidden", !r.unread);
    var bell = $("open-notifications");
    bell.classList.toggle("has-unread", r.unread > 0);
    // aria-label replaces the content, so it carries the count itself
    var bellText = r.unread ? "Notifications, " + r.unread + " unread" : "Notifications";
    bell.setAttribute("aria-label", bellText);
    bell.setAttribute("title", bellText);
    var seen = state.seenNotifications || {};
    var fresh = r.notifications.filter(function (n) { return !seen[n.id]; });
    r.notifications.forEach(function (n) { seen[n.id] = true; });
    state.seenNotifications = seen;
    if (!first && fresh.length) {
      toast(fresh.length === 1 ? fresh[0].title : fresh.length + " new notifications – " + fresh[0].title, "info");
      if (state.view === "notifications") selectView("notifications");
    }
    return r;
  }).catch(function (e) {
    // no HTTP status: the server was not reached (desktop/src/api.rs)
    if (e && typeof e === "object" && e.status === 0) showConnection(false);
    return null;
  });
}

/** Opens what a notification is about (and marks it as read). */
export function openNotification(n) {
  var read = n.read_at ? Promise.resolve() : api("POST", "/notifications/read", { ids: [n.id] });
  read.then(function () { pollNotifications(true); }, function () {});
  if (n.subject_type === "change" && n.subject_ref) {
    openChange(n.subject_ref);
  } else if (n.subject_type === "change_request" && n.subject_ref) {
    openRequest(n.subject_ref);
  } else if (n.subject_type === "revision" && n.subject_ref.indexOf("/") > 0) {
    var parts = n.subject_ref.split("/");
    openRevision(parts[0], parts[1], n.kind === "impact" ? "references" : undefined);
  } else if (n.link) {
    call("open_web", { path: n.link }).catch(function (e) { toast(errorText(e), "error"); });
  }
  if (state.view === "notifications") setTimeout(function () { selectView("notifications"); }, 300);
}

export function renderNotifications(isNewest) {
  return api("GET", "/notifications?limit=100").then(function (r) {
    if (!isNewest()) return; // another view meanwhile
    var nav = $("navigator");
    clear(nav);
    nav.appendChild(navHead("Notifications", [
      h("button.small", { type: "button", disabled: !r.unread, title: "Mark all as read", on: {
        click: function () { api("POST", "/notifications/read").then(function () { pollNotifications(true); selectView("notifications"); }, function (e) { toast(errorText(e), "error"); }); }
      } }, "All read"),
      h("button.small", { type: "button", title: "Notification settings in the web UI", on: {
        click: function () { call("open_web", { path: "/account#notifications" }).catch(function (e) { toast(errorText(e), "error"); }); }
      } }, svgIcon(ICONS.web))
    ]));
    if (!r.notifications.length) {
      nav.appendChild(h("p.empty", { text: "No notifications yet: review requests, decisions, releases, checks needed on your items and news about what you watch appear here." }));
      return;
    }
    nav.appendChild(h("ul.notifications", null, r.notifications.map(function (n) {
      return h("li" + (n.read_at ? "" : ".unread"), null, h("button", {
        type: "button", title: n.body || n.title, on: { click: function () { openNotification(n); } }
      }, [
        h("span.n-title", { text: n.title }),
        n.body ? h("span.n-body", { text: n.body }) : null,
        h("span.n-meta", { text: n.actor_name + " · " + fmtDate(n.created_at) })
      ]));
    })));
  });
}

/** "Pack and Go": ZIP of a revision and its structure, saved where the user
 * chooses. After the save dialog a progress dialog follows the download; its
 * Cancel stops it (also while the server is still packing) – the partial ZIP
 * is removed, nothing is written. */
export function savePackage(rev, rule) {
  if (packing) { toast("Pack and Go of " + packing.label + " is still running.", "info"); return; }
  packing = { label: rev.item_number + "/" + rev.code, dialog: null };
  function done() { if (packing && packing.dialog) packing.dialog.close(); packing = null; }
  call("save_package", { item: rev.item_number, code: rev.code, rule: rule }).then(function (path) {
    done();
    if (path) toast("Saved " + path);
  }, function (err) {
    done();
    toast(errorText(err), isCancelled(err) ? "info" : "error");
  });
}

// ------------------------------------------------ stopping long operations

/** An operation the user cancelled (status 499 from the Rust side) – a note, not an error. */
export function isCancelled(err) { return !!err && err.status === 499; }

/** The running Pack and Go: its label and progress dialog (opened by the
 * first `package-progress` event, i.e. after the save dialog). */
export var packing = null;

/** A progress dialog with a bar and Cancel, which asks the Rust side to stop
 * (`cancelCommand`); Escape and the backdrop do not close it. The caller
 * closes it when the operation has ended. */
export function progressDialog(title, cancelCommand) {
  var bar = h("progress", { max: "1", value: "0" });
  var text = h("p.small", { role: "status", text: "Starting …" });
  var stopping = false;
  var d = dialog(title, h("div.stack", null, [text, bar]), [
    { label: "Cancel", onClick: function () {
      if (stopping) return;
      stopping = true;
      text.textContent = "Stopping …";
      call(cancelCommand).catch(function () {});
    } }
  ], { modal: true });
  return {
    close: d.close,
    update: function (done, total, line) {
      if (stopping) return;
      if (total) { bar.max = total; bar.value = Math.min(done, total); } else { bar.removeAttribute("value"); }
      text.textContent = line;
    }
  };
}

export function onPackageProgress(p) {
  if (!packing) return;
  if (!packing.dialog) packing.dialog = progressDialog("Pack and Go " + packing.label, "cancel_package");
  var received = p.received || 0;
  packing.dialog.update(received, p.total || 0, received
    ? "Received " + fmtSize(received) + (p.total ? " of " + fmtSize(p.total) : "") + " …"
    : "The server is packing the files of the structure …");
}

/** The progress line of a check-in: bytes sent, then waiting for the server. */
export function uploadLine(p) {
  if (p.total && p.sent >= p.total) return "Sent " + p.file + " – the server is storing it (too late to cancel) …";
  var pct = p.total ? Math.floor(100 * p.sent / p.total) : 0;
  return "Uploading " + p.file + " – " + fmtSize(p.sent) + " of " + fmtSize(p.total) + " (" + pct + " %) …";
}

/** Watch / Unwatch button for the toolbar of a revision or change tab. */
export function watchTool(tab, kind, number, watching) {
  return tool(watching ? "Unwatch" : "Watch", "eye", function () {
    run(watching ? "Unwatching" : "Watching", function () {
      return api(watching ? "DELETE" : "POST", "/" + kind + "/" + enc(number) + "/watch");
    }).then(function (r) {
      toast(r.watching ? "You watch " + number + " now – changes show up under the bell" : "You no longer watch " + number);
      tab.data = null;
      renderActive();
    }, function () {});
  }, { title: watching ? "Stop the notifications about " + number : "Get notified about " + number });
}

/** My check-outs (worklist rows) in the shape of the workspace commands. */
function checkoutRefs(checkouts) {
  return checkouts.map(function (r) { return { id: r.id, project: r.project_code || null, item: r.item_number, code: r.code }; });
}

/** Which of my check-outs have local changes in the working folder (issue
 * #173, step 10): `{changed: [{id, project, item, code, upload, conflicts}],
 * clean: [...], unreadable: [[revision, error]]}` – sorted by the pure rule
 * in `src/layout.rs` (`local_changes`). */
export function checkoutsWithChanges(checkouts) {
  return call("workspace_local_changes", { revisions: checkoutRefs(checkouts) });
}

/** How many check-outs hold (or might hold) work that is only on this computer. */
export function atRisk(report) {
  return report.changed.length + report.unreadable.length;
}

function revLink(r) {
  return h("a", { href: "#", on: { click: function (e) { e.preventDefault(); openRevision(r.item, r.code, "workspace"); } } }, r.item + "/" + r.code);
}

/** The check-outs with local changes, each with a link to its Workspace tab. */
export function localChangesList(report) {
  return h("ul.small", null, report.changed.map(function (c) {
    return h("li", null, [revLink(c), " – " + c.upload.join(", ") +
      (c.conflicts.length ? (c.upload.length ? "; " : "") + "conflict (merge first): " + c.conflicts.join(", ") : "")]);
  }).concat(report.unreadable.map(function (u) {
    return h("li", null, [revLink(u[0]), " – could not be compared: " + u[1]]);
  })));
}

/** Checks in (`park` false) or parks (`park` true: new versions, the lock
 * stays) the modified and new files of every check-out with local changes,
 * one after the other. A check-out with a conflict is left alone (the server
 * would refuse it). Resolves with `{done, kept, failed}` (lines of text).
 * `opts.hold`: the caller holds these revisions (tasks.js) – its line in the
 * task list shows which one goes up. */
export function sendLocalChanges(report, park, comment, opts) {
  // boms: the BOM step of each check-in with *Update the BOM* (#407), for the
  // notice about new files it did not find (#561)
  var out = { done: [], kept: [], failed: [], boms: [] };
  // the revisions whose files went up: they leave *Local changes* at once (#578)
  var sentRefs = [];
  // *Update the BOM from the CAD file* (#407): on unless the user unticked it,
  // never when parking; only for check-ins with an assembly file (bomCheckins)
  var withBom = !park && !(opts && opts.bom === false);
  // the task list's line of the flow that holds these revisions (tasks.js holdScope)
  var hold = opts && opts.hold;
  report.unreadable.forEach(function (u) { out.kept.push(u[0].item + "/" + u[0].code + ": could not be compared – " + u[1]); });
  // a counted transfer: the update window does not replace the app meanwhile (#466)
  return transfer(function () {
    return (withBom ? formatKinds().catch(function () { return {}; }) : Promise.resolve({})).then(function (kinds) {
      var bomFor = withBom ? bomCheckins(report.changed, kinds) : [];
      return report.changed.reduce(function (chain, c, i) {
        return chain.then(function () {
          var name = c.item + "/" + c.code;
          if (c.conflicts.length) { out.kept.push(name + ": conflict in " + c.conflicts.join(", ") + " – merge in its Workspace tab"); return; }
          setStatus((park ? "Parking " : "Checking in ") + name + " …");
          if (hold) hold.progress({ fraction: i / report.changed.length, detail: (park ? "Parking " : "Checking in ") + name + " …" });
          // *Check in all* gives each check-out its own comment (checkin-all.js)
          var own = opts && opts.comments && opts.comments[c.id];
          var args = { project: c.project, item: c.item, code: c.code, files: c.upload, comment: own || comment };
          if (!park) args.bomFromReferences = bomFor.indexOf(c) >= 0;
          return call(park ? "workspace_park" : "workspace_checkin", args)
            .then(function (r) {
              var bomLine = args.bomFromReferences ? checkinBomText(r && r.bom) : "";
              if (args.bomFromReferences && r && r.bom) {
                out.boms.push({ ref: name, bom: r.bom, rev: { project_code: c.project, item_number: c.item, code: c.code } });
              }
              out.done.push(name + " (" + c.upload.join(", ") + ")" + (bomLine ? " – " + bomLine : ""));
              sentRefs.push({ project: c.project, item: c.item, code: c.code });
            }, function (err) { out.failed.push(name + ": " + errorText(err)); });
        });
      }, Promise.resolve());
    });
  }).then(function () { setStatus(""); forgetSent(sentRefs); return out; }, function (err) { setStatus(""); forgetSent(sentRefs); throw err; });
}

/** The files of the revisions just checked in or parked leave *Local
 *  changes* before the next scan of the working folder is done – that scan
 *  takes a while in a large folder, and until then the list looked as if the
 *  check-in had not worked (#578). The scan that follows confirms it. */
function forgetSent(refs) {
  if (refs.length) dropLocalRows(checkedInRows(refs));
}

/** Rows taken out of *Local changes* before a scan confirms it (check-in,
 *  Discard changes): `{drop, pending, at}` (local-changes.js liveDrops).
 *  `localSeq` orders the start of the scans and the settling of the drops –
 *  a counter, so two in the same millisecond keep their order. */
var localDrops = [], localSeq = 0;

/** Hides the rows `drop(rev, row)` names from *Local changes* now, while the
 *  work that takes care of them still waits or runs – and from every scan on
 *  its way meanwhile. Returns `{ settle(done), release() }`, either once:
 *  `settle` – the work ended, the rows `done` names stay out (default
 *  `drop`), the others come back; `release` – it did not happen, all come
 *  back. After a sign-out both do nothing. */
export function holdLocalRows(drop) {
  var d = { drop: drop, pending: true, at: 0 };
  localDrops.push(d);
  applyLocalDrops();
  return {
    settle: function (done) {
      if (!d.pending || localDrops.indexOf(d) < 0) return;
      d.pending = false;
      d.drop = done || drop;
      d.at = ++localSeq;
      applyLocalDrops();
    },
    release: function () {
      var i = localDrops.indexOf(d);
      if (!d.pending || i < 0) return;
      localDrops.splice(i, 1);
      applyLocalDrops();
    }
  };
}

/** Takes the rows `drop(rev, row)` names out of *Local changes* now (their
 *  work is done) – and out of every scan that is still on its way. */
export function dropLocalRows(drop) {
  localDrops.push({ drop: drop, pending: false, at: ++localSeq });
  applyLocalDrops();
}

/** The shown plan again from the last scan and the drops; the rail's count
 *  and the worklist (next frame) follow. */
function applyLocalDrops() {
  var lc = state.localChanges;
  if (!lc) return;
  lc.plan = shownLocalPlan(lc.base, localDrops, lc.started);
  showWorklistCount();
  redrawWorklist();
}

/** The *Update the BOM from the CAD file* box of *Check in all* and *Check in
 *  selected*: ticked by default every time (#407), or null when no check-in
 *  has an assembly file. `box.input.checked` is the choice. */
export function bomChoiceBox(changed, kinds) {
  var list = bomCheckins(changed, kinds);
  if (!list.length) return null;
  var input = h("input", { type: "checkbox", checked: true });
  return { input: input, node: h("label.check", { title: bomBoxTitle(list, kinds) }, [input, bomBoxLabel(list, kinds)]) };
}

function lines(title, list, cls) {
  return list.length ? h("div" + (cls || ""), null, [h("strong", { text: title }), h("ul.small", null, list.map(function (t) { return h("li", { text: t }); }))]) : null;
}

/** The revisions *Check in all* could not check in, with *Report…* (#471). */
function problems(list) {
  var box = lines("Problems:", list, ".notice.error");
  var failure = box ? checkInAllFailure(list) : null;
  if (!failure) return box;
  // kept for the report's recent messages like a toast
  rememberError(failure.action + ": " + failure.error);
  var link = reportLink(failure.action, failure.error, failure.inputs);
  if (link) box.appendChild(link);
  return box;
}

/** The tooltip of every *Check in all* button (Worklist navigator head, Home
 * card *Checked out by me*) – one text that says what checkInAll() does (#520). */
export const CHECK_IN_ALL_TITLE = "Check in all your check-outs: the ones without local changes are checked in (their locks released); " +
  "the ones with modified or new files are listed first, to check them in with their files. Check-outs with a conflict stay checked out.";

/** "Check in all my check-outs": every revision without local changes in
 * the workspace is checked in on the server (lock released, one by one).
 * Revisions with modified or new files are listed first, with the offer to
 * check them in with their files (issue #173, step 10); revisions with a
 * conflict always stay checked out – merge them one at a time. */
export function checkInAll(guard) {
  var checkouts = (state.worklist && state.worklist.checkouts) || [];
  // the check-outs are held from the click to the last release (tasks.js):
  // a Get or discard of one of them waits, the others go on
  return withScope({ title: "Check in all", key: "checkin-all", lane: "upload",
    scope: revsScope(checkouts.map(function (r) { return { item: r.item_number, code: r.code }; })),
    describe: function (line) { return line || ""; } }, function (hold) {
    // the check-outs as they are now: one released while this waited (Cancel
    // check-out before it in the list) is not checked in; one taken meanwhile
    // is outside the held scope and waits for the next Check in all
    var now = (state.worklist && state.worklist.checkouts) || [];
    var still = checkouts.filter(function (r) {
      return now.some(function (c) { return c.item_number === r.item_number && c.code === r.code; });
    });
    if (!still.length) return Promise.resolve("No check-outs left to check in");
    return checkInAllFlow(still, hold, guard);
  }).catch(function (err) {
    // shown already: by run() and in the task list
    if (!isAbort(err)) console.error(err);
  });
}

/** The steps of checkInAll while its check-outs are held: resolves with the
 *  result line once the last one ended, rejects with an AbortError when
 *  the user cancelled. */
function checkInAllFlow(checkouts, hold, guard) {
  var compare = function () {
    hold.progress({ fraction: null, detail: "Comparing " + checkouts.length + " check-outs with the working folder …" });
    return run("Comparing " + checkouts.length + " check-outs with the workspace", function () {
      return checkoutsWithChanges(checkouts);
    });
  };
  return compare().then(function (report) {
    // #561: the new files under *New on this computer* first – ticked when a
    // file being checked in uses them, so its BOM finds them
    return newFilesStep(checkinFiles(report), guard).then(function (step) {
      if (!step) throw abortError("Cancelled");
      // the new items took their files: compare again, so no check-in sends them
      return (step.created.length ? compare() : Promise.resolve(report)).then(function (now) {
        return formatKinds().catch(function () { return {}; }).then(function (kinds) { return confirmCheckInAll(checkouts, now, kinds, step, hold, guard); });
      });
    });
  });
}

/** The files a *Check in all* / *Check in selected* report checks in, as the
 *  new-files step reads them (`{rel, name}`, #561). */
export function checkinFiles(report) {
  var out = [];
  ((report && report.changed) || []).forEach(function (c) {
    if (c.conflicts && c.conflicts.length) return; // not checked in at all
    (c.paths || []).forEach(function (rel) { out.push({ rel: rel, name: rel.split("/").pop() }); });
  });
  return out;
}

/** The one dialog of *Check in all* (checkin-all.js): every check-out in a
 *  line – a *Describe change* field with a grey suggestion for the ones with
 *  changed files, below them the ones without changes – with *Update the BOM
 *  from the CAD file* (ticked by default, #407) when one of them checks in an
 *  assembly file. *Check In* checks the changed ones in with their files and
 *  comments, then releases the others. `step` is the result of the new-files
 *  step (#561), named in the result. Resolves with the result line once the
 *  work ended; closed without *Check In*: an AbortError. */
function confirmCheckInAll(checkouts, report, kinds, step, hold, guard) {
  hold.progress({ fraction: null, detail: "Waiting for your answer …", idle: true });
  var bom = report.changed.length ? bomChoiceBox(report.changed, kinds) : null;
  return askCheckInAll(checkouts, report, bom, guard).then(function (answer) {
    if (!answer) throw abortError("Cancelled"); // nothing checked in
    if (!report.changed.length) return releaseClean(checkouts.length, report, null, step, hold);
    // the hold counts as a transfer from the first upload to the last release (#466)
    return sendLocalChanges(report, false, "Checked in with Check in all",
      { bom: bom ? bom.input.checked : true, comments: answer.comments, hold: hold }).then(function (sent) {
      return releaseClean(checkouts.length, report, sent, step, hold);
    });
  });
}

/** Releases the check-outs without local changes and reports everything;
 *  resolves with the result line of the task list. */
function releaseClean(total, report, sent, step, hold) {
  hold.progress({ fraction: null, detail: "Releasing " + report.clean.length + " check-outs without local changes …" });
  // a counted transfer until the last revision's files are read-only again (#466)
  return transfer(function () {
    return run("Checking in " + report.clean.length + " check-outs without local changes", function () {
      return releaseOnServer(report);
    });
  }).then(function (result) {
    showReleased(total, report, sent, result, step);
    return result.checked_in + (sent ? sent.done.length : 0) + " of " + total + " checked in";
  });
}

/** POST /worklist/checkin-all for the clean check-outs, then their files
 *  read-only in the working folder again. */
function releaseOnServer(report) {
  return Promise.resolve().then(function () {
    if (!report.clean.length) return { revisions: [], checked_in: 0 };
    return api("POST", "/worklist/checkin-all", { revisions: report.clean.map(function (r) { return r.id; }) }).then(function (result) {
      // the released files become read-only in the working folder again
      return report.clean.reduce(function (chain, r) {
        return chain.then(function () {
          return call("workspace_status", { project: r.project, item: r.item, code: r.code }).catch(function () {});
        });
      }, Promise.resolve()).then(function () { return result; });
    });
  });
}

/** The result dialog of *Check in all*; `step` the new-files step before it
 *  (#561): the items created, the new files left on this computer. Once it
 *  is closed, new files a checked-in assembly uses but the BOM step did not
 *  find are offered (noticeMissingNewFiles). */
function showReleased(total, report, sent, result, step) {
  var failed = (result.revisions || []).filter(function (o) { return !o.ok; })
    .map(function (o) { return o.item_number + "/" + o.code + ": " + o.error; });
  var released = result.checked_in + (sent ? sent.done.length : 0);
  // everything went through: a toast, not a second dialog after the first
  var kept = sent ? sent.kept.length + sent.failed.length : report.changed.length + report.unreadable.length;
  if (!failed.length && !kept && released === total) {
    toast(checkedInText(released, step && step.text ? step.text : ""));
    rescanLocalChanges();
    rescanNewFiles();
    refreshWorklistCount().then(function () { renderActive(); }, function () {});
    if (sent) noticeMissingNewFiles(sent.boms);
    return;
  }
  var body = h("div.stack", null, [
    h("p", { text: released + " of " + total + " check-outs checked in – their locks are released." }),
    step && step.text ? h("p", { text: step.text }) : null,
    sent ? lines("Checked in with their local changes:", sent.done) : null,
    sent ? lines("Kept checked out:", sent.kept) : null,
    sent ? null : report.changed.length || report.unreadable.length ? h("div.stack", null, [
      h("p", { text: atRisk(report) + " kept checked out because of local changes – check them in (or park them) one by one with their files:" }),
      localChangesList(report)
    ]) : null,
    problems(failed.concat(sent ? sent.failed : []))
  ]);
  dialog("Check in all my check-outs", body, [{ label: "Close", primary: true, submit: true, onClick: function (d) { d.close(); } }],
    { onClose: function () { if (sent) noticeMissingNewFiles(sent.boms); } });
  rescanLocalChanges();
  rescanNewFiles();
  refreshWorklistCount().then(function () { renderActive(); }, function () {});
}

/** The requests of GET /worklist, numbered (lock-rules.js takeSeq): several
 *  actions ask for it close together, and the answers may come back in any
 *  order – an older one must not replace a newer one. */
var worklistOrder = {};

/** Open revision tabs follow the server (live-tabs.js): one stamp request
 *  for all of them. A changed tab behind the one in front drops its data and
 *  loads when it is shown; the one in front loads again at once – or shows a
 *  notice with *Reload* while that would disturb a dialog, typing, the 3D
 *  viewer or the graph. `onFocus`: started by the window getting the focus
 *  (at most every FOCUS_GAP_MS). `soon`: started by the live feed (#603) –
 *  while a check is on its way, one more follows it, so a change that came
 *  after its answer was made is not missed. */
var liveTabs = { busy: false, lastAt: 0, unsupported: false, again: false };
function checkLiveTabs(onFocus, soon) {
  var now = Date.now();
  if (liveTabs.unsupported || (onFocus && !focusDue(liveTabs.lastAt, now))) return;
  if (soon && liveTabs.busy) { liveTabs.again = true; return; }
  var ids = stampIds(state.tabs);
  if (!shouldCheck({ signedIn: !!state.me && state.session.signed_in, visible: document.visibilityState !== "hidden", busy: liveTabs.busy, ids: ids })) return;
  liveTabs.busy = true;
  liveTabs.lastAt = now;
  var session = scanSession;
  api("POST", "/revisions/stamps", { ids: ids }).then(function (r) {
    if (session !== scanSession || !state.me) return;
    var front = activeTab();
    changedTabs(state.tabs, ids, r && r.stamps).forEach(function (t) { tabChanged(t, front); });
  }, function (err) {
    // an older server without the route: stop asking
    if (err && (err.status === 404 || err.status === 405)) liveTabs.unsupported = true;
  }).then(function () {
    liveTabs.busy = false;
    if (liveTabs.again) {
      liveTabs.again = false;
      checkLiveTabs(false, true);
    }
  });
}

/** A tab whose data changed on the server: a tab behind the one in front
 *  drops its data (it loads when shown); the one in front loads again at
 *  once, or shows a notice with *Reload* while that would disturb a dialog,
 *  typing, the 3D viewer or the graph (live-tabs.js frontAction). A tab
 *  loaded moments ago reloads without the toast: the change is most likely
 *  the user's own action in it (live-rules.js freshlyLoaded). */
function tabChanged(t, front) {
  if (t !== front) { t.data = null; return; }
  var body = $("tab-body");
  var focused = document.activeElement;
  var typing = !!(focused && body.contains(focused) &&
    (/^(INPUT|TEXTAREA|SELECT)$/.test(focused.tagName) || focused.isContentEditable));
  var dialogOpen = $("dialog-root").children.length > 0;
  if (frontAction(t, { dialogOpen: dialogOpen, typing: typing }) === "reload") {
    if (!freshlyLoaded(t, Date.now())) toast(t.title + " – updated from the server");
    reloadActive();
  } else if (!body.querySelector(".live-notice")) {
    body.insertBefore(h("p.notice.live-notice", { role: "status" }, [
      h("span", { text: "Changed on the server since this tab was loaded. " }),
      h("button.small", { type: "button", on: { click: reloadActive } }, "Reload")
    ]), body.firstChild);
  }
}

/** Live updates (#603): the app's Rust side holds the server's event stream
 *  and sends `live` = {reset, subjects} when the feed names changes
 *  (desktop/src/live.rs). What follows is planned by live-rules.js: lock
 *  marks at once; the open tabs, the list on the left, the worklist and the
 *  bell after GATHER_MS, so that a burst (Check in all) is one round; the
 *  user's own check-outs released elsewhere make their files in the working
 *  folder read-only again (the Workspace status, as after a check-in in this
 *  app). */
var liveSoon = {};
var liveStale = { changes: [], requests: [], reset: false };
/** The changes waiting for the next load of the list on the left (`any`,
 *  `rows`: live-rules.js listTouched), and the load on its way. */
var liveLists = { any: false, rows: [], lastAt: 0, busy: false };
function gather(key, fn, wait) {
  if (liveSoon[key]) return;
  liveSoon[key] = setTimeout(function () { liveSoon[key] = null; fn(); }, wait || GATHER_MS);
}
/** The list on the left follows the changes gathered: one load at a time;
 *  what changes meanwhile waits for the next one. */
function followLists() {
  var mine = liveLists;
  if (mine.busy || !(mine.any || mine.rows.length)) return;
  gather("lists", function () {
    if (mine !== liveLists || mine.busy || !state.me) return;
    var due = { any: mine.any, rows: mine.rows };
    mine.any = false;
    mine.rows = [];
    // another view: Home loads its list when it is opened
    if (!listTouched(due, homeView())) return;
    mine.busy = true;
    mine.lastAt = Date.now();
    refreshHome().then(function () {
      mine.busy = false;
      if (mine === liveLists) followLists();
    });
  }, listDelay(mine.lastAt, Date.now()));
}
/** A sign-out (forgetWorklist): the live rounds still waiting are dropped,
 *  so the next user's first changes start a round of their own. */
function forgetLive() {
  Object.keys(liveSoon).forEach(function (k) {
    if (liveSoon[k]) clearTimeout(liveSoon[k]);
    liveSoon[k] = null;
  });
  liveStale = { changes: [], requests: [], reset: false };
  liveLists = { any: false, rows: [], lastAt: 0, busy: false };
}
export function onLive(event) {
  if (!state.me) return;
  var plan = planLive(event, state.me, state.worklist);
  plan.locks.forEach(function (m) { markLock(m.item, m.code, m.holder, m.holderId); });
  if (plan.locks.length || plan.reset) locksChanged();
  var session = scanSession;
  gatherTabs(liveStale, plan);
  if (liveStale.reset || liveStale.changes.length || liveStale.requests.length) gather("tabs", function () {
    var due = liveStale;
    liveStale = { changes: [], requests: [], reset: false };
    if (session !== scanSession || !state.me) return;
    var front = activeTab();
    staleTabs(state.tabs, due).forEach(function (t) { tabChanged(t, front); });
  });
  plan.lost.forEach(function (l) {
    call("workspace_status", { project: l.project, item: l.item, code: l.code }).catch(function () {});
  });
  gatherLists(liveLists, plan);
  followLists();
  if (plan.stamps) gather("stamps", function () { checkLiveTabs(false, true); });
  if (plan.worklist) gather("worklist", function () {
    if (session === scanSession && state.me) refreshWorklistCount().catch(function () {});
  });
  // the Home page shows the product counts and the recent activity: any
  // change moves them; loads at least LISTS_GAP_MS apart
  else if (plan.bell && homeOpen()) gather("home", function () {
    if (session === scanSession && state.me) fetchWorklist().catch(function () {});
  }, LISTS_GAP_MS);
  if (plan.bell) gather("bell", function () {
    if (session === scanSession && state.me) pollNotifications(false);
  });
}

/** Gets the worklist and shows its count on the rail (no redraw). Resolves
 *  to null when the answer came after a sign-out (forgetWorklist) and no
 *  newer one arrived since – callers draw nothing then. */
export function fetchWorklist() {
  var my = takeSeq(worklistOrder);
  return api("GET", "/worklist").then(function (w) {
    if (!acceptSeq(worklistOrder, my)) return droppedAnswer(state.worklist);
    var before = state.worklist;
    state.worklist = w;
    showWorklistCount();
    // the Home page in front shows the same counts (#603)
    updateHome(w);
    // the own check-outs changed (#451): Home's rows and the Check-outs
    // tabs show it at once, whichever action took or released the lock
    var marks = lockMarks(before, w, state.me);
    if (marks.length) {
      marks.forEach(function (m) { markLock(m.item, m.code, m.holder, m.holderId); });
      locksChanged();
      // open revision tabs still showing the old lock load again (#579):
      // the hidden ones when they come to the front, the one in front now
      var front = activeTab();
      var stale = staleLockTabs(state.tabs, marks);
      stale.forEach(function (t) { t.data = null; });
      if (front && stale.indexOf(front) >= 0) renderActive();
    }
    return w;
  });
}

/** The scans of the working folder are numbered per session: a scan that
 *  finishes after forgetWorklist writes nothing. */
var scanSession = 0;

/** Forgets the worklist and the scans of the working folder of the user who
 *  signed out (settings.js), and drops the answers and scans still on their
 *  way: the next user's Home and lock marks never start from them. */
export function forgetWorklist() {
  dropPending(worklistOrder);
  scanSession++;
  forgetLive();
  newFilesScan = null;
  localChangesScan = null;
  localDrops = [];
  folderWatch.memo = initialWatch();
  state.worklist = null;
  state.newFiles = null;
  state.localChanges = null;
  state.archivedLocal = null;
}

/** The count on the rail: the open worklist entries, the files on this
 *  computer suggested as new items (from the last scan, #359), the files
 *  with local changes (#416), the trash requests to decide and the archived
 *  items still on this computer (archive-rules.js archiveCounts). */
export function showWorklistCount() {
  var w = state.worklist;
  if (!w) return;
  var archive = archiveCounts(w, state.archivedLocal ? state.archivedLocal.scan : null);
  // dependents count once, however many changes they have to be checked against
  var n = w.checkouts.length + w.reviews.length + impactGroups(w).length + (w.requests_assigned || []).length +
    (state.newFiles ? state.newFiles.plan.suggestions.length + (state.newFiles.plan.additions || []).length + (state.newFiles.folders || []).length : 0) +
    (state.localChanges ? state.localChanges.plan.count : 0) + archive.decide + archive.suggested;
  var el = $("worklist-count");
  el.textContent = String(n);
  el.classList.toggle("hidden", n === 0);
  var rail = el.closest("button");
  if (rail) {
    rail.setAttribute("aria-label", n ? "Worklist, " + n + " open" : "Worklist");
    // what the number counts (#513 T21): work to do, unlike the bell's dot
    rail.setAttribute("title", "My worklist (Ctrl+2)" + (n ? " – " + n + " to do: check-outs, reviews, dependents to check, " +
      "requests assigned to you, trash requests to decide and files on this computer" : " – nothing to do"));
  }
}

var newFilesScan = null;
/** Looks for files in the working folder that belong to no item yet – parts
 *  and assemblies just created in the CAD program (#359): the worklist
 *  suggests them as new items. At most every 15 s unless `force`; one scan
 *  at a time; nothing for viewers. Never uploads anything. */
export function scanNewFiles(force) {
  if (!canEdit()) { state.newFiles = null; return Promise.resolve(null); }
  if (!force && state.newFiles && Date.now() - state.newFiles.at < 15000) return Promise.resolve(state.newFiles);
  if (newFilesScan) return newFilesScan;
  var session = scanSession, mine;
  var editable = function (code) {
    var wanted = (code || "").toLowerCase();
    return state.projects.some(function (p) { return p.active && canEditProject(p.id) && p.code.toLowerCase() === wanted; });
  };
  mine = newFilesScan = Promise.all([call("new_files_scan"), formatKinds().catch(function () { return {}; })]).then(function (r) {
    // empty folders: compared with the folders the server knows, per group
    var groups = folderGroups(r[0].folders, editable), known = {};
    return Promise.all(groups.map(function (code) {
      return api("GET", "/projects/" + enc(code) + "/folders").then(function (a) { known[code] = a.folders || []; }, function () {});
    })).then(function () { return [r[0], r[1], known]; });
  }).then(function (r) {
    if (newFilesScan === mine) newFilesScan = null;
    if (session !== scanSession) return null; // signed out meanwhile
    state.newFiles = { at: Date.now(), scan: r[0], plan: planNewFiles(r[0].files, r[1], editable),
      folders: planNewFolders(r[0].folders, r[2], editable) };
    showWorklistCount();
    paintScanState();
    return state.newFiles;
  }, function (err) {
    if (newFilesScan === mine) newFilesScan = null;
    paintScanState();
    throw err;
  });
  paintScanState();
  return mine;
}

/** After files were created, ignored or turned into items: scan again and
 *  redraw the worklist when it is shown. */
export function rescanNewFiles() {
  return scanNewFiles(true).then(function () {
    if (state.view === "worklist" && state.worklist) drawWorklist(state.worklist);
  }, function () {});
}

/** After anything that changes the worklist (check out, cancel check-out,
 * check in, a review …): the count on the rail, and the worklist navigator
 * when it is shown – an action in a tab on the right shows up on the left at
 * once (#347). *Local changes* follows at most every 15 s from here; the
 * actions that change the working folder (Get, check-out, check-in, park,
 * cancel check-out) call rescanLocalChanges themselves (#416). */
export function refreshWorklistCount() {
  scanLocalChanges(false).catch(function () {});
  return fetchWorklist().then(function (w) {
    if (w && state.view === "worklist") drawWorklist(w);
    return w;
  });
}

var localChangesScan = null, localRescan = null;
/** *Local changes* (#416): the modified, outdated, conflicting, new and
 *  missing files of every revision in the working folder (desktop
 *  src/localchanges.rs). At most every 15 s unless `force`; one scan at a
 *  time. The scan compares like the Workspace status but writes nothing (no
 *  read-only flags, no state); the worklist section offers the actions. */
export function scanLocalChanges(force) {
  if (!state.me) { state.localChanges = null; return Promise.resolve(null); }
  if (!force && state.localChanges && Date.now() - state.localChanges.at < 15000) return Promise.resolve(state.localChanges);
  if (localChangesScan) return localChangesScan;
  var session = scanSession, mine, started = ++localSeq;
  mine = localChangesScan = call("local_changes_scan").then(function (scan) {
    if (localChangesScan === mine) localChangesScan = null;
    if (session !== scanSession) return null; // signed out meanwhile
    // what is being discarded, or was checked in or put back while this
    // scan ran, stays out (#578); `base` is the scan as it came
    var base = planLocalChanges(scan);
    localDrops = liveDrops(localDrops, started);
    state.localChanges = { at: Date.now(), scan: scan, base: base, started: started, plan: shownLocalPlan(base, localDrops, started) };
    // the worklist draws this error in place on every redraw (navigator.js):
    // kept for the report's recent messages here, once per scan
    var errors = state.localChanges.plan.errors || [];
    if (errors.length) rememberError("Comparing the working folder with the server: Could not compare with the server: " + errors.join("; "));
    showWorklistCount();
    paintScanState();
    return state.localChanges;
  }, function (err) {
    if (localChangesScan === mine) localChangesScan = null;
    paintScanState();
    throw err;
  });
  paintScanState();
  return mine;
}

/** The line under the worklist's head (#572): "Checking the working folder
 *  …" while a scan runs, else when it was last checked
 *  (background-scan.js scanStateText). Painted in place – the worklist is
 *  not drawn again for it. */
export function paintScanState() {
  var el = $("worklist-scan");
  if (!el) return;
  var s = scanStateText(workingFolderScans(), {
    localChanges: state.localChanges ? state.localChanges.at : null,
    newFiles: canEdit() && state.newFiles ? state.newFiles.at : null
  }, Date.now());
  el.textContent = s ? s.text : "";
  el.classList.toggle("loading", !!(s && s.busy));
  el.hidden = !s;
}

/** Which scans of the working folder are on their way: the worklist shows a
 *  loading line for a section it has no result for yet (#555). */
export function workingFolderScans() {
  return { localChanges: !!(localChangesScan || localRescan), newFiles: !!newFilesScan };
}

/** After a check-in, Get or check-out: scan again (once the running scan is
 *  done) and redraw the worklist when it is shown. Requests that arrive
 *  while a rescan is waiting fold into that one. */
export function rescanLocalChanges() {
  if (localRescan) return localRescan;
  var running = localChangesScan || Promise.resolve();
  localRescan = running.catch(function () {}).then(function () {
    localRescan = null;
    return scanLocalChanges(true);
  }).then(function () {
    if (state.view === "worklist" && state.worklist) drawWorklist(state.worklist);
  }, function () { localRescan = null; paintScanState(); });
  // the list is about to change: say so while the running scan finishes (#572)
  paintScanState();
  return localRescan;
}

// ------------------------------------------------ watching the working folder

/** The background watch (background-scan.js, src/folderwatch.rs): a cheap
 *  stamp every TICK_MS; *Local changes* and *New on this computer* are
 *  scanned when it changed and settled, and every FULL_MS anyway. Off with
 *  *Settings → Watch the working folder*. Skips a tick while a transfer or a
 *  scan is on its way. */
var folderWatch = { timer: null, memo: initialWatch(), busy: false };

export function startFolderWatch() {
  if (folderWatch.timer) return;
  folderWatch.timer = setInterval(folderWatchTick, TICK_MS);
}

function folderWatchTick() {
  // "checked 3 min ago" moves on with the clock (#572)
  paintScanState();
  if (!state.me || !state.session || state.session.watch_folder === false) return;
  if (folderWatch.busy || (state.transfers || 0) > 0 || localChangesScan || localRescan || newFilesScan) return;
  folderWatch.busy = true;
  var session = scanSession;
  call("working_folder_stamp").then(function (stamp) {
    if (session !== scanSession) return null; // signed out meanwhile
    var step = watchStep(folderWatch.memo, stamp, Date.now());
    var told = newlyLoose(step.memo, stamp);
    folderWatch.memo = told.memo;
    if (told.fresh.length) noticeLoose(told.fresh);
    if (!step.scan) return null;
    return Promise.all([scanLocalChanges(true).catch(function () {}), scanNewFiles(true).catch(function () {})]).then(function () {
      if (session === scanSession && state.view === "worklist" && state.worklist) drawWorklist(state.worklist);
    });
  }).catch(function () {}).then(function () { folderWatch.busy = false; });
}

/** The notice about files saved without a check-out, with the way to the
 *  worklist (where ↶ puts the server version back, #559). */
function noticeLoose(paths) {
  var el = h("div.toast", { role: "status" }, [
    h("span", { text: looseNoticeText(paths) }),
    h("button.link.small", { type: "button", on: { click: function () {
      el.remove();
      selectView("worklist");
    } } }, "Show in the worklist")
  ]);
  $("toasts").appendChild(el);
  setTimeout(function () {
    el.classList.add("leaving");
    setTimeout(function () { el.remove(); }, 160);
  }, 15000);
}
