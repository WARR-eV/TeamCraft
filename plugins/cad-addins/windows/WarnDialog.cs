// SPDX-License-Identifier: MPL-2.0
using System;
using System.Drawing;
using System.Windows.Forms;

namespace TeamCraft.Cad.Windows
{
    /// <summary>
    /// The warning before an unsafe change or save: what is wrong, and the
    /// choices the session offers (check out, start TeamCraft, go on, cancel).
    /// The safe choice is the default.
    /// </summary>
    public sealed class WarnDialog : Form
    {
        private Choice choice;

        private WarnDialog(Warning w)
        {
            Text = "TeamCraft – " + w.Title;
            FormBorderStyle = FormBorderStyle.FixedDialog;
            StartPosition = FormStartPosition.CenterParent;
            MinimizeBox = false;
            MaximizeBox = false;
            ShowInTaskbar = false;
            AutoSize = true;
            AutoSizeMode = AutoSizeMode.GrowAndShrink;
            AutoScaleMode = AutoScaleMode.Font;
            Font = SystemFonts.MessageBoxFont ?? Font;
            Padding = new Padding(12);

            var layout = new TableLayoutPanel { ColumnCount = 2, RowCount = 2, AutoSize = true, Dock = DockStyle.Fill };
            var icon = new PictureBox
            {
                Image = SystemIcons.Warning.ToBitmap(),
                SizeMode = PictureBoxSizeMode.AutoSize,
                Margin = new Padding(0, 0, 12, 0),
            };
            var text = new Label { Text = w.Text, AutoSize = true, MaximumSize = new Size(440, 0), Margin = new Padding(0, 4, 0, 12) };
            layout.Controls.Add(icon, 0, 0);
            layout.Controls.Add(text, 1, 0);

            var buttons = new FlowLayoutPanel { FlowDirection = FlowDirection.RightToLeft, AutoSize = true, Dock = DockStyle.Fill, WrapContents = false };
            Button Add(string label, Choice c)
            {
                var b = new Button { Text = label, AutoSize = true, MinimumSize = new Size(90, 0) };
                b.Click += (_, _) =>
                {
                    choice = c;
                    DialogResult = DialogResult.OK;
                    Close();
                };
                buttons.Controls.Add(b);
                return b;
            }
            Button safe;
            if (w.Kind == WarningKind.Save)
            {
                safe = Add("Cancel", Choice.Cancel);
                Add("Save anyway", Choice.Continue);
                choice = Choice.Cancel;
            }
            else
            {
                safe = Add("Continue", Choice.Continue);
                choice = Choice.Continue;
            }
            if (w.OfferStart)
            {
                Add("Start TeamCraft", Choice.StartDesktop);
            }
            if (w.OfferCheckOut)
            {
                var checkOut = Add("Check out…", Choice.CheckOut);
                if (w.Kind == WarningKind.Change)
                {
                    safe = checkOut;
                }
            }
            layout.Controls.Add(buttons, 0, 1);
            layout.SetColumnSpan(buttons, 2);
            Controls.Add(layout);
            AcceptButton = safe;
            CancelButton = buttons.Controls[0] as Button;
            ActiveControl = safe;
        }

        /// <summary>Shows the warning modally; closing it is the first (safe) choice.</summary>
        public static Choice Ask(IWin32Window? owner, Warning w)
        {
            using var dialog = new WarnDialog(w);
            dialog.ShowDialog(owner);
            return dialog.choice;
        }
    }
}
