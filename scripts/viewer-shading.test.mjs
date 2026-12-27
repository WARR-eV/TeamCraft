// SPDX-License-Identifier: MPL-2.0
// Smooth normals, sharp edges and the colour table of TeamCraftViewer
// (shared/js/viewer.js): node scripts/viewer-shading.test.mjs
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

const file = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../shared/js/viewer.js");
const sandbox = {
  window: {}, document: { getElementById: () => null },
  ArrayBuffer, DataView, Float32Array, Float64Array, Int16Array, Int32Array, Uint32Array, Uint8Array
};
vm.runInNewContext(fs.readFileSync(file, "utf8"), sandbox, { filename: file });
const { shade, colorPieces, drawParts, smoothingOrder, withCopies, parseMesh, displayMode } = sandbox.window.TeamCraftViewer;

const corners = [0, 0, 0, 1, 0, 0, 1, 1, 0, 0, 1, 0, 0, 0, 1, 1, 0, 1, 1, 1, 1, 0, 1, 1];
const sides = [[0, 3, 2, 1], [4, 5, 6, 7], [0, 1, 5, 4], [1, 2, 6, 5], [2, 3, 7, 6], [3, 0, 4, 7]];
const cube = () => ({
  positions: new Float32Array(corners),
  indices: new Uint32Array(sides.flatMap(([a, b, c, d]) => [a, b, c, a, c, d]))
});
const normal = (s, v) => Array.from(s.normals.subarray(v * 4, v * 4 + 3), (n) => Math.round(n / 32767 * 100) / 100);
const edgeSet = (s) => {
  const out = [];
  for (let i = 0; i < s.edges.length; i += 2) out.push([s.edges[i], s.edges[i + 1]].sort((a, b) => a - b).join("-"));
  return out.sort();
};

test("a cube keeps its edges sharp and its faces flat", () => {
  const mesh = cube(), before = Array.from(mesh.indices);
  const s = shade(mesh);
  assert.deepEqual(Array.from(mesh.indices), before, "the mesh is not changed");
  assert.equal(s.source.length, 16, "every corner three times");
  assert.equal(s.edges.length / 2, 12, "no diagonal of a face");
  const positions = withCopies(mesh.positions, 3, s.source);
  for (let t = 0; t < 12; t++) {
    const own = [0, 1, 2].map((k) => normal(s, s.index[t * 3 + k]));
    assert.deepEqual(own[1], own[0]);
    assert.deepEqual(own[2], own[0]);
    assert.equal(own[0].filter((x) => x !== 0).length, 1, "along an axis");
    // the same points in the same order
    for (let k = 0; k < 3; k++) {
      const a = s.index[t * 3 + k] * 3, b = mesh.indices[t * 3 + k] * 3;
      assert.deepEqual(Array.from(positions.subarray(a, a + 3)), corners.slice(b, b + 3));
    }
  }
});

test("a gentle fold is smooth, whichever way its triangles wind", () => {
  // two quads at 20 degrees, the second wound the other way
  const c = Math.cos(Math.PI / 9), z = Math.sin(Math.PI / 9);
  const s = shade({
    positions: new Float32Array([0, 0, 0, 1, 0, 0, 1, 1, 0, 0, 1, 0, 1 + c, 0, z, 1 + c, 1, z]),
    indices: new Uint32Array([0, 1, 2, 0, 2, 3, 1, 2, 4, 2, 5, 4])
  });
  assert.equal(s.source.length, 0, "no point is split");
  assert.equal(s.edges.length / 2, 6, "the rim only");
  assert.ok(!edgeSet(s).includes("1-2"));
  assert.ok(Math.abs(Math.abs(normal(s, 1)[0]) - Math.sin(Math.PI / 18)) < 0.02, "half way between");
});

