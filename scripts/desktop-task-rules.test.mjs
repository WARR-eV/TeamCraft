// SPDX-License-Identifier: MPL-2.0
// Unit tests of desktop/ui/js/task-rules.js – the task list of the status
// bar: what waits for what, what runs side by side, what the list shows.
// Plain Node.js, no packages; run by the CI job `ui`:
//
//   node scripts/desktop-task-rules.test.mjs
//
// The module sits in a folder without package.json, so it is imported as a
// data: URL module instead of by path.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const file = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../desktop/ui/js/task-rules.js");
const src = fs.readFileSync(file, "utf8");
const {
  ALL_SCOPE, KEEP_MS, MAX_SETTLED, abortError, addTask, canStop, dropTask, emptyQueue, getProgressView, headLine, isAbort, laneOf, leadTask,
  liveTask, nextPruneIn, progressTask, pruneTasks, queueBusy, queueCounts, queueWorking, removeWaiting, revScope, revsScope, scopesOverlap,
  settleTask, startTask, startable, stopTask, summaryLine, taskById, taskDetail, taskKey, taskVisible, visibleTasks, waitText
} = await import("data:text/javascript;base64," + Buffer.from(src).toString("base64"));

let n = 0;
function test(name, fn) { fn(); n++; console.log("ok - " + name); }

/** Adds the specs in order; returns the queue and the ids. */
function queueOf(specs, now) {
  let q = emptyQueue();
  const ids = specs.map((s) => {
    const r = addTask(q, s, now || 0);
    q = r.queue;
    return r.task.id;
  });
  return { q, ids };
}
/** Starts what may start, as tasks.js does. */
function run(q, now) {
  startable(q).forEach((id) => { q = startTask(q, id, now || 0); });
  return q;
}
const state = (q, id) => taskById(q, id).state;
const get = (item, code, extra) => Object.assign({ key: taskKey("get", item, code), title: "Get " + item + "/" + code, scope: revScope(item, code) }, extra);
const discard = (item, code, extra) => Object.assign({ key: taskKey("discard", item, code), title: "Discard", lane: "free", scope: revScope(item, code) }, extra);

test("keys and scopes ignore case; the whole folder overlaps everything", () => {
  assert.equal(taskKey("get", "PRT-1", "A"), "get|prt-1|a");
  assert.equal(taskKey("x", null, undefined, 3), "x|||3");
  assert.deepEqual(revsScope([{ item: "PRT-1", code: "A" }, { item: "prt-1", code: "a" }, { item: "PRT-2", code: "A" }]),
    { all: false, revs: ["prt-1|a", "prt-2|a"] });
  assert.equal(scopesOverlap(revScope("PRT-1", "A"), revScope("prt-1", "a")), true);
  assert.equal(scopesOverlap(revScope("PRT-1", "A"), revScope("PRT-1", "B")), false);
  assert.equal(scopesOverlap(ALL_SCOPE, revScope("PRT-1", "A")), true);
  assert.equal(scopesOverlap(revsScope([]), ALL_SCOPE), true, "the whole folder waits for everything");
  assert.equal(scopesOverlap(revsScope([]), revScope("PRT-1", "A")), false);
  assert.equal(scopesOverlap(undefined, revScope("PRT-1", "A")), true, "no scope is the whole folder");
});

test("lanes: a task is a Get unless it says otherwise, a hold is free unless it says otherwise", () => {
  assert.equal(laneOf({}), "get");
  assert.equal(laneOf({ lane: "free" }), "free");
  assert.equal(laneOf({ lane: "upload" }), "upload");
  assert.equal(laneOf({ lane: "bogus" }), "get");
  assert.equal(laneOf({ hold: true }), "free");
  assert.equal(laneOf({ hold: true, lane: "upload" }), "upload");
  const { q, ids } = queueOf([{ title: "x", scope: { all: false, revs: ["a|b"] } }]);
  assert.deepEqual(taskById(q, ids[0]).scope, { all: false, revs: ["a|b"] });
  assert.equal(addTask(emptyQueue(), { title: "y" }, 0).task.scope.all, true, "no scope: the whole folder");
});

