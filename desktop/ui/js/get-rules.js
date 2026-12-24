// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – pure rules of a Get: whether the files it copied into
// the working folder are complete enough to open the main CAD file.
// No imports and no DOM: scripts/desktop-get-rules.test.mjs tests it with
// plain Node.js. Used by revision.js (Check out and open), group-sync.js
// (the tally and result of Get project groups) and workspace.js
// (opening a CAD file of the Files or Workspace tab; the files at a check-in
// that no Get put there).

/**
 * Why a Get or check-out (`workspace::Downloaded`) left the working folder
 * too incomplete to open a file in the CAD program (#348), or null when the
 * file can be opened:
 *
 * * the Get was stopped (Cancel next to the progress bar) – the assembly
 *   would open without the parts that were still to come;
 * * files could not be copied (`failed`).
 *
 * Kept local changes, name clashes and references missing in the vault do
 * not stop the opening: those files are local (or never were in the vault),
 * and the Get's report lists them.
 */
export function incompleteGet(r) {
  if (!r) return null;
  if (r.cancelled) return "the Get was stopped before every file was in the working folder";
  var failed = (r.failed || []).length;
  if (failed) return failed === 1 ? "1 file could not be copied" : failed + " files could not be copied";
  return null;
}

/**
 * The files (`workspace::LocalFile`) that differ from the server and were not
 * put there by TeamCraft: copied in by hand, left from an older installation,
 * or in the way when a file moved on the server. Their base is unknown, so the
 * server cannot refuse a check-in that replaces a newer version.
 */
export function unknownCopies(files) {
  return (files || []).filter(function (f) { return f.state === "modified" && f.server_version && !f.base_version; });
}

/** The note in the check-in dialog for `files` (unknownCopies), or null. */
export function unknownCopiesText(files) {
  if (!files.length) return null;
  return "Not copied here by TeamCraft: " + files.map(function (f) { return f.name; }).join(", ") +
    ". TeamCraft cannot tell which version " + (files.length === 1 ? "it is" : "they are") + " based on. A check-in replaces " +
    files.map(function (f) { return "v" + f.server_version + (files.length === 1 ? "" : " of " + f.name); }).join(", ") +
    " on the server without a conflict check – compare first.";
}

/** The note when a file is not opened because of `why` (incompleteGet). */
export function notOpenedText(filename, why) {
  return filename + " was not opened: " + why + ". Get the files again, then open it.";
}

/**
 * The counts of a Get or check-out (`workspace::Downloaded`) worth naming,
 * in order: "Stopped", "3 file(s) copied", "2 up to date" … – the toast and
 * the result dialog of a Get (workspace.js reportDownload) and its line in
 * the task list (downloadSummary).
 */
export function downloadParts(r) {
  var parts = [];
  if (!r) return parts;
  var len = function (list) { return (list || []).length; };
  if (r.cancelled) parts.push("Stopped");
  if (len(r.downloaded)) parts.push(len(r.downloaded) + " file(s) copied");
  // #593: copies left at their old place by a move on the server
  if (len(r.moved)) parts.push(len(r.moved) + " file(s) moved to their new place");
  if (r.up_to_date) parts.push(r.up_to_date + " up to date");
  if (len(r.kept)) parts.push(len(r.kept) + " locally modified file(s) kept");
  if (len(r.clashes)) parts.push(len(r.clashes) + " name clash(es)");
  if (len(r.failed)) parts.push(len(r.failed) + " failed");
  if (r.restricted_lines) parts.push(r.restricted_lines + " restricted line(s) skipped – items of project groups you are not a member of");
  return parts;
}

/** The result line of a Get in the task list: its counts, or that the working folder is up to date. */
export function downloadSummary(r) {
  var parts = downloadParts(r);
  return parts.length ? parts.join(" · ") : "The working folder is up to date";
}

/** The result line of a check-out: the backend's sentence, else the counts of its Get. */
export function checkoutSummary(r) {
  return r && r.summary ? r.summary : downloadSummary(r);
}

/**
 * The end of *Get project groups* (#449), from its tally `done` = `{ items,
 * files, kept, skipped, clashes, errors: [text] }` (see addDownload), whether
 * it was `stopped` and the group codes: `{ outcome, title, lines, problems }`.
 * `outcome` is "done" (everything copied), "problems" (finished, but some
 * items failed or clashed) or "stopped"; `lines` are the counts worth
 * naming, `problems` the problem texts (all of them – the dialog lists them;
 * each name clash is one of them, so it is not counted again in `lines`).
 */
