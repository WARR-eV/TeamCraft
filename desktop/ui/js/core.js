// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – Helpers: constants, state, DOM and server calls, dialogs, labels.
// Part of the desktop UI (ES modules, no build step; js/main.js starts it).

import { showConnect } from "./connect.js";
import { agent } from "./agent.js";
import { projectItems } from "./group-sync.js";
import { label } from "/static/shared/js/format.js";
import { errorMessage } from "/static/shared/js/i18n.js";
import { failureOf, recentErrorsAfter } from "./report-inputs.js";
import { isAbort } from "./task-rules.js";
import { oneAtATime } from "./submit-rules.js";
import { GUARDED, keyGuard } from "./key-guard-rules.js";
import { mountDialog } from "./cad-queue-rules.js";
import { countsAsTyped, dismissStep } from "./dialog-rules.js";
import { sameSignIn } from "./connect-rules.js";

export var TAURI = window.__TAURI__;
export var invoke = TAURI.core.invoke;

// Keep in sync with SKINS in src/domain.rs (a server unit test checks it).
export var SKINS = [
  { id: "teamcraft", name: "TeamCraft", logo: "logos/TeamCraft_Icon.svg", description: "Follows your system: light or dark" },
  { id: "teamcraft-day", name: "TeamCraft Light", logo: "logos/TeamCraft_Icon.svg", description: "House style, light" },
  { id: "teamcraft-night", name: "TeamCraft Dark", logo: "logos/TeamCraft_Icon.svg", description: "House style, dark" },
  { id: "arch", name: "Arch", logo: "logos/TeamCraft_Icon.svg", description: "Blueprint grid" },
  { id: "cachyos", name: "CachyOS", logo: "logos/TeamCraft_Icon.svg", description: "Teal dot matrix" },
  { id: "endeavouros", name: "EndeavourOS", logo: "logos/TeamCraft_Icon.svg", description: "Purple sunset" },
  { id: "kde", name: "KDE", logo: "logos/TeamCraft_Icon.svg", description: "Breeze dark" },
  { id: "kubuntu", name: "Kubuntu", logo: "logos/TeamCraft_Icon.svg", description: "Blue rings" },
  { id: "opensuse", name: "openSUSE", logo: "logos/TeamCraft_Icon.svg", description: "Chameleon scales" },
  { id: "ubuntu", name: "Ubuntu", logo: "logos/TeamCraft_Icon.svg", description: "Circle of friends" }
];

export var ITEM_TYPES = [
  { value: "part", label: "Part" },
  { value: "assembly", label: "Assembly" },
  { value: "document", label: "Document" },
  { value: "software", label: "Software" },
  { value: "simulation", label: "Simulation" },
  { value: "as_built", label: "As-built" }
];

export var state = {
  session: null,
  me: null,
  projects: [],
  view: "home",
  expanded: {},
  projectItems: {},
  changesFilter: "open",
  query: "",
  tabs: [],
  active: null,
  worklist: null,
  viewer: null,
  drawing: null,
  zoom: 1,
  update: null, // the newer release the status bar tells about: {version, current}
  tokenFileWarned: false, // the "no keychain" warning shows once per start
  signedInAtStart: null // the app started signed in (false: the user signs in now – the first-start wizard, onboarding.js)
};

// ======================================================================
// Helpers
// ======================================================================

export function $(id) { return document.getElementById(id); }

export function clear(el) { while (el.firstChild) el.removeChild(el.firstChild); }

/** h("tag.class", {attrs}, children) – text children become text nodes. */
export function h(spec, attrs, children) {
  var parts = spec.split(".");
  var el = document.createElement(parts[0] || "div");
  if (parts.length > 1) el.className = parts.slice(1).join(" ");
  if (attrs) {
    Object.keys(attrs).forEach(function (k) {
      var v = attrs[k];
      if (v === null || v === undefined || v === false) return;
      if (k === "on") {
        Object.keys(v).forEach(function (ev) { el.addEventListener(ev, v[ev]); });
      } else if (k === "text") {
        el.textContent = v;
      } else if (k === "class") {
        el.className = (el.className ? el.className + " " : "") + v;
      } else if (k === "value") {
        el.value = v;
      } else if (k === "checked" || k === "disabled" || k === "selected") {
        el[k] = !!v;
      } else {
        el.setAttribute(k, v === true ? "" : String(v));
      }
    });
  }
  append(el, children);
  return el;
}

/**
 * The attributes of a row that opens something with a click, for the keyboard
 * as well: Tab reaches it (then Shift+F10 opens its menu, item-menu.js),
 * Enter or Space do what the click does. Keys pressed in a button or field
 * inside the row stay there. `open` (optional) is called instead of a click.
 */
