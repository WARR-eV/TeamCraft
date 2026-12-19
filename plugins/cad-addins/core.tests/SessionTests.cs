// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.Json.Nodes;
using Xunit;

namespace TeamCraft.Cad.Tests
{
    /// <summary>The session against a fake CAD program and a fake desktop app.</summary>
    public class SessionTests
    {
        private const string Root = "C:\\Users\\sam\\Documents\\TeamCraft\\ROVER\\";
        private static readonly string Exe = OperatingSystem.IsWindows() ? "C:\\Program Files\\TeamCraft\\teamcraft-desktop.exe" : "/opt/teamcraft/teamcraft-desktop";

        private readonly FakeHost host = new FakeHost();
        private readonly FakeTransport desk = new FakeTransport();
        private readonly CadSession session;
        private int changes;

        public SessionTests()
        {
            session = new CadSession(host, desk, "inventor", "2026.2", "0.1.0");
            session.Changed += () => changes++;
        }

        private static string P(string name) => Root + name;

        private static string LaunchJson => new JsonObject { ["schema"] = "teamcraft.cad.desktop", ["version"] = 1, ["exe"] = Exe }.ToJsonString();

        private static string TurnedOffJson => new JsonObject { ["schema"] = "teamcraft.cad.desktop", ["version"] = 1, ["exe"] = Exe, ["cad_addins"] = false }.ToJsonString();

        /// <summary>Starts, the desktop app answers, welcome: the session is connected, the lines so far are taken.</summary>
        private void Connect(string? user = "Sam Example")
        {
            session.Start();
            desk.Accept();
            host.Pump();
            desk.Receive(Messages.Welcome(user));
            host.Pump();
            desk.Take();
        }

        private void State(string vector, string path, string? file = null)
        {
            var s = Messages.State(vector, path);
            if (file != null)
            {
                s.WithFile(file);
            }
            desk.Receive(s);
            host.Pump();
        }

        private static List<string> Paths(JsonObject line, string list) => line[list]!.AsArray().Select(p => (string)p!).ToList();

        [Fact]
        public void Hello_then_the_open_documents_once_welcomed()
        {
            session.Opened(P("bracket.ipt"));
            session.Opened(P("chassis.iam"));
            session.Opened(P("bracket.ipt"));
            session.Start();
            Assert.Equal(1, desk.Opens);
            Assert.Equal(LinkState.Connecting, session.Link);
            desk.Accept();
            host.Pump();
            var hello = desk.Take().Single();
            Assert.Equal("hello", (string)hello["t"]!);
            Assert.Equal("inventor", (string)hello["cad"]!);
            Assert.Equal("teamcraft.cad", (string)hello["schema"]!);
            desk.Receive(Messages.Welcome());
            host.Pump();
            Assert.Equal(LinkState.Connected, session.Link);
            Assert.Equal("TeamCraft: signed in as Sam Example", session.LinkText);
            var watch = desk.Take().Single();
            Assert.Equal("watch", (string)watch["t"]!);
            Assert.Equal(new[] { P("bracket.ipt"), P("chassis.iam") }, Paths(watch, "add"));
            Assert.Empty(Paths(watch, "remove"));
        }

        [Fact]
        public void The_watch_list_follows_in_batches_and_is_sent_again_after_a_reconnect()
        {
            Connect();
            var parts = Enumerable.Range(0, 150).Select(i => P($"part-{i}.ipt")).ToList();
            foreach (var p in parts)
            {
                session.Opened(p);
            }
            // the opened events go out at once, the watch list a moment later
            Assert.All(desk.Take(), l => Assert.Equal("opened", (string)l["kind"]!));
            host.Advance(CadSession.FlushDelay);
            var batches = desk.Take();
            Assert.Equal(new[] { 64, 64, 22 }, batches.Select(b => Paths(b, "add").Count));
            Assert.Equal(parts, batches.SelectMany(b => Paths(b, "add")));
            // closed: removed; opened and closed again before the flush: nothing
            session.Closed(parts[0]);
            session.Opened(P("short-lived.ipt"));
            session.Closed(P("short-lived.ipt"));
            host.Advance(CadSession.FlushDelay);
            var after = desk.Take().Where(l => (string)l["t"]! == "watch").Single();
            Assert.Equal(new[] { parts[0] }, Paths(after, "remove"));
            Assert.Empty(Paths(after, "add"));
            // the desktop app restarts: everything open is watched again
            desk.Drop();
            host.Pump();
            Assert.Equal(LinkState.NotRunning, session.Link);
            host.Advance(TimeSpan.FromSeconds(1));
            Assert.Equal(2, desk.Opens);
            desk.Accept();
            host.Pump();
            desk.Receive(Messages.Welcome());
            host.Pump();
            var again = desk.Take().Where(l => (string)l["t"]! == "watch").ToList();
            Assert.Equal(parts.Skip(1), again.SelectMany(b => Paths(b, "add")));
        }

