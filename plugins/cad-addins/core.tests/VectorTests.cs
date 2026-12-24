// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.Json.Nodes;
using Xunit;

namespace TeamCraft.Cad.Tests
{
    /// <summary>The add-in's side of ../protocol/vectors.json (the desktop app pins the other side in desktop/src/cadlink.rs).</summary>
    public class VectorTests
    {
        [Fact]
        public void The_lines_the_add_in_sends_are_the_pinned_ones()
        {
            var make = new Dictionary<string, Func<JsonObject, string>>
            {
                ["hello"] = _ => Protocol.Hello("inventor", "2026.2", "0.1.0"),
                ["watch an opened part"] = l => Protocol.Watch(new[] { (string)l["add"]![0]! }, Array.Empty<string>()).Single(),
                ["saved"] = l => Protocol.Event("saved", (string)l["path"]!),
                ["saved as"] = l => Protocol.Event("saved_as", (string)l["path"]!, (string)l["old_path"]!),
                ["check out"] = l => Protocol.Intent(7, "check_out", (string)l["path"]!),
                ["check out several"] = l => Protocol.CheckOutMany(9, Texts(l["paths"]!)),
                ["check in all"] = l => Protocol.Intent(10, "check_in_all", (string)l["path"]!),
                ["get outdated"] = l => Protocol.Intent(11, "get_outdated", (string)l["path"]!),
                ["new item"] = l => Protocol.Intent(12, "new_item", (string)l["path"]!),
                ["ping"] = _ => Protocol.Ping(),
                ["open taken"] = _ => Protocol.OpenAck(3, true, "", 132456),
                ["open refused"] = l => Protocol.OpenAck(4, false, (string)l["text"]!, 0),
                ["opened as chosen"] = _ => Protocol.OpenDone(3, "as_asked", ""),
                ["opened without the choice"] = l => Protocol.OpenDone(5, "plain", (string)l["text"]!),
                ["an assembly is being edited"] = l => Protocol.Active((string)l["path"]!),
                ["no assembly is being edited"] = _ => Protocol.Active(null),
                ["place taken"] = _ => Protocol.PlaceAck(5, true, "", 132456),
                ["place refused"] = l => Protocol.PlaceAck(6, false, (string)l["text"]!, 0),
                ["the user clicks the spot"] = l => Protocol.PlaceDone(5, "picking", (string)l["text"]!),
            };
            var cases = Vectors.All["add_in_sends"]!.AsArray().Select(c => c!.AsObject()).ToList();
            Assert.Equal(make.Keys.OrderBy(k => k), cases.Select(c => (string)c["name"]!).OrderBy(k => k));
            foreach (var c in cases)
            {
                var expected = c["line"]!.AsObject();
                var line = make[(string)c["name"]!](expected);
                Assert.True(Vectors.Same(line, expected), $"{c["name"]}: {line}");
                Assert.DoesNotContain('\n', line);
            }
        }

