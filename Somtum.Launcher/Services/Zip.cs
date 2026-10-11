using System;
using System.IO;
using System.IO.Compression;

namespace Somtum.Launcher.Services
{
    internal static class Zip
    {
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
                    entry.ExtractToFile(target, true);
                    progress?.Report((double)done / archive.Entries.Count);
                }
            }
        }
    }
}
