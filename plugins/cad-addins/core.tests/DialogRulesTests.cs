// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Linq;
using TeamCraft.Cad.Windows;
using Xunit;

namespace TeamCraft.Cad.Tests
{
    /// <summary>What the add-in's dialogs decide.</summary>
    public class DialogRulesTests
    {
        [Fact]
        public void A_window_beside_the_model_opens_inside_the_drawing_area_and_stays_where_it_was_put()
        {
            var view = new Rectangle(200, 150, 900, 600);
            var screen = new Rectangle(0, 0, 1920, 1040);
            var window = new Size(240, 190);
            Point At(Rectangle area, Size? chosen, bool inside = true) => DialogRules.BesideModel(area, window, chosen, inside, screen, 12);

            Assert.Equal(new Point(212, 162), At(view, null));
            // too small for the margin, or for the window: the area's corner
            Assert.Equal(new Point(205, 150), At(new Rectangle(200, 150, 245, 190), null));
            Assert.Equal(new Point(200, 150), At(new Rectangle(200, 150, 100, 80), null));
            // where the user put it, kept inside an area that shrank
            Assert.Equal(new Point(700, 450), At(view, new Size(500, 300)));
            Assert.Equal(new Point(360, 260), At(new Rectangle(200, 150, 400, 300), new Size(300, 250)));
            // put outside the drawing area: there, but on the screen
            Assert.Equal(new Point(1500, 100), At(view, new Size(1300, -50), false));
            Assert.Equal(new Point(1680, 0), At(view, new Size(5000, -500), false));
        }

        private static WarnedFile File(string name, bool canCheckOut = true, bool byUser = true, string reason = "Not checked out.") =>
            new WarnedFile("C:\\Work\\" + name, reason, canCheckOut, byUser);

        private static Warning Warn(string title, string text, params WarnedFile[] files) =>
            new Warning(WarningKind.NotSaved, files, title, text, false);

        [Fact]
        public void Files_only_the_CAD_program_changed_are_apart_and_not_ticked()
        {
            var files = new[] { File("chassis.iam", byUser: false), File("wheel.ipt"), File("axle.ipt"), File("hub.ipt", canCheckOut: false) };
            var (main, byCad) = DialogRules.Split(files);
            Assert.Equal(new[] { "axle.ipt", "wheel.ipt", "hub.ipt" }, main.Select(f => f.Name));
            Assert.Equal(new[] { "chassis.iam" }, byCad.Select(f => f.Name));
            Assert.Equal(new[] { "C:\\Work\\axle.ipt", "C:\\Work\\wheel.ipt" }, DialogRules.Preselected(files));
        }

        [Fact]
        public void When_the_user_changed_none_all_are_shown_and_ticked()
        {
            var files = new[] { File("chassis.iam", byUser: false), File("drive.iam", byUser: false) };
            var (main, byCad) = DialogRules.Split(files);
            Assert.Equal(2, main.Count);
            Assert.Empty(byCad);
            Assert.Equal(2, DialogRules.Preselected(files).Count);
        }

        [Fact]
        public void The_button_says_saving_only_where_the_files_are_saved_afterwards()
        {
            Assert.Equal("Check out and save 2 files", DialogRules.CheckOutLabel(WarningKind.NotSaved, 2, 3));
            Assert.Equal("Check out and save 1 file", DialogRules.CheckOutLabel(WarningKind.NotSaved, 1, 3));
            Assert.Equal("Check out and save", DialogRules.CheckOutLabel(WarningKind.NotSaved, 1, 1));
            Assert.Equal("Check out", DialogRules.CheckOutLabel(WarningKind.Change, 1, 1));
            Assert.Equal("Check out 4 files", DialogRules.CheckOutLabel(WarningKind.SavedAnyway, 4, 4));
        }

