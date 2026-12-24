// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – Assembly graph: a navigable reference/BOM graph of a
// revision. The focused item sits in the middle, its BOM children and
// references below, the assemblies that use it above. Node size encodes
// structural complexity (its own BOM child count), node colour the lifecycle
// state. Every node is clickable and takes the tab to that item: an assembly
// shows its own graph, anything else its overview, the centre the overview of
// the tab's item – with a back control that stays in the same place and leads
// back the way one came.
//
// Pure vanilla: the edges are SVG, the node cards an HTML layer stacked above
// it that gets the same view transform (zoom and pan move both together).
// The cards are deliberately not SVG foreignObjects: WebKit (WKWebView on
// macOS, WebKitGTK on Linux) does not apply ancestor SVG transforms to the
// HTML inside a foreignObject, so every card ended up at the origin. No
// external engine (the project ships no downloaded engines and the desktop UI
// has no build step).

import { api, enc, errorText, h, invoke, toast } from "./core.js";
import { componentsPath, graphAloneText, graphAssemblies, graphMissingText, graphSkippedText, hiddenMark, neighbours, nodeTags, placedChoice } from "./graph-rules.js";
import { fmtNum, label } from "/static/shared/js/format.js";
import { typeIcon } from "./navigator.js";
import { fetchRevision } from "./revision.js";
import { findTab, openTab, renderActive, retargetTab } from "./tabs.js";
import { forgetLost } from "./picture-rules.js";

var SVG_NS = "http://www.w3.org/2000/svg";

// Per item:code, the cheap facts a node needs (type, complexity, a thumbnail
// file). Shared by every graph so they are not fetched again on each hop.
var nodeInfo = {};
// Blob URLs of node thumbnails, by file SHA-256 (same bytes → one request).
// Bounded: beyond THUMB_CACHE_MAX the least recently used URL is revoked, so
// a long session of re-centring does not keep every preview alive.
var thumbUrls = {};
var thumbOrder = [];
var THUMB_CACHE_MAX = 200;
// Above this many neighbours only the first ENRICH_MAX are fetched one by one
// (each costs a full revision request); the rest keep their basic card.
var ENRICH_MAX = 48;
// Up to this many nodes per side sit on an arc; more are laid out in rows.
var ARC_MAX = 8;

// the modifier that opens a node in a tab of its own, as browsers do
var NEW_TAB_KEY = /Mac/.test(navigator.platform) ? "⌘" : "Ctrl";

function key(number, code) { return number + ":" + (code || ""); }

function svg(name, attrs) {
  var el = document.createElementNS(SVG_NS, name);
  if (attrs) Object.keys(attrs).forEach(function (k) { el.setAttribute(k, String(attrs[k])); });
  return el;
}

function clamp(v, lo, hi) { return v < lo ? lo : v > hi ? hi : v; }

// -------------------------------------------------------------------------
// Data: the centre and its neighbours, normalised from a revision's payload
// and the item's where-used list (graph-rules.js neighbours).
// -------------------------------------------------------------------------

/** Lazily fetches each neighbour's type, complexity (its own BOM child count)
 *  and a preview file, then calls back so the node can grow and show its image.
 *  Bounded concurrency; results are cached across re-centres. */
function enrich(nodes, onUpdate, isLive) {
  var queue = nodes.filter(function (n) {
    var info = nodeInfo[key(n.number, n.code)];
    if (info) { Object.assign(n, info); return false; }
    return true;
  });
  var skipped = Math.max(0, queue.length - ENRICH_MAX);
  queue = queue.slice(0, ENRICH_MAX);
  onUpdate(); // paint what the cache already had (coalesced by the caller)
  var i = 0, running = 0;
  function pump() {
    while (running < 5 && i < queue.length && isLive()) {
      var n = queue[i++]; running++;
      fetchOne(n).then(function () { running--; if (isLive()) { onUpdate(n); pump(); } });
    }
  }
  function fetchOne(n) {
    return api("GET", "/items/" + enc(n.number) + "/revisions/" + enc(n.code)).then(function (r) {
      var thumbFile = (r.files || []).filter(function (f) { return f.format_info && f.format_info.thumbnail; })[0];
      var info = {
        type: n.type || r.revision.item_type,
        complexity: (r.bom || []).length,
        fileName: thumbFile ? thumbFile.filename : ((r.files || [])[0] ? r.files[0].filename : null),
        thumbId: thumbFile ? thumbFile.id : null,
        thumbSha: thumbFile ? thumbFile.sha256 : null
      };
      nodeInfo[key(n.number, n.code)] = info;
      Object.assign(n, info);
    }, function () { /* restricted or gone: leave the node as-is */ });
  }
  pump();
  return skipped;
}

