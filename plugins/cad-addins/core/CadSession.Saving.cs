// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Linq;

namespace TeamCraft.Cad
{
    /// <summary>
    /// The save guard. One command of the user (<em>Save All</em>, saving an
    /// assembly) saves many files; each is decided by itself without a
    /// question, and one message at the end names what was left out and why.
    /// </summary>
    public sealed partial class CadSession
    {
        /// <summary>The pause before the next try to save a file that is checked out and still read-only.</summary>
        public static readonly TimeSpan SaveRetry = TimeSpan.FromSeconds(1);

        /// <summary>How often the save after a check-out looks whether the file is writable.</summary>
        public const int SaveTries = 10;

        /// <summary>A save operation is over when nothing was saved for this long.</summary>
        public static readonly TimeSpan SaveQuiet = TimeSpan.FromMilliseconds(500);

        /// <summary>How long a check-out from the message may take; later its files are not saved by themselves any more.</summary>
        public static readonly TimeSpan SaveAfterCheckOut = TimeSpan.FromMinutes(3);

        // a save whose end the CAD program never reported: then the message
        // comes in the panel only, not over a dialog that may still be open
        private const int MaxSaveRounds = 60;

        private const string OldInCadText = "The file changed on disk after it was opened here (a newer version) – load it again first.";

        private const string BehindText = "A newer version on the server is not here yet – get the latest first.";

        private readonly HashSet<string> muted;
        private readonly HashSet<string> toldOnce;
        private readonly HashSet<string> toldOffline;
        private readonly HashSet<string> saveWhenMine;
        private readonly HashSet<string> notSavedLate;
        private readonly List<string> mineNow = new List<string>();
        private SaveBatch? batch;
        private IDisposable? saveTimer;
        private IDisposable? saveWhenMineTimer;
        private bool skipUnsafeSaves = true;

        private enum Verdict
        {
            Save,
            Skip,
            Tell,
        }

        /// <summary>
        /// A save leaves out files that are not checked out (the default).
        /// Off: they are saved, and a message says so afterwards.
        /// </summary>
        public bool SkipUnsafeSaves
        {
            get => skipUnsafeSaves;
            set
            {
                if (skipUnsafeSaves != value)
                {
                    skipUnsafeSaves = value;
                    host.WriteOptions(Options.Write(value));
                    Raise();
                }
            }
        }

        /// <summary>
        /// A document is about to be saved over <paramref name="path"/>:
        /// <c>false</c> when it must not be (the shell cancels this one file).
        /// Never asks; the message comes once the save operation is over.
        /// The shell does not report a copy saved under another name here.
        /// </summary>
        public bool BeforeSave(string path)
        {
            if (!Protocol.Usable(path))
            {
                return true;
            }
            docs.TryGetValue(path, out var doc);
            saveWhenMine.Remove(path);
            notSavedLate.Remove(path);
            batch ??= new SaveBatch(paths);
            var (verdict, file) = Judge(doc, path);
            if (verdict == Verdict.Skip)
            {
                batch.Running.Remove(path);
                batch.Left[path] = file!;
                if (doc != null)
                {
                    doc.NotSaved = true;
                }
            }
            else
            {
                batch.Running.Add(path);
                batch.Left.Remove(path);
                if (verdict == Verdict.Tell)
                {
                    batch.Unsafe[path] = file!;
                }
            }
            batch.Rounds = 0;
            WaitForSaveEnd();
            return verdict != Verdict.Skip;
        }

        /// <summary>
        /// The CAD program ended the save of a document without saving it
        /// (<see cref="Saved"/> and <see cref="SavedAs"/> report the ones it saved).
        /// </summary>
        public void SaveAborted(string path) => SaveEnded(path, false);

