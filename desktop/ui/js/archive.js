// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – the CAD archive: the red trash button of the revision
// toolbar (*Send to trash*), the archive notice of a revision (Archive, Keep,
// Withdraw, Restore), the worklist sections *Trash requests to decide*, *My
// trash requests* and *Archived, still on this computer*, *Delete locally*
// (desktop src/archived.rs) and the prompt that asks for it again and again
// (#652). The rules are in archive-rules.js.
// Part of the desktop UI (ES modules, no build step; js/main.js starts it).

import { $, ICONS, api, call, dialog, enc, errorText, field, h, rowKeys, state, svgIcon, toast } from "./core.js";
import { fmtDate } from "/static/shared/js/format.js";
import { refreshWorklistCount, rescanLocalChanges, showWorklistCount } from "./shell.js";
import { activeTab, renderActive } from "./tabs.js";
import { openRevision } from "./revision.js";
import { drawWorklist, rowIcon, sectionTitle, selectView } from "./navigator.js";
import { archiveCounts, archivedPromptClosed, archivedPromptStep, archivedPromptText, archivedPromptTold, decidesRequests, decision, deletePlan, initialArchivedPrompt, latestCode, localSummary, requesterName, suggestDelete, trashButton, usedText } from "./archive-rules.js";
import { queueTask, tasksBusy, whenTasksIdle } from "./tasks.js";
import { ALL_SCOPE, isAbort, taskKey } from "./task-rules.js";

/** The archive state of an item for the signed-in user (`GET
 *  /items/{n}/archive`); null against a server without the archive. */
export function fetchArchive(number) {
  return api("GET", "/items/" + enc(number) + "/archive").catch(function () { return null; });
}

/** An icon-only button for tight places (worklist rows): the worklist's
 *  `rowIcon` – the icon, the tooltip saying what it does, a short accessible
 *  name – red for a step that removes something, greyed out when it cannot
 *  be done now (the tooltip then says why). */
function archiveIconButton(icon, name, title, onClick, opts) {
  opts = opts || {};
  var b = rowIcon(ICONS[icon], title, name, onClick);
  if (opts.danger) b.classList.add("danger");
  b.disabled = !!opts.disabled;
  return b;
}

/** A small button with icon and text (the notices of a revision tab). */
function archiveTextButton(icon, text, title, onClick, opts) {
  opts = opts || {};
  return h("button.small" + (opts.danger ? ".danger" : ""), {
    type: "button", title: title, disabled: !!opts.disabled, on: { click: onClick }
  }, [svgIcon(ICONS[icon]), text]);
}

/** The submit button of a dialog is disabled while its request runs, so a
 *  double click sends one request. */
function dialogBusy(dl, busy) {
  var b = dl.form.querySelector("button[type=submit]");
  if (b) b.disabled = busy;
  if (busy) dl.clear();
}

/** The item's archive state changed: its revision tabs load again (the one
 *  in front now, the others when they come to the front), the worklist and
 *  its count follow. */
function archiveItemChanged(number) {
  var wanted = String(number).toLowerCase();
  (state.tabs || []).forEach(function (t) {
    if (t.kind === "revision" && String(t.number).toLowerCase() === wanted) t.data = null;
  });
  var front = activeTab();
  if (front && front.kind === "revision" && String(front.number).toLowerCase() === wanted) renderActive();
  refreshWorklistCount();
}

// ---------------------------------------------------------------- the trash button

/** The red trash button of a revision toolbar; null against a server
 *  without the archive. The tooltip starts with *Send to trash* and says what
 *  a click does for this user, or why it is disabled. */
export function trashTool(tab) {
  var d = tab.data, rev = d.rev;
  var s = trashButton(d.archive, { number: rev.item_number, me: state.me.id, group: rev.project_code || "", date: fmtDate });
  if (!s.show) return null;
  return h("button.tool.icon.danger.tool-trash", {
    type: "button", title: s.title, "aria-label": "Send to trash", disabled: s.disabled,
    on: { click: function () { trashDialog(tab, s.action); } }
  }, [svgIcon(ICONS.trash)]);
}