// -------------------------------------------------------------------------
// Layout: the centre at the origin, "down" neighbours in the lower arc,
// "up" neighbours in the upper arc. Radius grows with the count so cards do
// not overlap; the rest is handled by zoom and pan.
// -------------------------------------------------------------------------

function nodeSize(complexity, isCenter) {
  var s = clamp(78 + 15 * Math.sqrt(complexity || 0), 78, 150);
  return isCenter ? Math.max(s, 124) : s;
}

function placeArc(list, a0, a1, minRadius) {
  var n = list.length;
  if (!n) return;
  var span = a1 - a0;
  var biggest = list.reduce(function (m, x) { return Math.max(m, x.size); }, 60);
  // enough radius that the gap between neighbours clears the widest card
  var perGap = n > 1 ? span / (n - 1) : span;
  var byGap = n > 1 ? (biggest * 1.3 + tagRoom(list)) / perGap : 0;
  var r = Math.max(minRadius, byGap);
  list.forEach(function (x, idx) {
    var a = n === 1 ? (a0 + a1) / 2 : a0 + perGap * idx;
    x.x = Math.cos(a) * r;
    x.y = Math.sin(a) * r;
  });
}

/** Room for the names above the cards of a list (nodeTags). */
var TAG_HEIGHT = 15;
function tagRoom(list) {
  return TAG_HEIGHT * list.reduce(function (m, n) { return Math.max(m, nodeTags(n).length); }, 0);
}

/** Many neighbours: centred rows stacked away from the centre (sign +1 =
 *  below, -1 = above), so the scene grows with √n instead of n. */
function placeRows(list, sign, minRadius) {
  var n = list.length;
  var biggest = list.reduce(function (m, x) { return Math.max(m, x.size); }, 60);
  var cell = biggest * 1.2, line = cell + tagRoom(list);
  var cols = Math.max(ARC_MAX, Math.ceil(Math.sqrt(n * 2.5)));
  list.forEach(function (x, idx) {
    var row = Math.floor(idx / cols), col = idx % cols;
    var inRow = Math.min(cols, n - row * cols);
    x.x = (col - (inRow - 1) / 2) * cell;
    x.y = sign * (minRadius + biggest / 2 + row * line);
  });
}

function layout(center, nodes) {
  // screen angles: 0 = right, +90° = down. Down arc ≈ straight down, up arc ≈ straight up.
  var rad = Math.PI / 180;
  var down = nodes.filter(function (n) { return n.dir === "down"; });
  var up = nodes.filter(function (n) { return n.dir === "up"; });
  var minR = center.size / 2 + 90;
  var minDown = minR + tagRoom(down), minUp = minR + tagRoom([center]);
  if (down.length > ARC_MAX) placeRows(down, 1, minDown); else placeArc(down, 35 * rad, 145 * rad, minDown);
  if (up.length > ARC_MAX) placeRows(up, -1, minUp); else placeArc(up, 215 * rad, 325 * rad, minUp);
  center.x = 0; center.y = 0;
}

// -------------------------------------------------------------------------
// Rendering
// -------------------------------------------------------------------------

function thumbInto(img, sha, id) {
  if (!sha || !id) return;
  var p = thumbUrls[sha];
  if (p) thumbOrder.splice(thumbOrder.indexOf(sha), 1);
  else {
    p = thumbUrls[sha] = invoke("file_bytes", { kind: "thumbnail", id: id })
      .then(function (bytes) { return URL.createObjectURL(new Blob([bytes])); });
    forgetLost(thumbUrls, sha, thumbOrder);
    while (thumbOrder.length >= THUMB_CACHE_MAX) {
      var old = thumbOrder.shift();
      thumbUrls[old].then(function (u) { URL.revokeObjectURL(u); }, function () {});
      delete thumbUrls[old];
    }
  }
  thumbOrder.push(sha);
  p.then(function (u) { img.src = u; img.classList.remove("hidden"); }, function () { /* no image */ });
}

/** A small line icon, 24 × 24 units: "view" an eye, "hidden" the eye crossed
 *  out, "state" stacked layers. */
var ICONS = {
  view: ["M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7S2 12 2 12z", "M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6z"],
  state: ["M12 3l9 5-9 5-9-5z", "M3 13l9 5 9-5"]
};
ICONS.hidden = ICONS.view.concat(["M4 3l16 18"]);
function icon(name) {
  var el = svg("svg", { viewBox: "0 0 24 24", class: "g-icon", "aria-hidden": "true" });
  ICONS[name].forEach(function (d) { el.appendChild(svg("path", { d: d })); });
  return el;
}

