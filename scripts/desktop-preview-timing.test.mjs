// SPDX-License-Identifier: MPL-2.0
// The time measuring of the desktop app's 3D preview: node scripts/desktop-preview-timing.test.mjs
import assert from "node:assert/strict";
import test from "node:test";
import { previewTimer } from "../desktop/ui/js/preview-timing.js";

function env(value) {
  let t = 0;
  const lines = [];
  return {
    storage: { getItem: () => value },
    now: () => (t += 10),
    log: (s) => lines.push(s),
    record: [],
    lines
  };
}

test("off unless switched on, also with blocked storage", () => {
  assert.equal(previewTimer(env(null), "x"), null);
  const blocked = env("1");
  blocked.storage.getItem = () => { throw new Error("blocked"); };
  assert.equal(previewTimer(blocked, "x"), null);
});

test("steps, notes and total; only the last loads are kept", () => {
  const e = env("1");
  const timer = previewTimer(e, "view");
  timer.step("answer");
  timer.note("bytes", 5);
  timer.skip();
  timer.step("shown");
  const entry = timer.done();
  assert.deepEqual(entry.steps, { answer: 10, shown: 10 });
  assert.deepEqual(entry.info, { bytes: 5 });
  assert.equal(entry.total, 40);
  assert.match(e.lines[0], /^\[preview-timing\] \{"what":"view"/);
  for (let i = 0; i < 60; i++) previewTimer(e, "v" + i).done();
  assert.equal(e.record.length, 50);
  assert.equal(e.record[49].what, "v59");
});
