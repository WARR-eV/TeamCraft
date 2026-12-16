// SPDX-License-Identifier: MPL-2.0
// Unit tests of the rules in static/live.js: when a page of the web UI is out
// of date after the server's live feed named changes (#603), and when it
// loads again by itself. Plain Node.js, no packages; run by the CI job `ui`:
//
//   node scripts/web-live-rules.test.mjs
//
// static/live.js is a classic script: it runs here in a context without a
// document, where it only defines TeamCraftLiveRules.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

const file = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../static/live.js");
const sandbox = {};
vm.createContext(sandbox);
vm.runInContext(fs.readFileSync(file, "utf8"), sandbox, { filename: file });
const L = sandbox.TeamCraftLiveRules;
// values made in the other context compared as plain data
const plain = (x) => JSON.parse(JSON.stringify(x));

let n = 0;
function test(name, fn) { fn(); n++; console.log("ok - " + name); }

const rev = (item, code, project, actions) => ({
  kind: "revision", id: "r-" + item + code, actions: actions || ["revision.checkout"],
  item_id: "i-" + item, item_number: item, project_code: project || "ROVER", revision_code: code,
  number: null, checked_out_by: null, checked_out_by_name: null,
});
const item = (number, project) => ({
  kind: "item", id: "i-" + number, actions: ["item.create"], item_id: "i-" + number,
  item_number: number, project_code: project || "ROVER",
});
const change = (number) => ({ kind: "change", id: "c-" + number, actions: ["change.submit"], number: number });
const request = (number) => ({ kind: "change_request", id: "q-" + number, actions: ["change_request.comment"], number: number });
const feed = (subjects) => ({ cursor: "10:12:", reset: false, subjects: subjects, bell: { unread: 2 } });

test("the script defines only the rules without a document", () => {
  assert.equal(typeof L, "object");
  assert.equal(typeof L.outdated, "function");
});

test("what a page shows: its object, its rows and markers, each once", () => {
  const w = L.watchOf({ kind: "bom", item: "ASM-1", rows: ["PRT-1", "PRT-2", "PRT-1", "", null],
    items: ["PRT-3"], changes: ["ECO-1"], requests: ["ECR-1"] });
  assert.deepEqual(plain(w), { kind: "bom", items: ["ASM-1", "PRT-1", "PRT-2", "PRT-3"], changes: ["ECO-1"],
    requests: ["ECR-1"], projects: [], locks: false, list: false });
  assert.deepEqual(plain(L.watchOf(null)), { kind: "", items: [], changes: [], requests: [], projects: [], locks: false,
    list: false });
});

test("a group is watched whole only on a group page", () => {
  assert.deepEqual(plain(L.watchOf({ kind: "vault", project: "ROVER" }).projects), ["ROVER"]);
  assert.deepEqual(plain(L.watchOf({ kind: "project", project: "ROVER" }).projects), ["ROVER"]);
  assert.deepEqual(plain(L.watchOf({ kind: "revision", project: "ROVER", item: "P-1" }).projects), [],
    "a revision page names its group but shows one item");
  assert.deepEqual(plain(L.watchOf({ kind: "project", projects: ["ROVER", "ROVER"] }).projects), ["ROVER"],
    "the check-outs page marks its group");
  assert.equal(L.watchOf({ kind: "vault", view: "locked" }).locks, true);
  assert.equal(L.watchOf({ kind: "vault", view: "mine" }).locks, true);
  assert.equal(L.watchOf({ kind: "vault", view: "favorites" }).locks, false);
});

test("a revision page: its item, not another one", () => {
  const w = L.watchOf({ kind: "revision", item: "P-1" });
  assert.equal(L.outdated(w, feed([rev("P-1", "A")]), 0), true);
  assert.equal(L.outdated(w, feed([rev("P-1", "B")]), 0), true, "another revision of the item");
  assert.equal(L.outdated(w, feed([item("P-1")]), 0), true, "the item itself");
  assert.equal(L.outdated(w, feed([rev("P-2", "A"), change("ECO-1")]), 0), false);
  assert.equal(L.outdated(w, feed([]), 0), false);
});

test("change orders and requests by their number", () => {
  const c = L.watchOf({ kind: "change", change: "ECO-7", items: ["P-1"] });
  assert.equal(L.outdated(c, feed([change("ECO-7")]), 0), true);
  assert.equal(L.outdated(c, feed([change("ECO-8")]), 0), false);
  assert.equal(L.outdated(c, feed([rev("P-1", "A")]), 0), true, "an affected item");
  assert.equal(L.outdated(c, feed([request("ECO-7")]), 0), false, "a request with the same text is not the change");
  const q = L.watchOf({ kind: "request", request: "ECR-3" });
  assert.equal(L.outdated(q, feed([request("ECR-3")]), 0), true);
  assert.equal(L.outdated(q, feed([change("ECR-3")]), 0), false);
});

