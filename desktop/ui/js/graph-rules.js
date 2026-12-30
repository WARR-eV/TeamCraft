// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – pure rules of the Graph sub-tab (js/graph.js): which
// neighbours a revision's graph draws and the note when it has none.
// No imports and no DOM: scripts/desktop-graph-rules.test.mjs tests it with
// plain Node.js.

/** The name of Inventor's built-in model state and design view. */
var PRIMARY = "[Primary]";

/** The Inventor assemblies among the files of a revision: their model states
 *  and design views can be chosen. */
export function graphAssemblies(files) {
  return (files || []).filter(function (f) { return !!f.format_info && f.format_info.preview === "inventor-assembly"; });
}

/** The path of what assembly `fileId` places in a model state and a design
 *  view (null: as last saved). */
export function componentsPath(fileId, chosen) {
  var query = [["view", chosen.view], ["model_state", chosen.state]].filter(function (q) { return q[1]; })
    .map(function (q) { return q[0] + "=" + encodeURIComponent(q[1]); }).join("&");
  return "/files/" + encodeURIComponent(fileId) + "/components" + (query ? "?" + query : "");
}

/**
 * How a sub-assembly is shown when it is opened from the assembly above it:
 * in the model state and the design view that one places it in. `answer` is
 * `GET /files/{id}/design-views` of the sub-assembly. In `{state, view}`, null
 * stands for the one of the last save, as in the 3D viewer; `lost` lists the
 * names the file does not have (any more).
 */
export function placedChoice(answer, modelState, designView) {
  var lost = [];
  function pick(list, active, wanted) {
    var names = (Array.isArray(list) ? list : []).map(function (x) { return x.name; });
    if (!wanted) return null;
    // the primary one comes first, whatever the file calls it
    var name = names.indexOf(wanted) >= 0 ? wanted : wanted === PRIMARY ? names[0] || null : null;
    if (!name && wanted !== PRIMARY) lost.push(wanted);
    return name === active ? null : name;
  }
  var a = answer || {};
  return { state: pick(a.model_states, a.active_model_state, modelState),
    view: pick(a.views, a.active, designView), lost: lost };
}

/** The names above a card: a model state and a design view other than the
 *  primary one. */
export function nodeTags(n) {
  var tags = [];
  if (n.modelState && n.modelState !== PRIMARY) tags.push({ kind: "state", what: "Model state", name: n.modelState });
  if (n.designView && n.designView !== PRIMARY) tags.push({ kind: "view", what: "Design view", name: n.designView });
  return tags;
}

/** What the crossed-out eye of a card says; null when nothing is hidden.
 *  `short` stands next to the eye: how many, when only some are hidden. */
export function hiddenMark(n) {
  if (!n.hidden) return null;
  if (n.hidden >= (n.qty || 1)) return { short: "", text: "Hidden in this design view" };
  return { short: String(n.hidden), text: n.hidden + " of " + n.qty + " hidden in this design view" };
}

/** The components of `GET /files/{id}/components` as lines of a parts list: one
 *  per file and model state – the design view a component shows does not
 *  change what is in the assembly. */
export function stateLines(components) {
  var by = {}, out = [];
  (components || []).forEach(function (c) {
    var k = c.file_id + "\n" + (c.model_state || "");
    if (by[k]) { by[k].count += c.count; return; }
    by[k] = Object.assign({}, c);
    out.push(by[k]);
  });
  return out;
}

/** The note about placed components without an item to draw; null for none. */
export function graphMissingText(count) {
  if (!count) return null;
  return count + (count === 1 ? " component of this assembly is" : " components of this assembly are") +
    " not in TeamCraft, or you may not see " + (count === 1 ? "it." : "them.");
}

