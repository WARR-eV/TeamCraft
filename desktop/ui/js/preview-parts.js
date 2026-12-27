// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – the part meshes of assembly previews, kept in memory.
// Design views and model states of an assembly mostly place the same parts:
// the app names the parts it has, the server answers with the placements and
// the other parts, and the whole mesh is put together here for the viewer
// (TCMESH02 with keys, src/mesh/instanced.rs). The server plans every request
// for the signed-in user; a part is drawn only where that answer places it.
// No imports, no DOM; tested by scripts/desktop-preview-parts.test.mjs.

/** The most bytes of part meshes and their normals kept. */
var PART_MEMORY = 192 * 1024 * 1024;
/** The most parts named in one request: under 8 KB of header. */
var MOST_NAMED = 440;
var KEYED = 64;
var NEUTRAL = [176, 188, 200];

/** The layout of a TCMESH02 buffer with keys, or null for any other answer. */
function keyedMesh(buffer) {
  if (!buffer || buffer.byteLength < 56) return null;
  if (String.fromCharCode.apply(null, new Uint8Array(buffer, 0, 8)) !== "TCMESH02") return null;
  var dv = new DataView(buffer);
  var vertices = dv.getUint32(8, true), indices = dv.getUint32(12, true), flags = dv.getUint32(20, true);
  var count = dv.getUint32(48, true), occurrences = dv.getUint32(52, true);
  if (!(flags & KEYED)) return null;
  var at = {};
  at.positions = 56 + count * 16 + occurrences * 52;
  at.indices = at.positions + vertices * 12;
  at.colors = at.indices + indices * 4;
  at.rest = Math.ceil((at.colors + (flags & 1 ? vertices * 3 : 0)) / 4) * 4;
  at.keys = buffer.byteLength - count * 8;
  if (at.keys < at.rest) return null;
  var parts = [], usedVertices = 0, usedIndices = 0;
  var bytes = new Uint8Array(buffer);
  for (var p = 0; p < count; p++) {
    var head = 56 + p * 16;
    var part = {
      firstVertex: dv.getUint32(head, true), vertexCount: dv.getUint32(head + 4, true),
      firstIndex: dv.getUint32(head + 8, true), indexCount: dv.getUint32(head + 12, true), key: ""
    };
    // the parts follow one another
    if (part.firstVertex !== usedVertices || part.firstIndex !== usedIndices) return null;
    usedVertices += part.vertexCount;
    usedIndices += part.indexCount;
    for (var k = 0; k < 8; k++) part.key += (256 + bytes[at.keys + p * 8 + k]).toString(16).slice(1);
    parts.push(part);
  }
  if (usedVertices !== vertices || usedIndices !== indices) return null;
  return { flags: flags, count: count, occurrences: occurrences, parts: parts, at: at };
}

/** The mesh of one part of `mesh`: views into the answer. */
function partOf(buffer, mesh, part) {
  var positions = mesh.at.positions + part.firstVertex * 12, indices = mesh.at.indices + part.firstIndex * 4;
  var colors = mesh.at.colors + part.firstVertex * 3;
  var kept = {
    vertexCount: part.vertexCount,
    indexCount: part.indexCount,
    positions: new Uint8Array(buffer, positions, part.vertexCount * 12),
    indices: new Uint8Array(buffer, indices, part.indexCount * 4),
    colors: mesh.flags & 1 ? new Uint8Array(buffer, colors, part.vertexCount * 3) : null,
    view: true
  };
  kept.bytes = kept.positions.length + kept.indices.length + (kept.colors ? kept.colors.length : 0);
  return kept;
}

/** The whole mesh: the answer with every part in its place again. */
function wholeMesh(buffer, mesh, meshes) {
  var vertices = 0, indices = 0;
  meshes.forEach(function (m) { vertices += m.vertexCount; indices += m.indexCount; });
  var coloured = (mesh.flags & 1) !== 0;
  var positionsAt = mesh.at.positions, indicesAt = positionsAt + vertices * 12, colorsAt = indicesAt + indices * 4;
  var restAt = Math.ceil((colorsAt + (coloured ? vertices * 3 : 0)) / 4) * 4;
  var out = new ArrayBuffer(restAt + buffer.byteLength - mesh.at.rest);
  var bytes = new Uint8Array(out), dv = new DataView(out);
  // header and, after the part table, the placements
  bytes.set(new Uint8Array(buffer, 0, 56));
  dv.setUint32(8, vertices, true);
  dv.setUint32(12, indices, true);
  bytes.set(new Uint8Array(buffer, 56 + mesh.count * 16, mesh.occurrences * 52), 56 + mesh.count * 16);
  var vertex = 0, index = 0;
  meshes.forEach(function (m, p) {
    [vertex, m.vertexCount, index, m.indexCount].forEach(function (n, k) { dv.setUint32(56 + p * 16 + k * 4, n, true); });
    bytes.set(m.positions, positionsAt + vertex * 12);
    bytes.set(m.indices, indicesAt + index * 4);
    if (coloured) {
      // a part kept from an uncoloured assembly gets the neutral colour
      if (m.colors) bytes.set(m.colors, colorsAt + vertex * 3);
      else for (var v = vertex; v < vertex + m.vertexCount; v++) bytes.set(NEUTRAL, colorsAt + v * 3);
    }
    vertex += m.vertexCount;
    index += m.indexCount;
  });
  bytes.set(new Uint8Array(buffer, mesh.at.rest), restAt);
  return out;
}

