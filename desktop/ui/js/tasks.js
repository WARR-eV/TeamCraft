// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – the task list of the status bar: runs the slow work on
// the working folder in order and shows it. The rules – what waits for what,
// what runs side by side – are in task-rules.js (pure, tested); this module
// owns the one queue, starts what may start, and draws:
//
// * the one line in the status bar (`#status-tasks`): the running task, its
//   progress, *Stop* (task-rules.js leadTask), how many wait – a click
//   shows or hides the list;
// * the list (`#tasks`) above the status bar at the right: one line per
//   task, in order – running with its bar and *Stop*, waiting with ×
//   (remove it before it starts), finished with ✓ or ! for a few seconds.
//   An overlay: it never moves the page under the pointer. Like the tabs of
//   a browser, finished lines leave only once the pointer is off the list:
//   the line under the pointer is still the one it was aimed at.
//
// A click puts its task into the list at once and returns; the list is drawn
// in the next frame (at most once per frame, however many progress events
// come), each line updated in place – a button is never replaced under the
// pointer.
//
// Nesting rule (no deadlock): the work of a task never adds a task or a hold
// and waits for it, and the code holding a scope (`holdScope`, `withScope`)
// never waits for a task of an overlapping scope.
import { $, ICONS, beginTransfer, errorText, h, svgIcon } from "./core.js";
import { fmtSize } from "/static/shared/js/format.js";
import { TASK_MARK, abortError, addTask, canStop, dropTask, emptyQueue, getProgressView, headLine, isAbort, leadTask, liveTask, nextPruneIn, progressTask, pruneTasks, queueBusy, queueWorking, removeWaiting, settleTask, startTask, startable, stopTask, summaryLine, taskById, taskDetail, taskStateLabel, visibleTasks, waitText } from "./task-rules.js";

var taskQueue = emptyQueue();
/** id → { spec, hold, resolve, reject } of every waiting or running entry. */
var taskJobs = {};
/** The counted transfer (core.js beginTransfer) while work on the working
 *  folder waits or runs (task-rules.js queueWorking): the background folder
 *  watch waits for it; an open dialog of a hold does not hold it up. */
var taskTransferEnd = null;
/** The idle requests run in a task of their own (idleSoon). */
var taskIdleTimer = 0;
/** *Stop* is sent again at most this often while the stopped task reports
 *  progress: a Stop that reached the backend before the work had started
 *  (the backend resets its switch at the start) is not lost. */
var STOP_RESEND_MS = 500;
/** name → function, run once when no entry waits or runs (whenTasksIdle). */
var taskIdleWaiters = {};
var taskView = null;
var taskFrame = 0, taskPruneTimer = 0;
/** How often a finished line due to leave looks again whether the pointer
 *  left the list (pointerleave paints at once; this covers a leave the
 *  webview does not report, e.g. the list hidden under the pointer). */
var POINTER_RECHECK_MS = 1000;
/** A pointer resting on the list this long keeps nothing: the lines leave. */
var POINTER_REST_MS = 10000;
var taskPointerMoved = 0;
/** Whether the list is shown (the status bar line toggles it; this session only). */
var taskListOpen = true;

var STOP_TITLE = "Stop after the current part of the file – the files copied so far stay; the next Get continues";

/** Builds the status bar line and the list (main.js, before the shell is used). */
export function initTasks() {
  if (taskView) return;
  var line = $("status-tasks"), panel = $("tasks");
  if (!line || !panel) return;
  var bar = h("progress.status-tasks-bar", { max: "1", "aria-label": "Progress of the running task" });
  var text = h("span.status-tasks-text");
  var toggle = h("button.status-tasks-toggle", { type: "button", "aria-controls": "tasks", "aria-expanded": "true",
    title: "Show or hide the list of tasks" }, [bar, text]);
  var stop = h("button.status-tasks-stop.hidden", { type: "button", title: STOP_TITLE }, "Stop");
  line.append(toggle, stop);
  var count = h("span.tasks-count", { "aria-live": "polite" });
  var hide = h("button.icon.tasks-hide", { type: "button", title: "Hide the list – the status bar keeps showing the running task",
    "aria-label": "Hide the list of tasks" }, svgIcon(ICONS.chevron));
  var list = h("ol.tasks-list");
  panel.append(h("div.tasks-head", null, [h("strong", { text: "Tasks" }), count, hide]), list);
  toggle.addEventListener("click", function () { taskListOpen = !taskListOpen; scheduleTasksPaint(); });
  hide.addEventListener("click", function () { taskListOpen = false; scheduleTasksPaint(); });
  stop.addEventListener("click", function () {
    var t = leadTask(taskQueue);
    if (t) stopRunning(t.id);
  });
  // one listener for every line's button: lines are updated in place
  list.addEventListener("click", function (e) {
    var btn = e.target.closest ? e.target.closest("button.task-act") : null;
    var li = btn ? btn.closest("li.task") : null;
    if (li) onTaskAct(Number(li.dataset.id));
  });
  panel.addEventListener("pointermove", function () { taskPointerMoved = Date.now(); });
  panel.addEventListener("pointerleave", scheduleTasksPaint);
  // the toasts stay above the list (app.css .toasts uses --tasks-h)
  if (typeof ResizeObserver === "function") {
    new ResizeObserver(function () {
      var hgt = panel.classList.contains("hidden") ? 0 : panel.offsetHeight;
      document.documentElement.style.setProperty("--tasks-h", hgt ? hgt + 8 + "px" : "0px");
    }).observe(panel);
  }
  taskView = { line: line, bar: bar, text: text, toggle: toggle, stop: stop, panel: panel, count: count, list: list, rows: {} };
}

