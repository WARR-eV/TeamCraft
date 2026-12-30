// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – open revision tabs follow the server: the pure rules
// (no DOM, no server calls), checked by scripts/desktop-live-tabs.test.mjs;
// shell.js runs the timer.
//
// A revision tab keeps what it loaded. Without this, a check-in, check-out,
// release or new revision made by someone else on another computer stayed
// invisible until the tab was reloaded by hand – the tab showed an old
// version or "not checked out" as the current state. Now the revision's
// answer carries a stamp (`GET …/revisions/{code}` → `stamp`), and while the
// window is visible the app asks for the stamps of all open revision tabs in
// one request every POLL_MS and when the window gets the focus back
// (`POST /revisions/stamps`, at most MAX_IDS). A tab whose stamp changed –
// or whose revision is no longer readable – loads again:
//
// * the tab in front at once, unless something would be lost or jump: a
//   dialog is open, the user is typing in the tab, or the 3D viewer or the
//   graph is shown (their camera and layout) – then a notice with *Reload*;
// * a tab behind it when it comes to the front (its data is dropped).
//
// An older server sends no stamp: its tabs are not followed, as before.

/** How often the stamps are asked for while the window is visible. */
export var POLL_MS = 20000;
/** The least time between two checks when the window gets the focus. */
export var FOCUS_GAP_MS = 5000;
/** Most revision ids per request (the server's revisions::MAX_STAMPS). */
export var MAX_IDS = 200;
/** Sub-tabs that are not redrawn under the user's hands. */
export var KEEP_SUBS = ["viewer", "drawing", "graph"];

/** Whether a tab follows the server: a revision tab whose data carries a stamp. */
export function followed(tab) {
  return !!(tab && tab.kind === "revision" && tab.data && tab.data.rev &&
    typeof tab.data.stamp === "string" && tab.data.stamp !== "");
}

/** The revision ids to ask for: each followed tab's revision once, at most MAX_IDS. */
export function stampIds(tabs) {
  var seen = {};
  var out = [];
  (tabs || []).forEach(function (t) {
    if (!followed(t)) return;
    var id = t.data.rev.id;
    if (!id || seen[id] || out.length >= MAX_IDS) return;
    seen[id] = true;
    out.push(id);
  });
  return out;
}

/**
 * The followed tabs whose revision changed: `asked` are the ids of the
 * request, `stamps` the server's answer ([{id, stamp}]). A revision that was
 * asked for and is missing from the answer (deleted, or hidden from the user
 * now) counts as changed – loading it again shows why. Tabs whose revision
 * was not asked for (opened meanwhile) are left alone.
 */
export function changedTabs(tabs, asked, stamps) {
  var now = {};
  (stamps || []).forEach(function (s) { if (s && s.id) now[s.id] = s.stamp; });
  var wasAsked = {};
  (asked || []).forEach(function (id) { wasAsked[id] = true; });
  return (tabs || []).filter(function (t) {
    if (!followed(t) || !wasAsked[t.data.rev.id]) return false;
    return now[t.data.rev.id] !== t.data.stamp;
  });
}

/**
 * What happens to the changed tab in front: "reload" when nothing is lost,
 * "notice" when a dialog is open, the user types in the tab, or its sub-tab
 * is one of KEEP_SUBS. `ctx` = {dialogOpen, typing}.
 */
export function frontAction(tab, ctx) {
  ctx = ctx || {};
  if (ctx.dialogOpen || ctx.typing) return "notice";
  if (tab && KEEP_SUBS.indexOf(tab.sub) >= 0) return "notice";
  return "reload";
}

/** Whether a check runs now: signed in, the window visible, nothing on its way, something to ask. */
export function shouldCheck(s) {
  return !!(s && s.signedIn && s.visible && !s.busy && s.ids && s.ids.length);
}

/** Whether the focus may start a check: at least FOCUS_GAP_MS after the last one. */
export function focusDue(lastAt, now) {
  return !lastAt || now - lastAt >= FOCUS_GAP_MS;
}
