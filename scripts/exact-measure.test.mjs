// SPDX-License-Identifier: MPL-2.0
// Unit tests of shared/js/exact-measure.js: what *Measure* says about the
// exact surfaces of a CAD file under the clicked triangles – and that it says
// nothing where there is no sure surface or another mesh. Plain Node.js, no
// packages; run by the CI job `ui`:
//
//   node scripts/exact-measure.test.mjs
import assert from "node:assert/strict";
import "../shared/js/exact-measure.js";

const { between, describe, fingerprint, forMesh, shapeAt, text } = globalThis.TeamCraftExactMeasure;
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

// triangles 0–9 and 25–29 on a bore, 10–19 on a face, 20–24 on nothing sure
const answer = {
  version: 4, triangles: 30, mesh: 0, shown: 4,
  faces: [[0, 10, 0], [10, 10, 1], [25, 5, 0]],
  shapes: [cylinder([0, 0, 0], Z), plane([0, 0, 0], X)]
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
