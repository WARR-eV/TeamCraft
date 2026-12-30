// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – Navigator views: home, worklist, changes, search.
// Part of the desktop UI (ES modules, no build step; js/main.js starts it).

import { $, ICONS, api, append, badge, call, clear, dialog, enc, errorNotice, errorText, field, h, lockIcon, rowKeys, setStatus, state, svgIcon, toast } from "./core.js";
import { fmtDate, label } from "/static/shared/js/format.js";
import { canSeeLocks, openLockOverview } from "./lock-overview.js";
import { openCadSetup } from "./cad-setup.js";
import { CHECK_IN_ALL_TITLE, bomChoiceBox, canEdit, canEditProject, checkInAll, checkinFiles, fetchWorklist, holdLocalRows, refreshWorklistCount, reloadProjects, renderNotifications, paintScanState, rescanLocalChanges, rescanNewFiles, scanLocalChanges, scanNewFiles, sendLocalChanges, showWorklistCount, workingFolderScans } from "./shell.js";
import { assistantContextChanged } from "./assistant.js";
import { agent, renderAgentView } from "./agent.js";
import { openRevision } from "./revision.js";
import { impactGroups, relationShort, relationText } from "./references.js";
import { checkoutTask, folderTask, lockAge, reportDownload } from "./workspace.js";
import { queueTask, whenTasksIdle, withScope } from "./tasks.js";
import { abortError, isAbort, revScope, revsScope, taskKey } from "./task-rules.js";
import { DISCARD_TITLE, LOCAL_PICKS, applyPick, discardPrompt, discardedRows, filterLocalPlan, groupTickState, localAsOfText, localComparedText, localCoverageText, localRowButtons, localStateMark, localSummaryText, localUnsure, localVersionText, outdatedButtonText, outdatedCount, outdatedGets, outdatedOutcome, outdatedRows, outdatedToastText, pickCounts, revisionCheckin, selectionActions, toggleGroup } from "./local-changes.js";
import { openChange } from "./change.js";
import { openRequest } from "./requests.js";
import { newItemDialog } from "./dialogs.js";
import { createPlanned, newFilesStep, noticeMissingNewFiles, planNewItems } from "./checkin-new.js";
import { creationOrder } from "./checkin-new-rules.js";
import { getProjectsDialog, projectItems } from "./group-sync.js";
import { formatKinds, importFolderDialog } from "./folder-import.js";
import { archivedSwitch, archivedWanted, drawPickBar, remarkRows, renderFiles } from "./browser.js";
import { additionPrompt, ageText, batchSummary, companionNote, newFolderText } from "./new-files.js";
import { checkedOutClass, favouriteKey, isMineLock, normalizeFavourite, suggestionKey } from "./files-view.js";
import { cutLevel, describeNode, normalizeMode, pathKey, quantityText, rootNodes, usageBadge } from "./structure.js";
import { moveThumbs, thumbIco, watchThumbs } from "./list-thumbs.js";
import { resultCount } from "./quick-search-rules.js";
import { emptyActionLabel, emptyGroupHint, noGroupsHint, noNewFilesHint, worklistHint } from "./empty-rules.js";
import { t } from "/static/shared/js/i18n.js";
import { newest } from "./late-rules.js";
import { addArchiveSections, scanArchivedLocal } from "./archive.js";
import { addDeletedAgain, deleteDeletedLocally } from "./deleted.js";

// ======================================================================
// Navigator views
// ======================================================================

/** The loads of the navigator, numbered (late-rules.js newest). */
var navLoads = {};

export function selectView(view) {
  state.view = view;
  var isNewest = newest(navLoads);
  assistantContextChanged();
  document.querySelectorAll(".rail button[data-view]").forEach(function (b) {
    b.classList.toggle("active", b.getAttribute("data-view") === view);
  });
  // the bell has no rail button: it shows itself pressed instead (#513 T21)
  var bell = $("open-notifications");
  if (bell) { bell.classList.toggle("active", view === "notifications"); bell.setAttribute("aria-pressed", view === "notifications" ? "true" : "false"); }
  var nav = $("navigator");
  clear(nav);
  nav.appendChild(h("p.loading", { text: "Loading" }));
  var render = { home: renderHome, projects: renderProjects, worklist: renderWorklist, changes: renderChanges, search: renderSearch, notifications: renderNotifications, agent: renderAgentView }[view] || renderHome;
  Promise.resolve().then(function () { return render(isNewest); }).catch(function (err) {
    if (!isNewest()) return; // the view shown now has nothing to do with this error
    clear(nav);
    nav.appendChild(errorNotice("p.notice.error", errorText(err), "Showing " + view, [["view", view]], { retry: function () { selectView(view); } }));
  });
}

export function navHead(title, actions) {
  return h("div.nav-head", null, [h("h2", { text: title }), h("div.row", null, actions || [])]);
}

/** An empty state with its next step (#423): the line of the `hint` of
 *  empty-rules.js, its actions as buttons and, for viewers, why there are
 *  none. `ctx.project` is the group code New item starts in; `ctx.tag`
 *  is "li" inside a tree (default "div"). */
export function emptyHint(hint, ctx) {
  ctx = ctx || {};
  var run = {
    create_group: function () { newProjectDialog(); },
    import_folder: function () { importFolderDialog(); },
    new_item: function () { newItemDialog(ctx.project ? { project: ctx.project } : undefined); },
    get: function () { getProjectsDialog(ctx.project ? { project: ctx.project } : undefined); }
  };
  var buttons = hint.actions.filter(function (a) { return run[a] && emptyActionLabel(a); }).map(function (a) {
    return h("button.small", { type: "button", on: { click: function (ev) { ev.stopPropagation(); run[a](); } } }, t(emptyActionLabel(a)));
  });
  return h((ctx.tag || "div") + ".empty-hint", null, [
    h("p.empty", { text: (hint.lead ? t(hint.lead) + " " : "") + t(hint.text) }),
    buttons.length ? h("div.row", null, buttons) : null,
    hint.note ? h("p.small.dim", { text: t(hint.note) }) : null
  ]);
}

export function itemNode(it, opts) {
  opts = opts || {};
  var key = "rev:" + it.number + ":" + it.latest_code;
  var ref = it.number + "/" + it.latest_code;
  // the file browser of Home leads with the name: a long number prefix would
  // cut the real (file) names off (issue #255)
  var label = opts.nameFirst
    ? [h("span.fname", { text: it.name || ref }), h("span.dim.mono", { text: " " + ref })]
    : [h("span.mono", { text: ref }), " ", it.name];
  return h("li", null, h("div.node" + (state.active === key ? ".selected" : ""), rowKeys({
    title: ref + " – " + it.name,
    // right-click menu (item-menu.js, #417)
    "data-item": it.number, "data-rev": it.latest_code,
    on: { click: function () { openRevision(it.number, it.latest_code); } }
  }), [
    h("span.twisty", null, opts.indent ? "" : ""),
    thumbIco(typeIcon(it.item_type), it),
    h("span.label", null, label.concat([it.matched_file ? h("span.dim", { text: " · " + it.matched_file }) : null])),
    h("span.meta", null, badge(it.latest_state))
  ]));
}

// ---------------------------------------------------------------- the active project

var ACTIVE_PROJECT_KEY = "tc.activeProject";
var SORT_KEY = "tc.homeSort";

/** The project group Home shows (chosen on the Projects page, kept per
 *  computer); null when none is chosen or it is gone. */
export function activeProject() {
  var code = null;
  try { code = localStorage.getItem(ACTIVE_PROJECT_KEY); } catch (e) { /* storage off */ }
  return state.projects.filter(function (p) { return p.code === code && p.active; })[0] || null;
}

export function setActiveProject(code) {
  try { localStorage.setItem(ACTIVE_PROJECT_KEY, code); } catch (e) { /* storage off */ }
}

// ---------------------------------------------------------------- the favourite folder (issue #352)

/** Groups whose top is shown although they have a favourite folder (until
 *  the app restarts or the user goes back to the favourite). */
var showGroupTop = {};

export function serverUrl() {
  return (state.session && state.session.server_url) || "";
}

/** The favourite folder of group `p` on this computer; `""` = none. */
export function favouriteFolder(p) {
  var v = null;
  try { v = localStorage.getItem(favouriteKey(serverUrl(), p.code)); } catch (e) { /* storage off */ }
  return normalizeFavourite(v);
}

/** Makes `path` the favourite folder of `p` (`""` removes it) and shows it. */
export function setFavouriteFolder(p, path) {
  path = normalizeFavourite(path);
  try {
    if (path) localStorage.setItem(favouriteKey(serverUrl(), p.code), path);
    else localStorage.removeItem(favouriteKey(serverUrl(), p.code));
  } catch (e) { toast("The favourite folder cannot be kept on this computer.", "error"); }
  delete showGroupTop[p.code];
}

function suggestionDeclined(p) {
  try { return !!localStorage.getItem(suggestionKey(serverUrl(), p.code)); } catch (e) { return false; }
}

function declineSuggestion(p) {
  try { localStorage.setItem(suggestionKey(serverUrl(), p.code), "declined"); } catch (e) { /* asked again next time */ }
}

var SORTS = [
  ["name", "Name"],
  ["number", "Number"],
  ["type", "Type"],
  ["state", "State"]
];

function homeSort() {
  var s = null;
  try { s = localStorage.getItem(SORT_KEY); } catch (e) { /* storage off */ }
  return SORTS.some(function (o) { return o[0] === s; }) ? s : "name";
}

/** Items of the file browser in the chosen order (name, then number, as the
 *  tie-breaker). */
export function sortItems(items, by) {
  var text = function (v) { return String(v || "").toLowerCase(); };
  var key = {
    name: function (it) { return [text(it.name), it.number]; },
    number: function (it) { return [it.number, ""]; },
    type: function (it) { return [it.item_type, text(it.name)]; },
    state: function (it) { return [it.latest_state, text(it.name)]; }
  }[by] || function (it) { return [text(it.name), it.number]; };
  return items.slice().sort(function (a, b) {
    var x = key(a), y = key(b);
    return x[0] < y[0] ? -1 : x[0] > y[0] ? 1 : x[1] < y[1] ? -1 : x[1] > y[1] ? 1 : 0;
  });
}

export function typeIcon(type) {
  return { part: "◆", assembly: "▣", document: "▤", software: "◇", simulation: "◎", as_built: "◈" }[type] || "•";
}

export function renderHome() {
  // fetched again each time (Home, Refresh, after an import): groups created or joined meanwhile show up
  return reloadProjects().then(drawHome);
}

function myGroups() {
  return state.projects.filter(function (p) { return p.active && state.me.projects.indexOf(p.id) !== -1; });
}

function otherGroups() {
  return state.projects.filter(function (p) { return p.active && state.me.projects.indexOf(p.id) === -1; });
}

/** The list Home shows: {project, mode, list, bar, count, opts} – what a live
 *  update loads again (refreshHome); null while no group is chosen. */
var home = null;

/** Home: a file browser of the active project group (issue #255); the
 *  project is chosen on the Projects page. */
