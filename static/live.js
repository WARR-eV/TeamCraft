// TeamCraft – live updates of the web UI (#603, docs/src/research/live-updates.md).
//
// A signed-in page carries <meta name="tc-live" content="<cursor>">: the
// feed cursor the server took before it read the page's data
// (src/web/mod.rs WebCtx). When something changes, the page asks
// GET /live/feed?since=<cursor> what changed – with the user's own rights –
// and, when it names something the page shows, loads the page again: at
// once when that disturbs nothing, else it shows a line with *Reload*. The
// bell in the header follows every answer.
//
// One event stream per browser (GET /live/stream, wake-ups only, no data):
// the tabs elect one holder with the Web Locks API and pass its wake-ups on
// over a BroadcastChannel. Without both (an old browser; plain HTTP outside
// localhost has no Web Locks) a visible page asks the feed every 10 s
// instead – never one stream per tab, which would use up the browser's six
// connections to the server over HTTP/1.1.
//
// The rules are pure functions (TeamCraftLiveRules), tested by
// scripts/web-live-rules.test.mjs; the page wiring below needs a document.
(function (root) {
  "use strict";

  // ---- rules ---------------------------------------------------------------

  /** Changes this close together are one look at the feed (a Check in all). */
  var GATHER_MS = 300;
  /** How often a visible page asks the feed while no stream runs. */
  var POLL_MS = 10000;
  /** How often a visible page asks the feed while a stream runs (a safety net). */
  var SAFETY_MS = 60000;
  /** A page is not loaded again sooner than this after it was loaded. */
  var RELOAD_GAP_MS = 3000;
  /** The same for pages about everything (the dashboard): busy servers change it all the time. */
  var BROAD_GAP_MS = 10000;
  /** How often a changed page looks whether it can load again now. */
  var RECHECK_MS = 2000;
  /** Pauses before the stream is opened again after it failed. */
  var BACKOFF_MS = [2000, 5000, 15000, 30000, 60000];

  /** Page kinds that show a whole project group (data-tc-project). */
  var GROUP_PAGES = ["vault", "project"];
  /** Views of the vault that list check-outs across the groups. */
  var LOCK_VIEWS = ["locked", "mine"];
  /**
   * Lists bound to no group: the item list and its search, and the vault's
   * search, favorites and items without a group. They ask the server
   * (GET /live/matches) whether changed items they do not show fall into
   * them now – a new item, or one a change brought into the filter.
   */
  var LIST_KINDS = ["items", "search"];
  var LIST_VIEWS = ["search", "favorites", "none"];
  /** Most items one question about a list names (the server's limit); more: load again. */
  var MATCH_MAX = 50;

  /** What the dashboard is about: the parts, changes and groups of its activity. */
  var WORK_KINDS = ["item", "revision", "change", "change_request", "project"];

  /** Page kinds whose content is every subject of a kind (lists, activity). */
  var KIND_PAGES = {
    // the recent activity – not the assistant's or the account's own
    // entries, which every question to the assistant writes
    dashboard: WORK_KINDS,
    changes: ["change"],
    requests: ["change_request"],
    projects: ["project"]
  };

  function addOnce(list, value) {
    if (typeof value === "string" && value && list.indexOf(value) < 0) list.push(value);
  }

  /**
   * What a page shows, from what its markup declares: `page` = {kind, view,
   * project, item, change, request, rows, items, changes, requests,
   * projects} (the data-tc-* of <main>, the item numbers of its data-tc-row
   * rows and the data-live-* markers). Returns {kind, items, changes,
   * requests, projects, locks, list}: `projects` = groups shown whole (a
   * vault folder, a group's check-outs), `locks` = check-outs across the
   * groups, `list` = a list bound to no group (see LIST_KINDS).
   */
  function watchOf(page) {
    var p = page || {};
    var kind = typeof p.kind === "string" ? p.kind : "";
    var w = { kind: kind, items: [], changes: [], requests: [], projects: [], locks: false };
    addOnce(w.items, p.item);
    addOnce(w.changes, p.change);
    addOnce(w.requests, p.request);
    if (GROUP_PAGES.indexOf(kind) >= 0) addOnce(w.projects, p.project);
    w.locks = kind === "vault" && LOCK_VIEWS.indexOf(p.view) >= 0;
    w.list = LIST_KINDS.indexOf(kind) >= 0 || (kind === "vault" && LIST_VIEWS.indexOf(p.view) >= 0);
    (p.rows || []).forEach(function (v) { addOnce(w.items, v); });
    (p.items || []).forEach(function (v) { addOnce(w.items, v); });
    (p.changes || []).forEach(function (v) { addOnce(w.changes, v); });
    (p.requests || []).forEach(function (v) { addOnce(w.requests, v); });
    (p.projects || []).forEach(function (v) { addOnce(w.projects, v); });
    return w;
  }

  /** Whether one subject of the feed is something the page shows. */
  function shows(watch, s) {
    if (!s || typeof s.kind !== "string") return false;
    if (Object.prototype.hasOwnProperty.call(KIND_PAGES, watch.kind) &&
        KIND_PAGES[watch.kind].indexOf(s.kind) >= 0) return true;
    if (s.item_number && watch.items.indexOf(s.item_number) >= 0) return true;
    var itemish = s.kind === "item" || s.kind === "revision";
    if (itemish && s.project_code && watch.projects.indexOf(s.project_code) >= 0) return true;
    if (watch.locks && s.kind === "revision") return true;
    if (s.kind === "change" && s.number && watch.changes.indexOf(s.number) >= 0) return true;
    if (s.kind === "change_request" && s.number && watch.requests.indexOf(s.number) >= 0) return true;
    return false;
  }

  /**
   * Whether a feed answer makes the page out of date: a reset (the feed
   * could not catch up), a subject the page shows, or – on the
   * notifications page – another number of unread notifications than the
   * page was drawn with (`unread`).
   */
  function outdated(watch, feed, unread) {
    if (!feed || typeof feed !== "object") return false;
    if (feed.reset === true) return true;
    if (watch.kind === "notifications" && feed.bell && typeof feed.bell.unread === "number" &&
        feed.bell.unread !== unread) return true;
    return (Array.isArray(feed.subjects) ? feed.subjects : []).some(function (s) { return shows(watch, s); });
  }

  /**
   * The items a list page bound to no group asks the server about after a
   * feed answer that did not make it out of date: the items and revisions
   * named whose item it does not show – their item ids, each once. `null`
   * when there are more than MATCH_MAX (the page simply loads again); an
   * empty list for other pages.
   */
  function listCandidates(watch, feed) {
    if (!watch || !watch.list || !feed || !Array.isArray(feed.subjects)) return [];
    var ids = [];
    for (var i = 0; i < feed.subjects.length; i++) {
      var s = feed.subjects[i];
      if (!s || (s.kind !== "item" && s.kind !== "revision")) continue;
      if (typeof s.item_id !== "string" || !/^[0-9a-fA-F-]{36}$/.test(s.item_id)) continue;
      if (s.item_number && watch.items.indexOf(s.item_number) >= 0) continue;
      addOnce(ids, s.item_id);
      if (ids.length > MATCH_MAX) return null;
    }
    return ids;
  }

  /**
   * What to do with an out-of-date page now: `later` while it is hidden
   * (it loads when shown); `wait` – quietly – while a form of the page is
   * on its way or its upload runs (the page that follows shows the change;
   * the change may well be the upload's own); `notice` while loading would
   * lose or disturb something – text typed into a form, an open dialog or
   * menu, the assistant, a 3D view the user turned, a text selection, the
   * keyboard in a field – else `reload`.
   */
  function action(state) {
    var s = state || {};
    if (!s.visible) return "later";
    if (s.busy) return "wait";
    if (s.dirty || s.typing || s.dialog || s.assistant || s.viewer || s.selecting) return "notice";
    return "reload";
  }

  /** The least time between two loads of a page of this kind. */
  function gapFor(kind) {
    return kind === "dashboard" ? BROAD_GAP_MS : RELOAD_GAP_MS;
  }

  /**
   * How long to wait before loading a page again that was loaded at
   * `loadedAt`, at least `gap` ms (default RELOAD_GAP_MS) after it.
   */
  function reloadDelay(loadedAt, now, gap) {
    var age = now - loadedAt;
    if (!(age >= 0)) return 0; // a clock set back
    return Math.max(0, (typeof gap === "number" ? gap : RELOAD_GAP_MS) - age);
  }

  /**
   * Whether a form field holds something else than the page was drawn with
   * (typed text, a ticked box, another option): loading again would lose it.
   * A field typed into and emptied again, or a search in a GET form, loses
   * nothing worth a notice. `el` = {tagName, type, value, defaultValue,
   * checked, defaultChecked, options, form: {method}} as the DOM has them.
   */
  function changedFromDefault(el) {
    if (!el || typeof el.tagName !== "string") return false;
    var form = el.form;
    if (form && String(form.method || "get").toLowerCase() === "get") return false;
    var tag = el.tagName.toUpperCase();
    var type = String(el.type || "").toLowerCase();
    if (tag === "INPUT" && (type === "checkbox" || type === "radio")) return el.checked !== el.defaultChecked;
    if (tag === "INPUT" && type === "file") return !!(el.files && el.files.length);
    if (tag === "SELECT") {
      return Array.prototype.some.call(el.options || [], function (o) { return o.selected !== o.defaultSelected; });
    }
    if (tag === "INPUT" || tag === "TEXTAREA") return el.value !== el.defaultValue;
    return false;
  }

  /** The pause before the stream is opened again after `failures` failures. */
  function backoff(failures) {
    var n = Math.max(0, Math.min(failures | 0, BACKOFF_MS.length - 1));
    return BACKOFF_MS[n];
  }

  /** How often a visible page asks the feed by itself. */
  function pollEvery(streamUp) {
    return streamUp ? SAFETY_MS : POLL_MS;
  }

  /** A cursor as the server writes it ("xmin:xmax:xip,…"), within its length limit. */
  function cursorOk(c) {
    return typeof c === "string" && c.length > 0 && c.length <= 8192 && /^[0-9]+:[0-9]+:[0-9,]*$/.test(c);
  }

  root.TeamCraftLiveRules = {
    GATHER_MS: GATHER_MS, POLL_MS: POLL_MS, SAFETY_MS: SAFETY_MS, RELOAD_GAP_MS: RELOAD_GAP_MS,
    BROAD_GAP_MS: BROAD_GAP_MS, RECHECK_MS: RECHECK_MS, watchOf: watchOf, outdated: outdated,
    action: action, gapFor: gapFor, reloadDelay: reloadDelay, backoff: backoff, pollEvery: pollEvery,
    cursorOk: cursorOk, changedFromDefault: changedFromDefault, listCandidates: listCandidates,
    MATCH_MAX: MATCH_MAX
  };

  // ---- the page --------------------------------------------------------------

  if (typeof document === "undefined") return;
  var meta = document.querySelector('meta[name="tc-live"]');
  var cursor = meta && meta.getAttribute("content");
  if (!cursorOk(cursor) || typeof fetch !== "function") return;

  var TEXT = {
    changed: meta.getAttribute("data-changed") || "Changed on the server since this page was loaded.",
    reload: meta.getAttribute("data-reload") || "Reload",
    updated: meta.getAttribute("data-updated") || "Updated from the server"
  };
  var UPDATED_KEY = "tc.live.updated";
  var CHANNEL = "tc-live";
  var LOCK = "tc-live-stream";
  var here = location.pathname + location.search;
  var loadedAt = Date.now();

  var stopped = false;
  var stale = false;
  var touched = []; // fields typed into; dirty while one differs from the page as drawn
  var contentEdited = false;
  var viewerTurned = false;
  var checking = false, again = false, gatherTimer = 0, pollTimer = 0, staleTimer = 0;
  var streamUp = false;
  var channel = null, leading = null, lockAbort = null, stream = null, failures = 0, retryTimer = 0;
  // every start() is a new generation: a lock granted to an older one (a
  // request still queued when the page left) is given back at once
  var generation = 0;
  var shared = typeof BroadcastChannel === "function" && !!(navigator.locks && navigator.locks.request);

  function bellLink() { return document.querySelector('a.bell[href="/notifications"]'); }
  function unreadShown() {
    var count = document.querySelector('a.bell[href="/notifications"] .bell-count');
    var n = count ? parseInt(count.textContent, 10) : 0;
    return isNaN(n) ? 0 : n;
  }
  var unreadAtLoad = unreadShown();

  function readPage() {
    var main = document.getElementById("main");
    var d = (main && main.dataset) || {};
    var page = { kind: d.tcKind, view: d.tcView, project: d.tcProject, item: d.tcItem,
      change: d.tcChange, request: d.tcRequest, rows: [], items: [], changes: [], requests: [], projects: [] };
    function collect(selector, attr, into) {
      Array.prototype.forEach.call(document.querySelectorAll(selector), function (el) {
        into.push(el.getAttribute(attr));
      });
    }
    if (main) {
      Array.prototype.forEach.call(main.querySelectorAll("[data-tc-row]"), function (el) {
        page.rows.push(el.getAttribute("data-tc-row"));
      });
    }
    collect("[data-live-item]", "data-live-item", page.items);
    collect("[data-live-change]", "data-live-change", page.changes);
    collect("[data-live-request]", "data-live-request", page.requests);
    collect("[data-live-project]", "data-live-project", page.projects);
    return watchOf(page);
  }
  var watch = readPage();

  // ---- what loading again would disturb ----

  function touch(e) {
    var el = e.target;
    if (!isField(el)) return;
    if (el.isContentEditable) contentEdited = true;
    else if (touched.indexOf(el) < 0) touched.push(el);
  }
  document.addEventListener("input", touch, true);
  document.addEventListener("change", touch, true);

  function dirty() {
    if (contentEdited) return true;
    return touched.some(function (el) { return el.isConnected !== false && changedFromDefault(el); });
  }
  ["pointerdown", "wheel", "keydown"].forEach(function (type) {
    document.addEventListener(type, function (e) {
      if (e.target && e.target.closest && e.target.closest(".viewer-stage")) viewerTurned = true;
    }, true);
  });

  function isField(el) {
    return !!(el && el.tagName && (/^(INPUT|TEXTAREA|SELECT)$/.test(el.tagName) || el.isContentEditable));
  }

  function pageState() {
    var focused = document.activeElement;
    var toggle = document.getElementById("assistant-toggle");
    var selection = window.getSelection ? String(window.getSelection() || "") : "";
    return {
      visible: document.visibilityState !== "hidden",
      dirty: dirty(),
      busy: !!document.querySelector('form[aria-busy="true"], .upload-progress'),
      typing: isField(focused),
      dialog: !!document.querySelector("dialog[open], details.menu[open]"),
      assistant: !!(toggle && toggle.getAttribute("aria-expanded") === "true"),
      viewer: viewerTurned,
      selecting: selection.length > 0
    };
  }

  // ---- the page out of date ----

  function showNotice() {
    var main = document.getElementById("main");
    if (!main || main.querySelector(".live-notice")) return;
    var box = document.createElement("div");
    box.className = "flash flash-info live-notice";
    box.setAttribute("role", "status");
    var glyph = document.createElement("span");
    glyph.className = "glyph";
    glyph.setAttribute("aria-hidden", "true");
    glyph.textContent = "i";
    var text = document.createElement("span");
    text.textContent = TEXT.changed;
    var button = document.createElement("button");
    button.type = "button";
    button.className = "small";
    button.textContent = TEXT.reload;
    button.addEventListener("click", function () { reload(false); });
    box.appendChild(glyph);
    box.appendChild(text);
    box.appendChild(button);
    main.insertBefore(box, main.firstChild);
  }

  function reload(told) {
    if (told) {
      try { window.sessionStorage.setItem(UPDATED_KEY, here); } catch (e) { /* storage blocked */ }
    }
    stop();
    location.reload();
  }

  /** The page is out of date: load it again when that disturbs nothing. */
  function settle() {
    clearTimeout(staleTimer);
    staleTimer = 0;
    if (stopped || !stale) return;
    var todo = action(pageState());
    if (todo === "later") return; // visibilitychange calls again
    var wait = reloadDelay(loadedAt, Date.now(), gapFor(watch.kind));
    if (todo === "reload" && wait === 0) { reload(true); return; }
    if (todo === "notice") showNotice();
    staleTimer = setTimeout(settle, todo === "reload" ? wait : RECHECK_MS);
  }

  function updateBell(bell) {
    var link = bellLink();
    if (!link || !bell || typeof bell.unread !== "number") return;
    if (bell.unread === unreadShown()) return;
    link.classList.toggle("has-unread", bell.unread > 0);
    if (typeof bell.title === "string") link.setAttribute("title", bell.title);
    if (typeof bell.label === "string") link.setAttribute("aria-label", bell.label);
    var count = link.querySelector(".bell-count");
    if (bell.unread > 0) {
      if (!count) {
        count = document.createElement("span");
        count.className = "bell-count";
        link.appendChild(count);
      }
      count.textContent = String(bell.unread);
    } else if (count) {
      count.remove();
    }
  }

  // ---- asking the feed ----

  function check() {
    gatherTimer = 0;
    if (stopped) return;
    if (document.visibilityState === "hidden") { again = true; return; } // when shown
    if (checking) { again = true; return; }
    checking = true;
    again = false;
    fetch("/live/feed?since=" + encodeURIComponent(cursor), {
      credentials: "same-origin",
      cache: "no-store",
      headers: { "Accept": "application/json" }
    }).then(function (r) {
      if (r.status === 401) { stop(); return null; } // signed out
      if (!r.ok) return null;
      return r.json();
    }).then(function (feed) {
      if (!feed || stopped) return null;
      updateBell(feed.bell);
      var ask = [];
      if (outdated(watch, feed, unreadAtLoad)) {
        stale = true;
      } else if (!stale) {
        ask = listCandidates(watch, feed);
        if (ask === null) { stale = true; ask = []; } // too many to ask about
      }
      var next = cursorOk(feed.cursor) ? feed.cursor : cursor;
      if (ask.length) {
        // the cursor moves on once the question is answered: a lost answer
        // (no network, a server error) is asked again from the same cursor
        return askList(ask).then(function (answered) { if (answered) cursor = next; });
      }
      cursor = next;
      if (stale) settle();
      return null;
    }, function () { /* the next wake-up or poll tries again */ }).then(done, done);
    // whatever happened: the next change may ask again
    function done() {
      checking = false;
      if (again && !stopped && document.visibilityState !== "hidden") wake();
    }
  }

  /**
   * Asks whether items the feed named fall into this list now (its own
   * filter and page, the user's rights); out of date when one does. Resolves
   * to whether the server answered (a refusal – 400, 403, 404 – is an answer
   * too: the page cannot be asked about); never rejects.
   */
  function askList(ids) {
    var page = location.pathname + location.search;
    return fetch("/live/matches?page=" + encodeURIComponent(page) + "&ids=" + ids.join(","), {
      credentials: "same-origin",
      cache: "no-store",
      headers: { "Accept": "application/json" }
    }).then(function (r) {
      if (r.status === 401) { stop(); return { matches: [] }; } // signed out
      if (r.ok) return r.json();
      // a refusal of the question itself is an answer; busy (429), timed
      // out (408) or a server error is not
      return [400, 403, 404].indexOf(r.status) >= 0 ? { matches: [] } : null;
    }).then(function (answer) {
      if (!answer || !Array.isArray(answer.matches)) return false;
      if (answer.matches.length && !stopped) {
        stale = true;
        settle();
      }
      return true;
    }).catch(function () { return false; /* asked again at the next wake-up */ });
  }

  function wake() {
    if (stopped || gatherTimer) return;
    gatherTimer = setTimeout(check, GATHER_MS);
  }

  function schedulePoll() {
    clearTimeout(pollTimer);
    if (stopped) return;
    pollTimer = setTimeout(function () {
      if (document.visibilityState !== "hidden") wake();
      schedulePoll();
    }, pollEvery(streamUp));
  }

  function setUp(up) {
    if (streamUp === up) return;
    streamUp = up;
    schedulePoll();
  }

  // ---- the one stream of the browser ----

  function tell(message) {
    if (channel) {
      try { channel.postMessage(message); } catch (e) { /* closed */ }
    }
  }

  function openStream() {
    if (stopped || stream) return;
    var es;
    try { es = new EventSource("/live/stream"); } catch (e) { retry(); return; }
    stream = es;
    function changed() { tell({ t: "change" }); wake(); }
    es.addEventListener("ready", function () {
      failures = 0;
      setUp(true);
      tell({ t: "state", up: true });
      changed(); // caught up after (re)connecting
    });
    es.addEventListener("change", changed);
    es.onerror = function () {
      setUp(false);
      tell({ t: "state", up: false });
      // CONNECTING: the browser opens it again itself (the server's retry:)
      if (es.readyState === 2) { // CLOSED: refused (busy, signed out, a proxy)
        es.close();
        if (stream === es) stream = null;
        retry();
      }
    };
  }

  function retry() {
    clearTimeout(retryTimer);
    if (stopped) return;
    retryTimer = setTimeout(openStream, backoff(failures));
    failures += 1;
  }

  function lead() {
    var mine = generation;
    lockAbort = typeof AbortController === "function" ? new AbortController() : null;
    var options = lockAbort ? { signal: lockAbort.signal } : {};
    navigator.locks.request(LOCK, options, function () {
      if (stopped || mine !== generation) return null;
      return new Promise(function (release) {
        leading = release;
        openStream();
      });
    }).catch(function () { /* given up: the page left */ });
  }

  function stop() {
    if (stopped) return;
    stopped = true;
    clearTimeout(gatherTimer);
    clearTimeout(pollTimer);
    clearTimeout(retryTimer);
    clearTimeout(staleTimer);
    if (stream) { stream.close(); stream = null; }
    if (lockAbort) { lockAbort.abort(); lockAbort = null; }
    if (leading) { tell({ t: "state", up: false }); leading(); leading = null; }
    if (channel) { channel.close(); channel = null; }
    streamUp = false;
  }

  function start() {
    stopped = false;
    generation += 1;
    failures = 0;
    if (shared) {
      channel = new BroadcastChannel(CHANNEL);
      channel.onmessage = function (e) {
        var m = e.data || {};
        if (m.t === "change") wake();
        else if (m.t === "state") setUp(m.up === true);
        else if (m.t === "hello" && leading) tell({ t: "state", up: streamUp });
      };
      tell({ t: "hello" });
      lead();
    }
    schedulePoll();
    wake(); // anything since the page was drawn (a page from the cache)
  }

  document.addEventListener("visibilitychange", function () {
    if (document.visibilityState === "hidden" || stopped) return;
    wake();
    if (stale) settle();
  });
  // leaving: free the stream for another tab; back from the cache: again
  window.addEventListener("pagehide", stop);
  window.addEventListener("pageshow", function (e) {
    if (!e.persisted || !stopped) return;
    start();
    if (stale) settle();
  });

  // after a reload of our own: say so for a moment
  try {
    if (window.sessionStorage.getItem(UPDATED_KEY) === here) {
      window.sessionStorage.removeItem(UPDATED_KEY);
      var note = document.createElement("div");
      note.className = "live-updated";
      note.setAttribute("role", "status");
      note.textContent = TEXT.updated;
      document.body.appendChild(note);
      setTimeout(function () { note.remove(); }, 2500);
    }
  } catch (e) { /* storage blocked */ }

  start();
})(typeof window !== "undefined" ? window : globalThis);
