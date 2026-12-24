// SPDX-License-Identifier: MPL-2.0
// Tests of scripts/cad-addin-pin.mjs (the built Inventor add-in release.yml
// puts into the installers: what is accepted, what ends the run). Plain
// Node.js, no packages; run by the CI job `ui`:
//
//   node scripts/cad-addin-pin.test.mjs
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { deflateRawSync } from "node:zlib";
import { FILES, checkArchive, checkTree, checkUrl, readArchive, readPin } from "./cad-addin-pin.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
let passed = 0;
function test(name, fn) {
  try { fn(); passed += 1; }
  catch (e) { console.error("FAIL " + name); throw e; }
}

/** A zip of `[[name, content]]`, deflated as Compress-Archive writes it. */
function zip(entries) {
  const local = [], central = [];
  let offset = 0;
  for (const [name, content] of entries) {
    const n = Buffer.from(name), raw = Buffer.from(content), data = deflateRawSync(raw);
    const h = Buffer.alloc(30);
    h.writeUInt32LE(0x04034b50, 0); h.writeUInt16LE(8, 8);
    h.writeUInt32LE(data.length, 18); h.writeUInt32LE(raw.length, 22); h.writeUInt16LE(n.length, 26);
    const c = Buffer.alloc(46);
    c.writeUInt32LE(0x02014b50, 0); c.writeUInt16LE(8, 10);
    c.writeUInt32LE(data.length, 20); c.writeUInt32LE(raw.length, 24); c.writeUInt16LE(n.length, 28);
    c.writeUInt32LE(offset, 42);
    local.push(h, n, data);
    central.push(c, n);
    offset += 30 + n.length + data.length;
  }
  const dir = Buffer.concat(central);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0); end.writeUInt16LE(entries.length, 8); end.writeUInt16LE(entries.length, 10);
  end.writeUInt32LE(dir.length, 12); end.writeUInt32LE(offset, 16);
  return Buffer.concat([...local, dir, end]);
}

const addin = FILES.map((f) => [f, f.endsWith("deps.json") ? '{"libraries":{"TeamCraft.Inventor/0.1.0":{}}}' : "content of " + f]);
const good = zip(addin);
const sha = (b) => createHash("sha256").update(b).digest("hex");
const ASSET = "https://github.com/WARR-eV/TeamCraft/releases/download/cad-addin-0.1.0-abc1234/addin.zip";
const entry = (more) => Object.assign({ url: ASSET, sha256: sha(good), version: "0.1.0", tree: "a".repeat(40) }, more);

test("the right hash and files are accepted", () => {
  assert.deepEqual([...checkArchive(good, entry()).keys()], FILES);
});

test("a wrong hash", () => {
  assert.throws(() => checkArchive(good, entry({ sha256: "0".repeat(64) })), /SHA-256/);
});

test("a foreign file, an Autodesk file, a path, twice, one missing", () => {
  const bad = (entries, why) => assert.throws(() => readArchive(zip(entries)), why);
  bad([...addin, ["Autodesk.Inventor.Interop.dll", "x"]], /not a file of the add-in/);
  bad([...addin, ["extra.txt", "x"]], /not a file of the add-in/);
  bad([...addin.slice(1), ["../TeamCraft.Inventor.addin", "x"]], /path/);
  bad([...addin.slice(1), ["sub\\TeamCraft.Inventor.addin", "x"]], /path/);
  bad([...addin, addin[0]], /twice/);
  bad(addin.slice(1), /missing/);
  assert.throws(() => readArchive(Buffer.from("not a zip at all, but long enough")), /not a zip/);
});

test("another version than pinned", () => {
  assert.throws(() => checkArchive(good, entry({ version: "0.2.0" })), /not version/);
});

test("an outdated tree", () => {
  checkTree(entry(), "a".repeat(40));
  assert.throws(() => checkTree(entry(), "b".repeat(40)), /out of date/);
});

test("only release assets of this repository", () => {
  checkUrl(ASSET, "WARR-eV/TeamCraft");
  for (const url of [
    ASSET.replace("WARR-eV/TeamCraft", "someone/TeamCraft"),
    ASSET.replace("https:", "http:"),
    ASSET.replace("github.com", "example.org"),
    ASSET.replace("github.com", "github.com.example.org"),
    ASSET + "?x=1",
    ASSET.replace("/releases/download/", "/raw/main/"),
    ASSET.replace("cad-addin-0.1.0-abc1234", ".."),
    ASSET.replace("addin.zip", "addin.exe")
  ]) assert.throws(() => checkUrl(url, "WARR-eV/TeamCraft"), /release assets/, url);
});

test("the empty entry, and nothing half filled", () => {
  assert.equal(readPin('{"addin": null}'), null);
  assert.deepEqual(readPin(JSON.stringify({ addin: entry() })), entry());
  for (const text of ["{}", '{"addins": null}', '{"addin": {}}', '{"addin": ""}', '{"addin": null, "extra": 1}',
    JSON.stringify({ addin: entry({ sha256: "" }) }), JSON.stringify({ addin: entry({ tree: "abc" }) }), "no json"]) {
    assert.throws(() => readPin(text), Error, text);
  }
});

test("the committed pin file is readable", () => {
  readPin(fs.readFileSync(path.join(root, "packaging/cad-addin-pin.json"), "utf8"));
});

test("every list of the add-in's files is the same", () => {
  const quoted = (file, start, stop, quote) => {
    const text = fs.readFileSync(path.join(root, file), "utf8").split(start)[1].split(stop)[0];
    return [...text.matchAll(new RegExp(quote + "([^" + quote + "]+)" + quote, "g"))].map((m) => m[1]).sort();
  };
  const sorted = [...FILES].sort();
  assert.deepEqual(quoted("plugins/cad-addins/inventor/install.ps1", "$files = @(", ")", "'"), sorted);
  assert.deepEqual(quoted("plugins/cad-addins/inventor/pack-release.ps1", "$expected = @(", ")", "'"), sorted);
  assert.deepEqual(quoted("desktop/src/cadaddin.rs", "pub const FILES: [(&str, bool); 8] = [", "];", '"'), sorted);
});

test("the command: nothing pinned, a stale entry", () => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "cad-pin-"));
  const pin = path.join(tmp, "pin.json"), out = path.join(tmp, "out"), local = path.join(tmp, "a.zip");
  fs.writeFileSync(local, good);
  const run = () => spawnSync(process.execPath, [path.join(root, "scripts/cad-addin-pin.mjs"), "--pin", pin, "--out", out, "--zip", local],
    { encoding: "utf8", env: { ...process.env, GITHUB_OUTPUT: path.join(tmp, "output"), GITHUB_REPOSITORY: "WARR-eV/TeamCraft" } });
  fs.writeFileSync(pin, '{"addin": null}');
  let r = run();
  assert.equal(r.status, 0, r.stderr);
  assert.match(r.stdout, /WITHOUT the Inventor add-in/);
  fs.writeFileSync(pin, JSON.stringify({ addin: entry() }));
  r = run();
  assert.equal(r.status, 1);
  assert.match(r.stderr, /out of date/);
  assert.equal(fs.existsSync(out), false);
  assert.equal(fs.readFileSync(path.join(tmp, "output"), "utf8"), "bundle=false\n");
  fs.rmSync(tmp, { recursive: true });
});

console.log("cad-addin-pin: " + passed + " tests passed");
