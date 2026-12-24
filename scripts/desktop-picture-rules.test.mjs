// SPDX-License-Identifier: MPL-2.0
// Unit tests of desktop/ui/js/picture-rules.js (a lost picture is asked for
// again). Plain Node.js, no packages; run by the CI job `ui`:
//
//   node scripts/desktop-picture-rules.test.mjs
//
// The module sits in a folder without package.json, so it is imported as a
// data: URL module instead of by path.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const { forgetLost } = await import(
  "data:text/javascript;base64," + Buffer.from(fs.readFileSync(path.join(root, "desktop/ui/js/picture-rules.js"), "utf8")).toString("base64")
);

let n = 0;
async function test(name, fn) { await fn(); n++; console.log("ok - " + name); }
const settled = () => new Promise((r) => setTimeout(r, 0));

await test("a picture and the answer that there is none are kept", async () => {
  const cache = { a: Promise.resolve("blob:1"), b: Promise.reject({ status: 404 }) };
  const order = ["a", "b"];
  forgetLost(cache, "a", order);
  forgetLost(cache, "b", order);
  await settled();
  assert.deepEqual(Object.keys(cache), ["a", "b"]);
  assert.deepEqual(order, ["a", "b"]);
});

await test("after a network or server error the picture is asked for again", async () => {
  const cache = { a: Promise.reject({ status: 0 }), b: Promise.reject({ status: 503 }), c: Promise.reject(undefined) };
  const order = ["a", "x", "b", "c"];
  for (const key of ["a", "b", "c"]) forgetLost(cache, key, order);
  await settled();
  assert.deepEqual(Object.keys(cache), []);
  assert.deepEqual(order, ["x"], "the limit counts what is there");
});

await test("a newer picture of the same key stays", async () => {
  const cache = { a: Promise.reject({ status: 0 }) };
  forgetLost(cache, "a");
  cache.a = Promise.resolve("blob:2");
  await settled();
  assert.equal(await cache.a, "blob:2");
});

console.log(n + " tests passed");
