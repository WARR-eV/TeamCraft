// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using TeamCraft.Cad;
using TeamCraft.Cad.Windows;
using Inv = Inventor;

namespace TeamCraft.InventorAddIn
{
    /// <summary>
    /// The ribbon tab <em>TeamCraft</em> on the zero-document, part, assembly
    /// and drawing ribbons, and the dockable TeamCraft panel. The buttons act
    /// on the active document and follow its state.
    /// </summary>
    internal sealed class InventorUi : IDisposable
    {
        private const string TabId = "TeamCraft.Tab";
        private const string PanelId = "TeamCraft.Panel";
        private const string WindowId = "TeamCraft.Status";
        private static readonly string[] RibbonNames = { "ZeroDoc", "Part", "Assembly", "Drawing" };

        private readonly Inv.Application app;
        private readonly CadSession session;
        private readonly List<Inv.ButtonDefinition> definitions = new List<Inv.ButtonDefinition>();
        private readonly List<Inv.RibbonTab> tabs = new List<Inv.RibbonTab>();
        private readonly Inv.ButtonDefinition checkOut;
        private readonly Inv.ButtonDefinition checkIn;
        private readonly Inv.ButtonDefinition getLatest;
        private readonly Inv.ButtonDefinition show;
        private readonly Inv.ButtonDefinition panelButton;
        private readonly Inv.DockableWindow? window;
        private readonly StatusPanel panel;

        public InventorUi(Inv.Application app, CadSession session, string clientId, bool firstTime)
        {
            this.app = app;
            this.session = session;
            var defs = app.CommandManager.ControlDefinitions;
            checkOut = Button(defs, clientId, "Check out", "TeamCraft.CheckOut", Inv.CommandTypesEnum.kQueryOnlyCmdType,
                "Check out the active file in TeamCraft – TeamCraft asks you to confirm.");
            checkIn = Button(defs, clientId, "Save and check in", "TeamCraft.CheckIn", Inv.CommandTypesEnum.kFileOperationsCmdType,
                "Save the active file, then check it in from the TeamCraft window.");
            getLatest = Button(defs, clientId, "Get latest", "TeamCraft.GetLatest", Inv.CommandTypesEnum.kQueryOnlyCmdType,
                "Get the latest version from TeamCraft; then Inventor offers to load it again.");
            show = Button(defs, clientId, "Show in TeamCraft", "TeamCraft.Show", Inv.CommandTypesEnum.kQueryOnlyCmdType,
                "Show the revision of the active file in TeamCraft.");
            panelButton = Button(defs, clientId, "TeamCraft panel", "TeamCraft.Panel", Inv.CommandTypesEnum.kQueryOnlyCmdType,
                "Show or hide the TeamCraft panel.");

            checkOut.OnExecute += _ => OnActive("check out", p => session.CheckOut(p));
            checkIn.OnExecute += _ => OnActive("check in", p => session.CheckIn(p));
            getLatest.OnExecute += _ => OnActive("get latest", p => session.GetLatest(p));
            show.OnExecute += _ => OnActive("show", p => session.Show(p));
            panelButton.OnExecute += _ => WindowsHost.Guard("panel", TogglePanel);

            foreach (var name in RibbonNames)
            {
                WindowsHost.Guard("ribbon " + name, () => AddTab(app.UserInterfaceManager.Ribbons[name], clientId));
            }

            panel = new StatusPanel(session);
            window = Window(clientId, firstTime);
            session.Changed += UpdateButtons;
            UpdateButtons();
        }

        private Inv.ButtonDefinition Button(Inv.ControlDefinitions defs, string clientId, string label, string id, Inv.CommandTypesEnum type, string tip)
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
            var def = defs.AddButtonDefinition(label, id, type, clientId, tip, tip, Type.Missing, Type.Missing, Inv.ButtonDisplayEnum.kAlwaysDisplayText);
            definitions.Add(def);
            return def;
        }

        private void AddTab(Inv.Ribbon ribbon, string clientId)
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
            Inv.RibbonPanel? panelOfTab = null;
            foreach (Inv.RibbonPanel p in tab.RibbonPanels)
            {
                if (p.InternalName == PanelId)
                {
                    panelOfTab = p;
                    break;
                }
            }
            panelOfTab ??= tab.RibbonPanels.Add("TeamCraft", PanelId, clientId, "", false);
            foreach (var def in new[] { checkOut, checkIn, getLatest, show, panelButton })
            {
                panelOfTab.CommandControls.AddButton(def, true, true, "", false);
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

        private void OnActive(string what, Func<string, bool> action)
        {
            WindowsHost.Guard(what, () =>
            {
                var path = session.Active?.Path;
                if (path != null)
                {
                    action(path);
                }
            });
        }

        private void UpdateButtons()
        {
            WindowsHost.Guard("ribbon state", () =>
            {
                var b = session.ButtonsFor(session.Active?.Path);
                checkOut.Enabled = b.CheckOut;
                checkIn.Enabled = b.CheckIn;
                getLatest.Enabled = b.GetLatest;
                show.Enabled = b.Show;
            });
        }

        public void Dispose()
        {
            session.Changed -= UpdateButtons;
            WindowsHost.Guard("remove window", () => window?.Delete());
            panel.Dispose();
            foreach (var tab in tabs)
            {
                WindowsHost.Guard("remove tab", () =>
                {
                    foreach (Inv.RibbonPanel p in tab.RibbonPanels)
                    {
                        if (p.InternalName == PanelId)
                        {
                            p.Delete();
                            break;
                        }
                    }
                    if (tab.RibbonPanels.Count == 0)
                    {
                        tab.Delete();
                    }
                });
            }
            foreach (var def in definitions)
            {
                WindowsHost.Guard("remove button", def.Delete);
            }
        }
    }
}
