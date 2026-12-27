// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.Json.Nodes;
using TeamCraft.Cad.Windows;
using Xunit;

namespace TeamCraft.Cad.Tests
{
    /// <summary>The save guard and the requests about several files.</summary>
    public class SaveTests
    {
        private const string Root = "C:\\Users\\sam\\Documents\\TeamCraft\\ROVER\\";
        private const string Free = "not checked out";
        private const string Mine = "checked out by me, up to date";
        private const string Theirs = "checked out by somebody else";

        private readonly FakeHost host = new FakeHost();
        private readonly FakeTransport desk = new FakeTransport();
        private readonly CadSession session;

        public SaveTests() => session = new CadSession(host, desk, "inventor", "2026.2", "0.1.0");

        private static string P(string name) => Root + name;

        private void Connect(bool older = false)
        {
            session.Start();
            desk.Accept();
            host.Pump();
            desk.Receive(Messages.Welcome(older: older));
            host.Pump();
            desk.Take();
        }

        private void Open(string name, string vector, bool changed = true, string? file = null)
        {
            session.Opened(P(name));
            State(name, vector, file);
            if (changed)
            {
                session.DocumentChanged(P(name));
                host.Pump();
            }
            host.Warnings.Clear();
            desk.Take();
        }

        private void State(string name, string vector, string? file = null)
        {
            var s = Messages.State(vector, P(name));
            desk.Receive(file == null ? s : s.WithFile(file));
            host.Pump();
        }

        private List<JsonObject> Intents() => desk.Take().Where(l => (string)l["t"]! == "intent").ToList();

        private void Ack(JsonObject intent, bool ok = true)
        {
            desk.Receive(new JsonObject { ["t"] = "intent_ack", ["id"] = (long)intent["id"]!, ["ok"] = ok, ["text"] = ok ? "Confirm it." : "No." });
            host.Pump();
        }

        // the CAD program's part of a save: before, then after or aborted
        private bool Save(string name)
        {
            var go = session.BeforeSave(P(name));
            if (go)
            {
                session.Saved(P(name));
            }
            else
            {
                session.SaveAborted(P(name));
            }
            return go;
        }

        [Fact]
        public void Save_all_leaves_out_what_is_not_checked_out_and_says_so_once()
        {
            Connect();
            Open("mine.ipt", Mine);
            Open("free.ipt", Free);
            Open("theirs.ipt", Theirs);
            Open("chassis.iam", Free, changed: false);
            session.Opened(P("sketch.ipt"));
            State("sketch.ipt", "a new file in the working folder");
            Assert.True(Save("mine.ipt"));
            Assert.True(Save("sketch.ipt"));
            Assert.False(Save("chassis.iam"));
            Assert.False(Save("theirs.ipt"));
            Assert.False(Save("free.ipt"));
            Assert.True(session.BeforeSave(""));
            // nothing while the CAD program saves
            host.Pump();
            Assert.Empty(host.Warnings);
            host.Advance(CadSession.SaveQuiet);
            var w = Assert.Single(host.Warnings);
            Assert.Equal(WarningKind.NotSaved, w.Kind);
            Assert.Equal("3 files were not saved", w.Title);
            // what the user changed comes first
            Assert.Equal(new[] { "free.ipt", "theirs.ipt", "chassis.iam" }, w.Files.Select(f => f.Name));
            Assert.Equal(new[] { true, true, false }, w.Files.Select(f => f.ByUser));
            Assert.Equal(new[] { true, false, true }, w.Files.Select(f => f.CanCheckOut));
            Assert.Contains("Kim Lee", w.Files[1].Reason);
            Assert.Equal(Attention.NotSaved, session.Find(P("free.ipt"))!.Attention);
            Assert.Equal(Attention.None, session.Find(P("mine.ipt"))!.Attention);
            host.Advance(TimeSpan.FromMinutes(1));
            Assert.Single(host.Warnings);
        }

        [Fact]
        public void The_message_waits_for_the_end_of_a_long_save()
        {
            Connect();
            Open("big.iam", Mine);
            Open("free.ipt", Free);
            Assert.True(session.BeforeSave(P("big.iam")));
            Assert.False(Save("free.ipt"));
            host.Advance(TimeSpan.FromSeconds(10));
            Assert.Empty(host.Warnings);
            session.Saved(P("big.iam"));
            host.Advance(CadSession.SaveQuiet);
            Assert.Single(host.Warnings);
            // an end that never comes: no window over whatever is open, only the panel
            Assert.True(session.BeforeSave(P("big.iam")));
            Assert.False(Save("free.ipt"));
            host.Advance(TimeSpan.FromMinutes(2));
            Assert.Single(host.Warnings);
            session.Activated(P("free.ipt"));
            Assert.StartsWith("free.ipt was not saved", session.Notice);
        }

