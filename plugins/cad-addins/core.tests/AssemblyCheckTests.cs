// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.Json;
using System.Threading.Tasks;
using Xunit;

namespace TeamCraft.Cad.Tests
{
    /// <summary>The rules and the counting of "Check assembly".</summary>
    public class AssemblyCheckTests
    {
        private sealed class Reader : IAssemblyReader
        {
            private readonly Dictionary<string, List<AsmUse?>> uses = new Dictionary<string, List<AsmUse?>>();

            public AsmComponent Top { get; } = Asm("top.iam");

            public int Reads { get; private set; }

            public AsmComponent? Root() => Top;

            public IEnumerable<AsmUse?> Occurrences(AsmComponent assembly)
            {
                Reads++;
                return uses.TryGetValue(assembly.Key, out var list) ? list : new List<AsmUse?>();
            }

            public void Put(AsmComponent into, AsmComponent c, int times = 1, BomStructure structure = BomStructure.Normal, bool suppressed = false)
            {
                if (!uses.TryGetValue(into.Key, out var list))
                {
                    uses[into.Key] = list = new List<AsmUse?>();
                }
                for (var i = 0; i < times; i++)
                {
                    list.Add(new AsmUse(c, structure, suppressed));
                }
            }

            public void Fail(AsmComponent into) => uses[into.Key] = new List<AsmUse?> { null };
        }

        private static AsmComponent Part(string name, string? number = null) =>
            new AsmComponent("C:\\w\\" + name, "C:\\w\\" + name, name) { PartNumber = number ?? name };

        private static AsmComponent Asm(string name)
        {
            var c = Part(name);
            c.Assembly = true;
            return c;
        }

        private static AssemblyWalk Walk(Reader r)
        {
            var walk = new AssemblyWalk(r);
            while (walk.Step())
            {
            }
            return walk;
        }

        private static string Lines(IEnumerable<PartRow> rows) =>
            string.Join(" ", rows.Select(r => $"{r.Level}:{r.File}:{r.Quantity}/{r.Total}"));

        private static FileStatus Status(string json, bool changed = false, bool old = false)
        {
            using var doc = JsonDocument.Parse("{\"path\":\"x\"," + json + "}");
            return new FileStatus(DocState.From(doc.RootElement), changed, old);
        }

        private static IReadOnlyList<CheckProblem> Check(FileStatus status)
        {
            var r = new Reader();
            r.Put(r.Top, Part("a.ipt"));
            return AssemblyCheck.Problems(Walk(r), p => p.EndsWith("a.ipt", StringComparison.Ordinal) ? status : default);
        }

        [Fact]
        public void QuantitiesOverSeveralLevels()
        {
            var r = new Reader();
            var sub = Asm("sub.iam");
            var inner = Asm("inner.iam");
            var screw = Part("screw.ipt");
            r.Put(r.Top, sub, 2);
            r.Put(r.Top, screw, 4);
            r.Put(sub, inner, 3);
            r.Put(sub, screw, 1);
            r.Put(inner, screw, 5);
            var walk = Walk(r);
            Assert.Equal("1:screw.ipt:4/36 1:sub.iam:2/2 2:inner.iam:3/6 3:screw.ipt:5/36 2:screw.ipt:1/36",
                Lines(AssemblyCheck.Parts(walk, _ => default)));
            // each assembly file is read once
            Assert.Equal(3, r.Reads);
        }

        [Fact]
        public void AFileInTwoModelStatesSaysWhichIsWhich()
        {
            var r = new Reader();
            var primary = Asm("sub.iam");
            var light = new AsmComponent(primary.Key + "<Light>", primary.Path, "sub.iam") { Assembly = true };
            var other = new AsmComponent("C:\\w\\pin.ipt<Long>", "C:\\w\\pin.ipt", "pin.ipt");
            r.Put(r.Top, primary);
            r.Put(r.Top, light);
            r.Put(r.Top, other);
            var parts = AssemblyCheck.Parts(Walk(r), _ => default);
            // a file in one state only stays as it is
            Assert.Equal("1:pin.ipt:1/1 1:sub.iam <Primary>:1/1 1:sub.iam <Light>:1/1", Lines(parts));
            Assert.Contains("\tsub.iam <Light>\t", new CheckResult(Array.Empty<CheckProblem>(), parts).Table());
        }

