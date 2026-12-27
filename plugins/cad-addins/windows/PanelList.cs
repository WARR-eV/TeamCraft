// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Linq;
using System.Windows.Forms;
using TeamCraft.Cad;

namespace TeamCraft.Cad.Windows
{
    /// <summary>
    /// The list of open documents, two lines per row. It paints itself – only
    /// the visible rows, with its own scroll bar, the same in light and dark –
    /// and tells screen readers about its rows.
    /// </summary>
    internal sealed class PanelList : Control
    {
        private readonly ToolTip tip = new ToolTip { AutoPopDelay = 8000 };
        private IReadOnlyList<PanelDoc> docs = Array.Empty<PanelDoc>();
        // the row with the keyboard, the start of a Shift range, and what is selected
        private readonly HashSet<string> chosen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        private int selected = -1;
        private string? anchor;
        private int offset;
        private int hovered = -1;
        private int grab = -1;
        private float factor = 1;

        public PanelList()
        {
            TipGuard.Watch(tip);
            SetStyle(ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer
                | ControlStyles.Selectable | ControlStyles.ResizeRedraw | ControlStyles.StandardClick | ControlStyles.StandardDoubleClick, true);
            TabStop = true;
            AccessibleName = "Open documents";
            AccessibleDescription = "Ctrl or Shift selects several files.";
            AccessibleRole = AccessibleRole.List;
        }

        /// <summary>What a row does by default, for screen readers.</summary>
        public string DefaultAction { get; set; } = "Show in TeamCraft";

        /// <summary>Double click or Enter on a row.</summary>
        public event Action? Activated;

        public event Action? SelectionChanged;

        public IReadOnlyList<PanelDoc> Chosen => docs.Where(d => chosen.Contains(d.Path)).ToList();

        public PanelTheme Theme { get; set; } = PanelTheme.Light;

        public IPanelIcons Icons { get; set; } = PanelEmbeddedIcons.Instance;

        public string? ActivePath { get; set; }

        public float Factor
        {
            get => factor;
            set
            {
                factor = value;
                Scroll(offset);
            }
        }

        public PanelDoc? Selected => selected >= 0 && selected < docs.Count ? docs[selected] : null;

        private int S(int v) => (int)Math.Round(v * factor);

        private int Row => S(42);

        private int Longest => Math.Max(0, (docs.Count * Row) - Height);

        private int Bar => Longest > 0 ? S(10) : 0;

        public IReadOnlyList<PanelDoc> Rows => docs;

        // for the preview: rows as if clicked with Ctrl
        internal void Choose(params int[] rows)
        {
            foreach (var i in rows)
            {
                Select(i, toggle: true);
            }
        }

        public void Fill(IReadOnlyList<PanelDoc> rows)
        {
            var keep = Selected?.Path;
            // the selected row, when in view, stays where the eye has it
            var at = selected >= 0 ? (selected * Row) - offset : -1;
            var seen = keep != null && at >= 0 && at + Row <= Height;
            var under = hovered >= 0 && hovered < docs.Count ? docs[hovered].Path : null;
            docs = rows;
            selected = -1;
            for (var i = 0; keep != null && i < rows.Count; i++)
            {
                if (string.Equals(rows[i].Path, keep, StringComparison.OrdinalIgnoreCase))
                {
                    selected = i;
                    break;
                }
            }
            chosen.IntersectWith(rows.Select(d => d.Path));
            // the tooltip belongs to a file, not to a place
            if (hovered >= 0 && (hovered >= rows.Count || rows[hovered].Path != under))
            {
                hovered = -1;
                tip.SetToolTip(this, "");
            }
            Scroll(seen && selected >= 0 ? (selected * Row) - at : offset);
        }

        public void ScrollToTop() => Scroll(0);

        private void Scroll(int to)
        {
            offset = Math.Max(0, Math.Min(Longest, to));
            Invalidate();
        }

        private void Select(int index, bool extend = false, bool toggle = false)
        {
            if (docs.Count == 0)
            {
                return;
            }
            selected = Math.Max(0, Math.Min(docs.Count - 1, index));
            if (toggle)
            {
                if (!chosen.Remove(docs[selected].Path))
                {
                    chosen.Add(docs[selected].Path);
                }
                anchor = docs[selected].Path;
            }
            else
            {
                chosen.Clear();
                var from = extend ? IndexOf(anchor) : -1;
                if (from < 0)
                {
                    from = selected;
                    anchor = docs[selected].Path;
                }
                for (var i = Math.Min(from, selected); i <= Math.Max(from, selected); i++)
                {
                    chosen.Add(docs[i].Path);
                }
            }
            Reveal();
            Invalidate();
            AccessibilityNotifyClients(AccessibleEvents.Selection, selected);
            if (Focused)
            {
                AccessibilityNotifyClients(AccessibleEvents.Focus, selected);
            }
            SelectionChanged?.Invoke();
        }

        private int IndexOf(string? path)
        {
            for (var i = 0; path != null && i < docs.Count; i++)
            {
                if (string.Equals(docs[i].Path, path, StringComparison.OrdinalIgnoreCase))
                {
                    return i;
                }
            }
            return -1;
        }

