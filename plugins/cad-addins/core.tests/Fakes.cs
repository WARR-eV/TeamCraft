// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace TeamCraft.Cad.Tests
{
    /// <summary>A CAD program without a window: a fake clock, a queue for posted work, scripted answers.</summary>
    internal sealed class FakeHost : ICadHost
    {
        private readonly Queue<Action> posted = new Queue<Action>();
        private readonly List<Timer> timers = new List<Timer>();

        public TimeSpan Now { get; private set; }

        public HashSet<string> ReadOnly { get; } = new HashSet<string>(StringComparer.OrdinalIgnoreCase);

        /// <summary>The files on disk as far as a test cares: another text is another content.</summary>
        public Dictionary<string, string> Stamps { get; } = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);

        public string? FileStamp(string path) => Stamps.TryGetValue(path, out var s) ? s : null;

        public List<Warning> Warnings { get; } = new List<Warning>();

        /// <summary>What the user chooses in the next warnings (Continue when empty).</summary>
        public Queue<Choice> Choices { get; } = new Queue<Choice>();

        /// <summary>Full answers to the next warnings; before <see cref="Choices"/>.</summary>
        public Queue<Answer> Answers { get; } = new Queue<Answer>();

        public List<string> Saved { get; } = new List<string>();

        public bool SaveSucceeds { get; set; } = true;

        public string? DesktopInfo { get; set; }

        public List<string> Started { get; } = new List<string>();

        public void Post(Action action) => posted.Enqueue(action);

        public IDisposable Schedule(TimeSpan delay, Action action)
        {
            var t = new Timer(Now + delay, action);
            timers.Add(t);
            return t;
        }

        /// <summary>Delays of the timers still waiting.</summary>
        public IEnumerable<TimeSpan> Pending => timers.Where(t => !t.Cancelled).Select(t => t.Due - Now);

        public bool IsReadOnly(string path) => ReadOnly.Contains(path);

        /// <summary>What happens while the dialog is open.</summary>
        public Action? WhileWarning { get; set; }

        public Answer Warn(Warning warning)
        {
            Warnings.Add(warning);
            WhileWarning?.Invoke();
            return Answers.Count > 0 ? Answers.Dequeue() : new Answer(Choices.Count > 0 ? Choices.Dequeue() : Choice.Continue);
        }

        /// <summary>Documents with unsaved changes; a document not listed here has none.</summary>
        public List<string> Dirty { get; } = new List<string>();

        /// <summary>The unsaved files an assembly uses.</summary>
        public Dictionary<string, string[]> Uses { get; } = new Dictionary<string, string[]>();

        public IReadOnlyList<string> Unsaved(string path) =>
            (Uses.TryGetValue(path, out var used) ? used : Array.Empty<string>()).Append(path).Where(Dirty.Contains).ToList();

        /// <summary>The never saved documents a file uses.</summary>
        public Dictionary<string, string[]> Unfiled { get; } = new Dictionary<string, string[]>();

        public IReadOnlyList<string> NeverSaved(string path) => Unfiled.TryGetValue(path, out var names) ? names : Array.Empty<string>();

        public IReadOnlyList<string> UnsavedAll() => Dirty.OrderBy(d => Uses.ContainsKey(d) ? 1 : 0).ToList();

        /// <summary>What the CAD program does for each document it is told to save: its save events.</summary>
        public Action<string>? WhileSaving { get; set; }

        public bool SaveDocuments(IReadOnlyList<string> documents)
        {
            foreach (var d in documents)
            {
                WhileSaving?.Invoke(d);
            }
            Saved.AddRange(documents);
            return SaveSucceeds;
        }

        /// <summary>Each question to load files again.</summary>
        public List<IReadOnlyList<string>> Reloads { get; } = new List<IReadOnlyList<string>>();

        /// <summary>What the CAD program does while it loads files again.</summary>
        public Action? WhileReloading { get; set; }

        public bool ReloadAccepted { get; set; } = true;

        public bool Reload(IReadOnlyList<string> documents)
        {
            Reloads.Add(documents);
            WhileReloading?.Invoke();
            return ReloadAccepted;
        }

        public string? OptionsText { get; set; }

        public string? ReadOptions() => OptionsText;

        public void WriteOptions(string json) => OptionsText = json;

        public string? ActiveProject { get; set; }

        public long MainWindow { get; set; }

        /// <summary>How often the program was brought to the front.</summary>
        public int Fronted { get; private set; }

        public void ToFront() => Fronted++;

        /// <summary>What was opened, each as <c>path|model state|design view</c>.</summary>
        public List<string> OpenedDocuments { get; } = new List<string>();

        /// <summary>Whether the next opens work (they do when empty).</summary>
        public Queue<bool> OpenSucceeds { get; } = new Queue<bool>();

        /// <summary>Runs while a file loads: a CAD program handles messages meanwhile.</summary>
        public Action? WhileOpening { get; set; }

        public bool OpenDocument(string path, string? modelState, string? designView)
        {
            OpenedDocuments.Add($"{path}|{modelState}|{designView}");
            WhileOpening?.Invoke();
            return OpenSucceeds.Count == 0 || OpenSucceeds.Dequeue();
        }

        public string? ReadDesktopInfo() => DesktopInfo;

        public bool StartDesktop(string exe)
        {
            Started.Add(exe);
            return true;
        }

        /// <summary>Runs what was posted (and what that posts).</summary>
        public void Pump()
        {
            while (posted.Count > 0)
            {
                posted.Dequeue()();
            }
        }

        /// <summary>Lets time pass: runs the timers that come due, in order.</summary>
        public void Advance(TimeSpan by)
        {
            var end = Now + by;
            while (true)
            {
                Pump();
                var next = timers.Where(t => !t.Cancelled && t.Due <= end).OrderBy(t => t.Due).FirstOrDefault();
                if (next == null)
                {
                    break;
                }
                Now = next.Due;
                timers.Remove(next);
                next.Action();
            }
            Now = end;
            Pump();
        }

        private sealed class Timer : IDisposable
        {
            public Timer(TimeSpan due, Action action)
            {
                Due = due;
                Action = action;
            }

            public TimeSpan Due { get; }

            public Action Action { get; }

            public bool Cancelled { get; private set; }

            public void Dispose() => Cancelled = true;
        }
    }

    /// <summary>A pipe in memory: the test plays the desktop app.</summary>
    internal sealed class FakeTransport : ICadTransport
    {
        public ICadLink? Link { get; private set; }

        public int Opens { get; private set; }

        public bool Connected { get; private set; }

        public List<string> Sent { get; } = new List<string>();

        public int Forefronts { get; private set; }

        public void Open(ICadLink link)
        {
            Link = link;
            Opens++;
        }

        public bool Send(string line)
        {
            if (!Connected)
            {
                return false;
            }
            Sent.Add(line);
            return true;
        }

        public void Close() => Connected = false;

        public void BeforeIntent() => Forefronts++;

        /// <summary>The desktop app accepts the connection.</summary>
        public void Accept()
        {
            Connected = true;
            Link!.Opened();
        }

        /// <summary>The desktop app is not there.</summary>
        public void Refuse(string? why = null) => Link!.Closed(why);

        /// <summary>The desktop app went away.</summary>
        public void Drop()
        {
            Connected = false;
            Link!.Closed(null);
        }

        public void Receive(string line) => Link!.Received(line);

        public void Receive(JsonNode message) => Receive(message.ToJsonString());

        /// <summary>The lines sent since the last call, parsed.</summary>
        public List<JsonObject> Take()
        {
            var lines = Sent.Select(l => JsonNode.Parse(l)!.AsObject()).ToList();
            Sent.Clear();
            return lines;
        }
    }

    internal static class Messages
    {
        /// <summary>A welcome that names every action of <see cref="Protocol.Actions"/> beyond the first four, or an older one without them.</summary>
        public static JsonObject Welcome(string? user = "Sam Example", bool reachable = true, bool older = false)
        {
            var w = Plain(user, reachable);
            if (!older)
            {
                w["capabilities"] = new JsonArray(Protocol.Actions.Skip(4).Select(a => (JsonNode)a!).ToArray());
            }
            return w;
        }

        private static JsonObject Plain(string? user, bool reachable) => new JsonObject
        {
            ["t"] = "welcome",
            ["schema"] = "teamcraft.cad",
            ["version"] = 1,
            ["signed_in"] = user != null,
            ["user"] = user,
            ["server_reachable"] = reachable,
        };

        /// <summary>A state from vectors.json for another path.</summary>
        public static JsonObject State(string vectorName, string path)
        {
            var state = Vectors.State(vectorName)["message"]!.DeepClone().AsObject();
            state["path"] = path;
            return state;
        }

        public static JsonObject WithFile(this JsonObject state, string file)
        {
            state["file"] = file;
            return state;
        }
    }

    internal static class Vectors
    {
        private static readonly Lazy<JsonObject> Root = new Lazy<JsonObject>(() =>
            JsonNode.Parse(System.IO.File.ReadAllText(System.IO.Path.Combine(AppContext.BaseDirectory, "vectors.json")))!.AsObject());

        public static JsonObject All => Root.Value;

        public static JsonObject State(string name) =>
            All["states"]!.AsArray().Concat(All["unmanaged"]!.AsArray())
                .Select(c => c!.AsObject())
                .Single(c => (string?)c["name"] == name);

        /// <summary>The same JSON, ignoring key order.</summary>
        public static bool Same(string line, JsonNode? expected) =>
            JsonNode.DeepEquals(JsonNode.Parse(line), expected);

        public static JsonElement Element(JsonNode node) => JsonDocument.Parse(node.ToJsonString()).RootElement.Clone();
    }
}
