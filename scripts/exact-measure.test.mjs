// SPDX-License-Identifier: MPL-2.0
// Unit tests of shared/js/exact-measure.js: what *Measure* says about the
// exact surfaces and edges of a CAD file under the clicked triangles – and that
// it says nothing where there is no sure one or another mesh. Plain Node.js, no
// packages; run by the CI job `ui`:
//
//   node scripts/exact-measure.test.mjs
import assert from "node:assert/strict";
import "../shared/js/exact-measure.js";

const { between, describe, dimension, edgesAt, fingerprint, forMesh, leftOut, shapeAt, snaps, text } = globalThis.TeamCraftExactMeasure;
const fixed = (v, digits = 2) => v.toFixed(digits);
let n = 0;
function test(name, fn) { fn(); n++; console.log("ok - " + name); }

const plane = (origin, normal) => ({ kind: "plane", origin, normal });
const cylinder = (origin, axis, more = {}) =>
  ({ kind: "cylinder", origin, axis, radius: 4, length: 45, turn: 360, hollow: true, ...more });
const sphere = (centre) => ({ kind: "sphere", centre, radius: 3, hollow: false });
const X = [1, 0, 0], Y = [0, 1, 0], Z = [0, 0, 1];

test("one surface: diameters of bores and pins, radii of fillets", () => {
  assert.equal(describe(cylinder([0, 0, 0], Z), fixed), "Bore Ø 8.00 mm, 45.00 mm long");
  assert.equal(describe(cylinder([0, 0, 0], Z, { hollow: false }), fixed), "Cylinder Ø 8.00 mm, 45.00 mm long");
  // no straight end: the diameter alone, never a guessed length
  assert.equal(describe(cylinder([0, 0, 0], Z, { length: null }), fixed), "Bore Ø 8.00 mm");
  assert.equal(describe(cylinder([0, 0, 0], Z, { turn: 180 }), fixed), "Radius 4.00 mm");
  assert.equal(describe(plane([0, 0, 0], Z), fixed), "Flat face");
  assert.equal(describe({ kind: "cone", origin: [0, 0, 0], axis: Z, radius: 4, half_angle: 45, hollow: true }, fixed), "Cone of 90.00°");
  assert.equal(describe(sphere([0, 0, 0]), fixed), "Sphere Ø 6.00 mm");
  assert.equal(describe({ kind: "torus", centre: [0, 0, 0], axis: Z, major: 10, minor: 2, hollow: false }, fixed), "Radius 2.00 mm around a circle of Ø 20.00 mm");
  assert.equal(describe({ kind: "helix" }, fixed), "", "a kind of a newer server");
});

test("two surfaces: distances between parallel ones", () => {
  assert.equal(between(plane([0, 0, 0], Z), plane([70, 9, 12.5], [0, 0, -1]), fixed), "Between the faces 12.50 mm");
  assert.equal(between(plane([0, 0, 3], Z), plane([5, 5, 3], Z), fixed), "In one plane");
  // the origins lie at other heights of the axes: only the distance beside counts
  assert.equal(between(cylinder([0, 0, 0], Z), cylinder([30, 40, 99], [0, 0, -1]), fixed), "Between the axes 50.00 mm");
  assert.equal(between(cylinder([1, 2, 0], Z), cylinder([1, 2, 80], Z), fixed), "On one axis");
  assert.equal(between(cylinder([5, 0, 20], X), plane([0, 0, 0], Z), fixed), "Axis to face 20.00 mm");
  assert.equal(between(plane([0, 0, 0], Z), cylinder([5, 0, 20], X), fixed), "Axis to face 20.00 mm", "in any order");
  assert.equal(between(plane([0, 0, 0], Z), cylinder([5, 0, 20], Z), fixed), "Axis square to the face");
});

