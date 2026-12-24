// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Linq;
using System.Windows.Forms;

namespace TeamCraft.Cad.Windows
{
    /// <summary>
    /// The warning about one or several files: what happened, what to do, the
    /// files with their reasons and which of them to check out. Closing it
    /// means <see cref="Choice.Continue"/>.
    /// </summary>
    public sealed class WarnDialog : DialogBase
    {
        private readonly Warning warning;
        private readonly HashSet<string> selected;
        private readonly Button? checkOut;
        private readonly Button? save;
        private readonly CheckBox mute;
        private Choice choice = Choice.Continue;

        internal WarnDialog(Warning w, DialogStyle style, IWin32Window? owner)
            : base(style, "TeamCraft")
        {
            warning = w;
            selected = new HashSet<string>(DialogRules.Preselected(w.Files), StringComparer.Ordinal);
            selected.UnionWith(w.Unsaved.Where(p => !w.Unticked.ContainsKey(p)));
            var several = w.Files.Count > 1 || w.Unsaved.Count > 0;
            var room = Room(owner);
            var pad = Px(16);
            var width = Math.Min(Px(several ? 600 : 480), room.Width - (2 * pad) - Px(16));

            var bold = new Font(Font.FontFamily, Font.SizeInPoints * 1.3f, FontStyle.Bold);
            var icon = new PictureBox
            {
                Image = SystemIcons.Warning.ToBitmap(),
                SizeMode = PictureBoxSizeMode.Zoom,
                Size = new Size(Px(32), Px(32)),
                Location = new Point(pad, pad),
                AccessibleName = "Warning",
                TabStop = false,
            };
            var textLeft = icon.Right + Px(12);
            var textWidth = width - (textLeft - pad);
            var title = Line(w.Title, textWidth, bold);
            title.Location = new Point(textLeft, pad);
            var text = Line(w.Text, textWidth);
            text.Location = new Point(textLeft, title.Bottom + Px(6));
            Controls.AddRange(new Control[] { icon, title, text });
            var below = text.Bottom;
            var rest = w.Unsaved.Count > 0 ? null : DialogRules.Remainder(w.Files);
            if (rest != null)
            {
                var line = Line(rest, textWidth, color: Muted);
                line.Location = new Point(textLeft, below + Px(4));
                Controls.Add(line);
                below = line.Bottom;
            }
            var top = Math.Max(below, icon.Bottom) + Px(12);

            var cancel = Push(w.Unsaved.Count > 0 ? "Not now" : "Continue");
            cancel.Click += (_, _) => Finish(Choice.Continue);
            var buttons = new List<Button>();
            if (w.Unsaved.Count > 0)
            {
                save = Push(DialogRules.SaveLabel(w.Unsaved.Count(selected.Contains)), true);
                save.Enabled = w.Unsaved.Any(selected.Contains);
                save.Click += (_, _) => Finish(Choice.SaveOthers);
                buttons.Add(save);
            }
            if (w.OfferCheckOut)
            {
                checkOut = Push(DialogRules.CheckOutLabel(w.Kind, Ticked(), w.Files.Count), w.Unsaved.Count == 0);
                checkOut.Click += (_, _) => Finish(Choice.CheckOut);
                buttons.Add(checkOut);
            }
            if (w.OfferStart)
            {
                var start = Push("Start TeamCraft", !w.OfferCheckOut);
                start.Click += (_, _) => Finish(Choice.StartDesktop);
                buttons.Add(start);
            }
            buttons.Add(cancel);
            var row = ButtonRow(width, buttons.ToArray());

            var muteText = w.Files.Count + w.Unsaved.Count(p => w.Files.All(f => f.Path != p)) == 1 ? DialogRules.MuteOneLabel : DialogRules.MuteLabel;
            mute = new CheckBox { Font = Font, Text = muteText, AccessibleName = muteText, UseMnemonic = false, AutoSize = true, ForeColor = Muted };
            mute.MaximumSize = new Size(width, 0);
            mute.Size = mute.GetPreferredSize(new Size(width, 0));

            var (main, byCad) = DialogRules.Split(w.Files);
            // what is unsaved is told every time: nothing to mute there
            var muteRoom = w.Unsaved.Count > 0 ? 0 : mute.Height + Px(6);
            var footer = muteRoom + Px(10) + row.Height + pad;
            var caption = SystemInformation.CaptionHeight + Px(8);
            FileList? list = null;
            var bottom = top - Px(12);
            if (several)
            {
                list = new FileList(this, main, byCad, width, Math.Max(Px(64), room.Height - caption - top - footer - Px(12)));
                list.Location = new Point(pad, top);
                list.TabIndex = 0;
                Controls.Add(list);
                bottom = list.Bottom;
            }
            else if (DialogRules.SingleLine(w) is string only)
            {
                var line = Line(only, textWidth, color: Muted);
                line.Location = new Point(textLeft, top - Px(4));
                Controls.Add(line);
                bottom = line.Bottom;
            }

            mute.Location = new Point(pad, bottom + Px(10));
            mute.TabIndex = 1;
            row.Location = new Point(pad, bottom + Px(10) + muteRoom);
            row.TabIndex = 2;
            if (w.Unsaved.Count == 0)
            {
                Controls.Add(mute);
            }
            Controls.Add(row);
            ClientSize = new Size(width + (2 * pad), row.Bottom + pad);
            void Grow(int delta)
            {
                mute.Top += delta;
                row.Top += delta;
                ClientSize = new Size(ClientSize.Width, ClientSize.Height + delta);
                if (Visible)
                {
                    var area = Screen.FromControl(this).WorkingArea;
                    Top = Math.Max(area.Top, Math.Min(Top, area.Bottom - Height));
                }
            }

            if (list != null)
            {
                list.HeightChanged += Grow;
            }

            StartPosition = owner == null ? FormStartPosition.CenterScreen : FormStartPosition.CenterParent;
            AcceptButton = cancel;
            CancelButton = cancel;
            // the focus is on the button that changes nothing
            ActiveControl = cancel;
        }

