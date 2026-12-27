// SPDX-License-Identifier: MPL-2.0
using System;
using System.Drawing;
using System.Runtime.InteropServices;
using TeamCraft.InventorAddIn;

internal static class IconCheck
{
    private static int failed;

    private static void Check(bool ok, string what)
    {
        if (!ok)
        {
            Console.WriteLine("error: " + what);
            failed++;
        }
    }

    private static int Main()
    {
        Check(IconPictures.Folder("DarkTheme") == "dark", "dark theme");
        Check(IconPictures.Folder("LightTheme") == "light", "light theme");
        Check(IconPictures.Folder(null) == "light", "no theme");
        Check(IconPictures.Size(16, 96) == 16 && IconPictures.Size(32, 96) == 32, "sizes at 100 %");
        Check(IconPictures.Size(16, 144) == 24 && IconPictures.Size(32, 144) == 48, "sizes at 150 %");
        Check(IconPictures.Size(32, 288) == 64, "largest size");
        Check(IconPictures.Picture("light", "action-none", 16) == null, "unknown name");

        var names = new[] { "check-out", "check-in", "get-latest", "get-all-outdated", "show", "new-item", "panel", "check-assembly", "show-states", "update-properties" };
        foreach (var folder in new[] { "light", "dark" })
        {
            foreach (var name in names)
            {
                foreach (var size in new[] { 16, 20, 24, 32, 48, 64 })
                {
                    using var bitmap = IconPictures.Load(folder, "action-" + name, size);
                    Check(bitmap != null && bitmap.Width == size, $"{folder} {name} {size}");
                }
            }
        }

        Check(((IPicture)IconPictures.Sliders("dark", 32)).Type == 3, "options icon");

        // the picture is an icon of the right size, and its corner stays transparent
        var picture = (IPicture)IconPictures.Picture("light", "action-check-out", 32)!;
        Check(picture.Type == 3, "picture type " + picture.Type);
        using (var icon = Icon.FromHandle(new IntPtr(picture.Handle)))
        using (var back = icon.ToBitmap())
        {
            Check(back.Width == 32, "picture width " + back.Width);
            Check(back.GetPixel(0, 0).A == 0, "corner not transparent");
            var drawn = false;
            for (var x = 0; x < back.Width; x++)
            {
                for (var y = 0; y < back.Height; y++)
                {
                    drawn |= back.GetPixel(x, y).A == 255;
                }
            }
            Check(drawn, "nothing drawn");
        }
        Marshal.ReleaseComObject(picture);
        Console.WriteLine(failed == 0 ? "icon check: ok" : $"icon check: {failed} failed");
        return failed == 0 ? 0 : 1;
    }

    // stdole's IPicture, the first members of its vtable
    [ComImport, Guid("7BF80980-BF32-101A-8BBB-00AA00300CAB"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IPicture
    {
        int Handle { get; }
        int Palette { get; }
        short Type { get; }
    }
}