test("two surfaces: angles where they are not parallel", () => {
  const s = Math.SQRT1_2;
  assert.equal(between(plane([0, 0, 0], Z), plane([0, 0, 0], [0, s, s]), fixed), "Angle between the faces 45.00°");
  assert.equal(between(plane([0, 0, 0], Z), plane([0, 0, 0], [0, s, -s]), fixed), "Angle between the faces 45.00°", "never above 90°");
  assert.equal(between(cylinder([0, 0, 0], X), cylinder([9, 9, 7], Y), fixed), "Angle between the axes 90.00°, closest 7.00 mm");
  assert.equal(between(cylinder([0, 0, 0], X), cylinder([9, 9, 0], Y), fixed), "Angle between the axes 90.00°");
  assert.equal(between(cylinder([0, 0, 0], [0, s, s]), plane([0, 0, 0], Z), fixed), "Angle between axis and face 45.00°");
  // a draft of a tenth of a degree is an angle, not a distance
  const draft = 0.1 * Math.PI / 180;
  assert.match(between(plane([0, 0, 0], Z), plane([0, 0, 9], [Math.sin(draft), 0, Math.cos(draft)]), fixed), /^Angle between the faces 0\.10°$/);
  // just not parallel: never "0.00°", which would read as parallel
  const tilted = (sine) => between(plane([0, 0, 0], Z), plane([0, 0, 9], [sine, 0, Math.sqrt(1 - sine * sine)]), fixed);
  assert.equal(tilted(2e-6), "Angle between the faces 0.00011°");
  assert.equal(tilted(5e-5), "Angle between the faces 0.0029°");
});

test("centres of spheres", () => {
  assert.equal(between(sphere([0, 0, 0]), sphere([3, 4, 0]), fixed), "Between the centres 5.00 mm");
  assert.equal(between(sphere([3, 4, 7]), cylinder([0, 0, 0], Z), fixed), "Centre to axis 5.00 mm");
  assert.equal(between(sphere([3, 4, 7]), plane([0, 0, 0], Z), fixed), "Centre to face 7.00 mm");
  assert.equal(between(sphere([3, 4, 7]), { kind: "helix" }, fixed), "");
});

const line = (from, to, faces = []) =>
  ({ kind: "line", points: [...from, ...to], length: Math.hypot(...from.map((v, i) => v - to[i])), faces });
const circle = (centre, radius, faces = []) =>
  ({ kind: "circle", points: [centre[0] + radius, centre[1], centre[2], centre[0] + radius, centre[1], centre[2]], length: 2 * Math.PI * radius, centre, axis: Z, radius, faces });

// triangles 0–9 and 25–29 on a bore, 10–19 on a face, 20–24 on nothing sure
const rim = circle([0, 0, 0], 4, [0, 1]), side = line([0, 0, 0], [0, 0, 5], [1, 2]);
const answer = {
  version: 11, triangles: 30, mesh: 0, shown: 4,
  faces: [[0, 10, 0], [10, 10, 1], [20, 5, null], [25, 5, 0]],
  shapes: [cylinder([0, 0, 0], Z), plane([0, 0, 0], X)],
  edges: [rim, side], edges_left_out: 0
};

test("a triangle finds its surface", () => {
  const at = (t) => shapeAt(answer, t);
  assert.equal(at(0), answer.shapes[0]);
  assert.equal(at(9), answer.shapes[0]);
  assert.equal(at(10), answer.shapes[1]);
  assert.equal(at(19), answer.shapes[1]);
  assert.equal(at(25), answer.shapes[0]);
  assert.equal(at(29), answer.shapes[0]);
  for (const none of [20, 24, 30, -1]) assert.equal(at(none), null);
  assert.equal(shapeAt({ faces: [], shapes: [] }, 0), null);
});

test("no words without a sure surface under every click", () => {
  assert.equal(text(answer, [], fixed), "");
  assert.equal(text(answer, [22], fixed), "");
  assert.equal(text(answer, [0, 22], fixed), "");
  assert.equal(text(answer, [0], fixed), "Bore Ø 8.00 mm, 45.00 mm long");
  assert.equal(text(answer, [0, 27], fixed), "Bore Ø 8.00 mm, 45.00 mm long", "both halves of one bore");
  assert.equal(text(answer, [0, 12], fixed), "Axis to face 0.00 mm");
});

test("a triangle finds the edges of its face only", () => {
  assert.deepEqual(edgesAt(answer, 3), [rim]);
  assert.deepEqual(edgesAt(answer, 12), [rim, side]);
  // also of a face without a measure
  assert.deepEqual(edgesAt(answer, 22), [side]);
  assert.deepEqual(edgesAt(answer, 27), []);
  assert.deepEqual(edgesAt(answer, 99), []);
  assert.deepEqual(edgesAt({ faces: [[0, 1, 0]], shapes: [] }, 0), [], "a server without edges");
});