/** *Send to trash*: managers (and administrators) move the item to the
 *  archive at once, other CAD editors of the group ask the managers. */
function trashDialog(tab, action) {
  var d = tab.data, rev = d.rev, info = d.archive, number = rev.item_number;
  var group = rev.project_code ? "project group " + rev.project_code : "the project group";
  var reason = h("input", { type: "text", maxlength: "2000", placeholder: "e.g. replaced by another part" });
  var used = usedText(info.used_in, info.used_in_total);
  var confirmBox = action === "archive" && info.used_in_total ? h("input", { type: "checkbox" }) : null;
  var body = h("div", null, [
    h("p", { text: action === "archive"
      ? "Moves " + number + " to the archive now. It keeps its revisions, files and history, but is left out of lists, the search and Get, and nobody can change it until a manager of " + group + " restores it."
      : "Asks the managers of " + group + " to move " + number + " to the archive. Nothing changes until one of them decides; your request is in your worklist, where you can withdraw it." }),
    field("Why should it go? (optional)", reason),
    used ? h("p.notice.warn", { text: used + (action === "archive"
      ? " Their BOM lines stay, and a structure Get still copies " + number + " for them."
      : " The managers see this when they decide.") }) : null,
    confirmBox ? h("label.check", null, [confirmBox, "Archive although it is still used"]) : null
  ]);
  dialog("Send " + number + " to trash", body, [
    { label: "Cancel", onClick: function (dl) { dl.close(); } },
    { label: action === "archive" ? "Move to the archive" : "Send to trash", danger: true, submit: true, onClick: function (dl) {
      if (confirmBox && !confirmBox.checked) { dl.fail("Tick “Archive although it is still used” first – " + used); return; }
      dialogBusy(dl, true);
      api("POST", "/items/" + enc(number) + "/trash", { reason: reason.value.trim(), confirm_used: !!(confirmBox && confirmBox.checked) }).then(function (r) {
        dl.close();
        archiveItemChanged(number);
        if (r.outcome === "archived") {
          toast(number + " is in the archive.");
          offerLocalDelete([number]);
        } else {
          toast("Sent to the trash – a manager of " + group + " decides. Your request is in your worklist.");
        }
      }, function (err) { dialogBusy(dl, false); dl.fail(err); });
    } }
  ], { inputs: [["item", number], ["action", action || ""]] });
}

// ---------------------------------------------------------------- the notice of a revision

/** The archive notice of a revision tab: archived (with *Restore* for
 *  managers), or the open trash request in red – who sent it, why, what
 *  uses the item, what stops it – with *Archive* / *Keep* for managers and
 *  *Withdraw* for the requester. Null when there is nothing to tell. */
export function archiveNotice(tab) {
  var d = tab.data, info = d.archive, number = d.rev.item_number;
  if (!info) return null;
  if (info.archived_at) {
    return h("div.notice.archived", { role: "note" }, [
      h("p", null, [
        h("span.badge.badge-archived", { text: "archived" }), " ",
        h("strong", { text: number + " is in the archive" }),
        " since " + fmtDate(info.archived_at) + (info.archived_by_name ? " (" + info.archived_by_name + ")" : "") +
          (info.reason ? ": " + info.reason : "") + ". It is left out of lists, the search and Get, and cannot be changed."
      ]),
      info.can_decide ? h("div.row", null, [archiveTextButton("undo", "Restore", "Restore: take " + number + " out of the archive – it is listed, found and copied by Get again",
        function () { restoreItem(number); })]) : null
    ]);
  }
  var req = info.request;
  if (!req) return null;
  var who = requesterName(req, state.me.id);
  var used = usedText(info.used_in, info.used_in_total);
  var blockers = info.blockers || [];
  return h("div.notice.trash-request", { role: "note" }, [
    h("p", null, [
      h("span.notice-icon", { role: "img", "aria-label": "Trash request" }, svgIcon(ICONS.trash)), " ",
      h("strong", { text: "Trash request: " }),
      (who === "you" ? "You" : who) + " asked " + fmtDate(req.requested_at) + " to move " + number + " to the archive" +
        (req.reason ? ": “" + req.reason + "”" : "") + ". " +
        (info.can_decide ? "You decide as a manager of the group." : "A manager of the project group decides.")
    ]),
    used ? h("p.small", { text: used }) : null
  ].concat(blockers.map(function (b) { return h("p.small", { text: b }); })).concat([
    h("div.row", null, [
      info.can_decide ? archiveTextButton("archive", "Archive", blockers.length ? "Archive – not now: " + blockers.join(" ") :
        "Archive: move " + number + " to the archive (left out of lists, the search and Get, read-only)",
      function () { decideDialog(req, true); }, { danger: true, disabled: blockers.length > 0 }) : null,
      info.can_decide ? archiveTextButton("undo", "Keep", "Keep: " + number + " stays in the group – the trash request is closed" +
        (who === "you" ? "" : " and " + who + " is told"), function () { decideDialog(req, false); }) : null,
      info.can_withdraw ? archiveTextButton("undo", "Withdraw my request", "Withdraw: take your trash request for " + number + " back",
        function () { withdrawRequest(req); }) : null
    ])
  ]));
}

