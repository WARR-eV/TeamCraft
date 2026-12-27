// SPDX-License-Identifier: MPL-2.0
using System.Linq;
using TeamCraft.Cad.Windows;
using Xunit;

namespace TeamCraft.Cad.Tests
{
    /// <summary>A document older than its file is never saved over it, whatever the states told.</summary>
    public class StaleTests
    {
        private const string Root = "C:\\Users\\sam\\Documents\\TeamCraft\\ROVER\\";
        private const string Free = "not checked out";
        private const string Mine = "checked out by me, up to date";

        private readonly FakeHost host = new FakeHost();
        private readonly FakeTransport desk = new FakeTransport();
        private readonly CadSession session;

        public StaleTests()
        {
            session = new CadSession(host, desk, "inventor", "2026.2", "0.1.0");
            session.Start();
            Connect();
        }

        private static string P(string name) => Root + name;

        private void Connect()
        {
            desk.Accept();
            host.Pump();
            desk.Receive(Messages.Welcome());
            host.Pump();
            desk.Take();
        }

        private void Reconnect()
        {
            desk.Drop();
            host.Advance(System.TimeSpan.FromMinutes(1));
            Connect();
        }

        private void State(string name, string vector)
        {
            desk.Receive(Messages.State(vector, P(name)));
            host.Pump();
        }

        private void Open(string name, string vector)
        {
            host.Stamps[P(name)] = "as loaded";
            session.Opened(P(name));
            State(name, vector);
            session.DocumentChanged(P(name));
            host.Pump();
            host.Warnings.Clear();
        }

        // the CAD program writes the file between before and after
        private bool Save(string name, string written)
        {
            var go = session.BeforeSave(P(name));
            if (go)
            {
                host.Stamps[P(name)] = written;
                session.Saved(P(name));
            }
            else
            {
                session.SaveAborted(P(name));
            }
            return go;
        }

        [Theory]
        [InlineData(false)]
        [InlineData(true)]
        public void Nothing_is_checked_in_when_a_changed_file_is_old(bool all)
        {
            Open("chassis.iam", Mine);
            Open("a.ipt", Mine);
            host.Uses[P("chassis.iam")] = new[] { P("a.ipt") };
            host.Dirty.AddRange(new[] { P("chassis.iam"), P("a.ipt") });
            host.Stamps[P("a.ipt")] = "newer";
            session.Activated(P("chassis.iam"));
            desk.Take();
            Assert.False(all ? session.CheckInAll() : session.CheckIn(P("chassis.iam")));
            Assert.Empty(desk.Take());
            Assert.Empty(host.Saved);
            Assert.Contains("a.ipt", session.Notice!);
            Assert.Contains("load it again", session.Notice!);
        }

        [Theory]
        [InlineData("told")]
        [InlineData(null)]
        public void Nothing_is_checked_in_when_a_file_that_may_be_the_users_would_be_left_out(string? vector)
        {
            Open("chassis.iam", Mine);
            session.Opened(P("a.ipt"));
            if (vector != null)
            {
                var state = Messages.State(Mine, P("a.ipt"));
                state["edit"] = new System.Text.Json.Nodes.JsonObject { ["ok"] = false, ["check_out"] = false, ["why"] = "Behind the server." };
                desk.Receive(state);
                host.Pump();
            }
            host.Uses[P("chassis.iam")] = new[] { P("a.ipt") };
            host.Dirty.AddRange(new[] { P("chassis.iam"), P("a.ipt") });
            desk.Take();
            Assert.False(session.CheckIn(P("chassis.iam")));
            Assert.Empty(host.Saved);
            Assert.DoesNotContain(desk.Take(), l => (string?)l["t"] == "intent");
            Assert.Contains("a.ipt", session.Notice!);
        }

