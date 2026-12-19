// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – the task list of the status bar: the pure part (no
// DOM, no imports), so it can be checked on its own
// (scripts/desktop-task-rules.test.mjs). tasks.js runs the tasks and draws
// the list from it.
//
// What may run while something else runs – the whole rule set:
//
// * Every entry has a **scope**: the revisions whose files in the working
//   folder it reads or writes (`{ all: false, revs: ["prt-1|a"] }`), or the
//   whole working folder (`{ all: true }`). Two entries **conflict** when
//   their scopes overlap; *all* overlaps everything.
// * An entry starts only when no running entry conflicts with it and no
//   **earlier** waiting entry conflicts with it – so whatever touches the
//   same revision keeps the order of the clicks, and an entry for another
//   revision may go ahead of one that has to wait.
// * Entries of the **get lane** (Get, Get latest, Get with structure,
//   check-out and its Get, Check out parts, Add files, Get project groups)
//   run **one at a time** whatever their scope: the desktop backend has one
//   cancel switch and one progress stream for all of them.
// * Entries of the **upload lane** (a Check in or Park from its dialog,
//   Check in all, Check in selected, Add to item, Import a CAD folder) run
//   one at a time too: the backend's *Cancel* of an upload stops the one
//   started last, and the check-in dialog follows the one `upload-progress`
//   stream. (New item uploads outside the list: it can only start before a
//   check-in's upload – the check-in dialog is modal while it uploads –, so
//   that *Cancel* still stops the check-in's own upload.)
// * Entries of the **free lane** (Discard my changes, Cancel check-out,
//   Delete locally, the local copies following a move) only need their
//   scope: a discard in one revision runs while a long Get of another one
//   goes on.
// * A **hold** is an entry whose work runs outside the list but must not
//   overlap it – a Check in or Park of a revision (from its dialog until the
//   upload ended), Check in all and Check in selected, signing out,
//   switching the connection, changing the working folder. A hold is shown
//   while it waits and once it does visible work (`active`); one the user
//   only had open in a dialog leaves no line. It is in the free lane unless
//   it says otherwise.
// * The same action twice (`key`, e.g. `get|prt-1|a`) while it waits or runs
//   adds nothing: a button pressed three times runs once.
//
// An entry is `{ id, key, title, lane, hold, scope, state, detail, fraction,
// cancellable, stopping, active, idle, added, started, ended }` with `state`
// waiting → running → done | failed | cancelled (a waiting entry removed from
// the list ends as cancelled without having run), `fraction` 0…1 or null
// (unknown: an indeterminate bar) and `detail` the line under the title.
//
// The queue is never changed in place: every function returns a new one.

/** How long a finished entry stays in the list (ms), by its end state. */
export var KEEP_MS = { done: 5000, cancelled: 3000, failed: 20000 };

/** At most this many finished entries are shown (the newest). */
export var MAX_SETTLED = 5;

/** The scope of the whole working folder. */
export var ALL_SCOPE = { all: true, revs: [] };

/** The lanes; `EXCLUSIVE_LANES` run one entry at a time. */
export var LANES = ["get", "upload", "free"];
export var EXCLUSIVE_LANES = { get: true, upload: true };

/** An empty queue. `seq` numbers the entries. */
export function emptyQueue() {
  return { seq: 0, tasks: [] };
}

/**
 * A key from its parts: `taskKey("get", "PRT-1", "A")` → "get|prt-1|a".
 * Case is ignored (item numbers and the working folder ignore it too); a
 * missing part is empty.
 */
export function taskKey() {
  return Array.prototype.map.call(arguments, function (p) {
    return p === null || p === undefined ? "" : String(p).toLowerCase();
  }).join("|");
}

/** The scope of the revisions `refs` (`[{item, code}]`; item numbers are unique on a server). */
export function revsScope(refs) {
  var revs = [];
  (refs || []).forEach(function (r) {
    var k = taskKey(r.item, r.code);
    if (revs.indexOf(k) < 0) revs.push(k);
  });
  return { all: false, revs: revs };
}

/** The scope of one revision. */
export function revScope(item, code) {
  return revsScope([{ item: item, code: code }]);
}

