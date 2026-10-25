using System;
using System.Diagnostics;
using System.IO;
using System.Threading;
using System.Threading.Tasks;

namespace Somtum.Launcher.Services
{
    /// <summary>
    /// TumThai (lazer), in either of its streams: TumThai, or TumThai!Next (the same app on
    /// tumthai-framework, Velopack channel win-next). The launcher installs it as an app, with the
    /// stream's own installer (Velopack's Setup.exe, silently: Start menu entry, installed-apps entry,
    /// %LocalAppData%\TumThai[Dev]); picking the other stream installs that one over it. After that it
    /// updates itself, so the launcher only starts it. Portable copies older launchers unpacked
    /// (%LocalAppData%\somtum\lazer, lazer-next) are still started while there's no installed one.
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

        /// <summary>The version of the TumThai <paramref name="stub"/> starts, for the logs.</summary>
        public static string InstalledVersion(string stub)
        {
            try
            {
                return FileVersionInfo.GetVersionInfo(GameExe(stub)).ProductVersion ?? "unknown";
            }
            catch
            {
                return "unknown";
            }
        }

        private static bool InstallerCopyIs(bool next) => File.Exists(InstallerCopy) && IsNext(InstallerCopy) == next;

        /// <summary>The stream's TumThai to start, or null when it isn't installed.</summary>
        public static string GetInstalledExe(bool next)
        {
            if (InstallerCopyIs(next))
                return InstallerCopy;
            // An older launcher's portable copy, while TumThai isn't installed as an app.
            string launcherCopy = GetLauncherCopy(next);
            return !File.Exists(InstallerCopy) && File.Exists(launcherCopy) ? launcherCopy : null;
        }

        public static bool IsInstalledByItsOwnInstaller(bool next) => InstallerCopyIs(next);

        /// <summary>Whether TumThai is installed as an app, but in the other stream (installing this one replaces it).</summary>
        public static bool OtherStreamInstalled(bool next) => File.Exists(InstallerCopy) && !InstallerCopyIs(next);

        public static async Task InstallAsync(Manifest manifest, IProgress<DownloadProgress> download, IProgress<string> status, CancellationToken token, bool next)
        {
            var release = next ? manifest?.LazerNext : manifest?.Lazer;
            var setup = release?.WindowsInstaller ?? throw new InvalidOperationException($"{Name(next)} isn't in the download list right now.");
            var exe = Path.Combine(Paths.Downloads, next ? "TumThaiNext-Setup.exe" : "TumThai-Setup.exe");

            Log.Info($"Downloading {Name(next)}: {setup.Url}");
            await Http.DownloadAsync(setup.Url, setup.Size, exe, download, token).ConfigureAwait(false);
            try
            {
                status?.Report($"Installing {Name(next)}...");
                // --silent: no dialogs (Velopack). It installs into %LocalAppData%\<app>, over the other stream if
                // that's installed, and adds the Start menu and installed-apps entries.
                using (var installer = Process.Start(new ProcessStartInfo(exe, "--silent") { UseShellExecute = false }))
                {
                    if (installer == null)
                        throw new IOException($"{Name(next)}'s installer didn't start.");
                    await Task.Run(() => installer.WaitForExit(), token).ConfigureAwait(false);
                    if (installer.ExitCode != 0)
                        throw new IOException($"{Name(next)}'s installer stopped with an error ({installer.ExitCode}).");
                }
            }
            finally
            {
                TryDelete(exe);
            }

            if (!InstallerCopyIs(next))
                throw new IOException($"{Name(next)} didn't install. Try its installer from the download page.");
        }

        public static void Launch(bool next)
        {
            var exe = GetInstalledExe(next) ?? throw new InvalidOperationException($"{Name(next)} isn't installed yet.");
            Log.Info($"Starting {Name(next)} {InstalledVersion(exe)}: {exe}");
            // TumThai always keeps its own logs (its data folder's logs\): nothing to pass it.
            Log.WatchExit(Process.Start(new ProcessStartInfo(exe) { WorkingDirectory = Path.GetDirectoryName(exe), UseShellExecute = false }), Name(next));
        }

        internal static void TryDelete(string path)
        {
            try { if (File.Exists(path)) File.Delete(path); } catch { }
        }
    }
}