        /// <summary>Shows the warning modally.</summary>
        public static Answer Ask(IWin32Window? owner, Warning w)
        {
            using var dialog = new WarnDialog(w, DialogStyle.Current, owner);
            dialog.ShowDialog(owner);
            return dialog.Answer;
        }

        internal Answer Answer => DialogRules.Reply(choice, warning.Files, selected, mute.Checked, warning.Unsaved);

        private void Finish(Choice c)
        {
            choice = c;
            DialogResult = DialogResult.OK;
            Close();
        }

        // the ticked files that a check-out is asked for
        private int Ticked() => warning.Files.Count(f => f.CanCheckOut && selected.Contains(f.Path));

        private void SelectionChanged()
        {
            if (save != null)
            {
                var n = warning.Unsaved.Count(selected.Contains);
                save.Text = DialogRules.SaveLabel(n);
                save.AccessibleName = save.Text;
                save.Enabled = n > 0;
            }
            if (checkOut != null)
            {
                checkOut.Text = DialogRules.CheckOutLabel(warning.Kind, Ticked(), warning.Files.Count);
                checkOut.AccessibleName = checkOut.Text;
                checkOut.Enabled = Ticked() > 0;
            }
        }

        // the files: a box per file that can be checked out, its name and why
        // it is named; those only the CAD program changed folded below
        private sealed class FileList : Panel
        {
            private readonly WarnDialog dialog;
            private readonly IReadOnlyList<WarnedFile> byCad;
            private readonly List<Row> rows = new List<Row>();
            private readonly ToolTip tips = new ToolTip();
            private readonly CheckBox? all;
            private readonly LinkLabel? fold;
            private readonly Label? cannot;
            private readonly int limit;
            private readonly int fullWidth;
            private bool open;
            private bool busy;

