// SPDX-License-Identifier: MPL-2.0
// What a click measures in the 3D viewer: the face that lights up, its border,
// where a point shows on the canvas and the value written there.
//
//   node scripts/viewer-pick.test.mjs
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";

const sandbox = {
  window: {}, document: { getElementById: () => null },
  ArrayBuffer, DataView, Float32Array, Int16Array, Uint32Array, Uint8Array, Map, Set,
};
vm.runInNewContext(readFileSync(new URL("../shared/js/viewer.js", import.meta.url), "utf8"), sandbox);
const { vertexTriangles, faceRegion, regionOutline, partOf, placedPoint, screenPoint, dimensionOf, pickNear, faceGap, faceNormal, isHidden, trimmed, trimmedNonZero, onSameFace } = sandbox.window.TeamCraftViewer;

let n = 0;
function test(name, run) {
  run();
  n += 1;
  console.log("ok - " + name);
}
const list = (a) => Array.from(a).sort((x, y) => x - y);

// a flat strip of three squares (triangles 0-5), then a square standing on its end
const positions = new Float32Array([
  0, 0, 0, 1, 0, 0, 2, 0, 0, 3, 0, 0,
  0, 1, 0, 1, 1, 0, 2, 1, 0, 3, 1, 0,
  3, 0, 1, 3, 1, 1,
]);
const indices = new Uint32Array([0, 1, 5, 0, 5, 4, 1, 2, 6, 1, 6, 5, 2, 3, 7, 2, 7, 6, 3, 8, 9, 3, 9, 7]);
const around = vertexTriangles(indices, 0, indices.length);

test("a flat face ends at a fold", () => {
  assert.deepEqual(list(faceRegion(positions, indices, around, 0)), [0, 1, 2, 3, 4, 5]);
});

test("the strips of a rounding are one face", () => {
  // strips of two triangles, each turned 15 degrees from the one before
  const p = [], idx = [];
  for (let i = 0; i <= 6; i++) {
    const a = i * Math.PI / 12;
    p.push(Math.cos(a), Math.sin(a), 0, Math.cos(a), Math.sin(a), 1);
  }
  for (let i = 0; i < 6; i++) idx.push(2 * i, 2 * i + 2, 2 * i + 3, 2 * i, 2 * i + 3, 2 * i + 1);
  const index = new Uint32Array(idx);
  const found = faceRegion(new Float32Array(p), index, vertexTriangles(index, 0, index.length), 4);
  assert.equal(found.length, 12);
});

// an outline extruded along z, its sides as quads of two triangles
function extruded(outline, height) {
  const p = [], idx = [], n = outline.length;
  for (const [x, y] of outline) p.push(x, y, 0, x, y, height);
  for (let i = 0; i < n; i++) {
    const j = (i + 1) % n;
    idx.push(2 * i, 2 * j, 2 * j + 1, 2 * i, 2 * j + 1, 2 * i + 1);
  }
  const index = new Uint32Array(idx);
  return { p: new Float32Array(p), index, around: vertexTriangles(index, 0, index.length) };
}
// the face of side `i`, as the sides it takes in
const sides = (m, i) => Array.from(new Set(Array.from(faceRegion(m.p, m.index, m.around, 2 * i), (t) => t >> 1))).sort((a, b) => a - b);
// a quarter circle of 6 steps around (cx, cy), from angle `from`
const arc = (cx, cy, r, from, steps = 6, turn = Math.PI / 2) =>
  Array.from({ length: steps + 1 }, (_, k) => [cx + r * Math.cos(from + turn * k / steps), cy + r * Math.sin(from + turn * k / steps)]);

test("a flat side of a box with rounded edges is not taken for a rounding", () => {
  const outline = [...arc(20, 10, 3, 0), ...arc(-20, 10, 3, Math.PI / 2), ...arc(-20, -10, 3, Math.PI), ...arc(20, -10, 3, 1.5 * Math.PI)];
  const m = extruded(outline, 8);
  // sides 0-5 the first rounding, 6 a flat side, 7-12 the next rounding
  assert.deepEqual(sides(m, 6), [6]);
  assert.deepEqual(sides(m, 13), [13]);
  assert.deepEqual(sides(m, 2), [0, 1, 2, 3, 4, 5]);
});

