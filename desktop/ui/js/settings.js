// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – Settings, sign-out and About.
// Part of the desktop UI (ES modules, no build step; js/main.js starts it).

import { previewParts } from "./preview-parts.js";
import { SKINS, TAURI, api, call, confirmDialog, dialog, errorNotice, errorText, field, h, markSaved, markTyped, run, state, toast, withBuild } from "./core.js";
import { label } from "/static/shared/js/format.js";
import { LANGUAGES, negotiate, t } from "/static/shared/js/i18n.js";
import { applySkin } from "./skins.js";
import { settingInputs } from "./report-inputs.js";
import { cadAddinSettings } from "./cad-addin-setup.js";
import { spaceMouseSettings } from "./space-mouse.js";
import { checkServerUrl, showConnect } from "./connect.js";
import { atRisk, checkUpdate, checkoutsWithChanges, forgetWorklist, localChangesList, refreshWorklistCount, sendLocalChanges, showDonateTag } from "./shell.js";
import { changeWorkspaceDir } from "./workspace.js";
import { dropWaiting, tasksBusy, withScope } from "./tasks.js";
import { ALL_SCOPE, abortError, isAbort } from "./task-rules.js";
import { resetCompanyAi } from "./assistant.js";
import { agent, agentSettingsDialog, endAgentPermissions, localAgentsAllowed, localAgentsOffText } from "./agent.js";

// ---------------------------------------------------------------- language (#379)

var LANGUAGE_KEY = "tc.language";

/** The language the app shows: the saved choice, else the system's
 *  (navigator.languages: exactly, then by base language, then English). */
export function preferredLanguage() {
  var saved = null;
  try { saved = localStorage.getItem(LANGUAGE_KEY); } catch (e) { saved = null; }
  if (saved && LANGUAGES.indexOf(saved) !== -1) return saved;
  return negotiate(navigator.languages || [navigator.language]);
}

/** Settings → Language: *As the system (…)* or a shipped language; the
 *  choice applies at the next start, so no half-translated window. */
function languageSelector() {
  var saved = null;
  try { saved = localStorage.getItem(LANGUAGE_KEY); } catch (e) { saved = null; }
  var system = negotiate(navigator.languages || [navigator.language]);
  var select = h("select", { "data-applied": true, on: { change: function () {
    try {
      if (select.value === "system") localStorage.removeItem(LANGUAGE_KEY);
      else localStorage.setItem(LANGUAGE_KEY, select.value);
    } catch (e) { /* storage blocked: the system language stays */ }
    toast(t("settings.language.saved"));
  } } }, [h("option", { value: "system", text: t("settings.language.system", { language: t("language." + system) }) })]
    .concat(LANGUAGES.map(function (l) { return h("option", { value: l, text: t("language." + l) }); })));
  select.value = saved && LANGUAGES.indexOf(saved) !== -1 ? saved : "system";
  return select;
}

/** Managed deployment policies (#378): is this setting (`server`,
 *  `update_check`, `crash_prompt`, `usage_statistics`, `report_url`,
 *  `donate_tag`) fixed by the organisation? Such a setting is shown
 *  disabled. */
export function fixedByPolicy(key) {
  var p = state.session && state.session.policy;
  return !!(p && p.fixed && p.fixed.indexOf(key) !== -1);
}

/** `Managed by Example Lab` (or `by your organization`); `""` without policies. */
export function managedText() {
  var p = state.session && state.session.policy;
  if (!p || !p.managed) return "";
  return "Managed by " + (p.organization || "your organization");
}

function managedNote(key) {
  return fixedByPolicy(key) ? h("p.hint.managed", { text: "Set by your organization" }) : null;
}

