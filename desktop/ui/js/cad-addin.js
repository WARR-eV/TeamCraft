// SPDX-License-Identifier: MPL-2.0
// Requests of the TeamCraft add-ins inside CAD programs – Inventor first
// (src/cadlink.rs checks them and sends event `cad-request`). A request is an
// intent from another program, so nothing happens without the user: *show*
// only shows the revision; *check out*, *check out many* and *get outdated*
// ask first; *check in*, *check in all*, *get latest* and *new item* open the
// usual dialog. One at a time: while a dialog is open the next request waits
// (cad-queue-rules.js), and an Enter or Space meant for the CAD program
// answers none of them (key-guard-rules.js).

import { $, call, confirmDialog, dialog, errorText, h, holdKeys, state, toast, tool } from "./core.js";
import { newItemDialog } from "./dialogs.js";
import { cadProgramName, checkOutPicks, newFileTarget, placeFile, stillWanted, watchedGets } from "./cad-addin-rules.js";
import { incompleteGet } from "./get-rules.js";
import { QUEUE_TICK_MS, requestQueue } from "./cad-queue-rules.js";
import { outdatedCount, outdatedGets } from "./local-changes.js";
import { localGetOutdated } from "./navigator.js";
import { openRevision } from "./revision.js";
import { canEdit, checkInAll, fetchWorklist, scanLocalChanges, scanNewFiles } from "./shell.js";
import { ALL_SCOPE, isAbort, taskKey } from "./task-rules.js";
import { whenLoaded } from "./solidcraft-bridge.js";
import { checkinDialog, doCheckout, doCheckoutMany, folderTask, getStructureDialog, reportDownload } from "./workspace.js";

/** Requests wait here while a dialog is open (cad-queue-rules.js). */
var queue = requestQueue({
  busy: function () { return $("dialog-root").children.length > 0; },
  now: function () { return Date.now(); },
  start: start,
  waiting: function (r) {
    toast("Another request from " + cadProgramName(r.program) + " is waiting – it opens when you close this dialog.", "info");
  },
  expired: function (r) {
    var program = cadProgramName(r.program);
    toast("A request from " + program + " waited too long and was not opened – ask again in " + program + ".", "info");
  }
});
/** The timer of the row, while requests wait. */
var ticking = null;

/** One request: `{action, item, revision, project, file, program, items?,
 *  connection}`. */
export function onCadRequest(r) {
  if (!r || !r.action) return;
  var program = cadProgramName(r.program);
  var name = r.item && r.revision ? r.item + "/" + r.revision : null;
  if (!state.me) {
    toast(program + " asked TeamCraft" + (name ? " about " + name : "") + " – sign in first, then try again.", "info");
    return;
  }
  // the window comes to the front
  holdKeys();
  // only shows a tab: nothing to wait for
  if (r.action === "show") { if (name) openRevision(r.item, r.revision); return; }
  queue.add(r);
  if (queue.size() && !ticking) {
    ticking = setInterval(function () {
      queue.tick();
      if (queue.size()) return;
      clearInterval(ticking);
      ticking = null;
    }, QUEUE_TICK_MS);
  }
}

/** An add-in disconnected (event `cad-gone`). */
export function onCadGone(connection) {
  queue.gone(connection);
  onCadPlaces();
}

// ------------------------------------------------------- Place in Inventor

/** The assembly a part would go into (`cad_place_target`), or null. */
var placeTarget = null;
/** The buttons on the screen, each with its way to show itself. */
var placeButtons = [];

/** The active assembly of an add-in changed (event `cad-places`). */
export function onCadPlaces() {
  call("cad_place_target").then(function (target) {
    placeTarget = target || null;
    placeButtons = placeButtons.filter(function (b) { return b.button.isConnected; });
    placeButtons.forEach(function (b) { b.sync(); });
  }, function () {});
}

/** What became of a `place` (event `cad-place-ended`). */
export function onCadPlaceEnded(p) {
  if (p && p.text) toast(p.text, p.failed ? "error" : "info", "Place in Inventor");
}