test("the sides and the ends of a slot are faces of their own", () => {
  const outline = [...arc(15, 0, 4, -Math.PI / 2, 12, Math.PI), ...arc(-15, 0, 4, Math.PI / 2, 12, Math.PI)];
  const m = extruded(outline, 6);
  assert.deepEqual(sides(m, 12), [12]);
  assert.deepEqual(sides(m, 3), [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]);
});

test("a face too large to find quickly is not half lit", () => {
  // a flat strip of 40 000 triangles
  const p = [], idx = [];
  for (let i = 0; i <= 20000; i++) p.push(i, 0, 0, i, 1, 0);
  for (let i = 0; i < 20000; i++) idx.push(2 * i, 2 * i + 2, 2 * i + 3, 2 * i, 2 * i + 3, 2 * i + 1);
  const index = new Uint32Array(idx);
  assert.equal(faceRegion(new Float32Array(p), index, vertexTriangles(index, 0, index.length), 0), null);
});

test("the border of a face is the edges one triangle has", () => {
  const border = regionOutline(indices, [0, 1]);
  const edges = [];
  for (let i = 0; i < border.length; i += 2) edges.push([border[i], border[i + 1]].sort().join("-"));
  assert.deepEqual(edges.sort(), ["0-1", "0-4", "1-5", "4-5"]);
});

test("parts, placements and the canvas", () => {
  const mesh = { groups: [{ firstIndex: 0, indexCount: 6 }, { firstIndex: 6, indexCount: 9 }] };
  assert.equal(partOf(mesh, 1), 0);
  assert.equal(partOf(mesh, 2), 1);
  assert.equal(partOf({}, 7), 0);
  // turned a quarter around z, then moved by 10 along x
  assert.deepEqual(Array.from(placedPoint([0, 1, 0, -1, 0, 0, 0, 0, 1, 10, 0, 0], 2, 0, 3)), [10, 2, 3]);
  const identity = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1];
  assert.deepEqual(Array.from(screenPoint(identity, [0, 0.5, 0], 200, 100)), [100, 25]);
  const behind = identity.slice();
  behind[15] = -1;
  assert.equal(screenPoint(behind, [0, 0, 0], 200, 100), null);
});

test("a dimension says where it comes from", () => {
  const a = { point: [0, 0, 0] }, b = { point: [3, 4, 0] };
  const fixed = (v) => v.toFixed(1);
  const mesh = dimensionOf(a, b, null, fixed, "");
  assert.deepEqual([mesh.text, mesh.value, mesh.cad, mesh.to], ["≈ 5.0 (mesh)", "5.0", false, b.point]);
  assert.equal(dimensionOf(a, b, null, fixed, "mm").text, "≈ 5.0 mm (mesh)");
  const exact = dimensionOf(a, b, { label: "Between the faces 4 mm", value: 4, unit: "mm", from: [0, 0, 0], to: [0, 4, 0] }, fixed);
  assert.equal(exact.value, "4.0 mm");
  assert.equal(dimensionOf(a, b, { label: "Flat face", value: null, unit: "" }, fixed).value, "Flat face");
  assert.deepEqual([exact.text, exact.cad, exact.to], ["Between the faces 4 mm (CAD)", true, [0, 4, 0]]);
  // an angle has no line of its own: the picked points
  assert.equal(dimensionOf(a, b, { label: "30°", value: 30, unit: "°", from: null, to: null }, fixed).from, a.point);
});

test("parallel faces give their distance, not that of the clicks", () => {
  const a = { point: [0, 0, 0], normal: [0, 0, 1] }, b = { point: [7, 3, 4], normal: [0, 0, -1] };
  assert.deepEqual(JSON.parse(JSON.stringify(faceGap(a, b))), { value: 4, from: [0, 0, 0], to: [0, 0, 4] });
  const shown = dimensionOf(a, b, null, (v) => v.toFixed(2), "mm");
  assert.deepEqual([shown.text, shown.faces], ["Faces ≈ 4.00 mm (mesh)", true]);
  assert.equal(faceGap(a, { point: [1, 1, 0], normal: [0, 0, 1] }), null, "in one plane");
  assert.equal(faceGap(a, { point: [1, 1, 4], normal: [1, 0, 0] }), null, "square to each other");
  assert.equal(faceGap(a, { point: [1, 1, 4], normal: null }), null, "a rounded face");
});