/** The names above a card: the model state and the design view it is shown
 *  in, unless they are the primary ones. Long names are cut, the title has
 *  them whole. Null when there is nothing to name. */
function tagRow(n) {
  var tags = nodeTags(n);
  if (!tags.length) return null;
  return h("div.g-tags", null, tags.map(function (t) {
    return h("span.g-tag", { title: t.what + ": " + t.name }, [icon(t.kind), h("span", { text: t.name })]);
  }));
}

/** Puts a node's card and the names above it into its holder. */
function fillCard(holder, n, isCenter, onOpen) {
  var card = nodeCard(n, isCenter, onOpen);
  var tags = tagRow(n);
  holder.textContent = "";
  holder.appendChild(card);
  if (tags) holder.appendChild(tags);
  return card;
}

/** The HTML card of one node (in the cards layer). */
function nodeCard(n, isCenter, onOpen) {
  var cls = "g-node state-" + (n.state || "unknown") + " type-" + (n.type || "unknown") + (isCenter ? " is-center" : "") +
    (n.busy ? " is-busy" : "");
  var thumb = h("div.g-thumb");
  if (n.thumbId) {
    var img = h("img.g-img.hidden", { alt: "", draggable: "false" });
    thumbInto(img, n.thumbSha, n.thumbId);
    thumb.appendChild(img);
  }
  thumb.appendChild(h("span.g-glyph", { text: typeIcon(n.type) })); // fallback / sits behind the image
  var caption = n.placedFile || n.fileName || (n.number + (n.code ? "/" + n.code : ""));
  var badges = [];
  var mark = hiddenMark(n);
  if (mark) badges.push(h("span.g-badge.g-hidden", { title: mark.text, role: "img", "aria-label": mark.text }, [icon("hidden"), mark.short || null]));
  if (n.complexity) badges.push(h("span.g-badge", { title: n.complexity + " BOM children" }, "⚙ " + n.complexity));
  // a component of the assembly shown needs no mark: its line is dashed
  if (n.rel === "reference" && !n.fileId) badges.push(h("span.g-badge.g-ref", { title: "Reference, not a BOM child" }, "ref"));
  if (n.dir === "up") badges.push(h("span.g-badge.g-up", { title: n.via ? "Its file references this (" + n.via + ")" :
    n.inBom ? "Has this item in its BOM" : "Uses this item" }, "uses"));
  var card = h("div." + cls.split(" ").join("."), {
    role: "button", tabindex: "0",
    title: n.number + (n.code ? "/" + n.code : "") + " · " + (n.name || "") + "\n" +
      nodeTags(n).map(function (t) { return t.what + ": " + t.name + "\n"; }).join("") + (mark ? mark.text + "\n" : "") +
      (n.rel === "reference" && n.fileId ? "Not in the BOM\n" : "") +
      (isCenter ? "Open the overview" : (n.type === "assembly" ? "Go to its graph" : "Go to its overview") +
        " (" + NEW_TAB_KEY + "+click: in a tab of its own)"),
    on: {
      click: function (e) { e.stopPropagation(); onOpen(n, e); },
      keydown: function (e) { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); onOpen(n, e); } }
    }
  }, [
    thumb,
    h("div.g-cap", null, [
      h("span.g-name", { text: caption, title: caption }),
      h("span.g-sub", null, [h("span.g-dot"), h("span.g-num", { text: (n.number || "") + (n.code ? "/" + n.code : "") })])
    ]),
    badges.length ? h("div.g-badges", null, badges) : null,
    quantityChip(n)
  ]);
  return card;
}

/** "×4" in the top-left corner of a child: how many instances of it the
 *  centre assembly contains (in the model state shown, otherwise summed over
 *  its BOM lines), also for ×1, so every child reads the same. Null for other
 *  references, users and the centre itself. */
function quantityChip(n) {
  if (n.qty == null) return null;
  var q = Math.round(n.qty * 1e4) / 1e4; // units like m or kg keep their decimals
  var text = fmtNum(n.qty, 4);
  return h("span.g-qty", { title: text + (q === 1 ? " instance" : " instances") + " in this assembly", "aria-label": "Quantity " + text }, "×" + text);
}

