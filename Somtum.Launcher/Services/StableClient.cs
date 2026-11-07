using System;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Threading;
using System.Threading.Tasks;
using Microsoft.Win32;

namespace Somtum.Launcher.Services
{
    /// <summary>
    /// Modern osu!(stable), started the way Somtum Patcher starts it: pkms_injector.exe opens the player's
    /// own osu!.exe on somtum.fun with pkms attached, then loads the Relax/Autopilot
    /// patcher when asked to (--with-patcher). The launcher doesn't carry pkms: it uses the Somtum Patcher
    /// from the download list (pkms and its injector are inside it), so pkms updates without a new
    /// launcher. The injector finds somtum-patcher.exe next to itself for the patcher step.
    /// </summary>
    internal static class StableClient
    {
        private const string patcher_name = "somtum-patcher.exe";
        private const string injector_name = "pkms_injector.exe";
        private static readonly string[] native_files = { "pkms.dll", injector_name };

        private static string PatcherPath => Path.Combine(Paths.Stable, patcher_name);
        private static string InjectorPath => Path.Combine(Paths.Stable, injector_name);

        /// <summary>The player's osu!.exe: the one they picked, else the one osu!'s installer registered.</summary>
        public static string FindOsu(Settings settings)
        {
            if (!string.IsNullOrEmpty(settings.OsuPath) && File.Exists(settings.OsuPath))
                return settings.OsuPath;

            var registered = RegisteredOsuPath();
            if (registered != null && File.Exists(registered))
            {
                settings.OsuPath = registered;
                settings.Save();
                return registered;
            }
            return null;
        }

        /// <summary>osu!'s installer registers HKCR\osu!\shell\open\command as "&lt;path&gt;\osu!.exe" "%1".</summary>
        private static string RegisteredOsuPath()
        {
            try
            {
                using (var key = Registry.ClassesRoot.OpenSubKey(@"osu!\shell\open\command"))
                {
                    if (key?.GetValue(null) is string command && !string.IsNullOrWhiteSpace(command))
                    {
                        if (command[0] == '"')
                        {
                            var end = command.IndexOf('"', 1);
                            if (end > 1) return command.Substring(1, end - 1);
                        }
                        var space = command.IndexOf(' ');
                        return space > 0 ? command.Substring(0, space) : command;
                    }
                }
            }
            catch
            {
                // No access to the registry: the player can pick osu!.exe.
            }
            return null;
        }

        public static bool IsOsuRunning()
        {
            var running = Process.GetProcessesByName("osu!");
            foreach (var p in running) p.Dispose();
            return running.Length > 0;
        }

        public static bool NeedsUpdate(Manifest manifest, Settings settings) =>
            !File.Exists(PatcherPath) || !File.Exists(InjectorPath)
            || (manifest?.Patcher?.Version != null && manifest.Patcher.Version != settings.PatcherVersion);

        /// <summary>Downloads the Somtum Patcher from the list when it's new, and unpacks pkms and its injector.</summary>
        public static async Task PrepareAsync(Manifest manifest, Settings settings, IProgress<DownloadProgress> progress, CancellationToken token)
        {
            var patcher = manifest?.Patcher;
            if (patcher?.Url != null && (patcher.Version != settings.PatcherVersion || !File.Exists(PatcherPath)))
            {
                var download = Path.Combine(Paths.Downloads, patcher_name);
                Log.Info($"Downloading the Somtum Patcher {patcher.Version}: {patcher.Url}");
                await Http.DownloadAsync(patcher.Url, patcher.Size, download, progress, token).ConfigureAwait(false);
                Paths.Ensure(Paths.Stable);
                if (File.Exists(PatcherPath)) File.Delete(PatcherPath);
                File.Move(download, PatcherPath);
                Unpack();
                settings.PatcherVersion = patcher.Version;
                settings.Save();
            }
            else if (!File.Exists(PatcherPath))
            {
                throw new InvalidOperationException("Can't reach the update server to get what stable needs. Check your connection and try again.");
            }
            else if (!File.Exists(InjectorPath))
            {
                Unpack();
            }
        }

        /// <summary>
        /// pkms.dll and pkms_injector.exe are resources inside the patcher exe. Read in an AppDomain of their
        /// own that is unloaded afterwards: a process can hold only one copy of an assembly, so loading a newer
        /// patcher into the launcher's own domain fails ("already loaded from a different location") until restart.
        /// </summary>
        private static void Unpack()
        {
            var domain = AppDomain.CreateDomain("somtum-patcher-unpack", null, new AppDomainSetup { ApplicationBase = AppDomain.CurrentDomain.BaseDirectory });
            try
            {
                var unpacker = (ResourceUnpacker)domain.CreateInstanceAndUnwrap(typeof(ResourceUnpacker).Assembly.FullName, typeof(ResourceUnpacker).FullName);
                string missing = unpacker.Unpack(PatcherPath, native_files, Paths.Stable);
                if (missing != null)
                    throw new InvalidDataException("The downloaded Somtum Patcher is missing a part. Please try again later.");
            }
            finally
            {
                AppDomain.Unload(domain);
            }
        }

