// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading.Tasks;

namespace TeamCraft.Cad
{
    /// <summary>How a component counts in a bill of materials.</summary>
    public enum BomStructure
    {
        /// <summary>A line of its own, with its components.</summary>
        Normal,

        /// <summary>No line; its components count in the assembly above.</summary>
        Phantom,

        /// <summary>Neither it nor its components count.</summary>
        Reference,

        /// <summary>A line of its own, without its components.</summary>
        Purchased,

        /// <summary>A line of its own, with its components.</summary>
        Inseparable,
    }

    /// <summary>A file (or virtual component) an assembly uses.</summary>
    public sealed class AsmComponent
    {
        /// <summary>Tells components apart: the full document name.</summary>
        public AsmComponent(string key, string path, string name)
        {
            Key = key;
            Path = path;
            Name = name;
        }

        /// <summary>Tells components apart.</summary>
        public string Key { get; }

        /// <summary>The file; empty when never saved or virtual.</summary>
        public string Path { get; }

        /// <summary>The file or component name.</summary>
        public string Name { get; }

        /// <summary>Inventor's Part Number; <c>null</c> when it cannot be read.</summary>
        public string? PartNumber { get; set; }

        /// <summary>A library or Content Center file.</summary>
        public bool Library { get; set; }

        /// <summary>The referenced file was not found.</summary>
        public bool Missing { get; set; }

        /// <summary>Exists only in the bill of materials.</summary>
        public bool Virtual { get; set; }

        /// <summary>Has components of its own.</summary>
        public bool Assembly { get; set; }
    }

    /// <summary>One occurrence of a component in an assembly (a pattern has one per element).</summary>
    public readonly struct AsmUse
    {
        /// <summary>An occurrence.</summary>
        public AsmUse(AsmComponent component, BomStructure structure = BomStructure.Normal, bool suppressed = false)
        {
            Component = component;
            Structure = structure;
            Suppressed = suppressed;
        }

        /// <summary>What is used.</summary>
        public AsmComponent Component { get; }

        /// <summary>The effective structure of this occurrence.</summary>
        public BomStructure Structure { get; }

        /// <summary>Suppressed: not there.</summary>
        public bool Suppressed { get; }
    }

    /// <summary>Reads the open assembly of the CAD program. It only reads.</summary>
    public interface IAssemblyReader
    {
        /// <summary>The active assembly; <c>null</c> when there is none.</summary>
        AsmComponent? Root();

        /// <summary>Its occurrences, read one at a time; <c>null</c> for one that could not be read.</summary>
        IEnumerable<AsmUse?> Occurrences(AsmComponent assembly);
    }

    /// <summary>What TeamCraft knows about a file.</summary>
    public readonly struct FileStatus
    {
        /// <summary>A status; all empty means unknown.</summary>
        public FileStatus(DocState? state, bool changed = false, bool oldInCad = false)
        {
            State = state;
            Changed = changed;
            OldInCad = oldInCad;
        }

        /// <summary>The desktop app's state; <c>null</c> while unknown.</summary>
        public DocState? State { get; }

        /// <summary>The user changed it here.</summary>
        public bool Changed { get; }

        /// <summary>The CAD program still shows an older version.</summary>
        public bool OldInCad { get; }
    }

    /// <summary>
    /// Reads an assembly in small steps, so the CAD program never stands still
    /// for long. Each assembly file is read once, however often it is used.
    /// </summary>
    public sealed class AssemblyWalk : IDisposable
    {
        private readonly IAssemblyReader reader;
        private readonly Dictionary<string, List<AsmUse>> children = new Dictionary<string, List<AsmUse>>(StringComparer.OrdinalIgnoreCase);
        private readonly Dictionary<string, AsmComponent> components = new Dictionary<string, AsmComponent>(StringComparer.OrdinalIgnoreCase);
        private readonly Queue<AsmComponent> waiting = new Queue<AsmComponent>();
        private readonly List<AsmComponent> order = new List<AsmComponent>();
        private IEnumerator<AsmUse?>? current;
        private List<AsmUse>? into;

        /// <summary>A walk from the active assembly.</summary>
        public AssemblyWalk(IAssemblyReader reader)
        {
            this.reader = reader;
            Root = reader.Root();
            if (Root != null)
            {
                Seen(Root);
            }
        }

        /// <summary>The checked assembly; <c>null</c> when there is none.</summary>
        public AsmComponent? Root { get; }

        /// <summary>Every component found, the root first.</summary>
        public IReadOnlyList<AsmComponent> Components => order;

        /// <summary>Occurrences read so far.</summary>
        public int Read { get; private set; }

        /// <summary>Occurrences or assemblies that could not be read.</summary>
        public int Failed { get; private set; }