        [Fact]
        public void Files_only_the_cad_program_updated_are_told_once()
        {
            Connect();
            Open("chassis.iam", Free, changed: false);
            session.DocumentChanged(P("chassis.iam"), byUser: false);
            Assert.False(Save("chassis.iam"));
            host.Advance(CadSession.SaveQuiet);
            // nothing of the user's is open: a line in the panel is enough
            Assert.Empty(host.Warnings);
            session.Activated(P("chassis.iam"));
            Assert.Contains("not changed by you", session.Notice);
            // once the user changes it, every save says so
            session.DocumentChanged(P("chassis.iam"));
            host.Pump();
            host.Warnings.Clear();
            Assert.False(Save("chassis.iam"));
            host.Advance(CadSession.SaveQuiet);
            Assert.False(Save("chassis.iam"));
            host.Advance(CadSession.SaveQuiet);
            Assert.Equal(2, host.Warnings.Count);
        }

        // Inventor's save as it was seen: the cancelled file ends the command
        private void SaveCommand(string command, string? top, params string[] offered)
        {
            session.CommandStarted(command);
            foreach (var name in offered)
            {
                var go = session.BeforeSave(P(name), top == null ? P(name) : P(top));
                if (!go)
                {
                    session.SaveAborted(P(name));
                    break;
                }
                session.Saved(P(name));
                host.Dirty.Remove(P(name));
            }
            session.CommandEnded(command);
        }

        [Fact]
        public void The_not_saved_yet_line_goes_once_every_named_file_is_saved()
        {
            ThreeMineOneFree();
            SaveCommand(CadSession.SaveAllCommand, null, "a.ipt", "free.ipt");
            host.Advance(CadSession.SaveQuiet);
            Assert.Contains("not saved yet", session.Notice);
            session.Saved(P("b.ipt"));
            session.Saved(P("chassis.iam"));
            Assert.Contains("not saved yet", session.Notice);
            session.Closed(P("free.ipt"));
            Assert.Null(session.Notice);
        }

        [Fact]
        public void One_unsaved_file_is_named_once_and_spoken_of_as_one()
        {
            Connect();
            Open("a.ipt", Mine);
            Open("free.ipt", Free, changed: false);
            host.Dirty.AddRange(new[] { P("free.ipt"), P("a.ipt") });
            SaveCommand(CadSession.SaveAllCommand, null, "free.ipt");
            host.Advance(CadSession.SaveQuiet);
            var w = Assert.Single(host.Warnings);
            Assert.Equal("a.ipt", CadSession.FileName(Assert.Single(w.Unsaved)));
            Assert.Equal("a.ipt is not saved yet", w.Title);
            Assert.Contains("Your changes to this file are only open in Inventor until it is saved.", w.Text);
            Assert.Equal("a.ipt is not saved yet.", session.Notice);
            session.Saved(P("a.ipt"));
            Assert.Null(session.Notice);
        }

        private void ThreeMineOneFree()
        {
            Connect();
            Open("chassis.iam", Mine);
            Open("a.ipt", Mine);
            Open("b.ipt", Mine);
            Open("free.ipt", Free);
            host.Uses[P("chassis.iam")] = new[] { P("a.ipt"), P("free.ipt") };
            host.Dirty.AddRange(new[] { P("a.ipt"), P("free.ipt"), P("b.ipt"), P("chassis.iam") });
        }

        [Theory]
        [InlineData("free.ipt,a.ipt,b.ipt,chassis.iam", "a.ipt,b.ipt,chassis.iam")]
        [InlineData("a.ipt,free.ipt,b.ipt,chassis.iam", "b.ipt,chassis.iam")]
        [InlineData("a.ipt,b.ipt,chassis.iam,free.ipt", "")]
        public void What_a_cancelled_file_cost_save_all_is_offered(string order, string after)
        {
            ThreeMineOneFree();
            SaveCommand(CadSession.SaveAllCommand, null, order.Split(','));
            host.Advance(CadSession.SaveQuiet);
            var expected = after.Split(new[] { ',' }, StringSplitOptions.RemoveEmptyEntries);
            // nothing by itself: offered
            Assert.Empty(host.Saved);
            var w = Assert.Single(host.Warnings);
            Assert.Equal("free.ipt", Assert.Single(w.Files).Name);
            Assert.Equal(expected.OrderBy(n => n), w.Unsaved.Select(CadSession.FileName).OrderBy(n => n));
            if (expected.Length > 0)
            {
                Assert.Equal($"{expected.Length + 1} of your files are not saved yet", w.Title);
                Assert.Contains("only open in Inventor", w.Text);
            }
        }

        // Inventor ends Save All by itself: its own Save Copy As for a read-only file
        [Fact]
        public void Save_all_ended_by_a_read_only_file_saves_what_the_user_picks()
        {
            ThreeMineOneFree();
            host.ReadOnly.Add(P("free.ipt"));
            host.Answers.Enqueue(new Answer(Choice.SaveOthers, new[] { P("b.ipt"), P("chassis.iam") }));
            // one became read-only while the dialog stood there
            host.WhileWarning = () => host.ReadOnly.Add(P("chassis.iam"));
            SaveCommand(CadSession.SaveAllCommand, null, "a.ipt");
            host.Advance(CadSession.SaveQuiet);
            var w = Assert.Single(host.Warnings);
            Assert.Equal("free.ipt", Assert.Single(w.Files).Name);
            Assert.Equal(2, w.Unsaved.Count);
            Assert.Equal(new[] { P("b.ipt") }, host.Saved);
            session.Activated(P("b.ipt"));
            Assert.Equal("Not saved: chassis.iam – save again.", session.Notice);
        }