test("edges left out are said", () => {
  assert.equal(leftOut(answer), "");
  assert.equal(leftOut({}), "", "a server without edges");
  assert.equal(leftOut({ edges_left_out: 1 }), "This part has too many edges: the shortest one cannot be picked.");
  assert.equal(leftOut({ edges_left_out: 1200 }), "This part has too many edges: the 1200 shortest cannot be picked.");
});

test("points to snap to are those of the CAD file", () => {
  assert.deepEqual(snaps(line([0, 0, 0], [10, 0, 4])), [
    { type: "vertex", point: [0, 0, 0] }, { type: "vertex", point: [10, 0, 4] }, { type: "midpoint", point: [5, 0, 2] }
  ]);
  assert.deepEqual(snaps(circle([1, 2, 3], 4)), [{ type: "centre", point: [1, 2, 3] }], "a full circle has no corner");
  const arc = { kind: "arc", points: [4, 0, 0, 3, 3, 0, 0, 4, 0], middle: [2.8284271, 2.8284271, 0], centre: [0, 0, 0], axis: Z, radius: 4, length: 2 * Math.PI, faces: [] };
  assert.deepEqual(snaps(arc), [
    { type: "vertex", point: [4, 0, 0] }, { type: "vertex", point: [0, 4, 0] },
    { type: "midpoint", point: arc.middle }, { type: "centre", point: [0, 0, 0] }
  ]);
  const open = { kind: "curve", points: [0, 0, 0, 5, 1, 0, 9, 0, 0], faces: [] };
  assert.deepEqual(snaps(open).map((s) => s.type), ["vertex", "vertex"], "the middle of a curve is not sure");
  assert.deepEqual(snaps({ kind: "curve", points: [0, 0, 0, 5, 1, 0, 0, 0, 0], faces: [] }), [], "closed: no corner");
});

const face = (shape, point = [0, 0, 0], placement = null) => ({ type: "face", point, shape, edge: null, placement });
const edge = (of, point = [0, 0, 0], placement = null) => ({ type: "edge", point, shape: null, edge: of, placement });
const spot = (type, point, placement = null) => ({ type, point, shape: null, edge: null, placement });
const said = (a, b = null) => { const d = dimension(a, b, fixed); return d && d.label; };
const near = (a, b) => assert.ok(a.every((v, i) => Math.abs(v - b[i]) < 1e-9), a + " is not " + b);

test("the size of one pick", () => {
  assert.deepEqual(dimension(face(cylinder([0, 0, 0], Z)), null, fixed), { label: "Bore Ø 8.00 mm, 45.00 mm long", value: 8, unit: "mm", from: null, to: null });
  assert.equal(dimension(face(cylinder([0, 0, 0], Z, { turn: 90 })), null, fixed).value, 4, "a fillet: its radius");
  assert.deepEqual(dimension(edge(line([0, 0, 0], [0, 0, 5])), null, fixed), { label: "Edge 5.00 mm long", value: 5, unit: "mm", from: [0, 0, 0], to: [0, 0, 5] });
  assert.equal(said(edge(rim)), "Circle Ø 8.00 mm");
  assert.equal(said(edge({ kind: "arc", points: [], radius: 4, length: 6.2831, faces: [] })), "Arc radius 4.00 mm, 6.28 mm long");
  assert.equal(said(edge({ kind: "curve", points: [0, 0, 0, 9, 0, 0], length: 9.5, faces: [] })), "Curved edge 9.50 mm long");
  assert.equal(said(edge({ kind: "curve", points: [0, 0, 0, 9, 0, 0], faces: [] })), null, "no sure length");
  assert.equal(said(face(null)), null);
  for (const type of ["vertex", "midpoint", "centre", "point"]) assert.equal(said(spot(type, [1, 2, 3])), null);
  // the same one twice is one
  assert.equal(said(edge(rim), edge(rim)), "Circle Ø 8.00 mm");
});

