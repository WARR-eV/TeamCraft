// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – the one dialog of *Check in all* (shell.js
// checkInAll): a text on top, then one line per check-out – its picture, its
// name (shortened) and a *Describe change* field with a grey suggestion for
// the ones with changed files, a note for the ones that stay checked out –
// and below them, smaller and lighter, the check-outs without changes. The
// list scrolls when it is longer than the window. While the user types, the
// dialog grows wider up to 16:9 of its height, then the field wraps into a
// second line. The rules are in checkin-all-rules.js.
// Part of the desktop UI (ES modules, no build step; js/main.js starts it).

import { call, dialog, h } from "./core.js";
import { thumbIco } from "./list-thumbs.js";
import { typeIcon } from "./navigator.js";
import { COMMENT_MAX, checkinAllIntro, checkinAllRows, commentFor, deletedNotice, dialogWidth, goneNotice } from "./checkin-all-rules.js";
import { possibleNewNames } from "./checkin-new-rules.js";

function icon(row) {
  return thumbIco(typeIcon((row.entry && row.entry.item_type) || "part"), row.entry);
}

/** The width of `text` in the font of `field` (a canvas, no layout). */
var measureCanvas = null;
function textWidth(field, text) {
  if (!measureCanvas) measureCanvas = document.createElement("canvas");
  var ctx = measureCanvas.getContext("2d");
  var cs = getComputedStyle(field);
  ctx.font = cs.font || (cs.fontSize + " " + cs.fontFamily);
  var pad = parseFloat(cs.paddingLeft) + parseFloat(cs.paddingRight) + parseFloat(cs.borderLeftWidth) + parseFloat(cs.borderRightWidth);
  // the text, or the grey suggestion while the field is empty
  return ctx.measureText(text).width + pad + 2;
}

/** A field as high as its text: one line, or more once it wraps. An empty
 *  field stays one line, its grey suggestion cut off with "…" (app.css). */
function fitHeight(field) {
  if (!field.value) { field.style.height = ""; return; }
  field.style.height = "auto";
  field.style.height = field.scrollHeight + "px";
}

/**
 * Opens the dialog. `checkouts` the worklist rows, `report` the comparison
 * with the working folder, `bom` the *Update the BOM from the CAD file* box
 * (checkin-bom.js, or null). Resolves with `{comments}` – the comment per
 * revision id of every check-out checked in with its files – on *Check In*,
 * or null when the user cancels.
 */
export function askCheckInAll(checkouts, report, bom, guard) {
  // #691: a file that is gone may have been renamed – name the new files
  if (!((report && report.gone) || []).length) return openCheckInAll(checkouts, report, bom, guard, []);
  return call("new_files_scan").then(function (scan) { return scan.files; }, function () { return []; })
    .then(function (loose) { return openCheckInAll(checkouts, report, bom, guard, loose); });
}

function openCheckInAll(checkouts, report, bom, guard, loose) {
  var rows = checkinAllRows(checkouts, report);
  var fields = [];
  var changedLines = rows.changed.map(function (row) {
    var field = h("textarea.ci-comment", {
      rows: "1", maxlength: String(COMMENT_MAX), placeholder: row.suggestion, spellcheck: "true",
      "aria-label": "Describe the change of " + row.title
    });
    fields.push({ row: row, field: field });
    return h("div.ci-row", { title: row.title }, [icon(row), h("span.ci-name", { text: row.name }), field]);
  });
  var keptLines = rows.kept.map(function (row) {
    return h("div.ci-row.ci-kept", { title: row.title }, [icon(row), h("span.ci-name", { text: row.name }),
      h("span.ci-note", { text: row.note, title: row.note })]);
  });
  var cleanLines = rows.clean.map(function (row) {
    return h("div.ci-row.ci-clean", { title: row.title + " – no changes" }, [icon(row), h("span.ci-name", { text: row.name })]);
  });
  var list = h("div.ci-list", null, [
    changedLines.length || keptLines.length ? h("div.ci-section", null, changedLines.concat(keptLines)) : null,
    cleanLines.length ? h("div.ci-section.ci-clean-section", null,
      [h("div.ci-clean-head", { text: "Checked out, no changes" })].concat(cleanLines)) : null
  ]);
  var gone = goneNotice(rows, function (path) { return possibleNewNames(path, loose); });
  var deleted = deletedNotice(rows);
  var body = h("div.stack.ci-body", null, [
    h("p.ci-intro", { text: checkinAllIntro(rows) }),
    gone ? h("p.notice.warn", { role: "status", text: gone }) : null,
    deleted ? h("p.notice.warn", { role: "status", text: deleted }) : null,
    list,
    bom ? bom.node : null
  ]);

  return new Promise(function (resolve) {
    var answered = false;
    function answer(v) { if (!answered) { answered = true; resolve(v); } }
    var d = dialog("Check in all", body, [
      { label: "Cancel", onClick: function (dd) { dd.close(); } },
      { label: "Check In", primary: true, submit: true, onClick: function (dd) {
        var comments = {};
        fields.forEach(function (f) { comments[f.row.id] = commentFor(f.field.value, f.row.suggestion); });
        answer({ comments: comments });
        dd.close();
      } }
    ], { wide: true, guardKeys: guard && guard.guardKeys, onClose: function () { answer(null); } });
    var form = d.form;
    form.classList.add("checkin-all");

    // the size the dialog opened with: it never gets narrower than this
    var base = form.getBoundingClientRect().width;
    var fieldBase = fields.length ? fields[0].field.getBoundingClientRect().width : 0;
    function relayout() {
      if (!fields.length) return;
      var needed = 0;
      fields.forEach(function (f) { needed = Math.max(needed, textWidth(f.field, f.field.value)); });
      function allowed() {
        return dialogWidth({
          base: base, field: fieldBase, needed: needed,
          height: form.getBoundingClientRect().height,
          viewport: window.innerWidth - 48 // the backdrop's padding
        });
      }
      function apply(w) {
        form.style.width = w + "px";
        form.style.maxWidth = "none";
        fields.forEach(function (f) { fitHeight(f.field); });
      }
      // a field that wraps makes the dialog higher (and the 16:9 limit
      // wider), one that unwraps lower: settle before the next paint, on the
      // narrower width when the two disagree – no jumping while typing
      var width = allowed();
      apply(width);
      for (var k = 0; k < 3; k++) {
        var again = allowed();
        if (again >= width) break;
        width = again;
        apply(width);
      }
    }
    fields.forEach(function (f, i) {
      f.field.addEventListener("input", function () {
        // one line of text: a pasted line break becomes a space
        if (/[\r\n]/.test(f.field.value)) f.field.value = f.field.value.replace(/\s*[\r\n]+\s*/g, " ");
        relayout();
      });
      f.field.addEventListener("keydown", function (e) {
        if (e.key !== "Enter") return;
        e.preventDefault();
        // Ctrl/Cmd+Enter: Check In; Enter: the next field
        if (e.ctrlKey || e.metaKey) { form.requestSubmit(); return; }
        var next = fields[i + 1];
        if (next) next.field.focus();
      });
      fitHeight(f.field);
    });
    window.addEventListener("resize", relayout);
    var stop = new MutationObserver(function () {
      if (!form.isConnected) { window.removeEventListener("resize", relayout); stop.disconnect(); }
    });
    stop.observe(document.getElementById("dialog-root"), { childList: true });
  });
}
