// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Linq;
using System.Windows.Forms;
using TeamCraft.Cad.Windows;

namespace TeamCraft.Cad.Preview
{
    internal static class Program
    {
        private const string Root = "C:\\Work\\Demo\\";

        private const string SaveText = "You have not checked them out in TeamCraft. Check out the ones you changed \u2013 they are saved right after. Until then your changes are only in the open window.";

        // the working area of a 1366x768 screen with a taskbar
        private static readonly Size Laptop = new Size(1366, 728);

        [STAThread]
        private static void Main(string[] args)
        {
            var folder = args.Length > 0 ? args[0] : "png";
            Directory.CreateDirectory(folder);
            Application.EnableVisualStyles();
            // as inside Inventor, where nobody sets it: controls draw with GDI+
            // unless they say otherwise
            Application.SetCompatibleTextRenderingDefault(true);

            var one = Warn(WarningKind.Change, "bracket.ipt is not checked out", "Not checked out.", false,
                File("bracket.ipt", "Not checked out.", true, true));
            var taken = Warn(WarningKind.NotSaved, "hub.ipt was not saved", "It cannot be checked out now. Your changes are only in the open window \u2013 use Save Copy As to keep them.", false,
                File("hub.ipt", "Checked out by Sam Example since Monday.", false, true));
            var notSaved = Warn(WarningKind.NotSaved, "5 files were not saved", SaveText, false,
                File("axle.ipt", "Not checked out.", true, true),
                File("wheel-carrier.ipt", "Not checked out.", true, true),
                File("motor-mount.ipt", "Checked out by Alex Example.", false, true),
                File("chassis.iam", "Not checked out.", true, false),
                File("drivetrain.iam", "Not checked out.", true, false));
            var many = Warn(WarningKind.NotSaved, "50 files were not saved", SaveText, false,
                Enumerable.Range(1, 50).Select(i => File($"frame-segment-{i:00}.ipt", i % 7 == 0 ? "A newer version is on the server." : "Not checked out.", i % 7 != 0, i <= 38)).ToArray());
            var anyway = Warn(WarningKind.SavedAnyway, "2 files saved, but not checked out by you", "The changes are only on this computer. They cannot be checked in as long as you have not checked the files out.", false,
                File("cover-plate.ipt", "Not checked out.", true, true),
                File("housing.iam", "Not checked out.", true, true));
            var unchecked_ = Warn(WarningKind.SavedUnchecked, "TeamCraft is not running", "Nobody checked this save. These files may not be checked out by you \u2013 then the changes cannot be checked in. Start TeamCraft to see their state.", true,
                File("cover-plate.ipt", "Read-only: not checked out by you.", false, true),
                File("housing.iam", "Read-only: not checked out by you.", false, true));
            var clean = new[] { new ReloadFile(Root + "bracket.ipt", false), new ReloadFile(Root + "chassis.iam", false) };
            var dirty = new[] { new ReloadFile(Root + "bracket.ipt", false), new ReloadFile(Root + "chassis.iam", true), new ReloadFile(Root + "axle.ipt", false) };
            var manyReload = Enumerable.Range(1, 50).Select(i => new ReloadFile(Root + $"frame-segment-{i:00}.ipt", i < 4)).ToArray();

            foreach (var dark in new[] { false, true })
            {
                var t = dark ? "dark" : "light";
                var s = new DialogStyle(dark, 1f, Laptop);
                Draw(folder, $"warn-change-1-{t}", new WarnDialog(one, s, null));
                Draw(folder, $"warn-notsaved-1-{t}", new WarnDialog(taken, s, null));
                Draw(folder, $"warn-notsaved-{t}", new WarnDialog(notSaved, s, null));
                Draw(folder, $"warn-notsaved-50-{t}", new WarnDialog(many, s, null));
                Draw(folder, $"warn-savedanyway-{t}", new WarnDialog(anyway, s, null));
                Draw(folder, $"warn-savedunchecked-{t}", new WarnDialog(unchecked_, s, null));
                Draw(folder, $"reload-{t}", new ReloadDialog(clean, s, null));
                Draw(folder, $"reload-unsaved-{t}", new ReloadDialog(dirty, s, null));
                Draw(folder, $"pick-153-{t}", new PickFilesDialog(Enumerable.Range(1, 153).Select(i => Root + $"frame-segment-{i:000}.ipt").ToArray(), s, null));
                Draw(folder, $"options-{t}", new OptionsDialog(new CadSession(), s));
                Draw(folder, $"state-colors-{t}", Legend(s));
                Draw(folder, $"properties-{t}", Properties(s));
                Draw(folder, $"properties-written-{t}", Written(s));
                CheckPreview.Draw(folder, t, s, Draw);
            }
            // very long names, long reasons and many rows
            const string Long = "demo-gearbox-output-shaft-bearing-carrier-left-hand-variant-with-spacer-";
            var longOne = Warn(WarningKind.Change, Long + "01.ipt is not checked out", "Checked out by Alexandra Example-Longsurname since Monday morning, ask before you change it.", false,
                File(Long + "01.ipt", "Checked out by Alexandra Example-Longsurname since Monday morning.", true, true));
            var longMany = Warn(WarningKind.NotSaved, "40 files were not saved", SaveText, false,
                Enumerable.Range(1, 40).Select(i => File(i % 2 == 0 ? Long + $"{i:00}.ipt" : $"p{i}.ipt",
                    i % 3 == 0 ? "A newer version is on the server, get it before you change this file again." : "Not checked out.", i % 3 != 0, true)).ToArray());
            var longReload = Enumerable.Range(1, 30).Select(i => new ReloadFile(Root + (i % 2 == 0 ? Long + $"{i:00}.ipt" : $"p{i}.ipt"), i % 3 == 0)).ToArray();
            foreach (var zoom in new[] { 1f, 1.5f })
            {
                foreach (var dark in new[] { false, true })
                {
                    var s = new DialogStyle(dark, zoom, Laptop);
                    var z = $"{(dark ? "dark" : "light")}-{(int)(zoom * 100)}";
                    Draw(folder, $"long-warn-1-{z}", new WarnDialog(longOne, s, null));
                    Draw(folder, $"long-warn-40-{z}", new WarnDialog(longMany, s, null));
                    Draw(folder, $"long-reload-{z}", new ReloadDialog(longReload, s, null));
                    Draw(folder, $"long-pick-{z}", new PickFilesDialog(longReload.Select((f, i) => Root + (i % 2 == 0 ? Long + $"{i:00}.ipt" : $"p{i}.ipt")).ToArray(), s, null));
                }
                // the other dialogs at the same two sizes
                var plain = new DialogStyle(false, zoom, Laptop);
                var p = (int)(zoom * 100);
                Draw(folder, $"long-options-{p}", new OptionsDialog(new CadSession(), plain));
                Draw(folder, $"long-warn-savedunchecked-{p}", new WarnDialog(unchecked_, plain, null));
                Draw(folder, $"long-warn-change-{p}", new WarnDialog(one, plain, null));
            }
            Console.WriteLine($"CUT TOTAL {cutTotal}");
            foreach (var zoom in new[] { 1.5f, 2f })
            {
                var s = new DialogStyle(false, zoom, Laptop);
                var z = (int)(zoom * 100);
                Draw(folder, $"warn-notsaved-50-{z}", new WarnDialog(many, s, null));
                Draw(folder, $"warn-notsaved-{z}", new WarnDialog(notSaved, s, null));
                Draw(folder, $"reload-unsaved-50-{z}", new ReloadDialog(manyReload, s, null));
                Draw(folder, $"options-{z}", new OptionsDialog(new CadSession { SkipUnsafeSaves = false }, s));
                Draw(folder, $"state-colors-{z}", Legend(s));
                Draw(folder, $"properties-{z}", Properties(s));
                Draw(folder, $"properties-written-{z}", Written(s));
                CheckPreview.Draw(folder, $"{z}", s, Draw);
            }
        }

