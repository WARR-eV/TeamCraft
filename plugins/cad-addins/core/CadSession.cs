// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading;

namespace TeamCraft.Cad
{
    /// <summary>Where the add-in stands with the desktop app.</summary>
    public enum LinkState
    {
        /// <summary>Trying to reach the desktop app.</summary>
        Connecting,

        /// <summary>The desktop app is not running (or not reachable); retried with a growing pause.</summary>
        NotRunning,

        /// <summary>Connected and greeted.</summary>
        Connected,

        /// <summary>The desktop app refused this add-in (another protocol version); retried like <see cref="NotRunning"/>.</summary>
        Refused,
    }

    /// <summary>A document as the panel shows it.</summary>
    public sealed class DocView
    {
        internal DocView(string path, DocState? state, string summary, bool changed, bool notSaved, bool oldInCad)
        {
            Path = path;
            State = state;
            Summary = summary;
            Changed = changed;
            NotSaved = notSaved;
            OldInCad = oldInCad;
            Attention = Advice.AttentionOf(state, changed, notSaved, oldInCad);
            Step = Advice.StepOf(state, changed, oldInCad);
        }

        /// <summary>The document's file.</summary>
        public string Path { get; }

        /// <summary>The file name.</summary>
        public string Name => CadSession.FileName(Path);

        /// <summary>The state from the desktop app; <c>null</c> while unknown.</summary>
        public DocState? State { get; }

        /// <summary>The glyph in the list.</summary>
        public DocMark Mark => State?.Mark ?? DocMark.Unknown;

        /// <summary>The line the panel shows.</summary>
        public string Summary { get; }

        /// <summary>The user changed it since it was opened or last checked in.</summary>
        public bool Changed { get; }

        /// <summary>The last save left it out.</summary>
        public bool NotSaved { get; }

        /// <summary>TeamCraft got a newer version; the CAD program still shows the one it loaded before.</summary>
        public bool OldInCad { get; }

        /// <summary>Why it needs the user's attention.</summary>
        public Attention Attention { get; }

        /// <summary>The one next step to offer.</summary>
        public DocStep Step { get; }
    }

    /// <summary>
    /// One CAD program's link to the TeamCraft desktop app: tracks the open
    /// documents, keeps the desktop app's watch list in step, warns before an
    /// unsafe change or save and sends the user's requests.
    /// <para>
    /// Single-threaded: every public member is called on the CAD program's
    /// user-interface thread, and the transport's callbacks are moved there
    /// through <see cref="ICadHost.Post"/>. Nothing here throws into the CAD
    /// program for a missing desktop app – the add-in then only warns about
    /// read-only files and offers to start TeamCraft.
    /// </para>
    /// </summary>
    public sealed partial class CadSession : IDisposable
    {
        /// <summary>Pauses between attempts to reach the desktop app; the last one repeats.</summary>
        public static readonly IReadOnlyList<TimeSpan> Backoff =
            new[] { 1, 2, 4, 8, 15, 30 }.Select(s => TimeSpan.FromSeconds(s)).ToArray();

        /// <summary>A request without an answer is given up after this time.</summary>
        public static readonly TimeSpan AnswerTime = TimeSpan.FromSeconds(20);

        /// <summary>The hint to answer in the TeamCraft window ends by itself after this time.</summary>
        public static readonly TimeSpan HintTime = TimeSpan.FromMinutes(2);

        /// <summary>Files TeamCraft replaced within this time are offered for loading again in one question.</summary>
        public static readonly TimeSpan ReloadDelay = TimeSpan.FromMilliseconds(1200);

        /// <summary>Documents opened or closed within this time go out in one <c>watch</c> line.</summary>
        public static readonly TimeSpan FlushDelay = TimeSpan.FromMilliseconds(200);

        private readonly ICadHost host;
        private readonly ICadTransport transport;
        private readonly string cad;
        private readonly string cadVersion;
        private readonly string addinVersion;
        private readonly IEqualityComparer<string> paths;
        private readonly Dictionary<string, Doc> docs;
        private readonly List<Doc> order = new List<Doc>();
        private readonly List<string> addQueue = new List<string>();
        private readonly List<string> removeQueue = new List<string>();
        // the states of closed files the desktop app still watches: it sends a
        // state only when it changes, not again for a file opened once more
        private readonly Dictionary<string, DocState?> parked = new Dictionary<string, DocState?>(StringComparer.OrdinalIgnoreCase);
        private readonly Dictionary<long, Pending> intents = new Dictionary<long, Pending>();
        private Attempt? attempt;
        private int failures;
        private IDisposable? retry;
        private IDisposable? flush;
        private bool refused;
        private bool disposed;
        private bool opening;
        private long lastIntent;
        private readonly List<Doc> toWarn = new List<Doc>();
        private IReadOnlyList<string> capabilities = Array.Empty<string>();
        private bool reloadWanted;
        private bool reloadDue;
        // each file in the CAD program's memory as it was when loaded or last saved by it
        private readonly Dictionary<string, string> stamps;
        // old in the CAD program's memory: a closed document stays there while
        // another uses it, so this outlives Closed and ends with a reload or
        // when Sync no longer finds the file in memory
        private readonly HashSet<string> oldPaths;
        private IDisposable? reload;
        private IDisposable? overdue;
        private string? within;
        private string? active;
        private string? problem;

        /// <summary>
        /// A session of one CAD program. <paramref name="paths"/> compares
        /// file paths (default: ignoring case, as on Windows).
        /// </summary>
        public CadSession(
            ICadHost host,
            ICadTransport transport,
            string cad,
            string cadVersion,
            string addinVersion,
            IEqualityComparer<string>? paths = null)
        {
            this.host = host;
            this.transport = transport;
            this.cad = cad;
            this.cadVersion = cadVersion;
            this.addinVersion = addinVersion;
            this.paths = paths ?? StringComparer.OrdinalIgnoreCase;
            docs = new Dictionary<string, Doc>(this.paths);
            muted = new HashSet<string>(this.paths);
            toldOnce = new HashSet<string>(this.paths);
            toldOffline = new HashSet<string>(this.paths);
            saveWhenMine = new HashSet<string>(this.paths);
            notSavedLate = new HashSet<string>(this.paths);
            stamps = new Dictionary<string, string>(this.paths);
            oldPaths = new HashSet<string>(this.paths);
            skipUnsafeSaves = Options.SkipUnsafeSaves(host.ReadOptions());
        }

