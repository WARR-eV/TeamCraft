// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – Structure sub-tab: what an Inventor assembly places in
// each of its model states, as the server reads it from the CAD file (#654).
// Read-only and beside the stored BOM, which it never changes.
// Part of the desktop UI (ES modules, no build step; js/main.js starts it).

import { api, badge, enc, errorText, h, toast } from "./core.js";
import { componentsPath, graphAssemblies, graphMissingText, placedChoice, stateLines } from "./graph-rules.js";
import { typeIcon } from "./navigator.js";
import { openRevision } from "./revision.js";
import { table } from "./tabs.js";

/** Levels opened below each other at most. */
var MAX_LEVELS = 25;

/** The section; it stays hidden unless one of the revision's assemblies has
 *  two or more model states. What is chosen and opened is kept on the tab. */
export function stateBomSection(tab) {
  var d = tab.data;
  var body = h("div");
  var picks = h("div.row.graph-selects");
  var panel = h("section.panel", { hidden: true }, [
    h("div.panel-head", null, [h("h2", { text: "Components per model state" })]),
    h("p.hint", { text: "Read from the Inventor file: what it places in the chosen model state, suppressed components left out. The BOM above does not change." }),
    picks, body
  ]);
  var turn = 0; // the latest drawing; answers for an older one are dropped
  var answers = {}; // path → promise, for this drawing of the tab

  function ask(path) {
    if (!answers[path]) answers[path] = api("GET", path).then(null, function (err) {
      delete answers[path];
      throw err;
    });
    return answers[path];
  }
  function statesOf(fileId) { return ask("/files/" + enc(fileId) + "/design-views"); }

  // an older server or an unreadable file: that assembly offers nothing
  Promise.all(graphAssemblies(d.files).map(function (f) {
    return statesOf(f.id).then(function (answer) {
      return { file: f, answer: answer, names: (answer.model_states || []).map(function (s) { return s.name; }) };
    }, function () { return null; });
  })).then(function (found) {
    var offered = found.filter(function (a) { return !!a && a.names.length > 1; });
    if (!offered.length) return;
    panel.hidden = false;
    choose(offered);
  });

  function choose(offered) {
    var kept = tab.stateBom || {};
    var one = offered.filter(function (a) { return a.file.id === kept.fileId; })[0] || offered[0];
    var active = one.answer.active_model_state;
    var state = one.names.indexOf(kept.state) >= 0 ? kept.state : active || one.names[0];
    var same = kept.fileId === one.file.id && kept.state === state;
    tab.stateBom = { fileId: one.file.id, state: state, open: (same && kept.open) || {} };
    picks.textContent = "";
    function list(text, options, onChange) {
      var sel = h("select.small", { on: { change: function () { onChange(sel.value); } } },
        options.map(function (o) { return h("option", { value: o.value, selected: o.selected, text: o.text }); }));
      picks.appendChild(h("label.graph-choice", null, [text, sel]));
    }
    if (offered.length > 1) list("Assembly", offered.map(function (a) {
      return { value: a.file.id, selected: a === one, text: a.file.filename };
    }), function (id) { tab.stateBom = { fileId: id }; choose(offered); });
    list("Model state", one.names.map(function (n) {
      return { value: n, selected: n === state, text: n + (n === active ? " (saved as active)" : "") };
    }), function (n) { tab.stateBom = { fileId: one.file.id, state: n }; choose(offered); });
    draw(one, state);
  }

  function draw(one, state) {
    var mine = ++turn;
    var open = tab.stateBom.open;
    var path = componentsPath(one.file.id, { state: state === one.answer.active_model_state ? null : state, view: null });
    body.textContent = "";
    body.appendChild(h("p.loading", { text: "Loading components" }));
    ask(path).then(function (placed) {
      if (mine !== turn) return;
      render(one, state, placed, open);
    }, function (err) {
      if (mine !== turn) return;
      body.textContent = "";
      body.appendChild(h("p.empty", { text: "The components of this model state could not be loaded: " + errorText(err) }));
    });
  }

  function render(one, state, placed, open) {
    body.textContent = "";
    if (!placed.read) {
      body.appendChild(h("p.empty", { text: "The components of this file cannot be read." }));
      return;
    }
    var rows = [];
    var notes = [];
    if (!placed.exact) notes.push("The model states of this file cannot be read for certain: listed is what was saved last.");
    if (placed.missing) notes.push(graphMissingText(placed.missing));

    function walk(lines, depth, above) {
      lines.forEach(function (c) {
        if (c.number === d.rev.item_number) return; // a file of the item itself
        var key = above + "/" + c.file_id + "\n" + (c.model_state || "");
        var isAssembly = /\.iam$/i.test(c.filename) && depth < MAX_LEVELS;
        var below = open[key];
        var twisty = isAssembly ? h("button.twisty-btn", {
          type: "button", title: below ? "Collapse" : "Expand",
          on: { click: function (e) { e.stopPropagation(); toggle(one, state, placed, open, key, c); } }
        }, below ? "▾" : "▸") : h("span.twisty-btn", null, "");
        var indent = h("span.indent");
        indent.style.width = (depth * 1.2) + "rem";
        rows.push({
          cells: [
            h("span", null, [indent, twisty, h("span.ico", { text: typeIcon(c.item_type) + " " }), h("span.mono", { text: c.number + "/" + c.code })]),
            h("div.bom-text", { text: c.name }),
            badge(c.state),
            c.model_state || "",
            String(c.count)
          ],
          open: function () { openRevision(c.number, c.code); }
        });
        if (below && below.lines) {
          if (below.note) notes.push(c.number + "/" + c.code + ": " + below.note);
          walk(below.lines, depth + 1, key);
        }
      });
    }
    walk(stateLines(placed.components), 0, "");

    if (!rows.length) body.appendChild(h("p.empty", { text: "This model state places no component that is in TeamCraft." }));
    else body.appendChild(table(["Item", "Name", "State", "Model state of the component", "Qty"], rows,
      { numeric: [4], nowrap: [0, 2, 4] }));
    notes.forEach(function (text) { body.appendChild(h("p.graph-note", { text: text })); });
  }

  /** Opens a sub-assembly in the model state it is placed in, or closes it. */
  function toggle(one, state, placed, open, key, c) {
    var shownAt = turn;
    function redraw() { if (shownAt === turn) render(one, state, placed, open); }
    if (open[key] && open[key].lines) { delete open[key]; redraw(); return; }
    var entry = open[key] = {};
    statesOf(c.file_id).then(function (answer) {
      var chosen = placedChoice(answer, c.model_state, null);
      return ask(componentsPath(c.file_id, chosen)).then(function (inside) {
        if (open[key] !== entry) return; // closed meanwhile
        var said = [];
        if (chosen.lost.length) said.push("It has no model state “" + chosen.lost.join("”, “") + "” any more: shown as last saved.");
        if (!inside.read) said.push("Its components cannot be read.");
        else if (!inside.exact) said.push("Listed is what was saved last.");
        else if (inside.missing) said.push(graphMissingText(inside.missing));
        entry.lines = inside.read ? stateLines(inside.components) : [];
        entry.note = said.join(" ");
        redraw();
      });
    }).catch(function (err) {
      if (open[key] === entry) delete open[key];
      toast(errorText(err), "error");
      redraw();
    });
    redraw();
  }

  return panel;
}
