// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Windows.Forms;
using TeamCraft.Cad;
using TeamCraft.Cad.Windows;
using Inv = Inventor;

namespace TeamCraft.InventorAddIn
{
    /// <summary>The Inventor half of the host: Inventor's window, opening, saving and reloading documents.</summary>
    internal sealed partial class InventorHost : WindowsHost
    {
        private readonly Inv.Application app;

        public InventorHost(Inv.Application app) => this.app = app;

        protected override IWin32Window? Owner => new Win32Window(new IntPtr(app.MainFrameHWND));

        /// <summary>Told of each file a reload read from disk again.</summary>
        public Action<string>? Loaded { get; set; }

        /// <summary>
        /// The changed documents of <paramref name="path"/> and all it uses, used
        /// files first. Looks only at documents Inventor has in memory and never
        /// opens one, so suppressed or unloaded parts stay unloaded. Content
        /// Center and library parts are left out: they are not the user's to save.
        /// </summary>
        public override IReadOnlyList<string> Unsaved(string path) => Changed(path);

        /// <inheritdoc/>
        public override IReadOnlyList<string> UnsavedAll() => Changed(null);

        // changed files in save order: all of them, or those of a file and what it uses
        private IReadOnlyList<string> Changed(string? path)
        {
            try
            {
                var open = OpenFiles();
                HashSet<string>? scope = null;
                if (path != null)
                {
                    if (!open.TryGetValue(path, out var root))
                    {
                        return Array.Empty<string>();
                    }
                    scope = new HashSet<string>(StringComparer.OrdinalIgnoreCase) { path };
                }
                var changed = open.Where(f => f.Value.Any(d => d.Dirty)).Select(f => f.Key).ToList();
                if (changed.Count == 0)
                {
                    return changed;
                }
                if (scope != null)
                {
                    scope.UnionWith(open[path!].SelectMany(Used));
                }
                var library = LibraryFolders();
                var mine = changed.Where(f => (scope == null || scope.Contains(f))
                    && (string.Equals(f, path, StringComparison.OrdinalIgnoreCase)
                        || !(SaveOrder.IsUnder(f, library) || open[f].Any(IsContent))));
                // only the changed documents are asked for what they use
                return SaveOrder.Order(mine, f => open[f].SelectMany(Used));
            }
#pragma warning disable CA1031 // Inventor's errors come as several exception types
            catch (Exception e)
            {
                // the file itself, so that a save still sees it
                Log.Error("unsaved documents of " + (path ?? "all"), e);
                return path != null && Find(path)?.Dirty == true ? new[] { path } : Array.Empty<string>();
            }
#pragma warning restore CA1031
        }

        /// <summary>The display names of the never saved documents the file's documents use.</summary>
        public override IReadOnlyList<string> NeverSaved(string path)
        {
            var names = new List<string>();
            WindowsHost.Guard("never saved documents of " + path, () =>
            {
                if (!OpenFiles().TryGetValue(path, out var docs))
                {
                    return;
                }
                foreach (var doc in docs)
                {
                    foreach (Inv._Document used in doc.AllReferencedDocuments)
                    {
                        if (string.IsNullOrEmpty(used.FullFileName) && !names.Contains(used.DisplayName))
                        {
                            names.Add(used.DisplayName);
                        }
                    }
                }
            });
            return names;
        }

        /// <summary>
        /// Saves each file's changed documents without their dependents
        /// (<c>Save2(false)</c>, API help <em>Document.Save2</em>: "only this
        /// document will be saved"). One that fails does not stop the others.
        /// </summary>
        public override bool SaveDocuments(IReadOnlyList<string> documents)
        {
            var all = true;
            Dictionary<string, List<Inv._Document>>? open = null;
            WindowsHost.Guard("open documents", () => open = OpenFiles());
            if (open == null)
            {
                return false;
            }
            foreach (var path in documents)
            {
                try
                {
                    if (!open.TryGetValue(path, out var docs))
                    {
                        Log.Write($"not saved, not open: {path}");
                        all = false;
                        continue;
                    }
                    foreach (var doc in docs.Where(d => d.Dirty).ToList())
                    {
                        doc.Save2(false);
                    }
                    // the save guard may have cancelled it without an error
                    if (docs.Any(d => d.Dirty))
                    {
                        Log.Write($"not saved: {path}");
                        all = false;
                    }
                }
#pragma warning disable CA1031 // cancelled by the save guard, read-only, or whatever Inventor refuses
                catch (Exception e)
                {
                    Log.Write($"save of {path}: {e.GetType().Name}: {e.Message}");
                    all = false;
                }
#pragma warning restore CA1031
            }
            return all;
        }