        /// <summary>Something the panel shows changed (on the user-interface thread).</summary>
        public event Action? Changed;

        /// <summary>Where the add-in stands with the desktop app.</summary>
        public LinkState Link { get; private set; } = LinkState.Connecting;

        /// <summary>Somebody is signed in to the desktop app.</summary>
        public bool SignedIn { get; private set; }

        /// <summary>Their display name.</summary>
        public string? User { get; private set; }

        /// <summary>The TeamCraft server answers the desktop app.</summary>
        public bool ServerReachable { get; private set; }

        /// <summary>
        /// The last thing the panel should tell: the desktop app's answer to a
        /// request or a refusal – shown while the document it is about, or the
        /// one that was active when it came (an assembly while one of its parts
        /// is edited in place), is active, until the check-out or the state
        /// the request was about changes – or a word about the link (starting
        /// TeamCraft), until the link is back.
        /// </summary>
        public string? Notice => notice != null && (noticePath == null || Same(active, noticePath) || SameOrNone(active, noticeFrom)) ? notice : null;

        private string? notice;
        private string? noticePath;
        private string? noticeFrom;

        // the request whose "… in the TeamCraft window" the notice shows: the
        // desktop app does not say how the user answered, so the files say it
        private Pending? waiting;
        private IDisposable? hint;

        private void Tell(string? text, string? path = null)
        {
            waiting = null;
            unsavedNamed = null;
            hint?.Dispose();
            hint = null;
            notice = text;
            noticePath = string.IsNullOrEmpty(path) ? null : path;
            noticeFrom = active;
        }

        // the files the notice calls unsaved, and what of it stays true once
        // they all are saved
        private HashSet<string>? unsavedNamed;
        private string? afterSaved;

        private void TellUnsaved(string text, string about, IEnumerable<string> unsaved, string? stays = null)
        {
            Tell(text, about);
            unsavedNamed = new HashSet<string>(unsaved, paths);
            afterSaved = stays;
        }

        // one of them was saved, or left the program: true when the notice changed
        private bool Settled(string path)
        {
            if (unsavedNamed == null || !unsavedNamed.Remove(path) || unsavedNamed.Count > 0)
            {
                return false;
            }
            Tell(afterSaved, noticePath);
            return true;
        }

        private bool Same(string? a, string? b) => a != null && b != null && paths.Equals(a, b);

        private bool SameOrNone(string? a, string? b) => (a == null && b == null) || Same(a, b);

        /// <summary>The panel's first line: the link to the desktop app.</summary>
        public string LinkText => Link switch
        {
            LinkState.Connected when !SignedIn => "TeamCraft is running, but nobody is signed in.",
            LinkState.Connected when !ServerReachable =>
                "TeamCraft has no connection to the server – the states are what this computer knows.",
            LinkState.Connected => $"TeamCraft: signed in as {User}",
            LinkState.Connecting => "Connecting to TeamCraft…",
            LinkState.Refused => problem ?? "TeamCraft refused the add-in.",
            _ when Desktop().TurnedOff => TurnedOffText,
            _ => problem == null ? "TeamCraft is not running." : $"Not connected to TeamCraft: {problem}",
        };

        /// <summary>What the add-in says while the desktop app's organization turned the add-ins off.</summary>
        public const string TurnedOffText =
            "Your organization turned off the TeamCraft add-ins for CAD programs on this computer (policy CadAddins) – "
            + "the add-in shows no states and cannot check files out or in.";

        /// <summary>
        /// The desktop app is not running (nothing answered, not even a
        /// refusal), the add-in knows where it is, and it serves add-ins (the policy <c>CadAddins</c> did not turn them off).
        /// </summary>
        public bool CanStartDesktop => Link != LinkState.Connected && problem == null && Desktop().CanStart;

        private string? DesktopExe => Desktop().Exe;

        // cad-link.json, read once per question
        private (string? Exe, bool TurnedOff, bool CanStart) Desktop()
        {
            var info = host.ReadDesktopInfo();
            var exe = LaunchInfo.Exe(info);
            var off = LaunchInfo.TurnedOff(info);
            return (exe, off, exe != null && !off);
        }

        /// <summary>The open documents in the order they were opened.</summary>
        public IReadOnlyList<DocView> Documents => order.Select(View).ToList();

        /// <summary>The active document; <c>null</c> when none is active or it was never saved.</summary>
        public DocView? Active => active != null && docs.TryGetValue(active, out var d) ? View(d) : null;

        /// <summary>The assembly the active document is edited in place in; <c>null</c> when it has its own window.</summary>
        public string? Within => active == null ? null : within;

        /// <summary>
        /// The desktop app is connected and takes this action beyond the first
        /// four (<c>capabilities</c> in its <c>welcome</c>).
        /// </summary>
        public bool Offers(string capability) => Link == LinkState.Connected && capabilities.Contains(capability);

        /// <summary>The open files the user can check out now.</summary>
        public IReadOnlyList<string> CanCheckOut => order.Where(d => ButtonsFor(d.Path).CheckOut).Select(d => d.Path).ToList();

        /// <summary>How many open files the server has a newer version of (without the ones changed here too).</summary>
        public int OutdatedCount => order.Count(IsOutdated);

        /// <summary>The open files TeamCraft replaced on disk since they were loaded.</summary>
        public IReadOnlyList<string> OldInCad => order.Where(d => d.OldInCad).Select(d => d.Path).ToList();

        private static bool IsOutdated(Doc d) => d.State != null && d.State.Managed && (d.State.File == "outdated" || d.State.File == "missing");

        /// <summary>One open document.</summary>
        public DocView? Find(string path) => docs.TryGetValue(path, out var d) ? View(d) : null;

        /// <summary>The buttons for a document: those of its state while the desktop app is connected, none otherwise.</summary>
        public Buttons ButtonsFor(string? path) =>
            Link == LinkState.Connected && path != null && docs.TryGetValue(path, out var d) && d.State != null
                ? d.State.Buttons
                : Buttons.None;

        /// <summary>The file name of a path (either separator).</summary>
        public static string FileName(string path)
        {
            var i = path.LastIndexOfAny(new[] { '\\', '/' });
            return i < 0 ? path : path.Substring(i + 1);
        }