        [Fact]
        public void The_add_in_never_sends_what_the_desktop_app_refuses()
        {
            var many = JsonNode.Parse(Protocol.CheckOutMany(1, new[] { "C:\\x.ipt", "C:\\y.ipt" }))!;
            var names = Vectors.All["desktop_refuses"]!.AsArray().Select(c => (string)c!["name"]!).ToList();
            var covered = new Dictionary<string, Action>
            {
                // hello always names this schema and major version
                ["a newer major version"] = () => Assert.Equal(1, (int)JsonNode.Parse(Protocol.Hello("inventor", "", ""))!["version"]!),
                ["another schema"] = () => Assert.Equal("teamcraft.cad", (string)JsonNode.Parse(Protocol.Hello("inventor", "", ""))!["schema"]!),
                ["no version"] = () => Assert.NotNull(JsonNode.Parse(Protocol.Hello("inventor", "", ""))!["version"]),
                ["an unknown action"] = () => Assert.Throws<ArgumentException>(() => Protocol.Intent(1, "delete_everything", "C:\\x.ipt")),
                ["an intent without id"] = () => Assert.NotNull(JsonNode.Parse(Protocol.Intent(1, "show", "C:\\x.ipt"))!["id"]),
                ["an unknown event"] = () => Assert.Throws<ArgumentException>(() => Protocol.Event("exploded", "C:\\x.ipt")),
                ["an empty path"] = () => Assert.Empty(Protocol.Watch(new[] { "" }, Array.Empty<string>())),
                ["not JSON"] = () => Assert.NotNull(JsonNode.Parse(Protocol.Ping())),
                ["an answer to an open without id"] = () => Assert.NotNull(JsonNode.Parse(Protocol.OpenAck(1, true, "", 0))!["id"]),
                // several files at once: only through CheckOutMany, which takes no list the desktop app refuses
                ["a check-out of several without paths"] = () => Assert.Throws<ArgumentException>(() => Protocol.Intent(1, "check_out_many", "C:\\x.ipt")),
                ["a check-out of several with an empty list"] = () => Assert.Throws<ArgumentException>(() => Protocol.CheckOutMany(1, Array.Empty<string>())),
                ["more than 64 files in one request"] = () => Assert.Throws<ArgumentException>(() => Protocol.CheckOutMany(1, Enumerable.Range(0, 65).Select(i => $"C:\\{i}.ipt").ToList())),
                ["an unusable path among several"] = () => Assert.Throws<ArgumentException>(() => Protocol.CheckOutMany(1, new[] { "C:\\x.ipt", "" })),
                ["a path that is not among its paths"] = () => Assert.Contains((string)many["path"]!, Texts(many["paths"]!)),
                ["an unknown result of an open"] = () => Assert.Throws<ArgumentException>(() => Protocol.OpenDone(3, "exploded", "")),
                ["an answer to a place without id"] = () => Assert.NotNull(JsonNode.Parse(Protocol.PlaceAck(1, true, "", 0))!["id"]),
                ["an unknown result of a place"] = () => Assert.Throws<ArgumentException>(() => Protocol.PlaceDone(5, "exploded", "")),
                ["an empty path of the active assembly"] = () => Assert.Null(JsonNode.Parse(Protocol.Active(""))!["path"]),
            };
            Assert.Equal(covered.Keys.OrderBy(k => k), names.OrderBy(k => k));
            foreach (var check in covered.Values)
            {
                check();
            }
        }

        [Fact]
        public void The_decisions_per_state_are_the_pinned_ones()
        {
            var cases = Vectors.All["states"]!.AsArray().Concat(Vectors.All["unmanaged"]!.AsArray()).Select(c => c!.AsObject()).ToList();
            Assert.NotEmpty(cases);
            foreach (var c in cases)
            {
                var name = (string)c["name"]!;
                var message = c["message"]!;
                var state = DocState.From(Vectors.Element(message));
                Assert.NotNull(state);
                var expect = c["add_in"]!;
                Assert.True((bool)expect["warn_on_change"]! == state!.WarnOnChange, $"{name}: warn_on_change");
                var b = state.Buttons;
                Assert.True((bool)expect["check_out"]! == b.CheckOut, $"{name}: check_out");
                Assert.True((bool)expect["check_in"]! == b.CheckIn, $"{name}: check_in");
                Assert.True((bool)expect["get_latest"]! == b.GetLatest, $"{name}: get_latest");
                Assert.True((bool)expect["show"]! == b.Show, $"{name}: show");
                // the texts come from the desktop app as they are
                Assert.Equal((string)message["summary"]!, state.Summary);
                Assert.Equal((string?)message["edit"]!["why"], state.EditWhy);
                Assert.Equal((string)message["path"]!, state.Path);
                // and through the parser of whole lines
                var parsed = Assert.IsType<StateMessage>(Protocol.Parse(message.ToJsonString()));
                Assert.Equal(state.WarnOnChange, parsed.State.WarnOnChange);
            }
        }