/** *Place in Inventor* of a revision: hidden unless an add-in has an active
 *  assembly and the revision has a part or an assembly (placeFile). */
export function placeButton(rev, files) {
  var button = tool("Place in Inventor", "launch", function () { place(rev, placeFile(placeTarget, files), placeTarget); });
  var sync = function () {
    var file = placeFile(placeTarget, files);
    button.classList.toggle("hidden", !file);
    button.title = file ? "Get " + file + " and place it into " + placeTarget.name + " (nothing is checked out)" : "";
  };
  sync();
  placeButtons = placeButtons.filter(function (b) { return b.button.isConnected; });
  placeButtons.push({ button: button, sync: sync });
  onCadPlaces();
  return button;
}

/** Gets what is missing or outdated – the same Get as *Get…*, which keeps
 *  changed files –, then asks the add-in to place the file. */
function place(rev, file, target) {
  // the assembly the button named: the Get may take long, and the file goes
  // there or nowhere
  if (!file || !target) return;
  var ref = rev.item_number + "/" + rev.code;
  var rule = rev.state === "released" ? "released" : "latest";
  folderTask("Get " + ref + " to place it", "workspace_get", { item: rev.item_number, code: rev.code, rule: rule },
    { key: taskKey("place", rev.item_number, rev.code), scope: ALL_SCOPE })
    .then(function (r) {
      reportDownload(r, true);
      var why = incompleteGet(r);
      if (!why && (r.clashes || []).length) why = "another file is in the place of one of its files";
      if (why) { toast(file + " was not placed: " + why + ". Get the files again, then place it.", "info"); return; }
      return call("cad_place", { project: rev.project_code, item: rev.item_number, code: rev.code, file: file, into: target.path })
        .then(function (text) { toast(text, "info", "Place in Inventor"); });
    })
    .catch(function (e) { if (!isAbort(e)) toast(errorText(e), "error", "Placing " + file); });
}

/** Runs a request whose turn came. One that waited and is done with by now
 *  goes without a word. The promise settles once its dialog is on the screen,
 *  or it is over without one (cad-queue-rules.js): every path below returns
 *  what it still waits for. */
function start(ticket) {
  var r = ticket.request, program = cadProgramName(r.program);
  var run = function () {
    if (ticket.dropped || !state.me) return;
    if (r.action === "check_out_many") return askCheckOutMany(r, program, ticket);
    if (r.action === "check_in_all") return askCheckInAll(program, ticket);
    if (r.action === "get_outdated") return askGetOutdated(r, program, ticket);
    if (r.action === "new_item") return askNewItem(r, program, ticket);
    if (r.item && r.revision) return onRevisionRequest(r, program, r.item + "/" + r.revision, ticket);
  };
  if (!ticket.waited) return Promise.resolve(run());
  // the check-outs as they are now, after what the user did in between
  return fetchWorklist().then(function () {
    var mine = {};
    ((state.worklist && state.worklist.checkouts) || []).forEach(function (c) { mine[c.item_number + "/" + c.code] = true; });
    r = stillWanted(r, mine);
    if (r) return run();
  }, run);
}

/** The requests about one revision: its tab, then the question or dialog. */
function onRevisionRequest(r, program, name, ticket) {
  var guard = { guardKeys: ticket };
  openRevision(r.item, r.revision);
  return new Promise(function (resolve) {
    whenLoaded("rev:" + r.item + ":" + r.revision, function (tab) {
      resolve(show(tab));
    }, program, resolve);
  });
  // returns nothing where the dialog is open at once
  function show(tab) {
    if (r.action === "check_out") {
      confirmDialog("Check out from " + program, program + " asks TeamCraft to check out " + name + ". Check it out now?", "Check out", false, guard)
        .then(function (yes) { if (yes) doCheckout(tab); });
    } else if (r.action === "check_in") {
      toast(program + " saved " + (r.file ? r.file.split("/").pop() : name) + " – check it in here.");
      return checkinDialog(tab, false, guard);
    } else if (r.action === "get_latest") {
      getStructureDialog(tab.data.rev, guard);
    }
  }
}

