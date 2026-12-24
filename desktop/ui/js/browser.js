// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – Files view of Home: the folders and files of the active
// project group, one folder at a time (GET /projects/{code}/files), so a big
// group is never loaded as a whole. The rules are in files-view.js.
// Part of the desktop UI (ES modules, no build step; js/main.js starts it).

import { ICONS, api, badge, clear, enc, errorNotice, errorText, h, lockIcon, state, svgIcon, toast } from "./core.js";
import { openMoveDialog } from "./move-dialog.js";
import { label } from "/static/shared/js/format.js";
import { emptyHint, typeIcon } from "./navigator.js";
import { emptyGroupHint } from "./empty-rules.js";
import { openRevision } from "./revision.js";
import { canEdit, canEditProject } from "./shell.js";
import { newItemDialog } from "./dialogs.js";
import { thumbIco } from "./list-thumbs.js";
import { archivedClass, checkedOutClass, countText, entryIconType, entryName, entryRevision, entryTitle, favouritePath, favouriteSuggestions, folderKey, groupTotal, isMineLock, mergeEntries, parentFolder, relockedEntry, remaining, sortEntries, sortFolders } from "./files-view.js";

/** Entries asked for per request (the server's maximum). */
var PAGE = 500;

/** The folder one works in, per group: *New* (Ctrl/Cmd+N) starts there. */
function remember(p, path) {
  if (!state.filesFolder) state.filesFolder = {};
  state.filesFolder[p.code] = path || "";
}

/** A row that opens with a click, Enter or Space. */
function row(spec, attrs, children, onOpen) {
  attrs.tabindex = "0";
  attrs.on = {
    click: onOpen,
    keydown: function (e) {
      if (e.target !== el || (e.key !== "Enter" && e.key !== " ")) return;
      e.preventDefault();
      onOpen();
    }
  };
  var el = h(spec, attrs, children);
  return el;
}

function fetchLevel(p, path, offset, opts) {
  return api("GET", "/projects/" + enc(p.code) + "/files?folder=" + enc(path) + "&limit=" + PAGE + "&offset=" + offset +
    (opts.archived ? "&archived=include" : ""));
}

// ------------------------------------------------ archived items (#652)

/** The switch *Show archived items*: `on` – whether it is on, `may` – the
 *  groups (by code) in which the server lets the user show them. Kept for
 *  the running session only and for one user: off after every start. */
var archivedShown = { user: null, on: false, may: {} };

function archivedMemory() {
  var user = state.me ? state.me.id : null;
  if (archivedShown.user !== user) archivedShown = { user: user, on: false, may: {} };
  return archivedShown;
}

/** Whether Files asks for the archived items too; the server lists them
 *  only for managers of the group and administrators. */
export function archivedWanted() {
  return archivedMemory().on;
}

/** The switch *Show archived items* for project group `p`; hidden until the
 *  server says that the user may show them there (renderFiles). `redraw`
 *  draws Home again. */
export function archivedSwitch(p, redraw) {
  var memory = archivedMemory();
  var box = h("input", { type: "checkbox", checked: memory.on, on: { change: function () {
    archivedMemory().on = box.checked;
    redraw();
    // drawn anew: the keyboard stays on the switch
    var again = document.querySelector("#navigator .archived-switch input");
    if (again) again.focus();
  } } });
  return h("label.check.small.archived-switch" + (memory.may[p.code] ? "" : ".hidden"), {
    title: "Also list the archived items of " + p.code + ", greyed out and read-only – only its managers and administrators can show them"
  }, [box, "Show archived items"]);
}

/**
 * Draws the files of project group `p` into the list `ul`.
 * `opts.sort` is the order of the files (files-view.js sortEntries),
 * `opts.count` the element that gets the number of rows of the group, and
 * `opts.olderServer()` draws the list for a server that does not know the
 * file browser yet. `opts.archived` asks for the archived items too, and
 * `opts.archivedSwitch` is their switch, shown when the user may use it.
 *
 * The favourite folder (issue #352): `opts.favourite` is the group's
 * favourite folder (`""` = none), `opts.atTop` shows the top of the group
 * although it has one, `opts.bar` is the element above the list for the
 * banner or the suggestion, and `opts.actions` = `{ favour(path),
 * showTop(on), decline() }` changes them (each draws Home again);
 * without `opts.actions` there are no stars.
 */