        [Fact]
        public void The_lines_the_desktop_app_sends_are_understood()
        {
            var sends = Vectors.All["desktop_sends"]!.AsArray().Select(c => c!["line"]!.ToJsonString()).ToList();
            var signedIn = Assert.IsType<Welcome>(Protocol.Parse(sends[0]));
            Assert.True(signedIn.SignedIn && signedIn.ServerReachable);
            Assert.Equal("Sam Example", signedIn.User);
            Assert.Equal(1, signedIn.Version);
            Assert.Equal(Protocol.Actions.Skip(4).Append("place"), signedIn.Capabilities);
            var nobody = Assert.IsType<Welcome>(Protocol.Parse(sends[1]));
            Assert.False(nobody.SignedIn);
            Assert.Null(nobody.User);
            var taken = Assert.IsType<IntentAck>(Protocol.Parse(sends[2]));
            Assert.Equal(7, taken.Id);
            Assert.True(taken.Ok);
            Assert.Equal("Confirm the check-out in the TeamCraft window.", taken.Text);
            var refused = Assert.IsType<IntentAck>(Protocol.Parse(sends[3]));
            Assert.False(refused.Ok);
            Assert.Contains("not in your TeamCraft working folder", refused.Text);
            var fatal = Assert.IsType<ErrorMessage>(Protocol.Parse(sends[4]));
            Assert.True(fatal.Fatal);
            Assert.Contains("update TeamCraft", fatal.Text);
            Assert.IsType<Pong>(Protocol.Parse(sends[5]));
            var open = Assert.IsType<OpenRequest>(Protocol.Parse(sends[6]));
            Assert.Equal(3, open.Id);
            Assert.EndsWith("\\ROVER\\chassis.iam", open.Path);
            Assert.EndsWith("\\TeamCraft", open.Folder);
            Assert.EndsWith("\\ROVER\\Rover.ipj", open.Project);
            Assert.Equal("Lightweight", open.ModelState);
            Assert.Equal("Without covers", open.DesignView);
            Assert.Null(OpenRules.Refusal(open, open.Project));
            var view = Assert.IsType<OpenRequest>(Protocol.Parse(sends[7]));
            Assert.Null(view.Project);
            Assert.Null(view.ModelState);
            Assert.Equal("Without covers", view.DesignView);
            Assert.Null(OpenRules.Refusal(view, null));
            var acks = sends.Skip(8).Take(5).Select(l => Assert.IsType<IntentAck>(Protocol.Parse(l))).ToList();
            Assert.Equal(new long[] { 9, 10, 11, 12, 13 }, acks.Select(a => a.Id));
            Assert.Equal(new[] { true, true, true, true, false }, acks.Select(a => a.Ok));
            var place = Assert.IsType<PlaceRequest>(Protocol.Parse(sends[13]));
            Assert.Equal(5, place.Id);
            Assert.EndsWith("\\ROVER\\bracket.ipt", place.Path);
            Assert.EndsWith("\\TeamCraft", place.Folder);
            Assert.EndsWith("\\ROVER\\chassis.iam", place.Into);
            // an older desktop app names no capabilities
            Assert.Empty(Assert.IsType<Welcome>(Protocol.Parse("{\"t\":\"welcome\",\"version\":1}")).Capabilities);
        }

        private static List<string> Texts(JsonNode list) => list.AsArray().Select(p => (string)p!).ToList();

        [Fact]
        public void Check_outs_of_many_files_stay_within_the_limits()
        {
            var many = Enumerable.Range(0, 150).Select(i => $"C:\\w\\part-{i}.ipt").ToList();
            Assert.Equal(new[] { 64, 64, 22 }, Protocol.CheckOutBatches(many).Select(b => b.Count));
            Assert.Equal(many, Protocol.CheckOutBatches(many).SelectMany(b => b));
            // the limit counts bytes, and the first path goes out twice
            var deep = Enumerable.Range(0, 40).Select(i => "C:\\" + new string('ä', 900) + $"-{i}.ipt").ToList();
            var batches = Protocol.CheckOutBatches(deep.Prepend(""));
            Assert.Equal(deep, batches.SelectMany(b => b));
            Assert.All(batches, b => Assert.True(Encoding.UTF8.GetByteCount(Protocol.CheckOutMany(long.MaxValue, b)) <= Protocol.MaxLine));
        }

