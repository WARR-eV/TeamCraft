// SPDX-License-Identifier: MPL-2.0
// Unit tests of desktop/ui/js/get-rules.js (whether a Get left the working
// folder complete enough to open the main CAD file – #348).
// Plain Node.js, no packages; run by the CI job `ui`:
//
//   node scripts/desktop-get-rules.test.mjs
//
// The module sits in a folder without package.json, so it is imported as a
// data: URL module instead of by path.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const file = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../desktop/ui/js/get-rules.js");
const src = fs.readFileSync(file, "utf8");
const { addDownload, allPages, checkoutSummary, downloadParts, downloadSummary, getSizeText, groupsGetResult, incompleteGet, mergeGotGroups, notOpenedText, rememberGroups } = await import(
  "data:text/javascript;base64," + Buffer.from(src).toString("base64"));

let n = 0;
function test(name, fn) { fn(); n++; console.log("ok - " + name); }

const done = { cancelled: false, failed: [], kept: [], clashes: [], unresolved: [], missing_references: [] };

const { unknownCopies, unknownCopiesText } = await import("data:text/javascript;base64," + Buffer.from(src).toString("base64"));
test("files that differ from the server and were not copied here by TeamCraft", () => {
  const files = [
    { name: "mine.prt", state: "modified", server_version: 3, base_version: 2 },
    { name: "usb.prt", state: "modified", server_version: 3, base_version: null },
    { name: "new.prt", state: "new", server_version: null, base_version: null },
    { name: "same.prt", state: "up_to_date", server_version: 1, base_version: null },
  ];
  assert.deepEqual(unknownCopies(files).map((f) => f.name), ["usb.prt"]);
  assert.deepEqual(unknownCopies(undefined), []);
  assert.equal(unknownCopiesText([]), null);
  assert.equal(unknownCopiesText(unknownCopies(files)), "Not copied here by TeamCraft: usb.prt. TeamCraft cannot tell which version it is based on. " +
    "A check-in replaces v3 on the server without a conflict check – compare first.");
  assert.match(unknownCopiesText([files[1], { name: "b.prt", server_version: 5 }]), /usb\.prt, b\.prt\. .*they are based on\. A check-in replaces v3 of usb\.prt, v5 of b\.prt on the server/);
});

test("a complete Get opens", () => {
  assert.equal(incompleteGet(done), null);
});

test("a stopped Get does not open (#348)", () => {
  const why = incompleteGet({ ...done, cancelled: true, downloaded: ["a.iam"] });
  assert.match(why, /stopped/);
});

test("failed files do not open, counted", () => {
  assert.equal(incompleteGet({ ...done, failed: ["a.ipt: timeout"] }), "1 file could not be copied");
  assert.equal(incompleteGet({ ...done, failed: ["a", "b"] }), "2 files could not be copied");
});

test("the stop is named before failures", () => {
  assert.match(incompleteGet({ ...done, cancelled: true, failed: ["a"] }), /stopped/);
});

test("kept files, clashes and missing references still open", () => {
  assert.equal(incompleteGet({ ...done, kept: ["a.ipt"], clashes: [{ path: "x" }], missing_references: ["y.ipt"] }), null);
});

test("no result (an open without a Get) opens", () => {
  assert.equal(incompleteGet(null), null);
  assert.equal(incompleteGet(undefined), null);
  assert.equal(incompleteGet({}), null);
});

test("the note names the file and what to do", () => {
  const t = notOpenedText("Rover.iam", "1 file could not be copied");
  assert.equal(t, "Rover.iam was not opened: 1 file could not be copied. Get the files again, then open it.");
});

test("the end of Get project groups says plainly that it is done (#449)", () => {
  const tally = (more) => Object.assign({ items: 0, files: 0, kept: 0, skipped: 0, clashes: 0, errors: [] }, more);
  const ok = groupsGetResult(tally({ items: 12, files: 30 }), false, ["DRV"]);
  assert.equal(ok.outcome, "done");
  assert.equal(ok.title, "Done: DRV is in your working folder");
  assert.deepEqual(ok.lines, ["12 items got, 30 files copied"]);
  assert.deepEqual(ok.problems, []);
  // two groups, nothing new to copy, with the counts worth naming
  const again = groupsGetResult(tally({ items: 1, files: 0, kept: 1, skipped: 2 }), false, ["A", "B"]);
  assert.equal(again.title, "Done: A, B are in your working folder");
  assert.deepEqual(again.lines, ["1 item got, 0 files copied (everything was up to date)", "1 locally modified file kept",
    "2 items without a released revision skipped"]);
  // a failed item is a problem, listed in full
  const bad = groupsGetResult(tally({ items: 3, files: 3, errors: ["PRT-1: denied", "PRT-2: gone"] }), false, ["DRV"]);
  assert.equal(bad.outcome, "problems");
  assert.equal(bad.title, "Finished with problems: DRV");
  assert.deepEqual(bad.problems, ["PRT-1: denied", "PRT-2: gone"]);
  // stopped wins over problems
  assert.equal(groupsGetResult(tally({ errors: ["x"] }), true, ["DRV"]).outcome, "stopped");
});

