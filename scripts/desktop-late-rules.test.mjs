// SPDX-License-Identifier: MPL-2.0
// Unit tests of desktop/ui/js/late-rules.js (which of several loads may still
// show its answer). Plain Node.js, no packages; run by the CI job `ui`:
//
//   node scripts/desktop-late-rules.test.mjs
//
// The module sits in a folder without package.json, so it is imported as a
// data: URL module instead of by path.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const { forgetOlder, newest, notOlder } = await import(
  "data:text/javascript;base64," + Buffer.from(fs.readFileSync(path.join(root, "desktop/ui/js/late-rules.js"), "utf8")).toString("base64")
);

let n = 0;
async function test(name, fn) { await fn(); n++; console.log("ok - " + name); }

await test("only the load started last is the newest", () => {
  const nav = {};
  const first = newest(nav);
  assert.equal(first(), true);
  const second = newest(nav);
  assert.equal(first(), false);
  assert.equal(second(), true);
});

await test("each tab counts for itself", () => {
  const a = {}, b = {};
  const loadA = newest(a);
  newest(b);
  newest(b);
  assert.equal(loadA(), true);
});

await test("a slow answer never paints over the one asked for later", async () => {
  const nav = {};
  let shown = null;
  const show = (text, ms) => {
    const isNewest = newest(nav);
    return new Promise((r) => setTimeout(r, ms)).then(() => { if (isNewest()) shown = text; });
  };
  await Promise.all([show("released", 30), show("draft", 5)]);
  assert.equal(shown, "draft");
});

await test("a tab one comes back to shows the first answer, and never falls back to an older one", () => {
  const tab = {};
  const first = notOlder(tab), second = notOlder(tab);
  assert.equal(first(), true, "nothing newer is shown yet");
  assert.equal(second(), true);
  assert.equal(first(), false, "the newer answer is there");
  assert.equal(second(), true, "a load may show more than once");
});

await test("after a reload the answers asked for before it are refused", () => {
  const tab = {};
  const old = notOlder(tab);
  forgetOlder(tab); // checked out, then Refresh
  assert.equal(old(), false);
  const fresh = notOlder(tab);
  assert.equal(old(), false);
  assert.equal(fresh(), true);
});

console.log(n + " tests passed");