// ------------------------------------------------------------------ the API

/**
 * Adds a task of the list and returns the promise of its result. `spec`:
 *
 * * `title` – the line in the list ("Get PRT-1/A");
 * * `key` – the same key while the task waits or runs adds nothing: the call
 *   rejects with an AbortError (`duplicate: true`) and the line flashes;
 * * `scope` – what it touches (task-rules.js revScope / revsScope /
 *   ALL_SCOPE; default the whole working folder);
 * * `lane` – "get" (the default: one at a time with the other Gets),
 *   "upload" (one at a time with the other uploads) or "free" (work that
 *   uses neither – discard, cancel check-out: it only waits for its scope);
 * * `run(ctl)` – starts the work when its turn comes, returns a promise;
 *   `ctl.progress({ fraction, detail })` shows progress;
 * * `detail` – the line under the title while it runs, until progress says
 *   more ("Putting back the server version …"; default "Starting …");
 * * `cancel()` – asks the running work to stop (then *Stop* is offered); a
 *   result with `cancelled: true` ends the line as stopped;
 * * `describe(result)` – the result line;
 * * `progress: "get"` – the `workspace-progress` events of the desktop
 *   backend are this task's progress.
 *
 * Removed before it ran (×, dropWaiting): rejects with an AbortError.
 */
export function queueTask(spec) {
  return enterTask(spec, false);
}

/**
 * Waits until nothing that overlaps `spec.scope` waits before it or runs
 * (and, with `lane: "upload"`, no other upload), then resolves with a hold `{ progress(view), release(state, detail) }`;
 * until `release` (once; done, failed or cancelled) the tasks of an
 * overlapping scope wait. Shown in the list while it waits and once it calls
 * `progress`. Removed while it waits: rejects with an AbortError.
 */
export function holdScope(spec) {
  return enterTask(spec, true);
}

/**
 * holdScope, then `fn(hold)` (a promise); the hold is released however it
 * ends – done, or failed/cancelled with the error passed on.
 */
export function withScope(spec, fn) {
  return holdScope(spec).then(function (hold) {
    var out;
    try { out = Promise.resolve(fn(hold)); } catch (e) { out = Promise.reject(e); }
    return out.then(function (v) {
      hold.release("done", describeSafely(spec, v));
      return v;
    }, function (err) {
      // cancelled by the user (a question answered with Cancel): no line left behind
      if (isAbort(err)) hold.release("dropped");
      else hold.release("failed", errorText(err));
      throw err;
    });
  });
}

/** Runs `fn` once no entry waits or runs – at once when the list is idle.
 *  Requests of the same `name` fold into one. */
export function whenTasksIdle(name, fn) {
  if (!queueBusy(taskQueue)) { fn(); return; }
  taskIdleWaiters[name] = fn;
}

/** Whether an entry waits or runs (the update window and the scans wait for it). */
export function tasksBusy() {
  return queueBusy(taskQueue);
}

/** Removes every waiting entry: they were planned for a context that is gone
 *  (another working folder, a signed-out user). Running ones finish. */
export function dropWaiting(reason) {
  // all at once, then one start: removed one by one, the removal of the
  // first could start a later one before its own turn to be removed
  var now = Date.now(), jobs = [];
  taskQueue.tasks.filter(function (t) { return t.state === "waiting"; }).forEach(function (t) {
    taskQueue = removeWaiting(taskQueue, t.id, now, reason);
    if (taskJobs[t.id]) jobs.push(taskJobs[t.id]);
    delete taskJobs[t.id];
  });
  if (!jobs.length) return;
  jobs.forEach(function (job) { job.reject(abortError(reason || "Removed – it did not run")); });
  afterTaskChange();
}

