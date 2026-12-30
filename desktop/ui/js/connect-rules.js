// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – which screen follows a failed start of the main
// window. No imports and no DOM: scripts/desktop-connect-rules.test.mjs tests
// it with plain Node.js. Used by shell.js (enterShell), connect.js
// and core.js.

/** So long after a failed attempt the app asks the server again by itself. */
export var RETRY_MS = 5000;

/** Is `now` the sign-in ({server, user id}) of `before`? Only then the
 * dialogs that were open when it expired come back (core.js). */
export function sameSignIn(before, now) {
  return !!before && !!now && before.server === now.server && before.user === now.user;
}

/**
 * The step of the connect screen after `err` ({status, message}, status 0 =
 * no HTTP answer, desktop/src/api.rs):
 *
 * * `null`: 401, core.js call() shows the sign-in itself;
 * * `"unreachable"`: the server did not answer, or a proxy or the server had
 *   a problem (5xx). The sign-in is still good – try again, do not ask for it;
 * * `"signin"`: the server refused this sign-in.
 */
export function failedStart(err, signedIn) {
  var status = err && typeof err === "object" ? err.status : undefined;
  if (status === 401) return null;
  return signedIn && (status === 0 || status >= 500) ? "unreachable" : "signin";
}