        private void Reveal()
        {
            var top = selected * Row;
            if (top < offset)
            {
                Scroll(top);
            }
            else if (top + Row > offset + Height)
            {
                Scroll(top + Row - Height);
            }
        }

        private int RowAt(Point p)
        {
            var i = (p.Y + offset) / Row;
            return p.X >= 0 && p.X < Width - Bar && p.Y >= 0 && i < docs.Count ? i : -1;
        }

        private Rectangle RowBounds(int i) => new Rectangle(0, (i * Row) - offset, Width - Bar, Row);

        private Rectangle Thumb()
        {
            var length = Math.Max(S(24), (int)((long)Height * Height / Math.Max(1, docs.Count * Row)));
            var y = Longest == 0 ? 0 : (int)((long)offset * (Height - length) / Longest);
            return new Rectangle(Width - Bar + S(2), y, Bar - S(4), length);
        }

        protected override void OnPaint(PaintEventArgs e) => PaintGuard.Run("panel list painting", () => Draw(e));

        private void Draw(PaintEventArgs e)
        {
            var g = e.Graphics;
            g.Clear(Theme.Card);
            for (var i = offset / Row; i < docs.Count && (i * Row) - offset < Height; i++)
            {
                PaintRow(g, docs[i], RowBounds(i), chosen.Contains(docs[i].Path), i == selected);
            }
            if (Bar > 0)
            {
                using var brush = new SolidBrush(Theme.Line);
                g.FillRectangle(brush, Thumb());
            }
        }

        private void PaintRow(Graphics g, PanelDoc d, Rectangle r, bool marked, bool cursor)
        {
            var back = marked ? Theme.Selected : Theme.Card;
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
            const TextFormatFlags Flags = TextFormatFlags.NoPrefix | TextFormatFlags.EndEllipsis | TextFormatFlags.SingleLine | TextFormatFlags.PreserveGraphicsClipping;
            using (var name = new Font(Font, active ? FontStyle.Bold : FontStyle.Regular))
            {
                TextRenderer.DrawText(g, PanelPaint.Middle(d.FileName, name, w), name, new Rectangle(x, r.Y + S(1), w, half), Theme.Ink, back, Flags | TextFormatFlags.Bottom);
            }
            var ink = d.Attention > Attention.NotInTeamCraft ? Theme.Warn : Theme.Dim;
            TextRenderer.DrawText(g, d.Status, Font, new Rectangle(x, r.Y + half + S(1), w, half - S(1)), ink, back, Flags | TextFormatFlags.Top);
            using (var line = new Pen(Theme.Line))
            {
                g.DrawLine(line, x, r.Bottom - 1, r.Right, r.Bottom - 1);
            }
            if (cursor && Focused)
            {
                ControlPaint.DrawFocusRectangle(g, Rectangle.Inflate(r, -1, -1), Theme.Ink, back);
            }
        }

        protected override void OnMouseDown(MouseEventArgs e)
        {
            base.OnMouseDown(e);
            WindowsHost.Guard("panel list click", () =>
            {
                Focus();
                if (Bar > 0 && e.X >= Width - Bar)
                {
                    var thumb = Thumb();
                    if (e.Y >= thumb.Top && e.Y < thumb.Bottom)
                    {
                        grab = e.Y - thumb.Top;
                    }
                    else
                    {
                        Scroll(offset + (e.Y < thumb.Top ? -Height : Height));
                    }
                    return;
                }
                var i = RowAt(e.Location);
                // a right click on a selected row keeps the selection for its menu
                if (i >= 0 && !(e.Button == MouseButtons.Right && chosen.Contains(docs[i].Path)))
                {
                    Select(i, (ModifierKeys & Keys.Shift) != 0, (ModifierKeys & Keys.Control) != 0);
                }
            });
        }

        protected override void OnMouseMove(MouseEventArgs e)
        {
            base.OnMouseMove(e);
            PaintGuard.Run("panel list pointer", () =>
            {
                if (grab >= 0)
                {
                    var room = Math.Max(1, Height - Thumb().Height);
                    Scroll((int)((long)(e.Y - grab) * Longest / room));
                    return;
                }
                var i = RowAt(e.Location);
                if (i != hovered)
                {
                    hovered = i;
                    tip.SetToolTip(this, i < 0 ? "" : Tip(docs[i]));
                }
            });
        }

        internal static string Tip(PanelDoc d) => string.Join(
            Environment.NewLine,
            new[] { d.FileName, d.Subtitle, d.Status, "Folder: " + PanelSearch.Folder(d.Path, d.Project) }.Where(x => x.Length > 0));

        // the menu key and Shift+F10: the menu opens at the selected row, not at the mouse
        protected override void WndProc(ref Message m)
        {
            const int ContextMenuMessage = 0x7B;
            if (m.Msg == ContextMenuMessage && unchecked((int)(long)m.LParam) == -1 && Selected != null && ContextMenuStrip != null)
            {
                WindowsHost.Guard("panel list menu key", () =>
                {
                    Reveal();
                    ContextMenuStrip.Show(this, new Point(S(28), RowBounds(selected).Bottom - S(6)));
                });
                return;
            }
            base.WndProc(ref m);
        }