        [Fact]
        public void A_file_whose_save_was_stopped_is_offered_unticked()
        {
            ThreeMineOneFree();
            host.ReadOnly.Add(P("free.ipt"));
            host.Choices.Enqueue(Choice.SaveOthers);
            session.CommandStarted(CadSession.SaveAllCommand);
            Assert.True(Save("a.ipt"));
            host.Dirty.Remove(P("a.ipt"));
            Assert.True(session.BeforeSave(P("b.ipt")));
            session.SaveAborted(P("b.ipt"));
            session.CommandEnded(CadSession.SaveAllCommand);
            host.Advance(CadSession.SaveQuiet);
            var w = Assert.Single(host.Warnings);
            Assert.Equal(P("b.ipt"), Assert.Single(w.Unticked).Key);
            Assert.Contains(P("b.ipt"), w.Unsaved);
            Assert.Equal(new[] { P("chassis.iam") }, host.Saved);
        }

        [Fact]
        public void With_the_protection_off_a_file_of_somebody_else_is_not_ticked()
        {
            ThreeMineOneFree();
            session.SkipUnsafeSaves = false;
            host.ReadOnly.Add(P("chassis.iam"));
            SaveCommand(CadSession.SaveAllCommand, null, "a.ipt");
            host.Advance(CadSession.SaveQuiet);
            var w = Assert.Single(host.Warnings);
            Assert.Equal("Not checked out by you.", w.Unticked[P("free.ipt")]);
            Assert.Single(w.Unticked);
            Assert.Empty(host.Saved);
        }

        [Fact]
        public void An_unchanged_read_only_document_is_not_refused()
        {
            Connect();
            Open("free.ipt", Free, changed: false);
            Open("mine.ipt", Mine, changed: false);
            host.ReadOnly.Add(P("free.ipt"));
            session.CommandStarted(CadSession.SaveAllCommand);
            Assert.True(session.BeforeSave(P("free.ipt"), P("free.ipt"), changed: false));
            Assert.True(session.BeforeSave(P("mine.ipt"), P("mine.ipt"), changed: false));
            // Inventor ends them without writing: no failure
            session.SaveAborted(P("free.ipt"));
            session.SaveAborted(P("mine.ipt"));
            session.CommandEnded(CadSession.SaveAllCommand);
            host.Advance(CadSession.SaveQuiet);
            Assert.Empty(host.Warnings);
        }

        [Fact]
        public void An_unchanged_writable_document_that_is_not_checked_out_is_still_refused()
        {
            Connect();
            Open("free.ipt", Free, changed: false);
            Assert.False(session.BeforeSave(P("free.ipt"), P("free.ipt"), changed: false));
        }

        // known: TeamCraft told "not checked out"; else its state is unknown
        [Theory]
        [InlineData(true, true, false, false, false, false)]
        [InlineData(true, true, false, false, true, true)]
        [InlineData(true, true, false, true, false, false)]
        [InlineData(true, true, false, true, true, false)]
        [InlineData(true, true, true, false, false, false)]
        [InlineData(true, true, true, false, true, false)]
        [InlineData(true, true, true, true, false, false)]
        [InlineData(true, true, true, true, true, false)]
        [InlineData(false, true, false, false, false, true)]
        [InlineData(false, true, false, false, true, true)]
        [InlineData(false, true, false, true, false, true)]
        [InlineData(false, true, false, true, true, false)]
        [InlineData(false, true, true, false, false, true)]
        [InlineData(false, true, true, false, true, false)]
        [InlineData(false, true, true, true, false, true)]
        [InlineData(false, true, true, true, true, false)]
        [InlineData(false, false, false, false, false, true)]
        [InlineData(false, false, false, false, true, true)]
        [InlineData(false, false, false, true, false, true)]
        [InlineData(false, false, false, true, true, false)]
        [InlineData(false, false, true, false, false, true)]
        [InlineData(false, false, true, false, true, true)]
        [InlineData(false, false, true, true, false, true)]
        [InlineData(false, false, true, true, true, false)]
        public void Which_files_that_are_not_the_users_may_pass(bool known, bool connected, bool changed, bool older, bool readOnly, bool allowed)
        {
            if (readOnly)
            {
                host.ReadOnly.Add(P("a.ipt"));
            }
            if (known)
            {
                Connect();
                Open("a.ipt", Free, changed: changed);
            }
            else
            {
                if (connected)
                {
                    Connect();
                }
                session.Opened(P("a.ipt"));
            }
            Assert.Equal(allowed, session.BeforeSave(P("a.ipt"), P("a.ipt"), changed, older));
        }