// ---------------------------------------------------------------- decisions

/** *Archive* or *Keep* of a trash request (`r`: a request as the worklist
 *  and the archive state give it), with an optional note to the requester
 *  and – when items still use it – the confirmation to archive anyway. */
export function decideDialog(r, archive) {
  var number = r.item_number;
  var who = requesterName(r, state.me.id);
  var dec = decision(r);
  var note = h("input", { type: "text", maxlength: "2000", placeholder: archive ? "optional" : "why it stays (optional)" });
  var confirmBox = archive && dec.needsConfirm ? h("input", { type: "checkbox" }) : null;
  var told = who === "you" ? "" : " " + who + " is told.";
  var body = h("div", null, [
    h("p", { text: archive
      ? "Moves " + number + " to the archive: left out of lists, the search and Get, read-only until a manager restores it." + told
      : "Keeps " + number + " in the group and closes the trash request." + told }),
    r.reason ? h("p.small.dim", { text: "Reason given: “" + r.reason + "”" }) : null,
    who === "you" ? null : field("Note to " + r.requested_by_name + " (optional)", note),
    confirmBox ? h("p.notice.warn", { text: dec.usedLine + " Their BOM lines stay, and a structure Get still copies " + number + " for them." }) : null,
    confirmBox ? h("label.check", null, [confirmBox, "Archive although it is still used"]) : null
  ]);
  dialog((archive ? "Archive " : "Keep ") + number, body, [
    { label: "Cancel", onClick: function (dl) { dl.close(); } },
    { label: archive ? "Move to the archive" : "Keep it", danger: archive, primary: !archive, submit: true, onClick: function (dl) {
      if (confirmBox && !confirmBox.checked) { dl.fail("Tick “Archive although it is still used” first."); return; }
      dialogBusy(dl, true);
      api("POST", "/archive/requests/" + enc(r.id) + "/decide", {
        decision: archive ? "archive" : "keep", note: note.value.trim(), confirm_used: !!(confirmBox && confirmBox.checked)
      }).then(function () {
        dl.close();
        archiveItemChanged(number);
        toast(archive ? number + " is in the archive." : number + " stays in the group – the trash request is closed.");
        if (archive) offerLocalDelete([number]);
      }, function (err) { dialogBusy(dl, false); dl.fail(err); });
    } }
  ], { inputs: [["item", number], ["decision", archive ? "archive" : "keep"]] });
}

/** Takes the user's own trash request back (at once: one's own action). */
export function withdrawRequest(r) {
  return api("POST", "/archive/requests/" + enc(r.id) + "/withdraw", {}).then(function () {
    archiveItemChanged(r.item_number);
    toast("Your trash request for " + r.item_number + " is withdrawn.");
  }, function (err) { toast(errorText(err), "error", "Withdraw the trash request", [["item", r.item_number]]); });
}

/** Restores an archived item (managers of its group, administrators). */
export function restoreItem(number) {
  return api("POST", "/items/" + enc(number) + "/restore", {}).then(function () {
    archiveItemChanged(number);
    toast(number + " is back from the archive – it is listed again and Get copies it.");
    scanArchivedLocal(true).then(redrawArchiveWorklist, function () {});
  }, function (err) { toast(errorText(err), "error", "Restore from the archive", [["item", number]]); });
}

