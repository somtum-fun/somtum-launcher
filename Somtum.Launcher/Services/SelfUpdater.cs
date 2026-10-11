using System;
using System.Diagnostics;
using System.IO;
using System.Threading;
using System.Threading.Tasks;

namespace Somtum.Launcher.Services
{
    /// <summary>
    /// The launcher's own updates, from the list's "self" entry. Windows won't let a running exe replace
    /// itself, so the new one is downloaded to pending\, and a hidden cmd waits for this one to close,
    /// moves the new one over it and starts it.
    /// </summary>
    internal static class SelfUpdater
    {
        public static Version Latest(Manifest manifest) =>
            Version.TryParse(manifest?.Self?.Version, out var version) ? version : null;

        public static bool IsAvailable(Manifest manifest) =>
            Latest(manifest) is Version latest && latest > App.Version && manifest.Self.Windows?.Url != null;

        public static async Task UpdateAsync(Manifest manifest, IProgress<DownloadProgress> progress, CancellationToken token)
        {
            var current = Process.GetCurrentProcess().MainModule.FileName;
            var pending = Path.Combine(Paths.Ensure(Paths.Pending), "somtum-launcher.exe");
            await Http.DownloadAsync(manifest.Self.Windows.Url, manifest.Self.Windows.Size, pending, progress, token).ConfigureAwait(false);

            var pid = Process.GetCurrentProcess().Id;
            // Wait for this process to end (by its pid), then swap and start the new launcher.
            var script =
                $"/c (for /l %i in (1,1,30) do (tasklist /fi \"PID eq {pid}\" | find \"{pid}\" >nul && timeout /t 1 /nobreak >nul)) " +
                $"& move /y \"{pending}\" \"{current}\" >nul & start \"\" \"{current}\"";

            Process.Start(new ProcessStartInfo("cmd.exe", script)
            {
                CreateNoWindow = true,
                UseShellExecute = false,
                WindowStyle = ProcessWindowStyle.Hidden,
            });
        }
    }
}
