// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Linq;
using System.Windows.Forms;

namespace TeamCraft.Cad.Windows
{
    /// <summary>
    /// Old and new value of every property that differs, with a tick each.
    /// Reading and writing go one document per step on a timer, so the CAD
    /// program keeps painting and Cancel works.
    /// </summary>
    public sealed class PropertyUpdateDialog : DialogBase
    {
        private readonly Func<bool, IReadOnlyList<Func<PropertyPlan?>>> scan;
        private readonly Func<string, IReadOnlyList<PropertyRow>, string?> write;
        private readonly RadioButton activeOnly;
        private readonly RadioButton allOpen;
        private readonly DataGridView grid;
        private readonly Label status;
        private readonly Button apply;
        private readonly Button close;
        private readonly Timer timer = new Timer { Interval = 15 };
        private readonly List<PropertyPlan> plans = new List<PropertyPlan>();
        private readonly bool hadActive;
        private Func<bool>? step;
        private bool writing;
        private bool stop;

        internal PropertyUpdateDialog(bool hasActive, Func<bool, IReadOnlyList<Func<PropertyPlan?>>> scan, Func<string, IReadOnlyList<PropertyRow>, string?> write, DialogStyle style, IWin32Window? owner)
            : base(style, "TeamCraft – Update properties")
        {
            this.scan = scan;
            this.write = write;
            hadActive = hasActive;
            var room = Room(owner);
            var pad = Px(16);
            var width = Math.Min(Px(660), room.Width - (2 * pad) - Px(16));
            var bold = new Font(Font.FontFamily, Font.SizeInPoints * 1.3f, FontStyle.Bold);

            var title = Line("Update properties from TeamCraft", width, bold);
            title.Location = new Point(pad, pad);
            var text = Line("Tick what to write into the iProperties. Only files you checked out are changed. Nothing is saved – save them afterwards.", width);
            text.Location = new Point(pad, title.Bottom + Px(6));

            activeOnly = new RadioButton { Font = Font, Text = "Active document", AutoSize = true, Enabled = hasActive, Checked = hasActive, TabIndex = 0 };
            allOpen = new RadioButton { Font = Font, Text = "All open documents", AutoSize = true, Checked = !hasActive, TabIndex = 1 };
            activeOnly.Location = new Point(pad + Px(2), text.Bottom + Px(10));
            allOpen.Location = new Point(activeOnly.Left + activeOnly.PreferredSize.Width + Px(16), activeOnly.Top);
            Controls.AddRange(new Control[] { title, text, activeOnly, allOpen });

            grid = Grid();
            var line = Math.Max(Px(20), Font.Height + Px(4));
            apply = Push("Write", true);
            close = Push("Cancel");
            var row = ButtonRow(width, apply, close);
            var top = activeOnly.Top + activeOnly.PreferredSize.Height + Px(6);
            var footer = line + Px(8) + row.Height + pad;
            var caption = SystemInformation.CaptionHeight + Px(8);
            grid.SetBounds(pad, top, width, Math.Min(Px(320), Math.Max(Px(100), room.Height - caption - top - footer)));
            grid.TabIndex = 2;
            status = new Label { Font = Font, ForeColor = Muted, AutoEllipsis = true };
            status.SetBounds(pad, grid.Bottom + Px(4), width, line);
            row.Location = new Point(pad, status.Bottom + Px(4));
            row.TabIndex = 3;
            Controls.AddRange(new Control[] { grid, status, row });
            ClientSize = new Size(width + (2 * pad), row.Bottom + pad);

            activeOnly.CheckedChanged += (_, _) => Read();
            apply.Click += (_, _) => Apply();
            close.Click += (_, _) => Close();
            timer.Tick += (_, _) => Work();
            Disposed += (_, _) => timer.Dispose();
            FormClosed += (_, _) => timer.Stop();

            StartPosition = owner == null ? FormStartPosition.CenterScreen : FormStartPosition.CenterParent;
            CancelButton = close;
            ActiveControl = close;
            Read();
        }

        /// <summary>Shows the dialog modally.</summary>
        public static void Show(IWin32Window? owner, bool hasActive, Func<bool, IReadOnlyList<Func<PropertyPlan?>>> scan, Func<string, IReadOnlyList<PropertyRow>, string?> write)
        {
            using var dialog = new PropertyUpdateDialog(hasActive, scan, write, DialogStyle.Current, owner);
            dialog.ShowDialog(owner);
        }

        /// <summary>
        /// While writing, Stop, Escape and the close box only stop after the
        /// current document: the dialog stays to say what was written.
        /// </summary>
        protected override void OnFormClosing(FormClosingEventArgs e)
        {
            if (writing && e.CloseReason != CloseReason.WindowsShutDown && e.CloseReason != CloseReason.TaskManagerClosing)
            {
                stop = true;
                e.Cancel = true;
            }
            base.OnFormClosing(e);
        }

