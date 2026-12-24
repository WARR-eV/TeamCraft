// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using TeamCraft.Cad;
using TeamCraft.Cad.Windows;
using Inv = Inventor;

namespace TeamCraft.InventorAddIn
{
    internal sealed partial class InventorHost
    {
        /// <summary>A painter for an open assembly.</summary>
        public IModelPainter Painter(Inv.AssemblyDocument assembly) => new HighlightPainter(app, assembly, LibraryFolders());

        /// <summary>
        /// Colors parts with highlight sets (API help:
        /// <c>Document.CreateHighlightSet</c>, <c>HighlightSet.Color</c>): they
        /// are display only. No appearance is overridden, so the document is
        /// not changed.
        /// </summary>
        private sealed class HighlightPainter : IModelPainter
        {
            private readonly Inv.Application app;
            private readonly Inv.AssemblyDocument assembly;
            private readonly List<string> library;
            private readonly Dictionary<StateColor, Inv.HighlightSet> sets = new Dictionary<StateColor, Inv.HighlightSet>();
            private Inv.ComponentOccurrencesEnumerator? leaves;

            public HighlightPainter(Inv.Application app, Inv.AssemblyDocument assembly, List<string> library)
            {
                this.app = app;
                this.assembly = assembly;
                this.library = library;
            }

            public int List()
            {
                var count = 0;
                WindowsHost.Guard("leaf occurrences", () =>
                {
                    leaves = assembly.ComponentDefinition.Occurrences.AllLeafOccurrences;
                    count = leaves.Count;
                });
                return count;
            }

            public string Outline()
            {
                var outline = "";
                WindowsHost.Guard("assembly outline", () =>
                {
                    var files = new List<string>();
                    foreach (Inv._Document used in assembly.AllReferencedDocuments)
                    {
                        files.Add(used.FullFileName);
                    }
                    files.Sort(StringComparer.OrdinalIgnoreCase);
                    var count = assembly.ComponentDefinition.Occurrences.AllLeafOccurrences.Count;
                    outline = count + "|" + string.Join("|", files);
                });
                return outline;
            }

            public ModelPart? Read(int index)
            {
                try
                {
                    var occurrence = leaves![index + 1];
                    if (occurrence.Suppressed)
                    {
                        return null;
                    }
                    // the file's name from the reference: nothing is loaded
                    var path = occurrence.ReferencedDocumentDescriptor?.ReferencedFileDescriptor?.FullFileName;
                    if (string.IsNullOrEmpty(path))
                    {
                        return null;
                    }
                    return new ModelPart(occurrence.Name, path!, SaveOrder.IsUnder(path!, library));
                }
#pragma warning disable CA1031 // virtual components and whatever Inventor refuses
                catch (Exception e)
                {
                    Log.Write($"color, occurrence {index + 1}: {e.GetType().Name}: {e.Message}");
                    return null;
                }
#pragma warning restore CA1031
            }

            public void Add(StateColor color, IReadOnlyList<int> indices) => WindowsHost.Guard("highlight", () =>
            {
                if (!sets.TryGetValue(color, out var set))
                {
                    set = assembly.CreateHighlightSet();
                    var rgb = StateColors.Rgb(color);
                    set.Color = app.TransientObjects.CreateColor((byte)(rgb >> 16), (byte)(rgb >> 8), (byte)rgb);
                    sets[color] = set;
                }
                var items = app.TransientObjects.CreateObjectCollection();
                foreach (var i in indices)
                {
                    // one that is gone must not take the others with it
                    WindowsHost.Guard("highlight occurrence", () => items.Add(leaves![i + 1]));
                }
                set.AddMultipleItems(items);
            });

            public void Clear(StateColor color)
            {
                if (sets.TryGetValue(color, out var set))
                {
                    WindowsHost.Guard("highlight off", set.Clear);
                }
            }

            public void Dispose()
            {
                foreach (var set in sets.Values)
                {
                    WindowsHost.Guard("highlight delete", set.Delete);
                }
                sets.Clear();
                leaves = null;
            }
        }
    }
}
