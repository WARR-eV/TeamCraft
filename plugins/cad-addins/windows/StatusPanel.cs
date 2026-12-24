// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Linq;
using System.Windows.Forms;

namespace TeamCraft.Cad.Windows
{
    /// <summary>
    /// The TeamCraft panel inside the CAD program, for a narrow dock window:
    /// the link to the desktop app, a card for the active document with one
    /// highlighted next step, and the open documents, worst first. Redraws at
    /// most every 150 ms.
    /// </summary>
    public sealed partial class StatusPanel : UserControl
    {
        private readonly IPanelSource source;
        private readonly Timer redraw = new Timer { Interval = 150 };
        private readonly ToolTip tips = new ToolTip { AutoPopDelay = 20000 };

        // header
        private readonly Label link = TextLabel("Connection");

        // card
        private readonly Panel card = new Panel { AccessibleName = "Active document", AccessibleRole = AccessibleRole.Grouping };
        private readonly PictureBox icon = new PictureBox { SizeMode = PictureBoxSizeMode.Zoom };
        private readonly Label file = TextLabel("File name");
        private readonly Label subtitle = TextLabel("Number and name");
        private readonly Label within = TextLabel("Edited in");
        private readonly Label headline = TextLabel("State");
        private readonly Label reason = TextLabel("Why");
        private readonly PanelButton primary = new PanelButton { Primary = true };
        private readonly List<PanelButton> secondary = new List<PanelButton>();
        private readonly Label notice = TextLabel("Answer of TeamCraft");

        // list
        private readonly TextBox search = new TextBox { PlaceholderText = "File, number, name, person", BorderStyle = BorderStyle.FixedSingle, AccessibleName = "Find a file" };
        private readonly PanelButton clear = new PanelButton { Text = "✕", AccessibleName = "Clear search" };
        private readonly PanelTab attention = new PanelTab();
        private readonly PanelTab mine = new PanelTab();
        private readonly PanelTab all = new PanelTab { Text = "All", Checked = true };
        private readonly PanelList list = new PanelList();
        private readonly Label empty = TextLabel("Open documents");
        private readonly PanelButton getOutdated = new PanelButton();
        private readonly PanelButton checkOutSelected = new PanelButton();
        private readonly PanelButton checkInAll = new PanelButton { Text = "Check in all my files" };
        private readonly PanelButton reloadAll = new PanelButton();

        // the core briefly reports no active document while an assembly loads
        private readonly Timer settle = new Timer { Interval = 1000 };
        private PanelModel model = new PanelModel();
        private DateTime? noneSince;
        private string? shownPath;
        private int shownCount;
        private PanelTheme theme = PanelTheme.Light;
        private readonly DarkMenuRenderer darkMenu = new DarkMenuRenderer();
        private IPanelIcons icons = PanelEmbeddedIcons.Instance;
        private float? scaleOverride;
        private Font? normal;
        private Font? bold;
        private bool pending;
        private bool drawing;
        private const int SearchFrom = 10;
        private const string NeedsServer = "Needs the server.";
        private bool showList;
        private bool showSearch;
        private string fileName = "";
        private bool showPrimary;
        private bool showCardIcon;
        private int shownSecondary;
        private List<PanelButton> bulk = new List<PanelButton>();
        // files in the tabs: needing attention, mine, all
        private (int Attention, int Mine, int All) counts;
        // what the panel itself has to say, until something else happens
        private string? said;
        private (string? Notice, string? Active) saidAt;

