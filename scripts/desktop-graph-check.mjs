// SPDX-License-Identifier: MPL-2.0
// Browser check of the desktop Graph sub-tab (desktop/ui/js/graph.js) in a
// real WebKit (WKWebView/WebKitGTK engine) and in Chromium (WebView2 engine),
// plus a load of the whole desktop module graph. Needs Playwright with its
// browsers (`npx playwright install webkit chromium`); Node.js only checks,
// it never ships (ADR 0004).
//
//   node scripts/desktop-graph-check.mjs [screenshot.png]
//
// GRAPH_CHECK_BROWSERS=chromium (comma-separated) limits the run to the
// engines that are installed; the default is both.
//
// The real graph.js, app.css and shared/css/skins.css are served with stub
// modules for core.js, navigator.js and tabs.js; the fake tab is an assembly
// with 30 BOM children, 3 references and 3 referrers (rows layout, above
// ARC_MAX). Checks, per browser:
//   * every card's centre is within 3 px of its edge end – before and after a
//     wheel zoom and a drag pan – and no two cards share a position;
//   * the wheel zooms around the cursor;
//   * navigation: the centre opens the overview of the tab's item and is no
//     step (no back control, however often it is clicked); a sub-assembly
//     turns the tab into that sub-assembly with its graph, a part into the
//     part with its overview; "← Back" leads back step by step, a click on
//     the assembly one came from is the same step back; the clicked card
//     shows that it is loading, the latest click wins, a failed load leaves
//     the tab alone; Ctrl+click opens a tab of its own;
//   * a part's graph draws the assembly whose BOM uses it (where-used, #518),
//     with a loading line above the canvas until that list answers;
//     a graph with only the centre shows its note above the canvas (#519);
//   * an Inventor assembly (ASM-CAD): its lists choose the model state and the
//     design view, the state decides which cards there are, names other than
//     the primary ones stand above a card without covering another one, a
//     component the view hides has the crossed-out eye; a sub-assembly opens
//     in the state and view it is placed in, and Back brings the choice back;
//   * no page errors.
// Then desktop/ui/index.html is loaded with a stubbed window.__TAURI__ and
// must load every module without an error.
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const require = createRequire(import.meta.url);
let playwright;
try {
  playwright = require("playwright");
} catch {
  console.error("Playwright is not installed: npm i -D playwright && npx playwright install webkit chromium");
  process.exit(2);
}
const shot = process.argv[2] || path.join(root, "target", "graph-webkit.png");

// ---------------------------------------------------------------------------
// The stub modules and the harness page
// ---------------------------------------------------------------------------