const tally = (more) => Object.assign({ items: 0, files: 0, kept: 0, skipped: 0, clashes: 0, errors: [] }, more);

test("'everything was up to date' only when the items got were unchanged (#449)", () => {
  // every download failed (server offline)
  const failed = groupsGetResult(tally({ errors: ["PRT-1: offline", "PRT-2: offline"] }), false, ["DRV"]);
  assert.equal(failed.outcome, "problems");
  assert.deepEqual(failed.lines, ["0 items got, 0 files copied"]);
  // some items up to date, others failed
  assert.deepEqual(groupsGetResult(tally({ items: 2, errors: ["PRT-3: denied"] }), false, ["DRV"]).lines,
    ["2 items got, 0 files copied"]);
  // stopped before the first download
  const stopped = groupsGetResult(tally(), true, ["A", "B"]);
  assert.equal(stopped.title, "Stopped – the working folder has only part of A, B");
  assert.deepEqual(stopped.lines, ["0 items got, 0 files copied"]);
  // stopped after unchanged items: still not "up to date"
  assert.deepEqual(groupsGetResult(tally({ items: 3 }), true, ["A"]).lines, ["3 items got, 0 files copied"]);
});

test("every item skipped: nothing to get, not 'done' with up to date (#449)", () => {
  const r = groupsGetResult(tally({ skipped: 4 }), false, ["DRV"]);
  assert.equal(r.outcome, "done");
  assert.equal(r.title, "Nothing to get: no item in DRV has a released revision");
  assert.deepEqual(r.lines, ["0 items got, 0 files copied", "4 items without a released revision skipped"]);
});

test("a name clash is listed once, with the problems (#449)", () => {
  const done = tally({ items: 2, files: 1 });
  addDownload(done, "PRT-1", { downloaded: ["x.ipt"], kept: [], failed: [], clashes: [] });
  addDownload(done, "PRT-2", { downloaded: [], kept: [], failed: [], clashes: [{ path: "PRT-2", file: "x.ipt", with: "PRT-1" }] });
  const r = groupsGetResult(done, false, ["A", "B"]);
  assert.equal(r.outcome, "problems");
  assert.equal(r.title, "Finished with problems: A, B");
  assert.deepEqual(r.problems, ["PRT-2: x.ipt – taken by PRT-1"]);
  assert.deepEqual(r.lines, ["4 items got, 2 files copied", "The name clash is listed below – nothing was overwritten"]);
  assert.equal(r.lines.some((l) => /1 name clash/.test(l)), false, "the clash is not counted again");
  addDownload(done, "PRT-3", { downloaded: [], kept: [], failed: [], clashes: [{ path: "PRT-3", file: "x.ipt", with: "PRT-1" }] });
  assert.equal(groupsGetResult(done, false, ["A", "B"]).lines[1], "The name clashes are listed below – nothing was overwritten");
});

test("the result tolerates missing codes and errors, and copies the problems", () => {
  assert.equal(groupsGetResult(tally({ items: 1, files: 1 }), false, null).outcome, "done");
  assert.equal(groupsGetResult(tally({ items: 1, files: 1 }), false, undefined).outcome, "done");
  const noErrors = { items: 1, files: 1, kept: 0, skipped: 0, clashes: 0 };
  assert.deepEqual(groupsGetResult(noErrors, false, ["A"]).problems, []);
  const done = tally({ errors: ["a"] });
  const r = groupsGetResult(done, false, ["A"]);
  r.problems.push("b");
  assert.deepEqual(done.errors, ["a"], "changing the result leaves the tally alone");
});

test("addDownload counts a download and names its problems", () => {
  const done = tally();
  const cancelled = addDownload(done, "PRT-7", {
    downloaded: ["a.ipt", "b.ipt"], kept: ["c.ipt"], failed: ["d.ipt: timeout"],
    clashes: [{ path: "DRV/x", file: "e.ipt", with: "PRT-8" }], cancelled: false
  });
  assert.equal(cancelled, false);
  assert.deepEqual(done, { items: 1, files: 2, kept: 1, skipped: 0, clashes: 1,
    errors: ["PRT-7: d.ipt: timeout", "DRV/x: e.ipt – taken by PRT-8"] });
  assert.equal(addDownload(done, "PRT-9", { downloaded: [], kept: [], failed: [], clashes: [], cancelled: true }), true);
  assert.equal(done.items, 2);
  // missing lists count as empty
  assert.equal(addDownload(done, "PRT-10", {}), false);
  assert.equal(done.items, 3);
});

test("only a complete 'latest' Get remembers its groups", () => {
  assert.equal(rememberGroups(tally({ items: 3, files: 3 }), false, "latest"), true);
  assert.equal(rememberGroups(tally({ items: 3 }), true, "latest"), false, "stopped");
  assert.equal(rememberGroups(tally({ errors: ["x"] }), false, "latest"), false, "a failed item");
  assert.equal(rememberGroups(tally({ clashes: 1 }), false, "latest"), false, "a name clash");
  assert.equal(rememberGroups(tally({ items: 3 }), false, "released"), false, "released revisions only");
});

