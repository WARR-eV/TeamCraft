// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Windows.Forms;

namespace TeamCraft.Cad.Windows
{
    /// <summary>The virtual list of open documents, two lines per row.</summary>
    internal sealed class PanelList : ListView
    {
        private IReadOnlyList<PanelDoc> docs = Array.Empty<PanelDoc>();
        private ImageList? heights;
        private float factor;

        public PanelList()
        {
            View = View.Details;
            HeaderStyle = ColumnHeaderStyle.None;
            FullRowSelect = true;
            MultiSelect = false;
            HideSelection = false;
            OwnerDraw = true;
            VirtualMode = true;
            DoubleBuffered = true;
            BorderStyle = BorderStyle.None;
            ShowItemToolTips = true;
            Columns.Add("Document", 200);
            AccessibleName = "Open documents";
        }

        public PanelTheme Theme { get; private set; } = PanelTheme.Light;

        public IPanelIcons Icons { get; set; } = PanelEmbeddedIcons.Instance;

        public string? ActivePath { get; set; }

        private int S(int v) => (int)Math.Round(v * factor);

        public float Factor
        {
            get => factor;
            set
            {
                if (factor == value)
                {
                    return;
                }
                factor = value;
                var old = heights;
                // the image list only sets the row height
                heights = new ImageList { ImageSize = new Size(1, Math.Min(256, S(40))) };
                SmallImageList = heights;
                old?.Dispose();
            }
        }

        public PanelDoc? Selected =>
            SelectedIndices.Count > 0 && SelectedIndices[0] < docs.Count ? docs[SelectedIndices[0]] : null;

        public void Fill(IReadOnlyList<PanelDoc> rows)
        {
            var keep = Selected?.Path;
            docs = rows;
            if (VirtualListSize != rows.Count)
            {
                SelectedIndices.Clear();
                VirtualListSize = rows.Count;
            }
            for (var i = 0; keep != null && i < rows.Count; i++)
            {
                if (string.Equals(rows[i].Path, keep, StringComparison.OrdinalIgnoreCase))
                {
                    if (!SelectedIndices.Contains(i))
                    {
                        SelectedIndices.Clear();
                        SelectedIndices.Add(i);
                    }
                    break;
                }
            }
            FitColumn();
            Invalidate();
        }

        public void FitColumn()
        {
            if (ClientSize.Width > 0 && Columns[0].Width != ClientSize.Width)
            {
                Columns[0].Width = ClientSize.Width;
            }
        }

        protected override void OnResize(EventArgs e)
        {
            base.OnResize(e);
            FitColumn();
        }

        protected override void OnHandleCreated(EventArgs e)
        {
            base.OnHandleCreated(e);
            _ = SetWindowTheme(Handle, Theme.IsDark ? "DarkMode_Explorer" : "Explorer", null);
        }

        public void ApplyTheme(PanelTheme theme)
        {
            Theme = theme;
            BackColor = theme.Card;
            ForeColor = theme.Ink;
            if (IsHandleCreated)
            {
                _ = SetWindowTheme(Handle, theme.IsDark ? "DarkMode_Explorer" : "Explorer", null);
            }
            Invalidate();
        }

        protected override void OnRetrieveVirtualItem(RetrieveVirtualItemEventArgs e)
        {
            var d = e.ItemIndex < docs.Count ? docs[e.ItemIndex] : null;
            // the text is what a screen reader says
            e.Item = new ListViewItem(d == null ? "" : $"{d.FileName}, {d.Status}") { ToolTipText = d == null ? "" : d.FileName + Environment.NewLine + d.Path };
        }

        protected override void OnDrawSubItem(DrawListViewSubItemEventArgs e)
        {
            if (e.ItemIndex < 0 || e.ItemIndex >= docs.Count || e.Item == null)
            {
                return;
            }
            var d = docs[e.ItemIndex];
            var g = e.Graphics;
            var r = new Rectangle(0, e.Bounds.Y, ClientSize.Width, e.Bounds.Height);
            var back = e.Item.Selected ? Theme.Selected : Theme.Card;
            using (var brush = new SolidBrush(back))
            {
                g.FillRectangle(brush, r);
            }
            var active = string.Equals(d.Path, ActivePath, StringComparison.OrdinalIgnoreCase);
            if (active)
            {
                using var mark = new SolidBrush(Theme.Accent);
                g.FillRectangle(mark, r.X, r.Y + S(4), S(3), r.Height - S(8));
            }
            var size = S(20);
            var icon = Icons.Get(d.Icon, size, Theme.IsDark);
            if (icon != null)
            {
                g.DrawImage(icon, r.X + S(8), r.Y + ((r.Height - size) / 2), size, size);
            }
            var x = r.X + S(8) + size + S(8);
            var w = Math.Max(1, r.Right - x - S(4));
            var half = r.Height / 2;
            const TextFormatFlags Flags = TextFormatFlags.NoPrefix | TextFormatFlags.EndEllipsis | TextFormatFlags.SingleLine;
            using (var name = new Font(Font, active ? FontStyle.Bold : FontStyle.Regular))
            {
                TextRenderer.DrawText(g, PanelPaint.Middle(d.FileName, name, w), name, new Rectangle(x, r.Y + S(2), w, half), Theme.Ink, back, Flags | TextFormatFlags.Bottom);
            }
            var ink = d.Attention > Attention.NotInTeamCraft ? Theme.Warn : Theme.Dim;
            TextRenderer.DrawText(g, d.Status, Font, new Rectangle(x, r.Y + half + S(1), w, half - S(1)), ink, back, Flags | TextFormatFlags.Top);
            using (var line = new Pen(Theme.Line))
            {
                g.DrawLine(line, x, r.Bottom - 1, r.Right, r.Bottom - 1);
            }
            if (e.Item.Focused && Focused)
            {
                ControlPaint.DrawFocusRectangle(g, Rectangle.Inflate(r, -1, -1), Theme.Ink, back);
            }
        }

        protected override void Dispose(bool disposing)
        {
            base.Dispose(disposing);
            if (disposing)
            {
                heights?.Dispose();
            }
        }

        [DllImport("uxtheme.dll", CharSet = CharSet.Unicode)]
        private static extern int SetWindowTheme(IntPtr window, string? app, string? ids);
    }
}
