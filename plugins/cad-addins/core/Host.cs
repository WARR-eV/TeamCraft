// SPDX-License-Identifier: MPL-2.0
using System;
using System.IO;
using System.Text;
using System.Text.Json;

namespace TeamCraft.Cad
{
    /// <summary>
    /// What <see cref="CadSession"/> needs from the CAD program and its
    /// window system. A shell implements it for one program (Inventor); the
    /// tests use a fake.
    /// </summary>
    public interface ICadHost
    {
        /// <summary>Runs <paramref name="action"/> soon on the CAD program's user-interface thread (from any thread).</summary>
        void Post(Action action);

        /// <summary>Runs <paramref name="action"/> once after <paramref name="delay"/> on the user-interface thread; dispose to cancel.</summary>
        IDisposable Schedule(TimeSpan delay, Action action);

        /// <summary>The file at <paramref name="path"/> exists and is read-only.</summary>
        bool IsReadOnly(string path);

        /// <summary>Shows a warning and waits for the user's choice (a modal dialog).</summary>
        Choice Warn(Warning warning);

        /// <summary>Saves the open document (and its changed dependents); <c>false</c> when it was not saved.</summary>
        bool SaveDocument(string path);

        /// <summary>The file of an open document changed on disk (Get latest): offer to load it again.</summary>
        void OfferReload(string path);

        /// <summary>
        /// The project file the CAD program works with now (Inventor's active
        /// <c>.ipj</c>); <c>null</c> when it has none or does not tell.
        /// </summary>
        string? ActiveProject { get; }

        /// <summary>The CAD program's main window, for the desktop app to bring to the front; 0 when there is none.</summary>
        long MainWindow { get; }

        /// <summary>
        /// Opens a file and makes it the active document: in
        /// <paramref name="modelState"/> and <paramref name="designView"/>,
        /// <c>null</c> for what the CAD program chooses itself. Returns when it
        /// is loaded; <c>false</c> when the CAD program did not open it.
        /// </summary>
        bool OpenDocument(string path, string? modelState, string? designView);

        /// <summary>The text of <c>cad-link.json</c>, where the desktop app writes its program path; <c>null</c> when it is not there.</summary>
        string? ReadDesktopInfo();

        /// <summary>Starts the desktop app; <c>false</c> when it could not be started.</summary>
        bool StartDesktop(string exe);
    }

    /// <summary>
    /// The channel to the desktop app (a named pipe, a Unix socket, a fake).
    /// The callbacks of <see cref="ICadLink"/> come on any thread.
    /// </summary>
    public interface ICadTransport
    {
        /// <summary>Starts connecting. Then <see cref="ICadLink.Opened"/> and lines, or <see cref="ICadLink.Closed"/> – which always ends an attempt.</summary>
        void Open(ICadLink link);

        /// <summary>Queues a line (without the newline); <c>false</c> when not connected.</summary>
        bool Send(string line);

        /// <summary>Ends the connection.</summary>
        void Close();

        /// <summary>Just before an intent goes out: lets the desktop app bring its window to the front.</summary>
        void BeforeIntent();
    }

    /// <summary>What a transport reports, on any thread.</summary>
    public interface ICadLink
    {
        /// <summary>Connected.</summary>
        void Opened();

        /// <summary>A line of the desktop app (without the newline).</summary>
        void Received(string line);

        /// <summary>Not connected, or no longer: <paramref name="why"/> is <c>null</c> when the desktop app is simply not there.</summary>
        void Closed(string? why);
    }

    /// <summary>What the user chose in a warning.</summary>
    public enum Choice
    {
        /// <summary>Go on (change anyway, save anyway).</summary>
        Continue,

        /// <summary>Stop (do not save).</summary>
        Cancel,

        /// <summary>Ask TeamCraft to check the file out.</summary>
        CheckOut,

        /// <summary>Start the TeamCraft desktop app.</summary>
        StartDesktop,
    }

    /// <summary>When the warning comes.</summary>
    public enum WarningKind
    {
        /// <summary>The user started to change the document.</summary>
        Change,

        /// <summary>The document is about to be saved.</summary>
        Save,
    }

    /// <summary>A warning the add-in shows, with the choices it offers.</summary>
    public sealed class Warning
    {
        /// <summary>A warning.</summary>
        public Warning(WarningKind kind, string path, string text, bool offerCheckOut, bool offerStart)
        {
            Kind = kind;
            Path = path;
            Text = text;
            OfferCheckOut = offerCheckOut;
            OfferStart = offerStart;
        }

        /// <summary>Change or save.</summary>
        public WarningKind Kind { get; }

