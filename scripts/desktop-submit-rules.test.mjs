// SPDX-License-Identifier: MPL-2.0
// Unit tests of desktop/ui/js/submit-rules.js (an action is sent once).
// Plain Node.js, no packages; run by the CI job `ui`:
//
//   node scripts/desktop-submit-rules.test.mjs
//
// The module sits in a folder without package.json, so it is imported as a
// data: URL module instead of by path.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const { oneAtATime } = await import(
  "data:text/javascript;base64," + Buffer.from(fs.readFileSync(path.join(root, "desktop/ui/js/submit-rules.js"), "utf8")).toString("base64")
);

let n = 0;
async function test(name, fn) { await fn(); n++; console.log("ok - " + name); }

/** An action whose answer comes when the test says so. */
function slow() {
  const a = { sent: 0 };
  a.action = () => { a.sent++; return new Promise((ok, no) => { a.answer = ok; a.refuse = no; }); };
  return a;
}
const settled = () => new Promise((r) => setTimeout(r, 0));

await test("three clicks on a slow server send one request", async () => {
  const busy = [];
  const run = oneAtATime((b) => busy.push(b));
  const a = slow();
  run(a.action); run(a.action); run(a.action);
  assert.equal(a.sent, 1);
  assert.deepEqual(busy, [true]);
  a.answer();
  await settled();
  assert.deepEqual(busy, [true, false]);
});

await test("after a refusal it can be sent again", async () => {
  const run = oneAtATime(() => {});
  const a = slow();
  run(a.action);
  a.refuse(new Error("409"));
  await settled();
  run(a.action);
  assert.equal(a.sent, 2);
});

await test("an action that sends nothing blocks nothing", () => {
  const busy = [];
  const run = oneAtATime((b) => busy.push(b));
  let checks = 0;
  run(() => { checks++; });
  run(() => { checks++; });
  assert.equal(checks, 2);
  assert.deepEqual(busy, []);
});

console.log(n + " tests passed");
