// SPDX-License-Identifier: MPL-2.0
using System;
using System.Drawing;
using System.Linq;
using System.Windows.Forms;

namespace TeamCraft.Cad.Windows
{
    /// <summary>
    /// The TeamCraft panel inside the CAD program: the link to the desktop
    /// app, the active document (item, revision, name, summary, why a change
    /// is not safe) with its buttons, the last answer of TeamCraft, and every
    /// open document with a state glyph. Redraws at most every 150 ms.
    /// </summary>
    public sealed class StatusPanel : UserControl
    {
        private readonly CadSession session;
        private readonly Label link = new Label { AutoSize = true, Font = new Font(SystemFonts.MessageBoxFont ?? DefaultFont, FontStyle.Bold) };
        private readonly Button start = new Button { Text = "Start TeamCraft", AutoSize = true };
        private readonly Label title = new Label { AutoSize = true, Font = new Font(SystemFonts.MessageBoxFont ?? DefaultFont, FontStyle.Bold) };
        private readonly Label item = new Label { AutoSize = true };
        private readonly Label summary = new Label { AutoSize = true };
        private readonly Label why = new Label { AutoSize = true, ForeColor = Color.DarkRed };
        private readonly Button checkOut = new Button { Text = "Check out", AutoSize = true };
        private readonly Button checkIn = new Button { Text = "Save and check in", AutoSize = true };
        private readonly Button getLatest = new Button { Text = "Get latest", AutoSize = true };
        private readonly Button show = new Button { Text = "Show in TeamCraft", AutoSize = true };
        private readonly Label notice = new Label { AutoSize = true, ForeColor = SystemColors.GrayText };
        private readonly ListView list = new SmoothList
        {
            View = View.Details,
            FullRowSelect = true,
            HeaderStyle = ColumnHeaderStyle.Nonclickable,
            Dock = DockStyle.Fill,
            HideSelection = false,
        };
        private readonly Timer redraw = new Timer { Interval = 150 };
        private readonly FlowLayoutPanel top = new SmoothFlow
        {
            FlowDirection = FlowDirection.TopDown,
            WrapContents = false,
            AutoSize = true,
            Dock = DockStyle.Top,
        };
        private readonly Font bold;
        private bool pending;
        private int wrapWidth = -1;

        /// <summary>A panel for <paramref name="session"/>; create it on the user-interface thread.</summary>
        public StatusPanel(CadSession session)
        {
            this.session = session;
            AutoScaleMode = AutoScaleMode.Font;
            Font = SystemFonts.MessageBoxFont ?? Font;
            Padding = new Padding(6);
            MinimumSize = new Size(240, 200);
            // resizing the docked window repaints once, not control by control
            SetStyle(ControlStyles.OptimizedDoubleBuffer | ControlStyles.AllPaintingInWmPaint, true);
            bold = new Font(Font, FontStyle.Bold);

            var actions = new SmoothFlow { AutoSize = true, WrapContents = true, Margin = new Padding(0, 6, 0, 0) };
            actions.Controls.AddRange(new Control[] { checkOut, checkIn, getLatest, show });
            var listTitle = new Label { Text = "Open documents", AutoSize = true, Margin = new Padding(0, 10, 0, 2), Font = bold };
            top.Controls.AddRange(new Control[] { link, start, title, item, summary, why, actions, notice, listTitle });

            list.Columns.Add("", 26);
            list.Columns.Add("File", 160);
            list.Columns.Add("Item", 110);
            list.Columns.Add("State", 260);
            Controls.Add(list);
            Controls.Add(top);

            start.Click += (_, _) => Run(session.StartDesktop);
            checkOut.Click += (_, _) => OnActive(p => session.CheckOut(p));
            checkIn.Click += (_, _) => OnActive(p => session.CheckIn(p));
            getLatest.Click += (_, _) => OnActive(p => session.GetLatest(p));
            show.Click += (_, _) => OnActive(p => session.Show(p));
            Resize += (_, _) => Wrap();
            redraw.Tick += (_, _) =>
            {
                redraw.Stop();
                pending = false;
                WindowsHost.Guard("panel", Draw);
            };
            session.Changed += Later;
            Draw();
        }

