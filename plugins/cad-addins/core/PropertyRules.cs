// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace TeamCraft.Cad
{
    /// <summary>What "Update properties" proposes and what it must not touch.</summary>
    public static class PropertyRules
    {
        /// <summary>
        /// The items that more than one open part or assembly belongs to: which
        /// of them carries the item's number and name TeamCraft does not say.
        /// Drawings do not count.
        /// </summary>
        public static ISet<string> SharedItems(IEnumerable<KeyValuePair<string, DocState?>> documents) =>
            new HashSet<string>(
                documents.Where(d => d.Value?.Item != null && IsModel(d.Key))
                    .GroupBy(d => d.Value!.Item!, StringComparer.OrdinalIgnoreCase)
                    .Where(g => g.Select(d => d.Key).Distinct(StringComparer.OrdinalIgnoreCase).Count() > 1)
                    .Select(g => g.Key),
                StringComparer.OrdinalIgnoreCase);

        /// <summary>Why nothing may be written into a document; <c>null</c> when it may.</summary>
        public static string? Blocked(DocState? s, bool oldInCad)
        {
            if (s == null)
            {
                return "TeamCraft has not told the state of this file.";
            }
            if (!s.Managed)
            {
                return "Not a file of a TeamCraft revision.";
            }
            if (!s.LockMe)
            {
                return s.LockBy != null ? $"Checked out by {s.LockBy}." : "You have not checked it out.";
            }
            if (s.File == "conflict")
            {
                return "Changed here and on the server.";
            }
            if (s.File == "outdated" || s.File == "missing")
            {
                return "The server has a newer version – get it first.";
            }
            if (s.File == "moved" || s.File == "clash")
            {
                return "The file is in another place on the server – see TeamCraft.";
            }
            if (oldInCad)
            {
                return "TeamCraft replaced the file – load it again first.";
            }
            return s.EditOk ? null : s.EditWhy ?? s.Summary;
        }

        /// <summary>
        /// What the dialog shows for a document; <c>null</c> when there is
        /// nothing to say (no file of TeamCraft, or nothing differs).
        /// </summary>
        public static PropertyPlan? Plan(string path, DocState? state, bool oldInCad, PropertyRead read, ISet<string> sharedItems)
        {
            if (state == null || !state.Managed)
            {
                return null;
            }
            if (read.Skip != null)
            {
                return new PropertyPlan(path, read.Skip, Array.Empty<PropertyRow>());
            }
            var shared = state.Item != null && IsModel(path) && sharedItems.Contains(state.Item);
            var rows = new List<PropertyRow>();
            void Compare(PropertyField field, string? wanted)
            {
                // TeamCraft knowing nothing never empties a property
                if (string.IsNullOrWhiteSpace(wanted) || !read.Values.TryGetValue(field, out var now) || Same(now, wanted!))
                {
                    return;
                }
                // a description, title or project somebody wrote is only proposed
                var ticked = (field != PropertyField.Description && field != PropertyField.Title && field != PropertyField.Project) || string.IsNullOrWhiteSpace(now);
                string? note = null;
                if (shared && field != PropertyField.Revision && field != PropertyField.Project)
                {
                    ticked = false;
                    note = "Several open models belong to this item.";
                }
                rows.Add(new PropertyRow(field, now, wanted!.Trim(), ticked, note));
            }
            Compare(PropertyField.PartNumber, state.Item);
            Compare(PropertyField.Revision, state.Revision);
            Compare(PropertyField.Description, state.Name);
            Compare(PropertyField.Title, state.Name);
            Compare(PropertyField.Project, state.Project);
            return rows.Count == 0 ? null : new PropertyPlan(path, Blocked(state, oldInCad), rows);
        }

        /// <summary>
        /// Checked again right before writing: of the rows the user ticked, those
        /// that are still the same difference in a document that may still be
        /// written. <paramref name="why"/> names what was left out.
        /// </summary>
        public static IReadOnlyList<PropertyRow> StillValid(IReadOnlyList<PropertyRow> ticked, PropertyPlan? now, out string? why)
        {
            if (now?.Blocked != null)
            {
                why = now.Blocked;
                return Array.Empty<PropertyRow>();
            }
            var valid = ticked.Where(t => now != null && now.Rows.Any(r => r.Field == t.Field && r.Old == t.Old && r.New == t.New)).ToList();
            why = valid.Count == ticked.Count ? null : "Changed since the list was made – open it again.";
            return valid;
        }

        /// <summary>
        /// Writes all or nothing: when <paramref name="apply"/> fails,
        /// <paramref name="undo"/> takes it back and the error goes on; when
        /// that fails too, it is a <see cref="PartlyWrittenException"/>.
        /// </summary>
        public static void AllOrNothing(Action apply, Action undo)
        {
            try
            {
                apply();
            }
            catch (Exception failed)
            {
                try
                {
                    undo();
                }
#pragma warning disable CA1031 // whatever the CAD program throws
                catch (Exception also)
                {
                    throw new PartlyWrittenException(failed, also);
                }
#pragma warning restore CA1031
                throw;
            }
        }

        /// <summary>What the dialog says about a document whose write failed.</summary>
        public static string Failed(Exception e) => e is PartlyWrittenException
            ? "Partly changed! Close it without saving to get the old values."
            : "Inventor did not accept the change – nothing was written.";

        // as TeamCraft compares design properties: case and runs of spaces do not count
        private static bool Same(string a, string b) => string.Equals(Words(a), Words(b), StringComparison.OrdinalIgnoreCase);

        private static string Words(string s) => string.Join(" ", s.Split((char[]?)null, StringSplitOptions.RemoveEmptyEntries));

        private static bool IsModel(string path)
        {
            var end = Path.GetExtension(path);
            return end.Equals(".ipt", StringComparison.OrdinalIgnoreCase) || end.Equals(".iam", StringComparison.OrdinalIgnoreCase);
        }
    }
}