test("lists and the dashboard follow every subject of their kind", () => {
  const dashboard = L.watchOf({ kind: "dashboard" });
  for (const s of [rev("P-1", "A"), item("P-2"), change("ECO-1"), request("ECR-1"), { kind: "project", id: "p" }]) {
    assert.equal(L.outdated(dashboard, feed([s]), 0), true, s.kind);
  }
  for (const kind of ["assistant", "user", "webhook", "branding"]) {
    assert.equal(L.outdated(dashboard, feed([{ kind: kind, id: "x" }]), 0), false,
      kind + ": not what the dashboard is about (every question to the assistant writes one)");
  }
  const changes = L.watchOf({ kind: "changes" });
  assert.equal(L.outdated(changes, feed([change("ECO-9")]), 0), true);
  assert.equal(L.outdated(changes, feed([request("ECR-9"), rev("P-9", "A")]), 0), false);
  const requests = L.watchOf({ kind: "requests" });
  assert.equal(L.outdated(requests, feed([request("ECR-9")]), 0), true);
  assert.equal(L.outdated(requests, feed([change("ECO-9")]), 0), false);
  assert.equal(L.outdated(L.watchOf({ kind: "projects" }), feed([{ kind: "project", id: "p" }]), 0), true);
  const items = L.watchOf({ kind: "items", rows: ["P-1"] });
  assert.equal(L.outdated(items, feed([rev("P-1", "A")]), 0), true, "a row shown");
  assert.equal(L.outdated(items, feed([item("P-2")]), 0), false, "an item not shown");
});

test("a group page follows its group's items and revisions", () => {
  const vault = L.watchOf({ kind: "vault", project: "ROVER", view: "project" });
  assert.equal(L.outdated(vault, feed([item("P-5", "ROVER")]), 0), true, "a new item in the folder's group");
  assert.equal(L.outdated(vault, feed([rev("P-6", "A", "MARS")]), 0), false, "another group");
  assert.equal(L.outdated(vault, feed([{ kind: "project", id: "p", project_code: "ROVER" }]), 0), false,
    "only items and revisions count");
  const locked = L.watchOf({ kind: "vault", view: "locked" });
  assert.equal(L.outdated(locked, feed([rev("P-7", "A", "MARS")]), 0), true, "any check-out");
  assert.equal(L.outdated(locked, feed([item("P-7", "MARS")]), 0), false);
});

test("lists bound to no group ask about the changed items they do not show", () => {
  for (const page of [{ kind: "items" }, { kind: "search" }, { kind: "vault", view: "search" },
    { kind: "vault", view: "favorites" }, { kind: "vault", view: "none" }]) {
    assert.equal(L.watchOf(page).list, true, JSON.stringify(page));
  }
  for (const page of [{ kind: "vault", view: "project", project: "ROVER" }, { kind: "vault", view: "mine" },
    { kind: "vault", view: "locked" }, { kind: "revision", item: "P-1" }, { kind: "dashboard" }, { kind: "changes" }]) {
    assert.equal(L.watchOf(page).list, false, JSON.stringify(page));
  }
  const id = (n) => "00000000-0000-4000-8000-" + String(n).padStart(12, "0");
  const s = (kind, n, number) => ({ kind, id: "x", item_id: id(n), item_number: number });
  const list = L.watchOf({ kind: "items", rows: ["P-1"] });
  assert.deepEqual(plain(L.listCandidates(list, feed([
    s("revision", 1, "P-1"), // shown: the page is out of date anyway
    s("item", 2, "P-2"), s("revision", 2, "P-2"), // the same item once
    s("revision", 3, "P-3"),
    { kind: "change", id: "c", item_id: id(4), number: "ECO-1" }, // not an item
    { kind: "item", id: "i", item_id: "i-P-5", item_number: "P-5" }, // not an id
    null,
  ]))), [id(2), id(3)]);
  assert.deepEqual(plain(L.listCandidates(L.watchOf({ kind: "revision", item: "P-9" }), feed([s("item", 2, "P-2")]))), [],
    "other pages ask nothing");
  assert.deepEqual(plain(L.listCandidates(list, { subjects: "x" })), []);
  const many = [];
  for (let n = 10; n < 10 + L.MATCH_MAX; n++) many.push(s("item", n, "P-" + n));
  assert.equal(L.listCandidates(list, feed(many)).length, L.MATCH_MAX, "as many as one question takes");
  many.push(s("item", 999, "P-999"));
  assert.equal(L.listCandidates(list, feed(many)), null, "more: the page loads again instead");
  assert.equal(L.MATCH_MAX, 50, "the server's limit (items::MATCHING_MAX)");
});

test("the notifications page follows the bell; a reset makes every page out of date", () => {
  const w = L.watchOf({ kind: "notifications" });
  assert.equal(L.outdated(w, feed([]), 2), false, "as many unread as on the page");
  assert.equal(L.outdated(w, feed([]), 1), true);
  assert.equal(L.outdated(L.watchOf({ kind: "revision", item: "P-1" }), feed([]), 1), false,
    "other pages: only the bell follows");
  assert.equal(L.outdated(L.watchOf({ kind: "other" }), { cursor: "1:1:", reset: true, subjects: [] }, 0), true);
});

