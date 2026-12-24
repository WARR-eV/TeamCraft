// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Threading.Tasks;
using System.Windows.Forms;

namespace TeamCraft.Cad.Windows
{
    /// <summary>
    /// "Check assembly": reads the assembly in short slices, then shows the
    /// problems and the parts list. It changes nothing; a double click asks to
    /// open a file.
    /// </summary>
    public sealed class CheckDialog : DialogBase
    {
        // the CAD program answers again after each slice
        private static readonly TimeSpan Slice = TimeSpan.FromMilliseconds(100);

        private readonly Label status;
        private readonly Tab problemsTab;
        private readonly Tab partsTab;
        private readonly Button copy;
        private readonly Button open;
        private readonly DataGridView problems;
        private readonly DataGridView parts;
        private readonly TextBox detail;
        private CheckResult? result;

        internal CheckDialog(string assembly, DialogStyle style, IWin32Window? owner)
            : base(style, "TeamCraft – Check assembly")
        {
            var room = Room(owner);
            var pad = Px(16);
            var width = Math.Min(Px(880), room.Width - (2 * pad) - Px(16));
            var bold = new Font(Font.FontFamily, Font.SizeInPoints * 1.3f, FontStyle.Bold);

            var title = Line("Check " + assembly, width, bold);
            title.Location = new Point(pad, pad);
            Controls.Add(title);
            status = new Label { Font = Font, ForeColor = Muted, UseMnemonic = false, AutoEllipsis = true, Text = "Reading the assembly…" };
            status.SetBounds(pad, title.Bottom + Px(6), width, Math.Max(Px(20), Font.Height + Px(4)));
            Controls.Add(status);

            problemsTab = NewTab("&Problems");
            partsTab = NewTab("Parts &list");
            problemsTab.Checked = true;
            partsTab.Margin = new Padding(Px(4), 0, 0, 0);
            problemsTab.Enabled = partsTab.Enabled = false;
            // a fixed size: AutoSize left the panel at its default 200 x 100, and that covered the start of the list
            var tabs = new FlowLayoutPanel { Font = Font, WrapContents = false, Margin = Padding.Empty, TabIndex = 0 };
            tabs.Controls.AddRange(new Control[] { problemsTab, partsTab });
            tabs.SetBounds(pad, status.Bottom + Px(8), width, Math.Max(tabs.GetPreferredSize(Size.Empty).Height, Px(32)));
            Controls.Add(tabs);
            var top = tabs.Bottom + Px(8);

            copy = Push("&Copy parts list");
            open = Push("&Open file");
            var close = Push("Close");
            copy.Enabled = open.Enabled = false;
            close.DialogResult = DialogResult.Cancel;
            var row = ButtonRow(width, copy, open, close);
            row.TabIndex = 2;

            var caption = SystemInformation.CaptionHeight + Px(8);
            var height = Math.Max(Px(120), Math.Min(Px(380), room.Height - caption - top - row.Height - pad - Px(12)));
            problems = Grid("Problems", new[] { ("Severity", 70), ("File", 170), ("Problem", 290), ("What to do", 300) }, false);
            parts = Grid("Parts list", new[] { ("Component", 270), ("Qty", 50), ("Total", 55), ("Part Number", 150), ("TeamCraft", 115), ("State", 200) }, true);
            foreach (var grid in new[] { problems, parts })
            {
                grid.SetBounds(pad, top, width, height);
                Controls.Add(grid);
            }
            parts.Visible = false;
            // the selected problem in full, also a name too long for its column
            detail = new TextBox
            {
                Font = Font,
                AccessibleName = "Selected problem",
                Multiline = true,
                ReadOnly = true,
                BorderStyle = BorderStyle.None,
                BackColor = BackColor,
                ForeColor = ForeColor,
                TabIndex = 1,
            };
            var lines = (Font.Height * 3) + Px(4);
            problems.Height = height - lines - Px(8);
            detail.SetBounds(pad, problems.Bottom + Px(8), width, lines);
            Controls.Add(detail);
            row.Location = new Point(pad, top + height + Px(12));
            Controls.Add(row);
            ClientSize = new Size(width + (2 * pad), row.Bottom + pad);

            partsTab.CheckedChanged += (_, _) => ShowTab(partsTab.Checked);
            open.Click += (_, _) => Pick();
            copy.Click += (_, _) => Copy();

            StartPosition = owner == null ? FormStartPosition.CenterScreen : FormStartPosition.CenterParent;
            CancelButton = close;
            ActiveControl = close;
        }

