// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – Whole project groups locally.
// Part of the desktop UI (ES modules, no build step; js/main.js starts it).

import { api, call, dialog, enc, errorText, field, h, state, toast } from "./core.js";
import { fmtSize, label } from "/static/shared/js/format.js";
import { addDownload, getSizeText, groupsGetResult, mergeGotGroups, rememberGroups } from "./get-rules.js";
import { freshProjects, rescanLocalChanges } from "./shell.js";
import { cancelTask, queueTask, whenTasksIdle } from "./tasks.js";
import { ALL_SCOPE, isAbort } from "./task-rules.js";

// ------------------------------------------- whole project groups locally

/** Every item of a project group (all pages of the item list). */
export function projectItems(code) {
  var all = [];
  function page(offset) {
    return api("GET", "/items?project=" + enc(code) + "&limit=200&offset=" + offset).then(function (r) {
      all = all.concat(r.items);
      return r.items.length && all.length < r.total ? page(all.length) : all;
    });
  }
  return page(0);
}

/** Key of the groups fetched with *Get project groups* into this working
 *  folder (per folder: each connection has its own). */
function gotGroupsKey() {
  return "teamcraft.got-groups:" + String(state.session && state.session.workspace_dir || "");
}

/** Codes of the project groups a finished *Get project groups* copied into
 *  the current working folder on this computer – the first-start wizard
 *  (onboarding.js) takes their working folder as chosen and starts with a
 *  group already on disk. Only a convenience: an
 *  empty answer (private window, cleared storage) just shows the step. */
export function gotGroups() {
  try {
    return mergeGotGroups(JSON.parse(window.localStorage.getItem(gotGroupsKey()) || "[]"), []);
  } catch (e) { return []; }
}

/** Remembers the groups of a Get that ran to its end without a problem
 *  (get-rules.js rememberGroups: not stopped, no failed item or name clash,
 *  rule *Latest revision*). */
export function rememberGotGroups(list) {
  var all = mergeGotGroups(gotGroups(), list);
  try { window.localStorage.setItem(gotGroupsKey(), JSON.stringify(all)); } catch (e) { /* storage blocked: the step shows again */ }
}

/** For new team members or a fresh computer: copies the files of every item
 * of the chosen project groups into the workspace, one folder per group.
 * `opts.project` (a group code) ticks only that group – the *Get…* of an
 * empty state starts with the active group (#423); without it, the groups
 * the user is a member of are ticked. */
export function getProjectsDialog(opts) {
  freshProjects().then(function () { openGetProjectsDialog(opts); });
}