/** Draws the whole scene into the pane and wires zoom/pan. */
function draw(pane, center, nodes, onOpen) {
  var root = svg("svg", { class: "g-svg" });
  var defs = svg("defs");
  ["bom", "reference", "used-by"].forEach(function (rel) {
    var m = svg("marker", { id: "g-arrow-" + rel, viewBox: "0 0 8 8", refX: 7, refY: 4,
      markerWidth: 7, markerHeight: 7, orient: "auto-start-reverse" });
    m.appendChild(svg("path", { d: "M0 0 L8 4 L0 8 z", class: "g-arrow g-arrow-" + rel }));
    defs.appendChild(m);
  });
  root.appendChild(defs);
  var view = svg("g", { class: "g-view" });
  root.appendChild(view);
  var edges = svg("g", { class: "g-edges" });
  view.appendChild(edges);
  // the cards: an HTML layer in scene coordinates, transformed like `view`
  var layer = h("div.g-cards-layer");

  function cardNode(n, isCenter) {
    // right-click menu (item-menu.js, #417) on cards of an openable revision
    var holder = h("div.g-card", n.number && n.code ? { "data-item": n.number, "data-rev": n.code } : null);
    placeCard(holder, n);
    fillCard(holder, n, isCenter, onOpen);
    layer.appendChild(holder);
    n._card = holder;
  }

  function edge(n) {
    var up = n.dir === "up";
    var from = up ? n : center, to = up ? center : n;
    var line = svg("line", { x1: from.x, y1: from.y, x2: to.x, y2: to.y,
      class: "g-edge g-edge-" + n.rel, "marker-end": "url(#g-arrow-" + n.rel + ")" });
    edges.appendChild(line);
    n._edge = line;
  }

  nodes.forEach(edge);
  nodes.forEach(function (n) { cardNode(n, false); });
  cardNode(center, true);

  pane.appendChild(root);
  pane.appendChild(layer);

  // ---- zoom (mouse-centred) and pan ----
  var tf = { k: 1, x: 0, y: 0 };
  // once the user zooms or pans, late enrichment must not yank the view back;
  // a double-click on the background fits again on request.
  var userMoved = false;
  // the SVG group and the cards layer always get the same transform
  function apply() {
    view.setAttribute("transform", "translate(" + tf.x + "," + tf.y + ") scale(" + tf.k + ")");
    layer.style.transform = "translate(" + tf.x + "px, " + tf.y + "px) scale(" + tf.k + ")";
  }

  function fit() {
    var all = nodes.concat([center]);
    var minX = 0, minY = 0, maxX = 0, maxY = 0;
    all.forEach(function (n) {
      minX = Math.min(minX, n.x - n.size / 2); maxX = Math.max(maxX, n.x + n.size / 2);
      minY = Math.min(minY, n.y - n.size / 2 - tagRoom([n])); maxY = Math.max(maxY, n.y + n.size / 2);
    });
    var pad = 40;
    var w = pane.clientWidth || 800, hgt = pane.clientHeight || 600;
    var bw = (maxX - minX) + pad * 2, bh = (maxY - minY) + pad * 2;
    tf.k = clamp(Math.min(w / bw, hgt / bh), 0.25, 1.4);
    tf.x = w / 2 - ((minX + maxX) / 2) * tf.k;
    tf.y = hgt / 2 - ((minY + maxY) / 2) * tf.k;
    apply();
  }

  // The listeners sit on the pane, so they see events on the SVG, on the
  // empty layer (it lets them through) and on the cards (they bubble).
  pane.addEventListener("wheel", function (e) {
    e.preventDefault();
    // the SVG box: the scene origin of both the SVG and the cards layer
    // (inside the pane's border)
    var rect = root.getBoundingClientRect();
    var cx = e.clientX - rect.left, cy = e.clientY - rect.top;
    userMoved = true;
    var factor = Math.exp(-e.deltaY * 0.0015);
    var k2 = clamp(tf.k * factor, 0.25, 3.5);
    factor = k2 / tf.k;
    // keep the point under the cursor fixed
    tf.x = cx - (cx - tf.x) * factor;
    tf.y = cy - (cy - tf.y) * factor;
    tf.k = k2;
    apply();
  }, { passive: false });

  // Pan from anywhere, also from a card: a press that moves more than a few
  // pixels pans the graph and swallows the click that follows; a press that
  // stays put is a click and opens the card. The browser's own image drag
  // and text selection never start (mousedown/dragstart are cancelled, the
  // cards are user-select: none).
  var drag = null, swallowClick = false;
  var CLICK_SLOP = 4;
  pane.addEventListener("pointerdown", function (e) {
    if (e.button !== undefined && e.button !== 0) return;
    drag = { id: e.pointerId, x: e.clientX, y: e.clientY, ox: tf.x, oy: tf.y, moved: false };
    swallowClick = false;
  });
  pane.addEventListener("pointermove", function (e) {
    if (!drag || e.pointerId !== drag.id) return;
    var dx = e.clientX - drag.x, dy = e.clientY - drag.y;
    if (!drag.moved) {
      if (Math.hypot(dx, dy) < CLICK_SLOP) return;
      drag.moved = true;
      // capture only once it is a drag, so a plain click still reaches the card
      try { pane.setPointerCapture(e.pointerId); } catch (err) { /* pointer already gone */ }
      root.classList.add("grabbing"); pane.classList.add("grabbing");
    }
    userMoved = true;
    tf.x = drag.ox + dx; tf.y = drag.oy + dy; apply();
  });
  function endDrag() {
    if (drag && drag.moved) swallowClick = true;
    drag = null; root.classList.remove("grabbing"); pane.classList.remove("grabbing");
  }
  pane.addEventListener("pointerup", endDrag);
  pane.addEventListener("pointercancel", function () { endDrag(); swallowClick = false; });
  // the click after a drag must not open or re-centre (capture phase: before the card sees it)
  pane.addEventListener("click", function (e) {
    if (!swallowClick) return;
    swallowClick = false;
    e.stopPropagation(); e.preventDefault();
  }, true);
  // no native image drag, no text selection when pressing on the graph
  pane.addEventListener("mousedown", function (e) { if (e.button === 0) e.preventDefault(); });
  pane.addEventListener("dragstart", function (e) { e.preventDefault(); });
  pane.addEventListener("dblclick", function (e) {
    if (e.target.closest(".g-node")) return;
    userMoved = false; fit();
  });

  // fit once the pane has a size (it was just inserted)
  requestAnimationFrame(fit);
  return { refit: function () { if (!userMoved) fit(); } };
}