test("the dimension line of two picks", () => {
  const d = dimension(face(plane([0, 0, 0], Z), [3, 4, 0.01]), face(plane([70, 9, 12.5], [0, 0, -1]), [5, 6, 12.5]), fixed);
  assert.equal(d.label, "Between the faces 12.50 mm");
  near(d.from, [5, 6, 0]);
  near(d.to, [5, 6, 12.5]);
  // `from` belongs to the first pick in any order
  const bore = face(cylinder([5, 0, 20], X), [9, 0, 16]), floor = face(plane([0, 0, 0], Z), [1, 1, 0]);
  const down = dimension(bore, floor, fixed), up = dimension(floor, bore, fixed);
  assert.equal(down.label, "Axis to face 20.00 mm");
  near(down.from, [9, 0, 20]);
  near(down.to, [9, 0, 0]);
  near(up.from, [9, 0, 0]);
  near(up.to, [9, 0, 20]);
  // two places on one flat face: how far they are apart is not in the file
  const shape = plane([0, 0, 0], Z);
  assert.equal(dimension(face(shape, [1, 1, 0]), face(shape, [4, 5, 0]), fixed), null);
  assert.deepEqual([said(face(shape)), dimension(face(shape), null, fixed).value], ["Flat face", null]);
  const pin = cylinder([0, 0, 0], Z);
  assert.equal(dimension(face(pin, [4, 0, 1]), face(pin, [0, 4, 2]), fixed).value, 8, "two clicks on one bore: its diameter");
  const angle = dimension(floor, face(plane([0, 0, 0], X)), fixed);
  assert.deepEqual(angle, { label: "Angle between the faces 90.00°", value: 90, unit: "°", from: null, to: null });
  const same = dimension(floor, face(plane([5, 5, 0], Z)), fixed);
  assert.deepEqual([same.label, same.value, same.from], ["In one plane", 0, null]);
});

test("edges, corners and centres with each other and with surfaces", () => {
  const post = edge(line([0, 0, 0], [0, 0, 10])), floor = face(plane([0, 0, -2], Z));
  assert.equal(said(post, edge(line([3, 4, 50], [3, 4, 20]))), "Between the edges 5.00 mm");
  assert.equal(said(post, edge(line([0, 0, 50], [0, 0, 20]))), "On one line");
  assert.equal(said(post, edge(line([0, 0, 0], [0, 5, 5]))), "Angle between the edges 45.00°");
  assert.equal(said(post, floor), "Edge square to the face");
  assert.equal(said(edge(line([0, 0, 3], [9, 0, 3])), floor), "Edge to face 5.00 mm");
  assert.equal(said(edge(line([0, 0, 0], [9, 0, 9])), floor), "Angle between edge and face 45.00°");
  assert.equal(said(post, face(cylinder([3, 4, 0], Z))), "Axis to edge 5.00 mm");
  // two circles: centre to centre
  const d = dimension(edge(circle([0, 0, 0], 4)), edge(circle([3, 4, 0], 2)), fixed);
  assert.deepEqual([d.label, d.from, d.to], ["Between the centres 5.00 mm", [0, 0, 0], [3, 4, 0]]);
  assert.equal(said(spot("vertex", [0, 0, 0]), spot("midpoint", [3, 4, 0])), "Between the points 5.00 mm");
  assert.equal(said(spot("vertex", [0, 0, 5]), floor), "Point to face 7.00 mm");
  assert.equal(said(spot("centre", [3, 4, 7]), face(cylinder([0, 0, 0], Z))), "Centre to axis 5.00 mm");
  // beside the end of an edge its corner is the closest
  const past = dimension(spot("vertex", [3, 0, 14]), post, fixed);
  assert.equal(past.label, "Point to edge 5.00 mm");
  near(past.to, [0, 0, 10]);
});

test("no exact dimension with a place on the mesh or without a sure surface", () => {
  const floor = face(plane([0, 0, 0], Z));
  assert.equal(said(floor, spot("point", [1, 2, 3])), null);
  assert.equal(said(spot("point", [1, 2, 3]), spot("vertex", [0, 0, 0])), null);
  assert.equal(said(floor, face(null)), null);
  assert.equal(said(floor, edge({ kind: "curve", points: [0, 0, 0, 9, 0, 0], length: 9.5, faces: [] })), null);
  assert.equal(said(null), null);
});

