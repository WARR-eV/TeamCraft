// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Linq;
using System.Windows.Forms;

namespace TeamCraft.Cad.Windows
{
    /// <summary>
    /// Asks whether to load again the open files TeamCraft fetched again, and
    /// says clearly when unsaved changes would be lost. Closing it means
    /// <em>Not now</em>.
    /// </summary>
    public sealed class ReloadDialog : DialogBase
    {
        internal ReloadDialog(IReadOnlyList<ReloadFile> files, DialogStyle style, IWin32Window? owner, int? newer = null)
            : base(style, "TeamCraft")
        {
            var room = Room(owner);
            var pad = Px(16);
            var width = Math.Min(Px(files.Count > 1 ? 560 : 460), room.Width - (2 * pad) - Px(16));
            var bold = new Font(Font.FontFamily, Font.SizeInPoints * 1.3f, FontStyle.Bold);

            var title = Line(DialogRules.ReloadTitle(newer ?? files.Count), width, bold);
            title.Location = new Point(pad, pad);
            var text = Line(DialogRules.ReloadText(newer ?? files.Count, files.Count), width);
            text.Location = new Point(pad, title.Bottom + Px(6));
            Controls.Add(title);
            Controls.Add(text);
            var y = text.Bottom + Px(10);
            var lost = DialogRules.ReloadLoss(files);
            if (lost != null)
            {
                var loss = Line("⚠ " + lost, width, new Font(Font, FontStyle.Bold), Danger);
                loss.Location = new Point(pad, y);
                Controls.Add(loss);
                y = loss.Bottom + Px(10);
            }

            var reload = Push(DialogRules.ReloadLabel(files), lost == null);
            reload.DialogResult = DialogResult.Yes;
            var later = Push("Not now", lost != null);
            later.DialogResult = DialogResult.No;
            var row = ButtonRow(width, reload, later);

            var footer = Px(14) + row.Height + pad;
            var caption = SystemInformation.CaptionHeight + Px(8);
            var limit = Math.Min(Px(300), Math.Max(Px(64), room.Height - caption - y - footer));
            var list = List(DialogRules.Sort(files), width, limit);
            list.Location = new Point(pad, y);
            list.TabIndex = 0;
            Controls.Add(list);
            row.Location = new Point(pad, list.Bottom + Px(14));
            row.TabIndex = 1;
            Controls.Add(row);
            ClientSize = new Size(width + (2 * pad), row.Bottom + pad);

            StartPosition = owner == null ? FormStartPosition.CenterScreen : FormStartPosition.CenterParent;
            AcceptButton = DialogRules.ReloadIsDefault(files) ? reload : later;
            CancelButton = later;
            ActiveControl = later;
        }

        /// <summary>Shows the question modally; <c>true</c> when the files are to be loaded again.</summary>
        public static bool Ask(IWin32Window? owner, IReadOnlyList<ReloadFile> files, int? newer = null)
        {
            using var dialog = new ReloadDialog(files, DialogStyle.Current, owner, newer);
            return dialog.ShowDialog(owner) == DialogResult.Yes;
        }

        private Panel List(IReadOnlyList<ReloadFile> files, int width, int limit)
        {
            var panel = new Panel { Font = Font, AutoScroll = true, Width = width, AccessibleName = "Files", AccessibleRole = AccessibleRole.List };
            DarkScroll(panel);
            var line = Math.Max(Px(22), Font.Height + Px(4));
            var inner = files.Count * line > limit ? width - SystemInformation.VerticalScrollBarWidth : width;
            var right = files.Any(f => f.Unsaved) ? TextRenderer.MeasureText("Unsaved changes", Font).Width + Px(8) : 0;
            var y = 0;
            var tips = new ToolTip();
            Disposed += (_, _) => tips.Dispose();
            foreach (var f in files)
            {
                var shortName = FileNames.Middle(f.Name, Font, inner - right - Px(6));
                var name = new Label { Text = shortName, UseMnemonic = false, AutoEllipsis = true, AccessibleName = f.Unsaved ? f.Name + ", unsaved changes" : f.Name };
                name.SetBounds(0, y, inner - right, line);
                tips.SetToolTip(name, f.Path);
                panel.Controls.Add(name);
                if (f.Unsaved)
                {
                    var mark = new Label { Text = "Unsaved changes", ForeColor = Danger };
                    mark.SetBounds(inner - right, y, right, line);
                    panel.Controls.Add(mark);
                }
                y += line;
            }
            // when the files do not fit, the list ends in the middle of a row:
            // one sees that it goes on, also where the scroll bar is faint
            var half = line * 3 / 5;
            panel.Height = y <= limit ? y : ((limit - half) / line * line) + half;
            panel.TabStop = y > limit;
            return panel;
        }
    }
}
