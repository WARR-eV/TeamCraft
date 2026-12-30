// SPDX-License-Identifier: MPL-2.0
// Unit tests of TeamCraftSpaceMouse (shared/js/space-mouse.js): the reports of
// a 3D mouse, the mapping of its axes (dead zone, invert, speed) and the
// camera arithmetic (#380). Plain Node.js, no packages; run by the CI job `ui`:
//
//   node scripts/viewer-space-mouse.test.mjs
//
// The reports are built from the documented layout (docs/src/research/3d-mouse.md).
// None of them is a recording of a device.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

const file = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../shared/js/space-mouse.js");
const sandbox = { window: {} };
vm.runInNewContext(fs.readFileSync(file, "utf8"), sandbox, { filename: file });
const space = sandbox.window.TeamCraftSpaceMouse;
// values of the sandbox's realm as plain values of this one
const plain = (v) => JSON.parse(JSON.stringify(v));
const near = (a, b, what) => assert.ok(Math.abs(a - b) < 1e-6, `${what}: ${a} is not ${b}`);

// signed 16 bit values, little endian, as the reports hold them
function int16(...values) {
  const out = new Uint8Array(values.length * 2);
  const view = new DataView(out.buffer);
  values.forEach((v, i) => view.setInt16(i * 2, v, true));
  return out;
}

// report 1: translation; report 2: rotation; newer devices: all six in report 1
assert.deepEqual(plain(space.decode(1, int16(350, -350, 1))), { translation: [350, -350, 1] });
assert.deepEqual(plain(space.decode(2, int16(-2, 3, -4))), { rotation: [-2, 3, -4] });
assert.deepEqual(plain(space.decode(1, int16(1, 2, 3, 4, 5, 6))), { translation: [1, 2, 3], rotation: [4, 5, 6] });
// report 3: one bit per button
assert.deepEqual(plain(space.decode(3, new Uint8Array([0b10, 0b100]))), { buttons: [1, 10] });
// what cannot be read is nothing
for (const [id, bytes] of [[1, new Uint8Array(5)], [2, new Uint8Array(0)], [3, new Uint8Array(0)], [9, int16(1, 2, 3)], [1, null], [1, undefined]]) {
  assert.equal(space.decode(id, bytes), null, `report ${id}`);
}
// the desktop app hands arrays over, not Uint8Arrays
assert.deepEqual(plain(space.decode(2, Array.from(int16(-1, 0, 0)))), { rotation: [-1, 0, 0] });

// only the listed devices
assert.equal(space.find(0x046d, 0xc626).name, "SpaceNavigator");
assert.equal(space.find(0x046d, 0xc52b), null);

// a reader keeps the axes between reports and gives each press once
const two = space.reader(space.find(0x046d, 0xc626));
two.report(1, int16(10, 20, 30));
assert.deepEqual(plain(two.report(2, int16(40, 50, 60))), { raw: [10, 20, 30, 40, 50, 60], actions: [] });
assert.deepEqual(plain(two.report(3, new Uint8Array([1])).actions), ["fit"]);
assert.deepEqual(plain(two.report(3, new Uint8Array([3])).actions), ["next"], "the first is still held");
assert.deepEqual(plain(two.report(3, new Uint8Array([0])).actions), []);
assert.equal(two.report(7, int16(1, 1, 1)), null);
const enterprise = space.reader(space.find(0x256f, 0xc633));
assert.deepEqual(plain(enterprise.report(3, new Uint8Array([0b00110110, 0b100])).actions), ["fit", "top", "right", "front", "iso"]);

// settings: the defaults, and nothing out of range
const defaults = space.normalize(null);
assert.deepEqual(plain(defaults), {
  enabled: true, speed: 100, orbit: "view", stopAtModel: false,
  invert: [false, false, false, false, false, false], axisSpeed: [100, 100, 100, 100, 100, 100]
});
assert.deepEqual(plain(space.normalize("not json")), plain(defaults));
const odd = space.normalize('{"speed": 100000, "axisSpeed": [1, "x", -5, null, 250], "orbit": "moon", "enabled": false}');
assert.equal(odd.speed, 400);
assert.deepEqual(plain(odd.axisSpeed), [10, 100, 100, 100, 250, 100]);
assert.equal(odd.orbit, "view");
assert.equal(odd.enabled, false);

