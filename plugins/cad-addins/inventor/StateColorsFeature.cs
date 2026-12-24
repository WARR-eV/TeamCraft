// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Linq;
using TeamCraft.Cad;
using TeamCraft.Cad.Windows;
using Inv = Inventor;
using Forms = System.Windows.Forms;

namespace TeamCraft.InventorAddIn
{
    /// <summary>
    /// <em>Show states in the model</em>: colors the parts of the active
    /// assembly by their TeamCraft state, with a legend; the button again, or
    /// closing the legend, takes the colors off. The document is not changed.
    /// </summary>
    internal sealed class StateColorsFeature : IRibbonFeature, IDisposable
    {
        private readonly Inv.Application app;
        private readonly CadSession session;
        private readonly InventorHost host;
        private readonly Inv.ApplicationEvents events;
        // state changes and edits of the assembly are gathered for a while
        private readonly Forms.Timer gather = new Forms.Timer { Interval = 800 };
        // one piece of work per tick, so that Inventor stays usable
        private readonly Forms.Timer work = new Forms.Timer { Interval = 15 };

        private ModelColoring? coloring;
        private IModelPainter? painter;
        private Inv.AssemblyDocument? assembly;
        private ColorLegendDialog? legend;
        private bool rescan;

        public StateColorsFeature(Inv.Application app, CadSession session, InventorHost host)
        {
            this.app = app;
            this.session = session;
            this.host = host;
            gather.Tick += (_, _) => Gathered();
            work.Tick += (_, _) => Work();
            events = app.ApplicationEvents;
            events.OnActivateDocument += OnActivate;
            events.OnCloseDocument += OnClose;
            events.OnDocumentChange += OnChange;
            events.OnQuit += OnQuit;
        }

        public string Id => "state_colors";

        public string Label => "Show states in the model";

        public string Tip => "Color the parts of this assembly by their TeamCraft state. Click again to switch the colors off.";

        public string Icon => "action-show";

        public string? WhyNot()
        {
            if (coloring != null)
            {
                return null;
            }
            var path = session.Within ?? session.Active?.Path;
            return RibbonText.NoLink(session.Link)
                ?? (path != null && path.EndsWith(".iam", StringComparison.OrdinalIgnoreCase) ? null : "Open a saved assembly.");
        }

        public void Run()
        {
            if (coloring != null)
            {
                Stop();
                return;
            }
            WindowsHost.Guard("state colors on", Start);
        }

        private void Start()
        {
            if (!(app.ActiveDocument is Inv.AssemblyDocument doc))
            {
                return;
            }
            assembly = doc;
            painter = host.Painter(doc);
            coloring = new ModelColoring(painter, GroupOf);

            var rows = StateColors.Painted
                .Select(c => (StateColors.Label(c), Color.FromArgb(unchecked((int)0xFF000000) | StateColors.Rgb(c))))
                .ToList();
            legend = new ColorLegendDialog(rows, DialogStyle.Current) { StartPosition = Forms.FormStartPosition.Manual };
            var owner = new IntPtr(app.MainFrameHWND);
            // top right of Inventor's screen, below the ribbon
            var area = Forms.Screen.FromHandle(owner).WorkingArea;
            legend.Location = new Point(area.Right - legend.Width - (area.Width / 5), area.Top + (area.Height / 5));
            legend.Toggled += i => WindowsHost.Guard("legend", () =>
            {
                coloring?.Toggle(StateColors.Painted[i]);
                ShowCounts();
                work.Start();
            });
            // the window closes itself: Stop must not close it again
            legend.FormClosed += (_, _) =>
            {
                legend = null;
                Stop();
            };
            legend.Show(new Owner(owner));
            session.Changed += StatesChanged;
            ShowCounts();
            work.Start();
        }

        private StateColor GroupOf(ModelPart part)
        {
            var doc = session.Find(part.Path);
            return StateColors.Of(doc?.State, doc?.OldInCad ?? false, part.Library);
        }

        private void Work() => WindowsHost.Guard("state colors", () =>
        {
            var more = false;
            var clock = Stopwatch.StartNew();
            var reading = coloring?.Reading ?? false;
            while (coloring != null && (more = coloring.Step()) && clock.ElapsedMilliseconds < 100)
            {
            }
            if (!more)
            {
                work.Stop();
            }
            if (!more || reading != (coloring?.Reading ?? false))
            {
                ShowCounts();
            }
        });

        private void StatesChanged()
        {
            if (!gather.Enabled)
            {
                gather.Start();
            }
        }