export function rowKeys(attrs, open) {
  attrs.tabindex = "0";
  attrs.on = Object.assign({}, attrs.on, {
    keydown: function (e) {
      if (e.target !== e.currentTarget || (e.key !== "Enter" && e.key !== " ")) return;
      e.preventDefault();
      if (open) open(); else e.currentTarget.click();
    }
  });
  return attrs;
}

export function append(el, children) {
  if (children === null || children === undefined || children === false) return;
  if (!Array.isArray(children)) children = [children];
  children.forEach(function (c) {
    if (c === null || c === undefined || c === false) return;
    if (Array.isArray(c)) append(el, c);
    else el.appendChild(typeof c === "string" || typeof c === "number" ? document.createTextNode(String(c)) : c);
  });
}

export function svgIcon(path) {
  var ns = "http://www.w3.org/2000/svg";
  var svg = document.createElementNS(ns, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  path.split("|").forEach(function (d) {
    var p = document.createElementNS(ns, "path");
    p.setAttribute("d", d);
    svg.appendChild(p);
  });
  return svg;
}

export var ICONS = {
  checkout: "M7 11V7a5 5 0 0 1 10 0v4|M5 11h14v10H5z",
  // open in the CAD program: a box with an arrow out of it
  launch: "M14 4h6v6|M20 4l-9 9|M18 14v6H4V6h6",
  // check in: up out of the working folder (a tray) to the server – never
  // the download arrow of Get (#409)
  checkin: "M12 16V4|M7 9l5-5 5 5|M4 14v6h16v-6",
  // park: up to the server, the lock stays
  upload: "M12 20V8|M7 13l5-5 5 5|M5 3h14",
  cancel: "M6 6l12 12|M18 6L6 18",
  // an empty folder of this computer: create it in TeamCraft (a folder with a
  // plus) or delete it here (a bin)
  folderAdd: "M3 7h6l2 2h10v10H3z|M12 11.5v5|M9.5 14h5",
  // Move to… (a folder with an arrow into it)
  folderMove: "M3 7h6l2 2h10v10H3z|M8.5 14h7|M13 11.5l2.5 2.5-2.5 2.5",
  trash: "M4 7h16|M9 7V4h6v3|M6 7l1 13h10l1-13|M10 11v5|M14 11v5",
  revise: "M4 12a8 8 0 0 1 14-5.3L20 9|M20 4v5h-5|M20 12a8 8 0 0 1-14 5.3L4 15|M4 20v-5h5",
  folder: "M3 7h6l2 2h10v10H3z",
  download: "M12 4v11|M7 10l5 5 5-5|M5 20h14",
  "package": "M3 7.5l9-4.5 9 4.5v9l-9 4.5-9-4.5z|M3 7.5l9 4.5 9-4.5|M12 12v9",
  cube: "M12 3l8 4.5v9L12 21l-8-4.5v-9z|M4 7.5l8 4.5 8-4.5|M12 12v9",
  chevron: "M6 9l6 6 6-6",
  approve: "M5 12.5l4.5 4.5L19 7.5",
  web: "M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18|M3 12h18|M12 3c3 3.5 3 14.5 0 18|M12 3c-3 3.5-3 14.5 0 18",
  refresh: "M20 11a8 8 0 1 0-2.3 5.7|M20 4v7h-7",
  plus: "M12 5v14|M5 12h14",
  edit: "M4 20h4L19 9l-4-4L4 16z",
  // changed on this computer (Local changes): an open-end wrench
  wrench: "M15.5 3.5V7.5L16.5 8.5H20.5A5 5 0 0 1 12.2 12.3L5.5 19A1.6 1.6 0 0 1 3.2 16.7L10.6 9.6A5 5 0 0 1 15.5 3.5Z",
  // discard my changes (back to the server version): an arrow turning back
  undo: "M9 14L4 9l5-5|M4 9h10.5a5.5 5.5 0 0 1 0 11H11",
  // a warning that needs the user (changed without a check-out): a triangle with "!"
  warning: "M12 3.5L21.5 20H2.5Z|M12 9.5v5|M12 17.2v.1",
  obsolete: "M5 5l14 14|M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18",
  release: "M5 21V4|M5 4h12l-2.5 4 2.5 4H5",
  eye: "M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7S2 12 2 12z|M12 9a3 3 0 1 0 0 6a3 3 0 1 0 0-6",
  request: "M4 4h16v12H9l-5 4z|M12 7v4|M12 13.5v.5",
  agent: "M12 3l1.8 5.2L19 10l-5.2 1.8L12 17l-1.8-5.2L5 10l5.2-1.8z|M19 15l.7 1.8 1.8.7-1.8.7-.7 1.8-.7-1.8-1.8-.7 1.8-.7z",
  // the CAD archive itself (a box with a lid and a handle); *Send to trash*
  // and *Delete locally* use the bin `trash` above – never the same picture
  archive: "M3 4h18v4H3z|M5 8v12h14V8|M10 12h4"
};

// Keep in sync with RequestReason in src/domain.rs.
export var REQUEST_REASONS = [
  { value: "defect", label: "Defect / error" },
  { value: "improvement", label: "Improvement" },
  { value: "cost", label: "Cost reduction" },
  { value: "manufacturing", label: "Manufacturing / assembly" },
  { value: "supplier", label: "Supplier / purchasing" },
  { value: "safety", label: "Safety / compliance" },
  { value: "customer", label: "Customer request" },
  { value: "other", label: "Other" }
];
export var OPEN_REQUEST_STATES = ["new", "in_triage", "accepted", "deferred"];

export function tool(label, icon, onClick, opts) {
  opts = opts || {};
  // Refresh is an icon button (F5 in the View menu does the same)
  var iconOnly = icon === "refresh" && label === "Refresh";
  return h("button.tool" + (opts.primary ? ".primary" : "") + (opts.danger ? ".danger" : "") + (iconOnly ? ".icon" : "") + ".tool-" + icon, {
    type: "button", title: opts.title || (iconOnly ? "Refresh (F5)" : label), "aria-label": iconOnly ? label : null,
    disabled: opts.disabled, on: { click: onClick }
  }, [svgIcon(ICONS[icon] || ICONS.plus), iconOnly ? null : label]);
}

/** A labelled segment of related toolbar buttons (Lock, Work, Lifecycle …). */
export function toolGroup(name, buttons) {
  var list = buttons.filter(function (b) { return b; });
  if (!list.length) return null;
  return h("div.tool-group", { role: "group", "aria-label": name }, list);
}

/**
 * "More ▾": the rare actions of a tab in a menu at the end of the toolbar.
 * items: { label, icon, run, disabled, title, danger, shortcut, sync }; `sync(button)`
 * is called each time the menu opens, to refresh an entry from the page – with
 * the class `hidden` on its button the entry is not there, for the keys either.
 * `opts.split`: the drop-down half of a split button (#513 T8) – a chevron
 * only, named by `opts.label`, placed right after its main button.
 * Keyboard: Enter, Space or ↓ open it on the first item, ↑ on the last;
 * ↑/↓/Home/End move, Enter/Space run, Esc or Tab close – the focus goes
 * back to the button. A click outside closes it too.
 */
export function moreMenu(items, opts) {
  opts = opts || {};
  items = items.filter(function (i) { return i; });
  var wrap = h(opts.split ? "div.more.split-more" : "div.more");
  var menuId = "more-menu-" + (++moreMenu.seq);
  var trigger = opts.split ? h("button.tool.more-trigger.split-trigger", {
    type: "button", title: opts.label, "aria-label": opts.label, "aria-haspopup": "menu", "aria-expanded": "false", "aria-controls": menuId
  }, [svgIcon(ICONS.chevron)]) : h("button.tool.more-trigger", {
    type: "button", title: "More actions", "aria-haspopup": "menu", "aria-expanded": "false", "aria-controls": menuId
  }, [h("span", { text: "More" }), svgIcon(ICONS.chevron)]);
  var menu = h("div.menu.hidden", { id: menuId, role: "menu", "aria-label": opts.label || "More actions" });
  var entries = items.map(function (it) {
    var b = h("button.menu-item" + (it.danger && !it.disabled ? ".danger" : ""), {
      type: "button", role: "menuitem", tabindex: "-1", title: it.title || it.label,
      "aria-disabled": it.disabled ? "true" : null
    }, [svgIcon(ICONS[it.icon] || ICONS.plus), h("span.menu-label", { text: it.label }),
      it.shortcut ? h("kbd", { text: it.shortcut }) : null]);
    b.addEventListener("click", function () {
      if (it.disabled) return;
      close(true);
      it.run();
    });
    if (it.separated) append(menu, h("div.menu-sep", { role: "separator" }));
    append(menu, b);
    return b;
  });
  function isOpen() { return !menu.classList.contains("hidden"); }
  function shown() { return entries.filter(function (b) { return !b.classList.contains("hidden"); }); }
  function onDoc(e) { if (!wrap.contains(e.target)) close(false); }
  function open(focusIndex, instant) {
    if (isOpen()) return;
    items.forEach(function (it, k) { if (it.sync) it.sync(entries[k], it); });
    menu.classList.toggle("instant", !!instant);
    menu.classList.remove("hidden");
    trigger.setAttribute("aria-expanded", "true");
    document.addEventListener("pointerdown", onDoc, true);
    var list = shown(), i = focusIndex < 0 ? list.length - 1 : focusIndex;
    if (list[i]) list[i].focus();
  }
  function close(refocus) {
    if (!isOpen()) return;
    menu.classList.add("hidden");
    trigger.setAttribute("aria-expanded", "false");
    document.removeEventListener("pointerdown", onDoc, true);
    if (refocus) trigger.focus();
  }
  trigger.addEventListener("click", function (e) {
    // detail 0: Enter or Space – open without the entrance fade
    if (isOpen()) close(true); else open(0, e.detail === 0);
  });
  trigger.addEventListener("keydown", function (e) {
    if (e.key === "ArrowDown") { e.preventDefault(); open(0, true); }
    else if (e.key === "ArrowUp") { e.preventDefault(); open(-1, true); }
  });
  menu.addEventListener("keydown", function (e) {
    var list = shown(), i = list.indexOf(document.activeElement);
    var n = list.length;
    if (e.key === "ArrowDown") { e.preventDefault(); list[(i + 1) % n].focus(); }
    else if (e.key === "ArrowUp") { e.preventDefault(); list[(i - 1 + n) % n].focus(); }
    else if (e.key === "Home") { e.preventDefault(); list[0].focus(); }
    else if (e.key === "End") { e.preventDefault(); list[n - 1].focus(); }
    else if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); close(true); }
    else if (e.key === "Tab") { close(false); }
  });
  // a re-render of the toolbar removes the menu: drop the outside-click listener
  wrap.addEventListener("focusout", function (e) {
    if (isOpen() && e.relatedTarget && !wrap.contains(e.relatedTarget)) close(false);
  });
  append(wrap, [trigger, menu]);
  return wrap;
}
moreMenu.seq = 0;