export function openSettings() {
  var languageSelect = languageSelector();
  var current = document.documentElement.getAttribute("data-skin");
  var ws = h("input", { type: "text", value: state.session.workspace_dir, spellcheck: "false" });
  var withParts = h("input", { type: "checkbox", "data-applied": true, checked: state.session.checkout_parts !== false, on: { change: function () {
    var on = withParts.checked;
    call("set_checkout_parts", { enabled: on }).then(function () { state.session.checkout_parts = on; },
      function (e) { withParts.checked = !on; toast(errorText(e), "error", "Saving a setting", settingInputs("check out with parts", on)); });
  } } });
  var watchFolder = h("input", { type: "checkbox", "data-applied": true, checked: state.session.watch_folder !== false, on: { change: function () {
    var on = watchFolder.checked;
    call("set_watch_folder", { enabled: on }).then(function () { state.session.watch_folder = on; },
      function (e) { watchFolder.checked = !on; toast(errorText(e), "error", "Saving a setting", settingInputs("watch the working folder", on)); });
  } } });
  var getAtStart = h("input", { type: "checkbox", "data-applied": true, checked: state.session.get_at_start !== false, on: { change: function () {
    var on = getAtStart.checked;
    call("set_get_at_start", { enabled: on }).then(function () { state.session.get_at_start = on; },
      function (e) { getAtStart.checked = !on; toast(errorText(e), "error", "Saving a setting", settingInputs("get outdated files at start", on)); });
  } } });
  var notifyBox = h("div.stack");
  var notify = notificationSettings(notifyBox);
  var addinBox = h("div.stack.cad-addins");
  var updateCheck = h("input", { type: "checkbox", "data-applied": true, checked: !!state.session.update_check, disabled: fixedByPolicy("update_check"), on: { change: function () {
    var on = updateCheck.checked;
    call("set_update_check", { enabled: on }).then(function () {
      state.session.update_check = on;
      checkUpdate();
    }, function (e) { updateCheck.checked = !on; toast(errorText(e), "error", "Saving a setting", settingInputs("update check", on)); });
  } } });
  var crashPrompt = h("input", { type: "checkbox", "data-applied": true, checked: state.session.crash_prompt !== false, disabled: fixedByPolicy("crash_prompt"), on: { change: function () {
    var on = crashPrompt.checked;
    call("set_crash_prompt", { enabled: on }).then(function () { state.session.crash_prompt = on; },
      function (e) { crashPrompt.checked = !on; toast(errorText(e), "error", "Saving a setting", settingInputs("crash report prompt", on)); });
  } } });
  // the Ko-fi tag at start (#403); switched off, a tag shown now goes too
  var donateTag = h("input", { type: "checkbox", "data-applied": true, checked: state.session.donate_tag !== false, disabled: fixedByPolicy("donate_tag"), on: { change: function () {
    var on = donateTag.checked;
    call("set_donate_tag", { enabled: on }).then(function () {
      state.session.donate_tag = on;
      if (!on) showDonateTag(false);
    }, function (e) { donateTag.checked = !on; toast(errorText(e), "error", "Saving a setting", settingInputs("Ko-fi tag", on)); });
  } } });
  // the daily usage report to the own server (#383, #473); the policy
  // UsageStatistics fixes it either way
  var usageReport = h("input", { type: "checkbox", "data-applied": true, checked: state.session.usage_report !== false, disabled: fixedByPolicy("usage_statistics") || state.session.usage_opted_out, on: { change: function () {
    var on = usageReport.checked;
    call("set_usage_report", { enabled: on }).then(function () { state.session.usage_report = on; },
      function (e) { usageReport.checked = !on; toast(errorText(e), "error", "Saving a setting", settingInputs("usage report", on)); });
  } } });
  // *Report a problem* (#381): the operator's own tracker instead of GitHub
  var reportUrl = h("input", { type: "url", value: state.session.report_url || "", spellcheck: "false", disabled: fixedByPolicy("report_url"), placeholder: "https://github.com/WARR-eV/TeamCraft/issues/new", on: { change: function () {
    var url = reportUrl.value.trim();
    call("set_report_url", { url: url }).then(function () { state.session.report_url = url || null; markSaved(reportUrl); toast("Problem reports go to " + (url || "GitHub")); },
      function (e) { toast(errorText(e), "error", "Saving a setting", settingInputs("report address", url ? "custom" : "GitHub")); });
  } } });
  var serverInsecure = h("p.notice.warn.small.hidden", { text: "This server is reached over plain http:// – the token and all data cross the network unencrypted. Ask your administrator for the https:// address." });
  checkServerUrl(state.session.server_url || "", serverInsecure);
  var skins = h("div.skin-grid", null, SKINS.map(function (s) {
    return h("button.skin-card" + (s.id === current ? ".selected" : ""), {
      type: "button", "data-skin": s.id, title: s.description,
      on: {
        click: function () {
          applySkin(s.id);
          call("set_skin", { skin: s.id }).catch(function (e) { toast(errorText(e), "error", "Saving a setting", settingInputs("skin", s.id)); });
          skins.querySelectorAll(".skin-card").forEach(function (c) { c.classList.toggle("selected", c.getAttribute("data-skin") === s.id); });
        }
      }
    }, [h("img", { src: "/static/media/" + s.logo, alt: "" }), h("strong", { text: s.name }), h("span.small", { text: s.description }),
      h("span.skin-swatch", { "aria-hidden": "true" }, [h("span"), h("span"), h("span"), h("span")])]);
  }));
  var body = h("div.stack", null, [
    managedText() ? h("p.notice.small.managed", { text: managedText() + " – settings marked “Set by your organization” cannot be changed here." }) : null,
    h("h3", { text: t("settings.appearance") }),
    h("p.hint", { text: t("settings.appearance.hint") }),
    field(t("settings.language"), languageSelect),
    h("p.hint", { text: t("settings.language.hint") }),
    skins,
    h("h3", { text: t("settings.workspace") }),
    field("Folder for checked-out files", h("div.row", null, [ws,
      TAURI.dialog ? h("button", { type: "button", on: { click: function () {
        TAURI.dialog.open({ directory: true, defaultPath: ws.value }).then(function (dir) { if (dir) { ws.value = dir; markTyped(ws); } });
      } } }, "Choose…") : null])),
    h("label.check", null, [withParts, "When checking out an assembly, also get its parts"]),
    h("label.check", null, [watchFolder, "Watch the working folder in the background – the worklist follows your changes, " +
      "and you are told at once when a CAD program saves files you have not checked out"]),
    h("label.check", null, [getAtStart, "When TeamCraft starts, get the latest version of outdated files – files you changed are never overwritten"]),
    h("p.hint", { text: "Only the assembly is locked. Its parts are copied read-only into your working folder, so it opens in the CAD program; parts you changed locally are never overwritten and are listed in the report. Switch off to copy only the assembly." }),
    h("h3", { text: t("account.space_mouse.title") }),
    spaceMouseSettings(),
    h("h3", { text: "CAD add-ins" }),
    addinBox,
    // the administrator may have turned local agents off (TEAMCRAFT_LOCAL_AGENTS):
    // then only why, and where the company AI is
    h("h3", { text: t("settings.agents") }),
    !localAgentsAllowed() ? h("p.hint", { text: localAgentsOffText() }) : null,
    localAgentsAllowed() ? h("div.row", null, [
      h("span.hint", { text: "Local AI agents (ACP) that work with TeamCraft's tools – none until you add one." }),
      h("button", { type: "button", on: { click: function () { dlg.close(); agentSettingsDialog(); } } }, "Agents…")
    ]) : null,
    h("h3", { text: t("settings.notifications") }),
    notifyBox,
    h("h3", { text: t("settings.updates") }),
    h("label.check", null, [updateCheck, "Tell me when a new version is out"]),
    managedNote("update_check"),
    h("p.hint", { text: "Asks GitHub for the latest TeamCraft release at most once an hour and shows a link in the status bar. Nothing is downloaded or installed until you choose it in the update window." }),
    h("h3", { text: "Privacy" }),
    h("label.check", null, [usageReport, "Send an anonymous usage report to my TeamCraft server"]),
    managedNote("usage_statistics"),
    state.session.usage_opted_out ? h("p.hint", { text: "Switched off by DO_NOT_TRACK or TEAMCRAFT_NO_TELEMETRY in this computer's environment." }) : null,
    h("p.hint", { text: "One report per day of use: a random id of this installation, the app version, operating system, package type, active minutes and counts of fixed actions (check-outs, check-ins, 3D previews …) – never names, numbers, paths, search terms or anything you type. Switched off, nothing is counted, kept or sent, and the counts not sent yet are deleted. Your administrator decides whether the server shares a summary with the TeamCraft developers (off unless they turn it on)." }),
    h("div.row", null, [h("button", { type: "button", on: { click: function () { showUsage(); } } }, "Show what is sent")]),
    h("h3", { text: t("settings.crash_reports") }),
    h("label.check", null, [crashPrompt, "After a crash, ask at the next start whether to share the report"]),
    managedNote("crash_prompt"),
    h("p.hint", { text: "Crashes and uncaught errors are written to a report on this computer (in the app's settings folder, without your home folder, server addresses or tokens). It is only shared when you open the GitHub issue yourself. Switched off, the reports stay on this computer and are never shown." }),
    field("Report problems to", reportUrl, "empty = the TeamCraft issue form on GitHub; your help desk's form address, which gets title and body"),
    managedNote("report_url"),
    h("h3", { text: t("settings.support") }),
    h("label.check", null, [donateTag, t("settings.donate_tag")]),
    managedNote("donate_tag"),
    h("p.hint", { text: t("settings.donate_tag.hint") }),
    h("h3", { text: t("settings.account") }),
    h("p", null, ["Signed in to ", h("strong", { text: state.session.server_url }), " as ", h("strong", { text: state.me.display_name }), " (" + label(state.me.role) + ") on ", h("span", { text: state.session.device })]),
    state.session.token_storage === "file"
      ? h("p.notice.warn.small", { text: "No keychain available: the sign-in token is stored in a file in the app's settings folder that only your user account can read, not in the system keychain. On Linux, start a Secret Service (GNOME Keyring or KWallet) and restart the app – the token then moves into the keychain." })
      : h("p.hint", { text: "The sign-in token is kept in the system keychain." }),
    serverInsecure,
    h("div.row", null, [
      h("button.danger", { type: "button", on: { click: function () { dlg.close(); signOut(); } } }, "Sign out"),
      // single-sign-on accounts have no password here (older servers send no auth_source)
      state.me.auth_source === "oidc" ? null : h("button", { type: "button", on: { click: function () { dlg.close(); passwordDialog(); } } }, "Change password…"),
      fixedByPolicy("server") ? null : h("button", { type: "button", on: { click: function () { dlg.close(); showConnect("server"); } } }, "Switch server…")
    ]),
    h("h3", { text: t("settings.connections") }),
    connectionsBox(function () { dlg.close(); })
  ]);
  var dlg = dialog(t("settings.title"), body, [
    { label: t("settings.close"), onClick: function (d) { d.close(); } },
    {
      label: t("settings.save"), primary: true, submit: true, onClick: function (d) {
        var dir = ws.value.trim();
        var workspaceChanged = dir !== String(state.session.workspace_dir);
        // tasks of the list run on the old folder: the change waits for them
        // (its line in the list) – the dialog does not
        var later = workspaceChanged && tasksBusy();
        var saving = (workspaceChanged ? changeWorkspaceDir(dir) : Promise.resolve()).then(function () { return notify.save(); });
        if (later) {
          d.close();
          toast("The working folder changes once the tasks in the list have ended.", "info");
          saving.then(function () { toast("Settings saved"); }, function (err) {
            if (!isAbort(err)) toast(errorText(err), "error", "Saving the settings");
          });
          return;
        }
        saving.then(function (saved) {
          d.close();
          if (workspaceChanged || saved) toast("Settings saved");
        }, function (err) {
          // asked for already, or dropped (signed out meanwhile): no error of this dialog
          if (isAbort(err)) { d.close(); return; }
          d.fail(err);
        });
      }
    }
  ], { wide: true });
  notify.load();
  cadAddinSettings(addinBox);
}