export function drawHome() {
  if (state.view !== "home") return; // switched to another view while loading
  var nav = $("navigator");
  var p = activeProject();
  clear(nav);
  home = null;
  if (!p) {
    nav.appendChild(navHead("Files", []));
    var mine = myGroups();
    // no group at all: the next step by role (#423)
    if (!mine.length && !otherGroups().length) {
      nav.appendChild(emptyHint(noGroupsHint(canEdit())));
      return;
    }
    nav.appendChild(h("p.empty", { text: "Choose the project group to work in." }));
    nav.appendChild(h("div.row", null, [h("button.primary", { type: "button", on: { click: function () { selectView("projects"); } } }, "Choose a project…")]));
    if (mine.length) {
      nav.appendChild(h("p.section-title", { text: "My project groups" }));
      nav.appendChild(h("ul.tree", null, mine.map(function (g) { return pickNode(g, false); })));
    }
    return;
  }
  nav.appendChild(navHead(p.code, [
    h("button.small", { type: "button", title: "Choose another project group", on: { click: function () { selectView("projects"); } } }, "Change…"),
    canEdit() ? h("button.small", { type: "button", title: "New item (Ctrl+N)", on: { click: function () { newItemDialog(); } } }, [svgIcon(ICONS.plus), "New"]) : null
  ]));
  nav.appendChild(h("p.dim.nav-sub", { text: p.name }));
  nav.appendChild(modeToggle());
  // the favourite folder's banner or suggestion (browser.js), Files only
  var bar = h("div.home-root");
  if (navMode() === "files") nav.appendChild(bar);
  var list = h("ul.tree");
  var count = h("span.count", { text: "" });
  if (navMode() !== "structure") {
    var sort = h("select.small", { "aria-label": "Sort the files by", on: { change: function () {
      try { localStorage.setItem(SORT_KEY, sort.value); } catch (e) { /* storage off */ }
      drawHome();
    } } }, SORTS.map(function (o) { return h("option", { value: o[0], selected: o[0] === homeSort() }, "Sort by " + o[1].toLowerCase()); }));
    // Files: the archived items too, for who may see them (browser.js)
    var archived = navMode() === "files" ? archivedSwitch(p, function () { drawHome(); }) : null;
    nav.appendChild(h("div.row.nav-sort", null, [sort, archived, count]));
  }
  nav.appendChild(list);
  watchNavPress(nav);
  home = { project: p, mode: navMode(), list: list, bar: bar, count: count, archived: archived, opts: null };
  fillHome(home);
}

/** Loads the rows of Home into `parts.list`: the list shown (drawHome), or
 *  one beside it (refreshHome). */
function fillHome(parts) {
  var p = parts.project;
  var items = function () { return loadProjectItems(p, parts.list, parts.count, { nameFirst: true, sort: homeSort() }); };
  if (parts.mode !== "files") { items(); return; }
  // Files: the folders and files of the group (browser.js); a server that
  // cannot list them yet gets the items instead
  parts.opts = {
    sort: homeSort(), count: parts.count, olderServer: items, bar: parts.bar, reload: function () { drawHome(); },
    // a list drawn beside the shown one (refreshHome) has no switch of its own
    archived: archivedWanted(), archivedSwitch: parts.archived,
    favourite: favouriteFolder(p), atTop: !!showGroupTop[p.code], declined: suggestionDeclined(p),
    actions: {
      favour: function (path) { setFavouriteFolder(p, path); drawHome(); },
      showTop: function (on) {
        if (on) showGroupTop[p.code] = true; else delete showGroupTop[p.code];
        drawHome();
      },
      decline: function () { declineSuggestion(p); drawHome(); }
    }
  };
  renderFiles(p, parts.list, parts.opts);
}

// ------------------------------------------------ the list follows the server (#603)
//
// A change made elsewhere – a new file, a moved one, an archived item – shows
// in the list of Home without *Refresh*: shell.js followLists calls
// refreshHome when the live feed names one. The rows are loaded into a list
// beside the one shown and take its place in one go, so nothing flickers and
// the scroll position, the open folders, the pictures and the focus stay.

function homeShown(parts) {
  return !!parts && home === parts && state.view === "home" && parts.list.isConnected;
}

/** What Home shows now, as live-rules.js listTouched asks for it, or null. */
export function homeView() {
  var parts = home;
  if (!homeShown(parts)) return null;
  return {
    project: parts.project.code, mode: parts.mode,
    shows: function (item) {
      return Array.prototype.some.call(parts.list.querySelectorAll(".node[data-item]"), function (n) { return n.getAttribute("data-item") === item; });
    }
  };
}

/** Loads the list of Home again beside the one shown (see above). Rows that
 *  cannot be loaded change nothing, and a list paged further with *show …
 *  more* stays as it is until *Refresh*. Never rejects. */
export function refreshHome() {
  return drawBeside(home, 5).catch(function () { /* the list stays as it is */ });
}

function drawBeside(shown, tries) {
  if (!homeShown(shown)) return Promise.resolve();
  // a list still loading may have been asked for before the change
  return settled(shown.list).then(function (ready) {
    if (!ready || !homeShown(shown) || paged(shown.list)) return;
    var open = openFolders(), asked = Date.now();
    var fresh = { project: shown.project, mode: shown.mode, list: h("ul.tree"), bar: h("div.home-root"), count: h("span.count"), opts: null };
    fillHome(fresh);
    return settled(fresh.list).then(function (done) {
      if (!done || fresh.list.querySelector(".notice.error")) return;
      return afterNavPress().then(function () {
        if (!homeShown(shown) || paged(shown.list)) return;
        // a folder opened or closed meanwhile: the new rows do not show it
        if (openFolders() !== open || shown.list.querySelector(".loading")) return tries > 1 ? drawBeside(shown, tries - 1) : undefined;
        takeOver(shown, fresh);
        remarkRows(asked);
      });
    });
  });
}

/** Resolves with true once no level of the list is loading any more, with
 *  false when that takes longer than 20 s. */
function settled(list) {
  return new Promise(function (resolve) {
    if (!list.querySelector(".loading")) { resolve(true); return; }
    var watch = new MutationObserver(function () { if (!list.querySelector(".loading")) end(true); });
    var timer = setTimeout(function () { end(false); }, 20000);
    function end(ok) { watch.disconnect(); clearTimeout(timer); resolve(ok); }
    watch.observe(list, { childList: true, subtree: true });
  });
}

/** Whether a level on the page shows more than its first page of rows. */
function paged(list) {
  return list.hasAttribute("data-paged") ||
    Array.prototype.some.call(list.querySelectorAll("[data-paged]"), function (ul) { return !ul.closest("ul.hidden"); });
}

function openFolders() {
  return Object.keys(state.expanded).filter(function (k) { return state.expanded[k]; }).sort().join("\n");
}

/** The rows of a list, each with an id that a new drawing gives it again: what
 *  it stands for, and which of its appearances it is (*Structure* shows a
 *  shared part more than once). */
function rowIds(list) {
  var seen = {};
  return Array.prototype.map.call(list.querySelectorAll(".node"), function (node) {
    var key = ["data-folder", "data-item", "data-rev", "data-file"].map(function (a) { return node.getAttribute(a) || ""; }).join("\n");
    seen[key] = (seen[key] || 0) + 1;
    return { node: node, id: key + "\n" + seen[key] };
  });
}

function buttonName(b) { return b.getAttribute("aria-label") || b.textContent; }

/** The list of `fresh` takes the place of the list of `shown`. */
function takeOver(shown, fresh) {
  var nav = $("navigator"), top = nav.scrollTop;
  var before = rowIds(shown.list), active = document.activeElement;
  // the row with the focus, and the first row in view when the list is scrolled
  var focused = active && shown.list.contains(active) ? before.filter(function (r) { return r.node.contains(active); })[0] : null;
  var button = focused && focused.node !== active ? buttonName(active) : null;
  var edge = nav.getBoundingClientRect().top, anchor = null;
  if (top > 0) before.some(function (r) {
    var box = r.node.getBoundingClientRect();
    if (!box.height || box.bottom <= edge) return false;
    anchor = { id: r.id, top: box.top };
    return true;
  });
  moveThumbs(shown.list, fresh.list);
  // the elements themselves, not their rows: the functions behind the rows
  // (*show … more*, *Move to…*) draw into the list they were made for
  ["list", "count", "bar"].forEach(function (part) {
    if (part === "bar" && shown.bar.outerHTML === fresh.bar.outerHTML) return;
    if (shown[part].parentNode) shown[part].parentNode.replaceChild(fresh[part], shown[part]);
    shown[part] = fresh[part];
  });
  shown.opts = fresh.opts;
  if (shown.opts) drawPickBar(shown.project, shown.opts);
  watchThumbs(shown.list);
  // another tab came to the front while the rows were loading (tabs.js activate)
  shown.list.querySelectorAll(".node.selected").forEach(function (n) {
    if (state.active !== "rev:" + n.getAttribute("data-item") + ":" + n.getAttribute("data-rev")) n.classList.remove("selected");
  });
  var after = rowIds(shown.list);
  var find = function (id) { return (after.filter(function (r) { return r.id === id; })[0] || {}).node || null; };
  var first = anchor && find(anchor.id);
  nav.scrollTop = first ? nav.scrollTop + first.getBoundingClientRect().top - anchor.top : top;
  var row = focused && find(focused.id);
  if (row) {
    var same = button && Array.prototype.filter.call(row.querySelectorAll("button"), function (b) { return buttonName(b) === button; })[0];
    (same || row).focus({ preventScroll: true });
  }
}

/** A project group to choose; `active` marks the current one. */
function pickNode(p, active) {
  return h("li", null, h("div.node.group" + (active ? ".selected" : ""), rowKeys({
    title: p.name + (p.visibility === "restricted" ? " – restricted: only its members and administrators see it" : ""),
    on: { click: function () { setActiveProject(p.code); selectView("home"); } }
  }), [
    h("span.twisty", { text: active ? "✓" : "" }),
    h("span.ico", { text: "▦" }),
    h("span.label", null, [h("strong", { text: p.code }), h("span.dim", { text: " " + p.name })]),
    h("span.meta", null, [
      p.visibility === "restricted" ? h("span.dim", { text: "restricted" }) : null,
      // the check-out overview (#428): administrators and the group's managers
      canSeeLocks(p) ? h("button.icon.small", {
        type: "button", title: "Check-outs of " + p.code + " – who has what checked out, as a graph",
        "aria-label": "Check-outs of " + p.code,
        on: { click: function (ev) { ev.stopPropagation(); openLockOverview(p.code); } }
      }, svgIcon(ICONS.checkout)) : null,
      // the group's CAD setup, read-only (#422): the same people
      canSeeLocks(p) ? h("button.icon.small", {
        type: "button", title: "CAD setup of " + p.code + " – default CAD program, Inventor project files, what each user sets",
        "aria-label": "CAD setup of " + p.code,
        on: { click: function (ev) { ev.stopPropagation(); openCadSetup(p); } }
      }, svgIcon(ICONS.wrench)) : null
    ])
  ]));
}

export function renderProjects() {
  return reloadProjects().then(drawProjects);
}

/** The Projects page: choose the active project group, create one, get
 *  groups into the workspace or import a CAD folder (issue #255). */
