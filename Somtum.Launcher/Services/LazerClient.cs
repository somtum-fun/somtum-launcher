using System;
using System.Diagnostics;
using System.IO;
using System.Threading;
using System.Threading.Tasks;

namespace Somtum.Launcher.Services
{
    /// <summary>
    /// TumThai (lazer). The launcher installs the portable build into %LocalAppData%\somtum\lazer once;
    /// after that TumThai updates itself (Velopack), so the launcher only starts it. A TumThai installed
    /// with its own installer is used as it is.
    /// </summary>
    internal static class LazerClient
    {
        private const string exe_name = "TumThai.exe";

        /// <summary>TumThai installed with Setup.exe (Velopack's own folder).</summary>
        private static string GetInstallerCopy(bool next) =>
            Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), next ? Server.LazerNextPackId : Server.LazerPackId, exe_name);

        private static string GetLauncherCopy(bool next) => Path.Combine(next ? Paths.LazerNext : Paths.Lazer, exe_name);

        /// <summary>The TumThai / TumThai!Next to start, or null when it isn't installed.</summary>
        public static string GetInstalledExe(bool next = false)
        {
            string installerCopy = GetInstallerCopy(next);
            string launcherCopy = GetLauncherCopy(next);
            return File.Exists(installerCopy) ? installerCopy : File.Exists(launcherCopy) ? launcherCopy : null;
        }

        public static string InstalledExe => GetInstalledExe(false);

        public static bool IsInstalledByItsOwnInstaller(bool next = false) => File.Exists(GetInstallerCopy(next));

        public static bool InstalledByItsOwnInstaller => IsInstalledByItsOwnInstaller(false);

        public static async Task InstallAsync(Manifest manifest, IProgress<DownloadProgress> download, IProgress<double> extract, CancellationToken token, bool next = false)
        {
            string label = next ? "TumThai!Next" : "TumThai";
            var release = next ? manifest?.LazerNext : manifest?.Lazer;
            var portable = release?.WindowsPortable ?? throw new InvalidOperationException($"{label} isn't in the download list right now.");
            var zip = Path.Combine(Paths.Downloads, next ? "TumThaiNext-portable.zip" : "TumThai-portable.zip");
            var destDir = next ? Paths.LazerNext : Paths.Lazer;

            await Http.DownloadAsync(portable.Url, portable.Size, zip, download, token).ConfigureAwait(false);
            try
            {
                await Task.Run(() => Zip.ExtractOver(zip, destDir, extract), token).ConfigureAwait(false);
            }
            finally
            {
                TryDelete(zip);
            }

            if (!File.Exists(GetLauncherCopy(next)))
                throw new IOException($"{label}'s download didn't have {exe_name} in it.");
        }

        public static void Launch(bool next = false)
        {
            string label = next ? "TumThai!Next" : "TumThai";
            var exe = GetInstalledExe(next) ?? throw new InvalidOperationException($"{label} isn't installed yet.");
            Process.Start(new ProcessStartInfo(exe) { WorkingDirectory = Path.GetDirectoryName(exe), UseShellExecute = false });
        }

        internal static void TryDelete(string path)
        {
            try { if (File.Exists(path)) File.Delete(path); } catch { }
        }
    }
}
