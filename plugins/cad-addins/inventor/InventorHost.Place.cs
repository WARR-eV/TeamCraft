// SPDX-License-Identifier: MPL-2.0
using System;
using System.Linq;
using System.Runtime.InteropServices;
using System.Windows.Forms;
using TeamCraft.Cad;
using TeamCraft.Cad.Windows;
using Inv = Inventor;

namespace TeamCraft.InventorAddIn
{
    /// <summary>Placing a file into the assembly being edited (<c>place</c>).</summary>
    internal sealed partial class InventorHost : IPlaceHost
    {
        private const string PlaceCommand = "AssemblyPlaceComponentCmd";

        /// <inheritdoc/>
        public string? ActiveAssembly
        {
            get
            {
                try
                {
                    var path = (app.ActiveEditDocument as Inv.AssemblyDocument)?.FullFileName;
                    return string.IsNullOrEmpty(path) ? null : path;
                }
#pragma warning disable CA1031 // no document, or Inventor is busy
                catch (Exception e)
                {
                    Log.Write($"active assembly: {e.GetType().Name}: {e.Message}");
                    return null;
                }
#pragma warning restore CA1031
            }
        }

        /// <inheritdoc/>
        public bool Busy
        {
            get
            {
                try
                {
                    // a modal dialog disables the main window
                    if (!IsWindowEnabled(new IntPtr(app.MainFrameHWND)))
                    {
                        Log.Write("place: a dialog is open");
                        return true;
                    }
                    // API help, CommandManager.ActiveCommand: the one running; the select tool is idle
                    var command = app.CommandManager.ActiveCommand;
                    var idle = string.IsNullOrEmpty(command) || command.StartsWith("AppSelect", StringComparison.Ordinal);
                    if (!idle)
                    {
                        Log.Write($"place: command {command} is running");
                    }
                    return !idle;
                }
#pragma warning disable CA1031 // not answering: busy
                catch (Exception e)
                {
                    Log.Write($"place, busy: {e.GetType().Name}: {e.Message}");
                    return true;
                }
#pragma warning restore CA1031
            }
        }

        /// <summary>
        /// Looks into the assembly's references. One that is not in memory is
        /// opened without a window and closed again without saving. When that
        /// fails, Inventor's own check at placing remains.
        /// </summary>
        public bool Contains(string file, string assembly)
        {
            if (!file.EndsWith(".iam", StringComparison.OrdinalIgnoreCase))
            {
                return false;
            }
            var found = false;
            WindowsHost.Guard("references of " + file, () =>
            {
                var doc = Find(file);
                var opened = doc == null;
                if (opened)
                {
                    doc = (Inv._Document)app.Documents.Open(file, false);
                }
                try
                {
                    found = Used(doc!).Any(used => PlaceRules.SamePath(used, assembly));
                }
                finally
                {
                    if (opened)
                    {
                        doc!.Close(true);
                    }
                }
            });
            return found;
        }

        /// <summary>
        /// Inventor's own Place command, which takes the file name from the
        /// private event queue instead of showing its dialog (API help,
        /// CommandManager.PostPrivateEvent). Without it: at the origin, after
        /// a question, in one transaction.
        /// </summary>
        public Inserted Insert(string file, string assembly)
        {
            try
            {
                var command = app.CommandManager.ControlDefinitions[PlaceCommand];
                if (command.Enabled)
                {
                    app.CommandManager.ClearPrivateEvents();
                    app.CommandManager.PostPrivateEvent(Inv.PrivateEventTypeEnum.kFileNameEvent, file);
                    command.Execute2(false);
                    return Inserted.Picking;
                }
                Log.Write($"place: {PlaceCommand} is disabled");
            }
#pragma warning disable CA1031 // an Inventor without this command: placed at the origin below
            catch (Exception e)
            {
                Log.Write($"place with {PlaceCommand}: {e.GetType().Name}: {e.Message}");
                WindowsHost.Guard("clear private events", () => app.CommandManager.ClearPrivateEvents());
            }
#pragma warning restore CA1031
            return InsertAtOrigin(file, assembly);
        }

        private Inserted InsertAtOrigin(string file, string assembly)
        {
            var question = $"Place {System.IO.Path.GetFileName(file)} at the origin of {System.IO.Path.GetFileName(assembly)}?";
            if (MessageBox.Show(Owner, question, "TeamCraft", MessageBoxButtons.OKCancel, MessageBoxIcon.Question) != DialogResult.OK)
            {
                return Inserted.Declined;
            }
            Inv.Transaction? transaction = null;
            try
            {
                if (!(app.ActiveEditDocument is Inv.AssemblyDocument doc) || !PlaceRules.SamePath(doc.FullFileName, assembly))
                {
                    return Inserted.Failed;
                }
                transaction = app.TransactionManager.StartTransaction((Inv._Document)doc, "Place from TeamCraft");
                doc.ComponentDefinition.Occurrences.Add(file, app.TransientGeometry.CreateMatrix());
                transaction.End();
                return Inserted.AtOrigin;
            }
#pragma warning disable CA1031 // Inventor refuses: nothing stays
            catch (Exception e)
            {
                Log.Error("place " + file, e);
                WindowsHost.Guard("place, undo", () => transaction?.Abort());
                return Inserted.Failed;
            }
#pragma warning restore CA1031
        }

        [DllImport("user32.dll")]
        [DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
        [return: MarshalAs(UnmanagedType.Bool)]
        private static extern bool IsWindowEnabled(IntPtr window);
    }
}