        /// <summary>A panel showing <paramref name="source"/>; create it on the user-interface thread.</summary>
        public StatusPanel(IPanelSource source)
        {
            TipGuard.Watch(tips);
            this.source = source;
            AutoScaleMode = AutoScaleMode.None;
            MinimumSize = new Size(180, 200);
            AccessibleName = "TeamCraft";
            SetStyle(ControlStyles.OptimizedDoubleBuffer | ControlStyles.AllPaintingInWmPaint, true);

            primary.Click += (_, _) => SendTag(primary);
            for (var i = 0; i < 4; i++)
            {
                var b = new PanelButton();
                b.Click += (_, _) => SendTag(b);
                secondary.Add(b);
            }
            search.TextChanged += (_, _) => Guard("panel search", () =>
            {
                list.ScrollToTop();
                Draw();
            });
            search.KeyDown += (_, e) => Guard("panel search", () =>
            {
                if (e.KeyCode == Keys.Escape)
                {
                    // the first press empties the box, the next one goes to the list
                    if (search.Text.Length == 0)
                    {
                        list.Focus();
                    }
                    search.Clear();
                    e.Handled = e.SuppressKeyPress = true;
                }
                else if (e.KeyCode == Keys.Down || e.KeyCode == Keys.Enter)
                {
                    list.Focus();
                    e.Handled = e.SuppressKeyPress = true;
                }
            });
            // a disabled button shows no tooltip of its own: its parent does
            card.MouseMove += (_, e) => PaintGuard.Run("panel card tooltip", () =>
            {
                var off = card.GetChildAtPoint(e.Location) is PanelButton { Enabled: false };
                var text = off ? NeedsServer : "";
                if (tips.GetToolTip(card) != text)
                {
                    tips.SetToolTip(card, text);
                }
            });
            clear.Click += (_, _) => Guard("panel search", () =>
            {
                search.Clear();
                search.Focus();
            });
            getOutdated.Click += (_, _) => Send(PanelCommand.GetOutdated);
            checkOutSelected.Click += (_, _) => Guard("panel button", () => Send(PanelCommand.CheckOutMany, Selection()));
            list.SelectionChanged += () =>
            {
                said = null;
                Draw();
            };
            reloadAll.Click += (_, _) => Send(PanelCommand.Reload);
            checkInAll.Click += (_, _) => Send(PanelCommand.CheckInAll);
            foreach (var t in new[] { attention, mine, all })
            {
                t.CheckedChanged += (sender, _) => Guard("panel tab", () =>
                {
                    // once per switch: for the tab that is on now
                    if (((PanelTab)sender!).Checked)
                    {
                        list.ScrollToTop();
                        Draw();
                    }
                });
            }
            list.Activated += () => Guard("panel list", Activate);
            var menu = new ContextMenuStrip();
            menu.Opening += (_, e) =>
            {
                // stays closed when filling it fails
                e.Cancel = true;
                Guard("panel menu", () => e.Cancel = !FillMenu(menu));
            };
            list.ContextMenuStrip = menu;

            card.Controls.AddRange(new Control[] { icon, file, subtitle, within, headline, reason, primary });
            card.Controls.AddRange(secondary.ToArray());
            card.Paint += (_, e) => PaintGuard.Run("panel card painting", () =>
            {
                using var pen = new Pen(theme.Line);
                e.Graphics.DrawRectangle(pen, 0, 0, card.Width - 1, card.Height - 1);
            });
            Controls.AddRange(new Control[] { link, card, notice, attention, mine, all, search, clear, empty, list, getOutdated, checkOutSelected, checkInAll, reloadAll });
            var tab = 0;
            foreach (var c in new Control[] { card, attention, mine, all, search, clear, list, getOutdated, checkOutSelected, checkInAll, reloadAll })
            {
                c.TabIndex = tab++;
            }
            // Inventor's message loop may not ask ProcessCmdKey: each control hears Ctrl+F itself
            foreach (var c in new Control[] { primary, attention, mine, all, search, clear, list, getOutdated, checkOutSelected, checkInAll, reloadAll }.Concat(secondary))
            {
                c.KeyDown += (_, e) => Guard("panel key", () =>
                {
                    if (e.KeyData == (Keys.Control | Keys.F) && FocusSearch())
                    {
                        e.Handled = e.SuppressKeyPress = true;
                    }
                });
            }

            redraw.Tick += (_, _) =>
            {
                redraw.Stop();
                pending = false;
                Guard("panel", Draw);
            };
            settle.Tick += (_, _) =>
            {
                settle.Stop();
                Guard("panel", Draw);
            };
            source.Changed += Later;
            Restyle();
        }

        /// <summary>Dark colours (the CAD program's theme).</summary>
        public bool Dark
        {
            get => theme.IsDark;
            set
            {
                theme = value ? PanelTheme.Dark : PanelTheme.Light;
                Guard("panel theme", Restyle);
            }
        }

        /// <summary>Where the icons come from.</summary>
        public IPanelIcons Icons
        {
            get => icons;
            set
            {
                icons = value;
                Restyle();
            }
        }

        /// <summary>Overrides the screen's scaling (1 = 96 dpi); for previews.</summary>
        public float? ScaleOverride
        {
            get => scaleOverride;
            set
            {
                scaleOverride = value;
                Restyle();
            }
        }

        /// <summary>Shows only what needs attention.</summary>
        public bool OnlyAttention
        {
            get => attention.Checked;
            set => (value ? attention : all).Checked = true;
        }

        /// <summary>Shows only what the user has checked out.</summary>
        public bool OnlyMine
        {
            get => mine.Checked;
            set => (value ? mine : all).Checked = true;
        }

        /// <summary>
        /// Shows files in the model and opens them; without it the list offers
        /// neither.
        /// </summary>
        public IModelPicker? Picker
        {
            get => picker;
            set
            {
                picker = value;
                list.DefaultAction = value == null ? "Show in TeamCraft" : "Select in model or show in TeamCraft";
            }
        }