/** Switching the connection or adding an account: the window reloads with
 *  another server or user, so it waits until no task of the list runs (a
 *  hold of the whole working folder, tasks.js) – the tasks asked for
 *  meanwhile are dropped with the page. */
function contextChange(title, command, args, action) {
  withScope({ title: title, key: "connection", scope: ALL_SCOPE }, function () {
    return call(command, args).then(function () {
      dropWaiting("The connection changed – it did not run");
      window.location.reload();
    });
  }).catch(function (e) { if (!isAbort(e)) toast(errorText(e), "error", action); });
}

/**
 * The saved connections (#322, #323): servers and accounts the app keeps a
 * sign-in for. Switching keeps the sign-in of the connection left behind;
 * each connection has its own working folder, so files of different servers
 * never mix (src/profiles.rs). The window reloads after a switch.
 */
function connectionsBox(closeSettings) {
  var box = h("div.stack", null, [h("p.hint", { text: "Loading …" })]);
  function switchTo(id) {
    contextChange("Switch the connection", "switch_connection", { id: id }, "Switching the connection");
  }
  function draw(list) {
    var rows = list.map(function (c) {
      // the active connection: the account the app is signed in with, also
      // before the connection has noted it (#356)
      var who = c.display_name || c.username || (c.active && state.me ? state.me.display_name || state.me.username : "");
      return h("li.row", null, [
        h("span", null, [
          h("strong", { text: c.server_url }),
          who ? " – " + who : " – not signed in yet",
          h("br"),
          h("span.small.muted", { text: "Working folder: " + (c.workspace_dir || "the default folder") })
        ]),
        c.active ? h("span.badge", { text: "active" }) : h("span.row", null, [
          h("button", { type: "button", disabled: fixedByPolicy("server") && c.server_url !== state.session.policy.server_url,
            title: fixedByPolicy("server") && c.server_url !== state.session.policy.server_url ? "Set by your organization: only " + state.session.policy.server_url + " can be used" : null, on: { click: function () { closeSettings(); switchTo(c.id); } } }, "Switch"),
          h("button", { type: "button", title: "Forget this connection and its sign-in; its working folder stays on disk", on: { click: function () {
            confirmDialog("Remove connection", "Forget the connection to " + c.server_url + (who ? " as " + who : "") +
              "? Its sign-in is removed from this computer; the working folder stays.", "Remove", true).then(function (ok) {
              if (!ok) return;
              call("remove_connection", { id: c.id }).then(load, function (e) { toast(errorText(e), "error", "Removing a connection"); });
            });
          } } }, "Remove")
        ])
      ]);
    });
    box.replaceChildren(
      h("p.hint", { text: "TeamCraft Desktop keeps a sign-in for each server and account you use. Each connection has its own working folder, so the files of different servers never mix." }),
      h("ul.connections.stack", null, rows),
      h("div.row", null, [
        h("button", { type: "button", title: "Sign in with another account on " + (state.session.server_url || "this server") + "; your current sign-in is kept", on: { click: function () {
          closeSettings();
          contextChange("Add another account", "add_account", {}, "Adding an account");
        } } }, "Add another account…")
      ])
    );
  }
  function load() {
    call("connections").then(draw, function (e) {
      box.replaceChildren(errorNotice("p.hint", "Not available: " + errorText(e), "Loading the connections"));
    });
  }
  load();
  return box;
}

