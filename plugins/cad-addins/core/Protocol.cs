// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.Encodings.Web;
using System.Text.Json;

namespace TeamCraft.Cad
{
    /// <summary>
    /// Protocol <c>teamcraft.cad</c> version 1 (plugins/cad-addins/protocol/README.md):
    /// newline-delimited JSON between an add-in and the TeamCraft desktop app,
    /// each line at most <see cref="MaxLine"/> bytes. This class writes the
    /// lines an add-in sends and reads the lines the desktop app sends.
    /// </summary>
    public static class Protocol
    {
        /// <summary>The protocol's name in <c>hello</c> and <c>welcome</c>.</summary>
        public const string Schema = "teamcraft.cad";

        /// <summary>The major version this add-in speaks.</summary>
        public const int Version = 1;

        /// <summary>Longest line either side sends (bytes, without the newline).</summary>
        public const int MaxLine = 16 * 1024;

        /// <summary>Paths per list of one <c>watch</c> message.</summary>
        public const int MaxBatch = 64;

        /// <summary>Longest path the desktop app takes (UTF-8 bytes).</summary>
        public const int MaxPath = 2048;

        /// <summary>What an add-in may ask the desktop app for: the first four with every desktop app, the others when its <c>welcome</c> names them.</summary>
        public static readonly IReadOnlyList<string> Actions = new[]
        {
            "check_out", "check_in", "get_latest", "show", "check_out_many", "check_in_all", "get_outdated", "new_item",
        };

        /// <summary>What an add-in reports.</summary>
        public static readonly IReadOnlyList<string> Events = new[] { "opened", "first_change", "saved", "saved_as", "renamed", "closed" };

        /// <summary>
        /// What this add-in can do for the desktop app beyond showing states,
        /// named in <c>hello</c>: <c>open</c> – open an assembly in a model
        /// state and a design view (<see cref="OpenRequest"/>). The desktop app
        /// asks only an add-in that names it. <c>place</c> – put a part or an
        /// assembly into the active assembly (<see cref="PlaceRequest"/>).
        /// </summary>
        public static readonly IReadOnlyList<string> Capabilities = new[] { "open", "place" };

        /// <summary>How a taken <c>place</c> ended: the user clicks the spot now, it sits at the origin, or nothing was placed.</summary>
        public static readonly IReadOnlyList<string> PlaceResults = new[] { "picking", "placed", "failed" };

        /// <summary>How an <c>open</c> ended: in the chosen model state and design view, without them, or not at all.</summary>
        public static readonly IReadOnlyList<string> OpenResults = new[] { "as_asked", "plain", "failed" };

        // Non-ASCII stays as it is (UTF-8), quotes, backslashes and control
        // characters are escaped – the desktop app reads both.
        private static readonly JsonWriterOptions WriterOptions = new JsonWriterOptions
        {
            Encoder = JavaScriptEncoder.UnsafeRelaxedJsonEscaping,
        };

        private static string Write(Action<Utf8JsonWriter> body)
        {
            using var buffer = new MemoryStream();
            using (var w = new Utf8JsonWriter(buffer, WriterOptions))
            {
                w.WriteStartObject();
                body(w);
                w.WriteEndObject();
            }
            return Encoding.UTF8.GetString(buffer.ToArray());
        }

        /// <summary>Whether the desktop app takes this path: not empty, at most <see cref="MaxPath"/> bytes, no control characters.</summary>
        public static bool Usable(string? path)
        {
            if (string.IsNullOrEmpty(path))
            {
                return false;
            }
            if (path!.Any(char.IsControl))
            {
                return false;
            }
            return Encoding.UTF8.GetByteCount(path) <= MaxPath;
        }

        /// <summary>The first line of a connection.</summary>
        public static string Hello(string cad, string cadVersion, string addinVersion) => Write(w =>
        {
            w.WriteString("t", "hello");
            w.WriteString("schema", Schema);
            w.WriteNumber("version", Version);
            w.WriteString("cad", cad);
            w.WriteString("cad_version", cadVersion);
            w.WriteString("addin_version", addinVersion);
            w.WritePropertyName("capabilities");
            WriteArray(w, Capabilities);
        });

