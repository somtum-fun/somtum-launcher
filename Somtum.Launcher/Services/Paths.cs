using System;
using System.IO;

namespace Somtum.Launcher.Services
{
    /// <summary>
    /// Where the launcher keeps things: %LocalAppData%\somtum\ and nothing else (no files in osu!'s
    /// folder, no registry). Local, not roaming: the clients are hundreds of MB.
    /// </summary>
    internal static class Paths
    {
        public static readonly string Root =
            Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "somtum");

        public static string Settings => Path.Combine(Root, "settings.json");
        public static string ManifestCache => Path.Combine(Root, "manifest.json");
        public static string Downloads => Path.Combine(Root, "downloads");
        public static string Lazer => Path.Combine(Root, "lazer");
        public static string Stable => Path.Combine(Root, "stable");
        public static string Legacy => Path.Combine(Root, "legacy");
        public static string Pending => Path.Combine(Root, "pending");

        public static string LegacyBuild(string build) => Path.Combine(Legacy, build);

        public static string Ensure(string dir)
        {
            Directory.CreateDirectory(dir);
            return dir;
        }
    }
}