test("a button pressed three times runs once: the same key while it waits or runs adds nothing", () => {
  let { q, ids } = queueOf([get("PRT-1", "A")]);
  const again = addTask(q, get("prt-1", "a"), 1);
  assert.equal(again.existing, true);
  assert.equal(again.queue, q, "the queue is unchanged");
  assert.equal(again.task.id, ids[0]);
  q = run(q);
  assert.equal(addTask(q, get("PRT-1", "A"), 2).existing, true, "also while it runs");
  q = settleTask(q, ids[0], "done", "", 3);
  const later = addTask(q, get("PRT-1", "A"), 4);
  assert.equal(later.existing, false, "once it ended, the same action runs again");
  assert.equal(liveTask(later.queue, "get|prt-1|a").id, later.task.id);
  assert.equal(addTask(q, { title: "no key" }, 5).existing, false);
  assert.equal(addTask(addTask(q, { title: "no key" }, 5).queue, { title: "no key" }, 6).existing, false, "no key: never a duplicate");
});

test("the get lane runs one at a time, in the order of the clicks", () => {
  let { q, ids } = queueOf([get("PRT-1", "A"), get("PRT-2", "A"), get("PRT-3", "A")]);
  q = run(q);
  assert.deepEqual(ids.map((id) => state(q, id)), ["running", "waiting", "waiting"]);
  assert.equal(waitText(q, ids[1]), "Waiting for the Get that runs");
  q = run(settleTask(q, ids[0], "done", "", 1));
  assert.deepEqual(ids.map((id) => state(q, id)), ["done", "running", "waiting"]);
  q = run(settleTask(q, ids[1], "failed", "boom", 2));
  assert.deepEqual(ids.map((id) => state(q, id)), ["done", "failed", "running"], "a failed task does not stop the next");
});

test("the upload lane runs one at a time, beside the get lane", () => {
  const up = (item) => ({ key: taskKey("checkin", item, "A"), title: "Check in " + item, hold: true, lane: "upload", scope: revScope(item, "A") });
  let { q, ids } = queueOf([get("PRT-1", "A"), up("PRT-2"), up("PRT-3"), discard("PRT-4", "A")]);
  q = run(q);
  assert.deepEqual(ids.map((id) => state(q, id)), ["running", "running", "waiting", "running"]);
  assert.equal(waitText(q, ids[2]), "Waiting for the upload that runs");
  q = run(settleTask(q, ids[1], "done", "", 1));
  assert.equal(state(q, ids[2]), "running");
});

test("Discard of one part runs while a long Get of another one goes on; of the same part it waits", () => {
  let { q, ids } = queueOf([get("ASM-1", "A"), discard("PRT-9", "A"), discard("ASM-1", "A", { key: "discard|asm" })]);
  q = run(q);
  assert.deepEqual(ids.map((id) => state(q, id)), ["running", "running", "waiting"]);
  assert.equal(waitText(q, ids[2]), "Waiting for Get ASM-1/A", "the task it waits for, named");
  q = run(settleTask(q, ids[0], "done", "", 1));
  assert.equal(state(q, ids[2]), "running");
});

test("whatever touches the same revision keeps the order of the clicks; others may go ahead", () => {
  // a Get of PRT-1 waits for the Get that runs; a discard of PRT-1 must not
  // overtake it, a discard of PRT-2 may
  let { q, ids } = queueOf([get("ASM-1", "A"), get("PRT-1", "A"), discard("PRT-1", "A"), discard("PRT-2", "A")]);
  q = run(q);
  assert.deepEqual(ids.map((id) => state(q, id)), ["running", "waiting", "waiting", "running"]);
  q = run(settleTask(q, ids[0], "done", "", 1));
  assert.deepEqual(ids.map((id) => state(q, id)), ["done", "running", "waiting", "running"]);
  q = run(settleTask(q, ids[1], "done", "", 2));
  assert.equal(state(q, ids[2]), "running");
});

