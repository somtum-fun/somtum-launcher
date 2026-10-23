using System;
using System.IO;

namespace Somtum.Launcher.Services
{
    /// <summary>
    /// Where the launcher keeps things: %LocalAppData%\somtum\ (local, not roaming: the clients are
    /// hundreds of MB), or, for the portable launcher (a file named "portable" next to the exe), a
    /// "data" folder next to it. Nothing in osu!'s folder.
    /// </summary>
    internal static class Paths
    {
        private static string ExeFolder => AppDomain.CurrentDomain.BaseDirectory;

        /// <summary>The portable launcher: everything next to it, nothing in AppData.</summary>
        public static bool IsPortable => File.Exists(Path.Combine(ExeFolder, "portable"));

        public static readonly string Root = IsPortable
            ? Path.Combine(ExeFolder, "data")
            : Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), Server.DataFolder);

        public static string Settings => Path.Combine(Root, "settings.json");
        public static string ManifestCache => Path.Combine(Root, "manifest.json");
        public static string Downloads => Path.Combine(Root, "downloads");
        public static string Lazer => Path.Combine(Root, "lazer");
        public static string LazerNext => Path.Combine(Root, "lazer-next");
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
