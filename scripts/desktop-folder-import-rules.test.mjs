// SPDX-License-Identifier: MPL-2.0
// Unit tests of desktop/ui/js/folder-import-rules.js (what *Import a CAD
// folder* creates). Plain Node.js, no packages; run by the CI job `ui`:
//
//   node scripts/desktop-folder-import-rules.test.mjs
//
// The module sits in a folder without package.json, so it is imported as a
// data: URL module instead of by path.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const file = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../desktop/ui/js/folder-import-rules.js");
const src = fs.readFileSync(file, "utf8");
const { importDone, importFolders, logKey, planImport } = await import("data:text/javascript;base64," + Buffer.from(src).toString("base64"));

let n = 0;
function test(name, fn) { fn(); n++; console.log("ok - " + name); }

const kinds = { ipt: "part", iam: "assembly", idw: "drawing", step: "exchange", prt: "model", asm: "assembly", ipj: "project" };
const plan = (rels, opts) => planImport({
  folder_name: "Rover", ignored: 0, files: rels.map((rel) => ({ rel, name: rel.split("/").pop(), path: "/cad/" + rel }))
}, kinds, { extras: true, ...opts });
/** The plan as "type name number: files". */
const lines = (p) => p.items.map((i) => `${i.type} ${i.name} ${i.number || "-"}: ${i.files.map((f) => f.rel).join(", ")}`);

test("one item per model file, with the drawing and exports of its name", () => {
  assert.deepEqual(lines(plan(["Wheel.ipt", "Wheel.idw", "Wheel.step", "Wheel.pdf", "Rover.iam", "Rover.ipj"])), [
    "assembly Rover -: Rover.iam, Rover.ipj",
    "part Wheel -: Wheel.idw, Wheel.ipt, Wheel.step, Wheel.pdf"
  ]);
  assert.deepEqual(lines(plan(["notes.txt", "Plan.idw"])), ["document Plan -: Plan.idw", "document Project files – Rover -: notes.txt"]);
});

test("an assembly and a part of the same name are two items", () => {
  assert.deepEqual(lines(plan(["Motor.iam", "Motor.ipt", "Motor.idw"])),
    ["part Motor -: Motor.ipt", "assembly Motor -: Motor.iam, Motor.idw"]);
  // NX and Creo parts share .prt
  assert.deepEqual(lines(plan(["frame.asm.3", "frame.prt.7", "frame.prt.6"])),
    ["part frame -: frame.prt.7", "assembly frame -: frame.asm.3"]);
});

test("a drawing goes with the model in its folder, else with the assembly", () => {
  assert.deepEqual(lines(plan(["parts/Motor.ipt", "parts/Motor.idw", "Motor.iam", "exports/Motor.step"])),
    ["part Motor -: parts/Motor.idw, parts/Motor.ipt", "assembly Motor -: exports/Motor.step, Motor.iam"]);
});

test("only one of the two takes its number from the file name", () => {
  assert.deepEqual(plan(["Motor.iam", "Motor.ipt", "Wheel.ipt"], { numbersFromNames: true }).items.map((i) => [i.type, i.number]),
    [["part", null], ["assembly", "MOTOR"], ["part", "WHEEL"]]);
});

test("a file name in two folders is imported once and reported", () => {
  const p = plan(["a/Wheel.ipt", "b/Wheel.ipt"]);
  assert.deepEqual(lines(p), ["part Wheel -: a/Wheel.ipt"]);
  assert.deepEqual(p.duplicates, ["b/Wheel.ipt – same name as a/Wheel.ipt"]);
});

test("every file keeps its folder", () => {
  assert.deepEqual(importFolders(plan(["parts/Wheel.ipt", "Wheel.idw"]).items[0].files, "Rover"),
    { "Wheel.ipt": "Rover/parts", "Wheel.idw": "Rover" });
});

test("an earlier run: done, unfinished, and both models in one item", () => {
  const [part, assembly] = plan(["Motor.iam", "Motor.ipt"]).items;
  assert.equal(importDone({}, part), false);
  assert.equal(importDone({ [part.key]: "PRT-1" }, part), true);
  assert.equal(importDone({ [part.key]: "PRT-1" }, assembly), false, "the assembly is still to do");
  assert.equal(importDone({ [part.key]: { number: "PRT-1", pending: true } }, part), false);
  // imported by an earlier version as one item: not imported a second time
  assert.equal(importDone({ motor: "ASM-1" }, part), true);
  assert.equal(importDone({ motor: "ASM-1" }, assembly), true);
  const [wheel] = plan(["Wheel.ipt"]).items;
  assert.equal(importDone({ wheel: "PRT-2" }, wheel), true);
});

test("one of the two left the folder: the other is not imported again", () => {
  const log = { "motor\u0000part": "PRT-1", "motor\u0000assembly": "ASM-1" };
  for (const rel of ["Motor.iam", "Motor.ipt", "Motor.idw"]) {
    assert.equal(importDone(log, plan([rel]).items[0]), true, rel);
  }
  // only the other one was imported so far: still to do
  assert.equal(importDone({ "motor\u0000part": "PRT-1" }, plan(["Motor.iam"]).items[0]), false);
  // unfinished: completed under the key it has, not created a second time
  const pending = { "motor\u0000assembly": { number: "ASM-1", pending: true } };
  const [alone] = plan(["Motor.iam"]).items;
  assert.equal(importDone(pending, alone), false);
  assert.equal(logKey(pending, alone), "motor\u0000assembly");
});

console.log(`${n} tests passed`);
