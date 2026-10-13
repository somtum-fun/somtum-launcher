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

        /// <summary>TumThai installed with TumThai-win-Setup.exe (Velopack's own folder).</summary>
        private static string InstallerCopy =>
            Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), Server.LazerPackId, exe_name);

        private static string LauncherCopy => Path.Combine(Paths.Lazer, exe_name);

        /// <summary>The TumThai to start, or null when it isn't installed.</summary>
        public static string InstalledExe =>
            File.Exists(InstallerCopy) ? InstallerCopy : File.Exists(LauncherCopy) ? LauncherCopy : null;

        public static bool InstalledByItsOwnInstaller => File.Exists(InstallerCopy);

        public static async Task InstallAsync(Manifest manifest, IProgress<DownloadProgress> download, IProgress<double> extract, CancellationToken token)
        {
            var portable = manifest?.Lazer?.WindowsPortable ?? throw new InvalidOperationException("TumThai isn't in the download list right now.");
            var zip = Path.Combine(Paths.Downloads, "TumThai-portable.zip");

            await Http.DownloadAsync(portable.Url, portable.Size, zip, download, token).ConfigureAwait(false);
            try
            {
                await Task.Run(() => Zip.ExtractOver(zip, Paths.Lazer, extract), token).ConfigureAwait(false);
            }
            finally
            {
                TryDelete(zip);
            }

            if (!File.Exists(LauncherCopy))
                throw new IOException("TumThai's download didn't have TumThai.exe in it.");
        }

        public static void Launch()
        {
            var exe = InstalledExe ?? throw new InvalidOperationException("TumThai isn't installed yet.");
            Process.Start(new ProcessStartInfo(exe) { WorkingDirectory = Path.GetDirectoryName(exe), UseShellExecute = false });
        }

        internal static void TryDelete(string path)
        {
            try { if (File.Exists(path)) File.Delete(path); } catch { }
        }
    }
}
