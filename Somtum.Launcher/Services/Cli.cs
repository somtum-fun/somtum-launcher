using System;
using System.Linq;
using System.Runtime.InteropServices;

namespace Somtum.Launcher.Services
{
    /// <summary>
    /// Advanced options without the window, from a terminal:
    /// <c>--ban-flag [--remove]</c>, <c>--export-logs</c>, <c>--logging [on|off]</c>.
    /// </summary>
    internal static class Cli
    {
        private const int attach_parent_process = -1;

        [DllImport("kernel32.dll")]
        private static extern bool AttachConsole(int processId);

        public static bool IsCommand(string[] args) =>
            args.Contains("--ban-flag") || args.Contains("--export-logs") || args.Contains("--logging");

        /// <summary>Runs the command, and returns the exit code.</summary>
        public static int Run(string[] args)
        {
            // This is a window program, so it has to ask for the terminal it was started from.
            AttachConsole(attach_parent_process);
            Log.Start();

            try
            {
                var settings = Settings.Load();
                if (args.Contains("--ban-flag")) return BanFlag(settings, args.Contains("--remove"));
                if (args.Contains("--export-logs"))
                {
                    Console.WriteLine("Logs saved to " + LogExport.Create(settings));
                    return 0;
                }
                return Logging(settings, args);
            }
            catch (Exception ex)
            {
                Log.Error("cli", ex);
                Console.Error.WriteLine(ex.Message);
                return 1;
            }
        }

        private static int BanFlag(Settings settings, bool remove)
        {
            var flagged = OsuDatabase.FindFlagged(settings);
            if (flagged.Count == 0)
            {
                Console.WriteLine("No ban flag found.");
                return 0;
            }

            foreach (var path in flagged)
                Console.WriteLine((remove ? "Removing the ban flag from " : "Ban flag found in ") + path);

            if (!remove)
            {
                Console.WriteLine("To remove it: --ban-flag --remove");
                return 0;
            }

            if (StableClient.IsOsuRunning())
            {
                Console.Error.WriteLine("Close osu! first: it writes osu!.db again when it exits.");
                return 1;
            }

            flagged.ForEach(OsuDatabase.Clear);
            Console.WriteLine("Done. A backup is next to each, as osu!.db.bak.");
            return 0;
        }

        private static int Logging(Settings settings, string[] args)
        {
            var index = Array.IndexOf(args, "--logging") + 1;
            var value = index < args.Length ? args[index] : null;
            if (value == "on" || value == "off")
            {
                settings.Logging = value == "on";
                settings.Save();
            }
            else if (value != null)
            {
                Console.Error.WriteLine("--logging takes on or off.");
                return 1;
            }

            Console.WriteLine("Record logs: " + (settings.Logging ? "on" : "off"));
            return 0;
        }
    }
}
