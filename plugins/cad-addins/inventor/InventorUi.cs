// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Linq;
using TeamCraft.Cad;
using TeamCraft.Cad.Windows;
using Inv = Inventor;
using Forms = System.Windows.Forms;

namespace TeamCraft.InventorAddIn
{
    /// <summary>
    /// The ribbon tab <em>TeamCraft</em> on the zero-document, part, assembly
    /// and drawing ribbons, and the dockable TeamCraft panel. The buttons of
    /// <em>This file</em> act on the active document and follow its state.
    /// </summary>
    internal sealed class InventorUi : IDisposable
    {
        private const string TabId = "TeamCraft.Tab";
        private const string FileGroupId = "TeamCraft.Group.File";
        private const string AllGroupId = "TeamCraft.Group.All";
        private const string ViewGroupId = "TeamCraft.Group.View";
        private const string ModelGroupId = "TeamCraft.Group.Model";
        // "TeamCraft.Panel" is the one group of the first draft, still removed on unload
        private static readonly string[] GroupIds = { FileGroupId, AllGroupId, ModelGroupId, ViewGroupId, "TeamCraft.Panel" };
        private const string WindowId = "TeamCraft.Status";
        // drawn in code (IconPictures.Sliders): the icon set has none for it
        private const string OptionsIcon = "options";
        private static readonly string[] RibbonNames = { "ZeroDoc", "Part", "Assembly", "Drawing" };

        private readonly Inv.Application app;
        private readonly CadSession session;
        private readonly RibbonActions actions;
        private readonly IReadOnlyList<IRibbonFeature> features;
        private readonly List<Button> buttons = new List<Button>();
        private readonly List<Inv.RibbonTab> tabs = new List<Inv.RibbonTab>();
        private readonly Inv.DockableWindow? window;
        private readonly StatusPanel panel;
        // Inventor is closing: deleting then may fail, which is not worth a line in the log
        private bool quitting;
        private double dpi = 96;
        // session.Changed comes often; the ribbon is brought up to date once, shortly after
        private readonly Forms.Timer refresh = new Forms.Timer { Interval = 100 };
        // held so that the event stays connected
        private Inv.ApplicationEvents? options;
        private string theme;