        [Theory]
        [InlineData(1)]
        [InlineData(2)]
        public void Older_files_get_one_line_and_only_the_users_files_are_offered(int count)
        {
            ThreeMineOneFree();
            host.Dirty.Remove(P("free.ipt"));
            session.CommandStarted(CadSession.SaveAllCommand);
            for (var i = 0; i < count; i++)
            {
                Open($"old{i}.ipt", Free, changed: false);
                host.ReadOnly.Add(P($"old{i}.ipt"));
                Assert.False(session.BeforeSave(P($"old{i}.ipt"), P($"old{i}.ipt"), changed: false, older: true));
                session.SaveAborted(P($"old{i}.ipt"));
                Assert.NotEqual(Attention.NotSaved, session.Find(P($"old{i}.ipt"))!.Attention);
            }
            session.CommandEnded(CadSession.SaveAllCommand);
            host.Advance(CadSession.SaveQuiet);
            var w = Assert.Single(host.Warnings);
            Assert.Empty(w.Files);
            Assert.Equal(3, w.Unsaved.Count);
            Assert.Equal("3 of your files are not saved yet", w.Title);
            Assert.EndsWith("Older files that are not checked out were left as they are.", w.Text);
        }

        [Fact]
        public void A_file_that_was_not_saved_is_not_warned_about_again()
        {
            Connect();
            // changed while checked out, then the check-out ended
            Open("free.ipt", Mine);
            State("free.ipt", Free);
            Assert.False(Save("free.ipt"));
            host.Advance(CadSession.SaveQuiet);
            Assert.Equal("free.ipt was not saved: it is not checked out", Assert.Single(host.Warnings).Title);
            session.DocumentChanged(P("free.ipt"));
            host.Pump();
            Assert.Single(host.Warnings);
        }

        [Fact]
        public void The_dialog_also_names_what_was_saved_without_a_check_out()
        {
            ThreeMineOneFree();
            session.SkipUnsafeSaves = false;
            // one that is refused even with the protection off: replaced on disk
            host.Stamps[P("old.ipt")] = "loaded";
            Open("old.ipt", Mine);
            host.Stamps[P("old.ipt")] = "newer";
            Assert.True(Save("free.ipt"));
            Assert.False(Save("old.ipt"));
            host.Advance(CadSession.SaveQuiet);
            Assert.Contains("Saved, but not checked out by you: free.ipt.", Assert.Single(host.Warnings).Text);
        }

        [Fact]
        public void Without_a_dialog_the_panel_names_what_was_saved_without_a_check_out()
        {
            ThreeMineOneFree();
            session.SkipUnsafeSaves = false;
            host.Stamps[P("old.ipt")] = "loaded";
            Open("old.ipt", Mine);
            host.Stamps[P("old.ipt")] = "newer";
            host.Answers.Enqueue(new Answer(Choice.Continue, mute: true));
            Assert.False(Save("old.ipt"));
            host.Advance(CadSession.SaveQuiet);
            host.Warnings.Clear();
            Assert.True(Save("free.ipt"));
            Assert.False(Save("old.ipt"));
            host.Advance(CadSession.SaveQuiet);
            Assert.Empty(host.Warnings);
            session.Activated(P("old.ipt"));
            Assert.EndsWith("Saved, but not checked out by you: free.ipt.", session.Notice);
        }

        [Fact]
        public void A_muted_saved_anyway_message_leaves_a_line()
        {
            Connect();
            session.SkipUnsafeSaves = false;
            Open("free.ipt", Free);
            host.Answers.Enqueue(new Answer(Choice.Continue, mute: true));
            Assert.True(Save("free.ipt"));
            host.Advance(CadSession.SaveQuiet);
            Assert.True(Save("free.ipt"));
            host.Advance(CadSession.SaveQuiet);
            Assert.Single(host.Warnings);
            session.Activated(P("free.ipt"));
            Assert.Equal("Saved, but not checked out by you: free.ipt.", session.Notice);
        }

        [Fact]
        public void A_save_that_never_ends_is_not_called_saved()
        {
            Connect();
            session.SkipUnsafeSaves = false;
            Open("free.ipt", Free);
            Assert.True(session.BeforeSave(P("free.ipt")));
            host.Advance(TimeSpan.FromMinutes(2));
            session.Activated(P("free.ipt"));
            Assert.DoesNotContain("Saved", session.Notice ?? "");
        }

        [Fact]
        public void A_save_right_after_save_all_does_not_drop_its_end()
        {
            ThreeMineOneFree();
            SaveCommand(CadSession.SaveAllCommand, null, "free.ipt");
            host.Advance(TimeSpan.FromMilliseconds(100));
            SaveCommand(CadSession.SaveOneCommand, null, "b.ipt");
            host.Advance(CadSession.SaveQuiet);
            Assert.Equal(new[] { P("a.ipt"), P("chassis.iam") }, Assert.Single(host.Warnings).Unsaved.OrderBy(p => p));
        }

        [Theory]
        [InlineData(true)]
        [InlineData(false)]
        public void A_save_all_that_went_through_only_leaves_a_line(bool reachedOne)
        {
            Connect();
            Open("a.ipt", Mine);
            Open("b.ipt", Mine);
            host.Dirty.AddRange(new[] { P("a.ipt"), P("b.ipt") });
            SaveCommand(CadSession.SaveAllCommand, null, reachedOne ? new[] { "a.ipt" } : Array.Empty<string>());
            host.Advance(CadSession.SaveQuiet);
            Assert.Empty(host.Saved);
            Assert.Empty(host.Warnings);
            session.Activated(P(reachedOne ? "b.ipt" : "a.ipt"));
            Assert.StartsWith("Not saved yet: ", session.Notice);
        }

