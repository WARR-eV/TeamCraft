// SPDX-License-Identifier: MPL-2.0
// Unit tests of desktop/ui/js/background-scan.js (watching the working folder
// in the background: when the scans run, which loose files are told).
// Plain Node.js, no packages; run by the CI job `ui`:
//
//   node scripts/desktop-background-scan.test.mjs
//
// The module sits in a folder without package.json, so it is imported as a
// data: URL module instead of by path.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const source = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../desktop/ui/js/background-scan.js");
const { FULL_MS, TICK_MS, initialWatch, looseNoticeText, newlyLoose, watchStep } =
  await import("data:text/javascript;base64," + fs.readFileSync(source).toString("base64"));

let passed = 0;
function test(name, fn) {
  fn();
  passed++;
  console.log("ok - " + name);
}

const st = (stamp, loose) => ({ stamp, loose: loose || [] });

test("the first stamp only remembers; an unchanged folder does nothing until the periodic scan", () => {
  let r = watchStep(initialWatch(), st("a"), 1000);
  assert.equal(r.scan, false);
  r = watchStep(r.memo, st("a"), 1000 + TICK_MS);
  assert.equal(r.scan, false);
  r = watchStep(r.memo, st("a"), 1000 + FULL_MS);
  assert.deepEqual([r.scan, r.reason], [true, "periodic"]);
  r = watchStep(r.memo, st("a"), 1000 + FULL_MS + TICK_MS);
  assert.equal(r.scan, false, "the periodic timer starts again");
});

test("a change scans once the folder settled for one tick", () => {
  let r = watchStep(initialWatch(), st("a"), 0);
  r = watchStep(r.memo, st("b"), TICK_MS);
  assert.equal(r.scan, false, "still saving: wait");
  r = watchStep(r.memo, st("c"), 2 * TICK_MS);
  assert.equal(r.scan, false, "changed again: wait again");
  r = watchStep(r.memo, st("c"), 3 * TICK_MS);
  assert.deepEqual([r.scan, r.reason], [true, "changed"]);
  r = watchStep(r.memo, st("c"), 4 * TICK_MS);
  assert.equal(r.scan, false, "scanned: nothing more");
  // a change that is undone before it settled scans nothing
  r = watchStep(r.memo, st("d"), 5 * TICK_MS);
  r = watchStep(r.memo, st("c"), 6 * TICK_MS);
  assert.equal(r.scan, false);
  assert.equal(r.memo.pending, null);
});

test("loose files are told once, and again after they were put back and saved anew", () => {
  let memo = initialWatch();
  let r = newlyLoose(memo, st("x", ["G/a/Bolt.ipt", "G/a/Plate.ipt"]));
  assert.deepEqual(r.fresh, ["G/a/Bolt.ipt", "G/a/Plate.ipt"]);
  r = newlyLoose(r.memo, st("y", ["G/a/Bolt.ipt", "G/a/Plate.ipt", "G/b/Rod.ipt"]));
  assert.deepEqual(r.fresh, ["G/b/Rod.ipt"]);
  r = newlyLoose(r.memo, st("z", ["G/b/Rod.ipt"]));
  assert.deepEqual(r.fresh, []);
  r = newlyLoose(r.memo, st("w", ["G/a/Bolt.ipt", "G/b/Rod.ipt"]));
  assert.deepEqual(r.fresh, ["G/a/Bolt.ipt"], "put back, then saved again: told again");
});

test("the notice says what happened, that nothing reached the server and what to do", () => {
  assert.equal(looseNoticeText([]), "");
  const one = looseNoticeText(["G/a/Bolt.ipt"]);
  assert.match(one, /^Bolt\.ipt was saved although you have not checked it out/);
  assert.match(one, /Nothing was sent to the server/);
  assert.match(one, /put back the server version \(↶\) or check out to keep your file\./);
  const many = looseNoticeText(Array.from({ length: 31 }, (_, i) => "G/p" + i + ".ipt"));
  assert.match(many, /^31 files were saved although you have not checked them out/);
  assert.match(many, /Save All/);
});

console.log(passed + " tests passed");
