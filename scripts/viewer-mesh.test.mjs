// SPDX-License-Identifier: MPL-2.0
// Unit tests of TeamCraftViewer.checkMesh (shared/js/viewer.js): an empty,
// cut-off or invalid TCMESH01 model is an error message, never a silently
// empty canvas (#290). Plain Node.js, no packages; run by the CI job `ui`:
//
//   node scripts/viewer-mesh.test.mjs
//
// viewer.js is a classic script that sets window.TeamCraftViewer; it runs
// here in a sandbox without a page (no #viewer-canvas, so it mounts nothing).
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

const file = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../shared/js/viewer.js");
// typed arrays of this realm, so that results compare with deepEqual
const sandbox = {
  window: {}, document: { getElementById: () => null },
  ArrayBuffer, DataView, Float32Array, Uint32Array, Uint8Array
};
vm.runInNewContext(fs.readFileSync(file, "utf8"), sandbox, { filename: file });
const { checkMesh, leftOutNote, parseMesh, rayHit, stlBytes, stlExportBlocker, triangleCount } = sandbox.window.TeamCraftViewer;

/** A TCMESH01 buffer as Mesh::encode writes it (positions, indices, colours). */
function mesh({ vertices = 3, indices = 3, flags = 0, bounds = [0, 0, 0, 1, 1, 0], magic = "TCMESH01", cut = 0 } = {}) {
  const size = 48 + vertices * 12 + indices * 4 + (flags & 1 ? vertices * 3 : 0);
  const buffer = new ArrayBuffer(Math.max(0, size - cut));
  const bytes = new Uint8Array(buffer);
  for (let i = 0; i < 8 && i < bytes.length; i++) bytes[i] = magic.charCodeAt(i);
  if (buffer.byteLength >= 48) {
    const dv = new DataView(buffer);
    dv.setUint32(8, vertices, true);
    dv.setUint32(12, indices, true);
    dv.setUint32(16, 1, true);
    dv.setUint32(20, flags, true);
    bounds.forEach((v, i) => dv.setFloat32(24 + i * 4, v, true));
  }
  return buffer;
}

let n = 0;
function test(name, fn) { fn(); n++; console.log("ok - " + name); }

test("a triangle and a point cloud are fine", () => {
  assert.equal(checkMesh(mesh()), null);
  assert.equal(checkMesh(mesh({ vertices: 5, indices: 0 })), null, "points have no indices");
  assert.equal(checkMesh(mesh({ flags: 1 })), null, "with vertex colours");
});

test("anything that is no TCMESH01 model says so", () => {
  assert.match(checkMesh(mesh({ magic: "NOTAMESH" })), /no 3D model/);
  assert.match(checkMesh(new ArrayBuffer(10)), /no 3D model/);
  assert.match(checkMesh(null), /no 3D model/);
});

test("an empty model is named, not drawn as nothing", () => {
  assert.match(checkMesh(mesh({ vertices: 0, indices: 0 })), /empty/);
});

test("a cut-off download and an incomplete triangle are errors", () => {
  assert.match(checkMesh(mesh({ cut: 4 })), /cut off/);
  assert.match(checkMesh(mesh({ flags: 1, cut: 1 })), /cut off/, "the colours count");
  assert.match(checkMesh(mesh({ indices: 4 })), /incomplete triangle/);
});

test("NaN or infinite bounds (a black canvas otherwise) are errors", () => {
  assert.match(checkMesh(mesh({ bounds: [0, 0, 0, NaN, 1, 1] })), /invalid coordinates/);
  assert.match(checkMesh(mesh({ bounds: [-Infinity, 0, 0, 1, 1, 1] })), /invalid coordinates/);
});

test("an assembly preview says which parts it does not show", () => {
  const note = (tooLarge, failed) => leftOutNote({ total: 20, tooLarge, failed }, String);
  assert.equal(leftOutNote(null, String), "");
  assert.equal(note(3, 0), "17 of 20 parts shown – the assembly is too large for the preview.");
  assert.equal(note(0, 1), "1 part could not be converted.");
  assert.equal(note(3, 2),
    "15 of 20 parts shown – the assembly is too large for the preview. 2 parts could not be converted.");
  assert.equal(leftOutNote({ total: 20, tooLarge: 0, failed: 0, otherState: 1 }, String),
    "1 component may be shown in another model state.");
});

// one triangle (0,0,0) (1,0,0) (0,1,0), placed as `records` say
function assembly(records) {
  const buffer = new ArrayBuffer(56 + 16 + records.length * 52 + 36 + 12);
  const bytes = new Uint8Array(buffer), dv = new DataView(buffer);
  for (let i = 0; i < 8; i++) bytes[i] = "TCMESH02".charCodeAt(i);
  [3, 3, records.length, 0].forEach((v, i) => dv.setUint32(8 + i * 4, v, true));
  [1, records.length].forEach((v, i) => dv.setUint32(48 + i * 4, v, true));
  [0, 3, 0, 3].forEach((v, i) => dv.setUint32(56 + i * 4, v, true));
  let at = 72;
  for (const { part = 0, m } of records) {
    dv.setUint32(at, part, true);
    m.forEach((v, i) => dv.setFloat32(at + 4 + i * 4, v, true));
    at += 52;
  }
  [0, 0, 0, 1, 0, 0, 0, 1, 0].forEach((v, i) => dv.setFloat32(at + i * 4, v, true));
  [0, 1, 2].forEach((v, i) => dv.setUint32(at + 36 + i * 4, v, true));
  return buffer;
}

