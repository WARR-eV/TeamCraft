// SPDX-License-Identifier: MPL-2.0
// Unit tests of desktop/ui/js/person-rules.js (the page of a person and its
// STL export, #608: initials, the files of the check-ins, the deviation, the
// file names, the estimate, the result). Plain Node.js, no packages; run by
// the CI job `ui`:
//
//   node scripts/desktop-person-rules.test.mjs
//
// The module sits in a folder without package.json, so it is imported as a
// data: URL module instead of by path.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const file = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../desktop/ui/js/person-rules.js");
const src = fs.readFileSync(file, "utf8");
const { checkinFilesText, estimateSeconds, estimateText, parseDeviation, personInitials, stlFiles, stlNames, stlResult, stlSummary } = await import(
  "data:text/javascript;base64," + Buffer.from(src).toString("base64"));

let n = 0;
function test(name, fn) { fn(); n++; console.log("ok - " + name); }

const MIB = 1024 * 1024;
const near = (got, want) => assert.ok(Math.abs(got - want) < 1e-9, `${got} is not ${want}`);

test("a person gets the first letters of the first and the last word", () => {
  assert.equal(personInitials({ display_name: "Chassis Design Lead" }), "CL");
  assert.equal(personInitials({ display_name: "leo (test)" }), "LT");
  assert.equal(personInitials({ display_name: "östlund" }), "Ö");
  assert.equal(personInitials({ display_name: "", username: "u-17" }), "U1");
  assert.equal(personInitials({ display_name: "–" }), "?");
  assert.equal(personInitials(null), "?");
});

test("a check-in names its first files and counts the others", () => {
  const files = (count) => Array.from({ length: count }, (_, i) => ({ filename: `f${i + 1}.step`, version: i + 1 }));
  assert.equal(checkinFilesText({ files: files(2), file_count: 2 }), "f1.step v1, f2.step v2");
  assert.equal(checkinFilesText({ files: files(5), file_count: 7 }), "f1.step v1, f2.step v2, f3.step v3, f4.step v4 and 3 more");
  assert.equal(checkinFilesText({ files: [], file_count: 0 }), "");
  assert.equal(checkinFilesText(null), "");
});

test("only files with an STL source are offered, newer versions are marked", () => {
  const files = stlFiles([
    { item_number: "PRT-1", code: "A", files: [
      { id: "f1", filename: "bracket.step", size_bytes: 10, stl: "tessellated", version: 2, current_version: 3 },
      { id: "f2", filename: "notes.txt", size_bytes: 5, stl: null, version: 1, current_version: 1 },
    ] },
    { item_number: "PRT-2", code: "B", files: [
      { id: "f3", filename: "plate.ipt", size_bytes: 20, stl: "preview", version: 1, current_version: 1 },
    ] },
  ]);
  assert.deepEqual(files, [
    { id: "f1", filename: "bracket.step", item_number: "PRT-1", code: "A", size_bytes: 10, tessellated: true, newer: true, ticked: false },
    { id: "f3", filename: "plate.ipt", item_number: "PRT-2", code: "B", size_bytes: 20, tessellated: false, newer: false, ticked: true },
  ]);
  // a CAD file with its STEP export: only the STEP file is ticked, unless
  // somebody else changed that one since
  const file = (filename, stl, current = 1) => ({ id: filename, filename, size_bytes: 1, stl, version: 1, current_version: current });
  const ticked = (...list) => stlFiles([{ item_number: "PRT-3", code: "A", files: list }]).filter((f) => f.ticked).map((f) => f.filename);
  assert.deepEqual(ticked(file("Cover.ipt", "preview"), file("cover.step", "tessellated"), file("pin.ipt", "preview")), ["cover.step", "pin.ipt"]);
  assert.deepEqual(ticked(file("cover.ipt", "preview"), file("cover.step", "tessellated", 2)), ["cover.ipt"]);
  assert.deepEqual(stlFiles(undefined), []);
  assert.deepEqual(stlFiles([{ item_number: "PRT-1", code: "A" }]), []);
});

test("a deviation is a number within the bounds of the server", () => {
  for (const [text, mm] of [["0.01", 0.01], [" 0,05 ", 0.05], [".5", 0.5], ["1.", 1], ["0.001", 0.001], ["10", 10]]) {
    assert.equal(parseDeviation(text), mm, text);
  }
  for (const text of ["", "0", "0.0009", "10.01", "-1", "1e-2", "0.0.1", "fine", null, undefined]) {
    assert.equal(parseDeviation(text), null, String(text));
  }
});

test("the names of the STL files are unique, whatever the case", () => {
  const names = (...list) => stlNames(list.map((filename) => ({ filename })));
  assert.deepEqual(names("bracket.step", "Bracket.ipt", "bracket.prt.3", "engine.v2.stp"),
    ["bracket.stl", "Bracket (2).stl", "bracket (3).stl", "engine.v2.stl"]);
  assert.deepEqual(names("part", "", "constructor.step"), ["part.stl", "part (2).stl", "constructor.stl"]);
  assert.deepEqual(names("a (2).step", "a.step", "a.ipt"), ["a (2).stl", "a.stl", "a (3).stl"]);
});

test("the estimate grows with size, number and fineness, up to the time limit", () => {
  const step = (mib) => ({ size_bytes: mib * MIB, tessellated: true });
  const mesh = (mib) => ({ size_bytes: mib * MIB, tessellated: false });
  near(estimateSeconds([], 0.01), 0);
  near(estimateSeconds([step(1)], 0.01), 5);
  near(estimateSeconds([step(1), step(1)], 0.01), 10);
  near(estimateSeconds([step(1)], 0.0025), 10);
  near(estimateSeconds([step(1)], 0.001), 15);
  near(estimateSeconds([step(1)], 10), 2.5);
  near(estimateSeconds([step(100)], 0.01), 180);
  // no deviation for a file with its own triangles
  near(estimateSeconds([mesh(10)], 0.001), 2.5);
  near(estimateSeconds([{ tessellated: true }], 0.01), 1);
});

test("the estimate as text", () => {
  assert.deepEqual([0, 3, 12, 50, 54, 89, 300, 7200].map(estimateText),
    ["", "a few seconds", "about 20 s", "about 50 s", "about 1 min", "about 1 min", "about 5 min", "about 2 h"]);
});

test("the summary names files, size and estimate", () => {
  const size = (bytes) => bytes + " B";
  const one = [{ size_bytes: 1000, tessellated: true }];
  assert.equal(stlSummary([], 0.01, size), "No file is ticked.");
  assert.equal(stlSummary(one, 0.01, size), "1 file, 1000 B – estimated time: a few seconds");
  assert.equal(stlSummary(one.concat(one), null, size), "2 files, 2000 B", "no estimate without a deviation");
});

test("the result counts the files and names those that failed", () => {
  const result = (total, done, failed, stopped) => stlResult({ total, done, failed, stopped });
  assert.deepEqual(result(1, ["a.stl"], [], false), { title: "1 STL file written", problems: [] });
  assert.deepEqual(result(3, ["a.stl", "b.stl", "c.stl"], [], false).title, "3 STL files written");
  assert.deepEqual(result(3, ["a.stl", "b.stl"], [{ filename: "c.step", message: "Not a STEP file." }], false),
    { title: "2 of 3 STL files written, 1 failed", problems: ["c.step: Not a STEP file."] });
  assert.equal(result(3, ["a.stl"], [], true).title, "Stopped – 1 of 3 STL files written");
});

console.log(`${n} tests passed`);
