// SPDX-License-Identifier: MPL-2.0
using System;
using TeamCraft.Cad;
using TeamCraft.Cad.Windows;

namespace TeamCraft.InventorAddIn
{
    /// <summary>The button "Check assembly": problems and parts list of the active assembly.</summary>
    internal sealed class CheckAssemblyFeature : IRibbonFeature
    {
        private readonly InventorHost host;
        private readonly CadSession session;

        public CheckAssemblyFeature(InventorHost host, CadSession session)
        {
            this.host = host;
            this.session = session;
        }

        public string Id => "check_assembly";

        public string Label => "Check assembly";

        public string Tip => "Lists what will cause trouble at check-in, and the parts with their quantities. Changes nothing.";

        public string Icon => "action-check-assembly";

        public string? WhyNot()
        {
            try
            {
                return host.ActiveIsAssembly ? null : "Open an assembly first.";
            }
#pragma warning disable CA1031 // Inventor's errors come as several exception types
            catch (Exception e)
            {
                Log.Write($"check assembly: {e.GetType().Name}: {e.Message}");
                return "Open an assembly first.";
            }
#pragma warning restore CA1031
        }

        public void Run()
        {
            try
            {
                var reader = host.ReadAssembly();
                using var walk = new AssemblyWalk(reader);
                if (walk.Root == null)
                {
                    return;
                }
                var run = new CheckRun(walk, Status, Note());
                var open = CheckDialog.Run(host.CheckOwner, walk.Root.Name, run.Step, () => walk.Components.Count, () =>
                {
                    if (walk.Error != null)
                    {
                        Log.Error("check assembly, reading", walk.Error);
                    }
                    return run.Judge();
                });
                if (open != null && !host.OpenDocument(open, null, null))
                {
                    Log.Write($"check assembly: not opened: {open}");
                }
            }
#pragma warning disable CA1031 // never into Inventor
            catch (Exception e)
            {
                Log.Error("check assembly", e);
            }
#pragma warning restore CA1031
        }

        private FileStatus Status(string path)
        {
            var doc = session.Find(path);
            return doc == null ? default : new FileStatus(doc.State, doc.Changed, doc.OldInCad);
        }

        // what the check cannot know right now
        private string Note()
        {
            if (session.Link != LinkState.Connected || !session.SignedIn)
            {
                return "TeamCraft is not connected: check-outs and versions are unknown.";
            }
            return session.ServerReachable ? "" : "No connection to the server: states are what this computer knows.";
        }
    }
}