// -------------------------------------------------------------------------
// Navigation. A click on a node points the tab at that item (tabs.js
// retargetTab): the tab strip, the header and the toolbar are the item's, an
// assembly shows its graph and anything else its overview. The tab remembers
// where it came from (tab.trail), so one back control in one fixed place
// leads back step by step. The centre is the tab's own item: a click on it
// opens its overview and is no step.
// -------------------------------------------------------------------------

/** Steps a tab remembers at most; older ones are dropped. */
var TRAIL_MAX = 50;

// the key openRevision() (revision.js) gives a revision tab
function revKey(number, code) { return "rev:" + number + ":" + code; }

function sameRevision(a, number, code) { return !!a && a.number === number && a.code === code; }

/** Does the node (as far as it is known) have a structure to show as a graph? */
function nodeHasStructure(n) {
  var info = nodeInfo[key(n.number, n.code)];
  var type = (info && info.type) || n.type;
  return type === "assembly" || (!type && !!n.complexity);
}

/**
 * Loads a revision and then shows it in this tab. The payload is loaded
 * first, so the tab switches in one paint – no "Loading" in between. The
 * latest request wins; one that the user moved away from (another sub-tab,
 * the tab closed) is dropped. `arrive(data)` returns the sub-tab to show and
 * updates the trail; `failed()` runs when the revision cannot be loaded.
 * `shownAs(data)` resolves to the assembly file, model state and design view
 * it opens in (retargetTab), or to null.
 */
function travel(tab, number, code, shownAs, arrive, failed) {
  var token = tab.travel = (tab.travel || 0) + 1;
  var from = tab.key, sub = tab.sub;
  fetchRevision(number, code).then(function (data) {
    return shownAs(data).then(function (shown) { return { data: data, shown: shown }; });
  }).then(function (r) {
    if (tab.travel !== token || tab.key !== from || tab.sub !== sub || findTab(from) !== tab) return;
    retargetTab(tab, r.data, arrive(r.data), r.shown);
  }, function (err) {
    if (tab.travel !== token) return;
    toast(errorText(err), "error");
    if (failed) failed();
  });
}

/** What a file is shown as in this tab, the way the 3D viewer keeps it, so
 *  both show the same; null when nothing was chosen. */
function shownOf(tab) {
  if (!tab.viewerFile || tab.viewerVersion || tab.viewerViewOf !== tab.viewerFile + "/") return null;
  return { viewerFile: tab.viewerFile, viewerViewOf: tab.viewerViewOf,
    viewerState: tab.viewerState || null, viewerView: tab.viewerView || null };
}

function shownIn(fileId, modelState, designView) {
  return { viewerFile: fileId, viewerViewOf: fileId + "/", viewerState: modelState || null, viewerView: designView || null };
}

/** The design views and model states of an assembly file, asked for once per
 *  loaded revision; null from an older server. */
function viewsOf(data, fileId) {
  var known = data.cadViews = data.cadViews || {};
  if (!known[fileId]) known[fileId] = api("GET", "/files/" + enc(fileId) + "/design-views").then(null, function () {
    delete known[fileId];
    return null;
  });
  return known[fileId];
}