            public FileList(WarnDialog dialog, IReadOnlyList<WarnedFile> main, IReadOnlyList<WarnedFile> byCad, int width, int limit)
            {
                this.dialog = dialog;
                this.byCad = byCad;
                this.limit = Math.Min(limit, dialog.Px(360));
                fullWidth = width;
                // set now: the rows are measured before the list is on the dialog
                Font = dialog.Font;
                Width = width;
                AutoScroll = true;
                AccessibleName = "Files";
                AccessibleRole = AccessibleRole.List;
                dialog.DarkScroll(this);

                if (main.Count(f => f.CanCheckOut) + dialog.warning.Unsaved.Count > 3)
                {
                    all = new CheckBox { Font = Font, Text = "Select all", AccessibleName = "Select all", AutoSize = true, ThreeState = false };
                    all.CheckedChanged += (_, _) => ToggleAll();
                    Controls.Add(all);
                }
                var unsaved = dialog.warning.Unsaved;
                foreach (var p in unsaved)
                {
                    var why = dialog.warning.Unticked.TryGetValue(p, out var note) ? note : "Not saved yet.";
                    Add(new WarnedFile(p, why, false, true), false, true);
                }
                if (unsaved.Count > 0 && main.Count > 0)
                {
                    cannot = new Label { Font = Font, AutoSize = true, Text = "Not saved by this button, and why:", UseMnemonic = false };
                    Controls.Add(cannot);
                }
                foreach (var f in main)
                {
                    Add(f, false);
                }
                if (byCad.Count > 0)
                {
                    fold = new LinkLabel { Font = Font, AutoSize = true, LinkBehavior = LinkBehavior.HoverUnderline, LinkColor = dialog.ForeColor, ActiveLinkColor = dialog.ForeColor, UseMnemonic = false };
                    fold.LinkClicked += (_, _) => Fold();
                    Controls.Add(fold);
                    foreach (var f in byCad)
                    {
                        Add(f, true);
                    }
                }
                var tab = 0;
                foreach (Control c in Controls)
                {
                    c.TabIndex = tab++;
                }
                TabStop = rows.Any(r => r.Box != null) || fold != null;
                Sync();
                Arrange();
            }

            public event Action<int>? HeightChanged;

            private void Add(WarnedFile f, bool folded, bool offered = false)
            {
                var row = new Row { File = f, Folded = folded, Offered = offered };
                if (f.CanCheckOut || offered)
                {
                    var box = new CheckBox
                    {
                        Text = f.Name,
                        UseMnemonic = false,
                        AutoEllipsis = true,
                        Checked = dialog.selected.Contains(f.Path),
                        AccessibleName = f.Name + ", " + f.Reason,
                        CheckAlign = ContentAlignment.TopLeft,
                        TextAlign = ContentAlignment.TopLeft,
                    };
                    box.CheckedChanged += (_, _) =>
                    {
                        if (box.Checked)
                        {
                            dialog.selected.Add(f.Path);
                        }
                        else
                        {
                            dialog.selected.Remove(f.Path);
                        }
                        if (!busy)
                        {
                            Sync();
                        }
                    };
                    row.Box = box;
                    row.Name = box;
                }
                else
                {
                    row.Name = new Label { Text = f.Name, UseMnemonic = false, AutoEllipsis = true, AccessibleName = f.Name };
                }
                row.Why = new Label { Text = f.Reason, UseMnemonic = false, ForeColor = dialog.Muted, AccessibleName = f.Name + ": " + f.Reason };
                tips.SetToolTip(row.Name, f.Path);
                Controls.Add(row.Name);
                Controls.Add(row.Why);
                rows.Add(row);
            }

            private void ToggleAll()
            {
                if (busy)
                {
                    return;
                }
                busy = true;
                foreach (var r in rows)
                {
                    // only what is to be seen is ticked or unticked at once
                    if (r.Box != null && (!r.Folded || open))
                    {
                        r.Box.Checked = all!.Checked;
                    }
                }
                busy = false;
                Sync();
            }

            private void Sync()
            {
                busy = true;
                var boxes = rows.Where(r => r.Box != null && (!r.Folded || open)).ToList();
                if (all != null)
                {
                    var n = boxes.Count(r => r.Box!.Checked);
                    all.CheckState = n == 0 ? CheckState.Unchecked : n == boxes.Count ? CheckState.Checked : CheckState.Indeterminate;
                }
                busy = false;
                if (fold != null)
                {
                    fold.Text = DialogRules.ByCadHeader(byCad.Count, byCad.Count(f => dialog.selected.Contains(f.Path)), open);
                    fold.AccessibleName = fold.Text.Substring(2) + (open ? ", expanded" : ", collapsed");
                }
                dialog.SelectionChanged();
            }

