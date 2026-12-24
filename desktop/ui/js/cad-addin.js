// SPDX-License-Identifier: MPL-2.0
// Requests of the TeamCraft add-ins inside CAD programs – Inventor first
// (src/cadlink.rs checks them and sends event `cad-request`). A request is an
// intent from another program, so nothing happens without the user: *show*
// only shows the revision; *check out*, *check out many* and *get outdated*
// ask first; *check in*, *check in all*, *get latest* and *new item* open the
// usual dialog. Each of these is opened with `guardKeys`: an Enter or Space
// meant for the CAD program answers none of them (key-guard-rules.js).

import { confirmDialog, dialog, errorText, h, state, toast } from "./core.js";
import { newItemDialog } from "./dialogs.js";
import { cadProgramName, checkOutPicks, newFileTarget, watchedGets } from "./cad-addin-rules.js";
import { outdatedCount, outdatedGets } from "./local-changes.js";
import { localGetOutdated } from "./navigator.js";
import { openRevision } from "./revision.js";
import { canEdit, checkInAll, fetchWorklist, scanLocalChanges, scanNewFiles } from "./shell.js";
import { whenLoaded } from "./solidcraft-bridge.js";
import { checkinDialog, doCheckout, doCheckoutMany, getStructureDialog } from "./workspace.js";

/** The option of dialog() for everything a request opens. */
var GUARD = { guardKeys: true };

/** One request: `{action, item, revision, project, file, program, items?}`. */
export function onCadRequest(r) {
  if (!r || !r.action) return;
  var program = cadProgramName(r.program);
  var name = r.item && r.revision ? r.item + "/" + r.revision : null;
  if (!state.me) {
    toast(program + " asked TeamCraft" + (name ? " about " + name : "") + " – sign in first, then try again.", "info");
    return;
  }
  // the window comes to the front: nothing in it keeps the focus for a key
  // the user is typing in the CAD program
  if (document.activeElement) document.activeElement.blur();
  if (r.action === "check_out_many") askCheckOutMany(r, program);
  else if (r.action === "check_in_all") askCheckInAll(program);
  else if (r.action === "get_outdated") askGetOutdated(r, program);
  else if (r.action === "new_item") askNewItem(r, program);
  else if (name) onRevisionRequest(r, program, name);
}

/** The requests about one revision: its tab, then the question or dialog. */
function onRevisionRequest(r, program, name) {
  openRevision(r.item, r.revision);
  if (r.action === "show") return;
  whenLoaded("rev:" + r.item + ":" + r.revision, function (tab) {
    if (r.action === "check_out") {
      confirmDialog("Check out from " + program, program + " asks TeamCraft to check out " + name + ". Check it out now?", "Check out", false, GUARD)
        .then(function (yes) { if (yes) doCheckout(tab); });
    } else if (r.action === "check_in") {
      toast(program + " saved " + (r.file ? r.file.split("/").pop() : name) + " – check it in here.");
      checkinDialog(tab, false, GUARD);
    } else if (r.action === "get_latest") {
      getStructureDialog(tab.data.rev, GUARD);
    }
  }, program);
}

/** A question with the list of what it is about; `act` runs on `ok` only. */
function askWithList(title, text, lines, ok, act) {
  dialog(title, h("div.stack", null, [
    h("p", { text: text }),
    h("ul.small", null, lines.map(function (t) { return h("li", { text: t }); }))
  ]), [
    { label: "Cancel", onClick: function (d) { d.close(); } },
    { label: ok, primary: true, submit: true, onClick: function (d) { d.close(); act(); } }
  ], GUARD);
}

/** One question for all parts; doCheckoutMany names the ones that failed. */
function askCheckOutMany(r, program) {
  var picks = checkOutPicks(r.items);
  if (!picks.length) return;
  askWithList("Check out from " + program, program + " asks TeamCraft to check out:",
    picks.map(function (p) { return p.item + "/" + p.code + (p.file ? " – " + p.file : ""); }),
    "Check out " + picks.length,
    function () { doCheckoutMany(picks.map(function (p) { return { project: p.project, item: p.item, code: p.code }; })); });
}

/** *Check in all*, on the check-outs as the server has them now; its own
 *  dialog asks before anything is checked in. */
function askCheckInAll(program) {
  fetchWorklist().then(function () {
    if (state.worklist && state.worklist.checkouts.length) checkInAll(GUARD);
    else toast("Nothing to check in – you have no check-outs.", "info");
  }, function (err) { toast(errorText(err), "error", "Check in all from " + program); });
}

/** *Get all N outdated files*, for the files open in the CAD program only. */
function askGetOutdated(r, program) {
  scanLocalChanges(true).then(function (found) {
    if (!found) return;
    var gets = watchedGets(outdatedGets(found.plan), r.items), n = outdatedCount(gets);
    if (!n) {
      var failed = (found.plan.errors || []).length;
      toast(failed ? "Could not compare all files with the server – try again."
        : "The files open in " + program + " are up to date, or have changes of yours that are kept.", failed ? "error" : "info");
      return;
    }
    askWithList("Get latest for " + program,
      program + " asks TeamCraft to get the latest version of " + (n === 1 ? "1 outdated file:" : n + " outdated files:"),
      gets.reduce(function (all, g) { return all.concat(g.only); }, []),
      n === 1 ? "Get 1 file" : "Get " + n + " files",
      function () { localGetOutdated(gets); });
  }).catch(function (err) { toast(errorText(err), "error", "Get latest from " + program); });
}

/** The *New on this computer* dialog for one file. */
function askNewItem(r, program) {
  var name = String(r.file || "").split("/").pop();
  if (!canEdit()) {
    toast(program + " asked to add " + name + " – you cannot create items.", "info");
    return;
  }
  var look = function () {
    return scanNewFiles(true).then(function (nf) { return newFileTarget(nf, r.file); });
  };
  // a scan that was on its way may have started before the file was saved
  look().then(function (found) { return found || look(); }).then(function (found) {
    if (found && found.suggestion) {
      var s = found.suggestion;
      newItemDialog({ paths: s.files.map(function (f) { return f.path; }), name: s.name, type: s.type, guardKeys: true });
    } else if (found && found.file) {
      newItemDialog({ paths: [found.file.path], guardKeys: true });
    } else if (found) {
      var owner = found.addition.owner;
      toast(name + " belongs to " + owner.item + "/" + owner.revision + " – use Add to item under New on this computer.", "info");
    } else {
      toast(name + " is not listed under New on this computer: it is ignored, or not in a project group you can create items in.", "info");
    }
  }).catch(function (err) { toast(errorText(err), "error", "New item from " + program); });
}
