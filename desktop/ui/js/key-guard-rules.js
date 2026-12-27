// SPDX-License-Identifier: MPL-2.0
// Keys of a dialog that another program asked for (dialog() of core.js,
// option `guardKeys`: the requests of the CAD add-ins). Its window comes to
// the front while the user types somewhere else, so an Enter or a Space
// meant for that program must not answer it, nor an Escape close it with what
// was typed into it.

/** How long after it opened such a dialog takes no Enter, Space or Escape. */
export var KEY_GUARD_MS = 1000;

/** The keys that answer or close a dialog. */
export var GUARDED = /^(Enter| |Escape)$/;

/** The rule of one dialog opened at `openedAt` (ms): `blocks(type, key,
 *  repeat, now)` says whether a `keydown` or `keyup` is to be swallowed.
 *  Enter, Space and Escape count only as a press that began in the dialog after
 *  [`KEY_GUARD_MS`]: not a press from before, held or released now. All
 *  other keys (Tab, Escape, typing) are never touched. */
export function keyGuard(openedAt) {
  var begun = {};
  return function blocks(type, key, repeat, now) {
    if (!GUARDED.test(key)) return false;
    if (type === "keyup") {
      var own = begun[key];
      begun[key] = false;
      return !own; // a button takes a Space when it is released
    }
    if (now - openedAt < KEY_GUARD_MS || (repeat && !begun[key])) return true;
    begun[key] = true;
    return false;
  };
}
