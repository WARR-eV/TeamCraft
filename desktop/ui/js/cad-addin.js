// SPDX-License-Identifier: MPL-2.0
// Requests of the TeamCraft add-ins inside CAD programs – Inventor first
// (src/cadlink.rs checks them and sends event `cad-request`). A request is an
// intent from another program, so nothing happens without the user: *show*
// only shows the revision, *check out* asks first, *check in* opens the usual
// check-in dialog, *get latest* the Get dialog of the revision.

import { confirmDialog, state, toast } from "./core.js";
import { openRevision } from "./revision.js";
import { whenLoaded } from "./solidcraft-bridge.js";
import { checkinDialog, doCheckout, getStructureDialog } from "./workspace.js";

/** "Inventor" for `inventor` (the add-in's `cad` in its hello). */
export function cadProgramName(program) {
  if (program === "inventor") return "Inventor";
  if (!program) return "The CAD program";
  return program.charAt(0).toUpperCase() + program.slice(1);
}

/** One request: `{action, item, revision, project, file, program}`. */
export function onCadRequest(r) {
  if (!r || !r.item || !r.revision) return;
  var program = cadProgramName(r.program);
  var name = r.item + "/" + r.revision;
  if (!state.me) {
    toast(program + " asked TeamCraft about " + name + " – sign in first, then try again.", "info");
    return;
  }
  openRevision(r.item, r.revision);
  if (r.action === "show") return;
  whenLoaded("rev:" + r.item + ":" + r.revision, function (tab) {
    if (r.action === "check_out") {
      confirmDialog("Check out from " + program, program + " asks TeamCraft to check out " + name + ". Check it out now?", "Check out")
        .then(function (yes) { if (yes) doCheckout(tab); });
    } else if (r.action === "check_in") {
      toast(program + " saved " + (r.file ? r.file.split("/").pop() : name) + " – check it in here.");
      checkinDialog(tab, false);
    } else if (r.action === "get_latest") {
      getStructureDialog(tab.data.rev);
    }
  }, program);
}
