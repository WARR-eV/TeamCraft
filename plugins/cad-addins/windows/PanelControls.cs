// SPDX-License-Identifier: MPL-2.0
using System;
using System.Runtime.InteropServices;
using System.Diagnostics;
using System.Runtime.ExceptionServices;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.Windows.Forms;

namespace TeamCraft.Cad.Windows
{
    /// <summary>The panel's menu in the dark theme; Windows would draw it white.</summary>
    internal sealed class DarkMenuRenderer : ToolStripRenderer
    {
        private static readonly PanelTheme Theme = PanelTheme.Dark;

        protected override void OnRenderToolStripBackground(ToolStripRenderEventArgs e) => Fill(e.Graphics, Theme.Card, e.AffectedBounds);

        protected override void OnRenderToolStripBorder(ToolStripRenderEventArgs e) => PaintGuard.Run("menu painting", () =>
        {
            using var pen = new Pen(Theme.Line);
            e.Graphics.DrawRectangle(pen, 0, 0, e.ToolStrip.Width - 1, e.ToolStrip.Height - 1);
        });

        protected override void OnRenderMenuItemBackground(ToolStripItemRenderEventArgs e) =>
            Fill(e.Graphics, e.Item.Selected && e.Item.Enabled ? Theme.Selected : Theme.Card, new Rectangle(2, 0, e.Item.Width - 3, e.Item.Height));

        // drawn here: the base class paints a disabled item in Windows' grey
        protected override void OnRenderItemText(ToolStripItemTextRenderEventArgs e) => PaintGuard.Run("menu painting", () =>
            TextRenderer.DrawText(e.Graphics, e.Text, e.TextFont, e.TextRectangle, e.Item.Enabled ? Theme.Ink : Theme.Dim, e.TextFormat));

        protected override void OnRenderSeparator(ToolStripSeparatorRenderEventArgs e) =>
            Fill(e.Graphics, Theme.Line, new Rectangle(4, e.Item.Height / 2, e.Item.Width - 8, 1));

        protected override void OnRenderArrow(ToolStripArrowRenderEventArgs e)
        {
            e.ArrowColor = Theme.Ink;
            base.OnRenderArrow(e);
        }

        private static void Fill(Graphics g, Color color, Rectangle area) => PaintGuard.Run("menu painting", () =>
        {
            using var brush = new SolidBrush(color);
            g.FillRectangle(brush, area);
        });
    }

    /// <summary>
    /// No error while painting may open a window inside the CAD program: it is
    /// logged once, not at every paint.
    /// </summary>
    internal static class PaintGuard
    {
        private static readonly HashSet<string> Logged = new HashSet<string>();

        public static void Run(string what, Action paint)
        {
            try
            {
                paint();
            }
#pragma warning disable CA1031 // nothing may escape into the CAD program's message loop
            catch (Exception e)
            {
                if (Logged.Add(what))
                {
                    WindowsHost.Guard(what, () => ExceptionDispatchInfo.Capture(e).Throw());
                }
            }
#pragma warning restore CA1031
        }
    }

    /// <summary>
    /// A tooltip inside the CAD program's dockable window can stay when its
    /// time is over, also above another program. This hides it after its
    /// <see cref="ToolTip.AutoPopDelay"/> and as soon as another program is in
    /// front.
    /// </summary>
    internal static class TipGuard
    {
        public static void Watch(ToolTip tip)
        {
            var timer = new System.Windows.Forms.Timer { Interval = 250 };
            var shown = new Stopwatch();
            tip.Popup += (_, _) =>
            {
                shown.Restart();
                timer.Start();
            };
            timer.Tick += (_, _) => WindowsHost.Guard("panel tooltip", () =>
            {
                if (shown.ElapsedMilliseconds < tip.AutoPopDelay && InFront())
                {
                    return;
                }
                timer.Stop();
                // off and on again: hides it, the next pointer move shows anew
                tip.Active = false;
                tip.Active = true;
            });
            tip.Disposed += (_, _) => timer.Dispose();
        }

        private static bool InFront()
        {
            _ = GetWindowThreadProcessId(GetForegroundWindow(), out var process);
            return process == Environment.ProcessId;
        }