test("the whole working folder waits for everything before it, and everything after it waits for it", () => {
  const signOut = { key: "sign-out", title: "Sign out", hold: true, scope: ALL_SCOPE };
  let { q, ids } = queueOf([discard("PRT-1", "A"), signOut, discard("PRT-2", "A"), get("PRT-3", "A")]);
  q = run(q);
  assert.deepEqual(ids.map((id) => state(q, id)), ["running", "waiting", "waiting", "waiting"]);
  q = run(settleTask(q, ids[0], "done", "", 1));
  assert.deepEqual(ids.map((id) => state(q, id)), ["done", "running", "waiting", "waiting"]);
  // signing out shows what it does (signOutFlow)
  q = progressTask(q, ids[1], { detail: "Looking for local changes" });
  q = run(settleTask(q, ids[1], "done", "Signed out", 2));
  assert.deepEqual(ids.map((id) => state(q, id)), ["done", "done", "running", "running"]);
});

test("a check-out with parts holds the whole folder; without parts only its revision", () => {
  let { q, ids } = queueOf([{ key: "checkout|asm-1|a", title: "Check out", scope: ALL_SCOPE }, discard("PRT-2", "A")]);
  q = run(q);
  assert.deepEqual(ids.map((id) => state(q, id)), ["running", "waiting"]);
  ({ q, ids } = queueOf([{ key: "checkout|asm-1|a", title: "Check out", scope: revScope("ASM-1", "A") }, discard("PRT-2", "A")]));
  q = run(q);
  assert.deepEqual(ids.map((id) => state(q, id)), ["running", "running"]);
});

test("a hold shows while it waits and once it does visible work; one only open in a dialog leaves no line", () => {
  const hold = { key: "checkin|prt-1|a", title: "Check in PRT-1/A", hold: true, lane: "upload", scope: revScope("PRT-1", "A") };
  let { q, ids } = queueOf([get("PRT-1", "A"), hold]);
  q = run(q);
  const h = () => taskById(q, ids[1]);
  assert.equal(taskVisible(h()), true, "waiting: shown");
  assert.equal(h().cancellable, false, "a hold has no Stop");
  q = run(settleTask(q, ids[0], "done", "", 1));
  assert.equal(h().state, "running");
  assert.equal(taskVisible(h()), false, "its dialog is open: no line");
  assert.equal(queueBusy(q), true, "but the queue is busy – the update window waits");
  // released without visible work: gone
  const quiet = settleTask(q, ids[1], "cancelled", "Closed", 2);
  assert.equal(taskById(quiet, ids[1]), null);
  // with visible work: shown, then a result line
  q = progressTask(q, ids[1], { fraction: 0.5, detail: "Uploading a.ipt" });
  assert.equal(taskVisible(h()), true);
  assert.equal(h().fraction, 0.5);
  q = settleTask(q, ids[1], "done", "Checked in", 3);
  assert.equal(h().state, "done");
  assert.equal(h().fraction, 1);
  assert.equal(queueBusy(q), false);
});

test("a hold or task removed before it ran ends as stopped, shown", () => {
  let { q, ids } = queueOf([get("PRT-1", "A"), get("PRT-2", "A"), { key: "h", title: "Hold", hold: true }]);
  q = run(q);
  q = removeWaiting(q, ids[1], 5, undefined);
  assert.equal(state(q, ids[1]), "cancelled");
  assert.equal(taskById(q, ids[1]).detail, "Removed – it did not run");
  q = removeWaiting(q, ids[2], 6, "Signed out – it did not run");
  assert.equal(taskVisible(taskById(q, ids[2])), true, "a removed hold says so");
  assert.equal(removeWaiting(q, ids[0], 7), q, "a running task is not removed");
});