        /// <summary>The file the user asked to open; <c>null</c> for none.</summary>
        public string? Wanted { get; private set; }

        /// <summary>
        /// Shows the dialog and reads meanwhile: <paramref name="step"/> reads a
        /// little and returns <c>false</c> when all is read, <paramref name="progress"/>
        /// counts, <paramref name="judge"/> judges on another thread. Closing it cancels. Returns
        /// the file to open, or <c>null</c>.
        /// </summary>
        public static string? Run(IWin32Window? owner, string assembly, Func<bool> step, Func<int> progress, Func<Task<CheckResult>> judge)
        {
            using var dialog = new CheckDialog(assembly, DialogStyle.Current, owner);
            using var timer = new Timer { Interval = 15 };
            Task<CheckResult>? judging = null;
            timer.Tick += (_, _) =>
            {
                try
                {
                    if (judging != null)
                    {
                        if (judging.IsCompleted)
                        {
                            timer.Stop();
                            dialog.Fill(judging.GetAwaiter().GetResult());
                        }
                        return;
                    }
                    var time = Stopwatch.StartNew();
                    while (step())
                    {
                        if (time.Elapsed >= Slice)
                        {
                            dialog.status.Text = $"Reading the assembly… {progress()} components so far";
                            return;
                        }
                    }
                    dialog.status.Text = "Checking…";
                    judging = judge();
                }
#pragma warning disable CA1031 // never into the CAD program
                catch (Exception e)
                {
                    timer.Stop();
                    Log.Error("check assembly", e);
                    dialog.status.Text = "The check failed – see the log.";
                }
#pragma warning restore CA1031
            };
            dialog.Shown += (_, _) => timer.Start();
            dialog.ShowDialog(owner);
            timer.Stop();
            return dialog.Wanted;
        }

        /// <summary>Shows what the check found.</summary>
        internal void Fill(CheckResult found)
        {
            result = found;
            var errors = 0;
            var warnings = 0;
            foreach (var p in found.Problems)
            {
                errors += p.Severity == CheckSeverity.Error ? 1 : 0;
                warnings += p.Severity == CheckSeverity.Warning ? 1 : 0;
            }
            problems.RowCount = found.Problems.Count;
            parts.RowCount = found.Parts.Count;
            var summary = found.Problems.Count == 0
                ? "No problems found."
                : $"{Count(errors, "error")}, {Count(warnings, "warning")}, {Count(found.Problems.Count - errors - warnings, "note")}.";
            status.Text = found.Note.Length == 0 ? summary : summary + "  " + found.Note;
            if (found.Incomplete)
            {
                // first and in red: the quantities cannot be trusted
                status.Text = CheckResult.CutOff + "  " + status.Text;
                status.ForeColor = Danger;
            }
            status.AccessibleName = status.Text;
            problemsTab.Text = $"&Problems ({found.Problems.Count})";
            problemsTab.AccessibleName = $"Problems ({found.Problems.Count})";
            problemsTab.Fit(Px(16), Px(32));
            problemsTab.Enabled = partsTab.Enabled = true;
            copy.Enabled = found.Parts.Count > 0;
            ShowTab(false);
        }

        internal void ShowTab(bool list)
        {
            (list ? partsTab : problemsTab).Checked = true;
            parts.Visible = list;
            problems.Visible = detail.Visible = !list;
            Current();
        }

        // the tabs and the selected row take the panel's colours, a contrast theme Windows' own
        private PanelTheme Theme => Dark ? PanelTheme.Dark : PanelTheme.Light;

