// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Linq;

namespace TeamCraft.Cad
{
    /// <summary>
    /// The CAD program's half of the panel's file list: showing files in the
    /// model and opening them. Nothing here changes or saves a document.
    /// </summary>
    public interface IModelPicker
    {
        /// <summary>The active document is an assembly that uses one of these files. Asked on every double click and menu: quick.</summary>
        bool CanSelect(IReadOnlyList<string> paths);

        /// <summary>
        /// Selects every occurrence of these files in the active assembly and
        /// brings them into view; returns how many were selected.
        /// </summary>
        int SelectInModel(IReadOnlyList<string> paths);

        /// <summary>Opens the file in a window and makes it active; <c>false</c> when the CAD program did not.</summary>
        bool Open(string path);
    }

    /// <summary>The rules of the panel's file list: what a search finds, where a file is, which drawing belongs to it.</summary>
    public static class PanelSearch
    {
        /// <summary>The default name of the TeamCraft working folder.</summary>
        public const string WorkingFolder = "TeamCraft";

        /// <summary>
        /// Every word of <paramref name="query"/> is in one of the
        /// <paramref name="fields"/> (not necessarily the same one), in any case.
        /// </summary>
        public static bool Matches(string? query, params string?[] fields) =>
            (query ?? "").Split(new[] { ' ', '\t' }, StringSplitOptions.RemoveEmptyEntries)
                .All(word => fields.Any(f => f != null && f.IndexOf(word, StringComparison.OrdinalIgnoreCase) >= 0));

        /// <summary>
        /// The folder of <paramref name="path"/>, short: from below the folder
        /// named <see cref="WorkingFolder"/>, else from the folder of the
        /// <paramref name="project"/>, else its last two folders.
        /// </summary>
        public static string Folder(string path, string? project = null)
        {
            var parts = path.Split(new[] { '\\', '/' }, StringSplitOptions.RemoveEmptyEntries);
            var folders = parts.Take(Math.Max(0, parts.Length - 1)).ToList();
            var root = folders.FindLastIndex(f => string.Equals(f, WorkingFolder, StringComparison.OrdinalIgnoreCase));
            if (root >= 0)
            {
                return root == folders.Count - 1 ? WorkingFolder : string.Join("\\", folders.Skip(root + 1));
            }
            var at = string.IsNullOrEmpty(project) ? -1 : folders.FindLastIndex(f => string.Equals(f, project, StringComparison.OrdinalIgnoreCase));
            if (at >= 0)
            {
                return string.Join("\\", folders.Skip(at));
            }
            return folders.Count <= 2 ? string.Join("\\", folders) : "…\\" + string.Join("\\", folders.Skip(folders.Count - 2));
        }

        /// <summary>
        /// The drawing of a part, assembly or presentation: the <c>.idw</c> or
        /// <c>.dwg</c> of the same name beside it; <c>null</c> when there is none.
        /// </summary>
        public static string? DrawingOf(string path, Func<string, bool> exists)
        {
            var dot = path.LastIndexOf('.');
            var kind = dot < 0 ? "" : path.Substring(dot).ToUpperInvariant();
            if (kind != ".IPT" && kind != ".IAM" && kind != ".IPN")
            {
                return null;
            }
            var stem = path.Substring(0, dot);
            return new[] { stem + ".idw", stem + ".dwg" }.FirstOrDefault(exists);
        }
    }
}
