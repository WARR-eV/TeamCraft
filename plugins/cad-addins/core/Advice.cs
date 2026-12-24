// SPDX-License-Identifier: MPL-2.0
namespace TeamCraft.Cad
{
    /// <summary>The one next step the panel offers for a document.</summary>
    public enum DocStep
    {
        /// <summary>Nothing to do.</summary>
        None,

        /// <summary><em>Check out</em>.</summary>
        CheckOut,

        /// <summary><em>Save and check in</em>.</summary>
        CheckIn,

        /// <summary><em>Get latest</em>.</summary>
        GetLatest,

        /// <summary><em>New item from file</em>.</summary>
        NewItem,

        /// <summary><em>Show in TeamCraft</em>, where a conflict is solved.</summary>
        Show,
    }

    /// <summary>Why a document needs the user's attention; the worst one counts.</summary>
    public enum Attention
    {
        /// <summary>It does not.</summary>
        None,

        /// <summary>A file in the working folder that is not in TeamCraft yet: others cannot open what uses it.</summary>
        NotInTeamCraft,

        /// <summary>The server has a newer version, or has it in another folder.</summary>
        Outdated,

        /// <summary>TeamCraft got a newer version; the CAD program still shows the one it loaded before.</summary>
        OldInCad,

        /// <summary>Changed, but not checked out by the user: the change cannot be checked in.</summary>
        ChangedNotMine,

        /// <summary>The last save left it out, because it is not checked out.</summary>
        NotSaved,

        /// <summary>Changed here and on the server.</summary>
        Conflict,
    }

    /// <summary>What the panel says about a document and offers for it. The state comes from the desktop app; these rules only choose words and order.</summary>
    public static class Advice
    {
        /// <summary>The local file is behind the server or missing.</summary>
        public static bool Behind(DocState s) => s.File == "outdated" || s.File == "conflict" || s.File == "missing";

        /// <summary>Why the document needs attention.</summary>
        public static Attention AttentionOf(DocState? s, bool changed, bool notSaved, bool oldInCad)
        {
            if (s?.File == "conflict")
            {
                return Attention.Conflict;
            }
            // saving is refused and nothing else helps before the reload
            if (oldInCad)
            {
                return Attention.OldInCad;
            }
            if (notSaved)
            {
                return Attention.NotSaved;
            }
            if (s != null && s.WarnOnChange && (changed || s.File == "modified"))
            {
                return Attention.ChangedNotMine;
            }
            if (s == null)
            {
                return Attention.None;
            }
            if (s.Unmanaged == "new")
            {
                return Attention.NotInTeamCraft;
            }
            return s.Managed && (Behind(s) || s.File == "moved") ? Attention.Outdated : Attention.None;
        }

        /// <summary>What the panel says about a file that was replaced on disk.</summary>
        public static string ReloadReason(bool unsavedChanges) => unsavedChanges
            ? "A newer file is on disk. Use Save Copy As to keep your changes, then reload."
            : "A newer file is on disk. Reload to see it.";

        /// <summary>The next step for a document whose state is known.</summary>
        public static DocStep StepOf(DocState? s, bool changed, bool oldInCad = false)
        {
            // the reload comes first (its own button), except where a conflict is shown
            if (s == null || (oldInCad && s.File != "conflict"))
            {
                return DocStep.None;
            }
            if (!s.Managed)
            {
                return s.Unmanaged == "new" ? DocStep.NewItem : DocStep.None;
            }
            switch (s.File)
            {
                case "conflict":
                    return DocStep.Show;
                case "outdated":
                case "missing":
                case "moved":
                    return DocStep.GetLatest;
            }
            if (s.LockMe)
            {
                return changed || s.File == "modified" || s.File == "new" || s.File == "moved_locally" ? DocStep.CheckIn : DocStep.None;
            }
            return s.EditCheckOut ? DocStep.CheckOut : DocStep.None;
        }

        /// <summary>The state in a few words, for the heading in the panel.</summary>
        public static string Headline(DocState s)
        {
            if (!s.Managed)
            {
                return s.Unmanaged == "new" ? "Not in TeamCraft yet" : "Not in your TeamCraft folder";
            }
            if (s.File == "conflict")
            {
                return "Changed here and on the server";
            }
            if (s.LockMe)
            {
                return "Checked out by you";
            }
            if (s.LockBy != null)
            {
                return $"Checked out by {s.LockBy}";
            }
            switch (s.Lifecycle)
            {
                case "released":
                    return "Released";
                case "in_review":
                    return "In review";
                case "obsolete":
                    return "Obsolete";
            }
            return "Not checked out";
        }
    }
}