        [Fact]
        public void Not_now_is_kept_until_the_next_save_all()
        {
            ThreeMineOneFree();
            host.Answers.Enqueue(new Answer(Choice.Continue, mute: true));
            SaveCommand(CadSession.SaveAllCommand, null, "free.ipt");
            host.Advance(CadSession.SaveQuiet);
            SaveCommand(CadSession.SaveOneCommand, "chassis.iam", "free.ipt");
            host.Advance(CadSession.SaveQuiet);
            Assert.Single(host.Warnings);
            SaveCommand(CadSession.SaveAllCommand, null, "free.ipt");
            host.Advance(CadSession.SaveQuiet);
            Assert.Equal(2, host.Warnings.Count);
        }

        [Fact]
        public void A_save_command_whose_end_never_comes_does_not_hold_back_the_message()
        {
            Connect();
            Open("free.ipt", Free);
            session.CommandStarted(CadSession.SaveOneCommand);
            Assert.False(Save("free.ipt"));
            session.CommandStarted("AppZoomCmd");
            host.Advance(CadSession.SaveQuiet);
            Assert.Single(host.Warnings);
        }

        [Fact]
        public void The_save_button_answers_with_the_ticked_files()
        {
            var a = DialogRules.Reply(Choice.SaveOthers, Array.Empty<WarnedFile>(), new[] { "b" }, false, new[] { "a", "b" });
            Assert.Equal(new[] { "b" }, a.Paths);
            Assert.Equal(Choice.Continue, DialogRules.Reply(Choice.SaveOthers, Array.Empty<WarnedFile>(), new string[0], false, new[] { "a" }).Choice);
            Assert.Equal("Save 2 files", DialogRules.SaveLabel(2));
        }

        [Fact]
        public void Saving_one_part_takes_nothing_else_along()
        {
            ThreeMineOneFree();
            SaveCommand(CadSession.SaveOneCommand, null, "free.ipt");
            host.Advance(CadSession.SaveQuiet);
            Assert.Empty(host.Saved);
            Assert.Empty(Assert.Single(host.Warnings).Unsaved);
        }

        [Fact]
        public void Saving_an_assembly_offers_only_what_it_uses()
        {
            ThreeMineOneFree();
            SaveCommand(CadSession.SaveOneCommand, "chassis.iam", "free.ipt");
            host.Advance(CadSession.SaveQuiet);
            Assert.Empty(host.Saved);
            Assert.Equal(new[] { P("a.ipt"), P("chassis.iam") }, Assert.Single(host.Warnings).Unsaved);
        }

        // Save As, saving while closing: no command of the two
        [Fact]
        public void Another_save_offers_nothing()
        {
            ThreeMineOneFree();
            Assert.False(Save("free.ipt"));
            host.Advance(CadSession.SaveQuiet);
            Assert.Empty(Assert.Single(host.Warnings).Unsaved);
            Assert.Empty(host.Saved);
        }

        [Fact]
        public void The_add_ins_own_saves_start_no_new_round()
        {
            ThreeMineOneFree();
            host.Choices.Enqueue(Choice.SaveOthers);
            host.WhileSaving = path =>
            {
                Assert.True(session.BeforeSave(path, path));
                // one of them does not come through
                if (CadSession.FileName(path) != "b.ipt")
                {
                    session.Saved(path);
                }
            };
            SaveCommand(CadSession.SaveAllCommand, null, "free.ipt");
            host.Advance(TimeSpan.FromMinutes(1));
            Assert.Equal(3, host.Saved.Count);
            Assert.Single(host.Warnings);
        }

        [Fact]
        public void A_muted_message_stays_away_until_the_file_was_the_users_again()
        {
            Connect();
            Open("free.ipt", Free);
            host.Answers.Enqueue(new Answer(Choice.Continue, mute: true));
            Assert.False(Save("free.ipt"));
            host.Advance(CadSession.SaveQuiet);
            Assert.False(Save("free.ipt"));
            host.Advance(CadSession.SaveQuiet);
            Assert.Single(host.Warnings);
            State("free.ipt", Mine);
            Assert.True(Save("free.ipt"));
            State("free.ipt", Free);
            Assert.False(Save("free.ipt"));
            host.Advance(CadSession.SaveQuiet);
            Assert.Equal(2, host.Warnings.Count);
        }

        [Fact]
        public void Check_out_and_save_asks_once_and_saves_when_the_files_are_the_users()
        {
            Connect();
            Open("a.ipt", Free);
            Open("b.ipt", Free);
            Open("c.ipt", Free);
            foreach (var n in new[] { "a.ipt", "b.ipt", "c.ipt" })
            {
                Save(n);
            }
            host.Answers.Enqueue(new Answer(Choice.CheckOut, new[] { P("a.ipt"), P("b.ipt") }));
            host.Advance(CadSession.SaveQuiet);
            var intent = Assert.Single(Intents());
            Assert.Equal("check_out_many", (string)intent["action"]!);
            Assert.Equal(new[] { P("a.ipt"), P("b.ipt") }, intent["paths"]!.AsArray().Select(p => (string)p!));
            Ack(intent);
            host.Advance(TimeSpan.FromSeconds(30));
            Assert.Empty(host.Saved);
            State("a.ipt", Mine);
            State("b.ipt", Mine);
            State("c.ipt", Mine);
            host.Advance(CadSession.SaveQuiet);
            Assert.Equal(new[] { P("a.ipt"), P("b.ipt") }, host.Saved);
            session.Activated(P("a.ipt"));
            Assert.Equal("2 files checked out and saved.", session.Notice);
        }