/** Whether two scopes overlap. A missing scope is the whole working folder. */
export function scopesOverlap(a, b) {
  a = a || ALL_SCOPE;
  b = b || ALL_SCOPE;
  if (a.all || b.all) return true;
  return a.revs.some(function (r) { return b.revs.indexOf(r) >= 0; });
}

/** Whether `task` still has to run or is running. */
export function isLive(task) {
  return task.state === "waiting" || task.state === "running";
}

/** The waiting or running entry with `key`, or null. */
export function liveTask(queue, key) {
  if (!key) return null;
  for (var i = 0; i < queue.tasks.length; i++) {
    if (queue.tasks[i].key === key && isLive(queue.tasks[i])) return queue.tasks[i];
  }
  return null;
}

/** The entry with `id`, or null. */
export function taskById(queue, id) {
  for (var i = 0; i < queue.tasks.length; i++) if (queue.tasks[i].id === id) return queue.tasks[i];
  return null;
}

/** The lane of an entry: the one `spec.lane` names, else "free" for a hold
 *  and "get" for a task. */
export function laneOf(spec) {
  return LANES.indexOf(spec.lane) >= 0 ? spec.lane : spec.hold ? "free" : "get";
}

/**
 * Adds an entry (`spec`: `{ key, title, lane, hold, scope, cancellable }`;
 * lane laneOf(spec), scope the whole working folder unless given) at the
 * end, waiting. Returns `{ queue, task, existing }`: with a waiting or
 * running entry of the same key the queue is unchanged, `task` is that one
 * and `existing` true.
 */
export function addTask(queue, spec, now) {
  var same = liveTask(queue, spec.key);
  if (same) return { queue: queue, task: same, existing: true };
  var scope = spec.scope && !spec.scope.all ? { all: false, revs: spec.scope.revs.slice() } : ALL_SCOPE;
  var hold = !!spec.hold;
  var task = {
    id: queue.seq + 1, key: spec.key || null, title: String(spec.title || "Task"), lane: laneOf(spec),
    hold: hold, scope: scope, state: "waiting", detail: "", fraction: null, cancellable: !hold && !!spec.cancellable, stopping: false,
    active: false, idle: false, added: now, started: null, ended: null
  };
  return { queue: { seq: task.id, tasks: queue.tasks.concat([task]) }, task: task, existing: false };
}

function changeTask(queue, id, ok, fields) {
  var hit = false;
  var tasks = queue.tasks.map(function (t) {
    if (t.id !== id || !ok(t)) return t;
    hit = true;
    return Object.assign({}, t, fields);
  });
  return hit ? { seq: queue.seq, tasks: tasks } : queue;
}

/**
 * The waiting entries that may start now, in order (ids): none conflicts
 * with a running entry or with an earlier waiting one, and at most one entry
 * of each exclusive lane runs.
 */
export function startable(queue) {
  var running = queue.tasks.filter(function (t) { return t.state === "running"; });
  var busy = {};
  running.forEach(function (t) { busy[t.lane] = true; });
  var blocked = [], out = [];
  queue.tasks.forEach(function (t) {
    if (t.state !== "waiting") return;
    var clash = function (o) { return scopesOverlap(o.scope, t.scope); };
    if ((EXCLUSIVE_LANES[t.lane] && busy[t.lane]) || running.some(clash) || blocked.some(clash)) {
      blocked.push(t);
      return;
    }
    out.push(t.id);
    running.push(t);
    busy[t.lane] = true;
  });
  return out;
}

/** A waiting entry starts. */
export function startTask(queue, id, now) {
  return changeTask(queue, id, function (t) { return t.state === "waiting"; }, { state: "running", started: now, detail: "" });
}

/** Progress of a running entry: `view` = `{ fraction, detail, idle }` (each may
 *  be left out); a hold becomes visible. `idle`: it waits for the user (a
 *  question) and does no work meanwhile – see queueWorking. */
export function progressTask(queue, id, view) {
  var fields = { active: true, idle: !!(view && view.idle) };
  if (view && "fraction" in view) {
    var f = view.fraction;
    fields.fraction = typeof f === "number" && isFinite(f) ? Math.min(1, Math.max(0, f)) : null;
  }
  if (view && typeof view.detail === "string") fields.detail = view.detail;
  return changeTask(queue, id, function (t) { return t.state === "running"; }, fields);
}