test("a snap point wins over an edge, an edge over the face", () => {
  const corner = { screen: [100, 100] }, hidden = { screen: null };
  const edge = { screen: [[100, 100], [200, 100], null, [300, 100]] };
  assert.equal(pickNear([hidden, corner], [edge], 104, 103), corner);
  assert.equal(pickNear([corner], [edge], 150, 105), edge);
  assert.equal(pickNear([corner], [edge], 150, 120), null);
  // a piece behind the camera is left out
  assert.equal(pickNear([], [edge], 250, 100), null);
});

test("a face's direction comes from all its triangles; a slope is not parallel", () => {
  // a sliver first, tilted by its rounding, then two large triangles
  const flat = [
    [[0, 0, 0], [20, 0, 0], [10, 0.001, 0.000002]],
    [[0, 0, 0], [20, 0, 0], [20, 20, 0]],
    [[0, 0, 0], [20, 20, 0], [0, 20, 0]]
  ];
  assert.ok(Math.abs(faceNormal(flat)[2]) > 1 - 1e-12);
  assert.equal(faceNormal([...flat, [[0, 0, 0], [20, 0, 0], [20, 0, 20]]]), null, "a fold");
  const slope = 0.2 * Math.PI / 180;
  assert.equal(faceGap({ point: [0, 0, 0], normal: [0, 0, 1] },
    { point: [100, 0, 10], normal: [Math.sin(slope), 0, Math.cos(slope)] }), null);
});

test("a point behind what is seen is hidden", () => {
  assert.equal(isHidden([0, 0, 10], [0, 0, 0], [0, 0, 5], 0.1), true);
  assert.equal(isHidden([0, 0, 10], [0, 0, 0], [0, 0, 0.05], 0.1), false);
  assert.equal(isHidden([0, 0, 10], [0, 0, 0], [0, 0, -5], 0.1), false);
  assert.equal(isHidden([0, 0, 10], [0, 0, 0], null, 0.1), false);
});

test("a value has no decimals that say nothing", () => {
  const cases = [[15, 4, "15"], [41.0000001, 4, "41"], [22.5, 4, "22.5"], [0, 4, "0"], [-0.00001, 4, "0"],
    [-0, 2, "0"], [100, 0, "100"], [100, 4, "100"], [1200.5, 2, "1200.5"], [-3.10, 3, "-3.1"], [0.0001, 4, "0.0001"]];
  for (const [value, digits, text] of cases) assert.equal(trimmed(value, digits), text, value + " / " + digits);
  // a rounded mesh value keeps its sign of approximation
  const shown = dimensionOf({ point: [0, 0, 0] }, { point: [14.99999, 0, 0] }, null, (v) => trimmed(v, 2).replace(".", ","), "mm");
  assert.equal(shown.text, "≈ 15 mm (mesh)");
});

test("a value that is not zero never reads as zero", () => {
  assert.equal(trimmedNonZero(0.004, 2), "0.004");
  assert.equal(trimmedNonZero(0.3, 0), "0.3");
  assert.equal(trimmedNonZero(0.0004, 3), "0.0004");
  assert.equal(trimmedNonZero(0, 2), "0");
  assert.equal(trimmedNonZero(15, 2), "15");
});

test("two clicks on one face are on the same face, on two occurrences not", () => {
  const places = new Float32Array(24);
  const a = { triangles: [3, 4, 5], triangle: 3, m: places.subarray(0, 12) };
  assert.equal(onSameFace(a, { triangles: [5], triangle: 5, m: places.subarray(0, 12) }), true);
  assert.equal(onSameFace(a, { triangles: [5], triangle: 5, m: places.subarray(12) }), false);
  assert.equal(onSameFace(a, { triangles: [9], triangle: 9, m: places.subarray(0, 12) }), false);
  assert.equal(onSameFace(a, { triangle: 4, m: places.subarray(0, 12) }), false, "a corner or an edge");
});

console.log(n + " tests passed");
