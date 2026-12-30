// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – the 3D mouse of the 3D viewer (#380): where its reports
// come from and *Settings → 3D mouse*. Where the webview has WebHID (WebView2)
// the shared viewer reads the device itself; on Linux the app does (event
// `space-mouse`, desktop/src/spacemouse.rs). macOS has no reader yet. Decoding
// and camera are /static/shared/js/space-mouse.js, a classic script.
// Not yet tried with a real device.

import { TAURI, call, errorText, field, h, state, toast } from "./core.js";
import { t } from "/static/shared/js/i18n.js";
import { settingInputs } from "./report-inputs.js";

/** The reports the app reads itself (Linux): a source as
 *  `TeamCraftSpaceMouse.control` takes it. */
function nativeSpaceMouse() {
  return {
    start: function (sink) {
      var stopped = false;
      var listening = Promise.all([
        TAURI.event.listen("space-mouse", function (e) { if (!stopped) sink.report(e.payload.device, e.payload.id, e.payload.data); }),
        TAURI.event.listen("space-mouse-gone", function (e) { if (!stopped) sink.gone(e.payload); })
      ]);
      return {
        refresh: function () {
          return listening.then(function () { return call("space_mouse_start"); }).then(function (answer) {
            if (stopped || !answer) return;
            if (answer.device) sink.connected(answer.device);
            if (answer.state === "denied") sink.failed(answer.message);
          }, function () { /* no reader: no 3D mouse */ });
        },
        stop: function () {
          stopped = true;
          listening.then(function (off) { off.forEach(function (end) { end(); }); });
        }
      };
    }
  };
}

/** The viewer's `spaceMouse` option, `button` asking for the permission; null
 *  when switched off. */
export function spaceMouseOptions(button) {
  var lib = window.TeamCraftSpaceMouse;
  if (!lib) return null;
  var settings = lib.normalize(state.session && state.session.space_mouse);
  if (!settings.enabled) return null;
  return { settings: settings, button: button, source: navigator.hid ? lib.webhid(navigator.hid) : nativeSpaceMouse() };
}

/** The controls of *Settings → 3D mouse*; each change is saved at once and
 *  holds for the next view opened. */
export function spaceMouseSettings() {
  var lib = window.TeamCraftSpaceMouse;
  if (!lib) return h("p.hint", { text: "" });
  var chosen = lib.normalize(state.session && state.session.space_mouse);
  function save() {
    var next = JSON.parse(JSON.stringify(chosen));
    call("set_space_mouse", { settings: next }).then(function () { state.session.space_mouse = next; },
      function (e) { toast(errorText(e), "error", "Saving a setting", settingInputs("3D mouse", next.enabled)); });
  }
  function box(on, change) {
    var el = h("input", { type: "checkbox", "data-applied": true, checked: on, on: { change: function () { change(el.checked); save(); } } });
    return el;
  }
  function speed(value, change) {
    var el = h("input", { type: "number", "data-applied": true, min: "10", max: "400", value: String(value), on: { change: function () {
      var n = lib.normalize({ speed: el.value }).speed;
      el.value = String(n);
      change(n);
      save();
    } } });
    return el;
  }
  var orbit = h("select", { "data-applied": true, on: { change: function () { chosen.orbit = orbit.value; save(); } } },
    ["view", "model"].map(function (v) { var id = "account.space_mouse.orbit." + v; return h("option", { value: v, text: t(id) }); }));
  orbit.value = chosen.orbit;
  var axisId = "account.space_mouse.axis.";
  var axes = ["right", "up", "zoom", "tilt", "turn", "roll"].map(function (axis, i) {
    return h("div.row", null, [
      h("label.check", null, [box(chosen.invert[i], function (on) { chosen.invert[i] = on; }), t("account.space_mouse.invert")]),
      field(t(axisId + axis), speed(chosen.axisSpeed[i], function (n) { chosen.axisSpeed[i] = n; }))
    ]);
  });
  var mac = /Mac/.test(navigator.platform);
  return h("div.stack", null, [
    h("p.hint", { text: mac
      ? "A 3D mouse is not supported in the macOS app yet: its system view has no WebHID, and the app has no reader of its own."
      : "A 6-axis controller moves the 3D viewer. On Windows, allow it once with Connect 3D mouse above the model; on Linux your user needs the right to read the device. Not yet tried with a real device – if an axis moves the wrong way, invert it here." }),
    h("label.check", null, [box(chosen.enabled, function (on) { chosen.enabled = on; }), t("account.space_mouse.enabled")]),
    field(t("account.space_mouse.speed"), speed(chosen.speed, function (n) { chosen.speed = n; })),
    field(t("account.space_mouse.orbit"), orbit),
    h("label.check", null, [box(chosen.stopAtModel, function (on) { chosen.stopAtModel = on; }), t("account.space_mouse.stop")])
  ].concat(axes));
}