test("each part is shaded once and keeps the result", () => {
  const one = cube();
  const mesh = {
    positions: new Float32Array([...corners, ...corners]),
    indices: new Uint32Array([...one.indices, ...one.indices.map((i) => i + 8)]),
    groups: [{ firstIndex: 0, indexCount: 36, firstVertex: 0, vertexCount: 8 },
      { firstIndex: 36, indexCount: 36, firstVertex: 8, vertexCount: 8 }]
  };
  const s = shade(mesh);
  assert.equal(s.source.length, 32);
  assert.deepEqual(Array.from(s.edgeRanges, (r) => [r.first, r.count]), [[0, 24], [24, 24]]);
  assert.ok(s.index.slice(36).every((v) => (v >= 8 && v < 16) || v >= 32), "the second part's points and copies");
  assert.ok(Array.from(s.source.slice(16)).every((v) => v >= 8 && v < 16));
  const kept = mesh.groups.map((g) => g.shading);
  const again = shade(mesh);
  assert.ok(mesh.groups.every((g, i) => g.shading === kept[i]), "not computed again");
  assert.deepEqual(Array.from(again.index), Array.from(s.index));
});

test("slanted faces are right whatever the number of points", () => {
  // the buffer of the normals grows while split points are added: cubes turned
  // away from the axes, with a few points more so that the count is uneven
  const turn = (x, y, z) => {
    const [ca, sa, cb, sb] = [Math.cos(0.6), Math.sin(0.6), Math.cos(0.7), Math.sin(0.7)];
    const y1 = y * ca - z * sa, z1 = y * sa + z * ca;
    return [x * cb + z1 * sb, y1, -x * sb + z1 * cb];
  };
  for (let cubes = 1; cubes <= 12; cubes++) {
    for (let extra = 0; extra < 8; extra++) {
      const points = [], indices = [];
      for (let k = 0; k < cubes; k++) {
        for (let i = 0; i < 24; i += 3) points.push(...turn(corners[i] + k * 3, corners[i + 1], corners[i + 2]));
        for (const [a, b, c, d] of sides) indices.push(...[a, b, c, a, c, d].map((v) => v + 8 * k));
      }
      for (let e = 0; e < extra; e++) points.push(0, 0, -5);
      const mesh = { positions: new Float32Array(points), indices: new Uint32Array(indices) };
      const s = shade(mesh);
      for (let t = 0; t < indices.length; t += 3) {
        const [a, b, c] = [0, 1, 2].map((k) => Array.from(mesh.positions.subarray(indices[t + k] * 3, indices[t + k] * 3 + 3)));
        const u = b.map((v, i) => v - a[i]), w = c.map((v, i) => v - a[i]);
        const f = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
        const length = Math.hypot(...f);
        for (let k = 0; k < 3; k++) {
          const n = normal(s, s.index[t + k]);
          assert.ok(Math.abs(n[0] * f[0] + n[1] * f[1] + n[2] * f[2]) / length > 0.98, `${cubes} cubes + ${extra}: ${n}`);
        }
      }
    }
  }
});

test("parts are smoothed within the budget, the dense ones last", () => {
  const box = (s) => [0, 0, 0, s, s, s];
  const groups = [
    { indexCount: 3000, count: 1, box: box(1) },    // many triangles, small
    { indexCount: 300, count: 1, box: box(100) },
    { indexCount: 600, count: 5, box: box(10) },
    { indexCount: 300, count: 0, box: box(10) },    // not placed
  ];
  assert.deepEqual(Array.from(smoothingOrder(groups, 2000, 2000)), [1, 2, 0]);
  assert.deepEqual(Array.from(smoothingOrder(groups, 400, 2000)), [1, 2]);
  // one that does not fit leaves room for the ones after it
  assert.deepEqual(Array.from(smoothingOrder(groups, 250, 2000)), [1]);
  assert.deepEqual(Array.from(smoothingOrder(groups, 50, 2000)), []);
  // a kept part costs no computing, but it does count for the graphics card
  groups[0].shading = {};
  assert.deepEqual(Array.from(smoothingOrder(groups, 100, 2000)), [1, 0]);
  assert.deepEqual(Array.from(smoothingOrder(groups, 100, 500)), [1]);
});

