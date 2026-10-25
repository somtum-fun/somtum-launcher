using System;
using System.Diagnostics;
using System.IO;
using System.Text;
using Microsoft.Win32;

namespace Somtum.Launcher.Services
{
    /// <summary>
    /// The launcher's own log (logs\launcher.log in its data folder), always written: what it downloaded,
    /// started and what went wrong, for a crash report (Settings → Export logs). With "Record logs" on, the
    /// clients it starts write theirs in the same folder: they're told where with SOMTUM_LOG / SOMTUM_LOG_DIR.
    /// </summary>
    internal static class Log
    {
        /// <summary>Past this, the log is moved to launcher.old.log and started again.</summary>
        private const long max_size = 2 * 1024 * 1024;

        private static readonly object gate = new object();

        public static string Folder => Path.Combine(Paths.Root, "logs");

        private static string FilePath => Path.Combine(Folder, "launcher.log");

        /// <summary>Starts this run's section of the log: the launcher, Windows and .NET it runs on.</summary>
        public static void Start()
        {
            try
            {
                Paths.Ensure(Folder);
                var info = new FileInfo(FilePath);
                if (info.Exists && info.Length > max_size)
                {
                    var old = Path.Combine(Folder, "launcher.old.log");
                    if (File.Exists(old)) File.Delete(old);
                    File.Move(FilePath, old);
                }
            }
            catch
            {
                // A log that can't be rotated is still written to below.
            }

            Write("----------------------------------------------------------------");
            Info($"{Server.AppName} {App.Version.ToString(3)}{(Paths.IsPortable ? " (portable)" : "")} for {Server.Name}");
            Info($"Windows: {WindowsName()} ({Environment.OSVersion.Version}, {(Environment.Is64BitOperatingSystem ? "64" : "32")}-bit){(StableClient.IsWine() ? ", under Wine" : "")}");
            Info($".NET Framework: {DotNetVersion()}; .NET 3.5: {(DotNet35Installed() ? "installed" : "not installed")}");
            Info($"Data folder: {Paths.Root}");
        }

        public static void Info(string message) => Write(message);

        public static void Error(string what, Exception e) => Write($"ERROR {what}: {e}");

        private static void Write(string line)
        {
            try
            {
                lock (gate)
                {
                    Paths.Ensure(Folder);
                    File.AppendAllText(FilePath, $"{DateTime.Now:yyyy-MM-dd HH:mm:ss} {line}{Environment.NewLine}", Encoding.UTF8);
                }
            }
            catch
            {
                // Logging must never be why something fails.
            }
        }

        /// <summary>Tells a client the launcher starts to write its log, when the player turned "Record logs" on.</summary>
        public static void PassTo(ProcessStartInfo start, Settings settings)
        {
            if (!settings.Logging)
                return;
            Paths.Ensure(Folder);
            start.EnvironmentVariables["SOMTUM_LOG"] = "1";
            start.EnvironmentVariables["SOMTUM_LOG_DIR"] = Folder;
        }

        /// <summary>Notes when a started program closes, with its exit code (a crash at start shows up here).</summary>
        public static void WatchExit(Process process, string name)
        {
            if (process == null)
                return;
            try
            {
                var started = DateTime.Now;
                process.EnableRaisingEvents = true;
                process.Exited += (_, __) =>
                {
                    try
                    {
                        Info($"{name} closed after {(DateTime.Now - started).TotalSeconds:0} s, exit code {process.ExitCode} (0x{process.ExitCode:X8})");
                    }
                    catch
                    {
                        Info($"{name} closed");
                    }
                };
            }
            catch (Exception e)
            {
                Error($"watching {name}", e);
            }
        }

        public static string WindowsName()
        {
            try
            {
                using (var key = Registry.LocalMachine.OpenSubKey(@"SOFTWARE\Microsoft\Windows NT\CurrentVersion"))
                {
                    var product = key?.GetValue("ProductName") as string;
                    var display = key?.GetValue("DisplayVersion") as string;
                    var build = key?.GetValue("CurrentBuild") as string;
                    // Windows 11 still says "Windows 10" in ProductName: its builds start at 22000.
                    if (product != null && int.TryParse(build, out int number) && number >= 22000)
                        product = product.Replace("Windows 10", "Windows 11");
                    return string.Join(" ", new[] { product, display, build != null ? "build " + build : null }).Trim();
                }
            }
            catch
            {
                return Environment.OSVersion.ToString();
            }
        }

        /// <summary>The newest .NET Framework 4.x installed, from its Release number.</summary>
        public static string DotNetVersion()
        {
            try
            {
                using (var key = Registry.LocalMachine.OpenSubKey(@"SOFTWARE\Microsoft\NET Framework Setup\NDP\v4\Full"))
                {
                    if (!(key?.GetValue("Release") is int release))
                        return "4.x (unknown)";
                    string name = release >= 533320 ? "4.8.1" : release >= 528040 ? "4.8" : release >= 461808 ? "4.7.2"
                        : release >= 461308 ? "4.7.1" : release >= 460798 ? "4.7" : "older than 4.7";
                    return $"{name} (release {release})";
                }
            }
            catch
            {
                return "unknown";
            }
        }

        /// <summary>.NET 3.5 (with 2.0), which the 2008-2013 legacy builds need.</summary>
        public static bool DotNet35Installed()
        {
            try
            {
                using (var key = Registry.LocalMachine.OpenSubKey(@"SOFTWARE\Microsoft\NET Framework Setup\NDP\v3.5"))
                    return key?.GetValue("Install") is int install && install == 1;
            }
            catch
            {
                return false;
            }
        }
    }
}
