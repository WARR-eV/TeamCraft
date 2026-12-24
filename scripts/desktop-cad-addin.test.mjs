// SPDX-License-Identifier: MPL-2.0
// Unit tests of desktop/ui/js/cad-addin-rules.js (what a request of a CAD
// add-in comes to). Plain Node.js, no packages; run by the CI job `ui`:
//
//   node scripts/desktop-cad-addin.test.mjs
//
// The modules sit in a folder without package.json, so they are imported as
// data: URL modules instead of by path.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const js = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../desktop/ui/js");
const load = (name) => import("data:text/javascript;base64," + fs.readFileSync(path.join(js, name)).toString("base64"));
const { cadProgramName, checkOutPicks, newFileTarget, placeFile, watchedGets } = await load("cad-addin-rules.js");
const { outdatedGets, planLocalChanges } = await load("local-changes.js");
const { KEY_GUARD_MS, keyGuard } = await load("key-guard-rules.js");

let passed = 0;
function test(name, fn) {
  fn();
  passed++;
  console.log("ok - " + name);
}

test("the CAD program by its name", () => {
  assert.equal(cadProgramName("inventor"), "Inventor");
  assert.equal(cadProgramName(""), "The CAD program");
  assert.equal(cadProgramName("nx"), "Nx");
});

test("Place in Inventor only with an active assembly and an Inventor part or assembly", () => {
  const files = (...names) => names.map((filename) => ({ filename }));
  const target = { name: "chassis.iam", program: "inventor", connection: 1 };
  assert.equal(placeFile(null, files("a.ipt")), null);
  assert.equal(placeFile(undefined, files("a.ipt")), null);
  assert.equal(placeFile(target, files("a.stp", "a.idw")), null);
  assert.equal(placeFile(target, undefined), null);
  assert.equal(placeFile(target, files("a.idw", "Bracket.IPT")), "Bracket.IPT");
  assert.equal(placeFile(target, files("a.ipt", "z.iam", "b.iam")), "b.iam");
  assert.equal(placeFile(target, files("Chassis.iam")), null);
});

test("a check-out of several lists each revision once", () => {
  const item = (o) => Object.assign({ item: "PRT-1", revision: "A", project: "ROVER", file: "ROVER/a.ipt" }, o);
  assert.deepEqual(checkOutPicks([item(), item({ file: "ROVER/a.idw" }), item({ item: "PRT-2", file: "ROVER/sub/b.ipt" }),
    item({ item: "prt-1", revision: "a" }), item({ revision: "B", project: null })]), [
    { project: "ROVER", item: "PRT-1", code: "A", file: "a.ipt" },
    { project: "ROVER", item: "PRT-2", code: "A", file: "b.ipt" },
    { project: null, item: "PRT-1", code: "B", file: "a.ipt" }
  ]);
  assert.deepEqual(checkOutPicks(undefined), []);
});

test("get outdated takes only watched files, never a changed file or a conflict", () => {
  const file = (name, state) => ({ name, path: "ROVER/" + name, state, server_version: 3, base_version: 2,
    writable: false, without_checkout: false });
  const plan = planLocalChanges({ revisions: [
    { project: "ROVER", item: "PRT-1", code: "A", checked_out: false, compared: true, inaccessible: false, error: null,
      dir: "/ws", files: [file("open.ipt", "outdated"), file("closed.ipt", "outdated"), file("mine.ipt", "modified"),
        file("both.ipt", "conflict")] },
    { project: "ROVER", item: "PRT-2", code: "A", checked_out: false, compared: true, inaccessible: false, error: null,
      dir: "/ws", files: [file("other.ipt", "outdated")] }
  ], truncated: false, compared: 5, tracked: 5 });
  const watched = ["rover/Open.ipt", "ROVER/mine.ipt", "ROVER/both.ipt"].map((f) => ({ file: f }));
  assert.deepEqual(watchedGets(outdatedGets(plan), watched),
    [{ project: "ROVER", item: "PRT-1", code: "A", only: ["ROVER/open.ipt"] }]);
  assert.deepEqual(watchedGets(outdatedGets(plan), []), []);
});

test("a new item is the entry of New on this computer that has the file", () => {
  const f = (rel) => ({ rel, path: "/ws/" + rel, name: rel.split("/").pop() });
  const suggestion = { name: "new-part", type: "part", files: [f("ROVER/new-part.ipt"), f("ROVER/new-part.idw")] };
  const nf = { plan: { suggestions: [suggestion], other: [f("ROVER/sheet.idw")],
    additions: [{ file: f("ROVER/bought.stp"), owner: { item: "PRT-1", revision: "A" } }] } };
  assert.equal(newFileTarget(nf, "rover/New-Part.ipt").suggestion, suggestion);
  assert.equal(newFileTarget(nf, "ROVER/sheet.idw").file.path, "/ws/ROVER/sheet.idw");
  assert.equal(newFileTarget(nf, "ROVER/bought.stp").addition.owner.item, "PRT-1");
  assert.equal(newFileTarget(nf, "ROVER/sub/new-part.ipt"), null);
  assert.equal(newFileTarget(null, "ROVER/new-part.ipt"), null);
});

test("a dialog a request opened takes no Enter, Space or Escape in its first second", () => {
  const blocks = keyGuard(5000);
  for (const key of ["Enter", " ", "Escape"]) {
    assert.equal(blocks("keydown", key, false, 5000), true);
    assert.equal(blocks("keydown", key, false, 5000 + KEY_GUARD_MS - 1), true);
    assert.equal(blocks("keyup", key, false, 5000 + KEY_GUARD_MS - 1), true);
    assert.equal(blocks("keydown", key, false, 5000 + KEY_GUARD_MS), false);
    assert.equal(blocks("keyup", key, false, 5001 + KEY_GUARD_MS), false);
  }
});

test("a key held from before confirms nothing, however long it is held", () => {
  const blocks = keyGuard(0);
  // held when the dialog opened: only repeats and the release reach it
  assert.equal(blocks("keydown", "Enter", true, 4000), true);
  assert.equal(blocks("keyup", "Enter", false, 4100), true);
  // pressed during the first second and held beyond it
  assert.equal(blocks("keydown", " ", false, 10), true);
  assert.equal(blocks("keydown", " ", true, 3000), true);
  assert.equal(blocks("keyup", " ", false, 3100), true);
  // then the keyboard works as always, held keys too
  assert.equal(blocks("keydown", "Enter", false, 5000), false);
  assert.equal(blocks("keydown", "Enter", true, 5500), false);
  assert.equal(blocks("keyup", "Enter", false, 5600), false);
  // a release without a press of its own does not click a button
  assert.equal(blocks("keyup", " ", false, 6000), true);
});

test("other keys are never held back", () => {
  const blocks = keyGuard(0);
  for (const key of ["Tab", "a", "ArrowDown"]) {
    assert.equal(blocks("keydown", key, false, 0), false);
    assert.equal(blocks("keydown", key, true, 0), false);
    assert.equal(blocks("keyup", key, false, 0), false);
  }
});

console.log(passed + " tests passed");
