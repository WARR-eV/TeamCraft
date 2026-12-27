// SPDX-License-Identifier: MPL-2.0
using System.Drawing;
using System.Windows.Forms;

namespace TeamCraft.Cad.Windows
{
    /// <summary>How file names are shown where they do not fit.</summary>
    internal static class FileNames
    {
        /// <summary>
        /// <paramref name="name"/>, cut in the middle to fit into
        /// <paramref name="width"/> pixels: the end of a file name, with its
        /// extension, often says which one it is.
        /// </summary>
        public static string Middle(string name, Font font, int width)
        {
            int Wide(string s) => TextRenderer.MeasureText(s, font, Size.Empty, TextFormatFlags.NoPrefix).Width;
            if (Wide(name) <= width)
            {
                return name;
            }
            string Cut(int keep)
            {
                var tail = ((keep * 3) + 4) / 5;
                return name.Substring(0, keep - tail) + "\u2026" + name.Substring(name.Length - tail);
            }
            var low = 0;
            var high = name.Length - 1;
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
    }
}
