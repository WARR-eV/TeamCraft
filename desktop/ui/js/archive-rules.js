// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – the CAD archive's pure rules: what the red trash
// button of a revision does and says, what the archived items still on this
// computer are and what *Delete locally* does with them, when the app asks
// about them by itself, and what the worklist counts. No DOM, no imports: scripts/desktop-archive-rules.test.mjs
// tests it with plain Node.js; js/archive.js draws it.

/** Every tooltip of the trash button starts with these words (the user's
 *  name for the action). */
export var TRASH_LABEL = "Send to trash";

function pluralText(n, one, many) {
  return n + " " + (n === 1 ? one : many);
}

/**
 * The red trash button of a revision toolbar, from the item's archive state
 * (`GET /items/{n}/archive`; null: a server without the archive – no
 * button). `ctx`: { number, me (user id), group (code or ""), date (formats a
 * timestamp) }.
 * Returns { show, disabled, action ("archive" | "request" | null), title }.
 */
export function trashButton(info, ctx) {
  if (!info) return { show: false, disabled: true, action: null, title: "" };
  var date = ctx.date || String;
  var group = ctx.group ? "project group " + ctx.group : "the project group";
  var blockers = info.blockers || [];
  if (info.archived_at) {
    return { show: true, disabled: true, action: null,
      title: TRASH_LABEL + " – " + ctx.number + " is in the archive already" +
        (info.can_decide ? " (Restore is in the notice below the title)" : "") };
  }
  if (info.trash_action === "refuse") {
    return { show: true, disabled: true, action: null,
      title: TRASH_LABEL + " – only CAD editors of " + group + " can send its items to the trash" };
  }
  var req = info.request;
  if (info.trash_action === "archive") {
    if (blockers.length) {
      return { show: true, disabled: true, action: "archive", title: TRASH_LABEL + " – not now: " + blockers.join(" ") };
    }
    return { show: true, disabled: false, action: "archive",
      title: TRASH_LABEL + ": moves " + ctx.number + " to the archive at once (you manage " + group + ")" +
        (req ? " and approves the trash request of " + requesterName(req, ctx.me) : "") };
  }
  if (req) {
    return { show: true, disabled: true, action: null,
      title: TRASH_LABEL + " – " + (req.requested_by === ctx.me ? "you" : req.requested_by_name) +
        " sent it to the trash on " + date(req.requested_at) + "; a manager of " + group + " decides" };
  }
  return { show: true, disabled: false, action: "request",
    title: TRASH_LABEL + ": a manager of " + group + " decides whether " + ctx.number + " goes to the archive" };
}

/** "you" for the user's own request, else the requester's name (marked
 *  when the account is deactivated). */
export function requesterName(req, me) {
  if (req.requested_by === me) return "you";
  return req.requested_by_name + (req.requester_active === false ? " (deactivated)" : "");
}

/** The sentence about the items that still use it: "Still used by
 *  ASM-1, ASM-2 and 3 more." – or "" when nothing uses it. */
export function usedText(names, total) {
  names = names || [];
  if (!total) return "";
  var named = names.length ? ": " + names.join(", ") + (total > names.length ? " and " + (total - names.length) + " more" : "") : "";
  return "Still used by " + pluralText(total, "item", "items") + " that " + (total === 1 ? "is" : "are") + " not archived" + named + ".";
}

/**
 * What a trash request needs before *Archive*: `checked_out` and blockers
 * stop it; `used` items need the confirmation (confirm_used).
 * `r`: a row of `archive_requests_to_decide` (worklist).
 */
export function decision(r) {
  var blocked = r.checked_out ? "Checked out (" + r.checked_out + ") – it is checked in or the check-out is released first" : "";
  return {
    canArchive: !blocked,
    blocked: blocked,
    needsConfirm: (r.used_in || 0) > 0,
    usedLine: r.used_in ? "Still used by " + pluralText(r.used_in, "item", "items") + "." : ""
  };
}

/** The latest revision code among the files of an archived local item (to
 *  open it), by the server's order: longer codes come later (Z < AA). */
export function latestCode(files) {
  var best = "";
  (files || []).forEach(function (f) {
    var c = String(f.revision || "");
    if (!best || c.length > best.length || (c.length === best.length && c > best)) best = c;
  });
  return best;
}