        public InventorUi(Inv.Application app, CadSession session, InventorHost host, string clientId, bool firstTime)
        {
            this.app = app;
            this.session = session;
            actions = new RibbonActions(session);
            theme = ThemeFolder();
            DialogStyle.PreferDark = theme == "dark";
            WindowsHost.Guard("screen dpi", () =>
            {
                using var screen = Graphics.FromHwnd(new IntPtr(app.MainFrameHWND));
                dpi = screen.DpiX;
            });

            const Inv.CommandTypesEnum query = Inv.CommandTypesEnum.kQueryOnlyCmdType;
            var defs = app.CommandManager.ControlDefinitions;

            var checkOut = Add(defs, clientId, "Check out", "TeamCraft.CheckOut", query, "action-check-out",
                "Check out the active file, so that you can change it. TeamCraft asks you to confirm.",
                () => OnActive(p => session.CheckOut(p)), () => FileState("check_out", b => b.CheckOut));
            var checkIn = Add(defs, clientId, "Save and check in", "TeamCraft.CheckIn", Inv.CommandTypesEnum.kFileOperationsCmdType, "action-check-in",
                "Save the active file, then check it in from the TeamCraft window.",
                () => OnActive(p => session.CheckIn(p)), () => FileState("check_in", b => b.CheckIn));
            var getLatest = Add(defs, clientId, "Get latest", "TeamCraft.GetLatest", query, "action-get-latest",
                "Get the latest version of the active file from TeamCraft; then Inventor offers to load it again.",
                () => OnActive(p => session.GetLatest(p)), () => FileState("get_latest", b => b.GetLatest));
            var show = Add(defs, clientId, "Show in TeamCraft", "TeamCraft.Show", query, "action-show",
                "Show the revision of the active file in the TeamCraft window.",
                () => OnActive(p => session.Show(p)), () => FileState("show", b => b.Show));
            var newItem = Add(defs, clientId, "New item", "TeamCraft.NewItem", query, "action-new-item",
                "Add the active file to TeamCraft as a new item. TeamCraft asks you for the details.",
                () => OnActive(p => actions.NewItem(p)), () => Offered(RibbonActions.NewItemFromFile, () => FileState("new_item", b => b.NewItem)));

            var checkOutMany = Add(defs, clientId, "Check out several", "TeamCraft.CheckOutMany", query, "action-check-out",
                "Check out several of the files open in Inventor: pick them from a list, then confirm in TeamCraft.",
                () => actions.CheckOutSeveral(new Owner(new IntPtr(app.MainFrameHWND))), () => Offered(RibbonActions.CheckOutMany, () => actions.AnyToCheckOut ? null : "No open file can be checked out."));
            var checkInAll = Add(defs, clientId, "Check in all my files", "TeamCraft.CheckInAll", query, "action-check-in",
                "Everything you have checked out, also files that are not open in Inventor. Check-outs without changes are released. TeamCraft shows the list before anything is checked in.",
                () => actions.CheckInAll(), () => Offered(RibbonActions.CheckInAllOpen, () => actions.AnyMine ? null : "You have no open file checked out."));
            var getOutdated = Add(defs, clientId, "Get outdated", "TeamCraft.GetOutdated", query, "action-get-all-outdated",
                "Get the newer versions of the files open in Inventor. TeamCraft lists them first; changed files are left alone.",
                () => actions.GetOutdated(), () => Offered(RibbonActions.GetOutdatedOpen, () => actions.AnyOutdated ? null : "No open file is outdated."));

            var panelButton = Add(defs, clientId, "Panel", "TeamCraft.Panel", query, "action-panel",
                "Show or hide the TeamCraft panel.", TogglePanel, () => null);
            var optionsButton = Add(defs, clientId, "Options", "TeamCraft.Options", query, OptionsIcon,
                "Settings of the TeamCraft add-in.", ShowOptions, () => null);

            var model = new List<Button>();
            features = RibbonFeatures.All(app, session, host);
            foreach (var feature in features)
            {
                // each on its own: one that fails does not take the others along
                WindowsHost.Guard("model button", () => model.Add(AddFeature(defs, clientId, feature)));
            }

            var groups = new List<Group>
            {
                new Group(FileGroupId, "This file", new[] { checkOut, checkIn, getLatest }, new[] { show, newItem }),
                new Group(AllGroupId, "Several files", new[] { checkInAll }, new[] { checkOutMany, getOutdated }),
            };
            if (model.Count > 0)
            {
                // up to three large, more of them small
                var few = model.Count <= 3;
                groups.Add(new Group(ModelGroupId, "Model", few ? model.ToArray() : new Button[0], few ? new Button[0] : model.ToArray()));
            }
            groups.Add(new Group(ViewGroupId, "View", new Button[0], new[] { panelButton, optionsButton }));
            foreach (var name in RibbonNames)
            {
                WindowsHost.Guard("ribbon " + name, () => AddTab(app.UserInterfaceManager.Ribbons[name], clientId, groups));
            }

            panel = new StatusPanel(session) { Dark = theme == "dark", Picker = new InventorModelPicker(app) };
            window = Window(clientId, firstTime);
            refresh.Tick += (_, _) =>
            {
                refresh.Stop();
                UpdateButtons();
            };
            // the theme is an application option (API help: ApplicationEvents.OnApplicationOptionChange)
            WindowsHost.Guard("theme events", () =>
            {
                var events = app.ApplicationEvents;
                events.OnApplicationOptionChange += OptionChanged;
                // API help: ApplicationEvents.OnQuit – Inventor is being shut down
                events.OnQuit += Quitting;
                options = events;
            });
            session.Changed += Changed;
            UpdateButtons();
        }

        private Button Add(Inv.ControlDefinitions defs, string clientId, string label, string id, Inv.CommandTypesEnum type,
            string icon, string tip, Action run, Func<string?> why)
        {
            // left over from an add-in that was not unloaded cleanly
            WindowsHost.Guard("old button " + id, () =>
            {
                foreach (Inv.ControlDefinition d in defs)
                {
                    if (d.InternalName == id)
                    {
                        d.Delete();
                        break;
                    }
                }
            });
            object small = Type.Missing;
            object large = Type.Missing;
            WindowsHost.Guard("icons " + id, () =>
            {
                small = Picture(icon, 16) ?? Type.Missing;
                large = Picture(icon, 32) ?? Type.Missing;
            });
            var def = defs.AddButtonDefinition(label, id, type, clientId, tip, tip, small, large, Inv.ButtonDisplayEnum.kDisplayTextInLearningMode);
            var button = new Button(def, icon, tip, why);
            buttons.Add(button);
            def.OnExecute += _ => WindowsHost.Guard(label, run);
            return button;
        }