// ---------------------------------------------------------------- archived items on this computer

var archivedLocalScan = null;
/** The archived items with files in the working folder (src/archived.rs):
 *  at most every 60 s unless `force`, one scan at a time; the answer of a
 *  user who signed out meanwhile is dropped. `state.archivedLocal` =
 *  { at, scan }. */
export function scanArchivedLocal(force) {
  if (!state.me) { state.archivedLocal = null; return Promise.resolve(null); }
  if (!force && state.archivedLocal && Date.now() - state.archivedLocal.at < 60000) return Promise.resolve(state.archivedLocal);
  if (archivedLocalScan) return archivedLocalScan;
  var me = state.me, mine;
  mine = archivedLocalScan = call("archived_local_scan").then(function (scan) {
    if (archivedLocalScan === mine) archivedLocalScan = null;
    if (state.me !== me) return null;
    state.archivedLocal = { at: Date.now(), scan: scan };
    showWorklistCount();
    return state.archivedLocal;
  }, function (err) {
    if (archivedLocalScan === mine) archivedLocalScan = null;
    throw err;
  });
  return mine;
}

/** The worklist again when it is shown (after a scan or an action). */
function redrawArchiveWorklist() {
  if (state.view === "worklist" && state.worklist) drawWorklist(state.worklist);
}

/** After an item went to the archive: when its files are still on this
 *  computer (and nothing that is not archived uses it), offer to delete
 *  them locally. */
function offerLocalDelete(numbers) {
  var wanted = numbers.map(function (n) { return String(n).toLowerCase(); });
  scanArchivedLocal(true).then(function (s) {
    redrawArchiveWorklist();
    var items = s && s.scan && s.scan.supported ? s.scan.items.filter(function (it) {
      return wanted.indexOf(it.item.toLowerCase()) >= 0 && suggestDelete(it);
    }) : [];
    // another dialog is open by now: the prompt asks later
    if (!items.length || localPromptBlocked().dialogOpen) return;
    localPrompt.memo = archivedPromptTold(localPrompt.memo, items, Date.now());
    deleteLocalDialog(items, items[0].item + " is in the archive, and its files are still on this computer.");
  }, function () {});
}

function localDeleteTitle(items) {
  return items.length === 1 ? "Delete " + items[0].item + " locally" : "Delete " + items.length + " archived items locally";
}

/** Deletes the local copies of `items` – the one way they go, from *Delete
 *  locally* and from the prompt: a task of the list, after the Gets before
 *  it, which may write these files. */
function queueLocalDelete(items, includeModified) {
  var numbers = deletePlan(items).items, title = localDeleteTitle(items);
  queueTask({
    title: title, key: taskKey.apply(null, ["delete-local"].concat(numbers.slice().sort())),
    lane: "free", scope: ALL_SCOPE, detail: "Deleting the local copies …",
    describe: function (res) { return res.summary; },
    run: function () { return call("archived_local_delete", { items: numbers, includeModified: includeModified }); }
  }).then(function (res) {
    if (res.kept.length || res.not_archived.length) toast(res.summary + ".", "info");
    scanArchivedLocal(true).then(redrawArchiveWorklist, function () {});
  }, function (err) { if (!isAbort(err)) toast(errorText(err), "error", title); });
  whenTasksIdle("local-changes", rescanLocalChanges);
}

/** *Delete locally*: unchanged files go, changed ones are kept – or, when
 *  ticked, moved to .teamcraft/recovered – never deleted. The app asks the
 *  server again which items are archived before it deletes anything. */
