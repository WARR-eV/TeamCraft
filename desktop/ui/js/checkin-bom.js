// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – *Update the BOM from the CAD file* at check-in (#407):
// the pure part (no DOM, no server calls), so it can be checked on its own.
// workspace.js (the *Check in…* dialog) and shell.js (*Check in all*, *Check in
// selected*, check-in before signing out) use it.
//
// The server updates the BOM from the references of the checked-in version
// (new lines added, counted quantities corrected, nothing removed). The box
// is offered only for a revision with an assembly whose references are read:
// the server knows a structure file of it (`bom_structure` of file-status:
// an assembly, or an NX part, STEP file or SolidCraft design whose
// references carry instance counts), the item is an assembly, or a file is
// of an assembly format (Inventor, SOLIDWORKS, Creo, …) or a SolidCraft
// design (the desktop's own CAD program; a part or an assembly by content).
// NX `.prt` and STEP files are left to the server: every Creo part is a
// `.prt` too, and *Check in…* exports a STEP of every part.

/** Extensions whose files may be assemblies by content, whatever their kind
 *  (SolidCraft designs, both extensions of `solidcraft-design`). */
export var BOM_STRUCTURE_EXTENSIONS = ["sc", "solidcraft"];

/** Is *Update the BOM from the CAD file* offered? `status` is the answer of
 *  workspace_status (`bom_structure`, `files`), `rev` the revision (its
 *  `item_type`), `kinds` the extension → format kind map of GET /formats. */
export function offerBomUpdate(status, rev, kinds) {
  if (status && status.bom_structure) return true;
  if (rev && rev.item_type === "assembly") return true;
  var names = ((status && status.files) || []).map(function (f) { return f.name; });
  return bomStructureFile(names, kinds);
}

/** Does one of the file names lead to a BOM from the CAD file? `kinds` is
 *  the extension → format kind map of GET /formats. */
export function bomStructureFile(names, kinds) {
  return (names || []).some(function (name) {
    var dot = String(name || "").lastIndexOf(".");
    if (dot <= 0) return false;
    var ext = String(name).slice(dot + 1).toLowerCase();
    // Creo iterations: bracket.asm.7 → asm
    if (/^\d+$/.test(ext)) {
      var base = String(name).slice(0, dot);
      var inner = base.lastIndexOf(".");
      if (inner <= 0) return false;
      ext = base.slice(inner + 1).toLowerCase();
    }
    return (kinds && kinds[ext] === "assembly") || BOM_STRUCTURE_EXTENSIONS.indexOf(ext) >= 0;
  });
}

function plural(n, one, many) { return n + " " + (n === 1 ? one : many); }

/** The `bom` part of the check-in answer as one line: "BOM: 4 lines added,
 *  1 quantity changed · not in TeamCraft: Lager.ipt · no longer in the CAD
 *  file: PRT-000012 (kept)". Empty when no line was added, changed or
 *  refused (nothing changed: no line), and for no `bom` at all. */
export function checkinBomText(bom) {
  if (!bom) return "";
  var added = bom.added || [], updated = bom.updated || [], refused = bom.refused || [];
  var differs = bom.differs || [];
  if (!added.length && !updated.length && !refused.length && !differs.length && !bom.being_read) return "";
  var changes = [];
  if (added.length) changes.push(plural(added.length, "line", "lines") + " added");
  if (updated.length) changes.push(plural(updated.length, "quantity", "quantities") + " changed");
  var parts = [changes.length ? "BOM: " + changes.join(", ") : "BOM unchanged"];
  if (refused.length) parts.push("refused (circular): " + refused.map(function (r) { return r.child; }).join(", "));
  if (differs.length) parts.push("several lines differ from the CAD file: " + differs.join(", ") + " (left as they are)");
  if (bom.being_read) parts.push("quantities not compared: CAD files are still being read");
  if ((bom.not_in_teamcraft || []).length) parts.push("not in TeamCraft: " + bom.not_in_teamcraft.join(", "));
  if ((bom.kept_not_in_cad || []).length) parts.push("no longer in the CAD file: " + bom.kept_not_in_cad.join(", ") + " (kept)");
  return parts.join(" · ");
}

/** The check-ins of a *Check in all* / *Check in selected* report (`changed`:
 *  `{item, code, upload, conflicts}`) whose BOM can be updated from the CAD
 *  file: an uploaded file is a structure file (an assembly) and the revision
 *  has no conflict (it is not checked in at all then). `kinds` is the
 *  extension → format kind map of GET /formats. */
export function bomCheckins(changed, kinds) {
  return (changed || []).filter(function (c) {
    return !(c.conflicts || []).length && bomStructureFile(c.upload, kinds);
  });
}

/** The assembly files of the check-ins whose BOM the box updates, once each. */
function bomAssemblyNames(checkins, kinds) {
  var names = [];
  checkins.forEach(function (c) {
    c.upload.forEach(function (n) { if (bomStructureFile([n], kinds) && names.indexOf(n) < 0) names.push(n); });
  });
  return names;
}

function shownNames(names, max) {
  return names.slice(0, max).join(", ") + (names.length > max ? " and " + (names.length - max) + " more" : "");
}

/** The label of *Update the BOM from the CAD file* in *Check in all* and
 *  *Check in selected*: for one assembly it names the file, so the user sees
 *  which BOM changes; for several it is the short "BOM Update all" – the
 *  tooltip (bomBoxTitle) names them and explains it. */
export function bomBoxLabel(checkins, kinds) {
  var names = bomAssemblyNames(checkins, kinds);
  if (names.length > 1) return "BOM Update all";
  return "Update the BOM from the CAD file (" + shownNames(names, 1) + ") – adds the parts the assembly uses and corrects counted quantities, never removes a line";
}

/** The tooltip of the box: what it does, for which assembly files. */
export function bomBoxTitle(checkins, kinds) {
  var names = bomAssemblyNames(checkins, kinds);
  var which = names.length > 1 ? "each of the " + names.length + " assemblies you check in (" + shownNames(names, 10) + ")" : "the assembly you check in (" + shownNames(names, 1) + ")";
  return "Updates the BOM of " + which + " from its CAD file: adds the parts it uses and corrects counted quantities – " +
    "never removes a line. Untick it to keep the BOMs as they are.";
}
