// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Concurrent;
using System.IO;
using System.IO.Pipes;
using System.Runtime.InteropServices;
using System.Security.AccessControl;
using System.Security.Principal;
using System.Text;
using System.Threading;

namespace TeamCraft.Cad.Windows
{
    /// <summary>
    /// The channel to the desktop app on Windows: the named pipe
    /// <c>\\.\pipe\teamcraft-cad-&lt;user SID&gt;</c> (desktop/src/cadlink.rs).
    /// A pipe that does not belong to this user is refused – somebody else
    /// may have taken the name first. One background thread reads, one
    /// writes; the callbacks come on those threads.
    /// </summary>
    public sealed class PipeTransport : ICadTransport
    {
        /// <summary>The name without the SID.</summary>
        public const string Prefix = "teamcraft-cad-";

        /// <summary>Why the add-in does not connect while the CAD program runs as administrator.</summary>
        public const string ElevatedText =
            "This program runs as administrator, TeamCraft does not. Close it and start it normally – then the add-in connects.";

        private readonly object gate = new object();
        private readonly int connectTimeoutMs;
        private NamedPipeClientStream? pipe;
        private BlockingCollection<string>? outbox;
        private uint serverPid;
        // counts Close(): an attempt that started before it must not connect
        private int closes;

        /// <summary>A transport; one connection at a time.</summary>
        public PipeTransport(int connectTimeoutMs = 1000) => this.connectTimeoutMs = connectTimeoutMs;

        /// <summary>The pipe's name (without <c>\\.\pipe\</c>) for a user.</summary>
        public static string PipeName(SecurityIdentifier user) => Prefix + user.Value;

        /// <inheritdoc/>
        public void Open(ICadLink link)
        {
            int attempt;
            lock (gate)
            {
                attempt = closes;
            }
            var thread = new Thread(() => Run(link, attempt))
            {
                IsBackground = true,
                Name = "TeamCraft CAD link",
            };
            thread.Start();
        }

        private void Run(ICadLink link, int attempt)
        {
            NamedPipeClientStream? p = null;
            BlockingCollection<string>? queue = null;
            string? why = null;
            var elevated = false;
            try
            {
                using var me = WindowsIdentity.GetCurrent();
                var user = me.User ?? throw new InvalidOperationException("Windows did not tell who you are.");
                // run as administrator, Windows takes the administrators for
                // this program's user: CurrentUserOnly then refuses the pipe
                elevated = me.Owner is { } owner && !user.Equals(owner);
                // CurrentUserOnly: .NET also refuses a server of another user
                p = new NamedPipeClientStream(".", PipeName(user), PipeDirection.InOut, PipeOptions.Asynchronous | PipeOptions.CurrentUserOnly);
                try
                {
                    p.Connect(connectTimeoutMs);
                }
                catch (TimeoutException)
                {
                    // nobody serves the pipe: the desktop app is not running
                    p.Dispose();
                    link.Closed(null);
                    return;
                }
                CheckOwner(p, user);
                uint pid = 0;
                GetNamedPipeServerProcessId(p.SafePipeHandle.DangerousGetHandle(), out pid);
                queue = new BlockingCollection<string>(new ConcurrentQueue<string>(), 4096);
                lock (gate)
                {
                    // Close() came while connecting, when there was no pipe
                    // to end yet: end this one here
                    if (attempt == closes)
                    {
                        pipe = p;
                        outbox = queue;
                        serverPid = pid;
                    }
                }
                if (!ReferenceEquals(pipe, p))
                {
                    p.Dispose();
                    link.Closed(null);
                    return;
                }
                var writer = new Thread(() => Write(p, queue))
                {
                    IsBackground = true,
                    Name = "TeamCraft CAD link writer",
                };
                writer.Start();
                link.Opened();
                var reader = new LineReader(p);
                while (reader.ReadLine() is string line)
                {
                    if (line.Trim().Length > 0)
                    {
                        link.Received(line);
                    }
                }
            }
            catch (Exception e) when (e is UnauthorizedAccessException || e is InvalidDataException)
            {
                // not this user's pipe, or a line too long
                why = elevated && e is UnauthorizedAccessException ? ElevatedText : e.Message;
            }
            catch (Exception e) when (e is IOException || e is ObjectDisposedException || e is InvalidOperationException)
            {
                // the desktop app went away (or the connection was closed here)
                why = null;
            }
#pragma warning disable CA1031 // a background thread must never take Inventor down
            catch (Exception e)
            {
                why = e.Message;
            }
#pragma warning restore CA1031
            finally
            {
                lock (gate)
                {
                    if (ReferenceEquals(pipe, p))
                    {
                        pipe = null;
                        outbox = null;
                        serverPid = 0;
                    }
                }
                queue?.CompleteAdding();
                p?.Dispose();
            }
            link.Closed(why);
        }

        /// <summary>The pipe must belong to this user: the desktop app sets the owner to the user's SID.</summary>
        private static void CheckOwner(NamedPipeClientStream p, SecurityIdentifier user)
        {
            var owner = p.GetAccessControl().GetOwner(typeof(SecurityIdentifier)) as SecurityIdentifier;
            if (owner == null || !owner.Equals(user))
            {
                throw new UnauthorizedAccessException(
                    "The TeamCraft channel on this computer does not belong to you – the add-in did not connect.");
            }
        }

        private static void Write(NamedPipeClientStream p, BlockingCollection<string> queue)
        {
            try
            {
                foreach (var line in queue.GetConsumingEnumerable())
                {
                    var bytes = Encoding.UTF8.GetBytes(line + "\n");
                    p.Write(bytes, 0, bytes.Length);
                    p.Flush();
                }
            }
#pragma warning disable CA1031 // a background thread must never take Inventor down
            catch (Exception)
            {
                // the reader notices too and reports the end
                try
                {
                    p.Dispose();
                }
                catch (Exception)
                {
                }
            }
#pragma warning restore CA1031
        }

        /// <inheritdoc/>
        public bool Send(string line)
        {
            lock (gate)
            {
                if (outbox == null || outbox.IsAddingCompleted)
                {
                    return false;
                }
                try
                {
                    return outbox.TryAdd(line);
                }
                catch (InvalidOperationException)
                {
                    return false;
                }
            }
        }

        /// <inheritdoc/>
        public void Close()
        {
            NamedPipeClientStream? p;
            lock (gate)
            {
                closes++;
                p = pipe;
                outbox?.CompleteAdding();
                pipe = null;
                outbox = null;
            }
            try
            {
                p?.Dispose();
            }
            catch (IOException)
            {
            }
        }

        /// <inheritdoc/>
        public void BeforeIntent()
        {
            uint pid;
            lock (gate)
            {
                pid = serverPid;
            }
            if (pid != 0)
            {
                // the desktop app may bring its window to the front once
                AllowSetForegroundWindow(pid);
            }
        }

        [DllImport("kernel32.dll", SetLastError = true)]
        [return: MarshalAs(UnmanagedType.Bool)]
        private static extern bool GetNamedPipeServerProcessId(IntPtr pipe, out uint serverProcessId);

        [DllImport("user32.dll", SetLastError = true)]
        [return: MarshalAs(UnmanagedType.Bool)]
        private static extern bool AllowSetForegroundWindow(uint processId);
    }
}