        [Fact]
        public void SuppressedReferenceAndPhantom()
        {
            var r = new Reader();
            var phantom = Asm("group.iam");
            var reference = Asm("envelope.iam");
            var pin = Part("pin.ipt");
            r.Put(r.Top, pin, 1);
            r.Put(r.Top, pin, 2, suppressed: true);
            r.Put(r.Top, phantom, 2, BomStructure.Phantom);
            r.Put(r.Top, reference, 1, BomStructure.Reference);
            r.Put(r.Top, Part("ghost.ipt"), 1, suppressed: true);
            r.Put(phantom, pin, 3);
            r.Put(reference, Part("dummy.ipt"), 9);
            var walk = Walk(r);
            Assert.Equal("1:pin.ipt:7/7", Lines(AssemblyCheck.Parts(walk, _ => default)));
            // still checked: they are files of the assembly; a suppressed one is not
            Assert.Contains(walk.Components, c => c.Name == "dummy.ipt");
            Assert.DoesNotContain(walk.Components, c => c.Name == "ghost.ipt");
        }

        [Fact]
        public void PurchasedIsOneLineAndAPatternCountsItsElements()
        {
            var r = new Reader();
            var motor = Asm("motor.iam");
            r.Put(r.Top, motor, 1, BomStructure.Purchased);
            r.Put(motor, Part("rotor.ipt"));
            r.Put(r.Top, Part("tooth.ipt"), 36);
            Assert.Equal("1:motor.iam:1/1 1:tooth.ipt:36/36", Lines(AssemblyCheck.Parts(Walk(r), _ => default)));
        }

        [Fact]
        public void MissingAndNeverSaved()
        {
            var r = new Reader();
            r.Put(r.Top, new AsmComponent("C:\\w\\gone.ipt", "C:\\w\\gone.ipt", "gone.ipt") { Missing = true });
            r.Put(r.Top, new AsmComponent("unsaved:Part1", "", "Part1") { PartNumber = "Part1" });
            var problems = AssemblyCheck.Problems(Walk(r), _ => default);
            Assert.Equal(new[] { "gone.ipt|Referenced file not found", "Part1|Never saved" }, problems.Select(p => p.File + "|" + p.Text));
            Assert.Equal("", problems[0].Path);
        }

        [Fact]
        public void PartNumbersEmptyAndTwiceButNotForLibraryFiles()
        {
            var r = new Reader();
            r.Put(r.Top, Part("a.ipt", "100"));
            r.Put(r.Top, Part("b.ipt", " 100 "), 3);
            r.Put(r.Top, Part("c.ipt", "  "));
            var bolt = Part("bolt.ipt", "100");
            bolt.Library = true;
            r.Put(r.Top, bolt);
            var washer = Part("washer.ipt", "");
            washer.Library = true;
            r.Put(r.Top, washer);
            var problems = AssemblyCheck.Problems(Walk(r), _ => default);
            Assert.Equal(new[] { "a.ipt|Part Number 100 is also used by b.ipt", "b.ipt|Part Number 100 is also used by a.ipt", "c.ipt|Part Number is empty" },
                problems.Select(p => p.File + "|" + p.Text));
        }

        [Fact]
        public void UnknownStateIsNoProblemAndShownAsUnknown()
        {
            Assert.Empty(Check(default));
            Assert.Equal("unknown", AssemblyCheck.StateText(Part("a.ipt"), default));
        }

        [Theory]
        [InlineData("\"unmanaged\":\"outside\"", false, "Outside the TeamCraft folder")]
        [InlineData("\"unmanaged\":\"new\"", false, "Not in TeamCraft yet")]
        [InlineData("\"file\":\"up_to_date\"", true, "Changed without check-out")]
        [InlineData("\"file\":\"modified\"", false, "Changed without check-out")]
        [InlineData("\"file\":\"modified\",\"lock\":{\"me\":false,\"by\":\"Sam\"}", false, "Checked out by Sam, but changed here")]
        [InlineData("\"file\":\"outdated\"", false, "Out of date")]
        [InlineData("\"file\":\"conflict\",\"lock\":{\"me\":true,\"by\":\"me\"}", true, "Changed here and on the server")]
        [InlineData("\"file\":\"up_to_date\",\"latest\":\"C\"", false, "Revision C is newer")]
        public void StateProblems(string json, bool changed, string expected) =>
            Assert.Equal(expected, Assert.Single(Check(Status(json, changed))).Text);