const CORE = `
export function enc(s) { return encodeURIComponent(s); }
export function label(c) { return c; }
export function errorText(e) { return e && e.message ? e.message : String(e); }
window.__toasts = [];
export function toast(text, kind) { window.__toasts.push({ text: text, kind: kind || null }); }
export function invoke() { return Promise.reject(new Error("no thumbnails in the harness")); }
export function append(el, children) {
  if (children === null || children === undefined || children === false) return;
  if (!Array.isArray(children)) children = [children];
  children.forEach(function (c) {
    if (c === null || c === undefined || c === false) return;
    if (Array.isArray(c)) append(el, c);
    else el.appendChild(typeof c === "string" || typeof c === "number" ? document.createTextNode(String(c)) : c);
  });
}
export function h(spec, attrs, children) {
  var parts = spec.split(".");
  var el = document.createElement(parts[0] || "div");
  if (parts.length > 1) el.className = parts.slice(1).join(" ");
  if (attrs) Object.keys(attrs).forEach(function (k) {
    var v = attrs[k];
    if (v === null || v === undefined || v === false) return;
    if (k === "on") Object.keys(v).forEach(function (ev) { el.addEventListener(ev, v[ev]); });
    else if (k === "text") el.textContent = v;
    else if (k === "class") el.className = (el.className ? el.className + " " : "") + v;
    else el.setAttribute(k, v === true ? "" : String(v));
  });
  append(el, children);
  return el;
}
// A fake server: ASM-000004 has 30 BOM lines (every fifth an assembly),
// every other assembly 4.
function bomOf(number, count) {
  var out = [];
  for (var i = 0; i < count; i++) {
    var n = "PRT-" + number.slice(-2) + "-" + String(i).padStart(2, "0");
    if (number === "ASM-000004") n = (i % 5 === 0 ? "ASM-" : "PRT-") + "1-" + String(i).padStart(2, "0");
    out.push({ child_number: n, child_latest_code: "A", child_latest_state: ["in_work", "released", "in_review"][i % 3],
               child_type: i % 5 === 0 && number === "ASM-000004" ? "assembly" : "part", child_name: "Part " + i, quantity: 1 + (i % 3) });
  }
  return out;
}
// ASM-CAD is an Inventor assembly with model states and design views; it
// places ASM-SUB in a state and a view of its own.
var CAD = {
  "ASM-CAD": { file: "f-cad", states: ["[Primary]", "Open", "A model state with a very long name"], views: ["[Primary]", "Bare"], view: "Bare" },
  "ASM-SUB": { file: "f-sub", states: ["[Primary]", "Wide"], views: ["[Primary]", "Service"], view: "[Primary]" }
};
function placedIn(number, state, view) {
  function c(n, count, hidden, modelState, designView) {
    var asm = n.startsWith("ASM");
    return { number: n, code: "A", state: "in_work", item_type: asm ? "assembly" : "part", name: n, file_id: asm ? "f-sub" : "f-" + n,
      filename: n + (asm ? ".iam" : ".ipt"), model_state: modelState || "[Primary]", design_view: designView || "[Primary]", count: count, hidden: hidden };
  }
  if (number === "ASM-SUB") return { read: true, exact: true, missing: 0, not_placed: [], components: [c("PRT-S1", state === "Wide" ? 2 : 1, 0)] };
  var bare = view !== "[Primary]";
  var list = [c("ASM-SUB", 1, 0, "Wide", "Service"), c("ASM-SUB", 1, 0)];
  for (var i = 0; i < 10; i++) list.push(c("PRT-C" + i, 3, bare && i === 1 ? 3 : bare && i === 2 ? 1 : 0, i === 5 ? "A model state with a very long name" : null));
  if (state === "Open") list = list.filter(function (x) { return x.number !== "PRT-C3"; });
  return { read: true, exact: true, missing: 0, not_placed: state === "Open" ? ["PRT-C3"] : [], components: list };
}
export function centerData(number) {
  if (CAD[number]) return {
    rev: { item_number: number, code: "A", name: number, item_type: "assembly", state: "in_work" }, item: {}, revisions: [], changes: [],
    files: [{ id: CAD[number].file, filename: number + ".iam", format_info: { preview: "inventor-assembly" } }],
    bom: number === "ASM-CAD" ? [{ child_number: "PRT-C3", child_latest_code: "A", child_latest_state: "in_work", child_type: "part", child_name: "C3", quantity: 3 }] : [],
    refs: { outgoing: [], incoming: [], files: [], file_referrers: [], impacts: [] }
  };
  var asm = number.startsWith("ASM");
  return {
    rev: { item_number: number, code: "A", name: number + (asm ? " assembly" : " part"), item_type: asm ? "assembly" : "part", state: "in_work" },
    files: [], bom: asm ? bomOf(number, number === "ASM-000004" ? 30 : 4) : [], changes: [], item: {}, revisions: [],
    refs: {
      outgoing: number === "ASM-000004" ? [0, 1, 2].map(function (i) {
        return { to_number: "DOC-00" + i, to_latest_code: "A", to_latest_state: "released", to_name: "Drawing " + i };
      }) : [],
      incoming: number === "ASM-000004" ? [0, 1].map(function (i) {
        return { from_number: "ASM-9" + i, from_code: "B", from_state: "released", from_name: "Top " + i };
      }) : number.startsWith("ASM-1-") ? [
        // a sub-assembly of ASM-000004 shows it among its users
        { from_number: "ASM-000004", from_code: "A", from_state: "in_work", from_name: "ASM-000004 assembly" }
      ] : [],
      files: [],
      file_referrers: number === "ASM-000004" ? [{ item_number: "ASM-99", revision_code: "A", revision_state: "in_review", item_name: "Frame", filename: "frame.iam" }] : [],
      impacts: []
    }
  };
}
// where-used: a child of ASM-000004 (ASM-1-nn, PRT-1-nn) is used by it, a
// part PRT-nn-mm by ASM-1-nn (newest revision first, as the server orders)
export function whereUsedOf(number) {
  var parent = /^(ASM|PRT)-1-\\d\\d$/.test(number) ? "ASM-000004"
    : /^PRT-\\d\\d-\\d\\d$/.test(number) ? "ASM-1-" + number.slice(4, 6) : null;
  if (!parent) return [];
  return ["A", "0"].map(function (code) {
    return { parent_number: parent, parent_code: code, parent_name: parent + " assembly", parent_state: "in_work",
             find_number: 10, quantity: 1 };
  });
}
// __holdWhereUsed() keeps where-used answers waiting until __releaseWhereUsed()
var wuGate = null;
window.__holdWhereUsed = function () { wuGate = {}; wuGate.done = new Promise(function (r) { wuGate.release = r; }); };
window.__releaseWhereUsed = function () { if (wuGate) { wuGate.release(); wuGate = null; } };
export function api(method, p) {
  var w = p.match(/^\\/items\\/([^/]+)\\/where-used$/);
  if (w) {
    var list = whereUsedOf(decodeURIComponent(w[1]));
    return wuGate ? wuGate.done.then(function () { return list; }) : Promise.resolve(list);
  }
  var f = p.match(/^\\/files\\/([^/]+)\\/(design-views|components)(?:\\?(.*))?$/);
  if (f) {
    var of = Object.keys(CAD).filter(function (k) { return CAD[k].file === f[1]; })[0], cad = CAD[of], q = new URLSearchParams(f[3] || "");
    function named(n) { return { name: n }; }
    return Promise.resolve(f[2] === "components" ? placedIn(of, q.get("model_state"), q.get("view"))
      : { active: cad.view, views: cad.views.map(named), active_model_state: "[Primary]", model_states: cad.states.map(named) });
  }
  var m = p.match(/^\\/items\\/([^/]+)(?:\\/revisions\\/([^/]+))?(\\/references)?$/);
  if (!m) return Promise.reject(new Error("unexpected " + p));
  var number = decodeURIComponent(m[1]);
  var d = centerData(number);
  if (m[3]) return Promise.resolve(d.refs);
  if (!m[2]) return Promise.resolve({ item: {}, revisions: [] });
  var asm = number.startsWith("ASM");
  return Promise.resolve({
    revision: { item_number: number, code: "A", name: number, item_type: asm ? "assembly" : "part", state: "in_work" },
    files: [], bom: asm ? bomOf(number, 4) : [], changes: []
  });
}
`;

