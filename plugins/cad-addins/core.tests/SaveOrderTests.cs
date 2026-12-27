// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Linq;
using Xunit;

namespace TeamCraft.Cad.Tests
{
    public class SaveOrderTests
    {
        // made-up names; what each file uses, directly or through others
        private static readonly Dictionary<string, string[]> Uses = new Dictionary<string, string[]>(StringComparer.OrdinalIgnoreCase)
        {
            [@"C:\w\top.iam"] = new[] { @"C:\w\sub.iam", @"C:\w\a.ipt", @"C:\w\b.ipt" },
            [@"C:\w\sub.iam"] = new[] { @"C:\w\b.ipt" },
        };

        private static IEnumerable<string> Of(string file) => Uses.TryGetValue(file, out var u) ? u : Array.Empty<string>();

        [Fact]
        public void PartsComeBeforeTheAssembliesUsingThem()
        {
            var order = SaveOrder.Order(new[] { @"C:\w\top.iam", @"C:\w\sub.iam", @"C:\w\a.ipt", @"C:\w\b.ipt" }, Of);
            Assert.Equal(new[] { @"C:\w\b.ipt", @"C:\w\sub.iam", @"C:\w\a.ipt", @"C:\w\top.iam" }, order);
        }

        [Fact]
        public void OnlyChangedFilesAreListedAndOnce()
        {
            var order = SaveOrder.Order(new[] { @"C:\w\top.iam", @"C:\W\B.ipt", @"C:\w\b.ipt" }, Of);
            Assert.Equal(new[] { @"C:\W\B.ipt", @"C:\w\top.iam" }, order);
        }

        [Fact]
        public void ACycleEnds()
        {
            var order = SaveOrder.Order(new[] { "x", "y" }, f => new[] { f == "x" ? "y" : "x" });
            Assert.Equal(new[] { "y", "x" }, order);
        }

        [Fact]
        public void SixHundredPartsKeepTheAssemblyLast()
        {
            var parts = Enumerable.Range(0, 600).Select(i => $"p{i}.ipt").ToArray();
            var order = SaveOrder.Order(new[] { "a.iam" }.Concat(parts), f => f == "a.iam" ? parts : Array.Empty<string>());
            Assert.Equal(601, order.Count);
            Assert.Equal("a.iam", order[600]);
        }

        private sealed class Doc
        {
            public Doc(string name, params Doc[] users)
            {
                Name = name;
                Users = users;
            }

            public string Name { get; }

            public Doc[] Users { get; }
        }

        [Fact]
        public void EveryNeverSavedUserOfAStaleFileIsFound()
        {
            // two new assemblies, both without a name, use the stale part
            var first = new Doc("");
            var second = new Doc("");
            var part = new Doc(@"C:\w\a.ipt", first, new Doc(@"C:\w\top.iam", second), first);
            var all = SaveOrder.WithUsers(new[] { part }, d => d.Users, d => d.Name);
            Assert.Equal(4, all.Count);
            Assert.Contains(first, all);
            Assert.Contains(second, all);
        }

        [Theory]
        [InlineData(@"C:\lib\bolts\m6.ipt", true)]
        [InlineData(@"c:\LIB\m6.ipt", true)]
        [InlineData(@"C:\library\m6.ipt", false)]
        [InlineData(@"C:\w\m6.ipt", false)]
        public void LibraryFoldersByWholeNames(string path, bool under)
        {
            Assert.Equal(under, SaveOrder.IsUnder(path, new[] { @"C:\lib\", "" }));
        }

        [Fact]
        public void AReloadLosesWhatNoRemainingWindowHolds()
        {
            var lost = SaveOrder.Lost(new[] { "a.ipt", "b.ipt", "c.iam" }, new[] { "B.IPT" });
            Assert.Equal(new[] { "a.ipt", "c.iam" }, lost);
        }
    }
}
