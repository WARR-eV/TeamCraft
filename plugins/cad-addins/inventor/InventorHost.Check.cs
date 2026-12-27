// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Windows.Forms;
using TeamCraft.Cad;
using TeamCraft.Cad.Windows;
using Inv = Inventor;

namespace TeamCraft.InventorAddIn
{
    /// <summary>
    /// What "Check assembly" reads from Inventor. Only reads: no BOM view is
    /// switched on (quantities are counted over the occurrences), nothing is
    /// opened, activated or saved.
    /// </summary>
    internal sealed partial class InventorHost
    {
        /// <summary>The window dialogs of the check belong to.</summary>
        public IWin32Window? CheckOwner => Owner;

        /// <summary>The active document is an assembly. Cheap: asked often.</summary>
        public bool ActiveIsAssembly => app.ActiveDocumentType == Inv.DocumentTypeEnum.kAssemblyDocumentObject;

        /// <summary>A reader of the active assembly, for one check.</summary>
        public IAssemblyReader ReadAssembly() => new AssemblyReader(this);

        private sealed class AssemblyReader : IAssemblyReader
        {
            private readonly InventorHost host;
            private readonly List<string> library;
            private readonly Dictionary<string, AsmComponent> known = new Dictionary<string, AsmComponent>(StringComparer.OrdinalIgnoreCase);
            private readonly Dictionary<string, Inv.AssemblyComponentDefinition> assemblies = new Dictionary<string, Inv.AssemblyComponentDefinition>(StringComparer.OrdinalIgnoreCase);
            private int logged;

            public AssemblyReader(InventorHost host)
            {
                this.host = host;
                library = host.LibraryFolders();
            }

            public AsmComponent? Root()
            {
                AsmComponent? root = null;
                WindowsHost.Guard("check: active assembly", () =>
                {
                    if (host.app.ActiveDocument is Inv.AssemblyDocument doc)
                    {
                        root = Of((Inv.ComponentDefinition)doc.ComponentDefinition, (Inv._Document)doc);
                    }
                });
                return root;
            }

            public IEnumerable<AsmUse?> Occurrences(AsmComponent assembly)
            {
                if (!assemblies.TryGetValue(assembly.Key, out var definition))
                {
                    yield break;
                }
                // the definition's occurrences: the same in every place that uses the file
                foreach (Inv.ComponentOccurrence occurrence in definition.Occurrences)
                {
                    yield return Use(occurrence);
                }
            }

            private AsmUse? Use(Inv.ComponentOccurrence occurrence)
            {
                try
                {
                    if (occurrence.Suppressed)
                    {
                        // nothing of it is loaded, and nothing of it counts
                        return new AsmUse(new AsmComponent("suppressed", "", ""), BomStructure.Normal, true);
                    }
                    var missing = Missing(occurrence);
                    if (missing != null)
                    {
                        return new AsmUse(missing, Structure(occurrence, null));
                    }
                    var definition = occurrence.Definition;
                    var structure = Structure(occurrence, definition);
                    if (definition is Inv.VirtualComponentDefinition virtualOne)
                    {
                        var key = "virtual:" + virtualOne.DisplayName;
                        if (!known.TryGetValue(key, out var v))
                        {
                            known[key] = v = new AsmComponent(key, "", virtualOne.DisplayName) { Virtual = true };
                            v.PartNumber = PartNumber(() => virtualOne.PropertySets, v.Name);
                        }
                        return new AsmUse(v, structure);
                    }
                    return new AsmUse(Of(definition, (Inv._Document)definition.Document), structure);
                }
#pragma warning disable CA1031 // Inventor's errors come as several exception types
                catch (Exception e)
                {
                    // a broken assembly must not fill the log
                    if (logged++ < 20)
                    {
                        Log.Error("check: occurrence", e);
                    }
                    return null;
                }
#pragma warning restore CA1031
            }

            // API help: DocumentDescriptor.ReferenceMissing, ReferencedFileDescriptor
            private AsmComponent? Missing(Inv.ComponentOccurrence occurrence)
            {
                string path;
                try
                {
                    var descriptor = occurrence.ReferencedDocumentDescriptor;
                    if (descriptor == null || !descriptor.ReferenceMissing)
                    {
                        return null;
                    }
                    path = descriptor.ReferencedFileDescriptor.FullFileName;
                }
#pragma warning disable CA1031 // a virtual component has no file reference
                catch (Exception)
                {
                    return null;
                }
#pragma warning restore CA1031
                var key = "missing:" + path;
                if (!known.TryGetValue(key, out var c))
                {
                    known[key] = c = new AsmComponent(key, path, CadSession.FileName(path)) { Missing = true };
                }
                return c;
            }

            private AsmComponent Of(Inv.ComponentDefinition definition, Inv._Document doc)
            {
                var key = doc.FullDocumentName;
                var path = doc.FullFileName;
                if (string.IsNullOrEmpty(path))
                {
                    key = "unsaved:" + doc.DisplayName;
                    path = "";
                }
                if (known.TryGetValue(key, out var c))
                {
                    return c;
                }
                c = new AsmComponent(key, path, path.Length > 0 ? CadSession.FileName(path) : doc.DisplayName)
                {
                    Library = (path.Length > 0 && SaveOrder.IsUnder(path, library)) || IsContent(doc),
                };
                c.PartNumber = PartNumber(() => doc.PropertySets, c.Name);
                if (definition is Inv.AssemblyComponentDefinition assembly)
                {
                    c.Assembly = true;
                    assemblies[key] = assembly;
                }
                known[key] = c;
                return c;
            }

            private static string? PartNumber(Func<Inv.PropertySets> sets, string name)
            {
                string? number = null;
                WindowsHost.Guard("check: part number of " + name, () =>
                    number = sets()["Design Tracking Properties"]["Part Number"].Value as string ?? "");
                return number;
            }

            // the occurrence's override, else what its component says
            private static BomStructure Structure(Inv.ComponentOccurrence occurrence, Inv.ComponentDefinition? definition)
            {
                var structure = Inv.BOMStructureEnum.kDefaultBOMStructure;
                WindowsHost.Guard("check: BOM structure", () =>
                {
                    structure = occurrence.BOMStructure;
                    if (structure == Inv.BOMStructureEnum.kDefaultBOMStructure && definition != null)
                    {
                        structure = definition.BOMStructure;
                    }
                });
                return structure switch
                {
                    Inv.BOMStructureEnum.kPhantomBOMStructure => BomStructure.Phantom,
                    Inv.BOMStructureEnum.kReferenceBOMStructure => BomStructure.Reference,
                    Inv.BOMStructureEnum.kPurchasedBOMStructure => BomStructure.Purchased,
                    Inv.BOMStructureEnum.kInseparableBOMStructure => BomStructure.Inseparable,
                    _ => BomStructure.Normal,
                };
            }
        }
    }
}
