// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – the two actions on a file deleted on the server (#716),
// shared by the Workspace tab (workspace.js) and *Local changes*
// (navigator.js): *Delete locally* (desktop/src/deleted.rs: an unchanged copy
// is deleted, a changed one moves to .teamcraft/recovered) and *Add again* (a
// park of just that file – only ever on this click or a tick in *Check in…*).
// The texts are in local-changes.js.
// Part of the desktop UI (ES modules, no build step; js/main.js starts it).

import { call, confirmDialog, errorText, toast } from "./core.js";
import { queueTask } from "./tasks.js";
import { isAbort, revScope, taskKey } from "./task-rules.js";
import { deleteDeletedPrompt } from "./local-changes.js";

/** *Delete locally* of the file at `path` of the revision `ref`
 *  (`{project, item, code}`), after a question. Resolves when it is done or
 *  was not wanted. */
export function deleteDeletedLocally(ref, name, path) {
  var p = deleteDeletedPrompt(name);
  return confirmDialog(p.title, p.text, p.button, true).then(function (ok) {
    if (!ok) return null;
    return queueTask({
      title: "Delete " + name + " locally", key: taskKey("delete-deleted", ref.item, ref.code, path),
      lane: "free", scope: revScope(ref.item, ref.code), detail: "Deleting the local copy …",
      describe: function (r) { return r.summary; },
      run: function () {
        return call("deleted_local_delete", { project: ref.project, item: ref.item, code: ref.code, paths: [path] });
      }
    }).then(function (r) {
      if (r.kept.length) toast(r.kept.map(function (k) { return k.path.split("/").pop() + ": " + k.reason; }).join("; "), "error");
    }, function (e) {
      if (!isAbort(e)) toast(errorText(e), "error", "Deleting " + name + " locally");
    });
  });
}

/** *Add again*: the file goes back to the revision as a new file; the
 *  check-out stays. */
export function addDeletedAgain(ref, name) {
  return queueTask({
    title: "Add " + name + " to " + ref.item + "/" + ref.code + " again",
    key: taskKey("add-again", ref.item, ref.code, name), lane: "upload", scope: revScope(ref.item, ref.code),
    detail: "Uploading …",
    describe: function () { return "Added again – the check-out stays"; },
    run: function () {
      return call("workspace_park", { project: ref.project, item: ref.item, code: ref.code, files: [name], comment: "Added again: " + name });
    }
  }).then(null, function (e) {
    if (!isAbort(e)) toast(errorText(e), "error", "Adding " + name + " again");
  });
}
