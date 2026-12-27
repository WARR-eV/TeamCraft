// SPDX-License-Identifier: MPL-2.0
using System.Collections.Generic;

namespace TeamCraft.Cad
{
    /// <summary>The group a part is colored as in the model.</summary>
    public enum StateColor
    {
        /// <summary>Free and current, or not TeamCraft's business (library parts): no color.</summary>
        None,

        /// <summary>Checked out by the user.</summary>
        Mine,

        /// <summary>Checked out by somebody else.</summary>
        Other,

        /// <summary>The model is not the newest: behind the server, or not loaded again yet.</summary>
        Outdated,

        /// <summary>Not a file of a TeamCraft revision.</summary>
        NotInTeamCraft,

        /// <summary>TeamCraft has not told the state: no color.</summary>
        Unknown,
    }

    /// <summary>Which part gets which color (<em>Show states in the model</em>).</summary>
    public static class StateColors
    {
        /// <summary>The groups that are painted, in the order the legend lists them.</summary>
        public static readonly IReadOnlyList<StateColor> Painted =
            new[] { StateColor.Mine, StateColor.Other, StateColor.Outdated, StateColor.NotInTeamCraft };

        /// <summary>
        /// The group of a file. Stale geometry wins over who holds the
        /// check-out; a library or Content Center part that is not in
        /// TeamCraft stays uncolored.
        /// </summary>
        public static StateColor Of(DocState? state, bool oldInCad, bool library)
        {
            if (oldInCad)
            {
                return StateColor.Outdated;
            }
            if (state == null)
            {
                return library ? StateColor.None : StateColor.Unknown;
            }
            if (!state.Managed)
            {
                return library ? StateColor.None : StateColor.NotInTeamCraft;
            }
            if (Advice.Behind(state))
            {
                return StateColor.Outdated;
            }
            if (state.LockMe)
            {
                return StateColor.Mine;
            }
            return state.LockBy != null ? StateColor.Other : StateColor.None;
        }

        /// <summary>The legend's words.</summary>
        public static string Label(StateColor color) => color switch
        {
            StateColor.Mine => "Checked out by me",
            StateColor.Other => "Checked out by others",
            StateColor.Outdated => "Outdated",
            StateColor.NotInTeamCraft => "Not in TeamCraft",
            _ => "",
        };

        /// <summary>
        /// The color as 0xRRGGBB: from the Okabe–Ito palette, which stays
        /// apart with the common color vision deficiencies and reads on a dark
        /// and on a light background.
        /// </summary>
        public static int Rgb(StateColor color) => color switch
        {
            StateColor.Mine => 0x0A84D6,
            StateColor.Other => 0xE69F00,
            StateColor.Outdated => 0xCC66A3,
            StateColor.NotInTeamCraft => 0xF0E442,
            _ => 0,
        };
    }
}
