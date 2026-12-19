// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – *Move to…*: moves files of a project group to another
// folder of it (POST /files/move). Nothing moves by accident: the dialog
// shows the preview of exactly the folder typed (what moves, what stays and
// why, which assemblies use a file), the button names how many files move
// and works only for that preview, and the toast afterwards has *Undo*. The
// copies on this computer follow (workspace_follow_moves). The rules are in
// move-rules.js.
// Part of the desktop UI (ES modules, no build step; js/main.js starts it).

import { actionToast, api, call, clear, dialog, enc, errorText, h, toast } from "./core.js";
import { queueTask } from "./tasks.js";
import { ALL_SCOPE, isAbort, taskKey } from "./task-rules.js";
import { moveButton, moveCount, moveDoneText, moveErrorText, moveFolderClean, moveFolderKnown, moveFolderMatches, moveFollowList, moveFollowText, moveLineText, moveMovable, moveRequest, moveUndo } from "./move-rules.js";

var moveListSeq = 0;

/**
 * Opens *Move to…* for `files` (`[{file_id, filename, folder}]`) of the
 * project group `code`. `opts.folder` fills the target in (default: the
 * folder the files share); `opts.done()` runs after the move and after its
 * Undo (to draw the list again).
 */
export function openMoveDialog(code, files, opts) {
  opts = opts || {};
  var listId = "move-folders-" + (++moveListSeq);
  var shared = files.every(function (f) { return f.folder === files[0].folder; }) ? files[0].folder : "";
  var input = h("input.mono", {
    type: "text", list: listId, autocomplete: "off", spellcheck: "false", maxlength: "400",
    placeholder: "(top of the group)", value: opts.folder !== undefined ? opts.folder : shared
  });
  var options = h("datalist", { id: listId });
  var newNote = h("p.hint.hidden");
  var preview = h("div.move-preview", { "aria-live": "polite" });
  var note = h("p.hint");
  var known = [];
  var plan = null, previewedFor = null, seq = 0, timer = null, busy = false;

  function suggest() {
    clear(options);
    moveFolderMatches(known, input.value, 50).forEach(function (f) { options.appendChild(h("option", { value: f })); });
    var to = moveFolderClean(input.value);
    newNote.textContent = to && known.length && !moveFolderKnown(known, to)
      ? "New folder " + code + "/" + to + " – it appears with the move." : "";
    newNote.classList.toggle("hidden", !newNote.textContent);
  }
  function refresh() {
    var b = moveButton(plan, input.value, previewedFor);
    btn.disabled = busy || !b.enabled;
    btn.textContent = b.label;
    note.textContent = b.note;
  }
  function drawPreview() {
    clear(preview);
    preview.appendChild(h("ul.move-lines", null, plan.lines.map(function (l) {
      var t = moveLineText(l);
      return h("li.move-line." + t.kind, null, [
        h("span", { text: t.text }),
        t.reason ? h("span.small.move-reason", { text: t.reason }) : null,
        t.usedBy ? h("span.small.dim", { text: t.usedBy }) : null
      ]);
    })));
  }
  function runPreview() {
    var to = moveFolderClean(input.value);
    var mine = ++seq;
    plan = null;
    previewedFor = null;
    refresh();
    clear(preview);
    preview.appendChild(h("p.dim", { text: "Checking …" }));
    api("POST", "/files/move", moveRequest(files, to, true)).then(function (p) {
      if (mine !== seq) return;
      plan = p;
      previewedFor = to;
      drawPreview();
      refresh();
    }, function (err) {
      if (mine !== seq) return;
      clear(preview);
      preview.appendChild(h("p.error-text", { text: moveErrorText(err) }));
    });
  }
  // every change of the folder: the button goes off at once, the preview
  // of the new folder follows a moment later
  input.addEventListener("input", function () {
    suggest();
    clearTimeout(timer);
    seq++;
    plan = null;
    previewedFor = null;
    refresh();
    timer = setTimeout(runPreview, 300);
  });

  var body = h("div", null, [
    h("p", { text: (files.length === 1 ? files[0].filename : moveCount(files.length)) + " of " + code +
      ": only the place in the working folder changes – for everybody in the group, the content stays the same." }),
    h("label", null, ["Move to folder", h("span.hint", { text: " inside " + code + " – empty = the top of the group" }), input]),
    options, newNote, preview, note
  ]);
  var d = dialog("Move to…", body, [
    { label: "Cancel", onClick: function (dd) { dd.close(); } },
    { label: "Move", primary: true, submit: true, onClick: function (dd) {
      // Enter before the preview of this folder arrived: nothing happens
      if (busy || !moveButton(plan, input.value, previewedFor).enabled) return;
      busy = true;
      refresh();
      dd.clear();
      api("POST", "/files/move", moveMovable(plan)).then(function (done) {
        dd.close();
        moveFinish(done, opts, false);
      }, function (err) {
        busy = false;
        dd.fail(err);
        runPreview();
      });
    } }
  ], { wide: true, inputs: [["group", code], ["files", String(files.length)]] });
  var btn = d.form.querySelector("button.primary");
  refresh();
  input.select();
  api("GET", "/projects/" + enc(code) + "/folders").then(function (r) {
    known = (r && r.folders) || [];
    suggest();
  }, function () { /* no suggestions; typing still works */ });
  runPreview();
}

/** After a move (or its Undo) on the server: the list is drawn again and a
 *  toast says so at once – with *Undo* after a move –, and the local copies
 *  follow as a task of the list (tasks.js: after the Gets and discards
 *  before it, which may write the same files; its line says how it went, a
 *  copy left at its old place also a message). */
function moveFinish(done, opts, undoing) {
  if (opts.done) opts.done();
  if (undoing) toast("Moved back.");
  else {
    actionToast(moveDoneText(done), "Undo", function () {
      api("POST", "/files/move", moveUndo(done)).then(function (back) {
        moveFinish(back, opts, true);
      }, function (err) { toast(moveErrorText(err), "error", "Undo the move"); });
    });
  }
  var moved = moveFollowList(done);
  if (!moved.length) return;
  queueTask({
    title: (undoing ? "Move back " : "Move ") + (moved.length === 1 ? moved[0].filename : moved.length + " files") + " on this computer",
    key: taskKey.apply(null, ["follow-moves"].concat(moved.map(function (m) { return m.file_id + ">" + m.to; }))),
    lane: "free", scope: ALL_SCOPE, detail: "Moving the copies in the working folder …",
    describe: function (outcomes) { return moveFollowText(outcomes) || "No copy on this computer"; },
    run: function () { return call("workspace_follow_moves", { moved: moved }); }
  }).then(function (outcomes) {
    if ((outcomes || []).some(function (o) { return o.result !== "moved" && o.result !== "not_here"; })) toast(moveFollowText(outcomes), "info");
    if (opts.done) opts.done();
  }, function (err) {
    if (!isAbort(err)) toast("Your copies on this computer did not follow: " + errorText(err), "error", "Moving the local copies");
  });
}