/** "waiting", "running" or null: the state of the entry with `key`. */
export function taskStateOf(key) {
  var t = liveTask(taskQueue, key);
  return t ? t.state : null;
}

/** The entry with `key` leaves the list if it still waits (`reason` on its
 *  line, an AbortError for its caller); true when it did. */
export function removeIfWaiting(key, reason) {
  var t = liveTask(taskQueue, key);
  if (!t || t.state !== "waiting") return false;
  removeQueued(t.id, reason);
  return true;
}

/** The entry with `key`: removed while it waits, asked to stop while it runs. */
export function cancelTask(key) {
  var t = liveTask(taskQueue, key);
  if (!t) return;
  if (t.state === "waiting") removeQueued(t.id, "Removed – it did not run");
  else stopRunning(t.id);
}

/** A `workspace-progress` event of the desktop backend: the progress of the
 *  running Get – only a task with `progress: "get"` takes it. */
export function onGetProgress(p) {
  var t = runningGetTask();
  var job = t ? taskJobs[t.id] : null;
  if (!job || job.spec.progress !== "get") return;
  taskQueue = progressTask(taskQueue, t.id, getProgressView(p, fmtSize));
  stopAgain(t.id, job);
  scheduleTasksPaint();
}

/** A stopped task still reports progress: send its *Stop* again (STOP_RESEND_MS). */
function stopAgain(id, job) {
  var t = taskById(taskQueue, id);
  if (!t || !t.stopping || !job.spec.cancel || Date.now() - (job.stopSent || 0) < STOP_RESEND_MS) return;
  job.stopSent = Date.now();
  try { job.spec.cancel(); } catch (e) { console.error(e); }
}

// --------------------------------------------------------------- the runner

function enterTask(spec, hold) {
  initTasks();
  var added = addTask(taskQueue, { key: spec.key, title: spec.title, lane: spec.lane, hold: hold, scope: spec.scope,
    cancellable: typeof spec.cancel === "function" }, Date.now());
  if (added.existing) {
    flashTask(added.task.id);
    var dup = abortError("Already in the list of tasks");
    dup.duplicate = true;
    return Promise.reject(dup);
  }
  taskQueue = added.queue;
  var job = { spec: spec, hold: hold };
  var promise = new Promise(function (resolve, reject) { job.resolve = resolve; job.reject = reject; });
  taskJobs[added.task.id] = job;
  startTasks();
  syncTransfer();
  scheduleTasksPaint();
  return promise;
}

/** Starts every entry that may start now (task-rules.js startable). */
function startTasks() {
  startable(taskQueue).forEach(function (id) {
    var job = taskJobs[id];
    if (!job) { taskQueue = dropTask(taskQueue, id); return; }
    taskQueue = startTask(taskQueue, id, Date.now());
    // a hold becomes visible only by its own progress
    if (job.spec.detail && !job.hold) taskQueue = progressTask(taskQueue, id, { detail: String(job.spec.detail) });
    if (job.hold) grantHold(id, job);
    else runJob(id, job);
  });
}

function isRunning(id) {
  var t = taskById(taskQueue, id);
  return !!t && t.state === "running";
}

function runJob(id, job) {
  var ctl = { progress: function (view) {
    if (!isRunning(id)) return;
    taskQueue = progressTask(taskQueue, id, view);
    stopAgain(id, job);
    scheduleTasksPaint();
  } };
  // started in a microtask: a click handler that added the task returns first
  Promise.resolve().then(function () { return job.spec.run(ctl); })
    .then(function (value) { finishJob(id, job, true, value); }, function (err) { finishJob(id, job, false, err); });
}

function describeSafely(spec, value) {
  try { return spec.describe ? String(spec.describe(value) || "") : ""; } catch (e) { return ""; }
}

function finishJob(id, job, ok, value) {
  var state, detail;
  if (ok) {
    state = value && value.cancelled ? "cancelled" : "done";
    detail = describeSafely(job.spec, value) || (state === "cancelled" ? "Stopped" : "");
  } else if (isAbort(value)) {
    state = "cancelled";
    detail = value.message;
  } else {
    state = "failed";
    detail = errorText(value);
  }
  taskQueue = settleTask(taskQueue, id, state, detail, Date.now());
  delete taskJobs[id];
  if (ok) job.resolve(value); else job.reject(value);
  afterTaskChange();
}