        [Fact]
        public void A_check_out_that_did_not_happen_saves_nothing_later()
        {
            Connect();
            Open("a.ipt", Free);
            Save("a.ipt");
            host.Choices.Enqueue(Choice.CheckOut);
            host.Advance(CadSession.SaveQuiet);
            Ack(Assert.Single(Intents()), ok: false);
            State("a.ipt", Mine);
            host.Advance(CadSession.SaveQuiet);
            Assert.Empty(host.Saved);
            // confirmed much later: the user saves himself
            State("a.ipt", Free);
            Save("a.ipt");
            host.Choices.Enqueue(Choice.CheckOut);
            host.Advance(CadSession.SaveQuiet);
            Ack(Assert.Single(Intents()));
            host.Advance(CadSession.SaveAfterCheckOut);
            State("a.ipt", Mine);
            host.Advance(CadSession.SaveQuiet);
            Assert.Empty(host.Saved);
        }

        [Fact]
        public void A_file_behind_the_server_is_never_saved_over_the_newer_version()
        {
            Connect();
            Open("old.ipt", "not checked out, newer version on the server");
            Assert.False(Save("old.ipt"));
            host.Advance(CadSession.SaveQuiet);
            var f = Assert.Single(host.Warnings).Files.Single();
            Assert.False(f.CanCheckOut);
            Assert.Contains("newer version is on the server", f.Reason);
            // checked out in TeamCraft, which brought the newer file: the open one is old
            State("old.ipt", Mine);
            Assert.False(Save("old.ipt"));
            host.Advance(CadSession.SaveQuiet);
            Assert.Contains("load it again", host.Warnings.Last().Files.Single().Reason);
            // even with the protection off
            session.SkipUnsafeSaves = false;
            Assert.False(Save("old.ipt"));
            Assert.True(session.Reload());
            Assert.True(Save("old.ipt"));
        }

        [Fact]
        public void With_the_protection_off_files_are_saved_and_the_message_says_so()
        {
            Connect();
            Assert.True(session.SkipUnsafeSaves);
            session.SkipUnsafeSaves = false;
            Assert.False(Options.SkipUnsafeSaves(host.OptionsText));
            Assert.False(new CadSession(host, new FakeTransport(), "inventor", "", "").SkipUnsafeSaves);
            Open("free.ipt", Free);
            Assert.True(Save("free.ipt"));
            host.Advance(CadSession.SaveQuiet);
            var w = Assert.Single(host.Warnings);
            Assert.Equal(WarningKind.SavedAnyway, w.Kind);
            Assert.True(w.OfferCheckOut);
            // aborted by the CAD program: nothing was saved, nothing to tell
            Assert.True(session.BeforeSave(P("free.ipt")));
            session.SaveAborted(P("free.ipt"));
            host.Advance(CadSession.SaveQuiet);
            Assert.Single(host.Warnings);
        }

        [Fact]
        public void Options_that_cannot_be_read_keep_the_protection_on()
        {
            Assert.True(Options.SkipUnsafeSaves(null));
            Assert.True(Options.SkipUnsafeSaves("{"));
            Assert.True(Options.SkipUnsafeSaves("[]"));
            Assert.True(Options.SkipUnsafeSaves("{\"skip_unsafe_saves\":false}"));
            Assert.True(Options.SkipUnsafeSaves(Options.Write(true)));
            Assert.False(Options.SkipUnsafeSaves(Options.Write(false)));
        }

        [Fact]
        public void Without_teamcraft_files_are_saved_and_one_message_warns()
        {
            Connect();
            Open("was-free.ipt", Free);
            Open("was-mine.ipt", Mine);
            host.ReadOnly.Add(P("locked.ipt"));
            session.Opened(P("locked.ipt"));
            desk.Drop();
            host.Pump();
            Assert.True(Save("was-free.ipt"));
            Assert.True(Save("was-mine.ipt"));
            Assert.True(Save("locked.ipt"));
            host.Advance(CadSession.SaveQuiet);
            var w = Assert.Single(host.Warnings);
            Assert.Equal(WarningKind.SavedUnchecked, w.Kind);
            Assert.Equal("TeamCraft is not running", w.Title);
            Assert.Equal(new[] { "locked.ipt", "was-free.ipt" }, w.Files.Select(f => f.Name).OrderBy(n => n));
            Assert.False(w.OfferCheckOut);
            // once per outage
            Assert.True(Save("was-free.ipt"));
            host.Advance(CadSession.SaveQuiet);
            Assert.Single(host.Warnings);
        }

        [Fact]
        public void Changes_of_one_command_come_in_one_warning()
        {
            Connect();
            Open("a.ipt", Free, changed: false);
            Open("b.ipt", Free, changed: false);
            session.DocumentChanged(P("a.ipt"));
            session.DocumentChanged(P("b.ipt"));
            host.Choices.Enqueue(Choice.CheckOut);
            host.Pump();
            Assert.Equal("2 files you changed are not checked out", Assert.Single(host.Warnings).Title);
            Assert.Equal("check_out_many", (string)Assert.Single(Intents())["action"]!);
        }

