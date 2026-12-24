// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – answers that arrive late. On a slow server the user has
// moved on before an answer is there: to another view, another filter, or the
// same tab loaded again. No imports and no DOM: scripts/
// desktop-late-rules.test.mjs tests it with plain Node.js. Used by
// navigator.js, tabs.js, revision.js, change.js and requests.js.

/**
 * Numbers the loads of `o` (a tab, or the navigator): called when a load
 * starts, it returns a function that says whether that load is still the
 * newest one. Only the newest may show its answer or its error – whatever an
 * older one brings, the user has asked for something else since.
 */
export function newest(o) {
  var my = o.loadRun = (o.loadRun || 0) + 1;
  return function () { return o.loadRun === my; };
}
