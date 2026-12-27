// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using Xunit;

namespace TeamCraft.Cad.Tests
{
    /// <summary>The rules of the panel's file list.</summary>
    public class PanelSearchTests
    {
        [Theory]
        [InlineData("", true)]
        [InlineData("  ", true)]
        [InlineData("BRACKET", true)]
        [InlineData("prt-000102", true)]
        [InlineData("kim", true)]
        [InlineData("bracket kim", true)]
        [InlineData("bracket lee", false)]
        [InlineData("flange", false)]
        public void Every_word_of_a_search_is_found_in_some_field(string query, bool found) =>
            Assert.Equal(found, PanelSearch.Matches(query, "Bracket left.ipt", "PRT-000102 A · Bracket", "Kim Example", null));

        [Theory]
        [InlineData("C:\\Users\\a\\Documents\\TeamCraft\\Demo\\Drive\\Wheel.ipt", null, "Demo\\Drive")]
        [InlineData("C:\\Users\\a\\Documents\\TeamCraft\\Wheel.ipt", null, "TeamCraft")]
        [InlineData("D:\\cad\\work\\Demo\\Drive\\Wheel.ipt", "Demo", "Demo\\Drive")]
        [InlineData("D:\\cad\\work\\other\\Drive\\Wheel.ipt", "Demo", "…\\other\\Drive")]
        [InlineData("D:\\Wheel.ipt", null, "D:")]
        public void The_folder_is_short(string path, string? project, string folder) =>
            Assert.Equal(folder, PanelSearch.Folder(path, project));

        [Fact]
        public void The_drawing_is_the_file_of_the_same_name_beside_it()
        {
            var there = new HashSet<string> { "C:\\W\\a.idw", "C:\\W\\b.dwg", "C:\\W\\c.idw", "C:\\W\\c.dwg" };
            Assert.Equal("C:\\W\\a.idw", PanelSearch.DrawingOf("C:\\W\\a.ipt", there.Contains));
            Assert.Equal("C:\\W\\b.dwg", PanelSearch.DrawingOf("C:\\W\\b.iam", there.Contains));
            Assert.Equal("C:\\W\\c.idw", PanelSearch.DrawingOf("C:\\W\\c.IPT", there.Contains));
            Assert.Null(PanelSearch.DrawingOf("C:\\W\\d.ipt", there.Contains));
            // a drawing has no drawing of its own
            Assert.Null(PanelSearch.DrawingOf("C:\\W\\a.idw", there.Contains));
            Assert.Null(PanelSearch.DrawingOf("C:\\W.x\\noending", there.Contains));
        }
    }
}
