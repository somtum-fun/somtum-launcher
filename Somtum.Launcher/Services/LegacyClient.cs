using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Management;
using System.Threading;
using System.Threading.Tasks;

namespace Somtum.Launcher.Services
{
    /// <summary>
    /// The patched 2008-2015 builds. Each one is a folder in %LocalAppData%\somtum\legacy\&lt;build&gt;,
    /// downloaded the first time it's played. They connect to somtum.fun and load their pkms by
    /// themselves, so launching is just starting their osu!.exe. Songs, scores and settings are kept in
    /// that folder by the game, so an update extracts over it instead of replacing it.
    /// </summary>
    internal static class LegacyClient
    {
        private static string ExePath(string build) => Path.Combine(Paths.LegacyBuild(build), "osu!.exe");

        public static bool IsInstalled(string build) => File.Exists(ExePath(build));

        /// <summary>Installed from an older download than the list's (the build was patched again).</summary>
        public static bool IsOutdated(LegacyBuild entry, Settings settings) =>
            IsInstalled(entry.Build)
            && settings.LegacyInstalled.TryGetValue(entry.Build, out var url)
            && !string.Equals(url, entry.Url, StringComparison.Ordinal);

        public static async Task InstallAsync(LegacyBuild entry, Settings settings, IProgress<DownloadProgress> download, IProgress<double> extract, CancellationToken token)
        {
            var zip = Path.Combine(Paths.Downloads, entry.Build + ".zip");
            Log.Info($"Downloading legacy {entry.Build}: {entry.Url}");
            await Http.DownloadAsync(entry.Url, entry.Size, zip, download, token).ConfigureAwait(false);
            try
            {
                await Task.Run(() => Zip.ExtractOver(zip, Paths.LegacyBuild(entry.Build), extract), token).ConfigureAwait(false);
            }
            finally
            {
                LazerClient.TryDelete(zip);
            }

            if (!IsInstalled(entry.Build))
                throw new IOException("The download didn't have osu!.exe in it.");

            Log.Info($"Installed legacy {entry.Build}");
            settings.LegacyInstalled[entry.Build] = entry.Url;
            settings.Save();
        }

        /// <summary>
        /// Whether this build's osu!.exe is running. Through WMI: the old builds are 32-bit, and
        /// Process.MainModule can't always read a 32-bit process's path.
        /// </summary>
        public static bool IsRunning(string build)
        {
            var exe = Path.GetFullPath(ExePath(build));
            try
            {
                using (var searcher = new ManagementObjectSearcher("SELECT ExecutablePath FROM Win32_Process WHERE Name = 'osu!.exe'"))
                using (var results = searcher.Get())
                {
                    foreach (ManagementObject process in results)
                    {
                        using (process)
                        {
                            if (string.Equals(process["ExecutablePath"] as string, exe, StringComparison.OrdinalIgnoreCase))
                                return true;
                        }
                    }
                }
            }
            catch
            {
                // WMI unavailable: the update itself copes with a file in use (Zip.ExtractOver).
            }
            return false;
        }

        public static void Launch(string build, Settings settings)
        {
            var exe = ExePath(build);
            var start = new ProcessStartInfo(exe) { WorkingDirectory = Path.GetDirectoryName(exe), UseShellExecute = false };
            Log.PassTo(start, settings);
            Log.Info($"Starting legacy {build}{(settings.Logging ? " (recording logs)" : "")}: {exe}");
            Log.WatchExit(Process.Start(start), build);
        }

        public static void OpenFolder(string build) =>
            Process.Start(new ProcessStartInfo("explorer.exe", $"\"{Paths.LegacyBuild(build)}\"") { UseShellExecute = true });

        /// <summary>Builds installed but no longer in the list (shown so they can still be played).</summary>
        public static string[] InstalledBuilds() =>
            Directory.Exists(Paths.Legacy)
                ? Directory.GetDirectories(Paths.Legacy).Select(Path.GetFileName).Where(IsInstalled).ToArray()
                : new string[0];
    }
}