        [Fact]
        public void A_missing_desktop_app_is_tried_again_with_a_growing_pause()
        {
            session.Start();
            var pauses = new List<TimeSpan>();
            for (var i = 0; i < 8; i++)
            {
                desk.Refuse();
                host.Pump();
                Assert.Equal(LinkState.NotRunning, session.Link);
                var pause = host.Pending.Single();
                pauses.Add(pause);
                host.Advance(pause);
            }
            Assert.Equal(new[] { 1, 2, 4, 8, 15, 30, 30, 30 }.Select(s => TimeSpan.FromSeconds(s)), pauses);
            Assert.Equal(9, desk.Opens);
            Assert.Equal("TeamCraft is not running.", session.LinkText);
            // once connected, the count starts again
            desk.Accept();
            host.Pump();
            desk.Receive(Messages.Welcome());
            host.Pump();
            desk.Drop();
            host.Pump();
            Assert.Equal(TimeSpan.FromSeconds(1), host.Pending.Single());
        }

        [Fact]
        public void The_first_change_warns_only_when_it_is_not_safe_and_once_per_document()
        {
            Connect();
            session.Opened(P("mine.ipt"));
            session.Opened(P("free.ipt"));
            State("checked out by me, up to date", P("mine.ipt"));
            State("not checked out", P("free.ipt"));
            desk.Take();
            session.DocumentChanged(P("mine.ipt"));
            session.DocumentChanged(P("mine.ipt"));
            host.Pump();
            Assert.Empty(host.Warnings);
            session.DocumentChanged(P("free.ipt"));
            Assert.Empty(host.Warnings); // not inside the CAD program's event
            host.Pump();
            var w = Assert.Single(host.Warnings);
            Assert.Equal(WarningKind.Change, w.Kind);
            Assert.Equal("PRT-000042/A is not checked out. Check it out before you change it – otherwise your changes cannot be checked in.", w.Text);
            Assert.True(w.OfferCheckOut);
            Assert.False(w.OfferStart);
            Assert.Equal("free.ipt is not checked out", w.Title);
            session.DocumentChanged(P("free.ipt"));
            host.Pump();
            Assert.Single(host.Warnings);
            // each document's first change is reported once
            var events = desk.Take();
            Assert.Equal(new[] { P("mine.ipt"), P("free.ipt") }, events.Where(e => (string)e["kind"]! == "first_change").Select(e => (string)e["path"]!));
            Assert.Equal(2, events.Count);
        }

        [Fact]
        public void Check_out_from_the_warning_asks_the_desktop_app()
        {
            Connect();
            session.Opened(P("free.ipt"));
            State("not checked out", P("free.ipt"));
            desk.Take();
            host.Choices.Enqueue(Choice.CheckOut);
            session.DocumentChanged(P("free.ipt"));
            host.Pump();
            var intent = desk.Take().Single(l => (string)l["t"]! == "intent");
            Assert.Equal("check_out", (string)intent["action"]!);
            Assert.Equal(P("free.ipt"), (string)intent["path"]!);
            Assert.Equal(1, desk.Forefronts);
            Assert.StartsWith("Asked TeamCraft to check out free.ipt", session.Notice);
            desk.Receive(new JsonObject { ["t"] = "intent_ack", ["id"] = (long)intent["id"]!, ["ok"] = true, ["text"] = "Confirm the check-out in the TeamCraft window." });
            host.Pump();
            Assert.Equal("Confirm the check-out in the TeamCraft window.", session.Notice);
        }