        private Button AddFeature(Inv.ControlDefinitions defs, string clientId, IRibbonFeature feature)
        {
            var id = feature.Id;
            var failed = false;
            // WhyNot runs at every change: a failing one is logged once
            string? Why()
            {
                try
                {
                    return feature.WhyNot();
                }
#pragma warning disable CA1031 // one feature must not stop the ribbon
                catch (Exception e)
                {
                    if (!failed)
                    {
                        failed = true;
                        Log.Error("feature " + id, e);
                    }
                    return "This does not work right now – see the add-in's log.";
                }
#pragma warning restore CA1031
            }
            // the icon set names its files action-…
            var icon = feature.Icon.StartsWith("action-", StringComparison.Ordinal) ? feature.Icon : "action-" + feature.Icon;
            return Add(defs, clientId, feature.Label, "TeamCraft.Feature." + id, Inv.CommandTypesEnum.kQueryOnlyCmdType,
                icon, feature.Tip, feature.Run, Why);
        }

        // API help: ControlDefinitions.AddButtonDefinition – StandardIcon 16 px, LargeIcon 32 px
        private object? Picture(string icon, int basePixels)
        {
            var size = IconPictures.Size(basePixels, dpi);
            return icon == OptionsIcon ? IconPictures.Sliders(theme, size) : IconPictures.Picture(theme, icon, size);
        }

        // API help: Application.ThemeManager, ThemeManager.ActiveTheme, Theme.Name
        private string ThemeFolder()
        {
            var folder = "light";
            WindowsHost.Guard("theme", () => folder = IconPictures.Folder(app.ThemeManager.ActiveTheme.Name));
            return folder;
        }

        private void Quitting(Inv.EventTimingEnum when, Inv.NameValueMap context, out Inv.HandlingCodeEnum handling)
        {
            handling = Inv.HandlingCodeEnum.kEventNotHandled;
            // the help promises kBefore only; an aborted quit must not count
            quitting = when != Inv.EventTimingEnum.kAbort;
        }

        private void OptionChanged(Inv.EventTimingEnum when, Inv.NameValueMap context, out Inv.HandlingCodeEnum handling)
        {
            handling = Inv.HandlingCodeEnum.kEventNotHandled;
            if (when != Inv.EventTimingEnum.kAfter)
            {
                return;
            }
            WindowsHost.Guard("theme change", () =>
            {
                var now = ThemeFolder();
                if (now == theme)
                {
                    return;
                }
                theme = now;
                DialogStyle.PreferDark = theme == "dark";
                panel.Dark = theme == "dark";
                // API help: ButtonDefinition.StandardIcon, ButtonDefinition.LargeIcon (get/set)
                foreach (var b in buttons)
                {
                    WindowsHost.Guard("new icons", () =>
                    {
                        dynamic def = b.Definition;
                        dynamic? small = Picture(b.Icon, 16);
                        dynamic? large = Picture(b.Icon, 32);
                        if (small != null && large != null)
                        {
                            def.StandardIcon = small;
                            def.LargeIcon = large;
                        }
                    });
                }
            });
        }

        private void AddTab(Inv.Ribbon ribbon, string clientId, IReadOnlyList<Group> groups)
        {
            Inv.RibbonTab? tab = null;
            foreach (Inv.RibbonTab t in ribbon.RibbonTabs)
            {
                if (t.InternalName == TabId)
                {
                    tab = t;
                    break;
                }
            }
            tab ??= ribbon.RibbonTabs.Add("TeamCraft", TabId, clientId, "", false, false);
            tabs.Add(tab);
            RemoveGroups(tab);
            foreach (var group in groups)
            {
                var added = tab.RibbonPanels.Add(group.Title, group.Id, clientId, "", false);
                foreach (var b in group.Large)
                {
                    added.CommandControls.AddButton(b.Definition, true, true, "", false);
                }
                foreach (var b in group.Small)
                {
                    added.CommandControls.AddButton(b.Definition, false, true, "", false);
                }
            }
        }

        private static void RemoveGroups(Inv.RibbonTab tab)
        {
            var old = new List<Inv.RibbonPanel>();
            foreach (Inv.RibbonPanel p in tab.RibbonPanels)
            {
                if (GroupIds.Contains(p.InternalName))
                {
                    old.Add(p);
                }
            }
            foreach (var p in old)
            {
                p.Delete();
            }
        }

