// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – the rules of refreshing lock data (#451): when the
// *Check-outs* tab polls, which response may still be applied, which tabs
// load again, and the revision an action on a tab runs on (#612). Pure
// functions (no DOM, no Tauri), tested by scripts/desktop-lock-rules.test.mjs;
// lock-overview.js, shell.js and workspace.js use them.

/**
 * Numbers a request of `o` (a tab, or the worklist's counter): the returned
 * sequence number is handed to acceptSeq when its response arrives.
 */
export function takeSeq(o) {
  o.seq = (o.seq || 0) + 1;
  return o.seq;
}

/**
 * Whether the response of request `seq` may still be applied: not when a
 * newer request's response was applied already – requests run in parallel
 * and may finish in any order, and an older answer must not paint over a
 * newer one. Records `seq` as applied when it is accepted.
 */
export function acceptSeq(o, seq) {
  if (seq < (o.applied || 0)) return false;
  o.applied = seq;
  return true;
}

/**
 * Drops every answer of `o` still on its way (sign-out, #504): marks a fresh
 * number as applied, so acceptSeq refuses each request taken before it and
 * accepts the next one.
 */
export function dropPending(o) {
  o.applied = takeSeq(o);
}

/**
 * What a caller of shell.js fetchWorklist gets when its own answer was
 * dropped: the newer worklist applied meanwhile (`current`), or null when the
 * worklist was forgotten since (sign-out) – never the dropped answer, which
 * may be the previous user's (#504).
 */
export function droppedAnswer(current) {
  return current || null;
}

/** Whether the tab in front polls its overview: a Check-outs tab with data
 *  (it is not loading) while someone is signed in. */
export function shouldPoll(tab, me) {
  return !!tab && tab.kind === "locks" && !!tab.data && !!me;
}

/** Whether a fetched overview differs from the one shown (repaint only then). */
export function locksDiffer(a, b) {
  return JSON.stringify(a) !== JSON.stringify(b);
}

/**
 * The own check-outs changed: every Check-outs tab but the one in front
 * forgets its data (it loads again when it comes to the front). The one in
 * front keeps it until a new fetch succeeds, so a failed fetch leaves it
 * pollable instead of stuck on an overview nobody refreshes.
 */
export function forgetHiddenLocks(tabs, active) {
  (tabs || []).forEach(function (t) { if (t.kind === "locks" && t !== active) t.data = null; });
}

/**
 * The revision of a tab for an action that starts now: the one the tab
 * holds, or the one `load(tab)` reads when it holds none – right after a
 * reload, or while it still loads. *Add files… → Check in now* crashed
 * there (#612). Always a promise.
 */
export function tabRevision(tab, load) {
  if (tab.data && tab.data.rev) return Promise.resolve(tab.data.rev);
  return load(tab).then(function (data) {
    if (!data || !data.rev) throw new Error("The revision could not be read – open it again.");
    return data.rev;
  });
}

/**
 * The own check-outs changed (`marks` of files-view.js lockMarks): the open
 * revision tabs of those revisions whose loaded data still shows the old
 * lock (#579). A tab checked in from the Worklist kept "Checked out by me"
 * because it showed what it had loaded before. Tabs that loaded the new
 * state already (their own check-in reloads them) are left alone, so
 * nothing paints twice; tabs without data load anyway.
 */
export function staleLockTabs(tabs, marks) {
  var want = {};
  (marks || []).forEach(function (m) { want[m.item + "/" + m.code] = m.holderId || null; });
  return (tabs || []).filter(function (t) {
    if (t.kind !== "revision" || !t.data || !t.data.rev) return false;
    var k = t.data.rev.item_number + "/" + t.data.rev.code;
    if (!Object.prototype.hasOwnProperty.call(want, k)) return false;
    return (t.data.rev.checked_out_by || null) !== want[k];
  });
}
