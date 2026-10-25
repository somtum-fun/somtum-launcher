using System;
using System.Collections.Generic;
using System.IO;
using System.Runtime.Serialization;

namespace Somtum.Launcher.Services
{
    /// <summary>What the launcher remembers between runs (%LocalAppData%\somtum\settings.json).</summary>
    [DataContract]
    internal sealed class Settings
    {
        /// <summary>The player's own osu!.exe (modern stable). Never installed by us.</summary>
        [DataMember(Name = "osu_path")] public string OsuPath { get; set; }

        /// <summary>Legacy two-state toggle, kept for back-compat with pre-2026-10-12 launchers.
        /// New installs read <see cref="PatcherMode"/>; existing installs with this set are migrated
        /// on first load (null/true -> "stable", false -> "off").</summary>
        [DataMember(Name = "with_patcher")] public bool? WithPatcher { get; set; }

        /// <summary>Which RX/AP track to launch stable with. "off", "stable", or "experimental".
        /// Experimental is the "may break osu!" track — currently the same binary as stable, labeled
        /// as its own track so users opt in to risky features once the experimental payload diverges.</summary>
        [DataMember(Name = "patcher_mode")] public string PatcherMode { get; set; }

        /// <summary>The legacy build launched last, picked again next time.</summary>
        [DataMember(Name = "last_legacy_build")] public string LastLegacyBuild { get; set; }

        /// <summary>Which TumThai stream to install and start: "next" for TumThai!Next, else TumThai.</summary>
        [DataMember(Name = "lazer_stream")] public string LazerStream { get; set; }

        public bool LazerNext => LazerStream == "next";

        /// <summary>The tab open when the launcher was closed.</summary>
        [DataMember(Name = "last_tab")] public string LastTab { get; set; }

        /// <summary>The Somtum Patcher version unpacked in stable\.</summary>
        [DataMember(Name = "patcher_version")] public string PatcherVersion { get; set; }

        /// <summary>Set once the player has acknowledged the stable first-launch primer (the one
        /// that tells them to tick Remember username/password and relaunch so osu! auto-logs in,
        /// which lets the "Client verified" toast arrive in order after the welcome notice).</summary>
        [DataMember(Name = "stable_first_launch_done")] public bool StableFirstLaunchDone { get; set; }

        /// <summary>
        /// Advanced → Record logs: the legacy builds and stable's pkms write logs (the launcher passes SOMTUM_LOG and
        /// SOMTUM_LOG_DIR to what it starts), for a crash report. Off by default: it costs a little performance.
        /// </summary>
        [DataMember(Name = "logging")] public bool Logging { get; set; }

        /// <summary>Each installed legacy build: the download it came from (a new one means an update).</summary>
        [DataMember(Name = "legacy_installed")] public Dictionary<string, string> LegacyInstalled { get; set; }

        public bool UsePatcher => ResolvedPatcherMode != "off";

        /// <summary>Current effective mode, honouring <see cref="PatcherMode"/> or falling back to
        /// the legacy <see cref="WithPatcher"/> toggle.</summary>
        public string ResolvedPatcherMode
        {
            get
            {
                if (!string.IsNullOrEmpty(PatcherMode)
                    && (PatcherMode == "off" || PatcherMode == "stable" || PatcherMode == "experimental"))
                    return PatcherMode;
                return (WithPatcher ?? true) ? "stable" : "off";
            }
        }

        public static Settings Load()
        {
            try
            {
                if (File.Exists(Paths.Settings))
                    using (var stream = File.OpenRead(Paths.Settings))
                        return Normalise(Json.Read<Settings>(stream));
            }
            catch
            {
                // A broken settings file shouldn't stop the launcher: start fresh.
            }
            return Normalise(null);
        }

        private static Settings Normalise(Settings settings)
        {
            settings = settings ?? new Settings();
            if (settings.LegacyInstalled == null)
                settings.LegacyInstalled = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
            return settings;
        }

        public void Save()
        {
            try
            {
                Paths.Ensure(Paths.Root);
                var tmp = Paths.Settings + ".tmp";
                File.WriteAllText(tmp, Json.Write(this));
                if (File.Exists(Paths.Settings)) File.Delete(Paths.Settings);
                File.Move(tmp, Paths.Settings);
            }
            catch
            {
                // Not being able to remember a choice isn't worth an error.
            }
        }
    }
}