/** Whether *Stop* may be sent to `task` now (once, while it runs). */
export function canStop(task) {
  return !!task && task.state === "running" && task.cancellable && !task.stopping;
}

/** *Stop* of the running entry was asked for: it ends after the current part of the file. */
export function stopTask(queue, id) {
  return changeTask(queue, id, canStop, { stopping: true });
}

/**
 * A running entry ended: `state` done, failed or cancelled; `detail` the
 * result line. A hold that never did visible work leaves the list at once.
 */
export function settleTask(queue, id, state, detail, now) {
  var t = taskById(queue, id);
  if (!t || t.state !== "running") return queue;
  if (t.hold && !t.active) return dropTask(queue, id);
  var end = state === "failed" || state === "cancelled" ? state : "done";
  return changeTask(queue, id, function () { return true; },
    { state: end, detail: String(detail || ""), ended: now, stopping: false, fraction: end === "done" ? 1 : null });
}

/** A waiting entry leaves before it ran (× in the list, or its context is gone): it ends as cancelled. */
export function removeWaiting(queue, id, now, detail) {
  return changeTask(queue, id, function (t) { return t.state === "waiting"; },
    { state: "cancelled", detail: detail || "Removed – it did not run", ended: now, active: true });
}

/** The queue without the entry `id` (a finished line closed with ×, a hold that showed nothing). */
export function dropTask(queue, id) {
  var tasks = queue.tasks.filter(function (t) { return t.id !== id; });
  return tasks.length === queue.tasks.length ? queue : { seq: queue.seq, tasks: tasks };
}

/** Whether the list shows `task`: every task; a hold while it waits or once it did visible work. */
export function taskVisible(task) {
  return !task.hold || task.state === "waiting" || task.active;
}

/** The entries the list shows, in order. */
export function visibleTasks(queue) {
  return queue.tasks.filter(taskVisible);
}

/** The queue without the finished entries whose time is up, and with at
 *  most MAX_SETTLED finished ones – the ones that ended last (a long Get
 *  added first and ending last keeps its line). */
export function pruneTasks(queue, now) {
  var keep = {};
  queue.tasks.filter(function (t) { return !isLive(t); }).sort(function (a, b) {
    return a.ended - b.ended || a.id - b.id;
  }).slice(-MAX_SETTLED).forEach(function (t) {
    if (now - t.ended < (KEEP_MS[t.state] || KEEP_MS.done)) keep[t.id] = true;
  });
  var tasks = queue.tasks.filter(function (t) { return isLive(t) || keep[t.id]; });
  return tasks.length === queue.tasks.length ? queue : { seq: queue.seq, tasks: tasks };
}

/** Milliseconds until pruneTasks would drop the next finished entry, or null when none waits for it. */
export function nextPruneIn(queue, now) {
  var best = null;
  queue.tasks.forEach(function (t) {
    if (isLive(t)) return;
    var left = Math.max(0, t.ended + (KEEP_MS[t.state] || KEEP_MS.done) - now);
    if (best === null || left < best) best = left;
  });
  return best;
}

/** Whether an entry waits or runs (holds included, shown or not). */
export function queueBusy(queue) {
  return queue.tasks.some(isLive);
}

/**
 * Whether work on the working folder waits or runs: a task, or a hold that
 * reported work (an upload). A hold whose dialog is open, or that waits for
 * the user's answer (`idle`), is no work: the background scan of the working
 * folder goes on meanwhile (tasks.js counts this as a transfer).
 */
export function queueWorking(queue) {
  return queue.tasks.some(function (t) {
    return isLive(t) && (!t.hold || (t.state === "running" && t.active && !t.idle));
  });
}

/** How many shown entries are in each state. */
export function queueCounts(queue) {
  var out = { waiting: 0, running: 0, done: 0, failed: 0, cancelled: 0 };
  visibleTasks(queue).forEach(function (t) { out[t.state]++; });
  return out;
}

/** The line under an entry's title. */
export function taskDetail(task) {
  if (task.state === "waiting") return "Waiting";
  if (task.state === "running") return task.stopping ? "Stopping after the current part of the file …" : task.detail || "Starting …";
  return task.detail || (task.state === "done" ? "Done" : task.state === "failed" ? "Failed" : "Stopped");
}