        [Fact]
        public void The_names_of_an_open_are_the_pinned_ones()
        {
            var names = Vectors.All["open_names"]!;
            Assert.All(names["taken"]!.AsArray(), n => Assert.True(OpenRules.UsableName((string)n!), n!.ToJsonString()));
            Assert.All(names["refused"]!.AsArray(), n => Assert.False(OpenRules.UsableName((string)n!), n!.ToJsonString()));
        }

        [Fact]
        public void Odd_lines_of_the_desktop_app_never_throw()
        {
            Assert.IsType<Invalid>(Protocol.Parse("{"));
            Assert.IsType<Invalid>(Protocol.Parse("[1,2]"));
            Assert.IsType<Invalid>(Protocol.Parse("{\"x\":1}"));
            Assert.IsType<Invalid>(Protocol.Parse("{\"t\":\"state\"}"));
            Assert.IsType<Invalid>(Protocol.Parse(new string(' ', Protocol.MaxLine + 1)));
            var newer = Assert.IsType<Other>(Protocol.Parse("{\"t\":\"warn\",\"text\":\"x\"}"));
            Assert.Equal("warn", newer.Type);
            // a state without an edit rule never warns
            var bare = Assert.IsType<StateMessage>(Protocol.Parse("{\"t\":\"state\",\"path\":\"C:\\\\a.ipt\",\"item\":\"A\"}"));
            Assert.False(bare.State.WarnOnChange);
        }

        [Fact]
        public void Watch_lines_stay_within_the_limits()
        {
            var many = Enumerable.Range(0, 150).Select(i => $"C:\\w\\part-{i}.ipt").ToList();
            var lines = Protocol.Watch(many, Array.Empty<string>());
            Assert.Equal(new[] { 64, 64, 22 }, lines.Select(l => JsonNode.Parse(l)!["add"]!.AsArray().Count));
            Assert.Equal(many, lines.SelectMany(l => JsonNode.Parse(l)!["add"]!.AsArray().Select(p => (string)p!)));
            // long paths: fewer per line, never more than a line may hold
            var deep = Enumerable.Range(0, 40).Select(i => "C:\\" + new string('d', 1900) + $"\\ä-{i}.ipt").ToList();
            var deepLines = Protocol.Watch(deep, deep.Take(3));
            Assert.All(deepLines, l => Assert.True(Encoding.UTF8.GetByteCount(l) <= Protocol.MaxLine, $"{Encoding.UTF8.GetByteCount(l)} bytes"));
            Assert.Equal(40, deepLines.Sum(l => JsonNode.Parse(l)!["add"]!.AsArray().Count));
            Assert.Equal(3, deepLines.Sum(l => JsonNode.Parse(l)!["remove"]!.AsArray().Count));
            // paths the desktop app would refuse are left out
            var odd = new[] { "", "C:\\a\nb.ipt", "C:\\" + new string('x', Protocol.MaxPath) };
            Assert.Empty(Protocol.Watch(odd, odd));
            // backslashes and non-ASCII survive
            var line = Protocol.Watch(new[] { "C:\\Users\\Zoë\\Teil.ipt" }, Array.Empty<string>()).Single();
            Assert.Equal("C:\\Users\\Zoë\\Teil.ipt", (string)JsonNode.Parse(line)!["add"]![0]!);
            Assert.Contains("Zoë", line);
        }