const NAVIGATOR = `export function typeIcon(t) { return t === "assembly" ? "▣" : "◇"; }`;

// One tab, as tabs.js keeps it: retargetTab points it at another revision.
const TABS = `
import { centerData } from "./core.js";
import { revGraph, graphBackControl } from "./graph.js";
export var opened = []; // tabs opened next to the one tab of the harness
window.__opened = opened;
var current = null;
window.__tab = function () {
  return { key: current.key, number: current.number, sub: current.sub, title: current.title,
           shown: [current.viewerFile || null, current.viewerState || null, current.viewerView || null],
           trail: (current.trail || []).map(function (t) { return t.number + ":" + t.sub; }) };
};
window.__show = function (sub) { current.sub = sub; render(current); };
export function findTab(key) { return current && current.key === key ? current : null; }
export function openTab(t) { opened.push(t); }
export function retargetTab(tab, data, sub, shown) {
  Object.assign(tab, shown || { viewerFile: null, viewerViewOf: null, viewerState: null, viewerView: null });
  tab.key = "rev:" + data.rev.item_number + ":" + data.rev.code;
  tab.number = data.rev.item_number; tab.code = data.rev.code;
  tab.title = data.rev.item_number + "/" + data.rev.code + " " + data.rev.name;
  tab.sub = sub; tab.data = data;
  render(tab);
}
window.__go = function (number) { current.trail = []; retargetTab(current, centerData(number), "graph"); };
export function renderActive() { render(current); }
export function render(tab) {
  current = tab;
  var host = document.getElementById("host");
  host.textContent = "";
  var back = graphBackControl(tab);
  var row = document.createElement("div");
  row.id = "back";
  if (back) row.appendChild(back);
  host.appendChild(row);
  if (tab.sub === "graph") { revGraph(tab, host); return; }
  var p = document.createElement("p");
  p.id = "overview"; p.textContent = "Overview of " + tab.number;
  host.appendChild(p);
}
export function start() {
  render({ key: "rev:ASM-000004:A", kind: "revision", number: "ASM-000004", code: "A", sub: "graph",
           title: "ASM-000004/A ASM-000004 assembly", data: centerData("ASM-000004") });
}
`;

// The revision loader: __hold() keeps every load waiting until __release(),
// __failNext() makes the next one fail.
const REVISION = `
import { centerData } from "./core.js";
var gate = null, fail = false;
window.__hold = function () { gate = {}; gate.done = new Promise(function (r) { gate.release = r; }); };
window.__release = function () { if (gate) { gate.release(); gate = null; } };
window.__failNext = function () { fail = true; };
export function fetchRevision(number) {
  var failing = fail; fail = false;
  return (gate ? gate.done : Promise.resolve()).then(function () {
    if (failing) throw new Error("Revision not found.");
    return centerData(number);
  });
}
`;

const PAGE = `<!doctype html><html lang="en"><head><meta charset="utf-8"><link rel="icon" href="data:,">
<link rel="stylesheet" href="/skins.css"><link rel="stylesheet" href="/app.css">
<style>body { margin: 0; padding: 16px; width: 1200px; } #host { width: 1100px; }</style>
</head><body><div id="host"></div>
<script type="module">
import { start } from "/js/tabs.js";
start();
</script></body></html>`;

function serve(routes) {
  return new Promise((resolve) => {
    const server = http.createServer((req, res) => {
      const url = req.url.split("?")[0];
      const found = routes(url);
      if (!found) { res.writeHead(404); res.end(); return; }
      const [type, body] = found;
      res.writeHead(200, { "content-type": type });
      res.end(body);
    });
    server.listen(0, "127.0.0.1", () => resolve(server));
  });
}

const file = (p) => fs.readFileSync(path.join(root, p));
const JS = "text/javascript; charset=utf-8";
const CSS = "text/css; charset=utf-8";