/**
 * The notification settings of the account (same as the web account page:
 * what to be told about, e-mail, Mattermost) in the settings dialog.
 * `save()` resolves to true when something was sent to the server.
 */
export function notificationSettings(box) {
  var model = null, boxes = [], email, mm, mmUser, dirty = false;
  function touch() { dirty = true; }
  function check(text, on, onChange) {
    var input = h("input", { type: "checkbox", on: { change: function () { touch(); if (onChange) onChange(); } } });
    input.checked = !!on;
    return { input: input, node: h("label.check", null, [input, " " + text]) };
  }
  function draw() {
    boxes = model.kinds.map(function (k) { var c = check(k.label, k.on); c.value = k.value; return c; });
    email = check("by e-mail" + (model.email_address ? " to " + model.email_address : ""), model.email);
    mm = check("to Mattermost" + (model.mattermost_direct ? " (direct message)" : " (mention in the TeamCraft channel)"), model.mattermost);
    mmUser = h("input", { type: "text", value: model.mattermost_username || "", maxlength: "64", spellcheck: "false", placeholder: state.me.username, on: { input: touch } });
    var notes = [];
    if (!model.email_enabled) notes.push(h("p.hint", { text: "E-mail is not configured on this server." }));
    else if (!model.email_address) notes.push(h("p.hint", { text: "Your account has no e-mail address." }));
    if (!model.mattermost_enabled) notes.push(h("p.hint", { text: "Mattermost is not configured on this server." }));
    box.replaceChildren(
      h("strong", { text: "Tell me about" }),
      h("div.stack", null, boxes.map(function (c) { return c.node; })),
      h("strong", { text: "Also send it" }),
      email.node, mm.node,
      field("Mattermost username", mmUser, "empty = your login"),
      h("div.stack", null, notes),
      h("div.row", null, [h("button", { type: "button", title: "Creates a notification for you and sends it through every channel you use", on: { click: function () {
        call("api", { method: "POST", path: "/notifications/test", body: null }).then(function () { toast("Test notification sent"); }, function (e) { toast(errorText(e), "error", "Sending a test notification"); });
      } } }, "Send a test")])
    );
  }
  return {
    load: function () {
      box.replaceChildren(h("p.hint", { text: "Loading …" }));
      api("GET", "/notifications/settings").then(function (m) { model = m; draw(); }, function (e) {
        box.replaceChildren(errorNotice("p.hint", "Not available: " + errorText(e), "Loading the notification settings"));
      });
    },
    save: function () {
      if (!model || !dirty) return Promise.resolve(false);
      var muted = boxes.filter(function (c) { return !c.input.checked; }).map(function (c) { return c.value; });
      var user = mmUser.value.trim();
      return api("PUT", "/notifications/settings", {
        email: email.input.checked, mattermost: mm.input.checked,
        mattermost_username: user === "" ? null : user, muted: muted
      }).then(function () { dirty = false; return true; });
    }
  };
}