export function deleteLocalDialog(items, lead) {
  var plan = deletePlan(items);
  var box = plan.changed ? h("input", { type: "checkbox" }) : null;
  var body = h("div", null, [
    lead ? h("p", { text: lead }) : null,
    h("p", { text: plan.text }),
    box ? h("label.check", null, [box, plan.changedText]) : null,
    h("p.small.dim", { text: "Only files TeamCraft copied are touched; other files in these folders stay. Get no longer copies archived items." })
  ]);
  dialog(localDeleteTitle(items), body, [
    { label: "Cancel", onClick: function (dl) { dl.close(); } },
    { label: "Delete locally", danger: true, submit: true, onClick: function (dl) {
      dl.close();
      queueLocalDelete(items, !!(box && box.checked));
    } }
  ], { inputs: [["items", String(plan.items.length)], ["changed", String(plan.changed)]] });
}

// ---------------------------------------------------------------- the prompt (#652)

/** The prompt about archived items that are still on this computer: what it
 *  remembers (archive-rules.js archivedPromptStep), its timer, and when a
 *  key was pressed last. */
var localPrompt = { memo: initialArchivedPrompt(), timer: 0, keyAt: 0 };
/** When the app looks first and how often then, how old the scan it goes by
 *  may get, and how long a key press counts as typing. */
var PROMPT_START_MS = 10 * 1000, PROMPT_TICK_MS = 60 * 1000, PROMPT_SCAN_MS = 10 * 60 * 1000, PROMPT_TYPING_MS = 5000;

/** Starts the prompt for the user who signed in (shell.js enterShell); the
 *  other questions of the start come first. It does not depend on *Watch
 *  the working folder*. */
export function startArchivedPrompt() {
  localPrompt.memo = initialArchivedPrompt();
  if (!localPrompt.timer) {
    localPrompt.timer = setInterval(localPromptTick, PROMPT_TICK_MS);
    document.addEventListener("keydown", function () { localPrompt.keyAt = Date.now(); }, true);
  }
  setTimeout(localPromptTick, PROMPT_START_MS);
}

/** What keeps the prompt from opening now: another dialog, a task or a
 *  transfer that works on the folder, a user who is typing. */
function localPromptBlocked() {
  return {
    dialogOpen: $("dialog-root").children.length > 0,
    busy: tasksBusy() || (state.transfers || 0) > 0,
    typing: Date.now() - localPrompt.keyAt < PROMPT_TYPING_MS
  };
}

/** Whether somebody is signed in. Not after a sign-in that expired (core.js
 *  call): the connect screen is up then, and no question belongs on it. */
function localPromptUser() {
  return !!(state.me && state.session && state.session.signed_in);
}

function localPromptTick() {
  var blocked = localPromptBlocked();
  if (!localPromptUser() || blocked.dialogOpen || blocked.busy || blocked.typing) return; // the next tick looks again
  var last = state.archivedLocal, now = Date.now();
  if (last && now - last.at < PROMPT_SCAN_MS && !archivedPromptStep(localPrompt.memo, last.scan, now, null).ask) return;
  // time to ask, or time to look again: never by an old scan
  scanArchivedLocal(false).then(function (found) {
    if (!found || !localPromptUser()) return;
    if (found !== last) redrawArchiveWorklist();
    var step = archivedPromptStep(localPrompt.memo, found.scan, Date.now(), localPromptBlocked());
    localPrompt.memo = step.memo;
    if (step.ask) askArchivedLocal(step.items);
  }).catch(function () { /* the server cannot be asked: the next tick */ });
}

/** Asks to delete the archived items that are still on this computer.
 *  *Delete all* is *Delete locally* for all of them, *Review…* shows them in
 *  the worklist; *Later*, Escape and a click beside the dialog leave them
 *  until the next occasion. */