        private IModelPicker? picker;

        // for the preview: as if typed
        internal void Find(string text) => search.Text = text;

        // only asked while the focus is in the panel: Inventor's own Ctrl+F stays its own
        private bool FocusSearch()
        {
            if (!search.Visible)
            {
                return false;
            }
            search.Focus();
            search.SelectAll();
            return true;
        }

        /// <inheritdoc/>
        protected override bool ProcessCmdKey(ref Message msg, Keys keyData)
        {
            var taken = false;
            if (keyData == (Keys.Control | Keys.F) && ContainsFocus)
            {
                Guard("panel key", () => taken = FocusSearch());
            }
            return taken || base.ProcessCmdKey(ref msg, keyData);
        }

        /// <summary>Draws what the source says now, without waiting.</summary>
        public void RefreshNow() => Draw();

        private float Factor => scaleOverride ?? (DeviceDpi / 96f);

        private int S(int v) => (int)Math.Round(v * Factor);

        // GDI like the rest of the panel: inside the CAD program a label would
        // else draw with GDI+, wider, and lose its last line
        private static Label TextLabel(string name) => new Label { AutoSize = false, UseMnemonic = false, AutoEllipsis = true, UseCompatibleTextRendering = false, AccessibleName = name };

        // nothing may throw into the CAD program
        private static void Guard(string what, Action action) => WindowsHost.Guard(what, action);

        private void Restyle()
        {
            var baseFont = SystemFonts.MessageBoxFont ?? DefaultFont;
            // points follow the screen's dpi by themselves; an override scales them too
            var points = baseFont.SizeInPoints * (scaleOverride ?? 1);
            var oldNormal = normal;
            var oldBold = bold;
            normal = new Font(baseFont.FontFamily, points);
            bold = new Font(baseFont.FontFamily, points, FontStyle.Bold);
            if (normal.Equals(oldNormal))
            {
                // Control.Font keeps the font it has when the new one is equal:
                // the old ones stay in use and must not be disposed
                normal.Dispose();
                bold.Dispose();
                normal = oldNormal;
                bold = oldBold;
                oldNormal = null;
                oldBold = null;
            }
            Font = normal;
            foreach (var c in new Control[] { link, subtitle, within, reason, notice, attention, mine, all, search, clear, list, empty, getOutdated, checkOutSelected, checkInAll, reloadAll }.Concat(secondary))
            {
                c.Font = normal;
            }
            foreach (var c in new Control[] { file, headline, primary })
            {
                c.Font = bold;
            }

            BackColor = theme.Back;
            ForeColor = theme.Ink;
            card.BackColor = theme.Card;
            foreach (var l in new[] { file, headline, reason })
            {
                l.BackColor = theme.Card;
                l.ForeColor = theme.Ink;
            }
            subtitle.BackColor = theme.Card;
            subtitle.ForeColor = theme.Dim;
            within.BackColor = theme.Card;
            within.ForeColor = theme.Dim;
            search.BackColor = theme.Card;
            search.ForeColor = theme.Ink;
            icon.BackColor = theme.Card;
            notice.ForeColor = theme.Dim;
            empty.ForeColor = theme.Dim;
            empty.BackColor = theme.Card;
            empty.TextAlign = ContentAlignment.MiddleCenter;
            link.TextAlign = ContentAlignment.MiddleLeft;
            foreach (var b in new[] { primary, clear, getOutdated, checkOutSelected, checkInAll, reloadAll }.Concat(secondary))
            {
                b.Theme = theme;
                b.Factor = Factor;
                b.Invalidate();
            }
            foreach (var t in new[] { attention, mine, all })
            {
                t.Theme = theme;
                t.Factor = Factor;
                t.BackColor = theme.Back;
            }
            list.Factor = Factor;
            list.Icons = icons;
            list.Theme = theme;
            oldNormal?.Dispose();
            oldBold?.Dispose();
            Draw();
            card.Invalidate();
        }

        private void Later() => Guard("panel", () =>
        {
            if (!pending && !IsDisposed)
            {
                pending = true;
                redraw.Start();
            }
        });

        private void Send(PanelCommand command, params string[] paths) =>
            Guard("panel button", () => source.Run(command, paths));

        private void SendTag(Control button)
        {
            if (button.Tag is ValueTuple<PanelCommand, string> t)
            {
                Send(t.Item1, t.Item2);
            }
        }

        private void ShowSelected()
        {
            var d = list.Selected;
            if (d != null && d.Buttons.Show)
            {
                Send(PanelCommand.Show, d.Path);
            }
        }

        // double click or Enter: in the model where the file is in it, else as before in TeamCraft
        private void Activate()
        {
            var d = list.Selected;
            if (d != null && picker != null && picker.CanSelect(new[] { d.Path }))
            {
                SelectInModel(new[] { d.Path });
                return;
            }
            ShowSelected();
        }

