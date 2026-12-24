// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Linq;
using TeamCraft.Cad;
using TeamCraft.Cad.Windows;
using Inv = Inventor;

namespace TeamCraft.InventorAddIn
{
    /// <summary>
    /// Inventor's document events into the session. Every handler returns
    /// at once (warnings come afterwards through the host's queue), except the
    /// save guard, which must decide before Inventor saves.
    /// </summary>
    internal sealed class DocumentEvents : IDisposable
    {
        private readonly Inv.Application app;
        private readonly CadSession session;
        private readonly InventorHost host;
        private readonly Inv.ApplicationEvents events;
        private readonly Inv.UserInputEvents input;
        // the file each open document had last: a save under another name is a Save As
        private readonly Dictionary<object, string> known = new Dictionary<object, string>(ReferenceEqualityComparer.Instance);
        private readonly HashSet<string> changeLogged = new HashSet<string>(StringComparer.OrdinalIgnoreCase);

        private string? lastEdited;

        public DocumentEvents(Inv.Application app, CadSession session, InventorHost host)
        {
            this.app = app;
            this.session = session;
            this.host = host;
            events = app.ApplicationEvents;
            events.OnOpenDocument += OnOpen;
            events.OnActivateDocument += OnActivate;
            events.OnDocumentChange += OnChange;
            events.OnNewEditObject += OnEdit;
            events.OnSaveDocument += OnSave;
            events.OnCloseDocument += OnClose;
            // which save command runs: the save event only names one file
            input = app.CommandManager.UserInputEvents;
            input.OnActivateCommand += OnCommand;
            input.OnTerminateCommand += OnCommandEnd;
        }

        private void OnCommand(string commandName, Inv.NameValueMap context) =>
            WindowsHost.Guard("command", () =>
            {
                LogSaveCommand("started", commandName);
                session.CommandStarted(commandName);
            });

        private void OnCommandEnd(string commandName, Inv.NameValueMap context) =>
            WindowsHost.Guard("command end", () =>
            {
                LogSaveCommand("ended", commandName);
                session.CommandEnded(commandName);
            });

        // which events a save fires is only partly measured; name and time, no paths
        private static void LogSaveCommand(string what, string commandName)
        {
            if (commandName.Contains("Save"))
            {
                Log.Write($"command {what}: {commandName}");
            }
        }

        /// <summary>Tracks every document open now and the active one.</summary>
        public void SyncAll()
        {
            var docs = app.Documents.Cast<Inv._Document>().ToList();
            var now = new HashSet<object>(docs, ReferenceEqualityComparer.Instance);
            // parts closed with their assembly fire no event: let them go
            var gone = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            foreach (var old in known.Keys.Where(k => !now.Contains(k)).ToList())
            {
                gone.Add(known[old]);
                known.Remove(old);
            }
            // a file that left memory and is back under another document was
            // read from disk again, unless one of its documents stayed
            var stayed = new HashSet<string>(known.Values, StringComparer.OrdinalIgnoreCase);
            var open = new List<string>();
            foreach (var d in docs)
            {
                var path = d.FullFileName;
                if (!known.ContainsKey(d) && gone.Contains(path) && !stayed.Contains(path))
                {
                    session.Loaded(path);
                }
                known[d] = path;
                open.Add(path);
            }
            session.Sync(open);
            // a part edited in place is the active file, the window's document its assembly
            var active = app.ActiveDocument?.FullFileName;
            var edited = active;
            WindowsHost.Guard("edit document", () => edited = (app.ActiveEditDocument as Inv._Document)?.FullFileName ?? active);
            lastEdited = edited;
            session.Activated(edited, active);
        }

        private void OnOpen(Inv._Document doc, string fullDocumentName, Inv.EventTimingEnum beforeOrAfter, Inv.NameValueMap context, out Inv.HandlingCodeEnum handlingCode)
        {
            handlingCode = Inv.HandlingCodeEnum.kEventNotHandled;
            if (beforeOrAfter != Inv.EventTimingEnum.kAfter)
            {
                return;
            }
            WindowsHost.Guard("open", () =>
            {
                Opened(doc);
                session.Opened(doc.FullFileName);
            });
        }

        // as in SyncAll, for a document opened before the list was looked at again
        private void Opened(Inv._Document doc)
        {
            var path = doc.FullFileName;
            if (!known.ContainsKey(doc))
            {
                var before = known.Where(k => string.Equals(k.Value, path, StringComparison.OrdinalIgnoreCase)).Select(k => k.Key).ToList();
                if (before.Count > 0 && !app.Documents.Cast<object>().Any(before.Contains))
                {
                    before.ForEach(k => known.Remove(k));
                    session.Loaded(path);
                }
            }
            known[doc] = path;
        }

        private void OnActivate(Inv._Document doc, Inv.EventTimingEnum beforeOrAfter, Inv.NameValueMap context, out Inv.HandlingCodeEnum handlingCode)
        {
            handlingCode = Inv.HandlingCodeEnum.kEventNotHandled;
            if (beforeOrAfter != Inv.EventTimingEnum.kAfter)
            {
                return;
            }
            WindowsHost.Guard("activate document", SyncAll);
        }

        private void OnEdit(object editObject, Inv.EventTimingEnum beforeOrAfter, Inv.NameValueMap context, out Inv.HandlingCodeEnum handlingCode)
        {
            handlingCode = Inv.HandlingCodeEnum.kEventNotHandled;
            if (beforeOrAfter == Inv.EventTimingEnum.kAfter)
            {
                // once Inventor is done; also fires for sketches, so only what
                // is being edited is looked at, not every document
                host.Post(Edited);
            }
        }