        private void Gathered() => WindowsHost.Guard("state colors update", () =>
        {
            // an assembly changed while it was read: look again once that is done
            if (coloring != null && rescan && coloring.Reading)
            {
                return;
            }
            gather.Stop();
            if (coloring == null)
            {
                return;
            }
            if (rescan)
            {
                rescan = false;
                coloring.Rescan();
            }
            coloring.Refresh();
            ShowCounts();
            work.Start();
        });

        private void ShowCounts()
        {
            if (coloring == null || legend == null)
            {
                return;
            }
            for (var i = 0; i < StateColors.Painted.Count; i++)
            {
                var color = StateColors.Painted[i];
                legend.Set(i, Count(color), coloring.Shown(color));
            }
            var unknown = Count(StateColor.Unknown);
            legend.Status = coloring.Reading ? "Reading the assembly…"
                : unknown > 0 ? $"{unknown} parts without a state yet (not colored)."
                : "Free and current parts stay uncolored.";
        }

        private int Count(StateColor color) => coloring != null && coloring.Counts.TryGetValue(color, out var n) ? n : 0;

        /// <summary>Takes the colors off and closes the legend.</summary>
        private void Stop()
        {
            if (coloring == null)
            {
                return;
            }
            coloring = null;
            assembly = null;
            rescan = false;
            session.Changed -= StatesChanged;
            gather.Stop();
            work.Stop();
            WindowsHost.Guard("state colors off", () => painter?.Dispose());
            painter = null;
            var window = legend;
            legend = null;
            WindowsHost.Guard("legend close", () =>
            {
                window?.Close();
            });
        }

        private void OnActivate(Inv._Document doc, Inv.EventTimingEnum beforeOrAfter, Inv.NameValueMap context, out Inv.HandlingCodeEnum handlingCode)
        {
            handlingCode = Inv.HandlingCodeEnum.kEventNotHandled;
            if (beforeOrAfter == Inv.EventTimingEnum.kAfter)
            {
                WindowsHost.Guard("state colors, activate", () =>
                {
                    if (assembly != null && doc.FullDocumentName != assembly.FullDocumentName)
                    {
                        Stop();
                    }
                });
            }
        }

        private void OnClose(Inv._Document doc, string fullDocumentName, Inv.EventTimingEnum beforeOrAfter, Inv.NameValueMap context, out Inv.HandlingCodeEnum handlingCode)
        {
            handlingCode = Inv.HandlingCodeEnum.kEventNotHandled;
            // before: the highlight sets are still there to delete
            if (beforeOrAfter == Inv.EventTimingEnum.kBefore)
            {
                WindowsHost.Guard("state colors, close", () =>
                {
                    if (assembly != null && fullDocumentName == assembly.FullDocumentName)
                    {
                        Stop();
                    }
                });
            }
        }

        private void OnChange(Inv._Document doc, Inv.EventTimingEnum beforeOrAfter, Inv.CommandTypesEnum reasonsForChange, Inv.NameValueMap context, out Inv.HandlingCodeEnum handlingCode)
        {
            handlingCode = Inv.HandlingCodeEnum.kEventNotHandled;
            if (coloring == null || beforeOrAfter != Inv.EventTimingEnum.kAfter)
            {
                return;
            }
            WindowsHost.Guard("state colors, change", () =>
            {
                // parts are added or removed in assemblies only
                if (doc.DocumentType == Inv.DocumentTypeEnum.kAssemblyDocumentObject)
                {
                    rescan = true;
                    StatesChanged();
                }
            });
        }

        private void OnQuit(Inv.EventTimingEnum beforeOrAfter, Inv.NameValueMap context, out Inv.HandlingCodeEnum handlingCode)
        {
            handlingCode = Inv.HandlingCodeEnum.kEventNotHandled;
            if (beforeOrAfter == Inv.EventTimingEnum.kBefore)
            {
                Stop();
            }
        }

        public void Dispose()
        {
            Stop();
            WindowsHost.Guard("state colors events off", () =>
            {
                events.OnActivateDocument -= OnActivate;
                events.OnCloseDocument -= OnClose;
                events.OnDocumentChange -= OnChange;
                events.OnQuit -= OnQuit;
            });
            gather.Dispose();
            work.Dispose();
        }

        private sealed class Owner : Forms.IWin32Window
        {
            public Owner(IntPtr handle) => Handle = handle;

            public IntPtr Handle { get; }
        }
    }
}
