// SPDX-License-Identifier: MPL-2.0
using TeamCraft.Cad;

namespace TeamCraft.InventorAddIn
{
    /// <summary>The tooltips of the ribbon: what a button does, and why it is gray.</summary>
    internal static class RibbonText
    {
        /// <summary>The tooltip: what happens, and for a gray button why.</summary>
        public static string Tip(string what, string? why) => why == null ? what : what + "\n\nNot available: " + why;

        /// <summary>Why the desktop app cannot be asked for anything; <c>null</c> when it can.</summary>
        public static string? NoLink(LinkState link) => link switch
        {
            LinkState.Connected => null,
            LinkState.Connecting => "Connecting to TeamCraft…",
            LinkState.Refused => "TeamCraft does not accept this version of the add-in.",
            _ => "TeamCraft is not running.",
        };

        /// <summary>Why a button for the active document is gray; <c>null</c> when it is not.</summary>
        public static string? Why(string action, LinkState link, DocView? doc, bool enabled)
        {
            if (enabled)
            {
                return null;
            }
            var noLink = NoLink(link);
            if (noLink != null)
            {
                return noLink;
            }
            if (doc == null)
            {
                return "No saved file is active.";
            }
            var s = doc.State;
            if (s == null)
            {
                return "TeamCraft has not told the state of this file yet.";
            }
            if (action == "new_item")
            {
                return s.Managed ? "This file is in TeamCraft already." : "This file is not in your TeamCraft folder.";
            }
            if (!s.Managed)
            {
                return "This file is not a file of a TeamCraft revision.";
            }
            if (action == "check_in")
            {
                return s.LockBy == null ? "You have not checked it out." : $"Checked out by {s.LockBy}.";
            }
            if (action == "check_out")
            {
                if (s.LockMe)
                {
                    return "You have checked it out already.";
                }
                return s.LockBy != null ? $"Checked out by {s.LockBy}." : s.EditWhy ?? s.Summary;
            }
            return s.Summary;
        }
    }
}