export function groupsGetResult(done, stopped, codes) {
  var n = function (k, one, many) { return k + " " + (k === 1 ? one : many); };
  var errors = done.errors || [];
  var where = (codes || []).join(", ");
  var outcome = stopped ? "stopped" : errors.length ? "problems" : "done";
  var title = outcome === "stopped" ? "Stopped – the working folder has only part of " + where
    : outcome === "problems" ? "Finished with problems: " + where
    : !done.items && done.skipped ? "Nothing to get: no item in " + where + " has a released revision"
    : "Done: " + where + (codes && codes.length === 1 ? " is" : " are") + " in your working folder";
  // "up to date" only when the items it got really were unchanged – not when
  // nothing was got, something failed or the Get was stopped
  var upToDate = !done.files && done.items > 0 && !stopped && !errors.length;
  var lines = [n(done.items, "item", "items") + " got, " + n(done.files, "file", "files") + " copied" +
    (upToDate ? " (everything was up to date)" : "")];
  if (done.kept) lines.push(n(done.kept, "locally modified file", "locally modified files") + " kept");
  if (done.skipped) lines.push(n(done.skipped, "item", "items") + " without a released revision skipped");
  if (done.clashes) lines.push((done.clashes === 1 ? "The name clash is" : "The name clashes are") + " listed below – nothing was overwritten");
  return { outcome: outcome, title: title, lines: lines, problems: errors.slice() };
}

/**
 * Adds the result `r` of one `workspace_download` of item `itemNumber` to the
 * tally `done` of *Get project groups*: the counts, and every failed file and
 * name clash as a problem ("<item>: <reason>", "<path>: <file> – taken by
 * <item>"). Returns true when the download was cancelled (the Get stops).
 */
export function addDownload(done, itemNumber, r) {
  var clashes = r.clashes || [];
  done.items++;
  done.files += (r.downloaded || []).length;
  done.kept += (r.kept || []).length;
  done.clashes += clashes.length;
  (r.failed || []).forEach(function (t) { done.errors.push(itemNumber + ": " + t); });
  clashes.forEach(function (c) { done.errors.push(c.path + ": " + c.file + " – taken by " + c.with); });
  return !!r.cancelled;
}

/**
 * Whether a finished *Get project groups* copied its groups completely, so
 * that the first-start wizard skips them: not stopped, no failed item or
 * name clash, and the rule *Latest revision* (`rule` as taken at the start).
 */
export function rememberGroups(done, stopped, rule) {
  return !stopped && !(done.errors || []).length && !done.clashes && rule === "latest";
}

/**
 * The stored list of got groups `previous` (as read from storage: anything
 * that is not an array counts as empty) with `codes` added – strings only,
 * no duplicates, order kept, the last 200.
 */
export function mergeGotGroups(previous, codes) {
  var out = [];
  (Array.isArray(previous) ? previous : []).concat(Array.isArray(codes) ? codes : []).forEach(function (c) {
    if (typeof c === "string" && out.indexOf(c) === -1) out.push(c);
  });
  return out.slice(-200);
}

/** "1 file", "3 files". */
/**
 * Every entry of a list the server gives in pages: `load(offset)` asks for the
 * page from `offset` on and resolves with `{ items, total }`.
 */
export function allPages(load) {
  var all = [];
  function next() {
    return load(all.length).then(function (r) {
      all = all.concat(r.items);
      return r.items.length && all.length < r.total ? next() : all;
    });
  }
  return next();
}

function sizeCount(n, one, many) { return n + " " + (n === 1 ? one : many); }

/**
 * The line of *Get project groups* about what the ticked groups hold, before
 * the Get starts (#422). `sizes` are the answers of `GET
 * /projects/{code}/size` of the ticked groups – `null` while one is still
 * being counted, `false` when the server cannot tell (older than the route);
 * `rule` is "latest" or "released"; `fmtSize` formats a number of bytes.
 * Empty for no ticked group or a server that cannot tell.
 */
export function getSizeText(sizes, rule, fmtSize) {
  if (!sizes || !sizes.length || sizes.some(function (s) { return s === false; })) return "";
  if (sizes.some(function (s) { return !s; })) return "Counting the files of the chosen groups …";
  function sum(key) { return sizes.reduce(function (n, s) { return n + (Number(s[key]) || 0); }, 0); }
  var items = sum("items");
  if (!items) return sizes.length === 1 ? "The chosen group has no items yet." : "The chosen groups have no items yet.";
  var released = rule === "released";
  var withRelease = sum("released_items");
  var text = "Up to " + fmtSize(sum(released ? "released_bytes" : "latest_bytes")) + ": " +
    sizeCount(sum(released ? "released_files" : "latest_files"), "file", "files") + " of " +
    (released ? sizeCount(withRelease, "released item", "released items") : sizeCount(items, "item", "items"));
  var skipped = items - withRelease;
  if (released && skipped > 0) text += " (" + sizeCount(skipped, "item", "items") + " without a release " + (skipped === 1 ? "is" : "are") + " skipped)";
  return text + " – files already up to date on this computer are skipped.";
}