        // as after "Write": nothing left to write
        private static PropertyUpdateDialog Written(DialogStyle style)
        {
            var dialog = Properties(style);
            dialog.Shown += (_, _) =>
            {
                Find(dialog, "Write ")!.PerformClick();
                dialog.FinishNow();
            };
            return dialog;
        }

        private static Button? Find(Control control, string start) =>
            control is Button b && b.Text.StartsWith(start, StringComparison.Ordinal)
                ? b
                : control.Controls.Cast<Control>().Select(c => Find(c, start)).FirstOrDefault(found => found != null);

        private static ColorLegendDialog Legend(DialogStyle style)
        {
            var legend = new ColorLegendDialog(new[]
            {
                ("Checked out by me", Color.FromArgb(0x0A, 0x84, 0xD6)),
                ("Checked out by others", Color.FromArgb(0xE6, 0x9F, 0x00)),
                ("Outdated", Color.FromArgb(0xCC, 0x66, 0xA3)),
                ("Not in TeamCraft", Color.FromArgb(0xF0, 0xE4, 0x42)),
            }, style);
            legend.Set(0, 12, true);
            legend.Set(1, 3, true);
            legend.Set(2, 1, false);
            legend.Set(3, 128, true);
            return legend;
        }

        private static PropertyUpdateDialog Properties(DialogStyle style)
        {
            var plans = new[]
            {
                new PropertyPlan(Root + "bracket.ipt", null, new[]
                {
                    new PropertyRow(PropertyField.PartNumber, "bracket", "DEMO-000012", true),
                    new PropertyRow(PropertyField.Revision, "", "B", true),
                    new PropertyRow(PropertyField.Description, "Halter alt", "Motor mount, left", false),
                    new PropertyRow(PropertyField.Title, "", "Motor mount, left", true),
                }),
                new PropertyPlan(Root + "chassis.iam", "Checked out by Alex Example.", new[]
                {
                    new PropertyRow(PropertyField.Revision, "A", "C", true),
                }),
                new PropertyPlan(Root + "washer-family.ipt", "iPart: edit its table.", Array.Empty<PropertyRow>()),
                // enough rows for a scroll bar
                new PropertyPlan(Root + "axle.ipt", null, new[]
                {
                    new PropertyRow(PropertyField.PartNumber, "axle", "DEMO-000013", true),
                    new PropertyRow(PropertyField.Revision, "", "A", true),
                    new PropertyRow(PropertyField.Description, "", "Axle", true),
                    new PropertyRow(PropertyField.Title, "", "Axle", true),
                }),
                new PropertyPlan(Root + "hub.ipt", null, new[]
                {
                    new PropertyRow(PropertyField.PartNumber, "hub", "DEMO-000014", true),
                    new PropertyRow(PropertyField.Revision, "", "A", true),
                    new PropertyRow(PropertyField.Description, "", "Hub", true),
                    new PropertyRow(PropertyField.Title, "", "Hub", true),
                }),
            };
            var dialog = new PropertyUpdateDialog(true, _ => plans.Select(p => (Func<PropertyPlan?>)(() => p)).ToList(), (_, _) => null, style, null);
            dialog.FinishNow();
            return dialog;
        }

