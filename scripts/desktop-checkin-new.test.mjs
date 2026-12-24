// SPDX-License-Identifier: MPL-2.0
// Unit tests of desktop/ui/js/checkin-new-rules.js (new files in a check-in,
// #561: which new files are offered and ticked, the order the items are
// created in, the texts, the notice after the check-in).
// Plain Node.js, no packages; run by the CI job `ui`:
//
//   node scripts/desktop-checkin-new.test.mjs
//
// The module sits in a folder without package.json, so it is imported as a
// data: URL module instead of by path.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const source = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../desktop/ui/js/checkin-new-rules.js");
const {
  createdText, creationOrder, goneFiles, goneText, leftOutText, missingAfterCheckin, missingParents, missingText, newFileName,
  newFilesOffer, offerRowText, offerTexts, ownItemSuggestion, ownItemTexts, usedByRequest, withUsedFiles
} = await import("data:text/javascript;base64," + fs.readFileSync(source).toString("base64"));

let passed = 0;
function test(name, fn) {
  fn();
  passed++;
  console.log("ok - " + name);
}

// New on this computer after the designer saved: a new sub-assembly with a
// new part, and a test part nothing uses
const suggestion = (key, name, type, folder) => ({
  key, project: "ROVER", folder, name: name.replace(/\.[^.]+$/, ""), type,
  files: [{ name, rel: "ROVER/" + folder + "/" + name }]
});
const brake = suggestion("brake", "Break_assembly.iam", "assembly", "Design/Brake");
const plate = suggestion("plate", "Baseplate.ipt", "part", "Design/Brake");
const sketch = suggestion("sketch", "Sketch_test.ipt", "part", "Design");
const suggestions = [sketch, brake, plate];
const checkins = [{ rel: "ROVER/Design/Main assembly.iam", name: "Main assembly.iam" }];

test("the request reads the files being checked in and every new assembly", () => {
  const r = usedByRequest(checkins, suggestions);
  assert.deepEqual(r.sources, ["ROVER/Design/Main assembly.iam", "ROVER/Design/Brake/Break_assembly.iam"]);
  assert.deepEqual(r.from, [{ checkin: "Main assembly.iam" }, { key: "brake" }]);
  assert.deepEqual(r.names, ["Sketch_test.ipt", "Break_assembly.iam", "Baseplate.ipt"]);
  assert.deepEqual(r.keys, ["sketch", "brake", "plate"]);
  // a check-in without a path is not read (the working folder did not say where it is)
  assert.deepEqual(usedByRequest([{ name: "x.iam" }], []).sources, []);
});

test("used new files are ticked, also through a new sub-assembly", () => {
  const r = usedByRequest(checkins, suggestions);
  // Main assembly uses Break_assembly; Break_assembly uses Baseplate
  const offer = newFilesOffer(suggestions, r, [[1], [2]]);
  assert.deepEqual(offer.rows.map((row) => [newFileName(row.s), row.ticked, row.usedBy]), [
    ["Break_assembly.iam", true, "Main assembly.iam"],
    ["Baseplate.ipt", true, "Break_assembly.iam"],
    ["Sketch_test.ipt", false, null]
  ]);
  assert.deepEqual(offer.uses, { sketch: [], brake: ["plate"], plate: [] });
});

test("nothing ticked without an answer or without a reference", () => {
  const r = usedByRequest(checkins, suggestions);
  for (const answer of [null, [], [[], []]]) {
    const offer = newFilesOffer(suggestions, r, answer);
    assert.deepEqual(offer.rows.map((row) => row.ticked), [false, false, false]);
    // the others by name
    assert.deepEqual(offer.rows.map((row) => newFileName(row.s)), ["Baseplate.ipt", "Break_assembly.iam", "Sketch_test.ipt"]);
  }
});

test("a part used directly and by the sub-assembly is listed once, as used by the check-in", () => {
  const r = usedByRequest(checkins, suggestions);
  const offer = newFilesOffer(suggestions, r, [[2, 1], [2]]);
  assert.deepEqual(offer.rows.map((row) => [newFileName(row.s), row.usedBy]), [
    ["Baseplate.ipt", "Main assembly.iam"], ["Break_assembly.iam", "Main assembly.iam"], ["Sketch_test.ipt", null]]);
});

