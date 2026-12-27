// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.Json;
using Xunit;

namespace TeamCraft.Cad.Tests
{
    public class StateColorsTests
    {
        private static DocState State(string rest)
        {
            using var doc = JsonDocument.Parse("{\"path\":\"C:\\\\w\\\\a.ipt\"" + rest + "}");
            return DocState.From(doc.RootElement)!;
        }

        [Theory]
        [InlineData("", StateColor.None)]
        [InlineData(",\"file\":\"up_to_date\"", StateColor.None)]
        [InlineData(",\"file\":\"moved\"", StateColor.None)]
        [InlineData(",\"lock\":{\"me\":true,\"by\":\"Sam Example\"}", StateColor.Mine)]
        [InlineData(",\"lock\":{\"me\":false,\"by\":\"Alex Example\"}", StateColor.Other)]
        [InlineData(",\"file\":\"outdated\"", StateColor.Outdated)]
        [InlineData(",\"file\":\"missing\"", StateColor.Outdated)]
        [InlineData(",\"file\":\"conflict\",\"lock\":{\"me\":true}", StateColor.Outdated)]
        [InlineData(",\"file\":\"outdated\",\"lock\":{\"me\":false,\"by\":\"Alex Example\"}", StateColor.Outdated)]
        [InlineData(",\"unmanaged\":\"new\"", StateColor.NotInTeamCraft)]
        [InlineData(",\"unmanaged\":\"outside\"", StateColor.NotInTeamCraft)]
        public void Each_state_has_one_group(string rest, StateColor expected) =>
            Assert.Equal(expected, StateColors.Of(State(rest), false, false));

        [Fact]
        public void Library_parts_outside_TeamCraft_stay_uncolored_and_stale_geometry_wins()
        {
            Assert.Equal(StateColor.None, StateColors.Of(State(",\"unmanaged\":\"outside\""), false, true));
            Assert.Equal(StateColor.None, StateColors.Of(null, false, true));
            Assert.Equal(StateColor.Unknown, StateColors.Of(null, false, false));
            Assert.Equal(StateColor.Outdated, StateColors.Of(State(",\"lock\":{\"me\":true}"), true, false));
        }

        [Fact]
        public void Every_painted_group_has_its_own_color_and_words()
        {
            Assert.Equal(StateColors.Painted.Count, StateColors.Painted.Select(StateColors.Rgb).Distinct().Count());
            Assert.All(StateColors.Painted, c => Assert.NotEqual("", StateColors.Label(c)));
        }

        private sealed class Painter : IModelPainter
        {
            public List<ModelPart?> Parts = new List<ModelPart?>();
            public Dictionary<StateColor, List<int>> Shown = new Dictionary<StateColor, List<int>>();
            public int Adds;

            public int Lists;

            public int List()
            {
                Lists++;
                return Parts.Count;
            }

            public string Outline() => Parts.Count + " " + string.Join("|", Parts.Select(p => p?.Path).Distinct().OrderBy(p => p));

            public ModelPart? Read(int index) => Parts[index];

            public void Add(StateColor color, IReadOnlyList<int> indices)
            {
                Adds++;
                if (!Shown.TryGetValue(color, out var list))
                {
                    Shown[color] = list = new List<int>();
                }
                list.AddRange(indices);
            }

            public void Clear(StateColor color) => Shown.Remove(color);

            public void Dispose()
            {
            }
        }

        private static void Finish(ModelColoring c)
        {
            while (c.Step())
            {
            }
        }

        private static Painter Many(int n) => new Painter
        {
            Parts = Enumerable.Range(0, n).Select(i => (ModelPart?)new ModelPart("p:" + i, "a" + (i % 2) + ".ipt", false)).ToList(),
        };

        [Fact]
        public void Large_assemblies_are_read_and_painted_in_pieces()
        {
            var painter = Many(300);
            painter.Parts[5] = null;
            var c = new ModelColoring(painter, p => p.Path == "a0.ipt" ? StateColor.Mine : StateColor.None);
            Assert.True(c.Step());
            Assert.True(c.Reading);
            Assert.Equal(0, painter.Adds);
            Finish(c);
            Assert.Equal(150, c.Counts[StateColor.Mine]);
            Assert.Equal(149, c.Counts[StateColor.None]);
            Assert.Equal(150, painter.Shown[StateColor.Mine].Count);
            Assert.Equal(15, painter.Adds);
            Assert.False(painter.Shown.ContainsKey(StateColor.None));
        }

        [Fact]
        public void A_changed_assembly_is_read_again_only_with_other_parts()
        {
            var painter = Many(10);
            var c = new ModelColoring(painter, _ => StateColor.Mine);
            Finish(c);
            c.Look();
            Assert.False(c.Working);
            Assert.Equal(1, painter.Lists);
            painter.Parts.Add(new ModelPart("p:10", "a0.ipt", false));
            c.Look();
            Assert.True(c.Reading);
            Finish(c);
            Assert.Equal(11, painter.Shown[StateColor.Mine].Count);

            // one part replaced: as many as before, another file
            painter.Parts[10] = new ModelPart("q:1", "b.ipt", false);
            c.Look();
            Assert.True(c.Reading);
        }

        [Fact]
        public void Only_changes_are_painted_again_and_a_color_can_be_switched_off()
        {
            var painter = Many(10);
            var a0 = StateColor.Mine;
            var c = new ModelColoring(painter, p => p.Path == "a0.ipt" ? a0 : StateColor.Other);
            Finish(c);
            var adds = painter.Adds;
            c.Refresh();
            c.Rescan();
            Finish(c);
            Assert.Equal(adds, painter.Adds);

            a0 = StateColor.Outdated;
            c.Refresh();
            Finish(c);
            Assert.False(painter.Shown.ContainsKey(StateColor.Mine));
            Assert.Equal(5, painter.Shown[StateColor.Outdated].Count);
            Assert.Equal(adds + 1, painter.Adds);

            c.Toggle(StateColor.Other);
            Finish(c);
            Assert.False(c.Shown(StateColor.Other));
            Assert.False(painter.Shown.ContainsKey(StateColor.Other));
            Assert.Equal(5, c.Counts[StateColor.Other]);
            c.Toggle(StateColor.Other);
            Finish(c);
            Assert.Equal(5, painter.Shown[StateColor.Other].Count);
        }
    }
}
