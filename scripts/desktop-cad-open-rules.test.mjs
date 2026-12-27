// SPDX-License-Identifier: MPL-2.0
// Unit tests of desktop/ui/js/cad-open-rules.js (the model state and design
// view an Inventor assembly opens in, #656: when there is a choice, what one
// click opens, what is remembered).
// Plain Node.js, no packages; run by the CI job `ui`:
//
//   node scripts/desktop-cad-open-rules.test.mjs
//
// The module sits in a folder without package.json, so it is imported as a
// data: URL module instead of by path.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const source = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../desktop/ui/js/cad-open-rules.js");
const { PICKS_MAX, canChoose, choiceRows, choiceText, hasOpenChoice, openChoice, openOptions, pickOf, rememberPick } =
  await import("data:text/javascript;base64," + fs.readFileSync(source).toString("base64"));

let passed = 0;
function test(name, fn) {
  fn();
  passed++;
  console.log("ok - " + name);
}

const view = (name) => ({ name, hidden: 0 });
/** An assembly with three model states and two design views, saved in Lightweight and Front. */
const answer = {
  active: "Front", views: [view("[Primary]"), view("Front")],
  // as `design_views_json` of the server sends them
  active_model_state: "Lightweight", model_states: [{ name: "[Primary]" }, { name: "Lightweight" }, { name: "Open lid" }]
};

test("only an Inventor assembly has the choice", () => {
  assert.equal(hasOpenChoice({ format_info: { preview: "inventor-assembly" } }), true);
  assert.equal(hasOpenChoice({ format_info: { preview: "inventor-part" } }), false);
  assert.equal(hasOpenChoice({ format_info: null }), false);
  assert.equal(hasOpenChoice(null), false);
});

test("the server's answer: names, and what the file was saved with", () => {
  assert.deepEqual(openOptions(answer), {
    states: ["[Primary]", "Lightweight", "Open lid"], state: "Lightweight", views: ["[Primary]", "Front"], view: "Front"
  });
  // plain names are read too
  assert.deepEqual(openOptions({ model_states: ["[Primary]", "Lightweight", { name: 3 }, { name: "" }] }).states,
    ["[Primary]", "Lightweight"]);
  // an older server, a file without model states, no design view read
  const older = openOptions({ active: null, views: [view("[Primary]"), view("Front")] });
  assert.deepEqual(older, { states: [], state: null, views: ["[Primary]", "Front"], view: null });
  assert.deepEqual(openOptions({ active: null, views: [], model_states: [], active_model_state: null }),
    { states: [], state: null, views: [], view: null });
  // an active name that is not in the list, doubles and broken entries
  assert.deepEqual(openOptions({ active: "Gone", views: [view("A"), view("A"), null, {}, view("")], model_states: "x", active_model_state: "x" }),
    { states: [], state: null, views: ["A"], view: null });
  assert.deepEqual(openOptions(null), { states: [], state: null, views: [], view: null });
});

test("nothing to choose with one model state and one design view", () => {
  const one = openOptions({ active: "[Primary]", views: [view("[Primary]")], active_model_state: "[Primary]", model_states: ["[Primary]"] });
  assert.equal(canChoose(one), false);
  assert.equal(openChoice(one, { model_state: "[Primary]", design_view: null }), null);
  assert.equal(canChoose(null), false);
  assert.equal(canChoose(openOptions(answer)), true);
  // two design views alone, two model states alone
  assert.equal(canChoose(openOptions({ views: [view("A"), view("B")] })), true);
  assert.equal(canChoose(openOptions({ views: [view("A")], model_states: ["[Primary]", "B"] })), true);
});

test("without a pick the file opens as it was saved", () => {
  assert.deepEqual(openChoice(openOptions(answer), null), { model_state: "Lightweight", design_view: "Front", picked: false });
  // one of them unknown: only the other is passed on
  const views = openOptions({ active: "Front", views: [view("[Primary]"), view("Front")] });
  assert.deepEqual(openChoice(views, null), { model_state: null, design_view: "Front", picked: false });
  // what Inventor opens by itself is not passed on, and neither is nothing
  const primary = Object.assign({}, answer, { active: "[Primary]", active_model_state: "[Primary]" });
  assert.equal(openChoice(openOptions(primary), null), null);
  const unknown = Object.assign({}, answer, { active: null, active_model_state: null });
  assert.equal(openChoice(openOptions(unknown), null), null);
});