        /// <summary>
        /// <c>watch</c> lines that add and remove these paths from the desktop
        /// app's watch list: at most <see cref="MaxBatch"/> paths per list and
        /// <see cref="MaxLine"/> bytes per line, so a large assembly becomes
        /// several lines. Paths the desktop app would refuse are left out.
        /// </summary>
        public static IReadOnlyList<string> Watch(IEnumerable<string> add, IEnumerable<string> remove)
        {
            const int overhead = 64; // {"t":"watch","add":[],"remove":[]} and some room
            var lines = new List<string>();
            var adds = new List<string>();
            var removes = new List<string>();
            var size = overhead;
            void Flush()
            {
                if (adds.Count == 0 && removes.Count == 0)
                {
                    return;
                }
                var a = adds.ToArray();
                var r = removes.ToArray();
                lines.Add(Write(w =>
                {
                    w.WriteString("t", "watch");
                    w.WritePropertyName("add");
                    WriteArray(w, a);
                    w.WritePropertyName("remove");
                    WriteArray(w, r);
                }));
                adds.Clear();
                removes.Clear();
                size = overhead;
            }
            void Take(string path, List<string> list)
            {
                if (!Usable(path))
                {
                    return;
                }
                var cost = EncodedLength(path) + 1;
                if (list.Count == MaxBatch || size + cost > MaxLine)
                {
                    Flush();
                }
                list.Add(path);
                size += cost;
            }
            foreach (var p in remove)
            {
                Take(p, removes);
            }
            foreach (var p in add)
            {
                Take(p, adds);
            }
            Flush();
            return lines;
        }

        private static void WriteArray(Utf8JsonWriter w, IEnumerable<string> items)
        {
            w.WriteStartArray();
            foreach (var item in items)
            {
                w.WriteStringValue(item);
            }
            w.WriteEndArray();
        }

        /// <summary>Bytes of <paramref name="text"/> as a JSON string, with its quotes.</summary>
        internal static int EncodedLength(string text) =>
            JsonEncodedText.Encode(text, JavaScriptEncoder.UnsafeRelaxedJsonEscaping).EncodedUtf8Bytes.Length + 2;

        /// <summary>Something happened to a document (<see cref="Events"/>); <paramref name="oldPath"/> for <c>saved_as</c> and <c>renamed</c>.</summary>
        public static string Event(string kind, string path, string? oldPath = null)
        {
            if (!Events.Contains(kind))
            {
                throw new ArgumentException($"unknown event {kind}", nameof(kind));
            }
            return Write(w =>
            {
                w.WriteString("t", "event");
                w.WriteString("kind", kind);
                w.WriteString("path", path);
                if (oldPath != null)
                {
                    w.WriteString("old_path", oldPath);
                }
            });
        }

        /// <summary>Asks the desktop app to act (<see cref="Actions"/>); the answer is an <c>intent_ack</c> with the same id.</summary>
        public static string Intent(long id, string action, string path)
        {
            if (!Actions.Contains(action) || action == "check_out_many")
            {
                throw new ArgumentException($"unknown action {action}", nameof(action));
            }
            return Write(w =>
            {
                w.WriteString("t", "intent");
                w.WriteNumber("id", id);
                w.WriteString("action", action);
                w.WriteString("path", path);
            });
        }

        /// <summary>
        /// The files of <c>check_out_many</c> requests, one list per request:
        /// at most <see cref="MaxBatch"/> paths and <see cref="MaxLine"/> bytes
        /// per line – a longer line would end the connection. Paths the desktop
        /// app would refuse are left out.
        /// </summary>
        public static IReadOnlyList<IReadOnlyList<string>> CheckOutBatches(IEnumerable<string> paths)
        {
            const int overhead = 128; // the line without its paths, and some room
            var batches = new List<IReadOnlyList<string>>();
            var batch = new List<string>();
            var size = 0;
            foreach (var p in paths.Where(p => Usable(p)))
            {
                var cost = EncodedLength(p) + 1;
                if (batch.Count == MaxBatch || (batch.Count > 0 && size + cost > MaxLine))
                {
                    batches.Add(batch);
                    batch = new List<string>();
                }
                if (batch.Count == 0)
                {
                    // the first one is named twice: as path and in paths
                    size = overhead + cost;
                }
                batch.Add(p);
                size += cost;
            }
            if (batch.Count > 0)
            {
                batches.Add(batch);
            }
            return batches;
        }

        /// <summary>Asks the desktop app to check out several files in one question (one of <see cref="CheckOutBatches"/>).</summary>
        public static string CheckOutMany(long id, IReadOnlyList<string> paths)
        {
            if (paths.Count == 0 || paths.Count > MaxBatch || !paths.All(p => Usable(p)))
            {
                throw new ArgumentException($"1 to {MaxBatch} usable paths", nameof(paths));
            }
            return Write(w =>
            {
                w.WriteString("t", "intent");
                w.WriteNumber("id", id);
                w.WriteString("action", "check_out_many");
                w.WriteString("path", paths[0]);
                w.WritePropertyName("paths");
                WriteArray(w, paths);
            });
        }

