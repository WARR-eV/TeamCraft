// SPDX-License-Identifier: MPL-2.0
// Unit tests of desktop/ui/js/drafts.js (text typed into a tab and not sent
// yet). Plain Node.js, no packages; run by the CI job `ui`:
//
//   node scripts/desktop-drafts.test.mjs
//
// The module sits in a folder without package.json, so it is imported as a
// data: URL module instead of by path.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const file = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../desktop/ui/js/drafts.js");
const src = fs.readFileSync(file, "utf8");
const { dropDrafts, keepDraft } = await import("data:text/javascript;base64," + Buffer.from(src).toString("base64"));

let n = 0;
function test(name, fn) { fn(); n++; console.log("ok - " + name); }

/** A new field, as each drawing of a tab makes one. */
function field() { return Object.assign(new EventTarget(), { value: "" }); }
function type(f, text) { f.value = text; f.dispatchEvent(new Event("input")); }

test("typed text is there again when the tab is drawn again", () => {
  const tab = {};
  type(keepDraft(tab, "u1", "comment", field()), "Wall too thin");
  const again = keepDraft(tab, "u1", "comment", field());
  assert.equal(again.value, "Wall too thin");
  type(again, "Wall too thin at the flange");
  assert.equal(keepDraft(tab, "u1", "comment", field()).value, "Wall too thin at the flange");
});

test("each field and each tab keeps its own text", () => {
  const tab = {}, other = {};
  type(keepDraft(tab, "u1", "comment", field()), "a");
  assert.equal(keepDraft(tab, "u1", "meaning", field()).value, "");
  assert.equal(keepDraft(other, "u1", "comment", field()).value, "");
});

test("sent or deleted text does not come back", () => {
  const tab = {};
  const f = keepDraft(tab, "u1", "comment", field());
  type(f, "a");
  type(f, "");
  assert.equal(keepDraft(tab, "u1", "comment", field()).value, "");
  type(f, "b");
  type(keepDraft(tab, "u1", "decision", field()), "c");
  dropDrafts(tab, "u1", ["comment"]);
  assert.equal(keepDraft(tab, "u1", "comment", field()).value, "");
  assert.equal(keepDraft(tab, "u1", "decision", field()).value, "c");
  dropDrafts({}, "u1", ["comment"]);
});

test("somebody else who signs in does not see it", () => {
  const tab = {};
  type(keepDraft(tab, "u1", "comment", field()), "a");
  assert.equal(keepDraft(tab, "u2", "comment", field()).value, "");
});

console.log(`${n} tests passed`);