export function drawProjects() {
  if (state.view !== "projects") return;
  var nav = $("navigator");
  var current = activeProject();
  var mine = myGroups(), others = otherGroups();
  clear(nav);
  nav.appendChild(navHead("Projects", [
    canEdit() ? h("button.small", { type: "button", title: "Create a project group (you become its manager)", on: { click: function () { newProjectDialog(); } } }, [svgIcon(ICONS.plus), "New"]) : null
  ]));
  nav.appendChild(h("div.row.nav-actions", null, [
    h("button.small", { type: "button", title: "Get project groups: copy their files into your workspace", on: { click: function () { getProjectsDialog(); } } }, [svgIcon(ICONS.download), "Get…"]),
    canEdit() ? h("button.small", { type: "button", title: "Import an existing CAD folder (Tools → Import CAD Folder…)", on: { click: function () { importFolderDialog(); } } }, [svgIcon(ICONS.folder), "Import CAD folder…"]) : null
  ]));
  function group(title, list) {
    if (!list.length) return null;
    return [h("p.section-title", { text: title }), h("ul.tree", null, list.map(function (p) {
      return pickNode(p, !!current && current.code === p.code);
    }))];
  }
  append(nav, group("My project groups", mine));
  append(nav, group(mine.length ? "Other project groups" : "All project groups", others));
  if (!mine.length && !others.length) nav.appendChild(emptyHint(noGroupsHint(canEdit())));
}

/** Creates a project group (CAD editors; the creator becomes member and
 *  manager) and makes it the active one. */
export function newProjectDialog() {
  var code = h("input", { type: "text", maxlength: "20", required: true, placeholder: "CHASSIS", autocomplete: "off" });
  var name = h("input", { type: "text", maxlength: "120", required: true });
  var desc = h("textarea", { rows: "2" });
  var restricted = h("input", { type: "checkbox" });
  dialog("New project group", h("div.stack", null, [
    h("div.grid-2", null, [field("Code", code, "short, unique, e.g. CHASSIS"), field("Name", name)]),
    field("Description", desc, "optional"),
    h("label.check", null, [restricted, " Restricted – only its members and administrators see the group and its items"])
  ]), [
    { label: "Cancel", onClick: function (d) { d.close(); } },
    {
      label: "Create", primary: true, submit: true, onClick: function (d) {
        return api("POST", "/projects", {
          code: code.value.trim(), name: name.value.trim(), description: desc.value,
          visibility: restricted.checked ? "restricted" : "internal"
        }).then(function (p) {
          d.close();
          setActiveProject(p.code);
          toast("Created the project group " + p.code + " – you manage it");
          selectView("home");
        }, function (err) { d.fail(err); });
      }
    }
  ]);
}

export function projectNode(p) {
  var open = !!state.expanded[p.code];
  var children = h("ul.tree" + (open ? "" : ".hidden"));
  var node = h("div.node.group", rowKeys({
    title: p.name + (p.visibility === "restricted" ? " – restricted: only its members and administrators see it" : ""),
    on: {
      click: function () {
        state.expanded[p.code] = !state.expanded[p.code];
        twisty.textContent = state.expanded[p.code] ? "▾" : "▸";
        children.classList.toggle("hidden", !state.expanded[p.code]);
        if (state.expanded[p.code]) loadProjectItems(p, children, count);
      }
    }
  }));
  var twisty = h("span.twisty", { text: open ? "▾" : "▸" });
  var count = h("span.count", { text: "" });
  append(node, [twisty, h("span.ico", { text: "▦" }), h("span.label", null, [h("strong", { text: p.code }), h("span.dim", { text: " " + p.name })]), h("span.meta", null, count)]);
  if (open) loadProjectItems(p, children, count);
  return h("li", null, [node, children]);
}

export function loadProjectItems(p, ul, count, opts) {
  opts = opts || {};
  clear(ul);
  ul.appendChild(h("li.loading", { text: "Loading" }));
  if (navMode() === "structure") return loadStructureRoots(p, ul, count);
  // all of them: the list is sorted here, and the newest items come last by number
  return projectItems(p.code).then(function (all) {
    clear(ul);
    count.textContent = String(all.length);
    if (!all.length) {
      ul.appendChild(emptyHint(emptyGroupHint(canEditProject(p.id), canEdit()), { project: p.code, tag: "li" }));
      return;
    }
    var items = opts.sort ? sortItems(all, opts.sort) : all;
    items.forEach(function (it) { ul.appendChild(itemNode(it, opts)); });
  }, function (err) {
    clear(ul);
    ul.appendChild(errorNotice("li.notice.error", errorText(err), "Loading the items of " + p.code, [["group", p.code], ["view", "all items"]],
      { retry: function () { loadProjectItems(p, ul, count, opts); } }));
  });
}

/** A worklist heading with its count as a muted trailing number (.count),
 *  the same pattern as the card titles in both apps. */
export function sectionTitle(text, n) {
  return h("p.section-title", null, [text + " ", h("span.count", { text: String(n) })]);
}

export function renderWorklist() {
  // the files on this computer are looked at again whenever the worklist is
  // opened or refreshed (#359); a failing scan never hides the worklist.
  // The server's worklist is drawn as soon as it is there (#555): the scans
  // of the working folder – *Local changes* asks the server about up to 100
  // revisions – fill in their sections when they are done, so "Loading" is
  // never held up by a large working folder
  var scans = Promise.all([scanNewFiles(true).catch(function () { return null; }),
    scanLocalChanges(false).catch(function () { return null; }),
    // archived items with files still on this computer (the CAD archive)
    scanArchivedLocal(false).catch(function () { return null; })]);
  return fetchWorklist().then(function (w) {
    showWorklistCount();
    // null: the answer came after a sign-out (shell.js fetchWorklist); and
    // the user may have moved on to another view meanwhile
    if (!w || state.view !== "worklist") return;
    drawWorklist(w);
    scans.then(function () {
      if (state.view === "worklist" && state.worklist) drawWorklist(state.worklist);
    });
  });
}

// ------------------------------------------------ redraws that never cost a click
//
// The worklist is drawn anew whenever its data changes – a scan, an answer of
// the server, a live update, a row taken out by a click. A redraw replaces
// every button, so one between the press of a button and its release would
// swallow the click: while a pointer is pressed in the navigator a redraw
// waits and runs right after the release (after the click it ends in). The
// focused field or button and the caret in a text field stay.
var navPress = { ready: false, down: false, pending: false, timer: 0, waiting: [] };
var worklistFrame = 0;

function watchNavPress(nav) {
  if (navPress.ready) return;
  navPress.ready = true;
  nav.addEventListener("pointerdown", function () {
    navPress.down = true;
    clearTimeout(navPress.timer);
    // a release the window never saw (a lost pointer) ends the wait anyway
    navPress.timer = setTimeout(endNavPress, 1500);
  }, true);
  window.addEventListener("pointerup", endNavPress, true);
  window.addEventListener("pointercancel", endNavPress, true);
  window.addEventListener("blur", endNavPress);
  document.addEventListener("visibilitychange", endNavPress);
}

function endNavPress() {
  if (!navPress.down) return;
  navPress.down = false;
  clearTimeout(navPress.timer);
  navPress.waiting.splice(0).forEach(function (go) { setTimeout(go, 0); });
  if (!navPress.pending) return;
  navPress.pending = false;
  // a task later: after the click this release ends in
  setTimeout(redrawWorklist, 0);
}

/** Resolves at once, or – while a pointer is pressed in the navigator – after
 *  the click the press ends in. */
function afterNavPress() {
  if (!navPress.down) return Promise.resolve();
  return new Promise(function (resolve) { navPress.waiting.push(resolve); });
}

/** Draws the worklist again when it is shown: in the next frame – requests
 *  in the same frame fold into one (rows taken out, shell.js) –, or with
 *  `now` at once: after the user's own click, so the next click already
 *  meets the new rows (the next row's ↶ under the pointer), however fast. */
export function redrawWorklist(now) {
  if (now) {
    if (worklistFrame) cancelAnimationFrame(worklistFrame);
    worklistFrame = 0;
    if (state.view === "worklist" && state.worklist) drawWorklist(state.worklist);
    return;
  }
  if (worklistFrame) return;
  worklistFrame = requestAnimationFrame(function () {
    worklistFrame = 0;
    if (state.view === "worklist" && state.worklist) drawWorklist(state.worklist);
  });
}

/** What has the focus in the navigator, to give it back after a redraw. */
function navFocus(nav) {
  var el = document.activeElement;
  if (!el || el === nav || !nav.contains(el)) return null;
  var label = el.getAttribute("aria-label"), key = el.getAttribute("data-key");
  if (!label && !key) return null;
  return { tag: el.tagName, label: label, key: key,
    start: typeof el.selectionStart === "number" ? el.selectionStart : null, end: typeof el.selectionEnd === "number" ? el.selectionEnd : null };
}

function restoreNavFocus(nav, mark) {
  if (!mark) return;
  var found = Array.prototype.filter.call(nav.getElementsByTagName(mark.tag), function (el) {
    return mark.key ? el.getAttribute("data-key") === mark.key : el.getAttribute("aria-label") === mark.label;
  })[0];
  if (!found) return;
  found.focus({ preventScroll: true });
  if (mark.start !== null && typeof found.setSelectionRange === "function") {
    try { found.setSelectionRange(mark.start, mark.end); } catch (e) { /* not a text field */ }
  }
}

/** Draws the worklist navigator from the worklist `w` – on opening the view
 * and again after every refresh while it is shown (shell.js,
 * refreshWorklistCount), keeping the scroll position and the focus; waits
 * while a pointer is pressed in it (see above). */