test("Stop: only a running task that can stop, and only once", () => {
  let { q, ids } = queueOf([get("PRT-1", "A", { cancellable: true }), get("PRT-2", "A", { cancellable: true }), discard("PRT-3", "A")]);
  q = run(q);
  assert.equal(canStop(taskById(q, ids[0])), true);
  assert.equal(canStop(taskById(q, ids[1])), false, "waiting: removed with ×, not stopped");
  assert.equal(canStop(taskById(q, ids[2])), false, "a discard cannot stop half-way");
  q = stopTask(q, ids[0]);
  assert.equal(taskById(q, ids[0]).stopping, true);
  assert.equal(canStop(taskById(q, ids[0])), false);
  assert.equal(stopTask(q, ids[0]), q, "a second Stop changes nothing");
  assert.match(taskDetail(taskById(q, ids[0])), /Stopping/);
  q = settleTask(q, ids[0], "cancelled", "", 1);
  assert.equal(taskById(q, ids[0]).stopping, false);
  assert.equal(taskDetail(taskById(q, ids[0])), "Stopped");
});

test("the queue is never changed in place", () => {
  const { q, ids } = queueOf([get("PRT-1", "A")]);
  const copy = JSON.parse(JSON.stringify(q));
  const q2 = progressTask(startTask(q, ids[0], 1), ids[0], { fraction: 0.3, detail: "x" });
  settleTask(q2, ids[0], "done", "", 2);
  dropTask(q2, ids[0]);
  pruneTasks(q2, 1e9);
  assert.deepEqual(q, copy);
  assert.equal(startTask(q2, ids[0], 3), q2, "starting a running task changes nothing");
  assert.equal(progressTask(q, ids[0], { fraction: 1 }), q, "progress of a waiting task changes nothing");
  assert.equal(settleTask(q, ids[0], "done", "", 1), q, "a waiting task does not settle");
  assert.equal(dropTask(q, 999), q);
});

test("progress: a fraction between 0 and 1 or unknown, the detail kept unless given", () => {
  let { q, ids } = queueOf([get("PRT-1", "A")]);
  q = run(q);
  q = progressTask(q, ids[0], { fraction: 1.7, detail: "a" });
  assert.equal(taskById(q, ids[0]).fraction, 1);
  q = progressTask(q, ids[0], { fraction: NaN });
  assert.equal(taskById(q, ids[0]).fraction, null);
  assert.equal(taskById(q, ids[0]).detail, "a");
  q = progressTask(q, ids[0], { fraction: -1 });
  assert.equal(taskById(q, ids[0]).fraction, 0);
  q = progressTask(q, ids[0], { detail: "b" });
  assert.equal(taskById(q, ids[0]).fraction, 0, "left out: unchanged");
});

test("finished lines stay a few seconds – failures longer – and at most MAX_SETTLED of them", () => {
  let { q, ids } = queueOf([get("A", "1"), get("B", "1"), discard("C", "1")]);
  q = run(q);
  q = settleTask(q, ids[0], "done", "", 1000);
  q = run(q);
  q = settleTask(q, ids[1], "failed", "x", 1000);
  assert.equal(nextPruneIn(q, 1000), KEEP_MS.done);
  assert.equal(pruneTasks(q, 1000 + KEEP_MS.done - 1), q);
  const later = pruneTasks(q, 1000 + KEEP_MS.done);
  assert.equal(taskById(later, ids[0]), null);
  assert.equal(taskById(later, ids[1]).state, "failed");
  assert.equal(nextPruneIn(later, 1000 + KEEP_MS.done), KEEP_MS.failed - KEEP_MS.done);
  assert.equal(taskById(later, ids[2]).state, "running", "a live task is never pruned");
  assert.equal(nextPruneIn(emptyQueue(), 0), null);
  // many finished at once: the newest MAX_SETTLED stay
  let many = emptyQueue();
  for (let i = 0; i < MAX_SETTLED + 3; i++) {
    const r = addTask(many, discard("P" + i, "A"), 0);
    many = settleTask(startTask(r.queue, r.task.id, 0), r.task.id, "done", "", 10);
  }
  const kept = pruneTasks(many, 11);
  assert.equal(kept.tasks.length, MAX_SETTLED);
  assert.equal(kept.tasks[0].id, 4, "the oldest left");
});