/** A store of part meshes of at most `limit` bytes, the longest unused go first. */
export function partCache(limit) {
  // key → mesh, in the order of use (a Map keeps the order of insertion)
  var kept = new Map(), size = 0;

  function keep(key, mesh) {
    var before = kept.get(key);
    if (before) {
      size -= before.bytes;
      kept.delete(key);
      // the same key: the same mesh, so its normals still fit
      if (before.shading && !mesh.shading) addShading(mesh, before.shading);
    }
    if (mesh.bytes > limit) return;
    kept.set(key, mesh);
    size += mesh.bytes;
    trim();
  }

  // keeps the parts of one answer: the later ones first, as far as they fit,
  // and copies only those out of the answer
  function keepAll(parts, meshes) {
    var room = limit, chosen = [];
    for (var p = meshes.length - 1; p >= 0; p--) {
      if (meshes[p].bytes > room) continue;
      room -= meshes[p].bytes;
      chosen.push(p);
    }
    chosen.reverse().forEach(function (i) { keep(parts[i].key, owned(meshes[i])); });
  }

  function owned(mesh) {
    if (!mesh.view) return mesh;
    return {
      vertexCount: mesh.vertexCount, indexCount: mesh.indexCount, bytes: mesh.bytes,
      positions: mesh.positions.slice(), indices: mesh.indices.slice(),
      colors: mesh.colors ? mesh.colors.slice() : null
    };
  }

  function addShading(mesh, shading) {
    mesh.shading = shading;
    mesh.bytes += shading.index.byteLength + shading.normals.byteLength + shading.source.byteLength + shading.edges.byteLength;
  }

  function trim() {
    var oldest = kept.keys();
    while (size > limit) {
      var first = oldest.next().value;
      size -= kept.get(first).bytes;
      kept.delete(first);
    }
  }

  return {
    /**
     * For one request: `have` names the parts to send along; `complete`
     * makes the whole mesh of the answer (any other answer comes back as it
     * is). The parts named stay available to this request, whatever is
     * dropped meanwhile.
     */
    request: function () {
      // the largest meshes save the most; among them the latest used
      var largest = new Set(Array.from(kept).reverse()
        .sort(function (a, b) { return b[1].bytes - a[1].bytes; })
        .slice(0, MOST_NAMED)
        .map(function (entry) { return entry[0]; }));
      var named = new Map(Array.from(kept).filter(function (entry) { return largest.has(entry[0]); }));
      return {
        have: Array.from(named.keys()),
        complete: function (buffer) {
          var mesh = keyedMesh(buffer);
          if (!mesh) return buffer;
          var missing = false;
          var meshes = mesh.parts.map(function (part) {
            if (part.vertexCount || part.indexCount) return partOf(buffer, mesh, part);
            var had = named.get(part.key);
            if (!had) throw new Error("The server left out a part the app does not have.");
            missing = true;
            return had;
          });
          var whole = missing ? wholeMesh(buffer, mesh, meshes) : buffer;
          keepAll(mesh.parts, meshes);
          return whole;
        }
      };
    },
    /** The viewer's normals of the kept parts (options.shading of mount). */
    shading: {
      get: function (key) { var mesh = kept.get(key); return mesh && mesh.shading; },
      set: function (key, shading) {
        var mesh = kept.get(key);
        if (!mesh || mesh.shading) return;
        size -= mesh.bytes;
        addShading(mesh, shading);
        size += mesh.bytes;
        trim();
      }
    },
    clear: function () { kept.clear(); size = 0; },
    size: function () { return size; }
  };
}

/** The parts kept by this window. */
export var previewParts = partCache(PART_MEMORY);
