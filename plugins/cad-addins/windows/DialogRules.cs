// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Linq;

namespace TeamCraft.Cad.Windows
{
    /// <summary>A file TeamCraft fetched again while it is open in the CAD program.</summary>
    public sealed class ReloadFile
    {
        /// <summary>A file, and whether the open document has changes that are not saved.</summary>
        public ReloadFile(string path, bool unsaved)
        {
            Path = path;
            Unsaved = unsaved;
        }

        /// <summary>The file.</summary>
        public string Path { get; }

        /// <summary>Loading it again would discard changes.</summary>
        public bool Unsaved { get; }

        /// <summary>The file name.</summary>
        public string Name => CadSession.FileName(Path);
    }

    /// <summary>
    /// What the dialogs decide: order, preselection, button texts and the
    /// answer. No window system, so it is tested on any system.
    /// </summary>
    public static class DialogRules
    {
        /// <summary>For this long after a dialog appeared, Enter and Space do nothing: the user may still be typing in the CAD program.</summary>
        public static readonly TimeSpan KeyGuard = TimeSpan.FromMilliseconds(500);

        /// <summary>The check box that mutes a warning.</summary>
        public const string MuteLabel = "Don't show again for these files while Inventor is open";

        /// <summary><see cref="MuteLabel"/> for a warning about one file.</summary>
        public const string MuteOneLabel = "Don't show again for this file while Inventor is open";

        /// <summary>
        /// Where a small window beside the model opens (screen pixels): top
        /// left inside the drawing area <paramref name="view"/>, so it covers
        /// no docked panel and no ribbon; in an area too small for it, at the
        /// area's corner. <paramref name="chosen"/> is where the user last put
        /// it, from the area's corner: a place that was inside the area
        /// (<paramref name="inside"/>) stays inside it also when the area
        /// shrank, one outside stays on the <paramref name="screen"/>.
        /// </summary>
        public static Point BesideModel(Rectangle view, Size window, Size? chosen, bool inside, Rectangle screen, int margin)
        {
            var offset = chosen ?? new Size(margin, margin);
            var area = chosen == null || inside ? view : screen;
            return new Point(
                Within(view.Left + offset.Width, area.Left, area.Right - window.Width),
                Within(view.Top + offset.Height, area.Top, area.Bottom - window.Height));
        }

        // the start of the area wins when the window does not fit
        private static int Within(int at, int min, int max) => Math.Max(min, Math.Min(at, max));

        /// <summary>Enter or Space is ignored: too soon, or the key is still held down from before.</summary>
        public static bool KeyIgnored(TimeSpan sinceShown, bool repeated) => repeated || sinceShown < KeyGuard;

        /// <summary>
        /// The files in two groups: those to show first, and those only the CAD
        /// program changed (shown folded). When the user changed none of them,
        /// all are in the first group.
        /// </summary>
        public static (IReadOnlyList<WarnedFile> Main, IReadOnlyList<WarnedFile> ByCad) Split(IReadOnlyList<WarnedFile> files)
        {
            var anyByUser = files.Any(f => f.ByUser);
            return (Sort(files.Where(f => f.ByUser || !anyByUser)), Sort(files.Where(f => anyByUser && !f.ByUser)));
        }

        private static IReadOnlyList<WarnedFile> Sort(IEnumerable<WarnedFile> files) =>
            files.OrderByDescending(f => f.CanCheckOut).ThenBy(f => f.Name, StringComparer.OrdinalIgnoreCase).ToList();

        /// <summary>
        /// The files ticked when the dialog opens: what can be checked out and
        /// the user changed; all that can be checked out when that is nothing.
        /// </summary>
        public static IReadOnlyList<string> Preselected(IReadOnlyList<WarnedFile> files)
        {
            var (main, _) = Split(files);
            return main.Where(f => f.CanCheckOut).Select(f => f.Path).ToList();
        }

        /// <summary>
        /// The check-out button. After a save left files out, the session saves
        /// them once they are checked out, and the button says so.
        /// </summary>
        public static string CheckOutLabel(WarningKind kind, int selected, int total)
        {
            var what = kind == WarningKind.NotSaved ? "Check out and save" : "Check out";
            return selected == 0 || total == 1 ? what : selected == 1 ? what + " 1 file" : $"{what} {selected} files";
        }

        /// <summary>
        /// What happens to the files the button does not include; <c>null</c>
        /// when it includes all, or none can be checked out (the text says that).
        /// </summary>
        public static string? Remainder(IReadOnlyList<WarnedFile> files)
        {
            var can = files.Count(f => f.CanCheckOut);
            if (files.Count < 2 || can == 0)
            {
                return null;
            }
            var parts = new List<string>();
            if (can < files.Count)
            {
                parts.Add($"{can} of {files.Count} files can be checked out, {files.Count - can} cannot.");
            }
            var folded = Split(files).ByCad.Count(f => f.CanCheckOut);
            if (folded > 0)
            {
                parts.Add(folded == 1
                    ? "1 file that only Inventor changed is not ticked."
                    : $"{folded} files that only Inventor changed are not ticked.");
            }
            return parts.Count == 0 ? null : string.Join(" ", parts);
        }