        private void SelectInModel(string[] paths)
        {
            var count = picker?.SelectInModel(paths) ?? 0;
            Say(count == 0 ? "Nothing selected: not used in the active assembly."
                : count == 1 ? "Selected 1 component in the model."
                : $"Selected {count} components in the model.");
        }

        private void Say(string text)
        {
            said = text;
            saidAt = (model.Notice, model.ActivePath);
            Draw();
        }

        private void Open(string path)
        {
            if (picker != null && !picker.Open(path))
            {
                Say("Inventor did not open " + path.Substring(path.LastIndexOfAny(new[] { '\\', '/' }) + 1) + ".");
            }
        }

        // what the CAD program can do with the files, above what TeamCraft can
        private void AddModelItems(ContextMenuStrip menu, IReadOnlyList<PanelDoc> docs)
        {
            if (picker == null)
            {
                return;
            }
            var paths = docs.Select(d => d.Path).ToArray();
            var usable = picker.CanSelect(paths);
            var select = menu.Items.Add("Select in model", null, (_, _) => Guard("panel menu", () => SelectInModel(paths)));
            select.Enabled = usable;
            select.ToolTipText = usable ? "" : "Not used in the active assembly.";
            if (paths.Length > 1)
            {
                return;
            }
            var path = paths[0];
            if (!string.Equals(path, model.ActivePath, StringComparison.OrdinalIgnoreCase))
            {
                menu.Items.Add("Open", null, (_, _) => Guard("panel menu", () => Open(path)));
            }
            var drawing = PanelSearch.DrawingOf(path, System.IO.File.Exists);
            if (drawing != null)
            {
                menu.Items.Add("Open drawing", null, (_, _) => Guard("panel menu", () => Open(drawing)));
            }
        }

        private sealed record Act(PanelCommand Command, string Text, string Icon, bool Next, bool Enabled);

        // the actions of a document, its next step first; what needs the server
        // is off while nobody reaches it
        private List<Act> Actions(PanelDoc d)
        {
            var offline = d.Offline || model.Link == PanelLink.ServerUnreachable;
            var actions = new List<Act>();
            void Add(bool can, PanelCommand c, string text, string image, bool next)
            {
                if (can)
                {
                    var enabled = !offline || c == PanelCommand.Show || c == PanelCommand.Reload;
                    actions.Add(new Act(c, text, image, next && enabled, enabled));
                }
            }
            // a newer file on disk is loaded before anything else is done with it
            var reload = d.Attention == Attention.OldInCad;
            Add(d.OldInCad, PanelCommand.Reload, "Reload", "action-refresh", reload);
            Add(d.Buttons.CheckOut, PanelCommand.CheckOut, "Check out", "action-check-out", !reload && d.Step == DocStep.CheckOut);
            Add(d.Buttons.CheckIn, PanelCommand.CheckIn, "Save and check in", "action-check-in", !reload && d.Step == DocStep.CheckIn);
            Add(d.Buttons.GetLatest, PanelCommand.GetLatest, "Get latest", "action-get-latest", !reload && d.Step == DocStep.GetLatest);
            Add(d.Buttons.NewItem && model.CanNewItem, PanelCommand.NewItem, "New item from file", "action-new-item", !reload && d.Step == DocStep.NewItem);
            Add(d.Buttons.Show, PanelCommand.Show, "Show in TeamCraft", "action-show", !reload && d.Step == DocStep.Show);
            return actions.OrderBy(a => a.Next ? 0 : 1).ToList();
        }

        private string[] Checkable() => list.Chosen.Where(d => d.Buttons.CheckOut).Select(d => d.Path).ToArray();

        // TeamCraft asks once per request, and a request takes so many files:
        // more would stack several questions on top of each other
        private string[] Selection() => Checkable().Take(Protocol.MaxBatch).ToArray();

        private static string CheckOutText(int picked, int of) =>
            picked < of ? $"Check out {picked} of {of} selected" : $"Check out {picked} selected";

        private static string CheckOutTip(int picked, int of) =>
            picked < of ? $"TeamCraft takes at most {Protocol.MaxBatch} files at once: the first {picked} in the list are checked out." : "";

        // for the preview: rows as if clicked with Ctrl
        internal void Choose(params int[] rows) => list.Choose(rows);

