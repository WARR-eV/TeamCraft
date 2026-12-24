// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – new files in a check-in (#561): the step *Check in
// all*, *Check in selected* and *Check in…* show first when *New on this
// computer* has parts or assemblies, the items created for them, and the
// notice after a check-in whose BOM step did not find a new file.
// Part of the desktop UI (ES modules, no build step; js/main.js starts it);
// the rules are in checkin-new-rules.js.

import { api, call, dialog, enc, errorText, h, setStatus, toast } from "./core.js";
import { canEdit, refreshWorklistCount, rescanLocalChanges, rescanNewFiles, scanNewFiles } from "./shell.js";
import { checkNewItemFiles, createItemFromFiles, editableGroupOfFolder } from "./dialogs.js";
import { newItemFindings, newItemPlacement } from "./new-files.js";
import { formatKinds } from "./folder-import.js";
import { cadPlanSelected } from "./bom-import.js";
import { createdText, creationOrder, leftOutText, missingAfterCheckin, missingParents, missingText, newFilesOffer, offerRowText, offerTexts, usedByRequest, withUsedFiles } from "./checkin-new-rules.js";

/**
 * Where each suggestion of *New on this computer* (`list`) would become an
 * item, with the duplicate checks of *New* (#359): resolves with `{planned,
 * refused}` – `planned` the jobs `{s, places, placement, group}` in the order
 * of `list`, `refused` lines "Name: why". Nothing is created.
 */
export function planNewItems(list) {
  return Promise.all([formatKinds().catch(function () { return {}; }),
    Promise.all(list.map(function (s) { return call("new_item_places", { paths: s.files.map(function (f) { return f.path; }) }); }))
  ]).then(function (r) {
    var kinds = r[0];
    var jobs = list.map(function (s, i) {
      var places = r[1][i], placement = newItemPlacement(places, kinds);
      var group = editableGroupOfFolder(placement.project);
      return { s: s, places: places, placement: placement, group: group ? group.code : null };
    });
    return Promise.all(jobs.map(function (j) {
      if (!j.group || j.placement.problems.length || !j.placement.inside) return Promise.resolve(null);
      return checkNewItemFiles(j.group, j.places, j.placement.targets);
    })).then(function (checks) {
      var planned = [], refused = [];
      jobs.forEach(function (j, i) {
        var f = newItemFindings(j.places, j.placement.targets, checks[i]);
        var why = !j.group ? "no project group " + j.s.project + " you may create items in"
          : !j.placement.inside ? "not in the working folder any more"
          : j.placement.problems[0] || f.blocking[0] || f.sameName[0];
        if (why) refused.push(j.s.name + ": " + why); else planned.push(j);
      });
      return { planned: planned, refused: refused };
    });
  });
}

/**
 * Creates the planned items one after the other (each checked out to the
 * user, its files uploaded and tracked). Resolves with `{made: [{job, rev}],
 * failed: ["Name: why"], partly: ["ITEM/CODE"]}` – `partly` the items whose
 * files did not go up.
 */
export function createPlanned(planned) {
  var out = { made: [], failed: [], partly: [] };
  return planned.reduce(function (chain, j, i) {
    return chain.then(function () {
      setStatus("Creating item " + (i + 1) + " of " + planned.length + ": " + j.s.name + " …");
      return createItemFromFiles({
        body: { item_type: j.s.type, name: j.s.name }, project: j.group, folder: j.placement.folder,
        places: j.places, targets: j.placement.targets, main: j.placement.main, allowSameName: false
      }).then(function (rev) { out.made.push({ job: j, rev: rev }); }, function (err) {
        out.failed.push(j.s.name + ": " + errorText(err));
        if (err && err.createdRevision) out.partly.push(err.createdRevision.item_number + "/" + err.createdRevision.code);
      });
    });
  }, Promise.resolve()).then(function () { setStatus(""); return out; });
}

/** The revision path of the server API. */
function revPath(rev) { return "/items/" + enc(rev.item_number) + "/revisions/" + enc(rev.code); }

/** The BOM of a new assembly from its CAD file (`…/bom/from-references`):
 *  the new parts and sub-assemblies created before it are found by their
 *  file names. Resolves with the number of lines added. */
function bomFromCad(rev) {
  var base = revPath(rev) + "/bom/from-references";
  return api("GET", base).then(function (p) {
    var children = (p.children || []).filter(cadPlanSelected).map(function (c) { return c.item_number; });
    if (!children.length) return 0;
    return api("POST", base, { children: children, update_quantities: true }).then(function (r) { return (r.added || []).length; });
  });
}

/** Releases the check-out of a revision without new files, then its files
 *  are read-only in the working folder again. */