/** A question with the list of what it is about; `act` runs on `ok` only. */
function askWithList(title, text, lines, ok, ticket, act) {
  dialog(title, h("div.stack", null, [
    h("p", { text: text }),
    h("ul.small", null, lines.map(function (t) { return h("li", { text: t }); }))
  ]), [
    { label: "Cancel", onClick: function (d) { d.close(); } },
    { label: ok, primary: true, submit: true, onClick: function (d) { d.close(); act(); } }
  ], { guardKeys: ticket });
}

/** One question for all parts; doCheckoutMany names the ones that failed. */
function askCheckOutMany(r, program, ticket) {
  var picks = checkOutPicks(r.items);
  if (!picks.length) return;
  askWithList("Check out from " + program, program + " asks TeamCraft to check out:",
    picks.map(function (p) { return p.item + "/" + p.code + (p.file ? " – " + p.file : ""); }),
    "Check out " + picks.length, ticket,
    function () { doCheckoutMany(picks.map(function (p) { return { project: p.project, item: p.item, code: p.code }; })); });
}

/** *Check in all*, on the check-outs as the server has them now; its own
 *  dialog asks before anything is checked in. */
function askCheckInAll(program, ticket) {
  return fetchWorklist().then(function () {
    if (state.worklist && state.worklist.checkouts.length) return checkInAll({ guardKeys: ticket });
    else if (!ticket.waited) toast("Nothing to check in – you have no check-outs.", "info");
  }, function (err) { toast(errorText(err), "error", "Check in all from " + program); });
}

/** *Get all N outdated files*, for the files open in the CAD program only. */
function askGetOutdated(r, program, ticket) {
  return scanLocalChanges(true).then(function (found) {
    if (!found) return;
    var gets = watchedGets(outdatedGets(found.plan), r.items), n = outdatedCount(gets);
    if (!n) {
      if (ticket.waited) return;
      var failed = (found.plan.errors || []).length;
      toast(failed ? "Could not compare all files with the server – try again."
        : "The files open in " + program + " are up to date, or have changes of yours that are kept.", failed ? "error" : "info");
      return;
    }
    askWithList("Get latest for " + program,
      program + " asks TeamCraft to get the latest version of " + (n === 1 ? "1 outdated file:" : n + " outdated files:"),
      gets.reduce(function (all, g) { return all.concat(g.only); }, []),
      n === 1 ? "Get 1 file" : "Get " + n + " files", ticket,
      function () { localGetOutdated(gets); });
  }).catch(function (err) { toast(errorText(err), "error", "Get latest from " + program); });
}

/** The *New on this computer* dialog for one file. */
function askNewItem(r, program, ticket) {
  var name = String(r.file || "").split("/").pop();
  if (!canEdit()) {
    toast(program + " asked to add " + name + " – you cannot create items.", "info");
    return;
  }
  var look = function () {
    return scanNewFiles(true).then(function (nf) { return newFileTarget(nf, r.file); });
  };
  // a scan that was on its way may have started before the file was saved
  return look().then(function (found) { return found || look(); }).then(function (found) {
    if (found && found.suggestion) {
      var s = found.suggestion;
      return newItemDialog({ paths: s.files.map(function (f) { return f.path; }), name: s.name, type: s.type, guardKeys: ticket });
    } else if (found && found.file) {
      return newItemDialog({ paths: [found.file.path], guardKeys: ticket });
    } else if (ticket.waited) {
      return; // in TeamCraft by now
    } else if (found) {
      var owner = found.addition.owner;
      toast(name + " belongs to " + owner.item + "/" + owner.revision + " – use Add to item under New on this computer.", "info");
    } else {
      toast(name + " is not listed under New on this computer: it is ignored, or not in a project group you can create items in.", "info");
    }
  }).catch(function (err) { toast(errorText(err), "error", "New item from " + program); });
}