        private void SaveEnded(string path, bool saved)
        {
            if (batch == null)
            {
                return;
            }
            batch.Running.Remove(path);
            if (saved)
            {
                batch.Written.Add(path);
            }
            if (!saved)
            {
                // nothing was written: nothing to tell about it
                batch.Unsafe.Remove(path);
            }
            WaitForSaveEnd();
        }

        private (Verdict Verdict, WarnedFile? File) Judge(Doc? doc, string path)
        {
            var byUser = doc == null || doc.Changed;
            var s = doc?.State;
            if (Stale(path))
            {
                // the loaded document is older than the file: saving it would undo what others checked in
                return (Verdict.Skip, new WarnedFile(path, OldInCadText, false, byUser));
            }
            if (s != null && Downloading(s))
            {
                // the download that is due and this save would overwrite each other
                return (Verdict.Skip, new WarnedFile(path, BehindText, false, byUser));
            }
            if (s != null)
            {
                if (!s.WarnOnChange)
                {
                    return (Verdict.Save, null);
                }
                // a check-out of a file that is behind brings the newer
                // version: saving over that would undo it
                var behind = Advice.Behind(s);
                var why = s.EditWhy ?? s.Summary;
                var file = new WarnedFile(
                    path,
                    behind ? why + " A newer version is on the server." : why,
                    Link == LinkState.Connected && s.EditCheckOut && !behind,
                    byUser);
                return (skipUnsafeSaves ? Verdict.Skip : Verdict.Tell, file);
            }
            var readOnly = host.IsReadOnly(path);
            if (Link == LinkState.Connected)
            {
                return readOnly && skipUnsafeSaves
                    ? (Verdict.Skip, new WarnedFile(path, "Read-only, and TeamCraft has not told its state yet.", false, byUser))
                    : (Verdict.Save, null);
            }
            return readOnly || (doc != null && doc.LastUnsafe)
                ? (Verdict.Tell, new WarnedFile(path, readOnly ? "Read-only: not checked out by you." : "Not checked out by you when TeamCraft was last connected.", false, byUser))
                : (Verdict.Save, null);
        }

        // the user's file while TeamCraft still fetches it: the download and a
        // save would overwrite each other. A conflict is not fetched over
        // (TeamCraft keeps files changed here), so it is saved
        private static bool Downloading(DocState s) => s.LockMe && (s.File == "outdated" || s.File == "missing");

        private void WaitForSaveEnd()
        {
            saveTimer?.Dispose();
            saveTimer = host.Schedule(SaveQuiet, () =>
            {
                saveTimer = null;
                if (batch == null)
                {
                    return;
                }
                if (batch.Running.Count > 0 && ++batch.Rounds < MaxSaveRounds)
                {
                    WaitForSaveEnd();
                    return;
                }
                var done = batch;
                batch = null;
                // should the CAD program still touch a file after it reported
                // the save: only those it saved here, no other change is its own
                foreach (var f in done.Written)
                {
                    Stamp(f);
                }
                if (done.Left.Count > 0)
                {
                    TellLeftOut(done);
                }
                else
                {
                    TellUnsafe(done);
                }
                if (reloadDue)
                {
                    ScheduleReload();
                }
            });
        }

