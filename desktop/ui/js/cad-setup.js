// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – the CAD setup of a project group, read-only (#422):
// for its managers and administrators, from the Projects page. What the
// group keeps (its default CAD program, its Inventor project files), what
// is missing or competes, and what each user sets once – the admin guide
// *Set up CAD programs for a project group* says how to change it; the app
// changes nothing here. Rules in cad-setup-rules.js.
// Part of the desktop UI (ES modules, no build step; js/main.js starts it).

import { api, call, dialog, enc, errorText, h, toast } from "./core.js";
import { cadFormats } from "./cad-open.js";
import { groupCadText } from "./onboarding-rules.js";
import { cadSetupView } from "./cad-setup-rules.js";

/** Opens the read-only CAD setup of the project group `p` (`{code}`). */
export function openCadSetup(p) {
  var body = h("div.stack.cad-setup", null, [h("p.loading", { text: "Reading the CAD setup of " + p.code })]);
  var handle = dialog("CAD setup of " + p.code, body, [
    { label: "Set up CAD programs", onClick: function () {
      call("open_guide", { page: "cad-setup" }).catch(function (e) { toast(errorText(e), "error"); });
    } },
    { label: "Close", primary: true, submit: true, onClick: function (d) { d.close(); } }
  ], { wide: true });
  Promise.all([
    api("GET", "/projects/" + enc(p.code) + "/cad-setup"),
    cadFormats().catch(function () { return { names: {} }; })
  ]).then(function (r) {
    var setup = r[0];
    var program = groupCadText({ cad: setup.default_cad, cadVersion: setup.default_cad_version }, r[1].names);
    var v = cadSetupView(setup, program);
    // replaceChildren writes a null argument as the text "null": left out
    body.replaceChildren.apply(body, [
      h("p.small.muted", { text: "What the group keeps for its CAD programs, read-only. The admin guide Set up CAD programs says how to change it." }),
      h("p", null, [h("strong", { text: "Default CAD program: " }), v.program || "none – Check out and open then picks the program by the file"]),
      h("div.stack", null, [
        h("strong", { text: "Inventor project files" }),
        v.files.length ? h("ul.small", null, v.files.map(function (f) {
          return h("li", null, [h("span.mono", { text: f.name }), " – " + f.where + " ", h("span.dim", { text: "(" + f.item + ")" })]);
        })) : null
      ]),
      h("div.stack.cad-setup-findings", null, v.findings.map(function (f) {
        return h(f.level === "warn" ? "p.notice.warn" : f.level === "ok" ? "p.notice.ok" : "p.small", { text: f.text });
      })),
      v.userStep ? h("p", null, [h("strong", { text: "What each user sets once: " }), v.userStep]) : null
    ].filter(Boolean));
  }, function (err) {
    body.replaceChildren();
    // a server older than this app has no such route
    handle.fail(err && err.status === 404 ? "This server is older than the desktop app and cannot list the CAD setup of a group." : err);
  });
}