        protected override void OnMouseUp(MouseEventArgs e)
        {
            base.OnMouseUp(e);
            grab = -1;
        }

        protected override void OnMouseDoubleClick(MouseEventArgs e)
        {
            base.OnMouseDoubleClick(e);
            WindowsHost.Guard("panel list double click", () =>
            {
                if (e.Button == MouseButtons.Left && RowAt(e.Location) >= 0)
                {
                    Activated?.Invoke();
                }
            });
        }

        protected override void OnMouseWheel(MouseEventArgs e)
        {
            base.OnMouseWheel(e);
            PaintGuard.Run("panel list wheel", () =>
            {
                Scroll(offset - (e.Delta * Row / 120));
            });
        }

        protected override bool IsInputKey(Keys keyData) => (keyData & Keys.KeyCode) switch
        {
            Keys.Up or Keys.Down or Keys.PageUp or Keys.PageDown or Keys.Home or Keys.End or Keys.Enter or Keys.Space => true,
            _ => base.IsInputKey(keyData),
        };

        protected override void OnKeyDown(KeyEventArgs e)
        {
            base.OnKeyDown(e);
            WindowsHost.Guard("panel list key", () =>
            {
                var page = Math.Max(1, (Height / Row) - 1);
                int? to = e.KeyCode switch
                {
                    Keys.Up => selected - 1,
                    Keys.Down => selected + 1,
                    Keys.PageUp => selected - page,
                    Keys.PageDown => selected + page,
                    Keys.Home => 0,
                    Keys.End => docs.Count - 1,
                    _ => null,
                };
                if (to is int i)
                {
                    Select(i, e.Shift);
                    e.Handled = true;
                }
                else if (e.KeyCode == Keys.Space)
                {
                    Select(selected, toggle: true);
                    e.Handled = true;
                }
                else if (e.KeyCode == Keys.Enter && Selected != null)
                {
                    Activated?.Invoke();
                    e.Handled = true;
                }
            });
        }

        protected override void OnGotFocus(EventArgs e)
        {
            base.OnGotFocus(e);
            WindowsHost.Guard("panel list focus", () =>
            {
                if (selected < 0 && docs.Count > 0)
                {
                    Select(offset / Row);
                }
                Invalidate();
            });
        }

        protected override void OnLostFocus(EventArgs e)
        {
            base.OnLostFocus(e);
            Invalidate();
        }

        protected override AccessibleObject CreateAccessibilityInstance() => new ListAccessible(this);

        protected override void Dispose(bool disposing)
        {
            if (disposing)
            {
                tip.Dispose();
            }
            base.Dispose(disposing);
        }

        private sealed class ListAccessible : ControlAccessibleObject
        {
            private readonly PanelList list;

            public ListAccessible(PanelList list)
                : base(list) => this.list = list;

            public override AccessibleRole Role => AccessibleRole.List;

            public override int GetChildCount() => list.docs.Count;

            public override AccessibleObject? GetChild(int index) =>
                index >= 0 && index < list.docs.Count ? new RowAccessible(list, this, index) : null;

            public override AccessibleObject? GetFocused() => list.Focused ? GetChild(list.selected) : null;

            public override AccessibleObject? GetSelected() => GetChild(list.selected);

            public override AccessibleObject? HitTest(int x, int y) => GetChild(list.RowAt(list.PointToClient(new Point(x, y)))) ?? this;
        }

        private sealed class RowAccessible : AccessibleObject
        {
            private readonly PanelList list;
            private readonly AccessibleObject parent;
            private readonly int index;

            public RowAccessible(PanelList list, AccessibleObject parent, int index)
            {
                this.list = list;
                this.parent = parent;
                this.index = index;
            }

            public override string? Name => index < list.docs.Count ? $"{list.docs[index].FileName}, {list.docs[index].Status}" : null;

            public override AccessibleRole Role => AccessibleRole.ListItem;

            public override AccessibleObject Parent => parent;

            public override Rectangle Bounds => list.RectangleToScreen(list.RowBounds(index));

            public override string DefaultAction => list.DefaultAction;

            public override AccessibleStates State =>
                AccessibleStates.Selectable | AccessibleStates.Focusable
                | (index < list.docs.Count && list.chosen.Contains(list.docs[index].Path) ? AccessibleStates.Selected : 0)
                | (index == list.selected && list.Focused ? AccessibleStates.Focused : 0)
                | (list.RowBounds(index).IntersectsWith(list.ClientRectangle) ? 0 : AccessibleStates.Offscreen);

            public override void Select(AccessibleSelection flags) => WindowsHost.Guard("panel list selection", () => list.Select(index));

            public override void DoDefaultAction()
            {
                WindowsHost.Guard("panel list action", () =>
                {
                    list.Select(index);
                    list.Activated?.Invoke();
                });
            }
        }
    }
}