        private void TellLeftOut(SaveBatch done)
        {
            var files = Sorted(done.Left.Values);
            var one = files.Count == 1;
            var title = one ? $"{files[0].Name} was not saved" : $"{files.Count} files were not saved";
            Tell(one ? $"{title}. {files[0].Reason}" : $"{title}: {string.Join(", ", files.Take(3).Select(f => f.Name))}{(files.Count > 3 ? "…" : "")}", files[0].Path);
            Raise();
            // files only the CAD program updated are told once; then the panel is enough
            var news = files.Where(f => !muted.Contains(f.Path) && (f.ByUser || !toldOnce.Contains(f.Path))).ToList();
            foreach (var f in files)
            {
                toldOnce.Add(f.Path);
            }
            if (done.Running.Count > 0 || news.Count == 0)
            {
                return;
            }
            string text;
            if (files.All(f => !f.ByUser))
            {
                text = one
                    ? "You did not change it yourself, it was only updated when it was opened. There is nothing to do."
                    : "You did not change them yourself, they were only updated when they were opened. There is nothing to do.";
            }
            else if (files.Any(f => f.CanCheckOut))
            {
                text = one
                    ? "You have not checked it out in TeamCraft. Check it out to keep your changes – it is saved right after. Until then they are only in the open window."
                    : "You have not checked them out in TeamCraft. Check out the ones you changed – they are saved right after. Until then your changes are only in the open window.";
            }
            else
            {
                text = "It cannot be saved over the file now. Your changes are only in the open window – use Save Copy As to keep them.";
                if (!one)
                {
                    text = "They cannot be saved over the files now. Your changes are only in the open window – use Save Copy As to keep them.";
                }
            }
            Answered(host.Warn(new Warning(WarningKind.NotSaved, files, title, text, false)), files, save: true);
        }

        private void TellUnsafe(SaveBatch done)
        {
            var connected = Link == LinkState.Connected;
            var files = Sorted(done.Unsafe.Values.Where(f => !muted.Contains(f.Path) && (connected || !toldOffline.Contains(f.Path))));
            if (files.Count == 0 || done.Running.Count > 0)
            {
                return;
            }
            var what = files.Count == 1 ? files[0].Name : $"{files.Count} files";
            if (connected)
            {
                Answered(
                    host.Warn(new Warning(
                        WarningKind.SavedAnyway,
                        files,
                        $"{what} saved, but not checked out by you",
                        "The changes are only on this computer. They cannot be checked in as long as you have not checked the files out.",
                        false)),
                    files,
                    save: false);
                return;
            }
            foreach (var f in files)
            {
                toldOffline.Add(f.Path);
            }
            var turnedOff = Desktop().TurnedOff;
            Answered(
                host.Warn(new Warning(
                    WarningKind.SavedUnchecked,
                    files,
                    turnedOff ? $"{what} may not be checked out by you" : "TeamCraft is not running",
                    turnedOff
                        ? "Your organization turned off the TeamCraft add-ins on this computer, so nobody checked this save. Look in the TeamCraft window whether the files are checked out by you."
                        : "Nobody checked this save. These files may not be checked out by you – then the changes cannot be checked in. Start TeamCraft to see their state.",
                    CanStartDesktop)),
                files,
                save: false);
        }

        private static List<WarnedFile> Sorted(IEnumerable<WarnedFile> files) =>
            files.OrderBy(f => f.ByUser ? 0 : 1).ThenBy(f => f.Name, StringComparer.OrdinalIgnoreCase).ToList();

        private void Answered(Answer answer, IReadOnlyList<WarnedFile> files, bool save)
        {
            if (disposed)
            {
                return;
            }
            if (answer.Mute)
            {
                foreach (var f in files)
                {
                    muted.Add(f.Path);
                }
            }
            if (answer.Choice == Choice.StartDesktop)
            {
                StartDesktop();
            }
            else if (answer.Choice == Choice.CheckOut)
            {
                var allowed = files.Where(f => f.CanCheckOut).Select(f => f.Path);
                var wanted = (answer.Paths == null ? allowed : allowed.Where(p => answer.Paths.Any(a => paths.Equals(a, p)))).ToList();
                if (wanted.Count > 0 && CheckOutMany(wanted) && save)
                {
                    SaveOnceMine(wanted);
                }
            }
        }

        // "Check out and save": saved when the state says they are the user's
        private void SaveOnceMine(IEnumerable<string> files)
        {
            foreach (var f in files)
            {
                saveWhenMine.Add(f);
            }
            saveWhenMineTimer?.Dispose();
            saveWhenMineTimer = host.Schedule(SaveAfterCheckOut, () =>
            {
                saveWhenMineTimer = null;
                // confirmed in TeamCraft after this: say so, save nothing by itself
                notSavedLate.UnionWith(saveWhenMine);
                saveWhenMine.Clear();
            });
        }

