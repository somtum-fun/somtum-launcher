using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Management;
using System.Text;

namespace Somtum.Launcher.Services
{
    /// <summary>
    /// Settings → Export logs: one zip on the Desktop with everything a crash report needs: the launcher's
    /// log, what the clients logged (with "Record logs" on), TumThai's own logs, osu!(stable)'s Logs folder,
    /// each legacy build's crash log, Windows' error reports for these programs, and a summary of the PC.
    /// Nothing in it is a password or a key: osu!'s and TumThai's settings files aren't included.
    /// </summary>
    internal static class LogExport
    {
        /// <summary>A file bigger than this is cut to its last part (where a crash is).</summary>
        private const int max_file = 8 * 1024 * 1024;

        /// <summary>Older files than this are left out.</summary>
        private static readonly TimeSpan max_age = TimeSpan.FromDays(14);

        private static readonly string[] crash_programs = { "osu!.exe", "tumthai.exe", "TumThai", "pkms", "Somtum", "somtum-patcher" };

        /// <summary>Writes the zip and returns its path.</summary>
        public static string Create(Settings settings)
        {
            string desktop = Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory);
            if (string.IsNullOrEmpty(desktop) || !Directory.Exists(desktop))
                desktop = Paths.Ensure(Paths.Root);
            string path = Path.Combine(desktop, $"{Server.DataFolder}-logs-{DateTime.Now:yyyyMMdd-HHmmss}.zip");

            Log.Info("Exporting logs to " + path);

            using (var zip = ZipFile.Open(path, ZipArchiveMode.Create))
            {
                AddText(zip, "system.txt", SystemSummary(settings));
                AddText(zip, "windows-errors.txt", WindowsErrors());

                AddFolder(zip, Log.Folder, "launcher", "*.log");

                // TumThai: its data folder (and the old one, from before 2026-10-25), in %AppData%.
                string appData = Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData);
                foreach (var folder in new[] { Server.LazerPackId, Server.LazerPackId == "TumThai" ? "osu-tumthai" : "osu-tumthai-dev" })
                    AddFolder(zip, Path.Combine(appData, folder, "logs"), "tumthai/" + folder, "*.log");

                // osu!(stable): its own Logs folder, next to osu!.exe.
                var osu = StableClient.FindOsu(settings);
                if (osu != null)
                    AddFolder(zip, Path.Combine(Path.GetDirectoryName(osu), "Logs"), "stable", "*.log");

                // Legacy builds: the crash log the patch writes next to osu!.exe, and any log the build keeps itself.
                foreach (var build in LegacyClient.InstalledBuilds())
                {
                    string folder = Paths.LegacyBuild(build);
                    AddFolder(zip, folder, "legacy/" + build, "*.log", recursive: false);
                    AddFolder(zip, Path.Combine(folder, "Logs"), "legacy/" + build, "*.log");
                }
            }