        [Fact]
        public void Old_outlives_closing_until_the_file_is_loaded_afresh()
        {
            Open("a.ipt", Mine);
            var behind = Messages.State(Mine, P("a.ipt")).WithFile("outdated");
            desk.Receive(behind);
            host.Pump();
            State("a.ipt", Mine);
            Assert.Equal(new[] { P("a.ipt") }, session.OldInCad);
            // its window closes, an assembly keeps it in memory; no stamp to go by
            host.Stamps.Clear();
            session.Closed(P("a.ipt"));
            session.Sync(new[] { P("a.ipt") });
            Assert.Equal(new[] { P("a.ipt") }, session.OldInCad);
            Assert.False(Save("a.ipt", "old content"));
            session.Closed(P("a.ipt"));
            session.Sync(System.Array.Empty<string>());
            session.Opened(P("a.ipt"));
            Assert.Empty(session.OldInCad);
        }

        [Theory]
        [InlineData(false)]
        [InlineData(true)]
        public void A_never_saved_part_is_named_and_nothing_is_checked_in(bool all)
        {
            Open("chassis.iam", Mine);
            host.Unfiled[P("chassis.iam")] = new[] { "Part7" };
            host.Dirty.Add(P("chassis.iam"));
            session.Activated(P("chassis.iam"));
            desk.Take();
            Assert.False(all ? session.CheckInAll() : session.CheckIn(P("chassis.iam")));
            Assert.Empty(desk.Take());
            Assert.Empty(host.Saved);
            Assert.Contains("Part7", session.Notice!);
        }

        [Theory]
        [InlineData("outdated")]
        [InlineData("missing")]
        public void A_checked_out_file_still_being_fetched_is_not_saved_over(string file)
        {
            Open("a.ipt", Mine);
            session.SkipUnsafeSaves = false;
            desk.Receive(Messages.State(Mine, P("a.ipt")).WithFile(file));
            host.Pump();
            Assert.False(Save("a.ipt", "mine"));
            host.Advance(CadSession.SaveQuiet);
            Assert.Contains("get the latest", Assert.Single(Assert.Single(host.Warnings).Files).Reason);
        }

        [Theory]
        [InlineData(3)]
        [InlineData(20)]
        public void The_save_after_a_check_out_waits_for_the_file_to_be_writable(int writableAfter)
        {
            Open("a.ipt", Free);
            host.ReadOnly.Add(P("a.ipt"));
            host.Choices.Enqueue(Choice.CheckOut);
            Assert.False(Save("a.ipt", "mine"));
            host.Advance(CadSession.SaveQuiet);
            State("a.ipt", Mine);
            host.Advance(CadSession.SaveQuiet);
            Assert.Empty(host.Saved);
            for (var i = 0; i < CadSession.SaveTries + 2; i++)
            {
                if (i == writableAfter)
                {
                    host.ReadOnly.Clear();
                }
                host.Advance(CadSession.SaveRetry);
            }
            var inTime = writableAfter < CadSession.SaveTries;
            Assert.Equal(inTime ? 1 : 0, host.Saved.Count);
            session.Activated(P("a.ipt"));
            Assert.Contains(inTime ? "checked out and saved" : "still read-only", session.Notice!);
        }

        [Theory]
        [InlineData("as loaded", false)]
        [InlineData("replaced", true)]
        public void A_conflict_that_ends_makes_a_file_old_only_when_it_was_replaced(string onDisk, bool old)
        {
            Open("a.ipt", Mine);
            desk.Receive(Messages.State(Mine, P("a.ipt")).WithFile("conflict"));
            host.Pump();
            host.Stamps[P("a.ipt")] = onDisk;
            State("a.ipt", Mine);
            Assert.Equal(old ? 1 : 0, session.OldInCad.Count);
        }

        [Fact]
        public void A_checked_out_file_in_conflict_can_be_saved()
        {
            Open("a.ipt", Mine);
            host.Dirty.Add(P("a.ipt"));
            desk.Receive(Messages.State(Mine, P("a.ipt")).WithFile("conflict"));
            host.Pump();
            Assert.True(Save("a.ipt", "mine"));
            desk.Take();
            Assert.True(session.CheckIn(P("a.ipt")));
            Assert.Equal(new[] { P("a.ipt") }, host.Saved);
        }

