// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Linq;

namespace TeamCraft.Cad.Windows
{
    /// <summary>Where the panel stands with the desktop app and its server.</summary>
    public enum PanelLink
    {
        /// <summary>Connected, signed in, server answers.</summary>
        Connected,

        /// <summary>Trying to reach the desktop app.</summary>
        Connecting,

        /// <summary>The desktop app is not running or not reachable.</summary>
        NotRunning,

        /// <summary>Nobody is signed in to the desktop app.</summary>
        NotSignedIn,

        /// <summary>The server does not answer.</summary>
        ServerUnreachable,

        /// <summary>The desktop app refused the add-in, or it is turned off.</summary>
        Refused,
    }

    /// <summary>What the user asks for in the panel.</summary>
    public enum PanelCommand
    {
        /// <summary>Start the desktop app.</summary>
        StartDesktop,

        /// <summary>Check out.</summary>
        CheckOut,

        /// <summary>Save and check in.</summary>
        CheckIn,

        /// <summary>Get latest.</summary>
        GetLatest,

        /// <summary>Show in TeamCraft.</summary>
        Show,

        /// <summary>New item from file.</summary>
        NewItem,

        /// <summary>Check out several files.</summary>
        CheckOutMany,

        /// <summary>Check in everything checked out.</summary>
        CheckInAll,

        /// <summary>Get all outdated files.</summary>
        GetOutdated,

        /// <summary>Load the files TeamCraft replaced on disk again.</summary>
        Reload,
    }

    /// <summary>One document as the panel shows it.</summary>
    public sealed class PanelDoc
    {
        /// <summary>The file.</summary>
        public string Path { get; private set; } = "";

        /// <summary>The file name.</summary>
        public string FileName => Path.Substring(Path.LastIndexOfAny(new[] { '\\', '/' }) + 1);

        /// <summary>Number, revision and name; empty without them.</summary>
        public string Subtitle { get; private set; } = "";

        /// <summary>The heading of the card; empty while the state is unknown.</summary>
        public string Headline { get; private set; } = "";

        /// <summary>One sentence about why something cannot be done; may be empty.</summary>
        public string Reason { get; private set; } = "";

        /// <summary>A few words for the list.</summary>
        public string Status { get; private set; } = "Unknown";

        /// <summary>The icon's name (inventor/icons).</summary>
        public string Icon { get; private set; } = "state-new";

        /// <summary>Why it needs attention.</summary>
        public Attention Attention { get; private set; }

        /// <summary>The one next step.</summary>
        public DocStep Step { get; private set; }

        /// <summary>What can be asked for.</summary>
        public Buttons Buttons { get; private set; }

        /// <summary>The state is known.</summary>
        public bool Known { get; private set; }

        /// <summary>Who has it checked out (also the user); <c>null</c> when nobody does.</summary>
        public string? LockedBy { get; private set; }

        /// <summary>The project group.</summary>
        public string? Project { get; private set; }

        /// <summary>Checked out by the user.</summary>
        public bool Mine { get; private set; }

        /// <summary>The server has a newer file.</summary>
        public bool Behind { get; private set; }

        /// <summary>TeamCraft got a newer version; the CAD program still shows the old one.</summary>
        public bool OldInCad { get; private set; }

        /// <summary>The state is what this computer knows: the server was not asked.</summary>
        public bool Offline { get; private set; }

        /// <summary>Builds the view of a document from its state and what the CAD program knows.</summary>
        public static PanelDoc From(string path, DocState? s, Buttons buttons, bool changed = false, bool notSaved = false, bool oldInCad = false)
        {
            var d = new PanelDoc { Path = path, Buttons = buttons, OldInCad = oldInCad };
            d.Attention = Advice.AttentionOf(s, changed, notSaved, oldInCad);
            d.Step = Advice.StepOf(s, changed, oldInCad);
            if (s == null)
            {
                return d;
            }
            d.Known = true;
            d.Offline = s.Offline;
            d.Mine = s.Managed && s.LockMe;
            d.LockedBy = s.LockBy;
            d.Project = s.Project;
            d.Behind = s.Managed && Advice.Behind(s);
            d.Headline = Advice.Headline(s);
            d.Subtitle = s.Managed ? string.Join(" · ", new[] { s.Label, s.Name }.Where(x => !string.IsNullOrEmpty(x))) : "";
            var modified = changed || s.File == "modified";
            d.Icon =
                !s.Managed ? "state-new"
                : d.Attention == Attention.Conflict || d.Attention == Attention.NotSaved || d.Attention == Attention.ChangedNotMine ? "state-conflict"
                : d.Behind || s.File == "moved" || oldInCad ? "state-outdated"
                : modified ? "state-modified"
                : s.LockMe ? "state-mine"
                : s.Lifecycle == "released" ? "state-released"
                : s.LockBy != null ? "state-locked-other"
                : "state-not-checked-out";
            d.Status =
                !s.Managed ? (s.Unmanaged == "new" ? "Not in TeamCraft" : "Outside TeamCraft folder")
                : d.Attention == Attention.Conflict ? "Conflict"
                : d.Attention == Attention.NotSaved ? (s.LockMe ? "Not saved" : "Not saved, not checked out")
                : d.Attention == Attention.ChangedNotMine ? "Changed without check-out"
                : d.Attention == Attention.OldInCad ? "Reload needed"
                : s.File == "missing" ? "Missing here"
                : s.File == "moved" ? "Moved on server"
                : d.Behind ? "Outdated"
                : s.LockMe ? (modified ? "Yours · changed" : "Yours")
                : s.LockBy != null ? "Locked by " + s.LockBy
                : s.Lifecycle == "released" ? "Released"
                : s.Lifecycle == "in_review" ? "In review"
                : s.Lifecycle == "obsolete" ? "Obsolete"
                : "Not checked out";
            d.Reason = d.Attention == Attention.OldInCad ? Advice.ReloadReason(changed || notSaved) : ReasonOf(s, d.Attention);
            return d;
        }

