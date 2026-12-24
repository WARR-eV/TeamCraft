/* SPDX-License-Identifier: MPL-2.0 */
// TeamCraft 3D preview: a small self-contained WebGL2 viewer.
//
// The server converts every supported file (meshes, point clouds, STEP) into
// one compact binary mesh ("TCMESH01", see src/mesh.rs); this viewer only
// draws it – nothing is parsed or tessellated in the browser. Simulation
// results carry scalar fields; the viewer colours them with a colour map and
// shows a legend (with a field selector) right above the canvas.
//
// Web pages mount the viewer through data attributes on #viewer-canvas; the
// desktop app calls TeamCraftViewer.mount(canvas, options) with its own loader.
//
// Mouse: drag = rotate, right or middle drag (or Shift/Ctrl + drag) = pan –
// which button does what is the *Mouse* setting below the canvas (#459) –,
// wheel = zoom, double-click = reset. Touch: one finger rotates, two fingers
// pan and pinch zooms. Keyboard (canvas focused): arrows rotate, Shift +
// arrows pan, +/- zoom, 0 resets. Below the canvas a section plane (X, Y or
// Z, position, side) cuts the model open.
(function () {
  "use strict";

  var MAGIC = "TCMESH01";
  // an assembly: every part once with its placements (src/mesh/instanced.rs)
  var INSTANCED = "TCMESH02";
  // one occurrence: u32 part, 9 rotation and 3 translation values (f32)
  var RECORD = 13;
  // the most triangles one STL file is written with (50 bytes each, in memory)
  var STL_TRIANGLES = 15000000;

  /**
   * Why a TCMESH01 buffer (see Mesh::encode: magic, vertex and index counts,
   * parts, flags, bounds, then the arrays) cannot be shown, or null. An
   * empty, cut-off or invalid model must end in a message, never in a
   * silently empty canvas (#290).
   */
  function checkMesh(buffer) {
    var none = "The server sent no 3D model.";
    if (!buffer || typeof buffer.byteLength !== "number" || buffer.byteLength < 48) return none;
    var magic = String.fromCharCode.apply(null, new Uint8Array(buffer, 0, 8));
    if (magic !== MAGIC && magic !== INSTANCED) return none;
    var instanced = magic === INSTANCED;
    if (instanced && buffer.byteLength < 56) return none;
    var dv = new DataView(buffer);
    var vertices = dv.getUint32(8, true), indices = dv.getUint32(12, true), flags = dv.getUint32(20, true);
    if (!vertices) return "The model is empty – the file has no geometry the preview can show.";
    if (indices % 3) return "The model is damaged (an incomplete triangle).";
    var need = (instanced ? 56 + dv.getUint32(48, true) * 16 + dv.getUint32(52, true) * RECORD * 4 : 48) +
      vertices * 12 + indices * 4 + (flags & 1 ? vertices * 3 : 0);
    if (buffer.byteLength < need) {
      return "The model was cut off while loading (" + buffer.byteLength + " of at least " + need + " bytes) – try again.";
    }
    for (var b = 0; b < 6; b++) {
      if (!isFinite(dv.getFloat32(24 + b * 4, true))) {
        return "The model has invalid coordinates (NaN or infinite) and cannot be shown.";
      }
    }
    return null;
  }

  /**
   * What an assembly preview does not show as it is (`left`: total, tooLarge,
   * failed, otherState from the mesh), or "" when it shows everything. `count` writes a number.
   */
  function leftOutNote(left, count) {
    if (!left) return "";
    var notes = [];
    if (left.tooLarge) {
      notes.push(count(left.total - left.tooLarge - left.failed) + " of " + count(left.total) +
        " parts shown – the assembly is too large for the preview.");
    }
    if (left.failed) {
      notes.push(count(left.failed) + (left.failed === 1 ? " part" : " parts") + " could not be converted.");
    }
    if (left.otherState) {
      notes.push(count(left.otherState) + (left.otherState === 1 ? " part is" : " parts are") +
        " shown as last saved – the shape in this model state cannot be read.");
    }
    return notes.join(" ");
  }

  /** Whether parts of an assembly are missing from its preview. */
  function incomplete(left) {
    return !!(left && (left.tooLarge || left.failed));
  }

  /**
   * The mouse schemes of the viewer (#459): which drag rotates and which pans.
   * In every scheme a plain left drag rotates, and Shift or Ctrl + left drag
   * and a drag with the left and right button held pan – the combinations
   * people try first. The choice is kept per browser (localStorage).
   */
  var MOUSE_SCHEMES = [
    { id: "left-rotate", label: "Left drag rotates · right or middle pans" },
    { id: "right-rotate", label: "Right drag rotates · middle pans" },
    { id: "middle-rotate", label: "Middle drag rotates · Shift + middle pans" },
    { id: "middle-pan", label: "Middle drag pans · Shift + middle rotates" }
  ];
  var MOUSE_KEY = "teamcraft-viewer-mouse";

  /**
   * What a drag does in `scheme`: "rotate", "pan" or null (no button held).
   * `buttons` is PointerEvent.buttons (1 left, 2 right, 4 middle); an unknown
   * scheme is the first one.
   */
  function dragAction(scheme, buttons, shift, ctrl) {
    var left = (buttons & 1) !== 0, right = (buttons & 2) !== 0, middle = (buttons & 4) !== 0;
    if (!left && !right && !middle) return null;
    if (left && right) return "pan";
    var leftDrag = shift || ctrl ? "pan" : "rotate";
    switch (scheme) {
      case "right-rotate":
        if (right) return "rotate";
        if (middle) return "pan";
        return leftDrag;
      case "middle-rotate":
        if (middle) return shift ? "pan" : "rotate";
        if (right) return "pan";
        return leftDrag;
      case "middle-pan":
        if (middle) return shift ? "rotate" : "pan";
        if (right) return "pan";
        return leftDrag;
      default:
        if (middle || right) return "pan";
        return leftDrag;
    }
  }

  /**
   * Why a parsed model cannot be exported as STL, or null when it can (#526):
   * STL holds triangles only, so a point cloud has nothing to export and a
   * simulation result would lose its result fields (the export is hidden).
   */
  function stlExportBlocker(mesh) {
    if (!mesh || !mesh.indices || !mesh.indices.length) return "There are no triangles to export.";
    if (mesh.fields && mesh.fields.length) {
      return "STL keeps only the shape, not the result field" + (mesh.fields.length > 1 ? "s" : "") +
        " – download the result file instead.";
    }
    if (mesh.groups && triangleCount(mesh) > STL_TRIANGLES) {
      return "The assembly has too many triangles for one STL file – export its parts instead.";
    }
    return null;
  }

  /**
   * Text and aria-pressed of the up-axis toggle (#526): a toggle button
   * "Z up", pressed while the model is shown Z-up (the default) and not
   * pressed while it is shown Y-up. The visible text is the accessible name
   * and stays the same – the state is aria-pressed (and its style), never a
   * changed label, so a voice-control user can always say "click Z up"
   * (WCAG 2.5.3 Label in Name).
   */
  function upToggle(zUp) {
    return { text: "Z up", pressed: zUp ? "true" : "false" };
  }

  /**
   * The *Export STL* button once the model is shown (`info` from onReady):
   * enabled, or removed when the model cannot be exported as STL
   * (stlExportBlocker) – a result mesh would lose its field (#526). An STL
   * of an incomplete assembly preview says so on the button (info.stlNote).
   */
  function showStlButton(btn, info) {
    if (!btn) return;
    if (info && info.stlBlocker) return btn.remove();
    if (info && info.stlNote) btn.title = info.stlNote;
    btn.disabled = false;
  }

  /** The stored mouse scheme, or the first one. */
  function storedMouseScheme() {
    var id = null;
    try { id = window.localStorage.getItem(MOUSE_KEY); } catch (e) { /* blocked */ }
    return MOUSE_SCHEMES.some(function (s) { return s.id === id; }) ? id : MOUSE_SCHEMES[0].id;
  }

  // Numbers and dates as the page's language writes them (shared/js/locale.js,
  // loaded before this script; the unit tests run the viewer without it).
  function locale() {
    return window.TeamCraftLocale || {
      decimal: String,
      language: function () {},
      locale: function () {},
      listSeparator: function () { return ", "; }
    };
  }

  /**
   * A parsed model from a TCMESH01 or TCMESH02 buffer. An assembly of the
   * second kind also has `groups` (per part: its index range, vertex range,
   * occurrences and box) and `records` (the placements); its `indices` count
   * through all parts.
   */
  function parseMesh(buffer) {
    var problem = checkMesh(buffer);
    if (problem) throw new Error(problem);
    if (String.fromCharCode.apply(null, new Uint8Array(buffer, 0, 8)) === INSTANCED) return parseInstanced(buffer);
    var dv = new DataView(buffer);
    var vertices = dv.getUint32(8, true), indices = dv.getUint32(12, true);
    var parts = dv.getUint32(16, true), flags = dv.getUint32(20, true);
    var bounds = [];
    for (var i = 0; i < 6; i++) bounds.push(dv.getFloat32(24 + i * 4, true));
    var at = 48;
    var positions = new Float32Array(buffer, at, vertices * 3);
    at += vertices * 12;
    var index = indices ? new Uint32Array(buffer, at, indices) : null;
    at += indices * 4;
    var colors = flags & 1 ? new Uint8Array(buffer, at, vertices * 3) : null;
    if (colors) at += vertices * 3;
    // flag 2: scalar result fields (simulation results), see Mesh::encode
    var fields = [];
    if (flags & 2) {
      at = Math.ceil(at / 4) * 4;
      var text = function () {
        var n = dv.getUint32(at, true);
        var s = new TextDecoder().decode(new Uint8Array(buffer, at + 4, n));
        at += 4 + n;
        return s;
      };
      var count = dv.getUint32(at, true);
      at += 4;
      for (var f = 0; f < count && f < 8; f++) {
        var name = text(), unit = text();
        at = Math.ceil(at / 4) * 4;
        var min = dv.getFloat32(at, true), max = dv.getFloat32(at + 4, true);
        at += 8;
        fields.push({ name: name, unit: unit, min: min, max: max, values: new Float32Array(buffer, at, vertices) });
        at += vertices * 4;
      }
    }
    // flag 8: a thinned point cloud, the points in the file (u64) after the fields
    var thinned = null;
    if (flags & 8) {
      at = Math.ceil(at / 4) * 4;
      if (at + 8 <= buffer.byteLength) thinned = dv.getUint32(at, true) + dv.getUint32(at + 4, true) * 4294967296;
      at += 8;
    }
    // flag 16: parts of an assembly left out, after the point count
    var leftOut = null;
    if (flags & 16) {
      at = Math.ceil(at / 4) * 4;
      if (at + 16 <= buffer.byteLength) {
        leftOut = { total: dv.getUint32(at, true), tooLarge: dv.getUint32(at + 4, true), failed: dv.getUint32(at + 8, true), otherState: dv.getUint32(at + 12, true) };
      }
    }
    // flag 4: partial preview, face counts in the last 8 bytes (after the fields)
    var faces = flags & 4 && buffer.byteLength >= 56
      ? { shown: dv.getUint32(buffer.byteLength - 8, true), total: dv.getUint32(buffer.byteLength - 4, true) }
      : null;
    return { positions: positions, indices: index, colors: colors, parts: parts, bounds: bounds, fields: fields, faces: faces, thinned: thinned, leftOut: leftOut };
  }

  function parseInstanced(buffer) {
    var damaged = "The model is damaged (a part or placement lies outside the data).";
    var dv = new DataView(buffer);
    var vertices = dv.getUint32(8, true), indices = dv.getUint32(12, true);
    var bodies = dv.getUint32(16, true), flags = dv.getUint32(20, true);
    var bounds = [];
    for (var i = 0; i < 6; i++) bounds.push(dv.getFloat32(24 + i * 4, true));
    var parts = dv.getUint32(48, true), instances = dv.getUint32(52, true);
    var at = 56 + parts * 16;
    var records = new Float32Array(buffer, at, instances * RECORD);
    var owner = new Uint32Array(buffer, at, instances * RECORD);
    at += instances * RECORD * 4;
    var positions = new Float32Array(buffer, at, vertices * 3);
    at += vertices * 12;
    var index = new Uint32Array(new Uint32Array(buffer, at, indices));
    at += indices * 4;
    var colors = flags & 1 ? new Uint8Array(buffer, at, vertices * 3) : null;
    if (colors) at += vertices * 3;
    var groups = [], usedVertices = 0, usedIndices = 0;
    for (var p = 0; p < parts; p++) {
      var head = 56 + p * 16;
      var g = {
        firstVertex: dv.getUint32(head, true), vertexCount: dv.getUint32(head + 4, true),
        firstIndex: dv.getUint32(head + 8, true), indexCount: dv.getUint32(head + 12, true),
        first: 0, count: 0, box: [Infinity, Infinity, Infinity, -Infinity, -Infinity, -Infinity]
      };
      // the parts follow one another
      if (g.firstVertex !== usedVertices || g.firstIndex !== usedIndices) throw new Error(damaged);
      usedVertices += g.vertexCount;
      usedIndices += g.indexCount;
      if (usedVertices > vertices || usedIndices > indices) throw new Error(damaged);
      for (var k = g.firstIndex; k < g.firstIndex + g.indexCount; k++) {
        if (index[k] >= g.vertexCount) throw new Error(damaged);
        index[k] += g.firstVertex;
      }
      for (var v = g.firstVertex * 3; v < (g.firstVertex + g.vertexCount) * 3; v++) {
        var axis = v % 3;
        if (positions[v] < g.box[axis]) g.box[axis] = positions[v];
        if (positions[v] > g.box[axis + 3]) g.box[axis + 3] = positions[v];
      }
      groups.push(g);
    }
    // the occurrences come grouped by part
    var last = 0;
    for (var n = 0; n < instances; n++) {
      var part = owner[n * RECORD];
      if (part >= parts || part < last) throw new Error(damaged);
      last = part;
      if (!groups[part].count) groups[part].first = n;
      groups[part].count++;
    }
    var leftOut = null;
    if (flags & 16) {
      at = Math.ceil(at / 4) * 4;
      if (at + 16 <= buffer.byteLength) {
        leftOut = { total: dv.getUint32(at, true), tooLarge: dv.getUint32(at + 4, true), failed: dv.getUint32(at + 8, true), otherState: dv.getUint32(at + 12, true) };
      }
    }
    return {
      positions: positions, indices: index, colors: colors, parts: bodies, bounds: bounds, fields: [],
      faces: null, thinned: null, leftOut: leftOut, groups: groups, records: records
    };
  }

  /**
   * What is drawn: one entry per occurrence with its index range and its
   * placement `m` (rows of the rotation, then the translation; a point p
   * lands at p·R + t). A model without placements is one entry with m null.
   */
  function placements(mesh) {
    if (!mesh.groups) return [{ from: 0, to: mesh.indices.length, m: null, box: null }];
    var out = [];
    mesh.groups.forEach(function (g) {
      for (var n = g.first; n < g.first + g.count; n++) {
        out.push({
          from: g.firstIndex, to: g.firstIndex + g.indexCount,
          m: mesh.records.subarray(n * RECORD + 1, (n + 1) * RECORD), box: g.box
        });
      }
    });
    return out;
  }

  /** Triangles drawn, every occurrence counted. */
  function triangleCount(mesh) {
    if (!mesh.groups) return mesh.indices.length / 3;
    return mesh.groups.reduce(function (sum, g) { return sum + g.indexCount / 3 * g.count; }, 0);
  }

  function determinant(m) {
    return m[0] * (m[4] * m[8] - m[5] * m[7]) - m[1] * (m[3] * m[8] - m[5] * m[6]) + m[2] * (m[3] * m[7] - m[4] * m[6]);
  }

  // The ray (o, d) in the coordinates of a placed part; the ray parameter of
  // a point stays the same. Null for a flattened (not invertible) placement.
  function intoPart(m, o, d) {
    var det = determinant(m);
    if (!det || !isFinite(det)) return null;
    var inv = [
      (m[4] * m[8] - m[5] * m[7]) / det, (m[2] * m[7] - m[1] * m[8]) / det, (m[1] * m[5] - m[2] * m[4]) / det,
      (m[5] * m[6] - m[3] * m[8]) / det, (m[0] * m[8] - m[2] * m[6]) / det, (m[2] * m[3] - m[0] * m[5]) / det,
      (m[3] * m[7] - m[4] * m[6]) / det, (m[1] * m[6] - m[0] * m[7]) / det, (m[0] * m[4] - m[1] * m[3]) / det
    ];
    function turn(v) {
      return [0, 1, 2].map(function (i) { return v[0] * inv[i] + v[1] * inv[3 + i] + v[2] * inv[6 + i]; });
    }
    return { o: turn([o[0] - m[9], o[1] - m[10], o[2] - m[11]]), d: turn(d) };
  }

  // Whether the ray enters the box before `best`.
  function reaches(box, o, d, best) {
    var near = 0, far = best;
    for (var i = 0; i < 3; i++) {
      var a = (box[i] - o[i]) / d[i], b = (box[i + 3] - o[i]) / d[i];
      if (a > b) { var swap = a; a = b; b = swap; }
      // NaN (a ray in the plane of a side) narrows nothing
      if (a > near) near = a;
      if (b < far) far = b;
    }
    return near <= far * (1 + 1e-6) + 1e-9;
  }

  /**
   * The model point where the ray from `o` along `d` first meets a triangle
   * that `plane` (the section, or null) does not cut away, or null
   * (Möller–Trumbore).
   */
  function rayHit(mesh, o, d, plane) {
    var p = mesh.positions, idx = mesh.indices, best = Infinity, found = null;
    placements(mesh).forEach(function (place) {
      var ray = place.m ? intoPart(place.m, o, d) : { o: o, d: d };
      if (!ray || (place.box && !reaches(place.box, ray.o, ray.d, best))) return;
      var lo = ray.o, ld = ray.d;
      for (var t = place.from; t < place.to; t += 3) {
        var a = idx[t] * 3, b = idx[t + 1] * 3, e = idx[t + 2] * 3;
        var e1x = p[b] - p[a], e1y = p[b + 1] - p[a + 1], e1z = p[b + 2] - p[a + 2];
        var e2x = p[e] - p[a], e2y = p[e + 1] - p[a + 1], e2z = p[e + 2] - p[a + 2];
        var px = ld[1] * e2z - ld[2] * e2y, py = ld[2] * e2x - ld[0] * e2z, pz = ld[0] * e2y - ld[1] * e2x;
        var det = e1x * px + e1y * py + e1z * pz;
        if (Math.abs(det) < 1e-12) continue;
        var inv = 1 / det;
        var sx = lo[0] - p[a], sy = lo[1] - p[a + 1], sz = lo[2] - p[a + 2];
        var u = (sx * px + sy * py + sz * pz) * inv;
        if (u < 0 || u > 1) continue;
        var qx = sy * e1z - sz * e1y, qy = sz * e1x - sx * e1z, qz = sx * e1y - sy * e1x;
        var v = (ld[0] * qx + ld[1] * qy + ld[2] * qz) * inv;
        if (v < 0 || u + v > 1) continue;
        var dist = (e2x * qx + e2y * qy + e2z * qz) * inv;
        if (dist <= 0 || dist >= best) continue;
        var hit = [o[0] + d[0] * dist, o[1] + d[1] * dist, o[2] + d[2] * dist];
        if (plane && hit[0] * plane[0] + hit[1] * plane[1] + hit[2] * plane[2] > plane[3]) continue;
        best = dist;
        found = hit;
      }
    });
    return found;
  }

  /**
   * Binary STL of the shown triangles, in model coordinates as in the file
   * (STL has no units: STEP exports are usually millimetres). Occurrences are
   * written out; a mirrored one is turned so that its normals point outwards.
   */
  function stlBytes(mesh) {
    var p = mesh.positions, idx = mesh.indices, count = triangleCount(mesh);
    var buffer = new ArrayBuffer(84 + count * 50), dv = new DataView(buffer);
    var header = "TeamCraft STL export" + (incomplete(mesh.leftOut) ? " (incomplete assembly)" : "");
    for (var h = 0; h < header.length; h++) dv.setUint8(h, header.charCodeAt(h));
    dv.setUint32(80, count, true);
    var o = 84;
    var corner = [new Float32Array(3), new Float32Array(3), new Float32Array(3)];
    placements(mesh).forEach(function (place) {
      var m = place.m, mirrored = m && determinant(m) < 0;
      for (var t = place.from; t < place.to; t += 3) {
        for (var v = 0; v < 3; v++) {
          var k = idx[t + (mirrored && v ? 3 - v : v)] * 3;
          var x = p[k], y = p[k + 1], z = p[k + 2], c = corner[v];
          c[0] = m ? x * m[0] + y * m[3] + z * m[6] + m[9] : x;
          c[1] = m ? x * m[1] + y * m[4] + z * m[7] + m[10] : y;
          c[2] = m ? x * m[2] + y * m[5] + z * m[8] + m[11] : z;
        }
        var a = corner[0], b = corner[1], e = corner[2];
        var ux = b[0] - a[0], uy = b[1] - a[1], uz = b[2] - a[2];
        var vx = e[0] - a[0], vy = e[1] - a[1], vz = e[2] - a[2];
        var nx = uy * vz - uz * vy, ny = uz * vx - ux * vz, nz = ux * vy - uy * vx;
        var l = Math.hypot(nx, ny, nz) || 1;
        dv.setFloat32(o, nx / l, true); dv.setFloat32(o + 4, ny / l, true); dv.setFloat32(o + 8, nz / l, true);
        for (var w = 0; w < 3; w++) {
          dv.setFloat32(o + 12 + w * 12, corner[w][0], true);
          dv.setFloat32(o + 16 + w * 12, corner[w][1], true);
          dv.setFloat32(o + 20 + w * 12, corner[w][2], true);
        }
        dv.setUint16(o + 48, 0, true);
        o += 50;
      }
    });
    return buffer;
  }

  /**
   * Shows a model on `canvas`.
   *
   * options.load      () => Promise<ArrayBuffer> – the TCMESH01 or TCMESH02 mesh
   * options.statusEl, options.resetBtn, options.upBtn – optional elements
   * options.overlayEl optional element over the canvas: shows "Loading …" and
   *                   every error on the canvas itself, so a failed preview is
   *                   never just an empty (dark) canvas; hidden once the model
   *                   is shown
   * options.onReady   called when the model is shown
   * options.onError   called with the text of every error the viewer shows
   *                   (after the overlay shows it): the desktop adds *Report…*
   *
   * Returns { exportStl() → ArrayBuffer (binary STL), dispose() }.
   */
  function mount(canvas, options) {
    options = options || {};
    var statusEl = options.statusEl || null;
    var resetBtn = options.resetBtn || null;
    var upBtn = options.upBtn || null;
    var disposed = false;
    var windowListeners = [];

    var overlayEl = options.overlayEl || null;

    function setStatus(text, isError) {
      if (!statusEl || disposed) return;
      statusEl.textContent = text;
      statusEl.className = isError ? "flash flash-error" : "small muted";
    }

    // The state on the canvas: "busy" (loading), "error", or null (hidden).
    function overlay(text, kind) {
      if (!overlayEl || disposed) return;
      overlayEl.textContent = "";
      overlayEl.hidden = !kind;
      overlayEl.className = "viewer-overlay" + (kind ? " is-" + kind : "");
      if (!kind) return;
      overlayEl.setAttribute("role", kind === "error" ? "alert" : "status");
      var msg = document.createElement("span");
      msg.textContent = text;
      overlayEl.appendChild(msg);
    }

    // Every way the preview can fail ends here: a message in the status line
    // and on the canvas, and data-ready="error" for scripts and tests.
    function fail(text) {
      if (disposed) return;
      canvas.setAttribute("data-ready", "error");
      setStatus(text, true);
      overlay(text, "error");
      if (options.onError) {
        try { options.onError(text); } catch (e) { /* the caller's hook never stops the viewer */ }
      }
    }

    // ---------------------------------------------------------------- colour map

    // Perceptually uniform (after matplotlib's "viridis", CC0); the same
    // stops as COLOR_MAP in src/mesh.rs. 256-entry lookup table.
    var STOPS = [[68, 1, 84], [71, 45, 123], [59, 82, 139], [44, 114, 142], [33, 145, 140],
      [40, 174, 128], [94, 201, 98], [173, 220, 48], [253, 231, 37]];
    var LUT = new Uint8Array(256 * 3);
    for (var li = 0; li < 256; li++) {
      var x = li / 255 * (STOPS.length - 1), si = Math.min(Math.floor(x), STOPS.length - 2), sf = x - si;
      for (var lc = 0; lc < 3; lc++) LUT[li * 3 + lc] = Math.round(STOPS[si][lc] + (STOPS[si + 1][lc] - STOPS[si][lc]) * sf);
    }
    var NO_VALUE = [176, 188, 200];

    function fieldColors(field, out) {
      var v = field.values, lo = field.min, span = field.max > field.min ? field.max - field.min : 1;
      for (var i = 0; i < v.length; i++) {
        var o = i * 3, val = v[i];
        if (val !== val || val === Infinity || val === -Infinity) {
          out[o] = NO_VALUE[0]; out[o + 1] = NO_VALUE[1]; out[o + 2] = NO_VALUE[2];
          continue;
        }
        var k = Math.max(0, Math.min(255, Math.round((val - lo) / span * 255))) * 3;
        out[o] = LUT[k]; out[o + 1] = LUT[k + 1]; out[o + 2] = LUT[k + 2];
      }
      return out;
    }

    function formatValue(v) {
      if (v === 0) return "0";
      var a = Math.abs(v);
      if (a >= 1e5 || a < 1e-3) return locale().decimal(v.toExponential(3));
      return Number(v.toPrecision(4)).toLocaleString(locale().language());
    }

    // Legend above the canvas: field (selector when there are several), min, bar, max.
    function legend(mesh, onSelect) {
      var el = document.createElement("div");
      el.className = "viewer-legend";
      // a named group: a plain div's aria-label is not announced
      el.setAttribute("role", "group");
      var label;
      if (mesh.fields.length > 1) {
        label = document.createElement("select");
        label.className = "small";
        label.setAttribute("aria-label", "Result field");
        mesh.fields.forEach(function (f, i) {
          var opt = document.createElement("option");
          opt.value = String(i);
          opt.textContent = f.name + (f.unit ? " [" + f.unit + "]" : "");
          label.appendChild(opt);
        });
        label.addEventListener("change", function () { onSelect(Number(label.value)); });
      } else {
        label = document.createElement("strong");
        label.className = "viewer-legend-name";
      }
      var lo = document.createElement("span"), hi = document.createElement("span");
      lo.className = hi.className = "viewer-legend-value";
      var bar = document.createElement("canvas");
      bar.className = "viewer-legend-bar";
      bar.width = 256;
      bar.height = 1;
      bar.setAttribute("aria-hidden", "true");
      var ctx = bar.getContext("2d");
      if (ctx) {
        var img = ctx.createImageData(256, 1);
        for (var i = 0; i < 256; i++) {
          img.data[i * 4] = LUT[i * 3]; img.data[i * 4 + 1] = LUT[i * 3 + 1];
          img.data[i * 4 + 2] = LUT[i * 3 + 2]; img.data[i * 4 + 3] = 255;
        }
        ctx.putImageData(img, 0, 0);
      }
      el.appendChild(label);
      el.appendChild(lo);
      el.appendChild(bar);
      el.appendChild(hi);
      function show(f) {
        if (label.tagName === "STRONG") label.textContent = f.name;
        var unit = f.unit ? " " + f.unit : "";
        lo.textContent = formatValue(f.min) + unit;
        hi.textContent = formatValue(f.max) + unit;
        el.setAttribute("aria-label", f.name + ": colour scale from " + lo.textContent + " to " + hi.textContent);
      }
      return { el: el, show: show };
    }

    // ---------------------------------------------------------------- math

    function multiply(a, b) {
      var out = new Float32Array(16);
      for (var c = 0; c < 4; c++) {
        for (var r = 0; r < 4; r++) {
          var s = 0;
          for (var k = 0; k < 4; k++) s += a[k * 4 + r] * b[c * 4 + k];
          out[c * 4 + r] = s;
        }
      }
      return out;
    }

    function perspective(fovy, aspect, near, far) {
      var f = 1 / Math.tan(fovy / 2), nf = 1 / (near - far);
      return new Float32Array([f / aspect, 0, 0, 0, 0, f, 0, 0, 0, 0, (far + near) * nf, -1, 0, 0, 2 * far * near * nf, 0]);
    }

    function translation(x, y, z) {
      return new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, x, y, z, 1]);
    }

    function rotationX(a) {
      var c = Math.cos(a), s = Math.sin(a);
      return new Float32Array([1, 0, 0, 0, 0, c, s, 0, 0, -s, c, 0, 0, 0, 0, 1]);
    }

    function rotationY(a) {
      var c = Math.cos(a), s = Math.sin(a);
      return new Float32Array([c, 0, -s, 0, 0, 1, 0, 0, s, 0, c, 0, 0, 0, 0, 1]);
    }

    // ---------------------------------------------------------------- colours

    function cssColor(name, fallback) {
      // From the canvas: an element with its own data-skin paints that skin.
      var raw = getComputedStyle(canvas).getPropertyValue(name).trim();
      var m = /^#([0-9a-f]{6})$/i.exec(raw);
      if (!m) return fallback;
      var v = parseInt(m[1], 16);
      return [((v >> 16) & 255) / 255, ((v >> 8) & 255) / 255, (v & 255) / 255];
    }

    // ---------------------------------------------------------------- renderer

    // what mount() returns when the 3D view cannot start at all
    var inert = {
      exportStl: function () { throw new Error("The 3D view is not available."); },
      compare: function () { throw new Error("The 3D view is not available."); },
      dispose: function () { disposed = true; }
    };
    var gl = canvas.getContext("webgl2", { antialias: true });
    if (!gl) {
      fail("Your browser does not support WebGL 2 – download the file to view it.");
      return inert;
    }
    // The GPU process may give up on a model (too large for its memory, a
    // driver reset – seen as a silent black canvas in WebKit): say so.
    canvas.addEventListener("webglcontextlost", function (e) {
      e.preventDefault();
      drawable = null;
      fail("The graphics driver stopped the 3D view (WebGL context lost) – the model may be too large for this " +
        "computer. Open the 3D viewer again to retry.");
    });

    // Flat shading from screen-space derivatives: no normals have to be
    // transferred, and every face is lit from the viewer's side.
    // Section plane (model coordinates): fragments on its positive side are
    // cut away, so the inside shows; cut faces seen from behind stay dark.
    // aX, aY, aZ, aT place an occurrence (p·R + t); identity otherwise
    var VERT = "#version 300 es\nin vec3 aPos; in vec3 aCol; in vec3 aX; in vec3 aY; in vec3 aZ; in vec3 aT;\n" +
      "uniform mat4 uMvp; uniform mat4 uMv; uniform float uSize; out vec3 vView; out vec3 vCol; out vec3 vModel;\n" +
      "void main() { vec3 p = aPos.x * aX + aPos.y * aY + aPos.z * aZ + aT;\n" +
      "  vCol = aCol; vModel = p; vView = (uMv * vec4(p, 1.0)).xyz; gl_Position = uMvp * vec4(p, 1.0); gl_PointSize = uSize; }";
    var FRAG = "#version 300 es\nprecision highp float; in vec3 vView; in vec3 vCol; in vec3 vModel;\n" +
      "uniform bool uPoints; uniform bool uClipOn; uniform vec4 uClip; uniform float uAlpha; out vec4 frag;\n" +
      "void main() { if (uClipOn && dot(vModel, uClip.xyz) > uClip.w) discard;\n" +
      "  if (uPoints) { frag = vec4(vCol, 1.0); return; }\n" +
      "  vec3 n = normalize(cross(dFdx(vView), dFdy(vView)));\n" +
      "  float d = max(dot(n, normalize(vec3(0.35, 0.55, 1.0))), 0.0);\n" +
      "  float rim = pow(1.0 - max(n.z, 0.0), 3.0) * 0.18;\n" +
      "  frag = vec4(vCol * (0.25 + 0.75 * d) + rim, uAlpha); }";

    function shader(type, source) {
      var s = gl.createShader(type);
      gl.shaderSource(s, source);
      gl.compileShader(s);
      if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(s));
      return s;
    }

    var program;
    try {
      program = gl.createProgram();
      gl.attachShader(program, shader(gl.VERTEX_SHADER, VERT));
      gl.attachShader(program, shader(gl.FRAGMENT_SHADER, FRAG));
      gl.linkProgram(program);
      // an unlinked program draws nothing: a black canvas without a word
      if (!gl.getProgramParameter(program, gl.LINK_STATUS) && !gl.isContextLost()) {
        throw new Error(gl.getProgramInfoLog(program) || "the shaders did not link");
      }
    } catch (e) {
      fail("The 3D view could not start on this graphics driver: " + ((e && e.message) || e));
      return inert;
    }
    var loc = {
      pos: gl.getAttribLocation(program, "aPos"),
      col: gl.getAttribLocation(program, "aCol"),
      place: ["aX", "aY", "aZ", "aT"].map(function (n) { return gl.getAttribLocation(program, n); }),
      mvp: gl.getUniformLocation(program, "uMvp"),
      mv: gl.getUniformLocation(program, "uMv"),
      size: gl.getUniformLocation(program, "uSize"),
      points: gl.getUniformLocation(program, "uPoints"),
      clipOn: gl.getUniformLocation(program, "uClipOn"),
      clip: gl.getUniformLocation(program, "uClip"),
      alpha: gl.getUniformLocation(program, "uAlpha")
    };
    function unplaced() {
      gl.vertexAttrib3f(loc.place[0], 1, 0, 0);
      gl.vertexAttrib3f(loc.place[1], 0, 1, 0);
      gl.vertexAttrib3f(loc.place[2], 0, 0, 1);
      gl.vertexAttrib3f(loc.place[3], 0, 0, 0);
    }
    unplaced();
    // Graphical comparison: another version drawn as a translucent red ghost
    // over the model, in the same model coordinates.
    var ghost = null;
    // axis: -1 = off, 0/1/2 = X/Y/Z; at: 0..1 of the model's extent on it
    var section = { axis: -1, at: 0.5, flip: false };
    // Point-to-point measurement: picked model points (0–2) and the decimals
    // shown (remembered per browser).
    var measure = { on: false, points: [], decimals: 2 };
    // 3D notes of the shown version (options.notes: list/add/remove)
    var notes = [];
    var noting = false;
    var notesApi = options.notes || null;
    try {
      var savedDecimals = Number(window.localStorage.getItem("teamcraft-viewer-decimals"));
      if (savedDecimals >= 0 && savedDecimals <= 6) measure.decimals = savedDecimals;
    } catch (e) { /* storage blocked: the default */ }
    // what the last frame used, for picking: rotation, projection scale, aspect
    var lastFrame = null;
    var markerBuffer = gl.createBuffer();
    var markerVao = gl.createVertexArray();
    gl.bindVertexArray(markerVao);
    gl.bindBuffer(gl.ARRAY_BUFFER, markerBuffer);
    gl.enableVertexAttribArray(loc.pos);
    gl.vertexAttribPointer(loc.pos, 3, gl.FLOAT, false, 0, 0);
    gl.disableVertexAttribArray(loc.col);
    gl.bindVertexArray(null);

    // The model point under canvas pixel (x, y), or null. Points of a point
    // cloud are not picked.
    function pick(x, y) {
      if (!loaded || !loaded.indices || !lastFrame) return null;
      var ndcX = 2 * x / canvas.clientWidth - 1, ndcY = 1 - 2 * y / canvas.clientHeight;
      var R = lastFrame.rot, c = view.center;
      // R^T · v: back from view to model orientation
      function back(v) {
        return [0, 1, 2].map(function (i) { return R[i * 4] * v[0] + R[i * 4 + 1] * v[1] + R[i * 4 + 2] * v[2]; });
      }
      var o = back([0, 0, view.dist]);
      o = [o[0] + c[0], o[1] + c[1], o[2] + c[2]];
      var d = back([ndcX * lastFrame.aspect / lastFrame.f, ndcY / lastFrame.f, -1]);
      return rayHit(loaded, o, d, clipPlane());
    }

    function fixed(v) { return locale().decimal(v.toFixed(measure.decimals)); }

    // [nx, ny, nz, d] of the section plane, or null when it is off.
    function clipPlane() {
      if (section.axis < 0 || !loaded) return null;
      var b = loaded.bounds, a = section.axis;
      var pos = b[a] + section.at * (b[a + 3] - b[a]);
      var n = [0, 0, 0];
      n[a] = section.flip ? -1 : 1;
      return [n[0], n[1], n[2], section.flip ? -pos : pos];
    }

    var drawable = null;
    // zUp: CAD convention (NX, CATIA, FreeCAD, 3D printing); toggle for Y-up exports.
    var view = { yaw: -0.6, pitch: 0.45, dist: 1, center: [0, 0, 0], radius: 1, zUp: true };
    var home = null;
    var mouseScheme = storedMouseScheme();
    // Model and canvas colours from the skin tokens (skins.css); read again
    // when the system switches between light and dark (the System skin).
    var baseColor, clearColor;
    function readColors() {
      baseColor = cssColor("--viewer-model", cssColor("--c3", [0.435, 0.529, 0.631]));
      clearColor = cssColor("--viewer-bg", cssColor("--bg-raised", [0.925, 0.937, 0.953]));
    }
    readColors();
    var scheme = window.matchMedia ? window.matchMedia("(prefers-color-scheme: dark)") : null;
    function onScheme() { readColors(); redraw(); }
    if (scheme && scheme.addEventListener) scheme.addEventListener("change", onScheme);

    function upload(mesh) {
      function filled(data, usage) {
        var b = gl.createBuffer();
        gl.bindBuffer(gl.ARRAY_BUFFER, b);
        gl.bufferData(gl.ARRAY_BUFFER, data, usage || gl.STATIC_DRAW);
        return b;
      }
      gl.bindVertexArray(null);
      // result fields are coloured here (the baked colours are for old viewers)
      var colors = mesh.fields.length ? fieldColors(mesh.fields[0], new Uint8Array(mesh.positions.length)) : mesh.colors;
      var pb = filled(mesh.positions);
      var cb = colors ? filled(colors, mesh.fields.length ? gl.DYNAMIC_DRAW : gl.STATIC_DRAW) : null;
      var rb = mesh.groups ? filled(mesh.records) : null;
      var ib = null;
      function vertexArray() {
        var vao = gl.createVertexArray();
        gl.bindVertexArray(vao);
        gl.bindBuffer(gl.ARRAY_BUFFER, pb);
        gl.enableVertexAttribArray(loc.pos);
        gl.vertexAttribPointer(loc.pos, 3, gl.FLOAT, false, 0, 0);
        if (cb) {
          gl.bindBuffer(gl.ARRAY_BUFFER, cb);
          gl.enableVertexAttribArray(loc.col);
          gl.vertexAttribPointer(loc.col, 3, gl.UNSIGNED_BYTE, true, 0, 0);
        }
        if (mesh.indices) {
          // the index buffer belongs to the vertex array: filled with the first
          if (!ib) {
            ib = gl.createBuffer();
            gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, ib);
            gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, mesh.indices, gl.STATIC_DRAW);
          } else gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, ib);
        }
        return vao;
      }
      // an assembly: one instanced draw per part, reading its placements
      var draws = mesh.groups
        ? mesh.groups.filter(function (g) { return g.count && g.indexCount; }).map(function (g) {
          var vao = vertexArray();
          gl.bindBuffer(gl.ARRAY_BUFFER, rb);
          loc.place.forEach(function (at, row) {
            gl.enableVertexAttribArray(at);
            gl.vertexAttribPointer(at, 3, gl.FLOAT, false, RECORD * 4, (g.first * RECORD + 1 + row * 3) * 4);
            gl.vertexAttribDivisor(at, 1);
          });
          return { vao: vao, count: g.indexCount, offset: g.firstIndex * 4, instances: g.count };
        })
        : [{ vao: vertexArray(), count: mesh.indices ? mesh.indices.length : mesh.positions.length / 3, offset: 0, instances: 0 }];
      gl.bindVertexArray(null);
      return { draws: draws, points: !mesh.indices, colored: !!colors, colorBuffer: cb, colors: colors };
    }

    function drawModel(model) {
      model.draws.forEach(function (d) {
        gl.bindVertexArray(d.vao);
        if (model.points) gl.drawArrays(gl.POINTS, 0, d.count);
        else if (d.instances) gl.drawElementsInstanced(gl.TRIANGLES, d.count, gl.UNSIGNED_INT, d.offset, d.instances);
        else gl.drawElements(gl.TRIANGLES, d.count, gl.UNSIGNED_INT, 0);
      });
    }

    // switches the shown result field (no animation: it is a frequent action)
    function selectField(i) {
      var f = loaded && loaded.fields[i];
      if (!f || !drawable || !drawable.colorBuffer) return;
      fieldColors(f, drawable.colors);
      gl.bindBuffer(gl.ARRAY_BUFFER, drawable.colorBuffer);
      gl.bufferSubData(gl.ARRAY_BUFFER, 0, drawable.colors);
      if (legendView) legendView.show(f);
      redraw();
    }
    var legendView = null;

    // Section controls below the canvas: axis (off/X/Y/Z), position, side.
    function sectionControls() {
      var el = document.createElement("div");
      el.className = "viewer-legend viewer-section";
      el.setAttribute("role", "group");
      el.setAttribute("aria-label", "Section plane");
      var axis = document.createElement("select");
      axis.className = "small";
      axis.setAttribute("aria-label", "Section plane");
      [["-1", "No section"], ["0", "Section X"], ["1", "Section Y"], ["2", "Section Z"]].forEach(function (o) {
        var opt = document.createElement("option");
        opt.value = o[0];
        opt.textContent = o[1];
        axis.appendChild(opt);
      });
      var at = document.createElement("input");
      at.type = "range";
      at.min = "0";
      at.max = "1000";
      at.value = "500";
      at.disabled = true;
      at.setAttribute("aria-label", "Section position");
      var flipLabel = document.createElement("label");
      // a check label: the box and "flip" on one line, never wrapped (#526)
      flipLabel.className = "small check viewer-flip";
      var flip = document.createElement("input");
      flip.type = "checkbox";
      flip.disabled = true;
      flipLabel.appendChild(flip);
      flipLabel.appendChild(document.createTextNode("flip"));
      var where = document.createElement("span");
      where.className = "viewer-legend-value";
      function update() {
        section.axis = Number(axis.value);
        section.at = Number(at.value) / 1000;
        section.flip = flip.checked;
        at.disabled = flip.disabled = section.axis < 0;
        var plane = clipPlane();
        where.textContent = plane
          ? "XYZ".charAt(section.axis) + " = " + fixed(section.flip ? -plane[3] : plane[3])
          : "";
        redraw();
      }
      axis.addEventListener("change", update);
      at.addEventListener("input", update);
      flip.addEventListener("change", update);
      el.appendChild(axis);
      el.appendChild(at);
      el.appendChild(where);
      el.appendChild(flipLabel);

      // Measure: click two points on the model; decimals of every length shown.
      var measureBtn = document.createElement("button");
      measureBtn.type = "button";
      measureBtn.className = "small";
      measureBtn.textContent = "Measure";
      measureBtn.setAttribute("aria-pressed", "false");
      var decimals = document.createElement("select");
      decimals.className = "small";
      decimals.setAttribute("aria-label", "Decimal places");
      for (var dp = 0; dp <= 6; dp++) {
        var opt = document.createElement("option");
        opt.value = String(dp);
        opt.textContent = dp + (dp === 1 ? " decimal" : " decimals");
        decimals.appendChild(opt);
      }
      decimals.value = String(measure.decimals);
      var result = document.createElement("span");
      result.className = "viewer-legend-value";
      result.setAttribute("aria-live", "polite");
      measureView = {
        show: function () {
          var q = measure.points;
          if (!measure.on) result.textContent = "";
          else if (q.length === 0) result.textContent = "Click a point on the model.";
          else if (q.length === 1) result.textContent = "Click a second point.";
          else {
            var dx = q[1][0] - q[0][0], dy = q[1][1] - q[0][1], dz = q[1][2] - q[0][2];
            result.textContent = "Distance " + fixed(Math.hypot(dx, dy, dz)) +
              " (ΔX " + fixed(Math.abs(dx)) + locale().listSeparator() + "ΔY " + fixed(Math.abs(dy)) +
              locale().listSeparator() + "ΔZ " + fixed(Math.abs(dz)) + ", model units)";
          }
        }
      };
      measureBtn.addEventListener("click", function () {
        measure.on = !measure.on;
        measure.points = [];
        measureBtn.setAttribute("aria-pressed", String(measure.on));
        canvas.classList.toggle("viewer-measuring", measure.on);
        measureView.show();
        redraw();
      });
      decimals.addEventListener("change", function () {
        measure.decimals = Number(decimals.value);
        try { window.localStorage.setItem("teamcraft-viewer-decimals", decimals.value); } catch (e) { /* blocked */ }
        measureView.show();
        update();
      });
      el.appendChild(measureBtn);
      el.appendChild(decimals);
      el.appendChild(result);

      // Mouse: which drag rotates and which pans (#459), kept per browser.
      var mouse = document.createElement("select");
      mouse.className = "small";
      mouse.setAttribute("aria-label", "Mouse buttons");
      mouse.title = "Which mouse drag rotates and which pans. Shift or Ctrl + left drag always pans.";
      MOUSE_SCHEMES.forEach(function (s) {
        var opt = document.createElement("option");
        opt.value = s.id;
        opt.textContent = s.label;
        mouse.appendChild(opt);
      });
      mouse.value = mouseScheme;
      mouse.addEventListener("change", function () {
        mouseScheme = mouse.value;
        try { window.localStorage.setItem(MOUSE_KEY, mouseScheme); } catch (e) { /* blocked */ }
      });
      el.appendChild(mouse);

      // Notes pinned to the model (design review), when the page offers them.
      if (notesApi) {
        var noteBtn = document.createElement("button");
        noteBtn.type = "button";
        noteBtn.className = "small";
        noteBtn.textContent = "Add note";
        noteBtn.setAttribute("aria-pressed", "false");
        noteBtn.addEventListener("click", function () {
          noting = !noting;
          if (noting && measure.on) measureBtn.click();
          noteBtn.setAttribute("aria-pressed", String(noting));
          canvas.classList.toggle("viewer-measuring", noting);
          result.textContent = noting ? "Click the point the note is about." : "";
        });
        measureBtn.addEventListener("click", function () {
          if (measure.on && noting) noteBtn.click();
        });
        notesList = document.createElement("ol");
        notesList.className = "viewer-notes small";
        notesList.setAttribute("aria-label", "Notes on the model (blue points)");
        el.appendChild(noteBtn);
        el.appendChild(notesList);
        refreshNotes();
      }
      return el;
    }
    var notesList = null;

    function showNotes() {
      if (!notesList) return;
      notesList.textContent = "";
      notes.forEach(function (n) {
        var li = document.createElement("li");
        var text = document.createElement("span");
        text.textContent = n.body;
        var meta = document.createElement("span");
        meta.className = "dim";
        meta.textContent = " – " + n.author_name + ", " + new Date(n.created_at).toLocaleDateString(locale().locale());
        li.appendChild(text);
        li.appendChild(meta);
        if (n.removable) {
          var remove = document.createElement("button");
          remove.type = "button";
          remove.className = "small";
          remove.textContent = "Remove";
          remove.setAttribute("aria-label", "Remove the note " + n.body.slice(0, 40));
          remove.addEventListener("click", function () {
            notesApi.remove(n.id).then(refreshNotes, noteError);
          });
          li.appendChild(document.createTextNode(" "));
          li.appendChild(remove);
        }
        notesList.appendChild(li);
      });
    }

    function noteError(err) { setStatus((err && err.message) || String(err), true); }

    function refreshNotes() {
      if (!notesApi) return;
      notesApi.list().then(function (list) {
        notes = list || [];
        showNotes();
        redraw();
      }, noteError);
    }
    var measureView = null;
    var sectionEl = null;

    function frame(mesh) {
      var b = mesh.bounds;
      var size = [b[3] - b[0], b[4] - b[1], b[5] - b[2]];
      view.center = [(b[0] + b[3]) / 2, (b[1] + b[4]) / 2, (b[2] + b[5]) / 2];
      view.radius = Math.max(Math.hypot(size[0], size[1], size[2]) / 2, 1e-6);
      view.dist = view.radius * 2.8;
      home = { yaw: view.yaw, pitch: view.pitch, dist: view.dist, center: view.center.slice() };
      function fmt(v) { return (Math.round(v * 100) / 100).toLocaleString(locale().language()); }
      function count(n) { return n.toLocaleString(locale().language()); }
      var what = mesh.indices
        ? count(triangleCount(mesh)) + " triangles · " + count(mesh.parts) + (mesh.parts === 1 ? " body" : " bodies")
        : count(mesh.positions.length / 3) + " points";
      var partial = mesh.faces
        ? " · partial preview: " + count(mesh.faces.shown) + " of " + count(mesh.faces.total) + " faces"
        : "";
      var thin = mesh.thinned
        ? " · thinned for the preview from " + count(mesh.thinned) + " points"
        : "";
      var left = leftOutNote(mesh.leftOut, count);
      setStatus(what + " · " + fmt(size[0]) + " × " + fmt(size[1]) + " × " + fmt(size[2]) + " (X × Y × Z, model units)" + partial + thin + (left ? " · " + left : ""));
    }

    function render() {
      var dpr = window.devicePixelRatio || 1;
      var w = Math.max(1, Math.round(canvas.clientWidth * dpr));
      var h = Math.max(1, Math.round(canvas.clientHeight * dpr));
      if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h; }
      gl.viewport(0, 0, w, h);
      gl.clearColor(clearColor[0], clearColor[1], clearColor[2], 1);
      gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
      gl.enable(gl.DEPTH_TEST);
      if (!drawable) return;
      var rot = multiply(rotationX(view.pitch), rotationY(view.yaw));
      if (view.zUp) rot = multiply(rot, rotationX(-Math.PI / 2));
      var c = view.center;
      var model = multiply(rot, translation(-c[0], -c[1], -c[2]));
      var viewM = multiply(translation(0, 0, -view.dist), model);
      var proj = perspective(Math.PI / 4, w / h, Math.max(view.dist - view.radius * 4, view.radius / 100), view.dist + view.radius * 4);
      lastFrame = { rot: rot, f: 1 / Math.tan(Math.PI / 8), aspect: w / h };
      gl.useProgram(program);
      gl.uniformMatrix4fv(loc.mvp, false, multiply(proj, viewM));
      gl.uniformMatrix4fv(loc.mv, false, viewM);
      gl.uniform1f(loc.size, Math.max(1, Math.round(1.5 * dpr)));
      gl.uniform1i(loc.points, drawable.points ? 1 : 0);
      var plane = clipPlane();
      gl.uniform1i(loc.clipOn, plane ? 1 : 0);
      if (plane) gl.uniform4f(loc.clip, plane[0], plane[1], plane[2], plane[3]);
      unplaced();
      gl.uniform1f(loc.alpha, 1);
      if (!drawable.colored) gl.vertexAttrib3f(loc.col, baseColor[0], baseColor[1], baseColor[2]);
      drawModel(drawable);
      // the compared model on top: where it sticks out of the model, it is
      // red; where it lies inside, the model hides it
      if (ghost) {
        gl.enable(gl.BLEND);
        gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
        gl.depthMask(false);
        gl.uniform1f(loc.alpha, 0.45);
        gl.vertexAttrib3f(loc.col, 0.9, 0.25, 0.2);
        drawModel(ghost);
        gl.depthMask(true);
        gl.disable(gl.BLEND);
        gl.uniform1f(loc.alpha, 1);
      }
      // notes (blue) and measured points with their line (red), always on top
      function markers(points, color, line) {
        if (!points.length) return;
        var flat = [];
        points.forEach(function (q) { flat.push(q[0], q[1], q[2]); });
        gl.bindVertexArray(markerVao);
        gl.bindBuffer(gl.ARRAY_BUFFER, markerBuffer);
        gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(flat), gl.DYNAMIC_DRAW);
        gl.disable(gl.DEPTH_TEST);
        gl.uniform1i(loc.clipOn, 0);
        gl.uniform1i(loc.points, 1);
        gl.uniform1f(loc.size, Math.max(4, Math.round(7 * dpr)));
        gl.vertexAttrib3f(loc.col, color[0], color[1], color[2]);
        if (line && points.length === 2) gl.drawArrays(gl.LINES, 0, 2);
        gl.drawArrays(gl.POINTS, 0, points.length);
        gl.enable(gl.DEPTH_TEST);
      }
      markers(notes.map(function (n) { return [n.x, n.y, n.z]; }), [0.15, 0.45, 0.9], false);
      markers(measure.points, [0.85, 0.2, 0.15], true);
      gl.bindVertexArray(null);
    }

    var pending = false;
    function redraw() {
      if (pending || disposed) return;
      pending = true;
      requestAnimationFrame(function () { pending = false; if (!disposed) render(); });
    }

    function zoom(factor) {
      view.dist = Math.max(view.radius * 0.05, Math.min(view.radius * 200, view.dist * factor));
      redraw();
    }

    function rotate(dYaw, dPitch) {
      view.yaw += dYaw;
      view.pitch = Math.max(-1.55, Math.min(1.55, view.pitch + dPitch));
      redraw();
    }

    // Moves the point the view turns around along the screen by (dx, dy) CSS
    // pixels, so the model follows the pointer at the depth of that point.
    // Rows 0 and 1 of the view rotation are the screen's right and up in
    // model space (see `back` in pick); the point stays within a few model
    // radii of the model's centre, so the model cannot be lost.
    function pan(dx, dy) {
      if (!home) return;
      var rot = multiply(rotationX(view.pitch), rotationY(view.yaw));
      if (view.zUp) rot = multiply(rot, rotationX(-Math.PI / 2));
      var perPixel = 2 * view.dist * Math.tan(Math.PI / 8) / Math.max(canvas.clientHeight, 1);
      var limit = view.radius * 4;
      for (var i = 0; i < 3; i++) {
        var c = view.center[i] - (rot[i * 4] * dx - rot[i * 4 + 1] * dy) * perPixel;
        view.center[i] = Math.max(home.center[i] - limit, Math.min(home.center[i] + limit, c));
      }
      redraw();
    }

    function reset() {
      if (!home) return;
      view.yaw = home.yaw; view.pitch = home.pitch; view.dist = home.dist;
      view.center = home.center.slice();
      redraw();
    }

    // ---------------------------------------------------------------- input

    var pointers = {};
    var pinch = null;
    var downAt = null;
    canvas.addEventListener("pointerdown", function (e) {
      canvas.setPointerCapture(e.pointerId);
      pointers[e.pointerId] = { x: e.clientX, y: e.clientY };
      downAt = { x: e.clientX, y: e.clientY };
    });
    // right and middle drags pan or rotate: no context menu, no autoscroll
    canvas.addEventListener("contextmenu", function (e) { e.preventDefault(); });
    canvas.addEventListener("mousedown", function (e) { if (e.button === 1) e.preventDefault(); });
    // a left click (not a drag) in measure mode picks a point
    canvas.addEventListener("pointerup", function (e) {
      if (e.button !== 0) return;
      if (!(measure.on || noting) || !downAt || Math.hypot(e.clientX - downAt.x, e.clientY - downAt.y) > 4) return;
      var rect = canvas.getBoundingClientRect();
      var hit = pick(e.clientX - rect.left, e.clientY - rect.top);
      if (!hit) return;
      if (noting) {
        var text = window.prompt("Note at this point:");
        if (text && text.trim()) {
          notesApi.add(hit, text.trim()).then(refreshNotes, noteError);
        }
        return;
      }
      if (measure.points.length === 2) measure.points = [];
      measure.points.push(hit);
      if (measureView) measureView.show();
      redraw();
    });
    canvas.addEventListener("pointermove", function (e) {
      var prev = pointers[e.pointerId];
      if (!prev) return;
      var ids = Object.keys(pointers);
      if (ids.length === 2) {
        var other = pointers[ids[0] == e.pointerId ? ids[1] : ids[0]];
        var d = Math.hypot(e.clientX - other.x, e.clientY - other.y);
        if (pinch) zoom(pinch / Math.max(d, 1));
        pinch = d;
        // two fingers moving together pan: the midpoint moves half as far
        pan((e.clientX - prev.x) / 2, (e.clientY - prev.y) / 2);
      } else {
        var dx = e.clientX - prev.x, dy = e.clientY - prev.y;
        // touch and pen: one contact rotates, like a left drag
        var buttons = e.pointerType === "mouse" ? e.buttons : 1;
        var action = dragAction(mouseScheme, buttons, e.shiftKey, e.ctrlKey);
        if (action === "pan") pan(dx, dy);
        else if (action === "rotate") rotate(dx * 0.01, dy * 0.01);
      }
      pointers[e.pointerId] = { x: e.clientX, y: e.clientY };
    });
    function release(e) { delete pointers[e.pointerId]; pinch = null; }
    canvas.addEventListener("pointerup", release);
    canvas.addEventListener("pointercancel", release);
    canvas.addEventListener("wheel", function (e) {
      if (e.ctrlKey) return; // Ctrl + wheel zooms the page, not the model
      e.preventDefault();
      zoom(Math.exp(e.deltaY * 0.0012));
    }, { passive: false });
    canvas.addEventListener("dblclick", reset);
    canvas.addEventListener("keydown", function (e) {
      if (e.ctrlKey || e.metaKey || e.altKey) return; // page shortcuts (zoom, …)
      var step = 0.12, shift = 40; // radians to turn, CSS pixels to pan
      switch (e.key) {
        case "ArrowLeft": if (e.shiftKey) pan(-shift, 0); else rotate(-step, 0); break;
        case "ArrowRight": if (e.shiftKey) pan(shift, 0); else rotate(step, 0); break;
        case "ArrowUp": if (e.shiftKey) pan(0, -shift); else rotate(0, -step); break;
        case "ArrowDown": if (e.shiftKey) pan(0, shift); else rotate(0, step); break;
        case "+": case "=": zoom(0.85); break;
        case "-": case "_": zoom(1 / 0.85); break;
        case "0": reset(); break;
        default: return;
      }
      e.preventDefault();
    });
    if (resetBtn) resetBtn.addEventListener("click", reset);
    function showUp() {
      var t = upToggle(view.zUp);
      upBtn.textContent = t.text;
      upBtn.setAttribute("aria-pressed", t.pressed);
    }
    if (upBtn) {
      showUp();
      upBtn.addEventListener("click", function () {
        view.zUp = !view.zUp;
        showUp();
        redraw();
      });
    }
    window.addEventListener("resize", redraw);
    windowListeners.push(["resize", redraw]);

    // ---------------------------------------------------------------- load

    setStatus("Loading the model …");
    overlay("Loading the 3D model …", "busy");
    render();
    var loaded = null;
    Promise.resolve()
      .then(function () { return options.load(); })
      .then(function (buffer) {
        if (disposed) return;
        var mesh = parseMesh(buffer);
        frame(mesh);
        loaded = mesh;
        drawable = upload(mesh);
        // a model the GPU cannot hold leaves nothing to draw (getError
        // returns one queued error per call: look at a few)
        var outOfMemory = false;
        for (var k = 0; k < 8; k++) {
          var code = gl.getError();
          if (code === gl.NO_ERROR) break;
          if (code === gl.OUT_OF_MEMORY) outOfMemory = true;
        }
        if (outOfMemory || gl.isContextLost()) {
          drawable = null;
          var count = mesh.indices ? (mesh.indices.length / 3).toLocaleString(locale().language()) + " triangles" : (mesh.positions.length / 3).toLocaleString(locale().language()) + " points";
          throw new Error("The model (" + count + ") does not fit into the graphics memory of this computer.");
        }
        if (mesh.fields.length) {
          legendView = legend(mesh, selectField);
          legendView.show(mesh.fields[0]);
          canvas.insertAdjacentElement("beforebegin", legendView.el);
        }
        sectionEl = sectionControls();
        canvas.insertAdjacentElement("afterend", sectionEl);
        canvas.setAttribute("data-ready", "true");
        overlay(null, null);
        // onReady gets what the page needs to know about the model: whether
        // *Export STL* applies (null) or why not (#526)
        var left = leftOutNote(mesh.leftOut, function (n) { return n.toLocaleString(locale().language()); });
        if (options.onReady) {
          options.onReady({ stlBlocker: stlExportBlocker(mesh), stlNote: incomplete(mesh.leftOut) ? "The STL is incomplete: " + left : "" });
        }
        redraw();
      })
      .catch(function (err) {
        fail((err && err.message) || String(err));
      });

    function exportStl() {
      var blocker = stlExportBlocker(loaded);
      if (blocker) throw new Error(blocker);
      return stlBytes(loaded);
    }

    // Shows another model (a TCMESH01 or TCMESH02 buffer) as a red ghost over this one,
    // or removes it (null). Point clouds are not compared.
    function compare(buffer) {
      ghost = null;
      var other = null;
      if (buffer) {
        other = parseMesh(buffer);
        if (!other.indices) throw new Error("Only triangle models can be compared.");
        ghost = upload({
          positions: other.positions, indices: other.indices, groups: other.groups, records: other.records,
          fields: [], colors: null
        });
      }
      redraw();
      // parts missing on either side look like changes: the page says so
      function count(n) { return n.toLocaleString(locale().language()); }
      return {
        shown: buffer && loaded ? leftOutNote(loaded.leftOut, count) : "",
        other: other ? leftOutNote(other.leftOut, count) : ""
      };
    }

    return {
      exportStl: exportStl,
      compare: compare,
      dispose: function () {
        disposed = true;
        if (scheme && scheme.removeEventListener) scheme.removeEventListener("change", onScheme);
        if (legendView) legendView.el.remove();
        if (sectionEl) sectionEl.remove();
        windowListeners.forEach(function (l) { window.removeEventListener(l[0], l[1]); });
        var lose = gl.getExtension("WEBGL_lose_context");
        if (lose) lose.loseContext();
      }
    };
  }

  window.TeamCraftViewer = {
    mount: mount, checkMesh: checkMesh, dragAction: dragAction, MOUSE_SCHEMES: MOUSE_SCHEMES,
    leftOutNote: leftOutNote, parseMesh: parseMesh, rayHit: rayHit, stlBytes: stlBytes, triangleCount: triangleCount, stlExportBlocker: stlExportBlocker, upToggle: upToggle, showStlButton: showStlButton
  };

  // Web pages: <canvas id="viewer-canvas" data-src [data-name]>.
  var canvas = document.getElementById("viewer-canvas");
  if (canvas && canvas.getAttribute("data-src")) {
    var src = canvas.getAttribute("data-src");
    var stlBtn = document.getElementById("viewer-stl");
    // 3D notes: <canvas data-notes="/file-versions/{id}/annotations">
    var notesUrl = canvas.getAttribute("data-notes");
    function notesRequest(method, url, body) {
      return fetch(url, {
        method: method,
        credentials: "same-origin",
        headers: { "Accept": "application/json", "Content-Type": "application/json" },
        body: body ? JSON.stringify(body) : undefined
      }).then(function (r) {
        return r.json().then(function (json) {
          if (!r.ok) throw new Error((json && json.error && json.error.message) || "The note could not be saved (" + r.status + ").");
          return json;
        });
      });
    }
    var viewer = mount(canvas, {
      notes: notesUrl ? {
        list: function () { return notesRequest("GET", notesUrl); },
        add: function (p, body) { return notesRequest("POST", notesUrl, { x: p[0], y: p[1], z: p[2], body: body }); },
        remove: function (id) { return notesRequest("POST", "/annotations/" + encodeURIComponent(id) + "/delete", {}); }
      } : null,
      statusEl: document.getElementById("viewer-status"),
      overlayEl: document.getElementById("viewer-overlay"),
      resetBtn: document.getElementById("viewer-reset"),
      upBtn: document.getElementById("viewer-up"),
      onReady: function (info) { showStlButton(stlBtn, info); },
      load: function () {
        return fetch(src, { credentials: "same-origin" }).then(function (r) {
          if (r.ok) return r.arrayBuffer();
          // the server explains why there is no preview (JSON error body)
          return r.json().then(function (body) {
            throw new Error((body && body.error && body.error.message) || "The preview failed (" + r.status + ").");
          }, function () { throw new Error("The preview failed (" + r.status + ")."); });
        });
      }
    });
    // Graphical comparison with another revision/version (shown in red).
    var compareSel = document.getElementById("viewer-compare");
    if (compareSel) {
      compareSel.addEventListener("change", function () {
        var status = document.getElementById("viewer-status");
        if (!compareSel.value) { viewer.compare(null); return; }
        var label = compareSel.options[compareSel.selectedIndex].textContent;
        fetch(compareSel.value, { credentials: "same-origin" })
          .then(function (r) {
            if (!r.ok) throw new Error("The preview of " + label + " failed (" + r.status + ").");
            return r.arrayBuffer();
          })
          .then(function (buffer) {
            var notes = viewer.compare(buffer);
            if (status) {
              status.textContent = "Red: " + label + " – where it sticks out of the shown model." +
                (notes.shown ? " Shown model: " + notes.shown : "") +
                (notes.other ? " " + label + ": " + notes.other : "");
            }
          })
          .catch(function (err) {
            if (status) { status.textContent = err.message || String(err); status.className = "flash flash-error"; }
          });
      });
    }
    // STL export of a STEP/3MF/… model, e.g. for 3D printing.
    if (stlBtn) {
      stlBtn.addEventListener("click", function () {
        var name = (canvas.getAttribute("data-name") || "model").replace(/\.[^.]+$/, "") + ".stl";
        var url;
        try {
          url = URL.createObjectURL(new Blob([viewer.exportStl()], { type: "model/stl" }));
        } catch (err) {
          var status = document.getElementById("viewer-status");
          if (status) {
            status.textContent = "The STL could not be written: " + ((err && err.message) || err);
            status.className = "flash flash-error";
          }
          return;
        }
        var a = document.createElement("a");
        a.href = url;
        a.download = name;
        document.body.appendChild(a);
        a.click();
        a.remove();
        setTimeout(function () { URL.revokeObjectURL(url); }, 10000);
      });
    }
  }
})();