        [Fact]
        public void The_save_after_a_check_out_waits_for_the_download()
        {
            Open("a.ipt", Free);
            host.Choices.Enqueue(Choice.CheckOut);
            Assert.False(Save("a.ipt", "old content"));
            host.Advance(CadSession.SaveQuiet);
            host.Warnings.Clear();
            desk.Receive(Messages.State(Mine, P("a.ipt")).WithFile("outdated"));
            host.Pump();
            host.Advance(CadSession.SaveQuiet);
            Assert.Empty(host.Saved);
            Assert.Empty(host.Warnings);
            host.Stamps[P("a.ipt")] = "downloaded";
            State("a.ipt", Mine);
            host.Advance(CadSession.SaveQuiet);
            Assert.Empty(host.Saved);
            Assert.Contains("load it again", session.Notice!);
        }

        [Fact]
        public void What_a_reload_opens_again_is_not_old()
        {
            Open("chassis.iam", Mine);
            Open("a.ipt", Mine);
            host.Stamps[P("a.ipt")] = "newer";
            // the assembly changed on disk too and is read again with the part
            host.Stamps[P("chassis.iam")] = "newer";
            host.WhileReloading = () =>
            {
                session.Loaded(P("chassis.iam"));
                session.Loaded(P("a.ipt"));
            };
            Assert.False(Save("a.ipt", "old content"));
            host.Advance(CadSession.SaveQuiet);
            host.Advance(CadSession.ReloadDelay);
            Assert.True(Save("chassis.iam", "mine"));
            Assert.True(Save("a.ipt", "mine"));
            Assert.Empty(session.OldInCad);
        }

        [Fact]
        public void The_end_of_a_save_takes_the_saved_files_as_they_are_then()
        {
            Open("a.ipt", Mine);
            Open("b.ipt", Mine);
            Assert.True(Save("a.ipt", "written"));
            host.Stamps[P("a.ipt")] = "touched after the save";
            host.Stamps[P("b.ipt")] = "somebody else";
            host.Advance(CadSession.SaveQuiet);
            Assert.True(Save("a.ipt", "next"));
            Assert.False(Save("b.ipt", "old content"));
        }

        [Fact]
        public void A_late_check_out_is_told_and_saves_nothing()
        {
            Open("a.ipt", Free);
            host.Choices.Enqueue(Choice.CheckOut);
            Assert.False(Save("a.ipt", "mine"));
            host.Advance(CadSession.SaveQuiet);
            var intent = desk.Take().Single(l => (string?)l["t"] == "intent");
            desk.Receive(new System.Text.Json.Nodes.JsonObject { ["t"] = "intent_ack", ["id"] = (long)intent["id"]!, ["ok"] = true, ["text"] = "Confirm it." });
            host.Pump();
            host.Advance(CadSession.SaveAfterCheckOut);
            State("a.ipt", Mine);
            host.Advance(CadSession.SaveQuiet);
            Assert.Empty(host.Saved);
            session.Activated(P("a.ipt"));
            Assert.Contains("not saved", session.Notice!);
        }

        [Fact]
        public void A_file_closed_right_after_saving_gets_no_stamp_back()
        {
            Open("a.ipt", Mine);
            Assert.True(Save("a.ipt", "written"));
            session.Closed(P("a.ipt"));
            session.Sync(System.Array.Empty<string>());
            host.Advance(CadSession.SaveQuiet);
            host.Stamps[P("a.ipt")] = "newer";
            session.Opened(P("a.ipt"));
            State("a.ipt", Mine);
            Assert.True(Save("a.ipt", "next"));
        }

        [Fact]
        public void For_a_replaced_file_the_reload_is_the_next_step()
        {
            Open("a.ipt", Mine);
            session.DocumentChanged(P("a.ipt"));
            host.Pump();
            host.Stamps[P("a.ipt")] = "newer";
            Assert.False(Save("a.ipt", "mine"));
            var d = session.Find(P("a.ipt"))!;
            Assert.Equal(Attention.OldInCad, d.Attention);
            Assert.Equal(DocStep.None, d.Step);
            Assert.Contains("Save Copy As", Advice.ReloadReason(d.Changed || d.NotSaved));
            Assert.Equal("TeamCraft got a newer version of 1 open file", DialogRules.ReloadTitle(1));
            Assert.Contains("are reloaded too", DialogRules.ReloadText(1, 2));
        }

