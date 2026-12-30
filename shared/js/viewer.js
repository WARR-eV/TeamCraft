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
// Z, position, side) cuts the model open. A 3D mouse (6-axis controller)
// moves the view too, where the page or the app passes one in (space-mouse.js).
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
      notes.push(count(left.otherState) + (left.otherState === 1 ? " component" : " components") +
        " may be shown in another model state.");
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
   * The camera distance at which a model fills the view: every corner of its
   * bounding box (min x, y, z, max x, y, z), turned by the view rotation
   * `rot` (column-major 4 × 4) around the box's centre, lies inside the
   * perspective frustum of `fovY` and `aspect` (width / height), with a
   * small margin.
   */
  function fitDistance(bounds, rot, aspect, fovY) {
    var f = 1 / Math.tan(fovY / 2), margin = 1.08, dist = 0;
    for (var i = 0; i < 8; i++) {
      var p = [0, 1, 2].map(function (a) { return (bounds[a + 3] - bounds[a]) / 2 * ((i >> a) & 1 ? 1 : -1); });
      var r = [0, 1, 2].map(function (row) { return rot[row] * p[0] + rot[4 + row] * p[1] + rot[8 + row] * p[2]; });
      dist = Math.max(dist, r[2] + margin * f * Math.max(Math.abs(r[0]) / aspect, Math.abs(r[1])));
    }
    return dist;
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
      at += 16;
    }
    var partColors = flags & 32 ? partColorTable(buffer, at, 1) : null;
    if (flags & 32) at = Math.ceil(at / 4) * 4 + 4;
    var faceRuns = flags & 128 ? faceRunTables(buffer, at, [indices / 3]) : null;
    // (behind the colour runs: without them their end is not known)
    var faceRanges = flags & 256 && (!(flags & 128) || faceRuns) ?
      faceRangeTables(buffer, faceRuns ? faceRuns.end : at, [indices / 3]) : null;
    // flag 4: partial preview, face counts in the last 8 bytes (after the fields)
    var faces = flags & 4 && buffer.byteLength >= 56
      ? { shown: dv.getUint32(buffer.byteLength - 8, true), total: dv.getUint32(buffer.byteLength - 4, true) }
      : null;
    return { positions: positions, indices: index, colors: colors, parts: parts, bounds: bounds, fields: fields, faces: faces, thinned: thinned, leftOut: leftOut, partColors: partColors, faceRuns: faceRuns, faceRanges: faceRanges };
  }

  /**
   * The colours of single faces (flag 128): per part a count and that many
   * runs of triangles, each { first, count } from the part's first triangle
   * and `color` (red, green, blue, opacity). Sorted, without overlaps. Null
   * when the data is not like that.
   */
  function faceRunTables(buffer, at, triangles) {
    at = Math.ceil(at / 4) * 4;
    var dv = new DataView(buffer), tables = [];
    for (var p = 0; p < triangles.length; p++) {
      if (at + 4 > buffer.byteLength) return null;
      var n = dv.getUint32(at, true), runs = [], end = 0;
      at += 4;
      if (at + n * 12 > buffer.byteLength) return null;
      for (var i = 0; i < n; i++, at += 12) {
        var first = dv.getUint32(at, true), count = dv.getUint32(at + 4, true);
        if (first < end || first + count > triangles[p]) return null;
        end = first + count;
        runs.push({ first: first, count: count, color: new Uint8Array(buffer, at + 8, 4) });
      }
      tables.push(runs);
    }
    tables.end = at;
    return tables;
  }

  /**
   * The faces of each part as the mesh brings them (flag 256): per part a
   * number n, then the triangles of each of its n faces, which follow one
   * another. Returns per part a list of [first, count] (triangles of the
   * part), or null where there is none or it does not fit the part.
   */
  function faceRangeTables(buffer, at, triangles) {
    at = Math.ceil(at / 4) * 4;
    var dv = new DataView(buffer), tables = [];
    for (var p = 0; p < triangles.length; p++) {
      if (at + 4 > buffer.byteLength) return null;
      var n = dv.getUint32(at, true), ranges = [], first = 0;
      at += 4;
      if (at + n * 4 > buffer.byteLength) return null;
      for (var i = 0; i < n; i++, at += 4) {
        var count = dv.getUint32(at, true);
        ranges.push([first, count]);
        first += count;
      }
      tables.push(n && first === triangles[p] ? ranges : null);
    }
    return tables;
  }

  /** `triangles` cut into pieces to draw: the runs, and what lies between
   *  them (`color` null: the part's colour, also for a run without opacity). */
  function colorPieces(triangles, runs) {
    var pieces = [], at = 0;
    function add(first, count, color) {
      var last = pieces[pieces.length - 1];
      if (!count) return;
      if (last && !color && !last.color) last.count += count;
      else pieces.push({ first: first, count: count, color: color });
    }
    runs.forEach(function (r) {
      add(at, r.first - at, null);
      add(r.first, r.count, r.color[3] ? r.color : null);
      at = r.first + r.count;
    });
    add(at, triangles - at, null);
    return pieces;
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
      // flag 64: the last bytes are the key of each part (its mesh, whatever
      // places it)
      if (flags & 64) {
        g.key = Array.prototype.map.call(new Uint8Array(buffer, buffer.byteLength - (parts - p) * 8, 8),
          function (b) { return (256 + b).toString(16).slice(1); }).join("");
      }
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
      at += 16;
    }
    var partColors = flags & 32 ? partColorTable(buffer, at, parts) : null;
    if (flags & 32) at = Math.ceil(at / 4) * 4 + parts * 4;
    var triangles = groups.map(function (g) { return g.indexCount / 3; });
    var faceRuns = flags & 128 ? faceRunTables(buffer, at, triangles) : null;
    var faceRanges = flags & 256 && (!(flags & 128) || faceRuns) ?
      faceRangeTables(buffer, faceRuns ? faceRuns.end : at, triangles) : null;
    return {
      positions: positions, indices: index, colors: colors, parts: bodies, bounds: bounds, fields: [],
      faces: null, thinned: null, leftOut: leftOut, groups: groups, records: records, partColors: partColors, faceRuns: faceRuns,
      faceRanges: faceRanges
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
   * (Möller–Trumbore). `at` (optional) is told which one: the number of the
   * `triangle` in `mesh.indices` and the placement `m` of its occurrence.
   */
  function rayHit(mesh, o, d, plane, at) {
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
        if (at) { at.triangle = t / 3; at.m = place.m; }
      }
    });
    return found;
  }

  /**
   * The draw calls of a model, part by part. `opts.pass` (with the alpha of the
   * display mode): "solid" draws the opaque parts, "clear" the see-through
   * ones; without it, every part. `opts.painted`: faces with a colour of their
   * own show it; `opts.partColor(part)` sets the colour of a part of a model
   * with a table and returns its opacity; `opts.base` is the colour of all
   * that has none.
   */
  function drawParts(gl, loc, model, opts) {
    var pass = opts.pass;
    // whether something of this opacity belongs into this pass
    function wanted(opacity) {
      if (!pass) return true;
      if ((opacity < 1) !== (pass === "clear")) return false;
      gl.uniform1f(loc.alpha, opts.alpha * opacity);
      return true;
    }
    model.draws.forEach(function (d) {
      var opacity = model.table ? opts.partColor(d.part) : 1;
      var pieces = opts.painted && d.pieces;
      function draw(first, count) {
        var offset = d.offset + first * 12;
        if (model.points) gl.drawArrays(gl.POINTS, 0, count * 3);
        else if (d.instances) gl.drawElementsInstanced(gl.TRIANGLES, count * 3, gl.UNSIGNED_INT, offset, d.instances);
        else gl.drawElements(gl.TRIANGLES, count * 3, gl.UNSIGNED_INT, offset);
      }
      gl.bindVertexArray(d.vao);
      if (!pieces) {
        if (model.table ? wanted(opacity) : pass !== "clear") draw(0, d.count / 3);
        return;
      }
      pieces.forEach(function (piece) {
        var c = piece.color;
        if (!wanted(c ? c[3] / 255 : opacity)) return;
        if (c) {
          // one colour for the whole piece instead of the points'
          gl.disableVertexAttribArray(loc.col);
          gl.vertexAttrib3f(loc.col, c[0] / 255, c[1] / 255, c[2] / 255);
        } else if (model.table) {
          opts.partColor(d.part);
        }
        draw(piece.first, piece.count);
        if (!c) return;
        // the face's colour stays set: not for what is drawn next
        if (model.colored) gl.enableVertexAttribArray(loc.col);
        else gl.vertexAttrib3f(loc.col, opts.base[0], opts.base[1], opts.base[2]);
      });
    });
  }

  // ---------------------------------------------------- what a click measures

  /** The part (group number) a triangle of an assembly belongs to, or 0. */
  function partOf(mesh, triangle) {
    var groups = mesh.groups || [];
    for (var r = 0; r < groups.length; r++) {
      if (triangle * 3 >= groups[r].firstIndex && triangle * 3 < groups[r].firstIndex + groups[r].indexCount) return r;
    }
    return 0;
  }

  /** For the triangles of `indices[from … to]`: the triangles at every vertex,
   *  as one list with a start per vertex (numbered from `low`). */
  function vertexTriangles(indices, from, to) {
    var low = Infinity, high = -1, i;
    for (i = from; i < to; i++) {
      if (indices[i] < low) low = indices[i];
      if (indices[i] > high) high = indices[i];
    }
    var size = high < 0 ? 0 : high - low + 1, start = new Uint32Array(size + 1);
    for (i = from; i < to; i++) start[indices[i] - low + 1]++;
    for (var v = 0; v < size; v++) start[v + 1] += start[v];
    var next = start.slice(0, size), list = new Uint32Array(to - from);
    for (i = from; i < to; i++) list[next[indices[i] - low]++] = (i / 3) | 0;
    return { low: low, start: start, list: list };
  }

  // Looking for a face stops here: more would hold the page up.
  var FACE_TRIANGLES = 30000, FACE_MS = 40;
  // Neighbouring flat facets are steps of one rounding when their widths differ
  // by less than this factor; a flat face beside a rounding is far wider.
  var SAME_STEP = 2.5;

  /**
   * The face under triangle `seed` as the mesh shows it: the triangles joined
   * to it in one plane. When that facet is a step of a rounding – a neighbour
   * without a sharp edge between them is about as wide – the other steps too,
   * but not a flat face the rounding runs into. `around` is vertexTriangles of
   * the part. Null when the face is too large to find quickly.
   */
  function faceRegion(positions, indices, around, seed) {
    var started = Date.now(), taken = new Map();
    // the normal of a triangle, as long as twice its area
    function cross(t) {
      var a = indices[t * 3] * 3, b = indices[t * 3 + 1] * 3, c = indices[t * 3 + 2] * 3;
      var ux = positions[b] - positions[a], uy = positions[b + 1] - positions[a + 1], uz = positions[b + 2] - positions[a + 2];
      var vx = positions[c] - positions[a], vy = positions[c + 1] - positions[a + 1], vz = positions[c + 2] - positions[a + 2];
      return [uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx];
    }
    function cosine(m, n) {
      var l = Math.hypot(m[0], m[1], m[2]) * Math.hypot(n[0], n[1], n[2]);
      return l ? Math.abs(m[0] * n[0] + m[1] * n[1] + m[2] * n[2]) / l : 1;
    }
    // the flat facet of triangle `t`: its triangles, area and the edges it
    // shares with triangles outside it; null beyond the limits
    function facet(t) {
      var one = { triangles: [t], area: 0, borders: [] }, first = cross(t);
      taken.set(t, one);
      for (var n = 0; n < one.triangles.length; n++) {
        if (taken.size > FACE_TRIANGLES || (n % 512 === 511 && Date.now() - started > FACE_MS)) return null;
        var own = one.triangles[n], normal = cross(own);
        one.area += Math.hypot(normal[0], normal[1], normal[2]) / 2;
        for (var e = 0; e < 3; e++) {
          var a = indices[own * 3 + e], b = indices[own * 3 + (e + 1) % 3];
          var v = a - around.low;
          for (var i = around.start[v]; i < around.start[v + 1]; i++) {
            var u = around.list[i];
            if (u === own || (indices[u * 3] !== b && indices[u * 3 + 1] !== b && indices[u * 3 + 2] !== b)) continue;
            if (taken.get(u) === one) continue;
            var other = cross(u);
            if (cosine(first, other) >= 0.99985) {
              if (!taken.has(u)) {
                taken.set(u, one);
                one.triangles.push(u);
                continue;
              }
            }
            var dx = positions[b * 3] - positions[a * 3], dy = positions[b * 3 + 1] - positions[a * 3 + 1];
            var dz = positions[b * 3 + 2] - positions[a * 3 + 2];
            one.borders.push({ to: u, length: Math.hypot(dx, dy, dz), smooth: cosine(normal, other) >= CREASE_COS });
          }
        }
      }
      return one;
    }
    var start = facet(seed);
    if (!start) return null;
    var found = start.triangles.slice(), queue = [start];
    start.queued = true;
    for (var q = 0; q < queue.length; q++) {
      var from = queue[q];
      // the length each neighbouring facet shares with this one
      var beside = new Map();
      for (var k = 0; k < from.borders.length; k++) {
        var border = from.borders[k];
        if (!border.smooth) continue;
        var next = taken.get(border.to) || facet(border.to);
        if (!next) return null;
        if (next !== from) beside.set(next, (beside.get(next) || 0) + border.length);
      }
      beside.forEach(function (shared, next) {
        if (next.queued) return;
        var width = from.area / shared, other = next.area / shared;
        if (width > other * SAME_STEP || other > width * SAME_STEP) return;
        next.queued = true;
        queue.push(next);
        for (var i = 0; i < next.triangles.length; i++) found.push(next.triangles[i]);
      });
      if (found.length > FACE_TRIANGLES || Date.now() - started > FACE_MS) return null;
    }
    return found;
  }

  /**
   * The entry [first, count, …] of `ranges` (ascending, apart) that holds
   * `triangle`, or undefined.
   */
  function findRange(ranges, triangle) {
    var low = 0, high = ranges.length - 1;
    while (low <= high) {
      var mid = (low + high) >> 1, r = ranges[mid];
      if (triangle < r[0]) high = mid - 1;
      else if (triangle >= r[0] + r[1]) low = mid + 1;
      else return r;
    }
  }

  /** The border of a set of triangles: the edges only one of them has, as
   *  pairs of vertex numbers. */
  function regionOutline(indices, triangles) {
    var edges = new Map(), low = Infinity;
    triangles.forEach(function (t) {
      for (var e = 0; e < 3; e++) low = Math.min(low, indices[t * 3 + e]);
    });
    triangles.forEach(function (t) {
      for (var e = 0; e < 3; e++) {
        var a = indices[t * 3 + e], b = indices[t * 3 + (e + 1) % 3];
        var key = a < b ? (a - low) * 67108864 + b - low : (b - low) * 67108864 + a - low;
        if (edges.has(key)) edges.delete(key);
        else edges.set(key, [a, b]);
      }
    });
    var out = [];
    edges.forEach(function (pair) { out.push(pair[0], pair[1]); });
    return out;
  }

  /** A point of a part where the placement `m` (or none) puts it. */
  function placedPoint(m, x, y, z) {
    return m ? [x * m[0] + y * m[3] + z * m[6] + m[9], x * m[1] + y * m[4] + z * m[7] + m[10], x * m[2] + y * m[5] + z * m[8] + m[11]]
      : [x, y, z];
  }

  // how near the pointer (CSS pixels) a snap point or an edge is taken
  var SNAP_PIXELS = 10, EDGE_PIXELS = 7;

  /** The piece of a drawn line nearest to (x, y): { at, t, distance } or null. */
  function nearestOnScreen(screen, x, y) {
    var found = null;
    for (var i = 1; i < screen.length; i++) {
      var a = screen[i - 1], b = screen[i];
      if (!a || !b) continue;
      var dx = b[0] - a[0], dy = b[1] - a[1], l = dx * dx + dy * dy;
      var t = l ? Math.max(0, Math.min(1, ((x - a[0]) * dx + (y - a[1]) * dy) / l)) : 0;
      var d = Math.hypot(a[0] + t * dx - x, a[1] + t * dy - y);
      if (!found || d < found.distance) found = { at: i, t: t, distance: d };
    }
    return found;
  }

  /**
   * What the pointer at (x, y) takes: the nearest of `points` ({ screen:
   * [x, y] }) within SNAP_PIXELS, else the nearest of `lines` ({ screen: list
   * of [x, y] or null }) within EDGE_PIXELS, else null.
   */
  function pickNear(points, lines, x, y) {
    var best = null, near = SNAP_PIXELS;
    points.forEach(function (p) {
      var d = p.screen ? Math.hypot(p.screen[0] - x, p.screen[1] - y) : Infinity;
      if (d <= near) { near = d; best = p; }
    });
    if (best) return best;
    near = EDGE_PIXELS;
    lines.forEach(function (line) {
      var on = nearestOnScreen(line.screen, x, y);
      if (on && on.distance <= near) { near = on.distance; best = line; }
    });
    return best;
  }

  /** Where a model point shows on a canvas of w × h CSS pixels under the
   *  column-major matrix `mvp`; null behind the camera. */
  function screenPoint(mvp, p, w, h) {
    var x = mvp[0] * p[0] + mvp[4] * p[1] + mvp[8] * p[2] + mvp[12];
    var y = mvp[1] * p[0] + mvp[5] * p[1] + mvp[9] * p[2] + mvp[13];
    var d = mvp[3] * p[0] + mvp[7] * p[1] + mvp[11] * p[2] + mvp[15];
    return d > 0 ? [(x / d + 1) / 2 * w, (1 - y / d) / 2 * h] : null;
  }

  /**
   * `v` with at most `digits` decimals and none that say nothing: 15, not
   * 15.0000; 22.5; never -0. (With a decimal point.)
   */
  function trimmed(v, digits) {
    var text = v.toFixed(digits);
    if (text.indexOf(".") !== -1) text = text.replace(/\.?0+$/, "");
    return text === "-0" ? "0" : text;
  }

  /**
   * `v` as trimmed() writes it, with more decimals (up to six) when a value
   * that is not zero would read as "0".
   */
  function trimmedNonZero(v, digits) {
    var text = trimmed(v, digits);
    while (text === "0" && v && digits < 6) text = trimmed(v, ++digits);
    return text;
  }

  /** Whether two picks of faces lie on one marked face of one occurrence. */
  function onSameFace(a, b) {
    if (!a.triangles || !b.triangles) return false;
    if ((a.m ? a.m.byteOffset : -1) !== (b.m ? b.m.byteOffset : -1)) return false;
    return a.triangles.indexOf(b.triangle) !== -1 || b.triangles.indexOf(a.triangle) !== -1;
  }

  /**
   * The direction the triangles `corners` ([[p0, p1, p2], …]) of a face look
   * in, weighted by their areas (a thin triangle alone is too coarse), or null
   * when they do not lie in one plane.
   */
  function faceNormal(corners) {
    var normals = corners.map(function (c) {
      var u = [c[1][0] - c[0][0], c[1][1] - c[0][1], c[1][2] - c[0][2]];
      var w = [c[2][0] - c[0][0], c[2][1] - c[0][1], c[2][2] - c[0][2]];
      return [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
    });
    var largest = null, most = 0;
    normals.forEach(function (n) {
      var l = Math.hypot(n[0], n[1], n[2]);
      if (l > most) { most = l; largest = n; }
    });
    if (!largest) return null;
    var sum = [0, 0, 0];
    normals.forEach(function (n) {
      var sign = n[0] * largest[0] + n[1] * largest[1] + n[2] * largest[2] < 0 ? -1 : 1;
      for (var k = 0; k < 3; k++) sum[k] += sign * n[k];
    });
    var length = Math.hypot(sum[0], sum[1], sum[2]);
    var unit = [sum[0] / length, sum[1] / length, sum[2] / length];
    var bent = normals.some(function (n) {
      var l = Math.hypot(n[0], n[1], n[2]);
      // (the direction of a sliver says nothing)
      return l > most * 1e-3 && Math.abs(n[0] * unit[0] + n[1] * unit[1] + n[2] * unit[2]) / l < 0.99985;
    });
    return bent ? null : unit;
  }

  /**
   * Whether `point`, seen from `eye`, is behind what the ray to it hits at
   * `hit` (null: nothing), by more than `slack`.
   */
  function isHidden(eye, point, hit, slack) {
    if (!hit) return false;
    function from(p) { return Math.hypot(p[0] - eye[0], p[1] - eye[1], p[2] - eye[2]); }
    return from(hit) < from(point) - slack;
  }

  /**
   * The distance of two parallel faces, each { point, normal } (null: not a
   * flat face): { value, from, to } with the line square to them from the
   * first picked point; null when not parallel or in one plane.
   */
  function faceGap(a, b) {
    if (!a.normal || !b.normal) return null;
    var n = a.normal, m = b.normal;
    // parallel to within 0.006°: a slight slope has no one distance
    if (Math.hypot(n[1] * m[2] - n[2] * m[1], n[2] * m[0] - n[0] * m[2], n[0] * m[1] - n[1] * m[0]) > 1e-4) return null;
    var d = (b.point[0] - a.point[0]) * n[0] + (b.point[1] - a.point[1]) * n[1] + (b.point[2] - a.point[2]) * n[2];
    var size = Math.abs(d);
    if (!(size > 1e-4)) return null;
    return { value: size, from: a.point, to: [a.point[0] + n[0] * d, a.point[1] + n[1] * d, a.point[2] + n[2] * d] };
  }

  /**
   * The dimension of two picks: what the exact data says (`exact`:
   * TeamCraftExactMeasure.dimension), else on the mesh the distance of two
   * parallel flat faces, else that of the picked points. The text says which it
   * is and has the `unit` when it is known; `value` is what *Copy* takes.
   */
  function dimensionOf(a, b, exact, fixed, unit) {
    if (exact) {
      // (without a number – one flat face – the words are the value)
      var value = typeof exact.value === "number" ?
        fixed(exact.value) + (exact.unit === "°" ? "°" : exact.unit ? " " + exact.unit : "") : exact.label;
      return {
        text: exact.label + " (CAD)", value: value,
        cad: true, from: exact.from || a.point, to: exact.to || b.point
      };
    }
    var gap = faceGap(a, b);
    var d = fixed(gap ? gap.value : Math.hypot(b.point[0] - a.point[0], b.point[1] - a.point[1], b.point[2] - a.point[2]));
    if (unit) d += " " + unit;
    return {
      text: (gap ? "Faces ≈ " : "≈ ") + d + " (mesh)", value: d, cad: false, faces: !!gap,
      from: a.point, to: gap ? gap.to : b.point
    };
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
   * options.exact     () => Promise of the exact surfaces of the file (see
   *                   exact-measure.js) or null; asked when *Measure* is
   *                   switched on, so that showing a model waits for nothing.
   *                   An error is shown as the reason why there are none
   * options.unit      the unit of the model's lengths ("mm"), "" when unknown
   * options.exactParts  true: options.exact({ index, key }) gives the surfaces
   *                   of one part of an assembly (its own triangles and
   *                   coordinates), asked when the part is first picked
   * options.shading   { get(key), set(key, shading) }: keeps the normals
   *                   computed for a part of an assembly, so that the next view
   *                   that places it does not compute them again
   * options.onReady   called when the model is shown
   * options.spaceMouse  { settings, source, button }: a 3D mouse (6-axis
   *                   controller, see space-mouse.js); button asks the browser
   *                   for the device and stays hidden once one is connected
   * options.onError   called with the text of every error the viewer shows
   *                   (after the overlay shows it): the desktop adds *Report…*
   *
   * Returns { exportStl() → ArrayBuffer (binary STL), dispose() }.
   */
  // Neighbouring triangles whose normals differ by more stay apart: the edge
  // between them is sharp and is drawn as an edge (a 45° chamfer keeps both).
  var CREASE_COS = Math.cos(35 * Math.PI / 180);
  var SLICE = 5000;
  // Triangles (every part counted once) computed for one view, and smoothed
  // altogether, parts kept from earlier views included: the rest stays flat. A
  // graphics card that cannot take even these leaves the whole model flat
  // (applyShading).
  var COMPUTE_UP_TO = 6000000, SMOOTH_UP_TO = 9000000;
  // A slice of the computation: with its last step it stays near 8 ms. None
  // runs this soon after the user moved the view.
  var SLICE_MS = 5, IDLE_MS = 250;
  // set when the graphics driver gave up on a smooth model: flat from then on
  var FLAT_KEY = "teamcraft-viewer-flat";

  // atan2(y, x) for y >= 0 within 0.005 rad: enough to weigh a normal, and much
  // faster than Math.atan2 over millions of corners.
  function cornerAngle(y, x) {
    var ax = x < 0 ? -x : x, big = ax > y ? ax : y;
    if (!big) return 0;
    var r = (ax > y ? y : ax) / big, a = r * (0.7854 + 0.273 * (1 - r));
    if (y > ax) a = 1.5708 - a;
    return x < 0 ? 3.14159 - a : a;
  }

  /**
   * Smooth normals and sharp edges of one part: its points and its triangles,
   * numbered from the part's first point. A point on a sharp edge is split:
   * the copies follow the part's own points (`source` names the point each
   * copies), so the triangles keep their order. Nothing given is changed.
   * Winding is ignored: flipped triangles shade the same.
   *
   * A generator that yields now and then; returns { index, normals (Int16, 4
   * per point), source, edges (pairs of the part's points) }, which stays
   * right for as long as the part's points and triangles do.
   */
  function* shadePart(positions, indices) {
    var size = positions.length / 3, count = indices.length;
    var index = new Uint32Array(indices);
    var normals = new Int16Array(size * 4), source = [], edges = [], work = 0;

    function store(vertex, x, y, z) {
      if (vertex * 4 >= normals.length) {
        var more = new Int16Array(normals.length * 2 + 64); // four values per point
        more.set(normals);
        normals = more;
      }
      var k = 32767 / (Math.sqrt(x * x + y * y + z * z) || 1);
      normals[vertex * 4] = x * k;
      normals[vertex * 4 + 1] = y * k;
      normals[vertex * 4 + 2] = z * k;
    }
    var triangles = count / 3;
    // unit normal per triangle (zero for a degenerate one) and the angle at every corner
    var face = new Float32Array(count), angle = new Float32Array(count);
    var start = new Uint32Array(size + 1);
    for (var t = 0; t < triangles; t++) {
      var i = t * 3;
      var a = indices[i] * 3, b = indices[i + 1] * 3, c = indices[i + 2] * 3;
      var ux = positions[b] - positions[a], uy = positions[b + 1] - positions[a + 1], uz = positions[b + 2] - positions[a + 2];
      var vx = positions[c] - positions[a], vy = positions[c + 1] - positions[a + 1], vz = positions[c + 2] - positions[a + 2];
      var nx = uy * vz - uz * vy, ny = uz * vx - ux * vz, nz = ux * vy - uy * vx;
      var area = Math.sqrt(nx * nx + ny * ny + nz * nz);
      if (area > 0) {
        face[t * 3] = nx / area;
        face[t * 3 + 1] = ny / area;
        face[t * 3 + 2] = nz / area;
      }
      var dot = ux * vx + uy * vy + uz * vz;
      var atA = cornerAngle(area, dot), atB = cornerAngle(area, ux * ux + uy * uy + uz * uz - dot);
      angle[t * 3] = atA;
      angle[t * 3 + 1] = atB;
      angle[t * 3 + 2] = Math.max(0, Math.PI - atA - atB);
      for (var k = 0; k < 3; k++) start[indices[i + k] + 1]++;
      if (++work >= SLICE) { work = 0; yield; }
    }
    // the corners of every vertex, one after another
    var most = 0;
    for (var v = 0; v < size; v++) {
      if (start[v + 1] > most) most = start[v + 1];
      start[v + 1] += start[v];
    }
    var next = start.slice(0, size), corners = new Uint32Array(count);
    for (var n = 0; n < count; n++) corners[next[indices[n]]++] = n;
    // per neighbour of the vertex at hand: the corners that share the edge to it
    var seen = new Uint32Array(size), slot = new Uint32Array(size);
    var parent = new Int32Array(most), near = new Uint32Array(most * 2);
    var shared = new Uint32Array(most * 2), first = new Int32Array(most * 2), second = new Int32Array(most * 2);
    var sum = new Float64Array(most * 3), made = new Int32Array(most);
    var find = function (x) {
      while (parent[x] !== x) x = parent[x] = parent[parent[x]];
      return x;
    };
    for (v = 0; v < size; v++) {
      var begin = start[v], degree = start[v + 1] - begin, neighbours = 0, d, e;
      if (!degree) continue;
      for (d = 0; d < degree; d++) {
        parent[d] = d;
        var corner = corners[begin + d], tri = corner - corner % 3;
        for (e = 1; e < 3; e++) {
          var w = indices[tri + (corner - tri + e) % 3];
          if (w === v) continue;
          if (seen[w] !== v + 1) {
            seen[w] = v + 1;
            slot[w] = neighbours;
            near[neighbours] = w;
            shared[neighbours] = 0;
            neighbours++;
          }
          var at = slot[w];
          if (shared[at] === 0) first[at] = d;
          else if (shared[at] === 1) second[at] = d;
          shared[at]++;
        }
      }
      for (e = 0; e < neighbours; e++) {
        var smooth = false;
        if (shared[e] === 2) {
          var p = corners[begin + first[e]], q = corners[begin + second[e]];
          p -= p % 3;
          q -= q % 3;
          var cos = face[p] * face[q] + face[p + 1] * face[q + 1] + face[p + 2] * face[q + 2];
          var both = (face[p] || face[p + 1] || face[p + 2]) && (face[q] || face[q + 1] || face[q + 2]);
          // a degenerate triangle makes no edge
          smooth = !both || Math.abs(cos) >= CREASE_COS;
          if (smooth) parent[find(first[e])] = find(second[e]);
        }
        if (!smooth && v < near[e]) edges.push(v, near[e]);
      }
      // one normal per group of smoothly joined triangles, weighted by angle
      sum.fill(0, 0, degree * 3);
      for (d = 0; d < degree; d++) {
        var root = find(d), here = corners[begin + d], ref = corners[begin + root];
        var weight = angle[here];
        here -= here % 3;
        ref -= ref % 3;
        if (face[here] * face[ref] + face[here + 1] * face[ref + 1] + face[here + 2] * face[ref + 2] < 0) weight = -weight;
        sum[root * 3] += face[here] * weight;
        sum[root * 3 + 1] += face[here + 1] * weight;
        sum[root * 3 + 2] += face[here + 2] * weight;
        made[d] = -1;
      }
      var groups = 0;
      for (d = 0; d < degree; d++) {
        var group = find(d);
        if (made[group] < 0) {
          made[group] = groups++ ? size + source.push(v) - 1 : v;
          store(made[group], sum[group * 3], sum[group * 3 + 1], sum[group * 3 + 2]);
        }
        index[corners[begin + d]] = made[group];
      }
      work += degree;
      if (work >= SLICE) { work = 0; yield; }
    }
    return {
      index: index, normals: normals.slice(0, (size + source.length) * 4),
      source: new Uint32Array(source), edges: new Uint32Array(edges)
    };
  }

  /**
   * `shadePart` for every part of a mesh, each once however often it is placed,
   * put together for the buffers: the copies follow all the mesh's vertices.
   * A part's result is kept in its group (`shading`): a mesh that takes over
   * the group of one already shaded (the same points and triangles) does not
   * compute it again. `mesh.indices` is not changed.
   *
   * With `chosen` (one flag per part) the other parts stay flat: their
   * triangles as they are, no normals (the shader then takes the face's) and
   * no edges.
   *
   * Yields like `shadePart`; returns { index, normals (Int16, 4 per vertex),
   * source, edges (vertex pairs), edgeRanges (per part: first and count) }.
   */
  function* shadeSteps(mesh, chosen) {
    var vertices = mesh.positions.length / 3;
    var groups = mesh.groups || [{ firstIndex: 0, indexCount: mesh.indices.length, firstVertex: 0, vertexCount: vertices }];
    var parts = [], copies = 0, lines = 0, r, k;
    for (r = 0; r < groups.length; r++) {
      var g = groups[r];
      if (chosen && !chosen[r]) { parts.push(null); continue; }
      if (!g.shading) {
        var local = new Uint32Array(g.indexCount);
        for (k = 0; k < g.indexCount; k++) local[k] = mesh.indices[g.firstIndex + k] - g.firstVertex;
        g.shading = yield* shadePart(mesh.positions.subarray(g.firstVertex * 3, (g.firstVertex + g.vertexCount) * 3), local);
      }
      parts.push(g.shading);
      copies += g.shading.source.length;
      lines += g.shading.edges.length;
    }
    var index = new Uint32Array(mesh.indices.length), normals = new Int16Array((vertices + copies) * 4);
    var source = new Uint32Array(copies), edges = new Uint32Array(lines), edgeRanges = [];
    var copy = 0, line = 0;
    for (r = 0; r < groups.length; r++) {
      var part = parts[r], first = groups[r].firstVertex, size = groups[r].vertexCount;
      yield;
      if (!part) {
        var from = groups[r].firstIndex;
        index.set(mesh.indices.subarray(from, from + groups[r].indexCount), from);
        edgeRanges.push({ first: line, count: 0 });
        continue;
      }
      // a point of the part among all vertices of the mesh
      var place = function (v) { return v < size ? first + v : vertices + copy + v - size; };
      for (k = 0; k < part.index.length; k++) index[groups[r].firstIndex + k] = place(part.index[k]);
      for (k = 0; k < part.edges.length; k++) edges[line + k] = place(part.edges[k]);
      for (k = 0; k < part.source.length; k++) source[copy + k] = first + part.source[k];
      normals.set(part.normals.subarray(0, size * 4), first * 4);
      normals.set(part.normals.subarray(size * 4), (vertices + copy) * 4);
      edgeRanges.push({ first: line, count: part.edges.length });
      copy += part.source.length;
      line += part.edges.length;
    }
    return { index: index, normals: normals, source: source, edges: edges, edgeRanges: edgeRanges };
  }

  /**
   * The parts to smooth, in the order to do them: those with few triangles for
   * their visible size first (the size of their box times how often they are
   * placed). Each is taken while it fits: at most `smooth` triangles in all,
   * of them at most `compute` in parts that have no shading yet.
   */
  function smoothingOrder(groups, compute, smooth) {
    var parts = [];
    groups.forEach(function (g, r) {
      if (!g.indexCount || g.count === 0) return;
      var x = g.box[3] - g.box[0], y = g.box[4] - g.box[1], z = g.box[5] - g.box[2];
      var size = (x * x + y * y + z * z) * g.count;
      var triangles = g.indexCount / 3;
      parts.push({ part: r, triangles: triangles, kept: !!g.shading, density: size > 0 ? triangles / size : Infinity });
    });
    parts.sort(function (a, b) { return a.density === b.density ? a.part - b.part : a.density < b.density ? -1 : 1; });
    var order = [], used = 0, computed = 0;
    parts.forEach(function (p) {
      var more = p.kept ? 0 : p.triangles;
      if (used + p.triangles > smooth || computed + more > compute) return;
      used += p.triangles;
      computed += more;
      order.push(p.part);
    });
    return order;
  }

  /** `shadeSteps` run to its end at once. */
  function shade(mesh, chosen) {
    var steps = shadeSteps(mesh, chosen), step;
    do { step = steps.next(); } while (!step.done);
    return step.value;
  }

  /** `data` (`width` values per vertex) with the copies `source` names appended. */
  function withCopies(data, width, source) {
    var out = new data.constructor(data.length + source.length * width);
    out.set(data);
    for (var i = 0; i < source.length; i++) {
      for (var k = 0; k < width; k++) out[data.length + i * width + k] = data[source[i] * width + k];
    }
    return out;
  }

  /** The table of flag 32 at `at`: red, green, blue, opacity per part (opacity
   *  0: the part has no colour of its own). Null when it is not all there. */
  function partColorTable(buffer, at, parts) {
    at = Math.ceil(at / 4) * 4;
    return at + parts * 4 <= buffer.byteLength ? new Uint8Array(buffer, at, parts * 4) : null;
  }

  // How the model is drawn, and whether in the file's colours; kept per browser
  // (the desktop app has its own).
  var DISPLAY_KEY = "teamcraft-viewer-display", COLORS_KEY = "teamcraft-viewer-colors";
  var DISPLAYS = [
    { id: "shaded", label: "Shaded", faces: 1, edges: false },
    { id: "edges", label: "Shaded with edges", faces: 1, edges: true },
    { id: "wireframe", label: "Wireframe", faces: 0.08, edges: true },
    { id: "transparent", label: "Transparent", faces: 0.35, edges: true }
  ];

  function displayMode(id) {
    return DISPLAYS.filter(function (d) { return d.id === id; })[0] || DISPLAYS[0];
  }

  function stored(key) {
    try { return window.localStorage.getItem(key); } catch (e) { return null; }
  }

  function keep(key, value) {
    try { window.localStorage.setItem(key, value); } catch (e) { /* blocked */ }
  }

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

    function rotationZ(a) {
      var c = Math.cos(a), s = Math.sin(a);
      return new Float32Array([c, s, 0, 0, -s, c, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]);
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
      // dispose() gives the context up itself: that is no failure, and it must
      // not turn smooth shading off for the models that follow
      if (disposed) return;
      e.preventDefault();
      drawable = null;
      if (layer) layer.textContent = "";
      if (shadingSent) {
        try { window.sessionStorage.setItem(FLAT_KEY, "1"); } catch (err) { /* blocked */ }
      }
      fail("The graphics driver stopped the 3D view (WebGL context lost) – the model may be too large for this " +
        "computer. Open the 3D viewer again to retry" + (shadingSent ? ": it is then drawn without smooth shading." : "."));
    });

    // No normals are transferred: the first frames shade every triangle flat
    // (screen-space derivatives), then the normals computed here (shadeSteps)
    // take over. Both are turned to the viewer, so mirrored parts and flipped
    // triangles are lit like the others.
    // Section plane (model coordinates): fragments on its positive side are
    // cut away, so the inside shows; cut faces seen from behind stay dark.
    // aX, aY, aZ, aT place an occurrence (p·R + t); identity otherwise
    var VERT = "#version 300 es\nin vec3 aPos; in vec3 aCol; in vec3 aNormal; in vec3 aX; in vec3 aY; in vec3 aZ; in vec3 aT;\n" +
      "uniform mat4 uMvp; uniform mat4 uMv; uniform float uSize; out vec3 vView; out vec3 vCol; out vec3 vModel; out vec3 vNormal;\n" +
      "void main() { vec3 p = aPos.x * aX + aPos.y * aY + aPos.z * aZ + aT;\n" +
      "  vNormal = mat3(uMv) * (aNormal.x * aX + aNormal.y * aY + aNormal.z * aZ);\n" +
      "  vCol = aCol; vModel = p; vView = (uMv * vec4(p, 1.0)).xyz; gl_Position = uMvp * vec4(p, 1.0); gl_PointSize = uSize; }";
    var FRAG = "#version 300 es\nprecision highp float; in vec3 vView; in vec3 vCol; in vec3 vModel; in vec3 vNormal;\n" +
      "uniform bool uPoints; uniform bool uSmooth; uniform bool uClipOn; uniform vec4 uClip; uniform float uAlpha; uniform float uTint; out vec4 frag;\n" +
      "void main() { if (uClipOn && dot(vModel, uClip.xyz) > uClip.w) discard;\n" +
      "  if (uPoints) { frag = vec4(vCol * uTint, uAlpha); return; }\n" +
      "  vec3 n = normalize(cross(dFdx(vView), dFdy(vView)));\n" +
      "  if (uSmooth && dot(vNormal, vNormal) > 0.0) { vec3 s = normalize(vNormal); n = dot(s, n) < 0.0 ? -s : s; }\n" +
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
      normal: gl.getAttribLocation(program, "aNormal"),
      smooth: gl.getUniformLocation(program, "uSmooth"),
      tint: gl.getUniformLocation(program, "uTint"),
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
    // Measuring: on or off and the decimals shown (remembered per browser).
    var measure = { on: false, decimals: 2 };
    // the first pick of the running measurement (`marks`), the finished ones
    // and what lies under the pointer
    var marks = [], done = [], hover = null;
    // The exact surfaces of the file, or of the parts of an assembly (by part
    // number): the answer (null: none) or the reason why there is none.
    var exact = new Map();
    function askExact(part) {
      if (!options.exact || !window.TeamCraftExactMeasure || exact.has(part)) return;
      var g = loaded && loaded.groups ? loaded.groups[part] : null;
      // (a part without a key cannot be asked about)
      if (g && (!options.exactParts || !g.key)) return;
      var entry = { surfaces: null, reason: "", mesh: null, fitting: null };
      exact.set(part, entry);
      options.exact(g ? { index: part, key: g.key || "" } : null).then(function (answer) {
        entry.surfaces = answer || null;
        if (measureView) measureView.show();
        redraw();
      }, function (err) {
        entry.reason = (err && err.message) || String(err);
        if (measureView) measureView.show();
      });
    }
    // the answer about a part if it is about the mesh shown, else null:
    // somebody may have checked in another version since
    function fittingSurfaces(part) {
      var entry = exact.get(part);
      if (!entry || !entry.surfaces || !loaded || !loaded.indices) return null;
      if (entry.mesh !== loaded) {
        entry.mesh = loaded;
        var g = loaded.groups ? loaded.groups[part] : null, positions = loaded.positions, indices = loaded.indices;
        if (g) {
          positions = positions.slice(g.firstVertex * 3, (g.firstVertex + g.vertexCount) * 3);
          indices = new Uint32Array(g.indexCount);
          for (var i = 0; i < g.indexCount; i++) indices[i] = loaded.indices[g.firstIndex + i] - g.firstVertex;
        }
        entry.fitting = window.TeamCraftExactMeasure.forMesh(entry.surfaces, positions, indices);
      }
      return entry.fitting;
    }
    // why there are no dimensions from the CAD file for `part`, or ""
    function exactReason(part) {
      var entry = exact.get(part);
      if (!entry || !loaded) return "";
      if (entry.reason || !entry.surfaces || fittingSurfaces(part)) return entry.reason;
      return "they are about another version of the file than the one shown.";
    }
    // what the CAD file says about the picks, or "": the faces of a single part
    // together, one face of an occurrence by itself
    function exactText(picks) {
      var tool = window.TeamCraftExactMeasure, text = "";
      var surfaces = loaded && !loaded.groups ? fittingSurfaces(0) : null;
      if (surfaces && !picks.some(function (p) { return p.m || p.type !== "face"; })) {
        text = tool.text(surfaces, picks.map(function (p) { return p.own; }), exactFixed);
      } else if (picks.length === 1) {
        var shape = shapeOf(picks[0]);
        text = shape ? tool.describe(shape, exactFixed) : "";
      }
      return text && text + " (from the CAD file). ";
    }
    // the unit of the lengths shown, "" when nothing says it
    function unit() {
      return options.unit || (!(loaded && loaded.groups) && fittingSurfaces(0) ? "mm" : "");
    }
    // 3D notes of the shown version (options.notes: list/add/remove)
    var notes = [];
    var noting = false;
    var notesApi = options.notes || null;
    try {
      var saved = window.localStorage.getItem("teamcraft-viewer-decimals");
      if (saved !== null && saved !== "" && Number(saved) >= 0 && Number(saved) <= 6) {
        measure.decimals = Number(saved);
        measure.chosen = true;
      }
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
    var markVao = gl.createVertexArray();

    // where the camera stands, in model coordinates
    function eye() {
      var R = lastFrame.rot;
      return [0, 1, 2].map(function (i) { return R[i * 4 + 2] * view.dist + view.center[i]; });
    }

    // The model point under canvas pixel (x, y), or null; `at` as in rayHit.
    // Points of a point cloud are not picked.
    function pick(x, y, at) {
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
      return rayHit(loaded, o, d, clipPlane(), at);
    }

    // The face under a hit: that of the CAD file when its data fits the mesh
    // (`shape` null for a surface without dimensions), else that of the mesh.
    function faceMark(hit, at) {
      var part = partOf(loaded, at.triangle);
      var g = loaded.groups ? loaded.groups[part] : null;
      var from = g ? g.firstIndex : 0, to = g ? g.firstIndex + g.indexCount : loaded.indices.length;
      // (`own`: the triangle counted within its part)
      var mark = {
        type: "face", point: hit, triangle: at.triangle, own: at.triangle - from / 3, m: at.m || null, part: part,
        edge: null, normal: null, triangles: null
      };
      var surfaces = fittingSurfaces(part);
      if (surfaces) {
        var face = findRange(surfaces.faces, mark.own);
        if (face) {
          mark.triangles = [];
          for (var t = face[0]; t < face[0] + face[1]; t++) mark.triangles.push(from / 3 + t);
        }
      }
      // the face borders a mesh brings itself (per part: [first, count], counted
      // within the part) need no guessing by angles
      var ranges = !mark.triangles && loaded.faceRanges ? loaded.faceRanges[part] : null;
      var range = ranges ? findRange(ranges, mark.own) : null;
      if (range) {
        mark.triangles = [];
        for (var r = range[0]; r < range[0] + range[1]; r++) mark.triangles.push(from / 3 + r);
      }
      // in a very large part, or a very large face, only the point is marked
      var flat = face && (surfaces.shapes[face[2]] || {}).kind === "plane";
      if (!range && (!face || flat) && to - from <= 3000000) {
        var owner = g || loaded;
        if (!owner.around) owner.around = vertexTriangles(loaded.indices, from, to);
        var region = faceRegion(loaded.positions, loaded.indices, owner.around, at.triangle);
        // a CAD face that leaves out triangles of its plane which belong to no
        // other face is incomplete: the connected face of the mesh is lit
        if (!face || (region && region.some(function (r) { return !findRange(surfaces.faces, r - from / 3); }))) mark.triangles = region;
      }
      mark.triangles = mark.triangles || [];
      mark.normal = flatNormal(mark);
      var list = new Uint32Array(mark.triangles.length * 3);
      mark.triangles.forEach(function (t, n) {
        for (var k = 0; k < 3; k++) list[n * 3 + k] = loaded.indices[t * 3 + k];
      });
      // no vertex array bound: its own index buffer stays
      gl.bindVertexArray(null);
      mark.buffer = gl.createBuffer();
      gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, mark.buffer);
      gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, list, gl.STATIC_DRAW);
      mark.count = list.length;
      var border = mark.triangles.length > 30000 ? [] : regionOutline(loaded.indices, mark.triangles);
      // a very ragged border is not drawn: it would slow down every frame
      mark.border = border.length > 8000 ? [] : border.map(function (v) {
        var p = loaded.positions;
        return placedPoint(mark.m, p[v * 3], p[v * 3 + 1], p[v * 3 + 2]);
      });
      return mark;
    }

    // the direction a face looks in where it is placed, or null when it bends
    function flatNormal(mark) {
      var p = loaded.positions, idx = loaded.indices;
      // a surface the CAD file knows to bend is not flat, however small
      var shape = shapeOf(mark);
      if (shape && shape.kind !== "plane") return null;
      return faceNormal(mark.triangles.map(function (t) {
        return [0, 1, 2].map(function (k) {
          var v = idx[t * 3 + k] * 3;
          return placedPoint(mark.m, p[v], p[v + 1], p[v + 2]);
        });
      }));
    }

    // the surface of a pick as the CAD file has it, also when its data arrived
    // after the click; null without
    function shapeOf(mark) {
      var surfaces = mark.type === "face" ? fittingSurfaces(mark.part) : null;
      var face = surfaces ? findRange(surfaces.faces, mark.own) : null;
      return face ? surfaces.shapes[face[2]] || null : null;
    }

    // which occurrence a pick is on
    function placeOf(mark) { return mark.m ? mark.m.byteOffset : -1; }

    // whether a hit lies on the face that is marked already
    function onMark(mark, at) {
      if (!mark || !mark.triangles || placeOf(mark) !== (at.m ? at.m.byteOffset : -1)) return false;
      return mark.triangle === at.triangle || mark.triangles.indexOf(at.triangle) !== -1;
    }

    // Line of points, placed: `points` flat, in part coordinates.
    function placedLine(m, points) {
      var line = [];
      for (var i = 0; i + 2 < points.length; i += 3) line.push(placedPoint(m, points[i], points[i + 1], points[i + 2]));
      return line;
    }

    // The corners, edge midpoints and circle centres, and the edges, of the
    // face under a hit, as selections; nothing without exact data.
    function edgeChoices(hit, at) {
      var found = { points: [], lines: [] };
      var tool = window.TeamCraftExactMeasure, part = partOf(loaded, at.triangle);
      var surfaces = fittingSurfaces(part);
      if (!surfaces || !tool.edgesAt) return found;
      var from = loaded.groups ? loaded.groups[part].firstIndex / 3 : 0, m = at.m || null;
      tool.edgesAt(surfaces, at.triangle - from).forEach(function (edge) {
        found.lines.push({ type: "edge", point: hit, m: m, part: part, edge: edge, line: placedLine(m, edge.points) });
        (tool.snaps ? tool.snaps(edge) : []).forEach(function (s) {
          found.points.push({ type: s.type, point: placedPoint(m, s.point[0], s.point[1], s.point[2]), m: m, part: part, edge: edge });
        });
      });
      return found;
    }

    // What the canvas pixel (x, y) selects, or null; `current` itself when it is
    // the face already under the pointer. A snap point of the face last looked
    // at also counts beside that face (the centre of a hole lies in the hole).
    var choices = { points: [], lines: [] };
    function selectionAt(x, y, current, clicked) {
      if (!lastFrame) return null;
      var at = {}, hit = pick(x, y, at);
      var w = canvas.clientWidth, h = canvas.clientHeight;
      function screen(p) { return screenPoint(lastFrame.mvp, p, w, h); }
      var plane = clipPlane();
      // not cut away, and nothing in front of it (a circle's centre may lie in
      // its hole, behind the wall of its own part, but not behind another)
      function seen(c, point) {
        if (plane && point[0] * plane[0] + point[1] * plane[1] + point[2] * plane[2] > plane[3] + view.radius * 1e-4) return false;
        var s = screen(point), by = {};
        if (!s) return false;
        var front = pick(s[0], s[1], by);
        if (c.type === "centre" && front && placeOf({ m: by.m }) === placeOf(c)) return true;
        return !isHidden(eye(), point, front, view.radius * 4e-3);
      }
      // the point of a drawn edge under the pointer
      function onLine(c) {
        var on = nearestOnScreen(c.screen, x, y), p = c.line[on.at - 1], q = c.line[on.at];
        return [0, 1, 2].map(function (i) { return p[i] + (q[i] - p[i]) * on.t; });
      }
      // (rays spent on seeing whether a point is visible, for both faces)
      var rays = 0;
      function near(found) {
        found.points.forEach(function (c) { c.screen = screen(c.point); });
        found.lines.forEach(function (c) { c.screen = c.line.map(screen); });
        var points = found.points.slice(), lines = found.lines.slice(), chosen;
        // (each test is a ray through the whole model: a few, then give up)
        while (rays < 4 && (chosen = pickNear(points, lines, x, y))) {
          rays++;
          var edge = chosen.type === "edge";
          if (seen(chosen, edge ? onLine(chosen) : chosen.point)) return chosen;
          var list = edge ? lines : points;
          list.splice(list.indexOf(chosen), 1);
        }
        return null;
      }
      // the file is asked about a part on a click only, never for the pointer
      // passing by (a single part: when Measure is switched on)
      if (hit && clicked) askExact(partOf(loaded, at.triangle));
      var own = hit ? edgeChoices(hit, at) : { points: [], lines: [] };
      // (the face looked at before is often this one: not twice)
      var again = own.lines.length && choices.lines.length && own.lines[0].edge === choices.lines[0].edge &&
        placeOf(own.lines[0]) === placeOf(choices.lines[0]);
      var chosen = near(own) || (again ? null : near(choices));
      if (own.lines.length) choices = own;
      if (chosen) {
        var copy = Object.assign({}, chosen);
        // on an edge the picked point is the one under the pointer
        if (copy.type === "edge") copy.point = onLine(copy);
        return copy;
      }
      if (!hit) return null;
      return onMark(current, at) ? current : faceMark(hit, at);
    }

    // the same thing picked: nothing to draw anew
    function sameChoice(a, b) {
      if (a === b || !a || !b) return a === b;
      return !a.triangles && !b.triangles && a.type === b.type && a.edge === b.edge && placeOf(a) === placeOf(b) &&
        (a.type === "edge" || a.point.join() === b.point.join());
    }

    function dropMark(mark) { if (mark && mark.buffer) gl.deleteBuffer(mark.buffer); }

    function dropHover() {
      var had = !!hover;
      window.clearTimeout(hoverTimer);
      dropMark(hover);
      hover = null;
      return had;
    }

    // the running measurement only
    function clearPicks() {
      marks.forEach(dropMark);
      dropHover();
      marks = [];
    }

    function dropMeasure(measurement) {
      dropMark(measurement.a);
      dropMark(measurement.b);
    }

    // what is lit: the running pick, else the two of the last measurement
    function litMarks() {
      var last = done[done.length - 1];
      return marks.length ? marks : last ? [last.a, last.b] : [];
    }

    // the dimension of two picks; two picks of one surface describe it
    function dimension(a, b) {
      var tool = window.TeamCraftExactMeasure;
      var shape = shapeOf(a);
      var same = shape && shape === shapeOf(b) && placeOf(a) === placeOf(b);
      // on one flat face the two points are what is measured
      if (same && shape.kind === "plane") return dimensionOf({ point: a.point }, { point: b.point }, null, fixed, unit());
      if (same) {
        var words = tool.describe(shape, exactFixed);
        if (words) return { text: words + " (CAD)", value: words, cad: true, from: a.point, to: a.point };
      }
      // one face of the mesh twice: it has no distance from itself (a slight
      // bend or rounding would make one up)
      if (!shape && onSameFace(a, b)) return dimensionOf({ point: a.point }, { point: b.point }, null, fixed, unit());
      function selection(m) {
        // a face without a known surface is a point picked on the mesh
        var s = shapeOf(m), type = m.type === "face" && !s ? "point" : m.type;
        return { type: type, point: m.point, shape: s, edge: m.edge, placement: m.m };
      }
      var said = tool && tool.dimension ? tool.dimension(selection(a), selection(b), exactFixed) : null;
      return dimensionOf(a, b, said, said ? exactFixed : fixed, unit());
    }

    function select(chosen) {
      dropHover();
      marks.push(chosen);
      if (marks.length === 2) {
        done.push({ a: marks[0], b: marks[1] });
        marks = [];
      }
      if (measureView) measureView.show();
      redraw();
    }

    // the finished measurements under the canvas: copy and delete
    var measureList = null;
    function showMeasures() {
      if (!measureList) return;
      // (rebuilt: stay where the list was, a new one at its end)
      var top = measureList.scrollTop, more = done.length > measureList.childElementCount - 1;
      measureList.textContent = "";
      measureList.hidden = !measure.on || !done.length;
      if (measureList.hidden) return;
      function button(parent, text, label, run) {
        var b = document.createElement("button");
        b.type = "button";
        b.className = "small";
        b.textContent = text;
        if (label) b.setAttribute("aria-label", label);
        b.addEventListener("click", function () { run(b); });
        parent.appendChild(document.createTextNode(" "));
        parent.appendChild(b);
      }
      function removed() {
        measureView.show();
        canvas.focus();
        redraw();
      }
      done.forEach(function (measurement, i) {
        var item = document.createElement("li");
        var shown = dimension(measurement.a, measurement.b);
        var text = document.createElement("span");
        text.textContent = shown.text;
        item.appendChild(text);
        button(item, "Copy", "Copy the value of measurement " + (i + 1), function (b) {
          var said = function (word) { b.textContent = word; };
          if (!window.navigator.clipboard) { said("Not possible"); return; }
          window.navigator.clipboard.writeText(shown.value).then(function () { said("Copied"); }, function () { said("Not possible"); });
        });
        button(item, "Delete", "Delete measurement " + (i + 1), function () {
          dropMeasure(measurement);
          done.splice(done.indexOf(measurement), 1);
          removed();
        });
        measureList.appendChild(item);
      });
      if (done.length > 1) {
        var all = document.createElement("li");
        all.style.listStyle = "none";
        button(all, "Delete all", "", function () {
          done.forEach(dropMeasure);
          done = [];
          removed();
        });
        measureList.appendChild(all);
      }
      measureList.scrollTop = more ? measureList.scrollHeight : top;
    }

    // the first and the second selection: orange and violet
    var MARK_COLORS = [[0.91, 0.35, 0.05], [0.49, 0.23, 0.93]];

    // the lit faces, over the model
    function drawMarks() {
      if (!measure.on) return;
      var list = litMarks().map(function (m, i) { return { mark: m, color: MARK_COLORS[i % 2], alpha: 0.65 }; })
        .filter(function (item) { return item.mark.buffer; });
      if (!list.length) return;
      gl.bindVertexArray(markVao);
      gl.bindBuffer(gl.ARRAY_BUFFER, drawable.positionBuffer);
      gl.enableVertexAttribArray(loc.pos);
      gl.vertexAttribPointer(loc.pos, 3, gl.FLOAT, false, 0, 0);
      gl.enable(gl.BLEND);
      gl.blendFuncSeparate(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA, gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
      gl.depthMask(false);
      gl.depthFunc(gl.LEQUAL);
      gl.enable(gl.POLYGON_OFFSET_FILL);
      gl.polygonOffset(-1, -2);
      // in the colour itself, whichever way the face is turned to the light
      gl.uniform1i(loc.points, 1);
      list.forEach(function (item) {
        var m = item.mark.m;
        if (m) loc.place.forEach(function (at, row) { gl.vertexAttrib3f(at, m[row * 3], m[row * 3 + 1], m[row * 3 + 2]); });
        else unplaced();
        gl.uniform1f(loc.alpha, item.alpha);
        gl.vertexAttrib3f(loc.col, item.color[0], item.color[1], item.color[2]);
        gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, item.mark.buffer);
        gl.drawElements(gl.TRIANGLES, item.mark.count, gl.UNSIGNED_INT, 0);
      });
      unplaced();
      gl.uniform1i(loc.points, drawable.points ? 1 : 0);
      gl.disable(gl.POLYGON_OFFSET_FILL);
      gl.depthFunc(gl.LESS);
      gl.depthMask(true);
      gl.disable(gl.BLEND);
      gl.uniform1f(loc.alpha, 1);
    }

    // Borders and values of the measurement, drawn over the canvas: they follow
    // the model and are never hidden in it.
    var layer = null;
    function svg(name, attributes) {
      var el = document.createElementNS("http://www.w3.org/2000/svg", name);
      Object.keys(attributes).forEach(function (k) { el.setAttribute(k, attributes[k]); });
      layer.appendChild(el);
      return el;
    }
    function css(color) { return "rgb(" + color.map(function (c) { return Math.round(c * 255); }).join(",") + ")"; }
    function drawLayer() {
      var shown = drawable && measure.on && lastFrame && (marks.length || done.length || hover);
      if (!layer) {
        if (!shown) return;
        layer = document.createElementNS("http://www.w3.org/2000/svg", "svg");
        layer.setAttribute("class", "viewer-measure");
        layer.setAttribute("aria-hidden", "true");
        layer.style.position = "absolute";
        layer.style.pointerEvents = "none";
        layer.style.overflow = "hidden";
        if (window.getComputedStyle(canvas.parentNode).position === "static") canvas.parentNode.style.position = "relative";
        canvas.parentNode.insertBefore(layer, canvas.nextSibling);
      }
      layer.textContent = "";
      if (!shown) return;
      var w = canvas.clientWidth, h = canvas.clientHeight;
      layer.style.left = canvas.offsetLeft + canvas.clientLeft + "px";
      layer.style.top = canvas.offsetTop + canvas.clientTop + "px";
      layer.setAttribute("width", w);
      layer.setAttribute("height", h);
      function at(p) { return screenPoint(lastFrame.mvp, p, w, h); }
      // a coloured line in a white one: visible on every part and background
      function line(d, color, width) {
        svg("path", { d: d, fill: "none", stroke: "#fff", "stroke-width": width + 2.5, "stroke-linecap": "round" });
        svg("path", { d: d, fill: "none", stroke: color, "stroke-width": width, "stroke-linecap": "round" });
      }
      // `step` 2: pairs of points (a border), 1: a chain (an edge)
      function path(points, step, color, width) {
        var d = "";
        for (var i = 0; i + 1 < points.length; i += step) {
          var a = at(points[i]), b = at(points[i + 1]);
          if (a && b) d += "M" + a[0].toFixed(1) + " " + a[1].toFixed(1) + "L" + b[0].toFixed(1) + " " + b[1].toFixed(1);
        }
        if (d) line(d, color, width);
      }
      function outline(mark, color, width) {
        if (mark.border) path(mark.border, 2, color, width);
        else if (mark.type === "edge") path(mark.line, 1, color, width + 1.5);
      }
      // a corner is a square, a midpoint a triangle, a centre a circle with a
      // cross, a picked point a dot
      function symbol(mark, color) {
        if (mark.type === "edge") return;
        var s = at(mark.point);
        if (!s) return;
        var x = s[0], y = s[1];
        var look = { fill: color, stroke: "#fff", "stroke-width": 2 };
        if (mark.type === "vertex") {
          svg("rect", Object.assign({ x: x - 5, y: y - 5, width: 10, height: 10 }, look));
        } else if (mark.type === "midpoint") {
          svg("path", Object.assign({ d: "M" + x + " " + (y - 6.5) + "L" + (x + 6) + " " + (y + 4.5) + "L" + (x - 6) + " " + (y + 4.5) + "Z" }, look));
        } else if (mark.type === "centre") {
          line("M" + (x - 9) + " " + y + "L" + (x + 9) + " " + y + "M" + x + " " + (y - 9) + "L" + x + " " + (y + 9), color, 1);
          svg("circle", { cx: x, cy: y, r: 7, fill: "none", stroke: "#fff", "stroke-width": 4.5 });
          svg("circle", { cx: x, cy: y, r: 7, fill: "none", stroke: color, "stroke-width": 2 });
        } else svg("circle", Object.assign({ cx: x, cy: y, r: 4.5 }, look));
      }
      function fill(mark, color) {
        var d = "", p = loaded.positions;
        mark.triangles.forEach(function (t) {
          var c = [0, 1, 2].map(function (k) {
            var v = loaded.indices[t * 3 + k] * 3;
            return at(placedPoint(mark.m, p[v], p[v + 1], p[v + 2]));
          });
          if (!c[0] || !c[1] || !c[2]) return;
          // wound one way, so that overlapping triangles add up, not cancel
          if ((c[1][0] - c[0][0]) * (c[2][1] - c[0][1]) < (c[1][1] - c[0][1]) * (c[2][0] - c[0][0])) c.reverse();
          d += "M" + c.map(function (q) { return q[0].toFixed(1) + " " + q[1].toFixed(1); }).join("L") + "Z";
        });
        if (d) svg("path", { d: d, fill: color, "fill-opacity": 0.35 });
      }
      function label(x, y, text, color) {
        var box = svg("rect", { rx: 4, fill: "#fff", stroke: color, "stroke-width": 1.5 });
        var t = svg("text", { fill: "#111", "font-size": 13, "font-weight": 600, "text-anchor": "middle" });
        t.textContent = text;
        var width = (t.getComputedTextLength ? t.getComputedTextLength() : text.length * 7) + 12;
        x = Math.max(width / 2 + 2, Math.min(w - width / 2 - 2, x));
        y = Math.max(14, Math.min(h - 14, y));
        t.setAttribute("x", x);
        t.setAttribute("y", y + 4.5);
        box.setAttribute("x", x - width / 2);
        box.setAttribute("y", y - 11);
        box.setAttribute("width", width);
        box.setAttribute("height", 22);
      }
      if (hover) {
        var color = css(MARK_COLORS[marks.length]);
        // a light fill over the face (small ones: every triangle is a path)
        if (hover.triangles && hover.triangles.length <= 2000) fill(hover, color);
        outline(hover, color, 1.5);
        var here = hover.triangles && !hover.triangles.length ? at(hover.point) : null;
        if (here) svg("circle", { cx: here[0], cy: here[1], r: 4.5, fill: "none", stroke: color, "stroke-width": 2 });
      }
      litMarks().forEach(function (m, i) { outline(m, css(MARK_COLORS[i % 2]), 2); });
      var labels = [];
      done.forEach(function (measurement, n) {
        var shown = dimension(measurement.a, measurement.b);
        var a = at(shown.from), b = at(shown.to);
        if (!a || !b) return;
        var dx = b[0] - a[0], dy = b[1] - a[1], l = Math.hypot(dx, dy);
        if (l > 1) {
          var nx = -dy / l * 6, ny = dx / l * 6;
          line("M" + a[0] + " " + a[1] + "L" + b[0] + " " + b[1] +
            "M" + (a[0] + nx) + " " + (a[1] + ny) + "L" + (a[0] - nx) + " " + (a[1] - ny) +
            "M" + (b[0] + nx) + " " + (b[1] + ny) + "L" + (b[0] - nx) + " " + (b[1] - ny), "#1f2933", 2);
        }
        symbol(measurement.a, css(MARK_COLORS[0]));
        symbol(measurement.b, css(MARK_COLORS[1]));
        // numbered as in the list below
        labels.push([(a[0] + b[0]) / 2, (a[1] + b[1]) / 2 - 18, (done.length > 1 ? n + 1 + ". " : "") + shown.text]);
      });
      // values over all lines and points
      labels.forEach(function (l) { label(l[0], l[1], l[2], "#1f2933"); });
      marks.forEach(function (m) { symbol(m, css(MARK_COLORS[0])); });
      if (hover && hover.type !== "face") symbol(hover, css(MARK_COLORS[marks.length]));
      // one pick: what the CAD file says about it, at the point
      var shape = marks.length === 1 ? shapeOf(marks[0]) : null;
      if (shape) {
        var s = at(marks[0].point), words = window.TeamCraftExactMeasure.describe(shape, exactFixed);
        if (s && words) label(s[0], s[1] - 22, words + " (CAD)", css(MARK_COLORS[0]));
      }
    }

    // the lines and the hovered face alone, without drawing the model again
    var layerPending = false;
    function refreshLayer() {
      if (layerPending || disposed) return;
      layerPending = true;
      requestAnimationFrame(function () { layerPending = false; if (!disposed) drawLayer(); });
    }

    // The face under the pointer. Picking goes through the whole model: on a
    // large one only once the pointer rests.
    var hoverTimer = 0, pickTime = 0;
    function hoverAt(x, y) {
      window.clearTimeout(hoverTimer);
      hoverTimer = window.setTimeout(function () {
        if (disposed || !measure.on || Object.keys(pointers).length) return;
        var started = Date.now(), chosen = selectionAt(x, y, hover);
        if (sameChoice(hover, chosen)) {
          if (chosen !== hover) dropMark(chosen);
        } else {
          var had = dropHover();
          hover = chosen;
          if (hover || had) refreshLayer();
        }
        pickTime = Date.now() - started;
      }, pickTime > 30 ? 160 : 30);
    }

    // (the chosen number of decimals is the most there are)
    function fixed(v, digits) { return locale().decimal(trimmed(v, digits === undefined ? measure.decimals : digits)); }
    // A value of the CAD file is not rounded behind the user's back: as many
    // decimals as it has, up to three, unless a number of them was chosen; one
    // that is not zero never reads as zero.
    function exactFixed(v, digits) {
      if (digits !== undefined) return fixed(v, digits);
      return locale().decimal(trimmedNonZero(v, measure.chosen ? measure.decimals : 3));
    }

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
    var displayList = null, shadingSent = false;
    var display = displayMode(stored(DISPLAY_KEY));
    var cadColors = stored(COLORS_KEY) !== "neutral";
    // zUp: CAD convention (NX, CATIA, FreeCAD, 3D printing); toggle for Y-up exports.
    // (roll: only a 3D mouse tilts the view sideways)
    var view = { yaw: -0.6, pitch: 0.45, roll: 0, dist: 1, center: [0, 0, 0], radius: 1, zUp: true };
    var home = null, bounds = null;
    var fittedDist = null; // the distance of the last fit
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
        ? mesh.groups.map(function (g, part) { return { g: g, part: part }; })
          .filter(function (p) { return p.g.count && p.g.indexCount; }).map(function (p) {
          var g = p.g;
          var vao = vertexArray();
          gl.bindBuffer(gl.ARRAY_BUFFER, rb);
          loc.place.forEach(function (at, row) {
            gl.enableVertexAttribArray(at);
            gl.vertexAttribPointer(at, 3, gl.FLOAT, false, RECORD * 4, (g.first * RECORD + 1 + row * 3) * 4);
            gl.vertexAttribDivisor(at, 1);
          });
          return { vao: vao, part: p.part, count: g.indexCount, offset: g.firstIndex * 4, instances: g.count };
        })
        : [{ vao: vertexArray(), part: 0, count: mesh.indices ? mesh.indices.length : mesh.positions.length / 3, offset: 0, instances: 0 }];
      gl.bindVertexArray(null);
      if (mesh.faceRuns) {
        draws.forEach(function (d) {
          var runs = mesh.faceRuns[d.part];
          if (runs && runs.length) d.pieces = colorPieces(d.count / 3, runs);
        });
      }
      var seeThrough = draws.some(function (d) {
        return !!d.pieces && d.pieces.some(function (p) { return !!p.color && p.color[3] < 255; });
      });
      return {
        seeThrough: seeThrough, draws: draws, points: !mesh.indices, colored: !!colors, colorBuffer: cb, colors: colors, table: mesh.partColors || null,
        positionBuffer: pb, indexBuffer: ib, records: rb, smooth: false, edges: [], source: null
      };
    }

    // whether the graphics card refused something since the last call
    function refused() {
      var out = false;
      for (var k = 0; k < 8; k++) {
        var code = gl.getError();
        if (code === gl.NO_ERROR) break;
        if (code === gl.OUT_OF_MEMORY) out = true;
      }
      return out || gl.isContextLost();
    }

    // Normals and edges arrive after the first frame: split vertices are added
    // to the buffers, the triangles get new indices in the same order. All of
    // it goes into new buffers; when the graphics card cannot take them, the
    // flat model stays as it is and false is returned.
    function applyShading(mesh, model, shading) {
      function placed(group) {
        if (!group) return;
        gl.bindBuffer(gl.ARRAY_BUFFER, model.records);
        loc.place.forEach(function (at, row) {
          gl.enableVertexAttribArray(at);
          gl.vertexAttribPointer(at, 3, gl.FLOAT, false, RECORD * 4, (group.first * RECORD + 1 + row * 3) * 4);
          gl.vertexAttribDivisor(at, 1);
        });
      }
      var made = [];
      // WebGL keeps a buffer to the kind of its first binding, and without a
      // bound vertex array none of them is changed by filling it
      function filled(data, usage, target) {
        var b = gl.createBuffer();
        made.push(b);
        gl.bindBuffer(target || gl.ARRAY_BUFFER, b);
        gl.bufferData(target || gl.ARRAY_BUFFER, data, usage || gl.STATIC_DRAW);
        return b;
      }
      gl.bindVertexArray(null);
      refused();
      var positions = filled(withCopies(mesh.positions, 3, shading.source));
      var colors = model.colors ? filled(withCopies(model.colors, 3, shading.source), mesh.fields.length ? gl.DYNAMIC_DRAW : null) : null;
      var normals = filled(shading.normals);
      var index = filled(shading.index, null, gl.ELEMENT_ARRAY_BUFFER);
      var lines = filled(shading.edges, null, gl.ELEMENT_ARRAY_BUFFER);
      if (refused()) {
        made.forEach(function (b) { gl.deleteBuffer(b); });
        return false;
      }
      function attributes() {
        gl.bindBuffer(gl.ARRAY_BUFFER, positions);
        gl.enableVertexAttribArray(loc.pos);
        gl.vertexAttribPointer(loc.pos, 3, gl.FLOAT, false, 0, 0);
        if (colors) {
          gl.bindBuffer(gl.ARRAY_BUFFER, colors);
          gl.vertexAttribPointer(loc.col, 3, gl.UNSIGNED_BYTE, true, 0, 0);
        }
      }
      model.draws.forEach(function (d) {
        gl.bindVertexArray(d.vao);
        attributes();
        gl.bindBuffer(gl.ARRAY_BUFFER, normals);
        gl.enableVertexAttribArray(loc.normal);
        gl.vertexAttribPointer(loc.normal, 3, gl.SHORT, true, 8, 0);
        gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, index);
      });
      // the edges: a vertex array per part like the triangles', with line indices
      var old = model.edges;
      model.edges = model.draws.map(function (draw) {
        var group = mesh.groups ? mesh.groups[draw.part] : null, range = shading.edgeRanges[draw.part];
        var vao = gl.createVertexArray();
        gl.bindVertexArray(vao);
        attributes();
        placed(group);
        gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, lines);
        return { vao: vao, part: draw.part, count: range.count, offset: range.first * 4, instances: draw.instances };
      });
      gl.bindVertexArray(null);
      // applied a second time (kept parts first, then the others)
      old.forEach(function (d) { gl.deleteVertexArray(d.vao); });
      if (model.normalBuffer) gl.deleteBuffer(model.normalBuffer);
      if (model.lineBuffer) gl.deleteBuffer(model.lineBuffer);
      model.normalBuffer = normals;
      model.lineBuffer = lines;
      gl.deleteBuffer(model.positionBuffer);
      gl.deleteBuffer(model.indexBuffer);
      model.positionBuffer = positions;
      model.indexBuffer = index;
      if (colors) {
        gl.deleteBuffer(model.colorBuffer);
        model.colorBuffer = colors;
        model.source = shading.source;
      }
      model.smooth = true;
      applyColors(model);
      return true;
    }

    // the file's colours, or every part in the neutral model colour (result
    // fields are never replaced)
    function applyColors(model) {
      model.colored = !!model.colorBuffer && (cadColors || (!!loaded && loaded.fields.length > 0));
      if (!model.colorBuffer) return;
      model.draws.concat(model.edges).forEach(function (d) {
        gl.bindVertexArray(d.vao);
        if (model.colored) gl.enableVertexAttribArray(loc.col); else gl.disableVertexAttribArray(loc.col);
      });
      gl.bindVertexArray(null);
    }

    // the lists that need normals and edges say why they do nothing
    function stayFlat() {
      if (!displayList) return;
      displayList.value = DISPLAYS[0].id;
      displayList.disabled = true;
      displayList.title = "Too large for this computer's graphics: drawn flat, without edges.";
    }

    // Computes the normals in slices, pausing while the view is moved. Parts
    // kept from an earlier view are smooth at once.
    function smoothLater(mesh, model) {
      var flatOnly = false;
      try { flatOnly = window.sessionStorage.getItem(FLAT_KEY) === "1"; } catch (e) { /* blocked */ }
      var groups = mesh.groups, store = options.shading;
      // kept parts go in first; they cost no computing
      (flatOnly || !store || !groups ? [] : groups).forEach(function (g) {
        var had = g.key && store.get(g.key);
        if (had && had.index.length === g.indexCount && had.normals.length === (g.vertexCount + had.source.length) * 4) g.shading = had;
      });
      var order = flatOnly ? [] : groups ? smoothingOrder(groups, COMPUTE_UP_TO, SMOOTH_UP_TO)
        : mesh.indices.length / 3 <= COMPUTE_UP_TO ? [0] : [];
      if (!order.length) { stayFlat(); return; }
      var chosen = null, missing = [];
      if (groups) {
        chosen = [];
        order.forEach(function (r) {
          if (groups[r].shading) chosen[r] = true;
          else missing.push(r);
        });
      }
      // false: nothing more to do
      function apply(shading) {
        shadingSent = true;
        if (!applyShading(mesh, model, shading)) {
          if (!model.smooth) stayFlat();
          return false;
        }
        canvas.setAttribute("data-smooth", "true");
        redraw();
        return true;
      }
      function failed() {
        // the typed arrays did not fit into memory: what is shown stays
        if (!model.smooth) stayFlat();
      }
      if (groups && missing.length < order.length) {
        try {
          if (!apply(shade(mesh, chosen)) || !missing.length) return;
        } catch (e) { failed(); return; }
      }
      function* work() {
        for (var n = 0; n < missing.length; n++) {
          var g = groups[missing[n]];
          var local = new Uint32Array(g.indexCount);
          for (var k = 0; k < g.indexCount; k++) local[k] = mesh.indices[g.firstIndex + k] - g.firstVertex;
          g.shading = yield* shadePart(mesh.positions.subarray(g.firstVertex * 3, (g.firstVertex + g.vertexCount) * 3), local);
          // kept at once: the next view may come before the end
          if (store && g.key) store.set(g.key, g.shading);
          chosen[missing[n]] = true;
          yield;
        }
        return yield* shadeSteps(mesh, chosen);
      }
      var steps = work();
      function slice() {
        if (disposed || drawable !== model) return;
        if (Object.keys(pointers).length || Date.now() - movedAt < IDLE_MS) {
          window.setTimeout(slice, IDLE_MS);
          return;
        }
        var until = Date.now() + SLICE_MS, step;
        try {
          do { step = steps.next(); } while (!step.done && Date.now() < until);
          if (!step.done) { window.setTimeout(slice, 0); return; }
          apply(step.value);
        } catch (e) { failed(); }
      }
      // after the first frame is on screen
      window.requestAnimationFrame(function () { window.setTimeout(slice, 0); });
    }

    // the colour of a part from the table of the file; the neutral one without
    function partColor(model, part) {
      var t = model.table, own = cadColors && t[part * 4 + 3] > 0;
      if (!model.colored) {
        gl.vertexAttrib3f(loc.col, own ? t[part * 4] / 255 : baseColor[0], own ? t[part * 4 + 1] / 255 : baseColor[1],
          own ? t[part * 4 + 2] / 255 : baseColor[2]);
      }
      return own ? t[part * 4 + 3] / 255 : 1;
    }

    function drawModel(model, pass, alpha) {
      // result fields are never recoloured
      var painted = cadColors && !(loaded && loaded.fields.length);
      drawParts(gl, loc, model, {
        pass: pass, alpha: alpha, painted: painted, base: baseColor,
        partColor: function (part) { return partColor(model, part); }
      });
    }

    // switches the shown result field (no animation: it is a frequent action)
    function selectField(i) {
      var f = loaded && loaded.fields[i];
      if (!f || !drawable || !drawable.colorBuffer) return;
      fieldColors(f, drawable.colors);
      gl.bindBuffer(gl.ARRAY_BUFFER, drawable.colorBuffer);
      gl.bufferSubData(gl.ARRAY_BUFFER, 0, drawable.source ? withCopies(drawable.colors, 3, drawable.source) : drawable.colors);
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
      result.className = "viewer-legend-value viewer-measure-text";
      result.setAttribute("aria-live", "polite");
      measureList = document.createElement("ol");
      measureList.className = "viewer-notes viewer-measures small";
      measureList.setAttribute("aria-label", "Measurements");
      measureList.hidden = true;
      measureView = {
        show: function () {
          showMeasures();
          var tool = window.TeamCraftExactMeasure;
          if (!measure.on) { result.textContent = ""; return; }
          var picked = marks[0] || (done.length ? done[done.length - 1].b : null);
          var reason = exactReason(picked && loaded && loaded.groups ? picked.part : 0);
          var surfaces = loaded && !loaded.groups ? fittingSurfaces(0) : null;
          var left = surfaces && tool.leftOut ? tool.leftOut(surfaces) : "";
          if (marks.length) {
            result.textContent = exactText(marks) + "Click a second point.";
            return;
          }
          var text = "Click a point on the model.";
          if (done.length) {
            var last = done[done.length - 1], p = last.a.point, q = last.b.point;
            var d = [0, 1, 2].map(function (i) { return Math.abs(q[i] - p[i]); });
            var shown = dimension(last.a, last.b);
            var points = "Distance of the points " + fixed(Math.hypot(d[0], d[1], d[2])) +
              " (ΔX " + fixed(d[0]) + locale().listSeparator() + "ΔY " + fixed(d[1]) +
              locale().listSeparator() + "ΔZ " + fixed(d[2]) + ", " + (unit() || "model units") + ", measured on the mesh). ";
            var said = exactText([last.a, last.b]);
            text = (said || (shown.cad || shown.faces ? shown.text + ". " : "")) + points + text;
          }
          result.textContent = text + (reason ? " No dimensions from the CAD file: " + reason : "") + (left ? " " + left : "");
        }
      };
      measureBtn.addEventListener("click", function () {
        measure.on = !measure.on;
        clearPicks();
        if (measure.on && loaded && !loaded.groups) askExact(0);
        measureBtn.setAttribute("aria-pressed", String(measure.on));
        canvas.classList.toggle("viewer-measuring", measure.on);
        measureView.show();
        redraw();
      });
      decimals.addEventListener("change", function () {
        measure.decimals = Number(decimals.value);
        measure.chosen = true;
        try { window.localStorage.setItem("teamcraft-viewer-decimals", decimals.value); } catch (e) { /* blocked */ }
        measureView.show();
        update();
      });
      el.appendChild(measureBtn);
      el.appendChild(decimals);
      el.appendChild(result);
      el.appendChild(measureList);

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

    // Display mode and colours: native lists, so the keyboard works them.
    function displayControls(mesh) {
      function list(label, entries, value, change) {
        var select = document.createElement("select");
        select.className = "small";
        select.setAttribute("aria-label", label);
        select.title = label;
        entries.forEach(function (o) {
          var opt = document.createElement("option");
          opt.value = o.id;
          opt.textContent = o.label;
          select.appendChild(opt);
        });
        select.value = value;
        select.addEventListener("change", function () { change(select.value); redraw(); });
        return select;
      }
      displayList = list("Display", DISPLAYS, display.id, function (id) {
        display = displayMode(id);
        keep(DISPLAY_KEY, id);
      });
      var lists = [displayList];
      // result fields have their own legend and are never recoloured
      if ((mesh.colors || mesh.partColors || mesh.faceRuns) && !mesh.fields.length) {
        var colorList = list("Colors", [{ id: "cad", label: "Colors: from CAD" }, { id: "neutral", label: "Colors: neutral" }],
          cadColors ? "cad" : "neutral", function (id) {
            cadColors = id === "cad";
            keep(COLORS_KEY, id);
            if (drawable) applyColors(drawable);
          });
        // the part colours read from a CAD file are not all it shows
        if (mesh.partColors || mesh.faceRuns) {
          colorList.title = "Colors may differ from the CAD program: read are the colours of parts and their faces, not " +
            "those given in an assembly or a design view, nor textures and decals.";
        }
        lists.push(colorList);
      }
      return lists;
    }

    function frame(mesh) {
      var b = mesh.bounds;
      var size = [b[3] - b[0], b[4] - b[1], b[5] - b[2]];
      view.center = [(b[0] + b[3]) / 2, (b[1] + b[4]) / 2, (b[2] + b[5]) / 2];
      view.radius = Math.max(Math.hypot(size[0], size[1], size[2]) / 2, 1e-6);
      bounds = b;
      view.dist = fittedDist = fitted();
      home = { yaw: view.yaw, pitch: view.pitch, center: view.center.slice() };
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
      var rot = viewRotation();
      var c = view.center;
      var model = multiply(rot, translation(-c[0], -c[1], -c[2]));
      var viewM = multiply(translation(0, 0, -view.dist), model);
      var proj = perspective(Math.PI / 4, w / h, Math.max(view.dist - view.radius * 4, view.radius / 100), view.dist + view.radius * 4);
      lastFrame = { rot: rot, f: 1 / Math.tan(Math.PI / 8), aspect: w / h, mvp: multiply(proj, viewM) };
      gl.useProgram(program);
      gl.uniformMatrix4fv(loc.mvp, false, multiply(proj, viewM));
      gl.uniformMatrix4fv(loc.mv, false, viewM);
      gl.uniform1f(loc.size, Math.max(1, Math.round(1.5 * dpr)));
      gl.uniform1i(loc.points, drawable.points ? 1 : 0);
      var plane = clipPlane();
      gl.uniform1i(loc.clipOn, plane ? 1 : 0);
      if (plane) gl.uniform4f(loc.clip, plane[0], plane[1], plane[2], plane[3]);
      unplaced();
      gl.uniform1f(loc.tint, 1);
      gl.uniform1i(loc.smooth, drawable.smooth ? 1 : 0);
      if (!drawable.colored) gl.vertexAttrib3f(loc.col, baseColor[0], baseColor[1], baseColor[2]);
      // until the edges are there, every mode draws the faces solid
      var mode = drawable.smooth ? display : DISPLAYS[0];
      gl.uniform1f(loc.alpha, mode.faces);
      function blend(on) {
        if (on) {
          gl.enable(gl.BLEND);
          gl.blendFuncSeparate(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA, gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
        } else gl.disable(gl.BLEND);
        gl.depthMask(!on);
      }
      if (mode.faces < 1) blend(true);
      else if (mode.edges) {
        gl.enable(gl.POLYGON_OFFSET_FILL);
        gl.polygonOffset(1, 1);
      }
      drawModel(drawable, "solid", mode.faces);
      // the see-through parts of the file, over the others
      if (drawable.table || drawable.seeThrough) {
        blend(true);
        drawModel(drawable, "clear", mode.faces);
      }
      blend(false);
      gl.disable(gl.POLYGON_OFFSET_FILL);
      gl.uniform1f(loc.alpha, 1);
      gl.uniform1i(loc.smooth, 0);
      if (mode.edges) {
        // thin dark lines; without faces they must stand out from the background
        var darkView = clearColor[0] + clearColor[1] + clearColor[2] < 1.5;
        gl.uniform1i(loc.points, 1);
        gl.uniform1f(loc.tint, mode.id === "wireframe" && darkView ? 1.4 : 0.3);
        if (!drawable.colored) gl.vertexAttrib3f(loc.col, baseColor[0], baseColor[1], baseColor[2]);
        drawable.edges.forEach(function (d) {
          if (drawable.table) partColor(drawable, d.part);
          gl.bindVertexArray(d.vao);
          if (d.instances) gl.drawElementsInstanced(gl.LINES, d.count, gl.UNSIGNED_INT, d.offset, d.instances);
          else gl.drawElements(gl.LINES, d.count, gl.UNSIGNED_INT, d.offset);
        });
        gl.uniform1i(loc.points, drawable.points ? 1 : 0);
        gl.uniform1f(loc.tint, 1);
      }
      drawMarks();
      // the compared model on top: where it sticks out of the model, it is
      // red; where it lies inside, the model hides it
      if (ghost) {
        gl.enable(gl.BLEND);
        gl.blendFuncSeparate(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA, gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
        gl.depthMask(false);
        gl.uniform1f(loc.alpha, 0.45);
        gl.vertexAttrib3f(loc.col, 0.9, 0.25, 0.2);
        drawModel(ghost);
        gl.depthMask(true);
        gl.disable(gl.BLEND);
        gl.uniform1f(loc.alpha, 1);
      }
      // notes (blue), always on top (measurements are drawn over the canvas)
      function markers(points, color) {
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
        gl.drawArrays(gl.POINTS, 0, points.length);
        gl.enable(gl.DEPTH_TEST);
      }
      markers(notes.map(function (n) { return [n.x, n.y, n.z]; }), [0.15, 0.45, 0.9]);
      gl.bindVertexArray(null);
      drawLayer();
      drawPivot();
    }

    // the view direction as a rotation from model coordinates
    function viewRotation() {
      var rot = multiply(rotationX(view.pitch), rotationY(view.yaw));
      if (view.roll) rot = multiply(rotationZ(view.roll), rot);
      return view.zUp ? multiply(rot, rotationX(-Math.PI / 2)) : rot;
    }

    var pending = false;
    function redraw() {
      if (pending || disposed) return;
      pending = true;
      requestAnimationFrame(function () { pending = false; if (!disposed) render(); });
    }

    // the distance that fills the canvas as it is now, in the current direction
    function fitted() {
      var rot = viewRotation();
      var aspect = canvas.clientWidth > 0 && canvas.clientHeight > 0 ? canvas.clientWidth / canvas.clientHeight : 1.6;
      return Math.max(view.radius * 0.1, fitDistance(bounds, rot, aspect, Math.PI / 4));
    }

    // the whole model again, centred and filling the canvas; the direction stays
    function fit() {
      if (!home) return;
      view.center = home.center.slice();
      view.dist = fittedDist = fitted();
      redraw();
    }

    // after the canvas changed its size: fit again only while the model is still
    // as it was fitted – a place zoomed or panned to stays
    function resized() {
      if (home && view.dist === fittedDist && view.center.join() === home.center.join()) fit();
      else redraw();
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
      var rot = viewRotation();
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
      view.yaw = home.yaw; view.pitch = home.pitch; view.roll = 0;
      fit();
    }

    // ---------------------------------------------------------------- 3D mouse (#380)

    // what one second of full deflection at 100 % does: the share of the view's
    // height the model moves, the exponent of the zoom, radians turned
    var SPACE_PAN = 0.8, SPACE_ZOOM = 1.5, SPACE_TURN = 1.8;
    // the standard views; front is -Y of a Z-up model, +Z of a Y-up one
    var STANDARD = {
      iso: [-Math.PI / 4, Math.atan(Math.SQRT1_2)], front: [0, 0],
      top: [0, Math.PI / 2], right: [-Math.PI / 2, 0]
    };
    var STANDARD_ORDER = ["iso", "front", "top", "right"], standardNext = 0;
    var space = null, spaceButton = null, pivot = null, pivotDot = null, surface = null;

    // the model point in the middle of the view, or null
    function middlePoint() {
      return pick(canvas.clientWidth / 2, canvas.clientHeight / 2);
    }

    function standardView(name) {
      if (!home) return;
      var to = STANDARD[name === "next" ? STANDARD_ORDER[standardNext++ % STANDARD_ORDER.length] : name];
      if (!to) return;
      view.yaw = to[0]; view.pitch = to[1]; view.roll = 0;
      fit();
    }

    // `v`: move right, up, toward the user, then turn about those three axes
    function spaceMove(v, seconds, first, settings) {
      if (!home) return;
      moved();
      if (v[3] || v[4] || v[5]) {
        if (settings.orbit === "model" && (first || !pivot)) pivot = middlePoint() || view.center.slice();
        var before = viewRotation();
        var to = window.TeamCraftSpaceMouse.turn(view, v[3] * SPACE_TURN * seconds, v[4] * SPACE_TURN * seconds,
          v[5] * SPACE_TURN * seconds);
        view.yaw = to.yaw; view.pitch = to.pitch; view.roll = to.roll;
        if (pivot) view.center = window.TeamCraftSpaceMouse.orbit(view.center, pivot, before, viewRotation());
      }
      var height = canvas.clientHeight * SPACE_PAN * seconds;
      // (screen y points down)
      if (v[0] || v[1]) pan(v[0] * height, -v[1] * height);
      if (v[2]) {
        var factor = Math.exp(-v[2] * SPACE_ZOOM * seconds);
        if (settings.stopAtModel && factor < 1) {
          // a ray through the whole model: not for every frame
          var now = Date.now();
          if (first || !surface || now - surface.at > 300) surface = { point: middlePoint(), at: now };
          if (surface.point) {
            var R = viewRotation(), q = surface.point, c = view.center;
            var depth = view.dist - (R[2] * (q[0] - c[0]) + R[6] * (q[1] - c[1]) + R[10] * (q[2] - c[2]));
            factor = window.TeamCraftSpaceMouse.stopFactor(factor, depth, view.dist, view.radius * 0.02);
          }
        }
        zoom(factor);
      }
      redraw();
    }

    // the small ball at the point the view turns around
    function drawPivot() {
      var at = pivot && lastFrame ? screenPoint(lastFrame.mvp, pivot, canvas.clientWidth, canvas.clientHeight) : null;
      if (!at) {
        if (pivotDot) pivotDot.hidden = true;
        return;
      }
      if (!pivotDot) {
        pivotDot = document.createElement("div");
        pivotDot.setAttribute("aria-hidden", "true");
        var style = pivotDot.style;
        style.position = "absolute";
        style.pointerEvents = "none";
        style.width = style.height = "10px";
        style.borderRadius = "50%";
        style.background = "#e8590c";
        style.boxShadow = "0 0 0 2px #fff";
        if (window.getComputedStyle(canvas.parentNode).position === "static") canvas.parentNode.style.position = "relative";
        canvas.parentNode.insertBefore(pivotDot, canvas.nextSibling);
      }
      pivotDot.hidden = false;
      pivotDot.style.left = canvas.offsetLeft + canvas.clientLeft + at[0] - 5 + "px";
      pivotDot.style.top = canvas.offsetTop + canvas.clientTop + at[1] - 5 + "px";
    }

    function connectSpaceMouse() { if (space) space.request(); }

    // options.spaceMouse: { settings, source, button }
    function startSpaceMouse(wanted) {
      if (!wanted || !window.TeamCraftSpaceMouse || !wanted.settings.enabled) return;
      spaceButton = wanted.source.request ? wanted.button || null : null;
      if (spaceButton) spaceButton.addEventListener("click", connectSpaceMouse);
      space = window.TeamCraftSpaceMouse.control({
        source: wanted.source,
        settings: wanted.settings,
        active: function () {
          return !disposed && !!home && canvas.isConnected && canvas.clientWidth > 0 && !document.hidden && document.hasFocus();
        },
        frame: function (step) { window.requestAnimationFrame(step); },
        apply: function (values, seconds, first) { spaceMove(values, seconds, first, wanted.settings); },
        rest: function () { pivot = null; surface = null; redraw(); },
        button: function (action) {
          moved();
          if (action === "fit") fit(); else standardView(action);
        },
        // the button asks for the permission: not needed once a device is here
        connected: function (count) { if (spaceButton) spaceButton.hidden = count > 0; },
        failed: function (text) { setStatus(text, false); }
      });
    }

    // ---------------------------------------------------------------- input

    var pointers = {};
    var pinch = null;
    var downAt = null;
    var movedAt = 0;
    function moved() { movedAt = Date.now(); }
    canvas.addEventListener("wheel", moved, { passive: true });
    canvas.addEventListener("keydown", moved);
    canvas.addEventListener("pointerup", moved);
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
      var x = e.clientX - rect.left, y = e.clientY - rect.top;
      if (noting) {
        var hit = pick(x, y);
        if (!hit) return;
        var text = window.prompt("Note at this point:");
        if (text && text.trim()) {
          notesApi.add(hit, text.trim()).then(refreshNotes, noteError);
        }
        return;
      }
      var chosen = selectionAt(x, y, null, true);
      if (chosen) select(chosen);
    });
    canvas.addEventListener("pointermove", function (e) {
      var prev = pointers[e.pointerId];
      if (!prev) {
        if (measure.on && e.pointerType === "mouse") {
          var box = canvas.getBoundingClientRect();
          hoverAt(e.clientX - box.left, e.clientY - box.top);
        }
        return;
      }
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
    canvas.addEventListener("pointerleave", function () { if (dropHover()) refreshLayer(); });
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
        // drops the current selection
        case "Escape":
          if (!measure.on || !marks.length) return;
          clearPicks();
          if (measureView) measureView.show();
          redraw();
          break;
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
        if (home) fit(); else redraw();
      });
    }
    window.addEventListener("resize", redraw);
    windowListeners.push(["resize", redraw]);
    startSpaceMouse(options.spaceMouse);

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
        if (mesh.indices) {
          var before = sectionEl.firstChild;
          displayControls(mesh).forEach(function (el) { sectionEl.insertBefore(el, before); });
          applyColors(drawable);
          smoothLater(mesh, drawable);
        }
        canvas.insertAdjacentElement("afterend", sectionEl);
        canvas.setAttribute("data-ready", "true");
        overlay(null, null);
        // onReady gets what the page needs to know about the model: whether
        // *Export STL* applies (null) or why not (#526)
        var left = leftOutNote(mesh.leftOut, function (n) { return n.toLocaleString(locale().language()); });
        if (options.onReady) {
          options.onReady({ stlBlocker: stlExportBlocker(mesh), otherState: mesh.leftOut ? mesh.leftOut.otherState : 0, stlNote: incomplete(mesh.leftOut) ? "The STL is incomplete: " + left : "" });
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
      resized: resized,
      dispose: function () {
        disposed = true;
        if (scheme && scheme.removeEventListener) scheme.removeEventListener("change", onScheme);
        if (legendView) legendView.el.remove();
        if (sectionEl) sectionEl.remove();
        if (layer) layer.remove();
        window.clearTimeout(hoverTimer);
        if (space) space.stop();
        if (spaceButton) spaceButton.removeEventListener("click", connectSpaceMouse);
        if (pivotDot) pivotDot.remove();
        windowListeners.forEach(function (l) { window.removeEventListener(l[0], l[1]); });
        var lose = gl.getExtension("WEBGL_lose_context");
        if (lose) lose.loseContext();
      }
    };
  }

  window.TeamCraftViewer = {
    mount: mount, checkMesh: checkMesh, dragAction: dragAction, MOUSE_SCHEMES: MOUSE_SCHEMES,
    leftOutNote: leftOutNote, fitDistance: fitDistance, parseMesh: parseMesh, colorPieces: colorPieces, drawParts: drawParts, partOf: partOf, vertexTriangles: vertexTriangles,
    faceRegion: faceRegion, faceNormal: faceNormal, isHidden: isHidden, trimmed: trimmed, trimmedNonZero: trimmedNonZero, onSameFace: onSameFace, faceGap: faceGap, pickNear: pickNear, regionOutline: regionOutline, placedPoint: placedPoint, screenPoint: screenPoint, dimensionOf: dimensionOf, shade: shade, smoothingOrder: smoothingOrder, withCopies: withCopies, displayMode: displayMode, rayHit: rayHit, stlBytes: stlBytes, triangleCount: triangleCount, stlExportBlocker: stlExportBlocker, upToggle: upToggle, showStlButton: showStlButton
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
    // exact dimensions: <canvas data-exact="/file-versions/{id}/surfaces">
    var exactUrl = canvas.getAttribute("data-exact");
    // a 3D mouse through WebHID: the account's settings are on the canvas
    var spaceMouse = window.TeamCraftSpaceMouse && window.navigator.hid ? {
      settings: window.TeamCraftSpaceMouse.normalize(canvas.getAttribute("data-space-mouse")),
      source: window.TeamCraftSpaceMouse.webhid(window.navigator.hid),
      button: document.getElementById("viewer-spacemouse")
    } : null;
    var viewer = mount(canvas, {
      spaceMouse: spaceMouse,
      unit: /\.(ipt|iam)$/i.test(canvas.getAttribute("data-name") || "") ? "mm" : "",
      exactParts: true,
      exact: exactUrl ? function (part) {
        // (an assembly that came as one mesh has no parts to ask about)
        if (!part && /\.iam$/i.test(canvas.getAttribute("data-name") || "")) return Promise.resolve(null);
        var url = exactUrl;
        if (part) {
          // of one part of an assembly, with what picked the mesh
          var query = new URL(src, window.location.href).searchParams;
          url += "?part=" + part.index + "&key=" + encodeURIComponent(part.key);
          ["view", "model_state"].forEach(function (name) {
            if (query.has(name)) url += "&" + name + "=" + encodeURIComponent(query.get(name));
          });
        }
        return fetch(url, { credentials: "same-origin" }).then(function (r) {
          return r.json().then(function (json) {
            if (!r.ok) throw new Error((json && json.error && json.error.message) || "the server answered " + r.status + ".");
            return json;
          });
        });
      } : null,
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
