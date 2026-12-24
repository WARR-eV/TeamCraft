// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Windows.Forms;

namespace TeamCraft.Cad.Windows
{
    /// <summary>
    /// The legend of <em>Show states in the model</em>: a small window that
    /// stays open beside the model. One check box per color with its words and
    /// count; unticking takes that color off the model. Closing it ends the
    /// coloring (<see cref="Form.FormClosed"/>).
    /// </summary>
    public sealed class ColorLegendDialog : DialogBase
    {
        private readonly List<CheckBox> boxes = new List<CheckBox>();
        private readonly List<string> labels = new List<string>();
        private readonly Label status;
        private bool setting;

        /// <summary>A legend with a row per name and color.</summary>
        public ColorLegendDialog(IReadOnlyList<(string Label, Color Color)> rows, DialogStyle style)
            : base(style, "States in the model")
        {
            FormBorderStyle = FormBorderStyle.FixedToolWindow;
            var width = Px(240);
            var y = Px(8);
            foreach (var (label, color) in rows)
            {
                var index = boxes.Count;
                var swatch = new Panel { BackColor = color, BorderStyle = BorderStyle.FixedSingle, Size = new Size(Px(14), Px(14)), Location = new Point(Px(12), y + Px(6)) };
                var box = new CheckBox
                {
                    Text = label,
                    Checked = true,
                    UseMnemonic = false,
                    AutoSize = false,
                    Size = new Size(width - Px(46), Px(26)),
                    Location = new Point(Px(34), y),
                };
                box.CheckedChanged += (_, _) =>
                {
                    if (!setting)
                    {
                        Toggled?.Invoke(index);
                    }
                };
                swatch.Click += (_, _) => box.Checked = !box.Checked;
                DarkScroll(box);
                Controls.Add(swatch);
                Controls.Add(box);
                boxes.Add(box);
                labels.Add(label);
                y += Px(28);
            }
            status = Line("Free and current parts stay uncolored.", width - Px(24), null, Muted);
            status.AutoSize = false;
            status.Size = new Size(width - Px(24), status.Height * 2);
            status.Location = new Point(Px(12), y + Px(4));
            Controls.Add(status);
            ClientSize = new Size(width, status.Bottom + Px(8));
        }

        /// <summary>A row was ticked or unticked.</summary>
        public event Action<int>? Toggled;

        /// <summary>Shows a row's count and whether its color is on.</summary>
        public void Set(int row, int count, bool on)
        {
            setting = true;
            boxes[row].Text = $"{labels[row]} ({count})";
            boxes[row].Checked = on;
            setting = false;
        }

        /// <summary>The line under the rows.</summary>
        public string Status
        {
            set => status.Text = value;
        }

        /// <inheritdoc/>
        protected override bool ShowWithoutActivation => true;
    }
}