// dead zone: at rest and close to it nothing moves; full deflection is 1
assert.deepEqual(plain(space.motion([0, 0, 0, 0, 0, 0], defaults)), [0, 0, 0, 0, 0, 0]);
assert.deepEqual(plain(space.motion([28, -28, 28, -28, 28, -28], defaults)), [0, 0, 0, 0, 0, 0]);
near(space.motion([350, 0, 0, 0, 0, 0], defaults)[0], 1, "full");
near(space.motion([-5000, 0, 0, 0, 0, 0], defaults)[0], -1, "beyond full");

// the axis table: a report has x right, y toward the user, z down
near(space.motion([0, 0, -350, 0, 0, 0], defaults)[1], 1, "lifted: up");
near(space.motion([0, 350, 0, 0, 0, 0], defaults)[2], 1, "pulled: toward the user");
near(space.motion([0, 0, 0, 350, 0, 0], defaults)[3], 1, "tilt");
near(space.motion([0, 0, 0, 0, 0, 350], defaults)[4], -1, "twist");
near(space.motion([0, 0, 0, 0, 350, 0], defaults)[5], 1, "roll");

// speed and invert, per axis
const tuned = space.normalize({ speed: 200, axisSpeed: [50, 100, 100, 100, 100, 100], invert: [true] });
near(space.motion([350, 0, 0, 0, 0, 0], tuned)[0], -1, "half of double, inverted");

// camera: turning about the screen's vertical axis of a level view is yaw
const level = { yaw: 0.3, pitch: 0, roll: 0 };
const turned = space.turn(level, 0, 0.2, 0);
near(turned.yaw, 0.5, "yaw");
near(turned.pitch, 0, "pitch");
near(turned.roll, 0, "roll");
near(space.turn(level, 0.2, 0, 0).pitch, 0.2, "tilt is pitch");
near(space.turn(level, 0, 0, 0.2).roll, 0.2, "roll");
assert.equal(space.turn(level, 0, 0, 0), level, "nothing to do");
assert.equal(space.turn(level, NaN, 0, 0), level);
assert.equal(space.turn(level, Infinity, 0, 0), level);
// straight from above and many turns in a row stay finite
let o = { yaw: -0.6, pitch: 0.45, roll: 0 };
for (let i = 0; i < 500; i++) o = space.turn(o, 0.05, 0.03, -0.02);
assert.ok([o.yaw, o.pitch, o.roll].every(Number.isFinite));
const top = space.turn({ yaw: 0, pitch: 0, roll: 0 }, Math.PI / 2, 0, 0);
near(top.pitch, Math.PI / 2, "from above");

// orbit: the pivot stays where it is on the screen
const identity = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1];
// a quarter turn about y, column-major
const quarter = [0, 0, -1, 0, 0, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0, 1];
const center = [1, 2, 3], pivot = [4, 2, 3];
const moved = space.orbit(center, pivot, identity, quarter);
const seen = (m, c) => [0, 1, 2].map((r) => [0, 1, 2].reduce((sum, i) => sum + m[i * 4 + r] * (pivot[i] - c[i]), 0));
seen(quarter, moved).forEach((v, i) => near(v, seen(identity, center)[i], "pivot " + i));
assert.equal(space.orbit(center, [NaN, 0, 0], identity, quarter), center);

// zooming stops in front of the model's surface
near(space.stopFactor(0.5, 10, 20, 1), 1 - 9 / 20, "limited");
near(space.stopFactor(0.9, 10, 20, 1), 0.9, "far enough");
near(space.stopFactor(0.5, 0.5, 20, 1), 1, "already there: no nearer");
near(space.stopFactor(1.2, 0.5, 20, 1), 1.2, "away is always possible");
near(space.stopFactor(0.5, NaN, 20, 1), 0.5, "no depth, no limit");

console.log("viewer-space-mouse: ok");