test("two parts of an assembly are measured where they are placed", () => {
  const at = (x, y, z) => new Float32Array([1, 0, 0, 0, 1, 0, 0, 0, 1, x, y, z]);
  const bore = cylinder([1, 1, 0], Z);
  // the same part twice: one shape, two places
  assert.equal(said(face(bore, [0, 0, 0], at(0, 0, 0)), face(bore, [0, 0, 0], at(30, 40, 5))), "Between the axes 50.00 mm");
  assert.equal(said(face(bore, [0, 0, 0], at(0, 0, 0)), face(bore, [0, 0, 0], at(0, 0, 80))), "On one axis");
  // a quarter of a turn about X: p · R + t
  const turned = new Float32Array([1, 0, 0, 0, 0, 1, 0, -1, 0, 0, 0, 7]);
  assert.equal(said(face(bore, [0, 0, 0], at(0, 0, 0)), face(plane([0, 0, 0], Y), [0, 0, 7], turned)), "Axis square to the face");
  // mirrored in X: the axis at x = 1 lands at x = -1
  const mirrored = new Float32Array([-1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0]);
  const d = dimension(face(bore, [1, 1, 0], at(0, 0, 0)), face(bore, [-1, 1, 0], mirrored), fixed);
  assert.equal(d.label, "Between the axes 2.00 mm");
  near(d.to, [-1, 1, 0]);
  // placements have fewer digits: a tenth of a micron apart is one plane
  const floor = plane([0, 0, 0], Z);
  assert.equal(said(face(floor, [0, 0, 0], at(0, 0, 0)), face(floor, [0, 0, 0], at(0, 0, 0.0005))), "In one plane");
  // enlarged or bent: no exact dimension, also not of one pick
  const larger = new Float32Array([2, 0, 0, 0, 2, 0, 0, 0, 2, 0, 0, 0]), bent = new Float32Array([1, 0, 0, 0.6, 0.8, 0, 0, 0, 1, 0, 0, 0]);
  for (const m of [larger, bent]) {
    assert.equal(said(face(bore, [0, 0, 0], m)), null);
    assert.equal(said(face(bore, [0, 0, 0], m), face(floor, [0, 0, 0], at(0, 0, 0))), null);
  }
});

test("the fingerprint of a mesh is the one of the server", () => {
  // the numbers of a_fingerprint_tells_meshes_apart in src/mesh/model.rs
  const triangles = new Uint32Array([0, 1, 2]);
  const of = (...positions) => fingerprint(new Float32Array(positions), triangles);
  assert.equal(of(0, 0, 0, 1, 0, 0, 0, 1, 0), 644952958);
  assert.equal(of(0, 0, 0, -1, 0, 0, 0, -1, 0), 2750558417, "mirrored");
  assert.equal(of(0, 0, 0, 1.25, 0, 0, 0, 1, 0), 2405002216, "one length changed");
  // a published value of the function: the four bytes "test"
  const word = new Float32Array(new Uint8Array([0x74, 0x65, 0x73, 0x74]).buffer);
  assert.equal(fingerprint(word, new Uint32Array(0)), 0xba6bd213);
  // views into a larger buffer, as the viewer has them
  const buffer = new ArrayBuffer(64), at = new Float32Array(buffer, 8, 9), index = new Uint32Array(buffer, 44, 3);
  at.set([0, 0, 0, 1, 0, 0, 0, 1, 0]);
  index.set(triangles);
  assert.equal(fingerprint(at, index), 644952958);
});

test("surfaces of another mesh are not used", () => {
  const triangles = new Uint32Array([0, 1, 2]);
  const shown = new Float32Array([0, 0, 0, 1, 0, 0, 0, 1, 0]);
  const right = { version: 4, triangles: 1, mesh: 644952958, shown: 1, faces: [[0, 1, 0]], shapes: [cylinder([0, 0, 0], Z)] };
  assert.equal(forMesh(right, shown, triangles), right);
  // another version of the file with as many triangles: a longer edge
  assert.equal(forMesh(right, new Float32Array([0, 0, 0, 1.25, 0, 0, 0, 1, 0]), triangles), null);
  assert.equal(forMesh(right, shown, new Uint32Array([0, 2, 1])), null);
  assert.equal(forMesh({ ...right, triangles: 2 }, shown, triangles), null);
  assert.equal(forMesh({ ...right, mesh: undefined }, shown, triangles), null);
  assert.equal(forMesh(null, shown, triangles), null);
  assert.equal(forMesh({ error: { message: "no" } }, shown, triangles), null);
});

console.log(n + " tests passed");
