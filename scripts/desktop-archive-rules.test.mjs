// SPDX-License-Identifier: MPL-2.0
// Unit tests of desktop/ui/js/archive-rules.js (the CAD archive: the red
// trash button of the revision toolbar, the archived items still on this
// computer, *Delete locally*, the prompt that asks for it, the worklist
// counts). Plain Node.js, no packages; run by the CI job `ui`:
//
//   node scripts/desktop-archive-rules.test.mjs
//
// The module sits in a folder without package.json, so it is imported as a
// data: URL module instead of by path.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const src = fs.readFileSync(path.join(root, "desktop/ui/js/archive-rules.js"), "utf8");
const {
  ARCHIVED_PROMPT_MS, TRASH_LABEL, archiveCounts, archivedBlock, archivedPromptClosed, archivedPromptItems,
  archivedPromptStep, archivedPromptText, archivedPromptTold, decidesRequests, decision, deletePlan,
  initialArchivedPrompt, latestCode, localCounts, localSummary, requesterName, suggestDelete, trashButton, usedText
} = await import("data:text/javascript;base64," + Buffer.from(src).toString("base64"));

let n = 0;
function test(name, fn) { fn(); n++; console.log("ok - " + name); }

const ME = "u-me", OTHER = "u-other";
const ctx = { number: "PRT-000001", me: ME, group: "ROVER", date: (t) => t.slice(0, 10) };
const info = (extra) => Object.assign({ archived_at: null, archived_by_name: null, reason: "", request: null,
  trash_action: "request", can_decide: false, can_withdraw: false, blockers: [], used_in: [], used_in_total: 0 }, extra);
const req = (extra) => Object.assign({ id: "r1", item_number: "PRT-000001", requested_by: OTHER, requested_by_name: "Erika",
  requester_active: true, requested_at: "2026-12-01T10:00:00Z", reason: "", used_in: 0, checked_out: null, latest_code: "B" }, extra);

test("no archive on the server: no trash button", () => {
  assert.equal(trashButton(null, ctx).show, false);
});

test("every tooltip starts with Send to trash", () => {
  const cases = [
    info({}), info({ trash_action: "archive" }), info({ trash_action: "refuse" }),
    info({ archived_at: "2026-12-01T10:00:00Z" }), info({ request: req({}) }),
    info({ trash_action: "archive", blockers: ["PRT-000001/B is checked out by Erika."] })
  ];
  for (const c of cases) {
    const s = trashButton(c, ctx);
    assert.equal(s.show, true);
    assert.ok(s.title.startsWith(TRASH_LABEL), s.title);
  }
});

test("a CAD editor asks, a manager archives at once", () => {
  const editor = trashButton(info({}), ctx);
  assert.deepEqual([editor.disabled, editor.action], [false, "request"]);
  assert.match(editor.title, /a manager of project group ROVER decides/);
  const manager = trashButton(info({ trash_action: "archive" }), ctx);
  assert.deepEqual([manager.disabled, manager.action], [false, "archive"]);
  assert.match(manager.title, /at once \(you manage project group ROVER\)/);
});

test("viewers and other groups' members cannot send to trash", () => {
  const s = trashButton(info({ trash_action: "refuse" }), ctx);
  assert.equal(s.disabled, true);
  assert.equal(s.action, null);
  assert.match(s.title, /only CAD editors of project group ROVER/);
});

test("a pending request: editors wait, a manager's click approves it", () => {
  const editor = trashButton(info({ request: req({}) }), ctx);
  assert.equal(editor.disabled, true);
  assert.match(editor.title, /Erika sent it to the trash on 2026-12-01; a manager/);
  const mine = trashButton(info({ request: req({ requested_by: ME }) }), ctx);
  assert.match(mine.title, /you sent it/);
  const manager = trashButton(info({ trash_action: "archive", request: req({ requester_active: false }) }), ctx);
  assert.equal(manager.disabled, false);
  assert.match(manager.title, /approves the trash request of Erika \(deactivated\)/);
});

test("check-outs and open changes stop a manager's archive, with the reason", () => {
  const s = trashButton(info({ trash_action: "archive", blockers: ["PRT-000001/B is checked out by Erika."] }), ctx);
  assert.equal(s.disabled, true);
  assert.match(s.title, /not now: PRT-000001\/B is checked out by Erika\./);
});