/** A split button (#513 T8): the main action and, right beside it, a
 *  chevron with the related choices (moreMenu items). */
export function splitTool(main, items, label) {
  var list = items.filter(function (i) { return i; });
  if (!list.length) return main;
  return h("div.split-tool", null, [main, moreMenu(list, { split: true, label: label })]);
}

/** A toolbar button as a More ▾ entry (#513 T8: fewer buttons in the row);
 *  the entry clicks the button, so it does exactly what the button did. */
export function asMenuItem(button) {
  if (!button) return null;
  var icon = (Array.prototype.filter.call(button.classList, function (c) { return c.indexOf("tool-") === 0; })[0] || "tool-plus").slice(5);
  return { label: button.textContent, icon: icon, title: button.title, disabled: button.disabled,
    run: function () { button.click(); } };
}

export function badge(value, text) {
  var icon = null;
  if (value === "released" || value === "approved" || value === "unchanged" || value === "up_to_date") icon = "Green_tick.svg";
  else if (value === "in_review" || value === "pending" || value === "modified" || value === "outdated") icon = "Yellow_circle.svg";
  else if (value === "rejected" || value === "obsolete" || value === "cancelled" || value === "conflict" || value === "clash") icon = "Red_cross.svg";
  return h("span.badge.badge-" + value, null, [
    icon ? h("img", { src: "/static/media/icons/" + icon, alt: "" }) : null,
    text || label(value)
  ]);
}