export function openGetProjectsDialog(opts) {
  var preselect = opts && opts.project;
  function member(p) { return state.me.projects.indexOf(p.id) !== -1; }
  function ticked(p) { return preselect ? p.code === preselect : member(p); }
  var groups = state.projects.filter(function (p) { return p.active; }).sort(function (a, b) {
    return (member(b) - member(a)) || a.code.localeCompare(b.code);
  });
  var boxes = groups.map(function (p) {
    return { code: p.code, input: h("input", { type: "checkbox", checked: ticked(p) }), label: p.code + " – " + p.name + (member(p) ? " (member)" : "") };
  });
  // Latest first (#355): in a team that releases only before manufacturing,
  // most items are still in work – "released" would leave the working folder
  // almost empty and assemblies without their parts.
  var rule = h("select", null, [
    h("option", { value: "latest", text: "Latest revision, also in work" }),
    h("option", { value: "released", text: "Latest released revision – items without a release are skipped" })
  ]);
  var bar = h("progress.hidden", { max: "1", value: "0" });
  var report = h("p.small", { role: "status" });
  // what the ticked groups hold, before the Get starts (#422)
  var sizeLine = h("p.small.muted.get-size", { "aria-live": "polite" });
  var stop = false, running = false, finished = false;
  var content = h("div.stack", null, [
    h("p", { text: "Copies the files of every item of the chosen project groups into your working folder – one folder per group with the folder structure of the files: " +
      state.session.workspace_dir + "/<group>/<folder>/<file>. Unchanged files are skipped, files you changed locally are kept, " +
      "two items with the same folder and file name are reported (never overwritten). Files you have not checked out are read-only." }),
    groups.length ? h("div.stack", null, boxes.map(function (b) { return h("label.check", null, [b.input, b.label]); }))
      : h("p.empty", { text: "There are no project groups yet." }),
    field("Revision", rule),
    sizeLine,
    bar, report
  ]);
  // each group is counted once per dialog (GET /projects/{code}/size):
  // null while it is counted, false when the server cannot tell (older)
  var sizes = {};
  function showSize() {
    if (running || finished) return;
    var codes = boxes.filter(function (b) { return b.input.checked; }).map(function (b) { return b.code; });
    codes.forEach(function (code) {
      if (code in sizes) return;
      sizes[code] = null;
      api("GET", "/projects/" + enc(code) + "/size").then(function (s) { sizes[code] = s; }, function () { sizes[code] = false; }).then(showSize);
    });
    sizeLine.textContent = getSizeText(codes.map(function (code) { return sizes[code]; }), rule.value, fmtSize);
  }
  boxes.forEach(function (b) { b.input.addEventListener("change", showSize); });
  rule.addEventListener("change", showSize);
  showSize();
  // the Get is a task of the list (tasks.js, get lane): the dialog shows it
  // in detail and can be closed any time – the Get goes on in the list, the
  // result then comes as a message; *Stop* here or in the list stops it
  var dlg = dialog("Get project groups", content, [
    { label: "Stop", onClick: function (d) {
      if (!running || stop) return;
      stop = true;
      var b = buttons(d);
      b[0].disabled = true;
      b[0].textContent = "Stopping …";
      report.textContent = "Stopping after the file being copied … – Close hides this dialog, the result comes as a message.";
      cancelTask(GROUPS_KEY);
    } },
    { label: "Close", onClick: function (d) { d.close(); } },
    {
      label: "Get files", primary: true, submit: true, onClick: function (d) {
        if (running) return;
        // the result is shown: Enter closes the dialog
        if (finished) { d.close(); return; }
        var codes = boxes.filter(function (b) { return b.input.checked; }).map(function (b) { return b.code; });
        if (!codes.length) { d.fail("Choose at least one project group."); return; }
        // the rule of the whole run: changing the select meanwhile changes nothing
        var ruleValue = rule.value;
        running = true; stop = false;
        d.clear();
        busy(d, true);
        var done = { items: 0, files: 0, kept: 0, skipped: 0, clashes: 0, errors: [] };
        report.textContent = "Waiting for the tasks before it in the list …";
        queueTask({
          title: "Get project groups " + codes.join(", "), key: GROUPS_KEY, scope: ALL_SCOPE,
          // Stop from the list or the status bar: after the file being copied
          cancel: function () { stop = true; call("workspace_cancel").catch(function () {}); },
          describe: function (v) { return groupsGetResult(v.done, v.stopped, codes).title; },
          run: function (ctl) {
            report.textContent = "Listing the items …";
            ctl.progress({ fraction: null, detail: "Listing the items …" });
            return Promise.all(codes.map(function (code) {
              return projectItems(code).then(function (items) { return items.map(function (it) { return { project: code, item: it }; }); });
            })).then(function (lists) {
              var jobs = [].concat.apply([], lists);
              bar.max = Math.max(jobs.length, 1); bar.value = 0; bar.classList.remove("hidden");
              return jobs.reduce(function (chain, job, i) {
                return chain.then(function () {
                  if (stop) return;
                  var code = ruleValue === "released" ? job.item.released_code : job.item.latest_code;
                  var line = "Item " + (i + 1) + " of " + jobs.length + ": " + job.project + " / " + job.item.number;
                  bar.value = i + 1;
                  report.textContent = line;
                  ctl.progress({ fraction: i / jobs.length, detail: line });
                  if (!code) { done.skipped++; return; }
                  return call("workspace_download", { project: job.project, item: job.item.number, code: code }).then(function (r) {
                    if (addDownload(done, job.item.number, r)) stop = true;
                  }, function (err) { done.errors.push(job.item.number + ": " + errorText(err)); });
                });
              }, Promise.resolve());
            }).then(function () { return { done: done, stopped: stop, cancelled: stop }; });
          }
        }).then(function (v) {
          running = false; finished = true;
          // only a complete copy: no problems, no clashes, the latest revision of every item
          if (rememberGroups(v.done, v.stopped, ruleValue)) rememberGotGroups(codes);
          var result = groupsGetResult(v.done, v.stopped, codes);
          showResult(d, content, result);
          // closed meanwhile: the message carries the problems too
          var shown = content.isConnected;
          toast(shown || !result.problems.length ? result.title : result.title + " – " + result.problems.slice(0, 3).join("; ") +
            (result.problems.length > 3 ? " (+" + (result.problems.length - 3) + " more)" : ""), result.outcome === "done" ? null : "error",
            result.outcome === "done" ? undefined : "Getting project groups");
        }, function (err) {
          running = false; stop = false; busy(d, false);
          if (isAbort(err)) {
            // already in the list (another dialog's Get), or removed before it ran
            report.textContent = err.duplicate ? "" : "Removed from the list of tasks before it started – nothing was copied.";
            if (err.duplicate && content.isConnected) d.fail("A Get of project groups is in the list of tasks already – stop it there or wait until it has ended.");
            return;
          }
          if (content.isConnected) d.fail(err);
          else toast(errorText(err), "error", "Getting project groups");
        });
        whenTasksIdle("local-changes", rescanLocalChanges);
      }
    }
  ], { wide: true });
  busy(dlg, false);
}

