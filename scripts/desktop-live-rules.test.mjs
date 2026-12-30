// SPDX-License-Identifier: MPL-2.0
// Unit tests of desktop/ui/js/live-rules.js: what the desktop app does when
// the server's live feed names changes (#603) – which tabs, lists and marks
// follow. Plain Node.js, no packages; run by the CI job `ui`:
//
//   node scripts/desktop-live-rules.test.mjs
//
// The module sits in a folder without package.json, so it is imported as a
// data: URL module instead of by path.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const file = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../desktop/ui/js/live-rules.js");
const L = await import("data:text/javascript;base64," + Buffer.from(fs.readFileSync(file, "utf8")).toString("base64"));

let n = 0;
function test(name, fn) { fn(); n++; console.log("ok - " + name); }

const me = { id: "u-me" };
const rev = (item, code, holderId, holder, actions) => ({
  kind: "revision", id: "r-" + item + code, actions: actions || ["revision.checkout"],
  item_id: "i-" + item, item_number: item, revision_code: code,
  number: null, checked_out_by: holderId || null, checked_out_by_name: holder || null,
});
const worklist = { checkouts: [{ id: "r-P-1A", item_number: "P-1", code: "A", project_code: "ROVER" }] };

test("nothing without a user or an event", () => {
  const empty = L.planLive({ subjects: [rev("P-2", "A", "u-x", "Erika")] }, null, worklist);
  assert.equal(empty.stamps || empty.worklist || empty.bell, false);
  assert.deepEqual(empty.locks, []);
  assert.equal(L.planLive(null, me, worklist).bell, false);
  assert.equal(L.planLive({ subjects: [] }, me, worklist).bell, false, "no subjects: nothing to do");
});

test("somebody else's check-out: lock mark and stamps, not the worklist", () => {
  const p = L.planLive({ subjects: [rev("P-2", "B", "u-erika", "Erika")] }, me, worklist);
  assert.equal(p.stamps, true);
  assert.equal(p.bell, true);
  assert.equal(p.worklist, false);
  assert.deepEqual(p.locks, [{ item: "P-2", code: "B", holder: "Erika", holderId: "u-erika" }]);
  assert.deepEqual(p.lost, []);
});

test("a release shows as a lock mark without holder", () => {
  const p = L.planLive({ subjects: [rev("P-2", "B", null, null, ["revision.checkin"])] }, me, worklist);
  assert.deepEqual(p.locks, [{ item: "P-2", code: "B", holder: null, holderId: null }]);
});

test("my own check-out from another computer: the worklist follows", () => {
  const p = L.planLive({ subjects: [rev("P-3", "A", "u-me", "Me")] }, me, worklist);
  assert.equal(p.worklist, true);
  assert.deepEqual(p.lost, []);
});

test("my check-out released elsewhere: the working folder follows once", () => {
  const p = L.planLive({ subjects: [
    rev("P-1", "A", null, null, ["revision.checkout_forced_release"]),
    rev("P-1", "A", "u-erika", "Erika"),
  ] }, me, worklist);
  assert.equal(p.worklist, true);
  assert.deepEqual(p.lost, [{ project: "ROVER", item: "P-1", code: "A" }]);
  assert.equal(p.locks.length, 1, "one mark per revision: the first answer row");
  const still = L.planLive({ subjects: [rev("P-1", "A", "u-me", "Me", ["file.upload"])] }, me, worklist);
  assert.deepEqual(still.lost, [], "still mine: nothing lost");
});

test("change orders and requests: their tabs and the worklist", () => {
  const p = L.planLive({ subjects: [
    { kind: "change", id: "c1", actions: ["change.submit"], number: "ECO-7" },
    { kind: "change", id: "c1", actions: ["change.review"], number: "ECO-7" },
    { kind: "change_request", id: "q1", actions: ["change_request.assign"], number: "ECR-3" },
  ] }, me, worklist);
  assert.deepEqual(p.changes, ["ECO-7"]);
  assert.deepEqual(p.requests, ["ECR-3"]);
  assert.equal(p.worklist, true);
  assert.equal(p.stamps, false, "no revision named");
});