// A priority as the web titleblock shows it: plain text, high and critical
// with their own glyph (▲, ▲▲) in the impact and danger ink – never a state pill.
export function priorityBadge(p) {
  if (!p) return null;
  return h("span.prio.prio-" + p, { title: "Priority " + label(p) }, label(p));
}

// The lock holder with the line lock icon (the web UI's lock macro):
// muted for your own lock, amber for someone else's.
export function lockIcon(mine) {
  var svg = svgIcon(ICONS.checkout);
  svg.setAttribute("class", "lock-icon" + (mine ? " lock-mine" : ""));
  return svg;
}
export function lockBadge(name, mine) {
  return h("span.badge.badge-lock", { title: "Checked out by " + (mine ? "you" : name) }, [lockIcon(mine), name, mine ? h("span.dim", { text: " (you)" }) : null]);
}

export function errorText(err) {
  if (!err) return "Unknown error";
  if (typeof err === "string") return err;
  var text = err.message || JSON.stringify(err);
  // an answer of the server (it has a status) in the chosen language
  return err.status ? errorMessage(text) : text;
}

export function setStatus(text) { $("status-msg").textContent = text || ""; }

/** *Report a problem* (#381): report.js sets `open(failure)`; error
 *  messages then offer *Report…*. */
export var reportHook = { open: null };

/** Remembers an error message for the report's recent messages (the last
 *  50; the same message again while it is among the latest is not kept
 *  twice – report-inputs.js recentErrorsAfter). */
export function rememberError(text) {
  state.recentErrors = recentErrorsAfter(state.recentErrors, "", text, new Date());
}

/** `inputs` as given to run()/dialog(): a list of [name, value] or a function returning one. */
function inputsNow(inputs) {
  if (typeof inputs !== "function") return inputs;
  try { return inputs(); } catch (e) { return []; }
}

