// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows.Forms;
using TeamCraft.Cad;
using TeamCraft.Cad.Windows;
using Inv = Inventor;

namespace TeamCraft.InventorAddIn
{
    /// <summary>The iProperties of the open documents, for "Update properties".</summary>
    internal sealed partial class InventorHost : IPropertyDocuments
    {
        private const string Tracking = "Design Tracking Properties";
        private const string Summary = "Inventor Summary Information";

        private static readonly (PropertyField Field, string Set, string Name)[] Properties =
        {
            (PropertyField.PartNumber, Tracking, "Part Number"),
            (PropertyField.Revision, Summary, "Revision Number"),
            (PropertyField.Description, Tracking, "Description"),
            (PropertyField.Title, Summary, "Title"),
            (PropertyField.Project, Tracking, "Project"),
        };

        private Dictionary<string, List<Inv._Document>>? propertyFiles;
        private List<string>? propertyLibraries;

        /// <summary>The window the dialog belongs to.</summary>
        public IWin32Window? PropertyDialogOwner => Owner;

        void IPropertyDocuments.Refresh()
        {
            propertyFiles = null;
            propertyLibraries = null;
        }

        PropertyRead IPropertyDocuments.Read(string path)
        {
            try
            {
                var doc = PropertyDocument(path, out var why);
                if (doc == null)
                {
                    return PropertyRead.LeftOut(why!);
                }
                var values = new Dictionary<PropertyField, string>();
                foreach (var p in Properties)
                {
                    values[p.Field] = doc.PropertySets[p.Set][p.Name].Value?.ToString() ?? "";
                }
                return new PropertyRead(values);
            }
#pragma warning disable CA1031 // Inventor's errors come as several exception types
            catch (Exception e)
            {
                Log.Error("properties of " + path, e);
                return PropertyRead.LeftOut("Inventor could not read its properties.");
            }
#pragma warning restore CA1031
        }

        void IPropertyDocuments.Write(string path, IReadOnlyList<PropertyRow> rows)
        {
            var doc = PropertyDocument(path, out var why) ?? throw new InvalidOperationException(why);
            // API help: TransactionManager.StartTransaction(document, DisplayName)
            var step = app.TransactionManager.StartTransaction(doc, "Update properties from TeamCraft");
            try
            {
                foreach (var row in rows)
                {
                    var p = Properties.First(x => x.Field == row.Field);
                    doc.PropertySets[p.Set][p.Name].Value = row.New;
                }
                step.End();
            }
            catch
            {
                WindowsHost.Guard("undo properties of " + path, step.Abort);
                throw;
            }
        }

        // the document of a file, if its properties are simple enough to write
        private Inv._Document? PropertyDocument(string path, out string? why)
        {
            why = null;
            propertyFiles ??= OpenFiles();
            propertyLibraries ??= LibraryFolders();
            if (!propertyFiles.TryGetValue(path, out var docs))
            {
                why = "It is not open any more.";
                return null;
            }
            var doc = docs[0];
            if (SaveOrder.IsUnder(path, propertyLibraries) || IsContent(doc))
            {
                why = "Library or Content Center part.";
            }
            else if (docs.Count > 1)
            {
                why = "Several model states of it are open.";
            }
            else if (doc is Inv.PartDocument part)
            {
                var def = part.ComponentDefinition;
                why = def.IsiPartFactory || def.IsiPartMember ? "iPart: edit its table."
                    : def.ModelStates.Count > 1 || (def.IsModelStateMember && doc.FullDocumentName.Contains('<')) ? "It has several model states."
                    : null;
            }
            else if (doc is Inv.AssemblyDocument assembly)
            {
                var def = assembly.ComponentDefinition;
                why = def.IsiAssemblyFactory || def.IsiAssemblyMember ? "iAssembly: edit its table."
                    : def.ModelStates.Count > 1 || (def.IsModelStateMember && doc.FullDocumentName.Contains('<')) ? "It has several model states."
                    : null;
            }
            return why == null ? doc : null;
        }
    }
}