        // -------------------------------------------------------------------
        // The link
        // -------------------------------------------------------------------

        /// <summary>Starts reaching the desktop app.</summary>
        public void Start()
        {
            if (attempt == null && retry == null)
            {
                Connect();
            }
        }

        private void Connect()
        {
            if (disposed)
            {
                return;
            }
            retry?.Dispose();
            retry = null;
            var a = new Attempt(this);
            attempt = a;
            try
            {
                transport.Open(a);
            }
            catch (Exception e)
            {
                a.Closed(e.Message);
            }
        }

        private void OnOpened()
        {
            refused = false;
            problem = null;
            Link = LinkState.Connecting;
            transport.Send(Protocol.Hello(cad, cadVersion, addinVersion));
            Raise();
        }

        private void OnLine(string line)
        {
            switch (Protocol.Parse(line))
            {
                case Welcome w:
                    OnWelcome(w);
                    break;
                case StateMessage m:
                    OnState(m.State);
                    break;
                case IntentAck ack:
                    string? about = null;
                    var earlier = waiting;
                    Pending? taken = null;
                    if (intents.TryGetValue(ack.Id, out var pending))
                    {
                        intents.Remove(ack.Id);
                        about = pending.Path;
                        if (!ack.Ok)
                        {
                            GiveUp(pending);
                        }
                        WatchAnswers();
                        taken = ack.Ok ? pending : null;
                    }
                    Tell(ack.Text, about);
                    if (taken != null)
                    {
                        AwaitAnswer(taken, earlier);
                    }
                    Raise();
                    break;
                case OpenRequest o:
                    OnOpen(o);
                    break;
                case ErrorMessage e:
                    // a refused line has no id: no request waits any longer
                    GiveUpAll();
                    Tell(e.Text);
                    if (e.Fatal)
                    {
                        // the desktop app ends the connection now
                        refused = true;
                        problem = e.Text;
                    }
                    Raise();
                    break;
            }
        }

        private void OnWelcome(Welcome w)
        {
            if (w.Version != Protocol.Version)
            {
                refused = true;
                problem = w.Version > Protocol.Version
                    ? "This TeamCraft speaks a newer protocol – update the TeamCraft add-in."
                    : "This TeamCraft is too old for the add-in – update TeamCraft.";
                transport.Close();
                OnClosed(problem);
                return;
            }
            Link = LinkState.Connected;
            failures = 0;
            problem = null;
            // "Starting TeamCraft…", "not running": the link is back
            if (noticePath == null)
            {
                Tell(null);
            }
            capabilities = w.Capabilities;
            toldOffline.Clear();
            SignedIn = w.SignedIn;
            User = w.User;
            ServerReachable = w.ServerReachable;
            // the desktop app starts the watch list from scratch on hello
            addQueue.Clear();
            removeQueue.Clear();
            parked.Clear();
            flush?.Dispose();
            flush = null;
            foreach (var line in Protocol.Watch(order.Select(d => d.Path), Array.Empty<string>()))
            {
                transport.Send(line);
            }
            Raise();
        }

        private void OnClosed(string? why)
        {
            attempt = null;
            Link = refused ? LinkState.Refused : LinkState.NotRunning;
            if (!refused)
            {
                problem = why;
            }
            SignedIn = false;
            User = null;
            ServerReachable = false;
            // without the desktop app the states go stale: forget them, and
            // its answers to requests with them
            foreach (var d in order)
            {
                d.LastUnsafe = d.State?.WarnOnChange ?? d.LastUnsafe;
                d.State = null;
            }
            if (noticePath != null || waiting != null)
            {
                Tell(null);
            }
            GiveUpAll();
            saveWhenMine.Clear();
            capabilities = Array.Empty<string>();
            reloadWanted = false;
            addQueue.Clear();
            removeQueue.Clear();
            parked.Clear();
            flush?.Dispose();
            flush = null;
            ScheduleRetry();
            Raise();
        }

        private void ScheduleRetry()
        {
            if (disposed)
            {
                return;
            }
            var delay = Backoff[Math.Min(failures, Backoff.Count - 1)];
            failures++;
            retry?.Dispose();
            retry = host.Schedule(delay, () =>
            {
                retry = null;
                Connect();
            });
        }

        private void OnState(DocState s)
        {
            if (!docs.TryGetValue(s.Path, out var doc))
            {
                if (parked.ContainsKey(s.Path))
                {
                    parked[s.Path] = s;
                }
                return;
            }
            var before = doc.State;
            doc.State = s;
            doc.LastUnsafe = false;
            // the request the notice is about was done (checked out, checked
            // in, got): the notice has had its say
            // (a request about several files waits for all of them, see Done)
            if (waiting?.Action != "get_outdated" && waiting?.Action != "check_out_many" && waiting?.Action != "check_in_all"
                && noticePath != null && paths.Equals(noticePath, doc.Path) && before != null && Moved(before, s))
            {
                Tell(null);
            }
            // safe to change before, not any more (its check-out ended – checked
            // in, discarded, released – while the document stayed open): the
            // next change warns again and a save asks again
            if (before != null && !before.WarnOnChange && s.WarnOnChange)
            {
                doc.Rearm();
                muted.Remove(doc.Path);
                toldOnce.Remove(doc.Path);
            }
            // changed before the state was known
            if (doc.Unwarned)
            {
                MaybeWarn(doc);
            }
            // a conflict also ends by the user's own check-in, which leaves the file as it is
            if (before != null && Advice.Behind(before) && s.File == "up_to_date" && !(before.File == "conflict" && Unchanged(doc.Path)))
            {
                // TeamCraft replaced the file: the CAD program still shows the old one
                oldPaths.Add(doc.Path);
                doc.OldInCad = true;
                if (reloadWanted)
                {
                    ScheduleReload();
                }
            }
            if (before != null && before.LockMe && before.File == "modified" && s.File == "up_to_date")
            {
                // checked in: nothing of the user's is left to check in
                doc.Changed = false;
                if ((waiting?.Action == "check_in" || waiting?.Action == "check_in_all") && waiting.Paths.Contains(doc.Path, paths))
                {
                    // checked in and kept checked out
                    Tell(null);
                }
            }
            MaybeSaveNow(doc);
            Raise();
        }

