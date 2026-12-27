// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Linq;
using TeamCraft.Cad;
using TeamCraft.Cad.Windows;

namespace TeamCraft.InventorAddIn
{
    /// <summary>"Update properties": item number, revision, name and project from TeamCraft into the iProperties.</summary>
    internal sealed class PropertyUpdateFeature : IRibbonFeature
    {
        private readonly InventorHost host;
        private readonly CadSession session;

        public PropertyUpdateFeature(InventorHost host, CadSession session)
        {
            this.host = host;
            this.session = session;
        }

        public string Id => "update_properties";

        public string Label => "Update properties";

        public string Tip => "Writes item number, revision, name and project from TeamCraft into the iProperties of files you checked out. You see every change first.";

        public string Icon => "update-properties";

        public string? WhyNot() => RibbonText.NoLink(session.Link)
            ?? (session.Active?.State?.Managed == true || session.Documents.Any(d => d.State?.Managed == true)
                ? null
                : "No TeamCraft file is open.");

        public void Run() => WindowsHost.Guard("update properties", () =>
        {
            try
            {
                PropertyUpdateDialog.Show(host.PropertyDialogOwner, session.Active?.State?.Managed == true, Scan, Write);
            }
            finally
            {
                // a document held on to could keep a later reload from unloading it
                ((IPropertyDocuments)host).Forget();
            }
        });

        // one step per document, so that the dialog stays responsive
        private IReadOnlyList<Func<PropertyPlan?>> Scan(bool all)
        {
            IPropertyDocuments documents = host;
            documents.Forget();
            var open = session.Documents;
            var shared = PropertyRules.SharedItems(open.Select(d => new KeyValuePair<string, DocState?>(d.Path, d.State)));
            var wanted = all ? open : open.Where(d => d.Path == session.Active?.Path).ToList();
            return wanted.Where(d => d.State?.Managed == true)
                .Select(d => (Func<PropertyPlan?>)(() => PropertyRules.Plan(d.Path, d.State, d.OldInCad, documents.Read(d.Path), shared)))
                .ToList();
        }

        // with the state of now, not of the time the list was made
        private string? Write(string path, IReadOnlyList<PropertyRow> ticked)
        {
            try
            {
                // the documents as found by the scan: a closed one fails below
                IPropertyDocuments documents = host;
                var now = session.Link == LinkState.Connected ? session.Find(path) : null;
                if (now == null)
                {
                    return "Not connected to TeamCraft, or the file was closed.";
                }
                var shared = PropertyRules.SharedItems(session.Documents.Select(d => new KeyValuePair<string, DocState?>(d.Path, d.State)));
                var plan = PropertyRules.Plan(path, now.State, now.OldInCad, documents.Read(path), shared);
                var rows = PropertyRules.StillValid(ticked, plan, out var why);
                if (rows.Count > 0)
                {
                    documents.Write(path, rows);
                }
                return why;
            }
#pragma warning disable CA1031 // Inventor's errors come as several exception types
            catch (Exception e)
            {
                Log.Error("write properties of " + path, e);
                return PropertyRules.Failed(e);
            }
#pragma warning restore CA1031
        }
    }
}
