// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – live updates (#603): what the user interface does when
// the server's live feed names changes. The app's Rust side holds the
// server's event stream and asks the feed (desktop/src/live.rs); it sends
// the event `live` = {reset, subjects}. These are the pure rules (no DOM, no
// server calls), checked by scripts/desktop-live-rules.test.mjs; shell.js
// applies them.
//
// A subject is one thing that changed, as the server names it
// (services::feed::Subject): {kind, id, actions, item_id, item_number,
// revision_code, number, checked_out_by, checked_out_by_name}. The feed only
// names what the user may see.

/** Changes this close together are taken as one (a Check in all). */
export var GATHER_MS = 300;

/** Kinds of tabs that show one change order or change request. */
var NUMBERED = { change: "change", change_request: "request" };

function addOnce(list, value) {
  if (list.indexOf(value) < 0) list.push(value);
}

/** What changes the rows of the list on the left (*Files*, *All items*): a
 *  file or item that is new, gone, moved or renamed, a new revision, another
 *  state. Not check-outs and check-ins – the lock marks follow in place – and
 *  not a new version of a file. */
var LISTING = /^(item\.(create|save_as|update|deleted?|archive|restore|supersede)|file\.(upload|folder|delete)|revision\.(revise|update|released|obsoleted?))$/;
/** *Structure* shows the BOM lines as well. */
var BOM = /^bom\./;
/** Steps of a change order that give its revisions another state (the feed
 *  of an older server names the change order only). */
var STATE_STEPS = /^change\.(submit|withdraw|rejected|reopen|cancel|released)$/;
/** Entries that change the worklist without naming a check-out, change order
 *  or request: trash requests of the CAD archive and *Dependents to check*. */
var WORKLIST = /^(item\.(archive\w*|restore)|impact\.(acknowledge|flag))$/;
/** The server names at most this many actions of a subject (feed.rs). */
var MAX_ACTIONS = 10;

/** Adds what the subject `s` changes in the lists to `lists`. */
function addListed(lists, s) {
  var actions = Array.isArray(s.actions) ? s.actions : [];
  if (s.kind === "change") {
    if (actions.some(function (a) { return STATE_STEPS.test(a); })) lists.any = true;
    return;
  }
  if (s.kind !== "item" && s.kind !== "revision") return;
  // with that many actions one may be missing
  var rows = actions.length >= MAX_ACTIONS || actions.some(function (a) { return LISTING.test(a); });
  if (!rows && !actions.some(function (a) { return BOM.test(a); })) return;
  lists.rows.push({ item: s.item_number || null, project: s.project_code || null, bomOnly: !rows });
}

/**
 * What one `live` event asks for. `me` = the signed-in user ({id}) or null,
 * `worklist` = the last worklist (its `checkouts`: the user's own
 * check-outs with item_number, code, project_code). Returns
 *
 * * `stamps`: ask for the stamps of the open revision tabs (live-tabs.js);
 * * `worklist`: get the worklist again (own check-outs, reviews, requests);
 * * `bell`: look for new notifications;
 * * `locks`: [{item, code, holder, holderId}] – the lock marks in the lists;
 * * `lost`: [{project, item, code}] – the user's own check-outs released
 *   elsewhere (another computer, an administrator): the working folder's
 *   files of them become read-only again;
 * * `changes`, `requests`: numbers of change orders and requests whose tabs
 *   load again;
 * * `lists`: {any, rows: [{item, project, bomOnly}]} – what changed in the
 *   list on the left (listTouched);
 * * `reset`: the feed could not catch up – every tab loads again.
 */
