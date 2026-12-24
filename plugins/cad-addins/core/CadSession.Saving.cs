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

        // a save command may sit in Inventor's own dialog for as long as the user likes
        private const int MaxCommandRounds = 1200;

        private const string OldInCadText = "The file changed on disk after it was opened here (a newer version) – load it again first.";

        private const string BehindText = "A newer version on the server is not here yet – get the latest first.";

        private readonly HashSet<string> muted;
        private readonly HashSet<string> toldOnce;
        private readonly HashSet<string> toldOffline;
        private readonly HashSet<string> saveWhenMine;
        private readonly HashSet<string> notSavedLate;
        // offered and not wanted: not asked again before the next Save All
        private HashSet<string>? declined;
        // let through unjudged: what is reported as saved for them is not taken on trust
        private HashSet<string>? passed;
        private readonly List<string> mineNow = new List<string>();
        private SaveBatch? batch;
        private IDisposable? saveTimer;
        private IDisposable? saveWhenMineTimer;
        private bool skipUnsafeSaves = true;
        private string? saveCommand;
        // while the add-in saves what the user asked for: the files Inventor reported written
        private HashSet<string>? resaved;

        /// <summary>Inventor's command that saves every changed document.</summary>
        public const string SaveAllCommand = "AppSaveAllCmd";

        /// <summary>Inventor's command that saves one document and what it uses.</summary>
        public const string SaveOneCommand = "AppFileSaveCmd";

        /// <summary>The CAD program began a command.</summary>
        public void CommandStarted(string name)
        {
            if (name == SaveAllCommand || name == SaveOneCommand)
            {
                saveCommand = name;
                // a Save All not finished yet stays one: it is finished after this save
                if (batch != null && batch.Command != SaveAllCommand)
                {
                    batch.Command = name;
                }
                if (name == SaveAllCommand)
                {
                    declined = null;
                }
            }
            else
            {
                // the end of an earlier save command may never be told
                saveCommand = null;
            }
        }

        /// <summary>The CAD program ended a command.</summary>
        public void CommandEnded(string name)
        {
            if (name != saveCommand && name != SaveAllCommand)
            {
                return;
            }
            saveCommand = null;
            // Save All can end early without a word (Inventor's own Save Copy
            // As for a read-only file, cancelled): look what is left in any case
            if (name == SaveAllCommand)
            {
                batch ??= new SaveBatch(paths);
                batch.Command = name;
            }
            // only the two save commands are known here
            if (batch != null)
            {
                batch.Rounds = 0;
                WaitForSaveEnd();
            }
        }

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
        /// A read-only document without unsaved changes (<paramref name="changed"/>
        /// off) is not refused: there is nothing to write, and a refusal would
        /// end Inventor's whole save. Unless an older Inventor version wrote it
        /// (<paramref name="older"/>): that one Inventor writes all the same and
        /// takes the protection off. A part replaced on disk since it was loaded
        /// passes too (Inventor does not write it), and stays to be loaded again.
        /// </summary>
        public bool BeforeSave(string path, string? top = null, bool changed = true, bool older = false)
        {
            if (!Protocol.Usable(path))
            {
                return true;
            }
            // an earlier pass whose end was never told says nothing about this save
            passed?.Remove(path);
            docs.TryGetValue(path, out var doc);
            if (resaved == null)
            {
                // before Stale: it must not ask to reload in the middle of a save
                batch ??= new SaveBatch(paths) { Command = saveCommand };
            }
            var nothingToWrite = !changed && !older && host.IsReadOnly(path);
            if (nothingToWrite)
            {
                // a replaced file is noted as such here; SavedUnread keeps its old stamp
                Stale(path);
                (passed ??= new HashSet<string>(paths)).Add(path);
            }
            if (resaved != null)
            {
                // the add-in's own save, judged before: never a new round
                return nothingToWrite || Judge(doc, path, older).Verdict != Verdict.Skip;
            }
            batch ??= new SaveBatch(paths) { Command = saveCommand };
            if (nothingToWrite)
            {
                batch.Top = string.IsNullOrEmpty(top) ? batch.Top : top;
                batch.Rounds = 0;
                WaitForSaveEnd();
                return true;
            }
            saveWhenMine.Remove(path);
            notSavedLate.Remove(path);
            if (!string.IsNullOrEmpty(top))
            {
                batch.Top = top;
            }
            var (verdict, file) = Judge(doc, path, older);
            if (verdict == Verdict.Skip && older && !changed && !Stale(path))
            {
                // nothing of the user's: one line at most, not a file that "was not saved"
                batch.Older.Add(path);
            }
            else if (verdict == Verdict.Skip)
            {
                batch.Running.Remove(path);
                batch.Left[path] = changed ? file! : new WarnedFile(path, file!.Reason, file.CanCheckOut, false);
                if (doc != null)
                {
                    doc.NotSaved = true;
                }
            }
            else if (changed)
            {
                batch.Running.Add(path);
                batch.Left.Remove(path);
                batch.Aborted.Remove(path);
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
        public void SaveAborted(string path)
        {
            passed?.Remove(path);
            SaveEnded(path, false);
        }

        // reported saved although it was let through and the file is not the
        // loaded one any more: the document in memory stays the old one
        private bool SavedUnread(string path)
        {
            if (passed == null || !passed.Remove(path) || !stamps.ContainsKey(path) || Unchanged(path))
            {
                return false;
            }
            Stale(path);
            return true;
        }

        private void SaveEnded(string path, bool saved)
        {
            if (batch == null)
            {
                return;
            }
            var ran = batch.Running.Remove(path);
            if (saved)
            {
                batch.Written.Add(path);
                batch.Aborted.Remove(path);
            }
            else if (ran)
            {
                // stopped after we allowed it: by the user or another add-in
                batch.Aborted.Add(path);
            }
            if (!saved)
            {
                // nothing was written: nothing to tell about it
                batch.Unsafe.Remove(path);
            }
            WaitForSaveEnd();
        }

        private (Verdict Verdict, WarnedFile? File) Judge(Doc? doc, string path, bool older = false)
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
            // read-only and not known to be the user's: not checked out. Saving an
            // old file would write it and take the protection off
            if (readOnly && older && skipUnsafeSaves)
            {
                return (Verdict.Skip, new WarnedFile(path, "Read-only, from an older Inventor version: not checked out by you.", false, byUser));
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
                if ((batch.Running.Count > 0 || saveCommand != null) && ++batch.Rounds < (saveCommand != null ? MaxCommandRounds : MaxSaveRounds))
                {
                    WaitForSaveEnd();
                    return;
                }
                var done = batch;
                batch = null;
                // should the CAD program still touch a file after it reported
                // the save: only those it saved here, no other change is its own
                // not for one that left memory meanwhile: it is loaded afresh
                foreach (var f in done.Written.Where(stamps.ContainsKey))
                {
                    Stamp(f);
                }
                if (done.Left.Count > 0 || done.Older.Count > 0 || done.Command == SaveAllCommand)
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

        // A cancelled file ends Inventor's whole save. Nothing is saved by
        // itself after that: the user may have left files out in Inventor's own
        // list on purpose. One message offers what is still unsaved
        private void TellLeftOut(SaveBatch done)
        {
            var offered = new List<string>();
            var unticked = new Dictionary<string, string>(paths);
            var early = done.Left.Count > 0 || done.Older.Count > 0;
            // no number: Inventor stops asking at the first refusal
            var older = done.Older.Count == 0 ? "" : "Older files that are not checked out were left as they are.";
            // ended for good: not one that never reported its end
            if (done.Running.Count == 0 && saveCommand == null)
            {
                // only the two save commands offer anything: not Save As, not
                // saving while closing. A save of one part takes nothing along
                var candidates = (done.Command == SaveAllCommand ? host.UnsavedAll()
                    : done.Command == SaveOneCommand && done.Top != null && done.Top.EndsWith(".iam", StringComparison.OrdinalIgnoreCase) ? host.Unsaved(done.Top)
                    : Array.Empty<string>()).Where(p => !done.Left.ContainsKey(p) && !done.Older.Contains(p)).ToList();
                // Inventor's own Save Copy As for a read-only file ends a save too
                early |= candidates.Any(host.IsReadOnly);
                var notMine = new Dictionary<string, WarnedFile>(paths);
                offered = Allowed(candidates, done.Left, notMine);
                foreach (var p in offered)
                {
                    if (done.Aborted.Contains(p))
                    {
                        unticked[p] = "Its save was stopped.";
                    }
                    else if (docs.TryGetValue(p, out var d) && d.State != null && Private(d.State))
                    {
                        unticked[p] = "Outside your TeamCraft folder.";
                    }
                    else if (notMine.ContainsKey(p))
                    {
                        unticked[p] = Link == LinkState.Connected ? "Not checked out by you." : "TeamCraft is not running.";
                    }
                }
            }
            var files = Sorted(done.Left.Values);
            if (files.Count == 0 && offered.Count == 0)
            {
                if (older.Length > 0)
                {
                    Tell(older, done.Older.First());
                    Raise();
                }
                TellUnsafe(done, older, done.Older.FirstOrDefault());
                return;
            }
            if (!early)
            {
                // the save went through: what was left out of it is the user's choice
                var open = offered.Concat(files.Select(f => f.Path)).ToList();
                var line = $"Not saved yet: {Names(open)}.";
                TellUnsaved(line, open[0], open);
                Raise();
                TellUnsafe(done, line, open[0]);
                return;
            }
            var mine = files.Where(f => f.ByUser).ToList();
            var count = offered.Count + mine.Count;
            var first = offered.Count > 0 ? offered[0] : files[0].Path;
            var notCheckedOut = offered.Count == 0 && files.Count == 1 && files[0].CanCheckOut;
            var title = notCheckedOut ? $"{files[0].Name} was not saved: it is not checked out"
                : offered.Count > 0
                ? count == 1 ? $"{FileName(first)} is not saved yet" : $"{count} of your files are not saved yet"
                : files.Count == 1 ? $"{files[0].Name} was not saved" : $"{files.Count} files were not saved";
            // one file: the title has named it
            var summary = offered.Count > 0 ? count == 1 ? $"{title}." : $"{title}: {Names(offered.Concat(mine.Select(f => f.Path)))}"
                : notCheckedOut ? $"{title}."
                : files.Count == 1 ? $"{title}. {files[0].Reason}"
                : $"{title}: {Names(files.Select(f => f.Path))}";
            var notice = summary + (count == 0 ? " Only updated when opened, not changed by you." : "");
            var named = offered.Concat((count == 0 ? files : mine).Select(f => f.Path));
            TellUnsaved(notice, first, named);
            Raise();
            var news = mine.Any(f => !muted.Contains(f.Path));
            var ask = offered.Any(p => declined == null || !declined.Contains(p));
            if (done.Running.Count > 0 || (!news && !ask))
            {
                TellSavedAnyway(done, notice, first);
                return;
            }
            var one = files.Count == 1;
            string text;
            if (offered.Count > 0)
            {
                text = count == 1
                    ? "The save ended early. Your changes to this file are only open in Inventor until it is saved."
                    : "The save ended early. Your changes to these files are only open in Inventor until they are saved.";
                if (mine.Any(f => f.CanCheckOut))
                {
                    text += " Files that are not checked out can be saved after a check-out.";
                }
                else if (mine.Count > 0)
                {
                    text += " For files that cannot be saved, use Save Copy As to keep your changes.";
                }
            }
            else if (mine.Count == 0)
            {
                text = "Nothing you changed was left out. The save ended early, so other files are still unsaved.";
            }
            else if (files.Any(f => f.CanCheckOut))
            {
                text = one
                    ? "Check it out to keep your changes – it is saved right after. Until then they are only in the open window."
                    : "You have not checked them out in TeamCraft. Check out the ones you changed – they are saved right after. Until then your changes are only in the open window.";
            }
            else
            {
                text = one
                    ? "It cannot be saved over the file now. Your changes are only in the open window – use Save Copy As to keep them."
                    : "They cannot be saved over the files now. Your changes are only in the open window – use Save Copy As to keep them.";
            }
            if (older.Length > 0)
            {
                text += "\n\n" + older;
            }
            if (done.Unsafe.Count > 0)
            {
                text += "\n\n" + SavedAnyway(done);
            }
            // this message says it: no "is not checked out" for the same file after it
            foreach (var f in files)
            {
                if (docs.TryGetValue(f.Path, out var doc))
                {
                    doc.Warned = true;
                    doc.Unwarned = false;
                    toWarn.Remove(doc);
                }
            }
            var answer = host.Warn(new Warning(WarningKind.NotSaved, files, title, text, false) { Unsaved = offered, Unticked = unticked });
            if (disposed)
            {
                return;
            }
            if (answer.Choice == Choice.SaveOthers)
            {
                SaveWanted(offered.Where(p => answer.Paths == null ? !unticked.ContainsKey(p) : answer.Paths.Any(a => paths.Equals(a, p))).ToList());
                return;
            }
            if (answer.Choice == Choice.Continue)
            {
                declined ??= new HashSet<string>(paths);
                declined.UnionWith(offered);
            }
            Answered(answer, files, save: true);
        }

        // the user said which: all rules again, the dialog may have stood a while
        private void SaveWanted(List<string> wanted)
        {
            var unsaved = new HashSet<string>(host.UnsavedAll(), paths);
            wanted = wanted.Where(unsaved.Contains).ToList();
            if (wanted.Count == 0)
            {
                return;
            }
            var none = new Dictionary<string, WarnedFile>(paths);
            var saved = SaveOurselves(Allowed(wanted, none, none));
            var missed = wanted.Except(saved, paths).ToList();
            if (missed.Count == 0)
            {
                Tell($"Saved: {Names(saved)}.", wanted[0]);
            }
            else
            {
                TellUnsaved($"Not saved: {Names(missed)} – save again.", wanted[0], missed);
            }
            Raise();
        }

        // the ones a save may write now, by the same rules as Inventor's own
        // save; the others join the left out ones with their reason
        private List<string> Allowed(IEnumerable<string> candidates, IDictionary<string, WarnedFile> left, IDictionary<string, WarnedFile> unsafeOnes)
        {
            var allowed = new List<string>();
            foreach (var p in candidates)
            {
                docs.TryGetValue(p, out var doc);
                var (verdict, file) = Judge(doc, p);
                // saving a read-only file opens Inventor's Save Copy As
                if (verdict != Verdict.Skip && host.IsReadOnly(p))
                {
                    verdict = Verdict.Skip;
                    file = new WarnedFile(p, "Read-only: not checked out by you.", false, doc == null || doc.Changed);
                }
                if (verdict != Verdict.Skip)
                {
                    if (verdict == Verdict.Tell)
                    {
                        unsafeOnes[p] = file!;
                    }
                    allowed.Add(p);
                    continue;
                }
                left[p] = file!;
                if (doc != null)
                {
                    doc.NotSaved = true;
                }
            }
            return allowed;
        }

        // the files that were written
        private List<string> SaveOurselves(List<string> files)
        {
            if (files.Count == 0)
            {
                return files;
            }
            var written = resaved = new HashSet<string>(paths);
            bool all;
            try
            {
                all = host.SaveDocuments(files);
            }
            finally
            {
                resaved = null;
            }
            return files.Where(p => all || written.Contains(p)).ToList();
        }

        private static string Names(IEnumerable<string> files)
        {
            var names = files.Select(FileName).ToList();
            return string.Join(", ", names.Take(3)) + (names.Count > 3 ? $" and {names.Count - 3} more" : "");
        }

        // only those whose save was reported: of the others nobody knows
        private static List<string> SavedOf(SaveBatch done) => done.Unsafe.Keys.Where(p => !done.Running.Contains(p)).ToList();

        private string SavedAnyway(SaveBatch done) => Link == LinkState.Connected
            ? $"Saved, but not checked out by you: {Names(SavedOf(done))}."
            : $"Saved without a check, TeamCraft is not running: {Names(SavedOf(done))}.";

        // where no dialog carries it: a line in the panel, after what is there
        private void TellSavedAnyway(SaveBatch done, string? notice, string? about)
        {
            var saved = SavedOf(done);
            if (saved.Count == 0)
            {
                return;
            }
            if (string.IsNullOrEmpty(notice))
            {
                Tell(SavedAnyway(done), about ?? saved[0]);
            }
            else if (unsavedNamed != null)
            {
                // once the named files are saved, only the second part holds
                TellUnsaved(notice + " " + SavedAnyway(done), about ?? saved[0], unsavedNamed, SavedAnyway(done));
            }
            else
            {
                Tell(notice + " " + SavedAnyway(done), about ?? saved[0]);
            }
            Raise();
        }

        private void TellUnsafe(SaveBatch done, string? notice = null, string? about = null)
        {
            var connected = Link == LinkState.Connected;
            var files = Sorted(done.Unsafe.Values.Where(f => !muted.Contains(f.Path) && (connected || !toldOffline.Contains(f.Path))));
            if (files.Count == 0 || done.Running.Count > 0)
            {
                // muted, told once already, or a save that never ended
                TellSavedAnyway(done, notice, about);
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
                TellUnsaved($"{FileName(doc.Path)} is checked out now, but not saved – save it to keep your changes.", doc.Path, new[] { doc.Path });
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
                Aborted = new HashSet<string>(paths);
                Older = new HashSet<string>(paths);
            }

            /// <summary>Unchanged files of an older Inventor version the save was refused for.</summary>
            public HashSet<string> Older { get; }

            /// <summary>Files the CAD program reported as saved.</summary>
            public HashSet<string> Written { get; }

            /// <summary>The save command that was running, if the CAD program told.</summary>
            public string? Command { get; set; }

            /// <summary>The document the user saved (<c>TopLevelSaveFileName</c>).</summary>
            public string? Top { get; set; }

            /// <summary>Files allowed here whose save was stopped all the same.</summary>
            public HashSet<string> Aborted { get; }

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
