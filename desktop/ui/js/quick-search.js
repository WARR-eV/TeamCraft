// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – live suggestions under the search field of the title
// bar (#583): as the user types, the items whose number, name or file name
// match – with their picture –, people (#608) and items with a similar number
// or name open with a click or ↑/↓ and Enter. Enter without a chosen row, or
// the last row, runs the full search in the Search view as before. The rules
// (rows, keys, texts) are in js/quick-search-rules.js; js/shell.js starts it.
// Part of the desktop UI (ES modules, no build step; js/main.js starts it).

import { $, api, badge, enc, h } from "./core.js";
import { pickerThumb, suggestItems } from "./bom-lines.js";
import { openRevision } from "./revision.js";
import { openPerson } from "./person.js";
import { personInitials } from "./person-rules.js";
import { QUICK_DEBOUNCE_MS, quickEnter, quickHint, quickMove, quickQuery, quickRows, quickStatus } from "./quick-search-rules.js";

/** The items wait at most this long (ms) for the people of the same text. */
var PEOPLE_WAIT_MS = 1000;

/** The people of the text `q`. The items never wait in vain for them: an
 *  error, a slow answer – or a server from before #608 without the route –
 *  finds nobody. */
function suggestPeople(q) {
  var found = api("GET", "/users/suggest?q=" + enc(q)).then(function (r) { return (r && r.people) || []; }, function () { return []; });
  var late = new Promise(function (resolve) { setTimeout(function () { resolve([]); }, PEOPLE_WAIT_MS); });
  return Promise.race([found, late]);
}

export function initQuickSearch() {
  var input = $("search-input");
  var form = $("search-form");
  var list = $("search-suggestions");
  var status = $("search-status");
  if (!input || !form || !list) return;
  var rows = [], els = [], active = -1, timer = null, asked = "", seq = 0;

  function close() {
    clearTimeout(timer);
    seq++; // an answer still on its way is dropped
    list.replaceChildren();
    list.classList.add("hidden");
    input.setAttribute("aria-expanded", "false");
    input.removeAttribute("aria-activedescendant");
    rows = []; els = []; active = -1;
  }
  function highlight(i) {
    active = i;
    els.forEach(function (el, k) { if (el) el.setAttribute("aria-selected", k === i ? "true" : "false"); });
    if (i >= 0 && els[i]) {
      input.setAttribute("aria-activedescendant", els[i].id);
      els[i].scrollIntoView({ block: "nearest" });
    } else {
      input.removeAttribute("aria-activedescendant");
    }
  }
  function choose(i) {
    var action = quickEnter(rows, i);
    close();
    if (action.open) {
      openRevision(action.open.number, action.open.latest_code);
      input.blur();
    } else if (action.person) {
      openPerson(action.person.id, action.person.display_name);
      input.blur();
    } else {
      asked = ""; // the full search; typing again looks up again
      form.dispatchEvent(new Event("submit", { cancelable: true }));
    }
  }
  function itemRow(item, i) {
    var hint = quickHint(item);
    return h("li.picker-option" + (item.similar ? ".quick-similar" : ""), {
      id: "search-suggestion-" + i, role: "option", "aria-selected": "false",
      // mousedown, not click: the field must not lose focus (and close) first
      on: { mousedown: function (e) { e.preventDefault(); choose(i); } }
    }, [
      pickerThumb(item.thumbnail_file_id),
      h("span.picker-main", null, [
        h("span", null, [h("span.mono", { text: item.number + "/" + item.latest_code }), " ", badge(item.latest_state),
          item.project_code ? h("span.hint", { text: " " + item.project_code }) : null]),
        h("span.picker-name", { text: item.name }),
        hint ? h("span.hint", { text: hint }) : null
      ])
    ]);
  }
  function personRow(person, i) {
    return h("li.picker-option.quick-person", {
      id: "search-suggestion-" + i, role: "option", "aria-selected": "false",
      on: { mousedown: function (e) { e.preventDefault(); choose(i); } }
    }, [
      h("span.quick-avatar", { "aria-hidden": "true", text: personInitials(person) }),
      h("span.picker-main", null, [
        h("span", { text: person.display_name }),
        h("span.hint", { text: person.username })
      ])
    ]);
  }
  function render(items, q, people) {
    list.replaceChildren();
    rows = quickRows(items, q, people);
    els = [];
    active = -1;
    input.removeAttribute("aria-activedescendant");
    if (!items.length) list.appendChild(h("li.picker-empty", { role: "presentation", text: "No item matches yet." }));
    rows.forEach(function (row, i) {
      if (row.first_similar) list.appendChild(h("li.quick-heading", { role: "presentation", text: "Similar numbers or names" }));
      if (row.first_person) list.appendChild(h("li.quick-heading", { role: "presentation", text: "People" }));
      var el = row.kind === "item" ? itemRow(row.item, i) : row.kind === "person" ? personRow(row.person, i)
        : h("li.picker-option.quick-all", { id: "search-suggestion-" + i, role: "option", "aria-selected": "false",
          on: { mousedown: function (e) { e.preventDefault(); choose(i); } } },
        [h("span.quick-all-label", { text: "Search everything for “" + q + "”" }), h("kbd", { text: "Enter" })]);
      list.appendChild(el);
      els.push(el);
    });
    if (status) status.textContent = quickStatus(items, q, people);
    list.classList.remove("hidden");
    input.setAttribute("aria-expanded", "true");
  }
  function lookup() {
    var q = quickQuery(input.value);
    if (q === asked && !list.classList.contains("hidden")) return;
    asked = q;
    if (!q) { close(); return; }
    var mine = ++seq;
    Promise.all([suggestItems(q), suggestPeople(q)]).then(function (found) {
      if (mine !== seq || document.activeElement !== input || quickQuery(input.value) !== q) return;
      render(found[0], q, found[1]);
    }, function () {
      if (mine === seq) close(); // Enter still runs the full search
    });
  }

  input.setAttribute("role", "combobox");
  input.setAttribute("aria-autocomplete", "list");
  input.setAttribute("aria-expanded", "false");
  input.setAttribute("aria-controls", "search-suggestions");
  input.setAttribute("autocomplete", "off");
  input.addEventListener("input", function () {
    clearTimeout(timer);
    timer = setTimeout(lookup, QUICK_DEBOUNCE_MS);
  });
  input.addEventListener("keydown", function (e) {
    var open = !list.classList.contains("hidden") && rows.length > 0;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (!open) { asked = ""; lookup(); return; }
      highlight(quickMove(active, rows.length, e.key));
    } else if (e.key === "Enter" && open && active >= 0) {
      e.preventDefault(); // the chosen row, not the form
      choose(active);
    } else if (e.key === "Escape" && open) {
      e.preventDefault();
      e.stopPropagation();
      close();
    }
  });
  // Enter without a chosen row: the form's own submit (js/shell.js) searches
  form.addEventListener("submit", function () { close(); asked = ""; });
  input.addEventListener("blur", function () {
    // after a mousedown on a row has chosen it
    setTimeout(function () { if (document.activeElement !== input) { close(); asked = ""; } }, 100);
  });
  // Only a click into the field or typing (and ↑/↓) opens the list, never the
  // focus alone: coming back from another window gives the field the focus
  // again, and the list would lie over the toolbar and take the next click.
  input.addEventListener("click", lookup);
  // leaving the window closes it: the field keeps the focus, so no blur above
  window.addEventListener("blur", function () { close(); asked = ""; });
}