/** Changes the password of the account (`POST /me/password`; accounts of a single sign-on have none). */
export function passwordDialog() {
  var current = h("input", { type: "password", autocomplete: "current-password", required: "required" });
  var next = h("input", { type: "password", autocomplete: "new-password", minlength: "10", required: "required" });
  var again = h("input", { type: "password", autocomplete: "new-password", minlength: "10", required: "required" });
  dialog("Change password", h("div.stack", null, [
    field("Current password", current),
    field("New password", next, "at least 10 characters"),
    field("Repeat the new password", again)
  ]), [
    { label: "Cancel", onClick: function (d) { d.close(); } },
    { label: "Change password", primary: true, submit: true, onClick: function (d) {
      if (next.value !== again.value) { d.fail("The new passwords do not match."); return; }
      return api("POST", "/me/password", { current_password: current.value, new_password: next.value }).then(function () {
        d.close();
        toast("Password changed");
      }, function (err) { d.fail(err); });
    } }
  ]);
}

/** Sign out (or change the server). Check-outs with local changes are listed
 * first, with the offer to check them in or park them (issue #173, step 10):
 * the working folder stays, but work that is only on this computer is not
 * safe there – a lost laptop or a forced release later keeps it nowhere else. */
export function signOut(changeServer) {
  if (!state.session.signed_in) { finishSignOut(changeServer).catch(function () { /* shown */ }); return; }
  // the whole working folder is held from the click to the sign-out: it
  // waits for the tasks before it, and the tasks asked for meanwhile do not
  // run for the next user (tasks.js)
  withScope({ title: changeServer ? "Change the server" : "Sign out", key: "sign-out", scope: ALL_SCOPE,
    describe: function (line) { return line || ""; } }, function (hold) {
    return signOutFlow(changeServer, hold);
  }).catch(function (err) { if (!isAbort(err)) console.error(err); });
}

