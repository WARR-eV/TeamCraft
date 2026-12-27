// SPDX-License-Identifier: MPL-2.0
using System;

namespace TeamCraft.Cad
{
    /// <summary>What the coloring should do now.</summary>
    public enum ColorTask
    {
        /// <summary>Nothing is pending: no need to be asked again.</summary>
        Idle,

        /// <summary>Something is pending, but not now.</summary>
        Wait,

        /// <summary>The assembly was changed and is quiet again: see whether it has other parts.</summary>
        Look,

        /// <summary>States changed: color again, without reading the assembly.</summary>
        Recolor,

        /// <summary>One piece of the reading or coloring that is left.</summary>
        Step,
    }

    /// <summary>
    /// When the model's colors are worked on, so that constructing stays smooth:
    /// nothing while a command runs, the assembly is only looked at again after
    /// it was not changed for a while, and state changes are gathered. Times are
    /// those of any steady clock.
    /// </summary>
    public sealed class ColorSchedule
    {
        /// <summary>No change for this long before the assembly is looked at again.</summary>
        public static readonly TimeSpan Quiet = TimeSpan.FromSeconds(2);

        /// <summary>State changes within this time are colored in one go.</summary>
        public static readonly TimeSpan Gather = TimeSpan.FromMilliseconds(800);

        /// <summary>The longest one piece of work goes on.</summary>
        public static readonly TimeSpan Slice = TimeSpan.FromMilliseconds(15);

        /// <summary>The pause between two pieces.</summary>
        public static readonly TimeSpan Pause = TimeSpan.FromMilliseconds(60);

        private TimeSpan? changed;
        private TimeSpan? states;

        /// <summary>
        /// The name of the active command (Inventor's
        /// <c>CommandManager.ActiveCommand</c>) means nothing runs: none, or
        /// the select tool.
        /// </summary>
        public static bool IsIdle(string? command) =>
            string.IsNullOrEmpty(command) || command!.StartsWith("AppSelect", StringComparison.Ordinal);

        /// <summary>The assembly was changed: each change starts the quiet time anew.</summary>
        public void AssemblyChanged(TimeSpan now) => changed = now;

        /// <summary>TeamCraft states changed: the first change starts the gathering.</summary>
        public void StatesChanged(TimeSpan now) => states ??= now;

        /// <summary>
        /// The next task; <paramref name="working"/>: reading or coloring is
        /// left. <see cref="ColorTask.Look"/> and <see cref="ColorTask.Recolor"/>
        /// are given once per change.
        /// </summary>
        public ColorTask Next(TimeSpan now, bool commandRunning, bool working)
        {
            if (changed == null && states == null && !working)
            {
                return ColorTask.Idle;
            }
            // reading a model the user is changing would be wasted work
            if (commandRunning || (changed != null && now - changed < Quiet))
            {
                return ColorTask.Wait;
            }
            if (changed != null)
            {
                changed = null;
                return ColorTask.Look;
            }
            if (states != null && now - states >= Gather)
            {
                states = null;
                return ColorTask.Recolor;
            }
            return working ? ColorTask.Step : ColorTask.Wait;
        }
    }
}
