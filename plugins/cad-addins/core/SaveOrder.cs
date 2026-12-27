// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Linq;

namespace TeamCraft.Cad
{
    /// <summary>
    /// The rules a CAD shell follows when it saves and reloads documents, by
    /// file path alone (no CAD program): the order, the folders whose files are
    /// not the user's to save, and what a reload would throw away.
    /// </summary>
    public static class SaveOrder
    {
        private static readonly StringComparer Paths = StringComparer.OrdinalIgnoreCase;

        /// <summary>
        /// <paramref name="changed"/> in the order to save: a file after every
        /// changed file it uses. <paramref name="uses"/> gives what a file
        /// uses, directly or through others; only changed files are asked.
        /// Each file once, a cycle ends where it started.
        /// </summary>
        public static IReadOnlyList<string> Order(IEnumerable<string> changed, Func<string, IEnumerable<string>> uses)
        {
            var files = changed.Distinct(Paths).ToList();
            var names = files.ToDictionary(f => f, f => f, Paths);
            var seen = new HashSet<string>(Paths);
            var order = new List<string>(files.Count);
            void Visit(string file)
            {
                if (!seen.Add(file))
                {
                    return;
                }
                foreach (var used in uses(file))
                {
                    if (names.TryGetValue(used, out var other))
                    {
                        Visit(other);
                    }
                }
                order.Add(file);
            }
            foreach (var f in files)
            {
                Visit(f);
            }
            return order;
        }

        /// <summary>
        /// The documents a reload of <paramref name="stale"/> touches: they and
        /// all that use them. A document never saved has no name yet, so it is
        /// told from others only by itself – never by its empty name.
        /// </summary>
        public static IReadOnlyList<T> WithUsers<T>(IEnumerable<T> stale, Func<T, IEnumerable<T>> users, Func<T, string> name)
            where T : class
        {
            var names = new HashSet<string>(Paths);
            var unnamed = new HashSet<T>();
            var all = new List<T>();
            void Add(T document)
            {
                var n = name(document);
                if (string.IsNullOrEmpty(n) ? unnamed.Add(document) : names.Add(n))
                {
                    all.Add(document);
                }
            }
            foreach (var d in stale)
            {
                Add(d);
            }
            // grows while it is walked
            for (var i = 0; i < all.Count; i++)
            {
                foreach (var user in users(all[i]))
                {
                    Add(user);
                }
            }
            return all;
        }

        /// <summary><paramref name="path"/> lies in one of the <paramref name="folders"/> (Windows paths).</summary>
        public static bool IsUnder(string path, IEnumerable<string> folders)
        {
            var file = path.Replace('/', '\\');
            foreach (var folder in folders)
            {
                var dir = (folder ?? "").Replace('/', '\\').TrimEnd('\\');
                if (dir.Length > 0 && file.StartsWith(dir + "\\", StringComparison.OrdinalIgnoreCase))
                {
                    return true;
                }
            }
            return false;
        }

        /// <summary>
        /// The changed files whose changes a reload throws away: the ones not
        /// held by a window that stays open (<paramref name="kept"/>).
        /// </summary>
        public static IReadOnlyList<string> Lost(IEnumerable<string> changed, IEnumerable<string> kept)
        {
            var stay = new HashSet<string>(kept, Paths);
            return changed.Where(f => !stay.Contains(f)).Distinct(Paths).ToList();
        }
    }
}
