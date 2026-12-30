// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – *Settings → CAD add-ins*: install, update and remove
// the TeamCraft add-in for Autodesk Inventor (src/cadaddin.rs does the file
// work, cad-addin-setup-rules.js decides what is shown).
// Part of the desktop UI (ES modules, no build step; js/main.js starts it).

import { call, confirmDialog, errorNotice, errorText, h, toast } from "./core.js";
import { addinDone, cadAddinView } from "./cad-addin-setup-rules.js";

/** Draws the section into `box` and loads the status. */
export function cadAddinSettings(box) {
  var status = null;

  function draw(error) {
    var v = cadAddinView(status);
    box.replaceChildren.apply(box, v.rows.map(function (row) {
      return h("div.row.cad-addin-row", null, [
        h("strong", { text: row.name }),
        h("span.small.cad-addin-state" + (row.level ? "." + row.level : ""), { text: row.text })
      ].concat(row.buttons.map(function (b) {
        return h("button.small", { type: "button", "aria-label": b.label + " the add-in – " + row.name, on: { click: function () { act(b.action); } } }, b.label);
      })));
    }).concat(v.notes.map(function (n) {
      return h(n.level === "warn" ? "p.notice.warn.small" : "p.hint", { text: n.text });
    })).concat(error ? [errorNotice("p.notice.error.small", error, "Setting up the Inventor add-in")] : []));
  }

  function apply(action) {
    var before = status;
    box.querySelectorAll("button").forEach(function (b) { b.disabled = true; });
    call("cad_addin_apply", { action: action }).then(function (after) {
      status = after;
      draw();
      toast(addinDone(action, before, after));
    }, function (err) {
      draw(errorText(err)); // Inventor is running, the policy, a file in use
    });
  }

  function act(action) {
    if (action !== "remove") return apply(action);
    confirmDialog("Remove the Inventor add-in", "Remove the TeamCraft add-in from " + status.folder +
      "? It is gone from every Inventor version of your Windows user.", "Remove", true)
      .then(function (yes) { if (yes) apply(action); });
  }

  box.replaceChildren(h("p.hint", { text: "Looking for CAD programs …" }));
  call("cad_addin_status").then(function (s) { status = s; draw(); }, function (err) {
    box.replaceChildren(errorNotice("p.hint", "Not available: " + errorText(err), "Looking for CAD programs"));
  });
}