        private Tab NewTab(string text)
        {
            var contrast = SystemInformation.HighContrast;
            var tab = new Tab
            {
                Font = Font,
                Text = text,
                AccessibleName = text.Replace("&", ""),
                Margin = Padding.Empty,
                Ink = ForeColor,
                Dim = contrast ? ForeColor : Muted,
                Line = contrast ? SystemColors.Highlight : Theme.Accent,
                Thickness = Math.Max(2, Px(3)),
            };
            tab.Fit(Px(16), Px(32));
            return tab;
        }

        private static string Count(int n, string what) => $"{n} {what}{(n == 1 ? "" : "s")}";

        private DataGridView ActiveGrid => parts.Visible ? parts : problems;

        private string? Selected
        {
            get
            {
                var row = ActiveGrid.CurrentCell?.RowIndex ?? -1;
                if (result == null || row < 0)
                {
                    return null;
                }
                var path = parts.Visible
                    ? row < result.Parts.Count ? result.Parts[row].Path : ""
                    : row < result.Problems.Count ? result.Problems[row].Path : "";
                return path.Length > 0 ? path : null;
            }
        }

        private object? Value(bool list, int row, int column)
        {
            if (result == null || row < 0 || row >= (list ? result.Parts.Count : result.Problems.Count))
            {
                return null;
            }
            if (list)
            {
                var r = result.Parts[row];
                return column switch
                {
                    0 => new string(' ', 4 * (r.Level - 1)) + r.File,
                    1 => r.Quantity,
                    2 => r.Total,
                    3 => r.PartNumber,
                    4 => r.Item,
                    _ => r.State,
                };
            }
            var p = result.Problems[row];
            return column switch { 0 => p.Severity.ToString(), 1 => p.File, 2 => p.Text, _ => p.Action };
        }

        private void Current()
        {
            open.Enabled = result != null && Selected != null;
            var row = problems.CurrentCell?.RowIndex ?? -1;
            var p = result != null && row >= 0 && row < result.Problems.Count ? result.Problems[row] : null;
            detail.Text = p == null ? "" : $"{p.File}: {p.Text}\r\n{p.Action}";
        }

        private void Pick()
        {
            if (Selected is string path)
            {
                Wanted = path;
                DialogResult = DialogResult.OK;
                Close();
            }
        }

        private void Copy()
        {
            if (result == null)
            {
                return;
            }
            try
            {
                Clipboard.SetText(result.Table());
                status.Text = result.Incomplete ? "Copied, but the " + CheckResult.CutOff : "Parts list copied – paste it into a spreadsheet.";
            }
            catch (ExternalException e)
            {
                Log.Error("copy parts list", e);
                status.Text = "The clipboard is in use – try again.";
            }
        }