        private void Edited()
        {
            var active = app.ActiveDocument?.FullFileName;
            var edited = (app.ActiveEditDocument as Inv._Document)?.FullFileName ?? active;
            if (edited != lastEdited)
            {
                lastEdited = edited;
                session.Activated(edited, active);
            }
        }

        private void OnChange(Inv._Document doc, Inv.EventTimingEnum beforeOrAfter, Inv.CommandTypesEnum reasonsForChange, Inv.NameValueMap context, out Inv.HandlingCodeEnum handlingCode)
        {
            handlingCode = Inv.HandlingCodeEnum.kEventNotHandled;
            if (beforeOrAfter != Inv.EventTimingEnum.kAfter)
            {
                return;
            }
            WindowsHost.Guard("change", () =>
            {
                // Context "ConsideredDirty": the change makes the document dirty
                // (Inventor API help, ApplicationEvents.OnDocumentChange)
                if (!Has(context, "ConsideredDirty") && !doc.Dirty)
                {
                    return;
                }
                var path = doc.FullFileName;
                var by = Text(context, "InternalName");
                var byUser = !CadChanges.ByProgram("inventor", by);
                if (changeLogged.Add((byUser ? "user|" : "inventor|") + path))
                {
                    var active = app.ActiveDocument?.FullFileName;
                    var who = byUser ? "first change" : "first change by Inventor itself (not warned)";
                    Log.Write($"{who} of {path} by {by} (active document: {active})");
                }
                session.DocumentChanged(path, byUser);
            });
        }

        private void OnSave(Inv._Document doc, Inv.EventTimingEnum beforeOrAfter, Inv.NameValueMap context, out Inv.HandlingCodeEnum handlingCode)
        {
            handlingCode = Inv.HandlingCodeEnum.kEventNotHandled;
            // a copy under another name leaves the document as it is
            var copy = false;
            WindowsHost.Guard("save context", () => copy = Has(context, "SaveCopyAsFileName"));
            if (copy)
            {
                return;
            }
            if (beforeOrAfter == Inv.EventTimingEnum.kAbort)
            {
                // cancelled, by the save guard or anyone else: nothing was written
                WindowsHost.Guard("save aborted", () =>
                {
                    var target = SaveTarget(doc, context);
                    Log.Write($"aborted: {CadSession.FileName(target)}");
                    session.SaveAborted(target);
                });
                return;
            }
            if (beforeOrAfter == Inv.EventTimingEnum.kBefore)
            {
                var proceed = true;
                WindowsHost.Guard("before save", () =>
                {
                    var target = SaveTarget(doc, context);
                    Log.Write($"before save of {doc.FullFileName} to {target} (with {Text(context, "TopLevelSaveFileName")})");
                    // an unchanged document saved over itself: see BeforeSave
                    var changed = !string.Equals(target, doc.FullFileName, StringComparison.OrdinalIgnoreCase) || doc.Dirty;
                    // unreadable counts as older: then the file is judged, not let through
                    var older = true;
                    WindowsHost.Guard("needs migrating", () => older = doc.NeedsMigrating);
                    proceed = session.BeforeSave(target, Text(context, "TopLevelSaveFileName"), changed, older);
                });
                if (!proceed)
                {
                    // Inventor aborts the save (API help: kEventCanceled at kBefore)
                    handlingCode = Inv.HandlingCodeEnum.kEventCanceled;
                }
                return;
            }
            if (beforeOrAfter != Inv.EventTimingEnum.kAfter)
            {
                return;
            }
            WindowsHost.Guard("after save", () =>
            {
                var now = doc.FullFileName;
                Log.Write($"saved: {CadSession.FileName(now)}");
                known.TryGetValue(doc, out var before);
                known[doc] = now;
                if (before == null || !string.Equals(before, now, StringComparison.OrdinalIgnoreCase))
                {
                    Log.Write($"saved as: {before} -> {now}");
                    session.SavedAs(before, now);
                }
                else
                {
                    session.Saved(now);
                }
            });
        }

        private static string SaveTarget(Inv._Document doc, Inv.NameValueMap context)
        {
            var target = Text(context, "SaveFileName");
            return string.IsNullOrEmpty(target) ? doc.FullFileName : target!;
        }

        private void OnClose(Inv._Document doc, string fullDocumentName, Inv.EventTimingEnum beforeOrAfter, Inv.NameValueMap context, out Inv.HandlingCodeEnum handlingCode)
        {
            handlingCode = Inv.HandlingCodeEnum.kEventNotHandled;
            if (beforeOrAfter != Inv.EventTimingEnum.kAfter)
            {
                return;
            }
            WindowsHost.Guard("close", () =>
            {
                changeLogged.Remove("user|" + fullDocumentName);
                changeLogged.Remove("inventor|" + fullDocumentName);
                session.Closed(fullDocumentName);
                // Inventor closes the documents an assembly loaded without
                // telling each of them: look again once it is done
                host.Post(SyncAll);
            });
        }

        private static bool Has(Inv.NameValueMap? map, string name)
        {
            if (map == null)
            {
                return false;
            }
            for (var i = 1; i <= map.Count; i++)
            {
                if (map.Name[i] == name)
                {
                    return true;
                }
            }
            return false;
        }

        private static string? Text(Inv.NameValueMap? map, string name) =>
            Has(map, name) ? map!.Value[name]?.ToString() : null;

        public void Dispose()
        {
            events.OnOpenDocument -= OnOpen;
            events.OnActivateDocument -= OnActivate;
            events.OnDocumentChange -= OnChange;
            events.OnNewEditObject -= OnEdit;
            events.OnSaveDocument -= OnSave;
            events.OnCloseDocument -= OnClose;
            input.OnActivateCommand -= OnCommand;
            input.OnTerminateCommand -= OnCommandEnd;
            known.Clear();
        }
    }
}
