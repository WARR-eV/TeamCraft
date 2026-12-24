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
        internal DocView(string path, DocState? state, string summary)
        {
            Path = path;
            State = state;
            Summary = summary;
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
    public sealed class CadSession : IDisposable
    {
        /// <summary>Pauses between attempts to reach the desktop app; the last one repeats.</summary>
        public static readonly IReadOnlyList<TimeSpan> Backoff =
            new[] { 1, 2, 4, 8, 15, 30 }.Select(s => TimeSpan.FromSeconds(s)).ToArray();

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
        private readonly Dictionary<long, Pending> intents = new Dictionary<long, Pending>();
        private Attempt? attempt;
        private int failures;
        private IDisposable? retry;
        private IDisposable? flush;
        private bool refused;
        private bool disposed;
        private bool opening;
        private long lastIntent;
        private string? reloadOwner;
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

        private void Tell(string? text, string? path = null)
        {
            notice = text;
            noticePath = path;
            noticeFrom = active;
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
        /// The desktop app is not connected, the add-in knows where it is,
        /// and it serves add-ins (the policy <c>CadAddins</c> did not turn them off).
        /// </summary>
        public bool CanStartDesktop => Link != LinkState.Connected && Desktop().CanStart;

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
                    if (intents.TryGetValue(ack.Id, out var pending))
                    {
                        intents.Remove(ack.Id);
                        about = pending.Path;
                        if (!ack.Ok && pending.Action == "get_latest" && reloadOwner != null && paths.Equals(reloadOwner, pending.Path))
                        {
                            reloadOwner = null;
                        }
                    }
                    Tell(ack.Text, about);
                    Raise();
                    break;
                case OpenRequest o:
                    OnOpen(o);
                    break;
                case ErrorMessage e:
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
            SignedIn = w.SignedIn;
            User = w.User;
            ServerReachable = w.ServerReachable;
            // the desktop app starts the watch list from scratch on hello
            addQueue.Clear();
            removeQueue.Clear();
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
                d.State = null;
            }
            if (noticePath != null)
            {
                Tell(null);
            }
            intents.Clear();
            reloadOwner = null;
            addQueue.Clear();
            removeQueue.Clear();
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
                return;
            }
            var before = doc.State;
            doc.State = s;
            // the request the notice is about was done (checked out, checked
            // in, got): the notice has had its say
            if (noticePath != null && paths.Equals(noticePath, doc.Path) && before != null && Moved(before, s))
            {
                Tell(null);
            }
            // safe to change before, not any more (its check-out ended – checked
            // in, discarded, released – while the document stayed open): the
            // next change warns again and a save asks again
            if (before != null && !before.WarnOnChange && s.WarnOnChange)
            {
                doc.Rearm();
            }
            // changed before the state was known
            if (doc.Unwarned)
            {
                MaybeWarn(doc);
            }
            if (reloadOwner != null && before != null && IsStale(before.File) && s.File == "up_to_date")
            {
                var owner = reloadOwner;
                reloadOwner = null;
                host.Post(() =>
                {
                    if (!disposed && docs.ContainsKey(owner))
                    {
                        host.OfferReload(owner);
                    }
                });
            }
            Raise();
        }

        // The desktop app asks to open an assembly in a model state and a
        // design view: the answer goes out before the CAD program loads it –
        // a large assembly takes minutes and blocks this thread.
        private void OnOpen(OpenRequest o)
        {
            var refusal = opening
                ? $"{FileName(o.Path)} has to wait: another assembly is still opening."
                : OpenRules.Refusal(o, host.ActiveProject);
            if (refusal != null)
            {
                transport.Send(Protocol.OpenAck(o.Id, false, refusal, 0));
                return;
            }
            opening = true;
            // open already: Inventor may only bring it to the front as it is
            var remark = docs.ContainsKey(o.Path)
                ? $"{FileName(o.Path)} was open in Inventor already – it may still show another model state or design view."
                : "";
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

        private static bool IsStale(string? file) => file == "outdated" || file == "conflict" || file == "missing";

        // a change the user asked for: the check-out, the lifecycle state, a stale file got
        private static bool Moved(DocState before, DocState now) =>
            before.LockMe != now.LockMe
            || before.LockBy != now.LockBy
            || before.Lifecycle != now.Lifecycle
            || (IsStale(before.File) && !IsStale(now.File));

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

        /// <summary>A document became the active one.</summary>
        public void Activated(string? path)
        {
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

        /// <summary>A document was closed.</summary>
        public void Closed(string path)
        {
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
        /// guard still asks before such a document is saved.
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

        /// <summary>
        /// A document is about to be saved over <paramref name="path"/>:
        /// <c>false</c> when the user chose not to save (the shell cancels).
        /// A save copy to another file is not asked about.
        /// </summary>
        public bool BeforeSave(string path)
        {
            if (!Protocol.Usable(path))
            {
                return true;
            }
            docs.TryGetValue(path, out var doc);
            if (doc != null && doc.SaveAllowed)
            {
                return true;
            }
            var w = doc?.State != null ? StateWarning(WarningKind.Save, doc.State) : ReadOnlyWarning(WarningKind.Save, path);
            if (w == null)
            {
                return true;
            }
            switch (host.Warn(w))
            {
                case Choice.Continue:
                    if (doc != null)
                    {
                        doc.SaveAllowed = true;
                    }
                    return true;
                case Choice.CheckOut:
                    Request("check_out", path);
                    return false;
                case Choice.StartDesktop:
                    StartDesktop();
                    return false;
                default:
                    return false;
            }
        }

        /// <summary>A document was saved.</summary>
        public void Saved(string path)
        {
            if (docs.ContainsKey(path))
            {
                SendEvent("saved", path);
            }
        }

        /// <summary>A document was saved under a new name (<paramref name="oldPath"/> empty: saved for the first time).</summary>
        public void SavedAs(string? oldPath, string newPath)
        {
            if (string.IsNullOrEmpty(oldPath) || !docs.ContainsKey(oldPath!))
            {
                Opened(newPath);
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
            Track(newPath);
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
            var d = new Doc(path);
            docs[path] = d;
            order.Add(d);
            QueueWatch(path, true);
            return true;
        }

        private bool Untrack(string path)
        {
            if (!docs.TryGetValue(path, out var d))
            {
                return false;
            }
            docs.Remove(path);
            order.Remove(d);
            QueueWatch(d.Path, false);
            if (active != null && paths.Equals(active, path))
            {
                active = null;
            }
            if (reloadOwner != null && paths.Equals(reloadOwner, path))
            {
                reloadOwner = null;
            }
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
            var w = doc.State != null ? StateWarning(WarningKind.Change, doc.State) : ReadOnlyWarning(WarningKind.Change, doc.Path);
            if (w == null)
            {
                return false;
            }
            doc.Warned = true;
            doc.Unwarned = false;
            // after the CAD program's event has returned
            host.Post(() =>
            {
                if (disposed)
                {
                    return;
                }
                switch (host.Warn(w))
                {
                    case Choice.CheckOut:
                        Request("check_out", w.Path);
                        break;
                    case Choice.StartDesktop:
                        StartDesktop();
                        break;
                }
            });
            return true;
        }

        private Warning? StateWarning(WarningKind kind, DocState s)
        {
            if (!s.WarnOnChange)
            {
                return null;
            }
            var text = s.EditWhy ?? s.Summary;
            return new Warning(kind, s.Path, text, Link == LinkState.Connected && s.EditCheckOut, false);
        }

        private Warning? ReadOnlyWarning(WarningKind kind, string path)
        {
            if (!host.IsReadOnly(path))
            {
                return null;
            }
            var name = FileName(path);
            var text = $"{name} is read-only. In a TeamCraft working folder that means it is not checked out by you – "
                + "changes you make here cannot be saved over it or checked in.";
            var offerStart = false;
            if (Link == LinkState.Connected)
            {
                text += " TeamCraft has not told its state yet.";
            }
            else if (Desktop().TurnedOff)
            {
                text += " Your organization turned off the TeamCraft add-ins on this computer, so the add-in cannot tell more – "
                    + "check it out in the TeamCraft window.";
            }
            else
            {
                offerStart = DesktopExe != null;
                text += " TeamCraft is not running, so the add-in cannot tell more – start TeamCraft to check it out.";
            }
            return new Warning(kind, path, text, false, offerStart);
        }

        // -------------------------------------------------------------------
        // Requests
        // -------------------------------------------------------------------

        /// <summary><em>Check out</em>: TeamCraft asks the user to confirm.</summary>
        public bool CheckOut(string path) => Request("check_out", path);

        /// <summary><em>Save and check in</em>: saves the document, then TeamCraft opens its check-in dialog.</summary>
        public bool CheckIn(string path)
        {
            if (!ButtonsFor(path).CheckIn)
            {
                return Request("check_in", path);
            }
            if (!host.SaveDocument(path))
            {
                Tell($"{FileName(path)} was not saved – nothing was checked in.", path);
                Raise();
                return false;
            }
            return Request("check_in", path);
        }

        /// <summary><em>Get latest</em>: TeamCraft lets the user choose what to get; the add-in offers to reload once the file is up to date.</summary>
        public bool GetLatest(string path) => Request("get_latest", path);

        /// <summary><em>Show in TeamCraft</em>: TeamCraft only shows the revision.</summary>
        public bool Show(string path) => Request("show", path);

        private bool Request(string action, string path)
        {
            var name = FileName(path);
            if (Link != LinkState.Connected)
            {
                Tell(Link == LinkState.Refused && problem != null ? problem : "TeamCraft is not running – start it first.");
                Raise();
                return false;
            }
            if (!ButtonsFor(path).Allows(action))
            {
                Tell(NotNow(action, path), path);
                Raise();
                return false;
            }
            var id = ++lastIntent;
            intents[id] = new Pending(action, path);
            transport.BeforeIntent();
            if (!transport.Send(Protocol.Intent(id, action, path)))
            {
                intents.Remove(id);
                Tell("TeamCraft did not take the request – try again.", path);
                Raise();
                return false;
            }
            if (action == "get_latest")
            {
                reloadOwner = docs[path].Path;
            }
            Tell(action switch
            {
                "check_out" => $"Asked TeamCraft to check out {name}…",
                "check_in" => $"Asked TeamCraft to check in {name}…",
                "get_latest" => $"Asked TeamCraft for the latest {name}…",
                _ => $"Asked TeamCraft to show {name}…",
            }, docs[path].Path);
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
            attempt = null;
            transport.Close();
        }

        private DocView View(Doc d) => new DocView(
            d.Path,
            d.State,
            d.State?.Summary ?? (Link == LinkState.Connected ? "Waiting for TeamCraft…" : "State unknown – not connected to TeamCraft"));

        private void Raise() => Changed?.Invoke();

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

            /// <summary>The user chose to save anyway (not asked again until <see cref="Rearm"/>).</summary>
            public bool SaveAllowed { get; set; }

            /// <summary>
            /// The document became unsafe to change while open: the changes so
            /// far were made while it was safe, the next one warns again.
            /// </summary>
            public void Rearm()
            {
                Unwarned = false;
                Warned = false;
                SaveAllowed = false;
            }
        }

        private sealed class Pending
        {
            public Pending(string action, string path)
            {
                Action = action;
                Path = path;
            }

            public string Action { get; }

            public string Path { get; }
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