test("parts not chosen stay flat", () => {
  const part = (first, key) => ({ firstVertex: first, vertexCount: 8, firstIndex: first / 8 * 36, indexCount: 36, key });
  const points = [], indices = [];
  for (let k = 0; k < 2; k++) {
    for (let i = 0; i < 24; i++) points.push(corners[i]);
    for (const [a, b, c, d] of sides) indices.push(...[a, b, c, a, c, d].map((v) => v + 8 * k));
  }
  const groups = [part(0, "aa"), part(8, "bb")];
  const mesh = { positions: new Float32Array(points), indices: new Uint32Array(indices), groups };
  const s = shade(mesh, [false, true]);
  assert.deepEqual(Array.from(s.index.slice(0, 36)), indices.slice(0, 36));
  assert.ok(s.normals.slice(0, 32).every((v) => v === 0));
  assert.deepEqual(Array.from(s.edgeRanges, (r) => r.count > 0), [false, true]);
  assert.equal(s.source.length, 16);
});

test("faces with their own colour are drawn as pieces of their part", () => {
  const red = [255, 0, 0, 255], none = [1, 2, 3, 0];
  const pieces = colorPieces(10, [{ first: 2, count: 3, color: red }, { first: 7, count: 1, color: none }]);
  assert.deepEqual(Array.from(pieces, (p) => [p.first, p.count, p.color ? p.color[0] : null]),
    [[0, 2, null], [2, 3, 255], [5, 5, null]]);
  assert.deepEqual(Array.from(colorPieces(4, [{ first: 0, count: 4, color: red }]), (p) => [p.first, p.count]), [[0, 4]]);
});

test("the colour of a face does not reach what is drawn after it", () => {
  const base = [0.5, 0.5, 0.5];
  let color = base;
  const drawn = [];
  const gl = {
    bindVertexArray() {}, uniform1f() {}, disableVertexAttribArray() {}, enableVertexAttribArray() {},
    vertexAttrib3f(at, r, g, b) { color = [r, g, b]; },
    drawElements(mode, count, type, offset) { drawn.push([offset / 12, count / 3, color[0]]); },
  };
  // two parts without a colour of their own, a red face in the first
  const red = [255, 0, 0, 255];
  const model = {
    draws: [
      { part: 0, offset: 0, count: 36, pieces: colorPieces(12, [{ first: 2, count: 2, color: red }]) },
      { part: 1, offset: 144, count: 36 },
    ],
  };
  drawParts(gl, {}, model, { pass: "solid", alpha: 1, painted: true, base });
  assert.deepEqual(drawn, [[0, 2, 0.5], [2, 2, 1], [4, 8, 0.5], [12, 12, 0.5]]);
});

test("degenerate triangles make no edges", () => {
  const s = shade({ positions: new Float32Array([0, 0, 0, 1, 0, 0, 2, 0, 0, 0, 1, 0]), indices: new Uint32Array([0, 1, 3, 0, 2, 1]) });
  assert.ok(!edgeSet(s).includes("0-1"));
});

test("the colour table follows the list of parts left out", () => {
  const b = new ArrayBuffer(48 + 36 + 12 + 16 + 4), d = new DataView(b);
  "TCMESH01".split("").forEach((c, i) => d.setUint8(i, c.charCodeAt(0)));
  [3, 3, 1, 16 | 32].forEach((v, i) => d.setUint32(8 + i * 4, v, true));
  [0, 0, 0, 1, 1, 0].forEach((v, i) => d.setFloat32(24 + i * 4, v, true));
  [1, 0].forEach((v, i) => d.setUint32(48 + 36 + i * 4, v, true));
  [0, 1, 2].forEach((v, i) => d.setUint32(84 + i * 4, v, true));
  new Uint8Array(b, 112, 4).set([10, 20, 30, 128]);
  assert.deepEqual(Array.from(parseMesh(b).partColors), [10, 20, 30, 128]);
  assert.equal(parseMesh(b.slice(0, 112)).partColors, null, "cut off: no colours");
});

test("an unknown stored display mode is shaded", () => {
  assert.equal(displayMode("wireframe").id, "wireframe");
  assert.equal(displayMode(null).id, "shaded");
});