function askArchivedLocal(items) {
  var user = state.me.id, plan = deletePlan(items), text = archivedPromptText(items);
  var box = plan.changed ? h("input", { type: "checkbox" }) : null;
  var body = h("div", null, [
    h("p", { text: text.lead }),
    h("ul.small", null, text.rows.map(function (r) {
      return h("li", null, [h("span.mono", { text: r.item }), h("span.dim", { text: (r.project ? " " + r.project : "") + " – " + r.summary })]);
    }).concat([text.more ? h("li.dim", { text: text.more }) : null])),
    h("p", { text: plan.text }),
    box ? h("label.check", null, [box, plan.changedText]) : null,
    h("p.small.dim", { text: "Only files TeamCraft copied are touched; other files in these folders stay. “Later” asks again in 4 hours, after the next start and when another item is archived." })
  ]);
  var dl = dialog(text.title, body, [
    { label: "Later", onClick: function (d) { d.close(); } },
    { label: "Review…", onClick: function (d) { d.close(); reviewArchivedLocal(); } },
    // no submit button: nothing deletes by default
    { label: "Delete all", danger: true, onClick: function (d) {
      d.close();
      if (state.me && state.me.id === user) queueLocalDelete(items, !!(box && box.checked));
    } }
  ], {
    inputs: [["items", String(plan.items.length)], ["changed", String(plan.changed)]],
    onClose: function () { localPrompt.memo = archivedPromptClosed(localPrompt.memo, Date.now()); }
  });
  dl.form.querySelector(".dialog-actions button").focus(); // *Later*
}

/** The worklist with the section of the archived items in view, once it is
 *  drawn. */
function reviewArchivedLocal() {
  var tries = 0;
  selectView("worklist");
  (function show() {
    if (state.view !== "worklist") return;
    var section = document.querySelector("#navigator .archived-section");
    if (section) section.scrollIntoView({ block: "start" });
    else if (++tries < 50) setTimeout(show, 100);
  })();
}

// ---------------------------------------------------------------- worklist sections

/** The archive's worklist sections (older servers: none). `add(title, n,
 *  fill)` is the worklist's section maker (navigator.js drawWorklist). */
export function addArchiveSections(w, add) {
  var scan = state.archivedLocal ? state.archivedLocal.scan : null;
  var c = archiveCounts(w, scan);
  if (c.supported && (c.decide || decidesRequests(state.me))) {
    add("Trash requests to decide", c.decide, function (box) {
      box.appendChild(sectionTitle("Trash requests to decide", c.decide));
      box.appendChild(c.decide ? h("ul.tree", null, w.archive_requests_to_decide.map(decideNode))
        : h("p.empty", { text: "No trash requests wait for you. When a CAD editor of a group you manage sends an item to the trash, it shows up here in red." }));
    });
  }
  if (c.supported && c.mine) {
    add("My trash requests", c.mine, function (box) {
      box.appendChild(sectionTitle("My trash requests", c.mine));
      box.appendChild(h("ul.tree", null, w.my_archive_requests.map(myRequestNode)));
    });
  }
  if (c.local) {
    var items = scan.items;
    add("Archived, still on this computer", c.local, function (box) {
      box.classList.add("archived-section"); // *Review…* of the prompt
      box.appendChild(sectionTitle("Archived, still on this computer", c.local));
      var suggested = items.filter(suggestDelete);
      if (suggested.length > 1) {
        box.appendChild(h("div.row.archived-tools", null, [archiveTextButton("trash", "Delete all locally",
          "Delete locally: the unchanged files of the " + suggested.length + " archived items that nothing else uses – changed files only with your OK",
          function () { deleteLocalDialog(suggested); }, { danger: true })]));
      }
      if (scan.truncated) box.appendChild(h("p.small.dim", { text: "Only the first " + items.length + " of " + scan.tracked + " items in the working folder were looked up." }));
      box.appendChild(h("ul.tree", null, items.map(archivedLocalNode)));
    });
  }
}

/** A trash request to decide, in red: the item, who sent it and when, and
 *  the icon buttons *Archive* and *Keep* (their tooltips say what they do). */