export function planLive(event, me, worklist) {
  var plan = { stamps: false, worklist: false, bell: false, locks: [], lost: [], changes: [], requests: [], lists: { any: false, rows: [] }, reset: false };
  if (!me || !event) return plan;
  if (event.reset) {
    plan.reset = plan.stamps = plan.worklist = plan.bell = plan.lists.any = true;
    return plan;
  }
  var mine = (worklist && worklist.checkouts) || [];
  var seenLock = {};
  (event.subjects || []).forEach(function (s) {
    if (!s || typeof s.kind !== "string") return;
    plan.bell = true;
    addListed(plan.lists, s);
    if (Array.isArray(s.actions) && s.actions.some(function (a) { return WORKLIST.test(a); })) plan.worklist = true;
    if (s.kind === "revision" || s.kind === "item") plan.stamps = true;
    if (s.kind === "revision" && s.item_number && s.revision_code) {
      var key = s.item_number + "\u0000" + s.revision_code;
      var holderId = s.checked_out_by || null;
      if (!seenLock[key]) {
        seenLock[key] = true;
        plan.locks.push({ item: s.item_number, code: s.revision_code, holder: s.checked_out_by_name || null, holderId: holderId });
      }
      var held = mine.filter(function (c) { return c.item_number === s.item_number && c.code === s.revision_code; })[0];
      if (holderId === me.id || held) plan.worklist = true;
      if (held && holderId !== me.id && !plan.lost.some(function (l) { return l.item === s.item_number && l.code === s.revision_code; })) {
        plan.lost.push({ project: held.project_code || null, item: s.item_number, code: s.revision_code });
      }
    }
    var tabKind = NUMBERED[s.kind];
    if (tabKind && s.number) {
      addOnce(tabKind === "change" ? plan.changes : plan.requests, s.number);
      // reviews and requests assigned to the user live in the worklist
      plan.worklist = true;
    }
  });
  return plan;
}

/**
 * The open change order and change request tabs that show something the
 * plan names as changed: their data is dropped (the tab in front loads
 * again, or shows a notice – live-tabs.js frontAction). After a reset all of
 * them. Revision tabs are left to the stamps (live-tabs.js), the
 * *Check-outs* tabs to lock-overview.js locksChanged.
 */
export function staleTabs(tabs, plan) {
  return (tabs || []).filter(function (t) {
    if (!t || !t.data) return false;
    if (t.kind === "change") return plan.reset || plan.changes.indexOf(t.number) >= 0;
    if (t.kind === "request") return plan.reset || plan.requests.indexOf(t.number) >= 0;
    return false;
  });
}

/**
 * Adds one plan's tab changes to those gathered for the next round
 * (GATHER_MS): `into` = {changes, requests, reset}.
 */
export function gatherTabs(into, plan) {
  plan.changes.forEach(function (n) { addOnce(into.changes, n); });
  plan.requests.forEach(function (n) { addOnce(into.requests, n); });
  if (plan.reset) into.reset = true;
  return into;
}

/** Loads of the list on the left are at least this far apart: somebody
 *  else's import of a hundred files is a few loads, not a hundred. */
export var LISTS_GAP_MS = 1500;

/** Adds one plan's list changes to those waiting for the next load. */
export function gatherLists(into, plan) {
  if (plan.lists.any) into.any = true;
  plan.lists.rows.forEach(function (r) { into.rows.push(r); });
  return into;
}

/**
 * Whether the changes gathered (`due` = {any, rows}) touch the list that is
 * shown: `view` = {project, mode, shows} – the code of its group, `files`,
 * `all` or `structure`, and whether it has a row of an item (an item moved to
 * another group is still in the list it left).
 */
export function listTouched(due, view) {
  if (!view) return false;
  return due.any || due.rows.some(function (r) {
    if (r.bomOnly && view.mode !== "structure") return false;
    return r.project === view.project || (!!r.item && view.shows(r.item));
  });
}

/** How long the next load of the list waits, the last one having started at
 *  `lastAt` (0: none yet). */
export function listDelay(lastAt, now) {
  var since = now - lastAt;
  return lastAt && since >= 0 && since < LISTS_GAP_MS ? Math.max(GATHER_MS, LISTS_GAP_MS - since) : GATHER_MS;
}

/** A tab loaded this short a time ago reloads without a toast: the change
 *  the feed names is most likely the user's own action in it. */
export var ECHO_MS = 3000;

/** Whether the tab was loaded less than ECHO_MS before `now`. */
export function freshlyLoaded(tab, now) {
  if (!tab || typeof tab.loadedAt !== "number") return false;
  var age = now - tab.loadedAt;
  return age >= 0 && age < ECHO_MS;
}