/** The steps of signOut while the working folder is held; resolves with the
 *  result line, rejects with an AbortError when the user stays signed in. */
function signOutFlow(changeServer, hold) {
  hold.progress({ fraction: null, detail: "Looking for local changes in your check-outs …" });
  return run("Looking for local changes in your check-outs", function () {
    return refreshWorklistCount().then(function (w) { return checkoutsWithChanges((w && w.checkouts) || []); });
  }).then(function (report) {
    if (!atRisk(report)) return finishSignOut(changeServer);
    hold.progress({ fraction: null, detail: "Waiting for your answer …", idle: true });
    var what = changeServer ? "changing the server" : "signing out";
    return new Promise(function (resolve, reject) {
      var chosen = false;
      function choose(d, next) { chosen = true; d.close(); resolve(next()); }
      dialog("Local changes before " + what, h("div.stack", null, [
        h("p", { text: atRisk(report) + (atRisk(report) === 1 ? " check-out has" : " check-outs have") + " changes in the working folder that are not on the server yet:" }),
        localChangesList(report),
        h("p.small.muted", { text: "Check in: new versions, the locks are released. Park: new versions, you keep the check-outs. " +
          "Either way your work is on the server even if this computer is lost. Check-outs with a conflict stay as they are – merge them in their Workspace tab." })
      ]), [
        { label: "Cancel", onClick: function (d) { d.close(); } },
        { label: "Sign out anyway", danger: true, onClick: function (d) { choose(d, function () { return finishSignOut(changeServer); }); } },
        { label: "Park and sign out", onClick: function (d) { choose(d, function () { return sendThenSignOut(report, true, changeServer, hold); }); } },
        { label: "Check in and sign out", primary: true, submit: true, onClick: function (d) { choose(d, function () { return sendThenSignOut(report, false, changeServer, hold); }); } }
      ], { wide: true, onClose: function () { if (!chosen) reject(abortError("Stayed signed in")); } });
    });
  }, function (err) {
    if (isAbort(err)) throw err;
    // the server cannot be asked: say so instead of signing out blindly
    return confirmDialog("Sign out", "Your check-outs could not be compared with the working folder. " +
      "Changes that are only on this computer stay in the working folder. Sign out anyway?", "Sign out", true)
      .then(function (ok) {
        if (!ok) throw abortError("Stayed signed in");
        return finishSignOut(changeServer);
      });
  });
}