test("an item: the revision tabs ask for their stamps", () => {
  const p = L.planLive({ subjects: [{ kind: "item", id: "i1", actions: ["item.update"], item_number: "P-9" }] }, me, worklist);
  assert.equal(p.stamps, true);
  assert.deepEqual(p.locks, []);
});

test("trash requests and acknowledged dependents: the worklist follows", () => {
  ["item.archive_request", "item.archive_withdraw", "item.restore", "impact.acknowledge", "impact.flag"].forEach((a) => {
    const p = L.planLive({ subjects: [{ kind: "item", id: "i1", actions: [a], item_number: "P-9" }] }, me, worklist);
    assert.equal(p.worklist, true, a);
  });
});

test("other kinds only ring the bell", () => {
  const p = L.planLive({ subjects: [{ kind: "project", id: "g1", actions: ["project.update"] }, { bogus: true }, null] }, me, worklist);
  assert.equal(p.bell, true);
  assert.equal(p.stamps || p.worklist, false);
});

test("a reset: everything again", () => {
  const p = L.planLive({ reset: true, subjects: [] }, me, worklist);
  assert.equal(p.reset && p.stamps && p.worklist && p.bell, true);
});

test("stale tabs: the named change orders and requests, every one after a reset; Check-outs tabs left to locksChanged", () => {
  const tabs = [
    { kind: "change", number: "ECO-7", data: {} },
    { kind: "change", number: "ECO-8", data: {} },
    { kind: "change", number: "ECO-9", data: null },
    { kind: "request", number: "ECR-3", data: {} },
    { kind: "locks", code: "ROVER", data: {} },
    { kind: "revision", number: "P-1", code: "A", data: {} },
  ];
  const p = L.planLive({ subjects: [
    { kind: "change", id: "c", number: "ECO-7" },
    { kind: "change", id: "c9", number: "ECO-9" },
    { kind: "change_request", id: "q", number: "ECR-3" },
  ] }, me, worklist);
  assert.deepEqual(L.staleTabs(tabs, p).map((t) => t.number || t.code), ["ECO-7", "ECR-3"], "a tab still loading is left alone");
  const reset = L.planLive({ reset: true }, me, worklist);
  assert.deepEqual(L.staleTabs(tabs, reset).map((t) => t.number || t.code), ["ECO-7", "ECO-8", "ECR-3"]);
  assert.deepEqual(L.staleTabs(null, p), []);
});

test("tab changes of several events are gathered into one round", () => {
  const into = { changes: [], requests: [], reset: false };
  L.gatherTabs(into, L.planLive({ subjects: [{ kind: "change", id: "c", number: "ECO-7" }] }, me, worklist));
  L.gatherTabs(into, L.planLive({ subjects: [
    { kind: "change", id: "c", number: "ECO-7" },
    { kind: "change_request", id: "q", number: "ECR-3" },
  ] }, me, worklist));
  assert.deepEqual(into, { changes: ["ECO-7"], requests: ["ECR-3"], reset: false });
  L.gatherTabs(into, L.planLive({ reset: true }, me, worklist));
  assert.equal(into.reset, true);
});