function graphRoutes(url) {
  switch (url) {
    case "/": return ["text/html; charset=utf-8", PAGE];
    case "/app.css": return [CSS, file("desktop/ui/app.css")];
    case "/skins.css": return [CSS, file("shared/css/skins.css")];
    case "/js/graph.js": return [JS, file("desktop/ui/js/graph.js")];
    case "/js/core.js": return [JS, CORE];
    case "/js/navigator.js": return [JS, NAVIGATOR];
    case "/js/tabs.js": return [JS, TABS];
    case "/js/revision.js": return [JS, REVISION];
    // every other module graph.js imports (graph-rules.js, /static/shared/…)
    // is the real file, served like the whole desktop UI below
    default: return desktopRoutes(url);
  }
}

// The whole desktop UI: desktop/ui with the shared files at /static/shared.
function desktopRoutes(url) {
  const types = { ".html": "text/html; charset=utf-8", ".js": JS, ".css": CSS, ".svg": "image/svg+xml",
                  ".woff2": "font/woff2", ".png": "image/png" };
  let p = url === "/" ? "desktop/ui/index.html" : url.startsWith("/static/shared/")
    ? path.join("shared", url.slice("/static/shared/".length))
    : path.join("desktop/ui", url);
  const abs = path.join(root, p);
  if (!abs.startsWith(root) || !fs.existsSync(abs) || fs.statSync(abs).isDirectory()) return null;
  return [types[path.extname(abs)] || "application/octet-stream", fs.readFileSync(abs)];
}

// ---------------------------------------------------------------------------
// The checks
// ---------------------------------------------------------------------------

/** Card centres and the edge ends in page coordinates. */
function geometry(page) {
  return page.evaluate(() => {
    const view = document.querySelector(".g-view");
    const ctm = view.getScreenCTM();
    const at = (x, y) => { const p = new DOMPoint(x, y).matrixTransform(ctm); return [p.x, p.y]; };
    const ends = [...document.querySelectorAll(".g-edge")].map((l) => {
      const x1 = +l.getAttribute("x1"), y1 = +l.getAttribute("y1");
      const x2 = +l.getAttribute("x2"), y2 = +l.getAttribute("y2");
      // the centre sits at the scene origin; the other end is the node
      return Math.abs(x1) + Math.abs(y1) < 1e-6 ? at(x2, y2) : at(x1, y1);
    });
    ends.push(at(0, 0)); // the centre card
    const cards = [...document.querySelectorAll(".g-card")].map((c) => {
      const r = c.getBoundingClientRect();
      return [r.left + r.width / 2, r.top + r.height / 2];
    });
    return { ends, cards };
  });
}

function aligned(g, label, fail) {
  if (g.cards.length !== g.ends.length) fail(`${label}: ${g.cards.length} cards for ${g.ends.length} edge ends`);
  const keys = new Set(g.cards.map(([x, y]) => `${Math.round(x)},${Math.round(y)}`));
  if (keys.size !== g.cards.length) fail(`${label}: ${g.cards.length - keys.size} cards share a position`);
  let worst = 0;
  for (const [cx, cy] of g.cards) {
    const d = Math.min(...g.ends.map(([x, y]) => Math.hypot(x - cx, y - cy)));
    worst = Math.max(worst, d);
  }
  if (worst > 3) fail(`${label}: a card is ${worst.toFixed(1)} px away from its edge end`);
  return worst;
}