/**
 * The counts of an archived item's tracked files (archived_local_scan):
 * present (on disk), unchanged, changed (modified or not compared),
 * missing (gone, only the record is left), writable (still marked as
 * checked out by the user).
 */
export function localCounts(item) {
  var c = { present: 0, unchanged: 0, changed: 0, missing: 0, writable: 0, total: 0 };
  (item.files || []).forEach(function (f) {
    c.total++;
    if (f.state === "missing") { c.missing++; return; }
    c.present++;
    if (f.state === "unchanged") c.unchanged++; else c.changed++;
    if (f.checked_out) c.writable++;
  });
  return c;
}

/** The worklist line of an archived item still on this computer. */
export function localSummary(item) {
  var c = localCounts(item);
  var parts = [c.present ? pluralText(c.present, "file here", "files here") : "only the record of removed files"];
  if (c.changed) parts.push(pluralText(c.changed, "changed", "changed"));
  if (item.used_in) parts.push("still used by " + pluralText(item.used_in, "item", "items"));
  return parts.join(" · ");
}

/** Whether an archived item is a suggestion to act on (counted on the
 *  rail): not when items that are not archived still use it – a structure
 *  Get copies it for them, deleting it would break them here. */
export function suggestDelete(item) {
  return !item.used_in;
}

/**
 * What *Delete locally* does with `items` (archived_local_scan rows):
 * { del, changed, missing, used (items still used), items, text, changedText }
 * – `text` the question, `changedText` the label of the box that also moves
 * the changed files aside ("" when there are none).
 */
export function deletePlan(items) {
  var plan = { del: 0, changed: 0, missing: 0, used: [], items: [] };
  items.forEach(function (it) {
    var c = localCounts(it);
    plan.del += c.unchanged;
    plan.changed += c.changed;
    plan.missing += c.missing;
    plan.items.push(it.item);
    if (it.used_in) plan.used.push(it.item);
  });
  var names = plan.items.length <= 3 ? plan.items.join(", ") : plan.items.slice(0, 3).join(", ") + " and " + (plan.items.length - 3) + " more";
  var lines = [];
  if (plan.del) lines.push("Deletes " + pluralText(plan.del, "unchanged file", "unchanged files") + " of " + names + " from this computer – they are copies of the server version, nothing is lost.");
  if (plan.missing) lines.push((plan.del ? "Forgets " : "Forgets the record of ") + pluralText(plan.missing, "file that is", "files that are") + " already gone.");
  if (plan.changed) lines.push(pluralText(plan.changed, "file was", "files were") + " changed on this computer (or could not be compared): never deleted – kept, or moved to .teamcraft/recovered if you tick the box.");
  if (plan.used.length) lines.push("Careful: " + plan.used.join(", ") + (plan.used.length === 1 ? " is" : " are") + " still used by items that are not archived – their assemblies may not open here without it.");
  plan.text = lines.join(" ");
  plan.changedText = plan.changed ? "Also move my " + pluralText(plan.changed, "changed file", "changed files") + " to .teamcraft/recovered (never deleted)" : "";
  return plan;
}

// ------------------------------------------------ the prompt (#652)
//
// Local copies of archived items lead to mixed versions, so the app asks to
// delete them – every role, again and again while some are left: after a
// start, when another item is archived, and every ARCHIVED_PROMPT_MS.

/** How long the prompt stays away after it was closed. */
export var ARCHIVED_PROMPT_MS = 4 * 60 * 60 * 1000;

/** Items the prompt names; the rest is a number. */
var PROMPT_ROWS = 6;

/** The archived items the prompt is about: files of them are here, and no
 *  item that is not archived uses them (suggestDelete). */
export function archivedPromptItems(scan) {
  if (!scan || !scan.supported) return [];
  return (scan.items || []).filter(function (it) { return suggestDelete(it) && localCounts(it).present > 0; });
}

/** What the prompt remembers: when it was closed last (`askedAt`, null: not
 *  asked since the start) and the items the user was asked about (`known`). */
export function initialArchivedPrompt() {
  return { askedAt: null, known: {} };
}

/** An item restored and archived again is a new one. */
function promptKey(it) {
  return String(it.item).toLowerCase() + "@" + (it.archived_at || "");
}