        private bool FillMenu(ContextMenuStrip menu)
        {
            menu.Items.Clear();
            // the theme may change while the panel is open; a contrast theme keeps Windows' own
            var dark = theme.IsDark && !SystemInformation.HighContrast;
            if (dark)
            {
                menu.Renderer = darkMenu;
            }
            else
            {
                menu.RenderMode = ToolStripRenderMode.ManagerRenderMode;
            }
            var d = list.Selected;
            if (d == null)
            {
                return false;
            }
            var several = list.Chosen.Count > 1;
            AddModelItems(menu, several ? list.Chosen : new[] { d });
            var split = menu.Items.Count;
            void Separate()
            {
                if (split > 0 && menu.Items.Count > split)
                {
                    menu.Items.Insert(split, new ToolStripSeparator());
                }
            }
            if (several)
            {
                var picked = Selection();
                if (picked.Length > 0 && model.CanCheckOutMany && model.Link == PanelLink.Connected)
                {
                    var of = Checkable().Length;
                    var all = menu.Items.Add(CheckOutText(picked.Length, of), icons.Get("action-check-out", S(16), dark), (_, _) => Send(PanelCommand.CheckOutMany, picked));
                    all.ToolTipText = CheckOutTip(picked.Length, of);
                }
                Separate();
                return menu.Items.Count > 0;
            }
            foreach (var a in Actions(d))
            {
                var command = a.Command;
                var path = d.Path;
                var item = menu.Items.Add(a.Text, icons.Get(a.Icon, S(16), dark), (_, _) => Send(command, path));
                item.Enabled = a.Enabled;
                item.ToolTipText = a.Enabled ? "" : NeedsServer;
            }
            Separate();
            return menu.Items.Count > 0;
        }

        // why there is no connection; empty when TeamCraft is just not running
        private string Reason()
        {
            const string Prefix = "Not connected to TeamCraft: ";
            var text = model.LinkText;
            return text.StartsWith("TeamCraft is not running", StringComparison.Ordinal) ? ""
                : text.StartsWith(Prefix, StringComparison.Ordinal) ? text.Substring(Prefix.Length)
                : text;
        }

        // what the card says when there is no document state to show
        private (string Icon, string Title, string Text) EmptyState(PanelDoc? active) => model.Link switch
        {
            PanelLink.NotRunning when model.CanStart => ("state-not-running", "TeamCraft is not running", "Start it to see who has which file."),
            // nothing to start: the core knows why, when it is more than a closed app
            PanelLink.NotRunning when Reason().Length > 0 => ("state-not-running", "Not connected to TeamCraft", Reason()),
            PanelLink.NotRunning => ("state-not-running", "TeamCraft is not running", "Start TeamCraft on this computer."),
            PanelLink.NotSignedIn => ("state-not-running", "Not signed in", "Sign in in the TeamCraft window."),
            PanelLink.Refused => ("state-not-running", "TeamCraft refused the add-in", model.LinkText),
            PanelLink.Connecting => ("state-not-running", "Connecting…", "Looking for TeamCraft."),
            _ when active == null => ("action-panel", "No saved document", "Open or save a document to see its state."),
            _ => ("state-new", "Waiting for TeamCraft", "The state of this file is not known yet."),
        };

        // guarded here, so that every caller is
        private void Draw() => Guard("panel", Redraw);