        [Fact]
        public void A_notice_belongs_to_its_document_and_ends_with_the_request()
        {
            Connect();
            session.Opened(P("free.ipt"));
            session.Opened(P("other.ipt"));
            State("not checked out", P("free.ipt"));
            State("not checked out", P("other.ipt"));
            session.Activated(P("free.ipt"));
            Assert.True(session.CheckOut(P("free.ipt")));
            var intent = desk.Take().Single(l => (string)l["t"]! == "intent");
            desk.Receive(new JsonObject { ["t"] = "intent_ack", ["id"] = (long)intent["id"]!, ["ok"] = true, ["text"] = "Confirm the check-out in the TeamCraft window." });
            host.Pump();
            Assert.Equal("Confirm the check-out in the TeamCraft window.", session.Notice);
            // another document: not its notice
            session.Activated(P("other.ipt"));
            Assert.Null(session.Notice);
            session.Activated(P("free.ipt"));
            Assert.NotNull(session.Notice);
            // a state that changes nothing the user asked for keeps it
            State("not checked out", P("free.ipt"), "modified");
            Assert.NotNull(session.Notice);
            // checked out: done
            State("checked out by me, up to date", P("free.ipt"));
            Assert.Null(session.Notice);
            // an answer is forgotten with the link; a word about the link
            // stays until the link is back
            session.CheckIn(P("free.ipt"));
            Assert.NotNull(session.Notice);
            desk.Drop();
            host.Pump();
            Assert.Null(session.Notice);
            Assert.False(session.CheckOut(P("free.ipt")));
            Assert.Equal("TeamCraft is not running – start it first.", session.Notice);
            session.Activated(P("other.ipt"));
            Assert.Equal("TeamCraft is not running – start it first.", session.Notice);
            host.Advance(TimeSpan.FromSeconds(1));
            desk.Accept();
            host.Pump();
            desk.Receive(Messages.Welcome("Sam Example"));
            host.Pump();
            Assert.Null(session.Notice);
        }

        [Fact]
        public void Somebody_elses_check_out_warns_without_offering_one()
        {
            Connect();
            session.Opened(P("theirs.ipt"));
            State("checked out by somebody else", P("theirs.ipt"));
            session.DocumentChanged(P("theirs.ipt"));
            host.Pump();
            var w = Assert.Single(host.Warnings);
            Assert.False(w.OfferCheckOut);
            Assert.Contains("checked out by Kim Lee", w.Text);
            Assert.Equal(DocMark.Other, session.Find(P("theirs.ipt"))!.Mark);
        }

        [Fact]
        public void A_change_before_the_state_was_known_is_warned_about_when_it_comes()
        {
            Connect();
            session.Opened(P("free.ipt"));
            session.DocumentChanged(P("free.ipt"));
            host.Pump();
            Assert.Empty(host.Warnings);
            Assert.Equal("Waiting for TeamCraft…", session.Find(P("free.ipt"))!.Summary);
            State("not checked out", P("free.ipt"));
            Assert.Single(host.Warnings);
            State("not checked out", P("free.ipt"), "modified");
            Assert.Single(host.Warnings);
        }

        [Fact]
        public void After_its_check_out_ended_an_open_document_warns_again()
        {
            Connect();
            session.Opened(P("part.ipt"));
            State("checked out by me, up to date", P("part.ipt"));
            desk.Take();
            session.DocumentChanged(P("part.ipt"));
            host.Pump();
            Assert.Empty(host.Warnings);
            // checked in (or discarded) in TeamCraft while it stays open: the
            // changes so far were made while it was safe – no warning now
            State("not checked out", P("part.ipt"));
            host.Pump();
            Assert.Empty(host.Warnings);
            // the next change warns, once
            session.DocumentChanged(P("part.ipt"));
            host.Pump();
            var w = Assert.Single(host.Warnings);
            Assert.Equal(WarningKind.Change, w.Kind);
            Assert.True(w.OfferCheckOut);
            session.DocumentChanged(P("part.ipt"));
            host.Pump();
            Assert.Single(host.Warnings);
            // the first change after opening was reported, and only that one
            Assert.Equal(new[] { "first_change" }, desk.Take().Select(l => (string)l["kind"]!));
        }