        /// <summary>Does all pending reading at once (previews, which have no message loop to wait for).</summary>
        internal void FinishNow()
        {
            while (step != null)
            {
                Work();
            }
        }

        private void Read()
        {
            var work = scan(allOpen.Checked);
            plans.Clear();
            grid.Rows.Clear();
            var next = 0;
            Run(() =>
            {
                if (next < work.Count)
                {
                    var plan = work[next++]();
                    if (plan != null)
                    {
                        plans.Add(plan);
                    }
                    status.Text = $"Reading {next} of {work.Count}…";
                    return true;
                }
                Fill();
                return false;
            });
        }

        // the steps, until the time slice is used up
        private void Run(Func<bool> work)
        {
            step = work;
            apply.Enabled = false;
            activeOnly.Enabled = allOpen.Enabled = false;
            timer.Start();
        }

        private void Work()
        {
            var watch = Stopwatch.StartNew();
            while (step != null && watch.ElapsedMilliseconds < 150)
            {
                var current = step;
                if (!current() && step == current)
                {
                    step = null;
                    timer.Stop();
                }
            }
        }

        private void Fill()
        {
            // what can be written first
            foreach (var plan in plans.OrderBy(p => p.Blocked != null).ThenBy(p => CadSession.FileName(p.Path), StringComparer.OrdinalIgnoreCase))
            {
                var name = CadSession.FileName(plan.Path) + (plan.Blocked == null ? "" : "  –  " + plan.Blocked);
                var head = grid.Rows[grid.Rows.Add()];
                head.Tag = plan.Path;
                NoBox(head);
                head.Cells[1].Value = name;
                head.DefaultCellStyle.Font = new Font(Font, FontStyle.Bold);
                head.DefaultCellStyle.ForeColor = head.DefaultCellStyle.SelectionForeColor = plan.Blocked == null ? ForeColor : Muted;
                head.Cells[1].ToolTipText = plan.Path;
                foreach (var r in plan.Rows)
                {
                    var row = grid.Rows[grid.Rows.Add(r.Ticked && plan.Blocked == null, r.Label, r.Old.Length == 0 ? "(empty)" : r.Old, r.New)];
                    row.Tag = r;
                    if (plan.Blocked != null)
                    {
                        NoBox(row);
                        row.DefaultCellStyle.ForeColor = row.DefaultCellStyle.SelectionForeColor = Muted;
                    }
                    if (r.Note != null)
                    {
                        row.Cells[1].Value = r.Label + " ⚠";
                        row.Cells[1].ToolTipText = r.Note;
                    }
                }
            }
            grid.ClearSelection();
            activeOnly.Enabled = hadActive;
            allOpen.Enabled = true;
            Count();
        }

        private static void NoBox(DataGridViewRow row) => row.Cells[0] = new DataGridViewTextBoxCell { Value = "" };

        // the ticked rows of each document
        private List<(string Path, List<PropertyRow> Rows)> Ticked()
        {
            var all = new List<(string Path, List<PropertyRow> Rows)>();
            var path = "";
            foreach (DataGridViewRow row in grid.Rows)
            {
                if (row.Tag is string head)
                {
                    path = head;
                }
                else if (row.Cells[0] is DataGridViewCheckBoxCell box && box.Value is true && row.Tag is PropertyRow r)
                {
                    if (all.Count == 0 || all[all.Count - 1].Path != path)
                    {
                        all.Add((path, new List<PropertyRow>()));
                    }
                    all[all.Count - 1].Rows.Add(r);
                }
            }
            return all;
        }

        private void Count()
        {
            var ticked = Ticked();
            var values = ticked.Sum(t => t.Rows.Count);
            apply.Text = values == 0 ? "Write" : values == 1 ? "Write 1 value" : $"Write {values} values";
            apply.AccessibleName = apply.Text;
            apply.Enabled = values > 0;
            status.Text = plans.Count == 0
                ? "Nothing differs from TeamCraft."
                : values == 0 ? "Nothing ticked." : $"{values} {(values == 1 ? "value" : "values")} in {ticked.Count} {(ticked.Count == 1 ? "file" : "files")}.";
        }

        private void Apply()
        {
            var work = Ticked();
            var failed = new List<(string Path, string Why)>();
            var next = 0;
            grid.Enabled = false;
            writing = true;
            close.Text = close.AccessibleName = "Stop";
            Run(() =>
            {
                if (next < work.Count && !stop)
                {
                    var (path, rows) = work[next++];
                    status.Text = $"Writing {next} of {work.Count}…";
                    var why = write(path, rows);
                    if (why != null)
                    {
                        failed.Add((path, why));
                    }
                    return true;
                }
                writing = false;
                Done(next - failed.Count, failed);
                return false;
            });
        }