        /// <summary>
        /// The first answer to an <c>open</c>, before the CAD program loads the
        /// file: taken (<paramref name="text"/> may hold a remark for the
        /// user), or refused with the reason in <paramref name="text"/>.
        /// <paramref name="window"/> is the CAD program's main window, which
        /// the desktop app brings to the front (0: none). <paramref name="busy"/>:
        /// refused because the program is still opening an earlier file.
        /// </summary>
        public static string OpenAck(long id, bool ok, string text, long window, bool busy = false) => Write(w =>
        {
            w.WriteString("t", "open_ack");
            w.WriteNumber("id", id);
            w.WriteBoolean("ok", ok);
            w.WriteString("text", text);
            if (window != 0)
            {
                w.WriteNumber("window", window);
            }
            else
            {
                w.WriteNull("window");
            }
            if (busy)
            {
                w.WriteBoolean("busy", true);
            }
        });

        /// <summary>The second answer to a taken <c>open</c>, once the CAD program is done with the file (<see cref="OpenResults"/>).</summary>
        public static string OpenDone(long id, string result, string text)
        {
            if (!OpenResults.Contains(result))
            {
                throw new ArgumentException($"unknown result {result}", nameof(result));
            }
            return Write(w =>
            {
                w.WriteString("t", "open_done");
                w.WriteNumber("id", id);
                w.WriteString("result", result);
                w.WriteString("text", text);
            });
        }

        /// <summary>
        /// The assembly that is being edited now, <c>null</c> when none is.
        /// Sent only to a desktop app whose <c>welcome</c> names <c>place</c>.
        /// A path the desktop app would refuse counts as none.
        /// </summary>
        public static string Active(string? path) => Write(w =>
        {
            w.WriteString("t", "active");
            if (Usable(path))
            {
                w.WriteString("path", path);
            }
            else
            {
                w.WriteNull("path");
            }
        });

        /// <summary>The first answer to a <c>place</c>: taken, or refused with the reason in <paramref name="text"/>.</summary>
        public static string PlaceAck(long id, bool ok, string text, long window) => Write(w =>
        {
            w.WriteString("t", "place_ack");
            w.WriteNumber("id", id);
            w.WriteBoolean("ok", ok);
            w.WriteString("text", text);
            if (window != 0)
            {
                w.WriteNumber("window", window);
            }
            else
            {
                w.WriteNull("window");
            }
        });

        /// <summary>The second answer to a taken <c>place</c> (<see cref="PlaceResults"/>).</summary>
        public static string PlaceDone(long id, string result, string text)
        {
            if (!PlaceResults.Contains(result))
            {
                throw new ArgumentException($"unknown result {result}", nameof(result));
            }
            return Write(w =>
            {
                w.WriteString("t", "place_done");
                w.WriteNumber("id", id);
                w.WriteString("result", result);
                w.WriteString("text", text);
            });
        }

        /// <summary>Is the desktop app still there? It answers <c>pong</c>.</summary>
        public static string Ping() => Write(w => w.WriteString("t", "ping"));

        /// <summary>Reads a line of the desktop app. Never throws: what does not fit is <see cref="Invalid"/>.</summary>
        public static Incoming Parse(string line)
        {
            if (Encoding.UTF8.GetByteCount(line) > MaxLine)
            {
                return new Invalid("message too long");
            }
            try
            {
                using var doc = JsonDocument.Parse(line);
                var root = doc.RootElement;
                if (root.ValueKind != JsonValueKind.Object)
                {
                    return new Invalid("not a JSON object");
                }
                var t = Json.Str(root, "t");
                switch (t)
                {
                    case null:
                        return new Invalid("no message type");
                    case "welcome":
                        return new Welcome(
                            Json.Int(root, "version") ?? 0,
                            Json.Bool(root, "signed_in"),
                            Json.Str(root, "user"),
                            Json.Bool(root, "server_reachable"),
                            Json.Strings(root, "capabilities"));
                    case "state":
                        var state = DocState.From(root);
                        return state == null ? new Invalid("a state without a path") : new StateMessage(state);
                    case "intent_ack":
                        return new IntentAck(Json.Int(root, "id") ?? -1, Json.Bool(root, "ok"), Json.Str(root, "text") ?? "");
                    case "open":
                        return new OpenRequest(
                            Json.Int(root, "id") ?? -1,
                            Json.Str(root, "path") ?? "",
                            Json.Str(root, "folder") ?? "",
                            Json.Str(root, "project"),
                            Json.Str(root, "model_state"),
                            Json.Str(root, "design_view"));
                    case "place":
                        return new PlaceRequest(
                            Json.Int(root, "id") ?? -1,
                            Json.Str(root, "path") ?? "",
                            Json.Str(root, "folder") ?? "",
                            Json.Str(root, "into") ?? "");
                    case "error":
                        return new ErrorMessage(Json.Str(root, "text") ?? "", Json.Bool(root, "fatal"));
                    case "pong":
                        return new Pong();
                    default:
                        // a type of a newer desktop app
                        return new Other(t);
                }
            }
            catch (JsonException)
            {
                return new Invalid("not JSON");
            }
        }
    }