test("the got groups merge without duplicates, strings only, the last 200", () => {
  assert.deepEqual(mergeGotGroups(["A", "B"], ["B", "C", "A"]), ["A", "B", "C"]);
  assert.deepEqual(mergeGotGroups(["A", 3, null, { x: 1 }], [7, "B"]), ["A", "B"]);
  assert.deepEqual(mergeGotGroups("A,B", ["C"]), ["C"], "a stored value that is no list counts as empty");
  assert.deepEqual(mergeGotGroups(null, null), []);
  const many = Array.from({ length: 250 }, (_, i) => "G" + i);
  const kept = mergeGotGroups(many, ["NEW"]);
  assert.equal(kept.length, 200);
  assert.equal(kept[0], "G51");
  assert.equal(kept[199], "NEW");
});

test("the size line of Get project groups (#422)", () => {
  const mb = (b) => b + " B";
  const rover = { items: 3, latest_files: 3, latest_bytes: 15, released_items: 1, released_files: 2, released_bytes: 10 };
  const rocket = { items: 1, latest_files: 1, latest_bytes: 5, released_items: 0, released_files: 0, released_bytes: 0 };
  assert.equal(getSizeText([rover], "latest", mb), "Up to 15 B: 3 files of 3 items – files already up to date on this computer are skipped.");
  assert.equal(getSizeText([rover, rocket], "latest", mb), "Up to 20 B: 4 files of 4 items – files already up to date on this computer are skipped.");
  assert.equal(getSizeText([rover, rocket], "released", mb),
    "Up to 10 B: 2 files of 1 released item (3 items without a release are skipped) – files already up to date on this computer are skipped.");
  assert.equal(getSizeText([{ items: 1, latest_files: 1, latest_bytes: 5, released_items: 1, released_files: 1, released_bytes: 5 }], "released", mb),
    "Up to 5 B: 1 file of 1 released item – files already up to date on this computer are skipped.");
  // still counting, a server without the route, nothing ticked, empty groups
  assert.equal(getSizeText([rover, null], "latest", mb), "Counting the files of the chosen groups …");
  assert.equal(getSizeText([rover, false], "latest", mb), "");
  assert.equal(getSizeText([], "latest", mb), "");
  const empty = { items: 0, latest_files: 0, latest_bytes: 0, released_items: 0, released_files: 0, released_bytes: 0 };
  assert.equal(getSizeText([empty], "latest", mb), "The chosen group has no items yet.");
  assert.equal(getSizeText([empty, empty], "released", mb), "The chosen groups have no items yet.");
});


test("the result line of a Get in the task list: its counts, in order", () => {
  const r = { ...done, downloaded: ["a", "b"], up_to_date: 5, kept: ["c"], moved: ["d"], restricted_lines: 0 };
  assert.deepEqual(downloadParts(r), ["2 file(s) copied", "1 file(s) moved to their new place", "5 up to date", "1 locally modified file(s) kept"]);
  assert.equal(downloadSummary(r), "2 file(s) copied · 1 file(s) moved to their new place · 5 up to date · 1 locally modified file(s) kept");
  assert.deepEqual(downloadParts({ ...done, cancelled: true, failed: ["x"], clashes: [{}], restricted_lines: 2 }),
    ["Stopped", "1 name clash(es)", "1 failed", "2 restricted line(s) skipped – items of project groups you are not a member of"]);
  assert.equal(downloadSummary({ ...done, downloaded: [] }), "The working folder is up to date");
  assert.deepEqual(downloadParts(null), []);
});

test("the result line of a check-out: the backend's sentence, else the counts of its Get", () => {
  assert.equal(checkoutSummary({ ...done, summary: "Checked out with 4 parts" }), "Checked out with 4 parts");
  assert.equal(checkoutSummary({ ...done, downloaded: ["a"] }), "1 file(s) copied");
  assert.equal(checkoutSummary(null), "The working folder is up to date");
});

/** A server list of `total` entries that gives at most `max` at once. */
const pages = async (total, max) => {
  const asked = [];
  const got = await allPages(async (offset) => {
    asked.push(offset);
    return { total, items: Array.from({ length: Math.max(0, Math.min(max, total - offset)) }, (_, i) => offset + i) };
  });
  return { asked, got };
};
const over = await pages(507, 500), exact = await pages(500, 500), none = await pages(0, 500);
const shrunk = await allPages(async (offset) => ({ total: 600, items: offset ? [] : [1, 2] }));
test("a list in pages is read to its end", () => {
  assert.equal(over.got.length, 507);
  assert.equal(over.got[506], 506, "the newest item is there");
  assert.deepEqual(over.asked, [0, 500]);
  assert.deepEqual(exact.asked, [0], "no request for an empty page");
  assert.deepEqual([none.got, none.asked], [[], [0]]);
  assert.deepEqual(shrunk, [1, 2], "an empty page ends it: items went away meanwhile");
});

console.log(`${n} tests passed`);