        /// <summary>The first error, for the log.</summary>
        public Exception? Error { get; private set; }

        /// <summary>The occurrences of an assembly.</summary>
        public IReadOnlyList<AsmUse> Of(AsmComponent assembly) =>
            children.TryGetValue(assembly.Key, out var list) ? list : (IReadOnlyList<AsmUse>)Array.Empty<AsmUse>();

        /// <summary>Reads one occurrence; <c>false</c> when all are read.</summary>
        public bool Step()
        {
            try
            {
                if (current == null)
                {
                    if (waiting.Count == 0)
                    {
                        return false;
                    }
                    var next = waiting.Dequeue();
                    into = children[next.Key] = new List<AsmUse>();
                    current = reader.Occurrences(next).GetEnumerator();
                    return true;
                }
                if (!current.MoveNext())
                {
                    Dispose();
                    return true;
                }
                Read++;
                if (!(current.Current is AsmUse use))
                {
                    Failed++;
                    return true;
                }
                into!.Add(use);
                if (!use.Suppressed)
                {
                    Seen(use.Component);
                }
            }
#pragma warning disable CA1031 // the CAD program's errors come as several exception types; the rest is still checked
            catch (Exception e)
            {
                Failed++;
                Error ??= e;
                Dispose();
            }
#pragma warning restore CA1031
            return true;
        }

        /// <inheritdoc/>
        public void Dispose()
        {
            var open = current;
            current = null;
            try
            {
                open?.Dispose();
            }
#pragma warning disable CA1031
            catch (Exception e)
            {
                Error ??= e;
            }
#pragma warning restore CA1031
        }

        private void Seen(AsmComponent c)
        {
            if (components.ContainsKey(c.Key))
            {
                return;
            }
            components[c.Key] = c;
            order.Add(c);
            if (c.Assembly && !c.Missing)
            {
                waiting.Enqueue(c);
            }
        }
    }

    /// <summary>
    /// One check in the order that keeps the CAD program answering: on its
    /// thread the assembly is read and TeamCraft asked, one item per step; the
    /// judging then works on plain data on a background thread.
    /// </summary>
    public sealed class CheckRun
    {
        private readonly AssemblyWalk walk;
        private readonly Func<string, FileStatus> status;
        private readonly string note;
        private readonly Dictionary<string, FileStatus> known = new Dictionary<string, FileStatus>(StringComparer.OrdinalIgnoreCase);
        private int asked;

        /// <summary>A check of <paramref name="walk"/>; <paramref name="status"/> is called on the stepping thread only.</summary>
        public CheckRun(AssemblyWalk walk, Func<string, FileStatus> status, string note = "")
        {
            this.walk = walk;
            this.status = status;
            this.note = note;
        }

        /// <summary>Reads one occurrence or asks for one file; <c>false</c> when nothing is left for this thread.</summary>
        public bool Step()
        {
            if (walk.Step())
            {
                return true;
            }
            if (asked >= walk.Components.Count)
            {
                return false;
            }
            var path = walk.Components[asked++].Path;
            if (path.Length > 0)
            {
                known[path] = status(path);
            }
            return true;
        }

        /// <summary>Judges what was read, away from the CAD program's thread. Only after <see cref="Step"/> returned <c>false</c>.</summary>
        public Task<CheckResult> Judge() =>
            Task.Run(() => AssemblyCheck.Result(walk, p => known.TryGetValue(p, out var s) ? s : default, note));
    }

    /// <summary>The rules of "Check assembly": what is a problem, and how parts are counted.</summary>
    public static class AssemblyCheck
    {
        // an assembly cannot contain itself; this only ends a walk through nonsense
        private const int Deepest = 40;

        // a parts list longer than this helps nobody and would stall the dialog
        internal const int MostRows = 20000;

        /// <summary>Problems and parts list of a finished walk.</summary>
        public static CheckResult Result(AssemblyWalk walk, Func<string, FileStatus> status, string note = "")
        {
            if (walk.Failed > 0)
            {
                var missed = walk.Failed == 1 ? "1 component could not be read (see the log)." : $"{walk.Failed} components could not be read (see the log).";
                note = note.Length == 0 ? missed : note + " " + missed;
            }
            var parts = Parts(walk, status, MostRows, out var incomplete);
            return new CheckResult(Problems(walk, status), parts, note, incomplete);
        }

