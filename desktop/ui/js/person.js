// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – the page of a person (#608): the revisions they checked
// files into most recently and the check-outs they hold now, as far as the
// signed-in user may see them. Opened from the search field of the title bar
// (js/quick-search.js); *Export STL…* is in js/stl-export.js, the rules in
// js/person-rules.js.
// Part of the desktop UI (ES modules, no build step; js/main.js starts it).

import { api, append, badge, enc, h, tool, toolGroup } from "./core.js";
import { fmtAge, fmtDate } from "/static/shared/js/format.js";
import { openTab, panelTitle, recordLink, reloadActive, table } from "./tabs.js";
import { openRevision } from "./revision.js";
import { checkinFilesText, stlFiles } from "./person-rules.js";
import { stlExportDialog } from "./stl-export.js";

export function openPerson(id, name) {
  openTab({ key: "person:" + id, kind: "person", person: id, title: name });
}

/** The overview of a tab. Like the check-outs of a group it is loaded again
 *  each time the tab comes to the front (tabs.js activate drops `tab.data`). */
export function loadPerson(tab) {
  if (tab.data) return Promise.resolve(tab.data);
  return api("GET", "/users/" + enc(tab.person) + "/overview").then(function (o) {
    tab.data = o;
    return o;
  });
}

function personRow(r, cells) {
  function open() { openRevision(r.item_number, r.code); }
  return { open: open, cells: [recordLink(r.item_number + "/" + r.code, open), r.name, badge(r.state), r.project_code || ""].concat(cells) };
}

export function renderPerson(tab, body, toolbar) {
  var o = tab.data, files = stlFiles(o.checkins);
  append(toolbar, [
    toolGroup("View", [tool("Refresh", "refresh", function () { reloadActive(); })]),
    toolGroup("Export", [
      tool("Export STL…", "download", function () { stlExportDialog(o.person, files); }, {
        disabled: !files.length,
        title: files.length ? "The latest checked-in parts as STL files, for example for a 3D printer"
          : "None of these files can be exported as STL"
      })
    ])
  ]);
  body.appendChild(h("div.page-head", null, [
    h("h1", { text: o.person.display_name }),
    h("p.muted", { text: o.person.username + " – what they checked in last and hold now, as far as you may see it." })
  ]));
  body.appendChild(h("section.panel", null, [
    panelTitle("Checked out now", o.checkouts.length),
    o.checkouts.length ? table(["Revision", "Name", "State", "Group", "Since"], o.checkouts.map(function (c) {
      return personRow(c, [fmtDate(c.checked_out_at) + " (" + fmtAge(Math.max(0, (Date.now() - Date.parse(c.checked_out_at)) / 1000)) + ")"]);
    })) : h("p.empty", { text: "Nothing is checked out." })
  ]));
  body.appendChild(h("section.panel", null, [
    panelTitle("Latest check-ins", o.checkins.length),
    o.checkins.length ? table(["Revision", "Name", "State", "Group", "Files", "Checked in"], o.checkins.map(function (c) {
      return personRow(c, [checkinFilesText(c), fmtDate(c.checked_in_at)]);
    })) : h("p.empty", { text: "No check-ins." })
  ]));
}
