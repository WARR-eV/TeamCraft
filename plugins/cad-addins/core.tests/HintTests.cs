// SPDX-License-Identifier: MPL-2.0
using System.Linq;
using System.Text.Json.Nodes;
using Xunit;

namespace TeamCraft.Cad.Tests
{
    /// <summary>The hint to answer in the TeamCraft window ends.</summary>
    public class HintTests
    {
        private const string Root = "C:\\Users\\sam\\Documents\\TeamCraft\\ROVER\\";
        private const string Confirm = "Confirm it in the TeamCraft window.";

        private readonly FakeHost host = new FakeHost();
        private readonly FakeTransport desk = new FakeTransport();
        private readonly CadSession session;

        public HintTests()
        {
            session = new CadSession(host, desk, "inventor", "2026.2", "0.1.0");
            session.Start();
            desk.Accept();
            host.Pump();
            desk.Receive(Messages.Welcome("Sam Example"));
            host.Pump();
        }

        private static string P(string name) => Root + name;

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

        private void Ack(bool ok = true, string text = Confirm)
        {
            var intent = desk.Take().Last(m => (string)m["t"]! == "intent");
            desk.Receive(new JsonObject { ["t"] = "intent_ack", ["id"] = (long)intent["id"]!, ["ok"] = ok, ["text"] = text });
            host.Pump();
        }

        private void Open(string vector, params string[] names)
        {
            foreach (var n in names)
            {
                session.Opened(P(n));
                State(vector, P(n));
            }
            session.Activated(P(names[0]));
            desk.Take();
        }

        [Fact]
        public void Get_outdated_waits_for_every_file_also_when_the_active_one_was_never_behind()
        {
            Open("not checked out", "top.iam");
            session.Opened(P("a.ipt"));
            session.Opened(P("b.ipt"));
            State("not checked out", P("a.ipt"), "outdated");
            State("not checked out", P("b.ipt"), "outdated");
            desk.Take();
            Assert.True(session.GetOutdated());
            Ack();
            State("not checked out", P("a.ipt"));
            Assert.Equal(Confirm, session.Notice);
            State("not checked out", P("b.ipt"));
            Assert.Null(session.Notice);
        }

        [Fact]
        public void Get_outdated_is_over_when_the_outdated_file_is_closed()
        {
            Open("not checked out", "top.iam");
            session.Opened(P("a.ipt"));
            State("not checked out", P("a.ipt"), "outdated");
            desk.Take();
            Assert.True(session.GetOutdated());
            Ack();
            session.Closed(P("a.ipt"));
            Assert.Null(session.Notice);
        }

        [Fact]
        public void A_cancelled_question_leaves_the_hint_only_for_a_while()
        {
            Open("not checked out", "a.ipt");
            Assert.True(session.CheckOut(P("a.ipt")));
            Ack();
            host.Advance(CadSession.HintTime - System.TimeSpan.FromSeconds(1));
            Assert.Equal(Confirm, session.Notice);
            host.Advance(System.TimeSpan.FromSeconds(1));
            Assert.Null(session.Notice);
        }

        [Fact]
        public void A_cancelled_new_item_leaves_the_hint_only_for_a_while()
        {
            Open("a new file in the working folder", "new.ipt");
            Assert.True(session.NewItem(P("new.ipt")));
            Ack();
            Assert.Equal(Confirm, session.Notice);
            host.Advance(CadSession.HintTime);
            Assert.Null(session.Notice);
        }

        [Fact]
        public void A_refusal_stays_after_that_time()
        {
            Open("not checked out", "a.ipt");
            Assert.True(session.CheckOut(P("a.ipt")));
            Ack(false, "No.");
            host.Advance(CadSession.HintTime);
            Assert.Equal("No.", session.Notice);
        }

        [Fact]
        public void Check_out_many_ends_once_all_are_mine()
        {
            Open("not checked out", "a.ipt", "b.ipt");
            Assert.True(session.CheckOutMany(new[] { P("a.ipt"), P("b.ipt") }));
            Ack();
            State("checked out by me, up to date", P("a.ipt"));
            Assert.Equal(Confirm, session.Notice);
            State("checked out by me, up to date", P("b.ipt"));
            Assert.Null(session.Notice);
        }

        [Fact]
        public void Check_in_ends_when_checked_in_and_not_already_with_the_answer()
        {
            Open("checked out by me, up to date", "a.ipt");
            Assert.True(session.CheckIn(P("a.ipt")));
            Ack();
            Assert.Equal(Confirm, session.Notice);
            State("not checked out", P("a.ipt"));
            Assert.Null(session.Notice);
        }
    }
}