        // after "Get latest": nothing is written, and the document stays the old one
        [Theory]
        [InlineData("kAfter")]
        [InlineData("kAbort")]
        public void A_replaced_unchanged_read_only_part_passes_and_stays_to_be_loaded_again(string end)
        {
            Open("a.ipt", Mine);
            host.ReadOnly.Add(P("a.ipt"));
            host.Stamps[P("a.ipt")] = "newer";
            Assert.True(session.BeforeSave(P("a.ipt"), P("a.ipt"), changed: false));
            if (end == "kAfter")
            {
                session.Saved(P("a.ipt"));
            }
            else
            {
                session.SaveAborted(P("a.ipt"));
            }
            host.Advance(CadSession.SaveQuiet);
            Assert.Equal(new[] { P("a.ipt") }, session.OldInCad);
            host.ReadOnly.Remove(P("a.ipt"));
            Assert.False(Save("a.ipt", "mine"));
        }

        [Theory]
        [InlineData(true, false, true)]
        [InlineData(false, true, true)]
        [InlineData(false, false, false)]
        public void A_replaced_part_that_is_changed_old_or_writable_is_refused(bool changed, bool older, bool readOnly)
        {
            Open("a.ipt", Mine);
            if (readOnly)
            {
                host.ReadOnly.Add(P("a.ipt"));
            }
            host.Stamps[P("a.ipt")] = "newer";
            Assert.False(session.BeforeSave(P("a.ipt"), P("a.ipt"), changed, older));
        }

        [Fact]
        public void A_file_replaced_while_it_passes_gets_no_new_stamp()
        {
            Open("a.ipt", Mine);
            host.ReadOnly.Add(P("a.ipt"));
            Assert.True(session.BeforeSave(P("a.ipt"), P("a.ipt"), changed: false));
            host.Stamps[P("a.ipt")] = "newer";
            session.Saved(P("a.ipt"));
            host.Advance(CadSession.SaveQuiet);
            host.ReadOnly.Remove(P("a.ipt"));
            Assert.False(Save("a.ipt", "mine"));
        }

        [Fact]
        public void A_cancelled_save_all_names_the_stale_file_that_stays_unsaved()
        {
            Open("a.ipt", Mine);
            host.Dirty.Add(P("a.ipt"));
            host.Stamps[P("a.ipt")] = "newer";
            session.CommandStarted(CadSession.SaveAllCommand);
            session.CommandEnded(CadSession.SaveAllCommand);
            host.Advance(CadSession.SaveQuiet);
            session.Activated(P("a.ipt"));
            Assert.Equal("Not saved yet: a.ipt.", session.Notice);
        }

        [Fact]
        public void A_pass_without_an_end_does_not_disown_the_next_save()
        {
            Open("a.ipt", Mine);
            host.ReadOnly.Add(P("a.ipt"));
            // let through, and no end is ever told
            Assert.True(session.BeforeSave(P("a.ipt"), P("a.ipt"), changed: false));
            // then checked out, changed, saved
            host.ReadOnly.Remove(P("a.ipt"));
            State("a.ipt", Mine);
            session.DocumentChanged(P("a.ipt"));
            host.Pump();
            Assert.True(Save("a.ipt", "mine"));
            host.Advance(CadSession.SaveQuiet);
            Assert.True(Save("a.ipt", "mine again"));
            host.Advance(CadSession.SaveQuiet);
            Assert.Empty(session.OldInCad);
            Assert.Empty(host.Reloads);
        }

        private void AssertReloadOffered(string name)
        {
            host.Advance(CadSession.SaveQuiet);
            host.Advance(CadSession.ReloadDelay);
            Assert.Equal(new[] { P(name) }, Assert.Single(host.Reloads));
        }