        private void Redraw()
        {
            if (IsDisposed || drawing || normal == null)
            {
                return;
            }
            drawing = true;
            SuspendLayout();
            card.SuspendLayout();
            try
            {
                model = source.Snapshot();
                var active = model.Documents.FirstOrDefault(d => string.Equals(d.Path, model.ActivePath, StringComparison.OrdinalIgnoreCase));

                // one short line; the long text is the tooltip
                link.Text = model.Link switch
                {
                    PanelLink.Connected => "● Connected · " + model.User,
                    PanelLink.ServerUnreachable => "▲ Server not reachable. Keep working on your check-outs and check in later.",
                    PanelLink.NotSignedIn => "○ Not signed in",
                    PanelLink.Connecting => "… Connecting",
                    PanelLink.Refused => "✕ Add-in not accepted",
                    _ => "✕ Not connected to TeamCraft",
                };
                link.ForeColor = model.Link == PanelLink.Connected ? theme.Dim : theme.Warn;
                var details = model.LinkText.Length > 0 ? model.LinkText : link.Text;
                tips.SetToolTip(link, details);
                link.AccessibleDescription = details;

                // without states a list would be question marks only: say what to do instead
                showList = model.Link == PanelLink.Connected || model.Link == PanelLink.ServerUnreachable;
                var known = showList && active != null && active.Known;
                var hold = false;
                if (showList && active == null && (shownPath != null || model.Documents.Count > shownCount))
                {
                    noneSince ??= DateTime.UtcNow;
                    hold = DateTime.UtcNow - noneSince.Value < TimeSpan.FromMilliseconds(950);
                }
                if (hold)
                {
                    settle.Stop();
                    settle.Start();
                }
                else
                {
                    noneSince = null;
                    shownPath = active?.Path;
                    shownCount = model.Documents.Count;
                    DrawCard(active, known);
                }

                if (said != null && saidAt != (model.Notice, model.ActivePath))
                {
                    said = null;
                }
                notice.Text = said ?? model.Notice ?? "";
                tips.SetToolTip(notice, notice.Text);

                var rows = model.Documents
                    .OrderByDescending(d => d.Attention)
                    .ThenByDescending(d => d.Mine)
                    .ThenBy(d => d.FileName, StringComparer.OrdinalIgnoreCase)
                    .ToList();
                counts = (rows.Count(d => d.Attention != Attention.None), rows.Count(d => d.Mine), rows.Count);
                // never taken away under the user's hands: a live update must not move the focus
                showSearch = search.Focused || (showList && (model.Documents.Count >= SearchFrom || search.Text.Length > 0));
                var find = showSearch ? search.Text.Trim() : "";
                if (find.Length > 0)
                {
                    rows = rows.Where(d => PanelSearch.Matches(find, d.FileName, d.Subtitle, d.LockedBy)).ToList();
                }
                var found = rows.Count;
                if (attention.Checked)
                {
                    rows = rows.Where(d => d.Attention != Attention.None).ToList();
                }
                else if (mine.Checked)
                {
                    rows = rows.Where(d => d.Mine).ToList();
                }
                list.ActivePath = model.ActivePath;
                list.Fill(rows);
                list.Invalidate();
                empty.Text = rows.Count > 0 ? ""
                    : find.Length > 0 ? (found > 0 ? $"Not in this tab. All has {found}." : "No file found.")
                    : attention.Checked ? "✓ Nothing needs attention."
                    : mine.Checked ? "You have nothing checked out."
                    : "No open documents.";

                // a button for several files only when the card's button does not cover it
                bulk = new List<PanelButton>();
                void Bulk(bool show, PanelButton b, string text, string image)
                {
                    if (show)
                    {
                        b.Text = text;
                        b.Icon = icons.Get(image, S(16), theme.IsDark);
                        b.Invalidate();
                        bulk.Add(b);
                    }
                }
                var outdated = model.OutdatedCount;
                Bulk(outdated > 1 || (outdated == 1 && !(active?.Behind ?? false)), getOutdated, $"Get {outdated} outdated", "action-get-all-outdated");
                // several files are checked out only when the user selected them: one
                // click must never lock a whole assembly with its standard parts
                var picked = Selection().Length;
                var checkable = Checkable().Length;
                Bulk(model.CanCheckOutMany && list.Chosen.Count > 1 && picked > 0, checkOutSelected, CheckOutText(picked, checkable), "action-check-out");
                tips.SetToolTip(checkOutSelected, CheckOutTip(picked, checkable));
                checkOutSelected.AccessibleDescription = CheckOutTip(picked, checkable);
                var old = model.ReloadCount;
                Bulk(old > 1 || (old == 1 && !(active?.OldInCad ?? false)), reloadAll, $"Reload {old}", "action-refresh");
                var own = counts.Mine;
                Bulk(model.CanCheckInAll && (own > 1 || (own == 1 && !(active?.Mine ?? false))), checkInAll, "Check in all my files", "action-check-in");

                // without the server nothing for several files can be done, only loading again
                if (model.Link == PanelLink.ServerUnreachable)
                {
                    bulk.RemoveAll(b => b != reloadAll);
                }
                if (!showList)
                {
                    bulk.Clear();
                }
            }
            finally
            {
                card.ResumeLayout(false);
                ResumeLayout(false);
                drawing = false;
            }
            PerformLayout();
            card.Invalidate();
        }

