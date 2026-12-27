// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – where the time of one 3D preview goes, written to the
// console and to `window.__previewTiming` (the last 50 loads). Off unless
// switched on in this window:
//
//   localStorage.setItem("teamcraft-preview-timing", "1")
//
// No imports; tested by scripts/desktop-preview-timing.test.mjs.

var SWITCH = "teamcraft-preview-timing";
var KEPT = 50;

/**
 * A stop watch for one load, or null when the measuring is off. `env`:
 * { storage, now(), log(text), record: [] } – injected for the tests.
 */
export function previewTimer(env, what) {
  var on = false;
  try { on = env.storage.getItem(SWITCH) === "1"; } catch (e) { /* storage blocked */ }
  if (!on) return null;
  var start = env.now(), last = start;
  var entry = { what: what, steps: {}, info: {} };
  return {
    /** Ends a step: the milliseconds since the step before. */
    step: function (name) {
      var at = env.now();
      entry.steps[name] = Math.round(at - last);
      last = at;
    },
    /** A number that is no step of the sequence (bytes, a part measured apart). */
    note: function (name, value) { entry.info[name] = value; },
    /** Time spent measuring, which the next step must not count. */
    skip: function () { last = env.now(); },
    done: function () {
      entry.total = Math.round(env.now() - start);
      env.record.push(entry);
      if (env.record.length > KEPT) env.record.shift();
      env.log("[preview-timing] " + JSON.stringify(entry));
      return entry;
    }
  };
}
