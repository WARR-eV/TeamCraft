// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;

namespace TeamCraft.Cad
{
    /// <summary>
    /// The desktop app asks to open an assembly of its working folder in a
    /// model state and a design view (<c>open</c>). Read, not checked yet:
    /// <see cref="OpenRules.Refusal"/> decides whether the add-in does it.
    /// </summary>
    public sealed class OpenRequest : Incoming
    {
        /// <summary>Reads an <c>open</c>.</summary>
        public OpenRequest(long id, string path, string folder, string? project, string? modelState, string? designView)
        {
            Id = id;
            Path = path;
            Folder = folder;
            Project = project;
            ModelState = modelState;
            DesignView = designView;
        }

        /// <summary>The request's id, repeated in the answers.</summary>
        public long Id { get; }

        /// <summary>The assembly file.</summary>
        public string Path { get; }

        /// <summary>The desktop app's working folder.</summary>
        public string Folder { get; }

        /// <summary>The project file the assembly belongs to; <c>null</c> when it has none.</summary>
        public string? Project { get; }

        /// <summary>The model state; <c>null</c> when none was chosen.</summary>
        public string? ModelState { get; }

        /// <summary>The design view; <c>null</c> when none was chosen.</summary>
        public string? DesignView { get; }
    }

    /// <summary>
    /// Which <c>open</c> the add-in takes: only the absolute path of an
    /// assembly inside the working folder the desktop app names, only names
    /// that cannot change the document name they become a part of, and only
    /// while the CAD program works with the project the assembly belongs to.
    /// All of it on the text alone, so it is the same rule on every system.
    /// </summary>
    public static class OpenRules
    {
        /// <summary>Longest name of a model state or design view (UTF-8 bytes).</summary>
        public const int MaxName = 512;

        /// <summary>The model state every assembly has; a file name without a model state opens it.</summary>
        public const string Primary = "[Primary]";

        /// <summary>The only files with a choice.</summary>
        public const string AssemblyExtension = ".iam";

        private static readonly char[] Separators = { '\\', '/' };

        // never part of a file name on Windows; < and > are how a full
        // document name carries a model state, a colon starts another stream
        private static readonly char[] Reserved = { '<', '>', ':', '"', '|', '?', '*' };

        /// <summary>
        /// Why the add-in does not take <paramref name="open"/>, as a sentence
        /// the desktop app can show; <c>null</c> when it takes it.
        /// <paramref name="activeProject"/> is the project file the CAD
        /// program works with now.
        /// </summary>
        public static string? Refusal(OpenRequest open, string? activeProject)
        {
            if (!InsideFolder(open.Path, open.Folder))
            {
                return "The add-in opens only files of the TeamCraft working folder.";
            }
            var name = CadSession.FileName(open.Path);
            if (!name.EndsWith(AssemblyExtension, StringComparison.OrdinalIgnoreCase))
            {
                return $"{name} is not an Inventor assembly.";
            }
            if (!UsableName(open.ModelState) || !UsableName(open.DesignView))
            {
                return $"The model state or design view of {name} has a name the add-in does not pass on.";
            }
            if (open.Project != null && !SamePath(open.Project, activeProject))
            {
                return $"Inventor works with another project file than {CadSession.FileName(open.Project)}.";
            }
            return null;
        }

        /// <summary>
        /// A name the add-in passes on: <c>null</c> (none chosen), or 1 to
        /// <see cref="MaxName"/> bytes without control characters and without
        /// <c>&lt;</c> and <c>&gt;</c>, which would change the full document name.
        /// </summary>
        public static bool UsableName(string? name) =>
            name == null
            || (name.Length > 0
                && !name.Any(c => char.IsControl(c) || c == '<' || c == '>')
                && Encoding.UTF8.GetByteCount(name) <= MaxName);

        /// <summary>
        /// <paramref name="path"/> is the absolute path of something below
        /// <paramref name="folder"/>: it starts with the folder's parts
        /// (ignoring case, as Windows does) and every part is a plain name –
        /// no <c>..</c>, no second colon. TeamCraft's own folder
        /// <c>.teamcraft</c> does not count.
        /// </summary>
        public static bool InsideFolder(string? path, string? folder)
        {
            var file = Parts(path);
            var root = Parts(folder);
            if (file == null || root == null || file.Count <= root.Count)
            {
                return false;
            }
            for (var i = 0; i < root.Count; i++)
            {
                if (!string.Equals(root[i], file[i], StringComparison.OrdinalIgnoreCase))
                {
                    return false;
                }
            }
            return !string.Equals(file[root.Count], ".teamcraft", StringComparison.OrdinalIgnoreCase);
        }

        /// <summary>The model state to name when opening: <c>null</c> for <see cref="Primary"/>, which the plain file name opens.</summary>
        public static string? StateToName(string? modelState) => modelState == Primary ? null : modelState;

        /// <summary>The choice in words: <c>model state X and design view Y</c>; empty when nothing was chosen.</summary>
        public static string Describe(string? modelState, string? designView)
        {
            var parts = new List<string>();
            if (modelState != null)
            {
                parts.Add($"model state {modelState}");
            }
            if (designView != null)
            {
                parts.Add($"design view {designView}");
            }
            return string.Join(" and ", parts);
        }

        private static bool SamePath(string a, string? b) =>
            b != null && string.Equals(a.Replace('/', '\\'), b.Replace('/', '\\'), StringComparison.OrdinalIgnoreCase);

        // The parts of an absolute path, what it starts at first: the drive
        // (C:), a share (\\) or the root (/). null when it is not one, or a
        // part is no plain name.
        private static List<string>? Parts(string? path)
        {
            if (!Protocol.Usable(path))
            {
                return null;
            }
            var text = path!;
            var parts = new List<string>();
            int from;
            if (text.Length > 2 && IsDriveLetter(text[0]) && text[1] == ':' && Separators.Contains(text[2]))
            {
                parts.Add(text.Substring(0, 2));
                from = 3;
            }
            else if (text.StartsWith("\\\\", StringComparison.Ordinal))
            {
                parts.Add("\\\\");
                from = 2;
            }
            else if (text[0] == '/')
            {
                parts.Add("/");
                from = 1;
            }
            else
            {
                return null;
            }
            // the working folder may be a drive (D:\) or end with a separator
            var rest = text.Substring(from).TrimEnd(Separators);
            if (rest.Length == 0)
            {
                return parts;
            }
            foreach (var part in rest.Split(Separators))
            {
                if (!PlainName(part))
                {
                    return null;
                }
                parts.Add(part);
            }
            return parts;
        }

        private static bool IsDriveLetter(char c) => (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z');

        // no empty part, none of the reserved characters, and none that ends
        // in a dot or a space: Windows drops those, and "." and ".." move
        private static bool PlainName(string part) =>
            part.Length > 0
            && part.IndexOfAny(Reserved) < 0
            && part[part.Length - 1] != '.'
            && part[part.Length - 1] != ' ';
    }
}