/** What an assembly file places as chosen, asked for once per loaded
 *  revision and choice. */
function componentsOf(data, fileId, chosen) {
  var known = data.cadPlaced = data.cadPlaced || {};
  var path = componentsPath(fileId, chosen);
  if (!known[path]) known[path] = api("GET", path).then(null, function (err) {
    delete known[path];
    throw err;
  });
  return known[path];
}

/** The model state and design view the assembly above places the node `n` in. */
function placedAs(data, n) {
  var file = graphAssemblies(data.files).filter(function (f) { return f.id === n.fileId; })[0];
  if (!file || (!n.modelState && !n.designView)) return Promise.resolve(null);
  return viewsOf(data, file.id).then(function (answer) {
    if (!answer) return null;
    var chosen = placedChoice(answer, n.modelState, n.designView);
    if (chosen.lost.length) toast(n.number + "/" + n.code + " has no “" + chosen.lost.join("”, “") + "” any more: shown as last saved.", "info");
    return shownIn(file.id, chosen.state, chosen.view);
  });
}

/** A click on a node of the tab's graph. */
function visit(tab, n, ownTab) {
  // the tab's own item: its overview, in the same tab – nothing to go back from
  if (n.dir === "center") { tab.sub = "overview"; renderActive(); return; }
  if (ownTab) {
    var own = { key: revKey(n.number, n.code), kind: "revision", number: n.number, code: n.code,
      title: n.number + "/" + n.code, sub: nodeHasStructure(n) ? "graph" : "overview" };
    if (!n.fileId || own.sub !== "graph") { openTab(own); return; }
    fetchRevision(n.number, n.code).then(function (data) {
      return placedAs(data, n).then(function (shown) { openTab(Object.assign(own, shown)); });
    }).catch(function (err) { toast(errorText(err), "error"); });
    return;
  }
  var trail = tab.trail || [];
  var prev = trail[trail.length - 1];
  var here = { number: tab.number, code: tab.code, sub: "graph", title: tab.title, shown: shownOf(tab) };
  var isBack = sameRevision(prev, n.number, n.code);
  busy(tab, n);
  travel(tab, n.number, n.code, function (data) {
    return isBack ? Promise.resolve(prev.shown) : placedAs(data, n);
  }, function (data) {
    // stepping onto the item one came from is the way back, not a new step
    if (isBack) { tab.trail = trail.slice(0, -1); return prev.sub; }
    tab.trail = trail.concat([here]).slice(-TRAIL_MAX);
    return data.rev.item_type === "assembly" || (data.bom || []).length ? "graph" : "overview";
  }, function () { busy(tab, null); });
}

/** Marks the node the tab is travelling to (its card pulses); one at a time. */
function busy(tab, n) {
  [[tab.travelNode, false], [n, true]].forEach(function (m) {
    var node = m[0];
    if (!node) return;
    node.busy = m[1];
    if (node._card && node._card.firstChild) node._card.firstChild.classList.toggle("is-busy", m[1]);
  });
  tab.travelNode = n;
}

/** One step back along the trail. */
function goBack(tab) {
  var trail = tab.trail || [];
  var prev = trail[trail.length - 1];
  if (!prev) return;
  travel(tab, prev.number, prev.code, function () { return Promise.resolve(prev.shown); }, function () {
    tab.trail = trail.slice(0, -1);
    return prev.sub;
  }, function () {
    // gone or no longer readable: forget the step, the one before it is next
    tab.trail = trail.slice(0, -1);
    renderActive();
  });
}

