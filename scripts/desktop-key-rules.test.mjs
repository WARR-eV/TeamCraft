// SPDX-License-Identifier: MPL-2.0
// Unit tests of desktop/ui/js/key-rules.js (the menu's keyboard shortcuts as
// the page handles them). Plain Node.js, no packages; run by the CI job `ui`:
//
//   node scripts/desktop-key-rules.test.mjs
//
// The module sits in a folder without package.json, so it is imported as a
// data: URL module instead of by path.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const { SAME_PRESS_MS, keyAction, menuShortcut, onePerPress } = await import(
  "data:text/javascript;base64," + Buffer.from(fs.readFileSync(path.join(root, "desktop/ui/js/key-rules.js"), "utf8")).toString("base64")
);

let n = 0;
function test(name, fn) { fn(); n++; console.log("ok - " + name); }
const key = (k, mods = {}) => ({ key: k, code: "", ctrlKey: false, shiftKey: false, altKey: false, metaKey: false, repeat: false, ...mods });
const ctrl = (k, mods = {}) => key(k, { ctrlKey: true, ...mods });

test("every accelerator of the native menu has its key here", () => {
  // the menu is the source: a new accelerator without a key fails this test
  const rust = fs.readFileSync(path.join(root, "desktop/src/main.rs"), "utf8");
  const found = [...rust.matchAll(/item\("([a-z-]+)",\s*"[^"]*",\s*Some\("([^"]+)"\)\)/g)].filter((m) => m[1] !== "settings-app");
  assert.ok(found.length >= 9, "accelerators found: " + found.length);
  for (const [, id, accel] of found) {
    const k = accel.replace("CmdOrCtrl+", "");
    const event = accel.startsWith("CmdOrCtrl+") ? ctrl(k.toLowerCase()) : key(k);
    assert.equal(menuShortcut(event), id, accel);
  }
});

test("every form of the web view's reload refreshes instead", () => {
  for (const e of [key("F5"), ctrl("F5"), key("F5", { shiftKey: true }), ctrl("r"), ctrl("R", { shiftKey: true })]) {
    assert.equal(menuShortcut(e), "refresh");
  }
});

test("Caps Lock and the digit row of other keyboards", () => {
  assert.equal(menuShortcut(ctrl("N")), "new-item");
  assert.equal(menuShortcut(ctrl("&", { code: "Digit1" })), "go-home");
  assert.equal(menuShortcut(ctrl("6", { code: "Digit6" })), null);
});

test("typing, AltGr and other shortcuts stay alone", () => {
  for (const e of [key("n"), key("1"), key("Enter"), ctrl("c"), ctrl("w"), ctrl("0"), ctrl("Tab"), ctrl("N", { shiftKey: true }),
    ctrl("n", { altKey: true }), key("n", { metaKey: true }), key("F5", { altKey: true }), {}, null]) {
    assert.equal(menuShortcut(e), null);
    assert.equal(keyAction(e, {}), null);
  }
});

test("macOS leaves the keys to its menu bar", () => {
  assert.equal(keyAction(key("F5"), { mac: true }), null);
});

test("behind an open dialog and on repeats nothing runs, but the page never reloads", () => {
  assert.deepEqual(keyAction(key("F5"), { dialogOpen: true }), { run: null });
  assert.deepEqual(keyAction(ctrl("n", { repeat: true }), {}), { run: null });
  assert.deepEqual(keyAction(ctrl("n"), { dialogOpen: false }), { run: "new-item" });
});

test("one key press runs once, even when the menu reports it as well", () => {
  const fresh = onePerPress();
  assert.equal(fresh("new-item", "page", 1000), true);
  assert.equal(fresh("new-item", "menu", 1050), false);
  // a click on the menu entry later, and the key twice in a row, both count
  assert.equal(fresh("new-item", "menu", 1060), true);
  assert.equal(fresh("refresh", "page", 2000), true);
  assert.equal(fresh("refresh", "page", 2100), true);
  assert.equal(fresh("refresh", "menu", 2100 + SAME_PRESS_MS), true);
  assert.equal(fresh("search", "menu", 2101 + SAME_PRESS_MS), true);
});

console.log(n + " tests passed");
