/* SPDX-License-Identifier: MPL-2.0 */
// Numbers and dates in the chosen language (#477): the language is the one of
// the page (<html lang>, set by the server and by the desktop's loadLanguage).
// The server's twin is in src/i18n.rs. For what is shown only – never for
// form fields, request bodies or anything that is read back.
//
// Valid as a classic script (the web UI's app.js and the viewer) and as a
// module (format.js imports it); it sets globalThis.TeamCraftLocale.
(function (root) {
  "use strict";

  /** The language of the page: `en` without one. */
  function language() {
    var el = typeof document !== "undefined" && document.documentElement;
    var lang = el && el.getAttribute && el.getAttribute("lang");
    return lang || "en";
  }

  /** The locale of dates: the browser's own tag of the page's language
   *  (`de-AT`, `en-US`), else `en-GB` for English, else the language. */
  function locale() {
    var lang = language();
    var nav = typeof navigator !== "undefined" ? navigator : {};
    var tags = nav.languages || [nav.language];
    for (var i = 0; i < tags.length; i++) {
      var tag = String(tags[i] || "");
      if (tag.split("-")[0].toLowerCase() !== lang) continue;
      try {
        if (Intl.DateTimeFormat.supportedLocalesOf([tag]).length) return tag;
      } catch (e) { /* not a language tag: the next one */ }
    }
    // a bare `en` would write the month first
    return lang === "en" ? "en-GB" : lang;
  }

  /** A number, or a size with its unit, written with a point → with the
   *  decimal separator of the language. */
  function decimal(text) {
    return language() === "de" ? String(text).replace(/\./g, ",") : String(text);
  }

  /** Between the numbers of a list: ", " would read as a decimal comma. */
  function listSeparator() {
    return language() === "de" ? "; " : ", ";
  }

  root.TeamCraftLocale = { language: language, locale: locale, decimal: decimal, listSeparator: listSeparator };
})(globalThis);
