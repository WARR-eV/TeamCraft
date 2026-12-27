// SPDX-License-Identifier: MPL-2.0
using System;
using Xunit;

namespace TeamCraft.Cad.Tests
{
    public class ColorScheduleTests
    {
        private static TimeSpan Ms(int ms) => TimeSpan.FromMilliseconds(ms);

        [Fact]
        public void The_assembly_is_looked_at_only_after_two_quiet_seconds()
        {
            var s = new ColorSchedule();
            Assert.Equal(ColorTask.Idle, s.Next(Ms(0), false, false));
            s.AssemblyChanged(Ms(0));
            Assert.Equal(ColorTask.Wait, s.Next(Ms(1900), false, false));
            s.AssemblyChanged(Ms(1900));
            Assert.Equal(ColorTask.Wait, s.Next(Ms(3800), false, true));
            Assert.Equal(ColorTask.Look, s.Next(Ms(3900), false, false));
            Assert.Equal(ColorTask.Idle, s.Next(Ms(3960), false, false));
        }

        [Fact]
        public void Nothing_happens_while_a_command_runs_and_it_is_made_up_afterwards()
        {
            var s = new ColorSchedule();
            Assert.Equal(ColorTask.Wait, s.Next(Ms(0), true, true));
            s.AssemblyChanged(Ms(0));
            s.StatesChanged(Ms(0));
            Assert.Equal(ColorTask.Wait, s.Next(Ms(10000), true, false));
            Assert.Equal(ColorTask.Look, s.Next(Ms(10060), false, false));
            Assert.Equal(ColorTask.Recolor, s.Next(Ms(10120), false, false));
            Assert.Equal(ColorTask.Step, s.Next(Ms(10180), false, true));
        }

        [Theory]
        [InlineData(null, true)]
        [InlineData("", true)]
        [InlineData("AppSelectNorthwestArrowCmd", true)]
        [InlineData("AssemblyConstraintCmd", false)]
        public void The_select_tool_is_not_a_running_command(string? command, bool idle) =>
            Assert.Equal(idle, ColorSchedule.IsIdle(command));

        [Fact]
        public void State_changes_are_gathered_and_only_recolor()
        {
            var s = new ColorSchedule();
            s.StatesChanged(Ms(0));
            s.StatesChanged(Ms(700));
            Assert.Equal(ColorTask.Wait, s.Next(Ms(700), false, false));
            Assert.Equal(ColorTask.Step, s.Next(Ms(750), false, true));
            Assert.Equal(ColorTask.Recolor, s.Next(Ms(800), false, false));
            Assert.Equal(ColorTask.Idle, s.Next(Ms(860), false, false));
        }
    }
}
