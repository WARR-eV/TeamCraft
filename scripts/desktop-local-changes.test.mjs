// SPDX-License-Identifier: MPL-2.0
// Unit tests of desktop/ui/js/local-changes.js (*Local changes*, #416: the
// files of the whole working folder grouped by item, the actions per row
// and per selection). Plain Node.js, no packages; run by the CI job `ui`:
//
//   node scripts/desktop-local-changes.test.mjs
//
// The module sits in a folder without package.json, so it is imported as a
// data: URL module instead of by path.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const source = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../desktop/ui/js/local-changes.js");
const {
  LOCAL_PICKS, LOCAL_STATES, applyPick, outdatedButtonText, outdatedCount, outdatedGets, outdatedOutcome, outdatedRows, outdatedToastText, checkedInRows, discardPrompt, discardedRows, filterLocalPlan, getsAtStart, groupTickState, liveDrops, localAsOfText, localComparedText, localCoverageText, localMatches, localUnsure, pickCounts, pickKeys, shownLocalPlan, toggleGroup, withoutRows, localRevKey, localRowActions, localRowButtons, localRowKey, localStateMark, localSummaryText, localVersionText, planLocalChanges, revisionCheckin, selectionActions
} = await import("data:text/javascript;base64," + fs.readFileSync(source).toString("base64"));

let passed = 0;
function test(name, fn) {
  fn();
  passed++;
  console.log("ok - " + name);
}

const file = (o) => Object.assign({ name: "bracket.prt", path: "ROVER/PRT-1/bracket.prt", state: "modified",
  server_version: null, base_version: 2, writable: true, without_checkout: false }, o);
const rev = (o) => Object.assign({ project: "ROVER", item: "PRT-1", code: "A", checked_out: false, compared: true,
  inaccessible: false, error: null, dir: "/ws/ROVER/PRT-1", files: [] }, o);

test("a file modified without a check-out offers Check out (keep my file)", () => {
  const plan = planLocalChanges({ revisions: [rev({ files: [file({ without_checkout: true })] })], truncated: false, compared: 1, tracked: 1 });
  assert.equal(plan.count, 1);
  assert.equal(plan.withoutCheckout, 1);
  const row = plan.items[0].revisions[0].rows[0];
  assert.deepEqual(row.actions, ["checkout", "discard", "folder"]);
  assert.match(localSummaryText(plan), /1 modified/);
  assert.match(localSummaryText(plan), /1 changed without a check-out/);
});

test("a conflict is merged in the Workspace tab, never checked in", () => {
  const r = rev({ checked_out: true, files: [
    file({ name: "a.prt", path: "ROVER/PRT-1/a.prt", state: "conflict", server_version: 4 }),
    file({ name: "b.prt", path: "ROVER/PRT-1/b.prt", state: "modified" })
  ] });
  const plan = planLocalChanges({ revisions: [r] });
  const rows = plan.items[0].revisions[0].rows;
  assert.deepEqual(rows.map((x) => x.state), ["conflict", "modified"], "conflicts first");
  assert.deepEqual(rows[0].actions, ["merge", "folder"]);
  assert.deepEqual(rows[1].actions, ["checkin", "discard", "folder"]);
  assert.equal(localVersionText(rows[0]), "v4 on the server, yours v2");
  // ticking both: only the modified file is checked in, the conflict keeps the revision checked out
  const ticked = {};
  rows.forEach((x) => { ticked[x.key] = true; });
  const sel = selectionActions(plan, ticked);
  assert.equal(sel.checkin.changed.length, 1);
  assert.deepEqual(sel.checkin.changed[0].upload, ["b.prt"]);
  assert.deepEqual(sel.checkin.changed[0].added, []);
  assert.deepEqual(sel.checkin.changed[0].conflicts, ["a.prt"]);
  assert.deepEqual(sel.checkin.unreadable, []);
  assert.equal(sel.rows, 2);
});

test("outdated and missing files offer Get latest", () => {
  const r = rev({ files: [
    file({ name: "o.prt", path: "ROVER/PRT-1/o.prt", state: "outdated", server_version: 3 }),
    file({ name: "m.prt", path: "ROVER/PRT-1/m.prt", state: "missing", writable: false })
  ] });
  const plan = planLocalChanges({ revisions: [r] });
  const rows = plan.items[0].revisions[0].rows;
  assert.deepEqual(rows.map((x) => x.state), ["outdated", "missing"]);
  rows.forEach((x) => assert.deepEqual(x.actions, ["get", "folder"]));
  const ticked = {};
  ticked[rows[0].key] = true;
  ticked[rows[1].key] = true;
  const sel = selectionActions(plan, ticked);
  assert.deepEqual(sel.get, [{ project: "ROVER", item: "PRT-1", code: "A" }], "one Get per revision");
  assert.deepEqual(sel.checkout, []);
  assert.equal(plan.counts.outdated, 1);
  assert.equal(plan.counts.missing, 1);
});

