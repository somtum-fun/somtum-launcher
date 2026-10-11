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

        /// <summary>Load the Relax/Autopilot patcher with stable (on by default, as the patcher does).</summary>
        [DataMember(Name = "with_patcher")] public bool? WithPatcher { get; set; }

        /// <summary>The legacy build launched last, picked again next time.</summary>
        [DataMember(Name = "last_legacy_build")] public string LastLegacyBuild { get; set; }

        /// <summary>The tab open when the launcher was closed.</summary>
        [DataMember(Name = "last_tab")] public string LastTab { get; set; }

        /// <summary>The Somtum Patcher version unpacked in stable\.</summary>
        [DataMember(Name = "patcher_version")] public string PatcherVersion { get; set; }

        /// <summary>Each installed legacy build: the download it came from (a new one means an update).</summary>
        [DataMember(Name = "legacy_installed")] public Dictionary<string, string> LegacyInstalled { get; set; }

        public bool UsePatcher => WithPatcher ?? true;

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