export function renderFiles(p, ul, opts) {
  var root = opts.favourite && !opts.atTop ? opts.favourite : "";
  // the files picked for *Move to…* belong to one group
  if (picked.code !== p.code) picked = { code: p.code, files: {} };
  opts.topList = ul;
  drawPickBar(p, opts);
  clear(ul);
  ul.appendChild(h("li.loading", { text: "Loading" }));
  // the banner is up before the list: a folder that cannot be listed can
  // still be left
  drawBar(p, opts, null);
  return fetchLevel(p, root, 0, opts).then(function (level) {
    archivedMemory().may[p.code] = !!level.can_show_archived;
    if (opts.archivedSwitch) opts.archivedSwitch.classList.toggle("hidden", !level.can_show_archived);
    if (opts.count) opts.count.textContent = String(groupTotal(level));
    drawBar(p, opts, level);
    // an empty group names the next step by role (#423)
    drawLevel(p, root, ul, level, opts, root ? "The favourite folder has no files." : function () {
      return emptyHint(emptyGroupHint(canEditProject(p.id), canEdit()), { project: p.code, tag: "li" });
    });
  }, function (err) {
    if (err && err.status === 404 && opts.olderServer) {
      if (opts.bar) clear(opts.bar);
      return opts.olderServer();
    }
    clear(ul);
    ul.appendChild(errorNotice("li.notice.error", errorText(err), "Loading the files of " + p.code, [["group", p.code], ["folder", root || "(top)"]]));
  });
}

/**
 * Above the list: in the favourite folder a banner in the accent colour
 * (where it is, the way to the whole group, removing it); at the top of a
 * group with a favourite the way back to it; else, once the top is loaded,
 * the folders with an Inventor project file as suggestions.
 */
function drawBar(p, opts, level) {
  var bar = opts.bar, act = opts.actions;
  if (!bar) return;
  clear(bar);
  bar.className = "home-root";
  if (!act) return;
  if (opts.favourite && !opts.atTop) {
    // one line: ★ path … [Whole group] [Remove favourite]; what the star means
    // is in the tooltip and for screen readers
    var where = favouritePath(p.code, opts.favourite);
    bar.className = "home-root on";
    bar.setAttribute("role", "note");
    bar.setAttribute("title", "Favourite folder – not the top of the group: " + where);
    bar.appendChild(h("span.home-root-star", { "aria-hidden": "true", text: "★" }));
    bar.appendChild(h("span.visually-hidden", { text: "Favourite folder – not the top of the group: " }));
    // the last folder always shows; the way there gives way with "…"
    var cut = where.lastIndexOf(" / ");
    bar.appendChild(h("span.home-root-path", null, cut < 0 ? h("span.home-root-leaf", { text: where }) : [
      h("span.home-root-via", { text: where.slice(0, cut + 3) }),
      h("span.home-root-leaf", { text: where.slice(cut + 3) })
    ]));
    bar.appendChild(h("button.small", { type: "button", title: "Show the top of " + p.code + " – the favourite stays", on: { click: function () { act.showTop(true); } } }, "Whole group"));
    bar.appendChild(h("button.small.ghost", { type: "button", title: "Home starts at the top of the group again", on: { click: function () { act.favour(""); } } }, "Remove favourite"));
    return;
  }
  bar.removeAttribute("role");
  bar.removeAttribute("title");
  if (opts.favourite) {
    bar.appendChild(h("button.link.small.home-root-back", {
      type: "button", title: "Back to the favourite folder " + favouritePath(p.code, opts.favourite),
      on: { click: function () { act.showTop(false); } }
    }, [h("span.home-root-star", { "aria-hidden": "true", text: "★" }), "Back to the favourite folder"]));
    return;
  }
  var suggested = favouriteSuggestions(level, opts.favourite, opts.declined);
  if (!suggested.length) return;
  bar.className = "home-root hint";
  bar.appendChild(h("p", { text: suggested.length === 1
    ? "The Inventor project file of this group is in " + suggested[0] + ". Start Files in that folder?"
    : "This group has Inventor project files in several folders. Start Files in one of them?" }));
  bar.appendChild(h("div.row", null, suggested.map(function (path) {
    return h("button.small", { type: "button", title: "Make " + path + " the favourite folder: Home starts there (on this computer)",
      on: { click: function () { act.favour(path); } } }, suggested.length === 1 ? "Start there" : path);
  }).concat([h("button.small.ghost", { type: "button", title: "Do not suggest it again; a folder's ☆ still makes it the favourite",
    on: { click: function () { act.decline(); } } }, "No, thanks")])));
}

