// SPDX-License-Identifier: MPL-2.0
// Unit tests of desktop/ui/js/other-state-rules.js (the list of components
// shown in another model state in the 3D viewer). Plain Node.js, no packages;
// run by the CI job `ui`:
//
//   node scripts/desktop-other-state-rules.test.mjs
//
// The module sits in a folder without package.json, so it is imported as a
// data: URL.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const file = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../desktop/ui/js/other-state-rules.js");
const { otherStateLine, otherStatePath, otherStateRest } = await import(
  "data:text/javascript," + encodeURIComponent(fs.readFileSync(file, "utf8"))
);

let n = 0;
function test(name, fn) { fn(); n++; console.log("ok - " + name); }

test("the list asks for the preview that is shown", () => {
  assert.equal(otherStatePath(null, "f1", null, ""), "/files/f1/other-state");
  assert.equal(otherStatePath("v2", "f1", null, null), "/file-versions/v2/other-state");
  assert.equal(otherStatePath(null, "f1", "Front & Top", "No cover"), "/files/f1/other-state?view=Front%20%26%20Top&model_state=No%20cover");
});

test("a line says how often, which revision and what", () => {
  const part = { number: "PRT-000001", code: "B", name: "Cover", component: "cover.ipt", count: 3 };
  assert.deepEqual(otherStateLine(part), { times: "3 × ", link: "PRT-000001/B", text: " Cover (cover.ipt)" });
  assert.deepEqual(otherStateLine({ ...part, count: 1, component: "Cover" }), { times: "", link: "PRT-000001/B", text: " Cover" });
});

test("what the list does not name is said", () => {
  assert.equal(otherStateRest({ total: 5, parts: [{ count: 3 }, { count: 2 }] }), "");
  assert.equal(otherStateRest({ total: 120, parts: [{ count: 100 }] }), "and 20 more");
  assert.equal(otherStateRest(null), "");
});

console.log(n + " tests passed");
