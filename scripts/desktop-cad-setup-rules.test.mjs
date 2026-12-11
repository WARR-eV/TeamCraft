// SPDX-License-Identifier: MPL-2.0
// Unit tests of desktop/ui/js/cad-setup-rules.js (the read-only CAD setup of
// a project group, #422: the project files, what is missing or competes,
// what each user sets once).
// Plain Node.js, no packages; run by the CI job `ui`:
//
//   node scripts/desktop-cad-setup-rules.test.mjs
//
// The module sits in a folder without package.json, so it is imported as a
// data: URL module instead of by path.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const source = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../desktop/ui/js/cad-setup-rules.js");
const { USER_STEPS, cadSetupView } = await import("data:text/javascript;base64," + fs.readFileSync(source).toString("base64"));

let passed = 0;
function test(name, fn) {
  fn();
  passed++;
  console.log("ok - " + name);
}

const ipj = (filename, folder, item) => ({ filename, folder, item_number: item || "DOC-1", code: "A", state: "in_work" });
const levels = (v) => v.findings.map((f) => f.level);

test("one project file at the top: all good", () => {
  const v = cadSetupView({ default_cad: "inventor", project_files: [ipj("Rover.ipj", "", "DOC-7")] }, "Autodesk Inventor 2026");
  assert.equal(v.program, "Autodesk Inventor 2026");
  assert.deepEqual(v.files, [{ name: "Rover.ipj", where: "the top of the group", item: "DOC-7/A" }]);
  assert.deepEqual(levels(v), ["ok"]);
  assert.match(v.findings[0].text, /finds every part of the group/);
  assert.equal(v.userStep, USER_STEPS.inventor);
});

test("Inventor without a project file is a warning, other programs only a note", () => {
  const inventor = cadSetupView({ default_cad: "inventor", project_files: [] }, "Autodesk Inventor");
  assert.deepEqual(levels(inventor), ["warn"]);
  assert.match(inventor.findings[0].text, /Projects → New/);
  const sw = cadSetupView({ default_cad: "solidworks", project_files: [] }, "SOLIDWORKS");
  assert.deepEqual(levels(sw), ["note"]);
  assert.match(sw.userStep, /Referenced Documents/);
  const none = cadSetupView({ default_cad: "", project_files: [] }, "");
  assert.equal(none.program, "");
  assert.equal(none.userStep, "");
  assert.deepEqual(levels(none), ["note"]);
  // an unknown answer does not throw
  assert.deepEqual(cadSetupView(null, "").files, []);
});

test("two project files in one folder compete", () => {
  const v = cadSetupView({ default_cad: "inventor", project_files: [ipj("Rover.ipj", ""), ipj("Spare.ipj", "")] }, "Inventor");
  assert.deepEqual(levels(v), ["warn"]);
  assert.match(v.findings[0].text, /^2 project files at the top of the group \(Rover\.ipj, Spare\.ipj\)/);
  // the folder is compared ignoring case, as the file systems do
  const mixed = cadSetupView({ default_cad: "inventor", project_files: [ipj("a.ipj", "Design/Arm"), ipj("b.ipj", "design/arm")] }, "Inventor");
  assert.equal(mixed.findings[0].level, "warn");
  assert.match(mixed.findings[0].text, /in Design\/Arm/);
});

test("project files only below the top, and nested ones", () => {
  const below = cadSetupView({ default_cad: "inventor", project_files: [ipj("ARM.ipj", "Design/arm"), ipj("Leg.ipj", "Design/leg")] }, "Inventor");
  assert.deepEqual(levels(below), ["note"]);
  assert.equal(below.findings[0].text, "No project file at the top of the group: files outside Design/arm and Design/leg open without a project.");
  const nested = cadSetupView({ default_cad: "inventor", project_files: [ipj("Rover.ipj", ""), ipj("ARM.ipj", "Design/arm")] }, "Inventor");
  assert.deepEqual(levels(nested), ["note"]);
  assert.equal(nested.findings[0].text, "Design/arm has a project file of its own – files below it use that one, the rest of the group uses Rover.ipj.");
  const two = cadSetupView({ default_cad: "inventor", project_files: [ipj("Rover.ipj", ""), ipj("a.ipj", "x"), ipj("b.ipj", "y"), ipj("c.ipj", "z")] }, "Inventor");
  assert.match(two.findings[0].text, /^x, y and z have project files of their own – files below them use those/);
});

test("a cut list says so; every program of the guide has its user step", () => {
  const v = cadSetupView({ default_cad: "inventor", project_files: [ipj("Rover.ipj", "")], more: true }, "Inventor");
  assert.deepEqual(levels(v), ["ok", "note"]);
  assert.equal(v.findings[1].text, "Only the first 1 project files are listed.");
  assert.deepEqual(Object.keys(USER_STEPS).sort(), ["catia", "creo", "inventor", "nx", "solid-edge", "solidworks"]);
});

console.log(`${passed} tests passed`);