test("the last pick counts as long as the file has it", () => {
  const options = openOptions(answer);
  assert.deepEqual(openChoice(options, { model_state: "Open lid", design_view: "[Primary]" }),
    { model_state: "Open lid", design_view: "[Primary]", picked: true });
  // a picked [Primary] is a pick
  assert.deepEqual(openChoice(options, { model_state: "[Primary]", design_view: null }),
    { model_state: "[Primary]", design_view: "Front", picked: true });
  // one name is gone from the file: dropped, the other one stays
  assert.deepEqual(openChoice(options, { model_state: "Old state", design_view: "[Primary]" }),
    { model_state: "Lightweight", design_view: "[Primary]", picked: true });
  // both are gone: as if nothing had been picked
  assert.deepEqual(openChoice(options, { model_state: "Old state", design_view: "Old view" }),
    { model_state: "Lightweight", design_view: "Front", picked: false });
});

test("the server did not tell: the pick goes on as it is", () => {
  assert.deepEqual(openChoice(null, { item: "ASM-1", model_state: "Lightweight", design_view: null }),
    { model_state: "Lightweight", design_view: null, picked: true });
  assert.deepEqual(openChoice(null, { model_state: null, design_view: "Front" }),
    { model_state: null, design_view: "Front", picked: true });
  assert.equal(openChoice(null, { model_state: null, design_view: null }), null);
  assert.equal(openChoice(null, null), null);
});

test("the lists of the dialog start with what the file says", () => {
  assert.deepEqual(choiceRows(["[Primary]", "Front"], "Front", null), [
    { value: "", text: "As saved in the file (Front)", selected: true },
    { value: "[Primary]", text: "[Primary]", selected: false },
    { value: "Front", text: "Front", selected: false }
  ]);
  const picked = choiceRows(["[Primary]", "Front"], null, "Front");
  assert.equal(picked[0].text, "As Inventor opens it");
  assert.deepEqual(picked.map((r) => r.selected), [false, false, true]);
  // a remembered name the file no longer has
  assert.deepEqual(choiceRows(["[Primary]", "Front"], null, "Gone").map((r) => r.selected), [true, false, false]);
});

test("a choice in words", () => {
  assert.equal(choiceText({ model_state: "Lightweight", design_view: "Front" }), "Lightweight · Front");
  assert.equal(choiceText({ model_state: null, design_view: "Front" }), "Front");
  assert.equal(choiceText({ model_state: "A".repeat(40), design_view: "B".repeat(41) }), "A".repeat(40) + " · " + "B".repeat(39) + "…");
  assert.equal(choiceText(null), "");
});

test("picks are kept per item, the newest first, and forgotten with nothing picked", () => {
  let list = rememberPick(null, "ASM-1", { model_state: "Lightweight", design_view: "" });
  assert.deepEqual(list, [{ item: "ASM-1", model_state: "Lightweight", design_view: null }]);
  list = rememberPick(list, "ASM-2", { model_state: null, design_view: "Front" });
  list = rememberPick(list, "ASM-1", { model_state: "Open lid", design_view: "Front" });
  assert.deepEqual(list.map((e) => e.item), ["ASM-1", "ASM-2"]);
  assert.equal(pickOf(list, "ASM-1").model_state, "Open lid");
  assert.equal(pickOf(list, "ASM-3"), null);
  assert.deepEqual(rememberPick(list, "ASM-1", { model_state: "", design_view: "" }).map((e) => e.item), ["ASM-2"]);
  // the oldest go
  assert.deepEqual(rememberPick(list, "ASM-3", { model_state: "A", design_view: null }, 2).map((e) => e.item), ["ASM-3", "ASM-1"]);
  let many = [];
  for (let i = 0; i < PICKS_MAX + 5; i++) many = rememberPick(many, "ASM-" + i, { model_state: "A", design_view: null });
  assert.equal(many.length, PICKS_MAX);
  assert.equal(pickOf(many, "ASM-0"), null);
});

test("a broken store is no pick", () => {
  assert.equal(pickOf("nonsense", "ASM-1"), null);
  assert.equal(pickOf([null, 3, { item: "ASM-1" }, { item: "ASM-1", model_state: 4, design_view: null }], "ASM-1"), null);
  assert.deepEqual(rememberPick([null, { item: 7 }], "ASM-1", { model_state: "A", design_view: null }),
    [{ item: "ASM-1", model_state: "A", design_view: null }]);
});

console.log(`${passed} tests passed`);
