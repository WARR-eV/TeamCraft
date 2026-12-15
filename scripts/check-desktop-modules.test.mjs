// SPDX-License-Identifier: MPL-2.0
// Tests of scripts/check-desktop-modules.mjs on a small tree of its own: the
// same files with LF and with CRLF line ends (a Windows checkout with
// core.autocrlf) must give the same result. Plain Node.js, no packages; run by
// the CI job `ui`:
//
//   node scripts/check-desktop-modules.test.mjs
//
// The checker finds its files relative to its own folder, so each case copies
// it into a temporary tree (<tmp>/scripts/) next to the fixture.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const checker = path.join(path.dirname(fileURLToPath(import.meta.url)), "check-desktop-modules.mjs");

/** The smallest tree the checker accepts: main.js imports a desktop and a shared module. */
const TREE = {
  "desktop/ui/js/main.js":
    'import { a } from "./a.js";\nimport { fmt } from "/static/shared/js/format.js";\n\na(fmt(1));\n',
  "desktop/ui/js/a.js": "export function a(x) {\n  return x;\n}\n",
  "desktop/ui/index.html": '<!doctype html>\n<script type="module" src="js/main.js"></script>\n',
  "desktop/ui/app.css": "body {\n  margin: 0;\n}\n",
  "shared/js/format.js": "export function fmt(n) {\n  return String(n);\n}\n",
  "shared/css/base.css": "p {\n  color: red;\n}\n",
  "static/app.js": "function start() {}\nstart();\n",
  "static/style.css": "h1 {\n  font-size: 2em;\n}\n",
};

/** Runs the checker on `tree` (path → text), with CRLF line ends when `crlf`. */
function check(tree, crlf) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "tc-modcheck-"));
  try {
    fs.mkdirSync(path.join(root, "scripts"));
    fs.copyFileSync(checker, path.join(root, "scripts/check-desktop-modules.mjs"));
    for (const [rel, text] of Object.entries(tree)) {
      const file = path.join(root, rel);
      fs.mkdirSync(path.dirname(file), { recursive: true });
      fs.writeFileSync(file, crlf ? text.replace(/\n/g, "\r\n") : text);
    }
    const r = spawnSync(process.execPath, [path.join(root, "scripts/check-desktop-modules.mjs")], { encoding: "utf8" });
    return { code: r.status, out: r.stdout + r.stderr };
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
}

let n = 0;
function test(name, fn) { fn(); n++; console.log("ok - " + name); }

for (const crlf of [false, true]) {
  const ends = crlf ? "CRLF" : "LF";
  test(`a complete tree passes (${ends})`, () => {
    const r = check(TREE, crlf);
    assert.equal(r.code, 0, r.out);
    assert.match(r.out, /desktop\/ui\/js: 2 modules, shared\/js: 1 modules/);
  });
  test(`a module main.js does not import is unreachable (${ends})`, () => {
    const r = check({ ...TREE, "desktop/ui/js/b.js": "export function b() {}\n" }, crlf);
    assert.equal(r.code, 1);
    assert.match(r.out, /^b\.js: not reachable from main\.js$/m);
    assert.doesNotMatch(r.out, /a\.js: not reachable/);
  });
  test(`a name of another module used without import fails (${ends})`, () => {
    const r = check({ ...TREE, "desktop/ui/js/main.js": 'import { a } from "./a.js";\n\na(1);\nfmt(2);\n' }, crlf);
    assert.equal(r.code, 1);
    assert.match(r.out, /main\.js: uses fmt of \/static\/shared\/js\/format\.js without importing it/);
  });
  test(`an import of a name the module does not export fails (${ends})`, () => {
    const r = check({ ...TREE, "desktop/ui/js/main.js": 'import { a, z } from "./a.js";\n\na(z);\n' }, crlf);
    assert.equal(r.code, 1);
    assert.match(r.out, /main\.js: z is not exported by a\.js/);
  });
  test(`an unclosed style block names its line (${ends})`, () => {
    const r = check({ ...TREE, "desktop/ui/app.css": "body {\n  margin: 0;\n}\n\n.box {\n  padding: 0;\n\n.inner {\n  color: red;\n}\n" }, crlf);
    assert.equal(r.code, 1);
    assert.match(r.out, /desktop\/ui\/app\.css:8: "\.inner" is inside the rule "\.box" \(line 5\)/);
  });
}

console.log(`${n} tests passed`);