export function drawWorklist(w) {
  var nav = $("navigator");
  watchNavPress(nav);
  if (navPress.down) { navPress.pending = true; return; }
  var top = nav.scrollTop;
  var focus = navFocus(nav);
  clear(nav);
  nav.appendChild(navHead("My worklist", [
    w.checkouts.length ? h("button.small", { type: "button", title: CHECK_IN_ALL_TITLE,
      on: { click: function () { checkInAll(); } } }, [svgIcon(ICONS.checkin), " Check in all"]) : null,
    h("button.icon", { type: "button", title: "Refresh", "aria-label": "Refresh", on: { click: function () { selectView("worklist"); } } }, svgIcon(ICONS.refresh))
  ]));
  // whether the working folder is still being checked (#572): the worklist
  // is drawn before its scans are done; shell.js paintScanState fills it
  nav.appendChild(h("p.small.dim.scan-state", { id: "worklist-scan", role: "status", "aria-live": "polite" }));
  paintScanState();
  drawGetAll(nav);
  // why a viewer account has no editing buttons (#423)
  if (!canEdit()) nav.appendChild(h("p.small.dim.viewer-note", { text: t("empty.viewer_note") }));
  // #513 T10: the sections with something in them come first; an empty one
  // is a single line whose explanation (and its action, e.g. *Get…*) opens
  // on a click – the same text every day is not in the way
  var sections = [];
  var add = function (title, n, fill, open) { sections.push(navSection(title, n, fill, open)); };
  add("Checked out by me", w.checkouts.length, function (box) {
    box.appendChild(sectionTitle("Checked out by me", w.checkouts.length));
    box.appendChild(w.checkouts.length ? h("ul.tree", null, w.checkouts.map(function (r) {
      return h("li", null, h("div.node", rowKeys({ title: "Checked out " + fmtDate(r.checked_out_at), "data-item": r.item_number, "data-rev": r.code, on: { click: function () { openRevision(r.item_number, r.code); } } }), [
        h("span.twisty"), h("span.ico", null, lockIcon(true)),
        h("span.label", null, [h("span.mono", { text: r.item_number + "/" + r.code }), " ", r.name]),
        h("span.meta.small.dim", { text: lockAge(r.checked_out_at) })
      ]));
    })) : emptyHint(worklistHint("checkouts", canEdit())));
  });
  // a section whose first scan is still running says so (#555); a rescan
  // keeps showing the last result until it is done
  var scanning = workingFolderScans();
  // #593: while revisions are not compared yet (and an older server cannot
  // check every file for newer versions), "0" is no all-clear – the section
  // stays open with the line that says so
  if (state.localChanges) add("Local changes", state.localChanges.plan.count, localChangesSection, localUnsure(state.localChanges.plan));
  else if (scanning.localChanges) sections.push(pendingSection("Local changes", "Comparing the working folder with the server"));
  if (canEdit() && state.newFiles) add("New on this computer", state.newFiles.plan.suggestions.length + (state.newFiles.plan.additions || []).length + (state.newFiles.folders || []).length, newFilesSection);
  else if (canEdit() && scanning.newFiles) sections.push(pendingSection("New on this computer", "Looking for new files in the working folder"));
  add("Waiting for my review", w.reviews.length, function (box) {
    box.appendChild(sectionTitle("Waiting for my review", w.reviews.length));
    box.appendChild(w.reviews.length ? h("ul.tree", null, w.reviews.map(changeNode)) : emptyHint(worklistHint("reviews", canEdit())));
  });
  // the CAD archive: trash requests to decide (red), my trash requests,
  // archived items still on this computer (older servers: none)
  addArchiveSections(w, add);
  var groups = impactGroups(w);
  add("Dependents to check", groups.length, function (box) {
    box.appendChild(sectionTitle("Dependents to check", groups.length));
    box.appendChild(groups.length ? h("ul.tree", null, groups.map(dependentNode)) : h("p.empty", { text: "Nothing to check." }));
  });
  add("My open changes", w.my_changes.length, function (box) {
    box.appendChild(sectionTitle("My open changes", w.my_changes.length));
    box.appendChild(w.my_changes.length ? h("ul.tree", null, w.my_changes.map(changeNode)) : emptyHint(worklistHint("changes", canEdit())));
  });
  // change requests (older servers: none)
  var assigned = w.requests_assigned || [], mine = w.my_requests || [];
  add("Requests assigned to me", assigned.length, function (box) {
    box.appendChild(sectionTitle("Requests assigned to me", assigned.length));
    box.appendChild(assigned.length ? h("ul.tree", null, assigned.map(requestNode)) : h("p.empty", { text: "No change requests assigned to you." }));
  });
  add("My open requests", mine.length, function (box) {
    box.appendChild(sectionTitle("My open requests", mine.length));
    box.appendChild(mine.length ? h("ul.tree", null, mine.map(requestNode)) : h("p.empty", { text: "Found a problem? Use “Request change…” on a revision or a workspace file." }));
  });
  sections.filter(function (s) { return s.full; }).concat(sections.filter(function (s) { return !s.full; }))
    .forEach(function (s) { nav.appendChild(s.el); });
  nav.scrollTop = top;
  restoreNavFocus(nav, focus);
}

/** *Get all N outdated files* above every section, only while outdated copies
 *  exist: all of them up to date in one click – no confirmation: only
 *  unchanged copies are replaced (a file changed meanwhile is kept by
 *  workspace_download). */
function drawGetAll(nav) {
  var gets = outdatedGets(state.localChanges && state.localChanges.plan), n = outdatedCount(gets);
  if (!n) return;
  nav.appendChild(h("div.get-all", null, [
    h("p.small", { text: n === 1 ? "1 file on this computer is not the latest version." : n + " files on this computer are not the latest version." }),
    h("button.primary", { type: "button", "data-key": "get-all-outdated",
      title: "Replace every outdated copy in your working folder with the current version from the server – only unchanged copies; " +
        "modified files, conflicts and files changed without a check-out are never touched",
      on: { click: function (ev) { ev.currentTarget.disabled = true; localGetOutdated(gets); } } }, outdatedButtonText(n))
  ]));
}

/** A worklist section whose scan of the working folder has not answered yet
 *  (#555): its title and a loading line, drawn with the full sections. */
function pendingSection(title, text) {
  return { el: h("div.nav-section.pending", null, [h("p.section-title", { text: title }), h("p.small.loading", { text: text })]), full: true };
}

/** One worklist section (#513 T10): `fill` draws it into a box – its title
 *  line first. With nothing in it (`n` 0) the title becomes the summary of a
 *  closed <details>, so the explanation and its buttons are one click away –
 *  unless `open` says the empty section has something to tell. */
function navSection(title, n, fill, open) {
  var box = h("div.nav-section");
  fill(box);
  if (n > 0 || open) return { el: box, full: true };
  if (box.firstChild) box.removeChild(box.firstChild);
  var fold = h("details.nav-empty", null, [h("summary", { title: "Empty – open for what this section is for" },
    [title + " ", h("span.count", { text: "0" })])]);
  while (box.firstChild) fold.appendChild(box.firstChild);
  return { el: fold, full: false };
}

// ------------------------------------------------ Local changes (#416)

/** What a row's buttons are called. */
var LOCAL_ACTION_LABEL = { checkout: "Check out", get: "Get latest", checkin: "Check in…", merge: "Merge…", folder: "Folder",
  addagain: "Add again", "delete": "Delete locally" };
var LOCAL_ACTION_TITLE = {
  checkout: "Check out this revision and keep your file – it becomes yours to check in",
  get: "Copy the current files of this revision into the working folder – local changes are kept; a copy of a file moved on the server moves to its new place",
  checkin: "Check in your changed files of this revision (new versions; the check-out is released)",
  merge: "Changed here and on the server – open the Workspace tab to merge",
  addagain: "Upload this file to the revision again – the check-out stays",
  "delete": "Delete the copy on this computer (a changed one moves to .teamcraft/recovered)",
  folder: "Open the folder of this revision"
};

/** The worklist section *Local changes*: every file of the working folder
 *  that is not up to date (see local-changes.js LOCAL_STATES), grouped by item
 *  (local-changes.js plans it, desktop/src/localchanges.rs scans). Ticked
 *  rows take the bar's actions; every row has its own. */
function localChangesSection(nav) {
  var lc = state.localChanges;
  if (!lc) return;
  var plan = lc.plan, editor = canEdit();
  state.localTicked = state.localTicked || {};
  var ticked = state.localTicked, present = {};
  plan.items.forEach(function (it) { it.revisions.forEach(function (rev) { rev.rows.forEach(function (r) { present[r.key] = true; }); }); });
  Object.keys(ticked).forEach(function (k) { if (!present[k]) delete ticked[k]; });
  // the ticks are used up by the click: the tasks are in the list (tasks.js)
  function useTicks(act) {
    var sel = selectionActions(plan, ticked);
    Object.keys(ticked).forEach(function (k) { delete ticked[k]; });
    redrawWorklist(true);
    act(sel);
  }
  var checkoutBtn = h("button.small", { type: "button", title: "Check out the revisions of the ticked files and keep your files",
    on: { click: function () { useTicks(function (sel) { localCheckout(sel.checkout); }); } } }, "Check out");
  var getBtn = h("button.small", { type: "button", title: "Get the latest files of the ticked revisions – local changes are kept",
    on: { click: function () { useTicks(function (sel) { localGet(sel.get); }); } } }, "Get latest");
  var checkinBtn = h("button.small", { type: "button", title: "Check in your check-outs of the ticked files – every changed file of each revision goes along",
    on: { click: function () { localCheckin(selectionActions(plan, ticked).checkin); } } }, "Check in selected");
  var discardBtn = h("button.small", { type: "button", title: "Put back the server version of the ticked modified files – your copies are kept in .teamcraft/recovered",
    on: { click: function () { var sel = selectionActions(plan, ticked); localDiscard(sel.discard, sel.discardRevs); } } }, "Discard changes");
  // the item and revision boxes (#578): all / some / none of their rows ticked
  var groups = [];
  function updateBar() {
    var sel = selectionActions(plan, ticked);
    checkoutBtn.disabled = !sel.checkout.length;
    getBtn.disabled = !sel.get.length;
    checkinBtn.disabled = !sel.checkin.changed.length;
    discardBtn.disabled = !sel.discard.length;
    groups.forEach(function (g) {
      var s = groupTickState(g.rows, ticked);
      g.box.checked = s === "all";
      g.box.indeterminate = s === "some";
    });
  }
  nav.appendChild(h("div.row", null, [sectionTitle("Local changes", plan.count),
    plan.count ? h("span.row", null, [editor ? checkoutBtn : null, getBtn, editor ? checkinBtn : null, discardBtn]) : null]));
  if (!plan.count) {
    updateBar();
    nav.appendChild(h("p.empty", { text: localUnsure(plan) ? "No modified, outdated or missing files found so far."
      : "No modified, outdated or missing files in your working folder." }));
  } else {
    // #576: everything saved without a check-out in one click – then Discard changes
    var tickLoose = plan.withoutCheckout ? h("button.link.small", { type: "button",
      title: "Tick every file changed without a check-out – Discard changes then puts the server version of all of them back",
      on: { click: function () { pick("loose"); } } }, "Tick all changed without a check-out") : null;
    nav.appendChild(h("p.small.dim", null, [localSummaryText(plan), tickLoose ? " · " : null, tickLoose]));
    // #578: find by name, path, item or state; tick by kind
    var search = h("input.local-search", { type: "search", placeholder: "Find in local changes…", "aria-label": "Find in local changes",
      value: state.localQuery || "", on: { input: function () { state.localQuery = search.value; drawTree(); } } });
    var picks = h("select.small.local-pick", { "aria-label": "Tick files by kind", title: "Tick files by kind – only among the files shown",
      on: { change: function () { if (picks.value) pick(picks.value); picks.value = ""; } } });
    var listBox = h("div.local-list");
    nav.appendChild(h("div.row.local-tools", null, [search, picks]));
    nav.appendChild(listBox);
    drawTree();
  }
  /** The tree of the rows the search shows, and the menu of quick selections
   *  with the counts among them. */
  function drawTree() {
    var view = filterLocalPlan(plan, state.localQuery);
    var counts = pickCounts(view.items);
    clear(picks);
    picks.appendChild(h("option", { value: "", text: "Tick…" }));
    LOCAL_PICKS.forEach(function (p) {
      if (p.id !== "none" && !counts[p.id]) return;
      picks.appendChild(h("option", { value: p.id, text: p.label + (p.id === "none" ? "" : " (" + counts[p.id] + ")") }));
    });
    clear(listBox);
    groups = [];
    if (!view.shown) listBox.appendChild(h("p.empty", { text: "No file matches “" + state.localQuery + "”." }));
    else {
      if (view.shown < plan.count) listBox.appendChild(h("p.small.dim", { text: view.shown + " of " + plan.count + " shown" }));
      listBox.appendChild(h("ul.tree", null, view.items.map(function (it) {
        var rows = [];
        it.revisions.forEach(function (rev) { rows = rows.concat(rev.rows); });
        return h("li", null, [
          h("div.node", { title: it.project ? it.project + " / " + it.item : it.item }, [
            groupBox(rows, "Tick every file of " + it.item),
            h("span.ico", { text: "◇", "aria-hidden": "true" }),
            h("span.label", null, [h("span.mono", { text: it.item }), it.project ? h("span.dim", { text: " " + it.project }) : null])
          ]),
          h("ul.tree", null, it.revisions.map(function (rev) {
            return localRevisionNode(rev, ticked, updateBar, editor, groupBox(rev.rows, "Tick every file of " + rev.item + "/" + rev.code));
          }))
        ]);
      })));
    }
    updateBar();
  }
  /** The box of an item or revision line: ticks or unticks all its rows shown. */
  function groupBox(rows, text) {
    var box = h("input", { type: "checkbox", "aria-label": text, title: text, on: {
      click: function (ev) { ev.stopPropagation(); },
      change: function () {
        toggleGroup(rows, ticked);
        listBox.querySelectorAll("input[data-key]").forEach(function (b) { b.checked = !!ticked[b.dataset.key]; });
        updateBar();
      } } });
    groups.push({ box: box, rows: rows });
    return box;
  }
  /** A quick selection: exactly the rows it names among the ones shown. */
  function pick(id) {
    var next = applyPick(filterLocalPlan(plan, state.localQuery).items, id);
    Object.keys(ticked).forEach(function (k) { delete ticked[k]; });
    Object.assign(ticked, next);
    drawTree();
  }
  var notes = [];
  if (plan.truncated) notes.push("Only part of the working folder was compared – it holds very many files.");
  var coverage = localCoverageText(plan);
  if (coverage) notes.push(coverage);
  if (notes.length) nav.appendChild(h("p.small.dim", { text: notes.join(" · ") }));
  // drawn on every redraw: remembered for the report once per scan (shell.js scanLocalChanges)
  if (plan.errors.length) nav.appendChild(errorNotice("p.small.notice.error", "Could not compare with the server: " + plan.errors.join("; "), "Comparing the working folder with the server", [["errors", String(plan.errors.length)]], { remember: false }));
  // (no link to *New on this computer* here any more: it is a section of the
  // same list, #513 T10)
}