test("own check-outs: modified and new files are checked in", () => {
  const r = rev({ checked_out: true, files: [file({}), file({ name: "bracket.step", path: "ROVER/PRT-1/bracket.step", state: "new" })] });
  const plan = planLocalChanges({ revisions: [r] });
  const rows = plan.items[0].revisions[0].rows;
  assert.deepEqual(rows.map((x) => x.state), ["modified", "new"]);
  assert.deepEqual(rows[0].actions, ["checkin", "discard", "folder"], "a modified file can be discarded");
  assert.deepEqual(rows[1].actions, ["checkin", "folder"], "a new file has no server version to go back to");
  const ticked = {};
  ticked[rows[0].key] = true;
  ticked[rows[1].key] = true;
  const sel = selectionActions(plan, ticked);
  assert.deepEqual(sel.checkin.changed, [{ project: "ROVER", item: "PRT-1", code: "A", upload: ["bracket.prt", "bracket.step"], added: [], conflicts: [],
    paths: ["ROVER/PRT-1/bracket.prt", "ROVER/PRT-1/bracket.step"] }]);
  assert.deepEqual(selectionActions(plan, {}).checkin.changed, [], "nothing ticked, nothing to do");
});

test("a partial selection checks in every changed file of the revision and names the unticked ones", () => {
  const r = rev({ checked_out: true, files: [file({}), file({ name: "bracket.step", path: "ROVER/PRT-1/bracket.step", state: "new" }),
    file({ name: "old.prt", path: "ROVER/PRT-1/old.prt", state: "outdated", server_version: 3 })] });
  const plan = planLocalChanges({ revisions: [r] });
  const rows = plan.items[0].revisions[0].rows;
  const step = rows.find((x) => x.name === "bracket.step");
  const ticked = {};
  ticked[step.key] = true;
  const sel = selectionActions(plan, ticked);
  assert.equal(sel.checkin.changed.length, 1);
  assert.deepEqual(sel.checkin.changed[0].upload, ["bracket.prt", "bracket.step"], "the check-in releases the check-out: nothing changed stays behind");
  assert.deepEqual(sel.checkin.changed[0].added, ["bracket.prt"]);
  // the row action does the same
  const one = revisionCheckin(plan.items[0].revisions[0], [step]);
  assert.deepEqual(one.upload, ["bracket.prt", "bracket.step"]);
  assert.deepEqual(one.added, ["bracket.prt"]);
  // an outdated file alone has nothing to check in
  assert.equal(revisionCheckin(plan.items[0].revisions[0], rows.filter((x) => x.state === "outdated")), null);
});

test("grouping by item, sorted; empty revisions and other states are left out", () => {
  const plan = planLocalChanges({
    revisions: [
      rev({ item: "PRT-9", files: [file({ path: "ROVER/PRT-9/x.prt" })] }),
      rev({ item: "PRT-1", code: "A", files: [file({})] }),
      rev({ item: "PRT-1", code: "B", files: [file({ path: "ROVER/PRT-1/B/bracket.prt" })] }),
      rev({ item: "PRT-5", files: [file({ state: "up_to_date" })] }),
      rev({ item: "PRT-7", files: [], error: "server unreachable" })
    ],
    truncated: true, compared: 3, tracked: 9
  });
  assert.deepEqual(plan.items.map((i) => i.item), ["PRT-1", "PRT-9"]);
  assert.deepEqual(plan.items[0].revisions.map((r) => r.code), ["A", "B"]);
  assert.equal(plan.count, 3);
  assert.deepEqual(plan.errors, ["PRT-7/A: server unreachable"]);
  assert.equal(plan.truncated, true);
  assert.equal(plan.compared, 3);
  assert.equal(plan.tracked, 9);
  assert.notEqual(plan.items[0].revisions[0].rows[0].key, plan.items[0].revisions[1].rows[0].key);
});

test("a file changed without a check-out: a stronger ↶ and a quiet Check out", () => {
  const loose = file({ state: "modified", without_checkout: true });
  const shown = localRowButtons(loose, localRowActions(rev({ checked_out: false }), loose), true);
  assert.deepEqual(shown.buttons, ["checkout", "folder"], "Discard stays the ↶, not a text button");
  assert.deepEqual(shown.quiet, ["checkout"], "Check out is only a link");
  assert.equal(shown.undoIcon, true);
  assert.equal(shown.undoStrong, true);
  // a viewer cannot check out: only the ↶ and the folder
  const viewer = localRowButtons(loose, localRowActions(rev({ checked_out: false }), loose), false);
  assert.deepEqual(viewer.buttons, ["folder"]);
  assert.equal(viewer.undoStrong, true);
});

