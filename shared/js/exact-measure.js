/* SPDX-License-Identifier: MPL-2.0 */
// Exact dimensions for *Measure* in the 3D viewer: which surface of the CAD
// file lies under a clicked triangle, the edges around it with the points to
// snap to, and what one or two of them say in words and numbers. The server
// reads surfaces and edges from the exact solid of an Inventor
// part (GET /file-versions/{id}/surfaces, src/mesh/inventor/exact.rs); lengths
// are millimetres. Without a sure surface there are no words, never a guess:
// the viewer then only has the distance measured on the triangles.
//
// A classic script like viewer.js, which finds it as
// globalThis.TeamCraftExactMeasure. No page, no fetch: only data in, text out
// (scripts/exact-measure.test.mjs).
(function (root) {
  "use strict";

  // Directions closer than this (sine of the angle) are parallel: over a
  // metre the distance then changes by a thousandth of a millimetre.
  var PARALLEL = 1e-6;
  // Closer than this (mm) is the same place; between parts of an assembly,
  // whose placements have fewer digits, the second one.
  var SAME_PLACE = 1e-4, SAME_PLACED = 1e-3;
  // How far a placement may be from turning, mirroring and moving only.
  var RIGID = 1e-5;
  // A hollow cylinder with more of a turn (degrees) is a bore; the others are
  // fillets and the ends of slots, which have a radius on a drawing.
  var BORE = 270;

  function sub(a, b) { return [a[0] - b[0], a[1] - b[1], a[2] - b[2]]; }
  function dot(a, b) { return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]; }
  function cross(a, b) {
    return [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
  }
  function length(a) { return Math.hypot(a[0], a[1], a[2]); }
  function add(a, b, k) { return [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]; }
  function degrees(sine, cosine) { return Math.atan2(sine, Math.abs(cosine)) * 180 / Math.PI; }
  // An angle that is not zero never reads as zero: more digits then.
  function angle(v, fixed) {
    var text = fixed(v);
    if (v > 0 && !/[1-9]/.test(text)) text = fixed(v, Math.ceil(-Math.log10(v)) + 1);
    return text + "°";
  }

  /**
   * Tells meshes apart: MurmurHash3 (32 bit) of the vertices and triangles,
   * as Mesh::fingerprint (src/mesh/model.rs) computes it on the server.
   */
  function fingerprint(positions, indices) {
    var hash = 0;
    [positions, indices].forEach(function (array) {
      var words = new Uint32Array(array.buffer, array.byteOffset, array.length);
      for (var i = 0; i < words.length; i++) {
        var k = Math.imul(words[i], 0xcc9e2d51);
        hash ^= Math.imul(k << 15 | k >>> 17, 0x1b873593);
        hash = Math.imul(hash << 13 | hash >>> 19, 5) + 0xe6546b64 | 0;
      }
    });
    hash ^= (positions.length + indices.length) * 4;
    hash = Math.imul(hash ^ hash >>> 16, 0x85ebca6b);
    hash = Math.imul(hash ^ hash >>> 13, 0xc2b2ae35);
    return (hash ^ hash >>> 16) >>> 0;
  }

  /**
   * The answer of the server, if it is about the mesh shown (Float32Array of
   * vertices, Uint32Array of triangles); otherwise null. Another version of
   * the file can have as many triangles, so the mesh itself is compared.
   */
  function forMesh(answer, positions, indices) {
    if (!answer || !Array.isArray(answer.faces) || !Array.isArray(answer.shapes)) return null;
    if (answer.triangles * 3 !== indices.length) return null;
    return answer.mesh === fingerprint(positions, indices) ? answer : null;
  }

  // The number of the face a triangle belongs to, or -1.
  function faceAt(surfaces, triangle) {
    var faces = surfaces.faces, low = 0, high = faces.length - 1;
    while (low <= high) {
      var mid = (low + high) >> 1, face = faces[mid];
      if (triangle < face[0]) high = mid - 1;
      else if (triangle >= face[0] + face[1]) low = mid + 1;
      else return mid;
    }
    return -1;
  }

  /** The surface under a triangle of the mesh, or null without a sure one. */
  function shapeAt(surfaces, triangle) {
    var face = surfaces.faces[faceAt(surfaces, triangle)];
    return face && surfaces.shapes[face[2]] || null;
  }

  // per answer of the server its edges by face: some parts have 50,000 edges,
  // and the pointer asks at every move
  var edgesByFace = new WeakMap();

  /** The edges around the face under a triangle of the mesh. */
  function edgesAt(surfaces, triangle) {
    var byFace = edgesByFace.get(surfaces);
    if (!byFace) {
      byFace = new Map();
      (surfaces.edges || []).forEach(function (edge) {
        edge.faces.forEach(function (face) {
          if (!byFace.has(face)) byFace.set(face, []);
          byFace.get(face).push(edge);
        });
      });
      edgesByFace.set(surfaces, byFace);
    }
    return byFace.get(faceAt(surfaces, triangle)) || [];
  }

  /** What to say when the server left out edges, or "". */
  function leftOut(surfaces) {
    var n = surfaces.edges_left_out;
    if (!(n > 0)) return "";
    return "This part has too many edges: the " + (n === 1 ? "shortest one" : n + " shortest") + " cannot be picked.";
  }

  function endsOf(edge) { return [edge.points.slice(0, 3), edge.points.slice(-3)]; }

  /**
   * The points of an edge to snap to, { type, point } in the coordinates of
   * the part: its corners, the middle of a straight edge or an arc, the centre
   * of a circle or an arc. They are those of the CAD file, not of the line
   * drawn for the edge.
   */
  function snaps(edge) {
    var out = [], ends = endsOf(edge);
    function snap(type, point) { if (point) out.push({ type: type, point: point }); }
    if (edge.kind !== "circle" && length(sub(ends[0], ends[1])) > 0) {
      snap("vertex", ends[0]);
      snap("vertex", ends[1]);
    }
    if (edge.kind === "line") snap("midpoint", add(ends[0], sub(ends[1], ends[0]), 0.5));
    if (edge.kind === "arc") snap("midpoint", edge.middle);
    if (edge.kind === "arc" || edge.kind === "circle") snap("centre", edge.centre);
    return out;
  }

  /**
   * One surface in words; `fixed(v)` writes a number as the viewer does,
   * `fixed(v, digits)` with that many decimals.
   */
  function describe(shape, fixed) {
    var mm = function (v) { return fixed(v) + " mm"; };
    switch (shape.kind) {
      case "plane": return "Flat face";
      case "cylinder":
        if (shape.turn <= BORE) return "Radius " + mm(shape.radius);
        return (shape.hollow ? "Bore" : "Cylinder") + " Ø " + mm(2 * shape.radius) +
          (typeof shape.length === "number" ? ", " + mm(shape.length) + " long" : "");
      case "cone": return "Cone of " + fixed(2 * shape.half_angle) + "°";
      case "sphere": return "Sphere Ø " + mm(2 * shape.radius);
      case "torus": return "Radius " + mm(shape.minor) + " around a circle of Ø " + mm(2 * shape.major);
      default: return "";
    }
  }

  // What a surface is measured from: a plane, an axis or a centre.
  function base(shape) {
    switch (shape.kind) {
      case "plane": return { type: "plane", name: "face", at: shape.origin, along: shape.normal };
      case "cylinder": case "cone": return { type: "axis", name: "axis", at: shape.origin, along: shape.axis };
      case "torus": return { type: "axis", name: "axis", at: shape.centre, along: shape.axis };
      case "sphere": return { type: "point", name: "centre", at: shape.centre };
      default: return null;
    }
  }

  function capital(word) { return word.charAt(0).toUpperCase() + word.slice(1); }
  function many(word) { return word === "axis" ? "axes" : word + "s"; }
  // "the axes" of two axes, else "edge and axis"
  function both(a, b) { return a.name === b.name ? "the " + many(a.name) : a.name + " and " + b.name; }

  // The foot of a point on a plane or an axis; on a straight edge the closest
  // point it has.
  function foot(p, on) {
    if (on.type === "point") return on.at;
    var t = dot(sub(p, on.at), on.along);
    if (on.type === "plane") return add(p, on.along, -t);
    return add(on.at, on.along, on.long === undefined ? t : Math.min(Math.max(t, 0), on.long));
  }

  /**
   * How two of `base` lie to each other: { label, value, unit, from, to },
   * null when there is no one answer. `from` lies on the first and `to` on the
   * second, both null when the number is not a distance between two points.
   * `near`: where each was clicked (else where it begins); `same`: closer than
   * this is one place.
   */
  function relate(first, second, near, same, fixed) {
    var order = ["plane", "axis", "point"], a = first, b = second;
    var swapped = order.indexOf(a.type) > order.indexOf(b.type);
    if (swapped) { a = second; b = first; }
    function result(label, value, unit, onA, onB) {
      return { label: label, value: value, unit: unit, from: (swapped ? onB : onA) || null, to: (swapped ? onA : onB) || null };
    }
    function distance(label, onA, onB) {
      var d = length(sub(onA, onB));
      return result(label + " " + fixed(d) + " mm", d, "mm", onA, onB);
    }
    function angled(label, value, more) {
      return result(label + " " + angle(value, fixed) + (more || ""), value, "°");
    }
    var words = capital(b.name) + " to " + a.name;
    var at = near[swapped ? 0 : 1] || b.at;
    if (b.type === "point") {
      return distance(a.type === "point" && a.name === b.name ? "Between " + both(a, b) : words, foot(b.at, a), b.at);
    }
    var across = cross(a.along, b.along), sine = length(across), cosine = dot(a.along, b.along);
    if (a.type === "plane" && b.type === "plane") {
      if (sine > PARALLEL) return angled("Angle between the faces", degrees(sine, cosine));
      var there = foot(at, b), here = foot(there, a);
      return length(sub(there, here)) < same ? result("In one plane", 0, "mm") : distance("Between the faces", here, there);
    }
    if (a.type === "plane") {
      // the axis lies along the face when it is square to its normal
      if (Math.abs(cosine) <= PARALLEL) {
        var on = foot(at, b);
        return distance(words, foot(on, a), on);
      }
      if (sine <= PARALLEL) return result(capital(b.name) + " square to the face", 90, "°");
      return angled("Angle between " + b.name + " and face", 90 - degrees(sine, cosine));
    }
    if (sine <= PARALLEL) {
      // the axes themselves, also beside the ends of an edge
      var along = { type: "axis", at: a.at, along: a.along }, beside = { type: "axis", at: b.at, along: b.along };
      var q = foot(foot(at, b), beside), p = foot(q, along);
      if (length(sub(p, q)) < same) return result(a.name === b.name ? "On one " + (a.name === "axis" ? "axis" : "line") : "Edge on the axis", 0, "mm");
      return distance(a.name === b.name ? "Between " + both(a, b) : words, p, q);
    }
    var apart = Math.abs(dot(sub(b.at, a.at), across)) / sine;
    var axes = a.name === "axis" && b.name === "axis";
    return angled("Angle between " + both(a, b), degrees(sine, cosine),
      axes && apart >= same ? ", closest " + fixed(apart) + " mm" : "");
  }

  /** How two surfaces lie to each other, or "" when there is no one answer. */
  function between(first, second, fixed) {
    var a = base(first), b = base(second);
    return a && b ? relate(a, b, [], SAME_PLACE, fixed).label : "";
  }

  // Whether a placement (rows of the rotation, then the translation) keeps
  // every length.
  function rigid(m) {
    var rows = [m.slice(0, 3), m.slice(3, 6), m.slice(6, 9)];
    return rows.every(function (row, i) {
      return Math.abs(length(row) - 1) < RIGID && Math.abs(dot(row, rows[(i + 1) % 3])) < RIGID;
    });
  }
  function turned(m, v) {
    return m ? [v[0] * m[0] + v[1] * m[3] + v[2] * m[6], v[0] * m[1] + v[1] * m[4] + v[2] * m[7], v[0] * m[2] + v[1] * m[5] + v[2] * m[8]] : v;
  }
  function placed(m, p) { return m ? add(turned(m, p), [m[9], m[10], m[11]], 1) : p; }

  // What a pick is measured from, where the placement puts it; null without
  // an exact answer.
  function picked(pick) {
    var m = pick.placement ? Array.prototype.slice.call(pick.placement, 0, 12) : null, found = null;
    if (m && !rigid(m)) return null;
    if (pick.type === "vertex" || pick.type === "midpoint") return { type: "point", name: "point", at: pick.point };
    if (pick.type === "centre") return { type: "point", name: "centre", at: pick.point };
    if (pick.type === "face" && pick.shape) found = base(pick.shape);
    if (pick.type === "edge" && pick.edge) {
      if (pick.edge.kind === "line") {
        var ends = endsOf(pick.edge), way = sub(ends[1], ends[0]), long = length(way);
        if (long > 0) found = { type: "axis", name: "edge", at: ends[0], along: add([0, 0, 0], way, 1 / long), long: long };
      } else if (pick.edge.centre) {
        found = { type: "point", name: "centre", at: pick.edge.centre };
      }
    }
    if (!found) return null;
    found.at = placed(m, found.at);
    if (found.along) found.along = turned(m, found.along);
    return found;
  }

  // The size of one pick: a surface or an edge. The corners, middles and
  // centres have none.
  function size(pick, fixed) {
    var shape = pick.type === "face" ? pick.shape : null, edge = pick.type === "edge" ? pick.edge : null;
    if (shape) {
      var label = describe(shape, fixed), value = null;
      if (!label) return null;
      if (shape.kind === "cylinder") value = shape.turn > BORE ? 2 * shape.radius : shape.radius;
      if (shape.kind === "sphere") value = 2 * shape.radius;
      if (shape.kind === "torus") value = shape.minor;
      if (shape.kind === "cone") return { label: label, value: 2 * shape.half_angle, unit: "°", from: null, to: null };
      return { label: label, value: value, unit: value === null ? "" : "mm", from: null, to: null };
    }
    if (!edge) return null;
    var known = typeof edge.length === "number", long = known ? fixed(edge.length) + " mm long" : "";
    if (edge.kind === "circle") return { label: "Circle Ø " + fixed(2 * edge.radius) + " mm", value: 2 * edge.radius, unit: "mm", from: null, to: null };
    if (edge.kind === "arc") {
      return { label: "Arc radius " + fixed(edge.radius) + " mm" + (known ? ", " + long : ""), value: edge.radius, unit: "mm", from: null, to: null };
    }
    if (!known) return null;
    var m = pick.placement, ends = endsOf(edge), line = edge.kind === "line";
    return { label: (line ? "Edge " : "Curved edge ") + long, value: edge.length, unit: "mm", from: line ? placed(m, ends[0]) : null, to: line ? placed(m, ends[1]) : null };
  }

  function samePlacement(a, b) {
    if (!a || !b) return !a && !b;
    for (var i = 0; i < 12; i++) if (a[i] !== b[i]) return false;
    return true;
  }

  /**
   * The exact dimension of one or two picks, or null when there is none (the
   * viewer then measures on the mesh and says so), as for two places on one
   * flat face, which has no size of its own. A pick is { type, point,
   * shape, edge, placement }: `type` "face", "edge", "vertex", "midpoint",
   * "centre" or "point" (a place on the mesh, never exact); `point` in the
   * coordinates of the model; `shape` or `edge` as the server sent it, in
   * those of its part; `placement` 12 numbers as in the mesh, or null.
   *
   * { label, value, unit, from, to }: `from` and `to` are the ends of the
   * dimension line in the coordinates of the model, or null.
   */
  function dimension(a, b, fixed) {
    if (!a || a.type === "point" || b && b.type === "point") return null;
    var one = !b || a.type === b.type && samePlacement(a.placement, b.placement) &&
      (a.type === "face" && !!a.shape && a.shape === b.shape || a.type === "edge" && !!a.edge && a.edge === b.edge);
    if (one) {
      if (a.placement && !rigid(Array.prototype.slice.call(a.placement, 0, 12))) return null;
      var own = size(a, fixed);
      return b && own && own.value === null ? null : own;
    }
    var first = picked(a), second = picked(b);
    if (!first || !second) return null;
    return relate(first, second, [a.point, b.point], a.placement || b.placement ? SAME_PLACED : SAME_PLACE, fixed);
  }

  /**
   * The words for the triangles clicked so far (one or two), "" without a
   * sure surface. Two clicks on one surface describe that surface.
   */
  function text(surfaces, triangles, fixed) {
    var shapes = triangles.map(function (t) { return shapeAt(surfaces, t); });
    if (!shapes.length || shapes.indexOf(null) !== -1) return "";
    if (shapes.length === 1 || shapes[0] === shapes[1]) return describe(shapes[0], fixed);
    return between(shapes[0], shapes[1], fixed);
  }

  root.TeamCraftExactMeasure = {
    between: between, describe: describe, dimension: dimension, edgesAt: edgesAt, fingerprint: fingerprint,
    forMesh: forMesh, leftOut: leftOut, shapeAt: shapeAt, snaps: snaps, text: text
  };
})(globalThis);
