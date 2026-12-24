// SPDX-License-Identifier: MPL-2.0
// What the dialogs use of files the preview does not compile.
namespace TeamCraft.Cad
{
    /// <summary>Stands in for the session.</summary>
    public sealed class CadSession
    {
        public bool SkipUnsafeSaves { get; set; } = true;

        public static string FileName(string path) => path.Substring(path.LastIndexOf('\\') + 1);
    }

    // for the parts of Host.cs no dialog uses
    internal static class Protocol
    {
        public const int Version = 1;

        public const int MaxLine = 65536;

        public const int MaxBatch = 64;

        public static bool Usable(string path) => path.Length > 0;
    }

    internal static class Json
    {
        public static string? Str(System.Text.Json.JsonElement e, string name) => null;

        public static long? Int(System.Text.Json.JsonElement e, string name) => null;
    }
}

namespace TeamCraft.Cad.Windows
{
    internal static class Log
    {
        public static string Path => "C:\\Users\\sam\\AppData\\Local\\TeamCraft\\cad-addin.log";

        public static void Error(string what, System.Exception e) => System.Console.WriteLine($"{what}: {e}");
    }
}