/** Checks in or parks the local changes, then signs out – unless something
 * was left behind, which is shown first. */
function sendThenSignOut(report, park, changeServer, hold) {
  return sendLocalChanges(report, park, park ? "" : "Checked in before signing out", { hold: hold }).then(function (sent) {
    refreshWorklistCount().catch(function () {});
    if (!sent.kept.length && !sent.failed.length) {
      toast((park ? "Parked " : "Checked in ") + sent.done.length + " check-out(s) with their local changes");
      return finishSignOut(changeServer);
    }
    hold.progress({ fraction: null, detail: "Waiting for your answer …", idle: true });
    return new Promise(function (resolve) {
      var chosen = false;
      dialog("Not everything is on the server", h("div.stack", null, [
        sent.done.length ? h("p", { text: (park ? "Parked: " : "Checked in: ") + sent.done.join(", ") }) : null,
        h("ul.small", null, sent.kept.concat(sent.failed).map(function (t) { return h("li", { text: t }); }))
      ]), [
        { label: "Stay signed in", primary: true, submit: true, onClick: function (d) { d.close(); } },
        { label: "Sign out anyway", danger: true, onClick: function (d) { chosen = true; d.close(); resolve(finishSignOut(changeServer)); } }
      ], { wide: true, onClose: function () { if (!chosen) resolve("Stayed signed in"); } });
    });
  });
}