const same = [1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0];
const turned = [0, 1, 0, -1, 0, 0, 0, 0, 1, 10, 0, 0]; // a quarter turn about z, moved
const mirrored = [-1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 5];

// corners and normal z of every triangle of a binary STL
function stl(buffer) {
  const dv = new DataView(buffer);
  return Array.from({ length: dv.getUint32(80, true) }, (_, t) => {
    const at = 84 + t * 50;
    const f = (i) => dv.getFloat32(at + i * 4, true) + 0;
    return { nz: f(2), corners: [0, 1, 2].map((v) => [f(3 + v * 3), f(4 + v * 3), f(5 + v * 3)]) };
  });
}

test("an assembly draws every occurrence of its parts", () => {
  const model = parseMesh(assembly([{ m: same }, { m: turned }]));
  assert.equal(triangleCount(model), 2);
  assert.equal(model.groups[0].count, 2);
  assert.throws(() => parseMesh(assembly([{ part: 1, m: same }])), /damaged/);
  assert.match(checkMesh(assembly([{ m: same }]).slice(0, 100)), /cut off/);
});

test("its STL is written out, mirrored occurrences turned outwards", () => {
  const triangles = stl(stlBytes(parseMesh(assembly([{ m: same }, { m: turned }, { m: mirrored }]))));
  assert.deepEqual(triangles[1].corners, [[10, 0, 0], [10, 1, 0], [9, 0, 0]]);
  assert.deepEqual(triangles[2].corners, [[0, 0, 5], [0, 1, 5], [-1, 0, 5]]);
  assert.deepEqual(triangles.map((t) => t.nz), [1, 1, 1]);
});

test("measuring hits the placed occurrence, the nearest one, behind the section not at all", () => {
  const model = parseMesh(assembly([{ m: same }, { m: turned }, { m: mirrored }]));
  const down = (x, y, plane) => rayHit(model, [x, y, 20], [0, 0, -1], plane);
  assert.deepEqual(Array.from(down(9.75, 0.25, null)), [9.75, 0.25, 0]);
  assert.deepEqual(Array.from(down(-0.25, 0.25, null)), [-0.25, 0.25, 5]);
  assert.equal(down(-0.25, 0.25, [0, 0, 1, 4]), null);
  assert.equal(down(5, 5, null), null);
});

test("the faces a mesh brings are read, a table that does not fit is left out", () => {
  const withFaces = (counts) => {
    const plain = new Uint8Array(mesh({ flags: 256 })), bytes = new Uint8Array(plain.length + 4 + counts.length * 4);
    bytes.set(plain);
    const dv = new DataView(bytes.buffer);
    dv.setUint32(plain.length, counts.length, true);
    counts.forEach((c, i) => dv.setUint32(plain.length + 4 + i * 4, c, true));
    return parseMesh(bytes.buffer).faceRanges;
  };
  assert.deepEqual(JSON.parse(JSON.stringify(withFaces([0, 1]))), [[[0, 0], [0, 1]]]);
  assert.deepEqual(Array.from(withFaces([2])), [null], "more triangles than the part has");
  assert.deepEqual(Array.from(withFaces([])), [null], "no boundaries known");
});

test("a hit names its triangle and occurrence, a miss nothing", () => {
  const one = parseMesh(mesh());
  one.positions.set([0, 0, 0, 1, 0, 0, 0, 1, 0]);
  one.indices.set([0, 1, 2]);
  const at = {};
  assert.ok(rayHit(one, [0.2, 0.2, 9], [0, 0, -1], null, at));
  assert.equal(at.triangle, 0);
  assert.ok(!at.m, "a part is not placed");
  const placed = parseMesh(assembly([{ m: same }, { m: turned }]));
  const there = {};
  assert.ok(rayHit(placed, [9.75, 0.25, 20], [0, 0, -1], null, there));
  assert.equal(there.triangle, 0, "of the shared part");
  assert.ok(there.m);
  const none = {};
  assert.equal(rayHit(placed, [5, 5, 20], [0, 0, -1], null, none), null);
  assert.deepEqual(none, {});
});

test("too many triangles for one STL file are refused", () => {
  const model = parseMesh(assembly([{ m: same }]));
  model.groups[0].count = 15000001;
  assert.match(stlExportBlocker(model), /too many triangles/);
});

console.log(n + " tests passed");

test("the key of each part is read from the end of a keyed assembly", () => {
  const plain = new Uint8Array(assembly([{ m: same }]));
  assert.equal(parseMesh(plain.buffer).groups[0].key, undefined);
  const keyed = new Uint8Array(plain.length + 8);
  keyed.set(plain);
  keyed.set([0, 1, 2, 3, 250, 251, 252, 255], plain.length);
  new DataView(keyed.buffer).setUint32(20, 64, true);
  assert.equal(parseMesh(keyed.buffer).groups[0].key, "00010203fafbfcff");
});
