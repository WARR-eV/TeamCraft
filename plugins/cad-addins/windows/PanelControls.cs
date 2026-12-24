// SPDX-License-Identifier: MPL-2.0
using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Windows.Forms;

namespace TeamCraft.Cad.Windows
{
    /// <summary>A flat button painted in the panel's theme.</summary>
    internal sealed class PanelButton : Button
    {
        public PanelButton()
        {
            SetStyle(ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer, true);
            UseMnemonic = false;
        }

        public PanelTheme Theme { get; set; } = PanelTheme.Light;

        public bool Primary { get; set; }

        public Image? Icon { get; set; }

        public float Factor { get; set; } = 1;

        private int S(int v) => (int)Math.Round(v * Factor);

        public int WantedWidth =>
            TextRenderer.MeasureText(Text, Font, Size.Empty, TextFormatFlags.NoPrefix).Width + S(16) + (Icon == null ? 0 : S(22));

        protected override void OnPaint(PaintEventArgs e)
        {
            var g = e.Graphics;
            g.SmoothingMode = SmoothingMode.AntiAlias;
            using (var parent = new SolidBrush(Parent?.BackColor ?? Theme.Back))
            {
                g.FillRectangle(parent, ClientRectangle);
            }
            var r = new Rectangle(0, 0, Width - 1, Height - 1);
            using var path = PanelPaint.Round(r, S(4));
            var fill = Primary ? Theme.Accent : Theme.Card;
            using (var brush = new SolidBrush(fill))
            {
                g.FillPath(brush, path);
            }
            using (var pen = new Pen(Primary ? Theme.Accent : Theme.Line))
            {
                g.DrawPath(pen, path);
            }
            var ink = Primary ? Theme.OnAccent : Theme.Ink;
            var iconSize = Icon == null ? 0 : S(16);
            var text = TextRenderer.MeasureText(g, Text, Font, Size.Empty, TextFormatFlags.NoPrefix).Width;
            var all = Math.Min(Width - S(8), text + (iconSize == 0 ? 0 : iconSize + S(6)));
            var x = (Width - all) / 2;
            if (Icon != null)
            {
                g.DrawImage(Icon, x, (Height - iconSize) / 2, iconSize, iconSize);
                x += iconSize + S(6);
            }
            TextRenderer.DrawText(g, Text, Font, new Rectangle(x, 0, Width - x - S(4), Height), ink, fill,
                TextFormatFlags.VerticalCenter | TextFormatFlags.EndEllipsis | TextFormatFlags.NoPrefix);
            if (Focused && ShowFocusCues)
            {
                using var focus = new Pen(Primary ? Theme.OnAccent : Theme.Accent, Math.Max(1, S(2)));
                using var inner = PanelPaint.Round(Rectangle.Inflate(r, -S(3), -S(3)), S(3));
                g.DrawPath(focus, inner);
            }
        }
    }

    /// <summary>One of the two filter tabs: a radio button, so that screen readers say which one is on.</summary>
    internal sealed class PanelTab : RadioButton
    {
        public PanelTab()
        {
            SetStyle(ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer, true);
            UseMnemonic = false;
            TabStop = true;
        }

        public PanelTheme Theme { get; set; } = PanelTheme.Light;

        public float Factor { get; set; } = 1;

        public int WantedWidth =>
            TextRenderer.MeasureText(Text, Font, Size.Empty, TextFormatFlags.NoPrefix).Width + (int)(16 * Factor);

        protected override void OnPaint(PaintEventArgs e)
        {
            var g = e.Graphics;
            var back = Parent?.BackColor ?? Theme.Back;
            g.Clear(back);
            TextRenderer.DrawText(g, Text, Font, ClientRectangle, Checked ? Theme.Ink : Theme.Dim, back,
                TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter | TextFormatFlags.NoPrefix | TextFormatFlags.EndEllipsis);
            if (Checked)
            {
                using var brush = new SolidBrush(Theme.Accent);
                var h = Math.Max(2, (int)(3 * Factor));
                g.FillRectangle(brush, 0, Height - h, Width, h);
            }
            if (Focused && ShowFocusCues)
            {
                ControlPaint.DrawFocusRectangle(g, Rectangle.Inflate(ClientRectangle, -2, -4), Theme.Ink, back);
            }
        }
    }
}