/**
 * *Report…* for an error shown in place (#471): a link button that opens the
 * report dialog with `action`, `text` and the key `inputs` (as for run()),
 * or null while reports are not wired up.
 */
export function reportLink(action, text, inputs) {
  if (!reportHook.open) return null;
  var failure = failureOf(action, text, inputsNow(inputs));
  return h("button.link.small.report-link", { type: "button", on: { click: function () { reportHook.open(failure); } } }, "Report…");
}

/**
 * An error shown in place – in a list, a tab or a dialog – instead of a
 * toast (#471): `spec` as for h() (e.g. "p.notice.error"), the text, and
 * *Report…* with what failed and its key inputs. Kept for the report's
 * recent messages like a toast – unless `opts.remember` is false: a notice
 * drawn again on every redraw (the worklist) is remembered where its error
 * comes up instead. `opts.retry` loads once more what is missing: the notice
 * then has *Try again*.
 */
export function errorNotice(spec, text, action, inputs, opts) {
  if (!opts || opts.remember !== false) rememberError((action ? action + ": " : "") + text);
  var el = h(spec, { role: "alert" }, [h("span", { text: text })]);
  if (opts && opts.retry) {
    el.append(" ", h("button.small", { type: "button", on: { click: function (ev) { ev.stopPropagation(); opts.retry(); } } }, "Try again"));
  }
  var link = reportLink(action, text, inputs);
  if (link) el.append(" ", link);
  return el;
}

/**
 * A message at the bottom; `action` names what failed and `inputs` are its
 * key inputs (as for run()), both for *Report…*.
 */
export function toast(text, kind, action, inputs) {
  var el = h("div.toast" + (kind ? "." + kind : ""), { role: kind === "error" ? "alert" : "status" }, [h("span", { text: text })]);
  if (kind === "error") {
    rememberError((action ? action + ": " : "") + text);
    if (reportHook.open) {
      // the key inputs of the action (#381), taken when the error is shown
      var failure = failureOf(action, text, inputsNow(inputs));
      el.appendChild(h("button.link.small", { type: "button", on: { click: function () {
        el.remove();
        reportHook.open(failure);
      } } }, "Report…"));
    }
  }
  $("toasts").appendChild(el);
  setTimeout(function () {
    el.classList.add("leaving"); // app.css fades it out in 150 ms
    setTimeout(function () { el.remove(); }, 160);
  // long texts stay as long as errors
  }, kind === "error" || text.length > 120 ? 9000 : 4500);
}

/**
 * A toast with one action – *Undo* after a move: the button runs `onAction`
 * once and closes the toast; it goes by itself after `ms` (default 12 s).
 */
export function actionToast(text, label, onAction, ms) {
  var done = false;
  var el = h("div.toast", { role: "status" }, [h("span", { text: text })]);
  el.appendChild(h("button.link.small", { type: "button", on: { click: function () {
    if (done) return;
    done = true;
    el.remove();
    onAction();
  } } }, label));
  $("toasts").appendChild(el);
  setTimeout(function () {
    done = true;
    el.classList.add("leaving");
    setTimeout(function () { el.remove(); }, 160);
  }, ms || 12000);
}

/** Calls a Rust command; a 401 sends the user back to the sign-in – once:
 *  what still runs in the background must not reset a sign-in under way. */
export function call(cmd, args) {
  return invoke(cmd, args || {}).catch(function (err) {
    if (err && err.status === 401 && cmd !== "sign_in_token" && state.session.signed_in) {
      state.session.signed_in = false;
      putDialogsAside();
      showConnect("signin", "Your sign-in has expired or was revoked – please sign in again.");
    }
    throw err;
  });
}

export function api(method, path, body) {
  return call("api", { method: method, path: path, body: body === undefined ? null : body });
}

export function enc(s) { return encodeURIComponent(s); }

/**
 * Runs an action with status text and error toast; returns its promise.
 * `inputs` (optional): the key inputs of the action as [[name, value], …]
 * (or a function returning them) – names and short values only, never file
 * contents or item data; they go into a *Report…* of the error (#381).
 * A task removed from the task list before it ran (an AbortError,
 * task-rules.js) is no error: no toast.
 */
export function run(statusText, fn, inputs) {
  setStatus(statusText + " …");
  return Promise.resolve().then(fn).then(function (v) {
    setStatus("");
    return v;
  }, function (err) {
    setStatus("");
    if (!isAbort(err)) toast(errorText(err), "error", statusText, inputs);
    throw err;
  });
}

// ------------------------------------------------- running transfers (#466)

/** Counts a check-in, park, upload or download from now until the returned
 *  function is called (once; later calls do nothing). While one runs the
 *  update window neither replaces nor closes the app (update-rules.js
 *  transferBusy). */