        /// <summary>The problems of every file of the assembly, worst first.</summary>
        public static IReadOnlyList<CheckProblem> Problems(AssemblyWalk walk, Func<string, FileStatus> status)
        {
            var found = new List<CheckProblem>();
            var done = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            var numbers = new Dictionary<string, List<AsmComponent>>(StringComparer.OrdinalIgnoreCase);
            foreach (var c in walk.Components)
            {
                void Add(CheckSeverity severity, string text, string action)
                {
                    // model states share a file: say it once
                    if (done.Add(c.Path + "|" + c.Name + "|" + text))
                    {
                        found.Add(new CheckProblem(severity, c.Name, c.Missing ? "" : c.Path, text, action));
                    }
                }

                if (c.Missing)
                {
                    Add(CheckSeverity.Error, "Referenced file not found", "Get it in TeamCraft or resolve the link in Inventor.");
                    continue;
                }
                if (c.Library || c.Virtual)
                {
                    continue;
                }
                if (c.PartNumber != null)
                {
                    var number = c.PartNumber.Trim();
                    if (number.Length == 0)
                    {
                        Add(CheckSeverity.Warning, "Part Number is empty", "Fill in Part Number in iProperties.");
                    }
                    else
                    {
                        if (!numbers.TryGetValue(number, out var same))
                        {
                            numbers[number] = same = new List<AsmComponent>();
                        }
                        same.Add(c);
                    }
                }
                if (c.Path.Length == 0)
                {
                    Add(CheckSeverity.Error, "Never saved", "Save it into the TeamCraft folder.");
                    continue;
                }
                var s = status(c.Path);
                var state = s.State;
                if (state == null)
                {
                    continue;
                }
                if (state.Unmanaged == "outside")
                {
                    Add(CheckSeverity.Warning, "Outside the TeamCraft folder", "Move it into the TeamCraft folder and replace the reference.");
                    continue;
                }
                if (!state.Managed)
                {
                    Add(CheckSeverity.Warning, "Not in TeamCraft yet", "Add it with New item from file.");
                    continue;
                }
                var changed = s.Changed || state.File == "modified" || state.File == "moved_locally";
                if (state.File == "conflict")
                {
                    Add(CheckSeverity.Error, "Changed here and on the server", "Keep your version with Save Copy As, then Get latest.");
                }
                else if (changed && !state.LockMe && state.LockBy != null)
                {
                    Add(CheckSeverity.Error, $"Checked out by {state.LockBy}, but changed here", "Talk to them; keep your changes with Save Copy As.");
                }
                else if (changed && !state.LockMe)
                {
                    Add(CheckSeverity.Error, "Changed without check-out", "Check it out before you save or check in.");
                }
                if (s.OldInCad)
                {
                    Add(CheckSeverity.Warning, "Inventor still shows the old version", "Reload it from the TeamCraft panel.");
                }
                else if (state.File == "outdated" || state.File == "missing")
                {
                    Add(CheckSeverity.Warning, "Out of date", "Get latest in TeamCraft.");
                }
                else if (state.File == "moved")
                {
                    Add(CheckSeverity.Warning, "Moved to another folder on the server", "Get latest in TeamCraft.");
                }
                if (state.Latest != null)
                {
                    Add(CheckSeverity.Note, $"Revision {state.Latest} is newer", "Decide whether the assembly should use it.");
                }
            }
            foreach (var pair in numbers)
            {
                var files = pair.Value.Where(c => c.Path.Length > 0).Select(c => c.Path).Distinct(StringComparer.OrdinalIgnoreCase).ToList();
                if (files.Count < 2)
                {
                    continue;
                }
                foreach (var path in files)
                {
                    var others = files.Where(f => !string.Equals(f, path, StringComparison.OrdinalIgnoreCase)).Select(CadSession.FileName).ToList();
                    var names = string.Join(", ", others.Take(3)) + (others.Count > 3 ? $" and {others.Count - 3} more" : "");
                    found.Add(new CheckProblem(CheckSeverity.Warning, CadSession.FileName(path), path,
                        $"Part Number {pair.Key} is also used by {names}", "Give each file its own Part Number."));
                }
            }
            return found.OrderBy(p => p.Severity).ThenBy(p => p.File, StringComparer.OrdinalIgnoreCase).ThenBy(p => p.Text, StringComparer.Ordinal).ToList();
        }

        // the key is Inventor's full document name: "…\frame.iam<Light>"
        private static string ModelState(AsmComponent c)
        {
            var open = c.Key.Length > c.Path.Length ? c.Key.IndexOf('<', c.Path.Length) : -1;
            return open >= 0 && c.Key.EndsWith(">", StringComparison.Ordinal) ? c.Key.Substring(open + 1, c.Key.Length - open - 2) : "Primary";
        }

        /// <summary>The structure with quantities: suppressed, phantom and reference components as a bill of materials treats them.</summary>
        public static IReadOnlyList<PartRow> Parts(AssemblyWalk walk, Func<string, FileStatus> status) =>
            Parts(walk, status, MostRows, out _);

