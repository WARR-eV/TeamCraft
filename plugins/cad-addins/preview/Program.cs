// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Linq;
using System.Text.Json;
using System.Windows.Forms;
using TeamCraft.Cad;
using TeamCraft.Cad.Windows;

namespace TeamCraft.Cad.Windows
{
    /// <summary>Stands in for the add-in's error guard: a preview fails loudly.</summary>
    internal static class WindowsHost
    {
        public static void Guard(string what, Action action) => action();
    }
}

namespace TeamCraft.Cad.Preview
{
    /// <summary>Writes one PNG of the panel per state, theme and width. Every name and number is invented.</summary>
    internal static class Program
    {
        [STAThread]
        private static int Main(string[] args)
        {
            var folder = args.Length > 0 ? args[0] : "png";
            Directory.CreateDirectory(folder);
            // an error while painting ends the preview instead of opening a window
            Application.SetUnhandledExceptionMode(UnhandledExceptionMode.ThrowException);
            Application.EnableVisualStyles();
            // as inside Inventor, where nobody sets it: controls draw with GDI+
            // unless they say otherwise
            Application.SetCompatibleTextRenderingDefault(true);
            var states = Samples.All();
            var wanted = args.Skip(1).ToList();
            foreach (var (name, model) in states.Where(s => wanted.Count == 0 || wanted.Contains(s.Name)))
            {
                foreach (var dark in new[] { false, true })
                {
                    var theme = dark ? "dark" : "light";
                    Shot(folder, $"{name}-{theme}-wide", model, dark, 380, 720, 1);
                    Shot(folder, $"{name}-{theme}-narrow", model, dark, 230, 720, 1);
                }
            }
            if (wanted.Contains("wrap"))
            {
                Wrapping(folder, Samples.LongTexts());
            }
            var main = states.First(s => s.Name == "main").Model;
            Shot(folder, "main-light-150", main, false, 480, 960, 1.5f);
            Shot(folder, "main-dark-200", main, true, 640, 1280, 2);
            return 0;
        }

        // long texts must not be cut at any width of the dock window
        private static void Wrapping(string folder, PanelModel model)
        {
            foreach (var width in new[] { 200, 230, 260, 380 })
            {
                Shot(folder, $"wrap-{width}-100", model, true, width, 720, 1);
                Shot(folder, $"wrap-{width}-150", model, true, width, 960, 1.5f);
            }
            Sweep(model, 1);
            Sweep(model, 1.5f);
        }

        // every width of the dock window: a wrapped text is cut when the same
        // label, made taller, paints anything else
        private static void Sweep(PanelModel model, float scale)
        {
            using var form = new Form { FormBorderStyle = FormBorderStyle.None, StartPosition = FormStartPosition.Manual, Location = new Point(-4000, -4000), ShowInTaskbar = false };
            var panel = new StatusPanel(new Fixed(model)) { Dark = true };
            if (scale != 1)
            {
                panel.ScaleOverride = scale;
            }
            form.Controls.Add(panel);
            form.Show();
            var cut = new List<string>();
            for (var width = 180; width <= 440; width++)
            {
                panel.Size = new Size(width, 1200);
                panel.RefreshNow();
                Application.DoEvents();
                foreach (var label in Labels(panel).Where(l => l.AccessibleName is "State" or "Why" or "Answer of TeamCraft"
                    || l.Text.StartsWith("DEMO-AB Part", StringComparison.Ordinal)))
                {
                    if (label.Text.Length > 0 && Cut(label))
                    {
                        cut.Add($"{width}");
                    }
                }
            }
            Console.WriteLine($"wrap sweep {scale * 100:0} %: {cut.Count} cut texts at widths {string.Join(",", cut.Distinct().Take(40))}");
        }

        private static IEnumerable<Label> Labels(Control root) =>
            root.Controls.Cast<Control>().SelectMany(c => c is Label l ? new[] { l } : Labels(c));

        // a copy of the label: the panel would lay its own one out again at once
        private static bool Cut(Label label)
        {
            var size = label.Size;
            using var shown = Paint(label, size.Height);
            using var tall = Paint(label, size.Height + 200);
            var back = label.BackColor.ToArgb();
            for (var y = 0; y < tall.Height; y++)
            {
                for (var x = 0; x < size.Width; x++)
                {
                    var expected = y < size.Height ? shown.GetPixel(x, y).ToArgb() : back;
                    if (tall.GetPixel(x, y).ToArgb() != expected)
                    {
                        return true;
                    }
                }
            }
            return false;
        }

        private static Bitmap Paint(Label label, int height)
        {
            using var copy = new Label
            {
                AutoSize = false,
                UseMnemonic = false,
                AutoEllipsis = label.AutoEllipsis,
                UseCompatibleTextRendering = label.UseCompatibleTextRendering,
                Font = label.Font,
                Text = label.Text,
                BackColor = Color.FromArgb(label.BackColor.ToArgb()),
                ForeColor = label.ForeColor,
                Size = new Size(label.Width, height),
            };
            copy.CreateControl();
            var bitmap = new Bitmap(copy.Width, copy.Height);
            copy.DrawToBitmap(bitmap, new Rectangle(Point.Empty, copy.Size));
            return bitmap;
        }

