// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.Json.Nodes;
using Xunit;

namespace TeamCraft.Cad.Tests
{
    /// <summary>The desktop app asks to put a file into the active assembly (<c>place</c>).</summary>
    public class PlaceTests
    {
        private const string Folder = "C:\\Users\\sam\\Documents\\TeamCraft";
        private const string Chassis = Folder + "\\ROVER\\chassis.iam";
        private const string Bracket = Folder + "\\ROVER\\bracket.ipt";

        private readonly FakeHost host = new FakeHost { MainWindow = 4711 };
        private readonly FakeTransport desk = new FakeTransport();
        private readonly FakeCad cad = new FakeCad();
        private readonly CadSession session;
        private TimeSpan late;

        public PlaceTests()
        {
            var channel = new PlaceChannel(desk, host, cad, () => host.Now + late);
            session = new CadSession(host, channel, "inventor", "2026.2", "0.1.0");
            channel.Attach(session);
            session.Start();
            desk.Accept();
            host.Pump();
        }

        private void Welcome(bool places)
        {
            var welcome = Messages.Welcome();
            if (places)
            {
                welcome["capabilities"]!.AsArray().Add("place");
            }
            desk.Receive(welcome);
            host.Pump();
        }

        // the assembly is active and has this state
        private void Editing(bool mine = true, string? unmanaged = null, string? file = null)
        {
            session.Activated(Chassis);
            cad.ActiveAssembly = Chassis;
            var state = new JsonObject { ["t"] = "state", ["path"] = Chassis };
            if (unmanaged != null)
            {
                state["unmanaged"] = unmanaged;
            }
            else
            {
                state["item"] = "PRT-000001";
                state["revision"] = "A";
                state["file"] = file;
                state["lock"] = mine ? new JsonObject { ["me"] = true, ["by"] = "Sam Example" } : null;
                state["edit"] = new JsonObject { ["ok"] = mine, ["check_out"] = !mine };
            }
            desk.Receive(state);
            host.Pump();
        }

        private List<JsonObject> Ask(string path = Bracket, string into = Chassis)
        {
            desk.Take();
            desk.Receive(new JsonObject { ["t"] = "place", ["id"] = 5, ["path"] = path, ["folder"] = Folder, ["into"] = into });
            host.Pump();
            return desk.Take().Where(l => ((string)l["t"]!).StartsWith("place", StringComparison.Ordinal)).ToList();
        }

        private string? Refused(string path = Bracket)
        {
            var sent = Ask(path);
            var ack = Assert.Single(sent);
            Assert.False((bool)ack["ok"]!);
            Assert.Empty(cad.Placed);
            return (string?)ack["text"];
        }

        [Fact]
        public void The_desktop_app_hears_of_the_active_assembly_only_when_it_can_place()
        {
            Welcome(places: false);
            desk.Take();
            session.Activated(Chassis);
            host.Pump();
            Assert.DoesNotContain(desk.Take(), l => (string)l["t"]! == "active");
        }

        [Fact]
        public void Each_change_of_the_active_assembly_is_told_once()
        {
            Welcome(places: true);
            desk.Take();
            session.Activated(Chassis);
            session.Activated(Chassis);
            session.Activated(Bracket, Chassis);
            var told = desk.Take().Where(l => (string)l["t"]! == "active").Select(l => (string?)l["path"]).ToList();
            Assert.Equal(new[] { Chassis, null }, told);
        }

        [Fact]
        public void It_is_taken_and_then_placed_by_the_user()
        {
            Welcome(places: true);
            Editing();
            var sent = Ask();
            Assert.Equal(new[] { "place_ack", "place_done" }, sent.Select(l => (string)l["t"]!));
            Assert.True((bool)sent[0]["ok"]!);
            Assert.Equal(4711L, (long)sent[0]["window"]!);
            Assert.Equal("picking", (string)sent[1]["result"]!);
            Assert.Equal(new[] { Bracket + "|" + Chassis }, cad.Placed);
        }

        [Fact]
        public void An_assembly_that_is_not_checked_out_is_left_alone()
        {
            Welcome(places: true);
            Editing(mine: false);
            Assert.Equal("Check out chassis.iam first, then place bracket.ipt.", Refused());
        }

