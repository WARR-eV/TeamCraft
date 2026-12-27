// SPDX-License-Identifier: MPL-2.0
// What "Check assembly" shows. No session types here: the dialog preview compiles this file alone.
using System.Collections.Generic;
using System.Globalization;
using System.Text;

namespace TeamCraft.Cad
{
    /// <summary>How bad a problem is; the order of the list.</summary>
    public enum CheckSeverity
    {
        /// <summary>A check-in would fail or lose work.</summary>
        Error,

        /// <summary>Likely to cause trouble.</summary>
        Warning,

        /// <summary>Worth knowing.</summary>
        Note,
    }

    /// <summary>One line of the problem list.</summary>
    public sealed class CheckProblem
    {
        /// <summary>A problem of one file.</summary>
        public CheckProblem(CheckSeverity severity, string file, string path, string text, string action)
        {
            Severity = severity;
            File = file;
            Path = path;
            Text = text;
            Action = action;
        }

        /// <summary>How bad.</summary>
        public CheckSeverity Severity { get; }

        /// <summary>The file name.</summary>
        public string File { get; }

        /// <summary>The file to open; empty when there is none.</summary>
        public string Path { get; }

        /// <summary>What is wrong.</summary>
        public string Text { get; }

        /// <summary>What to do.</summary>
        public string Action { get; }
    }

    /// <summary>One line of the parts list.</summary>
    public sealed class PartRow
    {
        /// <summary>A component below its assembly.</summary>
        public PartRow(int level, string file, string path, string partNumber, string item, string state, int quantity, int total)
        {
            Level = level;
            File = file;
            Path = path;
            PartNumber = partNumber;
            Item = item;
            State = state;
            Quantity = quantity;
            Total = total;
        }

        /// <summary>1 for the components of the checked assembly.</summary>
        public int Level { get; }

        /// <summary>The file name (the component's name for a virtual one).</summary>
        public string File { get; }

        /// <summary>The file to open; empty when there is none.</summary>
        public string Path { get; }

        /// <summary>Inventor's Part Number.</summary>
        public string PartNumber { get; }

        /// <summary>TeamCraft number and revision; empty without one.</summary>
        public string Item { get; }

        /// <summary>The state in a few words.</summary>
        public string State { get; }

        /// <summary>How often in the assembly above it.</summary>
        public int Quantity { get; }

        /// <summary>How often in the whole checked assembly.</summary>
        public int Total { get; }
    }

    /// <summary>What the check found.</summary>
    public sealed class CheckResult
    {
        /// <summary>A result; <paramref name="note"/> says what could not be checked.</summary>
        public CheckResult(IReadOnlyList<CheckProblem> problems, IReadOnlyList<PartRow> parts, string note = "", bool incomplete = false)
        {
            Incomplete = incomplete;
            Problems = problems;
            Parts = parts;
            Note = note;
        }

        /// <summary>Worst first.</summary>
        public IReadOnlyList<CheckProblem> Problems { get; }

        /// <summary>The structure, each component once per assembly.</summary>
        public IReadOnlyList<PartRow> Parts { get; }

        /// <summary>What the dialog and the table say about a parts list that was cut off.</summary>
        public const string CutOff = "PARTS LIST INCOMPLETE: the assembly is too large. Lines are missing and totals are too low.";

        /// <summary>The parts list was cut off (<see cref="CutOff"/>).</summary>
        public bool Incomplete { get; }

        /// <summary>A limit of this check, or empty.</summary>
        public string Note { get; }

        /// <summary>The parts list as tab-separated text, for a spreadsheet.</summary>
        public string Table()
        {
            var text = new StringBuilder(Incomplete ? CutOff + "\r\n" : "");
            text.Append("Level\tQty\tTotal\tFile\tPart Number\tTeamCraft\tState\r\n");
            foreach (var r in Parts)
            {
                text.Append(r.Level.ToString(CultureInfo.InvariantCulture)).Append('\t')
                    .Append(r.Quantity.ToString(CultureInfo.InvariantCulture)).Append('\t')
                    .Append(r.Total.ToString(CultureInfo.InvariantCulture)).Append('\t')
                    .Append(Cell(r.File)).Append('\t')
                    .Append(Cell(r.PartNumber)).Append('\t')
                    .Append(Cell(r.Item)).Append('\t')
                    .Append(Cell(r.State)).Append("\r\n");
            }
            return text.ToString();
        }

        // no line or column break inside a cell, and nothing a spreadsheet would run as a formula
        private static string Cell(string value)
        {
            var one = value.Replace('\t', ' ').Replace('\r', ' ').Replace('\n', ' ');
            return one.Length > 0 && (one[0] == '=' || one[0] == '+' || one[0] == '@') ? "'" + one : one;
        }
    }
}
