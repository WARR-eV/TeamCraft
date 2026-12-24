// SPDX-License-Identifier: MPL-2.0
using System;
using System.Runtime.InteropServices;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Windows.Forms;

namespace TeamCraft.Cad.Windows
{
    /// <summary>
    /// The Windows half of <see cref="ICadHost"/>: the user-interface thread
    /// (through a hidden control created on it), timers, the read-only flag,
    /// the warning dialog, <c>cad-link.json</c> and starting the desktop app.
    /// A CAD shell adds opening, saving and reloading documents.
    /// Create it on the CAD program's user-interface thread.
    /// </summary>
    public abstract class WindowsHost : ICadHost, IDisposable
    {
        private readonly Control marshal;

        /// <summary>Creates the hidden control on the calling (user-interface) thread.</summary>
        protected WindowsHost()
        {
            marshal = new Control();
            marshal.CreateControl();
            _ = marshal.Handle;
        }

        /// <summary>The CAD program's main window: the owner of dialogs.</summary>
        protected abstract IWin32Window? Owner { get; }

        /// <summary>Where the desktop app says where it is.</summary>
        public static string DesktopInfoPath =>
            Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "TeamCraft", "cad-link.json");

        /// <inheritdoc/>
        public void Post(Action action)
        {
            if (marshal.IsDisposed)
            {
                return;
            }
            try
            {
                marshal.BeginInvoke(new Action(() => Guard("posted work", action)));
            }
            catch (InvalidOperationException)
            {
                // the add-in is being unloaded
            }
        }

        /// <inheritdoc/>
        public IDisposable Schedule(TimeSpan delay, Action action)
        {
            var timer = new Timer { Interval = Math.Max(1, (int)Math.Min(int.MaxValue, delay.TotalMilliseconds)) };
            timer.Tick += (_, _) =>
            {
                timer.Stop();
                timer.Dispose();
                Guard("timer", action);
            };
            timer.Start();
            return new Cancel(() =>
            {
                timer.Stop();
                timer.Dispose();
            });
        }

        /// <inheritdoc/>
        public bool IsReadOnly(string path)
        {
            try
            {
                return File.Exists(path) && (File.GetAttributes(path) & FileAttributes.ReadOnly) != 0;
            }
            catch (Exception e) when (e is IOException || e is UnauthorizedAccessException || e is ArgumentException || e is NotSupportedException)
            {
                return false;
            }
        }

        /// <inheritdoc/>
        public string? FileStamp(string path)
        {
            try
            {
                var file = new FileInfo(path);
                return file.Exists ? $"{file.LastWriteTimeUtc.Ticks}:{file.Length}" : null;
            }
            catch (Exception e) when (e is IOException || e is UnauthorizedAccessException || e is ArgumentException || e is NotSupportedException)
            {
                return null;
            }
        }

        /// <inheritdoc/>
        public virtual Answer Warn(Warning warning) => WarnDialog.Ask(Owner, warning);

        /// <inheritdoc/>
        public abstract IReadOnlyList<string> Unsaved(string path);

        /// <inheritdoc/>
        public abstract IReadOnlyList<string> UnsavedAll();

        /// <inheritdoc/>
        public abstract IReadOnlyList<string> NeverSaved(string path);

        /// <inheritdoc/>
        public abstract bool SaveDocuments(IReadOnlyList<string> documents);

        /// <inheritdoc/>
        public abstract bool Reload(IReadOnlyList<string> documents);

