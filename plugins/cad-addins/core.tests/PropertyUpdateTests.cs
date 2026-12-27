// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.Json;
using System.Text.Json.Nodes;
using Xunit;

namespace TeamCraft.Cad.Tests
{
    public class PropertyUpdateTests
    {
        private const string Part = @"C:\w\bracket.ipt";

        private static DocState State(bool mine = true, string? by = null, string file = "up_to_date", bool editOk = true, string item = "TC-1", string? unmanaged = null)
        {
            var s = new JsonObject
            {
                ["path"] = Part,
                ["item"] = item,
                ["revision"] = "B",
                ["name"] = "Motor mount",
                ["project"] = "Demo",
                ["file"] = file,
                ["unmanaged"] = unmanaged,
                ["edit"] = new JsonObject { ["ok"] = editOk, ["why"] = "Released." },
            };
            if (mine || by != null)
            {
                s["lock"] = new JsonObject { ["me"] = mine, ["by"] = by ?? "Sam Example" };
            }
            return DocState.From(JsonDocument.Parse(s.ToJsonString()).RootElement)!;
        }

        private static PropertyRead Values(string number = "", string revision = "", string description = "", string title = "", string project = "") =>
            new PropertyRead(new Dictionary<PropertyField, string>
            {
                [PropertyField.PartNumber] = number,
                [PropertyField.Revision] = revision,
                [PropertyField.Description] = description,
                [PropertyField.Title] = title,
                [PropertyField.Project] = project,
            });

        private static PropertyPlan? Plan(DocState s, PropertyRead read, bool oldInCad = false, params string[] shared) =>
            PropertyRules.Plan(Part, s, oldInCad, read, new HashSet<string>(shared));

        [Fact]
        public void Empty_properties_are_all_proposed_and_ticked()
        {
            var plan = Plan(State(), Values())!;
            Assert.Null(plan.Blocked);
            Assert.Equal(new[] { "TC-1", "B", "Motor mount", "Motor mount", "Demo" }, plan.Rows.Select(r => r.New));
            Assert.All(plan.Rows, r => Assert.True(r.Ticked));
        }

        [Fact]
        public void Written_description_title_and_project_are_proposed_but_not_ticked()
        {
            var plan = Plan(State(), Values("bracket", "A", "Old words", "Old title", "Other"))!;
            Assert.Equal(new[] { PropertyField.PartNumber, PropertyField.Revision }, plan.Rows.Where(r => r.Ticked).Select(r => r.Field));
            Assert.Equal(5, plan.Rows.Count);
        }

        [Fact]
        public void Case_and_spaces_are_no_difference()
        {
            Assert.Null(Plan(State(), Values("tc-1", "b", " motor  MOUNT ", "Motor mount", "demo")));
        }

        [Fact]
        public void Only_what_the_user_checked_out_and_is_current_may_be_written()
        {
            Assert.Equal("You have not checked it out.", Plan(State(mine: false), Values())!.Blocked);
            Assert.Equal("Checked out by Alex Example.", Plan(State(mine: false, by: "Alex Example"), Values())!.Blocked);
            Assert.NotNull(Plan(State(file: "outdated"), Values())!.Blocked);
            Assert.NotNull(Plan(State(file: "conflict"), Values())!.Blocked);
            Assert.NotNull(Plan(State(file: "moved"), Values())!.Blocked);
            Assert.NotNull(Plan(State(), Values(), oldInCad: true)!.Blocked);
            Assert.Equal("Released.", Plan(State(editOk: false), Values())!.Blocked);
            Assert.Null(Plan(State(file: "modified"), Values())!.Blocked);
        }

        [Fact]
        public void Files_outside_TeamCraft_say_nothing_and_left_out_ones_say_why()
        {
            Assert.Null(Plan(State(unmanaged: "new"), Values()));
            var plan = Plan(State(), PropertyRead.LeftOut("iPart member."))!;
            Assert.Equal("iPart member.", plan.Blocked);
            Assert.Empty(plan.Rows);
        }

        [Fact]
        public void Several_models_of_one_item_get_no_number_or_name_by_itself()
        {
            var shared = PropertyRules.SharedItems(new[]
            {
                new KeyValuePair<string, DocState?>(Part, State()),
                new KeyValuePair<string, DocState?>(@"C:\w\pin.ipt", State()),
                new KeyValuePair<string, DocState?>(@"C:\w\other.ipt", State(item: "TC-2")),
                new KeyValuePair<string, DocState?>(@"C:\w\other.idw", State(item: "TC-2")),
            });
            Assert.Equal(new[] { "TC-1" }, shared);
            var plan = Plan(State(), Values(), shared: "TC-1")!;
            Assert.Equal(new[] { PropertyField.Revision, PropertyField.Project }, plan.Rows.Where(r => r.Ticked).Select(r => r.Field));
        }

        [Fact]
        public void A_failed_write_is_taken_back_or_said_to_be_partly_done()
        {
            var undone = 0;
            var e = Assert.Throws<InvalidOperationException>(() => PropertyRules.AllOrNothing(() => throw new InvalidOperationException("no"), () => undone++));
            Assert.Equal(1, undone);
            Assert.Contains("nothing was written", PropertyRules.Failed(e));
            var partly = Assert.Throws<PartlyWrittenException>(() => PropertyRules.AllOrNothing(
                () => throw new InvalidOperationException("no"),
                () => throw new InvalidOperationException("no undo")));
            Assert.Contains("before you save", PropertyRules.Failed(partly));
            PropertyRules.AllOrNothing(() => { }, () => undone++);
            Assert.Equal(1, undone);
        }

        [Fact]
        public void Before_writing_it_is_checked_again()
        {
            var ticked = Plan(State(), Values())!.Rows;
            Assert.Equal(5, PropertyRules.StillValid(ticked, Plan(State(), Values()), out var why).Count);
            Assert.Null(why);
            Assert.Empty(PropertyRules.StillValid(ticked, Plan(State(mine: false), Values()), out why));
            Assert.Equal("You have not checked it out.", why);
            Assert.Equal(4, PropertyRules.StillValid(ticked, Plan(State(), Values(number: "typed by hand")), out why).Count);
            Assert.NotNull(why);
        }
    }
}
