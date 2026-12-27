// SPDX-License-Identifier: MPL-2.0
// Fetches the built Inventor add-in that packaging/cad-addin-pin.json pins and
// puts its files where `tauri.cad-addins.conf.json` bundles them
// (release.yml, the Windows x64 installers). CI cannot build the add-in: it
// has no Inventor API assembly, and must not get one.
//
//   node scripts/cad-addin-pin.mjs --out desktop/cad-addins/inventor
//        [--pin packaging/cad-addin-pin.json] [--zip local.zip]
//
// Without an entry it says so and writes nothing. With one, every mismatch
// ends with an error – never a silent build without the add-in: the address
// must be a release asset of this repository, the download must have the
// pinned SHA-256, the zip exactly the add-in's files, and plugins/cad-addins
// must still be the tree the add-in was built from. `--zip` checks a local
// file in place of the download (to try an entry before it is published).
//
// Plain Node.js, no packages; tests: scripts/cad-addin-pin.test.mjs.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { inflateRawSync } from "node:zlib";

/** The add-in's files: the list of install.ps1, pack-release.ps1 and
 *  desktop/src/cadaddin.rs (a test compares them). */
export const FILES = [
  "TeamCraft.Inventor.addin",
  "TeamCraft.Inventor.dll",
  "TeamCraft.Inventor.deps.json",
  "TeamCraft.Inventor.pdb",
  "TeamCraft.Cad.Core.dll",
  "TeamCraft.Cad.Core.pdb",
  "TeamCraft.Cad.Windows.dll",
  "TeamCraft.Cad.Windows.pdb"
];

const LIMIT = 50 * 1024 * 1024;
const FIELDS = ["url", "sha256", "version", "tree"];

/** The entry of the pin file's text, or null when it pins nothing. */
export function readPin(text) {
  const pin = JSON.parse(text);
  if (!pin || typeof pin !== "object" || Array.isArray(pin) || !("addin" in pin) ||
      Object.keys(pin).some((k) => k !== "comment" && k !== "addin")) {
    throw new Error('the pin file holds "comment" and "addin" only');
  }
  const e = pin.addin;
  if (e === null) return null;
  if (typeof e !== "object" || Object.keys(e).sort().join() !== [...FIELDS].sort().join() ||
      FIELDS.some((f) => typeof e[f] !== "string" || !e[f])) {
    throw new Error('"addin" is null or has exactly ' + FIELDS.join(", "));
  }
  if (!/^[0-9a-f]{64}$/.test(e.sha256)) throw new Error("sha256 is 64 lower-case hex digits");
  if (!/^[0-9a-f]{40}$/.test(e.tree)) throw new Error("tree is the 40 hex digits of a git tree");
  return e;
}

/** Only a release asset of `repo` (owner/name) is downloaded. */
export function checkUrl(url, repo) {
  const m = /^https:\/\/github\.com\/([A-Za-z0-9._-]+\/[A-Za-z0-9._-]+)\/releases\/download\/([A-Za-z0-9._-]+)\/([A-Za-z0-9._-]+\.zip)$/.exec(url);
  if (!m || m[1].toLowerCase() !== repo.toLowerCase() || [m[2], m[3]].some((p) => p.startsWith("."))) {
    throw new Error("not a zip among the release assets of " + repo + ": " + url);
  }
}

/** The pinned add-in must be the one of the source being built. */
export function checkTree(entry, tree) {
  if (entry.tree !== tree) {
    throw new Error("the pinned add-in is out of date: it was built from the tree " + entry.tree +
      " of plugins/cad-addins, this source has " + tree + ". Build it again with " +
      "plugins/cad-addins/inventor/pack-release.ps1 on a computer with Inventor and update " +
      "packaging/cad-addin-pin.json (or set \"addin\": null to release without it).");
  }
}

/** The files of a zip archive as a Map name → content. Refuses anything that
 *  is not exactly the add-in: other names, folders, paths, twice the same. */