        [Fact]
        public void Lines_are_read_up_to_the_limit()
        {
            var text = "{\"t\":\"pong\"}\n{\"t\":\"x\"}\r\nlast";
            var reader = new LineReader(new Trickle(Encoding.UTF8.GetBytes(text)));
            Assert.Equal("{\"t\":\"pong\"}", reader.ReadLine());
            Assert.Equal("{\"t\":\"x\"}", reader.ReadLine());
            Assert.Equal("last", reader.ReadLine());
            Assert.Null(reader.ReadLine());
            var exact = new string('a', Protocol.MaxLine);
            Assert.Equal(exact, new LineReader(new MemoryStream(Encoding.UTF8.GetBytes(exact + "\r\n"))).ReadLine());
            var tooLong = new LineReader(new MemoryStream(Encoding.UTF8.GetBytes(exact + "b\n")));
            Assert.Throws<InvalidDataException>(() => tooLong.ReadLine());
            var endless = new LineReader(new MemoryStream(new byte[Protocol.MaxLine * 4]));
            Assert.Throws<InvalidDataException>(() => endless.ReadLine());
            var broken = new LineReader(new MemoryStream(new byte[] { 0xff, 0xfe, (byte)'\n' }));
            Assert.Throws<InvalidDataException>(() => broken.ReadLine());
        }

        [Fact]
        public void The_desktop_app_is_found_through_cad_link_json()
        {
            var exe = OperatingSystem.IsWindows() ? "C:\\Program Files\\TeamCraft\\teamcraft-desktop.exe" : "/opt/teamcraft/teamcraft-desktop";
            var good = new JsonObject { ["schema"] = "teamcraft.cad.desktop", ["version"] = 1, ["exe"] = exe }.ToJsonString();
            Assert.Equal(exe, LaunchInfo.Exe(good));
            Assert.Null(LaunchInfo.Exe(null));
            Assert.Null(LaunchInfo.Exe("{"));
            Assert.Null(LaunchInfo.Exe(good.Replace("teamcraft.cad.desktop", "other")));
            Assert.Null(LaunchInfo.Exe(new JsonObject { ["schema"] = "teamcraft.cad.desktop", ["version"] = 2, ["exe"] = exe }.ToJsonString()));
            Assert.Null(LaunchInfo.Exe(new JsonObject { ["schema"] = "teamcraft.cad.desktop", ["version"] = 1, ["exe"] = "teamcraft.exe" }.ToJsonString()));
        }

        [Fact]
        public void A_desktop_app_without_add_ins_says_so_in_cad_link_json()
        {
            // the file the desktop app writes under the policy CadAddins = 0
            var pinned = Vectors.All["cad_link_json"]!;
            Assert.True(LaunchInfo.TurnedOff(pinned["turned_off"]!.ToJsonString()));
            JsonObject LinkFile(JsonNode? addins, string schema = "teamcraft.cad.desktop", int version = 1)
            {
                var o = new JsonObject { ["schema"] = schema, ["version"] = version, ["exe"] = (string)pinned["exe"]! };
                if (addins != null)
                {
                    o["cad_addins"] = addins;
                }
                return o;
            }
            Assert.True(LaunchInfo.TurnedOff(LinkFile(false).ToJsonString()));
            // on, or an older desktop app without the field: on
            Assert.False(LaunchInfo.TurnedOff(LinkFile(true).ToJsonString()));
            Assert.False(LaunchInfo.TurnedOff(LinkFile(null).ToJsonString()));
            // only a JSON false turns it off; not a file of this schema and version: on
            Assert.False(LaunchInfo.TurnedOff(LinkFile("false").ToJsonString()));
            Assert.False(LaunchInfo.TurnedOff(LinkFile(0).ToJsonString()));
            Assert.False(LaunchInfo.TurnedOff(LinkFile(false, schema: "other").ToJsonString()));
            Assert.False(LaunchInfo.TurnedOff(LinkFile(false, version: 2).ToJsonString()));
            Assert.False(LaunchInfo.TurnedOff(null));
            Assert.False(LaunchInfo.TurnedOff("{"));
            Assert.False(LaunchInfo.TurnedOff("[false]"));
        }

        /// <summary>A stream that hands out one byte per read: lines split anywhere.</summary>
        private sealed class Trickle : MemoryStream
        {
            public Trickle(byte[] data)
                : base(data)
            {
            }

            public override int Read(byte[] buffer, int offset, int count) => base.Read(buffer, offset, Math.Min(count, 1));
        }
    }
}