/** Loads one folder into `ul`. */
function loadFolder(p, path, ul, opts) {
  clear(ul);
  ul.removeAttribute("data-paged");
  ul.appendChild(h("li.loading", { text: "Loading" }));
  return fetchLevel(p, path, 0, opts).then(function (level) {
    drawLevel(p, path, ul, level, opts, "This folder is empty.");
  }, function (err) {
    clear(ul);
    ul.appendChild(errorNotice("li.notice.error", errorText(err), "Loading the folder " + path + " of " + p.code, [["group", p.code], ["folder", path]]));
  });
}

function drawLevel(p, path, ul, level, opts, emptyText) {
  var loaded = level.entries || [];
  var total = level.total || loaded.length;
  var loading = false;
  function more() {
    // a second click while the page is on its way would load it twice – and
    // the page that brings nothing new ends the list
    if (loading) return;
    loading = true;
    fetchLevel(p, path, loaded.length, opts).then(function (next) {
      loading = false;
      var before = loaded.length;
      loaded = mergeEntries(loaded, next.entries);
      // nothing new came: the list shrank meanwhile, there is no more
      if (loaded.length === before) total = loaded.length;
      // a live update would cut it back to the first page (navigator.js refreshHome)
      ul.setAttribute("data-paged", "");
      paint();
    }, function (err) { loading = false; toast(errorText(err), "error"); });
  }
  function paint() {
    clear(ul);
    var folders = sortFolders(level.folders);
    var entries = sortEntries(loaded, opts.sort);
    if (!folders.length && !entries.length) {
      ul.appendChild(typeof emptyText === "function" ? emptyText() : h("li.empty", { text: emptyText }));
      return;
    }
    folders.forEach(function (f) { ul.appendChild(folderNode(p, f, opts)); });
    var files = entries.filter(function (e) { return e.filename; });
    var loose = entries.filter(function (e) { return !e.filename; });
    files.forEach(function (e) { ul.appendChild(entryNode(p, path, e, opts)); });
    if (loose.length) {
      ul.appendChild(h("li.tree-sep", { text: "Items without files" }));
      loose.forEach(function (e) { ul.appendChild(entryNode(p, path, e, opts)); });
    }
    var rest = remaining(total, loaded.length);
    if (rest) {
      ul.appendChild(h("li", null, h("button.link.small", { type: "button", on: { click: more } },
        "show " + Math.min(rest, PAGE) + " more of " + total)));
    }
  }
  paint();
}

/** The star of a folder row: makes it the favourite folder, or (filled, on
 *  the favourite) removes it. */
function favouriteButton(f, opts) {
  if (!opts.actions) return null;
  var on = f.path === opts.favourite;
  var text = on ? "Remove the favourite folder " + f.path : "Make " + f.path + " the favourite folder: Home starts there";
  return h("button.fav" + (on ? ".on" : ""), {
    type: "button", title: text, "aria-label": text, "aria-pressed": String(on),
    on: { click: function (ev) { ev.stopPropagation(); opts.actions.favour(on ? "" : f.path); } }
  }, on ? "★" : "☆");
}

/** A folder: expands into its own level when opened. */
function folderNode(p, f, opts) {
  var key = folderKey(p.code, f.path);
  var open = !!state.expanded[key];
  var children = h("ul.tree" + (open ? "" : ".hidden"));
  var twisty = h("span.twisty", { text: open ? "▾" : "▸" });
  // New item here: the dialog starts with this group and folder
  var here = canEdit() && p.active && canEditProject(p.id) ? h("button.icon.folder-new", {
    type: "button", title: "New item in " + f.path, "aria-label": "New item in " + f.path,
    on: { click: function (ev) {
      ev.stopPropagation();
      remember(p, f.path);
      newItemDialog({ project: p.code, folder: f.path });
    } }
  }, svgIcon(ICONS.plus)) : null;
  var node = row("div.node.folder", {
    title: f.path + " – " + countText(f.files, "file", "files"), "aria-expanded": String(open), "data-folder": f.path
  }, [
    twisty, h("span.ico", null, svgIcon(ICONS.folder)),
    h("span.label", null, h("strong", { text: f.name })),
    h("span.meta", null, [here, favouriteButton(f, opts), h("span.count", { text: String(f.files) })])
  ], function () {
    open = state.expanded[key] = !state.expanded[key];
    remember(p, open ? f.path : parentFolder(f.path));
    twisty.textContent = open ? "▾" : "▸";
    node.setAttribute("aria-expanded", String(open));
    children.classList.toggle("hidden", !open);
    if (open) loadFolder(p, f.path, children, opts);
  });
  if (open) loadFolder(p, f.path, children, opts);
  return h("li", null, [node, children]);
}

