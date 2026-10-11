using System;
using System.IO;
using System.IO.Compression;

namespace Somtum.Launcher.Services
{
    internal static class Zip
    {
        /// <summary>The ending of a file moved aside because it was in use (removed on the next start).</summary>
        public const string MovedAside = ".somtum-old";

        /// <summary>
        /// Writes one file over the old one. A read-only file is made writable first; a file Windows
        /// won't let us overwrite (a DLL still loaded by something) is renamed out of the way, which
        /// Windows allows, and removed on the next start.
        /// </summary>
        private static void Replace(ZipArchiveEntry entry, string target)
        {
            if (File.Exists(target))
            {
                try
                {
                    var attributes = File.GetAttributes(target);
                    if ((attributes & FileAttributes.ReadOnly) != 0)
                        File.SetAttributes(target, attributes & ~FileAttributes.ReadOnly);
                }
                catch
                {
                    // Tried below anyway.
                }
            }

            try
            {
                entry.ExtractToFile(target, true);
            }
            catch (Exception e) when (e is IOException || e is UnauthorizedAccessException)
            {
                var aside = target + "." + DateTime.UtcNow.Ticks + MovedAside;
                try
                {
                    File.Move(target, aside);
                }
                catch
                {
                    throw new IOException($"{Path.GetFileName(target)} is in use. Close osu! (and anything using that folder), then press Play again.", e);
                }
                entry.ExtractToFile(target, false);
            }
        }

        /// <summary>Removes files a previous update moved aside (those still in use stay until next time).</summary>
        public static void CleanMovedAside(string folder)
        {
            try
            {
                if (!Directory.Exists(folder))
                    return;
                foreach (var file in Directory.EnumerateFiles(folder, "*" + MovedAside, SearchOption.AllDirectories))
                {
                    try { File.Delete(file); } catch { }
                }
            }
            catch
            {
                // Next start.
            }
        }
        /// <summary>
        /// Extracts over what's there (files in the zip are replaced; the player's own files, such as
        /// songs and settings next to an old client, are left alone). Refuses paths that leave the folder.
        /// </summary>
        public static void ExtractOver(string zipPath, string folder, IProgress<double> progress = null)
        {
            var root = Path.GetFullPath(Paths.Ensure(folder)).TrimEnd(Path.DirectorySeparatorChar) + Path.DirectorySeparatorChar;

            using (var archive = ZipFile.OpenRead(zipPath))
            {
                var done = 0;
                foreach (var entry in archive.Entries)
                {
                    done++;
                    var target = Path.GetFullPath(Path.Combine(root, entry.FullName));
                    if (!target.StartsWith(root, StringComparison.OrdinalIgnoreCase))
                        throw new InvalidDataException($"The download has a file outside its folder ({entry.FullName}).");

                    // Folder entries (and empty files with a folder's name, like _staging) make no file.
                    if (entry.FullName.EndsWith("/", StringComparison.Ordinal) || entry.FullName.EndsWith("\\", StringComparison.Ordinal) || (entry.Length == 0 && !entry.Name.Contains(".")))
                    {
                        Directory.CreateDirectory(target);
                        continue;
                    }

                    Directory.CreateDirectory(Path.GetDirectoryName(target));
                    Replace(entry, target);
                    progress?.Report((double)done / archive.Entries.Count);
                }
            }
        }
    }
}