        [Fact]
        public void An_older_desktop_app_is_asked_for_one_file_and_not_for_the_rest()
        {
            Connect(older: true);
            Open("a.ipt", Free, changed: false);
            Open("b.ipt", Free, changed: false);
            Assert.False(session.Offers("check_out_many"));
            Assert.Equal(2, session.CanCheckOut.Count);
            Assert.True(session.CheckOutMany(session.CanCheckOut));
            Assert.Equal("check_out", (string)Assert.Single(Intents())["action"]!);
            session.Activated(P("a.ipt"));
            Assert.Contains("Update TeamCraft", session.Notice);
            Assert.False(session.CheckInAll());
            Assert.False(session.GetOutdated());
            Assert.Empty(Intents());
        }

        [Fact]
        public void Get_outdated_offers_to_load_everything_again_in_one_question()
        {
            Connect();
            Open("a.ipt", "not checked out, newer version on the server", changed: false);
            Open("b.ipt", "not checked out, newer version on the server", changed: false);
            Open("mine.ipt", Mine);
            Assert.Equal(2, session.OutdatedCount);
            session.Activated(P("mine.ipt"));
            Assert.True(session.GetOutdated());
            var intent = Assert.Single(Intents());
            Assert.Equal("get_outdated", (string)intent["action"]!);
            Assert.Equal(P("mine.ipt"), (string)intent["path"]!);
            Ack(intent);
            State("a.ipt", Free);
            host.Advance(TimeSpan.FromSeconds(1));
            State("b.ipt", Free);
            Assert.Empty(host.Reloads);
            host.Advance(CadSession.ReloadDelay);
            Assert.Equal(new[] { P("a.ipt"), P("b.ipt") }, Assert.Single(host.Reloads));
            Assert.Equal(0, session.OutdatedCount);
            Assert.False(session.GetOutdated());
        }

        [Fact]
        public void Check_in_all_needs_no_open_file()
        {
            Connect();
            Assert.True(session.CheckInAll());
            Assert.Equal("", (string)Assert.Single(Intents())["path"]!);
        }

        [Fact]
        public void Check_in_all_with_only_a_private_file_open_saves_nothing()
        {
            Connect();
            Open("private.ipt", "outside the working folder");
            host.Dirty.Add(P("private.ipt"));
            Assert.True(session.CheckInAll());
            Assert.Empty(host.Saved);
            Assert.Equal("", (string)Assert.Single(Intents())["path"]!);
        }

        [Fact]
        public void Check_in_saves_only_what_is_the_users()
        {
            Connect();
            Open("chassis.iam", Mine);
            Open("mine.ipt", Mine);
            Open("free.ipt", Free);
            host.Uses[P("chassis.iam")] = new[] { P("mine.ipt"), P("free.ipt") };
            host.Dirty.AddRange(new[] { P("chassis.iam"), P("mine.ipt"), P("free.ipt") });
            Assert.True(session.CheckIn(P("chassis.iam")));
            Assert.Equal(new[] { P("mine.ipt"), P("chassis.iam") }, host.Saved);
            Assert.Equal("check_in", (string)Assert.Single(Intents())["action"]!);
            host.Saved.Clear();
            Assert.True(session.CheckInAll());
            Assert.Equal(new[] { P("mine.ipt"), P("chassis.iam") }, host.Saved);
            Assert.Equal("check_in_all", (string)Assert.Single(Intents())["action"]!);
        }

        private const string Outside = "outside the working folder";
        private const string New = "a new file in the working folder";

        private void OwnAndPrivate(bool used)
        {
            Connect();
            Open("chassis.iam", Mine);
            Open("private.ipt", Outside);
            Open("new.ipt", New);
            host.Uses[P("chassis.iam")] = used ? new[] { P("new.ipt"), P("private.ipt") } : new[] { P("new.ipt") };
            host.Dirty.AddRange(new[] { P("chassis.iam"), P("private.ipt"), P("new.ipt") });
        }

        [Theory]
        [InlineData(true)]
        [InlineData(false)]
        public void Check_in_never_saves_a_file_outside_the_working_folder(bool used)
        {
            OwnAndPrivate(used);
            Assert.True(session.CheckInAll());
            Assert.Equal(new[] { P("new.ipt"), P("chassis.iam") }, host.Saved);
            host.Saved.Clear();
            Assert.True(session.CheckIn(P("chassis.iam")));
            Assert.Equal(new[] { P("new.ipt"), P("chassis.iam") }, host.Saved);
        }

        [Fact]
        public void A_new_file_nothing_of_the_users_uses_is_not_saved_by_check_in_all()
        {
            Connect();
            Open("chassis.iam", Mine);
            Open("new.ipt", New);
            session.Opened(P("other.iam"));
            host.Uses[P("other.iam")] = new[] { P("new.ipt") };
            host.Dirty.Add(P("new.ipt"));
            Assert.True(session.CheckInAll());
            Assert.Empty(host.Saved);
        }

