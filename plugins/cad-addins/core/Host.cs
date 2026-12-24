// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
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

        /// <summary>
        /// What tells one content of a file from another without reading it:
        /// time of the last write and size. <c>null</c> when there is no such
        /// file or it cannot be asked. The read-only flag is not part of it.
        /// </summary>
        string? FileStamp(string path);

        /// <summary>Shows a warning and waits for the user's answer (a modal dialog).</summary>
        Answer Warn(Warning warning);

        /// <summary>
        /// The documents with unsaved changes among <paramref name="path"/> and
        /// everything it uses, in the order to save them (parts before the
        /// assembly that uses them).
        /// </summary>
        IReadOnlyList<string> Unsaved(string path);

        /// <summary>
        /// Every open document with unsaved changes that is the user's to save
        /// (no library parts), in the order to save them.
        /// </summary>
        IReadOnlyList<string> UnsavedAll();

        /// <summary>
        /// The names of the documents that <paramref name="path"/> uses and
        /// that were never saved: without a file they are not in
        /// <see cref="Unsaved"/>.
        /// </summary>
        IReadOnlyList<string> NeverSaved(string path);

        /// <summary>Saves each of these open documents by itself, without its dependents; <c>false</c> when one was not saved.</summary>
        bool SaveDocuments(IReadOnlyList<string> documents);

        /// <summary>
        /// The files of these open documents changed on disk (TeamCraft got a
        /// newer version): asks the user and loads them again.
        /// <c>false</c> when they stay as they are.
        /// </summary>
        bool Reload(IReadOnlyList<string> documents);

        /// <summary>The add-in's options as text (<see cref="Options"/>); <c>null</c> when none were kept.</summary>
        string? ReadOptions();

        /// <summary>Keeps the add-in's options.</summary>
        void WriteOptions(string json);

        /// <summary>
        /// The project file the CAD program works with now (Inventor's active
        /// <c>.ipj</c>); <c>null</c> when it has none or does not tell.
        /// </summary>
        string? ActiveProject { get; }

        /// <summary>The CAD program's main window, for the desktop app to bring to the front; 0 when there is none.</summary>
        long MainWindow { get; }

        /// <summary>
        /// Brings the CAD program to the front, with the question it waits for
        /// when one is open. Only after a click of the user in the desktop app,
        /// which allows this program to do it; never answers the question.
        /// </summary>
        void ToFront();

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
        /// <summary>Go on; closing the warning means the same.</summary>
        Continue,

        /// <summary>Ask TeamCraft to check files out (and save them afterwards, when they were not saved).</summary>
        CheckOut,

        /// <summary>Start the TeamCraft desktop app.</summary>
        StartDesktop,

        /// <summary>Save the ticked ones of <see cref="Warning.Unsaved"/> (<see cref="Answer.Paths"/>; <c>null</c>: all but <see cref="Warning.Unticked"/>).</summary>
        SaveOthers,
    }

    /// <summary>The user's answer to a <see cref="Warning"/>.</summary>
    public sealed class Answer
    {
        /// <summary>An answer; <paramref name="paths"/> are the files to check out (default: all the warning allows).</summary>
        public Answer(Choice choice, IReadOnlyList<string>? paths = null, bool mute = false)
        {
            Choice = choice;
            Paths = paths;
            Mute = mute;
        }

        /// <summary>The button.</summary>
        public Choice Choice { get; }

        /// <summary>The files to check out or to save; <c>null</c> for all the warning preselects.</summary>
        public IReadOnlyList<string>? Paths { get; }

        /// <summary>Do not show this again for these files while the CAD program is open.</summary>
        public bool Mute { get; }
    }

    /// <summary>What a warning is about.</summary>
    public enum WarningKind
    {
        /// <summary>The user started to change files that are not safe to change.</summary>
        Change,

        /// <summary>A save left files out.</summary>
        NotSaved,

        /// <summary>A save wrote files that are not checked out (the user turned the protection off).</summary>
        SavedAnyway,

        /// <summary>A save wrote files whose state nobody knows: TeamCraft is not running.</summary>
        SavedUnchecked,
    }

    /// <summary>A file a warning names.</summary>
    public sealed class WarnedFile
    {
        /// <summary>A file and why it is named.</summary>
        public WarnedFile(string path, string reason, bool canCheckOut, bool byUser)
        {
            Path = path;
            Reason = reason;
            CanCheckOut = canCheckOut;
            ByUser = byUser;
        }

        /// <summary>The file.</summary>
        public string Path { get; }

        /// <summary>The file name.</summary>
        public string Name => CadSession.FileName(Path);

        /// <summary>Why it is not safe to change, in words the user can act on.</summary>
        public string Reason { get; }

        /// <summary>A check-out would help.</summary>
        public bool CanCheckOut { get; }

        /// <summary>The user changed it (<c>false</c>: only the CAD program updated it by itself).</summary>
        public bool ByUser { get; }
    }

    /// <summary>One warning about one or several files, with the choices it offers.</summary>
    public sealed class Warning
    {
        /// <summary>A warning.</summary>
        public Warning(WarningKind kind, IReadOnlyList<WarnedFile> files, string title, string text, bool offerStart)
        {
            Kind = kind;
            Files = files;
            Title = title;
            Text = text;
            OfferStart = offerStart;
        }

        /// <summary>What it is about.</summary>
        public WarningKind Kind { get; }

        /// <summary>The files, the ones the user changed first.</summary>
        public IReadOnlyList<WarnedFile> Files { get; }

        /// <summary>What happened, in one line.</summary>
        public string Title { get; }

        /// <summary>What that means and what to do.</summary>
        public string Text { get; }

        /// <summary>Offer <see cref="Choice.CheckOut"/>.</summary>
        public bool OfferCheckOut => Files.Any(f => f.CanCheckOut);

        /// <summary>Changed files still unsaved after a save ended early that may be saved now; offer <see cref="Choice.SaveOthers"/> when there are any.</summary>
        public IReadOnlyList<string> Unsaved { get; set; } = Array.Empty<string>();

        /// <summary>Those of <see cref="Unsaved"/> not to tick beforehand, each with the reason.</summary>
        public IReadOnlyDictionary<string, string> Unticked { get; set; } = new Dictionary<string, string>();

        /// <summary>Offer <see cref="Choice.StartDesktop"/>.</summary>
        public bool OfferStart { get; }
    }

    /// <summary>The add-in's own options, kept per Windows user.</summary>
    public static class Options
    {
        /// <summary>The schema of the text.</summary>
        public const string Schema = "teamcraft.cad.options";

        /// <summary>A save leaves out files that are not checked out; on unless the text turns it off.</summary>
        public static bool SkipUnsafeSaves(string? json)
        {
            if (string.IsNullOrWhiteSpace(json) || json!.Length > 64 * 1024)
            {
                return true;
            }
            try
            {
                using var doc = JsonDocument.Parse(json);
                var root = doc.RootElement;
                return root.ValueKind != JsonValueKind.Object
                    || Json.Str(root, "schema") != Schema
                    || !root.TryGetProperty("skip_unsafe_saves", out var v)
                    || v.ValueKind != JsonValueKind.False;
            }
            catch (JsonException)
            {
                return true;
            }
        }

        /// <summary>The text to keep.</summary>
        public static string Write(bool skipUnsafeSaves) =>
            $"{{\"schema\":\"{Schema}\",\"version\":1,\"skip_unsafe_saves\":{(skipUnsafeSaves ? "true" : "false")}}}";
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