        [Fact]
        public void The_files_the_button_leaves_are_counted()
        {
            Assert.Null(DialogRules.Remainder(new[] { File("a.ipt"), File("b.ipt") }));
            Assert.Null(DialogRules.Remainder(new[] { File("a.ipt", canCheckOut: false), File("b.ipt", canCheckOut: false) }));
            Assert.Equal(
                "2 of 3 files can be checked out, 1 cannot. 1 file that only Inventor changed is not ticked.",
                DialogRules.Remainder(new[] { File("a.ipt"), File("b.iam", byUser: false), File("c.ipt", canCheckOut: false) }));
        }

        [Fact]
        public void One_file_gets_a_line_only_for_what_is_not_said_yet()
        {
            Assert.Null(DialogRules.SingleLine(Warn("a.ipt is not checked out", "Not checked out.", File("a.ipt"))));
            Assert.Equal(
                "Checked out by Sam Example.",
                DialogRules.SingleLine(Warn("a.ipt was not saved", "It cannot be checked out now.", File("a.ipt", reason: "Checked out by Sam Example."))));
            Assert.Equal(
                "a.ipt: Not checked out.",
                DialogRules.SingleLine(Warn("TeamCraft is not running", "Nobody checked this save.", File("a.ipt"))));
        }

        [Fact]
        public void The_answer_names_the_ticked_files_that_can_be_checked_out()
        {
            var files = new[] { File("a.ipt"), File("b.ipt"), File("c.ipt", canCheckOut: false) };
            var ticked = new HashSet<string> { files[1].Path, files[2].Path };
            var answer = DialogRules.Reply(Choice.CheckOut, files, ticked, true);
            Assert.Equal(Choice.CheckOut, answer.Choice);
            Assert.Equal(new[] { files[1].Path }, answer.Paths);
            Assert.True(answer.Mute);
            Assert.Equal(Choice.Continue, DialogRules.Reply(Choice.CheckOut, files, new HashSet<string>(), false).Choice);
            Assert.Null(DialogRules.Reply(Choice.Continue, files, ticked, false).Paths);
        }

        [Fact]
        public void Reloading_is_the_default_only_when_nothing_gets_lost()
        {
            var clean = new[] { new ReloadFile("C:\\Work\\a.ipt", false) };
            var dirty = new[] { new ReloadFile("C:\\Work\\a.ipt", false), new ReloadFile("C:\\Work\\b.ipt", true) };
            Assert.True(DialogRules.ReloadIsDefault(clean));
            Assert.Null(DialogRules.ReloadLoss(clean));
            Assert.Equal("Reload 1 file", DialogRules.ReloadLabel(clean));
            Assert.False(DialogRules.ReloadIsDefault(dirty));
            Assert.StartsWith("1 file has unsaved changes.", DialogRules.ReloadLoss(dirty));
            Assert.Equal("Discard changes and reload 2 files", DialogRules.ReloadLabel(dirty));
            Assert.Equal("b.ipt", DialogRules.Sort(dirty)[0].Name);
        }

        [Fact]
        public void Files_to_pick_from_are_in_the_order_of_their_names()
        {
            Assert.Equal(
                new[] { "C:\\b\\Axle.ipt", "C:\\a\\hub.ipt", "C:\\b\\hub.ipt" },
                DialogRules.SortPaths(new[] { "C:\\b\\hub.ipt", "C:\\b\\Axle.ipt", "C:\\a\\hub.ipt" }));
            Assert.Equal("0 of 153 selected", DialogRules.PickedText(0, 153));
        }

        [Fact]
        public void Enter_and_Space_wait_half_a_second_and_a_held_key_does_not_count()
        {
            Assert.True(DialogRules.KeyIgnored(TimeSpan.FromMilliseconds(499), false));
            Assert.False(DialogRules.KeyIgnored(TimeSpan.FromMilliseconds(500), false));
            Assert.True(DialogRules.KeyIgnored(TimeSpan.FromSeconds(5), true));
        }
    }
}
