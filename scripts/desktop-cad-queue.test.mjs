// SPDX-License-Identifier: MPL-2.0
// Unit tests of desktop/ui/js/cad-queue-rules.js (one dialog of the CAD
// add-ins at a time). Plain Node.js, no packages; run by the CI job `ui`:
//
//   node scripts/desktop-cad-queue.test.mjs
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const js = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../desktop/ui/js");
const load = (name) => import("data:text/javascript;base64," + fs.readFileSync(path.join(js, name)).toString("base64"));
const { MAX_WAIT_MS, PENDING_MS, mountDialog, requestKey, requestQueue } = await load("cad-queue-rules.js");
const { stillWanted } = await load("cad-addin-rules.js");

let passed = 0;
function test(name, fn) {
  fn();
  passed++;
  console.log("ok - " + name);
}

const request = (item, o) => Object.assign({ action: "check_out", item, revision: "A", connection: 1 }, o);

/** A row whose requests open their dialog at once (`slow`: later, by hand). */
function row() {
  const r = { dialogs: 0, time: 0, started: [], waiting: 0, expired: [], slow: false };
  r.open = (ticket) => {
    r.dialogs++;
    const close = () => { r.dialogs--; detach(); };
    const detach = ticket.attach(close);
    if (r.dialogs > 1) ticket.held();
    else ticket.surfaces(r.time);
    return close;
  };
  r.queue = requestQueue({
    busy: () => r.dialogs > 0, now: () => r.time, waiting: () => r.waiting++, expired: (q) => r.expired.push(q.item),
    start: (ticket) => { r.started.push(ticket); if (!r.slow) r.close = r.open(ticket); }
  });
  r.names = () => r.started.map((t) => t.request.item);
  r.ticks = () => { r.queue.tick(); r.queue.tick(); };
  return r;
}

test("with a dialog open the next requests wait and come one by one, in order", () => {
  const r = row();
  r.dialogs = 1; // the user's own
  r.queue.add(request("PRT-1"));
  r.queue.add(request("PRT-2"));
  r.ticks();
  assert.deepEqual(r.names(), []);
  assert.equal(r.waiting, 2);
  r.dialogs = 0;
  r.queue.tick(); // closed a moment ago: a next step of that flow goes first
  assert.deepEqual(r.names(), []);
  r.queue.tick();
  assert.deepEqual(r.names(), ["PRT-1"]);
  r.ticks();
  assert.deepEqual(r.names(), ["PRT-1"]);
  r.close();
  r.ticks();
  assert.deepEqual(r.names(), ["PRT-1", "PRT-2"]);
});

test("the same request is taken once, until its dialog is closed", () => {
  const r = row();
  assert.equal(r.queue.add(request("PRT-1")), true);
  assert.equal(r.queue.add(request("prt-1")), false);
  assert.equal(r.queue.add(request("PRT-2")), true);
  assert.equal(r.queue.add(request("PRT-2")), false);
  r.close();
  assert.equal(r.queue.add(request("PRT-1")), true);
});

test("one that shows no dialog holds neither the row nor itself up for ever", () => {
  const r = row();
  r.slow = true;
  r.queue.add(request("PRT-1"));
  assert.equal(r.queue.add(request("PRT-1")), false);
  r.time = PENDING_MS;
  assert.equal(r.queue.add(request("PRT-1")), true);
});

test("the files make two requests the same, not their order", () => {
  const many = (...items) => ({ action: "check_out_many", items: items.map((item) => ({ item, revision: "A" })) });
  assert.equal(requestKey(many("PRT-1", "PRT-2")), requestKey(many("prt-2", "PRT-1")));
  assert.notEqual(requestKey(many("PRT-1")), requestKey(many("PRT-1", "PRT-2")));
  assert.equal(requestKey({ action: "check_in_all", file: "a" }), requestKey({ action: "check_in_all", file: "b" }));
  assert.notEqual(requestKey({ action: "new_item", file: "a.ipt" }), requestKey({ action: "new_item", file: "b.ipt" }));
  assert.notEqual(requestKey(request("PRT-1")), requestKey(request("PRT-1", { action: "check_in" })));
});

test("an add-in that disconnects takes back what nobody saw, never an open dialog", () => {
  const r = row();
  r.queue.add(request("PRT-1")); // on the screen
  const other = request("PRT-9", { connection: 2 });
  r.queue.add(request("PRT-2"));
  r.queue.add(other);
  r.queue.gone(1);
  assert.equal(r.dialogs, 1);
  assert.equal(r.queue.size(), 1);
  r.close();
  r.ticks();
  assert.deepEqual(r.names(), ["PRT-1", "PRT-9"]);
});

