// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – an action that is sent once. No imports and no DOM:
// scripts/desktop-submit-rules.test.mjs tests it with plain Node.js. Used by
// core.js (dialogs).

/**
 * Runs one action at a time: returns `run(action)`. An `action` that returns
 * a promise is running until that settles; until then further calls do
 * nothing – a second click on a slow server would otherwise create a second
 * object. `onBusy(true|false)` tells when it starts and ends. An action that
 * returns nothing (a field is missing, the dialog closed at once) blocks
 * nothing.
 */
export function oneAtATime(onBusy) {
  var running = false;
  return function (action) {
    if (running) return;
    var result = action();
    if (!result || typeof result.then !== "function") return;
    running = true;
    onBusy(true);
    function end() { running = false; onBusy(false); }
    result.then(end, end);
  };
}
