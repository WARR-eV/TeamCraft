// SPDX-License-Identifier: MPL-2.0
// Unit tests of desktop/ui/js/dialog-rules.js (what closes a dialog with typed
// text in it).
// Plain Node.js, no packages; run by the CI job `ui`:
//
//   node scripts/desktop-dialog-rules.test.mjs
//
// The module sits in a folder without package.json, so it is imported as a
// data: URL module instead of by path.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const file = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../desktop/ui/js/dialog-rules.js");
const src = fs.readFileSync(file, "utf8");
const { countsAsTyped, dismissStep } = await import("data:text/javascript;base64," + Buffer.from(src).toString("base64"));

let n = 0;
function test(name, fn) { fn(); n++; console.log("ok - " + name); }

const field = (tagName, type, attrs = []) => ({ tagName, type, hasAttribute: (a) => attrs.includes(a) });

test("text, checkboxes, selects and textareas count", () => {
  for (const f of [field("INPUT", "text"), field("INPUT", "checkbox"), field("INPUT", "radio"),
    field("SELECT", "select-one"), field("TEXTAREA", "textarea")]) {
    assert.equal(countsAsTyped(f), true, f.tagName + " " + f.type);
  }
});

test("a search field, a setting saved at once and a button do not", () => {
  assert.equal(countsAsTyped(field("INPUT", "search")), false);
  assert.equal(countsAsTyped(field("INPUT", "checkbox", ["data-applied"])), false);
  assert.equal(countsAsTyped(field("BUTTON", "button")), false);
  assert.equal(countsAsTyped(null), false);
});

test("an unchanged dialog closes as before", () => {
  assert.equal(dismissStep("backdrop", false), "close");
  assert.equal(dismissStep("escape", false), "close");
});

test("with changed fields a click beside it does nothing and Esc asks", () => {
  assert.equal(dismissStep("backdrop", true), "stay");
  assert.equal(dismissStep("escape", true), "ask");
});

console.log(n + " tests passed");