/** The Graph sub-tab: the tab's revision in the middle. */
export function revGraph(tab, el) {
  var d = tab.data;
  var assemblies = graphAssemblies(d.files);
  var assembly = assemblies.filter(function (f) { return f.id === tab.viewerFile; })[0] || assemblies[0] || null;
  var turn = 0; // the latest drawing; answers for an older one are dropped
  function open(n, e) { visit(tab, n, !!e && (e.ctrlKey || e.metaKey)); }

  var pane = h("div.graph-pane");
  var choices = h("div.row.graph-selects", { hidden: true });
  var notes = h("div.graph-notes", { role: "status" });
  el.appendChild(legend());
  el.appendChild(choices);
  el.appendChild(notes);
  el.appendChild(pane);

  // The assemblies whose BOM uses the item come from the where-used list
  // (#518), which the revision payload does not carry: the overview's
  // *At a glance* may have loaded it already, otherwise it is loaded here
  // before the first paint. Without it (an older server, an error) the graph
  // shows the rest. Of an Inventor assembly the server also says what it
  // places in the model state and design view shown. Until both answer, a
  // loading line stands above the empty canvas, so a slow server does not
  // leave a blank pane.
  if (d.whereUsed && !assembly) { drawGraph(null, null); return; }
  notes.appendChild(h("p.graph-note.graph-loading.loading", { text: "Loading the graph" }));
  var usedBy = d.whereUsed ? null : api("GET", "/items/" + enc(d.rev.item_number) + "/where-used").then(function (list) {
    d.whereUsed = list;
  }, function () { /* drawn without the BOM parents */ });
  Promise.all([assembly && viewsOf(d, assembly.id), assembly && placedNow(), usedBy]).then(function (r) {
    if (!onScreen()) return;
    var answer = r[1] && r[1].read ? r[0] : null; // an older server: the BOM only, nothing to choose
    if (answer) offerChoices(answer);
    drawGraph(answer && r[1], answer);
  });

  function onScreen() { return tab.sub === "graph" && tab.data === d && pane.isConnected; }

  /** The model state and design view chosen for the assembly; null: as saved. */
  function chosen() {
    var s = shownOf(tab);
    return s && s.viewerFile === assembly.id ? { state: s.viewerState, view: s.viewerView } : { state: null, view: null };
  }

  /** What the assembly places as chosen. A choice the file does not have (any
   *  more) is given up. Null from a server that does not say it. */
  function placedNow() {
    var c = chosen();
    return componentsOf(d, assembly.id, c).then(null, function () {
      if (!c.state && !c.view) return null;
      Object.assign(tab, shownIn(assembly.id));
      return componentsOf(d, assembly.id, chosen()).then(null, function () { return null; });
    });
  }

  /** The lists of assemblies, model states and design views, like those of
   *  the 3D viewer; each only when there is something to choose. */
  function offerChoices(answer) {
    var now = chosen();
    function list(text, title, options, onChange) {
      var sel = h("select.small", { title: title, on: { change: function () { onChange(sel.value); } } },
        options.map(function (o) { return h("option", { value: o.value, selected: o.selected, text: o.text }); }));
      choices.appendChild(h("label.graph-choice", null, [text, sel]));
      choices.hidden = false;
    }
    function named(names, active, selected, asSaved) {
      var out = !active && asSaved ? [{ value: "", selected: !selected, text: asSaved }] : [];
      return out.concat(names.map(function (name) {
        return { value: name === active ? "" : name, selected: name === (selected || active), text: name + (name === active ? " (active)" : "") };
      }));
    }
    function name(x) { return x.name; }
    if (assemblies.length > 1) list("Assembly", "The assembly file the graph shows", assemblies.map(function (f) {
      return { value: f.id, selected: f === assembly, text: f.filename };
    }), function (id) { tab.viewerVersion = null; Object.assign(tab, shownIn(id)); renderActive(); });
    var states = (answer.model_states || []).map(name), views = (answer.views || []).map(name);
    if (states.length > 1) list("Model state", "Model state (Inventor): which components the assembly has and in which state",
      named(states, answer.active_model_state, now.state, "As saved"), function (v) { choose(v, chosen().view, answer); });
    if (views.length > 1) list("Design view", "Design view (Inventor): components it hides are marked with a crossed-out eye",
      named(views, answer.active, now.view), function (v) { choose(chosen().state, v, answer); });
  }

  /** Another model state or design view: the lists keep the focus, the graph
   *  stays until the new one is there. */
  function choose(modelState, designView, answer) {
    tab.viewerVersion = null;
    Object.assign(tab, shownIn(assembly.id, modelState, designView));
    var mine = ++turn;
    pane.classList.add("is-stale");
    componentsOf(d, assembly.id, chosen()).then(function (placed) {
      if (mine !== turn || !onScreen()) return;
      drawGraph(placed.read ? placed : null, answer);
    }, function (err) {
      if (mine !== turn || !onScreen()) return;
      toast(errorText(err), "error");
      // nothing old may stand under the new choice
      var empty = h("div.graph-pane");
      pane.replaceWith(empty);
      pane = empty;
      notes.textContent = "";
      note("The graph of this model state and design view could not be loaded.");
    });
  }

  /** A note above the canvas, where it is in view (#519). */
  function note(text) {
    if (text) notes.appendChild(h("p.graph-note", { text: text }));
  }

  /** Draws the graph; `placed`: what the assembly places as chosen, `answer`:
   *  its model states and design views (both null: the BOM only). */
  function drawGraph(placed, answer) {
    var mine = ++turn;
    function live() { return mine === turn && onScreen(); }
    notes.textContent = "";
    var fresh = h("div.graph-pane");
    pane.replaceWith(fresh);
    pane = fresh;
    var center = {
      number: d.rev.item_number, code: d.rev.code, name: d.rev.name, type: d.rev.item_type,
      state: d.rev.state, complexity: (d.bom || []).length, dir: "center", rel: "center"
    };
    var centerThumb = (d.files || []).filter(function (f) { return f.format_info && f.format_info.thumbnail; })[0];
    if (centerThumb) { center.thumbId = centerThumb.id; center.thumbSha = centerThumb.sha256; center.fileName = centerThumb.filename; }
    else if ((d.files || [])[0]) center.fileName = d.files[0].filename;
    nodeInfo[key(center.number, center.code)] = { type: center.type, complexity: center.complexity,
      fileName: center.fileName || null, thumbId: center.thumbId || null, thumbSha: center.thumbSha || null };
    if (answer) {
      var now = chosen();
      center.placedFile = assembly.filename;
      center.modelState = now.state || answer.active_model_state;
      center.designView = now.view || answer.active;
    }
    var nodes = neighbours(d, placed);
    center.size = nodeSize(center.complexity, true);
    nodes.forEach(function (n) { n.size = nodeSize(n.complexity, false); });
    note(placed && graphMissingText(placed.missing));

    if (!nodes.length) {
      layout(center, nodes);
      draw(pane, center, nodes, open);
      note(graphAloneText(center.number));
      return;
    }

    // first paint with what we know; grow + fill previews as details arrive.
    // Enrichment resolves many neighbours at once, so coalesce the re-layout
    // into one frame instead of redrawing per result.
    layout(center, nodes);
    var view = draw(pane, center, nodes, open);
    var pending = false;
    var skipped = enrich(nodes, function () {
      if (pending) return;
      pending = true;
      requestAnimationFrame(function () {
        pending = false;
        if (!live()) return;
        nodes.forEach(function (n) { n.size = nodeSize(n.complexity, false); });
        layout(center, nodes);
        redraw(center, nodes, open);
        view.refit();
      });
    }, live);
    note(graphSkippedText(skipped, nodes.length));
  }
}

