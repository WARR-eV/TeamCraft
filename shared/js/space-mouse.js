/* SPDX-License-Identifier: MPL-2.0 */
// 3D mouse (6-axis controller) for the 3D viewer (#380): the HID reports of the
// supported devices, the mapping of their axes to motion, the arithmetic of the
// camera and the WebHID connection. Loaded before viewer.js (classic script);
// the desktop app adds its own source for Linux (desktop/ui/js/space-mouse.js).
//
// Every number about a device (ids, report layout, axis directions, buttons)
// comes from the public sources named in docs/src/research/3d-mouse.md. Not yet
// tried with a real device.
(function () {
  "use strict";

  // full deflection of an axis in a report
  var AXIS_SCALE = 350;
  // the share of an axis' way around the rest position that does nothing
  var DEAD_ZONE = 0.08;

  // The one table of axis directions. A raw report has (tx, ty, tz, rx, ry, rz)
  // with x right, y toward the user, z down (right-handed); the viewer uses x
  // right, y up, z toward the user. Per viewer axis: [raw index, sign].
  var VIEW_AXES = [
    [0, 1], // move right
    [2, -1], // move up
    [1, 1], // move toward the user (zoom in)
    [3, 1], // tilt (turn about the screen's horizontal axis)
    [5, -1], // turn (about the screen's vertical axis)
    [4, 1] // roll (about the axis toward the user)
  ];

  // Button numbers (bit of report 3) and what each does here. "next" goes
  // through the standard views; other buttons do nothing.
  var TWO = { 0: "fit", 1: "next" };
  var PRO = { 0: "iso", 1: "fit", 2: "top", 4: "right", 5: "front" };
  var ISO_KEY = { 1: "fit", 2: "top", 4: "right", 5: "front", 10: "iso" };
  var EXPLORER = { 0: "iso", 2: "top", 4: "right", 5: "front", 10: "fit" };
  var PILOT = { 0: "iso", 6: "top", 8: "right", 9: "front", 14: "fit" };

  var DEVICES = [
    [0x046d, 0xc625, "SpacePilot", PILOT],
    [0x046d, 0xc626, "SpaceNavigator", TWO],
    [0x046d, 0xc627, "SpaceExplorer", EXPLORER],
    [0x046d, 0xc629, "SpacePilot Pro", ISO_KEY],
    [0x046d, 0xc62b, "SpaceMouse Pro", PRO],
    [0x256f, 0xc62e, "SpaceMouse Wireless", TWO],
    [0x256f, 0xc632, "SpaceMouse Pro Wireless", PRO],
    [0x256f, 0xc633, "SpaceMouse Enterprise", ISO_KEY],
    [0x256f, 0xc635, "SpaceMouse Compact", TWO],
    [0x256f, 0xc638, "SpaceMouse Pro Wireless (Bluetooth)", PRO],
    [0x256f, 0xc63a, "SpaceMouse Wireless (new)", TWO],
    [0x256f, 0xc641, "SpaceMouse (no buttons)", {}],
    [0x256f, 0xc652, "3Dconnexion Universal Receiver", PRO]
  ].map(function (d) { return { vendorId: d[0], productId: d[1], name: d[2], buttons: d[3] }; });

  /** The supported device with these ids, or null. */
  function find(vendorId, productId) {
    for (var i = 0; i < DEVICES.length; i++) {
      if (DEVICES[i].vendorId === vendorId && DEVICES[i].productId === productId) return DEVICES[i];
    }
    return null;
  }

  /**
   * One input report without its report number (`bytes`: array or Uint8Array):
   * { translation }, { rotation }, both, { buttons: pressed bit numbers } or
   * null when it cannot be read. Report 1 holds the three translations, and on
   * newer devices the three rotations behind them; report 2 the rotations;
   * report 3 the buttons. Values are signed 16 bit, little endian.
   */
  function decode(reportId, bytes) {
    if (!bytes || typeof bytes.length !== "number") return null;
    function three(at) {
      return [0, 2, 4].map(function (i) {
        var v = (bytes[at + i] & 255) | ((bytes[at + i + 1] & 255) << 8);
        return v > 32767 ? v - 65536 : v;
      });
    }
    if (reportId === 1) {
      if (bytes.length >= 12) return { translation: three(0), rotation: three(6) };
      return bytes.length >= 6 ? { translation: three(0) } : null;
    }
    if (reportId === 2) return bytes.length >= 6 ? { rotation: three(0) } : null;
    if (reportId === 3 && bytes.length >= 1) {
      var pressed = [];
      for (var b = 0; b < Math.min(bytes.length, 6) * 8; b++) {
        if ((bytes[b >> 3] >> (b & 7)) & 1) pressed.push(b);
      }
      return { buttons: pressed };
    }
    return null;
  }

  /**
   * Puts the reports of one device together. report(id, bytes) returns null for
   * a report that cannot be read, else { raw: the six axes as they are now,
   * actions: what the buttons pressed with this report do }.
   */
  function reader(device) {
    var raw = [0, 0, 0, 0, 0, 0], held = [];
    return {
      report: function (reportId, bytes) {
        var got = decode(reportId, bytes);
        if (!got) return null;
        var actions = [];
        for (var i = 0; i < 3; i++) {
          if (got.translation) raw[i] = got.translation[i];
          if (got.rotation) raw[i + 3] = got.rotation[i];
        }
        if (got.buttons) {
          got.buttons.forEach(function (bit) {
            var action = device.buttons[bit];
            if (action && held.indexOf(bit) === -1) actions.push(action);
          });
          held = got.buttons;
        }
        return { raw: raw.slice(), actions: actions };
      }
    };
  }

  function percent(value, fallback) {
    var n = Number(value);
    return value !== null && value !== "" && isFinite(n) && n > 0 ? Math.max(10, Math.min(400, Math.round(n))) : fallback;
  }

  /**
   * Complete settings from what was stored (an object, its JSON text, or
   * nothing): { enabled, speed (percent), orbit: "view" | "model",
   * stopAtModel, invert: six flags, axisSpeed: six percentages }, the axes in
   * the order of VIEW_AXES.
   */
  function normalize(stored) {
    var s = stored;
    if (typeof s === "string") {
      try { s = JSON.parse(s); } catch (e) { s = null; }
    }
    if (!s || typeof s !== "object") s = {};
    var invert = Array.isArray(s.invert) ? s.invert : [];
    var speeds = Array.isArray(s.axisSpeed) ? s.axisSpeed : [];
    return {
      enabled: s.enabled !== false,
      speed: percent(s.speed, 100),
      orbit: s.orbit === "model" ? "model" : "view",
      stopAtModel: s.stopAtModel === true,
      invert: VIEW_AXES.map(function (axis, i) { return invert[i] === true; }),
      axisSpeed: VIEW_AXES.map(function (axis, i) { return percent(speeds[i], 100); })
    };
  }

  /**
   * The motion the raw axes ask for, in the viewer's axes (VIEW_AXES): dead
   * zone, direction, speed and inversion applied; 1 is full deflection at
   * 100 %.
   */
  function motion(raw, settings) {
    return VIEW_AXES.map(function (axis, i) {
      var v = Math.max(-1, Math.min(1, raw[axis[0]] / AXIS_SCALE * axis[1]));
      if (!isFinite(v) || Math.abs(v) <= DEAD_ZONE) return 0;
      var out = (v > 0 ? v - DEAD_ZONE : v + DEAD_ZONE) / (1 - DEAD_ZONE);
      return out * (settings.speed / 100) * (settings.axisSpeed[i] / 100) * (settings.invert[i] ? -1 : 1);
    });
  }

  // ---------------------------------------------------------------- camera

  // 3 × 3, rows
  function times(a, b) {
    return a.map(function (row) {
      return [0, 1, 2].map(function (c) { return row[0] * b[0][c] + row[1] * b[1][c] + row[2] * b[2][c]; });
    });
  }

  function viewMatrix(o) {
    var cy = Math.cos(o.yaw), sy = Math.sin(o.yaw), cp = Math.cos(o.pitch), sp = Math.sin(o.pitch);
    var cr = Math.cos(o.roll), sr = Math.sin(o.roll);
    return times([[cr, -sr, 0], [sr, cr, 0], [0, 0, 1]],
      times([[1, 0, 0], [0, cp, -sp], [0, sp, cp]], [[cy, 0, sy], [0, 1, 0], [-sy, 0, cy]]));
  }

  /**
   * The view direction `o` ({ yaw, pitch, roll }, the matrix
   * Rz(roll) · Rx(pitch) · Ry(yaw)) after turning the model by the rotation
   * vector (wx, wy, wz) in screen axes. `o` itself when there is nothing to do.
   */
  function turn(o, wx, wy, wz) {
    var angle = Math.sqrt(wx * wx + wy * wy + wz * wz);
    if (!(angle > 0) || !isFinite(angle)) return o;
    var x = wx / angle, y = wy / angle, z = wz / angle;
    var c = Math.cos(angle), s = Math.sin(angle), k = 1 - c;
    var m = times([
      [k * x * x + c, k * x * y - s * z, k * x * z + s * y],
      [k * x * y + s * z, k * y * y + c, k * y * z - s * x],
      [k * x * z - s * y, k * y * z + s * x, k * z * z + c]
    ], viewMatrix(o));
    var sin = Math.max(-1, Math.min(1, m[2][1]));
    var out = Math.abs(sin) > 0.999999
      // looking straight along the model's axis: yaw and roll are one turn
      ? { yaw: Math.atan2(m[0][2], m[0][0]), pitch: sin > 0 ? Math.PI / 2 : -Math.PI / 2, roll: 0 }
      : { yaw: Math.atan2(-m[2][0], m[2][2]), pitch: Math.asin(sin), roll: Math.atan2(-m[0][1], m[1][1]) };
    return isFinite(out.yaw) && isFinite(out.pitch) && isFinite(out.roll) ? out : o;
  }

  /**
   * The new view centre that keeps the model point `pivot` where it is on the
   * screen while the view turns from `before` to `after` (column-major 4 × 4
   * rotations).
   */
  function orbit(center, pivot, before, after) {
    var rel = [0, 1, 2].map(function (i) { return pivot[i] - center[i]; });
    var seen = [0, 1, 2].map(function (r) {
      return before[r] * rel[0] + before[4 + r] * rel[1] + before[8 + r] * rel[2];
    });
    var out = [0, 1, 2].map(function (i) {
      return pivot[i] - (after[i * 4] * seen[0] + after[i * 4 + 1] * seen[1] + after[i * 4 + 2] * seen[2]);
    });
    return out.every(function (v) { return isFinite(v); }) ? out : center;
  }

  /**
   * A zoom factor (below 1 = nearer) limited so that the camera, `dist` from
   * the view centre and `depth` from the model's surface, stays `margin` in
   * front of the surface.
   */
  function stopFactor(factor, depth, dist, margin) {
    if (!(factor < 1)) return factor;
    var least = Math.min(1, 1 - (depth - margin) / dist);
    return isFinite(least) ? Math.max(factor, least) : factor;
  }

  // ---------------------------------------------------------------- devices

  /**
   * The devices through WebHID. A source has start(sink) → { refresh(), stop() }
   * and, where the user must allow the device, request() (call it from a click).
   * The sink gets connected(ids), gone(ids), report(ids, reportId, bytes) and
   * failed(text), ids being { vendorId, productId }.
   */
  function webhid(hid) {
    function usable(d) {
      return !!find(d.vendorId, d.productId) && (d.collections || []).some(function (c) {
        // generic desktop, multi-axis controller
        return c.usagePage === 1 && c.usage === 8;
      });
    }
    return {
      request: function () {
        return hid.requestDevice({
          filters: DEVICES.map(function (d) {
            return { vendorId: d.vendorId, productId: d.productId, usagePage: 1, usage: 8 };
          })
        });
      },
      start: function (sink) {
        var stopped = false, open = [];
        function entry(d) { return open.filter(function (o) { return o.device === d; })[0]; }
        function add(d) {
          if (stopped || !usable(d) || entry(d)) return;
          var o = { device: d, listener: null };
          open.push(o);
          Promise.resolve(d.opened ? null : d.open()).then(function () {
            if (stopped || entry(d) !== o) return;
            o.listener = function (e) {
              sink.report(d, e.reportId, new Uint8Array(e.data.buffer, e.data.byteOffset, e.data.byteLength));
            };
            d.addEventListener("inputreport", o.listener);
            sink.connected(d);
          }, function (err) {
            if (entry(d) === o) open.splice(open.indexOf(o), 1);
            sink.failed("The 3D mouse could not be opened: " + ((err && err.message) || err));
          });
        }
        function remove(o) {
          if (o.listener) o.device.removeEventListener("inputreport", o.listener);
          open.splice(open.indexOf(o), 1);
        }
        function added(e) { add(e.device); }
        function removed(e) {
          var o = entry(e.device);
          if (!o) return;
          remove(o);
          sink.gone(e.device);
        }
        hid.addEventListener("connect", added);
        hid.addEventListener("disconnect", removed);
        function refresh() {
          return hid.getDevices().then(function (devices) { devices.forEach(add); }, function () { /* not allowed */ });
        }
        refresh();
        return {
          refresh: refresh,
          stop: function () {
            stopped = true;
            hid.removeEventListener("connect", added);
            hid.removeEventListener("disconnect", removed);
            open.slice().forEach(remove);
          }
        };
      }
    };
  }

  /**
   * Drives a viewer from a source. options: source, settings (normalized),
   * active() (the viewer can be moved now), frame(callback) (as
   * requestAnimationFrame), apply(values, seconds, first) – values as from
   * motion() –, rest() (the motion ended), button(action), connected(count),
   * failed(text). Returns { request(), stop() }.
   */
  function control(options) {
    var readers = {}, count = 0, values = [0, 0, 0, 0, 0, 0], running = false, stopped = false;
    function key(ids) { return ids.vendorId + ":" + ids.productId; }
    function still() { return values.every(function (v) { return v === 0; }); }
    function halt() {
      values = [0, 0, 0, 0, 0, 0];
      if (running) options.rest();
      running = false;
    }
    function run() {
      if (running || still()) return;
      running = true;
      var last = null, first = true;
      function tick(time) {
        if (stopped || !running) return;
        if (still() || !options.active()) { halt(); return; }
        var seconds = last === null ? 1 / 60 : Math.max(0, Math.min(0.1, (time - last) / 1000));
        last = time;
        options.apply(values, seconds, first);
        first = false;
        options.frame(tick);
      }
      options.frame(tick);
    }
    function known(ids) {
      var device = find(ids.vendorId, ids.productId);
      if (device && !readers[key(ids)]) {
        readers[key(ids)] = reader(device);
        count++;
        options.connected(count);
      }
      return readers[key(ids)];
    }
    var session = options.source.start({
      connected: function (ids) { if (!stopped) known(ids); },
      gone: function (ids) {
        if (!readers[key(ids)]) return;
        delete readers[key(ids)];
        count--;
        halt();
        options.connected(count);
      },
      report: function (ids, reportId, bytes) {
        if (stopped) return;
        var one = known(ids), got = one && one.report(reportId, bytes);
        if (!got) return;
        if (!options.active()) { halt(); return; }
        got.actions.forEach(options.button);
        values = motion(got.raw, options.settings);
        run();
      },
      failed: function (text) { if (!stopped) options.failed(text); }
    });
    Promise.resolve(session.refresh()).then(function () { if (!stopped) options.connected(count); });
    return {
      request: function () {
        if (!options.source.request) return;
        options.source.request().then(session.refresh, function (err) {
          options.failed("The 3D mouse was not connected: " + ((err && err.message) || err));
        });
      },
      stop: function () {
        halt();
        stopped = true;
        session.stop();
      }
    };
  }

  window.TeamCraftSpaceMouse = {
    DEVICES: DEVICES, find: find, decode: decode, reader: reader, normalize: normalize, motion: motion,
    turn: turn, orbit: orbit, stopFactor: stopFactor, webhid: webhid, control: control
  };
})();