            private void Fold()
            {
                open = !open;
                Sync();
                var before = Height;
                Arrange();
                HeightChanged?.Invoke(Height - before);
            }

            private void Arrange()
            {
                SuspendLayout();
                AutoScrollPosition = Point.Empty;
                // first without, and when it does not fit with room for the scroll bar
                var height = Place(fullWidth);
                if (height > limit)
                {
                    height = Place(fullWidth - SystemInformation.VerticalScrollBarWidth);
                }
                Height = height <= limit ? height : Cut();
                ResumeLayout(false);
            }

            // when the files do not fit, the list ends in the middle of a row:
            // one sees that it goes on, also where the scroll bar is faint
            private int Cut()
            {
                var half = Math.Max(dialog.Px(22), Font.Height + dialog.Px(4)) * 3 / 5;
                var tops = rows.Where(r => !r.Folded || open).Select(r => r.Name.Top).Where(t => t + half <= limit).ToList();
                return tops.Count == 0 ? limit : tops.Max() + half;
            }

            private int Place(int width)
            {
                var gap = dialog.Px(8);
                var boxWidth = dialog.Px(24);
                var widest = rows.Max(r => TextRenderer.MeasureText(r.File.Name, Font, Size.Empty, TextFormatFlags.NoPrefix).Width);
                var nameWidth = Math.Min(widest + boxWidth, width * 48 / 100);
                var lineHeight = Math.Max(dialog.Px(22), Font.Height + dialog.Px(4));
                var y = 0;
                if (all != null)
                {
                    all.Location = new Point(0, y);
                    y += all.PreferredSize.Height + dialog.Px(4);
                }
                var foldPlaced = false;
                var cannotPlaced = false;
                foreach (var r in rows)
                {
                    if (r.Folded && !foldPlaced)
                    {
                        fold!.Location = new Point(0, y + gap);
                        y = fold.Top + fold.PreferredSize.Height + gap;
                        foldPlaced = true;
                    }
                    if (cannot != null && !cannotPlaced && !r.Offered && !r.Folded)
                    {
                        cannot.Location = new Point(0, y + gap);
                        y = cannot.Top + cannot.PreferredSize.Height + dialog.Px(4);
                        cannotPlaced = true;
                    }
                    var visible = !r.Folded || open;
                    r.Name.Visible = r.Why.Visible = visible;
                    if (!visible)
                    {
                        continue;
                    }
                    var whyLeft = nameWidth + gap;
                    var whyWidth = width - whyLeft;
                    var why = TextRenderer.MeasureText(r.File.Reason, Font, new Size(whyWidth, int.MaxValue), TextFormatFlags.WordBreak | TextFormatFlags.NoPrefix).Height;
                    var height = Math.Max(lineHeight, why + dialog.Px(4));
                    var indent = r.Box == null ? dialog.Px(18) : 0;
                    var nameTop = r.Box == null ? y + dialog.Px(1) : y;
                    r.Name.SetBounds(indent, nameTop, nameWidth - indent, lineHeight);
                    r.Why.SetBounds(whyLeft, y + dialog.Px(1), whyWidth, height);
                    // the box in front of the name takes its part of the width
                    r.Name.Text = FileNames.Middle(r.File.Name, Font, r.Name.Width - (r.Box == null ? dialog.Px(6) : boxWidth));
                    y += height + dialog.Px(2);
                }
                return y;
            }

            protected override void Dispose(bool disposing)
            {
                if (disposing)
                {
                    tips.Dispose();
                }
                base.Dispose(disposing);
            }

            private sealed class Row
            {
                public WarnedFile File = null!;
                public Control Name = null!;
                public Label Why = null!;
                public CheckBox? Box;
                public bool Folded;
                public bool Offered;
            }
        }
    }
}
