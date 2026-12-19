// SPDX-License-Identifier: MPL-2.0
// Unit tests of desktop/ui/js/checkin-bom.js (*Update the BOM from the CAD
// file* at check-in, #407: when the box is offered, the result line).
// Plain Node.js, no packages; run by the CI job `ui`:
//
//   node scripts/desktop-checkin-bom.test.mjs
//
// The module sits in a folder without package.json, so it is imported as a
// data: URL module instead of by path.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const source = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../desktop/ui/js/checkin-bom.js");
const { bomBoxLabel, bomBoxTitle, bomCheckins, bomStructureFile, offerBomUpdate, checkinBomText } =
  await import("data:text/javascript;base64," + fs.readFileSync(source).toString("base64"));

let passed = 0;
function test(name, fn) {
  fn();
  passed++;
  console.log("ok - " + name);
}

const kinds = { iam: "assembly", sldasm: "assembly", asm: "assembly", ipt: "part", prt: "model", stp: "exchange", pdf: "document" };

test("assembly formats and SolidCraft designs offer the box", () => {
  assert.equal(bomStructureFile(["Wagon.iam"], kinds), true);
  assert.equal(bomStructureFile(["Pump.SLDASM"], kinds), true);
  assert.equal(bomStructureFile(["cart.sc"], {}), true);
  assert.equal(bomStructureFile(["cart.solidcraft"], {}), true, "the second SolidCraft extension");
  assert.equal(bomStructureFile(["bracket.asm.7"], kinds), true, "a Creo iteration");
});

test("parts, drawings and documents do not", () => {
  assert.equal(bomStructureFile(["Bolt.ipt", "Bolt.pdf"], kinds), false);
  assert.equal(bomStructureFile([], kinds), false);
  assert.equal(bomStructureFile(["README"], kinds), false);
  assert.equal(bomStructureFile(["bolt.ipt.3"], kinds), false);
  assert.equal(bomStructureFile(null, kinds), false);
  // NX and Creo parts are .prt, every part gets a STEP export: the server decides
  assert.equal(bomStructureFile(["frame.prt"], kinds), false);
  assert.equal(bomStructureFile(["pump.STEP", "pump.stp"], kinds), false);
});

test("the server's structure flag and assembly items offer the box", () => {
  const files = (...names) => names.map((name) => ({ name }));
  assert.equal(offerBomUpdate({ bom_structure: true, files: files("frame.prt") }, { item_type: "part" }, kinds), true);
  assert.equal(offerBomUpdate({ bom_structure: false, files: files("frame.prt", "frame.stp") }, { item_type: "part" }, kinds), false);
  assert.equal(offerBomUpdate({ files: files("frame.prt") }, { item_type: "assembly" }, kinds), true, "an assembly item");
  assert.equal(offerBomUpdate({ files: files("Wagon.iam") }, { item_type: "part" }, kinds), true);
  assert.equal(offerBomUpdate({ files: files("cart.solidcraft") }, null, {}), true);
  assert.equal(offerBomUpdate(null, null, kinds), false);
});

test("the result line says what changed", () => {
  assert.equal(checkinBomText(null), "");
  assert.equal(checkinBomText({ added: [], updated: [], kept_not_in_cad: [], not_in_teamcraft: [], refused: [] }), "");
  assert.equal(checkinBomText({
    added: ["PRT-1", "PRT-2", "PRT-3", "PRT-4"], updated: ["PRT-5"], kept_not_in_cad: ["PRT-000012"],
    not_in_teamcraft: ["Lager.ipt"], refused: []
  }), "BOM: 4 lines added, 1 quantity changed · not in TeamCraft: Lager.ipt · no longer in the CAD file: PRT-000012 (kept)");
});

test("nothing changed: no line, even with something to report", () => {
  assert.equal(checkinBomText({ added: [], updated: [], kept_not_in_cad: ["PRT-9"], not_in_teamcraft: ["x.ipt"], refused: [] }), "");
  assert.equal(checkinBomText({ added: [], updated: [], refused: [{ child: "ASM-1", reason: "circular" }] }),
    "BOM unchanged · refused (circular): ASM-1");
  assert.equal(checkinBomText({ added: ["PRT-1"], updated: ["PRT-2", "PRT-3"] }), "BOM: 1 line added, 2 quantities changed");
});

test("Check in all / Check in selected: the box covers the check-ins with an assembly file, never a conflict", () => {
  const changed = [
    { item: "ASM-46", code: "A", upload: ["Main 4.3.iam"], conflicts: [] },
    { item: "PRT-3", code: "A", upload: ["Lever.ipt"], conflicts: [] },
    { item: "ASM-90", code: "A", upload: ["Brake.iam", "Brake.stp"], conflicts: [] },
    { item: "ASM-12", code: "A", upload: ["Frame.iam"], conflicts: ["Frame.iam"] }
  ];
  const list = bomCheckins(changed, kinds);
  assert.deepEqual(list.map((c) => c.item), ["ASM-46", "ASM-90"]);
  assert.equal(bomBoxLabel(list, kinds), "BOM Update all", "several assemblies: the short label");
  const title = bomBoxTitle(list, kinds);
  assert.match(title, /^Updates the BOM of each of the 2 assemblies you check in \(Main 4\.3\.iam, Brake\.iam\) from its CAD file/);
  assert.match(title, /never removes a line/);
  assert.deepEqual(bomCheckins([changed[1]], kinds), [], "parts only: no box");
  assert.deepEqual(bomCheckins([], kinds), []);
});

test("one assembly: the label names it, the tooltip explains it", () => {
  const one = bomCheckins([{ item: "ASM-90", code: "A", upload: ["Brake.iam", "Brake.stp"], conflicts: [] }], kinds);
  assert.match(bomBoxLabel(one, kinds), /^Update the BOM from the CAD file \(Brake\.iam\) – .*never removes a line$/);
  assert.match(bomBoxTitle(one, kinds), /^Updates the BOM of the assembly you check in \(Brake\.iam\) from its CAD file/);
});

test("the tooltip names at most ten assembly files", () => {
  const many = "ABCDEFGHIJKL".split("").map((n) => ({ item: n, code: "A", upload: [n + ".iam"], conflicts: [] }));
  assert.equal(bomBoxLabel(bomCheckins(many, kinds), kinds), "BOM Update all");
  assert.match(bomBoxTitle(bomCheckins(many, kinds), kinds), /each of the 12 assemblies you check in \(A\.iam, B\.iam, .*J\.iam and 2 more\)/);
});

console.log(passed + " tests passed");
