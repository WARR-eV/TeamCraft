// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Linq;

namespace TeamCraft.Cad.Windows
{
    /// <summary>The panel's colours, light and dark (tokens of the desktop app).</summary>
    public sealed class PanelTheme
    {
        /// <summary>Light theme.</summary>
        public static readonly PanelTheme Light = new PanelTheme(false, "#f5f6f8", "#ffffff", "#1c2430", "#4a5464", "#d3d8df", "#0761b0", "#ffffff", "#e3eefa", "#8a5300");

        /// <summary>Dark theme.</summary>
        public static readonly PanelTheme Dark = new PanelTheme(true, "#3b4453", "#2f3643", "#eef1f5", "#c3cbd6", "#566175", "#6cb2f5", "#111820", "#47566d", "#e9b949");

        private PanelTheme(bool dark, string back, string card, string ink, string dim, string line, string accent, string onAccent, string selected, string warn)
        {
            IsDark = dark;
            Back = ColorTranslator.FromHtml(back);
            Card = ColorTranslator.FromHtml(card);
            Ink = ColorTranslator.FromHtml(ink);
            Dim = ColorTranslator.FromHtml(dim);
            Line = ColorTranslator.FromHtml(line);
            Accent = ColorTranslator.FromHtml(accent);
            OnAccent = ColorTranslator.FromHtml(onAccent);
            Selected = ColorTranslator.FromHtml(selected);
            Warn = ColorTranslator.FromHtml(warn);
        }

        /// <summary>Dark.</summary>
        public bool IsDark { get; }

        /// <summary>Panel background.</summary>
        public Color Back { get; }

        /// <summary>Card and list background.</summary>
        public Color Card { get; }

        /// <summary>Text.</summary>
        public Color Ink { get; }

        /// <summary>Secondary text.</summary>
        public Color Dim { get; }

        /// <summary>Borders.</summary>
        public Color Line { get; }

        /// <summary>Primary button and focus.</summary>
        public Color Accent { get; }

        /// <summary>Text on the primary button.</summary>
        public Color OnAccent { get; }

        /// <summary>Selected row.</summary>
        public Color Selected { get; }

        /// <summary>Text of a warning.</summary>
        public Color Warn { get; }
    }

    /// <summary>Gives the panel its icons by name (inventor/icons/README.md).</summary>
    public interface IPanelIcons
    {
        /// <summary>The icon nearest to <paramref name="pixels"/>; <c>null</c> when unknown. The provider owns the image.</summary>
        Image? Get(string name, int pixels, bool dark);
    }

    /// <summary>The icons embedded in this assembly.</summary>
    public sealed class PanelEmbeddedIcons : IPanelIcons
    {
        /// <summary>The one instance.</summary>
        public static readonly PanelEmbeddedIcons Instance = new PanelEmbeddedIcons();

        private static readonly int[] Sizes = { 16, 20, 24, 32, 48, 64 };

        private readonly Dictionary<string, Image?> cache = new Dictionary<string, Image?>();

        /// <inheritdoc/>
        public Image? Get(string name, int pixels, bool dark)
        {
            var size = Sizes.FirstOrDefault(s => s >= pixels);
            var key = $"{(dark ? "dark" : "light")}/{name}-{(size == 0 ? 64 : size)}.png";
            if (!cache.TryGetValue(key, out var image))
            {
                var assembly = typeof(PanelEmbeddedIcons).Assembly;
                var resource = assembly.GetManifestResourceNames()
                    .FirstOrDefault(n => n.Replace('\\', '/') == "TeamCraft.Icons." + key);
                if (resource != null)
                {
                    using var stream = assembly.GetManifestResourceStream(resource)!;
                    using var loaded = Image.FromStream(stream);
                    image = new Bitmap(loaded);
                }
                cache[key] = image;
            }
            return image;
        }
    }

    internal static class PanelPaint
    {
        // cut in the middle: the end of a file name often says which one it is
        public static string Middle(string text, Font font, int width)
        {
            int Wide(string s) => System.Windows.Forms.TextRenderer.MeasureText(s, font, Size.Empty, System.Windows.Forms.TextFormatFlags.NoPrefix).Width;
            if (Wide(text) <= width)
            {
                return text;
            }
            string Cut(int keep)
            {
                var tail = ((keep * 3) + 4) / 5;
                return text.Substring(0, keep - tail) + "\u2026" + text.Substring(text.Length - tail);
            }
            var low = 0;
            var high = text.Length - 1;
            while (low < high)
            {
                var mid = (low + high + 1) / 2;
                if (Wide(Cut(mid)) <= width)
                {
                    low = mid;
                }
                else
                {
                    high = mid - 1;
                }
            }
            return Cut(low);
        }

        public static GraphicsPath Round(Rectangle r, int radius)
        {
            var p = new GraphicsPath();
            var d = Math.Max(2, radius * 2);
            p.AddArc(r.X, r.Y, d, d, 180, 90);
            p.AddArc(r.Right - d, r.Y, d, d, 270, 90);
            p.AddArc(r.Right - d, r.Bottom - d, d, d, 0, 90);
            p.AddArc(r.X, r.Bottom - d, d, d, 90, 90);
            p.CloseFigure();
            return p;
        }
    }
}
