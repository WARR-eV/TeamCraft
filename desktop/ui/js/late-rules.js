// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – answers that arrive late. On a slow server the user has
// moved on before an answer is there: to another view, another filter, or the
// same tab loaded again. No imports and no DOM: scripts/
// desktop-late-rules.test.mjs tests it with plain Node.js. Used by
// navigator.js, tabs.js, revision.js, change.js and requests.js.

/**
 * Numbers the loads of `o` (the navigator): called when a load starts, it
 * returns a function that says whether that load is still the newest one.
 * Only the newest may show its answer or its error – whatever an older one
 * brings, the user has asked for something else since.
 */
export function newest(o) {
  var my = o.loadRun = (o.loadRun || 0) + 1;
  return function () { return o.loadRun === my; };
}

/**
 * The same for `o` = a tab, whose loads all ask for the same object: returns
 * a function that says whether the answer of this load may be shown, and
 * notes it as the one shown (`o.shownRun`). An answer is refused only when a
 * newer one is shown already or `forgetOlder` was called since – coming back
 * to a tab that still loads uses the first answer instead of waiting again.
 */
export function notOlder(o) {
  var my = o.loadRun = (o.loadRun || 0) + 1;
  return function () {
    if (my < (o.shownRun || 0)) return false;
    o.shownRun = my;
    return true;
  };
}

/** The loads running for tab `o` were asked before a change (a check-out, a
 *  *Refresh*): their answers are not shown any more. */
export function forgetOlder(o) {
  o.shownRun = (o.loadRun || 0) + 1;
}