        private void Done(int files, List<(string Path, string Why)> failed)
        {
            grid.Rows.Clear();
            grid.Columns[0].Visible = false;
            grid.Enabled = true;
            // nothing is left to write
            apply.Visible = false;
            foreach (var (path, why) in failed)
            {
                var row = grid.Rows[grid.Rows.Add()];
                row.Cells[1].Value = CadSession.FileName(path) + "  –  " + why;
                row.Cells[1].ToolTipText = why;
            }
            grid.ClearSelection();
            status.ForeColor = ForeColor;
            status.Text = $"Written into {files} {(files == 1 ? "file" : "files")}. Not saved yet – save to keep the values."
                + (failed.Count > 0 ? $" {failed.Count} not (completely) written." : "");
            close.Text = close.AccessibleName = "Close";
        }

        private DataGridView Grid()
        {
            var g = new DataGridView
            {
                Font = Font,
                AccessibleName = "Changes",
                AllowUserToAddRows = false,
                AllowUserToDeleteRows = false,
                AllowUserToResizeRows = false,
                RowHeadersVisible = false,
                AutoGenerateColumns = false,
                SelectionMode = DataGridViewSelectionMode.FullRowSelect,
                MultiSelect = false,
                EditMode = DataGridViewEditMode.EditProgrammatically,
                BackgroundColor = BackColor,
                GridColor = Edge,
                BorderStyle = BorderStyle.FixedSingle,
                CellBorderStyle = DataGridViewCellBorderStyle.None,
                ColumnHeadersBorderStyle = DataGridViewHeaderBorderStyle.None,
                ColumnHeadersHeightSizeMode = DataGridViewColumnHeadersHeightSizeMode.DisableResizing,
                ColumnHeadersHeight = Math.Max(Px(26), Font.Height + Px(8)),
                EnableHeadersVisualStyles = false,
            };
            g.RowTemplate.Height = Math.Max(Px(24), Font.Height + Px(6));
            g.DefaultCellStyle.BackColor = g.DefaultCellStyle.SelectionBackColor = BackColor;
            g.DefaultCellStyle.ForeColor = g.DefaultCellStyle.SelectionForeColor = ForeColor;
            g.ColumnHeadersDefaultCellStyle.BackColor = g.ColumnHeadersDefaultCellStyle.SelectionBackColor = BackColor;
            g.ColumnHeadersDefaultCellStyle.ForeColor = Muted;
            g.Columns.Add(new DataGridViewCheckBoxColumn { Width = Px(32), Resizable = DataGridViewTriState.False, SortMode = DataGridViewColumnSortMode.NotSortable });
            foreach (var (header, weight) in new[] { ("Property", 26), ("Now", 37), ("TeamCraft", 37) })
            {
                g.Columns.Add(new DataGridViewTextBoxColumn { HeaderText = header, FillWeight = weight, AutoSizeMode = DataGridViewAutoSizeColumnMode.Fill, SortMode = DataGridViewColumnSortMode.NotSortable });
            }
            // a file's line spans the columns: paint its text across the empty cells
            g.CellPainting += (_, e) =>
            {
                if (e.RowIndex < 0 || e.ColumnIndex < 1 || g.Rows[e.RowIndex].Tag is PropertyRow || e.Graphics == null)
                {
                    return;
                }
                var row = g.Rows[e.RowIndex];
                e.PaintBackground(e.CellBounds, false);
                var first = g.GetCellDisplayRectangle(1, e.RowIndex, false);
                var area = new Rectangle(first.Left + Px(2), e.CellBounds.Top, g.ClientSize.Width - first.Left - Px(4), e.CellBounds.Height);
                var state = e.Graphics.Save();
                e.Graphics.SetClip(e.CellBounds);
                TextRenderer.DrawText(e.Graphics, row.Cells[1].Value as string, row.DefaultCellStyle.Font ?? Font, area,
                    row.DefaultCellStyle.ForeColor.IsEmpty ? ForeColor : row.DefaultCellStyle.ForeColor,
                    TextFormatFlags.VerticalCenter | TextFormatFlags.EndEllipsis | TextFormatFlags.NoPrefix | TextFormatFlags.PreserveGraphicsClipping);
                e.Graphics.Restore(state);
                e.Handled = true;
            };
            void Toggle(int index)
            {
                if (step == null && index >= 0 && g.Rows[index].Cells[0] is DataGridViewCheckBoxCell box && g.Columns[0].Visible)
                {
                    box.Value = !(box.Value is true);
                    Count();
                }
            }
            g.CellClick += (_, e) => Toggle(e.RowIndex);
            g.KeyDown += (_, e) =>
            {
                if (e.KeyCode == Keys.Space && g.CurrentRow != null)
                {
                    Toggle(g.CurrentRow.Index);
                    e.Handled = true;
                }
            };
            DarkScroll(g);
            return g;
        }
    }
}