test("an archived item: the button is off and says why", () => {
  const s = trashButton(info({ archived_at: "2026-12-01T10:00:00Z", can_decide: true }), ctx);
  assert.equal(s.disabled, true);
  assert.match(s.title, /in the archive already \(Restore/);
  assert.equal(archivedBlock({ number: "PRT-000001", archived_at: "2026-12-01T10:00:00Z" }),
    "PRT-000001 is archived and cannot be changed – a manager of its project group can restore it");
  assert.equal(archivedBlock({ number: "PRT-000001", archived_at: null }), null);
  assert.equal(archivedBlock(null), null);
});

test("requester names: you, a name, a deactivated account", () => {
  assert.equal(requesterName(req({ requested_by: ME }), ME), "you");
  assert.equal(requesterName(req({}), ME), "Erika");
  assert.equal(requesterName(req({ requester_active: false }), ME), "Erika (deactivated)");
});

test("what uses the item: named, counted, nothing", () => {
  assert.equal(usedText([], 0), "");
  assert.equal(usedText(["ASM-1"], 1), "Still used by 1 item that is not archived: ASM-1.");
  assert.equal(usedText(["ASM-1", "ASM-2"], 5), "Still used by 5 items that are not archived: ASM-1, ASM-2 and 3 more.");
  assert.equal(usedText([], 2), "Still used by 2 items that are not archived.", "hidden users are only counted");
});

test("deciding: a check-out blocks Archive, used items need the confirmation", () => {
  assert.deepEqual(decision(req({})), { canArchive: true, blocked: "", needsConfirm: false, usedLine: "" });
  const d = decision(req({ checked_out: "B by Erika", used_in: 2 }));
  assert.equal(d.canArchive, false);
  assert.match(d.blocked, /Checked out \(B by Erika\)/);
  assert.equal(d.needsConfirm, true);
  assert.equal(d.usedLine, "Still used by 2 items.");
});

test("the latest revision of the local files: longer codes come later", () => {
  assert.equal(latestCode([{ revision: "B" }, { revision: "A" }, { revision: "C" }]), "C");
  assert.equal(latestCode([{ revision: "Z" }, { revision: "AA" }]), "AA");
  assert.equal(latestCode([]), "");
});

const local = (files, extra) => Object.assign({ item: "PRT-000001", project: "ROVER", archived_at: "2026-12-01T10:00:00Z",
  archived_by_name: "Erika", used_in: 0, files }, extra);
const file = (state, extra) => Object.assign({ path: "ROVER/a/" + state + ".ipt", revision: "A", state, checked_out: false, size: 1 }, extra);

test("local counts: unchanged, changed (modified or not compared), missing, writable", () => {
  const c = localCounts(local([file("unchanged"), file("modified", { checked_out: true }), file("unknown"), file("missing")]));
  assert.deepEqual(c, { present: 3, unchanged: 1, changed: 2, missing: 1, writable: 1, total: 4 });
  assert.equal(localSummary(local([file("unchanged"), file("modified")])), "2 files here · 1 changed");
  assert.equal(localSummary(local([file("missing")])), "only the record of removed files");
  assert.equal(localSummary(local([file("unchanged")], { used_in: 2 })), "1 file here · still used by 2 items");
});

test("an archived item that something still uses is no suggestion", () => {
  assert.equal(suggestDelete(local([file("unchanged")])), true);
  assert.equal(suggestDelete(local([file("unchanged")], { used_in: 1 })), false);
});

test("the Delete locally plan: unchanged go, changed only with the box, used items warned", () => {
  const plan = deletePlan([
    local([file("unchanged"), file("unchanged"), file("modified"), file("missing")]),
    local([file("unchanged")], { item: "PRT-000002", used_in: 3 })
  ]);
  assert.deepEqual([plan.del, plan.changed, plan.missing], [3, 1, 1]);
  assert.deepEqual(plan.items, ["PRT-000001", "PRT-000002"]);
  assert.deepEqual(plan.used, ["PRT-000002"]);
  assert.match(plan.text, /Deletes 3 unchanged files of PRT-000001, PRT-000002 from this computer/);
  assert.match(plan.text, /1 file was changed on this computer .* never deleted/);
  assert.match(plan.text, /Careful: PRT-000002 is still used/);
  assert.equal(plan.changedText, "Also move my 1 changed file to .teamcraft/recovered (never deleted)");
  const clean = deletePlan([local([file("unchanged")])]);
  assert.equal(clean.changedText, "", "no box without changed files");
  assert.doesNotMatch(clean.text, /Careful/);
  const many = deletePlan([1, 2, 3, 4, 5].map((i) => local([file("unchanged")], { item: "PRT-00000" + i })));
  assert.match(many.text, /of PRT-000001, PRT-000002, PRT-000003 and 2 more from/);
});

// ---- the prompt (#652)
const T0 = Date.parse("2026-12-10T08:00:00Z"), MINUTE = 60 * 1000;
const scanOf = (...items) => ({ supported: true, items, tracked: items.length, truncated: false });
const here = (number, extra) => local([file("unchanged")], Object.assign({ item: number }, extra));

test("the prompt is about items with files here that nothing else uses", () => {
  const items = [here("PRT-1"), here("PRT-2", { used_in: 2 }), local([file("missing")], { item: "PRT-3" }),
    local([file("modified")], { item: "PRT-4" })];
  assert.deepEqual(archivedPromptItems(scanOf(...items)).map((it) => it.item), ["PRT-1", "PRT-4"]);
  assert.deepEqual(archivedPromptItems(null), []);
  assert.deepEqual(archivedPromptItems({ supported: false, items: [here("PRT-1")] }), [], "a server without the archive");
  // nothing to ask about: no prompt, however long the app runs
  const step = archivedPromptStep(initialArchivedPrompt(), scanOf(items[1], items[2]), T0, null);
  assert.deepEqual([step.ask, step.items.length], [null, 0]);
});

test("the prompt comes after a start and every four hours while some are left", () => {
  assert.equal(ARCHIVED_PROMPT_MS, 4 * 60 * MINUTE);
  const scan = scanOf(here("PRT-1"));
  const first = archivedPromptStep(initialArchivedPrompt(), scan, T0, null);
  assert.deepEqual([first.ask, first.items.map((it) => it.item)], ["start", ["PRT-1"]]);
  // it stood open for an hour: the four hours count from its end
  const memo = archivedPromptClosed(first.memo, T0 + 60 * MINUTE);
  assert.equal(archivedPromptStep(memo, scan, T0 + ARCHIVED_PROMPT_MS, null).ask, null);
  const again = archivedPromptStep(memo, scan, T0 + 60 * MINUTE + ARCHIVED_PROMPT_MS, null);
  assert.equal(again.ask, "interval");
  assert.equal(archivedPromptStep(again.memo, scan, T0 + 61 * MINUTE + ARCHIVED_PROMPT_MS, null).ask, null);
  // deleted meanwhile: nothing left to ask
  assert.equal(archivedPromptStep(memo, scanOf(), T0 + 9 * ARCHIVED_PROMPT_MS, null).ask, null);
});

test("another archived item asks at once, a known one waits", () => {
  const memo = archivedPromptStep(initialArchivedPrompt(), scanOf(here("PRT-1")), T0, null).memo;
  const more = archivedPromptStep(memo, scanOf(here("PRT-1"), here("PRT-2")), T0 + MINUTE, null);
  assert.deepEqual([more.ask, more.items.length], ["new", 2]);
  assert.equal(archivedPromptStep(more.memo, scanOf(here("PRT-1"), here("PRT-2")), T0 + 2 * MINUTE, null).ask, null);
  // one of them deleted: the other one is still known
  const less = archivedPromptStep(more.memo, scanOf(here("PRT-2")), T0 + 3 * MINUTE, null);
  assert.equal(less.ask, null);
  // copied and archived again later: a new one
  assert.equal(archivedPromptStep(less.memo, scanOf(here("PRT-1"), here("PRT-2")), T0 + 4 * MINUTE, null).ask, "new");
  assert.equal(archivedPromptStep(less.memo, scanOf(here("PRT-2", { archived_at: "2026-12-10T08:03:00Z" })), T0 + 4 * MINUTE, null).ask, "new");
});

test("never over another dialog, during a task or while typing: the next occasion asks", () => {
  const scan = scanOf(here("PRT-1"));
  for (const ctx of [{ dialogOpen: true }, { busy: true }, { typing: true }]) {
    const start = archivedPromptStep(initialArchivedPrompt(), scan, T0, ctx);
    assert.equal(start.ask, null);
    assert.equal(archivedPromptStep(start.memo, scan, T0 + MINUTE, {}).ask, "start");
    const memo = archivedPromptClosed(archivedPromptStep(initialArchivedPrompt(), scan, T0, {}).memo, T0);
    const fresh = archivedPromptStep(memo, scanOf(here("PRT-1"), here("PRT-2")), T0 + MINUTE, ctx);
    assert.equal(fresh.ask, null);
    assert.equal(archivedPromptStep(fresh.memo, scanOf(here("PRT-1"), here("PRT-2")), T0 + 2 * MINUTE, {}).ask, "new");
    const due = archivedPromptStep(memo, scan, T0 + ARCHIVED_PROMPT_MS, ctx);
    assert.equal(due.ask, null);
    assert.equal(archivedPromptStep(due.memo, scan, T0 + ARCHIVED_PROMPT_MS + MINUTE, {}).ask, "interval");
  }
});

test("asked right after archiving an item: the prompt does not repeat it", () => {
  const mine = here("PRT-1"), other = here("PRT-2");
  // nothing was asked since the start: the question counts as the first one
  const memo = archivedPromptTold(initialArchivedPrompt(), [mine], T0);
  assert.equal(archivedPromptStep(memo, scanOf(mine), T0 + MINUTE, null).ask, null);
  assert.equal(archivedPromptStep(memo, scanOf(mine), T0 + ARCHIVED_PROMPT_MS, null).ask, "interval");
  assert.equal(archivedPromptStep(memo, scanOf(mine, other), T0 + MINUTE, null).ask, "new", "the other one was not asked about");
  // later: the four hours of the last prompt go on
  const later = archivedPromptTold(archivedPromptClosed(archivedPromptTold(initialArchivedPrompt(), [other], T0), T0), [mine], T0 + 180 * MINUTE);
  assert.equal(archivedPromptStep(later, scanOf(mine, other), T0 + ARCHIVED_PROMPT_MS, null).ask, "interval");
});

test("no answer of the server forgets nothing, a clock set back starts the four hours again", () => {
  const scan = scanOf(here("PRT-1"));
  const memo = archivedPromptClosed(archivedPromptStep(initialArchivedPrompt(), scan, T0, null).memo, T0);
  for (const none of [null, { supported: false, items: [] }]) {
    const step = archivedPromptStep(memo, none, T0 + MINUTE, null);
    assert.equal(step.ask, null);
    assert.equal(archivedPromptStep(step.memo, scan, T0 + 2 * MINUTE, null).ask, null, "still known");
  }
  const back = T0 - 24 * 60 * MINUTE;
  const step = archivedPromptStep(memo, scan, back, null);
  assert.equal(step.ask, null);
  assert.equal(archivedPromptStep(step.memo, scan, back + ARCHIVED_PROMPT_MS, null).ask, "interval");
});

test("the prompt names the items, their files and what changed", () => {
  const one = archivedPromptText([local([file("unchanged")])]);
  assert.equal(one.title, "PRT-000001 is archived, but still on this computer");
  assert.match(one.lead, /^1 file of PRT-000001 is in your working folder\. /);
  assert.deepEqual(one.rows, [{ item: "PRT-000001", project: "ROVER", summary: "1 file here" }]);
  assert.equal(one.more, "");
  const two = archivedPromptText([local([file("unchanged"), file("modified"), file("missing")]), here("PRT-2", { project: null })]);
  assert.equal(two.title, "2 archived items are still on this computer");
  assert.match(two.lead, /^3 files of 2 archived items are in your working folder, 1 of them changed here or not compared\. /);
  assert.deepEqual(two.rows.map((r) => r.project + ": " + r.summary), ["ROVER: 2 files here · 1 changed", ": 1 file here"]);
  const many = archivedPromptText([1, 2, 3, 4, 5, 6, 7, 8].map((i) => here("PRT-" + i)));
  assert.deepEqual([many.rows.length, many.more], [6, "and 2 more"]);
});

test("worklist counts: older servers add nothing, used items are not to do", () => {
  assert.deepEqual(archiveCounts({ checkouts: [] }, null), { decide: 0, mine: 0, local: 0, suggested: 0, supported: false });
  const w = { archive_requests_to_decide: [req({}), req({ id: "r2" })], my_archive_requests: [req({ requested_by: ME })] };
  const scan = { supported: true, items: [local([file("unchanged")]), local([file("unchanged")], { item: "X", used_in: 1 })] };
  assert.deepEqual(archiveCounts(w, scan), { decide: 2, mine: 1, local: 2, suggested: 1, supported: true });
  assert.equal(archiveCounts(w, { supported: false, items: [] }).local, 0);
});

test("who decides trash requests: administrators and group managers", () => {
  assert.equal(decidesRequests({ role: "admin", managed_projects: [] }), true);
  assert.equal(decidesRequests({ role: "editor", managed_projects: ["p1"] }), true);
  assert.equal(decidesRequests({ role: "editor", managed_projects: [] }), false);
  assert.equal(decidesRequests({ role: "editor" }), false);
  assert.equal(decidesRequests(null), false);
});

console.log(`desktop-archive-rules: ${n} tests passed`);