        /// <summary>
        /// Loads changed files again. No reload in place was found in the API
        /// documentation, and a part stays in memory while an assembly uses it:
        /// so every window using one is closed, the unreferenced documents are
        /// dropped (<c>Documents.CloseAll(true)</c>) and the windows opened again,
        /// the active one last, with its view.
        /// </summary>
        public override bool Reload(IReadOnlyList<string> documents)
        {
            try
            {
                var targets = new HashSet<string>(documents, StringComparer.OrdinalIgnoreCase);
                var open = OpenFiles();
                var stale = open.Where(f => targets.Contains(f.Key)).SelectMany(f => f.Value).ToList();
                if (stale.Count == 0)
                {
                    return true;
                }

                // the stale documents and everything using them
                var users = SaveOrder.WithUsers(stale, d => d.ReferencingDocuments.Cast<Inv._Document>(), d => d.FullDocumentName);
                // closing would throw a never saved document away: close nothing.
                // Its own references are asked too, in case it is not listed as a user
                var unsaved = users.Where(d => string.IsNullOrEmpty(d.FullFileName))
                    .Concat(app.Documents.Cast<Inv._Document>().Where(d => string.IsNullOrEmpty(d.FullFileName) && Used(d).Any(targets.Contains)))
                    .Select(d => d.DisplayName).Distinct().ToList();
                if (unsaved.Count > 0)
                {
                    MessageBox.Show(Owner, $"Save {Names(unsaved)} first – it uses a file that has to be loaded again and was never saved. Nothing was closed.", "TeamCraft – Reload", MessageBoxButtons.OK, MessageBoxIcon.Information);
                    return false;
                }
                var affected = new HashSet<string>(users.Select(d => d.FullDocumentName).Where(n => !string.IsNullOrEmpty(n)), StringComparer.OrdinalIgnoreCase);

                var close = new List<Inv._Document>();
                var kept = new List<string>();
                foreach (Inv._Document d in app.Documents.VisibleDocuments)
                {
                    if (affected.Contains(d.FullDocumentName))
                    {
                        close.Add(d);
                    }
                    else
                    {
                        kept.Add(d.FullFileName);
                        kept.AddRange(Used(d));
                    }
                }
                var lost = SaveOrder.Lost(open.Where(f => f.Value.Any(d => d.Dirty)).Select(f => f.Key), kept);
                if (!ConfirmReload(documents, lost))
                {
                    return false;
                }

                var active = app.ActiveDocument?.FullDocumentName;
                var windows = close.Select(Remember).OrderBy(w => w.Name == active ? 1 : 0).ToList();
                var done = true;
                HashSet<string>? stayed = null;
                var closed = new List<Window>();
                try
                {
                    for (var i = 0; i < close.Count; i++)
                    {
                        var name = close[i].FullDocumentName;
                        close[i].Close(true);
                        closed.Add(windows.First(w => w.Name == name));
                    }
                    close.Clear();
                    stale.Clear();
                    open.Clear();
                    app.Documents.CloseAll(true);
                    stayed = new HashSet<string>(OpenFiles().Keys, StringComparer.OrdinalIgnoreCase);
                    var still = stayed.Where(targets.Contains).ToList();
                    if (still.Count > 0)
                    {
                        Log.Write("still in memory after closing: " + string.Join(", ", still));
                        done = false;
                    }
                }
#pragma warning disable CA1031 // whatever fails, the closed windows come back
                catch (Exception e)
                {
                    Log.Error("reload, closing", e);
                    done = false;
                }
#pragma warning restore CA1031
                var failed = windows.Where(w => closed.Contains(w) && !Reopen(w)).Select(w => Path.GetFileName(w.File)).ToList();
                // all that left memory and is back was read from disk: the assemblies too
                if (stayed != null)
                {
                    WindowsHost.Guard("loaded again", () =>
                    {
                        foreach (var file in OpenFiles().Keys.Where(f => !stayed.Contains(f)))
                        {
                            Loaded?.Invoke(file);
                        }
                    });
                }
                if (failed.Count > 0 || !done)
                {
                    var what = failed.Count > 0 ? "open again: " + Names(failed) : "close and open the windows using these files";
                    MessageBox.Show(Owner, $"Inventor did not load everything again – {what}.", "TeamCraft", MessageBoxButtons.OK, MessageBoxIcon.Information);
                }
                return done && failed.Count == 0;
            }
#pragma warning disable CA1031
            catch (Exception e)
            {
                Log.Error("reload", e);
                return false;
            }
#pragma warning restore CA1031
        }

        // the files to load again, and every other file whose changes closing would discard
        private bool ConfirmReload(IReadOnlyList<string> documents, IReadOnlyList<string> lost)
        {
            var unsaved = new HashSet<string>(lost, StringComparer.OrdinalIgnoreCase);
            var files = documents.Union(lost, StringComparer.OrdinalIgnoreCase).Select(p => new ReloadFile(p, unsaved.Contains(p))).ToList();
            // the title counts the newer files, not the users that have to close with them
            return ReloadDialog.Ask(Owner, files, documents.Count);
        }

        private static string Names(IEnumerable<string> names)
        {
            var all = names.ToList();
            return string.Join(", ", all.Take(10)) + (all.Count > 10 ? $" and {all.Count - 10} more" : "");
        }

