// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – watching the working folder in the background: the
// pure part (no DOM, no server calls), so it can be checked on its own
// (scripts/desktop-background-scan.test.mjs). shell.js runs the timer.
//
// Every TICK_MS the app takes the stamp of the working folder (the Rust
// command `working_folder_stamp`, src/folderwatch.rs: metadata of the
// tracked files only – cheap, no server). When the stamp changed and then
// stayed the same for one more tick (a CAD program saving many files is
// done), *Local changes* and *New on this computer* are scanned again. Every
// FULL_MS they are scanned anyway – the stamp cannot see a new file in a
// folder without tracked files. Nothing runs while a transfer (check-in,
// Get, upload) or a scan is on its way; the actions that change the working
// folder scan on their own.
//
// Files a CAD program saved although they were not checked out ("loose",
// e.g. Inventor's *Save All*) are told to the user right away, once each.

/** How often the stamp is taken. */
export var TICK_MS = 15000;
/** How often the full scans run anyway. */
export var FULL_MS = 10 * 60 * 1000;

/** A fresh memory of the watch. */
export function initialWatch() {
  return { seen: null, pending: null, fullAt: 0, told: {} };
}

/**
 * One tick: `memo` (from initialWatch or the last step), `stamp` (the
 * command's answer, `{stamp, loose}`), `now` (ms). Returns `{memo, scan,
 * reason}`: `scan` true when the scans should run now – `reason` "changed"
 * (the folder changed and settled) or "periodic" (FULL_MS passed).
 */
export function watchStep(memo, stamp, now) {
  var m = { seen: memo.seen, pending: memo.pending, fullAt: memo.fullAt, told: memo.told };
  var s = (stamp && stamp.stamp) || "";
  if (m.seen === null) {
    // the first stamp: the scans of the start already ran
    m.seen = s;
    m.fullAt = now;
    return { memo: m, scan: false, reason: null };
  }
  if (s !== m.seen) {
    if (m.pending !== s) {
      // changed: wait one tick until the CAD program is done saving
      m.pending = s;
      return { memo: m, scan: false, reason: null };
    }
    m.seen = s;
    m.pending = null;
    m.fullAt = now;
    return { memo: m, scan: true, reason: "changed" };
  }
  m.pending = null;
  if (now - m.fullAt >= FULL_MS) {
    m.fullAt = now;
    return { memo: m, scan: true, reason: "periodic" };
  }
  return { memo: m, scan: false, reason: null };
}

/**
 * The loose files (paths of `stamp.loose`) not told yet, and the memory with
 * them marked as told. A file that is no longer loose (checked out, put back)
 * is forgotten, so it is told again if it becomes loose once more.
 */
export function newlyLoose(memo, stamp) {
  var now = {}, fresh = [];
  ((stamp && stamp.loose) || []).forEach(function (p) {
    now[p] = true;
    if (!memo.told[p]) fresh.push(p);
  });
  var m = { seen: memo.seen, pending: memo.pending, fullAt: memo.fullAt, told: now };
  return { memo: m, fresh: fresh };
}

/** The notice for files saved without a check-out, for someone who has
 *  never seen it: what happened, that nothing reached the server, what to do. */
export function looseNoticeText(paths) {
  var n = paths.length;
  if (!n) return "";
  var name = function (p) { return String(p).split("/").pop(); };
  var which = n === 1 ? name(paths[0]) : n + " files";
  return which + (n === 1 ? " was" : " were") + " saved although you have not checked " + (n === 1 ? "it" : "them") +
    " out – your CAD program saved " + (n === 1 ? "it" : "them") + " anyway (for example Inventor's Save All). " +
    "Nothing was sent to the server. In the worklist you can put back the server version (↶) or check out to keep your " +
    (n === 1 ? "file." : "files.");
}

/**
 * The line under the worklist's head that says whether the working folder is
 * being checked (#572: the worklist is drawn before the scans are done, so
 * it must say that the lists may still change). `scanning` is shell.js
 * workingFolderScans(), `at` the times (ms) the last scans finished (null:
 * none yet), `now` the clock. `{busy, text}`, or null before anything ran.
 * When both lists were scanned, the older time counts: everything was
 * checked by then.
 */
export function scanStateText(scanning, at, now) {
  if (scanning && (scanning.localChanges || scanning.newFiles)) {
    return { busy: true, text: "Checking the working folder – the lists below may still change" };
  }
  var times = [at && at.localChanges, at && at.newFiles].filter(function (t) { return typeof t === "number"; });
  if (!times.length) return null;
  var mins = Math.floor(Math.max(0, now - Math.min.apply(null, times)) / 60000);
  var ago = mins < 1 ? "just now" : mins < 60 ? mins + " min ago" : Math.floor(mins / 60) + " h ago";
  return { busy: false, text: "Working folder checked " + ago };
}