        [Fact]
        public void After_its_check_out_ended_a_save_is_asked_about_again()
        {
            Connect();
            session.Opened(P("free.ipt"));
            State("not checked out", P("free.ipt"));
            host.Choices.Enqueue(Choice.Continue);
            Assert.True(session.BeforeSave(P("free.ipt")));
            Assert.True(session.BeforeSave(P("free.ipt")));
            Assert.Single(host.Warnings);
            State("checked out by me, up to date", P("free.ipt"));
            Assert.True(session.BeforeSave(P("free.ipt")));
            Assert.Single(host.Warnings);
            State("not checked out", P("free.ipt"));
            host.Choices.Enqueue(Choice.Cancel);
            Assert.False(session.BeforeSave(P("free.ipt")));
            Assert.Equal(2, host.Warnings.Count);
            Assert.Equal(WarningKind.Save, host.Warnings.Last().Kind);
        }

        [Fact]
        public void A_change_the_cad_program_makes_by_itself_does_not_warn_but_a_save_still_asks()
        {
            Connect();
            session.Opened(P("chassis.iam"));
            State("not checked out", P("chassis.iam"));
            desk.Take();
            // Inventor updates the assembly as it opens it
            session.DocumentChanged(P("chassis.iam"), byUser: false);
            host.Pump();
            Assert.Empty(host.Warnings);
            Assert.Empty(desk.Take());
            // the save guard asks all the same
            host.Choices.Enqueue(Choice.Cancel);
            Assert.False(session.BeforeSave(P("chassis.iam")));
            Assert.Equal(WarningKind.Save, Assert.Single(host.Warnings).Kind);
            // the user's own change warns and is reported as before
            host.Choices.Enqueue(Choice.Cancel);
            session.DocumentChanged(P("chassis.iam"));
            host.Pump();
            Assert.Equal(2, host.Warnings.Count);
            Assert.Equal(WarningKind.Change, host.Warnings.Last().Kind);
            Assert.Equal("first_change", (string)desk.Take().Single()["kind"]!);
        }

        [Fact]
        public void A_change_by_the_cad_program_tracks_a_document_the_events_missed()
        {
            Connect();
            var before = changes;
            session.DocumentChanged(P("loaded.ipt"), byUser: false);
            Assert.NotNull(session.Find(P("loaded.ipt")));
            Assert.Equal(before + 1, changes);
            // a second one shows nothing new
            session.DocumentChanged(P("loaded.ipt"), byUser: false);
            Assert.Equal(before + 1, changes);
            Assert.Empty(host.Warnings);
        }

        [Theory]
        [InlineData("inventor", "UpdateAsssemblyComponent", true)]
        [InlineData("inventor", "CompositeChange", false)]
        [InlineData("inventor", "updateasssemblycomponent", false)]
        [InlineData("inventor", null, false)]
        [InlineData("nx", "UpdateAsssemblyComponent", false)]
        public void Changes_the_cad_program_makes_by_itself(string cad, string? command, bool byProgram) =>
            Assert.Equal(byProgram, CadChanges.ByProgram(cad, command));

        [Fact]
        public void Without_the_desktop_app_a_read_only_file_still_warns_and_offers_to_start_it()
        {
            host.DesktopInfo = LaunchJson;
            host.ReadOnly.Add(P("locked.ipt"));
            session.Start();
            desk.Refuse();
            host.Pump();
            Assert.True(session.CanStartDesktop);
            session.Opened(P("locked.ipt"));
            session.Opened(P("writable.ipt"));
            Assert.Equal("State unknown – not connected to TeamCraft", session.Find(P("locked.ipt"))!.Summary);
            Assert.Equal(DocMark.Unknown, session.Find(P("locked.ipt"))!.Mark);
            session.DocumentChanged(P("writable.ipt"));
            host.Pump();
            Assert.Empty(host.Warnings);
            host.Choices.Enqueue(Choice.StartDesktop);
            session.DocumentChanged(P("locked.ipt"));
            host.Pump();
            var w = Assert.Single(host.Warnings);
            Assert.Contains("locked.ipt is read-only", w.Text);
            Assert.Contains("TeamCraft is not running", w.Text);
            Assert.True(w.OfferStart);
            Assert.False(w.OfferCheckOut);
            Assert.Equal(new[] { Exe }, host.Started);
            Assert.Equal("Starting TeamCraft…", session.Notice);
            // the next attempt comes soon
            Assert.Equal(TimeSpan.FromSeconds(1), host.Pending.Single());
            host.Advance(TimeSpan.FromSeconds(1));
            Assert.Equal(2, desk.Opens);
        }

