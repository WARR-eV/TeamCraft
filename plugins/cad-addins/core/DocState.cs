// SPDX-License-Identifier: MPL-2.0
using System.Text.Json;

namespace TeamCraft.Cad
{
    /// <summary>
    /// The TeamCraft state of one open document, as the desktop app sent it
    /// (a <c>state</c> line). The desktop app decides – whether a change is
    /// safe, why not, whether a check-out could help, the summary line – so
    /// the add-in only shows and follows it.
    /// </summary>
    public sealed class DocState
    {
        private DocState(string path) => Path = path;

        /// <summary>The path as the add-in spelled it in <c>watch</c>.</summary>
        public string Path { get; }

        /// <summary><c>outside</c> (not in the working folder), <c>new</c> (not from TeamCraft) or <c>null</c> for a file of a revision.</summary>
        public string? Unmanaged { get; private set; }

        /// <summary>A file of a TeamCraft revision in the working folder.</summary>
        public bool Managed => Unmanaged == null;

        /// <summary>Item number.</summary>
        public string? Item { get; private set; }

        /// <summary>Revision code.</summary>
        public string? Revision { get; private set; }

        /// <summary>The revision's name.</summary>
        public string? Name { get; private set; }

        /// <summary>Project group.</summary>
        public string? Project { get; private set; }

        /// <summary><c>in_work</c>, <c>in_review</c>, <c>released</c>, <c>obsolete</c>; unknown offline.</summary>
        public string? Lifecycle { get; private set; }

        /// <summary>The user holds the check-out.</summary>
        public bool LockMe { get; private set; }

        /// <summary>Who holds the check-out (also when it is the user).</summary>
        public string? LockBy { get; private set; }

        /// <summary>The file compared with the server: <c>up_to_date</c>, <c>modified</c>, <c>outdated</c>, <c>conflict</c>, <c>new</c>, <c>missing</c>, <c>clash</c>, <c>moved</c> (moved to another folder on the server; this copy is at the old place), <c>moved_locally</c> (a file of the user's check-out moved to another folder on this computer; the check-in moves it on the server too).</summary>
        public string? File { get; private set; }

        /// <summary>The item's newest revision, when it is newer than this one.</summary>
        public string? Latest { get; private set; }

        /// <summary>The server did not answer: what the working folder knows.</summary>
        public bool Offline { get; private set; }

        /// <summary>The user may change the file.</summary>
        public bool EditOk { get; private set; } = true;

        /// <summary>Why not, in words the add-in shows.</summary>
        public string? EditWhy { get; private set; }

        /// <summary>A check-out would make the change safe.</summary>
        public bool EditCheckOut { get; private set; }

        /// <summary>The one line the add-in shows.</summary>
        public string Summary { get; private set; } = "";

        /// <summary><c>PRT-000042/A</c>, or empty for an unmanaged file.</summary>
        public string Label => Item == null ? "" : $"{Item}/{Revision}";

        /// <summary>Warn when the user starts to change the document.</summary>
        public bool WarnOnChange => Managed && !EditOk;

        /// <summary>The buttons the add-in offers for this state (the desktop app checks again).</summary>
        public Buttons Buttons => Managed
            ? new Buttons(checkOut: EditCheckOut, checkIn: LockMe, getLatest: true, show: true)
            : new Buttons(false, false, false, false, newItem: Unmanaged == "new");

        /// <summary>The glyph of the document in the panel's list.</summary>
        public DocMark Mark
        {
            get
            {
                if (!Managed)
                {
                    return DocMark.Unmanaged;
                }
                if (LockMe)
                {
                    return DocMark.Mine;
                }
                if (LockBy != null)
                {
                    return DocMark.Other;
                }
                return EditCheckOut ? DocMark.Free : DocMark.Frozen;
            }
        }

        /// <summary>Reads a <c>state</c> message; <c>null</c> without a path.</summary>
        public static DocState? From(JsonElement e)
        {
            var path = Json.Str(e, "path");
            if (string.IsNullOrEmpty(path))
            {
                return null;
            }
            var s = new DocState(path!)
            {
                Unmanaged = Json.Str(e, "unmanaged"),
                Item = Json.Str(e, "item"),
                Revision = Json.Str(e, "revision"),
                Name = Json.Str(e, "name"),
                Project = Json.Str(e, "project"),
                Lifecycle = Json.Str(e, "lifecycle"),
                File = Json.Str(e, "file"),
                Latest = Json.Str(e, "latest"),
                Offline = Json.Bool(e, "offline"),
                Summary = Json.Str(e, "summary") ?? "",
            };
            if (Json.Obj(e, "lock") is JsonElement lk)
            {
                s.LockMe = Json.Bool(lk, "me");
                s.LockBy = Json.Str(lk, "by");
            }
            // a state without an edit rule (another implementation) never
            // raises a warning
            if (Json.Obj(e, "edit") is JsonElement edit)
            {
                s.EditOk = !edit.TryGetProperty("ok", out var ok) || ok.ValueKind != JsonValueKind.False;
                s.EditWhy = Json.Str(edit, "why");
                s.EditCheckOut = Json.Bool(edit, "check_out");
            }
            if (s.Unmanaged != null)
            {
                // nothing to protect, nothing to ask for
                s.EditOk = true;
                s.EditCheckOut = false;
                s.LockMe = false;
            }
            return s;
        }
    }

    /// <summary>The add-in's buttons for a document.</summary>
    public readonly struct Buttons
    {
        /// <summary>No button.</summary>
        public static readonly Buttons None = new Buttons(false, false, false, false);

        /// <summary>Which buttons are enabled.</summary>
        public Buttons(bool checkOut, bool checkIn, bool getLatest, bool show, bool newItem = false)
        {
            NewItem = newItem;
            CheckOut = checkOut;
            CheckIn = checkIn;
            GetLatest = getLatest;
            Show = show;
        }

        /// <summary><em>Check out</em>.</summary>
        public bool CheckOut { get; }

        /// <summary><em>Save and check in</em>.</summary>
        public bool CheckIn { get; }

        /// <summary><em>Get latest</em>.</summary>
        public bool GetLatest { get; }

        /// <summary><em>Show in TeamCraft</em>.</summary>
        public bool Show { get; }

        /// <summary><em>New item from file</em>.</summary>
        public bool NewItem { get; }

        /// <summary>The button of a protocol action.</summary>
        public bool Allows(string action) => action switch
        {
            "check_out" => CheckOut,
            "check_in" => CheckIn,
            "get_latest" => GetLatest,
            "show" => Show,
            "new_item" => NewItem,
            _ => false,
        };
    }

    /// <summary>How the panel marks a document in its list.</summary>
    public enum DocMark
    {
        /// <summary>No state yet (TeamCraft not running, or not answered yet).</summary>
        Unknown,

        /// <summary>Not a file of a TeamCraft revision.</summary>
        Unmanaged,

        /// <summary>Checked out by the user: changes are safe.</summary>
        Mine,

        /// <summary>Not checked out; a check-out is possible.</summary>
        Free,

        /// <summary>Checked out by somebody else.</summary>
        Other,

        /// <summary>Cannot be changed now (released, or unknown offline).</summary>
        Frozen,
    }
}