/** One revision of *Local changes*: its line (opens the Workspace tab) and its files. */
function localRevisionNode(rev, ticked, updateBar, editor, groupBox) {
  // the revision label is a button: the keyboard reaches the Workspace tab too;
  // its box ticks all its files (#578)
  var head = h("div.node", { "data-item": rev.item, "data-rev": rev.code }, [
    groupBox || h("span.twisty"), h("span.ico", null, rev.checked_out ? lockIcon(true) : null),
    h("span.label", null, [h("button.link.mono", { type: "button", title: "Open the Workspace tab of " + rev.item + "/" + rev.code,
      on: { click: function () { openRevision(rev.item, rev.code, "workspace"); } } }, rev.item + "/" + rev.code),
      rev.inaccessible ? h("span.dim", { text: " – no longer accessible" }) : null,
      localComparedText(rev) ? h("span.dim", { text: " – " + localComparedText(rev),
        title: rev.versions_checked ? "Not compared in full by the last check: each of its files was checked for a newer version on the server" : null }) : null,
      // #593: compared by an earlier check – it holds while its files are unchanged
      rev.as_of ? h("span.dim", { text: " – " + localAsOfText(rev, Date.now()),
        title: "Compared with the server by an earlier check; its files have not changed since" }) : null])
  ]);
  return h("li", null, [head, h("ul.tree", null, rev.rows.map(function (r) {
    var box = h("input", { type: "checkbox", "aria-label": "Tick " + r.name, checked: !!ticked[r.key], "data-key": r.key,
      on: { click: function (ev) { ev.stopPropagation(); }, change: function () { if (box.checked) ticked[r.key] = true; else delete ticked[r.key]; updateBar(); } } });
    // Discard is the ↶ beside the state (localStateNode); for a file changed
    // without a check-out *Check out* is a plain link, not a button
    // (localRowButtons)
    var shown = localRowButtons(r, r.actions, editor);
    var buttons = shown.buttons.map(function (a) {
      var quiet = shown.quiet.indexOf(a) >= 0;
      return h(quiet ? "button.link.small" : "button.small", { type: "button", title: LOCAL_ACTION_TITLE[a], on: { click: function (ev) {
        ev.stopPropagation();
        localRowAction(a, rev, r);
      } } }, LOCAL_ACTION_LABEL[a]);
    });
    // two lines (#556): the name and its state on top – only the name is cut
    // with "…", the state never shrinks – and the versions and the buttons
    // below it, so the narrow navigator never squeezes the name to nothing
    return h("li", null, h("div.node.local-change", { title: r.path }, [
      box,
      h("span.label", null, h("span.fname", { text: r.name })),
      localStateNode(r, rev),
      h("span.local-sub", null, [
        h("span.local-versions.small.dim", { text: localVersionText(r), title: localVersionText(r) }),
        h("span.row", null, buttons)
      ])
    ]));
  }))]);
}

/** The state of a *Local changes* row (`localStateMark`): a wrench for a
 *  modified file, else the state's badge, then a warning triangle when it
 *  was changed without a check-out, then the small ↶ *Discard my changes*. */
function localStateNode(r, rev) {
  var m = localStateMark(r);
  var mark = m.kind === "wrench"
    ? h("span.local-modified", { role: "img", "aria-label": m.label, title: m.title }, svgIcon(ICONS.wrench))
    : badge(r.state, m.label);
  if (m.kind !== "wrench") mark.title = m.title;
  var warn = m.warning
    ? h("span.local-warning", { role: "img", "aria-label": m.warning, title: m.warning }, svgIcon(ICONS.warning))
    : null;
  var shown = localRowButtons(r, r.actions, true);
  var undo = shown.undoIcon
    ? h(shown.undoStrong ? "button.local-discard.strong" : "button.local-discard", { type: "button", title: DISCARD_TITLE, "aria-label": "Discard my changes to " + r.name,
      on: { click: function (ev) { ev.stopPropagation(); localDiscard([r], [localRef(rev)]); } } }, svgIcon(ICONS.undo))
    : null;
  return h("span.local-state", null, [mark, warn, undo]);
}

/** *Discard my changes* (#559): a confirmation in plain words, then
 *  discardRows. `refs`: the revisions of `rows`. */
function localDiscard(rows, refs) {
  if (!rows.length) return;
  var p = discardPrompt(rows);
  dialog(p.title, h("div.stack", null, [
    h("ul.small", null, p.names.map(function (n) { return h("li", { text: n }); }).concat(
      p.more ? [h("li.dim", { text: "and " + p.more + " more" })] : [])),
    p.lines.map(function (t) { return h("p", { text: t }); })
  ]), [
    { label: "Cancel", onClick: function (d) { d.close(); } },
    { label: p.button, primary: true, submit: true, onClick: function (d) { d.close(); discardRows(rows, refs); } }
  ]);
}

/** Puts back the server version of `rows` (`workspace_discard`; the user's
 *  copies are kept in `.teamcraft/recovered/<date>`): the rows leave the list
 *  at once – the next row moves up under the pointer – and the work is a task
 *  of the list (free lane: it waits only for tasks of the same revisions).
 *  Files it could not put back come back with a message; the scan after the
 *  last task confirms the rest (#578). */
function discardRows(rows, refs) {
  var paths = rows.map(function (r) { return r.path; });
  var hold = holdLocalRows(discardedRows(paths));
  redrawWorklist(true);
  queueTask({
    title: rows.length === 1 ? "Discard " + rows[0].name : "Discard " + rows.length + " files",
    key: taskKey.apply(null, ["discard"].concat(paths.slice().sort())),
    lane: "free",
    scope: revsScope(refs),
    detail: "Putting back the server version …",
    describe: function (res) { return res.summary; },
    run: function () { return call("workspace_discard", { paths: paths }); }
  }).then(function (res) {
    hold.settle(discardedRows(res.restored.map(function (x) { return x.path; }).concat(res.unchanged || [])));
    if (res.skipped.length) {
      toast("Not changed: " + res.skipped.map(function (s) { return s.path.split("/").pop() + " (" + s.reason + ")"; }).join("; "),
        res.restored.length ? "info" : "error");
    }
  }, function (err) {
    hold.release();
    if (!isAbort(err)) toast("Could not discard the changes: " + errorText(err), "error", "Discarding local changes");
  });
  whenTasksIdle("local-changes", rescanLocalChanges);
}

function localRef(rev) { return { project: rev.project || null, item: rev.item, code: rev.code }; }

function localRowAction(action, rev, row) {
  if (action === "checkout") localCheckout([localRef(rev)]);
  else if (action === "get") localGet([localRef(rev)]);
  // every changed file of the revision goes along: the check-in releases the check-out
  else if (action === "checkin") localCheckin({ changed: [revisionCheckin(rev, [row])].filter(Boolean), unreadable: [] });
  else if (action === "merge") openRevision(rev.item, rev.code, "workspace");
  else if (action === "addagain" || action === "delete") {
    var done = action === "delete" ? deleteDeletedLocally(localRef(rev), row.name, row.path) : addDeletedAgain(localRef(rev), row.name);
    done.then(function () { whenTasksIdle("local-changes", rescanLocalChanges); });
  }
  else call("workspace_open", Object.assign(localRef(rev), { file: null })).catch(function (e) { toast(errorText(e), "error"); });
}

/** *Check out (keep my file)*: one task per revision (tasks.js – they run
 *  one after the other); the Get of the check-out never overwrites a
 *  locally modified file. */
function localCheckout(refs) {
  refs.forEach(function (r) {
    var ref = r.item + "/" + r.code;
    checkoutTask("Check out " + ref, r, { describe: function (res) { return "Checked out – your files were kept" + (res.kept.length ? ": " + res.kept.join(", ") : ""); } })
      .then(function (res) {
        if (res.clashes.length || res.failed.length || res.unresolved.length) reportDownload(res);
        refreshWorklistCount();
      }, function (err) {
        if (isAbort(err)) return;
        // the lock may be taken although the Get failed: the worklist shows it
        refreshWorklistCount();
        toast("Checking out " + ref + ": " + errorText(err), "error", "Checking out " + ref);
      });
  });
}

/** *Get latest* for the given revisions: one task per revision. */
function localGet(refs) {
  refs.forEach(function (r) {
    var ref = r.item + "/" + r.code;
    folderTask("Get " + ref, "workspace_download", r, { key: taskKey("get", r.item, r.code), scope: revScope(r.item, r.code) })
      .then(function (res) {
        if (res.kept.length) toast("Got the latest files of " + ref + " – kept your changed " + res.kept.join(", "), "info");
        if (res.clashes.length || res.failed.length) reportDownload(res);
      }, function (err) { if (!isAbort(err)) toast("Getting " + ref + ": " + errorText(err), "error", "Getting " + ref); });
  });
}