test("an answer that is not a feed changes nothing", () => {
  const w = L.watchOf({ kind: "dashboard" });
  assert.equal(L.outdated(w, null, 0), false);
  assert.equal(L.outdated(w, "text", 0), false);
  assert.equal(L.outdated(w, { subjects: "x" }, 0), false);
  assert.equal(L.outdated(w, { subjects: [null, 3, { kind: 4 }] }, 0), false);
});

test("loading again: later while hidden, a notice while it would disturb, else at once", () => {
  const calm = { visible: true, dirty: false, busy: false, typing: false, dialog: false,
    assistant: false, viewer: false, selecting: false };
  assert.equal(L.action(calm), "reload");
  assert.equal(L.action(Object.assign({}, calm, { visible: false, dirty: true })), "later");
  for (const k of ["dirty", "typing", "dialog", "assistant", "viewer", "selecting"]) {
    assert.equal(L.action(Object.assign({}, calm, { [k]: true })), "notice", k);
  }
  assert.equal(L.action(Object.assign({}, calm, { busy: true })), "wait",
    "a form on its way or an upload: the next page shows it, no notice about one's own upload");
  assert.equal(L.action(Object.assign({}, calm, { busy: true, dirty: true })), "wait");
  assert.equal(L.action(null), "later");
});

test("typed text counts only while it differs from the page as drawn", () => {
  const post = { method: "post" };
  const text = (value, defaultValue, form) => ({ tagName: "INPUT", type: "text", value, defaultValue, form });
  assert.equal(L.changedFromDefault(text("abc", "", post)), true);
  assert.equal(L.changedFromDefault(text("", "", post)), false, "typed and emptied again");
  assert.equal(L.changedFromDefault(text("abc", "", { method: "get" })), false, "a search or filter");
  assert.equal(L.changedFromDefault(text("abc", "", null)), true, "a field outside a form");
  assert.equal(L.changedFromDefault({ tagName: "TEXTAREA", value: "x", defaultValue: "", form: post }), true);
  assert.equal(L.changedFromDefault({ tagName: "INPUT", type: "checkbox", checked: true, defaultChecked: false, form: post }), true);
  assert.equal(L.changedFromDefault({ tagName: "INPUT", type: "radio", checked: true, defaultChecked: true, form: post }), false);
  assert.equal(L.changedFromDefault({ tagName: "INPUT", type: "file", value: "C:\\fakepath\\a.step", defaultValue: "",
    files: [{}], form: post }), true);
  assert.equal(L.changedFromDefault({ tagName: "INPUT", type: "file", files: [], form: post }), false);
  const options = (a, b) => [{ selected: a, defaultSelected: true }, { selected: b, defaultSelected: false }];
  assert.equal(L.changedFromDefault({ tagName: "SELECT", options: options(true, false), form: post }), false);
  assert.equal(L.changedFromDefault({ tagName: "SELECT", options: options(false, true), form: post }), true);
  assert.equal(L.changedFromDefault(null), false);
  assert.equal(L.changedFromDefault({ tagName: "DIV", form: post }), false);
});

test("a page is not loaded again right after it was loaded", () => {
  assert.equal(L.reloadDelay(1000, 1000), L.RELOAD_GAP_MS);
  assert.equal(L.reloadDelay(1000, 1000 + L.RELOAD_GAP_MS), 0);
  assert.equal(L.reloadDelay(1000, 999999), 0);
  assert.equal(L.reloadDelay(5000, 1000), 0, "a clock set back");
  assert.ok(L.RELOAD_GAP_MS > 0 && L.RELOAD_GAP_MS <= 3000);
  assert.equal(L.reloadDelay(1000, 1000, 10000), 10000, "a gap of its own");
  assert.equal(L.gapFor("dashboard"), L.BROAD_GAP_MS, "the dashboard changes with everything");
  assert.equal(L.gapFor("revision"), L.RELOAD_GAP_MS);
  assert.ok(L.BROAD_GAP_MS > L.RELOAD_GAP_MS && L.BROAD_GAP_MS <= 15000);
});

test("the stream is tried again ever later; the feed is asked often without it", () => {
  assert.deepEqual([0, 1, 2, 3, 4, 5, 99, -1].map(L.backoff), [2000, 5000, 15000, 30000, 60000, 60000, 60000, 2000]);
  assert.equal(L.pollEvery(false), L.POLL_MS);
  assert.equal(L.pollEvery(true), L.SAFETY_MS);
  assert.ok(L.POLL_MS <= 10000 && L.SAFETY_MS > L.POLL_MS);
  assert.ok(L.GATHER_MS > 0 && L.GATHER_MS <= 500, "well under the 2 s goal");
});

test("cursors as the server writes them", () => {
  for (const c of ["748:748:", "748:752:748,750", "1:2:"]) assert.equal(L.cursorOk(c), true, c);
  for (const c of ["", null, 5, "garbage", "1:2", "1:2:3:4", "1:2:x", "1:2: ", "1:2:" + "1".repeat(8192)]) {
    assert.equal(L.cursorOk(c), false, String(c).slice(0, 20));
  }
});

console.log(n + " tests passed");
