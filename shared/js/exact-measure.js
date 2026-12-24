/* SPDX-License-Identifier: MPL-2.0 */
// Exact dimensions for *Measure* in the 3D viewer: which surface of the CAD
// file lies under a clicked triangle, and what one or two of them say in
// words. The server reads the surfaces from the exact solid of an Inventor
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
  // Closer than this (mm) is the same place.
  var SAME_PLACE = 1e-4;
  // A hollow cylinder with more of a turn (degrees) is a bore; the others are
  // fillets and the ends of slots, which have a radius on a drawing.
  var BORE = 270;

  function sub(a, b) { return [a[0] - b[0], a[1] - b[1], a[2] - b[2]]; }
  function dot(a, b) { return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]; }
  function cross(a, b) {
    return [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
  }
  function length(a) { return Math.hypot(a[0], a[1], a[2]); }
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

  /** The surface under a triangle of the mesh, or null without a sure one. */
  function shapeAt(surfaces, triangle) {
    var faces = surfaces.faces, low = 0, high = faces.length - 1;
    while (low <= high) {
      var mid = (low + high) >> 1, face = faces[mid];
      if (triangle < face[0]) high = mid - 1;
      else if (triangle >= face[0] + face[1]) low = mid + 1;
      else return surfaces.shapes[face[2]] || null;
    }
    return null;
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
      case "plane": return { type: "plane", at: shape.origin, along: shape.normal };
      case "cylinder": case "cone": return { type: "axis", at: shape.origin, along: shape.axis };
      case "torus": return { type: "axis", at: shape.centre, along: shape.axis };
      case "sphere": return { type: "centre", at: shape.centre };
      default: return null;
    }
  }

  function fromAxis(point, axis) { return length(cross(sub(point, axis.at), axis.along)); }
  function fromPlane(point, plane) { return Math.abs(dot(sub(point, plane.at), plane.along)); }

  /** How two surfaces lie to each other, or "" when there is no one answer. */
  function between(first, second, fixed) {
    var a = base(first), b = base(second);
    if (!a || !b) return "";
    var mm = function (v) { return fixed(v) + " mm"; };
    // plane before axis before centre
    var order = ["plane", "axis", "centre"];
    if (order.indexOf(a.type) > order.indexOf(b.type)) { var swap = a; a = b; b = swap; }
    if (b.type === "centre") {
      if (a.type === "plane") return "Centre to face " + mm(fromPlane(b.at, a));
      if (a.type === "axis") return "Centre to axis " + mm(fromAxis(b.at, a));
      return "Between the centres " + mm(length(sub(a.at, b.at)));
    }
    var across = cross(a.along, b.along), sine = length(across), cosine = dot(a.along, b.along);
    if (a.type === "plane" && b.type === "plane") {
      if (sine > PARALLEL) return "Angle between the faces " + angle(degrees(sine, cosine), fixed);
      var gap = fromPlane(b.at, a);
      return gap < SAME_PLACE ? "In one plane" : "Between the faces " + mm(gap);
    }
    if (a.type === "plane") {
      // the axis lies along the face when it is square to its normal
      if (Math.abs(cosine) <= PARALLEL) return "Axis to face " + mm(fromPlane(b.at, a));
      if (sine <= PARALLEL) return "Axis square to the face";
      return "Angle between axis and face " + angle(90 - degrees(sine, cosine), fixed);
    }
    if (sine <= PARALLEL) {
      var beside = fromAxis(b.at, a);
      return beside < SAME_PLACE ? "On one axis" : "Between the axes " + mm(beside);
    }
    var apart = Math.abs(dot(sub(b.at, a.at), across)) / sine;
    return "Angle between the axes " + angle(degrees(sine, cosine), fixed) +
      (apart < SAME_PLACE ? "" : ", closest " + mm(apart));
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

  root.TeamCraftExactMeasure = { between: between, describe: describe, fingerprint: fingerprint, forMesh: forMesh, shapeAt: shapeAt, text: text };
})(globalThis);
