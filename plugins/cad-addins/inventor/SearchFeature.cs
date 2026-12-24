// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Linq;
using TeamCraft.Cad;
using TeamCraft.Cad.Windows;
using Inv = Inventor;

namespace TeamCraft.InventorAddIn
{
    /// <summary>
    /// The panel's "Select in model" and "Open". Only the selection and the
    /// camera are touched: no document is changed or saved.
    /// </summary>
    internal sealed class InventorModelPicker : IModelPicker
    {
        // the camera is left alone when the boxes take longer to ask for than this
        private const int ZoomTime = 400;

        private readonly Inv.Application app;

        public InventorModelPicker(Inv.Application app) => this.app = app;

        public bool CanSelect(IReadOnlyList<string> paths)
        {
            var can = false;
            WindowsHost.Guard("can select in model", () => can = Assembly() is { } assembly && Used(assembly, paths).Any());
            return can;
        }

        public int SelectInModel(IReadOnlyList<string> paths)
        {
            var count = 0;
            WindowsHost.Guard("select in model", () =>
            {
                var assembly = Assembly();
                if (assembly == null)
                {
                    return;
                }
                var found = new List<Inv.ComponentOccurrence>();
                var all = assembly.ComponentDefinition.Occurrences;
                foreach (var doc in Used(assembly, paths).ToList())
                {
                    // API help: ComponentOccurrences.AllReferencedOccurrences, at every level
                    foreach (Inv.ComponentOccurrence o in all.AllReferencedOccurrences[doc])
                    {
                        found.Add(o);
                    }
                }
                if (found.Count == 0)
                {
                    return;
                }
                var picked = app.TransientObjects.CreateObjectCollection();
                found.ForEach(o => picked.Add(o));
                var selection = assembly.SelectSet;
                selection.Clear();
                selection.SelectMultiple(picked);
                count = found.Count;
                WindowsHost.Guard("zoom to selection", () => Zoom(found));
            });
            return count;
        }

        public bool Open(string path)
        {
            var opened = false;
            WindowsHost.Guard("open " + path, () =>
            {
                var doc = app.Documents.Open(path, true);
                doc.Activate();
                opened = true;
            });
            return opened;
        }

        // the assembly in the window; not while a part of it is edited in place,
        // where its occurrences cannot be selected
        private Inv.AssemblyDocument? Assembly()
        {
            var active = app.ActiveDocument as Inv.AssemblyDocument;
            return active != null && (app.ActiveEditDocument as Inv._Document)?.FullDocumentName == active.FullDocumentName ? active : null;
        }

        // several documents (model states) can share one file
        private static IEnumerable<Inv._Document> Used(Inv.AssemblyDocument assembly, IReadOnlyList<string> paths)
        {
            var wanted = new HashSet<string>(paths, StringComparer.OrdinalIgnoreCase);
            return ((Inv._Document)assembly).AllReferencedDocuments.Cast<Inv._Document>().Where(d => wanted.Contains(d.FullFileName));
        }

        // centres the camera on the box around the occurrences (API help: Camera.Target, SetExtents, Apply)
        private void Zoom(IReadOnlyList<Inv.ComponentOccurrence> occurrences)
        {
            var watch = Stopwatch.StartNew();
            double[] low = { double.MaxValue, double.MaxValue, double.MaxValue };
            double[] high = { double.MinValue, double.MinValue, double.MinValue };
            foreach (var o in occurrences)
            {
                if (watch.ElapsedMilliseconds > ZoomTime)
                {
                    return;
                }
                var box = o.RangeBox;
                var min = box.MinPoint;
                var max = box.MaxPoint;
                double[] a = { min.X, min.Y, min.Z };
                double[] b = { max.X, max.Y, max.Z };
                for (var i = 0; i < 3; i++)
                {
                    low[i] = Math.Min(low[i], a[i]);
                    high[i] = Math.Max(high[i], b[i]);
                }
            }
            var size = Math.Sqrt(Enumerable.Range(0, 3).Sum(i => (high[i] - low[i]) * (high[i] - low[i])));
            if (size <= 0)
            {
                return;
            }
            var camera = app.ActiveView.Camera;
            var eye = camera.Eye;
            var target = camera.Target;
            var to = app.TransientGeometry.CreatePoint((low[0] + high[0]) / 2, (low[1] + high[1]) / 2, (low[2] + high[2]) / 2);
            camera.Eye = app.TransientGeometry.CreatePoint(eye.X + to.X - target.X, eye.Y + to.Y - target.Y, eye.Z + to.Z - target.Z);
            camera.Target = to;
            // room around it, so that the neighbours say where it is
            camera.SetExtents(size * 1.5, size * 1.5);
            camera.Apply();
        }
    }
}
