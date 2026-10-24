using System;

namespace Somtum.Launcher.Services
{
    /// <summary>
    /// The server this launcher plays on, and the names that keep it apart from the other build:
    /// somtum.fun, or with SOMTUM_DEV (<c>./build.sh -p:SomtumServer=dev</c>) the development server,
    /// blueskychan.dev, as Somtum Launcher Dev with its own folders, installed-apps entry and TumThai Dev,
    /// so both launchers can be installed side by side without touching each other.
    /// </summary>
    internal static class Server
    {
#if SOMTUM_DEV
        public const string Name = "blueskychan.dev";
        public const string AppName = "Somtum Launcher Dev";
        public const string Website = "https://osu.blueskychan.dev";
        public const string ManifestUrl = "https://dl.blueskychan.dev/manifest.json";
        /// <summary>The launcher's data folder in %LocalAppData%.</summary>
        public const string DataFolder = "somtum-dev";
        /// <summary>The installed-apps entry's key.</summary>
        public const string UninstallKey = "SomtumLauncherDev";
        /// <summary>
        /// The TumThai it installs, and its Velopack app (its folder in %LocalAppData%). TumThai!Next is
        /// another stream of the same app (Velopack channel win-next), not an app of its own.
        /// </summary>
        public const string LazerName = "TumThai Dev";
        public const string LazerPackId = "TumThaiDev";
        public const string LazerNextName = "TumThai!Next Dev";
#else
        public const string Name = "somtum.fun";
        public const string AppName = "Somtum Launcher";
        public const string Website = "https://osu.somtum.fun";
        public const string ManifestUrl = "https://dl.somtum.fun/manifest.json";
        /// <summary>The launcher's data folder in %LocalAppData%.</summary>
        public const string DataFolder = "somtum";
        /// <summary>The installed-apps entry's key.</summary>
        public const string UninstallKey = "SomtumLauncher";
        /// <summary>
        /// The TumThai it installs, and its Velopack app (its folder in %LocalAppData%). TumThai!Next is
        /// another stream of the same app (Velopack channel win-next), not an app of its own.
        /// </summary>
        public const string LazerName = "TumThai";
        public const string LazerPackId = "TumThai";
        public const string LazerNextName = "TumThai!Next";
#endif

        public const string DownloadPage = Website + "/home/download";
        public const string Help = Website + "/wiki/Help_centre";

        /// <summary>
        /// <see cref="Website"/> and <see cref="Help"/> as <see cref="Uri"/>, for Hyperlink.NavigateUri.
        /// A literal in XAML is type-converted by the parser, but {x:Static} hands the value over
        /// as-is: binding the string constants straight to NavigateUri threw ArgumentException
        /// inside SetValue and took the whole window down before it could be shown.
        /// </summary>
        public static readonly Uri WebsiteUri = new Uri(Website);
        public static readonly Uri HelpUri = new Uri(Help);

        /// <summary>One open launcher at a time (per build: somtum.fun's was always this name).</summary>
        public const string SingleInstance = @"Local\" + DataFolder + "-launcher";

        // The window's text that names the server.
        public const string NameCaps = Name == "somtum.fun" ? "SOMTUM.FUN" : "BLUESKYCHAN.DEV";
        public const string LazerBlurb = "Our osu!(lazer) client, made for " + Name + ". Installed once, then it keeps itself up to date.";
        public const string LazerNextBlurb = "TumThai's performance stream, on tumthai-framework: 500–8000 Hz input/audio/update rates, display refresh rate control, Vulkan and a latency counter. Same account, beatmaps and scores; switch back any time.";
        public const string StableBlurb = "Your own osu!(stable), started on " + Name + ". Install osu! from its own website first.";
        public const string LegacyBlurb = "osu! as it was from 2008 to 2015, patched for " + Name + ". Each build downloads the first time you play it.";
        public const string NotAffiliated = Name + " is a fan-run server. It is not affiliated with ppy Pty Ltd; osu! is a trademark of ppy Pty Ltd.";
    }
}