        /// <summary>The document.</summary>
        public string Path { get; }

        /// <summary>The file name.</summary>
        public string Name => CadSession.FileName(Path);

        /// <summary>The title of the dialog.</summary>
        public string Title => Kind == WarningKind.Save ? $"Save {Name}?" : $"{Name} is not checked out";

        /// <summary>What is wrong, in words the user can act on.</summary>
        public string Text { get; }

        /// <summary>Offer <see cref="Choice.CheckOut"/>.</summary>
        public bool OfferCheckOut { get; }

        /// <summary>Offer <see cref="Choice.StartDesktop"/>.</summary>
        public bool OfferStart { get; }
    }

    /// <summary><c>cad-link.json</c>: where the desktop app is, so an add-in can start it. No secret.</summary>
    public static class LaunchInfo
    {
        /// <summary>The file's schema.</summary>
        public const string Schema = "teamcraft.cad.desktop";

        /// <summary>The program path in <paramref name="json"/>, or <c>null</c> when the file is not one or names no absolute program.</summary>
        public static string? Exe(string? json) => Read<string?>(json, null, root =>
        {
            var exe = Json.Str(root, "exe");
            return string.IsNullOrEmpty(exe) || !System.IO.Path.IsPathRooted(exe) || !Protocol.Usable(exe) ? null : exe;
        });

        /// <summary>
        /// <c>true</c> when the desktop app that wrote <paramref name="json"/>
        /// serves no add-ins: its organization turned them off (policy
        /// <c>CadAddins</c> = 0, field <c>cad_addins</c> <c>false</c>). A
        /// missing field (an older desktop app) or a file that is not one
        /// counts as on.
        /// </summary>
        public static bool TurnedOff(string? json) =>
            Read(json, false, root => root.TryGetProperty("cad_addins", out var v) && v.ValueKind == JsonValueKind.False);

        // the file's root object when it is a cad-link.json of this version, else none
        private static T Read<T>(string? json, T none, Func<JsonElement, T> take)
        {
            if (string.IsNullOrWhiteSpace(json) || json!.Length > 64 * 1024)
            {
                return none;
            }
            try
            {
                using var doc = JsonDocument.Parse(json);
                var root = doc.RootElement;
                if (root.ValueKind != JsonValueKind.Object
                    || Json.Str(root, "schema") != Schema
                    || Json.Int(root, "version") != Protocol.Version)
                {
                    return none;
                }
                return take(root);
            }
            catch (JsonException)
            {
                return none;
            }
        }
    }

    /// <summary>Reads newline-delimited lines of at most <see cref="Protocol.MaxLine"/> bytes from a stream (a transport's reader).</summary>
    public sealed class LineReader
    {
        private readonly Stream stream;
        private readonly byte[] buffer = new byte[4096];
        private int start;
        private int end;

        /// <summary>Reads from <paramref name="stream"/>.</summary>
        public LineReader(Stream stream) => this.stream = stream;

        /// <summary>The next line without its <c>\n</c> or <c>\r\n</c>; <c>null</c> at the end of the stream.</summary>
        /// <exception cref="InvalidDataException">A line is longer than <see cref="Protocol.MaxLine"/> bytes or not UTF-8.</exception>
        public string? ReadLine()
        {
            using var line = new MemoryStream();
            while (true)
            {
                if (start == end)
                {
                    start = 0;
                    end = stream.Read(buffer, 0, buffer.Length);
                    if (end <= 0)
                    {
                        end = 0;
                        // a last line without newline still counts
                        return line.Length == 0 ? null : Decode(line);
                    }
                }
                var nl = Array.IndexOf(buffer, (byte)'\n', start, end - start);
                var stop = nl < 0 ? end : nl;
                line.Write(buffer, start, stop - start);
                if (line.Length > Protocol.MaxLine + 1)
                {
                    throw new InvalidDataException("message too long");
                }
                start = nl < 0 ? end : nl + 1;
                if (nl >= 0)
                {
                    return Decode(line);
                }
            }
        }

        private static string Decode(MemoryStream line)
        {
            var bytes = line.ToArray();
            var n = bytes.Length;
            if (n > 0 && bytes[n - 1] == (byte)'\r')
            {
                n--;
            }
            if (n > Protocol.MaxLine)
            {
                throw new InvalidDataException("message too long");
            }
            try
            {
                return new UTF8Encoding(false, true).GetString(bytes, 0, n);
            }
            catch (DecoderFallbackException)
            {
                throw new InvalidDataException("not UTF-8");
            }
        }
    }
}
