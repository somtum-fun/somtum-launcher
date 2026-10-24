using System;
using System.Diagnostics;
using System.IO;
using System.Threading;
using System.Threading.Tasks;

namespace Somtum.Launcher.Services
{
    /// <summary>
    /// TumThai (lazer), in either of its streams: TumThai, or TumThai!Next (the same app on
    /// tumthai-framework, Velopack channel win-next). The launcher installs a stream's portable build
    /// into %LocalAppData%\somtum\lazer (TumThai!Next into lazer-next) once; after that it updates
    /// itself (Velopack), so the launcher only starts it. A TumThai installed with its own installer is
    /// used as it is when it's the stream the player picked.
    /// </summary>
    internal static class LazerClient
    {
        /// <summary>
        /// Velopack's launch stub, named after the app's title (TumThai.exe, TumThai Dev.exe), at the top of the
        /// install; the game itself is current\tumthai.exe, which is what carries the version.
        /// </summary>
        private const string exe_name = Server.LazerName + ".exe";

        private static string GameExe(string stub) => Path.Combine(Path.GetDirectoryName(stub), "current", "tumthai.exe");

        public static string Name(bool next) => next ? Server.LazerNextName : Server.LazerName;

        /// <summary>TumThai installed with Setup.exe (Velopack's own folder; either stream installs there).</summary>
        private static string InstallerCopy =>
            Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), Server.LazerPackId, exe_name);

        private static string GetLauncherCopy(bool next) => Path.Combine(next ? Paths.LazerNext : Paths.Lazer, exe_name);

        /// <summary>Whether the install <paramref name="stub"/> starts is a TumThai!Next build (its version ends in -next).</summary>
        private static bool IsNext(string stub)
        {
            try
            {
                return (FileVersionInfo.GetVersionInfo(GameExe(stub)).ProductVersion ?? string.Empty).Contains("-next");
            }
            catch
            {
                return false;
            }
        }

        private static bool InstallerCopyIs(bool next) => File.Exists(InstallerCopy) && IsNext(InstallerCopy) == next;

        /// <summary>The stream's TumThai to start, or null when it isn't installed.</summary>
        public static string GetInstalledExe(bool next)
        {
            string launcherCopy = GetLauncherCopy(next);
            return InstallerCopyIs(next) ? InstallerCopy : File.Exists(launcherCopy) ? launcherCopy : null;
        }

        public static bool IsInstalledByItsOwnInstaller(bool next) => InstallerCopyIs(next);

        public static async Task InstallAsync(Manifest manifest, IProgress<DownloadProgress> download, IProgress<double> extract, CancellationToken token, bool next)
        {
            var release = next ? manifest?.LazerNext : manifest?.Lazer;
            var portable = release?.WindowsPortable ?? throw new InvalidOperationException($"{Name(next)} isn't in the download list right now.");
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
                throw new IOException($"{Name(next)}'s download didn't have {exe_name} in it.");
        }

        public static void Launch(bool next)
        {
            var exe = GetInstalledExe(next) ?? throw new InvalidOperationException($"{Name(next)} isn't installed yet.");
            Process.Start(new ProcessStartInfo(exe) { WorkingDirectory = Path.GetDirectoryName(exe), UseShellExecute = false });
        }

        internal static void TryDelete(string path)
        {
            try { if (File.Exists(path)) File.Delete(path); } catch { }
        }
    }
}