        private Inv.DockableWindow? Window(string clientId, bool firstTime)
        {
            Inv.DockableWindow? w = null;
            WindowsHost.Guard("panel window", () =>
            {
                var windows = app.UserInterfaceManager.DockableWindows;
                foreach (Inv.DockableWindow existing in windows)
                {
                    if (existing.InternalName == WindowId)
                    {
                        w = existing;
                        break;
                    }
                }
                w ??= windows.Add(clientId, WindowId, "TeamCraft");
                // the panel by its window handle (API help: DockableWindow.AddChild)
                w.AddChild(panel.Handle);
                w.ShowTitleBar = true;
                if (firstTime)
                {
                    w.DockingState = Inv.DockingStateEnum.kDockRight;
                }
                w.Visible = true;
            });
            return w;
        }

        private void TogglePanel()
        {
            if (window != null)
            {
                window.Visible = !window.Visible;
            }
        }

        private void ShowOptions()
        {
            using var dialog = new OptionsDialog(session);
            dialog.ShowDialog(new Owner(new IntPtr(app.MainFrameHWND)));
        }

        private void OnActive(Func<string, bool> action)
        {
            var path = session.Active?.Path;
            if (path != null)
            {
                action(path);
            }
        }

        // why a button of the active file is gray, null when it is not
        private string? FileState(string action, Func<Buttons, bool> allowed)
        {
            var doc = session.Active;
            return RibbonText.Why(action, session.Link, doc, allowed(session.ButtonsFor(doc?.Path)));
        }

        private string? Offered(string capability, Func<string?> why) =>
            RibbonText.NoLink(session.Link)
            ?? (actions.Offers(capability) ? why() : "This TeamCraft app cannot do this yet – update TeamCraft.");

        private void Changed()
        {
            if (!refresh.Enabled)
            {
                refresh.Start();
            }
        }

        // only what changed goes to Inventor: every property set is a COM call that redraws
        private void UpdateButtons()
        {
            foreach (var b in buttons)
            {
                WindowsHost.Guard("ribbon state", () =>
                {
                    var why = b.Why();
                    var enabled = why == null;
                    var tip = RibbonText.Tip(b.Tip, why);
                    if (enabled != b.Enabled)
                    {
                        b.Definition.Enabled = enabled;
                        b.Enabled = enabled;
                    }
                    if (tip != b.ShownTip)
                    {
                        b.Definition.ToolTipText = tip;
                        b.ShownTip = tip;
                    }
                });
            }
        }

        public void Dispose()
        {
            session.Changed -= Changed;
            refresh.Dispose();
            // before the session goes (AddInServer): features may still use it
            foreach (var feature in features)
            {
                WindowsHost.Guard("feature off " + feature.Id, () => (feature as IDisposable)?.Dispose());
            }
            WindowsHost.Guard("theme events off", () =>
            {
                if (options != null)
                {
                    options.OnApplicationOptionChange -= OptionChanged;
                    options.OnQuit -= Quitting;
                }
            });
            // Always try: a quit the user cancels can still have announced itself
            // (OnQuit), and the add-in may be unloaded later
            Remove("remove window", () => window?.Delete());
            panel.Dispose();
            foreach (var tab in tabs)
            {
                Remove("remove tab", () =>
                {
                    RemoveGroups(tab);
                    if (tab.RibbonPanels.Count == 0)
                    {
                        tab.Delete();
                    }
                });
            }
            foreach (var b in buttons)
            {
                Remove("remove button", b.Definition.Delete);
            }
        }

        // while Inventor closes, deleting its window and buttons fails (E_FAIL)
        private void Remove(string what, Action delete)
        {
            if (!quitting)
            {
                WindowsHost.Guard(what, delete);
                return;
            }
            try
            {
                delete();
            }
#pragma warning disable CA1031 // nothing may escape into Inventor
            catch (Exception)
            {
                // expected while quitting
            }
#pragma warning restore CA1031
        }

        private sealed class Owner : Forms.IWin32Window
        {
            public Owner(IntPtr handle) => Handle = handle;

            public IntPtr Handle { get; }
        }

        private sealed class Button
        {
            public Button(Inv.ButtonDefinition definition, string icon, string tip, Func<string?> why)
            {
                Definition = definition;
                Icon = icon;
                Tip = tip;
                ShownTip = tip;
                Why = why;
            }

            public Inv.ButtonDefinition Definition { get; }

            public string Icon { get; }

            public string Tip { get; }

            public Func<string?> Why { get; }

            // what Inventor has now
            public bool Enabled { get; set; } = true;

            public string ShownTip { get; set; }
        }

        private sealed class Group
        {
            public Group(string id, string title, Button[] large, Button[] small)
            {
                Id = id;
                Title = title;
                Large = large;
                Small = small;
            }

            public string Id { get; }

            public string Title { get; }

            public Button[] Large { get; }

            public Button[] Small { get; }
        }
    }
}