/** Signs out; resolves with the result line. The tasks still waiting in the
 *  list are dropped first – they were asked for by the user signing out. */
function finishSignOut(changeServer) {
  return call("sign_out").then(function () {
    dropWaiting("Signed out – it did not run");
    previewParts.clear();
    state.session.signed_in = false;
    state.tabs = [];
    state.active = null;
    state.me = null;
    // the next user's Home and lock marks never start from this worklist
    forgetWorklist();
    resetCompanyAi();
    endAgentPermissions();
    agent.running = null; // signing out stops the agent (src/commands.rs)
    agent.busy = false;
    agent.contextKey = null;
    agent.backend = null; // the next sign-in asks the server again (agent_policy)
    agent.available = [];
    showConnect(changeServer ? "server" : "signin");
    return "Signed out";
  }, function (e) {
    toast(errorText(e), "error", changeServer ? "Changing the server" : "Signing out");
    throw e;
  });
}

export function openAbout() {
  dialog("About TeamCraft", h("div.stack", null, [
    h("img.connect-logo.skin-logo-dark", { src: "/static/media/logos/TeamCraft_Logo_White.svg", alt: "TeamCraft" }),
    h("img.connect-logo.skin-logo-light", { src: "/static/media/logos/TeamCraft_Logo_Blue.svg", alt: "TeamCraft" }),
    h("p", { text: "TeamCraft Desktop " + withBuild(state.session.version, state.session.build) + " – the rich client of TeamCraft, the open-source product lifecycle management." }),
    h("p.small", { text: "Pre-release: TeamCraft is a work in progress and has no official release yet. It is provided as is, without warranty of any kind (MPL-2.0, sections 6 and 7). Keep backups of your data." }),
    h("p.small.muted", { text: "TeamCraft is open source under the Mozilla Public License 2.0. Font: Montserrat (SIL Open Font License 1.1), text in the system UI face." }),
    h("p.small.muted", { text: "Server: " + (state.session.server_url || "—") +
      // a testing server is named as one here too
      (state.serverBuild ? " (" + withBuild(state.serverVersion, state.serverBuild) + ")" : "") }),
    managedText() ? h("p.small.muted", { text: managedText() + " (desktop policies)" }) : null
  ]), [{ label: "Close", primary: true, onClick: function (d) { d.close(); } }]);
}

/** *Settings → Privacy → Show what is sent* (#383): the exact report being
 *  counted today, a finished one waiting to be sent, and the one sent last;
 *  switched off (#473), only that – nothing is counted. */
function showUsage() {
  call("usage_show").then(function (r) {
    function block(title, value) {
      return value ? [h("strong", { text: title }), h("pre.usage-json", { text: JSON.stringify(value, null, 2) })] : [];
    }
    var body = r.enabled === false
      ? [h("p.hint", { text: "The usage report is switched off (by you, by your organization's policy or by DO_NOT_TRACK) – nothing is counted, kept or sent." })]
      : [h("p.hint", { text: "Sent to " + (state.session.server_url || "your TeamCraft server") + " once a day, for the day before." })]
        .concat(block("Today, so far", r.today), block("Waiting to be sent", r.pending), block("Sent last", r.last_sent));
    var actions = [{ label: "Close", primary: true, onClick: function (d) { d.close(); } }];
    // *Reset id* (#383): a new random installation id
    if (r.enabled !== false) {
      actions.unshift({ label: "Reset id", onClick: function (d) {
        call("usage_reset_id").then(function () { d.close(); toast("New random installation id"); showUsage(); }, function (e) { d.fail(e); });
      } });
    }
    dialog("What is sent", h("div.stack", null, body), actions, { wide: true });
  }, function (e) { toast(errorText(e), "error", "Showing the usage statistics"); });
}