        // The desktop app asks to open an assembly in a model state and a
        // design view: the answer goes out before the CAD program loads it –
        // a large assembly takes minutes and blocks this thread.
        private void OnOpen(OpenRequest o)
        {
            var refusal = opening
                ? $"{FileName(o.Path)} has to wait: Inventor is still opening another assembly. It may be waiting for an answer."
                : OpenRules.Refusal(o, host.ActiveProject);
            if (refusal != null)
            {
                if (opening)
                {
                    // the user clicked again: show them what Inventor waits for
                    host.ToFront();
                }
                transport.Send(Protocol.OpenAck(o.Id, false, refusal, 0, busy: opening));
                return;
            }
            opening = true;
            // open already: Inventor may only bring it to the front as it is
            var remark = docs.ContainsKey(o.Path)
                ? $"{FileName(o.Path)} was open in Inventor already – it may still show another model state or design view."
                : "";
            // before it loads: a question it asks while loading is then in front
            host.ToFront();
            transport.Send(Protocol.OpenAck(o.Id, true, remark, host.MainWindow));
            host.Post(() =>
            {
                try
                {
                    if (!disposed)
                    {
                        Open(o);
                    }
                }
                finally
                {
                    opening = false;
                }
            });
        }

        // Opens a request the add-in took; when the CAD program does not open
        // it as chosen, plainly – as it does by itself – and says so.
        private void Open(OpenRequest o)
        {
            var name = FileName(o.Path);
            var state = OpenRules.StateToName(o.ModelState);
            var result = "as_asked";
            var text = "";
            if (!host.OpenDocument(o.Path, state, o.DesignView))
            {
                if ((state != null || o.DesignView != null) && host.OpenDocument(o.Path, null, null))
                {
                    result = "plain";
                    text = $"{name} could not be opened in {OpenRules.Describe(o.ModelState, o.DesignView)} – it was opened without the choice.";
                }
                else
                {
                    result = "failed";
                    text = $"{name} could not be opened – finish the running command and try again.";
                }
            }
            transport.Send(Protocol.OpenDone(o.Id, result, text));
            if (text.Length > 0)
            {
                Tell(text, o.Path);
                Raise();
            }
        }

        // one question for everything found within a moment; not in the middle
        // of a save, whose end asks then
        private void ScheduleReload()
        {
            reloadDue = true;
            reload?.Dispose();
            reload = host.Schedule(ReloadDelay, () =>
            {
                reload = null;
                if (disposed || batch != null)
                {
                    return;
                }
                reloadDue = false;
                reloadWanted = false;
                Reload();
            });
        }

        // The file on disk is not the one in the CAD program's memory: told by
        // a state (OldInCad) or, whatever the states missed (a check-out that
        // brought a newer file, no connection), by the file itself.
        private bool Stale(string path)
        {
            docs.TryGetValue(path, out var doc);
            if (oldPaths.Contains(path))
            {
                return true;
            }
            // while the CAD program saves a file, the file is its own doing
            if ((batch != null && batch.Running.Contains(path)) || !stamps.TryGetValue(path, out var loaded))
            {
                return false;
            }
            var now = host.FileStamp(path);
            if (now == null || now == loaded)
            {
                return false;
            }
            oldPaths.Add(path);
            if (doc != null)
            {
                doc.OldInCad = true;
                if (batch == null)
                {
                    ScheduleReload();
                }
                else
                {
                    reloadDue = true;
                }
                Raise();
            }
            return true;
        }

        private bool Unchanged(string path) => stamps.TryGetValue(path, out var loaded) && host.FileStamp(path) == loaded;

        private void Stamp(string path)
        {
            var now = host.FileStamp(path);
            if (now == null)
            {
                stamps.Remove(path);
            }
            else
            {
                stamps[path] = now;
            }
        }

        /// <summary>
        /// Asks to load the files again that TeamCraft replaced on disk
        /// (<see cref="OldInCad"/>). <c>false</c> when there are none or they
        /// stay as they are – the panel goes on offering it.
        /// </summary>
        public bool Reload()
        {
            var old = OldInCad;
            if (disposed || old.Count == 0 || !host.Reload(old))
            {
                return false;
            }
            foreach (var p in old)
            {
                oldPaths.Remove(p);
                if (docs.TryGetValue(p, out var d))
                {
                    d.OldInCad = false;
                    Stamp(p);
                    d.Changed = false;
                    d.NotSaved = false;
                }
            }
            if (noticePath != null && old.Contains(noticePath, paths))
            {
                // "was not saved, load it again": done
                Tell(null);
            }
            Raise();
            return true;
        }

        // a request that will not happen: what was to follow it does not either
        private void GiveUp(Pending lost)
        {
            if (lost.Action == "get_latest" || lost.Action == "get_outdated")
            {
                reloadWanted = false;
            }
            foreach (var p in lost.Paths)
            {
                saveWhenMine.Remove(p);
            }
        }

        private void GiveUpAll()
        {
            foreach (var lost in intents.Values)
            {
                GiveUp(lost);
            }
            intents.Clear();
            WatchAnswers();
        }

        private void WatchAnswers()
        {
            overdue?.Dispose();
            overdue = null;
            if (intents.Count == 0 || disposed)
            {
                return;
            }
            overdue = host.Schedule(AnswerTime, () =>
            {
                overdue = null;
                var first = intents.Values.First();
                GiveUpAll();
                Tell("TeamCraft did not answer – look at the TeamCraft window, then try again.", first.Path);
                Raise();
            });
        }

        // What the user decides in the TeamCraft window: the hint to do so ends
        // once the open files show it was done, and by itself after a while –
        // a cancelled question changes nothing
        private void AwaitAnswer(Pending asked, Pending? earlier)
        {
            IEnumerable<string> files = asked.Paths;
            switch (asked.Action)
            {
                case "check_in_all":
                    files = order.Where(d => d.State?.LockMe == true).Select(d => d.Path).ToList();
                    break;
                case "check_out_many":
                    // several requests for many files: one hint for all of them
                    if (earlier?.Action == asked.Action)
                    {
                        files = earlier.Paths.Concat(asked.Paths);
                    }
                    break;
                case "get_latest":
                    // an assembly may be asked for because of parts that are not
                    // open: then only the time ends the hint
                    files = asked.Paths.Where(p => docs.TryGetValue(p, out var d) && d.State != null && Advice.Behind(d.State)).ToList();
                    break;
                case "check_out":
                case "check_in":
                case "get_outdated":
                case "new_item":
                    break;
                default:
                    return;
            }
            waiting = new Pending(asked.Action, files.ToList());
            hint = host.Schedule(HintTime, () =>
            {
                Tell(null);
                Raise();
            });
        }