test("an own check-out keeps the plain ↶ and a full Check in button", () => {
  const mine = file({ state: "modified", without_checkout: false });
  const shown = localRowButtons(mine, localRowActions(rev({ checked_out: true }), mine), true);
  assert.deepEqual(shown.buttons, ["checkin", "folder"]);
  assert.deepEqual(shown.quiet, []);
  assert.equal(shown.undoIcon, true);
  assert.equal(shown.undoStrong, false);
  const outdated = file({ state: "outdated", without_checkout: false });
  assert.equal(localRowButtons(outdated, localRowActions(rev({}), outdated), true).undoIcon, false, "nothing to discard");
});

test("a file deleted on the server: never a check-in of its own; a file in use only opens its folder", () => {
  const deleted = file({ state: "deleted", without_checkout: false });
  assert.deepEqual(localRowActions(rev({ checked_out: true }), deleted), ["addagain", "delete", "folder"]);
  assert.deepEqual(localRowActions(rev({ checked_out: false }), deleted), ["checkout", "delete", "folder"]);
  assert.deepEqual(localRowButtons(deleted, ["addagain", "delete", "folder"], false).buttons, ["delete", "folder"]);
  assert.equal(revisionCheckin(rev({ checked_out: true, rows: [] }), [Object.assign({ actions: localRowActions(rev({ checked_out: true }), deleted) }, deleted)]), null);
  assert.deepEqual(localRowActions(rev({ checked_out: true }), file({ state: "in_use", without_checkout: false })), ["folder"]);
  assert.match(localStateMark(deleted).title, /add it again/);
});

test("an inaccessible revision only opens its folder", () => {
  assert.deepEqual(localRowActions(rev({ inaccessible: true }), file({ without_checkout: false })), ["folder"]);
});

test("keys ignore case and an empty scan plans nothing", () => {
  assert.equal(localRowKey(rev({ project: "Rover" }), file({})), localRowKey(rev({ project: "ROVER" }), file({ path: "rover/prt-1/BRACKET.prt" })));
  assert.equal(localRevKey(rev({ item: "prt-1" })), localRevKey(rev({ item: "PRT-1" })));
  const plan = planLocalChanges(null);
  assert.equal(plan.count, 0);
  assert.deepEqual(plan.items, []);
  assert.equal(localSummaryText(plan), "");
  assert.deepEqual(LOCAL_STATES, ["conflict", "in_use", "modified", "new", "moved_locally", "outdated", "moved", "deleted", "missing"]);
});

test("a modified file shows a wrench; without a check-out a warning triangle explains it", () => {
  const mine = localStateMark(file({ without_checkout: false }));
  assert.equal(mine.kind, "wrench");
  assert.equal(mine.label, "Modified");
  assert.equal(mine.notCheckedOut, false);
  assert.match(mine.title, /check it in/);
  const loose = localStateMark(file({ name: "Synchrone Riemenscheibe12 Planetengetriebe.ipt", without_checkout: true }));
  assert.equal(loose.kind, "wrench");
  assert.equal(loose.notCheckedOut, true);
  assert.match(loose.warning, /not checked it out/);
  assert.match(loose.warning, /Check out keeps your file/);
  assert.equal(mine.warning, null);
});

test("the other states keep their badge and label", () => {
  for (const state of ["conflict", "new", "outdated", "missing"]) {
    const m = localStateMark(file({ state }));
    assert.equal(m.kind, "badge", state);
    assert.equal(m.notCheckedOut, false, state);
  }
  assert.equal(localStateMark(file({ state: "missing" })).label, "Not in working folder");
  const unknown = localStateMark(file({ state: "renamed" }));
  assert.equal(unknown.kind, "badge");
  assert.equal(unknown.label, "renamed");
  assert.match(localStateMark(file({ state: "new", without_checkout: true })).warning, /not checked it out/);
  assert.equal(localStateMark(file({ state: "outdated" })).warning, null);
});

test("Discard my changes: ticked modified rows, with a prompt for someone who never saw it", () => {
  const r = rev({ files: [
    file({ name: "Bolzen.ipt", path: "ROVER/PRT-1/Bolzen.ipt", without_checkout: true }),
    file({ name: "a.step", path: "ROVER/PRT-1/a.step", state: "new" }),
    file({ name: "b.prt", path: "ROVER/PRT-1/b.prt", state: "outdated", server_version: 4 })
  ] });
  const plan = planLocalChanges({ revisions: [r] });
  const rows = plan.items[0].revisions[0].rows;
  const ticked = {};
  rows.forEach((x) => { ticked[x.key] = true; });
  const sel = selectionActions(plan, ticked);
  assert.deepEqual(sel.discard.map((x) => x.path), ["ROVER/PRT-1/Bolzen.ipt"], "only modified files");
  const one = discardPrompt(sel.discard);
  assert.equal(one.title, "Discard your changes?");
  assert.equal(one.button, "Discard changes");
  assert.deepEqual(one.names, ["Bolzen.ipt"]);
  assert.match(one.lines.join(" "), /version from the server/);
  assert.match(one.lines.join(" "), /saved although you had not checked it out/);
  assert.match(one.lines.join(" "), /Save All/);
  assert.match(one.lines.join(" "), /\.teamcraft\/recovered/);
  assert.match(one.lines.join(" "), /Close the file in your CAD program first/);
});