export function readArchive(zip) {
  let end = zip.length - 22;
  while (end >= 0 && zip.readUInt32LE(end) !== 0x06054b50) end -= 1;
  if (end < 0) throw new Error("not a zip file");
  const count = zip.readUInt16LE(end + 10);
  let at = zip.readUInt32LE(end + 16);
  const files = new Map();
  for (let i = 0; i < count; i += 1) {
    if (zip.readUInt32LE(at) !== 0x02014b50) throw new Error("damaged zip file");
    const flags = zip.readUInt16LE(at + 8), method = zip.readUInt16LE(at + 10);
    const packed = zip.readUInt32LE(at + 20), size = zip.readUInt32LE(at + 24);
    const nameLength = zip.readUInt16LE(at + 28);
    const local = zip.readUInt32LE(at + 42);
    const name = zip.toString("utf8", at + 46, at + 46 + nameLength);
    at += 46 + nameLength + zip.readUInt16LE(at + 30) + zip.readUInt16LE(at + 32);
    if (/[\\/:]|\.\./.test(name)) throw new Error("a path in the zip: " + name);
    if (!FILES.includes(name)) throw new Error("not a file of the add-in: " + name);
    if (files.has(name)) throw new Error("twice in the zip: " + name);
    if ((flags & 1) || (method !== 0 && method !== 8) || size > LIMIT) throw new Error("unexpected zip entry: " + name);
    const data = local + 30 + zip.readUInt16LE(local + 26) + zip.readUInt16LE(local + 28);
    const raw = zip.subarray(data, data + packed);
    const content = method === 0 ? raw : inflateRawSync(raw, { maxOutputLength: LIMIT });
    if (content.length !== size) throw new Error("damaged zip entry: " + name);
    files.set(name, content);
  }
  const missing = FILES.filter((f) => !files.has(f));
  if (missing.length) throw new Error("missing in the zip: " + missing.join(", "));
  return files;
}

/** Hash, content and version of the downloaded zip against the entry. */
export function checkArchive(zip, entry) {
  const hash = createHash("sha256").update(zip).digest("hex");
  if (hash !== entry.sha256) throw new Error("SHA-256 of the download is " + hash + ", pinned is " + entry.sha256);
  const files = readArchive(zip);
  const deps = JSON.parse(files.get("TeamCraft.Inventor.deps.json").toString("utf8").replace(/^\uFEFF/, ""));
  if (!Object.keys(deps.libraries || {}).includes("TeamCraft.Inventor/" + entry.version)) {
    throw new Error("the add-in in the zip is not version " + entry.version);
  }
  return files;
}

async function download(url) {
  const res = await fetch(url);
  if (!res.ok) throw new Error("download failed (" + res.status + "): " + url);
  const zip = Buffer.from(await res.arrayBuffer());
  if (zip.length > LIMIT) throw new Error("the download is too large");
  return zip;
}

async function main(args) {
  const option = (name, fallback) => {
    const i = args.indexOf(name);
    return i === -1 ? fallback : args[i + 1];
  };
  const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
  const out = option("--out");
  if (!out) throw new Error("--out <folder> is missing");
  const report = (bundle) => {
    if (process.env.GITHUB_OUTPUT) fs.appendFileSync(process.env.GITHUB_OUTPUT, "bundle=" + bundle + "\n");
  };
  const entry = readPin(fs.readFileSync(option("--pin", path.join(root, "packaging/cad-addin-pin.json")), "utf8"));
  if (!entry) {
    console.log("::notice::No CAD add-in is pinned (packaging/cad-addin-pin.json): the installers are built WITHOUT the Inventor add-in.");
    report(false);
    return;
  }
  checkUrl(entry.url, process.env.GITHUB_REPOSITORY || "WARR-eV/TeamCraft");
  checkTree(entry, execFileSync("git", ["rev-parse", "HEAD:plugins/cad-addins"], { cwd: root, encoding: "utf8" }).trim());
  const local = option("--zip");
  const files = checkArchive(local ? fs.readFileSync(local) : await download(entry.url), entry);
  fs.mkdirSync(out, { recursive: true });
  // the whole folder is bundled: nothing else may lie in it
  const others = fs.readdirSync(out).filter((f) => !FILES.includes(f));
  if (others.length) throw new Error(out + " holds other files: " + others.join(", "));
  for (const [name, content] of files) fs.writeFileSync(path.join(out, name), content);
  console.log("CAD add-in " + entry.version + " (tree " + entry.tree + ") put into " + out);
  report(true);
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2)).catch((e) => {
    console.error("::error::CAD add-in: " + e.message);
    process.exit(1);
  });
}