test("the list on the left follows what is new, gone, moved or renamed – not check-outs", () => {
  const listed = (...subjects) => L.planLive({ subjects }, me, worklist).lists;
  const did = (...actions) => Object.assign(rev("P-2", "A", null, null, actions), { project_code: "ROVER" });
  assert.deepEqual(listed(did("revision.checkout"), did("file.version", "revision.checkin")), { any: false, rows: [] });
  assert.deepEqual(listed(did("file.upload", "revision.checkin")).rows, [{ item: "P-2", project: "ROVER", bomOnly: false }]);
  for (const a of ["item.create", "item.save_as", "item.update", "item.delete", "item.deleted", "item.archive", "item.restore", "item.supersede",
    "file.folder", "file.delete", "revision.revise", "revision.update", "revision.released", "revision.obsolete", "revision.obsoleted"]) {
    assert.equal(listed(did(a)).rows.length, 1, a);
  }
  assert.equal(listed(did("item.archive_request")).rows.length, 0, "a trash request changes no list");
  assert.deepEqual(listed(did("bom.add")).rows, [{ item: "P-2", project: "ROVER", bomOnly: true }]);
  // ten actions are the most the server names: one may be missing
  assert.equal(listed(did(...Array.from({ length: 10 }, (_, i) => "revision.other" + i))).rows.length, 1);
  assert.deepEqual(listed({ kind: "revision", id: "r" }, { kind: "project", id: "p", actions: ["project.update"] }).rows, []);
  // a change order moves its revisions to another state without naming them
  assert.equal(listed({ kind: "change", id: "c", number: "ECO-7", actions: ["change.submit"] }).any, true);
  assert.equal(listed({ kind: "change", id: "c", number: "ECO-7", actions: ["change.update"] }).any, false);
  assert.equal(L.planLive({ reset: true }, me, worklist).lists.any, true);
});

test("the list loads again only when the change touches what it shows", () => {
  const view = { project: "ROVER", mode: "files", shows: (item) => item === "P-9" };
  const row = (project, item, bomOnly) => ({ any: false, rows: [{ item, project, bomOnly: !!bomOnly }] });
  assert.equal(L.listTouched(row("ROVER", "P-2"), view), true);
  assert.equal(L.listTouched(row("ROCKET", "P-2"), view), false, "another group");
  assert.equal(L.listTouched(row("ROCKET", "P-9"), view), true, "moved to another group: still in this list");
  assert.equal(L.listTouched(row(null, null), view), false);
  assert.equal(L.listTouched(row("ROVER", "P-2", true), view), false, "BOM lines show in Structure only");
  assert.equal(L.listTouched(row("ROVER", "P-2", true), Object.assign({}, view, { mode: "structure" })), true);
  assert.equal(L.listTouched({ any: true, rows: [] }, view), true);
  assert.equal(L.listTouched({ any: true, rows: [] }, null), false, "no list on the page");
});

test("loads of the list are gathered and kept apart", () => {
  const into = { any: false, rows: [] };
  const did = (item) => Object.assign(rev(item, "A", null, null, ["file.upload"]), { project_code: "ROVER" });
  L.gatherLists(into, L.planLive({ subjects: [did("P-2")] }, me, worklist));
  L.gatherLists(into, L.planLive({ subjects: [did("P-3")] }, me, worklist));
  assert.deepEqual([into.any, into.rows.map((r) => r.item)], [false, ["P-2", "P-3"]]);
  L.gatherLists(into, L.planLive({ reset: true }, me, worklist));
  assert.equal(into.any, true);
  const now = 1_000_000;
  assert.equal(L.listDelay(0, now), L.GATHER_MS, "the first one");
  assert.equal(L.listDelay(now - 100, now), L.LISTS_GAP_MS - 100);
  assert.equal(L.listDelay(now - L.LISTS_GAP_MS + 10, now), L.GATHER_MS);
  assert.equal(L.listDelay(now - 60_000, now), L.GATHER_MS);
  assert.equal(L.listDelay(now + 60_000, now), L.GATHER_MS, "a clock set back");
});

test("a tab loaded moments ago reloads without a toast", () => {
  const now = 1_000_000;
  assert.equal(L.freshlyLoaded({ loadedAt: now - 500 }, now), true);
  assert.equal(L.freshlyLoaded({ loadedAt: now - L.ECHO_MS }, now), false);
  assert.equal(L.freshlyLoaded({ loadedAt: now + 5000 }, now), false, "a clock set back: the toast shows");
  assert.equal(L.freshlyLoaded({}, now), false);
  assert.equal(L.freshlyLoaded(null, now), false);
  assert.ok(L.ECHO_MS >= 1000 && L.ECHO_MS <= 5000);
});

test("a burst is gathered for well under the 2 s goal", () => {
  assert.ok(L.GATHER_MS > 0 && L.GATHER_MS <= 500);
});

console.log(n + " tests passed");