test("Discard prompt for many files: counts, at most 8 names, the without-check-out line only when it applies", () => {
  const many = Array.from({ length: 31 }, (_, i) => ({ name: "p" + i + ".ipt", without_checkout: i < 29 }));
  const p = discardPrompt(many);
  assert.equal(p.title, "Discard your changes to 31 files?");
  assert.equal(p.button, "Discard changes to 31 files");
  assert.equal(p.names.length, 8);
  assert.equal(p.more, 23);
  assert.match(p.lines.join(" "), /29 of them were saved although you had not checked them out/);
  const mine = discardPrompt([{ name: "a.ipt", without_checkout: false }, { name: "b.ipt", without_checkout: false }]);
  assert.ok(!/had not checked/.test(mine.lines.join(" ")), "own check-outs: no Save All line");
  assert.match(mine.lines.join(" "), /your current copies move/);
});

// #578 / #576: finding, ticking by group or by kind, the list right after a check-in
const mixed = () => planLocalChanges({ revisions: [
  rev({ item: "PRT-1", files: [file({ name: "Bolzen.ipt", path: "ROVER/Design/Bolzen.ipt", without_checkout: true }),
    file({ name: "Lager.ipt", path: "ROVER/Design/Lager.ipt", state: "outdated", server_version: 3, base_version: 2 })] }),
  rev({ item: "ASM-2", checked_out: true, files: [file({ name: "Box.iam", path: "ROVER/Elektronik/Box.iam" }),
    file({ name: "Box.stp", path: "ROVER/Elektronik/Box.stp", state: "new" })] }),
  rev({ item: "PRT-3", files: [file({ name: "Deckel.ipt", path: "ROVER/Elektronik/Deckel.ipt", state: "conflict" }),
    file({ name: "Platte.ipt", path: "ROVER/Elektronik/Platte.ipt", without_checkout: true })] })
], truncated: false, compared: 3, tracked: 3 });
const names = (items, keys) => {
  const by = {};
  items.forEach((it) => it.revisions.forEach((r) => r.rows.forEach((x) => { by[x.key] = x.name; })));
  return keys.map((k) => by[k]).sort();
};

test("search: every word must match name, path, item or state", () => {
  const plan = mixed();
  const r0 = plan.items.find((i) => i.item === "PRT-1").revisions[0];
  assert.equal(localMatches(r0, r0.rows[0], ""), true);
  assert.equal(localMatches(r0, r0.rows[0], "bolzen"), true);
  assert.equal(localMatches(r0, r0.rows[0], "PRT-1 design"), true);
  assert.equal(localMatches(r0, r0.rows[0], "bolzen elektronik"), false);
  assert.equal(localMatches(r0, r0.rows[0], "without check-out"), true);
  const v = filterLocalPlan(plan, "elektronik");
  assert.equal(v.shown, 4);
  assert.deepEqual(v.items.map((i) => i.item).sort(), ["ASM-2", "PRT-3"]);
  const outdated = filterLocalPlan(plan, "outdated");
  assert.equal(outdated.shown, 1);
  assert.equal(filterLocalPlan(plan, "nothing-like-this").items.length, 0);
  assert.equal(filterLocalPlan(plan, "").shown, plan.count, "no query: everything");
});

test("quick selections: changed without a check-out (#576), ready to check in, outdated, conflicts, all, none", () => {
  const plan = mixed();
  assert.deepEqual(LOCAL_PICKS.map((p) => p.id), ["loose", "checkin", "get", "conflict", "all", "none"]);
  assert.deepEqual(names(plan.items, pickKeys(plan.items, "loose")), ["Bolzen.ipt", "Platte.ipt"]);
  assert.deepEqual(names(plan.items, pickKeys(plan.items, "checkin")), ["Box.iam", "Box.stp"]);
  assert.deepEqual(names(plan.items, pickKeys(plan.items, "get")), ["Lager.ipt"]);
  assert.deepEqual(names(plan.items, pickKeys(plan.items, "conflict")), ["Deckel.ipt"]);
  assert.equal(pickKeys(plan.items, "all").length, 6);
  assert.deepEqual(pickKeys(plan.items, "none"), []);
  assert.deepEqual(pickCounts(plan.items), { loose: 2, checkin: 2, get: 1, conflict: 1, all: 6, none: 0 });
  // the pick replaces the ticks; Discard then takes exactly the loose files
  const ticked = applyPick(plan.items, "loose");
  assert.deepEqual(selectionActions(plan, ticked).discard.map((r) => r.name).sort(), ["Bolzen.ipt", "Platte.ipt"]);
  assert.deepEqual(applyPick(plan.items, "none"), {});
  // a pick within the search only ticks what is shown
  const shown = filterLocalPlan(plan, "elektronik").items;
  assert.deepEqual(names(plan.items, pickKeys(shown, "loose")), ["Platte.ipt"]);
});

