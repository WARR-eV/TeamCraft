// SPDX-License-Identifier: MPL-2.0
using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Windows.Forms;
using TeamCraft.Cad.Windows;
using Inv = Inventor;

namespace TeamCraft.InventorAddIn
{
    /// <summary>The Inventor half of the host: Inventor's window, opening, saving and reloading documents.</summary>
    internal sealed class InventorHost : WindowsHost
    {
        private readonly Inv.Application app;

        public InventorHost(Inv.Application app) => this.app = app;

        protected override IWin32Window? Owner => new Win32Window(new IntPtr(app.MainFrameHWND));

        /// <summary>The open document of a file, or <c>null</c>.</summary>
        public Inv._Document? Find(string path)
        {
            foreach (Inv._Document d in app.Documents)
            {
                if (string.Equals(d.FullFileName, path, StringComparison.OrdinalIgnoreCase))
                {
                    return d;
                }
            }
            return null;
        }

        /// <summary><em>Save and check in</em> saves first: the document and its changed dependents (<c>Save2(true)</c>).</summary>
        public override bool SaveDocument(string path)
        {
            var doc = Find(path);
            if (doc == null)
            {
                return false;
            }
            try
            {
                doc.Save2(true);
                return !doc.Dirty;
            }
            catch (COMException e)
            {
                // the save guard cancelled it, or Inventor refused (a read-only file)
                Log.Write($"save of {path} before check-in: {e.Message}");
                return false;
            }
        }

        /// <summary>After <em>Get latest</em>: closes the document and opens it again from disk, if the user wants.</summary>
        public override void OfferReload(string path)
        {
            var doc = Find(path);
            if (doc == null)
            {
                return;
            }
            var name = Path.GetFileName(path);
            var text = $"TeamCraft got the latest version of {name}.\n\nLoad it again in Inventor now?";
            if (doc.Dirty)
            {
                text += $" Your unsaved changes in {name} are lost.";
            }
            if (MessageBox.Show(Owner, text, "TeamCraft – Get latest", MessageBoxButtons.YesNo, MessageBoxIcon.Question) != DialogResult.Yes)
            {
                return;
            }
            try
            {
                doc.Close(true);
                app.Documents.Open(path, true);
            }
            catch (COMException e)
            {
                Log.Write($"reload of {path}: {e.Message}");
                MessageBox.Show(Owner, $"Inventor could not load {name} again – close it and open it again yourself.", "TeamCraft", MessageBoxButtons.OK, MessageBoxIcon.Information);
            }
        }

        /// <summary>The project file (<c>.ipj</c>) Inventor works with.</summary>
        public override string? ActiveProject
        {
            get
            {
                try
                {
                    return app.DesignProjectManager.ActiveDesignProject.FullFileName;
                }
                catch (COMException e)
                {
                    Log.Write($"active project: {e.Message}");
                    return null;
                }
            }
        }

        /// <summary>
        /// Opens a file in a window and makes it active. A model state becomes
        /// a part of the full document name (<c>chassis.iam&lt;Name&gt;</c>), a
        /// design view goes into the options. Nothing is decided here: the
        /// core checked path and names and opens again without them on <c>false</c>.
        /// </summary>
        public override bool OpenDocument(string path, string? modelState, string? designView)
        {
            try
            {
                var name = modelState == null ? path : app.FileManager.GetFullDocumentName(path, modelState);
                Inv._Document doc;
                if (designView == null)
                {
                    doc = app.Documents.Open(name, true);
                }
                else
                {
                    var options = app.TransientObjects.CreateNameValueMap();
                    options.Add("DesignViewRepresentation", designView);
                    doc = app.Documents.OpenWithOptions(name, options, true);
                }
                doc.Activate();
                return true;
            }
#pragma warning disable CA1031 // Inventor's errors come as several exception types; whatever it is, the core goes on without the choice
            catch (Exception e)
            {
                Log.Write($"open {path} (model state {modelState ?? "–"}, design view {designView ?? "–"}): {e.GetType().Name}: {e.Message}");
                return false;
            }
#pragma warning restore CA1031
        }

        private sealed class Win32Window : IWin32Window
        {
            public Win32Window(IntPtr handle) => Handle = handle;

            public IntPtr Handle { get; }
        }
    }
}