        // a window before it is closed: its document, design view and camera
        private Window Remember(Inv._Document doc)
        {
            var w = new Window(doc.FullDocumentName, doc.FullFileName);
            WindowsHost.Guard("remember design view", () =>
            {
                if (doc is Inv.AssemblyDocument assembly)
                {
                    w.DesignView = assembly.ComponentDefinition.RepresentationsManager.ActiveDesignViewRepresentation.Name;
                }
            });
            WindowsHost.Guard("remember view", () =>
            {
                var camera = doc.Views[1].Camera;
                camera.GetExtents(out var width, out var height);
                var eye = camera.Eye;
                var target = camera.Target;
                var up = camera.UpVector;
                var perspective = camera.Perspective;
                w.View = c =>
                {
                    c.Perspective = perspective;
                    c.Eye = eye;
                    c.Target = target;
                    c.UpVector = up;
                    c.SetExtents(width, height);
                    c.ApplyWithoutTransition();
                };
            });
            return w;
        }

        private bool Reopen(Window w)
        {
            // the design view may be gone in the new version: then without it
            if (!(w.DesignView != null && Open(w.Name, w.DesignView)) && !Open(w.Name, null))
            {
                return false;
            }
            WindowsHost.Guard("restore view", () => w.View?.Invoke(app.ActiveDocument.Views[1].Camera));
            return true;
        }

        private Dictionary<string, List<Inv._Document>> OpenFiles()
        {
            // several documents (model states) can share one file
            var files = new Dictionary<string, List<Inv._Document>>(StringComparer.OrdinalIgnoreCase);
            foreach (Inv._Document d in app.Documents)
            {
                var path = d.FullFileName;
                if (string.IsNullOrEmpty(path))
                {
                    continue;
                }
                if (!files.TryGetValue(path, out var docs))
                {
                    files[path] = docs = new List<Inv._Document>();
                }
                docs.Add(d);
            }
            return files;
        }

        private static List<string> Used(Inv._Document doc)
        {
            var used = new List<string>();
            foreach (Inv._Document d in doc.AllReferencedDocuments)
            {
                used.Add(d.FullFileName);
            }
            return used;
        }

        // API help: PartComponentDefinition.IsContentMember
        private static bool IsContent(Inv._Document doc)
        {
            var content = false;
            WindowsHost.Guard("content part", () => content = doc is Inv.PartDocument part && part.ComponentDefinition.IsContentMember);
            return content;
        }

        // the project's library and Content Center folders (API help:
        // DesignProject.LibraryPaths, DesignProject.ContentCenterPath)
        private List<string> LibraryFolders()
        {
            var folders = new List<string>();
            WindowsHost.Guard("library folders", () =>
            {
                var project = app.DesignProjectManager.ActiveDesignProject;
                var home = Path.GetDirectoryName(project.FullFileName) ?? "";
                foreach (Inv.ProjectPath p in project.LibraryPaths)
                {
                    if (!string.IsNullOrWhiteSpace(p.Path))
                    {
                        folders.Add(Path.GetFullPath(p.Path, home));
                    }
                }
                WindowsHost.Guard("content center folder", () =>
                {
                    var content = project.ContentCenterPath;
                    if (!string.IsNullOrWhiteSpace(content))
                    {
                        folders.Add(Path.GetFullPath(content, home));
                    }
                });
            });
            return folders;
        }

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
            var name = path;
            try
            {
                if (modelState != null)
                {
                    name = app.FileManager.GetFullDocumentName(path, modelState);
                }
            }
#pragma warning disable CA1031 // an unknown model state: the core opens again without it
            catch (Exception e)
            {
                Log.Write($"open {path}, model state {modelState}: {e.GetType().Name}: {e.Message}");
                return false;
            }
#pragma warning restore CA1031
            return Open(name, designView);
        }

        private bool Open(string fullDocumentName, string? designView)
        {
            try
            {
                Inv._Document doc;
                if (designView == null)
                {
                    doc = app.Documents.Open(fullDocumentName, true);
                }
                else
                {
                    var options = app.TransientObjects.CreateNameValueMap();
                    options.Add("DesignViewRepresentation", designView);
                    doc = app.Documents.OpenWithOptions(fullDocumentName, options, true);
                }
                doc.Activate();
                return true;
            }
#pragma warning disable CA1031 // Inventor's errors come as several exception types
            catch (Exception e)
            {
                Log.Write($"open {fullDocumentName} (design view {designView ?? "–"}): {e.GetType().Name}: {e.Message}");
                return false;
            }
#pragma warning restore CA1031
        }

        private sealed class Window
        {
            public Window(string name, string file)
            {
                Name = name;
                File = file;
            }

            public string Name { get; }

            public string File { get; }

            public string? DesignView { get; set; }

            public Action<Inv.Camera>? View { get; set; }
        }

        private sealed class Win32Window : IWin32Window
        {
            public Win32Window(IntPtr handle) => Handle = handle;

            public IntPtr Handle { get; }
        }
    }
}