test("a new assembly that only an unticked file uses stays unticked", () => {
  const r = usedByRequest([], suggestions);
  const offer = newFilesOffer(suggestions, r, [[2]]);
  assert.deepEqual(offer.rows.map((row) => row.ticked), [false, false, false]);
  // but the order still knows that Break_assembly uses Baseplate
  assert.deepEqual(offer.uses.brake, ["plate"]);
});

test("parts are created first, then the assemblies that use them", () => {
  const sub = suggestion("sub", "Sub.iam", "assembly", "D");
  const top = suggestion("top", "Top.iam", "assembly", "D");
  const uses = { top: ["sub", "plate"], sub: ["plate"], plate: [], brake: [] };
  assert.deepEqual(creationOrder([top, sub, plate], uses).map((s) => s.key), ["plate", "sub", "top"]);
  assert.deepEqual(creationOrder([top, brake, plate, sub], uses).map((s) => s.key), ["plate", "sub", "top", "brake"]);
  // what was not chosen does not count
  assert.deepEqual(creationOrder([top], uses).map((s) => s.key), ["top"]);
  // two files naming each other: both created, each once
  const loop = { top: ["sub"], sub: ["top"] };
  assert.deepEqual(creationOrder([top, sub], loop).map((s) => s.key).sort(), ["sub", "top"]);
  assert.deepEqual(creationOrder([], uses), []);
});

test("the texts say what happens and what is left out", () => {
  const r = usedByRequest(checkins, suggestions);
  const offer = newFilesOffer(suggestions, r, [[1], [2]]);
  const texts = offerTexts(offer);
  assert.equal(texts.title, "3 new files are not in TeamCraft yet");
  assert.equal(texts.lead, "Break_assembly.iam is used by Main assembly.iam, which you are checking in. " +
    "Create items for the 2 ticked files first, so the BOM of Main assembly.iam includes them?");
  assert.equal(texts.go, "Create items and check in");
  assert.equal(texts.without, "Check in without them");
  assert.equal(offerTexts(offer, "continue").without, "Continue without them");
  assert.deepEqual(offerRowText(offer.rows[0]), { name: "Break_assembly.iam", detail: "new assembly in ROVER / Design/Brake, used by Main assembly.iam" });
  assert.deepEqual(offerRowText(offer.rows[2]), { name: "Sketch_test.ipt", detail: "new part in ROVER / Design, not used by anything you check in" });
  const one = newFilesOffer([plate], usedByRequest(checkins, [plate]), [[0]]);
  assert.equal(offerTexts(one).title, "1 new file is not in TeamCraft yet");
  assert.equal(offerTexts(one).lead, "Baseplate.ipt is used by Main assembly.iam, which you are checking in. " +
    "Create an item for it first, so the BOM of Main assembly.iam includes it?");
  const none = newFilesOffer([sketch], usedByRequest(checkins, [sketch]), [[]]);
  assert.match(offerTexts(none).lead, /^None of them is used by a file you are checking in\./);
  assert.equal(offerTexts(none).go, "Create the ticked items and check in");
  assert.equal(leftOutText(0), "");
  assert.equal(leftOutText(1), "1 new file is still only on this computer – Create items… under New on this computer adds it.");
  assert.equal(leftOutText(3), "3 new files are still only on this computer – Create items… under New on this computer adds them.");
  assert.equal(createdText(["PRT-1/A", "ASM-2/A"], [], []), "Created 2 items: PRT-1/A, ASM-2/A.");
  assert.equal(createdText([], ["Sketch: same name elsewhere"], ["Brake: offline"]),
    "No item created · not created: Sketch: same name elsewhere · failed: Brake: offline.");
});

