// SPDX-License-Identifier: MPL-2.0
// Unit tests of desktop/ui/js/cad-addin-setup-rules.js (*Settings → CAD
// add-ins*: the state per Inventor version, the buttons and the notes).
// Plain Node.js, no packages; run by the CI job `ui`:
//
//   node scripts/desktop-cad-addin-setup-rules.test.mjs
//
// The module sits in a folder without package.json, so it is imported as a
// data: URL module instead of by path.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const source = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../desktop/ui/js/cad-addin-setup-rules.js");
const { addinState, cadAddinView, addinDone } = await import("data:text/javascript;base64," + fs.readFileSync(source).toString("base64"));

let passed = 0;
function test(name, fn) {
  try { fn(); passed += 1; }
  catch (e) { console.error("FAIL " + name); throw e; }
}

const inventor = (version) => ({ label: "Inventor " + version, version, supported: Number(version) >= 2025 });
const status = (more) => Object.assign({
  available: true, turned_off: false, bundled: true, bundled_version: "0.2.0",
  installed: "none", installed_version: null, inventors: [inventor("2026")], folder: "C:\\x"
}, more);
const actions = (row) => row.buttons.map((b) => b.label);
const notes = (v) => v.notes.map((n) => n.text).join("\n");

test("another system: only the note", () => {
  const v = cadAddinView({ available: false });
  assert.deepEqual(v.rows, []);
  assert.match(notes(v), /only for Windows/);
});

test("the buttons of every state", () => {
  const of = (installed, installed_version) => actions(cadAddinView(status({ installed, installed_version })).rows[0]);
  assert.deepEqual(of("none", null), ["Install"]);
  assert.deepEqual(of("current", "0.2.0"), ["Remove"]);
  assert.deepEqual(of("different", "0.1.0"), ["Update", "Remove"]);
  assert.deepEqual(of("newer", "0.3.0"), ["Replace", "Remove"]);
  assert.deepEqual(of("incomplete", null), ["Update", "Remove"]);
  assert.deepEqual(of("unknown", "0.1.0"), ["Remove"]);
});

test("the versions are named", () => {
  assert.match(addinState(status({ installed: "different", installed_version: "0.1.0" })).text, /0\.1\.0 – this app has 0\.2\.0/);
  assert.match(addinState(status({ installed: "different", installed_version: "0.2.0" })).text, /another build/);
});

test("a build without the files offers no installation", () => {
  const v = cadAddinView(status({ bundled: false, bundled_version: null }));
  assert.deepEqual(actions(v.rows[0]), []);
  assert.match(notes(v), /does not carry the add-in files/);
  const there = cadAddinView(status({ bundled: false, installed: "unknown" }));
  assert.deepEqual(actions(there.rows[0]), ["Remove"]);
});

test("the policy refuses install and update, not remove", () => {
  const v = cadAddinView(status({ turned_off: true, installed: "different" }));
  assert.deepEqual(actions(v.rows[0]), ["Remove"]);
  assert.match(notes(v), /organization turned off/);
  assert.deepEqual(actions(cadAddinView(status({ turned_off: true })).rows[0]), []);
});

test("a required add-in cannot be removed", () => {
  const v = cadAddinView(status({ required: true, installed: "current" }));
  assert.deepEqual(actions(v.rows[0]), []);
  assert.match(notes(v), /requires the add-in/);
  assert.deepEqual(actions(cadAddinView(status({ required: true, installed: "current", inventors: [] })).rows[0]), []);
});

test("Inventor before 2025 gets no button", () => {
  const v = cadAddinView(status({ inventors: [inventor("2024")] }));
  assert.equal(v.rows.length, 1);
  assert.deepEqual(actions(v.rows[0]), []);
  assert.match(v.rows[0].text, /2025 or later/);
});

test("an add-in without an Inventor stays removable", () => {
  const v = cadAddinView(status({ inventors: [], installed: "current" }));
  assert.equal(v.rows.length, 1);
  assert.deepEqual(actions(v.rows[0]), ["Remove"]);
  assert.match(notes(v), /No Autodesk Inventor/);
  assert.equal(cadAddinView(status({ inventors: [] })).rows.length, 0);
});

test("one folder for several versions is said", () => {
  const v = cadAddinView(status({ inventors: [inventor("2027"), inventor("2026")] }));
  assert.equal(v.rows.length, 2);
  assert.match(notes(v), /serves every Inventor version/);
});

test("the 2027 hint only with Inventor 2027", () => {
  assert.doesNotMatch(notes(cadAddinView(status())), /Block/);
  const v = cadAddinView(status({ inventors: [inventor("2027")] }));
  assert.match(notes(v), /untick Block/);
  assert.match(notes(v), /never changes this setting/);
});

test("what a finished action says", () => {
  assert.match(addinDone("install", status(), status({ installed: "current" })), /is installed/);
  assert.match(addinDone("install", status({ installed: "different" }), status({ installed: "current" })), /is updated/);
  assert.match(addinDone("remove", status({ installed: "current" }), status()), /was removed/);
});

console.log("cad-addin-setup-rules: " + passed + " tests passed");