test("ticking an item or revision line ticks all its rows, again unticks them", () => {
  const plan = mixed();
  const rows = plan.items.find((i) => i.item === "PRT-3").revisions[0].rows;
  const ticked = {};
  assert.equal(groupTickState(rows, ticked), "none");
  ticked[rows[0].key] = true;
  assert.equal(groupTickState(rows, ticked), "some");
  toggleGroup(rows, ticked);
  assert.equal(groupTickState(rows, ticked), "all");
  toggleGroup(rows, ticked);
  assert.equal(groupTickState(rows, ticked), "none");
  assert.deepEqual(ticked, {});
});

test("right after a check-in the checked-in files leave the list, counted again (#578)", () => {
  const plan = mixed();
  const after = withoutRows(plan, checkedInRows([{ project: "rover", item: "asm-2", code: "a" }]));
  assert.equal(after.count, 4);
  assert.equal(after.counts.new, 0);
  assert.equal(after.counts.modified, 2);
  assert.equal(after.withoutCheckout, 2);
  assert.deepEqual(after.items.map((i) => i.item).sort(), ["PRT-1", "PRT-3"], "the revision without rows is gone");
  assert.equal(plan.count, 6, "the plan itself is not changed");
  // a check-in of another revision never drops rows that are not its own
  assert.equal(withoutRows(plan, checkedInRows([{ project: "ROVER", item: "PRT-1", code: "A" }])).count, 6, "PRT-1 has nothing to check in");
  assert.equal(withoutRows(plan, checkedInRows(null)).count, 6);
});

test("right after Discard changes the files put back leave the list", () => {
  const plan = mixed();
  const after = withoutRows(plan, discardedRows(["ROVER\\Design\\Bolzen.ipt", "rover/elektronik/platte.ipt"]));
  assert.equal(after.count, 4);
  assert.equal(after.withoutCheckout, 0);
  assert.equal(withoutRows(plan, discardedRows([])).count, 6);
});

test("Discard changes of ticked rows names their revisions (the task's scope)", () => {
  const plan = mixed();
  const sel = selectionActions(plan, applyPick(plan.items, "loose"));
  assert.deepEqual(sel.discardRevs.map((r) => r.item).sort(), ["PRT-1", "PRT-3"]);
  assert.deepEqual(selectionActions(plan, {}).discardRevs, []);
  // a revision whose ticked rows cannot be discarded is not named
  const outdatedOnly = {};
  plan.items[0].revisions[0].rows.filter((r) => r.state === "outdated").forEach((r) => { outdatedOnly[r.key] = true; });
  assert.deepEqual(selectionActions(plan, outdatedOnly).discardRevs, []);
});

test("a row discarded by a click leaves at once – also from scans on their way – until it is settled or released", () => {
  const base = mixed();
  const bolzen = discardedRows(["ROVER/Design/Bolzen.ipt"]);
  // the click: pending – hidden from every scan, however old or new
  const pending = { drop: bolzen, pending: true, at: 0 };
  assert.equal(shownLocalPlan(base, [pending], 5).count, 5);
  assert.equal(shownLocalPlan(base, [pending], 999).count, 5, "a scan that began after the click still saw the file");
  assert.deepEqual(liveDrops([pending], 999), [pending], "kept until it settled");
  // settled at 7: scans begun before still need it, scans begun after do not
  const settled = { drop: bolzen, pending: false, at: 7 };
  assert.equal(shownLocalPlan(base, [settled], 6).count, 5);
  assert.deepEqual(liveDrops([settled], 6), [settled]);
  assert.equal(shownLocalPlan(base, [settled], 7).count, 6, "a scan begun after it saw the file put back");
  assert.deepEqual(liveDrops([settled], 7), []);
  // released (it failed): no drop – the row is back
  assert.equal(shownLocalPlan(base, [], 5), base, "no drop: the scan as it came");
  // several drops at once, one pass
  const platte = { drop: discardedRows(["ROVER/Elektronik/Platte.ipt"]), pending: true, at: 0 };
  const both = shownLocalPlan(base, [pending, platte], 5);
  assert.equal(both.count, 4);
  assert.equal(both.withoutCheckout, 0);
  assert.equal(base.count, 6, "the scan's plan itself is not changed");
});

