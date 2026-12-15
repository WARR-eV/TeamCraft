// SPDX-License-Identifier: MPL-2.0
// Unit tests of desktop/ui/js/move-rules.js (*Move to…*: the request, the
// preview texts, the button that only moves what the preview showed, Undo
// and the local copies that follow).
// Plain Node.js, no packages; run by the CI job `ui`:
//
//   node scripts/desktop-move-rules.test.mjs
//
// The module sits in a folder without package.json, so it is imported as a
// data: URL module instead of by path.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const file = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../desktop/ui/js/move-rules.js");
const src = fs.readFileSync(file, "utf8");
const {
  moveButton, moveCount, moveDoneText, moveErrorText, moveFolderClean, moveFolderKnown, moveFolderMatches, moveFollowList,
  moveFollowText, moveLineText, moveMovable, movePlaceText, moveRequest, moveUndo
} = await import("data:text/javascript;base64," + Buffer.from(src).toString("base64"));

let n = 0;
function test(name, fn) { fn(); n++; console.log("ok - " + name); }

function line(extra) {
  return { file_id: "f1", filename: "Plate.ipt", item_number: "PRT-000001", code: "A", project_code: "ROVER",
           from: "Design", to: "Design/Brake", status: "move", used_by: [], ...extra };
}
function plan(lines) {
  return {
    lines,
    moving: lines.filter((l) => l.status === "move").length,
    refused: lines.filter((l) => l.status === "refused").length,
    new_folders: [], items_following: [], applied: false
  };
}

test("a typed folder is cleaned like the server stores it", () => {
  assert.equal(moveFolderClean("\\Design\\ Brake \\"), "Design/Brake");
  assert.equal(moveFolderClean("//a//b/"), "a/b");
  assert.equal(moveFolderClean("  "), "");
  assert.equal(moveFolderClean(null), "");
  assert.equal(movePlaceText(""), "the top of the group");
  assert.equal(moveCount(1), "1 file");
  assert.equal(moveCount(3), "3 files");
});

test("the request moves every file to the cleaned folder", () => {
  assert.deepEqual(moveRequest([{ file_id: "a" }, { file_id: "b" }], "x\\y", true), {
    files: [{ file: "a", folder: "x/y" }, { file: "b", folder: "x/y" }], dry_run: true
  });
  assert.equal(moveRequest([{ file_id: "a" }], "x").dry_run, false);
});

test("only the files the preview showed as movable are sent; Undo sends them back", () => {
  const p = plan([line(), line({ file_id: "f2", status: "refused", reason: "locked" }), line({ file_id: "f3", status: "unchanged", from: "Design/Brake" })]);
  assert.deepEqual(moveMovable(p), { files: [{ file: "f1", folder: "Design/Brake" }], dry_run: false });
  assert.deepEqual(moveUndo(p), { files: [{ file: "f1", folder: "Design" }], dry_run: false });
  assert.deepEqual(moveFollowList(p), [
    { file_id: "f1", project_code: "ROVER", filename: "Plate.ipt", from: "Design", to: "Design/Brake" }
  ]);
  assert.deepEqual(moveMovable(null).files, []);
});

test("the button works only for the preview of exactly the folder typed", () => {
  const p = plan([line(), line({ file_id: "f2" })]);
  assert.deepEqual(moveButton(p, "Design/Brake", "Design/Brake"), { enabled: true, label: "Move 2 files", note: "" });
  assert.equal(moveButton(p, " Design\\Brake ", "Design/Brake").enabled, true, "the same folder, typed differently");
  assert.equal(moveButton(p, "Design/Brak", "Design/Brake").enabled, false, "typed on, not checked yet");
  assert.equal(moveButton(null, "Design/Brake", null).enabled, false, "no preview yet");
  const some = plan([line(), line({ file_id: "f2", status: "refused" })]);
  const b = moveButton(some, "Design/Brake", "Design/Brake");
  assert.equal(b.label, "Move 1 file");
  assert.match(b.note, /1 file cannot move and stays where it is/);
  const none = plan([line({ status: "refused" })]);
  assert.equal(moveButton(none, "Design/Brake", "Design/Brake").enabled, false);
  assert.match(moveButton(none, "Design/Brake", "Design/Brake").note, /None of these files can move/);
  const same = plan([line({ status: "unchanged" })]);
  assert.match(moveButton(same, "Design/Brake", "Design/Brake").note, /in Design\/Brake already/);
});

test("the preview lines say what happens and why", () => {
  assert.deepEqual(moveLineText(line()), { text: "Plate.ipt: Design → Design/Brake", kind: "move", reason: "", usedBy: "" });
  const used = moveLineText(line({ used_by: ["ASM-000002/A Frame.iam"] }));
  assert.match(used.usedBy, /^Used by ASM-000002\/A Frame\.iam – open it once/);
  const refused = moveLineText(line({ status: "refused", reason: "Plate.ipt is checked out by Erika." }));
  assert.equal(refused.kind, "refused");
  assert.equal(refused.text, "Plate.ipt stays in Design");
  assert.equal(refused.reason, "Plate.ipt is checked out by Erika.");
  assert.equal(moveLineText(line({ status: "unchanged", to: "" })).text, "Plate.ipt is in the top of the group already");
});

test("the toast names the target and what happened to the local copies", () => {
  assert.equal(moveDoneText(plan([line(), line({ file_id: "f2" })])), "Moved 2 files to Design/Brake.");
  assert.equal(moveDoneText(plan([line(), line({ file_id: "f2", to: "Other" })])), "Moved 2 files.");
  assert.equal(moveFollowText([{ result: "moved" }]), "Your copy moved too.");
  assert.equal(moveFollowText([{ result: "moved" }, { result: "moved" }, { result: "not_here" }]), "Your 2 copies moved too.");
  assert.equal(moveFollowText([{ result: "not_here" }]), "");
  assert.equal(moveFollowText([{ result: "kept_open", filename: "A.ipt", message: "A.ipt is open in Inventor – close it there." }]),
    "A.ipt is open in Inventor – close it there.");
  assert.match(moveFollowText([{ result: "kept_taken", filename: "A.ipt" }, { result: "failed", filename: "B.ipt" }]),
    /^2 copies stayed at their old place on this computer: A\.ipt, B\.ipt\.$/);
  assert.equal(moveFollowText(null), "");
});

test("folder suggestions: starting with the text first, then containing it", () => {
  const all = ["Design", "Design/Brake", "Design/Bremse", "Old/Brake", "Zukaufteile"];
  assert.deepEqual(moveFolderMatches(all, "br", 10), ["Design/Brake", "Design/Bremse", "Old/Brake"]);
  assert.deepEqual(moveFolderMatches(all, "old", 10), ["Old/Brake"]);
  assert.deepEqual(moveFolderMatches(all, "des", 10), ["Design", "Design/Brake", "Design/Bremse"]);
  assert.deepEqual(moveFolderMatches(all, "", 2), ["Design", "Design/Brake"]);
  assert.equal(moveFolderKnown(all, "design/brake"), true);
  assert.equal(moveFolderKnown(all, "Design/New"), false);
  assert.equal(moveFolderKnown(all, ""), true, "the top always exists");
});

test("an older server without the move route says so", () => {
  assert.match(moveErrorText({ status: 405, message: "Method Not Allowed" }), /cannot move files yet – it needs TeamCraft 0\.2\.18/);
  assert.equal(moveErrorText({ status: 409, message: "Nothing was moved." }), "Nothing was moved.");
  assert.equal(moveErrorText("plain"), "plain");
  assert.equal(moveErrorText(null), "Unknown error");
});

console.log(`${n} tests passed`);
