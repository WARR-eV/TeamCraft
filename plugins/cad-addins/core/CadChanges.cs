// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;

namespace TeamCraft.Cad
{
    /// <summary>
    /// Which changes a CAD program makes by itself rather than for the user –
    /// these neither warn nor count as the first change (<see cref="CadSession.DocumentChanged"/>).
    /// </summary>
    public static class CadChanges
    {
        // Inventor: the internal name of the command behind a change
        // (ApplicationEvents.OnDocumentChange, context "InternalName").
        // UpdateAsssemblyComponent – spelled so by Inventor – is Inventor
        // updating an assembly whose parts changed on disk as it opens it;
        // seen in the log of the manual test of 2026-12-12 (Inventor 2027.1,
        // docs/src/research/cad-addins.md, "Verified on Inventor").
        private static readonly HashSet<string> Inventor = new HashSet<string>(StringComparer.Ordinal)
        {
            "UpdateAsssemblyComponent",
        };

        /// <summary>
        /// <c>true</c> when <paramref name="command"/> (the CAD program's
        /// name of what changed the document) is the program updating the
        /// document by itself. Unknown programs and commands count as the user's.
        /// </summary>
        public static bool ByProgram(string cad, string? command)
        {
            if (command == null)
            {
                return false;
            }
            return cad == "inventor" && Inventor.Contains(command);
        }
    }
}