        /// <summary>As <see cref="Parts(AssemblyWalk, Func{string, FileStatus})"/>, at most <paramref name="most"/> lines; <paramref name="incomplete"/> says that some are missing.</summary>
        public static IReadOnlyList<PartRow> Parts(AssemblyWalk walk, Func<string, FileStatus> status, int most, out bool incomplete)
        {
            var cut = false;
            var rows = new List<(int Level, AsmComponent Component, int Quantity)>();
            var totals = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase);
            if (walk.Root != null)
            {
                Level(walk.Root, 1, 1);
            }
            incomplete = cut;
            // one file listed in several model states: each line names its own
            var several = new HashSet<string>(
                rows.Where(r => r.Component.Path.Length > 0)
                    .GroupBy(r => r.Component.Path, r => r.Component.Key, StringComparer.OrdinalIgnoreCase)
                    .Where(g => g.Distinct(StringComparer.OrdinalIgnoreCase).Count() > 1)
                    .Select(g => g.Key),
                StringComparer.OrdinalIgnoreCase);
            return rows.Select(r =>
            {
                var c = r.Component;
                var s = c.Path.Length > 0 && !c.Missing && !c.Library ? status(c.Path) : default;
                var name = several.Contains(c.Path) ? $"{c.Name} <{ModelState(c)}>" : c.Name;
                return new PartRow(r.Level, name, c.Missing ? "" : c.Path, c.PartNumber?.Trim() ?? "", s.State?.Label ?? "", StateText(c, s), r.Quantity, totals[c.Key]);
            }).ToList();

            void Level(AsmComponent assembly, int level, int times)
            {
                var here = new List<AsmComponent>();
                var count = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase);
                Count(assembly, 0);
                foreach (var c in here.OrderBy(c => c.Name, StringComparer.OrdinalIgnoreCase))
                {
                    if (rows.Count >= most)
                    {
                        cut = true;
                        return;
                    }
                    var quantity = count[c.Key];
                    totals[c.Key] = (totals.TryGetValue(c.Key, out var t) ? t : 0) + (quantity * times);
                    rows.Add((level, c, quantity));
                    // bought as it is: one line
                    if (c.Assembly && !Purchased(assembly, c))
                    {
                        if (level < Deepest)
                        {
                            Level(c, level + 1, times * quantity);
                        }
                        else
                        {
                            cut = true;
                        }
                    }
                }

                void Count(AsmComponent of, int through)
                {
                    foreach (var use in walk.Of(of))
                    {
                        if (use.Suppressed || use.Structure == BomStructure.Reference)
                        {
                            continue;
                        }
                        var c = use.Component;
                        if (use.Structure == BomStructure.Phantom)
                        {
                            if (through < Deepest)
                            {
                                Count(c, through + 1);
                            }
                            continue;
                        }
                        if (!count.ContainsKey(c.Key))
                        {
                            here.Add(c);
                            count[c.Key] = 0;
                        }
                        count[c.Key]++;
                    }
                }
            }

            bool Purchased(AsmComponent parent, AsmComponent c) =>
                Uses(parent, 0).Any(u => !u.Suppressed && u.Structure == BomStructure.Purchased && string.Equals(u.Component.Key, c.Key, StringComparison.OrdinalIgnoreCase));

            // the occurrences of an assembly, those of its phantoms included
            IEnumerable<AsmUse> Uses(AsmComponent of, int through) => walk.Of(of).SelectMany(u =>
                !u.Suppressed && u.Structure == BomStructure.Phantom && through < Deepest ? Uses(u.Component, through + 1) : new[] { u });
        }

        /// <summary>The state in a few words.</summary>
        public static string StateText(AsmComponent c, FileStatus s)
        {
            if (c.Missing)
            {
                return "file not found";
            }
            if (c.Virtual)
            {
                return "virtual";
            }
            if (c.Library)
            {
                return "library";
            }
            if (c.Path.Length == 0)
            {
                return "never saved";
            }
            var state = s.State;
            if (state == null)
            {
                return "unknown";
            }
            if (!state.Managed)
            {
                return state.Unmanaged == "outside" ? "outside TeamCraft folder" : "not in TeamCraft";
            }
            var words = new List<string>
            {
                state.LockMe ? "checked out by you" : state.LockBy != null ? "checked out by " + state.LockBy : "not checked out",
            };
            if (state.File == "conflict")
            {
                words.Add("conflict");
            }
            else if (s.OldInCad || state.File == "outdated" || state.File == "missing")
            {
                words.Add("out of date");
            }
            else if (s.Changed || state.File == "modified" || state.File == "moved_locally")
            {
                words.Add("changed");
            }
            return string.Join(", ", words);
        }
    }
}