        [Fact]
        public void Check_out_and_save_never_writes_over_a_version_the_check_out_brought()
        {
            Open("a.ipt", Free);
            host.Choices.Enqueue(Choice.CheckOut);
            Assert.False(Save("a.ipt", "old content"));
            host.Advance(CadSession.SaveQuiet);
            // somebody checked in just before; the add-in never heard "outdated"
            host.Stamps[P("a.ipt")] = "newer";
            host.ReloadAccepted = false;
            State("a.ipt", Mine);
            host.Advance(CadSession.SaveQuiet);
            Assert.Empty(host.Saved);
            Assert.Contains("not saved", session.Notice!);
            Assert.Equal(new[] { P("a.ipt") }, session.OldInCad);
            AssertReloadOffered("a.ipt");
            Assert.False(Save("a.ipt", "old content"));
        }

        [Fact]
        public void A_file_replaced_between_the_state_and_the_delayed_save_is_left_alone()
        {
            Open("a.ipt", Free);
            host.Choices.Enqueue(Choice.CheckOut);
            Assert.False(Save("a.ipt", "old content"));
            host.Advance(CadSession.SaveQuiet);
            State("a.ipt", Mine);
            host.Stamps[P("a.ipt")] = "newer";
            host.Advance(CadSession.SaveQuiet);
            Assert.Empty(host.Saved);
        }

        [Fact]
        public void A_new_version_that_came_while_disconnected_is_not_saved_over()
        {
            Open("a.ipt", Mine);
            Reconnect();
            host.Stamps[P("a.ipt")] = "newer";
            State("a.ipt", Mine);
            Assert.False(Save("a.ipt", "old content"));
            AssertReloadOffered("a.ipt");
        }

        [Fact]
        public void Without_a_connection_the_file_itself_tells()
        {
            Open("a.ipt", Mine);
            desk.Drop();
            host.Pump();
            host.Stamps[P("a.ipt")] = "newer";
            session.SkipUnsafeSaves = false;
            host.ReloadAccepted = false;
            Assert.False(Save("a.ipt", "old content"));
            AssertReloadOffered("a.ipt");
            // once offered, the panel keeps offering it
            Assert.False(Save("a.ipt", "old content"));
            host.Advance(CadSession.SaveQuiet);
            host.Advance(CadSession.ReloadDelay);
            Assert.Single(host.Reloads);
            host.ReloadAccepted = true;
            Assert.True(session.Reload());
            Assert.True(Save("a.ipt", "mine again"));
        }

        [Fact]
        public void Own_saves_are_no_new_version()
        {
            Open("chassis.iam", Mine);
            Open("a.ipt", Mine);
            Assert.True(Save("a.ipt", "1"));
            Assert.True(Save("a.ipt", "2"));
            // an assembly with its part, and a file saved for two of its documents
            Assert.True(session.BeforeSave(P("chassis.iam")));
            Assert.True(session.BeforeSave(P("a.ipt")));
            host.Stamps[P("a.ipt")] = "3";
            host.Stamps[P("chassis.iam")] = "3";
            Assert.True(session.BeforeSave(P("a.ipt")));
            session.Saved(P("a.ipt"));
            session.Saved(P("chassis.iam"));
            host.Advance(CadSession.SaveQuiet);
            Assert.True(Save("a.ipt", "4"));
            Assert.True(Save("chassis.iam", "4"));
            Assert.Empty(session.OldInCad);
        }

        [Fact]
        public void A_file_unloaded_and_opened_again_is_not_old()
        {
            Open("a.ipt", Mine);
            session.Closed(P("a.ipt"));
            session.Sync(System.Array.Empty<string>());
            host.Stamps[P("a.ipt")] = "newer";
            session.Opened(P("a.ipt"));
            State("a.ipt", Mine);
            Assert.True(Save("a.ipt", "next"));
        }

        [Fact]
        public void A_file_closed_but_still_in_memory_stays_old()
        {
            Open("a.ipt", Mine);
            host.Stamps[P("a.ipt")] = "newer";
            session.Closed(P("a.ipt"));
            session.Sync(new[] { P("a.ipt") });
            Assert.False(Save("a.ipt", "old content"));
        }
    }
}