        [Fact]
        public void OwnCheckOutWithChangesIsFineAndAnOldVersionIsNot()
        {
            Assert.Empty(Check(Status("\"file\":\"modified\",\"lock\":{\"me\":true,\"by\":\"me\"}", true)));
            Assert.Empty(Check(Status("\"file\":\"up_to_date\",\"lock\":{\"me\":false,\"by\":\"Sam\"}")));
            Assert.Equal("Inventor still shows the old version", Assert.Single(Check(Status("\"file\":\"up_to_date\"", old: true))).Text);
        }

        [Fact]
        public void WorstFirstAndAReadErrorIsSaid()
        {
            var r = new Reader();
            var sub = Asm("sub.iam");
            r.Put(r.Top, Part("a.ipt", ""));
            r.Put(r.Top, sub);
            r.Put(r.Top, new AsmComponent("C:\\w\\z.ipt", "C:\\w\\z.ipt", "z.ipt") { Missing = true });
            r.Fail(sub);
            var result = AssemblyCheck.Result(Walk(r), _ => default, "Offline.");
            Assert.Equal(new[] { CheckSeverity.Error, CheckSeverity.Warning }, result.Problems.Select(p => p.Severity));
            Assert.Equal("Offline. 1 component could not be read (see the log).", result.Note);
        }

        [Fact]
        public void ACutOffListSaysSoAlsoInTheTable()
        {
            var r = new Reader();
            r.Put(r.Top, Part("a.ipt"));
            r.Put(r.Top, Part("b.ipt"));
            r.Put(r.Top, Part("c.ipt"));
            var walk = Walk(r);
            Assert.Equal(2, AssemblyCheck.Parts(walk, _ => default, 2, out var cut).Count);
            Assert.True(cut);
            AssemblyCheck.Parts(walk, _ => default, 3, out cut);
            Assert.False(cut);
            var table = new CheckResult(Array.Empty<CheckProblem>(), Array.Empty<PartRow>(), incomplete: true).Table();
            Assert.StartsWith(CheckResult.CutOff + "\r\nLevel\t", table);
        }

        [Fact]
        public void TooManyLinesAreReportedByTheResult()
        {
            var r = new Reader();
            for (var i = 0; i <= 20000; i++)
            {
                r.Put(r.Top, Part(i + ".ipt"));
            }
            var result = AssemblyCheck.Result(Walk(r), _ => default);
            Assert.True(result.Incomplete);
            Assert.Equal(20000, result.Parts.Count);
        }

        [Fact]
        public async Task ARunAsksForStatesOneFilePerStepAndJudgesAfterwards()
        {
            var r = new Reader();
            r.Put(r.Top, Part("a.ipt"), 2);
            var thread = Environment.CurrentManagedThreadId;
            var asked = new List<int>();
            var run = new CheckRun(new AssemblyWalk(r), _ =>
            {
                asked.Add(Environment.CurrentManagedThreadId);
                return Status("\"unmanaged\":\"new\"");
            });
            var steps = 0;
            var most = 0;
            while (true)
            {
                var before = asked.Count;
                if (!run.Step())
                {
                    break;
                }
                most = Math.Max(most, asked.Count - before);
                steps++;
            }
            Assert.Equal(1, most);
            Assert.Equal(new[] { thread, thread }, asked);
            var result = await run.Judge();
            Assert.Equal(2, asked.Count);
            Assert.Equal(2, result.Problems.Count);
            Assert.True(steps > 2);
        }

        [Fact]
        public void TableHasOneCellPerColumn()
        {
            var table = new CheckResult(Array.Empty<CheckProblem>(), new[] { new PartRow(1, "a.ipt", "", "=1\t2", "PRT-000001/A", "unknown", 2, 4) }).Table();
            Assert.Equal("Level\tQty\tTotal\tFile\tPart Number\tTeamCraft\tState\r\n1\t2\t4\ta.ipt\t'=1 2\tPRT-000001/A\tunknown\r\n", table);
        }
    }
}