        private static string ReasonOf(DocState s, Attention attention)
        {
            if (!s.Managed)
            {
                return s.Unmanaged == "new"
                    ? "Others cannot open assemblies that use this file."
                    : "Save it into your TeamCraft folder to manage it.";
            }
            switch (attention)
            {
                case Attention.Conflict:
                    return "Choose in TeamCraft which version to keep.";
                case Attention.NotSaved:
                    return "The last save left this file out.";
                case Attention.ChangedNotMine when s.LockBy == null:
                    return s.EditCheckOut ? "Your changes cannot be checked in without a check-out." : s.EditWhy ?? "Your changes cannot be checked in.";
            }
            if (s.File == "missing")
            {
                return "The file is not on this computer.";
            }
            if (s.File == "moved")
            {
                return "The server has it in another folder.";
            }
            if (Advice.Behind(s))
            {
                return "The server has a newer version.";
            }
            if (!s.EditOk)
            {
                // the heading already says who has it or that nobody does: say what that means
                if (s.LockBy != null)
                {
                    return attention == Attention.ChangedNotMine
                        ? "Your changes cannot be checked in while they have it."
                        : "You cannot change it until they check it in.";
                }
                return s.EditCheckOut ? "Check it out before you change it." : s.EditWhy ?? "";
            }
            return s.Latest != null ? $"Revision {s.Latest} is the newest." : "";
        }
    }

    /// <summary>Everything the panel shows at one moment.</summary>
    public sealed class PanelModel
    {
        /// <summary>The link.</summary>
        public PanelLink Link { get; set; } = PanelLink.Connecting;

        /// <summary>Signed-in user.</summary>
        public string? User { get; set; }

        /// <summary>The link's long text; shown as a tooltip.</summary>
        public string LinkText { get; set; } = "";

        /// <summary>The desktop app can be started.</summary>
        public bool CanStart { get; set; }

        /// <summary>The last answer of TeamCraft.</summary>
        public string? Notice { get; set; }

        /// <summary>Path of the active document.</summary>
        public string? ActivePath { get; set; }

        /// <summary>The assembly the active document is edited in place in.</summary>
        public string? Within { get; set; }

        /// <summary>How many files have to be loaded again.</summary>
        public int ReloadCount { get; set; }

        /// <summary>The open documents.</summary>
        public IReadOnlyList<PanelDoc> Documents { get; set; } = Array.Empty<PanelDoc>();

        /// <summary>The app takes <c>new_item</c>.</summary>
        public bool CanNewItem { get; set; }

        /// <summary>The app takes <c>check_in_all</c>.</summary>
        public bool CanCheckInAll { get; set; }

        /// <summary>The app takes <c>check_out_many</c>.</summary>
        public bool CanCheckOutMany { get; set; }

        /// <summary>Files <em>Get N outdated</em> would get; 0 when not possible.</summary>
        public int OutdatedCount { get; set; }
    }

    /// <summary>Where the panel gets its model and sends the user's requests. Used on the user-interface thread.</summary>
    public interface IPanelSource
    {
        /// <summary>The model changed.</summary>
        event Action? Changed;

        /// <summary>The model now.</summary>
        PanelModel Snapshot();

        /// <summary>Does what the user asked; <paramref name="paths"/> are the files it is about.</summary>
        void Run(PanelCommand command, IReadOnlyList<string> paths);
    }
}