        private static void Shot(string folder, string name, PanelModel model, bool dark, int width, int height, float scale)
        {
            using var form = new Form
            {
                FormBorderStyle = FormBorderStyle.None,
                StartPosition = FormStartPosition.Manual,
                Location = new Point(-4000, -4000),
                ShowInTaskbar = false,
                ClientSize = new Size(width, height),
            };
            var panel = new StatusPanel(new Fixed(model)) { Dark = dark };
            if (scale != 1)
            {
                panel.ScaleOverride = scale;
            }
            if (name.StartsWith("attention", StringComparison.Ordinal))
            {
                panel.OnlyAttention = true;
            }
            if (name.StartsWith("large-mine", StringComparison.Ordinal))
            {
                panel.OnlyMine = true;
            }
            form.Controls.Add(panel);
            form.Show();
            panel.Size = new Size(width, height);
            panel.RefreshNow();
            // the theme can change while Inventor runs: the fonts must survive it
            for (var turn = 0; turn < 2; turn++)
            {
                panel.Dark = !dark;
                Application.DoEvents();
                panel.Dark = dark;
                Application.DoEvents();
            }
            panel.RefreshNow();
            if (name.StartsWith("large-search", StringComparison.Ordinal))
            {
                panel.Find("kim bear");
                panel.RefreshNow();
            }
            if (name.StartsWith("large-none", StringComparison.Ordinal))
            {
                panel.OnlyMine = true;
                panel.Find("kim");
                panel.RefreshNow();
            }
            if (name.StartsWith("selected", StringComparison.Ordinal))
            {
                panel.Choose(4, 5, 7);
                panel.RefreshNow();
            }
            Application.DoEvents();
            using var bitmap = new Bitmap(panel.Width, panel.Height);
            panel.DrawToBitmap(bitmap, new Rectangle(Point.Empty, panel.Size));
            bitmap.Save(Path.Combine(folder, name + ".png"), ImageFormat.Png);
            Console.WriteLine($"{name}.png {panel.Width}x{panel.Height}");
            // the list's right-click menu, with a disabled item when there is one
            if (name.StartsWith("selected", StringComparison.Ordinal) && panel.Controls.OfType<PanelList>().First().ContextMenuStrip is ContextMenuStrip menu)
            {
                menu.Show(new Point(-3000, -3000));
                Application.DoEvents();
                using var shot = new Bitmap(menu.Width, menu.Height);
                menu.DrawToBitmap(shot, new Rectangle(Point.Empty, menu.Size));
                shot.Save(Path.Combine(folder, "menu-" + name + ".png"), ImageFormat.Png);
                menu.Close();
            }
        }

        private sealed class Fixed : IPanelSource
        {
            private readonly PanelModel model;

            public Fixed(PanelModel model) => this.model = model;

            public event Action? Changed
            {
                add { }
                remove { }
            }

            public PanelModel Snapshot() => model;

            public void Run(PanelCommand command, IReadOnlyList<string> paths)
            {
            }
        }
    }

    /// <summary>Invented documents and states.</summary>
    internal static class Samples
    {
        private const string Folder = @"C:\TeamCraft\Demo\";

        public static PanelModel LongTexts() => Model(
            new[] { Doc("DEMO-AB Assembly.iam", 101, "Demo assembly", "up_to_date", lifecycle: "released", why: "PRT-000101/A is released and cannot be changed – make a new revision in TeamCraft to change it.") },
            "DEMO-AB Assembly.iam",
            notice: "DEMO-AB Part 124635.ipt was not saved. PRT-000472/A is not checked out. Check it out before you change it – otherwise your changes cannot be checked in.");