        [Fact]
        public void A_desktop_app_whose_organization_turned_the_add_ins_off_is_not_offered()
        {
            host.DesktopInfo = TurnedOffJson;
            host.ReadOnly.Add(P("locked.ipt"));
            session.Start();
            desk.Refuse();
            host.Pump();
            Assert.Equal(LinkState.NotRunning, session.Link);
            Assert.Equal(CadSession.TurnedOffText, session.LinkText);
            Assert.False(session.CanStartDesktop);
            // a read-only file still warns, without Start TeamCraft
            session.DocumentChanged(P("locked.ipt"));
            host.Pump();
            var w = Assert.Single(host.Warnings);
            Assert.False(w.OfferStart);
            Assert.Contains("locked.ipt is read-only", w.Text);
            Assert.Contains("turned off", w.Text);
            Assert.DoesNotContain("TeamCraft is not running", w.Text);
            // starting it would not help
            session.StartDesktop();
            Assert.Empty(host.Started);
            Assert.Equal(CadSession.TurnedOffText, session.Notice);
            // the policy removed and the desktop app started once more: offered again
            host.DesktopInfo = LaunchJson;
            Assert.True(session.CanStartDesktop);
            Assert.Equal("TeamCraft is not running.", session.LinkText);
        }

        [Fact]
        public void Without_cad_link_json_there_is_nothing_to_start()
        {
            host.ReadOnly.Add(P("locked.ipt"));
            session.Start();
            desk.Refuse();
            host.Pump();
            Assert.False(session.CanStartDesktop);
            session.DocumentChanged(P("locked.ipt"));
            host.Pump();
            Assert.False(Assert.Single(host.Warnings).OfferStart);
            session.StartDesktop();
            Assert.Empty(host.Started);
            Assert.Contains("not found", session.Notice);
        }

        [Fact]
        public void The_save_guard_asks_before_an_unsafe_save()
        {
            Connect();
            session.Opened(P("free.ipt"));
            session.Opened(P("mine.ipt"));
            session.Opened(P("sketch.ipt"));
            State("not checked out", P("free.ipt"));
            State("checked out by me, changed here", P("mine.ipt"));
            State("a new file in the working folder", P("sketch.ipt"));
            desk.Take();
            Assert.True(session.BeforeSave(P("mine.ipt")));
            Assert.True(session.BeforeSave(P("sketch.ipt")));
            Assert.True(session.BeforeSave(""));
            Assert.Empty(host.Warnings);
            host.Choices.Enqueue(Choice.Cancel);
            Assert.False(session.BeforeSave(P("free.ipt")));
            Assert.Equal(WarningKind.Save, host.Warnings.Last().Kind);
            Assert.Equal("Save free.ipt?", host.Warnings.Last().Title);
            Assert.True(host.Warnings.Last().OfferCheckOut);
            host.Choices.Enqueue(Choice.CheckOut);
            Assert.False(session.BeforeSave(P("free.ipt")));
            Assert.Equal("check_out", (string)desk.Take().Single()["action"]!);
            host.Choices.Enqueue(Choice.Continue);
            Assert.True(session.BeforeSave(P("free.ipt")));
            // "save anyway" is not asked again for this document
            Assert.True(session.BeforeSave(P("free.ipt")));
            Assert.Equal(3, host.Warnings.Count);
        }

        [Fact]
        public void The_save_guard_without_the_desktop_app_looks_at_the_read_only_flag()
        {
            host.ReadOnly.Add(P("locked.ipt"));
            session.Start();
            desk.Refuse();
            host.Pump();
            session.Opened(P("locked.ipt"));
            Assert.True(session.BeforeSave(P("writable.ipt")));
            host.Choices.Enqueue(Choice.Cancel);
            Assert.False(session.BeforeSave(P("locked.ipt")));
            Assert.Contains("read-only", Assert.Single(host.Warnings).Text);
        }

        [Fact]
        public void Save_and_check_in_saves_first()
        {
            Connect();
            session.Opened(P("mine.ipt"));
            State("checked out by me, changed here", P("mine.ipt"));
            desk.Take();
            Assert.True(session.CheckIn(P("mine.ipt")));
            Assert.Equal(new[] { P("mine.ipt") }, host.Saved);
            Assert.Equal("check_in", (string)desk.Take().Single()["action"]!);
            host.SaveSucceeds = false;
            Assert.False(session.CheckIn(P("mine.ipt")));
            Assert.Empty(desk.Take());
            Assert.Equal("mine.ipt was not saved – nothing was checked in.", session.Notice);
            // not checked out: not even saved
            session.Opened(P("free.ipt"));
            State("not checked out", P("free.ipt"));
            Assert.False(session.CheckIn(P("free.ipt")));
            Assert.Equal(2, host.Saved.Count);
            Assert.Equal("PRT-000042/A is not checked out by you.", session.Notice);
        }