        private static WarnedFile File(string name, string reason, bool canCheckOut, bool byUser) => new WarnedFile(Root + name, reason, canCheckOut, byUser);

        private static Warning Warn(WarningKind kind, string title, string text, bool offerStart, params WarnedFile[] files) =>
            new Warning(kind, files, title, text, offerStart);

        private static int cutTotal;

        // a text that needs more room than its control has is cut; names that
        // end in an ellipsis on purpose (their tooltip has all of it) are not counted
        private static void FindCut(string name, Control control)
        {
            var wraps = control is Label { AutoEllipsis: false } || control is ButtonBase { } b && b is not CheckBox { AutoEllipsis: true };
            // the tabs of Check assembly draw themselves
            if (wraps && control.GetType().Name != "Tab" && control.Visible && control.Text.Length > 0)
            {
                var needed = control.GetPreferredSize(new Size(control.Width, 0));
                if (needed.Height > control.Height + 1 || (control is ButtonBase && needed.Width > control.Width + 1))
                {
                    cutTotal++;
                    Console.WriteLine($"CUT {name}: {control.GetType().Name} {control.Width}x{control.Height} needs {needed.Width}x{needed.Height}: {control.Text}");
                }
            }
            if (control is ScrollableControl { AutoScroll: true } s && s.AccessibleName == "Files")
            {
                Console.WriteLine($"LIST {name}: height {s.Height}, content {s.DisplayRectangle.Height}, scrollbar {s.VerticalScroll.Visible}, client width {s.ClientSize.Width} of {s.Width}");
            }
            foreach (Control child in control.Controls)
            {
                FindCut(name, child);
            }
        }

        private static void Draw(string folder, string name, Form form)
        {
            using (form)
            {
                form.StartPosition = FormStartPosition.Manual;
                form.Location = new Point(0, 0);
                // the session without a screen has a small one: do not clip to it
                var size = form.Size;
                form.MaximumSize = new Size(4000, 4000);
                form.Size = size;
                form.Show();
                Application.DoEvents();
                FindCut(name, form);
                using var bitmap = new Bitmap(form.Width, form.Height);
                form.DrawToBitmap(bitmap, new Rectangle(Point.Empty, form.Size));
                bitmap.Save(Path.Combine(folder, name + ".png"), ImageFormat.Png);
                Console.WriteLine($"{name}: {form.Width}x{form.Height}");
                form.Close();
            }
        }
    }
}
