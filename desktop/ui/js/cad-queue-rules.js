// SPDX-License-Identifier: MPL-2.0
// One dialog of the CAD add-ins at a time (cad-addin.js, dialog() of
// core.js): a request that arrives while a dialog is open waits in a row.
// Tested by scripts/desktop-cad-queue.test.mjs.

/** How long a request that started and shows no dialog yet counts as on its
 *  way at most: the same one asked again meanwhile is not taken. One whose
 *  `start` promise settled is over at once. */
export var PENDING_MS = 30000;
/** How often the row looks whether the next one can start. */
export var QUEUE_TICK_MS = 500;
/** A request that waited longer than this is out of date. The add-in saves
 *  the files of its *Check out and save* only when the check-out arrives
 *  within 3 minutes (CadSession.Saving.cs `SaveAfterCheckOut`): the minute
 *  left is for confirming and checking out. */
export var MAX_WAIT_MS = 2 * 60 * 1000;

/** What makes two requests the same: the add-in that asks, the action and what
 *  it is about. */
export function requestKey(r) {
  var of = [];
  if (r.action === "check_out_many") of = (r.items || []).map(function (i) { return i.item + "/" + i.revision; });
  else if (r.action === "get_outdated") of = (r.items || []).map(function (i) { return i.file; });
  else if (r.action === "new_item") of = [r.file];
  else if (r.action !== "check_in_all") of = [r.item + "/" + r.revision];
  return r.connection + "|" + r.action + "|" + of.map(function (s) { return String(s).toLowerCase(); }).sort().join("|");
}

/** The ticket of one request. Everything it opens carries it (`guardKeys`
 *  of dialog()), so the row knows what is on the screen. */
function ticket(r, now) {
  var dismissers = [];
  var t = {
    request: r, key: requestKey(r), connection: r.connection, since: now,
    /** It did not start or show at once. */
    waited: false,
    /** It had a dialog on the screen: the user's from then on. */
    seen: false,
    /** It is not to be shown any more. */
    dropped: false,
    /** It is over: it showed what it had to, or ended with a word only. */
    ended: false,
    end: function () { t.ended = true; },
    attached: false, open: 0, onHeld: null, onExpired: null,
    /** Whether it waited too long at `now`; the first time, the user is told. */
    expired: function (now) {
      if (t.seen || t.dropped || !t.waited || now - t.since <= MAX_WAIT_MS) return false;
      t.dropped = true;
      if (t.onExpired) t.onExpired(r);
      return true;
    },
    /** A dialog of it was made; `dismiss` closes it. Returns what to call
     *  once it is closed. */
    attach: function (dismiss) {
      t.attached = true;
      t.open++;
      dismissers.push(dismiss);
      return function () {
        t.open--;
        dismissers.splice(dismissers.indexOf(dismiss), 1);
      };
    },
    /** Its dialog waits under another one. */
    held: function () {
      if (t.waited) return;
      t.waited = true;
      if (t.onHeld) t.onHeld(r);
    },
    /** Its dialog is about to show at `now`: false to close it unseen. */
    surfaces: function (now) {
      t.expired(now);
      if (t.dropped) return false;
      t.seen = true;
      return true;
    },
    /** The add-in is gone: what nobody saw yet goes too. A dialog on the
     *  screen stays, with whatever was typed into it. */
    drop: function () {
      if (t.seen) return;
      t.dropped = true;
      dismissers.slice().forEach(function (dismiss) { dismiss(); });
    }
  };
  return t;
}

/**
 * The row of requests. `env`: `busy()` – a dialog is open –, `now()`,
 * `start(ticket)` – runs a request; the promise it returns settles once its
 * dialog is on the screen or it is over without one –, `waiting(request)` – tells the user one
 * waits –, `expired(request)` – tells them one waited too long. `add(request)` takes one, `pump()` starts the next once no dialog is
 * open, `tick()` – every QUEUE_TICK_MS while some wait – does so once no dialog was
 * open twice in a row (a next step of the same flow goes first), also after a
 * request that ended without a dialog, `gone(connection)` forgets those of an
 * add-in that disconnected.
 */
export function requestQueue(env) {
  var waiting = [], started = [], idle = false;
  function same(t, now) {
    return !t.dropped && (t.open > 0 || (!t.attached && !t.ended && now - t.since < PENDING_MS));
  }
  function pump() {
    var now = env.now();
    while (waiting.length && !env.busy()) {
      var t = waiting.shift();
      if (t.expired(now)) continue;
      started.push(t);
      var over = env.start(t);
      // an error stays unhandled: crash.js puts it into the crash report
      if (over) over.then(t.end, function (e) { t.end(); throw e; });
      return; // one at a time: the next once this one's dialog is closed
    }
  }
  return {
    add: function (r) {
      var now = env.now(), next = ticket(r, now);
      // done with: its dialogs were closed
      started = started.filter(function (t) { return !(t.attached && !t.open) && now - t.since < MAX_WAIT_MS || t.open > 0; });
      var known = function (t) { return t.key === next.key; };
      if (waiting.some(known) || started.some(function (t) { return known(t) && same(t, now); })) return false;
      next.onHeld = env.waiting;
      next.onExpired = env.expired;
      if (env.busy()) next.held();
      waiting.push(next);
      pump();
      return true;
    },
    pump: pump,
    tick: function () {
      var now = env.now();
      waiting = waiting.filter(function (t) { return !t.expired(now); });
      var free = !env.busy();
      if (free && idle) pump();
      idle = free && !idle;
    },
    gone: function (connection) {
      waiting = waiting.filter(function (t) { return t.connection !== connection; });
      started.filter(function (t) { return t.connection === connection; }).forEach(function (t) { t.drop(); });
    },
    size: function () { return waiting.length; }
  };
}

/** Puts the backdrop of a new dialog into `root` (dialog-root). One of a
 *  request (`ticket`) never covers another: with a dialog open it goes to the
 *  bottom and waits there. Returns whether it waits. */
export function mountDialog(root, backdrop, ticket) {
  var waits = !!ticket && root.children.length > 0;
  if (waits) root.insertBefore(backdrop, root.firstChild);
  else root.appendChild(backdrop);
  return waits;
}