        private void DrawCard(PanelDoc? active, bool known)
        {
            string image;
            if (known)
            {
                image = active!.Icon;
                fileName = active.FileName;
                subtitle.Text = active.Subtitle;
                within.Text = model.Within == null ? "" : "Edited in " + model.Within.Substring(model.Within.LastIndexOfAny(new[] { '\\', '/' }) + 1);
                headline.Text = active.Headline;
                reason.Text = active.Reason;
            }
            else
            {
                var e = EmptyState(active);
                image = e.Icon;
                fileName = active?.FileName ?? "";
                subtitle.Text = "";
                within.Text = "";
                headline.Text = e.Title;
                reason.Text = e.Text;
            }
            file.AccessibleName = fileName;
            tips.SetToolTip(file, fileName);
            foreach (var l in new[] { subtitle, within, reason })
            {
                tips.SetToolTip(l, l.Text);
            }
            icon.Image = icons.Get(image, S(32), theme.IsDark);
            icon.AccessibleName = headline.Text;
            showCardIcon = icon.Image != null;

            var actions = known ? Actions(active!) : new List<Act>();
            showPrimary = actions.Count > 0 && actions[0].Next;
            if (showPrimary)
            {
                var a = actions[0];
                primary.Text = a.Text;
                primary.Tag = (a.Command, active!.Path);
                // on the accent colour the icon of the other theme reads better
                primary.Icon = icons.Get(a.Icon, S(16), !theme.IsDark);
                primary.Invalidate();
                actions.RemoveAt(0);
            }
            else if (model.CanStart && model.Link == PanelLink.NotRunning)
            {
                showPrimary = true;
                primary.Text = "Start TeamCraft";
                primary.Tag = (PanelCommand.StartDesktop, "");
                primary.Icon = icons.Get("action-start", S(16), !theme.IsDark);
                primary.Invalidate();
            }
            shownSecondary = Math.Min(actions.Count, secondary.Count);
            for (var i = 0; i < shownSecondary; i++)
            {
                var a = actions[i];
                secondary[i].Text = a.Text;
                secondary[i].Tag = (a.Command, active!.Path);
                secondary[i].Enabled = a.Enabled;
                secondary[i].AccessibleDescription = a.Enabled ? "" : NeedsServer;
                secondary[i].Icon = icons.Get(a.Icon, S(16), theme.IsDark);
                secondary[i].Invalidate();
            }
        }

        // the height of a wrapped label, at most `lines` lines (then an ellipsis)
        private int Wrapped(Label label, int width, int lines)
        {
            if (label.Text.Length == 0)
            {
                return 0;
            }
            var one = TextRenderer.MeasureText("Ag", label.Font).Height;
            // the label's own measure: the same margins and flags it draws with
            var all = label.GetPreferredSize(new Size(width, 0)).Height;
            return Math.Min(all, lines * one) + S(2);
        }

        // puts the buttons side by side, wrapping; returns the bottom
        private int Flow(IReadOnlyList<PanelButton> buttons, int x, int y, int width)
        {
            var gap = S(6);
            var h = S(28);
            var i = 0;
            while (i < buttons.Count)
            {
                var row = new List<PanelButton>();
                var used = 0;
                while (i < buttons.Count && (row.Count == 0 || used + gap + buttons[i].WantedWidth <= width))
                {
                    used += (row.Count == 0 ? 0 : gap) + buttons[i].WantedWidth;
                    row.Add(buttons[i++]);
                }
                var spare = Math.Max(0, width - used) / row.Count;
                var left = x;
                foreach (var b in row)
                {
                    var w = Math.Min(width, b.WantedWidth + spare);
                    b.SetBounds(left, y, w, h);
                    left += w + gap;
                }
                y += h + gap;
            }
            return buttons.Count > 0 ? y - gap : y;
        }

        /// <inheritdoc/>
        protected override void OnLayout(LayoutEventArgs e)
        {
            base.OnLayout(e);
            Guard("panel layout", Arrange);
        }