        private void MaybeSaveNow(Doc doc)
        {
            if (doc.State != null && doc.State.LockMe && !doc.State.WarnOnChange && !Downloading(doc.State) && notSavedLate.Remove(doc.Path))
            {
                Tell($"{FileName(doc.Path)} is checked out now, but not saved – save it to keep your changes.", doc.Path);
                return;
            }
            // the lock can come before the download: wait for the next state
            if (doc.State == null || !doc.State.LockMe || doc.State.WarnOnChange || Downloading(doc.State) || !saveWhenMine.Remove(doc.Path))
            {
                return;
            }
            if (saveWhenMine.Count == 0)
            {
                saveWhenMineTimer?.Dispose();
                saveWhenMineTimer = null;
            }
            if (Stale(doc.Path))
            {
                Tell($"{FileName(doc.Path)} is checked out, but not saved. {OldInCadText}", doc.Path);
                return;
            }
            mineNow.Add(doc.Path);
            if (mineNow.Count > 1)
            {
                return;
            }
            // the states of one check-out come one after the other: save them together
            host.Schedule(SaveQuiet, () =>
            {
                var now = mineNow.Where(p => docs.ContainsKey(p) && !Stale(p)).ToList();
                var old = mineNow.FirstOrDefault(p => docs.ContainsKey(p) && !now.Contains(p));
                mineNow.Clear();
                if (!disposed && old != null)
                {
                    Tell($"{FileName(old)} is checked out, but not saved. {OldInCadText}", old);
                    Raise();
                }
                SaveWhenWritable(now, SaveTries);
            });
        }

        // the lock can arrive before the file is writable: a few more looks
        private void SaveWhenWritable(List<string> files, int tries)
        {
            var open = files.Where(p => docs.TryGetValue(p, out var d) && !Stale(p) && !(d.State != null && Downloading(d.State))).ToList();
            if (disposed || open.Count == 0)
            {
                return;
            }
            var ready = open.Where(p => !host.IsReadOnly(p)).ToList();
            var locked = open.Except(ready).ToList();
            var saved = ready.Count == 0 || host.SaveDocuments(ready);
            if (locked.Count > 0 && tries > 1)
            {
                host.Schedule(SaveRetry, () => SaveWhenWritable(locked, tries - 1));
            }
            if (!saved)
            {
                Tell($"{Count(ready)} checked out, but not everything was saved – save again.", ready[0]);
            }
            else if (locked.Count > 0)
            {
                if (tries > 1)
                {
                    return;
                }
                Tell($"{Count(locked)} checked out, but still read-only – not saved. Save again in a moment.", locked[0]);
            }
            else
            {
                Tell($"{Count(ready)} checked out and saved.", ready[0]);
            }
            Raise();
        }

        private static string Count(IReadOnlyList<string> files) => files.Count == 1 ? FileName(files[0]) : $"{files.Count} files";

        private sealed class SaveBatch
        {
            public SaveBatch(IEqualityComparer<string> paths)
            {
                Running = new HashSet<string>(paths);
                Left = new Dictionary<string, WarnedFile>(paths);
                Unsafe = new Dictionary<string, WarnedFile>(paths);
                Written = new HashSet<string>(paths);
            }

            /// <summary>Files the CAD program reported as saved.</summary>
            public HashSet<string> Written { get; }

            /// <summary>Saves the CAD program began and has not ended.</summary>
            public HashSet<string> Running { get; }

            /// <summary>Files the save left out.</summary>
            public Dictionary<string, WarnedFile> Left { get; }

            /// <summary>Files saved although they may not be the user's.</summary>
            public Dictionary<string, WarnedFile> Unsafe { get; }

            /// <summary>Quiet periods waited for the running saves.</summary>
            public int Rounds { get; set; }
        }
    }
}
