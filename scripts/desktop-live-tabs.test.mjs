// SPDX-License-Identifier: MPL-2.0
// Unit tests of desktop/ui/js/live-tabs.js: open revision tabs follow the
// server – which tabs are asked for, which changed, whether the tab in front
// loads at once or shows a notice. Plain Node.js, no packages; run by the CI
// job `ui`:
//
//   node scripts/desktop-live-tabs.test.mjs
//
// The module sits in a folder without package.json, so it is imported as a
// data: URL module instead of by path.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const file = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../desktop/ui/js/live-tabs.js");
const L = await import("data:text/javascript;base64," + Buffer.from(fs.readFileSync(file, "utf8")).toString("base64"));

let n = 0;
function test(name, fn) { fn(); n++; console.log("ok - " + name); }
const rev = (id, stamp, sub) => ({ kind: "revision", sub, data: { rev: { id }, stamp } });

test("only revision tabs with data and a stamp are followed", () => {
  assert.equal(L.followed(rev("r1", "aa")), true);
  assert.equal(L.followed(rev("r1", null)), false, "an older server sends no stamp");
  assert.equal(L.followed(rev("r1", "")), false);
  assert.equal(L.followed({ kind: "revision", data: null }), false, "still loading");
  assert.equal(L.followed({ kind: "locks", data: { rev: { id: "r1" }, stamp: "aa" } }), false);
  assert.equal(L.followed(null), false);
});

test("each revision is asked for once, at most MAX_IDS", () => {
  const tabs = [rev("r1", "aa"), rev("r2", "bb"), rev("r1", "aa"), rev("r3", null), { kind: "change", data: {} }];
  assert.deepEqual(L.stampIds(tabs), ["r1", "r2"]);
  const many = Array.from({ length: L.MAX_IDS + 5 }, (_, i) => rev("r" + i, "s"));
  assert.equal(L.stampIds(many).length, L.MAX_IDS);
  assert.deepEqual(L.stampIds(null), []);
});

test("a tab changed when its stamp differs or its revision is gone", () => {
  const a = rev("r1", "aa"), b = rev("r2", "bb"), c = rev("r3", "cc");
  const asked = ["r1", "r2", "r3"];
  const answer = [{ id: "r1", stamp: "aa" }, { id: "r2", stamp: "b2" }];
  assert.deepEqual(L.changedTabs([a, b, c], asked, answer), [b, c],
    "r2 has a new stamp; r3 is no longer readable (deleted or hidden now)");
  assert.deepEqual(L.changedTabs([a], asked, [{ id: "r1", stamp: "aa" }]), [], "nothing changed");
});

test("a tab opened while the answer was on its way is left alone", () => {
  const late = rev("r9", "zz");
  assert.deepEqual(L.changedTabs([late], ["r1"], [{ id: "r1", stamp: "aa" }]), []);
});

test("a tab whose data was dropped meanwhile is not reported", () => {
  const t = rev("r1", "aa");
  t.data = null;
  assert.deepEqual(L.changedTabs([t], ["r1"], []), []);
});

test("the tab in front loads at once unless something would be lost", () => {
  assert.equal(L.frontAction(rev("r1", "aa", "overview"), {}), "reload");
  assert.equal(L.frontAction(rev("r1", "aa", "files"), { dialogOpen: false, typing: false }), "reload");
  assert.equal(L.frontAction(rev("r1", "aa"), { dialogOpen: true }), "notice", "a dialog acts on the old data");
  assert.equal(L.frontAction(rev("r1", "aa"), { typing: true }), "notice", "the user is typing in the tab");
  assert.equal(L.frontAction(rev("r1", "aa", "viewer"), {}), "notice", "the 3D camera stays");
  assert.equal(L.frontAction(rev("r1", "aa", "graph"), {}), "notice", "the graph layout stays");
});

test("a check runs only signed in, visible, not busy and with something to ask", () => {
  const ok = { signedIn: true, visible: true, busy: false, ids: ["r1"] };
  assert.equal(L.shouldCheck(ok), true);
  assert.equal(L.shouldCheck({ ...ok, signedIn: false }), false);
  assert.equal(L.shouldCheck({ ...ok, visible: false }), false, "minimised: no requests");
  assert.equal(L.shouldCheck({ ...ok, busy: true }), false, "one request at a time");
  assert.equal(L.shouldCheck({ ...ok, ids: [] }), false);
  assert.equal(L.shouldCheck(null), false);
});

test("the focus starts a check at most every FOCUS_GAP_MS", () => {
  assert.equal(L.focusDue(0, 1000), true, "never checked");
  assert.equal(L.focusDue(10000, 10000 + L.FOCUS_GAP_MS - 1), false);
  assert.equal(L.focusDue(10000, 10000 + L.FOCUS_GAP_MS), true);
});

test("the timer asks often enough to feel live, rarely enough to stay cheap", () => {
  assert.ok(L.POLL_MS >= 10000 && L.POLL_MS <= 60000, String(L.POLL_MS));
  assert.equal(L.MAX_IDS, 200, "the server's revisions::MAX_STAMPS");
});

console.log(n + " tests passed");
