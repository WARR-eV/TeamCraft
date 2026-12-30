/* SPDX-License-Identifier: MPL-2.0 */
// Translated UI (#379): the message catalogs of shared/i18n/ for the desktop
// app (and any page of the web UI that renders in JavaScript). The server
// reads the same files (src/i18n.rs, the twin of this module); background in
// docs/src/research/translated-ui.md.
//
// A message is a sentence with named placeholders ({count}, {item}) or an
// object of CLDR plural categories chosen by `count`. A message missing in
// the language falls back to English, an unknown ID shows the ID. Values are
// inserted in one pass after the lookup – a value with "{x}" in it is never
// expanded – and callers put the result into the page as text.

export var LANGUAGES = ["en", "de"];

var catalogs = { en: {} };
var current = "en";

/** The shipped language for a tag (`de-AT` → `de`), or null. */
export function supported(tag) {
  tag = String(tag || "").trim().toLowerCase();
  var base = tag.split(/[-_]/)[0];
  if (LANGUAGES.indexOf(tag) !== -1) return tag;
  return LANGUAGES.indexOf(base) !== -1 ? base : null;
}

/** The language for preferred tags in order (navigator.languages): each
 *  exactly, then by its base language; English when none fits. */
export function negotiate(tags) {
  for (var i = 0; i < (tags || []).length; i++) {
    var found = supported(tags[i]);
    if (found) return found;
  }
  return "en";
}

/** Inserts `params` into `text` in one pass. */
export function fill(text, params) {
  params = params || {};
  return String(text).replace(/\{([A-Za-z0-9_]+)\}/g, function (all, name) {
    return Object.prototype.hasOwnProperty.call(params, name) ? String(params[name]) : all;
  });
}

function textOf(lang, id, count) {
  var message = (catalogs[lang] || {})[id];
  if (typeof message === "string") return message;
  if (message && typeof message === "object") {
    var category = new Intl.PluralRules(lang).select(typeof count === "number" ? count : 0);
    return message[category] || message.other || null;
  }
  return null;
}

/** Message `id` in the current language with `params` filled in. */
export function t(id, params) {
  var count = params && typeof params.count === "number" ? params.count : undefined;
  var text = textOf(current, id, count);
  if (text === null) text = textOf("en", id, count);
  return fill(text === null ? id : text, params);
}

/** The current language. */
export function currentLanguage() { return current; }

/** Loads English and `lang` from `base` (`/static/shared/i18n/`) and makes
 *  `lang` current; a catalog that cannot be loaded leaves English. */
export function loadLanguage(lang, base) {
  base = base || "/static/shared/i18n/";
  lang = supported(lang) || "en";
  function load(l) {
    if (catalogs[l] && Object.keys(catalogs[l]).length) return Promise.resolve();
    return fetch(base + l + ".json").then(function (r) { return r.ok ? r.json() : {}; })
      .then(function (c) { catalogs[l] = c || {}; }, function () { catalogs[l] = {}; });
  }
  return load("en").then(function () { return lang === "en" ? null : load(lang); }).then(function () {
    current = lang;
    if (typeof document !== "undefined") document.documentElement.setAttribute("lang", lang);
    return lang;
  });
}

/** Sets a catalog directly (tests). */
export function useCatalogs(map, lang) {
  catalogs = map;
  current = lang || "en";
}

// Error messages of the server (#476, #477), for the desktop app: it shows
// the English sentence of an API answer in the chosen language. The twin of
// i18n::error_message in src/i18n.rs: the sentence is matched against the
// English templates of the IDs `msg.*`, the most specific first, and its
// values go into the sentence of the language; `t_…` values are words of
// `term.*`, `r_…` values are messages of their own. A sentence no template
// knows stays as it is.

var patterns = null;
var patternsOf = null;

function errorPatterns() {
  var en = catalogs.en || {};
  if (patternsOf === en) return patterns;
  patternsOf = en;
  patterns = Object.keys(en).filter(function (id) {
    return id.indexOf("msg.") === 0 && typeof en[id] === "string";
  }).map(function (id) {
    var parts = en[id].split(/\{([A-Za-z0-9_]+)\}/);
    var slots = [];
    for (var i = 1; i < parts.length; i += 2) slots.push({ name: parts[i], after: parts[i + 1] });
    var literal = slots.reduce(function (n, s) { return n + s.after.length; }, parts[0].length);
    return { id: id, head: parts[0], slots: slots, literal: literal };
  }).sort(function (a, b) { return b.literal - a.literal || (a.id < b.id ? -1 : 1); });
  return patterns;
}

function capture(pattern, text) {
  if (text.indexOf(pattern.head) !== 0) return null;
  var rest = text.slice(pattern.head.length);
  var values = [];
  for (var i = 0; i < pattern.slots.length; i++) {
    var slot = pattern.slots[i];
    var at = i + 1 === pattern.slots.length
      ? (rest.endsWith(slot.after) ? rest.length - slot.after.length : -1)
      : rest.indexOf(slot.after);
    if (at <= 0) return null;
    values.push({ name: slot.name, value: rest.slice(0, at) });
    rest = rest.slice(at + slot.after.length);
  }
  return rest === "" ? values : null;
}

function term(value) {
  var en = catalogs.en || {};
  var id = Object.keys(en).find(function (k) { return k.indexOf("term.") === 0 && en[k] === value; });
  return id ? t(id) : value;
}

function translate(english, reasons) {
  var all = errorPatterns();
  for (var i = 0; i < all.length; i++) {
    var values = capture(all[i], english);
    if (!values) continue;
    var params = {};
    values.forEach(function (v) {
      if (v.name.indexOf("t_") === 0) params[v.name] = term(v.value);
      else if (v.name.indexOf("r_") === 0 && reasons) params[v.name] = translate(v.value, false);
      else params[v.name] = v.value;
    });
    return t(all[i].id, params);
  }
  return english;
}

/** An English error message of the server in the current language. */
export function errorMessage(english) {
  return current === "en" ? String(english) : translate(String(english), true);
}