/** A file (or an item without files) of the folder `path`: the name first,
 *  the revision dimmed after it – like the rows of All items (navigator.js
 *  itemNode). */
function entryNode(p, path, e, opts) {
  var key = "rev:" + e.item_number + ":" + e.code;
  // no Move to… while anybody – the user included – has it checked out
  // (services::moves): one's own files are moved in the working folder; an
  // archived item is read-only until it is restored
  var movable = !!e.file_id && !e.archived_at && !e.checked_out_by && !e.checked_out_by_name && canEdit() && p.active && canEditProject(p.id);
  var file = movable ? { file_id: e.file_id, filename: e.filename, folder: path } : null;
  var meta = [];
  // archived: that mark alone, the state is in the tooltip
  if (e.archived_at) meta.push(h("span.badge.badge-archived", { text: "archived" }));
  else if (e.state) meta.push(badge(e.state));
  if (e.checked_out_by_name) meta.push(lockOwner(e.checked_out_by_name, isMineLock(e, state.me)));
  // Move to…: this file, or all picked files when it is one of them
  if (movable) {
    meta.push(h("button.icon.row-icon.row-move", {
      type: "button", title: "Move to… – " + e.filename + " (Ctrl/Cmd+click picks several files)",
      "aria-label": "Move " + e.filename + " to another folder",
      on: { click: function (ev) {
        ev.stopPropagation();
        moveFiles(p, picked.files[e.file_id] ? pickedFiles() : [file], opts);
      } }
    }, svgIcon(ICONS.folderMove)));
  }
  var node = row("div.node.file" + checkedOutClass(e) + archivedClass(e) + (state.active === key ? ".selected" : "") +
    (movable && picked.files[e.file_id] ? ".picked" : ""), {
    title: entryTitle(e, label), "data-item": e.item_number, "data-rev": e.code, "data-file": e.file_id || ""
  }, [
    h("span.twisty"), thumbIco(typeIcon(entryIconType(e)), e),
    h("span.label", null, [h("span.fname", { text: entryName(e) }), h("span.dim.mono", { text: " " + entryRevision(e) })]),
    h("span.meta", null, meta)
  ], function (ev) {
    // Ctrl/Cmd+click picks the file for Move to… instead of opening it –
    // not once somebody checked it out meanwhile (markLock)
    if (movable && !node.classList.contains("checked-out") && ev && (ev.ctrlKey || ev.metaKey)) {
      if (picked.files[e.file_id]) delete picked.files[e.file_id];
      else picked.files[e.file_id] = file;
      node.classList.toggle("picked", !!picked.files[e.file_id]);
      node.setAttribute("aria-selected", String(!!picked.files[e.file_id]));
      drawPickBar(p, opts);
      return;
    }
    remember(p, path);
    openRevision(e.item_number, e.code);
  });
  // markLock rebuilds the tooltip from it when the lock changes in place
  node._entry = e;
  return h("li", null, node);
}

/** The files picked for *Move to…* (Ctrl/Cmd+click), of the group `code`:
 *  file id → `{file_id, filename, folder}`. */
var picked = { code: "", files: {} };

function pickedFiles() {
  return Object.keys(picked.files).map(function (k) { return picked.files[k]; });
}

/** The bar above the list while files are picked: how many, *Move to…*,
 *  *Clear*. */