/** The mark before an entry's title (the state in words: `taskStateLabel`). */
export var TASK_MARK = { waiting: "…", running: "", done: "✓", failed: "!", cancelled: "–" };

/** The state of an entry in words (screen readers, tooltips). */
export function taskStateLabel(task) {
  return { waiting: "Waiting", running: "Running", done: "Done", failed: "Failed", cancelled: "Stopped" }[task.state] || task.state;
}

/** The entry the status bar line is about: the running one of the get lane,
 *  else the first running one shown; null when none runs. */
export function leadTask(queue) {
  var lead = null;
  visibleTasks(queue).forEach(function (t) {
    if (t.state === "running" && (!lead || (t.lane === "get" && lead.lane !== "get"))) lead = t;
  });
  return lead;
}

/**
 * The one line of the status bar: the lead entry (leadTask), or once all are
 * done the newest result, and how many wait. "" when nothing is shown.
 */
export function summaryLine(queue) {
  var running = leadTask(queue), waiting = 0, last = null;
  visibleTasks(queue).forEach(function (t) {
    if (t.state === "waiting") waiting++;
    else if (t.state !== "running") last = t;
  });
  var more = waiting ? " · " + waiting + " waiting" : "";
  if (running) return running.title + " – " + taskDetail(running) + more;
  if (waiting) return waiting + " waiting";
  if (last) return (TASK_MARK[last.state] ? TASK_MARK[last.state] + " " : "") + last.title + " – " + taskDetail(last);
  return "";
}

/** The head of the list: "1 running · 3 waiting", or "Done" when nothing is left to do. */
export function headLine(queue) {
  var c = queueCounts(queue), parts = [];
  if (c.running) parts.push(c.running + " running");
  if (c.waiting) parts.push(c.waiting + " waiting");
  if (c.failed) parts.push(c.failed + " failed");
  return parts.length ? parts.join(" · ") : "Done";
}

/**
 * Why an entry waits, for its line: the first entry before it that touches
 * the same files, named – also a hold that shows no line, such as an open
 * check-in dialog ("Waiting for Check in PRT-1/A and 2 more") –, else the
 * Get or upload that runs.
 */
export function waitText(queue, id) {
  var t = taskById(queue, id);
  if (!t || t.state !== "waiting") return "";
  var before = queue.tasks.filter(function (o) {
    return o.id < id && isLive(o) && scopesOverlap(o.scope, t.scope);
  });
  if (before.length) return "Waiting for " + before[0].title + (before.length > 1 ? " and " + (before.length - 1) + " more" : "");
  if (t.lane === "get") return "Waiting for the Get that runs";
  if (t.lane === "upload") return "Waiting for the upload that runs";
  return "Waiting";
}

/**
 * The progress of a Get (`workspace-progress` event of the desktop backend:
 * `{done, total, current, bytes_done, bytes_total}`) as `{ fraction, detail }`;
 * `fmtSize(bytes)` writes a size. Before the files are counted the bar is
 * indeterminate.
 */
export function getProgressView(p, fmtSize) {
  p = p || {};
  if (!p.total) return { fraction: null, detail: "Comparing with the working folder …" };
  var n = Math.min((p.done || 0) + (p.current ? 1 : 0), p.total);
  var bytes = p.bytes_total > 0;
  return {
    fraction: bytes ? (p.bytes_done || 0) / p.bytes_total : (p.done || 0) / p.total,
    detail: n + " of " + p.total + " files" + (bytes ? " · " + fmtSize(p.bytes_done || 0) + " of " + fmtSize(p.bytes_total) : "") +
      (p.current ? " – " + p.current : "")
  };
}

/**
 * The error of an entry that did not run, or of a click that added nothing
 * (the same entry waits or runs already): `name` "AbortError", like an
 * aborted fetch. Callers leave it alone – the user caused it and the list
 * shows it.
 */
export function abortError(message) {
  var err = new Error(message || "Not started");
  err.name = "AbortError";
  return err;
}

/** Whether `err` is such an AbortError. */
export function isAbort(err) {
  return !!err && err.name === "AbortError";
}