function grantHold(id, job) {
  job.resolve({
    progress: function (view) {
      if (!isRunning(id)) return;
      taskQueue = progressTask(taskQueue, id, view);
      syncTransfer();
      scheduleTasksPaint();
    },
    // state: done, failed, cancelled – or "dropped": it leaves no line
    release: function (state, detail) {
      if (!isRunning(id)) return;
      taskQueue = state === "dropped" ? dropTask(taskQueue, id) : settleTask(taskQueue, id, state || "done", detail, Date.now());
      delete taskJobs[id];
      afterTaskChange();
    }
  });
}

function removeQueued(id, detail) {
  var t = taskById(taskQueue, id);
  if (!t || t.state !== "waiting") return;
  taskQueue = removeWaiting(taskQueue, id, Date.now(), detail);
  var job = taskJobs[id];
  delete taskJobs[id];
  if (job) job.reject(abortError(detail || "Removed – it did not run"));
  afterTaskChange();
}

function stopRunning(id) {
  var t = taskById(taskQueue, id);
  if (!canStop(t)) return;
  taskQueue = stopTask(taskQueue, id);
  var job = taskJobs[id];
  if (job && job.spec.cancel) {
    job.stopSent = Date.now();
    try { job.spec.cancel(); } catch (e) { console.error(e); }
  }
  scheduleTasksPaint();
}

/** After an entry ended or left: start what may start now, follow the
 *  counted transfer and, once nothing waits or runs, the idle requests. */
function afterTaskChange() {
  startTasks();
  syncTransfer();
  scheduleTasksPaint();
  if (!queueBusy(taskQueue)) idleSoon();
}

/** The counted transfer follows queueWorking: begun when work waits or runs, ended when none does. */
function syncTransfer() {
  var working = queueWorking(taskQueue);
  if (working && !taskTransferEnd) {
    taskTransferEnd = beginTransfer();
  } else if (!working && taskTransferEnd) {
    var end = taskTransferEnd;
    taskTransferEnd = null;
    end();
  }
}

/** The idle requests run in a task of their own: a caller that adds its
 *  next task when one ended (`queueTask(a).then(…queueTask(b))`) does so
 *  first, and the queue is not idle between the two. */
function idleSoon() {
  if (taskIdleTimer) return;
  taskIdleTimer = setTimeout(function () {
    taskIdleTimer = 0;
    if (queueBusy(taskQueue)) return;
    var waiters = taskIdleWaiters;
    taskIdleWaiters = {};
    Object.keys(waiters).forEach(function (name) {
      try { waiters[name](); } catch (e) { console.error(e); }
    });
  }, 0);
}

function runningGetTask() {
  for (var i = 0; i < taskQueue.tasks.length; i++) {
    var t = taskQueue.tasks[i];
    if (t.state === "running" && t.lane === "get") return t;
  }
  return null;
}

// ----------------------------------------------------------------- the view

function scheduleTasksPaint() {
  if (taskFrame || !taskView) return;
  taskFrame = requestAnimationFrame(paintTasks);
}

function setText(el, text) {
  if (el.textContent !== text) el.textContent = text;
}

/** A <progress> for `fraction`: a value, or indeterminate while it is unknown. */
function paintProgress(bar, fraction) {
  if (fraction === null || fraction === undefined) {
    if (bar.hasAttribute("value")) bar.removeAttribute("value");
  } else if (bar.value !== fraction) {
    bar.value = fraction;
  }
}