        [Fact]
        public void An_unsaved_document_of_unknown_state_still_stops_check_in_all()
        {
            Connect();
            Open("chassis.iam", Mine);
            session.Opened(P("unknown.ipt"));
            host.Dirty.AddRange(new[] { P("chassis.iam"), P("unknown.ipt") });
            desk.Take();
            Assert.False(session.CheckInAll());
            Assert.Empty(host.Saved);
            Assert.Empty(Intents());
        }

        [Fact]
        public void The_unsaved_dialog_does_not_tick_a_private_file()
        {
            OwnAndPrivate(used: true);
            host.ReadOnly.Add(P("new.ipt"));
            host.Choices.Enqueue(Choice.SaveOthers);
            session.CommandStarted("AppSaveAllCmd");
            session.CommandEnded("AppSaveAllCmd");
            host.Advance(CadSession.SaveQuiet);
            var w = Assert.Single(host.Warnings);
            Assert.Equal(P("private.ipt"), Assert.Single(w.Unticked).Key);
            Assert.Equal(new[] { P("chassis.iam") }, host.Saved);
        }

        [Fact]
        public void A_new_item_needs_a_saved_file_that_is_not_in_teamcraft()
        {
            Connect();
            Open("sketch.ipt", "a new file in the working folder");
            Open("mine.ipt", Mine);
            Assert.Equal(DocStep.NewItem, session.Find(P("sketch.ipt"))!.Step);
            host.Dirty.Add(P("sketch.ipt"));
            host.SaveSucceeds = false;
            Assert.False(session.NewItem(P("sketch.ipt")));
            Assert.Empty(Intents());
            host.SaveSucceeds = true;
            Assert.True(session.NewItem(P("sketch.ipt")));
            Assert.Equal("new_item", (string)Assert.Single(Intents())["action"]!);
            Assert.False(session.NewItem(P("mine.ipt")));
            session.Activated(P("mine.ipt"));
            Assert.Contains("in TeamCraft already", session.Notice);
        }

        [Fact]
        public void A_request_without_an_answer_or_with_an_error_ends()
        {
            Connect();
            Open("a.ipt", "not checked out, newer version on the server", changed: false);
            session.Activated(P("a.ipt"));
            Assert.True(session.GetLatest(P("a.ipt")));
            host.Advance(CadSession.AnswerTime);
            Assert.Contains("did not answer", session.Notice);
            Assert.True(session.GetLatest(P("a.ipt")));
            desk.Receive(new JsonObject { ["t"] = "error", ["text"] = "no paths", ["fatal"] = false });
            host.Pump();
            Assert.Equal("no paths", session.Notice);
            Assert.Empty(host.Pending);
            // given up: a file that comes later asks nothing
            State("a.ipt", Free);
            host.Advance(CadSession.ReloadDelay);
            Assert.Empty(host.Reloads);
        }

        [Fact]
        public void The_next_step_and_the_attention_follow_the_state()
        {
            Connect();
            var cases = new (string Vector, string? File, bool Changed, DocStep Step, Attention Attention, string Headline)[]
            {
                (Mine, null, false, DocStep.None, Attention.None, "Checked out by you"),
                (Mine, null, true, DocStep.CheckIn, Attention.None, "Checked out by you"),
                ("checked out by me, changed here", null, false, DocStep.CheckIn, Attention.None, "Checked out by you"),
                (Mine, "conflict", true, DocStep.Show, Attention.Conflict, "Changed here and on the server"),
                (Free, null, false, DocStep.CheckOut, Attention.None, "Not checked out"),
                (Free, null, true, DocStep.CheckOut, Attention.ChangedNotMine, "Not checked out"),
                (Free, "outdated", false, DocStep.GetLatest, Attention.Outdated, "Not checked out"),
                (Theirs, null, false, DocStep.None, Attention.None, "Checked out by Kim Lee"),
                (Theirs, null, true, DocStep.None, Attention.ChangedNotMine, "Checked out by Kim Lee"),
                ("released, the newest revision", null, false, DocStep.None, Attention.None, "Released"),
                ("a new file in the working folder", null, false, DocStep.NewItem, Attention.NotInTeamCraft, "Not in TeamCraft yet"),
                ("outside the working folder", null, true, DocStep.None, Attention.None, "Not in your TeamCraft folder"),
            };
            for (var i = 0; i < cases.Length; i++)
            {
                var c = cases[i];
                Open($"{i}.ipt", c.Vector, c.Changed, c.File);
                var d = session.Find(P($"{i}.ipt"))!;
                var what = $"{c.Vector} {c.File} {c.Changed}: {d.Step} {d.Attention} {Advice.Headline(d.State!)}";
                Assert.True(d.Step == c.Step, what);
                Assert.True(d.Attention == c.Attention, what);
                Assert.Equal(c.Headline, Advice.Headline(d.State!));
            }
        }

        [Fact]
        public void A_part_edited_in_place_names_its_assembly()
        {
            Connect();
            session.Activated(P("bracket.ipt"), P("chassis.iam"));
            Assert.Equal("bracket.ipt", session.Active!.Name);
            Assert.Equal(P("chassis.iam"), session.Within);
            session.Activated(P("chassis.iam"), P("chassis.iam"));
            Assert.Null(session.Within);
        }
    }
}
