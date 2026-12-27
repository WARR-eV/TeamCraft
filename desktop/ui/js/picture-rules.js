// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – pictures fetched once and kept. No imports and no DOM:
// scripts/desktop-picture-rules.test.mjs tests it with plain Node.js. Used by
// revision.js, bom-lines.js, graph.js, list-thumbs.js and requests.js.

/**
 * `cache[key]` is the promise of a picture. When it fails because the server
 * has none (404), that answer is kept; after any other failure (network,
 * timeout, server restart) the entry is forgotten, so the next drawing asks
 * again instead of showing no picture until the app starts again. `order`
 * (optional) lists the keys for the cache's limit. Returns the promise.
 */
export function forgetLost(cache, key, order) {
  var p = cache[key];
  p.then(null, function (err) {
    if (err && err.status === 404) return;
    if (cache[key] !== p) return; // dropped and fetched again meanwhile
    delete cache[key];
    var i = order ? order.indexOf(key) : -1;
    if (i >= 0) order.splice(i, 1);
  });
  return p;
}