function paintTasks() {
  taskFrame = 0;
  var v = taskView, now = Date.now();
  // the pointer on the list: nothing leaves by itself (pointerleave paints);
  // a pointer resting there long keeps nothing
  var pointerIn = !v.panel.classList.contains("hidden") && v.panel.matches(":hover") && now - taskPointerMoved < POINTER_REST_MS;
  if (!pointerIn) taskQueue = pruneTasks(taskQueue, now);
  var shown = visibleTasks(taskQueue);
  // the status bar line
  v.line.classList.toggle("hidden", !shown.length);
  setText(v.text, summaryLine(taskQueue));
  var lead = leadTask(taskQueue);
  v.bar.classList.toggle("hidden", !lead);
  if (lead) paintProgress(v.bar, lead.fraction);
  // shown while the lead can stop; while it stops it stays (focus kept), inert
  v.stop.classList.toggle("hidden", !lead || !lead.cancellable);
  v.stop.setAttribute("aria-disabled", canStop(lead) ? "false" : "true");
  v.toggle.setAttribute("aria-expanded", taskListOpen ? "true" : "false");
  // the list: one line per entry, in order, updated in place
  v.panel.classList.toggle("hidden", !shown.length || !taskListOpen);
  setText(v.count, headLine(taskQueue));
  var seen = {};
  shown.forEach(function (t) { seen[t.id] = true; });
  // the lines that left go first: the ones below are then already in place
  // and are not moved (a moved button loses its focus and a click on it)
  Object.keys(v.rows).forEach(function (id) {
    if (seen[id]) return;
    v.rows[id].el.remove();
    delete v.rows[id];
  });
  shown.forEach(function (t, i) {
    var row = v.rows[t.id] || (v.rows[t.id] = makeTaskRow(t));
    paintTaskRow(row, t);
    var at = v.list.children[i];
    if (at !== row.el) v.list.insertBefore(row.el, at || null);
  });
  // the next finished line to leave
  clearTimeout(taskPruneTimer);
  var wait = nextPruneIn(taskQueue, now);
  if (wait !== null) taskPruneTimer = setTimeout(scheduleTasksPaint, pointerIn ? Math.max(wait, POINTER_RECHECK_MS) : wait + 30);
}

function makeTaskRow(t) {
  var row = {
    mark: h("span.task-mark", { "aria-hidden": "true" }),
    // the state for screen readers (the mark is hidden from them)
    said: h("span.visually-hidden"),
    title: h("span.task-title"),
    detail: h("span.task-detail"),
    bar: h("progress.task-bar", { max: "1" }),
    act: h("button.task-act", { type: "button" }),
    state: null
  };
  row.el = h("li.task", { "data-id": String(t.id) }, [row.mark, h("span.task-main", null, [h("span.task-name", null, [row.said, row.title]), row.detail, row.bar]), row.act]);
  return row;
}

function paintTaskRow(row, t) {
  if (row.state !== t.state) {
    if (row.state) row.el.classList.remove("task-" + row.state);
    row.el.classList.add("task-" + t.state);
    row.state = t.state;
  }
  row.el.classList.toggle("stopping", !!t.stopping);
  setText(row.mark, TASK_MARK[t.state] || "");
  setText(row.said, taskStateLabel(t) + ": ");
  setText(row.title, t.title);
  setText(row.detail, t.state === "waiting" ? waitText(taskQueue, t.id) : taskDetail(t));
  var barLabel = "Progress of " + t.title;
  if (row.bar.getAttribute("aria-label") !== barLabel) row.bar.setAttribute("aria-label", barLabel);
  var tip = t.title + " – " + taskStateLabel(t);
  if (row.el.title !== tip) row.el.title = tip;
  row.bar.classList.toggle("hidden", t.state !== "running");
  if (t.state === "running") paintProgress(row.bar, t.fraction);
  // the line's button: × before it runs, Stop while it runs (when it can
  // stop), × to close it once it ended
  var act = t.state === "waiting" ? { text: "×", label: "Remove " + t.title + " from the list", title: "Remove from the list – it has not started" }
    : t.state === "running" ? (t.cancellable ? { text: "Stop", label: "Stop " + t.title, title: STOP_TITLE, disabled: !canStop(t) } : null)
    : { text: "×", label: "Close the line of " + t.title, title: "Close this line" };
  row.act.classList.toggle("invisible", !act);
  if (!act) return;
  setText(row.act, act.text);
  if (row.act.getAttribute("aria-label") !== act.label) row.act.setAttribute("aria-label", act.label);
  if (row.act.title !== act.title) row.act.title = act.title;
  // inert, not disabled: a disabled button would drop the keyboard focus
  row.act.setAttribute("aria-disabled", act.disabled ? "true" : "false");
}

function onTaskAct(id) {
  var t = taskById(taskQueue, id);
  if (!t) return;
  if (t.state === "waiting") removeQueued(id, "Removed – it did not run");
  else if (t.state === "running") stopRunning(id);
  else {
    taskQueue = dropTask(taskQueue, id);
    scheduleTasksPaint();
  }
}

/** The line of an entry that was asked for again flashes (the list closed: the status bar line). */
function flashTask(id) {
  if (!taskView) return;
  var row = taskView.rows[id];
  var el = taskListOpen && row ? row.el : taskView.line;
  el.classList.remove("task-flash");
  // restart the animation
  void el.offsetWidth;
  el.classList.add("task-flash");
  setTimeout(function () { el.classList.remove("task-flash"); }, 900);
}