        /// <summary>Runs in the throwaway AppDomain: copies the named resources of an assembly file out to a folder.</summary>
        public sealed class ResourceUnpacker : MarshalByRefObject
        {
            /// <summary>Copies each resource to <paramref name="folder"/>; returns the first one missing, or null.</summary>
            public string Unpack(string assemblyPath, string[] names, string folder)
            {
                var assembly = Assembly.ReflectionOnlyLoad(File.ReadAllBytes(assemblyPath));
                foreach (var name in names)
                {
                    using (var stream = assembly.GetManifestResourceStream(name))
                    {
                        if (stream == null)
                            return name;
                        var path = Path.Combine(folder, name);
                        using (var file = new FileStream(path + ".tmp", FileMode.Create, FileAccess.Write, FileShare.None))
                            stream.CopyTo(file);
                        if (File.Exists(path)) File.Delete(path);
                        File.Move(path + ".tmp", path);
                    }
                }
                return null;
            }
        }

        [DllImport("kernel32.dll", CharSet = CharSet.Ansi, ExactSpelling = true, SetLastError = true)]
        private static extern IntPtr GetProcAddress(IntPtr hModule, string procName);
        [DllImport("kernel32.dll", CharSet = CharSet.Auto, SetLastError = true)]
        private static extern IntPtr GetModuleHandle(string lpModuleName);

        /// <summary>True under Wine. Native CreateRemoteThread → LoadLibraryW (pkms_injector's
        /// mechanism) deadlocks against osu!'s loader on Wine, so on Wine we route the launch
        /// through somtum-patcher.exe instead, which has a --launch-and-inject headless mode
        /// that HoLLy-injects the managed runtime (and the runtime LoadLibrary's pkms in-process).</summary>
        internal static bool IsWine()
        {
            try
            {
                var h = GetModuleHandle("ntdll.dll");
                return h != IntPtr.Zero && GetProcAddress(h, "wine_get_version") != IntPtr.Zero;
            }
            catch { return false; }
        }

        /// <summary>The Somtum Patcher's --launch mode is in 1.5.38 and later.</summary>
        internal static bool PatcherHasLaunch(string patcherVersion) =>
            Version.TryParse(patcherVersion ?? string.Empty, out var version) && version >= new Version(1, 5, 38);

        /// <summary>Starts osu! through the injector and waits until it has attached (it exits then).</summary>
        public static async Task LaunchAsync(string osuPath, bool withPatcher, Settings settings)
        {
            // osu!stable writes a `.require_update` marker next to osu!.exe when it decides the
            // install needs ppy's updater to run on the next launch — triggered by a corrupt file,
            // a changed file hash, or a stream switch (cuttingedge → stable). If we hand that
            // install to the patcher as-is, osu! downloads an unexpected update from ppy's CDN,
            // our in-folder patched state is clobbered, and the player may end up on a build we
            // don't support or without pkms.dll next to osu!.exe at all. Delete the marker before
            // we spawn anything so osu! stays on the build/files we prepared.
            try
            {
                var osuDir = Path.GetDirectoryName(osuPath);
                if (!string.IsNullOrEmpty(osuDir))
                {
                    var marker = Path.Combine(osuDir, ".require_update");
                    if (File.Exists(marker))
                        File.Delete(marker);
                }
            }
            catch
            {
                // Non-fatal: if the marker is locked (osu! currently open, antivirus) we press on;
                // osu!'s updater won't take exclusive action with the file still open anyway.
            }

            // Wine goes through somtum-patcher.exe --launch-and-inject instead of pkms_injector.exe.
            // On Windows a Patcher that has --launch starts the injector itself, after getting
            // this launch's token from the server; an older one is skipped for the injector.
            var useWinePath = IsWine();
            var throughPatcher = !useWinePath && PatcherHasLaunch(settings.PatcherVersion);
            var start = useWinePath
                ? new ProcessStartInfo(PatcherPath)
                {
                    Arguments = $"--launch-and-inject=\"{osuPath}\"" + (withPatcher ? " --with-patcher" : ""),
                    WorkingDirectory = Paths.Stable,
                    UseShellExecute = false,
                    CreateNoWindow = true,
                }
                : throughPatcher
                ? new ProcessStartInfo(PatcherPath)
                {
                    Arguments = $"--launch=\"{osuPath}\"" + (withPatcher ? " --with-patcher" : ""),
                    WorkingDirectory = Paths.Stable,
                    UseShellExecute = false,
                    CreateNoWindow = true,
                }
                : new ProcessStartInfo(InjectorPath)
            {
                Arguments = $"\"{osuPath}\"" + (withPatcher ? " --with-patcher" : ""),
                WorkingDirectory = Paths.Stable,
                UseShellExecute = false,
                CreateNoWindow = true,
            };

            // With "Record logs" on, pkms (in osu!) writes its log: osu! is started by the injector, and gets this.
            Log.PassTo(start, settings);
            Log.Info($"Starting stable{(withPatcher ? " with the patcher" : "")}{(useWinePath ? " (Wine: through the patcher)" : throughPatcher ? " (through the patcher)" : "")}{(settings.Logging ? " (recording logs)" : "")}: {osuPath}");

            int exitCode;
            using (var injector = Process.Start(start) ?? throw new LaunchFailedException())
            {
                var exited = await Task.Run(() => injector.WaitForExit((int)TimeSpan.FromMinutes(3).TotalMilliseconds)).ConfigureAwait(false);
                if (!exited) throw new LaunchFailedException();
                exitCode = injector.ExitCode;
            }

            // Never say which part refused: the player gets one plain message and our Discord. The code goes in the
            // launcher's log, for staff.
            Log.Info($"Stable's starter finished, exit code {exitCode}");
            if (exitCode != 0) throw new LaunchFailedException();
        }
    }

    internal sealed class LaunchFailedException : Exception
    {
        public LaunchFailedException()
            : base("Launch failed. Please try again, and if it keeps happening, ask on our Discord.")
        {
        }
    }
}
