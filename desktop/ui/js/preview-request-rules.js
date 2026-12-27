// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – the mesh request of the 3D viewer on screen: at most one,
// numbered, so the Rust side can end exactly this one (`preview_cancel`) and
// its connection to the server. No imports, no DOM; tested by
// scripts/desktop-preview-request.test.mjs.

/** `invoke(command, args)` asks the Rust side; the numbers go up from `first`. */
export function previewRequests(invoke, first) {
  var last = first, running = 0;

  /** Gives up the running request; one that has answered is left alone. */
  function abandon() {
    if (!running) return;
    var request = running;
    running = 0;
    Promise.resolve(invoke("preview_cancel", { request: request })).catch(function () {});
  }

  /** `file_bytes` with `args`, in place of the request before. */
  function fetch(args) {
    abandon();
    var request = running = ++last;
    function done() { if (running === request) running = 0; }
    return invoke("file_bytes", Object.assign({ request: request }, args))
      .then(function (bytes) { done(); return bytes; }, function (e) { done(); throw e; });
  }

  return { fetch: fetch, abandon: abandon };
}