function checkInPlain(rev, project) {
  return api("POST", revPath(rev) + "/checkin").then(function () {
    return call("workspace_status", { project: project || rev.project_code, item: rev.item_number, code: rev.code }).catch(function () {});
  });
}

/**
 * Items for the new files of `list` (already in creationOrder): planned and
 * created as *Create items…* does, then the BOM of every new assembly from
 * its CAD file, then all of them checked in. Resolves with `{created:
 * ["ITEM/CODE"], text}` – `text` the line for the result.
 */
export function createForCheckin(list) {
  var bomNotes = [], problems = [];
  return planNewItems(list).then(function (plan) {
    return createPlanned(plan.planned).then(function (made) {
      // the assemblies after the parts they use (the order of `list`)
      return made.made.reduce(function (chain, m) {
        return chain.then(function () {
          if (m.job.s.type !== "assembly") return null;
          setStatus("Updating the BOM of " + m.rev.item_number + " from its CAD file …");
          return bomFromCad(m.rev).then(function (n) {
            if (n) bomNotes.push(m.rev.item_number + ": " + n + (n === 1 ? " BOM line" : " BOM lines"));
          }, function (err) { problems.push(m.rev.item_number + " BOM: " + errorText(err)); });
        });
      }, Promise.resolve()).then(function () {
        return made.made.reduce(function (chain, m) {
          return chain.then(function () {
            setStatus("Checking in " + m.rev.item_number + "/" + m.rev.code + " …");
            return checkInPlain(m.rev, m.job.group).then(null,
              function (err) { problems.push(m.rev.item_number + " check-in: " + errorText(err)); });
          });
        }, Promise.resolve());
      }).then(function () {
        setStatus("");
        var created = made.made.map(function (m) { return m.rev.item_number + "/" + m.rev.code; });
        var text = createdText(created, plan.refused, made.failed.concat(problems)) +
          (bomNotes.length ? " BOM from the CAD file: " + bomNotes.join(", ") + "." : "");
        return { created: created, text: text, failed: made.failed.length + plan.refused.length + problems.length };
      });
    });
  }).catch(function (err) {
    setStatus("");
    return { created: [], text: "No item created: " + errorText(err), failed: 1 };
  });
}

function emptyStep() { return { created: [], leftOut: 0, text: "" }; }

/**
 * The first step of a check-in when *New on this computer* has parts or
 * assemblies (#561). `checkins` are the files being checked in (`{rel,
 * name}`); `opts.then` "check in" (default) or "continue" (before the *Check
 * in…* dialog); `opts.usedOnly` offers only the new files a check-in uses.
 * Resolves with `{created, leftOut, text}` – `text` a line for the result
 * (created items, what is left on this computer) – or null when the user
 * cancelled. With nothing new it resolves at once, without a dialog.
 */
export function newFilesStep(checkins, opts) {
  opts = opts || {};
  if (!canEdit()) return Promise.resolve(emptyStep());
  return scanNewFiles(true).catch(function () { return null; }).then(function (nf) {
    var suggestions = (nf && nf.plan && nf.plan.suggestions) || [];
    if (!suggestions.length) return emptyStep();
    var request = usedByRequest(checkins, suggestions);
    var asked = request.sources.length && request.names.length
      ? call("new_files_used_by", { sources: request.sources, names: request.names }).catch(function () { return null; })
      : Promise.resolve(null);
    return asked.then(function (answer) {
      var offer = newFilesOffer(suggestions, request, answer);
      if (opts.usedOnly) offer.rows = offer.rows.filter(function (r) { return r.ticked; });
      if (!offer.rows.length) return emptyStep();
      return askNewFiles(offer, opts);
    });
  });
}

/** The dialog of the step. */
function askNewFiles(offer, opts) {
  var texts = offerTexts(offer, opts.then);
  return new Promise(function (resolve) {
    var answered = false;
    function answer(v) { if (!answered) { answered = true; resolve(v); } }
    var boxes = offer.rows.map(function (row) {
      var t = offerRowText(row);
      var input = h("input", { type: "checkbox", checked: row.ticked });
      return { row: row, input: input, node: h("label.check.new-file-offer", null, [input,
        h("span", null, [h("strong", { text: t.name }), h("span.muted", { text: " – " + t.detail })])]) };
    });
    dialog(texts.title, h("div.stack", null, [
      h("p", { text: texts.lead }),
      h("div.stack", null, boxes.map(function (b) { return b.node; })),
      h("p.small.muted", { text: texts.order })
    ]), [
      { label: "Cancel", onClick: function (d) { answer(null); d.close(); } },
      { label: texts.without, onClick: function (d) {
        answer({ created: [], leftOut: offer.rows.length, text: leftOutText(offer.rows.length) });
        d.close();
      } },
      { label: texts.go, primary: true, submit: true, onClick: function (d) {
        var chosen = boxes.filter(function (b) { return b.input.checked; }).map(function (b) { return b.row.s; });
        if (!chosen.length) { d.fail("Tick the new files to create items for – or choose “" + texts.without + "”."); return; }
        answered = true; // settled below, once the items are there
        d.close();
        createForCheckin(creationOrder(chosen, offer.uses)).then(function (r) {
          var left = offer.rows.length - chosen.length;
          rescanNewFiles();
          refreshWorklistCount();
          resolve({ created: r.created, leftOut: left, text: [r.text, leftOutText(left)].filter(Boolean).join(" ") });
        });
      } }
    ], { wide: true, guardKeys: opts.guardKeys, onClose: function () { answer(null); } });
  });
}

