// SPDX-License-Identifier: MPL-2.0
using System;
using System.Runtime.InteropServices;
using TeamCraft.Cad;
using TeamCraft.Cad.Windows;
using Inv = Inventor;

namespace TeamCraft.InventorAddIn
{
    /// <summary>
    /// The add-in Inventor loads (TeamCraft.Inventor.addin, ClassId = this
    /// class's GUID). It only wires Inventor to the CAD-independent session:
    /// events in, ribbon and panel out. Nothing here may throw into Inventor.
    /// </summary>
    [Guid(ClassId)]
    [ComVisible(true)]
    public sealed class AddInServer : Inv.ApplicationAddInServer
    {
        /// <summary>The add-in's class id, also its client id for ribbon and window.</summary>
        public const string ClassId = "5D6CCB27-91C7-48A0-829E-703DE015A3E8";

        /// <summary>The client id in braces, as Inventor's UI calls want it.</summary>
        public const string ClientId = "{" + ClassId + "}";

        private Inv.Application? app;
        private InventorHost? host;
        private CadSession? session;
        private DocumentEvents? events;
        private InventorUi? ui;

        /// <summary>The add-in's version (<c>addin_version</c> in <c>hello</c>).</summary>
        public static string Version => typeof(AddInServer).Assembly.GetName().Version?.ToString(3) ?? "0.0.0";

        /// <inheritdoc/>
        public object? Automation => null;

        /// <inheritdoc/>
        public void Activate(Inv.ApplicationAddInSite addInSiteObject, bool firstTime)
        {
            WindowsHost.Guard("activate", () =>
            {
                app = addInSiteObject.Application;
                var version = app.SoftwareVersion.DisplayVersion;
                Log.Write($"TeamCraft add-in {Version} in Inventor {version} (first time: {firstTime})");
                host = new InventorHost(app);
                var place = new PlaceChannel(new PipeTransport(), host, host);
                session = new CadSession(host, place, "inventor", version, Version);
                place.Attach(session);
                host.Loaded = session.Loaded;
                events = new DocumentEvents(app, session, host);
                ui = new InventorUi(app, session, host, ClientId, firstTime);
                events.SyncAll();
                session.Start();
            });
        }

        /// <inheritdoc/>
        public void Deactivate()
        {
            WindowsHost.Guard("deactivate", () =>
            {
                Log.Write("TeamCraft add-in unloaded");
                events?.Dispose();
                ui?.Dispose();
                session?.Dispose();
                host?.Dispose();
            });
            events = null;
            ui = null;
            session = null;
            host = null;
            app = null;
            GC.Collect();
            GC.WaitForPendingFinalizers();
        }

        /// <inheritdoc/>
        public void ExecuteCommand(int commandID)
        {
            // no commands by number: the ribbon buttons have their own handlers
        }
    }
}
