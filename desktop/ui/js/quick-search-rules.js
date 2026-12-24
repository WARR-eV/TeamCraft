// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – rules of the live suggestions under the search field of
// the title bar (#583): pure functions, no DOM, no server; tested by
// scripts/desktop-quick-search.test.mjs. js/quick-search.js draws them.
//
// As the user types, the items whose number, name or file name match are
// listed with their picture, best first (the server ranks them: the exact
// number, a number or a word of the name that starts with the text, …), then
// people by username or display name (#608), then items with a similar number
// or name (a typing error), then one row that runs the full search – as Enter
// without a chosen row does.

/** Shortest text that is looked up (the server answers nothing shorter). */
export var QUICK_MIN_CHARS = 2;

/** Pause after the last key before the text is looked up (ms). */
export var QUICK_DEBOUNCE_MS = 150;

/** The text to look up, or "" when it is too short. */
export function quickQuery(text) {
  var q = String(text == null ? "" : text).trim();
  return q.length >= QUICK_MIN_CHARS ? q : "";
}

/**
 * The rows of the list for the suggestions `items` and `people` of the text
 * `q`: the matching items, the people, the similar items (marked `similar` by
 * the server) – the latter two with a heading before the first – and last the
 * row *Search everything*. Each row: `{ kind: "item", item, first_similar }`,
 * `{ kind: "person", person, first_person }` or `{ kind: "all", query }`.
 */
export function quickRows(items, q, people) {
  var list = Array.isArray(items) ? items : [];
  var found = (Array.isArray(people) ? people : []).filter(function (p) { return p && p.id; });
  var matches = list.filter(function (it) { return it && !it.similar; });
  var similar = list.filter(function (it) { return it && it.similar; });
  function itemRow(it, i) { return { kind: "item", item: it, first_similar: !!it.similar && i === 0 }; }
  return matches.map(itemRow)
    .concat(found.map(function (p, i) { return { kind: "person", person: p, first_person: i === 0 }; }))
    .concat(similar.map(itemRow))
    .concat([{ kind: "all", query: q }]);
}

/** The highlighted row after ↑ or ↓ among `count` rows; -1 = none. Wraps around. */
export function quickMove(active, count, key) {
  if (count <= 0) return -1;
  if (key === "ArrowDown") return active < count - 1 ? active + 1 : 0;
  if (key === "ArrowUp") return active > 0 ? active - 1 : count - 1;
  return active;
}

/**
 * What Enter does: `{ open: item }` for a highlighted item, `{ person }` for a
 * highlighted person, otherwise `{ search: true }` – the full search of the
 * typed text, as before.
 */
export function quickEnter(rows, active) {
  var row = Array.isArray(rows) ? rows[active] : null;
  if (row && row.kind === "person") return { person: row.person };
  return row && row.kind === "item" ? { open: row.item } : { search: true };
}

/** The small line under the name: why the item is listed when not by number or name. */
export function quickHint(item) {
  if (!item) return "";
  if (item.similar) return "Similar number or name";
  if (item.matched_file) return "Found in " + item.matched_file;
  return "";
}

/** The status line for screen readers and under an empty list. */
export function quickStatus(items, q, people) {
  var list = Array.isArray(items) ? items : [];
  var persons = Array.isArray(people) ? people.length : 0;
  var matches = list.filter(function (it) { return it && !it.similar; }).length;
  var similar = list.length - matches;
  if (!list.length && !persons) return "No item matches “" + q + "” – Enter searches everything, also inside files.";
  var parts = [];
  if (matches) parts.push(matches + " match" + (matches === 1 ? "" : "es"));
  if (persons) parts.push(persons + (persons === 1 ? " person" : " people"));
  if (similar) parts.push(similar + " similar");
  return parts.join(", ") + " – ↑/↓ and Enter open one";
}

/** The line above the results of the full search; the server sends only the first ones of many. */
export function resultCount(total, shown, q) {
  var text = total + " result" + (total === 1 ? "" : "s") + " for “" + q + "”";
  return total > shown && shown > 0 ? text + " – the first " + shown + " are shown, add a word to find fewer" : text;
}