    /// <summary>A line of the desktop app, read.</summary>
    public abstract class Incoming
    {
    }

    /// <summary>The answer to <c>hello</c>: who is signed in, whether the server answers.</summary>
    public sealed class Welcome : Incoming
    {
        /// <summary>Reads a <c>welcome</c>.</summary>
        public Welcome(long version, bool signedIn, string? user, bool serverReachable, IReadOnlyList<string> capabilities)
        {
            Capabilities = capabilities;
            Version = version;
            SignedIn = signedIn;
            User = user;
            ServerReachable = serverReachable;
        }

        /// <summary>The desktop app's major version.</summary>
        public long Version { get; }

        /// <summary>Somebody is signed in to TeamCraft.</summary>
        public bool SignedIn { get; }

        /// <summary>Their display name (empty when the server did not answer).</summary>
        public string? User { get; }

        /// <summary>The TeamCraft server answers.</summary>
        public bool ServerReachable { get; }

        /// <summary>The actions the desktop app takes beyond the first four; empty for an older one.</summary>
        public IReadOnlyList<string> Capabilities { get; }
    }

    /// <summary>The TeamCraft state of one watched document.</summary>
    public sealed class StateMessage : Incoming
    {
        /// <summary>Wraps a state.</summary>
        public StateMessage(DocState state) => State = state;

        /// <summary>The state.</summary>
        public DocState State { get; }
    }

    /// <summary>The desktop app took (or refused) an intent; <see cref="Text"/> says what happens now.</summary>
    public sealed class IntentAck : Incoming
    {
        /// <summary>Reads an <c>intent_ack</c>.</summary>
        public IntentAck(long id, bool ok, string text)
        {
            Id = id;
            Ok = ok;
            Text = text;
        }

        /// <summary>The intent's id.</summary>
        public long Id { get; }

        /// <summary>Taken.</summary>
        public bool Ok { get; }

        /// <summary>What the add-in shows.</summary>
        public string Text { get; }
    }

    /// <summary>The desktop app refused a line; when <see cref="Fatal"/> it ends the connection.</summary>
    public sealed class ErrorMessage : Incoming
    {
        /// <summary>Reads an <c>error</c>.</summary>
        public ErrorMessage(string text, bool fatal)
        {
            Text = text;
            Fatal = fatal;
        }

        /// <summary>Why.</summary>
        public string Text { get; }

        /// <summary>The connection ends.</summary>
        public bool Fatal { get; }
    }

    /// <summary>The answer to <c>ping</c>.</summary>
    public sealed class Pong : Incoming
    {
    }

    /// <summary>A message type of a newer desktop app: ignored.</summary>
    public sealed class Other : Incoming
    {
        /// <summary>An unknown type.</summary>
        public Other(string type) => Type = type;

        /// <summary>Its <c>t</c>.</summary>
        public string Type { get; }
    }

    /// <summary>A line that is not a message.</summary>
    public sealed class Invalid : Incoming
    {
        /// <summary>A broken line.</summary>
        public Invalid(string reason) => Reason = reason;

        /// <summary>Why it is not one.</summary>
        public string Reason { get; }
    }

    /// <summary>Lenient readers of JSON fields: a missing or mistyped field is <c>null</c> / <c>false</c>.</summary>
    internal static class Json
    {
        public static string? Str(JsonElement e, string name) =>
            e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.String ? v.GetString() : null;

        public static bool Bool(JsonElement e, string name) =>
            e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.True;

        public static long? Int(JsonElement e, string name) =>
            e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.Number && v.TryGetInt64(out var n) ? n : (long?)null;

        public static IReadOnlyList<string> Strings(JsonElement e, string name) =>
            e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.Array
                ? v.EnumerateArray().Where(i => i.ValueKind == JsonValueKind.String).Select(i => i.GetString()!).ToList()
                : new List<string>();

        public static JsonElement? Obj(JsonElement e, string name) =>
            e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.Object ? v : (JsonElement?)null;
    }
}
