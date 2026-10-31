using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Somtum.Launcher.Services
{
    /// <summary>
    /// osu!.db's ban flag. When a server answers a login with -3 ("You are banned"), osu! saves "no logins"
    /// at byte 8 of osu!.db (0 = locked, 1 = fine) and stays locked on every server for a day, even after a
    /// restart. Clearing it only changes this computer: a ban on the server stays as it is.
    /// </summary>
    internal static class OsuDatabase
    {
        /// <summary>Older osu!.db files have no such flag: byte 8 is something else there.</summary>
        private const int first_version_with_flag = 20121023;

        private const int flag_offset = 8;
        private const byte locked = 0;
        private const byte unlocked = 1;

        /// <summary>Every osu!.db with the flag set: the player's stable, and each installed legacy build.</summary>
        public static List<string> FindFlagged(Settings settings)
        {
            var folders = new List<string>();
            var osu = StableClient.FindOsu(settings);
            if (osu != null)
                folders.Add(Path.GetDirectoryName(osu));
            folders.AddRange(LegacyClient.InstalledBuilds().Select(Paths.LegacyBuild));

            return folders
                .Select(folder => Path.Combine(folder, "osu!.db"))
                .Distinct(StringComparer.OrdinalIgnoreCase)
                .Where(IsFlagged)
                .ToList();
        }

        /// <summary>Clears the flag, keeping the file as it was in osu!.db.bak.</summary>
        public static void Clear(string path)
        {
            if (!IsFlagged(path))
                return;

            File.Copy(path, path + ".bak", true);
            using (var file = new FileStream(path, FileMode.Open, FileAccess.Write, FileShare.None))
            {
                file.Position = flag_offset;
                file.WriteByte(unlocked);
            }
            Log.Info("Ban flag cleared in " + path);
        }

        private static bool IsFlagged(string path)
        {
            try
            {
                if (!File.Exists(path))
                    return false;

                var head = new byte[flag_offset + 1];
                using (var file = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite))
                {
                    if (file.Read(head, 0, head.Length) != head.Length)
                        return false;
                }
                return BitConverter.ToInt32(head, 0) >= first_version_with_flag && head[flag_offset] == locked;
            }
            catch (IOException)
            {
                return false;
            }
            catch (UnauthorizedAccessException)
            {
                return false;
            }
        }
    }
}
