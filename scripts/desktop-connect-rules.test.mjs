// SPDX-License-Identifier: MPL-2.0
// Unit tests of desktop/ui/js/connect-rules.js (which screen follows a failed
// start of the main window).
// Plain Node.js, no packages; run by the CI job `ui`:
//
//   node scripts/desktop-connect-rules.test.mjs
//
// The module sits in a folder without package.json, so it is imported as a
// data: URL module instead of by path.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const file = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../desktop/ui/js/connect-rules.js");
const src = fs.readFileSync(file, "utf8");
const { failedStart, sameSignIn } = await import("data:text/javascript;base64," + Buffer.from(src).toString("base64"));

let n = 0;
function test(name, fn) { fn(); n++; console.log("ok - " + name); }

test("no answer or a server problem: try again, the sign-in is still good", () => {
  for (const status of [0, 500, 502, 503, 504]) {
    assert.equal(failedStart({ status, message: "x" }, true), "unreachable", String(status));
  }
});

test("without a sign-in there is nothing to try again with", () => {
  assert.equal(failedStart({ status: 0, message: "x" }, false), "signin");
});

test("a refused sign-in asks for a new one", () => {
  assert.equal(failedStart({ status: 403, message: "x" }, true), "signin");
  assert.equal(failedStart({ status: 404, message: "x" }, true), "signin");
});

test("a 401 is left to core.js", () => {
  assert.equal(failedStart({ status: 401, message: "x" }, true), null);
});

test("an error of the app itself is no server that does not answer", () => {
  assert.equal(failedStart(new TypeError("x"), true), "signin");
  assert.equal(failedStart("x", true), "signin");
  assert.equal(failedStart(undefined, true), "signin");
});

test("dialogs come back for the same user of the same server only", () => {
  const before = { server: "https://a.example", user: "u1" };
  assert.equal(sameSignIn(before, { server: "https://a.example", user: "u1" }), true);
  assert.equal(sameSignIn(before, { server: "https://a.example", user: "u2" }), false);
  assert.equal(sameSignIn(before, { server: "https://b.example", user: "u1" }), false);
  assert.equal(sameSignIn(null, before), false);
});

console.log(n + " tests passed");