test("the status bar line and the list head", () => {
  let { q, ids } = queueOf([discard("PRT-9", "A"), get("PRT-1", "A"), get("PRT-2", "A")]);
  assert.equal(summaryLine(emptyQueue()), "");
  assert.equal(headLine(emptyQueue()), "Done");
  q = run(q);
  q = progressTask(q, ids[1], { fraction: 0.5, detail: "3 of 6 files" });
  assert.equal(summaryLine(q), "Get PRT-1/A – 3 of 6 files · 1 waiting", "the running Get first");
  assert.equal(leadTask(q).id, ids[1], "the bar and Stop of the status bar are the Get's");
  assert.equal(headLine(q), "2 running · 1 waiting");
  assert.deepEqual(queueCounts(q), { waiting: 1, running: 2, done: 0, failed: 0, cancelled: 0 });
  q = settleTask(q, ids[0], "done", "Put back", 1);
  q = settleTask(q, ids[1], "failed", "No connection", 2);
  q = run(q);
  q = settleTask(q, ids[2], "done", "Got 4 files", 3);
  assert.equal(summaryLine(q), "✓ Get PRT-2/A – Got 4 files");
  assert.equal(headLine(q), "1 failed");
  // a hold with nothing to show is not counted
  const held = run(addTask(emptyQueue(), { key: "h", title: "Check in", hold: true }, 0).queue);
  assert.equal(summaryLine(held), "");
  assert.equal(visibleTasks(held).length, 0);
  assert.equal(leadTask(held), null, "a hold with nothing to show leads nothing");
  const uploading = progressTask(held, 1, { fraction: 0.4, detail: "Uploading a.ipt" });
  assert.equal(leadTask(uploading).id, 1, "without a Get the upload leads");
  assert.equal(summaryLine(uploading), "Check in – Uploading a.ipt");
});

test("the progress of a Get: unknown until the files are counted, then by bytes", () => {
  const size = (b) => b + " B";
  assert.deepEqual(getProgressView(null, size), { fraction: null, detail: "Comparing with the working folder …" });
  assert.deepEqual(getProgressView({ done: 0, total: 0 }, size).fraction, null);
  assert.deepEqual(getProgressView({ done: 2, total: 4, current: "c.ipt", bytes_done: 50, bytes_total: 200 }, size),
    { fraction: 0.25, detail: "3 of 4 files · 50 B of 200 B – c.ipt" });
  assert.deepEqual(getProgressView({ done: 4, total: 4 }, size), { fraction: 1, detail: "4 of 4 files" });
  assert.equal(getProgressView({ done: 9, total: 4, current: "x" }, size).detail.indexOf("4 of 4 files"), 0, "never more than the total");
});

test("AbortError: a task that did not run, or a click that added nothing", () => {
  const e = abortError("Already in the list of tasks");
  assert.equal(e.name, "AbortError");
  assert.equal(isAbort(e), true);
  assert.equal(isAbort(new Error("x")), false);
  assert.equal(isAbort(null), false);
  assert.equal(abortError().message, "Not started");
});

test("the finished lines kept are the ones that ended last, not the ones added last", () => {
  let q = emptyQueue();
  for (let i = 0; i < MAX_SETTLED + 2; i++) q = addTask(q, { key: "k" + i, title: "T" + i, lane: "free", scope: revScope("P" + i, "A") }, 0).queue;
  startable(q).forEach((id) => { q = startTask(q, id, 0); });
  // the first added (id 1) ends last
  for (let id = 2; id <= MAX_SETTLED + 2; id++) q = settleTask(q, id, "done", "", 100 + id);
  q = settleTask(q, 1, "failed", "", 500);
  const kept = pruneTasks(q, 600).tasks.map((t) => t.id);
  assert.equal(kept.length, MAX_SETTLED);
  assert.ok(kept.includes(1), "the long task that ended last keeps its line");
  assert.ok(!kept.includes(2) && !kept.includes(3), "the ones that ended first leave");
});

