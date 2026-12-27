// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – the components behind the 3D viewer's note "may be
// shown in another model state": the pure part (no DOM, no server calls), so
// it can be checked on its own. js/workspace.js draws the list.

/** The route that names them, for the preview shown: a version or the current
 *  file, in the design view and model state chosen (empty: the active one). */
export function otherStatePath(versionId, fileId, view, modelState) {
  var base = versionId ? "/file-versions/" + encodeURIComponent(versionId) : "/files/" + encodeURIComponent(fileId);
  var query = [["view", view], ["model_state", modelState]]
    .filter(function (p) { return p[1]; })
    .map(function (p) { return p[0] + "=" + encodeURIComponent(p[1]); });
  return base + "/other-state" + (query.length ? "?" + query.join("&") : "");
}

/** One line of the list: how often, the revision to open and what it is. */
export function otherStateLine(part) {
  return {
    times: part.count > 1 ? part.count + " × " : "",
    link: part.number + "/" + part.code,
    text: " " + part.name + (part.component && part.component !== part.name ? " (" + part.component + ")" : "")
  };
}

/** What the list does not name (cut at the server's limit), or "". */
export function otherStateRest(answer) {
  var named = ((answer && answer.parts) || []).reduce(function (sum, p) { return sum + p.count; }, 0);
  var rest = ((answer && answer.total) || 0) - named;
  return rest > 0 ? "and " + rest + " more" : "";
}