/** *Get all N outdated files*, by the button of the worklist or at the start
 *  of the app (shell.js getAtStart): the *Get latest* of each revision
 *  (`workspace_download`), limited to its outdated files (`only`) – one task
 *  per revision (tasks.js: the Gets run one after the other); a failure is
 *  collected and the rest runs on. The outdated rows leave the list at the
 *  click; once every task ended, the ones not replaced come back (a task
 *  removed from the list before it ran included), one toast sums it up and
 *  the scan after the last task confirms the rest (folderTask). */
export function localGetOutdated(gets) {
  if (!gets.length) return;
  var hold = holdLocalRows(outdatedRows(gets));
  redrawWorklist(true);
  var results = [], errors = [];
  Promise.all(gets.map(function (g) {
    var ref = g.item + "/" + g.code;
    return folderTask("Get outdated files of " + ref, "workspace_download", g,
      { key: taskKey("get-outdated", g.item, g.code), scope: revScope(g.item, g.code) })
      .then(function (res) { results.push({ get: g, res: res }); },
        function (err) { if (!isAbort(err)) errors.push({ get: g, error: errorText(err) }); });
  })).then(function () {
    var outcome = outdatedOutcome(results, errors);
    hold.settle(outcome.drop);
    if (outcome.total) toast(outdatedToastText(outcome), outcome.problems.length ? "error" : null, "Get latest for outdated files");
    state.localTicked = {};
    refreshWorklistCount();
  });
}

/** *Check in selected*: asks for a comment, then the Check in all flow for
 *  the chosen files (revisions with a conflict stay checked out). The
 *  revisions are held from the click to the last upload (tasks.js): a Get
 *  or discard of one of them waits, uploads wait (upload lane). */
function localCheckin(report) {
  if (!report.changed.length) return;
  var refs = report.changed.map(function (c) { return { item: c.item, code: c.code }; });
  withScope({ title: "Check in selected", key: taskKey.apply(null, ["checkin-selected"].concat(refs.map(function (r) { return r.item + "/" + r.code; }).sort())),
    lane: "upload", scope: revsScope(refs), describe: function (line) { return line || ""; } }, function (hold) {
    // #561: new files the check-ins use become items first (their BOMs find them)
    return newFilesStep(checkinFiles(report)).then(function (step) {
      if (!step) throw abortError("Cancelled");
      return formatKinds().catch(function () { return {}; }).then(function (kinds) { return askLocalCheckin(report, kinds, step, hold); });
    });
  }).catch(function (err) { if (!isAbort(err)) toast(errorText(err), "error", "Check in selected"); });
}

/** The question of *Check in selected*; resolves with the result line once
 *  the chosen work ended, closed without a choice: an AbortError. */
function askLocalCheckin(report, kinds, step, hold) {
  var comment = h("input", { type: "text", maxlength: "500", placeholder: "What changed?" });
  // #407: ticked by default; not used by Park (the revision stays checked out)
  var bom = bomChoiceBox(report.changed, kinds);
  var names = report.changed.map(function (c) { return c.item + "/" + c.code + " (" + c.upload.join(", ") + ")"; });
  var added = [];
  report.changed.forEach(function (c) {
    if (c.added && c.added.length) added.push(c.item + "/" + c.code + ": " + c.added.join(", "));
  });
  hold.progress({ fraction: null, detail: "Waiting for your answer …", idle: true });
  return new Promise(function (resolve, reject) {
    var chosen = false;
    dialog("Check in selected", h("div.stack", null, [
      h("p", { text: "New versions of these files; the check-outs are released:" }),
      h("ul.small", null, names.map(function (t) { return h("li", { text: t }); })),
      added.length ? h("p.notice", { text: "Also checked in, though not ticked – the check-in releases the check-out, so no changed file of " +
        "these revisions is left behind (Park uploads them and keeps the check-out): " + added.join("; ") }) : null,
      bom ? bom.node : null,
      field("Comment", comment)
    ]), [
      { label: "Cancel", onClick: function (d) { d.close(); } },
      { label: "Park", onClick: function (d) { chosen = true; d.close(); resolve(send(true)); } },
      { label: "Check in", primary: true, submit: true, onClick: function (d) { chosen = true; d.close(); resolve(send(false)); } }
    ], { onClose: function () { if (!chosen) reject(abortError("Cancelled")); } });
  });
  function send(park) {
    return sendLocalChanges(report, park, comment.value.trim() || (park ? "Parked from Local changes" : "Checked in from Local changes"),
      { bom: bom ? bom.input.checked : true, hold: hold }).then(function (sent) {
      var problems = sent.kept.concat(sent.failed);
      toast((sent.done.length ? (park ? "Parked " : "Checked in ") + sent.done.join(", ") : park ? "Nothing parked" : "Nothing checked in") +
        (problems.length ? ". " + problems.join("; ") : ".") + (step && step.text ? " " + step.text : ""), sent.failed.length ? "error" : null);
      state.localTicked = {};
      refreshWorklistCount();
      rescanLocalChanges();
      // new files a checked-in assembly uses that its BOM did not find (#561)
      if (!park) noticeMissingNewFiles(sent.boms);
      return sent.done.length + " of " + report.changed.length + (park ? " parked" : " checked in");
    });
  }
}

// ------------------------------------------------ New on this computer (#359)

/** The worklist section *New on this computer*: parts and assemblies in the
 *  working folder that belong to no item yet, one suggestion per model with
 *  its drawing and exports. A click opens *New* prefilled; ticked rows are
 *  created together with *Create items…*; *Ignore* hides a file for good.
 *  Nothing is uploaded without the dialog or the confirmed summary. */
function newFilesSection(nav) {
  var nf = state.newFiles;
  if (!nf) return;
  var list = nf.plan.suggestions, other = nf.plan.other;
  state.newFilesTicked = state.newFilesTicked || {};
  var ticked = state.newFilesTicked;
  Object.keys(ticked).forEach(function (k) { if (!list.some(function (s) { return s.key === k; })) delete ticked[k]; });
  var chosen = function () { return list.filter(function (s) { return ticked[s.key]; }); };
  var createBtn = h("button.small", { type: "button", title: "Create one item for each ticked file, in its folder",
    on: { click: function () { createSuggested(chosen()); } } }, "Create items…");
  createBtn.disabled = !chosen().length;
  // the count is the rail's: suggestions, supplier downloads and empty folders
  var count = list.length + (nf.plan.additions || []).length + (nf.folders || []).length;
  var head = h("div.row", { id: "worklist-new-files" }, [sectionTitle("New on this computer", count), list.length ? createBtn : null]);
  nav.appendChild(head);
  if (!count) {
    // Get… starts with the active group (#423)
    var active = activeProject();
    nav.appendChild(emptyHint(noNewFilesHint(), { project: active ? active.code : null }));
  } else if (list.length) {
    // #561: the order that keeps the BOM complete, where the list is
    nav.appendChild(h("p.small.dim.new-files-hint", { text: "Create items for new files before checking in the assembly that uses them – then its BOM includes them. Check in all offers them first." }));
    nav.appendChild(h("ul.tree", null, list.map(function (s) {
      var box = h("input", { type: "checkbox", "aria-label": "Tick " + s.name, checked: !!ticked[s.key],
        on: { click: function (ev) { ev.stopPropagation(); }, change: function () {
          ticked[s.key] = box.checked;
          createBtn.disabled = !chosen().length;
        } } });
      var where = s.project + (s.folder ? " / " + s.folder : "");
      var files = s.files.map(function (f) { return f.name; }).join(", ");
      var along = companionNote(s);
      return h("li", null, h("div.node.new-file", rowKeys({
        title: "Create an item from " + files + " in " + where + (along ? " (" + along + ")" : ""),
        on: { click: function () { createOne(s); } }
      }), [
        box, h("span.ico", { text: s.type === "assembly" ? "▣" : "◇" }),
        h("span.label", null, [h("span.fname", { text: s.name }), h("span.dim", { text: " " + where })]),
        h("span.meta.small.dim", { text: (s.files.length > 1 ? s.files.length + " files · " : "") + ageText(s.modified_ms) }),
        h("button.icon.small", { type: "button", title: "Ignore " + files + " – not suggested again", "aria-label": "Ignore " + s.name,
          on: { click: function (ev) { ev.stopPropagation(); ignoreFiles(s.files); } } }, "×")
      ]));
    })));
  }
  // empty folders made on this computer that TeamCraft does not know yet
  var newFolders = nf.folders || [];
  if (newFolders.length) {
    nav.appendChild(h("p.small.dim", { text: "New empty folders (" + newFolders.length + ") – create them in TeamCraft so everyone in the group sees them:" }));
    nav.appendChild(h("ul.tree", null, newFolders.map(function (f) {
      var t = newFolderText(f);
      return h("li", null, h("div.node.new-file", { title: t.title }, [
        h("span.twisty"), h("span.ico", null, svgIcon(ICONS.folder)),
        h("span.label", null, [h("span.fname", { text: t.name }), h("span.dim", { text: " " + t.where })]),
        // the age and three icon buttons at the row's right edge, on one line:
        // text buttons wrapped inside the fixed row height and covered the
        // rows below in the narrow navigator
        h("span.meta.folder-actions", null, [
          h("span.small.dim", { text: ageText(f.modified_ms) }),
          rowIcon(ICONS.folderAdd, "Create in TeamCraft – everyone in " + f.project + " sees " + f.folder + ", also while it is empty",
            "Create " + f.folder + " in TeamCraft", function () { createFolderOnServer(f); }),
          rowIcon(ICONS.trash, "Delete – removes the empty folder " + f.folder + " from your working folder",
            "Delete " + f.folder, function () { deleteLocalFolder(f); }),
          rowIcon(ICONS.cancel, "Ignore " + f.folder + " – not suggested again", "Ignore " + f.folder,
            function () { ignoreFiles([f]); })
        ])
      ]));
    })));
  }
  // #564: supplier downloads that belong to an item already
  var additions = nf.plan.additions || [];
  if (additions.length) {
    nav.appendChild(h("p.small.dim", { text: "Belong to an item already (" + additions.length + ") – a supplier download next to the part saved from it:" }));
    nav.appendChild(h("ul.tree", null, additions.map(function (a) {
      var p = additionPrompt(a);
      return h("li", null, h("div.node.new-file", { title: p.lines[0] }, [
        h("span.twisty"), h("span.ico.dim", { text: "↳", "aria-hidden": "true" }),
        h("span.label", null, [h("span.fname", { text: a.file.name }), h("span.dim", { text: " → " + a.owner.item + "/" + a.owner.revision })]),
        h("button.small", { type: "button", title: p.lines[0], on: { click: function (ev) { ev.stopPropagation(); addToItem(a); } } }, "Add to item"),
        h("button.icon.small", { type: "button", title: "Ignore " + a.file.name + " – not suggested again", "aria-label": "Ignore " + a.file.name,
          on: { click: function (ev) { ev.stopPropagation(); ignoreFiles([a.file]); } } }, "×")
      ]));
    })));
  }
  if (other.length) {
    var open = !!state.expanded["newfiles:other"];
    var rows = h("ul.tree" + (open ? "" : ".hidden"), null, other.map(function (f) {
      return h("li", null, h("div.node", { title: f.rel }, [
        h("span.twisty"), h("span.ico.dim", { text: "·" }),
        h("span.label", null, [h("span.fname", { text: f.name }), h("span.dim", { text: " " + f.project + (f.folder ? " / " + f.folder : "") })]),
        h("button.icon.small", { type: "button", title: "Ignore " + f.name, "aria-label": "Ignore " + f.name,
          on: { click: function () { ignoreFiles([f]); } } }, "×")
      ]));
    }));
    var twisty = h("button.twisty-btn", { type: "button", "aria-expanded": String(open), on: { click: function () {
      state.expanded["newfiles:other"] = !state.expanded["newfiles:other"];
      twisty.textContent = state.expanded["newfiles:other"] ? "▾" : "▸";
      twisty.setAttribute("aria-expanded", String(!!state.expanded["newfiles:other"]));
      rows.classList.toggle("hidden", !state.expanded["newfiles:other"]);
    } } }, open ? "▾" : "▸");
    nav.appendChild(h("p.small.dim", null, [twisty, " Other new files (" + other.length + ") – no part or assembly, not suggested"]));
    nav.appendChild(rows);
  }
  var notes = [];
  if (nf.scan.truncated) notes.push("Only part of the working folder was looked at – it holds very many files.");
  if (nf.scan.ignored) notes.push(nf.scan.ignored + " ignored");
  if (notes.length) {
    nav.appendChild(h("p.small.dim", null, [notes.join(" · "), nf.scan.ignored
      ? h("button.link.small", { type: "button", on: { click: showIgnored } }, " Show ignored") : null]));
  }
}

