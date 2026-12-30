// SPDX-License-Identifier: MPL-2.0
// Unit tests of desktop/ui/js/graph-rules.js (which neighbours the Graph
// sub-tab draws – #518 – and its notes – #519).
// Plain Node.js, no packages; run by the CI job `ui`:
//
//   node scripts/desktop-graph-rules.test.mjs
//
// The module sits in a folder without package.json, so it is imported as a
// data: URL module instead of by path.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const file = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../desktop/ui/js/graph-rules.js");
const src = fs.readFileSync(file, "utf8");
const { componentsPath, graphAloneText, graphAssemblies, graphMissingText, graphSkippedText, hiddenMark, neighbours,
  nodeTags, placedChoice, stateLines } = await import(
  "data:text/javascript;base64," + Buffer.from(src).toString("base64"));

let n = 0;
function test(name, fn) { fn(); n++; console.log("ok - " + name); }

const noRefs = { outgoing: [], incoming: [], files: [], file_referrers: [], impacts: [] };
function part(extra) {
  return { rev: { item_number: "PRT-000009", code: "A", item_type: "part" }, bom: [], refs: noRefs, ...extra };
}
function usage(number, code, extra) {
  return { parent_number: number, parent_code: code, parent_name: number + " assembly", parent_state: "in_work",
           find_number: 10, quantity: 2, ...extra };
}
const brief = (list) => list.map((x) => `${x.dir}:${x.rel}:${x.number}/${x.code}`);

test("a part used in an assembly's BOM draws the assembly above it (#518)", () => {
  const nodes = neighbours(part({ whereUsed: [usage("ASM-000003", "B")] }));
  assert.deepEqual(brief(nodes), ["up:used-by:ASM-000003/B"]);
  assert.equal(nodes[0].type, null, "the type comes with the details (enrich)");
  assert.equal(nodes[0].inBom, true);
  assert.equal(nodes[0].state, "in_work");
  assert.equal(nodes[0].name, "ASM-000003 assembly");
  assert.equal(nodes[0].qty, undefined, "a parent shows no quantity chip");
});

test("several revisions of one parent: the newest (the first row) is drawn once", () => {
  const nodes = neighbours(part({ whereUsed: [usage("ASM-000003", "C"), usage("ASM-000003", "B"), usage("ASM-000005", "A")] }));
  assert.deepEqual(brief(nodes), ["up:used-by:ASM-000003/C", "up:used-by:ASM-000005/A"]);
});

test("without the where-used list (not loaded, an older server) the graph has the references only", () => {
  assert.deepEqual(neighbours(part({})), []);
  const refs = { ...noRefs, incoming: [{ from_number: "DRW-000001", from_code: "A", from_state: "released", from_name: "Drawing" }] };
  assert.deepEqual(brief(neighbours(part({ refs }))), ["up:used-by:DRW-000001/A"]);
});

test("a BOM parent that also references the item is one node, marked as BOM parent", () => {
  const refs = { ...noRefs,
    incoming: [{ from_number: "ASM-000003", from_code: "B", from_state: "in_work", from_name: "Frame" }],
    file_referrers: [{ item_number: "ASM-000003", revision_code: "B", revision_state: "in_work", item_name: "Frame", filename: "frame.iam" }] };
  const nodes = neighbours(part({ refs, whereUsed: [usage("ASM-000003", "B")] }));
  assert.deepEqual(brief(nodes), ["up:used-by:ASM-000003/B"]);
  assert.equal(nodes[0].inBom, true);
  assert.equal(nodes[0].via, undefined);
});

test("a row without a revision code is not drawn (nothing to open)", () => {
  assert.deepEqual(neighbours(part({ whereUsed: [usage("ASM-000003", "")] })), []);
});

test("an assembly: BOM children and references below, parents above; instances add up", () => {
  const d = {
    rev: { item_number: "ASM-000003", code: "B", item_type: "assembly" },
    bom: [
      { child_number: "PRT-000009", child_latest_code: "A", child_latest_state: "released", child_type: "part", child_name: "Bracket", quantity: 2 },
      { child_number: "PRT-000009", child_latest_code: "A", child_latest_state: "released", child_type: "part", child_name: "Bracket", quantity: 3 }
    ],
    refs: { ...noRefs, outgoing: [{ to_number: "DOC-000001", to_latest_code: "A", to_latest_state: "released", to_name: "Spec" }] },
    whereUsed: [usage("ASM-000001", "A")]
  };
  const nodes = neighbours(d);
  assert.deepEqual(brief(nodes), ["down:bom:PRT-000009/A", "down:reference:DOC-000001/A", "up:used-by:ASM-000001/A"]);
  assert.equal(nodes[0].qty, 5);
});

// ---- model states and design views of an Inventor assembly ----

const line = (number, quantity) => ({ child_number: number, child_latest_code: "A", child_latest_state: "in_work",
  child_type: "part", child_name: number, quantity });
const comp = (number, count, extra) => ({ number, code: "A", state: "in_work", item_type: "part", name: number, file_id: "f-" + number,
  filename: number + ".ipt", model_state: "[Primary]", design_view: "[Primary]", count, hidden: 0, ...extra });
const assembly = {
  rev: { item_number: "ASM-1", code: "A", item_type: "assembly" },
  bom: [line("PRT-1", 9), line("PRT-2", 1), line("GLUE", 1)],
  refs: { ...noRefs, outgoing: [
    { to_number: "PRT-3", to_latest_code: "A", to_latest_state: "in_work", to_name: "three" },
    { to_number: "PRT-4", to_latest_code: "A", to_latest_state: "in_work", to_name: "four" },
    { to_number: "DOC-1", to_latest_code: "A", to_latest_state: "in_work", to_name: "Spec" }] }
};