async function checkGraph(browserType, name) {
  const failures = [];
  const fail = (m) => failures.push(`${name}: ${m}`);
  const server = await serve(graphRoutes);
  const base = `http://127.0.0.1:${server.address().port}`;
  const browser = await browserType.launch();
  const page = await browser.newPage({ viewport: { width: 1240, height: 980 } });
  const errors = [];
  page.on("pageerror", (e) => errors.push(String(e)));
  page.on("console", (m) => { if (m.type() === "error") errors.push(m.text()); });
  await page.goto(base + "/");
  await page.waitForFunction(() => document.querySelectorAll(".g-card").length === 37, null, { timeout: 15000 });
  await page.waitForTimeout(600); // enrichment and the refit settle
  const count = await page.locator(".g-card").count();
  if (count !== 37) fail(`${count} cards, expected 37 (30 BOM + 3 references + 3 referrers + centre)`);
  const w0 = aligned(await geometry(page), "first paint", fail);
  if (browserType.name() === "webkit") await page.screenshot({ path: shot, fullPage: true });

  // quantity chip: every BOM child shows ×n top-left (the fake BOM has 1 + i % 3);
  // references, referrers and the centre show none
  const qty = await page.evaluate(() => Array.prototype.map.call(document.querySelectorAll(".g-node"), (n) => {
    const chip = n.querySelector(".g-qty");
    const box = chip && chip.getBoundingClientRect(), card = n.getBoundingClientRect();
    return { sub: n.querySelector(".g-sub").textContent, chip: chip ? chip.textContent : null,
             topLeft: !!box && box.left - card.left < 12 && box.top - card.top < 12 };
  }));
  const bomChildren = qty.filter((q) => /^(ASM|PRT)-1-\d\d/.test(q.sub));
  if (bomChildren.length !== 30) fail(`${bomChildren.length} BOM children found, expected 30`);
  bomChildren.forEach((q) => {
    const i = Number(q.sub.match(/-(\d\d)\//)[1]);
    if (q.chip !== "×" + (1 + (i % 3))) fail(`${q.sub}: quantity chip ${q.chip}, expected ×${1 + (i % 3)}`);
    else if (!q.topLeft) fail(`${q.sub}: quantity chip is not in the top-left corner`);
  });
  const others = qty.filter((q) => !/^(ASM|PRT)-1-\d\d/.test(q.sub) && q.chip !== null);
  if (others.length) fail(`quantity chip on a non-BOM node: ${others.map((q) => q.sub).join(", ")}`);

  // wheel zoom around the cursor: the scene point under the cursor stays put
  const pane = await page.locator(".graph-pane").boundingBox();
  const cx = pane.x + pane.width * 0.7, cy = pane.y + pane.height * 0.3;
  const before = await page.evaluate(([x, y]) => {
    const m = document.querySelector(".g-view").getScreenCTM().inverse();
    const p = new DOMPoint(x, y).matrixTransform(m); return [p.x, p.y];
  }, [cx, cy]);
  await page.mouse.move(cx, cy);
  await page.mouse.wheel(0, -400);
  await page.waitForTimeout(200);
  const after = await page.evaluate(([x, y]) => {
    const p = new DOMPoint(x, y).matrixTransform(document.querySelector(".g-view").getScreenCTM());
    return [p.x, p.y];
  }, before);
  if (Math.hypot(after[0] - cx, after[1] - cy) > 2) fail("the wheel did not zoom around the cursor");
  const w1 = aligned(await geometry(page), "after the wheel zoom", fail);

  // drag pan from an empty spot (the top-left corner of the pane)
  const centreBefore = (await geometry(page)).ends.at(-1);
  await page.mouse.move(pane.x + 6, pane.y + 6);
  await page.mouse.down();
  await page.mouse.move(pane.x + 86, pane.y + 46, { steps: 5 });
  await page.mouse.up();
  const g2 = await geometry(page);
  const moved = [g2.ends.at(-1)[0] - centreBefore[0], g2.ends.at(-1)[1] - centreBefore[1]];
  if (Math.abs(moved[0] - 80) > 2 || Math.abs(moved[1] - 40) > 2) fail(`the drag panned by ${moved}, expected 80,40`);
  const w2 = aligned(g2, "after the drag pan", fail);

  // a drag that starts on a card pans the graph like one on the background,
  // and the release does not open or re-centre the card (card 5 is an assembly)
  await page.evaluate(() => { window.__opened.length = 0; });
  const centreTitle = () => page.evaluate(() => document.querySelector(".g-node.is-center").title);
  const titleBefore = await centreTitle();
  const card = await page.locator(".g-card").nth(5).boundingBox();
  await page.mouse.move(card.x + card.width / 2, card.y + card.height / 2);
  await page.mouse.down();
  await page.mouse.move(card.x + card.width / 2 + 60, card.y + card.height / 2 + 30, { steps: 4 });
  await page.mouse.up();
  await page.waitForTimeout(150);
  const g3 = await geometry(page);
  const moved3 = [g3.ends.at(-1)[0] - g2.ends.at(-1)[0], g3.ends.at(-1)[1] - g2.ends.at(-1)[1]];
  if (Math.abs(moved3[0] - 60) > 2 || Math.abs(moved3[1] - 30) > 2) fail(`a drag from a card panned by ${moved3}, expected 60,30`);
  if ((await centreTitle()) !== titleBefore) fail("a drag from an assembly card re-centred the graph");
  if (await page.evaluate(() => window.__opened.length)) fail("a drag from a card opened it");
  aligned(g3, "after a drag from a card", fail);
  // no text got selected and the browser did not start an image drag
  if (await page.evaluate(() => String(window.getSelection()).length)) fail("dragging selected text");

  // a double-click on the background fits the whole graph again
  await page.mouse.dblclick(pane.x + 6, pane.y + 6);
  await page.waitForTimeout(100);
  aligned(await geometry(page), "after the fit", fail);

  // ---- navigation (issue #254) ----
  const tab = () => page.evaluate(() => window.__tab());
  const backs = () => page.locator("#back .graph-back").count();
  const node = (number) => page.locator(`.g-node[title^='${number}/A']`);
  const arrived = (number, sub) => page.waitForFunction(([n, s]) => {
    const t = window.__tab();
    if (t.number !== n || t.sub !== s) return false;
    if (s !== "graph") return !!document.getElementById("overview");
    const c = document.querySelector(".g-node.is-center");
    return !!c && c.title.startsWith(n + "/A");
  }, [number, sub], { timeout: 10000 });
  const expectTab = async (label, want) => {
    const t = await tab();
    const got = { number: t.number, sub: t.sub, trail: t.trail };
    if (JSON.stringify(got) !== JSON.stringify(want)) fail(`${label}: tab is ${JSON.stringify(got)}, expected ${JSON.stringify(want)}`);
  };

  // the centre is the tab's own item: its overview, no step, no back control –
  // however often it is clicked
  for (let i = 0; i < 3; i++) {
    await page.locator(".g-node.is-center").click();
    await arrived("ASM-000004", "overview");
    if (await backs()) fail(`click ${i + 1} on the centre left a back control`);
    await page.evaluate(() => window.__show("graph"));
    await page.waitForFunction(() => document.querySelectorAll(".g-card").length === 37);
  }
  await expectTab("after clicking the centre", { number: "ASM-000004", sub: "graph", trail: [] });
  if (await backs()) fail("the graph shows a back control although nothing was navigated");

  // a sub-assembly: its card shows that it is loading, then the tab is the
  // sub-assembly with its graph, one step to go back
  await page.evaluate(() => window.__hold());
  await node("ASM-1-05").click();
  await page.waitForSelector(".g-node.is-busy[title^='ASM-1-05/A']", { timeout: 2000 }).catch(() => fail("the clicked card does not show that it is loading"));
  await expectTab("while the sub-assembly loads", { number: "ASM-000004", sub: "graph", trail: [] });
  // the latest click wins
  await node("ASM-1-10").click();
  await page.evaluate(() => window.__release());
  await arrived("ASM-1-10", "graph");
  await expectTab("after two quick clicks", { number: "ASM-1-10", sub: "graph", trail: ["ASM-000004:graph"] });
  const back = await page.locator("#back .graph-back").textContent();
  if (back !== "← Back") fail(`the back control says ${JSON.stringify(back)}`);
  await page.waitForTimeout(400);
  aligned(await geometry(page), "in the sub-assembly's graph", fail);
  const title = (await tab()).title;
  if (!title.startsWith("ASM-1-10/A")) fail(`the tab is still titled ${JSON.stringify(title)}`);

  // its centre: the sub-assembly's overview, still one step; the back
  // control is there on every sub-tab
  await page.locator(".g-node.is-center").click();
  await arrived("ASM-1-10", "overview");
  await expectTab("the sub-assembly's overview", { number: "ASM-1-10", sub: "overview", trail: ["ASM-000004:graph"] });
  if ((await backs()) !== 1) fail("no back control on the sub-assembly's overview");
  await page.evaluate(() => window.__show("graph"));
  await arrived("ASM-1-10", "graph");

  // a part of it: the tab is the part with its overview, two steps
  await node("PRT-10-01").click();
  await arrived("PRT-10-01", "overview");
  await expectTab("a part", { number: "PRT-10-01", sub: "overview", trail: ["ASM-000004:graph", "ASM-1-10:graph"] });

  // back, step by step
  await page.locator("#back .graph-back").click();
  await arrived("ASM-1-10", "graph");
  await expectTab("one step back", { number: "ASM-1-10", sub: "graph", trail: ["ASM-000004:graph"] });

  // the assembly one came from, clicked among the users, is the same step back
  await node("ASM-000004").click();
  await arrived("ASM-000004", "graph");
  await expectTab("back by clicking the parent", { number: "ASM-000004", sub: "graph", trail: [] });
  if (await backs()) fail("back at the start there is still a back control");
  await page.waitForFunction(() => document.querySelectorAll(".g-card").length === 37);

  // a revision that cannot be loaded: a message, the tab stays, the card is free again
  await page.evaluate(() => { window.__toasts.length = 0; window.__failNext(); });
  await node("PRT-1-02").click();
  await page.waitForFunction(() => window.__toasts.length === 1, null, { timeout: 5000 }).catch(() => fail("no message for a failed load"));
  await expectTab("after a failed load", { number: "ASM-000004", sub: "graph", trail: [] });
  if (await page.locator(".g-node.is-busy").count()) fail("a card still shows loading after the load failed");

  // Ctrl+click: a tab of its own, this one stays as it is
  await page.evaluate(() => { window.__opened.length = 0; });
  await node("PRT-1-01").click({ modifiers: ["ControlOrMeta"] });
  await node("ASM-1-15").click({ modifiers: ["ControlOrMeta"] });
  const opened = await page.evaluate(() => window.__opened.map((t) => t.key + ":" + t.sub));
  if (JSON.stringify(opened) !== JSON.stringify(["rev:PRT-1-01:A:overview", "rev:ASM-1-15:A:graph"])) {
    fail(`Ctrl+click opened ${JSON.stringify(opened)}`);
  }
  await expectTab("after Ctrl+click", { number: "ASM-000004", sub: "graph", trail: [] });
  if (await page.locator(".graph-note").count()) fail("the assembly's graph shows a note although every neighbour is drawn");

  // a part's graph draws the assembly whose BOM uses it (where-used, #518)
  await node("PRT-1-01").click();
  await arrived("PRT-1-01", "overview");
  // while the where-used list loads, a loading line stands above the canvas
  await page.evaluate(() => { window.__holdWhereUsed(); window.__show("graph"); });
  await page.waitForSelector(".graph-loading", { timeout: 2000 })
    .catch(() => fail("no loading line while the where-used list loads"));
  await page.evaluate(() => window.__releaseWhereUsed());
  await arrived("PRT-1-01", "graph");
  if (await page.locator(".graph-loading").count()) fail("the loading line stays after the graph is drawn");
  await page.waitForFunction(() => document.querySelectorAll(".g-card").length === 2, null, { timeout: 5000 })
    .catch(() => fail("the part's graph does not draw the assembly that uses it"));
  if (!(await node("ASM-000004").count())) fail("the BOM parent ASM-000004 is not on the part's graph");
  if (await page.locator(".graph-note").count()) fail("the part's graph shows the empty-state note although it has a parent");
  aligned(await geometry(page), "in the part's graph", fail);
  // the parent card is the way back
  await node("ASM-000004").click();
  await arrived("ASM-000004", "graph");
  await expectTab("back from the part's graph", { number: "ASM-000004", sub: "graph", trail: [] });

  // a graph with only the centre: the note sits above the canvas, in view (#519)
  await node("DOC-001").click();
  await arrived("DOC-001", "overview");
  await page.evaluate(() => window.__show("graph"));
  await arrived("DOC-001", "graph");
  const lone = await page.evaluate(() => {
    const note = document.querySelector(".graph-note"), pane = document.querySelector(".graph-pane");
    if (!note) return null;
    const r = note.getBoundingClientRect();
    return { text: note.textContent, bottom: r.bottom, height: r.height, paneTop: pane.getBoundingClientRect().top,
             cards: document.querySelectorAll(".g-card").length };
  });
  if (!lone) fail("a graph with only the centre shows no note");
  else {
    if (lone.cards !== 1) fail(`the lone graph has ${lone.cards} cards`);
    if (lone.text !== "DOC-001 has no BOM children, references or assemblies that use it.") fail(`the lone note says ${JSON.stringify(lone.text)}`);
    if (!(lone.height > 0) || lone.bottom > lone.paneTop || lone.bottom > 980) fail("the lone note is not above the canvas in view");
  }

  // ---- model states and design views of an Inventor assembly ----
  const cards = (count, label) => page.waitForFunction((n) => document.querySelectorAll(".g-card").length === n && !document.querySelector(".is-stale"), count, { timeout: 5000 })
    .catch(async () => fail(`${label}: ${await page.locator(".g-card").count()} cards, expected ${count}`));
  const lists = page.locator(".graph-choice select");
  await page.evaluate(() => window.__go("ASM-CAD"));
  await cards(13, "the assembly as saved");
  if ((await lists.count()) !== 2) fail(`${await lists.count()} lists, expected the model state and the design view`);
  // the cut-off names stay near their card and cover no other card
  const covered = await page.evaluate(() => {
    const box = (e) => e.getBoundingClientRect();
    const all = [...document.querySelectorAll(".g-node")];
    return [...document.querySelectorAll(".g-tags")].filter((t) => all.some((c) => {
      const a = box(t), b = box(c);
      return a.left < b.right - 1 && b.left < a.right - 1 && a.top < b.bottom - 1 && b.top < a.bottom - 1;
    })).length;
  });
  if (covered) fail(`${covered} names cover a card`);
  const tagsOf = (locator) => locator.locator("xpath=../*[contains(@class,'g-tags')]/span").evaluateAll((l) => l.map((e) => e.title));
  const subs = node("ASM-SUB");
  if (JSON.stringify(await tagsOf(subs.nth(0))) !== '["Model state: Wide","Design view: Service"]') fail(`the sub-assembly's names are ${JSON.stringify(await tagsOf(subs.nth(0)))}`);
  if ((await tagsOf(subs.nth(1))).length) fail("the primary state and view are named");
  if (JSON.stringify(await tagsOf(page.locator(".g-node.is-center"))) !== '["Design view: Bare"]') fail("the centre does not name its design view");
  const eyes = () => page.evaluate(() => [...document.querySelectorAll(".g-hidden")].map((e) => e.closest(".g-node").title.split("/")[0] + ":" + e.textContent));
  if (JSON.stringify(await eyes()) !== '["PRT-C1:","PRT-C2:1"]') fail(`crossed-out eyes on ${JSON.stringify(await eyes())}`);
  await page.waitForTimeout(250); // the graph has faded in
  if (shot && name === "chromium") await page.screenshot({ path: shot.replace(/(\.png)?$/, "-states.png") });
  // the view decides about the eyes, the model state about the cards; the list keeps the focus
  await lists.nth(1).focus();
  await lists.nth(1).selectOption("[Primary]");
  await page.waitForFunction(() => !document.querySelector(".g-hidden"), null, { timeout: 5000 }).catch(() => fail("eyes in a view that hides nothing"));
  if (!(await page.evaluate(() => document.activeElement.tagName === "SELECT"))) fail("choosing a view took the focus from the list");
  await lists.nth(0).selectOption("Open");
  await cards(12, "the model state Open");
  if (await node("PRT-C3").count()) fail("a component this model state suppresses is drawn");
  aligned(await geometry(page), "in another model state", fail);
  // a sub-assembly opens as it is placed – also as [Primary] – and Back restores the choice
  await subs.nth(0).click();
  await arrived("ASM-SUB", "graph");
  const shownNow = async (label, want) => {
    const got = (await tab()).shown;
    if (JSON.stringify(got) !== JSON.stringify(want)) fail(`${label}: shown is ${JSON.stringify(got)}, expected ${JSON.stringify(want)}`);
  };
  await shownNow("the placed sub-assembly", ["f-sub", "Wide", "Service"]);
  await cards(2, "the sub-assembly");
  if ((await page.locator(".g-qty").first().textContent()) !== "×2") fail("the sub-assembly is not shown in the state it is placed in");
  if ((await lists.nth(0).inputValue()) !== "Wide" || (await lists.nth(1).inputValue()) !== "Service") fail("the lists do not say how the sub-assembly is shown");
  await page.locator("#back .graph-back").click();
  await arrived("ASM-CAD", "graph");
  await cards(12, "back in the assembly");
  await shownNow("back in the assembly", ["f-cad", "Open", "[Primary]"]);
  await page.evaluate(() => { window.__opened.length = 0; });
  await subs.nth(0).click({ modifiers: ["ControlOrMeta"] });
  await page.waitForFunction(() => window.__opened.length === 1, null, { timeout: 5000 }).catch(() => fail("Ctrl+click on a sub-assembly opens no tab"));
  const own = await page.evaluate(() => { const t = window.__opened[0] || {}; return [t.viewerFile, t.viewerState, t.viewerView]; });
  if (JSON.stringify(own) !== '["f-sub","Wide","Service"]') fail(`a tab of its own shows ${JSON.stringify(own)}`);

  if (errors.length) fail("page errors: " + errors.join(" | "));
  await browser.close();
  server.close();
  console.log(`${name}: worst card offset ${w0.toFixed(2)} / ${w1.toFixed(2)} / ${w2.toFixed(2)} px (paint / zoom / pan)`);
  return failures;
}

async function checkModules(browserType, name) {
  const server = await serve(desktopRoutes);
  const base = `http://127.0.0.1:${server.address().port}`;
  const browser = await browserType.launch();
  const page = await browser.newPage();
  const errors = [];
  page.on("pageerror", (e) => errors.push(String(e)));
  page.on("requestfailed", (r) => errors.push("failed " + r.url()));
  page.on("response", (r) => { if (r.status() >= 400 && r.url().endsWith(".js")) errors.push(`${r.status()} ${r.url()}`); });
  await page.addInitScript(() => {
    const never = () => new Promise(() => {});
    window.__TAURI__ = {
      core: { invoke: () => never(), convertFileSrc: (p) => p },
      event: { listen: async () => () => {} },
      window: { getCurrentWindow: () => ({ onFocusChanged: async () => () => {}, setTitle: async () => {} }) },
      webview: { getCurrentWebview: () => ({ onDragDropEvent: async () => () => {} }) },
      dialog: {}, opener: {}, shell: {}
    };
  });
  await page.goto(base + "/");
  await page.waitForTimeout(1500);
  const loaded = await page.evaluate(() => [...performance.getEntriesByType("resource")]
    .filter((e) => e.name.includes("/js/")).length);
  await browser.close();
  server.close();
  const failures = errors.map((e) => `${name} module graph: ${e}`);
  console.log(`${name}: desktop UI loaded ${loaded} modules`);
  return failures;
}

const engines = (process.env.GRAPH_CHECK_BROWSERS || "webkit,chromium").split(",").map((s) => s.trim()).filter(Boolean);
const unknown = engines.filter((name) => !["webkit", "chromium"].includes(name));
if (unknown.length || !engines.length) {
  console.error(`GRAPH_CHECK_BROWSERS: use webkit and/or chromium, not ${JSON.stringify(process.env.GRAPH_CHECK_BROWSERS)}`);
  process.exit(2);
}
const failures = [];
for (const name of engines) {
  try {
    failures.push(...await checkGraph(playwright[name], name));
    failures.push(...await checkModules(playwright[name], name));
  } catch (e) {
    failures.push(`${name}: ${String(e.message || e).split("\n")[0]}`);
  }
}
if (failures.length) {
  console.error(failures.join("\n"));
  process.exit(1);
}
console.log(`graph check passed in ${engines.join(" and ")}` + (engines.includes("webkit") ? `; WebKit screenshot: ${shot}` : ""));