        /// <summary>
        /// With one file, the line below the text: only what the title and the
        /// text do not say yet, <c>null</c> when that is nothing.
        /// </summary>
        public static string? SingleLine(Warning w)
        {
            var file = w.Files[0];
            var reason = file.Reason.TrimEnd('.');
            var said = Has(w.Title, reason) || Has(w.Text, reason);
            if (Has(w.Title, file.Name) || Has(w.Text, file.Name))
            {
                return said ? null : file.Reason;
            }
            return said ? file.Name : file.Name + ": " + file.Reason;
        }

        private static bool Has(string text, string part) => text.IndexOf(part, StringComparison.OrdinalIgnoreCase) >= 0;

        /// <summary>The button that saves the ticked files.</summary>
        public static string SaveLabel(int selected) => selected == 0 ? "Save" : selected == 1 ? "Save 1 file" : $"Save {selected} files";

        /// <summary>The line that folds and unfolds the files only the CAD program changed.</summary>
        public static string ByCadHeader(int count, int selected, bool open) =>
            (open ? "▾ " : "▸ ") + (count == 1 ? "1 file changed by Inventor, not by you" : $"{count} files changed by Inventor, not by you")
            + (selected > 0 ? $" ({selected} selected)" : "");

        /// <summary>
        /// The answer for a button. A check-out names the ticked files in the
        /// warning's order; with none ticked it is <see cref="Choice.Continue"/>.
        /// </summary>
        public static Answer Reply(Choice choice, IReadOnlyList<WarnedFile> files, ICollection<string> selected, bool mute, IReadOnlyList<string>? unsaved = null)
        {
            if (choice == Choice.SaveOthers && unsaved != null)
            {
                var ticked = unsaved.Where(selected.Contains).ToList();
                return ticked.Count == 0 ? new Answer(Choice.Continue, null, mute) : new Answer(Choice.SaveOthers, ticked, mute);
            }
            if (choice != Choice.CheckOut)
            {
                return new Answer(choice, null, mute);
            }
            var paths = files.Where(f => f.CanCheckOut && selected.Contains(f.Path)).Select(f => f.Path).ToList();
            return paths.Count == 0 ? new Answer(Choice.Continue, null, mute) : new Answer(Choice.CheckOut, paths, mute);
        }

        /// <summary>Files to pick from, by name, then by folder.</summary>
        public static IReadOnlyList<string> SortPaths(IReadOnlyList<string> paths) =>
            paths.OrderBy(CadSession.FileName, StringComparer.OrdinalIgnoreCase).ThenBy(p => p, StringComparer.OrdinalIgnoreCase).ToList();

        /// <summary>How many of the files are picked.</summary>
        public static string PickedText(int picked, int total) => $"{picked} of {total} selected";

        /// <summary>The files with unsaved changes first, then by name.</summary>
        public static IReadOnlyList<ReloadFile> Sort(IReadOnlyList<ReloadFile> files) =>
            files.OrderByDescending(f => f.Unsaved).ThenBy(f => f.Name, StringComparer.OrdinalIgnoreCase).ToList();

        /// <summary>What happened, in one line.</summary>
        public static string ReloadTitle(int count) =>
            count == 1 ? "TeamCraft got a newer version of 1 open file" : $"TeamCraft got newer versions of {count} open files";

        /// <summary>What to do.</summary>
        public static string ReloadText(int count, int reloaded = 0) =>
            (count == 1 ? "Reload it to work with the new version." : "Reload them to work with the new versions.")
            + (reloaded > count ? " Files that use " + (count == 1 ? "it" : "them") + " are reloaded too." : "");

        /// <summary>What would be lost; <c>null</c> when nothing would.</summary>
        public static string? ReloadLoss(IReadOnlyList<ReloadFile> files)
        {
            var n = files.Count(f => f.Unsaved);
            if (n == 0)
            {
                return null;
            }
            return n == 1
                ? "1 file has unsaved changes. Reloading discards them for good."
                : $"{n} files have unsaved changes. Reloading discards them for good.";
        }

        /// <summary>The reload button.</summary>
        public static string ReloadLabel(IReadOnlyList<ReloadFile> files) =>
            (ReloadLoss(files) == null ? "Reload " : "Discard changes and reload ")
            + (files.Count == 1 ? "1 file" : $"{files.Count} files");

        /// <summary>Enter reloads only when nothing gets lost; otherwise it means <em>Not now</em>.</summary>
        public static bool ReloadIsDefault(IReadOnlyList<ReloadFile> files) => ReloadLoss(files) == null;

        /// <summary>What the save option does, as it is set.</summary>
        public static string SkipConsequence(bool skip) => skip
            ? "Saving writes only files that are checked out; changes to the others stay unsaved in Inventor."
            : "Saving writes every file; changes to files that are not checked out cannot be checked in.";
    }
}
