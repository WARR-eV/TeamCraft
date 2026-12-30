// SPDX-License-Identifier: MPL-2.0
// Unit tests of desktop/ui/js/checkin-all-rules.js (the *Check in all*
// dialog: its rows, the grey suggestions, the comments it checks in with and
// how wide it grows).
// Plain Node.js, no packages; run by the CI job `ui`:
//
//   node scripts/desktop-checkin-all-rules.test.mjs
//
// The module sits in a folder without package.json, so it is imported as a
// data: URL module instead of by path.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const file = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../desktop/ui/js/checkin-all-rules.js");
const src = fs.readFileSync(file, "utf8");
const {
  COMMENT_MAX, DEFAULT_COMMENT, checkedInText, changeSuggestion, checkinAllIntro, checkinAllRows, commentFor, dialogWidth, deletedNotice, goneNotice, nameList
} = await import("data:text/javascript;base64," + Buffer.from(src).toString("base64"));

let n = 0;
function test(name, fn) { fn(); n++; console.log("ok - " + name); }

test("file names are listed short", () => {
  assert.equal(nameList(["Design/a.ipt"]), "a.ipt");
  assert.equal(nameList(["a.ipt", "b.ipt"]), "a.ipt and b.ipt");
  assert.equal(nameList(["a.ipt", "b.ipt", "c.ipt"]), "a.ipt, b.ipt and c.ipt");
  assert.equal(nameList(["a.ipt", "b.ipt", "c.ipt", "d.ipt"]), "a.ipt and 3 more files");
  assert.equal(nameList([]), "");
});

test("the suggestion says what happened to which file", () => {
  assert.equal(changeSuggestion({ upload: ["a.ipt"] }), "Updated a.ipt");
  assert.equal(changeSuggestion({ upload: ["a.ipt", "b.step"], added: ["b.step"], moved: [] }), "Updated a.ipt, added b.step");
  assert.equal(changeSuggestion({ upload: ["b.step"], added: ["b.step"] }), "Added b.step");
  assert.equal(changeSuggestion({ upload: ["a.ipt", "c.iam"], moved: ["c.iam"] }), "Updated a.ipt, moved c.iam");
  assert.equal(changeSuggestion({ upload: [] }), DEFAULT_COMMENT);
  // an older desktop report without added/moved: everything counts as updated
  assert.equal(changeSuggestion({ upload: ["a.ipt", "b.ipt"] }), "Updated a.ipt and b.ipt");
});

test("an empty field checks in with its suggestion, a typed one with the text in one line", () => {
  assert.equal(commentFor("", "Updated a.ipt"), "Updated a.ipt");
  assert.equal(commentFor("   ", "Updated a.ipt"), "Updated a.ipt");
  assert.equal(commentFor("  wall 2 → 2.5 mm ", "Updated a.ipt"), "wall 2 → 2.5 mm");
  assert.equal(commentFor("first line\r\n second", "x"), "first line second");
  assert.equal(commentFor("", ""), DEFAULT_COMMENT);
  assert.equal(commentFor("x".repeat(COMMENT_MAX + 10), "s").length, COMMENT_MAX);
});

const checkouts = [
  { id: "r1", item_number: "PRT-1", code: "A", name: "Bracket with a very long name", thumbnail_file_id: "f1", thumbnail_sha256: "s1" },
  { id: "r2", item_number: "PRT-2", code: "B", name: "Plate" },
  { id: "r3", item_number: "PRT-3", code: "A", name: "Cover" },
  { id: "r4", item_number: "PRT-4", code: "A", name: "Shaft" },
  { id: "r5", item_number: "PRT-5", code: "A", name: "Nut" }
];
const report = {
  changed: [
    { id: "r1", item: "PRT-1", code: "A", upload: ["bracket.ipt"], added: [], moved: [], conflicts: [] },
    { id: "r2", item: "PRT-2", code: "B", upload: ["plate.ipt"], added: [], moved: [], conflicts: ["plate.idw"] }
  ],
  clean: [{ id: "r3", item: "PRT-3", code: "A" }, { id: "r5", item: "PRT-5", code: "A" }],
  unreadable: [[{ id: "r4", item: "PRT-4", code: "A" }, "folder missing"]]
};