export function beginTransfer() {
  state.transfers = (state.transfers || 0) + 1;
  var ended = false;
  return function endTransfer() {
    if (ended) return;
    ended = true;
    state.transfers = Math.max(0, state.transfers - 1);
  };
}

/** Runs `fn` (which returns a promise) as one counted transfer; the count
 *  ends however the promise settles. */
export function transfer(fn) {
  var end = beginTransfer();
  return Promise.resolve().then(fn).then(function (v) { end(); return v; }, function (err) { end(); throw err; });
}

// ---------------------------------------------------------------- dialogs

/** Only the dialog on top can be used: the window behind it and a dialog
 *  under it are inert, so Tab stays in it. Called whenever one opens or closes. */
function holdBackground() {
  var root = $("dialog-root"), top = root.lastElementChild;
  ["shell", "connect"].forEach(function (id) { if ($(id)) $(id).inert = !!top; });
  Array.prototype.forEach.call(root.children, function (el) { el.inert = el !== top; });
}

/** The focus goes back to `opener`, where it was before the dialog. After a
 *  button (`stay` false) only the place is kept: `Tab` goes on from there, but
 *  an `Enter` held or pressed once more does not open the dialog again. */
function giveFocusBack(opener, stay) {
  if (!opener || opener === document.body || !opener.isConnected) return;
  opener.focus({ preventScroll: true });
  if (!stay) opener.blur();
}

/** The window of this app comes to the front while the user types in another
 *  program: an Enter, Space or Escape meant for that one reaches nothing here
 *  either, neither an open dialog nor a focused button (key-guard-rules.js). Text
 *  fields take their spaces and new lines. Over with the first press that
 *  begins after the guard's time. */
var held = null;
export function holdKeys() {
  if (!held) {
    window.addEventListener("keydown", onHeldKey, true);
    window.addEventListener("keyup", onHeldKey, true);
  }
  held = keyGuard(performance.now());
}
function onHeldKey(e) {
  var t = e.target, tag = t && t.tagName;
  if (e.key !== "Escape" && ((tag === "TEXTAREA" && !e.ctrlKey && !e.metaKey) ||
      (tag === "INPUT" && e.key === " " && !/^(checkbox|radio|button|submit)$/.test(t.type)))) return;
  if (held(e.type, e.key, e.repeat, performance.now())) {
    e.preventDefault();
    e.stopImmediatePropagation();
  } else if (e.type === "keydown" && GUARDED.test(e.key)) {
    window.removeEventListener("keydown", onHeldKey, true);
    window.removeEventListener("keyup", onHeldKey, true);
    held = null;
  }
}

/** The dialogs that were open when the sign-in expired, and whose they are. */
var aside = null;

function signInNow() {
  return { server: state.session.server_url, user: state.me.id };
}

/** The sign-in expired: the open dialogs move out of the way of the sign-in
 *  screen, with everything typed into them (#687). */
function putDialogsAside() {
  var root = $("dialog-root"), holder = $("dialog-aside");
  if (!state.me || !root.firstElementChild) return;
  var focus = root.contains(document.activeElement) ? document.activeElement : null;
  aside = { who: signInNow(), focus: aside ? aside.focus : focus };
  while (root.firstElementChild) holder.appendChild(root.firstElementChild);
  holdBackground();
}

/** Signed in again (shell.js enterShell): the same user of the same server
 *  gets the dialogs back; for anyone else they close. */
export function bringDialogsBack() {
  if (!aside) return;
  var kept = aside, root = $("dialog-root");
  var waiting = Array.prototype.slice.call($("dialog-aside").children).reverse(); // top first
  aside = null;
  if (!sameSignIn(kept.who, signInNow())) {
    waiting.forEach(function (backdrop) { backdrop.dismissDialog(); });
    return;
  }
  // beneath whatever opened meanwhile
  waiting.forEach(function (backdrop) { root.insertBefore(backdrop, root.firstChild); });
  holdBackground();
  var top = root.lastElementChild;
  if (top && top.surface) top.surface();
  else if (top && kept.focus && top.contains(kept.focus)) kept.focus.focus();
}

/** For a change of a dialog's content that fires no event of its own (a file
 *  or folder chosen with a button, a row added): it counts as typed. */
export function markTyped(el) { el.dispatchEvent(new Event("tc-typed", { bubbles: true })); }

/** What was typed into `el` is saved: closing the dialog loses nothing. */
export function markSaved(el) { el.dispatchEvent(new Event("tc-saved", { bubbles: true })); }

