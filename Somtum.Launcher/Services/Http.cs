using System;
using System.IO;
using System.Net;
using System.Net.Http;
using System.Threading;
using System.Threading.Tasks;

namespace Somtum.Launcher.Services
{
    internal sealed class DownloadProgress
    {
        public long Received;
        public long Total;
        public double BytesPerSecond;

        public double Fraction => Total > 0 ? Math.Min(1, (double)Received / Total) : 0;

        public TimeSpan? Remaining => BytesPerSecond > 0 && Total > 0
            ? TimeSpan.FromSeconds((Total - Received) / BytesPerSecond)
            : (TimeSpan?)null;

        public override string ToString()
        {
            var text = $"{Fraction:P0} · {Received / 1048576.0:0} of {Total / 1048576.0:0} MB · {BytesPerSecond / 1048576.0:0.0} MB/s";
            if (Remaining is TimeSpan left)
                text += left.TotalHours >= 1 ? $" · {left:h\\:mm\\:ss} left" : $" · {left:m\\:ss} left";
            return text;
        }
    }

    internal static class Http
    {
        public static readonly HttpClient Client;

        static Http()
        {
            // .NET Framework 4.7.2 can default to old TLS on older Windows; dl. needs TLS 1.2.
            ServicePointManager.SecurityProtocol |= SecurityProtocolType.Tls12;
            Client = new HttpClient { Timeout = TimeSpan.FromMinutes(30) };
            Client.DefaultRequestHeaders.UserAgent.ParseAdd($"SomtumLauncher/{App.Version}");
        }

        /// <summary>
        /// Downloads <paramref name="url"/> to <paramref name="destination"/> (through a .part file, so a
        /// cut download never looks finished), checking the size the manifest gives.
        /// </summary>
        public static async Task DownloadAsync(string url, long expectedSize, string destination, IProgress<DownloadProgress> progress, CancellationToken token)
        {
            Paths.Ensure(Path.GetDirectoryName(destination));
            var part = destination + ".part";

            using (var response = await Client.GetAsync(url, HttpCompletionOption.ResponseHeadersRead, token).ConfigureAwait(false))
            {
                response.EnsureSuccessStatusCode();
                var total = response.Content.Headers.ContentLength ?? expectedSize;
                var report = new DownloadProgress { Total = total };
                var started = DateTime.UtcNow;
                var lastReport = DateTime.MinValue;

                using (var input = await response.Content.ReadAsStreamAsync().ConfigureAwait(false))
                using (var output = new FileStream(part, FileMode.Create, FileAccess.Write, FileShare.None, 81920, true))
                {
                    var buffer = new byte[81920];
                    int read;
                    while ((read = await input.ReadAsync(buffer, 0, buffer.Length, token).ConfigureAwait(false)) > 0)
                    {
                        await output.WriteAsync(buffer, 0, read, token).ConfigureAwait(false);
                        report.Received += read;

                        var now = DateTime.UtcNow;
                        if (now - lastReport > TimeSpan.FromMilliseconds(200))
                        {
                            report.BytesPerSecond = report.Received / Math.Max(0.001, (now - started).TotalSeconds);
                            progress?.Report(new DownloadProgress { Received = report.Received, Total = report.Total, BytesPerSecond = report.BytesPerSecond });
                            lastReport = now;
                        }
                    }
                }

                if (expectedSize > 0 && new FileInfo(part).Length != expectedSize)
                {
                    File.Delete(part);
                    throw new IOException("The download was incomplete. Please try again.");
                }
            }

            if (File.Exists(destination)) File.Delete(destination);
            File.Move(part, destination);
        }
    }
}
