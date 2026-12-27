// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Linq;

namespace TeamCraft.Cad
{
    /// <summary>One part occurrence of the assembly.</summary>
    public readonly struct ModelPart : IEquatable<ModelPart>
    {
        /// <summary>A part; <paramref name="name"/> tells occurrences of one file apart.</summary>
        public ModelPart(string name, string path, bool library)
        {
            Name = name;
            Path = path;
            Library = library;
        }

        /// <summary>The occurrence's name.</summary>
        public string Name { get; }

        /// <summary>Its file.</summary>
        public string Path { get; }

        /// <summary>A library or Content Center part.</summary>
        public bool Library { get; }

        /// <inheritdoc/>
        public bool Equals(ModelPart other) => Name == other.Name && Path == other.Path && Library == other.Library;

        /// <inheritdoc/>
        public override bool Equals(object? obj) => obj is ModelPart p && Equals(p);

        /// <inheritdoc/>
        public override int GetHashCode() => (Name, Path).GetHashCode();
    }

    /// <summary>
    /// What coloring needs from the CAD program. Painting must not change the
    /// document.
    /// </summary>
    public interface IModelPainter : IDisposable
    {
        /// <summary>Looks at the assembly again; returns how many part occurrences it has.</summary>
        int List();

        /// <summary>
        /// A cheap summary of what the assembly holds now – how many
        /// occurrences, of which files; the last <see cref="List"/> stays.
        /// </summary>
        string Outline();

        /// <summary>Occurrence <paramref name="index"/> of the last <see cref="List"/>; <c>null</c> for one without a file or suppressed.</summary>
        ModelPart? Read(int index);

        /// <summary>Colors these occurrences in addition.</summary>
        void Add(StateColor color, IReadOnlyList<int> indices);

        /// <summary>Removes one color from all occurrences.</summary>
        void Clear(StateColor color);
    }

    /// <summary>
    /// Keeps the colors of an assembly's parts in step with their states, in
    /// pieces: <see cref="Step"/> does a little and tells whether more is left,
    /// so that a large assembly does not stop the CAD program. A color is only
    /// painted again when its parts changed.
    /// </summary>
    public sealed class ModelColoring
    {
        /// <summary>Occurrences read in one step.</summary>
        public const int ReadChunk = 5;

        /// <summary>Occurrences colored in one step.</summary>
        public const int PaintChunk = 10;

        private readonly IModelPainter painter;
        private readonly Func<ModelPart, StateColor> groupOf;
        private readonly HashSet<StateColor> hidden = new HashSet<StateColor>();
        // what each color shows now, or is being painted with
        private readonly Dictionary<StateColor, List<int>> painted = new Dictionary<StateColor, List<int>>();
        private readonly Queue<(StateColor Color, List<int> Indices)> work = new Queue<(StateColor, List<int>)>();
        private List<(int Index, ModelPart Part)> parts = new List<(int, ModelPart)>();
        private List<(int Index, ModelPart Part)>? reading;
        private int next;
        private int total;
        private string outline = "";

        /// <summary>Colors through <paramref name="painter"/>; <paramref name="groupOf"/> asks for a part's current group.</summary>
        public ModelColoring(IModelPainter painter, Func<ModelPart, StateColor> groupOf)
        {
            this.painter = painter;
            this.groupOf = groupOf;
            Rescan();
        }

        /// <summary>The assembly is still being read: the counts are not complete.</summary>
        public bool Reading => reading != null;

        /// <summary>Occurrences per group (painted or hidden), as of the last <see cref="Refresh"/>.</summary>
        public IReadOnlyDictionary<StateColor, int> Counts { get; private set; } = new Dictionary<StateColor, int>();

        /// <summary>The color is switched on.</summary>
        public bool Shown(StateColor color) => !hidden.Contains(color);

        /// <summary>Switches a color on or off.</summary>
        public void Toggle(StateColor color)
        {
            if (!hidden.Remove(color))
            {
                hidden.Add(color);
            }
            Refresh();
        }

        /// <summary>The assembly may have other parts now: read it again, in steps.</summary>
        public void Rescan()
        {
            total = painter.List();
            outline = painter.Outline();
            next = 0;
            reading = new List<(int, ModelPart)>();
        }

        /// <summary>After a change of the assembly: reads it again only when it holds another number of occurrences or other files.</summary>
        public void Look()
        {
            if (painter.Outline() != outline)
            {
                Rescan();
            }
        }

        /// <summary>Reading or coloring is left.</summary>
        public bool Working => reading != null || work.Count > 0;

        /// <summary>States may have changed: queues what has to be painted again.</summary>
        public void Refresh()
        {
            if (reading != null)
            {
                return;
            }
            var groups = new Dictionary<StateColor, List<int>>();
            var counts = new Dictionary<StateColor, int>();
            // many occurrences of one file: ask once
            var asked = new Dictionary<(string, bool), StateColor>();
            foreach (var (index, part) in parts)
            {
                if (!asked.TryGetValue((part.Path, part.Library), out var color))
                {
                    asked[(part.Path, part.Library)] = color = groupOf(part);
                }
                counts[color] = counts.TryGetValue(color, out var n) ? n + 1 : 1;
                if (!groups.TryGetValue(color, out var list))
                {
                    groups[color] = list = new List<int>();
                }
                list.Add(index);
            }
            Counts = counts;
            foreach (var color in StateColors.Painted)
            {
                var want = !hidden.Contains(color) && groups.TryGetValue(color, out var list) ? list : new List<int>();
                var have = painted.TryGetValue(color, out var p) ? p : new List<int>();
                if (want.SequenceEqual(have))
                {
                    continue;
                }
                // drop what is still queued for this color
                var keep = work.Where(w => w.Color != color).ToList();
                work.Clear();
                keep.ForEach(work.Enqueue);
                if (have.Count > 0)
                {
                    painter.Clear(color);
                }
                painted[color] = want;
                for (var i = 0; i < want.Count; i += PaintChunk)
                {
                    work.Enqueue((color, want.GetRange(i, Math.Min(PaintChunk, want.Count - i))));
                }
            }
        }

        /// <summary>Does the next piece; <c>false</c> when nothing is left.</summary>
        public bool Step()
        {
            if (reading != null)
            {
                for (var end = Math.Min(total, next + ReadChunk); next < end; next++)
                {
                    var part = painter.Read(next);
                    if (part != null)
                    {
                        reading.Add((next, part.Value));
                    }
                }
                if (next < total)
                {
                    return true;
                }
                var same = reading.SequenceEqual(parts);
                parts = reading;
                reading = null;
                if (!same)
                {
                    foreach (var color in StateColors.Painted)
                    {
                        painter.Clear(color);
                    }
                    painted.Clear();
                    work.Clear();
                }
                Refresh();
                return work.Count > 0;
            }
            if (work.Count > 0)
            {
                var (color, indices) = work.Dequeue();
                painter.Add(color, indices);
            }
            return work.Count > 0;
        }
    }
}
