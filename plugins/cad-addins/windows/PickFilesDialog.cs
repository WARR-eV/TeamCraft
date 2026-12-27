// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Windows.Forms;

namespace TeamCraft.Cad.Windows
{
    /// <summary>
    /// The user picks which of several files to check out. Nothing is ticked at
    /// first: a check-out locks the files for everybody else.
    /// </summary>
    public sealed class PickFilesDialog : DialogBase
    {
        private readonly IReadOnlyList<string> paths;
        private readonly CheckedListBox list;

        internal PickFilesDialog(IReadOnlyList<string> files, DialogStyle style, IWin32Window? owner)
            : base(style, "TeamCraft")
        {
            paths = DialogRules.SortPaths(files);
            var room = Room(owner);
            var pad = Px(16);
            var width = Math.Min(Px(480), room.Width - (2 * pad) - Px(16));
            var bold = new Font(Font.FontFamily, Font.SizeInPoints * 1.3f, FontStyle.Bold);

            var title = Line("Check out several files", width, bold);
            title.Location = new Point(pad, pad);
            var text = Line("Tick the files you are going to change. Nobody else can change them until you check them in.", width);
            text.Location = new Point(pad, title.Bottom + Px(6));
            Controls.Add(title);
            Controls.Add(text);

            // one request and one question in TeamCraft: no more than that many
            var limit = Math.Min(paths.Count, Protocol.MaxBatch);
            var allText = limit < paths.Count ? $"Select the first {limit}" : "Select all";
            var all = new CheckBox { Font = Font, Text = allText, AccessibleName = allText, UseMnemonic = false, AutoSize = true, AutoCheck = false, TabIndex = 0 };
            all.Location = new Point(pad + Px(2), text.Bottom + Px(10));
            var allHeight = all.GetPreferredSize(Size.Empty).Height;
            Controls.Add(all);

            list = new CheckedListBox
            {
                Font = Font,
                CheckOnClick = true,
                IntegralHeight = false,
                BorderStyle = BorderStyle.FixedSingle,
                BackColor = BackColor,
                ForeColor = ForeColor,
                AccessibleName = "Files",
                TabIndex = 1,
                FormattingEnabled = true,
            };
            // a long name keeps its end; the items themselves stay whole
            list.Format += (_, e) =>
            {
                if (e.ListItem is string name)
                {
                    e.Value = FileNames.Middle(name, list.Font, list.ClientSize.Width - list.ItemHeight);
                }
            };
            DarkScroll(list);
            list.BeginUpdate();
            foreach (var path in paths)
            {
                list.Items.Add(CadSession.FileName(path));
            }
            list.EndUpdate();

            var count = new Label { Font = Font, ForeColor = Muted, TextAlign = ContentAlignment.MiddleLeft };

            var checkOut = Push(DialogRules.CheckOutLabel(WarningKind.Change, 0, paths.Count), true);
            checkOut.Enabled = false;
            checkOut.DialogResult = DialogResult.OK;
            var cancel = Push("Cancel");
            cancel.DialogResult = DialogResult.Cancel;
            var row = ButtonRow(width, checkOut, cancel);
            row.TabIndex = 2;

            var top = all.Top + allHeight + Px(4);
            var lineHeight = Math.Max(Px(20), Font.Height + Px(4));
            var footer = lineHeight + Px(8) + row.Height + pad;
            var caption = SystemInformation.CaptionHeight + Px(8);
            var wanted = (Math.Max(3, Math.Min(paths.Count, 16)) * (Font.Height + Px(3))) + Px(4);
            list.SetBounds(pad, top, width, Math.Min(wanted, Math.Max(Px(64), room.Height - caption - top - footer)));
            Controls.Add(list);
            count.SetBounds(pad, list.Bottom + Px(4), width, lineHeight);
            count.Text = DialogRules.PickedText(0, paths.Count);
            Controls.Add(count);
            row.Location = new Point(pad, count.Bottom + Px(4));
            Controls.Add(row);
            ClientSize = new Size(width + (2 * pad), row.Bottom + pad);

            var busy = false;
            void Sync(int picked)
            {
                all.CheckState = picked == 0 ? CheckState.Unchecked : picked == limit ? CheckState.Checked : CheckState.Indeterminate;
                checkOut.Text = DialogRules.CheckOutLabel(WarningKind.Change, picked, paths.Count);
                checkOut.AccessibleName = checkOut.Text;
                checkOut.Enabled = picked > 0;
                count.Text = DialogRules.PickedText(picked, paths.Count)
                    + (picked == limit && limit < paths.Count ? $" (at most {limit} at once)" : "");
            }

            list.ItemCheck += (_, e) =>
            {
                // the event comes before the box changes
                if (e.NewValue == CheckState.Checked && list.CheckedIndices.Count >= limit)
                {
                    e.NewValue = CheckState.Unchecked;
                    return;
                }
                if (!busy)
                {
                    Sync(list.CheckedIndices.Count + (e.NewValue == CheckState.Checked ? 1 : -1));
                }
            };
            all.Click += (_, _) =>
            {
                var tick = list.CheckedIndices.Count < limit;
                busy = true;
                list.BeginUpdate();
                for (var i = 0; i < paths.Count; i++)
                {
                    list.SetItemChecked(i, false);
                }
                for (var i = 0; tick && i < limit; i++)
                {
                    list.SetItemChecked(i, true);
                }
                list.EndUpdate();
                busy = false;
                Sync(list.CheckedIndices.Count);
            };

            var tips = new ToolTip();
            var tipped = -1;
            if (limit < paths.Count)
            {
                var why = $"TeamCraft takes at most {limit} files at once.";
                tips.SetToolTip(all, why);
                tips.SetToolTip(checkOut, why);
                all.AccessibleDescription = why;
            }
            list.MouseMove += (_, e) =>
            {
                var i = list.IndexFromPoint(e.Location);
                if (i != tipped)
                {
                    tipped = i;
                    tips.SetToolTip(list, i >= 0 && i < paths.Count ? paths[i] : "");
                }
            };
            Disposed += (_, _) => tips.Dispose();

            StartPosition = owner == null ? FormStartPosition.CenterScreen : FormStartPosition.CenterParent;
            CancelButton = cancel;
            ActiveControl = cancel;
        }

        /// <summary>
        /// Shows the list modally. Returns the ticked files, or <c>null</c> when
        /// the user cancelled.
        /// </summary>
        public static IReadOnlyList<string>? Ask(IWin32Window? owner, IReadOnlyList<string> paths)
        {
            using var dialog = new PickFilesDialog(paths, DialogStyle.Current, owner);
            if (dialog.ShowDialog(owner) != DialogResult.OK)
            {
                return null;
            }
            var picked = new List<string>();
            foreach (int i in dialog.list.CheckedIndices)
            {
                picked.Add(dialog.paths[i]);
            }
            return picked.Count == 0 ? null : picked;
        }
    }
}
