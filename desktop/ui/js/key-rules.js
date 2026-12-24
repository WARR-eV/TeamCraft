// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – the keyboard shortcuts of the native menu as the page
// sees them. No imports and no DOM: scripts/desktop-key-rules.test.mjs tests
// it with plain Node.js. Used by main.js.
//
// The menu (desktop/src/main.rs, build_menu) shows F5, Ctrl+N, Ctrl+F … as
// accelerators. On Windows they do nothing while the page has the focus: the
// key goes to the web view, not to the window with the menu. F5 and Ctrl+R
// then are the web view's own reload – every open tab and a half-filled
// dialog were gone. So the page handles these keys itself. macOS sends them
// through the menu bar and needs none of this.

var LETTERS = { n: "new-item", f: "search", r: "refresh", ",": "settings" };
var VIEWS = { 1: "go-home", 2: "go-worklist", 3: "go-changes", 4: "go-agent", 5: "go-projects" };

/** The menu entry (its id in build_menu) of a keydown event, or null. */
export function menuShortcut(e) {
  if (!e || e.altKey || e.metaKey || !e.key) return null; // Ctrl+Alt is AltGr: a character
  // with Shift or Ctrl too: every form of the web view's reload
  if (e.key === "F5") return "refresh";
  if (!e.ctrlKey) return null;
  var key = e.key.toLowerCase();
  if (e.shiftKey) return key === "r" ? "refresh" : null;
  if (LETTERS[key]) return LETTERS[key];
  // the digit row by position: Ctrl+1 is "&" on a French keyboard
  var digit = /^Digit([1-5])$/.exec(e.code || "");
  return VIEWS[digit ? digit[1] : key] || null;
}

/**
 * What the page does with a keydown event: null = not a menu shortcut, leave
 * it alone; otherwise the web view's own action is prevented and `run` is the
 * menu entry to run, or null for none – while a dialog is open (nothing may
 * happen behind it) and for the repeats of a key held down.
 * `at` = { mac, dialogOpen }.
 */
export function keyAction(e, at) {
  if (at && at.mac) return null;
  var id = menuShortcut(e);
  if (!id) return null;
  return { run: e.repeat || (at && at.dialogOpen) ? null : id };
}

/** Milliseconds in which the menu and the page may report the same key press. */
export var SAME_PRESS_MS = 400;

/**
 * Where the menu's accelerator works as well, one key press may arrive twice:
 * from the page and from the menu. Returns `fresh(id, source, now)`: false
 * for the second report of the same entry from the other source.
 */
export function onePerPress() {
  var last = null;
  return function fresh(id, source, now) {
    if (last && last.id === id && last.source !== source && now - last.at < SAME_PRESS_MS) {
      last = null;
      return false;
    }
    last = { id: id, source: source, at: now };
    return true;
  };
}