        private void Arrange()
        {
            if (normal == null || drawing)
            {
                return;
            }
            var pad = S(8);
            var width = Math.Max(S(120), ClientSize.Width - (2 * pad));
            var line = TextRenderer.MeasureText("Ag", normal).Height + S(2);
            var boldLine = TextRenderer.MeasureText("Ag", bold).Height + S(2);

            var y = pad / 2;
            var lh = Math.Max(line, Wrapped(link, width, 8)) + S(2);
            link.SetBounds(pad, y, width, lh);
            y += lh + S(4);
            // the card
            var inner = width - (2 * pad);
            var cy = pad;
            var iconSize = showCardIcon ? S(32) : 0;
            var tx = pad + iconSize + (iconSize > 0 ? pad : 0);
            var tw = width - tx - pad;
            icon.SetBounds(pad, cy + S(2), iconSize, iconSize);
            var ty = cy;
            var named = fileName.Length > 0;
            file.Visible = named;
            subtitle.Visible = subtitle.Text.Length > 0;
            within.Visible = named && within.Text.Length > 0;
            if (named)
            {
                file.SetBounds(tx, ty, tw, boldLine);
                file.Text = PanelPaint.Middle(fileName, file.Font, tw - S(6));
                ty += boldLine;
                if (subtitle.Text.Length > 0)
                {
                    subtitle.SetBounds(tx, ty, tw, line);
                    ty += line;
                }
                if (within.Text.Length > 0)
                {
                    within.SetBounds(tx, ty, tw, line);
                    ty += line;
                }
                cy = Math.Max(ty, cy + iconSize) + pad;
                var hh = Wrapped(headline, inner, 12);
                headline.SetBounds(pad, cy, inner, hh);
                cy += hh;
            }
            else
            {
                // no file: the heading stands next to the icon
                ty += S(6);
                var hh = Wrapped(headline, tw, 12);
                headline.SetBounds(tx, ty, tw, hh);
                cy = Math.Max(ty + hh, cy + iconSize) + S(6);
            }
            var rh = Wrapped(reason, inner, 24);
            reason.Visible = rh > 0;
            reason.SetBounds(pad, cy, inner, rh);
            cy += rh;
            primary.Visible = showPrimary;
            if (showPrimary)
            {
                cy += pad;
                primary.SetBounds(pad, cy, inner, S(34));
                cy += S(34);
            }
            for (var i = 0; i < secondary.Count; i++)
            {
                secondary[i].Visible = i < shownSecondary;
            }
            if (shownSecondary > 0)
            {
                var small = secondary.Take(shownSecondary).ToList();
                // one row: with text where it fits, else icons with tooltips
                small.ForEach(b => b.Compact = false);
                var compact = small.Sum(b => b.WantedWidth) + (S(6) * (small.Count - 1)) > inner;
                foreach (var b in small)
                {
                    b.Compact = compact;
                    b.Invalidate();
                    tips.SetToolTip(b, compact ? b.Text : "");
                }
                cy = Flow(small, pad, cy + S(6), inner);
            }
            card.SetBounds(pad, y, width, cy + pad);
            y += cy + pad + S(4);

            var nh = Wrapped(notice, width, 24);
            notice.Visible = nh > 0;
            notice.SetBounds(pad, y, width, nh);
            y += nh + S(4);

            var tabHeight = S(28);
            Tabs(pad, y, width, tabHeight);
            y += tabHeight + S(2);
            search.Visible = showSearch;
            clear.Visible = showSearch && search.Text.Length > 0;
            if (showSearch)
            {
                var high = search.PreferredHeight;
                var side = search.Text.Length > 0 ? high + S(4) : 0;
                search.SetBounds(pad, y + S(2), width - side, high);
                clear.SetBounds(pad + width - high, y + S(2), high, high);
                y += high + S(6);
            }

            var bottom = ClientSize.Height - pad;
            foreach (var b in new[] { getOutdated, checkOutSelected, checkInAll, reloadAll })
            {
                b.Visible = bulk.Contains(b);
            }
            if (bulk.Count > 0)
            {
                // measured first, then placed at the bottom
                var height = Flow(bulk, pad, 0, width);
                bottom -= height;
                Flow(bulk, pad, bottom, width);
                bottom -= S(6);
            }
            var listHeight = Math.Max(S(40), bottom - y);
            var none = empty.Text.Length > 0;
            attention.Visible = showList;
            mine.Visible = showList;
            all.Visible = showList;
            empty.Visible = showList && none;
            list.Visible = showList && !none;
            empty.SetBounds(pad, y, width, Math.Min(listHeight, S(48)));
            list.SetBounds(pad, y, width, listHeight);
            list.Fill(list.Rows);
        }

        // three tabs side by side: the longest words that fit the width
        private void Tabs(int x, int y, int width, int height)
        {
            var (n, own, total) = counts;
            var tabs = new[] { attention, mine, all };
            var full = new[] { $"Needs attention ({n})", $"Mine ({own})", $"All ({total})" };
            var choices = new (string[] Texts, int Pad)[]
            {
                (full, 16),
                (new[] { $"Attention ({n})", full[1], full[2] }, 10),
                (new[] { $"Attention {n}", $"Mine {own}", $"All {total}" }, 6),
                (new[] { $"! {n}", $"Mine {own}", $"All {total}" }, 6),
            };
            var gap = S(2);
            var (texts, room) = choices.FirstOrDefault(c => c.Texts.Select((t, i) => tabs[i].WidthOf(t, c.Pad)).Sum() + (2 * gap) <= width);
            if (texts == null)
            {
                (texts, room) = choices[choices.Length - 1];
            }
            var left = x;
            for (var i = 0; i < tabs.Length; i++)
            {
                tabs[i].Text = texts[i];
                tabs[i].AccessibleName = full[i];
                var w = Math.Max(0, Math.Min(tabs[i].WidthOf(texts[i], room), x + width - left));
                tabs[i].SetBounds(left, y, w, height);
                left += w + gap;
            }
        }

        /// <inheritdoc/>
        protected override void OnDpiChangedAfterParent(EventArgs e)
        {
            base.OnDpiChangedAfterParent(e);
            Guard("panel scaling", Restyle);
        }

        /// <inheritdoc/>
        protected override void Dispose(bool disposing)
        {
            if (disposing)
            {
                source.Changed -= Later;
                redraw.Dispose();
                settle.Dispose();
                tips.Dispose();
                list.ContextMenuStrip?.Dispose();
            }
            base.Dispose(disposing);
            if (disposing)
            {
                normal?.Dispose();
                bold?.Dispose();
            }
        }
    }
}
