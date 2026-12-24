// SPDX-License-Identifier: MPL-2.0
// Unit tests of desktop/ui/js/quick-search-rules.js (the live suggestions
// under the search field of the title bar, #583: rows, keys, texts).
// Plain Node.js, no packages; run by the CI job `ui`:
//
//   node scripts/desktop-quick-search.test.mjs
//
// The module sits in a folder without package.json, so it is imported as a
// data: URL module instead of by path.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const file = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../desktop/ui/js/quick-search-rules.js");
const src = fs.readFileSync(file, "utf8");
const { QUICK_MIN_CHARS, quickEnter, quickHint, quickMove, quickQuery, quickRows, quickStatus, resultCount } = await import(
  "data:text/javascript;base64," + Buffer.from(src).toString("base64"));

let n = 0;
function test(name, fn) { fn(); n++; console.log("ok - " + name); }

const item = (number, extra) => Object.assign({ number, latest_code: "A", name: "Part " + number }, extra || {});

test("a text shorter than two characters is not looked up", () => {
  assert.equal(QUICK_MIN_CHARS, 2);
  assert.equal(quickQuery(""), "");
  assert.equal(quickQuery(" b "), "");
  assert.equal(quickQuery(null), "");
  assert.equal(quickQuery("  br "), "br");
});

test("matches first, similar items after a heading, last the full search", () => {
  const rows = quickRows([item("PRT-1"), item("PRT-9", { similar: true }), item("PRT-2"), item("PRT-8", { similar: true })], "brak");
  assert.deepEqual(rows.map((r) => r.kind === "item" ? r.item.number : "all:" + r.query),
    ["PRT-1", "PRT-2", "PRT-9", "PRT-8", "all:brak"]);
  assert.deepEqual(rows.map((r) => !!r.first_similar), [false, false, true, false, false]);
});

test("without similar items there is no heading; without items only the full search", () => {
  assert.ok(quickRows([item("PRT-1")], "pr").every((r) => !r.first_similar));
  assert.deepEqual(quickRows([], "zz"), [{ kind: "all", query: "zz" }]);
  assert.deepEqual(quickRows(null, "zz"), [{ kind: "all", query: "zz" }]);
  // only similar items: the heading goes before the first row
  assert.equal(quickRows([item("PRT-9", { similar: true })], "brakt")[0].first_similar, true);
});

test("the arrow keys move through the rows and wrap around", () => {
  assert.equal(quickMove(-1, 3, "ArrowDown"), 0);
  assert.equal(quickMove(0, 3, "ArrowDown"), 1);
  assert.equal(quickMove(2, 3, "ArrowDown"), 0);
  assert.equal(quickMove(-1, 3, "ArrowUp"), 2);
  assert.equal(quickMove(0, 3, "ArrowUp"), 2);
  assert.equal(quickMove(1, 3, "Home"), 1);
  assert.equal(quickMove(0, 0, "ArrowDown"), -1);
});

test("Enter opens the highlighted item, otherwise it searches everything", () => {
  const rows = quickRows([item("PRT-1"), item("PRT-2")], "prt");
  assert.equal(quickEnter(rows, 1).open.number, "PRT-2");
  assert.deepEqual(quickEnter(rows, -1), { search: true });
  assert.deepEqual(quickEnter(rows, 2), { search: true }, "the last row is the full search");
  assert.deepEqual(quickEnter(null, 0), { search: true });
});

test("people come after the matches and before the similar items (#608)", () => {
  const people = [{ id: "u1", username: "leo", display_name: "Leo" }, { id: "u2", username: "leonie", display_name: "Leonie" }];
  const rows = quickRows([item("PRT-1"), item("PRT-9", { similar: true })], "leo", people);
  assert.deepEqual(rows.map((r) => r.kind), ["item", "person", "person", "item", "all"]);
  assert.deepEqual(rows.map((r) => !!r.first_person), [false, true, false, false, false]);
  assert.deepEqual(rows.map((r) => !!r.first_similar), [false, false, false, true, false]);
  assert.deepEqual(quickEnter(rows, 2), { person: people[1] });
  assert.equal(quickEnter(rows, 3).open.number, "PRT-9");
  // an older server, a failed lookup or a damaged entry: no person row
  assert.deepEqual(quickRows([], "leo", undefined), [{ kind: "all", query: "leo" }]);
  assert.deepEqual(quickRows([], "leo", [null, { username: "leo" }]), [{ kind: "all", query: "leo" }]);
  assert.equal(quickStatus([], "leo", people), "2 people – ↑/↓ and Enter open one");
  assert.equal(quickStatus([item("PRT-1")], "leo", people.slice(0, 1)), "1 match, 1 person – ↑/↓ and Enter open one");
});

test("the hint says why an item is listed", () => {
  assert.equal(quickHint(item("PRT-1")), "");
  assert.equal(quickHint(item("PRT-1", { matched_file: "bracket.ipt" })), "Found in bracket.ipt");
  assert.equal(quickHint(item("PRT-1", { similar: true })), "Similar number or name");
  assert.equal(quickHint(null), "");
});

test("the status counts matches and similar items", () => {
  assert.equal(quickStatus([item("PRT-1")], "prt"), "1 match – ↑/↓ and Enter open one");
  assert.equal(quickStatus([item("PRT-1"), item("PRT-2"), item("PRT-9", { similar: true })], "prt"),
    "2 matches, 1 similar – ↑/↓ and Enter open one");
  assert.match(quickStatus([], "zz"), /No item matches “zz” – Enter searches everything/);
});

test("the full search says when it shows only the first results", () => {
  assert.equal(resultCount(0, 0, "zz"), "0 results for “zz”");
  assert.equal(resultCount(1, 1, "prt"), "1 result for “prt”");
  assert.equal(resultCount(200, 200, "prt"), "200 results for “prt”");
  assert.equal(resultCount(381, 200, "e"), "381 results for “e” – the first 200 are shown, add a word to find fewer");
});

console.log(`${n} tests passed`);