        // closed files count as done: the hint is about what is open
        private bool Done(Pending asked)
        {
            bool All(Func<DocState, bool> done) => asked.Paths.All(p => !docs.TryGetValue(p, out var d) || (d.State != null && done(d.State)));
            switch (asked.Action)
            {
                case "get_outdated":
                    return OutdatedCount == 0;
                case "get_latest":
                    return asked.Paths.Count > 0 && All(s => !Advice.Behind(s));
                case "check_out":
                case "check_out_many":
                    return All(s => s.LockMe);
                case "new_item":
                    return All(s => s.Managed);
                default:
                    // the check-outs of files that are not open are unknown here
                    return asked.Paths.Count > 0 && All(s => !s.LockMe);
            }
        }

        // a change the user asked for: the check-out, the lifecycle state, a stale file got
        private static bool Moved(DocState before, DocState now) =>
            before.LockMe != now.LockMe
            || before.LockBy != now.LockBy
            || before.Lifecycle != now.Lifecycle
            || before.Managed != now.Managed
            || (Advice.Behind(before) && !Advice.Behind(now));

        // -------------------------------------------------------------------
        // Documents
        // -------------------------------------------------------------------

        /// <summary>A document was opened (also one an assembly loads).</summary>
        public void Opened(string path)
        {
            if (Track(path))
            {
                SendEvent("opened", path);
                Raise();
            }
        }

        /// <summary>
        /// A document became the active one; <paramref name="assembly"/> is the
        /// assembly it is edited in place in, if it is.
        /// </summary>
        public void Activated(string? path, string? assembly = null)
        {
            within = path != null && !string.IsNullOrEmpty(assembly) && !paths.Equals(path, assembly!) ? assembly : null;
            if (path != null && Protocol.Usable(path))
            {
                Track(path);
                active = docs[path].Path;
            }
            else
            {
                active = null;
            }
            Raise();
        }

        /// <summary>
        /// The CAD program read this file into memory again (reopened by a
        /// reload, or after it had left memory without a word): what it holds
        /// now is what is on disk. Not for a document another of the same file
        /// is still in memory with.
        /// </summary>
        public void Loaded(string path)
        {
            if (!Protocol.Usable(path))
            {
                return;
            }
            Stamp(path);
            if (oldPaths.Remove(path) && docs.TryGetValue(path, out var doc))
            {
                doc.OldInCad = false;
                Raise();
            }
        }

        /// <summary>A document was closed.</summary>
        public void Closed(string path)
        {
            passed?.Remove(path);
            if (Untrack(path))
            {
                SendEvent("closed", path);
                Raise();
            }
        }

        /// <summary>
        /// The documents open now, from the CAD program: tracks the ones the
        /// events missed and forgets the ones that are gone.
        /// </summary>
        public void Sync(IEnumerable<string> open)
        {
            var now = new List<string>();
            var seen = new HashSet<string>(paths);
            foreach (var p in open)
            {
                if (Protocol.Usable(p) && seen.Add(p))
                {
                    now.Add(p);
                }
            }
            var changed = false;
            foreach (var d in order.ToList())
            {
                if (!seen.Contains(d.Path))
                {
                    changed |= Untrack(d.Path);
                }
            }
            // gone from memory: loaded afresh the next time
            foreach (var p in stamps.Keys.Where(p => !seen.Contains(p)).ToList())
            {
                stamps.Remove(p);
            }
            oldPaths.RemoveWhere(p => !seen.Contains(p));
            passed?.RemoveWhere(p => !seen.Contains(p));
            foreach (var p in now)
            {
                changed |= Track(p);
            }
            if (changed)
            {
                Raise();
            }
        }

        /// <summary>
        /// A document was changed. The user's first change of each document
        /// is reported, and warned about when the change is not safe – once,
        /// and once more after its check-out ended while it stayed open.
        /// <paramref name="byUser"/> <c>false</c>: the CAD program changed it
        /// by itself (Inventor updating an assembly whose parts changed on
        /// disk, as it opens it) – neither reported nor warned about; the save
        /// guard still leaves such a document out.
        /// </summary>
        public void DocumentChanged(string path, bool byUser = true)
        {
            if (!Protocol.Usable(path))
            {
                return;
            }
            var added = Track(path);
            var doc = docs[path];
            if (!byUser)
            {
                if (added)
                {
                    Raise();
                }
                return;
            }
            doc.Unwarned = !doc.Warned;
            var first = !doc.Changed;
            if (first)
            {
                doc.Changed = true;
                SendEvent("first_change", doc.Path);
            }
            // without a state only the first change looks at the read-only
            // flag; Raise only when something shows: this runs on every change
            var warned = (first || doc.State != null) && MaybeWarn(doc);
            if (warned || first || added)
            {
                Raise();
            }
        }

        /// <summary>A document was saved.</summary>
        public void Saved(string path)
        {
            if (SavedUnread(path))
            {
                return;
            }
            resaved?.Add(path);
            SaveEnded(path, true);
            Stamp(path);
            var told = Settled(path);
            if (docs.TryGetValue(path, out var doc))
            {
                SendEvent("saved", path);
                told |= doc.NotSaved;
                doc.NotSaved = false;
            }
            if (told)
            {
                Raise();
            }
        }

        /// <summary>A document was saved under a new name (<paramref name="oldPath"/> empty: saved for the first time).</summary>
        public void SavedAs(string? oldPath, string newPath)
        {
            SaveEnded(newPath, true);
            if (string.IsNullOrEmpty(oldPath) || !docs.ContainsKey(oldPath!))
            {
                Opened(newPath);
                Stamp(newPath);
                if (string.IsNullOrEmpty(oldPath) && docs.ContainsKey(newPath) && active == null)
                {
                    active = docs[newPath].Path;
                }
                return;
            }
            if (paths.Equals(oldPath!, newPath))
            {
                Saved(newPath);
                return;
            }
            var wasActive = active != null && paths.Equals(active, oldPath!);
            var old = docs[oldPath!].Path;
            Untrack(old);
            stamps.Remove(old);
            oldPaths.Remove(old);
            Track(newPath);
            Stamp(newPath);
            if (wasActive && docs.ContainsKey(newPath))
            {
                active = docs[newPath].Path;
            }
            SendEvent("saved_as", newPath, old);
            Raise();
        }