        /// <summary>The add-in's options, per Windows user.</summary>
        public static string OptionsPath =>
            Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "TeamCraft", "cad-options.json");

        /// <inheritdoc/>
        public string? ReadOptions()
        {
            try
            {
                var file = new FileInfo(OptionsPath);
                return file.Exists && file.Length <= 64 * 1024 ? File.ReadAllText(file.FullName) : null;
            }
            catch (Exception e) when (e is IOException || e is UnauthorizedAccessException)
            {
                Log.Write($"options not read: {e.Message}");
                return null;
            }
        }

        /// <inheritdoc/>
        public void WriteOptions(string json)
        {
            // beside the file, then moved over it: never half a file
            var temp = OptionsPath + "." + Environment.ProcessId + ".tmp";
            try
            {
                Directory.CreateDirectory(Path.GetDirectoryName(OptionsPath)!);
                File.WriteAllText(temp, json);
                File.Move(temp, OptionsPath, true);
            }
            catch (Exception e) when (e is IOException || e is UnauthorizedAccessException)
            {
                Log.Write($"options not kept: {e.Message}");
                try
                {
                    File.Delete(temp);
                }
                catch (Exception d) when (d is IOException || d is UnauthorizedAccessException)
                {
                    Log.Write($"left over: {temp}: {d.Message}");
                }
            }
        }

        /// <inheritdoc/>
        public abstract string? ActiveProject { get; }

        /// <inheritdoc/>
        public long MainWindow => Owner?.Handle.ToInt64() ?? 0;

        /// <inheritdoc/>
        public void ToFront() => Guard("bring the window to the front", () =>
        {
            var window = Owner?.Handle ?? IntPtr.Zero;
            if (window == IntPtr.Zero)
            {
                return;
            }
            if (IsIconic(window))
            {
                ShowWindow(window, 9 /* SW_RESTORE */);
            }
            // a question in front of the main window, when there is one
            SetForegroundWindow(GetLastActivePopup(window));
        });

        [DllImport("user32.dll")]
        private static extern bool IsIconic(IntPtr window);

        [DllImport("user32.dll")]
        private static extern bool ShowWindow(IntPtr window, int command);

        [DllImport("user32.dll")]
        private static extern bool SetForegroundWindow(IntPtr window);

        [DllImport("user32.dll")]
        private static extern IntPtr GetLastActivePopup(IntPtr window);

        /// <inheritdoc/>
        public abstract bool OpenDocument(string path, string? modelState, string? designView);

        /// <inheritdoc/>
        public string? ReadDesktopInfo()
        {
            try
            {
                var file = new FileInfo(DesktopInfoPath);
                return file.Exists && file.Length <= 64 * 1024 ? File.ReadAllText(file.FullName) : null;
            }
            catch (Exception e) when (e is IOException || e is UnauthorizedAccessException)
            {
                return null;
            }
        }

        /// <inheritdoc/>
        public bool StartDesktop(string exe)
        {
            try
            {
                if (!File.Exists(exe) || !string.Equals(Path.GetExtension(exe), ".exe", StringComparison.OrdinalIgnoreCase))
                {
                    Log.Write($"not started: {exe} is not a program");
                    return false;
                }
                using var started = Process.Start(new ProcessStartInfo(exe)
                {
                    UseShellExecute = false,
                    // a debug build of the desktop app is a console program:
                    // no console window next to it (the release build has none)
                    CreateNoWindow = true,
                    WorkingDirectory = Path.GetDirectoryName(exe) ?? "",
                });
                return started != null;
            }
            catch (Exception e) when (e is System.ComponentModel.Win32Exception || e is IOException || e is InvalidOperationException)
            {
                Log.Write($"not started: {e.Message}");
                return false;
            }
        }

        /// <summary>Runs <paramref name="action"/>; an exception is logged, never thrown into the CAD program.</summary>
        public static void Guard(string what, Action action)
        {
            try
            {
                action();
            }
#pragma warning disable CA1031 // nothing may escape into the CAD program's message loop
            catch (Exception e)
            {
                Log.Error(what, e);
            }
#pragma warning restore CA1031
        }

        /// <summary>Ends the hidden control.</summary>
        public void Dispose()
        {
            Dispose(true);
            GC.SuppressFinalize(this);
        }

        /// <summary>Ends the hidden control.</summary>
        protected virtual void Dispose(bool disposing)
        {
            if (disposing)
            {
                marshal.Dispose();
            }
        }

        private sealed class Cancel : IDisposable
        {
            private Action? action;

            public Cancel(Action action) => this.action = action;

            public void Dispose()
            {
                action?.Invoke();
                action = null;
            }
        }
    }

    /// <summary>The add-in's log: <c>%LOCALAPPDATA%\TeamCraft\cad-addin.log</c> (at most 1 MiB, then one old copy).</summary>
    public static class Log
    {
        private static readonly object Gate = new object();

        /// <summary>The log file.</summary>
        public static string Path =>
            System.IO.Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "TeamCraft", "cad-addin.log");

        /// <summary>One line.</summary>
        public static void Write(string text)
        {
            // one line cannot outgrow the file
            if (text.Length > 8 * 1024)
            {
                text = text.Substring(0, 8 * 1024) + " …";
            }
            lock (Gate)
            {
                try
                {
                    var file = new FileInfo(Path);
                    Directory.CreateDirectory(file.DirectoryName!);
                    if (file.Exists && file.Length > 1024 * 1024)
                    {
                        File.Copy(file.FullName, file.FullName + ".old", true);
                        File.Delete(file.FullName);
                    }
                    File.AppendAllText(file.FullName, $"{DateTime.Now:yyyy-MM-dd HH:mm:ss} {text}{Environment.NewLine}");
                }
                catch (Exception e) when (e is IOException || e is UnauthorizedAccessException)
                {
                    Trace.WriteLine(text);
                }
            }
        }

        /// <summary>An exception the add-in caught.</summary>
        public static void Error(string what, Exception e) => Write($"{what}: {e.GetType().Name}: {e.Message}{Environment.NewLine}{e.StackTrace}");
    }
}