function decideNode(r) {
  var dec = decision(r);
  var who = requesterName(r, state.me.id);
  var title = r.item_number + " " + r.name + " – sent to the trash by " + who + " " + fmtDate(r.requested_at) +
    (r.reason ? ": “" + r.reason + "”" : "") + (dec.usedLine ? " " + dec.usedLine : "") + (dec.blocked ? " " + dec.blocked : "");
  return h("li", null, h("div.node.trash-row.trash-request", rowKeys({
    title: title, "data-item": r.item_number, on: { click: function () { openRevision(r.item_number, r.latest_code); } }
  }), [
    h("span.ico", { role: "img", "aria-label": "Trash request", title: "Trash request – asked to go to the archive" }, svgIcon(ICONS.trash)),
    h("span.label", null, [h("span.mono", { text: r.item_number }), " ", r.name]),
    h("span.trash-sub", null, [
      h("span.trash-who.small.dim", { text: "by " + who + " · " + fmtDate(r.requested_at) + (r.reason ? " · " + r.reason : "") }),
      h("span.row", null, [
        r.used_in ? h("span.trash-mark", { role: "img", "aria-label": dec.usedLine, title: dec.usedLine + " Archiving it needs your confirmation." }, svgIcon(ICONS.warning)) : null,
        archiveIconButton("archive", "Archive " + r.item_number,
          dec.canArchive ? "Archive: move " + r.item_number + " to the archive (approves the request" + (who === "you" ? "" : " of " + who) + ")" : "Archive – not now: " + dec.blocked,
          function () { decideDialog(r, true); }, { danger: true, disabled: !dec.canArchive }),
        archiveIconButton("undo", "Keep " + r.item_number,
          "Keep: " + r.item_number + " stays in the group (closes the request" + (who === "you" ? "" : "; " + who + " is told") + ")",
          function () { decideDialog(r, false); })
      ])
    ])
  ]));
}

/** One of the user's own open trash requests, with *Withdraw*. */
function myRequestNode(r) {
  return h("li", null, h("div.node.trash-row", rowKeys({
    title: "You sent " + r.item_number + " to the trash " + fmtDate(r.requested_at) + (r.reason ? ": “" + r.reason + "”" : "") + " – a manager of the group decides",
    "data-item": r.item_number, on: { click: function () { openRevision(r.item_number, r.latest_code); } }
  }), [
    h("span.ico", { role: "img", "aria-label": "Trash request", title: "Your trash request – waiting for a manager" }, svgIcon(ICONS.trash)),
    h("span.label", null, [h("span.mono", { text: r.item_number }), " ", r.name]),
    h("span.trash-sub", null, [
      h("span.trash-who.small.dim", { text: "sent " + fmtDate(r.requested_at) + (r.project_code ? " · " + r.project_code : "") }),
      h("span.row", null, [archiveIconButton("undo", "Withdraw the trash request for " + r.item_number,
        "Withdraw: take your trash request for " + r.item_number + " back", function () { withdrawRequest(r); })])
    ])
  ]));
}

/** An archived item with files in the working folder: how many, changed or
 *  not, and the icon buttons *Show in folder* and *Delete locally*. */
function archivedLocalNode(it) {
  var code = latestCode(it.files);
  var summary = localSummary(it);
  return h("li", null, h("div.node.trash-row.archived-local", rowKeys({
    title: it.item + " is in the archive since " + fmtDate(it.archived_at) + (it.archived_by_name ? " (" + it.archived_by_name + ")" : "") + " – " + summary,
    "data-item": it.item, on: { click: function () { if (code) openRevision(it.item, code); } }
  }), [
    h("span.ico", { role: "img", "aria-label": "Archived", title: "In the archive – Get no longer copies it" }, svgIcon(ICONS.archive)),
    h("span.label", null, [h("span.mono", { text: it.item }), it.project ? h("span.dim", { text: " " + it.project }) : null]),
    h("span.trash-sub", null, [
      h("span.trash-who.small.dim", { text: summary }),
      h("span.row", null, [
        it.used_in ? h("span.trash-mark", { role: "img", "aria-label": "Still used", title: "Still used by " + it.used_in + " item(s) that are not archived – their assemblies may need these files" }, svgIcon(ICONS.warning)) : null,
        archiveIconButton("folder", "Show " + it.item + " in the folder", "Show in folder: open the folder of " + it.item + " in the working folder", function () {
          call("workspace_open", { project: it.project || null, item: it.item, code: code || null, file: null })
            .catch(function (e) { toast(errorText(e), "error"); });
        }),
        archiveIconButton("trash", "Delete " + it.item + " locally",
          "Delete locally: delete the unchanged files of " + it.item + " from this computer – changed files only with your OK, never deleted",
          function () { deleteLocalDialog([it]); }, { danger: true })
      ])
    ])
  ]));
}