/** The key of *Get project groups* in the task list: one at a time. */
var GROUPS_KEY = "get-groups";

/** The dialog's buttons: [Stop, Close, Get files]. */
function buttons(d) { return d.form.querySelectorAll(".dialog-actions button"); }

/** While the files are copied, *Stop* is offered, *Get files* waits and the
 *  groups and the rule cannot be changed (the run keeps the ones it started
 *  with); *Close* hides the dialog – the Get goes on in the task list. */
function busy(d, on) {
  var b = buttons(d);
  b[0].classList.toggle("hidden", !on);
  b[0].disabled = false;
  b[0].textContent = "Stop";
  b[2].disabled = on;
  b[2].textContent = on ? "Getting files…" : "Get files";
  d.form.querySelectorAll("select, input").forEach(function (el) { el.disabled = on; });
}

/**
 * The end of the Get as its own step of the dialog (#449): a heading that
 * says whether it is done, the counts, every problem, and *Open working
 * folder* / *Close* in place of *Get files* – a plain status line under the
 * progress bar was easy to miss.
 */
function showResult(d, content, r) {
  var ok = r.outcome === "done";
  // replaceChildren writes a null argument as the text "null": left out
  content.replaceChildren.apply(content, [
    h("div.notice." + (ok ? "ok" : r.outcome === "stopped" ? "warn" : "error") + ".get-result", { role: "status" }, [
      h("h3", null, [h("span.get-result-mark", { "aria-hidden": "true", text: ok ? "✓ " : "! " }), r.title]),
      h("ul.small", null, r.lines.map(function (l) { return h("li", { text: l }); }))
    ]),
    r.problems.length ? h("div.stack", null, [
      h("p.small", { text: r.problems.length === 1 ? "1 problem:" : r.problems.length + " problems:" }),
      h("ul.small.get-problems", null, r.problems.map(function (p) { return h("li.mono", { text: p }); }))
    ]) : null,
    r.outcome === "stopped" ? h("p.small.muted", { text: "Get the groups again to copy the rest – files already copied are skipped." }) : null
  ].filter(Boolean));
  var b = buttons(d);
  var openFolder = h("button", { type: "button", on: { click: function () {
    call("workspace_open", { project: null, item: null, code: null, file: null }).catch(function (e) { toast(errorText(e), "error"); });
  } } }, "Open working folder");
  b[2].replaceWith(openFolder);
  b[0].classList.add("hidden");
  b[1].classList.add("primary");
  b[1].focus();
}