test("#593: revisions not compared yet are counted, also when nothing is listed", () => {
  // 469 revisions: 100 compared now, 250 from earlier checks, 119 never
  const plan = planLocalChanges({ revisions: [], truncated: false, compared: 100, remembered: 250, tracked: 469 });
  assert.equal(plan.count, 0);
  assert.equal(plan.uncompared, 119);
  const text = localCoverageText(plan);
  assert.match(text, /^119 of 469 revisions not compared with the server yet/);
  assert.match(text, /outdated files among them are not listed/);
  assert.match(localCoverageText(planLocalChanges({ compared: 3, remembered: 0, tracked: 4 })), /^1 of 4 revisions .* of it is not listed/);
  // every revision covered (now or earlier): nothing to say
  assert.equal(localCoverageText(planLocalChanges({ revisions: [], compared: 100, remembered: 369, tracked: 469 })), null);
  assert.equal(localCoverageText(planLocalChanges({ compared: 2, tracked: 2 })), null);
  // an older app's scan without `remembered`: what it did not compare counts
  assert.equal(planLocalChanges({ compared: 100, tracked: 469 }).uncompared, 369);
  assert.equal(planLocalChanges(null).uncompared, 0);
  assert.equal(localCoverageText(null), null);
  // the plan after a check-in keeps the counts
  assert.equal(withoutRows(plan, () => false).uncompared, 119);
});

test("#593: a revision compared by an earlier check says when", () => {
  const at = new Date(2026, 11, 14, 9, 5).getTime();
  assert.equal(localAsOfText(rev({ as_of: at }), new Date(2026, 11, 14, 17, 0).getTime()), "as of 09:05");
  assert.equal(localAsOfText(rev({ as_of: at }), new Date(2026, 11, 15, 8, 0).getTime()), "as of 14 Dec 09:05");
  assert.equal(localAsOfText(rev({ as_of: null }), at), "");
  assert.equal(localAsOfText(rev({}), at), "");
  // the plan keeps it on the revision; an outdated row offers Get latest
  const plan = planLocalChanges({ revisions: [rev({ as_of: at, files: [file({ state: "outdated", server_version: 3 })] })], compared: 0, remembered: 1, tracked: 1 });
  assert.equal(plan.items[0].revisions[0].as_of, at);
  assert.equal(plan.uncompared, 0);
  assert.deepEqual(plan.items[0].revisions[0].rows[0].actions, ["get", "folder"]);
});

test("#593: with every file checked for newer versions an empty list is no guess", () => {
  const scan = { revisions: [], compared: 100, remembered: 0, tracked: 469 };
  const older = planLocalChanges(scan); // an older server: no version check
  assert.equal(older.versionsChecked, false);
  assert.equal(localUnsure(older), true, "the section stays open");
  const newer = planLocalChanges(Object.assign({ versions_checked: true }, scan));
  assert.equal(newer.versionsChecked, true);
  assert.equal(localUnsure(newer), false);
  assert.equal(localCoverageText(newer), "369 of 469 revisions not compared in full yet – every file was checked for a newer version");
  assert.equal(localUnsure(planLocalChanges({ compared: 2, tracked: 2 })), false);
  assert.equal(localUnsure(null), false);
  // what a revision line says
  assert.equal(localComparedText(rev({ compared: true })), "");
  assert.equal(localComparedText(rev({ compared: false })), "not compared with the server");
  assert.equal(localComparedText(rev({ compared: false, versions_checked: true })), "checked for newer versions only");
  assert.equal(localComparedText(null), "");
});


test("#593: a file moved on the server is no missing file – Get latest moves the copy", () => {
  const moved = file({ name: "GCU_Plate.ipt", path: "ROVER/Electronics/GCU_Plate.ipt", state: "moved",
    moved_from: "ROVER/Old/GCU_Plate.ipt", server_version: 3, base_version: 2, writable: false });
  const m = localStateMark(moved);
  assert.equal(m.kind, "badge");
  assert.equal(m.label, "Moved on the server");
  assert.match(m.title, /still at ROVER\/Old\/GCU_Plate\.ipt/);
  assert.match(m.title, /Get latest moves it here; your changes stay/);
  assert.equal(localVersionText(moved), "your copy at ROVER/Old/GCU_Plate.ipt · v3 on the server, yours v2");
  assert.equal(localVersionText(Object.assign({}, moved, { server_version: 2 })), "your copy at ROVER/Old/GCU_Plate.ipt · v2");
  const plan = planLocalChanges({ revisions: [rev({ files: [moved, file({ name: "b.ipt", path: "ROVER/PRT-1/b.ipt", state: "missing" })] })], compared: 1, tracked: 1 });
  const rows = plan.items[0].revisions[0].rows;
  assert.deepEqual(rows.map((r) => r.state), ["moved", "missing"], "urgency: moved before missing");
  assert.deepEqual(rows[0].actions, ["get", "folder"]);
  assert.equal(localSummaryText(plan), "1 moved on the server · 1 missing");
  assert.equal(pickKeys(plan.items, "get").length, 2, "the quick selection ticks it");
  assert.equal(LOCAL_PICKS.find((p) => p.id === "get").label, "Outdated, moved or missing");
});
test("a file of my check-out moved by hand is checked in – the check-in moves it on the server", () => {
  const moved = file({ name: "bracket.ipt", path: "ROVER/frame/bracket.ipt", state: "moved_locally",
    moved_locally_from: "ROVER/chassis/bracket.ipt" });
  const m = localStateMark(moved);
  assert.equal(m.kind, "badge");
  assert.equal(m.label, "Moved by you");
  assert.match(m.title, /from ROVER\/chassis\/bracket\.ipt/);
  assert.match(m.title, /the server moves it here too/);
  assert.equal(localVersionText(moved), "moved here from ROVER/chassis/bracket.ipt");
  const plan = planLocalChanges({ revisions: [rev({ checked_out: true, files: [moved] })], compared: 1, tracked: 1 });
  const row = plan.items[0].revisions[0].rows[0];
  assert.deepEqual(row.actions, ["checkin", "folder"]);
  assert.equal(localSummaryText(plan), "1 moved by you");
  assert.deepEqual(pickKeys(plan.items, "checkin"), [row.key]);
  const c = revisionCheckin(plan.items[0].revisions[0], [row]);
  assert.deepEqual(c.upload, ["bracket.ipt"]);
  assert.deepEqual(c.paths, ["ROVER/frame/bracket.ipt"]);
  // not checked out (released by somebody meanwhile): nothing to check in
  const loose = planLocalChanges({ revisions: [rev({ checked_out: false, files: [moved] })], compared: 1, tracked: 1 });
  assert.deepEqual(loose.items[0].revisions[0].rows[0].actions, ["folder"]);
});