        [Fact]
        public void Get_latest_offers_to_reload_once_the_file_is_up_to_date()
        {
            Connect();
            session.Opened(P("old.ipt"));
            State("not checked out, newer version on the server", P("old.ipt"));
            desk.Take();
            Assert.True(session.GetLatest(P("old.ipt")));
            var intent = desk.Take().Single();
            Assert.Equal("get_latest", (string)intent["action"]!);
            desk.Receive(new JsonObject { ["t"] = "intent_ack", ["id"] = (long)intent["id"]!, ["ok"] = true, ["text"] = "Choose what to get in the TeamCraft window." });
            host.Pump();
            Assert.Empty(host.Reloads);
            State("not checked out", P("old.ipt"));
            Assert.Equal(new[] { P("old.ipt") }, host.Reloads);
            // once
            State("not checked out", P("old.ipt"), "outdated");
            State("not checked out", P("old.ipt"));
            Assert.Single(host.Reloads);
        }

        [Fact]
        public void A_refused_get_latest_offers_no_reload()
        {
            Connect();
            session.Opened(P("old.ipt"));
            State("not checked out, newer version on the server", P("old.ipt"));
            session.GetLatest(P("old.ipt"));
            var intent = desk.Take().Single(l => (string)l["t"]! == "intent");
            desk.Receive(new JsonObject { ["t"] = "intent_ack", ["id"] = (long)intent["id"]!, ["ok"] = false, ["text"] = "no" });
            host.Pump();
            State("not checked out", P("old.ipt"));
            Assert.Empty(host.Reloads);
        }

        [Fact]
        public void Buttons_follow_the_state_only_while_connected()
        {
            Connect();
            session.Opened(P("mine.ipt"));
            session.Activated(P("mine.ipt"));
            Assert.Equal(Buttons.None, session.ButtonsFor(P("mine.ipt")));
            State("checked out by me, up to date", P("mine.ipt"));
            var b = session.ButtonsFor(session.Active!.Path);
            Assert.True(b.CheckIn && b.GetLatest && b.Show);
            Assert.False(b.CheckOut);
            Assert.Equal(DocMark.Mine, session.Active.Mark);
            Assert.Equal("WIP · Checked out by you", session.Active.Summary);
            desk.Drop();
            host.Pump();
            Assert.Equal(Buttons.None, session.ButtonsFor(P("mine.ipt")));
            Assert.Null(session.Find(P("mine.ipt"))!.State);
            Assert.False(session.CheckOut(P("mine.ipt")));
            Assert.Equal("TeamCraft is not running – start it first.", session.Notice);
        }

        [Fact]
        public void Marks_of_the_documents_in_the_list()
        {
            Connect();
            var cases = new Dictionary<string, DocMark>
            {
                ["checked out by me, up to date"] = DocMark.Mine,
                ["not checked out"] = DocMark.Free,
                ["checked out by somebody else"] = DocMark.Other,
                ["released, the newest revision"] = DocMark.Frozen,
                ["my check-out was released by somebody else"] = DocMark.Free,
                ["no connection, not checked out"] = DocMark.Frozen,
                ["outside the working folder"] = DocMark.Unmanaged,
            };
            var i = 0;
            foreach (var c in cases)
            {
                var p = P($"doc-{i++}.ipt");
                session.Opened(p);
                State(c.Key, p);
                Assert.True(c.Value == session.Find(p)!.Mark, c.Key);
            }
            Assert.Equal(cases.Count, session.Documents.Count);
        }

        [Fact]
        public void A_refusing_desktop_app_says_why()
        {
            session.Start();
            desk.Accept();
            host.Pump();
            desk.Receive(new JsonObject { ["t"] = "error", ["text"] = "This add-in speaks protocol version 2 – update TeamCraft.", ["fatal"] = true });
            host.Pump();
            desk.Drop();
            host.Pump();
            Assert.Equal(LinkState.Refused, session.Link);
            Assert.Equal("This add-in speaks protocol version 2 – update TeamCraft.", session.LinkText);
            Assert.Single(host.Pending);
            // a desktop app of another major version
            host.Advance(host.Pending.Single());
            desk.Accept();
            host.Pump();
            var welcome = Messages.Welcome();
            welcome["version"] = 2;
            desk.Receive(welcome);
            host.Pump();
            Assert.Equal(LinkState.Refused, session.Link);
            Assert.Contains("update the TeamCraft add-in", session.LinkText);
        }