test("a dialog still waiting under another goes with its add-in", () => {
  const r = row();
  r.slow = true;
  r.queue.add(request("PRT-1"));
  r.dialogs = 1; // the user opened one while the request was prepared
  r.open(r.started[0]);
  assert.equal(r.dialogs, 2);
  r.queue.gone(1);
  assert.equal(r.dialogs, 1);
});

test("the same request of another connection is its own", () => {
  const r = row();
  r.dialogs = 1;
  assert.equal(r.queue.add(request("PRT-1")), true);
  assert.equal(r.queue.add(request("PRT-1", { connection: 2 })), true);
  r.queue.gone(1);
  r.dialogs = 0;
  r.ticks();
  assert.deepEqual(r.started.map((t) => t.connection), [2]);
});

test("a request waits less long than the add-in saves after a check-out", () => {
  const cs = fs.readFileSync(path.resolve(js, "../../../plugins/cad-addins/core/CadSession.Saving.cs"), "utf8");
  const minutes = Number(/SaveAfterCheckOut = TimeSpan\.FromMinutes\((\d+)\)/.exec(cs)[1]);
  assert.ok(MAX_WAIT_MS < minutes * 60000);
});

test("what waited too long is not shown any more, and the user hears it once", () => {
  const r = row();
  r.dialogs = 1;
  r.queue.add(request("PRT-1"));
  r.time = MAX_WAIT_MS;
  r.queue.tick();
  assert.deepEqual(r.expired, []);
  r.time = MAX_WAIT_MS + 1;
  r.queue.tick(); // said while the dialog is still open
  assert.deepEqual(r.expired, ["PRT-1"]);
  r.dialogs = 0;
  r.ticks();
  assert.deepEqual(r.names(), []);
  assert.deepEqual(r.expired, ["PRT-1"]);
  assert.equal(r.queue.size(), 0);
});

test("a dialog that waited under another one for too long says so as well", () => {
  const r = row();
  r.slow = true;
  r.queue.add(request("PRT-1"));
  r.dialogs = 1;
  r.open(r.started[0]);
  assert.equal(r.started[0].surfaces(MAX_WAIT_MS + 1), false);
  assert.deepEqual(r.expired, ["PRT-1"]);
});

/** A row whose requests wait for something before they end or show. */
function pending() {
  const r = { time: 0, started: [] };
  r.queue = requestQueue({
    busy: () => false, now: () => r.time, waiting: () => {}, expired: () => {},
    start: (ticket) => new Promise((resolve, reject) => r.started.push({ ticket, resolve, reject }))
  });
  return r;
}
const settled = () => new Promise((resolve) => setTimeout(resolve, 0));
const outdated = () => ({ action: "get_outdated", connection: 1, items: [{ file: "a.ipt" }] });

{
  const r = pending();
  assert.equal(r.queue.add(outdated()), true);
  r.time = 5000;
  const whileRunning = r.queue.add(outdated());
  r.started[0].resolve(); // ended with a toast only: "up to date"
  await settled();
  const afterEnd = r.queue.add(outdated());
  let unhandled = null;
  process.once("unhandledRejection", (e) => { unhandled = e.message; });
  r.started[1].reject(new Error("no server"));
  await settled();
  const afterError = r.queue.add(outdated());
  test("the same request is refused while it runs, taken after it ended without a dialog or failed", () => {
    assert.equal(whileRunning, false);
    assert.equal(afterEnd, true);
    assert.equal(afterError, true);
    assert.equal(unhandled, "no server"); // still reaches the crash report
    assert.equal(r.started.length, 3);
  });
}

test("a dialog of a request goes under an open one, any other on top", () => {
  const root = { children: [], appendChild(el) { this.children.push(el); }, insertBefore(el) { this.children.unshift(el); } };
  Object.defineProperty(root, "firstChild", { get: () => root.children[0] });
  assert.equal(mountDialog(root, "first request", {}), false);
  assert.equal(mountDialog(root, "second request", {}), true);
  assert.equal(mountDialog(root, "third request", {}), true);
  assert.equal(mountDialog(root, "the user's own", null), false);
  // from the top: the user's, then the requests in the order they came
  assert.deepEqual(root.children, ["third request", "second request", "first request", "the user's own"]);
});

test("a request that waited is dropped when it is done with by now", () => {
  const mine = { "PRT-1/A": true };
  assert.equal(stillWanted(request("PRT-1"), mine), null);
  assert.ok(stillWanted(request("PRT-2"), mine));
  assert.equal(stillWanted(request("PRT-2", { action: "check_in" }), mine), null);
  const many = { action: "check_out_many", items: [{ item: "PRT-1", revision: "A" }, { item: "PRT-2", revision: "A" }] };
  assert.deepEqual(stillWanted(many, mine).items, [{ item: "PRT-2", revision: "A" }]);
  assert.equal(stillWanted(many, { "PRT-1/A": true, "PRT-2/A": true }), null);
});

console.log(passed + " tests passed");