        [DllImport("user32.dll")]
        private static extern IntPtr GetForegroundWindow();

        [DllImport("user32.dll")]
        private static extern uint GetWindowThreadProcessId(IntPtr window, out int process);
    }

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

        // icon only, where the text does not fit; the text stays its name
        public bool Compact { get; set; }

        private int S(int v) => (int)Math.Round(v * Factor);

        public int WantedWidth => Compact && Icon != null ? S(36) :
            TextRenderer.MeasureText(Text, Font, Size.Empty, TextFormatFlags.NoPrefix).Width + S(16) + (Icon == null ? 0 : S(22));

        private static Color Blend(Color a, Color b) => Color.FromArgb((a.R + b.R) / 2, (a.G + b.G) / 2, (a.B + b.B) / 2);

        protected override void OnPaint(PaintEventArgs e) => PaintGuard.Run("panel button painting", () => Draw(e));

        private void Draw(PaintEventArgs e)
        {
            var g = e.Graphics;
            g.SmoothingMode = SmoothingMode.AntiAlias;
            using (var parent = new SolidBrush(Parent?.BackColor ?? Theme.Back))
            {
                g.FillRectangle(parent, ClientRectangle);
            }
            var r = new Rectangle(0, 0, Width - 1, Height - 1);
            using var path = PanelPaint.Round(r, S(4));
            var fill = Primary && Enabled ? Theme.Accent : Theme.Card;
            using (var brush = new SolidBrush(fill))
            {
                g.FillPath(brush, path);
            }
            using (var pen = new Pen(Primary && Enabled ? Theme.Accent : Theme.Line))
            {
                g.DrawPath(pen, path);
            }
            var ink = !Enabled ? Blend(Theme.Dim, Theme.Card) : Primary ? Theme.OnAccent : Theme.Ink;
            var iconSize = Icon == null ? 0 : S(16);
            var compact = Compact && Icon != null;
            var text = compact ? 0 : TextRenderer.MeasureText(g, Text, Font, Size.Empty, TextFormatFlags.NoPrefix).Width;
            var all = Math.Min(Width - S(8), text + (iconSize == 0 ? 0 : iconSize + (compact ? 0 : S(6))));
            var x = (Width - all) / 2;
            if (Icon != null)
            {
                using var faded = new ImageAttributes();
                faded.SetColorMatrix(new ColorMatrix { Matrix33 = Enabled ? 1f : 0.35f });
                g.DrawImage(Icon, new Rectangle(x, (Height - iconSize) / 2, iconSize, iconSize), 0, 0, Icon.Width, Icon.Height, GraphicsUnit.Pixel, faded);
                x += iconSize + S(6);
            }
            if (Icon == null && text + S(8) > Width)
            {
                // a sign on a small square button: centred, never cut to an ellipsis
                TextRenderer.DrawText(g, Text, Font, ClientRectangle, ink, fill,
                    TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter | TextFormatFlags.NoPrefix | TextFormatFlags.NoPadding);
            }
            else if (!compact)
            {
                TextRenderer.DrawText(g, Text, Font, new Rectangle(x, 0, Width - x - S(4), Height), ink, fill,
                    TextFormatFlags.VerticalCenter | TextFormatFlags.EndEllipsis | TextFormatFlags.NoPrefix);
            }
            if (Focused && ShowFocusCues)
            {
                using var focus = new Pen(Primary ? Theme.OnAccent : Theme.Accent, Math.Max(1, S(2)));
                using var inner = PanelPaint.Round(Rectangle.Inflate(r, -S(3), -S(3)), S(3));
                g.DrawPath(focus, inner);
            }
        }
    }

    /// <summary>One of the filter tabs: a radio button, so that screen readers say which one is on.</summary>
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

        // room around the text; less in a narrow panel
        public int Pad { get; set; } = 16;

        public int WidthOf(string text, int pad) =>
            TextRenderer.MeasureText(text, Font, Size.Empty, TextFormatFlags.NoPrefix).Width + (int)(pad * Factor);

        protected override void OnPaint(PaintEventArgs e) => PaintGuard.Run("panel tab painting", () => Draw(e));

        private void Draw(PaintEventArgs e)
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
