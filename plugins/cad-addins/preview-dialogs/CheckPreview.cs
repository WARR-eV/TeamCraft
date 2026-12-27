// SPDX-License-Identifier: MPL-2.0
using System;
using System.Windows.Forms;
using TeamCraft.Cad.Windows;

namespace TeamCraft.Cad.Preview
{
    /// <summary>"Check assembly" with invented data, both tabs.</summary>
    internal static class CheckPreview
    {
        public static void Draw(string folder, string suffix, DialogStyle style, Action<string, string, Form> draw)
        {
            const string root = "C:\\Work\\Demo\\";
            var result = new CheckResult(
                new[]
                {
                    new CheckProblem(CheckSeverity.Error, "bearing-seat.ipt", "", "Referenced file not found", "Get it in TeamCraft or resolve the link in Inventor."),
                    new CheckProblem(CheckSeverity.Error, "hub.ipt", root + "hub.ipt", "Checked out by Alex Example, but changed here", "Talk to them; keep your changes with Save Copy As."),
                    new CheckProblem(CheckSeverity.Warning, "axle.ipt", root + "axle.ipt", "Out of date", "Get latest in TeamCraft."),
                    new CheckProblem(CheckSeverity.Warning, "spacer.ipt", root + "spacer.ipt", "Part Number example_part_with_a_long_number is also used by example_part_with_a_long_number_left.ipt, shim.ipt", "Give each file its own Part Number."),
                    new CheckProblem(CheckSeverity.Note, "bracket.ipt", root + "bracket.ipt", "Revision C is newer", "Decide whether the assembly should use it."),
                },
                new[]
                {
                    new PartRow(1, "drivetrain.iam", root + "drivetrain.iam", "Drivetrain", "ASM-000012/A", "checked out by you, changed", 2, 2),
                    new PartRow(2, "axle.ipt", root + "axle.ipt", "4710", "PRT-000041/B", "not checked out, out of date", 1, 2),
                    new PartRow(2, "hub.ipt", root + "hub.ipt", "4712", "PRT-000042/A", "checked out by Alex Example, changed", 2, 4),
                    new PartRow(1, "screw-m5.ipt", root + "screw-m5.ipt", "M5 x 16", "", "library", 24, 24),
                    new PartRow(1, "cover.ipt", root + "cover.ipt", "cover", "", "not in TeamCraft", 1, 1),
                });
            foreach (var list in new[] { false, true })
            {
                var dialog = new CheckDialog("chassis.iam", style, null);
                dialog.Shown += (_, _) =>
                {
                    dialog.Fill(result);
                    dialog.ShowTab(list);
                };
                draw(folder, $"check-{(list ? "parts" : "problems")}-{suffix}", dialog);
            }
        }
    }
}