test("the rows: checked in with changes, kept with a note, then the ones without changes", () => {
  const rows = checkinAllRows(checkouts, report);
  assert.deepEqual(rows.changed.map((r) => r.id), ["r1"]);
  assert.equal(rows.changed[0].name, "Bracket with a very long name");
  assert.equal(rows.changed[0].suggestion, "Updated bracket.ipt");
  assert.equal(rows.changed[0].entry.thumbnail_file_id, "f1", "the picture comes from the worklist row");
  assert.equal(rows.changed[0].title, "PRT-1/A – Bracket with a very long name – bracket.ipt");
  assert.deepEqual(rows.kept.map((r) => r.id), ["r2", "r4"]);
  assert.match(rows.kept[0].note, /^Conflict in plate\.idw – stays checked out/);
  assert.match(rows.kept[1].note, /folder missing/);
  assert.equal(rows.kept[0].suggestion, undefined, "a kept row has no field");
  assert.deepEqual(rows.clean.map((r) => r.id), ["r3", "r5"], "in the worklist's order");
});

test("a check-out missing from the worklist still gets a row with its number", () => {
  const rows = checkinAllRows([], { changed: [{ id: "x", item: "ASM-9", code: "C", upload: ["a.iam"] }], clean: [], unreadable: [] });
  assert.equal(rows.changed[0].name, "ASM-9");
  assert.equal(rows.changed[0].entry, null);
  assert.equal(rows.changed[0].title, "ASM-9/C – a.iam");
});

test("files renamed or deleted by hand are named, also in a check-out without changes", () => {
  const rows = checkinAllRows(checkouts, { ...report, gone: [["r3", ["cover.stp"]], ["r4", ["shaft.stp"]]] });
  assert.equal(goneNotice(rows), "Not in the working folder: cover.stp (PRT-3/A). The server keeps its version. " +
    "Changes in a renamed file are not checked in – give the file its old name back first.", "PRT-4 stays checked out anyway");
  assert.equal(goneNotice(checkinAllRows(checkouts, report)), "");
});

test("a renamed file is named with the new file beside it; deleted files with what to do", () => {
  const rows = checkinAllRows(checkouts, {
    ...report, gone: [["r3", [{ name: "cover.stp", path: "ROVER/cover.stp" }]]], deleted: [["r3", ["old.txt"]]]
  });
  assert.match(goneNotice(rows, (path) => path === "ROVER/cover.stp" ? ["lid.stp"] : []),
    /^Not in the working folder: cover\.stp \(renamed to lid\.stp\?\) \(PRT-3\/A\)\./);
  assert.match(goneNotice(rows), /^Not in the working folder: cover\.stp \(PRT-3\/A\)\./);
  assert.match(deletedNotice(rows), /^Deleted on the server, your changes stay on this computer: old\.txt \(PRT-3\/A\)\. /);
  assert.equal(deletedNotice(checkinAllRows(checkouts, report)), "");
});

test("the text on top names what happens", () => {
  const rows = checkinAllRows(checkouts, report);
  const text = checkinAllIntro(rows);
  assert.match(text, /^1 checked-out item has changed files\. Describe each change/);
  assert.match(text, /2 items stay checked out/);
  assert.match(text, /2 check-outs without changes are checked in too – this releases their locks\.$/);
  const onlyClean = checkinAllIntro({ changed: [], kept: [], clean: [{}] });
  assert.equal(onlyClean, "None of your check-outs has changed files. 1 check-out without changes is checked in too – this releases its lock.");
});

test("the dialog grows with the longest text up to 16:9 of its height, then the field wraps", () => {
  const m = { base: 760, field: 400, height: 540, viewport: 1800 };
  assert.equal(dialogWidth({ ...m, needed: 100 }), 760, "short text: as it opened");
  assert.equal(dialogWidth({ ...m, needed: 500 }), 860, "grows by what the text needs beyond the field");
  assert.equal(dialogWidth({ ...m, needed: 5000 }), 960, "at most 16:9 of 540 px");
  assert.equal(dialogWidth({ ...m, needed: 5000, viewport: 900 }), 900, "never wider than the window allows");
  assert.equal(dialogWidth({ ...m, needed: 5000, height: 200 }), 760, "a short dialog does not grow, its field wraps at once");
  assert.equal(dialogWidth({ ...m, needed: 401.2 }), 762, "rounded up: no wrap for a pixel");
});

test("the result line", () => {
  assert.equal(checkedInText(1), "1 check-out checked in");
  assert.equal(checkedInText(3, "2 items created"), "3 check-outs checked in – 2 items created");
});

console.log(`1..${n}`);