/**
 * After a check-in: the new files a checked-in assembly uses that the BOM
 * step did not find (`sent`: `[{ref, bom, rev}]`, `rev` = {project_code,
 * item_number, code}). Shows a notice with *Create items and update the BOM*:
 * the items are created (parts first), each parent is checked out, its BOM
 * updated from the CAD file and checked in again.
 */
export function noticeMissingNewFiles(sent) {
  if (!canEdit() || !(sent || []).some(function (c) { return c.bom && (c.bom.not_in_teamcraft || []).length; })) return;
  var suggestions = [], missing = [];
  scanNewFiles(true).then(function (nf) {
    suggestions = (nf && nf.plan && nf.plan.suggestions) || [];
    missing = missingAfterCheckin(sent, suggestions);
    if (!missing.length) return null;
    // what a missing new sub-assembly uses (its new parts) goes along
    var request = usedByRequest([], suggestions);
    return request.sources.length
      ? call("new_files_used_by", { sources: request.sources, names: request.names }).then(function (answer) {
        return newFilesOffer(suggestions, request, answer).uses;
      }, function () { return {}; })
      : {};
  }).then(function (uses) {
    if (!uses || !missing.length) return;
    var byKey = {};
    suggestions.forEach(function (s) { byKey[s.key] = s; });
    var keys = withUsedFiles(missing.map(function (m) { return m.s.key; }), uses);
    var list = creationOrder(keys.map(function (k) { return byKey[k]; }).filter(Boolean), uses);
    var parents = missingParents(missing);
    var along = list.filter(function (s) { return !missing.some(function (m) { return m.s.key === s.key; }); });
    dialog("New files are missing from the BOM", h("div.stack", null, [
      h("p", { text: missingText(missing) }),
      h("ul.small", null, missing.map(function (m) { return h("li", { text: m.s.files[0].name + " – used by " + m.parent }); })
        .concat(along.map(function (s) { return h("li.dim", { text: s.files[0].name + " – a new file it uses, created too" }); }))),
      h("p.small.muted", { text: "Create items for them now: each one gets its model file, then " + parents.join(", ") +
        (parents.length === 1 ? " is" : " are") + " checked out, " + (parents.length === 1 ? "its BOM is" : "their BOMs are") +
        " updated from the CAD file and checked in again." })
    ]), [
      { label: "Later", onClick: function (d) { d.close(); } },
      { label: "Create items and update the BOM", primary: true, submit: true, onClick: function (d) {
        d.close();
        createForCheckin(list).then(function (r) {
          return parents.reduce(function (chain, ref) {
            var c = sent.filter(function (x) { return x.ref === ref; })[0];
            return chain.then(function () { return c && c.rev ? updateParentBom(c.rev) : null; });
          }, Promise.resolve([])).then(function () { return r; });
        }).then(function (r) {
          toast(r.text, r.failed ? "error" : null);
          rescanNewFiles();
          rescanLocalChanges();
          refreshWorklistCount();
        });
      } }
    ], { wide: true });
  }, function () {});
}

/** Check out `rev`, its BOM from the CAD file, check it in again – the lock
 *  is taken only for this, the files do not change. */
function updateParentBom(rev) {
  var ref = rev.item_number + "/" + rev.code;
  setStatus("Updating the BOM of " + ref + " …");
  return api("POST", revPath(rev) + "/checkout").then(function () {
    return bomFromCad(rev).then(function (n) {
      return checkInPlain(rev).then(function () {
        setStatus("");
        toast("BOM of " + ref + ": " + (n ? n + (n === 1 ? " line added" : " lines added") : "nothing to add"));
      });
    }, function (err) {
      return checkInPlain(rev).catch(function () {}).then(function () { throw err; });
    });
  }).catch(function (err) {
    setStatus("");
    toast("Could not update the BOM of " + ref + ": " + errorText(err), "error", "Updating the BOM of " + ref);
  });
}
