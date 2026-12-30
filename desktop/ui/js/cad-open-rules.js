// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – the model state and design view an Inventor assembly
// opens in (#656): pure rules, no imports, no DOM, no server; tested by
// scripts/desktop-cad-open-rules.test.mjs. cad-open.js asks the server what
// a file has, keeps the picks on this computer and opens the file.

/** Picks kept per server: the items opened with a choice lately. */
export var PICKS_MAX = 200;

/** The model state and the design view every assembly has – and what
 *  Inventor opens when nobody names another. */
var PRIMARY = "[Primary]";

/** The names in `list`, each once, in its order; anything else is left out. */
function namesIn(list) {
  return (Array.isArray(list) ? list : []).filter(function (n, i, all) {
    return typeof n === "string" && n !== "" && all.indexOf(n) === i;
  });
}

/** The names of the model states in an answer: `[{name}]`, or plain names. */
export function stateNames(list) {
  return namesIn((Array.isArray(list) ? list : []).map(function (s) {
    return s && typeof s === "object" ? s.name : s;
  }));
}

/** `name` when it is one of `names`, else null. */
function oneOf(names, name) {
  return names.indexOf(name) >= 0 ? name : null;
}

/** Whether a file of a revision can have the choice: only an Inventor assembly. */
export function hasOpenChoice(file) {
  return !!file && !!file.format_info && file.format_info.preview === "inventor-assembly";
}

/**
 * What a file offers, from the answer of `GET /files/{id}/design-views`:
 * `states` and `views` (names in the file's order), `state` and `view` (the
 * ones it was saved with, null when not known). An older server names no
 * model states, a file with only one has none.
 */
export function openOptions(answer) {
  var a = answer || {};
  var states = stateNames(a.model_states);
  var views = namesIn((Array.isArray(a.views) ? a.views : []).map(function (v) { return v && v.name; }));
  return { states: states, state: oneOf(states, a.active_model_state), views: views, view: oneOf(views, a.active) };
}

/** Whether there is something to choose: more than one model state or design view. */
export function canChoose(options) {
  return !!options && (options.states.length > 1 || options.views.length > 1);
}

/**
 * What a file opens in without a question: `pick` – what the user picked last
 * for the item, `{model_state, design_view}` –, each name only while the file
 * still has it; else what the file was saved with. null: nothing to pass on,
 * Inventor decides. `picked`: a name of the user's own pick is in it – then
 * they are told when it cannot be used. `options` null (the server did not
 * tell): the pick as it is – the add-in says when the file does not have it.
 */
export function openChoice(options, pick) {
  var p = pick || {};
  if (!options) {
    if (!p.model_state && !p.design_view) return null;
    return { model_state: p.model_state || null, design_view: p.design_view || null, picked: true };
  }
  if (!canChoose(options)) return null;
  var state = oneOf(options.states, p.model_state), view = oneOf(options.views, p.design_view);
  var picked = state !== null || view !== null;
  state = state || options.state;
  view = view || options.view;
  // what Inventor opens by itself, and nobody asked for: no need to pass it on
  if (!picked && (state || PRIMARY) === PRIMARY && (view || PRIMARY) === PRIMARY) return null;
  return { model_state: state, design_view: view, picked: picked };
}

/** A choice in a few characters: "Lightweight · Front"; "" for none. A long
 *  name is cut: the text goes into a menu. */
export function choiceText(choice) {
  if (!choice) return "";
  return [choice.model_state, choice.design_view].filter(Boolean).map(function (n) {
    return n.length > 40 ? n.slice(0, 39) + "…" : n;
  }).join(" · ");
}

/**
 * The options of one list of *Open in…*, `[{value, text, selected}]`: first
 * what the file itself says (value ""), then every name.
 */
export function choiceRows(names, active, picked) {
  var chosen = oneOf(names, picked) || "";
  var rows = [{ value: "", text: active ? "As saved in the file (" + active + ")" : "As Inventor opens it" }]
    .concat(names.map(function (n) { return { value: n, text: n }; }));
  rows.forEach(function (row) { row.selected = row.value === chosen; });
  return rows;
}

/** A stored pick is used only when it has the fields it should have. */
function validPick(e) {
  var name = function (n) { return n === null || (typeof n === "string" && n !== ""); };
  return !!e && typeof e === "object" && typeof e.item === "string" && name(e.model_state) && name(e.design_view);
}

/** The pick of `item` in the stored list, null without one. */
export function pickOf(list, item) {
  return (Array.isArray(list) ? list : []).filter(function (e) { return validPick(e) && e.item === item; })[0] || null;
}

/**
 * The stored list after the user picked `{model_state, design_view}` for
 * `item`: newest first, at most `max` items. Nothing picked – both as saved in
 * the file – forgets the item. Returns a new array.
 */
export function rememberPick(list, item, pick, max) {
  var rest = (Array.isArray(list) ? list : []).filter(function (e) { return validPick(e) && e.item !== item; });
  if (pick && (pick.model_state || pick.design_view)) {
    rest.unshift({ item: item, model_state: pick.model_state || null, design_view: pick.design_view || null });
  }
  return rest.slice(0, max || PICKS_MAX);
}