export function dialog(title, body, actions, opts) {
  opts = opts || {};
  var root = $("dialog-root");
  var opener = document.activeElement; // gets the focus back
  var errorEl = h("p.error-text.hidden", { role: "alert" });
  // an action may return the promise of its request: until it settles the
  // submit button waits, so a double click or a second Enter sends one request
  var submitOnce = oneAtATime(function (busy) {
    if (closed) return;
    var b = form.querySelector("button[type=submit]");
    form.setAttribute("aria-busy", busy ? "true" : "false");
    if (!b) return;
    b.disabled = busy;
    // a disabled button loses the focus: give it back for the next try
    if (!busy && (document.activeElement === document.body || !document.activeElement)) b.focus();
  });
  var buttons = (actions || []).map(function (a) {
    return h("button" + (a.primary ? ".primary" : "") + (a.danger ? ".danger" : ""), {
      type: a.submit ? "submit" : "button",
      on: a.submit ? null : { click: function () { a.onClick(handle); } }
    }, a.label);
  });
  var form = h("form.dialog" + (opts.wide ? ".wide" : ""), {
    role: "dialog", "aria-modal": "true", "aria-label": title,
    on: {
      submit: function (e) {
        e.preventDefault();
        var submit = (actions || []).filter(function (a) { return a.submit; })[0];
        if (submit) submitOnce(function () { return submit.onClick(handle); });
      }
    }
  }, [h("h2", { text: title }), body, errorEl, h("div.dialog-actions", null, buttons)]);
  // the fields the user changed: while there are some, a click beside the
  // dialog does nothing and Escape asks first (dialog-rules.js, #689). Only
  // events of the user count – a value set by the code fires none
  var changed = new Set(), question = null;
  function onTyped(e) { if (countsAsTyped(e.target)) changed.add(e.target); }
  form.addEventListener("input", onTyped);
  form.addEventListener("change", onTyped);
  form.addEventListener("tc-typed", function (e) { changed.add(e.target); });
  form.addEventListener("tc-saved", function (e) { changed.delete(e.target); });
  // opts.guardKeys: another program asked for this dialog. It is the ticket of
  // the request (cad-queue-rules.js): such a dialog never covers another one,
  // and takes no stray key when it shows
  var ticket = opts.guardKeys || null, waits = false, detach = null, guard = null, shownAt = 0;
  var backdrop = h("div.dialog-backdrop", { on: { mousedown: function (e) {
    if (e.target !== backdrop || opts.modal || early()) return;
    e.preventDefault(); // the click would take the focus away again
    if (dismissStep("backdrop", changed.size > 0) === "close") dismiss();
  } } }, form);
  var closed = false;
  // opts.onClose: runs once however the dialog closes (an action, Escape,
  // the backdrop) – a dialog that answers a promise settles it there
  function close() { end(false); }
  function dismiss() { end(true); }
  function end(dismissed) {
    backdrop.remove();
    document.removeEventListener("keydown", onKey);
    backdrop.removeEventListener("click", onEarlyClick, true);
    window.removeEventListener("keydown", onGuarded, true);
    window.removeEventListener("keyup", onGuarded, true);
    if (closed) return;
    closed = true;
    if (question) question.close(); // this dialog closed by itself meanwhile
    holdBackground();
    // opts.keepFocus: back into the field one was in, not only to its place
    if (!waits) giveFocusBack(opener, dismissed || (!!opts.keepFocus && !!opener && opener.tagName !== "BUTTON"));
    if (detach) detach();
    if (opts.onClose) opts.onClose();
    // a dialog of a request that waited under this one shows now – unless a
    // next step of this one opens first
    setTimeout(function () {
      var top = root.lastElementChild;
      if (top && top.surface) top.surface();
    }, 0);
  }
  // Escape closes the dialog on top only, never one under it
  function onKey(e) {
    if (e.key !== "Escape" || e.closedDialog || waits || opts.modal || root.lastElementChild !== backdrop) return;
    e.closedDialog = true; // one dialog per press
    if (dismissStep("escape", changed.size > 0) === "close") dismiss();
    else if (!e.repeat) askDiscard(); // a held key asks once
  }
  /** On top of this dialog; Escape there closes the question: keep editing. */
  function askDiscard() {
    question = dialog("Discard what you typed?", h("p", { text: "The dialog closes and what you entered in it is lost." }), [
      { label: "Keep editing", primary: true, submit: true, onClick: function (d) { d.close(); } },
      { label: "Discard", danger: true, onClick: function (d) { d.close(); dismiss(); } }
    ], { keepFocus: true, onClose: function () { question = null; } });
  }
  // the second click of a double click that closed the dialog above
  function early() { return ticket && performance.now() - shownAt < 500; }
  function onEarlyClick(e) {
    if (!early() || !shownAt) return;
    e.preventDefault();
    e.stopImmediatePropagation();
  }
  function onGuarded(e) {
    if (root.lastElementChild !== backdrop || !guard(e.type, e.key, e.repeat, performance.now())) return;
    e.preventDefault();
    e.stopImmediatePropagation();
  }
  /** Hides an error shown by fail() (a new attempt of the dialog's action started). */
  function clearError() { errorEl.replaceChildren(); errorEl.classList.add("hidden"); }
  function fail(err) {
    var text = errorText(err);
    // closed while the request ran (Escape): the error still has to be told
    if (closed) { toast(text, "error", title, opts.inputs); return; }
    errorEl.replaceChildren(h("span", { text: text }));
    rememberError(title + ": " + text);
    // *Report…* (#381): the dialog's title is the action that failed
    if (reportHook.open) {
      // opts.inputs: the key inputs of the dialog's action, as for run()
      var failure = failureOf(title, text, inputsNow(opts.inputs));
      errorEl.append(" ", h("button.link.small", { type: "button", on: { click: function () { reportHook.open(failure); } } }, "Report…"));
    }
    errorEl.classList.remove("hidden");
    errorEl.scrollIntoView({ block: "nearest" }); // a long dialog may be scrolled up
  }
  var handle = { close: close, fail: fail, clear: clearError, form: form };
  document.addEventListener("keydown", onKey);
  backdrop.dismissDialog = dismiss;
  function start() {
    // a dialog another program asked for starts on a field or on Cancel, never
    // on the button that confirms
    var first = form.querySelector(ticket ? "input, select, textarea" : "input, select, textarea, button.primary") ||
      (ticket ? form.querySelector(".dialog-actions button:not(.primary)") : null);
    if (first) first.focus();
  }
  /** Arms the guard of a request's dialog as it comes on the screen. */
  function arm() {
    guard = keyGuard(performance.now());
    // before every handler of the page and of the dialog's fields
    window.addEventListener("keydown", onGuarded, true);
    window.addEventListener("keyup", onGuarded, true);
  }
  if (ticket) detach = ticket.attach(dismiss);
  waits = mountDialog(root, backdrop, ticket);
  holdBackground();
  if (waits) {
    backdrop.style.visibility = "hidden";
    ticket.held();
    backdrop.surface = function () {
      backdrop.surface = null;
      if (!ticket.surfaces(Date.now())) { dismiss(); return; }
      waits = false;
      opener = document.activeElement;
      shownAt = performance.now();
      backdrop.addEventListener("click", onEarlyClick, true);
      backdrop.style.visibility = "";
      holdBackground();
      arm();
      start();
    };
  } else if (ticket && !ticket.surfaces(Date.now())) {
    setTimeout(dismiss, 0); // its add-in went away while it was prepared
  } else {
    if (ticket) arm();
    start();
  }
  return handle;
}