// ------------------------------------------------ Get all outdated files

test("the start gets outdated files once, not in the run of the first sign-in", () => {
  const session = { get_at_start: true };
  const ctx = { signedInAtStart: true, done: false };
  assert.equal(getsAtStart(session, ctx), true);
  assert.equal(getsAtStart(session, { signedInAtStart: false, done: false }), false, "signed in just now");
  assert.equal(getsAtStart(session, { signedInAtStart: null, done: false }), false);
  assert.equal(getsAtStart(session, { signedInAtStart: true, done: true }), false, "once per start");
  assert.equal(getsAtStart({ get_at_start: false }, ctx), false, "switched off");
  assert.equal(getsAtStart(null, ctx), false);
});

test("Get all N outdated files names only the outdated rows, per revision", () => {
  const plan = planLocalChanges({ revisions: [
    rev({ files: [
      file({ name: "a.prt", path: "ROVER/PRT-1/a.prt", state: "outdated", server_version: 3, base_version: 2 }),
      file({ name: "b.prt", path: "ROVER/PRT-1/b.prt", state: "modified" }),
      file({ name: "c.prt", path: "ROVER/PRT-1/c.prt", state: "conflict" }),
      file({ name: "d.prt", path: "ROVER/PRT-1/d.prt", state: "modified", without_checkout: true }),
      file({ name: "e.prt", path: "ROVER/PRT-1/e.prt", state: "missing" }),
      file({ name: "f.prt", path: "ROVER/PRT-1/f.prt", state: "moved", moved_from: "ROVER/old/f.prt" }),
      file({ name: "g.prt", path: "ROVER/PRT-1/g.prt", state: "new" })
    ] }),
    rev({ item: "PRT-2", files: [
      file({ name: "x.prt", path: "ROVER/PRT-2/x.prt", state: "outdated" }),
      file({ name: "y.prt", path: "ROVER/PRT-2/y.prt", state: "outdated" })
    ] }),
    // no longer accessible: no Get at all
    rev({ item: "PRT-3", inaccessible: true, files: [file({ name: "z.prt", path: "ROVER/PRT-3/z.prt", state: "outdated" })] }),
    // nothing outdated: no call
    rev({ item: "PRT-4", files: [file({ name: "w.prt", path: "ROVER/PRT-4/w.prt", state: "modified" })] })
  ], compared: 4, tracked: 4 });
  const gets = outdatedGets(plan);
  assert.deepEqual(gets, [
    { project: "ROVER", item: "PRT-1", code: "A", only: ["ROVER/PRT-1/a.prt"] },
    { project: "ROVER", item: "PRT-2", code: "A", only: ["ROVER/PRT-2/x.prt", "ROVER/PRT-2/y.prt"] }
  ]);
  assert.equal(outdatedCount(gets), 3);
  assert.equal(outdatedButtonText(3), "Get all 3 outdated files");
  assert.equal(outdatedButtonText(1), "Get 1 outdated file");
  // held at the click: exactly the outdated rows named, \ and case ignored
  const held = withoutRows(plan, outdatedRows(gets));
  assert.equal(held.counts.outdated, 1, "only the row of the inaccessible revision stays");
  assert.equal(held.counts.modified, 3);
  const byPath = outdatedRows([{ project: "rover", item: "prt-2", code: "a", only: ["rover\\prt-2\\X.PRT"] }]);
  const r2 = plan.items.find((it) => it.item === "PRT-2").revisions[0];
  assert.deepEqual(r2.rows.filter((row) => byPath(r2, row)).map((row) => row.name), ["x.prt"]);
  assert.equal(outdatedRows([])(r2, r2.rows[0]), false);
});

