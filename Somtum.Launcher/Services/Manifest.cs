using System;
using System.Collections.Generic;
using System.IO;
using System.Net.Http;
using System.Runtime.Serialization;
using System.Threading;
using System.Threading.Tasks;

namespace Somtum.Launcher.Services
{
    [DataContract]
    internal sealed class Download
    {
        [DataMember(Name = "url")] public string Url { get; set; }
        [DataMember(Name = "size")] public long Size { get; set; }
    }

    [DataContract]
    internal sealed class Versioned
    {
        [DataMember(Name = "version")] public string Version { get; set; }
        [DataMember(Name = "url")] public string Url { get; set; }
        [DataMember(Name = "size")] public long Size { get; set; }
    }

    [DataContract]
    internal sealed class LazerRelease
    {
        [DataMember(Name = "version")] public string Version { get; set; }
        [DataMember(Name = "windows_x64")] public Download WindowsInstaller { get; set; }
        [DataMember(Name = "windows_x64_portable")] public Download WindowsPortable { get; set; }
    }

    [DataContract]
    internal sealed class SelfRelease
    {
        [DataMember(Name = "version")] public string Version { get; set; }
        [DataMember(Name = "windows_x64")] public Download Windows { get; set; }
    }

    [DataContract]
    internal sealed class LegacyBuild
    {
        [DataMember(Name = "build")] public string Build { get; set; }
        [DataMember(Name = "year")] public int Year { get; set; }
        [DataMember(Name = "note")] public string Note { get; set; }
        [DataMember(Name = "url")] public string Url { get; set; }
        [DataMember(Name = "size")] public long Size { get; set; }
    }

    /// <summary>
    /// dl.somtum.fun/manifest.json: every download and its version (written by publish.py; the
    /// website's download page reads it too). Only the parts the launcher uses are read.
    /// </summary>
    [DataContract]
    internal sealed class Manifest
    {
        public const string Url = Server.ManifestUrl;

        /// <summary>The launcher itself (self-update).</summary>
        [DataMember(Name = "self")] public SelfRelease Self { get; set; }

        [DataMember(Name = "lazer")] public LazerRelease Lazer { get; set; }

        [DataMember(Name = "lazer_next")] public LazerRelease LazerNext { get; set; }

        /// <summary>Somtum Patcher: one exe with the Relax/Autopilot patcher, pkms and its injector inside.</summary>
        [DataMember(Name = "patcher")] public Versioned Patcher { get; set; }

        [DataMember(Name = "legacy")] public List<LegacyBuild> Legacy { get; set; }

        /// <summary>When this copy was fetched (null: from the cache, see <see cref="Loaded.CachedAt"/>).</summary>
        public DateTime FetchedAt { get; set; }

        public sealed class Loaded
        {
            public Manifest Manifest;
            /// <summary>Set when the server couldn't be reached and the saved copy is used.</summary>
            public DateTime? CachedAt;
            public string Error;
        }

        private static readonly TimeSpan cache_duration = TimeSpan.FromMinutes(30);

        /// <summary>
        /// The manifest: the saved copy while it's under 30 minutes old, otherwise a fresh one (saved for
        /// next time), or the saved copy of any age when the server can't be reached.
        /// </summary>
        public static async Task<Loaded> LoadAsync(bool force, CancellationToken token)
        {
            var cachedAt = File.Exists(Paths.ManifestCache) ? File.GetLastWriteTimeUtc(Paths.ManifestCache) : (DateTime?)null;

            if (!force && cachedAt != null && DateTime.UtcNow - cachedAt.Value < cache_duration)
            {
                var cached = ReadCache();
                if (cached != null)
                    return new Loaded { Manifest = cached };
            }

            try
            {
                var text = await Http.Client.GetStringAsync(Url).ConfigureAwait(false);
                token.ThrowIfCancellationRequested();
                var manifest = Json.Read<Manifest>(text) ?? throw new InvalidDataException("The download list is empty.");
                Paths.Ensure(Paths.Root);
                File.WriteAllText(Paths.ManifestCache, text);
                return new Loaded { Manifest = manifest };
            }
            catch (Exception e) when (e is HttpRequestException || e is IOException || e is TaskCanceledException || e is SerializationException || e is InvalidDataException)
            {
                var cached = ReadCache();
                return new Loaded { Manifest = cached, CachedAt = cached != null ? cachedAt : null, Error = e.Message };
            }
        }

        private static Manifest ReadCache()
        {
            try
            {
                using (var stream = File.OpenRead(Paths.ManifestCache))
                    return Json.Read<Manifest>(stream);
            }
            catch
            {
                return null;
            }
        }
    }
}
