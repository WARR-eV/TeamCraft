// SPDX-License-Identifier: MPL-2.0
// The mesh request of the desktop app's 3D viewer: node scripts/desktop-preview-request.test.mjs
import assert from "node:assert/strict";
import test from "node:test";
import { previewRequests } from "../desktop/ui/js/preview-request-rules.js";

/** A Rust side that records the calls and answers `file_bytes` when told. */
function rust() {
  const calls = [], waiting = {};
  const invoke = (command, args) => {
    calls.push([command, args]);
    if (command !== "file_bytes") return Promise.resolve();
    return new Promise((resolve, reject) => { waiting[args.request] = { resolve, reject }; });
  };
  const cancelled = () => calls.filter((c) => c[0] === "preview_cancel").map((c) => c[1].request);
  return { invoke, calls, waiting, cancelled };
}

test("the request carries its number and what was asked", () => {
  const r = rust();
  previewRequests(r.invoke, 10).fetch({ kind: "mesh", id: "a" });
  assert.deepEqual(r.calls, [["file_bytes", { request: 11, kind: "mesh", id: "a" }]]);
});

test("closing gives up the running request, once", () => {
  const r = rust(), p = previewRequests(r.invoke, 0);
  p.abandon();
  p.fetch({});
  p.abandon();
  p.abandon();
  assert.deepEqual(r.cancelled(), [1]);
});

test("A, B, A: every request before the last is given up", async () => {
  const r = rust(), p = previewRequests(r.invoke, 0);
  const a = p.fetch({ view: "A" });
  p.fetch({ view: "B" });
  const again = p.fetch({ view: "A" });
  assert.deepEqual(r.cancelled(), [1, 2]);
  // a late end of the first does not forget the running one
  r.waiting[1].reject(new Error("cancelled"));
  await assert.rejects(a);
  r.waiting[3].resolve("mesh A");
  assert.equal(await again, "mesh A");
  p.abandon();
  assert.deepEqual(r.cancelled(), [1, 2], "an answered request is left alone");
});

test("after a late end the newer request can still be given up", async () => {
  const r = rust(), p = previewRequests(r.invoke, 0);
  const a = p.fetch({});
  p.fetch({});
  r.waiting[1].resolve("late");
  await a;
  p.abandon();
  assert.deepEqual(r.cancelled(), [1, 2]);
});