        [Fact]
        public void Nobody_signed_in_or_no_server()
        {
            Connect(user: null);
            Assert.Equal("TeamCraft is running, but nobody is signed in.", session.LinkText);
            desk.Receive(Messages.Welcome("", reachable: false));
            host.Pump();
            Assert.StartsWith("TeamCraft has no connection to the server", session.LinkText);
        }

        [Fact]
        public void Callbacks_of_an_old_connection_are_ignored()
        {
            Connect();
            session.Opened(P("a.ipt"));
            var old = desk.Link!;
            desk.Drop();
            host.Pump();
            host.Advance(TimeSpan.FromSeconds(1));
            Assert.NotSame(old, desk.Link);
            old.Received(Messages.State("not checked out", P("a.ipt")).ToJsonString());
            old.Closed("late");
            host.Pump();
            Assert.Null(session.Find(P("a.ipt"))!.State);
            // the late "closed" of the old connection schedules no retry
            Assert.Empty(host.Pending);
            Assert.Equal("TeamCraft is not running.", session.LinkText);
        }

        [Fact]
        public void Save_as_moves_the_document_to_its_new_name()
        {
            Connect();
            session.Opened(P("bracket.ipt"));
            session.Activated(P("bracket.ipt"));
            host.Advance(CadSession.FlushDelay);
            desk.Take();
            session.SavedAs(P("bracket.ipt"), P("bracket-2.ipt"));
            var lines = desk.Take();
            var ev = lines.Single(l => (string)l["t"]! == "event");
            Assert.Equal("saved_as", (string)ev["kind"]!);
            Assert.Equal(P("bracket-2.ipt"), (string)ev["path"]!);
            Assert.Equal(P("bracket.ipt"), (string)ev["old_path"]!);
            Assert.Equal(P("bracket-2.ipt"), session.Active!.Path);
            Assert.Null(session.Find(P("bracket.ipt")));
            host.Advance(CadSession.FlushDelay);
            var watch = desk.Take().Single();
            Assert.Equal(new[] { P("bracket-2.ipt") }, Paths(watch, "add"));
            Assert.Equal(new[] { P("bracket.ipt") }, Paths(watch, "remove"));
            // a document saved for the first time
            session.Activated(null);
            session.SavedAs("", P("new.ipt"));
            Assert.Equal(P("new.ipt"), session.Active!.Path);
            // a plain save is only an event
            session.SavedAs(P("new.ipt"), P("NEW.ipt"));
            Assert.Equal("saved", (string)desk.Take().Last()["kind"]!);
        }

        [Fact]
        public void Sync_tracks_what_the_events_missed()
        {
            Connect();
            session.Opened(P("a.ipt"));
            session.Opened(P("gone.ipt"));
            session.Sync(new[] { P("a.ipt"), P("b.ipt"), "", P("B.ipt") });
            Assert.Equal(new[] { P("a.ipt"), P("b.ipt") }, session.Documents.Select(d => d.Path));
            host.Advance(CadSession.FlushDelay);
            var watch = desk.Take().Single(l => (string)l["t"]! == "watch");
            Assert.Equal(new[] { P("a.ipt"), P("b.ipt") }, Paths(watch, "add"));
            Assert.Empty(Paths(watch, "remove"));
        }

        [Fact]
        public void Unsaved_documents_are_not_tracked()
        {
            Connect();
            session.Opened("");
            session.Activated("");
            session.DocumentChanged("");
            host.Pump();
            Assert.Empty(session.Documents);
            Assert.Null(session.Active);
            Assert.Empty(host.Warnings);
            Assert.Empty(desk.Take());
        }

        [Fact]
        public void Disposing_ends_the_link_and_the_retries()
        {
            session.Start();
            desk.Refuse();
            host.Pump();
            session.Dispose();
            host.Advance(TimeSpan.FromMinutes(5));
            Assert.Equal(1, desk.Opens);
            Assert.True(changes > 0);
        }
    }
}
