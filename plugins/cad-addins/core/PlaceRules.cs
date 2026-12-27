// SPDX-License-Identifier: MPL-2.0
using System;

namespace TeamCraft.Cad
{
    /// <summary>
    /// The desktop app asks to put a file of its working folder into the
    /// active assembly (<c>place</c>). Read, not checked yet:
    /// <see cref="PlaceRules.Refusal"/> decides whether the add-in does it.
    /// </summary>
    public sealed class PlaceRequest : Incoming
    {
        /// <summary>Reads a <c>place</c>.</summary>
        public PlaceRequest(long id, string path, string folder, string into)
        {
            Id = id;
            Path = path;
            Folder = folder;
            Into = into;
        }

        /// <summary>The request's id, repeated in the answers.</summary>
        public long Id { get; }

        /// <summary>The part or assembly to place.</summary>
        public string Path { get; }

        /// <summary>The desktop app's working folder.</summary>
        public string Folder { get; }

        /// <summary>The assembly the user chose to place into, as <c>active</c> named it.</summary>
        public string Into { get; }
    }

    /// <summary>How <see cref="IPlaceHost.Insert"/> ended.</summary>
    public enum Inserted
    {
        /// <summary>The CAD program's own place command runs: the user clicks the spot.</summary>
        Picking,

        /// <summary>Placed at the origin, as one undo step.</summary>
        AtOrigin,

        /// <summary>The user said no.</summary>
        Declined,

        /// <summary>The CAD program did not take it.</summary>
        Failed,
    }

    /// <summary>What placing needs from the CAD program. Called on its user-interface thread.</summary>
    public interface IPlaceHost
    {
        /// <summary>The file of the assembly being edited now; <c>null</c> when what is edited is none, or was never saved.</summary>
        string? ActiveAssembly { get; }

        /// <summary>A command runs or a dialog is open.</summary>
        bool Busy { get; }

        /// <summary><paramref name="file"/> uses <paramref name="assembly"/>, at any depth.</summary>
        bool Contains(string file, string assembly);

        /// <summary>Puts <paramref name="file"/> into the active assembly <paramref name="assembly"/>.</summary>
        Inserted Insert(string file, string assembly);
    }

    /// <summary>
    /// Which <c>place</c> the add-in takes: a part or assembly inside the
    /// working folder, into an assembly the user may change, while nothing
    /// else is going on in the CAD program.
    /// </summary>
    public static class PlaceRules
    {
        /// <summary>The files that can be placed.</summary>
        private static readonly string[] Extensions = { ".ipt", ".iam" };

        /// <summary>A request that could not be carried out within this time is dropped.</summary>
        public static readonly TimeSpan Lifetime = TimeSpan.FromSeconds(20);

        /// <summary>What the user hears about a dropped request.</summary>
        public static string Expired(string file) =>
            $"{CadSession.FileName(file)} was not placed: Inventor was busy for more than {(int)Lifetime.TotalSeconds} seconds. Click Place in Inventor again.";

        /// <summary>
        /// Why the add-in does not take <paramref name="place"/>, as a sentence
        /// the desktop app can show; <c>null</c> when it takes it.
        /// <paramref name="assembly"/> is the assembly being edited,
        /// <paramref name="state"/> its TeamCraft state,
        /// <paramref name="oldInCad"/> whether its file was replaced since the
        /// CAD program loaded it.
        /// </summary>
        public static string? Refusal(PlaceRequest place, string? assembly, DocState? state, bool oldInCad, bool busy)
        {
            if (!OpenRules.InsideFolder(place.Path, place.Folder))
            {
                return "The add-in places only files of the TeamCraft working folder.";
            }
            var name = CadSession.FileName(place.Path);
            if (!Array.Exists(Extensions, e => name.EndsWith(e, StringComparison.OrdinalIgnoreCase)))
            {
                return $"{name} is not an Inventor part or assembly.";
            }
            if (assembly == null || !assembly.EndsWith(OpenRules.AssemblyExtension, StringComparison.OrdinalIgnoreCase))
            {
                return "No saved assembly is active in Inventor.";
            }
            var into = CadSession.FileName(assembly);
            // the user chose an assembly in the desktop app: no other one takes the file
            if (!Protocol.Usable(place.Into) || !SamePath(place.Into, assembly))
            {
                var chosen = Protocol.Usable(place.Into) ? CadSession.FileName(place.Into) : "another assembly";
                return $"{name} was meant for {chosen}, but {into} is active in Inventor now. Nothing was placed.";
            }
            if (SamePath(place.Path, assembly))
            {
                return $"{name} cannot be placed into itself.";
            }
            if (busy)
            {
                return "Finish the running command or close the dialog in Inventor, then try again.";
            }
            if (state == null)
            {
                return $"TeamCraft has not told the state of {into} yet – try again in a moment.";
            }
            if (!state.Managed)
            {
                // a new assembly of the working folder is the user's own
                if (state.Unmanaged != "new")
                {
                    return $"{into} is not in your TeamCraft working folder.";
                }
            }
            else if (!state.LockMe || !state.EditOk)
            {
                return $"Check out {into} first, then place {name}.";
            }
            if (Advice.Behind(state))
            {
                return $"Get latest first: the file of {into} is not the one on the server.";
            }
            return oldInCad ? $"Reload {into} first: Inventor still shows the version from before." : null;
        }

        /// <summary>The refusal for a file that uses the assembly itself.</summary>
        public static string Circle(string file, string assembly) =>
            $"{CadSession.FileName(file)} contains {CadSession.FileName(assembly)} – an assembly cannot contain itself.";

        /// <summary>Two spellings of one Windows path.</summary>
        public static bool SamePath(string a, string b) =>
            string.Equals(a.Replace('/', '\\'), b.Replace('/', '\\'), StringComparison.OrdinalIgnoreCase);
    }
}
