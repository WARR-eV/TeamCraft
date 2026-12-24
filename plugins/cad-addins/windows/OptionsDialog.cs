// SPDX-License-Identifier: MPL-2.0
using System;
using System.ComponentModel;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Reflection;
using System.Windows.Forms;

namespace TeamCraft.Cad.Windows
{
    /// <summary>The add-in's options: the save protection, its version and where its log is.</summary>
    public sealed class OptionsDialog : DialogBase
    {
        /// <summary>
        /// The options of <paramref name="session"/>; show it with
        /// <c>ShowDialog(owner)</c>. <em>Save options</em> sets them.
        /// </summary>
        public OptionsDialog(CadSession session)
            : this(session, DialogStyle.Current)
        {
        }

        internal OptionsDialog(CadSession session, DialogStyle style)
            : base(style, "TeamCraft options")
        {
            var room = Room(null);
            var pad = Px(16);
            var width = Math.Min(Px(520), room.Width - (2 * pad) - Px(16));

            var skip = new CheckBox
            {
                Font = Font,
                Text = "Leave out files that are not checked out when saving",
                AccessibleName = "Leave out files that are not checked out when saving",
                UseMnemonic = false,
                Checked = session.SkipUnsafeSaves,
                AutoSize = true,
                MaximumSize = new Size(width, 0),
                Location = new Point(pad, pad),
                TabIndex = 0,
            };
            skip.Size = skip.GetPreferredSize(new Size(width, 0));
            Controls.Add(skip);
            // room for the longer of the two sentences, so nothing moves
            var indent = Px(20);
            var high = Math.Max(
                Line(DialogRules.SkipConsequence(true), width - indent).Height,
                Line(DialogRules.SkipConsequence(false), width - indent).Height);
            var consequence = new Label { Text = DialogRules.SkipConsequence(session.SkipUnsafeSaves), ForeColor = Muted };
            consequence.SetBounds(pad + indent, skip.Bottom + Px(4), width - indent, high);
            skip.CheckedChanged += (_, _) =>
            {
                consequence.Text = DialogRules.SkipConsequence(skip.Checked);
                skip.AccessibleDescription = consequence.Text;
            };
            skip.AccessibleDescription = consequence.Text;
            Controls.Add(consequence);

            var logPath = Log.Path;
            var about = Line("Add-in version " + Version(), width);
            about.Location = new Point(pad, consequence.Bottom + Px(16));
            var caption = Line("Log file", width, color: Muted);
            caption.Location = new Point(pad, about.Bottom + Px(10));
            Controls.Add(about);
            Controls.Add(caption);

            var open = Push("Open folder");
            open.Margin = Padding.Empty;
            open.Font = Font;
            var openSize = open.GetPreferredSize(Size.Empty);
            var path = new TextBox
            {
                Font = Font,
                Text = logPath,
                ReadOnly = true,
                AccessibleName = "Log file",
                BackColor = BackColor,
                ForeColor = ForeColor,
                BorderStyle = BorderStyle.FixedSingle,
                TabIndex = 1,
            };
            path.SetBounds(pad, caption.Bottom + Px(4), width - openSize.Width - Px(8), path.PreferredHeight);
            open.AutoSize = false;
            open.SetBounds(path.Right + Px(8), path.Top + ((path.Height - openSize.Height) / 2), openSize.Width, openSize.Height);
            open.TabIndex = 2;
            Controls.Add(path);
            Controls.Add(open);
            var failed = new Label { ForeColor = Danger, AccessibleRole = AccessibleRole.Alert };
            failed.SetBounds(pad, Math.Max(path.Bottom, open.Bottom) + Px(4), width, Math.Max(Px(20), Font.Height));
            Controls.Add(failed);
            open.Click += (_, _) => failed.Text = OpenFolder(logPath) ? "" : "The folder could not be opened.";

            var ok = Push("Save options", true);
            ok.Click += (_, _) => session.SkipUnsafeSaves = skip.Checked;
            ok.DialogResult = DialogResult.OK;
            var cancel = Push("Cancel");
            cancel.DialogResult = DialogResult.Cancel;
            var row = ButtonRow(width, ok, cancel);
            row.Location = new Point(pad, failed.Bottom + Px(8));
            row.TabIndex = 3;
            Controls.Add(row);
            ClientSize = new Size(width + (2 * pad), row.Bottom + pad);

            StartPosition = FormStartPosition.CenterParent;
            CancelButton = cancel;
            ActiveControl = cancel;
        }

        // the add-in's version without the commit that a build appends
        private static string Version()
        {
            var assembly = typeof(OptionsDialog).Assembly;
            var attribute = (AssemblyInformationalVersionAttribute?)Attribute.GetCustomAttribute(assembly, typeof(AssemblyInformationalVersionAttribute));
            var version = attribute?.InformationalVersion ?? assembly.GetName().Version?.ToString() ?? "";
            var plus = version.IndexOf('+');
            return plus < 0 ? version : version.Substring(0, plus);
        }

        private static bool OpenFolder(string file)
        {
            try
            {
                var folder = Path.GetDirectoryName(file);
                if (folder == null || !Directory.Exists(folder))
                {
                    return false;
                }
                var explorer = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Windows), "explorer.exe");
                var arguments = File.Exists(file) ? $"/select,\"{file}\"" : $"\"{folder}\"";
                using var started = Process.Start(new ProcessStartInfo(explorer, arguments) { UseShellExecute = false });
                return started != null;
            }
            catch (Exception e) when (e is Win32Exception || e is IOException || e is InvalidOperationException || e is ArgumentException)
            {
                return false;
            }
        }
    }
}