test("the model state decides which components are drawn and how many", () => {
  const placed = { read: true, components: [comp("PRT-1", 4), comp("PRT-3", 2), comp("ASM-1", 1)], not_placed: ["PRT-2", "PRT-4"] };
  const nodes = neighbours(assembly, placed);
  // PRT-2 and PRT-4 are not in this state; the glue and the document are not the file's business
  assert.deepEqual(brief(nodes), ["down:bom:PRT-1/A", "down:reference:PRT-3/A", "down:bom:GLUE/A", "down:reference:DOC-1/A"]);
  assert.deepEqual(nodes.map((x) => x.qty), [4, 2, 1, undefined]);
});

test("a component in two model states is two nodes, each with its own state, view and count", () => {
  const placed = { read: true, not_placed: [], components: [
    comp("ASM-2", 3, { model_state: "Open", design_view: "Service", hidden: 1 }), comp("ASM-2", 1, { hidden: 1 })] };
  const nodes = neighbours({ rev: { item_number: "ASM-1" }, bom: [line("ASM-2", 4)], refs: noRefs }, placed);
  assert.deepEqual(nodes.map((x) => [x.number, x.modelState, x.designView, x.qty, x.fileId]),
    [["ASM-2", "Open", "Service", 3, "f-ASM-2"], ["ASM-2", "[Primary]", "[Primary]", 1, "f-ASM-2"]]);
  assert.deepEqual(nodeTags(nodes[0]).map((t) => t.what + ": " + t.name), ["Model state: Open", "Design view: Service"]);
  assert.deepEqual(nodeTags(nodes[1]), [], "the primary ones are not named");
  assert.deepEqual(hiddenMark(nodes[0]), { short: "1", text: "1 of 3 hidden in this design view" });
  assert.deepEqual(hiddenMark(nodes[1]), { short: "", text: "Hidden in this design view" });
  assert.equal(hiddenMark({ qty: 2, hidden: 0 }), null);
});

test("an assembly whose components cannot be read is drawn from its BOM", () => {
  const plain = brief(neighbours(assembly));
  assert.deepEqual(brief(neighbours(assembly, { read: false, components: [], not_placed: [] })), plain);
  assert.deepEqual(brief(neighbours(assembly, null)), plain);
  assert.equal(plain.length, 6);
});

test("a sub-assembly opens in the state and view it is placed in", () => {
  const answer = { active: "Default", views: [{ name: "[Primary]" }, { name: "Default" }, { name: "Service" }],
    active_model_state: "Open", model_states: [{ name: "[Primary]" }, { name: "Open" }] };
  assert.deepEqual(placedChoice(answer, "[Primary]", "Service"), { state: "[Primary]", view: "Service", lost: [] });
  assert.deepEqual(placedChoice(answer, "Open", "Default"), { state: null, view: null, lost: [] }, "the ones of the last save");
  assert.deepEqual(placedChoice(answer, "Gone", "[Primary]"), { state: null, view: "[Primary]", lost: ["Gone"] });
  assert.deepEqual(placedChoice(answer, null, null), { state: null, view: null, lost: [] }, "not known: as saved");
  // a file with one model state and no design views has nothing to choose
  assert.deepEqual(placedChoice({ active: null, views: [], active_model_state: null, model_states: [] }, "[Primary]", "[Primary]"),
    { state: null, view: null, lost: [] });
});

test("the request and the files it is for", () => {
  assert.equal(componentsPath("f1", { state: null, view: null }), "/files/f1/components");
  assert.equal(componentsPath("f1", { state: "No cover", view: "Front & Top" }), "/files/f1/components?view=Front%20%26%20Top&model_state=No%20cover");
  const files = [{ id: 1, format_info: { preview: "inventor-assembly" } }, { id: 2, format_info: { preview: "step" } }, { id: 3 }];
  assert.deepEqual(graphAssemblies(files).map((f) => f.id), [1]);
  assert.deepEqual(graphAssemblies(undefined), []);
});

test("the notes", () => {
  assert.equal(graphMissingText(0), null);
  assert.equal(graphMissingText(1), "1 component of this assembly is not in TeamCraft, or you may not see it.");
  assert.equal(graphMissingText(3), "3 components of this assembly are not in TeamCraft, or you may not see them.");
  assert.equal(graphAloneText("PRT-000009"), "PRT-000009 has no BOM children, references or assemblies that use it.");
  assert.equal(graphSkippedText(0, 30), null);
  assert.equal(graphSkippedText(12, 60), "12 of 60 neighbours shown without preview and complexity – open one to see its details.");
});

test("the parts list of a model state: one line per file and state, whatever design view shows it (#654)", () => {
  const c = (file_id, model_state, design_view, count) => ({ file_id, model_state, design_view, count });
  const placed = [c("a", "[Primary]", "[Primary]", 2), c("b", "Long", "[Primary]", 1), c("a", "[Primary]", "Bare", 3),
    c("a", "Short", "[Primary]", 1)];
  assert.deepEqual(stateLines(placed).map((l) => [l.file_id, l.model_state, l.count]),
    [["a", "[Primary]", 5], ["b", "Long", 1], ["a", "Short", 1]]);
  assert.equal(placed[0].count, 2, "the answer of the server stays as it was");
  assert.deepEqual(stateLines(undefined), []);
});

console.log(`${n} tests passed`);