        private bool Track(string path)
        {
            if (!Protocol.Usable(path) || docs.ContainsKey(path))
            {
                return false;
            }
            var d = new Doc(path) { OldInCad = oldPaths.Contains(path) };
            docs[path] = d;
            order.Add(d);
            // kept over Closed: the CAD program may still hold what it loaded
            if (!stamps.ContainsKey(d.Path))
            {
                Stamp(d.Path);
            }
            if (parked.TryGetValue(path, out var last))
            {
                d.State = last;
                parked.Remove(path);
            }
            QueueWatch(path, true);
            return true;
        }

        private bool Untrack(string path)
        {
            if (!docs.TryGetValue(path, out var d))
            {
                return false;
            }
            Settled(path);
            docs.Remove(path);
            order.Remove(d);
            QueueWatch(d.Path, false);
            if (removeQueue.Contains(d.Path))
            {
                parked[d.Path] = d.State;
            }
            if (active != null && paths.Equals(active, path))
            {
                active = null;
            }
            saveWhenMine.Remove(path);
            notSavedLate.Remove(path);
            return true;
        }

        private void QueueWatch(string path, bool add)
        {
            if (Link != LinkState.Connected)
            {
                // the next welcome sends the whole list
                return;
            }
            var (into, from) = add ? (addQueue, removeQueue) : (removeQueue, addQueue);
            var i = from.FindIndex(p => paths.Equals(p, path));
            if (i >= 0)
            {
                // added and removed again before it went out
                from.RemoveAt(i);
            }
            else
            {
                into.Add(path);
            }
            flush ??= host.Schedule(FlushDelay, Flush);
        }

        private void Flush()
        {
            flush = null;
            if (Link != LinkState.Connected)
            {
                return;
            }
            var lines = Protocol.Watch(addQueue.ToArray(), removeQueue.ToArray());
            addQueue.Clear();
            removeQueue.Clear();
            parked.Clear();
            foreach (var line in lines)
            {
                transport.Send(line);
            }
        }

        private void SendEvent(string kind, string path, string? oldPath = null)
        {
            if (Link == LinkState.Connected && Protocol.Usable(path) && (oldPath == null || Protocol.Usable(oldPath)))
            {
                transport.Send(Protocol.Event(kind, path, oldPath));
            }
        }

        // -------------------------------------------------------------------
        // Warnings
        // -------------------------------------------------------------------

        private bool MaybeWarn(Doc doc)
        {
            if (doc.Warned)
            {
                return false;
            }
            if (UnsafeToChange(doc) == null)
            {
                return false;
            }
            doc.Warned = true;
            doc.Unwarned = false;
            toWarn.Add(doc);
            if (toWarn.Count == 1)
            {
                // after the CAD program's event has returned; files one command
                // changed together come in one warning
                host.Post(WarnOfChanges);
            }
            return true;
        }

        private WarnedFile? UnsafeToChange(Doc doc)
        {
            var s = doc.State;
            if (s != null)
            {
                return s.WarnOnChange ? new WarnedFile(doc.Path, s.EditWhy ?? s.Summary, Link == LinkState.Connected && s.EditCheckOut, true) : null;
            }
            return host.IsReadOnly(doc.Path) ? new WarnedFile(doc.Path, ReadOnlyText(FileName(doc.Path)), false, true) : null;
        }

        private void WarnOfChanges()
        {
            var files = toWarn.Where(d => docs.ContainsKey(d.Path)).Select(UnsafeToChange).Where(f => f != null).Select(f => f!).ToList();
            toWarn.Clear();
            if (disposed || files.Count == 0)
            {
                return;
            }
            var one = files.Count == 1;
            var warning = new Warning(
                WarningKind.Change,
                files,
                one ? $"{files[0].Name} is not checked out" : $"{files.Count} files you changed are not checked out",
                one ? files[0].Reason : "Your changes to them cannot be checked in as long as you have not checked them out.",
                CanStartDesktop && files.Any(f => docs.TryGetValue(f.Path, out var d) && d.State == null));
            Answered(host.Warn(warning), files, save: false);
        }

        private string ReadOnlyText(string name)
        {
            var text = $"{name} is read-only. In a TeamCraft working folder that means it is not checked out by you – "
                + "changes you make here cannot be saved over it or checked in.";
            if (Link == LinkState.Connected)
            {
                return text + " TeamCraft has not told its state yet.";
            }
            return text + (Desktop().TurnedOff
                ? " Your organization turned off the TeamCraft add-ins on this computer, so the add-in cannot tell more – check it out in the TeamCraft window."
                : " TeamCraft is not running, so the add-in cannot tell more – start TeamCraft to check it out.");
        }

        // -------------------------------------------------------------------
        // Requests
        // -------------------------------------------------------------------

        /// <summary><em>Check out</em>: TeamCraft asks the user to confirm.</summary>
        public bool CheckOut(string path) => Request("check_out", path);

        /// <summary>
        /// Checks out several files with one question in TeamCraft. Files that
        /// cannot be checked out are left out. An older desktop app takes only
        /// one at a time: then the first one is asked for, and the notice says so.
        /// </summary>
        public bool CheckOutMany(IReadOnlyList<string> files)
        {
            var can = files.Where(p => ButtonsFor(p).CheckOut).ToList();
            if (can.Count <= 1 || !Offers("check_out_many"))
            {
                var one = can.Count > 0 ? can[0] : files.FirstOrDefault();
                if (one == null || !Request("check_out", one))
                {
                    return false;
                }
                if (can.Count > 1)
                {
                    Tell($"Asked TeamCraft to check out {FileName(one)}. Update TeamCraft to check out several files at once.", docs[one].Path);
                    Raise();
                }
                return true;
            }
            var sent = false;
            foreach (var part in Protocol.CheckOutBatches(can))
            {
                sent |= Send("check_out_many", part, id => Protocol.CheckOutMany(id, part), $"Asked TeamCraft to check out {can.Count} files…");
            }
            return sent;
        }