/** Places a card holder in scene coordinates: its centre at (x, y). */
function placeCard(holder, n) {
  holder.style.left = (n.x - n.size / 2) + "px";
  holder.style.top = (n.y - n.size / 2) + "px";
  holder.style.width = n.size + "px";
  holder.style.height = n.size + "px";
}

/** Re-positions and re-skins the existing cards/edges after enrichment. */
function redraw(center, nodes, open) {
  nodes.concat([center]).forEach(function (n) {
    if (!n._card) return;
    placeCard(n._card, n);
    var hadFocus = n._card.contains(document.activeElement);
    var fresh = fillCard(n._card, n, n.dir === "center", open);
    if (hadFocus) fresh.focus({ preventScroll: true });
  });
  nodes.forEach(function (n) {
    if (!n._edge) return;
    var up = n.dir === "up";
    var from = up ? n : center, to = up ? center : n;
    n._edge.setAttribute("x1", from.x); n._edge.setAttribute("y1", from.y);
    n._edge.setAttribute("x2", to.x); n._edge.setAttribute("y2", to.y);
  });
}

/** The back control for the sub-tab strip, in one fixed place on every
 *  sub-tab: "← Back" returns to the graph this tab came from (an assembly's
 *  graph, however the item was reached from it). Null when the tab has not
 *  been navigated – there is nowhere to go back to. revision.js renders it
 *  as the first item of the sub-tab row so it never moves. */
export function graphBackControl(tab) {
  var trail = tab.trail || [];
  var prev = trail[trail.length - 1];
  if (!prev) return null;
  var chip = h("button.graph-back", {
    type: "button", title: "Back to the graph of " + (prev.title || prev.number + "/" + prev.code),
    on: { click: function () { chip.disabled = true; goBack(tab); } }
  }, "← Back");
  return chip;
}

function legend() {
  function sw(cls, text) { return h("span.g-legend-item", null, [h("span.g-legend-dot." + cls), text]); }
  return h("div.graph-legend", null, [
    h("span.g-legend-label", { text: "Colour = state:" }),
    sw("state-in_work", label("in_work")),
    sw("state-in_review", label("in_review")),
    sw("state-released", label("released")),
    sw("state-obsolete", label("obsolete")),
    h("span.g-legend-sep"),
    h("span.g-legend-label", { text: "Size = BOM complexity · ⚙ children · ×n instances in this assembly · click a node to go to it · double-click the background to fit" })
  ]);
}