        public static List<(string Name, PanelModel Model)> All()
        {
            var open = new List<PanelDoc>
            {
                Doc("Gripper.iam", 101, "Gripper assembly", "modified", lockMe: true),
                Doc("Base plate.ipt", 102, "Base plate", "outdated"),
                Doc("Finger left.ipt", 103, "Finger, left", "modified", checkOut: true, why: "Not checked out: your change cannot be checked in."),
                Doc("Finger right.ipt", 104, "Finger, right", "up_to_date", checkOut: true),
                Doc("Cover.ipt", 105, "Cover", "up_to_date", by: "Kim Example", why: "Kim Example has it checked out."),
                Doc("Bearing.ipt", 106, "Deep groove bearing", "up_to_date", lifecycle: "released", why: "Released files cannot be changed."),
                Doc("Spacer.ipt", 107, "Spacer sleeve with a rather long name", "outdated"),
                Unmanaged("Sketch test.ipt", "new"),
            };
            var unknown = open.Select(d => PanelDoc.From(d.Path, null, Buttons.None)).ToList();
            var many = Enumerable.Range(0, 600)
                .Select(i => Doc($"Part {i:000}.ipt", 1000 + i, "Plate", i % 7 == 0 ? "outdated" : "up_to_date", checkOut: true))
                .ToList();
            var names = new[] { "Plate", "Bolt", "Bearing", "Shaft", "Spacer", "Bracket" };
            var large = Enumerable.Range(0, 200)
                .Select(i => Doc($"{names[i % 6]} {i:000}.ipt", 2000 + i, names[i % 6], i % 23 == 0 ? "outdated" : "up_to_date",
                    lockMe: i % 9 == 1, by: i % 9 == 2 ? "Kim Example" : null, checkOut: i % 9 > 2))
                .ToList();
            var replaced = open.ToList();
            replaced[1] = Doc("Base plate.ipt", 102, "Base plate", "up_to_date", checkOut: true, oldInCad: true);
            replaced[6] = Doc("Spacer.ipt", 107, "Spacer sleeve with a rather long name", "up_to_date", checkOut: true, oldInCad: true);
            var down = Model(unknown, "Gripper.iam", PanelLink.NotRunning);
            down.LinkText = "TeamCraft is not running.";
            PanelModel Blocked(PanelLink link, string text)
            {
                var model = Model(unknown, "Gripper.iam", link);
                model.CanStart = false;
                model.LinkText = text;
                return model;
            }
            return new List<(string, PanelModel)>
            {
                ("main", Model(open, "Finger left.ipt")),
                ("attention", Model(open, "Gripper.iam", notice: "Asked TeamCraft to check out Finger left.ipt…")),
                ("free", Model(open, "Finger right.ipt")),
                ("other", Model(open, "Cover.ipt")),
                ("new", Model(open, "Sketch test.ipt")),
                ("outside", Model(new[] { Unmanaged("Downloaded part.ipt", "outside") }, "Downloaded part.ipt")),
                ("nodoc", Model(Array.Empty<PanelDoc>(), null)),
                ("notrunning", down),
                ("turnedoff", Blocked(PanelLink.NotRunning, CadSession.TurnedOffText)),
                ("refused", Blocked(PanelLink.Refused, "This TeamCraft speaks a newer protocol – update the TeamCraft add-in.")),
                ("elevated", Blocked(PanelLink.NotRunning, "Not connected to TeamCraft: This program runs as administrator, TeamCraft does not. Close it and start it normally – then the add-in connects.")),
                ("notsignedin", Model(Array.Empty<PanelDoc>(), null, PanelLink.NotSignedIn)),
                ("offline", Model(open, "Gripper.iam", PanelLink.ServerUnreachable)),
                ("reload", Model(replaced, "Base plate.ipt", within: "Gripper.iam")),
                ("selected", Model(open, "Finger right.ipt")),
                ("many", Model(many, "Part 001.ipt")),
                ("large", Model(large, "Bolt 001.ipt")),
                ("large-mine", Model(large, "Bolt 001.ipt")),
                ("large-search", Model(large, "Bolt 001.ipt")),
                ("large-none", Model(large, "Bolt 001.ipt")),
            };
        }

        private static PanelModel Model(IReadOnlyList<PanelDoc> docs, string? active, PanelLink link = PanelLink.Connected, string? notice = null, string? within = null)
        {
            var connected = link == PanelLink.Connected;
            return new PanelModel
            {
                Link = link,
                User = "Alex Example",
                CanStart = link == PanelLink.NotRunning,
                Notice = notice,
                ActivePath = active == null ? null : Folder + active,
                Documents = docs,
                Within = within == null ? null : Folder + within,
                ReloadCount = docs.Count(d => d.OldInCad),
                CanNewItem = connected,
                CanCheckInAll = connected,
                CanCheckOutMany = connected,
                OutdatedCount = connected ? docs.Count(d => d.Behind) : 0,
            };
        }

        private static PanelDoc Doc(string file, int number, string name, string state, bool lockMe = false, string? by = null, bool checkOut = false, string lifecycle = "in_work", string? why = null, bool oldInCad = false) =>
            From(new Dictionary<string, object?>
            {
                ["path"] = Folder + file,
                ["item"] = $"PRT-{number:000000}",
                ["revision"] = "A",
                ["name"] = name,
                ["lifecycle"] = lifecycle,
                ["file"] = state,
                ["lock"] = lockMe ? new { me = true, by = (string?)"Alex Example" } : by != null ? new { me = false, by = (string?)by } : null,
                ["edit"] = new { ok = lockMe || (why == null && !checkOut), why, check_out = checkOut },
            }, oldInCad);

        private static PanelDoc Unmanaged(string file, string kind) =>
            From(new Dictionary<string, object?> { ["path"] = Folder + file, ["unmanaged"] = kind });

        private static PanelDoc From(Dictionary<string, object?> json, bool oldInCad = false)
        {
            using var parsed = JsonDocument.Parse(JsonSerializer.Serialize(json));
            var s = DocState.From(parsed.RootElement)!;
            return PanelDoc.From(s.Path, s, s.Buttons, oldInCad: oldInCad);
        }
    }
}