        [Fact]
        public void A_new_assembly_of_the_working_folder_takes_files_one_outside_does_not()
        {
            Welcome(places: true);
            Editing(unmanaged: "outside");
            Assert.Contains("not in your TeamCraft working folder", Refused());
            Editing(unmanaged: "new");
            Assert.True((bool)Ask()[0]["ok"]!);
        }

        [Fact]
        public void Nothing_is_placed_without_an_assembly_during_a_command_or_from_elsewhere()
        {
            Welcome(places: true);
            Assert.Contains("No saved assembly", Refused());
            Editing();
            cad.Busy = true;
            Assert.Contains("running command", Refused());
            cad.Busy = false;
            Assert.Contains("working folder", Refused("C:\\Temp\\bracket.ipt"));
            Assert.Contains("working folder", Refused(Folder + "\\ROVER\\..\\..\\bracket.ipt"));
            Assert.Contains("not an Inventor part", Refused(Folder + "\\ROVER\\drawing.idw"));
            Assert.Contains("into itself", Refused(Chassis.ToUpperInvariant()));
        }

        [Fact]
        public void A_circle_and_a_no_of_the_user_end_as_failed()
        {
            Welcome(places: true);
            Editing();
            cad.Circle = true;
            var done = Ask(Folder + "\\ROVER\\arm.iam")[1];
            Assert.Equal("failed", (string)done["result"]!);
            Assert.Contains("cannot contain itself", (string)done["text"]!);
            Assert.Empty(cad.Placed);
            cad.Circle = false;
            cad.Result = Inserted.Declined;
            Assert.Equal("failed", (string)Ask()[1]["result"]!);
            cad.Result = Inserted.AtOrigin;
            Assert.Equal("placed", (string)Ask()[1]["result"]!);
        }

        [Fact]
        public void Another_assembly_than_the_chosen_one_takes_nothing()
        {
            Welcome(places: true);
            Editing();
            var sent = Ask(into: Folder + "\\ROVER\\arm.iam");
            Assert.Equal(
                "bracket.ipt was meant for arm.iam, but chassis.iam is active in Inventor now. Nothing was placed.",
                (string)Assert.Single(sent)["text"]!);
            Assert.Contains("meant for another assembly", (string)Ask(into: "")[0]["text"]!);
            Assert.Empty(cad.Placed);
        }

        [Theory]
        [InlineData("outdated")]
        [InlineData("conflict")]
        [InlineData("missing")]
        public void An_assembly_behind_the_server_is_got_first(string file)
        {
            Welcome(places: true);
            Editing(file: file);
            Assert.Contains("Get latest first", Refused());
        }

        [Fact]
        public void An_assembly_replaced_on_disk_is_reloaded_first()
        {
            Welcome(places: true);
            host.ReloadAccepted = false;
            Editing(file: "outdated");
            Editing(file: "up_to_date");
            Assert.StartsWith("Reload chassis.iam first", Refused());
        }

        [Fact]
        public void A_request_expires_when_the_cad_program_is_busy_too_long()
        {
            Welcome(places: true);
            Editing();
            desk.Take();
            desk.Receive(new JsonObject { ["t"] = "place", ["id"] = 5, ["path"] = Bracket, ["folder"] = Folder, ["into"] = Chassis });
            late = TimeSpan.FromSeconds(21);
            host.Pump();
            var ack = Assert.Single(desk.Take(), l => (string)l["t"]! == "place_ack");
            Assert.False((bool)ack["ok"]!);
            Assert.Contains("Click Place in Inventor again", (string)ack["text"]!);
            Assert.Empty(cad.Placed);
        }

        private sealed class FakeCad : IPlaceHost
        {
            public string? ActiveAssembly { get; set; }

            public bool Busy { get; set; }

            public bool Circle { get; set; }

            public Inserted Result { get; set; } = Inserted.Picking;

            public List<string> Placed { get; } = new List<string>();

            public bool Contains(string file, string into) => Circle;

            public Inserted Insert(string file, string into)
            {
                if (Result != Inserted.Declined)
                {
                    Placed.Add(file + "|" + into);
                }
                return Result;
            }
        }
    }
}