        /// <summary>The glyph of a document in the list.</summary>
        public static (string Glyph, Color Color, string Meaning) Glyph(DocMark mark) => mark switch
        {
            DocMark.Mine => ("●", Color.ForestGreen, "Checked out by you"),
            DocMark.Free => ("○", Color.DarkGoldenrod, "Not checked out"),
            DocMark.Other => ("■", Color.Firebrick, "Checked out by somebody else"),
            DocMark.Frozen => ("◆", Color.DimGray, "Cannot be changed now"),
            DocMark.Unmanaged => ("–", Color.Gray, "Not a TeamCraft file"),
            _ => ("?", Color.Gray, "State unknown"),
        };

        private static void Run(Action action) => WindowsHost.Guard("panel button", action);

        private void OnActive(Action<string> action)
        {
            var active = session.Active;
            if (active != null)
            {
                Run(() => action(active.Path));
            }
        }

        private void Later()
        {
            if (!pending && !IsDisposed)
            {
                pending = true;
                redraw.Start();
            }
        }

        // the labels wrap at the panel's width: laid out once per new width,
        // not once per label and resize step
        private void Wrap()
        {
            var width = Math.Max(160, ClientSize.Width - Padding.Horizontal - 8);
            if (width == wrapWidth)
            {
                return;
            }
            wrapWidth = width;
            top.SuspendLayout();
            foreach (var l in new[] { link, title, item, summary, why, notice })
            {
                l.MaximumSize = new Size(width, 0);
            }
            top.ResumeLayout(true);
        }

        private void Draw()
        {
            if (IsDisposed)
            {
                return;
            }
            SuspendLayout();
            link.Text = session.LinkText;
            start.Visible = session.CanStartDesktop;
            var active = session.Active;
            var s = active?.State;
            title.Text = active?.Name ?? "No saved document is active";
            item.Text = s == null || !s.Managed ? "" : string.Join(" · ", new[] { s.Label, s.Name, s.Project }.Where(x => !string.IsNullOrEmpty(x)));
            item.Visible = item.Text.Length > 0;
            summary.Text = active?.Summary ?? "";
            why.Text = s != null && !s.EditOk ? s.EditWhy ?? "" : "";
            why.Visible = why.Text.Length > 0;
            var b = session.ButtonsFor(active?.Path);
            checkOut.Enabled = b.CheckOut;
            checkIn.Enabled = b.CheckIn;
            getLatest.Enabled = b.GetLatest;
            show.Enabled = b.Show;
            notice.Text = session.Notice ?? "";
            notice.Visible = notice.Text.Length > 0;
            Wrap();
            ResumeLayout(true);

            list.BeginUpdate();
            list.Items.Clear();
            foreach (var d in session.Documents)
            {
                var (glyph, color, meaning) = Glyph(d.Mark);
                var row = new ListViewItem(new[] { glyph, d.Name, d.State?.Label ?? "", d.Summary })
                {
                    ForeColor = color,
                    ToolTipText = meaning + " – " + d.Path,
                    UseItemStyleForSubItems = false,
                };
                for (var i = 1; i < row.SubItems.Count; i++)
                {
                    row.SubItems[i].ForeColor = SystemColors.WindowText;
                }
                if (active != null && string.Equals(d.Path, active.Path, StringComparison.OrdinalIgnoreCase))
                {
                    row.Font = bold;
                }
                list.Items.Add(row);
            }
            list.ShowItemToolTips = true;
            list.EndUpdate();
        }

        /// <inheritdoc/>
        protected override void Dispose(bool disposing)
        {
            if (disposing)
            {
                session.Changed -= Later;
                redraw.Dispose();
            }
            base.Dispose(disposing);
            if (disposing)
            {
                // after the controls that use it
                bold.Dispose();
            }
        }

        private sealed class SmoothList : ListView
        {
            public SmoothList()
            {
                DoubleBuffered = true;
            }
        }

        private sealed class SmoothFlow : FlowLayoutPanel
        {
            public SmoothFlow()
            {
                DoubleBuffered = true;
            }
        }
    }
}