function promptMemo(askedAt, known, items) {
  var all = Object.assign({}, known);
  items.forEach(function (it) { all[promptKey(it)] = true; });
  return { askedAt: askedAt, known: all };
}

/**
 * Whether to ask now. `memo`: initialArchivedPrompt() or what the last call
 * returned; `scan`: archived_local_scan; `ctx`: { dialogOpen, busy, typing }
 * – another dialog is open, a task works on the folder, or the user is
 * typing: not now, the next call asks.
 * Returns { memo, ask (null | "start" | "new" | "interval"), items }.
 */
export function archivedPromptStep(memo, scan, now, ctx) {
  // an older server, or no answer: nothing is known, nothing is forgotten
  if (!scan || !scan.supported) return { memo: memo, ask: null, items: [] };
  var items = archivedPromptItems(scan);
  var seen = items.filter(function (it) { return memo.known[promptKey(it)]; });
  // the clock was set back: the interval starts again
  var askedAt = memo.askedAt !== null && memo.askedAt > now ? now : memo.askedAt;
  var ask = !items.length ? null
    : askedAt === null ? "start"
    : seen.length < items.length ? "new"
    : now - askedAt >= ARCHIVED_PROMPT_MS ? "interval" : null;
  if (ask && ctx && (ctx.dialogOpen || ctx.busy || ctx.typing)) ask = null;
  // items that are gone are forgotten
  return { memo: ask ? promptMemo(now, {}, items) : promptMemo(askedAt, {}, seen), ask: ask, items: items };
}

/** The user was asked about `items` right after archiving them: the prompt
 *  does not repeat it at once. */
export function archivedPromptTold(memo, items, now) {
  return promptMemo(memo.askedAt === null ? now : memo.askedAt, memo.known, items);
}

/** The prompt was closed, whatever the answer: it stays away from then on,
 *  however long it was open. */
export function archivedPromptClosed(memo, now) {
  return promptMemo(now, memo.known, []);
}

/** What the prompt shows for `items` (archivedPromptItems):
 *  { title, lead, rows: [{ item, project, summary }], more }. */
export function archivedPromptText(items) {
  var files = 0, changed = 0;
  items.forEach(function (it) {
    var c = localCounts(it);
    files += c.present;
    changed += c.changed;
  });
  var one = items.length === 1;
  var rest = items.length - PROMPT_ROWS;
  return {
    title: one ? items[0].item + " is archived, but still on this computer" : items.length + " archived items are still on this computer",
    lead: pluralText(files, "file", "files") + " of " + (one ? items[0].item : items.length + " archived items") + (files === 1 ? " is" : " are") +
      " in your working folder" + (changed ? ", " + changed + " of them changed here or not compared" : "") +
      ". Get no longer copies archived items; delete the old copies so that nobody goes on working with them.",
    rows: items.slice(0, PROMPT_ROWS).map(function (it) { return { item: it.item, project: it.project || "", summary: localSummary(it) }; }),
    more: rest > 0 ? "and " + rest + " more" : ""
  };
}

/**
 * What the worklist adds for the archive (older servers: nothing):
 * the trash requests to decide, the user's own open requests, and the
 * archived items still on this computer that are suggestions.
 * `w`: GET /worklist; `scan`: archived_local_scan or null.
 */
export function archiveCounts(w, scan) {
  var decide = (w && w.archive_requests_to_decide) || [];
  var mine = (w && w.my_archive_requests) || [];
  var local = scan && scan.supported ? scan.items || [] : [];
  return {
    decide: decide.length,
    mine: mine.length,
    local: local.length,
    suggested: local.filter(suggestDelete).length,
    supported: !!(w && w.archive_requests_to_decide)
  };
}

/** Whether the user decides trash requests anywhere: administrators and
 *  managers of a project group (the worklist keeps an empty section for them). */
export function decidesRequests(me) {
  return !!me && (me.role === "admin" || (me.managed_projects || []).length > 0);
}

/** A revision's toolbar action blocked because the item is archived: the
 *  tooltip, or null when it is not archived. */
export function archivedBlock(item) {
  if (!item || !item.archived_at) return null;
  return item.number + " is archived and cannot be changed – a manager of its project group can restore it";
}