/**
 * The neighbour nodes of a centre, deduplicated by item number. "down" = BOM
 * children and references; "up" = the assemblies whose BOM uses this item
 * (`d.whereUsed`, the rows of `GET /items/{number}/where-used`, #518) and the
 * items that reference it or whose files reference it (`d.refs`).
 *
 * The where-used rows are those of every revision of a parent, newest first
 * (the server orders them so): the first row of a parent is the one drawn.
 * Rows the user may not read are not in the list (the server leaves them out).
 *
 * `placed` (`GET /files/{id}/components`): what an Inventor assembly places in
 * the model state and design view shown. Its components are the nodes then,
 * one for every model state and view a component is placed in, with the number
 * of instances; items of the file that this model state does not place are left
 * out. Lines and references the file does not know stay.
 */
export function neighbours(d, placed) {
  var by = {}, order = [], inFile = {}, left = {}, inBom = {};
  if (placed && placed.read) {
    (d.bom || []).forEach(function (b) { inBom[b.child_number] = true; });
    (placed.not_placed || []).forEach(function (number) { left[number] = true; });
    (placed.components || []).forEach(function (c) {
      if (d.rev && c.number === d.rev.item_number) return; // a file of the item itself
      var k = c.number + (inFile[c.number] ? "\n" + order.length : "");
      inFile[c.number] = true;
      by[k] = { number: c.number, code: c.code, state: c.state, type: c.item_type, name: c.name,
        dir: "down", rel: inBom[c.number] ? "bom" : "reference", qty: c.count, hidden: c.hidden,
        modelState: c.model_state, designView: c.design_view, fileId: c.file_id, placedFile: c.filename };
      order.push(k);
    });
  }
  function add(n) {
    if (!n.number || !n.code) return; // unresolved: nothing to open or draw
    if (n.dir === "down" && (inFile[n.number] || left[n.number])) return; // the file decides
    var k = n.number;
    var ex = by[k];
    if (!ex) { by[k] = n; order.push(k); return; }
    // the same item on several BOM lines: its instances add up
    if (ex.rel === "bom" && n.rel === "bom") { ex.qty = (ex.qty || 0) + (n.qty || 0); return; }
    // keep a "down" (structural) relation over an "up" one, and fill blanks
    if (ex.dir === "up" && n.dir === "down") { n.alsoUsedBy = true; by[k] = n; }
    else { ex.type = ex.type || n.type; ex.name = ex.name || n.name; }
  }
  var refs = d.refs || {};
  (d.bom || []).forEach(function (b) {
    add({ number: b.child_number, code: b.child_latest_code, state: b.child_latest_state,
      type: b.child_type, name: b.child_name, dir: "down", rel: "bom", qty: b.quantity });
  });
  (refs.outgoing || []).forEach(function (r) {
    add({ number: r.to_number, code: r.to_latest_code, state: r.to_latest_state,
      type: null, name: r.to_name, dir: "down", rel: "reference" });
  });
  (d.whereUsed || []).forEach(function (w) {
    add({ number: w.parent_number, code: w.parent_code, state: w.parent_state,
      type: null, name: w.parent_name, dir: "up", rel: "used-by", inBom: true });
  });
  (refs.incoming || []).forEach(function (r) {
    add({ number: r.from_number, code: r.from_code, state: r.from_state,
      type: null, name: r.from_name, dir: "up", rel: "used-by" });
  });
  (refs.file_referrers || []).forEach(function (f) {
    add({ number: f.item_number, code: f.revision_code, state: f.revision_state,
      type: null, name: f.item_name, dir: "up", rel: "used-by", via: f.filename });
  });
  return order.map(function (k) { return by[k]; });
}

/** The note of a graph with no neighbour: only the centre is drawn. */
export function graphAloneText(number) {
  return number + " has no BOM children, references or assemblies that use it.";
}

/** The note when `skipped` of `total` neighbours get no preview and
 *  complexity (above the enrichment cap). Null when none is skipped. */
export function graphSkippedText(skipped, total) {
  if (!skipped) return null;
  return skipped + " of " + total + " neighbours shown without preview and complexity – open one to see its details.";
}