        /// <summary>
        /// <em>Save and check in</em>: saves the document and the changed files
        /// it uses that are the user's, then TeamCraft opens its check-in dialog.
        /// </summary>
        public bool CheckIn(string path)
        {
            var refusal = ButtonsFor(path).CheckIn
                ? NeverSaved(new[] { path }) ?? SaveMine(host.Unsaved(path), $"{FileName(path)} was not saved", path)
                : null;
            if (refusal != null)
            {
                Tell(refusal, path);
                Raise();
                return false;
            }
            return Request("check_in", path);
        }

        /// <summary><em>Check in all my files</em>: saves every open file the user has checked out, then TeamCraft opens its dialog for all check-outs.</summary>
        public bool CheckInAll()
        {
            // about every check-out, also of files that are not open: the active
            // or first file from TeamCraft only places the request
            var about = Active?.State?.Managed == true ? active! : order.FirstOrDefault(d => d.State != null && d.State.Managed)?.Path ?? "";
            if (!Offers("check_in_all"))
            {
                Tell(Link != LinkState.Connected ? NotConnected : NotOffered("check in everything at once"));
                Raise();
                return false;
            }
            // only what the user's check-outs use: a scratch part of its own is
            // nobody's business. A document of unknown state may be checked out
            // too: unsaved, it still stops the check-in
            var mine = order.Where(d => d.State?.LockMe == true).Select(d => d.Path).ToList();
            var unknown = order.Where(d => d.State == null).SelectMany(d => host.Unsaved(d.Path))
                .Where(p => !docs.TryGetValue(p, out var d) || d.State == null);
            var refusal = NeverSaved(mine)
                ?? SaveMine(mine.SelectMany(host.Unsaved).Concat(unknown).Distinct(paths).ToList(), "Not everything was saved");
            if (refusal != null)
            {
                Tell(refusal, about);
                Raise();
                return false;
            }
            return Send("check_in_all", new[] { about }, id => Protocol.Intent(id, "check_in_all", about), "Asked TeamCraft to check in all your files…");
        }

        /// <summary><em>Get all outdated</em>: the newest version of every open file the server has a newer one of.</summary>
        public bool GetOutdated()
        {
            if (!Offered("get_outdated", "get all outdated files at once", out var about))
            {
                return false;
            }
            if (OutdatedCount == 0)
            {
                Tell("Every open file is up to date.", about);
                Raise();
                return false;
            }
            return Send("get_outdated", new[] { about }, id => Protocol.Intent(id, "get_outdated", about), "Asked TeamCraft for all outdated files…");
        }

        // a request about all open files names the active one, else the first
        private bool Offered(string capability, string what, out string about)
        {
            var managed = Active?.State?.Managed == true ? active : order.FirstOrDefault(d => d.State != null && d.State.Managed)?.Path;
            about = managed ?? "";
            if (Offers(capability) && managed != null)
            {
                return true;
            }
            Tell(Link != LinkState.Connected ? NotConnected : managed == null ? "No file from TeamCraft is open." : NotOffered(what));
            Raise();
            return false;
        }

        private static string NotOffered(string what) => $"This TeamCraft cannot {what} yet – update it.";

        private string NotConnected => Link == LinkState.Refused && problem != null ? problem : "TeamCraft is not running – start it first.";

        // a part without a file cannot go in with the check-in: name it first
        private string? NeverSaved(IEnumerable<string> files)
        {
            var names = files.SelectMany(host.NeverSaved).Distinct().ToList();
            if (names.Count == 0)
            {
                return null;
            }
            var list = string.Join(", ", names.Take(3)) + (names.Count > 3 ? $" and {names.Count - 3} more" : "");
            return $"Save {list} first – never saved, so it cannot be checked in. Nothing was checked in.";
        }

        // a file outside the working folder: the user's own business, never saved
        private static bool Private(DocState s) => s.Unmanaged != null && s.Unmanaged != "new";

        // Saves the user's check-outs, the file chosen, and new files of the
        // working folder they use; all others stay as they are. A changed file of the user's that cannot be saved stops the
        // check-in before anything is saved: it would go in without the change.
        // The reason, or null when all is on disk.
        private string? SaveMine(IReadOnlyList<string> unsaved, string notSaved, string? chosen = null)
        {
            var mine = new List<string>();
            foreach (var p in unsaved)
            {
                docs.TryGetValue(p, out var d);
                string? why = null;
                if (d?.State != null && Private(d.State))
                {
                    continue;
                }
                if (Stale(p))
                {
                    why = OldInCadText;
                }
                else if (d?.State == null)
                {
                    why = "TeamCraft has not told its state yet.";
                }
                else if (Downloading(d.State))
                {
                    why = BehindText;
                }
                else if (d.State.LockMe && d.State.WarnOnChange)
                {
                    why = d.State.EditWhy ?? d.State.Summary;
                }
                else if (!d.State.WarnOnChange
                    && (d.State.LockMe || d.State.Unmanaged == "new" || (chosen != null && paths.Equals(p, chosen))))
                {
                    mine.Add(p);
                }
                if (why != null)
                {
                    return $"Nothing was checked in. {FileName(p)}: {why}";
                }
            }
            return mine.Count == 0 || host.SaveDocuments(mine) ? null : $"{notSaved} – nothing was checked in.";
        }

        /// <summary><em>Get latest</em>: TeamCraft lets the user choose what to get; the add-in offers to load the file again once it is up to date.</summary>
        public bool GetLatest(string path) => Request("get_latest", path);

        /// <summary><em>New item from file</em>: saves the document, then TeamCraft opens its dialog for a new item.</summary>
        public bool NewItem(string path)
        {
            if (ButtonsFor(path).NewItem)
            {
                string? refusal = null;
                if (!Offers("new_item"))
                {
                    refusal = NotOffered("make an item from an open file");
                }
                else if (host.Unsaved(path).Any(p => paths.Equals(p, path)) && !host.SaveDocuments(new[] { path }))
                {
                    refusal = $"{FileName(path)} was not saved – no item was made.";
                }
                if (refusal != null)
                {
                    Tell(refusal, path);
                    Raise();
                    return false;
                }
            }
            return Request("new_item", path);
        }

        /// <summary><em>Show in TeamCraft</em>: TeamCraft only shows the revision.</summary>
        public bool Show(string path) => Request("show", path);

