// SPDX-License-Identifier: MPL-2.0
using System;
using System.Drawing;
using System.IO;
using System.Runtime.InteropServices;

namespace TeamCraft.InventorAddIn
{
    /// <summary>
    /// The embedded PNG icons (icons/png) and their conversion to the OLE
    /// picture Inventor's buttons take. Nothing here needs Inventor, so
    /// Icon.tests checks it on its own.
    /// </summary>
    internal static class IconPictures
    {
        // the sizes icons/render.py writes
        private static readonly int[] Sizes = { 16, 20, 24, 32, 48, 64 };

        /// <summary>The icon folder for Inventor's theme name (API help: ThemeManager.ActiveTheme, Theme.Name).</summary>
        public static string Folder(string? themeName) =>
            themeName != null && themeName.IndexOf("dark", StringComparison.OrdinalIgnoreCase) >= 0 ? "dark" : "light";

        /// <summary>
        /// The size drawn for a button of <paramref name="basePixels"/> (API help:
        /// ControlDefinitions.AddButtonDefinition, 16 standard and 32 large) on a
        /// screen with <paramref name="dpi"/>: the smallest one that is not smaller.
        /// </summary>
        public static int Size(int basePixels, double dpi)
        {
            var wanted = (int)Math.Round(basePixels * Math.Max(dpi, 96) / 96.0);
            foreach (var size in Sizes)
            {
                if (size >= wanted)
                {
                    return size;
                }
            }
            return Sizes[Sizes.Length - 1];
        }

        /// <summary>The embedded icon, or <c>null</c> when there is none of that name.</summary>
        public static Bitmap? Load(string folder, string name, int size)
        {
            var assembly = typeof(IconPictures).Assembly;
            var wanted = $"icons/{folder}/{name}-{size}.png";
            foreach (var resource in assembly.GetManifestResourceNames())
            {
                // MSBuild's RecursiveDir ends in a backslash
                if (resource.Replace('\\', '/') == wanted)
                {
                    using var stream = assembly.GetManifestResourceStream(resource)!;
                    using var read = new Bitmap(stream);
                    return new Bitmap(read); // a copy that does not need the stream
                }
            }
            return null;
        }

        /// <summary>The icon as an IPictureDisp, or <c>null</c>.</summary>
        public static object? Picture(string folder, string name, int size)
        {
            using var bitmap = Load(folder, name, size);
            return bitmap == null ? null : ToPicture(bitmap);
        }

        /// <summary>Three sliders, for "Options", in the ink colour of the icon set (icons/render.py).</summary>
        public static object Sliders(string folder, int size)
        {
            using var bitmap = new Bitmap(size, size);
            using (var g = Graphics.FromImage(bitmap))
            {
                g.SmoothingMode = System.Drawing.Drawing2D.SmoothingMode.AntiAlias;
                g.ScaleTransform(size / 24f, size / 24f);
                var ink = folder == "dark" ? Color.FromArgb(0xb8, 0xc1, 0xcc) : Color.FromArgb(0x4a, 0x54, 0x64);
                using var pen = new Pen(ink, 2);
                using var knob = new SolidBrush(ink);
                var knobs = new[] { 15, 8, 13 };
                for (var i = 0; i < knobs.Length; i++)
                {
                    var y = 6 + (i * 6);
                    g.DrawLine(pen, 3, y, 21, y);
                    g.FillEllipse(knob, knobs[i] - 2.5f, y - 2.5f, 5, 5);
                }
            }
            return ToPicture(bitmap);
        }

        /// <summary>
        /// An IPictureDisp that holds an icon made of the bitmap: an icon keeps
        /// the transparency, which a picture of a bitmap loses. The picture owns
        /// the icon handle and destroys it when the last reference is released
        /// (fOwn of OleCreatePictureIndirect), so whoever keeps the picture –
        /// the button definition – keeps the icon alive.
        /// </summary>
        public static object ToPicture(Bitmap bitmap)
        {
            var icon = bitmap.GetHicon();
            var description = new PictureDescription
            {
                Size = Marshal.SizeOf<PictureDescription>(),
                Type = 3, // PICTYPE_ICON
                Handle = icon,
            };
            var iid = new Guid("7BF80981-BF32-101A-8BBB-00AA00300CAB"); // IPictureDisp
            var result = OleCreatePictureIndirect(ref description, ref iid, true, out var picture);
            if (result != 0)
            {
                DestroyIcon(icon);
                Marshal.ThrowExceptionForHR(result);
            }
            return picture;
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct PictureDescription
        {
            public int Size;
            public int Type;
            public IntPtr Handle;
            public IntPtr Extra;
        }

        [DllImport("oleaut32.dll")]
        private static extern int OleCreatePictureIndirect(
            ref PictureDescription description,
            ref Guid iid,
            [MarshalAs(UnmanagedType.Bool)] bool own,
            [MarshalAs(UnmanagedType.IDispatch)] out object picture);

        [DllImport("user32.dll")]
        private static extern bool DestroyIcon(IntPtr icon);
    }
}