export function confirmDialog(title, text, okLabel, danger, opts) {
  return new Promise(function (resolve) {
    dialog(title, h("p", { text: text }), [
      { label: "Cancel", onClick: function (d) { d.close(); resolve(false); } },
      { label: okLabel || "OK", primary: !danger, danger: danger, submit: true, onClick: function (d) { resolve(true); d.close(); } }
    ], { guardKeys: opts && opts.guardKeys, onClose: function () { resolve(false); } }); // Escape or a click beside it: Cancel
  });
}

export function field(labelText, input, hint) {
  return h("label", null, [labelText, hint ? h("span.hint", { text: " " + hint }) : null, input]);
}

var materialListId = 0;

/**
 * The Material field: a text input that suggests the materials of the library
 * (GET /materials, with the density) through a <datalist>; free text stays
 * allowed, a name that is not in the library gets a hint.
 * Returns { input, el } – read the value from `input`, put `el` into the form.
 */
export function materialField(value) {
  var id = "material-options-" + (++materialListId);
  var input = h("input", { type: "text", value: value || "", maxlength: "200", list: id, autocomplete: "off" });
  var list = h("datalist", { id: id });
  var hint = h("span.hint.hidden", { text: "Not in the material library – the mass properties will report a missing density." });
  var names = [];
  function update() {
    var text = input.value.trim().toLowerCase();
    // Without a loaded library nothing can be said about the name.
    hint.classList.toggle("hidden", !names.length || text === "" || names.indexOf(text) !== -1);
  }
  input.addEventListener("input", update);
  api("GET", "/materials").then(function (materials) {
    (materials || []).forEach(function (m) {
      names.push(m.name.trim().toLowerCase());
      list.appendChild(h("option", { value: m.name, text: m.density_kg_m3 + " kg/m³" }));
    });
    update();
  }, function () { /* the suggestions are optional */ });
  return { input: input, el: h("label", null, ["Material", input, list, hint]) };
}

/** "0.3.1", or "0.3.1 · Testing build, …" for a testing build. */
export function withBuild(version, build) {
  return build ? version + " · " + build : version;
}