/** *New* prefilled with one suggestion: its files, name and type. */
function createOne(s) {
  newItemDialog({ paths: s.files.map(function (f) { return f.path; }), name: s.name, type: s.type });
}

/** *Add to item* (#564): a supplier download into the item of the part saved
 *  from it – check out if needed, upload it in its own folder (tracked, so it
 *  is no longer "new"), check in again if the check-out was taken for this.
 *  A task of the list (upload lane, the item's revision as its scope). */
function addToItem(a) {
  var p = additionPrompt(a), o = a.owner, f = a.file;
  var path = "/items/" + enc(o.item) + "/revisions/" + enc(o.revision);
  dialog(p.title, h("div.stack", null, p.lines.map(function (t) { return h("p", { text: t }); })), [
    { label: "Cancel", onClick: function (d) { d.close(); } },
    { label: p.button, primary: true, submit: true, onClick: function (d) {
      d.close();
      var ref = o.item + "/" + o.revision;
      queueTask({ title: "Add " + f.name + " to " + ref, key: taskKey("add-to-item", f.rel || f.path, o.item, o.revision),
        lane: "upload", scope: revScope(o.item, o.revision), detail: "Uploading …",
        describe: function (tookLock) { return tookLock ? "Added – checked in again" : "Added – your check-out stays"; },
        run: function () { return addToItemWork(o, f, path); } }).then(function () {
        rescanNewFiles();
        refreshWorklistCount();
      }, function (err) {
        if (!isAbort(err)) toast("Could not add " + f.name + ": " + errorText(err), "error", "Adding " + f.name + " to " + ref);
      });
    } }
  ]);
}

/** The work of *Add to item*; resolves with whether it took the check-out
 *  for this (and gave it back). A check-out taken for it is given back when
 *  it fails. */
function addToItemWork(o, f, path) {
  var rev = null, tookLock = false;
  return api("GET", path).then(function (r) {
    rev = r;
    if (rev.checked_out_by && rev.checked_out_by !== state.me.id) {
      throw new Error(o.item + "/" + o.revision + " is checked out by " + (rev.checked_out_by_name || "someone else") + " – ask them to check it in first");
    }
    if (rev.checked_out_by) return null;
    tookLock = true;
    return api("POST", path + "/checkout");
  }).then(function () {
    var folders = {};
    folders[f.name] = f.folder || "";
    return call("upload_files", { item: o.item, code: o.revision, paths: [f.path], comment: "Supplier download added from New on this computer",
      folders: folders, project: f.project, track: true, refuseClash: true });
  }).then(function () {
    return tookLock ? api("POST", "/worklist/checkin-all", { revisions: [rev.id] }) : null;
  }).then(function () {
    // the file is read-only again like the rest of the revision
    return call("workspace_status", { project: o.project || f.project, item: o.item, code: o.revision }).catch(function () {});
  }).then(function () {
    return tookLock;
  }, function (err) {
    // a check-out taken for this is given back
    var undo = tookLock && rev ? api("POST", path + "/cancel-checkout").catch(function () {}) : Promise.resolve();
    return undo.then(function () { throw err; });
  });
}

/** *Create in TeamCraft*: the empty folder becomes a folder of the group on
 *  the server (POST /projects/{code}/folders), listed for everyone. */
function createFolderOnServer(f) {
  api("POST", "/projects/" + enc(f.project) + "/folders", { path: f.folder }).then(function () {
    toast(newFolderText(f).created);
    rescanNewFiles();
    refreshWorklistCount();
  }, function (err) { toast("Could not create the folder " + f.folder + ": " + errorText(err), "error"); });
}

/** A small icon button of a worklist row; its click does not open the row. */
export function rowIcon(path, title, label, act) {
  return h("button.icon.row-icon", { type: "button", title: title, "aria-label": label,
    on: { click: function (ev) { ev.stopPropagation(); act(); } } }, svgIcon(path));
}

/** *Delete*: removes the empty folder from the working folder (only while it
 *  is empty – a folder that got files meanwhile stays). */
function deleteLocalFolder(f) {
  call("new_folder_remove", { rel: f.rel }).then(function () {
    toast("Deleted the empty folder " + f.folder + " from your working folder.");
    rescanNewFiles();
    refreshWorklistCount();
  }, function (err) { toast(errorText(err), "error"); });
}

function ignoreFiles(files) {
  call("new_files_ignore", { rels: files.map(function (f) { return f.rel; }) })
    .then(function () { return rescanNewFiles(); }, function (err) { toast(errorText(err), "error"); });
}

/** The ignored files, each with *Suggest again*. */
function showIgnored() {
  call("new_files_ignored").then(function (keys) {
    var body = h("ul.plain", null, keys.map(function (k) {
      var row = h("li.row", null, [h("span.mono.small", { text: k }),
        h("button.small", { type: "button", on: { click: function () {
          call("new_files_unignore", { rels: [k] }).then(function () { row.remove(); rescanNewFiles(); },
            function (err) { toast(errorText(err), "error"); });
        } } }, "Suggest again")]);
      return row;
    }));
    dialog("Ignored new files", h("div.stack", null, [
      h("p.small.muted", { text: "Files in your working folder the worklist does not suggest as new items." }),
      keys.length ? body : h("p.empty", { text: "None." })
    ]), [{ label: "Close", primary: true, submit: true, onClick: function (d) { d.close(); } }]);
  }, function (err) { toast(errorText(err), "error"); });
}

/**
 * *Create items…*: one item per ticked suggestion, each in its folder. The
 * duplicate checks run for all of them first; a summary says what will be
 * created and what is refused (and why), and only after *Create* is anything
 * uploaded. A refused file can still be created one by one with *New*,
 * where a duplicate name can be confirmed.
 */
function createSuggested(list) {
  if (!list.length) return;
  setStatus("Checking " + list.length + (list.length === 1 ? " suggestion" : " suggestions") + " …");
  // parts first (#561): an assembly created later finds them by name
  planNewItems(creationOrder(list, {})).then(function (plan) {
    setStatus("");
    confirmBatch(plan.planned, plan.refused);
  }).catch(function (err) { setStatus(""); toast(errorText(err), "error"); });
}

function confirmBatch(planned, refused) {
  var text = batchSummary(planned.map(function (j) { return { project: j.group, folder: j.placement.folder }; }), refused);
  dialog("Create items", h("div.stack", null, [
    h("p", { text: text }),
    planned.length ? h("p.small.muted", { text: "Each item gets its model file with the drawings and exports of the same name, stays checked out to you and is not released." }) : null
  ]), [
    { label: "Cancel", onClick: function (d) { d.close(); } },
    { label: "Create", primary: true, submit: true, onClick: function (d) {
      d.close();
      if (planned.length) runBatch(planned);
    } }
  ]);
}

function runBatch(planned) {
  createPlanned(planned).then(function (r) {
    var made = r.made.map(function (m) { return m.rev.item_number + "/" + m.rev.code; })
      .concat(r.partly.map(function (ref) { return ref + " (without files)"; }));
    var failed = r.failed;
    state.newFilesTicked = {};
    var text = made.length + (made.length === 1 ? " item" : " items") + " created" + (made.length ? ": " + made.join(", ") : "") +
      (failed.length ? ". " + failed.length + " failed: " + failed.join("; ") : "") + ".";
    toast(text, failed.length ? "error" : null);
    if (state.view === "home") selectView("home");
    refreshWorklistCount();
    rescanNewFiles();
  });
}

/** Worklist: one line per dependent with the number of changes to check;
 *  the twisty lists them (a click on a source opens it). */
export function dependentNode(g) {
  var key = "dep:" + g.revision_id;
  var open = !!state.expanded[key];
  var n = g.impacts.length;
  var children = h("ul.tree" + (open ? "" : ".hidden"), null, g.impacts.map(function (i) {
    return h("li", null, h("div.node", rowKeys({
      title: g.item_number + " " + relationText(i.relation, i.source_number) + (i.detail ? " (" + i.detail + ")" : "") +
        " – " + i.source_number + "/" + i.source_code + " " + (i.event === "released" ? "was released" : "is obsolete"),
      on: { click: function () { openRevision(i.source_number, i.source_code); } }
    }), [
      h("span.twisty"), h("span.ico.dim", { text: "↳" }),
      h("span.label", null, [h("span.mono", { text: i.source_number + "/" + i.source_code }), " ", h("span.dim", { text: relationShort(i.relation) })]),
      h("span.meta.small.dim", { text: i.event === "released" ? "released" : "obsolete" })
    ]));
  }));
  var twisty = h("button.twisty-btn", {
    type: "button", "aria-expanded": String(open), "aria-label": (open ? "Hide" : "Show") + " the " + n + " changes",
    on: {
      click: function (ev) {
        ev.stopPropagation();
        state.expanded[key] = !state.expanded[key];
        twisty.textContent = state.expanded[key] ? "▾" : "▸";
        twisty.setAttribute("aria-expanded", String(!!state.expanded[key]));
        children.classList.toggle("hidden", !state.expanded[key]);
      }
    }
  }, open ? "▾" : "▸");
  var node = h("div.node.dependent", rowKeys({
    title: g.item_number + "/" + g.revision_code + " " + g.item_name + " – " + n + " change" + (n === 1 ? "" : "s") + " to check",
    on: { click: function () { openRevision(g.item_number, g.revision_code, "references"); } }
  }), [
    twisty, h("span.ico.warn", { text: "△" }),
    h("span.label", null, [h("span.mono", { text: g.item_number + "/" + g.revision_code }), " ", g.item_name]),
    h("span.meta", null, h("span.count-badge", { text: String(n) }))
  ]);
  return h("li", null, [node, children]);
}