test("after the check-in: new files the BOM step did not find", () => {
  const sent = [
    { ref: "ASM-1/A", bom: { not_in_teamcraft: ["BREAK_ASSEMBLY.iam", "Bought motor.stp"] } },
    { ref: "ASM-2/B", bom: { not_in_teamcraft: ["Break_assembly.iam", "Baseplate.ipt"] } },
    { ref: "PRT-3/A", bom: null }
  ];
  const missing = missingAfterCheckin(sent, suggestions);
  assert.deepEqual(missing.map((m) => [m.s.key, m.parent]), [["brake", "ASM-1/A"], ["plate", "ASM-2/B"]]);
  assert.equal(missingText(missing), "Break_assembly.iam and 1 more new file are used by what you checked in (ASM-1/A) but are not in TeamCraft yet.");
  assert.equal(missingText(missing.slice(0, 1)), "Break_assembly.iam is used by ASM-1/A but is not in TeamCraft yet.");
  assert.equal(missingText([]), "");
  assert.deepEqual(missingParents(missing), ["ASM-1/A", "ASM-2/B"]);
  // the notice creates what a missing sub-assembly uses too
  assert.deepEqual(withUsedFiles(["brake"], { brake: ["plate"], plate: [] }), ["brake", "plate"]);
  assert.deepEqual(withUsedFiles(["a"], { a: ["b"], b: ["a", "c"] }), ["a", "b", "c"], "each once, also in a cycle");
  assert.deepEqual(withUsedFiles([], {}), []);
  // a Creo iteration is the same file
  const creo = suggestion("creo", "bracket.prt.3", "part", "D");
  assert.deepEqual(missingAfterCheckin([{ ref: "ASM-9/A", bom: { not_in_teamcraft: ["bracket.prt"] } }], [creo]).map((m) => m.s.key), ["creo"]);
});

test("a new part next to a revision: New item by default, adding it is explained", () => {
  const t = ownItemTexts({ item_number: "PRT-000003", code: "A", name: "Brake_lever" });
  assert.deepEqual(t.options.map((o) => o.value), ["new", "add", "skip"], "New item is the first and default choice");
  assert.equal(t.options[0].label, "New item (recommended)");
  assert.equal(t.options[1].label, "Add to PRT-000003/A");
  assert.equal(t.warning, "Adds the file as a second file of PRT-000003 Brake_lever – usually wrong for a new part.");
  assert.match(t.note, /usually an item of its own, not a file of PRT-000003/);
  const s = ownItemSuggestion({ name: "Brake_lever.iam", path: "ROVER/Design/Brake/Brake_lever.iam" }, "/w/ROVER/Design/Brake/Brake_lever.iam", "assembly");
  assert.deepEqual(s, {
    key: "own:rover/design/brake/brake_lever.iam", project: "ROVER", folder: "Design/Brake", name: "Brake_lever", type: "assembly",
    files: [{ name: "Brake_lever.iam", path: "/w/ROVER/Design/Brake/Brake_lever.iam", rel: "ROVER/Design/Brake/Brake_lever.iam" }]
  });
  assert.equal(ownItemSuggestion({ name: "x.ipt", path: "ROVER/x.ipt" }, "/w/ROVER/x.ipt", "model").type, "part");
  assert.equal(ownItemSuggestion({ name: "x.ipt", path: "ROVER/x.ipt" }, "/w/ROVER/x.ipt", "part").folder, "");
});

test("a file renamed or deleted by hand is named, a file never fetched is not", () => {
  const files = [
    { name: "Bracket.stp", path: "ROVER/Design/Bracket.stp", state: "missing", base_version: 2 },
    { name: "Bracket.pdf", path: "ROVER/Design/Bracket.pdf", state: "missing", base_version: 1 },
    { name: "Never.stp", path: "ROVER/Design/Never.stp", state: "missing", base_version: null },
    { name: "Bracket.ipt", path: "ROVER/Design/Bracket.ipt", state: "modified", base_version: 3 }
  ];
  const loose = [
    { name: "Halter.STP", rel: "ROVER/design/Halter.STP" },
    { name: "Other.stp", rel: "ROVER/Design/Brake/Other.stp" },
    { name: "Note.txt", rel: "ROVER/Design/Note.txt" }
  ];
  const gone = goneFiles(files, loose);
  assert.deepEqual(gone, [{ name: "Bracket.stp", maybe: ["Halter.STP"] }, { name: "Bracket.pdf", maybe: [] }],
    "same folder and extension, ignoring case");
  assert.equal(goneText(gone), "Not in the working folder: Bracket.stp (renamed to Halter.STP?), Bracket.pdf. The server keeps its version of them. " +
    "Changes in a renamed file are not checked in – give the file its old name back first.");
  assert.match(goneText(gone.slice(1)), /its version of it\./);
  assert.equal(goneText(goneFiles(files.slice(2), loose)), "");
  assert.deepEqual(goneFiles(null, null), []);
});

console.log(`${passed} tests passed`);