test("why it waits: the first task before it, named – also a hold that shows no line", () => {
  const dialog = { key: "checkin|prt-1|a", title: "Check in PRT-1/A", hold: true, lane: "upload", scope: revScope("PRT-1", "A") };
  let { q, ids } = queueOf([dialog, get("PRT-1", "A"), discard("PRT-1", "A")]);
  q = run(q);
  assert.equal(taskVisible(taskById(q, ids[0])), false, "the open check-in dialog shows no line");
  assert.equal(waitText(q, ids[1]), "Waiting for Check in PRT-1/A");
  assert.equal(waitText(q, ids[2]), "Waiting for Check in PRT-1/A and 1 more");
  assert.equal(waitText(q, ids[0]), "", "a running entry waits for nothing");
});

test("an entry taken out unblocks the ones after it", () => {
  let { q, ids } = queueOf([get("PRT-1", "A"), get("ASM-1", "A"), discard("ASM-1", "A")]);
  q = run(q);
  assert.deepEqual(ids.map((id) => state(q, id)), ["running", "waiting", "waiting"]);
  q = removeWaiting(q, ids[1], 1, "gone");
  assert.deepEqual(startable(q), [ids[2]], "the discard waited only for the Get of its revision");
});

test("a waiting entry blocked by its lane still blocks a later entry of its revision in another lane", () => {
  let { q, ids } = queueOf([get("PRT-1", "A"), get("ASM-1", "A"), discard("ASM-1", "A"), discard("PRT-9", "A")]);
  q = run(q);
  assert.deepEqual(ids.map((id) => state(q, id)), ["running", "waiting", "waiting", "running"],
    "the discard of ASM-1 keeps the order of the clicks; the one of PRT-9 goes ahead");
});

test("a task of the whole working folder at the head is not overtaken", () => {
  let { q, ids } = queueOf([get("PRT-1", "A"), { key: "get-groups", title: "Get project groups", scope: ALL_SCOPE },
    discard("PRT-9", "A"), get("PRT-8", "A")]);
  q = run(q);
  assert.deepEqual(ids.map((id) => state(q, id)), ["running", "waiting", "waiting", "waiting"]);
  q = run(settleTask(q, ids[0], "done", "", 1));
  assert.deepEqual(ids.map((id) => state(q, id)), ["done", "running", "waiting", "waiting"]);
});

test("work on the working folder: tasks, and holds only while they do work", () => {
  const hold = { key: "checkin|prt-1|a", title: "Check in PRT-1/A", hold: true, lane: "upload", scope: revScope("PRT-1", "A") };
  let { q, ids } = queueOf([hold]);
  q = run(q);
  assert.equal(queueBusy(q), true);
  assert.equal(queueWorking(q), false, "a dialog that is open is no work: the folder watch goes on");
  q = progressTask(q, ids[0], { detail: "Waiting for your answer …", idle: true });
  assert.equal(queueWorking(q), false, "nor a question");
  assert.equal(taskVisible(taskById(q, ids[0])), true, "but the question shows");
  q = progressTask(q, ids[0], { detail: "Uploading a.ipt", fraction: 0.5 });
  assert.equal(queueWorking(q), true, "the upload is");
  const t = queueOf([get("PRT-2", "A")]);
  assert.equal(queueWorking(t.q), true, "a waiting task is");
  assert.equal(queueWorking(run(settleTask(run(t.q), t.ids[0], "done", "", 1))), false);
});

console.log(n + " tests passed");