        private DataGridView Grid(string name, (string Title, int Width)[] columns, bool list)
        {
            var back = BackColor;
            var header = Dark ? Color.FromArgb(45, 45, 45) : SystemColors.Control;
            var grid = new DataGridView
            {
                Font = Font,
                AccessibleName = name,
                ReadOnly = true,
                VirtualMode = true,
                AllowUserToAddRows = false,
                AllowUserToDeleteRows = false,
                AllowUserToResizeRows = false,
                RowHeadersVisible = false,
                MultiSelect = false,
                SelectionMode = DataGridViewSelectionMode.FullRowSelect,
                BorderStyle = BorderStyle.FixedSingle,
                CellBorderStyle = DataGridViewCellBorderStyle.SingleHorizontal,
                ColumnHeadersBorderStyle = DataGridViewHeaderBorderStyle.Single,
                ColumnHeadersHeightSizeMode = DataGridViewColumnHeadersHeightSizeMode.DisableResizing,
                ColumnHeadersHeight = Math.Max(Px(28), Font.Height + Px(10)),
                EnableHeadersVisualStyles = false,
                BackgroundColor = back,
                GridColor = Edge,
                ShowCellToolTips = true,
                StandardTab = true,
                TabIndex = 1,
            };
            grid.RowTemplate.Height = Math.Max(Px(24), Font.Height + Px(6));
            grid.DefaultCellStyle.BackColor = back;
            grid.DefaultCellStyle.ForeColor = ForeColor;
            if (!SystemInformation.HighContrast)
            {
                grid.DefaultCellStyle.SelectionBackColor = Theme.Selected;
                grid.DefaultCellStyle.SelectionForeColor = ForeColor;
            }
            grid.ColumnHeadersDefaultCellStyle.BackColor = header;
            grid.ColumnHeadersDefaultCellStyle.ForeColor = ForeColor;
            grid.ColumnHeadersDefaultCellStyle.SelectionBackColor = header;
            grid.ColumnHeadersDefaultCellStyle.SelectionForeColor = ForeColor;
            foreach (var (title, width) in columns)
            {
                grid.Columns.Add(new DataGridViewTextBoxColumn { HeaderText = title, Width = Px(width), SortMode = DataGridViewColumnSortMode.NotSortable });
            }
            // the last column takes what is left
            var last = grid.Columns[grid.Columns.Count - 1];
            last.MinimumWidth = Px(150);
            last.AutoSizeMode = DataGridViewAutoSizeColumnMode.Fill;
            DarkScroll(grid);
            if (!list)
            {
                // the text that matters stands at the end: wrap, never cut
                grid.DefaultCellStyle.WrapMode = DataGridViewTriState.True;
                grid.DefaultCellStyle.Padding = new Padding(0, Px(2), 0, Px(2));
                grid.AutoSizeRowsMode = DataGridViewAutoSizeRowsMode.DisplayedCells;
            }
            grid.CellValueNeeded += (_, e) => e.Value = Value(list, e.RowIndex, e.ColumnIndex);
            grid.CellFormatting += (_, e) =>
            {
                if (!list && e.ColumnIndex == 0 && result != null && e.RowIndex < result.Problems.Count
                    && result.Problems[e.RowIndex].Severity == CheckSeverity.Error)
                {
                    e.CellStyle!.ForeColor = Danger;
                    e.CellStyle.SelectionForeColor = Danger;
                }
            };
            grid.CellDoubleClick += (_, e) =>
            {
                if (e.RowIndex >= 0)
                {
                    Pick();
                }
            };
            grid.KeyDown += (_, e) =>
            {
                if (e.KeyCode == Keys.Enter)
                {
                    e.Handled = true;
                    Pick();
                }
            };
            grid.CurrentCellChanged += (_, _) => Current();
            return grid;
        }

        // a tab as in the panel: text and a line under the open one; a radio button, so that screen readers say which one is on
        private sealed class Tab : RadioButton
        {
            public Tab()
            {
                SetStyle(ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer, true);
                AutoSize = false;
                TabStop = true;
            }

            public Color Ink { get; set; }

            public Color Dim { get; set; }

            public Color Line { get; set; }

            public int Thickness { get; set; }

            public void Fit(int padding, int height) =>
                Size = new Size(TextRenderer.MeasureText(Text, Font).Width + padding, height);

            protected override void OnPaint(PaintEventArgs e)
            {
                try
                {
                    var back = Parent?.BackColor ?? BackColor;
                    e.Graphics.Clear(back);
                    var flags = TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter
                        | (ShowKeyboardCues ? TextFormatFlags.Default : TextFormatFlags.HidePrefix);
                    TextRenderer.DrawText(e.Graphics, Text, Font, ClientRectangle, Checked ? Ink : Dim, back, flags);
                    if (Checked)
                    {
                        using var brush = new SolidBrush(Line);
                        e.Graphics.FillRectangle(brush, 0, Height - Thickness, Width, Thickness);
                    }
                    if (Focused && ShowFocusCues)
                    {
                        ControlPaint.DrawFocusRectangle(e.Graphics, Rectangle.Inflate(ClientRectangle, -2, -4), Ink, back);
                    }
                }
#pragma warning disable CA1031 // nothing may escape into the CAD program's message loop
                catch (Exception error)
                {
                    Log.Error("tab painting", error);
                }
#pragma warning restore CA1031
            }
        }
    }
}
