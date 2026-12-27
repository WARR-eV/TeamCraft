// SPDX-License-Identifier: MPL-2.0
// The part meshes the desktop app keeps between assembly previews:
// node scripts/desktop-preview-parts.test.mjs
import assert from "node:assert/strict";
import test from "node:test";
import { partCache } from "../desktop/ui/js/preview-parts.js";

/**
 * A TCMESH02 as src/mesh/instanced.rs writes it. `parts`: { key, triangles,
 * colour, left (out, because the client has it) }; one triangle = 3 vertices.
 */
function mesh(parts, { coloured = false, occurrences = parts.length, leftOut = null } = {}) {
  const sent = parts.map((p) => (p.left ? 0 : p.triangles * 3));
  const vertices = sent.reduce((a, b) => a + b, 0);
  const positions = 56 + parts.length * 16 + occurrences * 52;
  const colorsAt = positions + vertices * 16;
  const rest = Math.ceil((colorsAt + (coloured ? vertices * 3 : 0)) / 4) * 4;
  const out = new ArrayBuffer(rest + (leftOut ? 16 : 0) + parts.length * 8);
  const dv = new DataView(out), bytes = new Uint8Array(out);
  bytes.set([..."TCMESH02"].map((c) => c.charCodeAt(0)));
  [vertices, vertices, parts.length, 64 | (coloured ? 1 : 0) | (leftOut ? 16 : 0)].forEach((n, i) => dv.setUint32(8 + i * 4, n, true));
  dv.setUint32(48, parts.length, true);
  dv.setUint32(52, occurrences, true);
  for (let n = 0; n < occurrences; n++) dv.setFloat32(56 + parts.length * 16 + n * 52 + 40, n + 0.5, true);
  let first = 0;
  parts.forEach((p, i) => {
    [first, sent[i], first, sent[i]].forEach((n, k) => dv.setUint32(56 + i * 16 + k * 4, n, true));
    for (let v = 0; v < sent[i]; v++) {
      for (let a = 0; a < 3; a++) dv.setFloat32(positions + (first + v) * 12 + a * 4, p.key * 1000 + v * 3 + a, true);
      // indices count from the part's first vertex
      dv.setUint32(positions + vertices * 12 + (first + v) * 4, v, true);
      if (coloured) bytes.set(p.colour || [176, 188, 200], colorsAt + (first + v) * 3);
    }
    first += sent[i];
    bytes[out.byteLength - (parts.length - i) * 8 + 7] = p.key;
  });
  if (leftOut) leftOut.forEach((n, i) => dv.setUint32(rest + i * 4, n, true));
  return out;
}

const key = (n) => n.toString(16).padStart(16, "0");
const same = (a, b) => assert.deepEqual(new Uint8Array(a), new Uint8Array(b));

test("the parts named are put back: the whole mesh is as the server would send it", () => {
  const cache = partCache(1e6);
  const a = { key: 1, triangles: 2, colour: [9, 8, 7] }, b = { key: 2, triangles: 1 }, c = { key: 3, triangles: 3 };
  const first = cache.request();
  assert.deepEqual(first.have, []);
  const whole = mesh([a, b], { coloured: true });
  assert.equal(first.complete(whole), whole, "nothing left out: not copied");

  const next = cache.request();
  assert.deepEqual(next.have, [key(1), key(2)]);
  // another view: other order, other placements, one new part
  const options = { coloured: true, occurrences: 5, leftOut: [5, 0, 1, 0] };
  const got = next.complete(mesh([{ ...b, left: true }, c, { ...a, left: true }], options));
  same(got, mesh([b, c, a], options));
});

test("a part kept without colours is neutral in a coloured assembly", () => {
  const cache = partCache(1e6);
  const plain = { key: 1, triangles: 1 }, red = { key: 2, triangles: 1, colour: [255, 0, 0] };
  cache.request().complete(mesh([plain]));
  const got = cache.request().complete(mesh([{ ...plain, left: true }, red], { coloured: true }));
  same(got, mesh([plain, red], { coloured: true }));
});

test("all parts left out, and other answers as they are", () => {
  const cache = partCache(1e6);
  const a = { key: 1, triangles: 1 };
  cache.request().complete(mesh([a]));
  same(cache.request().complete(mesh([{ ...a, left: true }])), mesh([a]));
  const other = new TextEncoder().encode("TCMESH01".padEnd(60, " ")).buffer;
  assert.equal(cache.request().complete(other), other);
  assert.throws(() => cache.request().complete(mesh([{ key: 9, triangles: 1, left: true }])), /does not have/);
});

test("the memory is bounded; a running request keeps what it named", () => {
  // one triangle: 36 bytes of points, 12 of indices
  const cache = partCache(100);
  const part = (n) => ({ key: n, triangles: 1 });
  cache.request().complete(mesh([part(1), part(2)]));
  const running = cache.request();
  cache.request().complete(mesh([part(3)]));
  assert.equal(cache.size(), 96);
  assert.deepEqual(cache.request().have, [key(2), key(3)], "the longest unused went");
  same(running.complete(mesh([{ ...part(1), left: true }])), mesh([part(1)]));
  cache.request().complete(mesh([{ key: 4, triangles: 3 }]));
  assert.ok(!cache.request().have.includes(key(4)), "larger than the whole store: not kept");
  cache.clear();
  assert.equal(cache.size(), 0);
  assert.deepEqual(cache.request().have, []);
});

test("the viewer's normals are kept with their part and count as memory", () => {
  const cache = partCache(150);
  const part = (n) => ({ key: n, triangles: 1 });
  const shading = { index: new Uint32Array(3), normals: new Int16Array(12), source: new Uint32Array(0), edges: new Uint32Array(0) };
  cache.request().complete(mesh([part(1), part(2)]));
  cache.shading.set(key(2), shading);
  cache.shading.set(key(9), shading);
  assert.equal(cache.shading.get(key(2)), shading);
  assert.equal(cache.shading.get(key(9)), undefined);
  assert.equal(cache.size(), 48 + 48 + 36);
  // sent again in full: the normals stay
  cache.request().complete(mesh([part(2)]));
  assert.equal(cache.shading.get(key(2)), shading);
  // over the limit: the longest unused part goes
  cache.shading.set(key(1), shading);
  assert.equal(cache.size(), 84);
  assert.equal(cache.shading.get(key(1)), undefined);
  assert.equal(cache.shading.get(key(2)), shading);
});