export function drawPickBar(p, opts) {
  var ul = opts.topList;
  if (!ul || !ul.parentNode) return;
  var bar = ul.previousElementSibling;
  if (!bar || !bar.classList.contains("pick-bar")) {
    bar = h("div.pick-bar", { role: "toolbar", "aria-label": "Picked files" });
    ul.parentNode.insertBefore(bar, ul);
  }
  clear(bar);
  var list = pickedFiles();
  bar.classList.toggle("hidden", !list.length);
  if (!list.length) return;
  bar.appendChild(h("span.pick-count", { text: countText(list.length, "file", "files") + " picked" }));
  bar.appendChild(h("button.small", {
    type: "button", title: "Move the picked files to another folder of " + p.code,
    on: { click: function () { moveFiles(p, pickedFiles(), opts); } }
  }, [svgIcon(ICONS.folderMove), "Move to…"]));
  bar.appendChild(h("button.small.ghost", { type: "button", on: { click: function () {
    picked.files = {};
    Array.prototype.forEach.call(document.querySelectorAll("#navigator .node.file.picked"), function (n) {
      n.classList.remove("picked");
      n.removeAttribute("aria-selected");
    });
    drawPickBar(p, opts);
  } } }, "Clear"));
}

/** Opens *Move to…*; after the move (and after Undo) the picks are cleared
 *  and Home is drawn again. */
function moveFiles(p, files, opts) {
  openMoveDialog(p.code, files, { done: function () {
    picked.files = {};
    if (opts.reload) opts.reload();
    else if (opts.topList) renderFiles(p, opts.topList, opts);
  } });
}

/** The lock marker of a row, held by `name` (a display name); `mine`: by the user. */
function lockOwner(name, mine) {
  return h("span.lock-owner", { title: "Checked out by " + (mine ? "you" : name) }, lockIcon(mine));
}

/**
 * Marks the rows of revision `item`/`code` in the navigator again, in place:
 * checked out by `holder` (a display name, user id `holderId`) or by nobody
 * (null). Called when the user's own check-outs changed (shell.js
 * fetchWorklist, #451) or a lock was released (workspace.js), so Home shows
 * the colour, the marker and the tooltip at once – without drawing the list
 * again, which would lose the scroll position and the open folders.
 */
export function markLock(item, code, holder, holderId) {
  var now = Date.now();
  recentMarks = recentMarks.filter(function (m) { return now - m.at < RECENT_MARK_MS; });
  recentMarks.push({ at: now, item: item, code: code, holder: holder, holderId: holderId });
  paintLock(item, code, holder, holderId);
}

/** The marks of the last while: a list asked for before them does not know them. */
var recentMarks = [];
var RECENT_MARK_MS = 30000;

/** The rows on the page now were asked for at `since` (navigator.js
 *  refreshHome): marks again what `markLock` marked and the user picked after
 *  that. */
export function remarkRows(since) {
  if (pickedFiles().length) {
    Array.prototype.forEach.call(document.querySelectorAll("#navigator .node.file[data-file]"), function (node) {
      if (!node.dataset.file || !picked.files[node.dataset.file]) return;
      node.classList.add("picked");
      node.setAttribute("aria-selected", "true");
    });
  }
  recentMarks.forEach(function (m) { if (m.at >= since) paintLock(m.item, m.code, m.holder, m.holderId); });
}

function paintLock(item, code, holder, holderId) {
  var rows = document.querySelectorAll("#navigator .node.file[data-item][data-rev]");
  Array.prototype.forEach.call(rows, function (node) {
    if (node.dataset.item !== item || node.dataset.rev !== code) return;
    node.classList.toggle("checked-out", !!holder);
    var e = relockedEntry(node._entry || { item_number: item, code: code }, holder, holderId);
    if (node._entry) {
      node._entry = e;
      node.title = entryTitle(e, label);
    }
    var meta = node.querySelector(".meta");
    if (!meta) return;
    var old = meta.querySelector(".lock-owner");
    if (old) old.remove();
    if (holder) meta.appendChild(lockOwner(holder, isMineLock(e, state.me)));
    // checked out now (also by somebody else, live feed #603): no Move to…
    // for it any more (services::moves refuses it); a release shows the
    // button again when the folder is drawn anew
    if (holder) {
      var move = meta.querySelector(".row-move");
      if (move) move.remove();
      if (node.dataset.file && picked.files[node.dataset.file]) {
        delete picked.files[node.dataset.file];
        node.classList.remove("picked");
        node.setAttribute("aria-selected", "false");
      }
    }
  });
}