test("no outdated file: no button", () => {
  const plan = planLocalChanges({ revisions: [rev({ files: [file({ state: "modified" }), file({ name: "c.prt", path: "ROVER/PRT-1/c.prt", state: "conflict" })] })], compared: 1, tracked: 1 });
  assert.deepEqual(outdatedGets(plan), []);
  assert.equal(outdatedCount(outdatedGets(plan)), 0);
  assert.equal(outdatedButtonText(0), null);
  assert.deepEqual(outdatedGets(null), []);
});

test("the outcome: replaced rows leave the list, problems are named per file, the rest ran on", () => {
  const plan = planLocalChanges({ revisions: [
    rev({ files: [
      file({ name: "a.prt", path: "ROVER/PRT-1/a.prt", state: "outdated" }),
      file({ name: "b.prt", path: "ROVER/PRT-1/b.prt", state: "outdated" }),
      file({ name: "c.prt", path: "ROVER/PRT-1/c.prt", state: "outdated" }),
      file({ name: "m.prt", path: "ROVER/PRT-1/m.prt", state: "modified" })
    ] }),
    rev({ item: "PRT-2", files: [file({ name: "x.prt", path: "ROVER/PRT-2/x.prt", state: "outdated" })] }),
    rev({ item: "PRT-5", files: [file({ name: "q.prt", path: "ROVER/PRT-5/q.prt", state: "outdated" })] })
  ], compared: 3, tracked: 3 });
  const gets = outdatedGets(plan);
  const res = (o) => Object.assign({ downloaded: [], moved: [], kept: [], clashes: [], failed: [], cancelled: false }, o);
  const outcome = outdatedOutcome([
    // a: replaced; b: changed meanwhile (kept); c: failed – \ and case ignored
    { get: gets[0], res: res({ downloaded: ["ROVER/PRT-1/a.prt"], kept: ["ROVER/PRT-1/b.prt"], failed: ["rover\\prt-1\\C.prt: disk full"] }) },
    { get: gets[1], res: res({ downloaded: ["ROVER/PRT-2/x.prt"] }) }
  ], [{ get: gets[2], error: "server unreachable" }]);
  assert.equal(outcome.got, 2);
  assert.equal(outcome.total, 5);
  assert.deepEqual(outcome.problems, [
    "PRT-1/A: ROVER/PRT-1/b.prt – changed here, kept",
    "PRT-1/A: rover\\prt-1\\C.prt: disk full",
    "PRT-5/A: server unreachable"
  ]);
  const after = withoutRows(plan, outcome.drop);
  assert.equal(after.counts.outdated, 3);
  assert.equal(after.counts.modified, 1);
  const left = [];
  after.items.forEach((it) => it.revisions.forEach((r) => r.rows.forEach((row) => left.push(row.name))));
  assert.deepEqual(left.sort(), ["b.prt", "c.prt", "m.prt", "q.prt"]);
  assert.equal(outdatedToastText(outcome),
    "Got the latest version of 2 of 5 outdated files. Not replaced: PRT-1/A: ROVER/PRT-1/b.prt – changed here, kept; " +
    "PRT-1/A: rover\\prt-1\\C.prt: disk full; PRT-5/A: server unreachable");
});

test("a stopped run keeps the rows it did not reach; a clean run says so", () => {
  const plan = planLocalChanges({ revisions: [rev({ files: [
    file({ name: "a.prt", path: "ROVER/PRT-1/a.prt", state: "outdated" }),
    file({ name: "b.prt", path: "ROVER/PRT-1/b.prt", state: "outdated" })
  ] })], compared: 1, tracked: 1 });
  const gets = outdatedGets(plan);
  const stopped = outdatedOutcome([{ get: gets[0], res: { downloaded: ["ROVER/PRT-1/a.prt"], kept: [], clashes: [], failed: [], cancelled: true } }], []);
  assert.equal(stopped.got, 1);
  assert.deepEqual(stopped.problems, ["PRT-1/A: stopped"]);
  const clean = outdatedOutcome([{ get: gets[0], res: { downloaded: ["ROVER/PRT-1/a.prt", "ROVER/PRT-1/b.prt"], kept: [], clashes: [], failed: [] } }], []);
  assert.equal(clean.got, 2);
  assert.equal(withoutRows(plan, clean.drop).count, 0);
  assert.equal(outdatedToastText(clean), "Got the latest version of 2 outdated files.");
  // a clash: the place is taken by another file – never overwritten, the row stays
  const clash = outdatedOutcome([{ get: gets[0], res: { downloaded: ["ROVER/PRT-1/a.prt"], kept: [], failed: [],
    clashes: [{ path: "ROVER/PRT-1/b.prt", file: "PRT-1/A b.prt", with: "an untracked file" }] } }], []);
  assert.equal(clash.got, 1);
  assert.deepEqual(clash.problems, ["PRT-1/A: ROVER/PRT-1/b.prt – the place is taken by an untracked file"]);
});

console.log(passed + " tests passed");