            return path;
        }

        private static void AddFolder(ZipArchive zip, string folder, string into, string pattern, bool recursive = true)
        {
            try
            {
                if (!Directory.Exists(folder))
                    return;
                var cutoff = DateTime.Now - max_age;
                var files = new DirectoryInfo(folder)
                            .GetFiles(pattern, recursive ? SearchOption.AllDirectories : SearchOption.TopDirectoryOnly)
                            .Where(f => f.LastWriteTime >= cutoff)
                            .OrderByDescending(f => f.LastWriteTime)
                            .Take(60);

                foreach (var file in files)
                {
                    string relative = file.FullName.Substring(folder.Length).TrimStart('\\', '/').Replace('\\', '/');
                    AddFile(zip, file.FullName, into + "/" + relative);
                }
            }
            catch (Exception e)
            {
                Log.Error("adding " + folder + " to the logs", e);
            }
        }

        /// <summary>Copies a file in, even while a game still has it open; a big one is cut to its end.</summary>
        private static void AddFile(ZipArchive zip, string file, string name)
        {
            try
            {
                using (var source = new FileStream(file, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
                using (var target = zip.CreateEntry(name, CompressionLevel.Optimal).Open())
                {
                    if (source.Length > max_file)
                    {
                        var note = Encoding.UTF8.GetBytes($"[cut: the last {max_file / 1048576} MB of {source.Length / 1048576} MB]\r\n");
                        target.Write(note, 0, note.Length);
                        source.Seek(-max_file, SeekOrigin.End);
                    }
                    source.CopyTo(target);
                }
            }
            catch (Exception e)
            {
                Log.Error("adding " + file + " to the logs", e);
            }
        }

        private static void AddText(ZipArchive zip, string name, string text)
        {
            using (var writer = new StreamWriter(zip.CreateEntry(name).Open(), new UTF8Encoding(false)))
                writer.Write(text);
        }

        private static string SystemSummary(Settings settings)
        {
            var text = new StringBuilder();
            void Line(string label, object value) => text.AppendLine($"{label}: {value}");

            Line("Exported", DateTime.Now.ToString("yyyy-MM-dd HH:mm:ss zzz"));
            Line("Launcher", $"{Server.AppName} {App.Version.ToString(3)}{(Paths.IsPortable ? " (portable)" : "")} for {Server.Name}");
            Line("Windows", $"{Log.WindowsName()} ({(Environment.Is64BitOperatingSystem ? "64" : "32")}-bit){(StableClient.IsWine() ? ", under Wine" : "")}");
            Line(".NET Framework", Log.DotNetVersion());
            Line(".NET 3.5", Log.DotNet35Installed() ? "installed" : "not installed");
            Line("CPU", $"{Query("Win32_Processor", "Name")} ({Environment.ProcessorCount} threads)");
            Line("Memory", Query("Win32_ComputerSystem", "TotalPhysicalMemory") is string bytes && long.TryParse(bytes, out long b) ? $"{b / 1073741824.0:0.0} GB" : "unknown");
            Line("Graphics", Query("Win32_VideoController", "Name") + " (driver " + Query("Win32_VideoController", "DriverVersion") + ")");
            Line("Record logs", settings.Logging ? "on" : "off");
            Line("Stable", (StableClient.FindOsu(settings) ?? "not found") + $" (Relax/Autopilot patcher: {settings.ResolvedPatcherMode}, patcher {settings.PatcherVersion ?? "not downloaded"})");
            Line("TumThai stream", settings.LazerNext ? "TumThai!Next" : "TumThai");
            foreach (bool next in new[] { false, true })
            {
                var exe = LazerClient.GetInstalledExe(next);
                if (exe != null)
                    Line(LazerClient.Name(next), LazerClient.InstalledVersion(exe));
            }
            Line("Legacy builds", string.Join(", ", LegacyClient.InstalledBuilds()));
            return text.ToString();
        }

        /// <summary>One WMI value (the first instance's), or "unknown".</summary>
        private static string Query(string type, string property)
        {
            try
            {
                using (var searcher = new ManagementObjectSearcher($"SELECT {property} FROM {type}"))
                using (var results = searcher.Get())
                {
                    var values = new List<string>();
                    foreach (ManagementObject result in results)
                    {
                        using (result)
                        {
                            if (result[property] != null)
                                values.Add(result[property].ToString().Trim());
                        }
                    }
                    return values.Count > 0 ? string.Join(" / ", values.Distinct()) : "unknown";
                }
            }
            catch
            {
                return "unknown";
            }
        }

        /// <summary>
        /// Windows' Application log entries about osu!, TumThai, pkms or the launcher from the last two weeks:
        /// ".NET Runtime" (an exception nothing caught, a .NET that's missing or broken), "Application Error"
        /// (a crash, with the module that crashed) and "Windows Error Reporting" (CLR20r3: a 2008-2013 build's .NET
        /// exception, with its type, even when it happened before the game's own code ran), which is often all there
        /// is when a game closes at start.
        /// </summary>
        private static string WindowsErrors()
        {
            var text = new StringBuilder();
            try
            {
                var cutoff = DateTime.Now - max_age;
                using (var log = new EventLog("Application"))
                {
                    var entries = log.Entries;
                    int found = 0;
                    for (int i = entries.Count - 1; i >= 0 && found < 50; i--)
                    {
                        EventLogEntry entry;
                        try
                        {
                            entry = entries[i];
                        }
                        catch
                        {
                            continue;
                        }

                        if (entry.TimeGenerated < cutoff)
                            break;
                        if (entry.EntryType != EventLogEntryType.Error && entry.EntryType != EventLogEntryType.Warning)
                            continue;
                        if (entry.Source != ".NET Runtime" && entry.Source != "Application Error" && entry.Source != "Application Hang"
                            && entry.Source != "Windows Error Reporting")
                            continue;
                        string message = entry.Message ?? string.Empty;
                        // Windows can't always format an entry (it shows "%9", "%10"...): the values are still there.
                        string values = entry.ReplacementStrings != null ? string.Join(" | ", entry.ReplacementStrings) : string.Empty;
                        if (message.Contains("%9") || message.Contains("%1") || message.Length == 0)
                            message += Environment.NewLine + "Values: " + values;
                        else if (entry.Source == "Windows Error Reporting")
                            // CLR20r3 (a .NET 2.0-3.5 crash): its P1-P10 are the exception type, method and module.
                            message += Environment.NewLine + "Values: " + values;
                        if (!crash_programs.Any(p => (message + values).IndexOf(p, StringComparison.OrdinalIgnoreCase) >= 0))
                            continue;

                        found++;
                        text.AppendLine($"=== {entry.TimeGenerated:yyyy-MM-dd HH:mm:ss}  {entry.Source}  (event {entry.InstanceId & 0xFFFF})");
                        text.AppendLine(message.Trim());
                        text.AppendLine();
                    }
                    if (found == 0)
                        text.AppendLine("No errors from osu!, TumThai or the launcher in Windows' Application log in the last two weeks.");
                }
            }
            catch (Exception e)
            {
                text.AppendLine("Couldn't read Windows' Application log: " + e.Message);
            }
            return text.ToString();
        }
    }
}