export function requestNode(r) {
  var key = "ecr:" + r.number;
  return h("li", null, h("div.node" + (state.active === key ? ".selected" : ""), rowKeys({
    title: r.number + " – " + r.title + (r.due_date ? " · due " + r.due_date : ""),
    on: { click: function () { openRequest(r.number); } }
  }), [
    h("span.twisty"), h("span.ico", { text: "✎" }),
    h("span.label", null, [h("span.mono", { text: r.number }), " ", r.title]),
    h("span.meta", null, badge(r.status))
  ]));
}

export function changeNode(c) {
  var key = "chg:" + c.number;
  return h("li", null, h("div.node" + (state.active === key ? ".selected" : ""), rowKeys({
    title: c.number + " – " + c.title,
    on: { click: function () { openChange(c.number); } }
  }), [
    h("span.twisty"), h("span.ico", { text: "⇄" }),
    h("span.label", null, [h("span.mono", { text: c.number }), " ", c.title]),
    h("span.meta", null, badge(c.status))
  ]));
}

export var CHANGE_FILTERS = [
  { id: "open", label: "Open" }, { id: "draft", label: "Draft" }, { id: "in_review", label: "In Review" },
  { id: "rejected", label: "Rejected" }, { id: "released", label: "Released" }, { id: "all", label: "All" }
];

export function renderChanges(isNewest) {
  var f = state.changesFilter;
  var query = "?limit=500" + ((f === "open" || f === "all") ? "" : "&status=" + enc(f));
  return api("GET", "/changes" + query).then(function (r) {
    if (!isNewest()) return; // another view or filter meanwhile
    var list = Array.isArray(r) ? r : (r.changes || []);
    if (f === "open") list = list.filter(function (c) { return ["draft", "in_review", "rejected"].indexOf(c.status) !== -1; });
    var nav = $("navigator");
    clear(nav);
    nav.appendChild(navHead("Change orders"));
    nav.appendChild(h("div.nav-filter", null, CHANGE_FILTERS.map(function (cf) {
      return h("button.chip" + (cf.id === f ? ".active" : ""), {
        type: "button", on: { click: function () { state.changesFilter = cf.id; selectView("changes"); } }
      }, cf.label);
    })));
    nav.appendChild(list.length ? h("ul.tree", null, list.map(changeNode)) : h("p.empty", { text: "No changes." }));
  });
}

export function renderSearch(isNewest) {
  var nav = $("navigator");
  var q = state.query;
  if (!q) {
    clear(nav);
    nav.appendChild(navHead("Search"));
    nav.appendChild(h("p.hint", { text: "Type into the search field above: item numbers, names, materials, descriptions, file names and text inside STEP/IGES files are searched." }));
    $("search-input").focus();
    return null;
  }
  return api("GET", "/items?q=" + enc(q) + "&limit=200").then(function (r) {
    if (!isNewest()) return; // another view or a newer search meanwhile
    clear(nav);
    state.searchShown = r.items.slice(0, 25).map(function (it) { return it.number; });
    assistantContextChanged();
    nav.appendChild(navHead("Search"));
    nav.appendChild(h("p.small.muted", { text: resultCount(r.total, r.items.length, q) }));
    if (r.items.length) {
      nav.appendChild(h("ul.tree", null, r.items.map(function (it) { return itemNode(it); })));
    } else if (r.similar && r.similar.length) {
      // nothing found: items with a similar number or name – a typing error (#583)
      nav.appendChild(h("p.empty", { text: "Nothing found. Did you mean one of these?" }));
      nav.appendChild(h("ul.tree", { "aria-label": "Items with a similar number or name" },
        r.similar.map(function (it) { return itemNode(it); })));
    } else {
      nav.appendChild(h("p.empty", { text: "Nothing found." }));
    }
  });
}

// ---------------------------------------------------------------- structure view

var MODE_KEY = "teamcraft.navigator.mode";

/** Files (folders and files), All items (flat list) or Structure; remembered per computer. */
export function navMode() {
  if (!state.navMode) {
    try { state.navMode = normalizeMode(window.localStorage.getItem(MODE_KEY)); } catch (e) { state.navMode = normalizeMode(null); }
  }
  return state.navMode;
}

/** Switches the mode; `opts.remember === false` switches it for this run
 *  only and keeps the stored choice (Getting started, #422). */
export function setNavMode(mode, opts) {
  state.navMode = normalizeMode(mode);
  if (!opts || opts.remember !== false) {
    try { window.localStorage.setItem(MODE_KEY, state.navMode); } catch (e) { /* not remembered */ }
  }
  if (state.view === "home") selectView("home");
}

/** The toggle in the head of the project list. */
function modeToggle() {
  var mode = navMode();
  var modes = [
    ["files", "Files", "The folders and files of the group, as in its working folder"],
    ["all", "All items", "Every item of the group in one list"],
    ["structure", "Structure", "Assemblies with their parts; parts used nowhere else at the top"]
  ];
  return h("div.nav-filter", null, modes.map(function (m) {
    return h("button.chip" + (m[0] === mode ? ".active" : ""), {
      type: "button", title: m[2],
      "aria-pressed": String(m[0] === mode), on: { click: function () { setNavMode(m[0]); } }
    }, m[1]);
  }));
}

/** Redraws the project list after a lock changed: every row of a shared part
 *  shows the new state at once. */
export function refreshStructure() {
  if (state.view === "home" && navMode() === "structure") selectView("home");
}

function structureRule() {
  return state.structureRule === "released" ? "released" : "latest";
}

/** The top-level items of a group (no BOM line of the group uses them):
 *  `{nodes, total}` – the Structure view and Getting started's assemblies. */
export function fetchStructureRoots(code) {
  return api("GET", "/projects/" + enc(code) + "/structure?limit=500").then(rootNodes);
}

/** Top-level items of a group; every assembly expands into its parts. */
function loadStructureRoots(p, ul, count) {
  return fetchStructureRoots(p.code).then(function (top) {
    clear(ul);
    count.textContent = String(top.total);
    if (!top.nodes.length) {
      ul.appendChild(emptyHint(emptyGroupHint(canEditProject(p.id), canEdit()), { project: p.code, tag: "li" }));
      return;
    }
    top.nodes.forEach(function (n) { ul.appendChild(structureNode(n, "grp:" + p.code)); });
    var cut = cutLevel(top.nodes, top.total, true);
    if (cut.hidden) ul.appendChild(h("li.empty", { text: "… and " + cut.hidden + " more – use the search or All items" }));
  }, function (err) {
    clear(ul);
    ul.appendChild(errorNotice("li.notice.error", errorText(err), "Loading the structure of " + p.code, [["group", p.code], ["view", "structure"], ["rule", structureRule()]],
      { retry: function () { loadProjectItems(p, ul, count); } }));
  });
}

/** One line of the structure view (a BOM line below an assembly, or a top-level item). */
export function structureNode(n, parentKey) {
  var d = describeNode(n, structureRule());
  var key = pathKey(parentKey, n.item_number || ("line" + n.find_number));
  var open = d.expandable && !!state.expanded[key];
  var children = h("ul.tree" + (open ? "" : ".hidden"));
  var twisty = d.expandable ? h("button.twisty-btn", {
    type: "button", "aria-expanded": String(open), "aria-label": (open ? "Hide" : "Show") + " the parts of " + d.label,
    on: { click: function (ev) {
      ev.stopPropagation();
      state.expanded[key] = !state.expanded[key];
      twisty.textContent = state.expanded[key] ? "▾" : "▸";
      twisty.setAttribute("aria-expanded", String(!!state.expanded[key]));
      children.classList.toggle("hidden", !state.expanded[key]);
      if (state.expanded[key]) loadStructureChildren(n, key, children, false);
    } }
  }, open ? "▾" : "▸") : h("span.twisty");
  var meta = [];
  var qty = quantityText(n);
  if (qty) meta.push(h("span.dim", { text: qty }));
  if (n.code) meta.push(badge(n.state));
  if (n.checked_out_by_name) {
    var mine = isMineLock(n, state.me);
    meta.push(h("span.lock-owner", { title: "Checked out by " + n.checked_out_by_name }, [lockIcon(mine), " " + n.checked_out_by_name]));
  }
  var usage = usageBadge(n);
  if (usage) {
    meta.push(h("button.link.small", {
      type: "button", title: "Used in " + n.used_in + " assemblies – open the Where used tab",
      on: { click: function (ev) { ev.stopPropagation(); openRevision(n.item_number, n.code, "whereused"); } }
    }, usage));
  }
  var node = h("div.node" + checkedOutClass(n) + (state.active === "rev:" + n.item_number + ":" + n.code ? ".selected" : "") + (d.kind === "restricted" ? ".restricted" : ""), (d.openable ? rowKeys : Object)({
    title: d.openable ? n.item_number + "/" + n.code + " – " + n.name : d.placeholder,
    "data-item": n.item_number || "",
    "data-rev": d.openable && n.code ? n.code : null,
    on: { click: function () {
      if (!d.openable) return;
      markTwins(n.item_number);
      openRevision(n.item_number, n.code);
    } }
  }), [
    twisty, thumbIco(n.item_type ? typeIcon(n.item_type) : "•", n),
    d.kind === "revision"
      ? h("span.label", null, [h("span.mono", { text: d.label }), " ", n.name])
      : h("span.label.dim", { text: d.kind === "restricted" ? d.placeholder : d.label + " – " + d.placeholder }),
    h("span.meta", null, meta)
  ]);
  if (open) loadStructureChildren(n, key, children, false);
  return h("li", null, [node, children]);
}

/** Highlights the other appearances of a shared part in the expanded tree. */
function markTwins(number) {
  document.querySelectorAll("#navigator .node.twin").forEach(function (el) { el.classList.remove("twin"); });
  document.querySelectorAll("#navigator .node[data-item]").forEach(function (el) {
    if (el.getAttribute("data-item") === number) el.classList.add("twin");
  });
}

/** The parts of an assembly, one level, loaded when it is expanded. */
function loadStructureChildren(n, key, ul, showAll) {
  clear(ul);
  // *show all*: a live update would cut it back (refreshHome)
  if (showAll) ul.setAttribute("data-paged", ""); else ul.removeAttribute("data-paged");
  ul.appendChild(h("li.loading", { text: "Loading" }));
  return api("GET", "/items/" + enc(n.item_number) + "/revisions/" + enc(n.code) + "/structure?rule=" + structureRule()).then(function (r) {
    clear(ul);
    var cut = cutLevel(r.nodes, r.total, showAll);
    if (!r.nodes.length) {
      ul.appendChild(h("li.empty", { text: "No BOM lines." }));
      return;
    }
    cut.shown.forEach(function (c) { ul.appendChild(structureNode(c, key)); });
    if (cut.hidden) {
      ul.appendChild(h("li", null, h("button.link.small", { type: "button", on: { click: function () { loadStructureChildren(n, key, ul, true); } } },
        "show all " + r.total + " lines")));
    }
  }, function (err) {
    clear(ul);
    ul.appendChild(errorNotice("li.notice.error", errorText(err), "Loading the BOM of " + n.item_number + "/" + n.code,
      [["item", n.item_number], ["revision", n.code], ["rule", structureRule()]],
      { retry: function () { loadStructureChildren(n, key, ul, showAll); } }));
  });
}
