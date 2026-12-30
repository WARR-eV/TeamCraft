// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – Report a problem (#381): one reviewed report for any
// failure, from Help → Report a Problem… or the *Report…* link of an error
// message. The text is built and redacted in Rust (src/report.rs); nothing
// leaves the app without a click on *Open issue form*, *Copy report* or
// *Save report…*.

import { call, dialog, errorText, field, h, reportHook, state, toast } from "./core.js";
import { affectedFileIndex, attachableFiles, reportInputs } from "./report-inputs.js";
import { fmtSize } from "/static/shared/js/format.js";

/** Opens the report dialog for `failure` = { action, error, inputs }. */
export function reportDialog(failure) {
  failure = failure || {};
  var recent = (state.recentErrors || []).slice(-50);
  var titleInput = h("input", { type: "text", maxlength: "200", spellcheck: "false" });
  var answer = h("textarea", { rows: "3", placeholder: "What were you trying to do? (optional – left out when empty)" });
  var withLog = h("input", { type: "checkbox", checked: recent.length > 0, disabled: recent.length === 0 });
  var preview = h("textarea.report-text", { rows: "12", spellcheck: "false", "aria-label": "The report as it will be sent" });
  // the affected file (#470): only one of my check-outs, off until ticked
  var files = [];
  var withFile = h("input", { type: "checkbox", disabled: true });
  var choice = h("select.hidden", { "aria-label": "The file to attach" });
  var holds = h("p.small.hidden");
  var warning = h("p.notice.warn.small.hidden", { role: "status", text: "Attached to an issue, this file leaves your organisation. Its content is sent as it is – nothing is removed from it. Make sure you may share it. It does not go with Open issue form or Copy report: Save report… puts a copy in a new folder beside the report, and you add it to the issue yourself." });
  var fileNote = h("p.small.muted", { text: "Looking for files of your check-outs …" });
  function picked() { return withFile.checked ? files[Number(choice.value)] || null : null; }
  function showFile() {
    var file = picked();
    [choice, holds, warning].forEach(function (el) { el.classList.toggle("hidden", !withFile.checked); });
    holds.textContent = file ? file.name + " – " + fmtSize(file.size) + " – " + file.item + "/" + file.revision + " – " + file.path : "";
  }
  var problem = {
    action: failure.action || "",
    error: failure.error || "",
    inputs: reportInputs(failure.inputs),
    server_version: state.serverVersion || null,
    server_build: state.serverBuild || null
  };
  // the server's version, asked once per app run (null when it does not answer)
  var versionAsked = state.serverVersion !== undefined ? Promise.resolve() : call("server_version").then(function (answer) {
    state.serverVersion = answer ? answer.version : null;
    state.serverBuild = answer ? answer.build : null;
    problem.server_version = state.serverVersion;
    problem.server_build = state.serverBuild;
  }, function () { state.serverVersion = null; });
  function rebuild() {
    problem.answer = answer.value;
    problem.log = withLog.checked ? recent : null;
    var file = picked();
    problem.attachment = file ? file.name + " (" + fmtSize(file.size) + ")" : null;
    return call("problem_report", { problem: problem }).then(function (r) {
      if (!titleInput.dataset.edited) titleInput.value = r.title;
      preview.value = r.body;
      delete preview.dataset.edited;
      return r;
    });
  }
  titleInput.addEventListener("input", function () { titleInput.dataset.edited = "1"; });
  answer.addEventListener("change", rebuild);
  withLog.addEventListener("change", rebuild);
  preview.addEventListener("input", function () { preview.dataset.edited = "1"; });
  function fileChanged() {
    showFile();
    rebuild().catch(function (e) { preview.value = errorText(e); });
  }
  withFile.addEventListener("change", fileChanged);
  choice.addEventListener("change", fileChanged);
  call("problem_report_files").then(function (list) {
    files = attachableFiles(list, state.worklist && state.worklist.checkouts);
    files.forEach(function (f, i) { choice.appendChild(h("option", { value: String(i), text: f.item + "/" + f.revision + " – " + f.name })); });
    var named = affectedFileIndex(files, problem.inputs);
    if (named >= 0) choice.value = String(named);
    withFile.disabled = !files.length;
    fileNote.textContent = files.length ? "" : "Only a file of your own check-outs can be attached – there is none in the working folder.";
  }, function (e) { fileNote.textContent = "The files of your check-outs could not be listed: " + errorText(e); });
  function text() { return titleInput.value + "\n\n" + preview.value; }
  var target = state.session && state.session.report_url ? state.session.report_url : "the TeamCraft issue form on GitHub";
  var body = h("div.stack", null, [
    h("p.hint", { text: "Review the report – nothing is sent until you open the form, copy or save it. Home folder, server addresses and tokens are removed." }),
    field("Title", titleInput),
    field("What were you trying to do?", answer),
    h("label.check", null, [withLog, "Attach the recent messages of this session (" + recent.length + ")"]),
    recent.length ? h("details", null, [h("summary", { text: "Show the recent messages" }), h("pre.report-log", { text: recent.join("\n") })]) : null,
    h("label.check", null, [withFile, "Attach the affected file (only from your check-outs)"]),
    choice, holds, warning, fileNote,
    field("Report", preview, "you can edit it"),
    h("p.small.muted", { text: "Open issue form: " + target + "." })
  ]);
  dialog("Report a problem", body, [
    { label: "Close", onClick: function (d) { d.close(); } },
    { label: "Save report…", onClick: function (d) {
      var file = picked();
      call("problem_report_save", { text: text(), file: file ? file.path : null }).then(function (saved) {
        if (saved) toast("Saved " + saved.path + (saved.file ? " – the file is copied to " + saved.file : ""));
      }, function (e) { d.fail(e); });
    } },
    { label: "Copy report", onClick: function (d) {
      navigator.clipboard.writeText(text()).then(function () { toast("Report copied"); }, function (e) { d.fail(e); });
    } },
    { label: "Open issue form", primary: true, onClick: function (d) {
      call("problem_report_open", { title: titleInput.value, body: preview.value }).then(function (cut) {
        if (!cut) return;
        return navigator.clipboard.writeText(text()).then(function () {
          toast("The report was too long for the link – the full text is on the clipboard, paste it into the form.", "info");
        });
      }).catch(function (e) { d.fail(e); });
    } }
  ], { wide: true });
  // at once, so Copy and Save need no answer of the server; again with its version
  rebuild().catch(function (e) { preview.value = errorText(e); });
  versionAsked.then(function () { if (!preview.dataset.edited) return rebuild(); })
    .catch(function (e) { preview.value = errorText(e); });
}

reportHook.open = reportDialog;