        /// <summary>Does a document's next step (<see cref="DocView.Step"/>).</summary>
        public bool Do(DocStep step, string path) => step switch
        {
            DocStep.CheckOut => CheckOut(path),
            DocStep.CheckIn => CheckIn(path),
            DocStep.GetLatest => GetLatest(path),
            DocStep.NewItem => NewItem(path),
            DocStep.Show => Show(path),
            _ => false,
        };

        private bool Request(string action, string path)
        {
            var name = FileName(path);
            if (Link != LinkState.Connected)
            {
                Tell(NotConnected);
                Raise();
                return false;
            }
            if (!ButtonsFor(path).Allows(action))
            {
                Tell(NotNow(action, path), path);
                Raise();
                return false;
            }
            return Send(action, new[] { docs[path].Path }, id => Protocol.Intent(id, action, path), action switch
            {
                "check_out" => $"Asked TeamCraft to check out {name}…",
                "check_in" => $"Asked TeamCraft to check in {name}…",
                "get_latest" => $"Asked TeamCraft for the latest {name}…",
                "new_item" => $"Asked TeamCraft for a new item from {name}…",
                _ => $"Asked TeamCraft to show {name}…",
            });
        }

        private bool Send(string action, IReadOnlyList<string> files, Func<long, string> line, string asked)
        {
            var id = ++lastIntent;
            transport.BeforeIntent();
            if (!transport.Send(line(id)))
            {
                Tell("TeamCraft did not take the request – try again.", files[0]);
                Raise();
                return false;
            }
            intents[id] = new Pending(action, files);
            WatchAnswers();
            // a check-out of a file that is behind brings the newer version too
            reloadWanted |= action == "get_latest" || action == "get_outdated"
                || files.Any(p => action != "show" && docs.TryGetValue(p, out var d) && d.State != null && Advice.Behind(d.State));
            Tell(asked, files[0]);
            Raise();
            return true;
        }

        private string NotNow(string action, string path)
        {
            var name = FileName(path);
            var s = docs.TryGetValue(path, out var d) ? d.State : null;
            if (s == null)
            {
                return $"TeamCraft has not told the state of {name} yet.";
            }
            if (!s.Managed)
            {
                return $"{name} is not a file of a TeamCraft revision.";
            }
            if (action == "new_item")
            {
                return $"{name} is in TeamCraft already ({s.Label}).";
            }
            return action == "check_out"
                ? $"{s.Label} cannot be checked out now ({s.Summary})."
                : $"{s.Label} is not checked out by you.";
        }

        /// <summary><em>Start TeamCraft</em>: starts the desktop app named in <c>cad-link.json</c> and connects soon.</summary>
        public void StartDesktop()
        {
            var desktop = Desktop();
            if (desktop.TurnedOff)
            {
                // starting it would not help: it opens no channel
                Tell(TurnedOffText);
                Raise();
                return;
            }
            var exe = desktop.Exe;
            if (exe == null)
            {
                Tell("TeamCraft was not found on this computer – start it from the Start menu once; then the add-in knows where it is.");
                Raise();
                return;
            }
            if (!host.StartDesktop(exe))
            {
                Tell("TeamCraft could not be started.");
                Raise();
                return;
            }
            Tell("Starting TeamCraft…");
            failures = 0;
            if (attempt == null)
            {
                retry?.Dispose();
                retry = host.Schedule(Backoff[0], () =>
                {
                    retry = null;
                    Connect();
                });
            }
            Raise();
        }

        /// <summary>Ends the link (the add-in is unloaded).</summary>
        public void Dispose()
        {
            if (disposed)
            {
                return;
            }
            disposed = true;
            retry?.Dispose();
            flush?.Dispose();
            overdue?.Dispose();
            hint?.Dispose();
            reload?.Dispose();
            saveTimer?.Dispose();
            saveWhenMineTimer?.Dispose();
            attempt = null;
            transport.Close();
        }

        private DocView View(Doc d) => new DocView(
            d.Path,
            d.State,
            d.State?.Summary ?? (Link == LinkState.Connected ? "Waiting for TeamCraft…" : "State unknown – not connected to TeamCraft"),
            d.Changed,
            d.NotSaved,
            d.OldInCad);

        private void Raise()
        {
            if (waiting != null && Done(waiting))
            {
                Tell(null);
            }
            Changed?.Invoke();
        }

        private sealed class Doc
        {
            public Doc(string path) => Path = path;

            public string Path { get; }

            public DocState? State { get; set; }

            /// <summary>Changed by the user since it was opened (<c>first_change</c> sent).</summary>
            public bool Changed { get; set; }

            /// <summary>Changed by the user and not warned about yet: warned about once a state says it is not safe.</summary>
            public bool Unwarned { get; set; }

            /// <summary>The change warning was shown (once, and once more after <see cref="Rearm"/>).</summary>
            public bool Warned { get; set; }

            /// <summary>The last save left it out.</summary>
            public bool NotSaved { get; set; }

            /// <summary>TeamCraft replaced the file since the CAD program loaded it.</summary>
            public bool OldInCad { get; set; }

            /// <summary>Without a connection: the last known state was not safe to change.</summary>
            public bool LastUnsafe { get; set; }

            /// <summary>
            /// The document became unsafe to change while open: the changes so
            /// far were made while it was safe, the next one warns again.
            /// </summary>
            public void Rearm()
            {
                Unwarned = false;
                Warned = false;
            }
        }

        private sealed class Pending
        {
            public Pending(string action, IReadOnlyList<string> paths)
            {
                Action = action;
                Paths = paths;
            }

            public string Action { get; }

            public IReadOnlyList<string> Paths { get; }

            public string Path => Paths[0];
        }

        /// <summary>One attempt to connect: its callbacks count only while it is the current one.</summary>
        private sealed class Attempt : ICadLink
        {
            private readonly CadSession session;
            private int closed;

            public Attempt(CadSession session) => this.session = session;

            public void Opened() => session.host.Post(() =>
            {
                if (session.attempt == this)
                {
                    session.OnOpened();
                }
            });

            public void Received(string line) => session.host.Post(() =>
            {
                if (session.attempt == this)
                {
                    session.OnLine(line);
                }
            });

            public void Closed(string? why)
            {
                if (Interlocked.Exchange(ref closed, 1) == 1)
                {
                    return;
                }
                session.host.Post(() =>
                {
                    if (session.attempt == this)
                    {
                        session.OnClosed(why);
                    }
                });
            }
        }
    }
}
