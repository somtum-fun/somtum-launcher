using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Navigation;
using Microsoft.Win32;
using Somtum.Launcher.Services;

namespace Somtum.Launcher
{
    public partial class MainWindow : Window
    {
        private readonly Settings settings = Settings.Load();
        private Manifest manifest;
        private CancellationTokenSource busy;

        /// <summary>One entry of the legacy list.</summary>
        private sealed class LegacyItem
        {
            public LegacyBuild Entry;
            public string Build => Entry.Build;
            public override string ToString() => Entry.Year > 0 ? $"{Entry.Year}  ·  {Entry.Build}" : Entry.Build;
        }

        public MainWindow()
        {
            InitializeComponent();
            VersionText.Text = $"{Server.AppName} {App.Version.ToString(3)}";
            SettingsDataPath.Text = Paths.Root;
            VersionText.Text += Paths.IsPortable ? " (portable)" : Installer.IsInstalledCopy ? string.Empty : " (not installed)";
            PatcherBox.IsChecked = settings.UsePatcher;
            LoggingBox.IsChecked = settings.Logging;
            // Advanced starts folded, unless logging is on (so it's plain that it is).
            if (settings.Logging)
                OnAdvanced(null, null);

            // TumThai!Next used to have a tab of its own: it's TumThai's other stream now.
            if (settings.LastTab == "lazer_next")
            {
                settings.LastTab = "lazer";
                settings.LazerStream = "next";
            }
            LazerStreamList.SelectedIndex = settings.LazerNext ? 1 : 0;

            switch (settings.LastTab)
            {
                case "stable": NavStable.IsChecked = true; break;
                case "legacy": NavLegacy.IsChecked = true; break;
                case "settings": NavSettings.IsChecked = true; break;
                default: NavLazer.IsChecked = true; break;
            }
        }

        private async void OnLoaded(object sender, RoutedEventArgs e)
        {
            RefreshAll();
            await LoadManifestAsync(false);
            await MaybeSelfUpdateAsync();
        }

        /// <summary>
        /// If the manifest says a newer launcher is out, download and apply it right away instead
        /// of waiting for the player to notice the "Update to X.Y.Z" button in the corner. The
        /// manual button stays (it's still useful when auto-update fails or the player dismissed
        /// the first attempt). The game-side components (TumThai, Patcher+pkms, legacy clients)
        /// already self-check on their own: TumThai has Velopack, Patcher is re-downloaded by
        /// StableClient.PrepareAsync when its manifest version differs from the saved one on
        /// every Play, legacy clients get a per-build state in the list. So the one thing that
        /// isn't automatic without this is the launcher itself — exactly the entry point that
        /// needs to be current to keep every other check honest.
        /// </summary>
        private async Task MaybeSelfUpdateAsync()
        {
            if (manifest == null || !SelfUpdater.IsAvailable(manifest))
                return;
            var latest = SelfUpdater.Latest(manifest);
            await Run(async token =>
            {
                SetStatus($"Updating the launcher to {latest.ToString(3)}...");
                try
                {
                    await SelfUpdater.UpdateAsync(manifest, DownloadProgress(), token);
                    SetStatus("Restarting...");
                    Application.Current.Shutdown();
                }
                catch
                {
                    // Keep the player in a usable state: the manual "Update" button is still
                    // visible so they can retry. The next launch will try again anyway.
                    SetStatus("Couldn't auto-update the launcher. Press the Update button to try again.", true);
                }
            });
        }

        // ── The download list ───────────────────────────────────────────────────────────────

        private async Task LoadManifestAsync(bool force)
        {
            SetStatus("Checking for updates...");
            var loaded = await Manifest.LoadAsync(force, CancellationToken.None);
            manifest = loaded.Manifest;

            if (manifest == null)
                SetStatus("Can't reach the update server. You can still play what's already installed.", true);
            else if (loaded.CachedAt is DateTime cachedAt)
                SetStatus($"Can't reach the update server: using the list from {cachedAt.ToLocalTime():d MMM, HH:mm}.", true);
            else
                SetStatus("");

            UpdateButton.Visibility = SelfUpdater.IsAvailable(manifest) ? Visibility.Visible : Visibility.Collapsed;
            if (UpdateButton.Visibility == Visibility.Visible)
                UpdateButton.Content = $"Update to {SelfUpdater.Latest(manifest).ToString(3)}";

            FillLegacyList();
            RefreshAll();
        }

        private void RefreshAll()
        {
            RefreshLazer();
            RefreshStable();
            RefreshLegacy();
            var osu = StableClient.FindOsu(settings);
            SettingsOsuPath.Text = osu ?? "Not found yet";
        }

        // ── TumThai ─────────────────────────────────────────────────────────────────────────

        private void RefreshLazer()
        {
            bool next = settings.LazerNext;
            string name = LazerClient.Name(next);
            LazerBlurb.Text = next ? Server.LazerNextBlurb : Server.LazerBlurb;
            if (LazerClient.GetInstalledExe(next) != null)
            {
                LazerState.Text = LazerClient.IsInstalledByItsOwnInstaller(next)
                    ? "Installed. It updates itself."
                    : "Installed (an older portable copy). It updates itself.";
                LazerButton.Content = "Play";
            }
            else
            {
                var size = (next ? manifest?.LazerNext : manifest?.Lazer)?.WindowsInstaller?.Size ?? 0;
                string download = size > 0 ? $"a {Mb(size)} download" : "a download";
                LazerState.Text = LazerClient.OtherStreamInstalled(next)
                    ? $"{LazerClient.Name(!next)} is installed. Switching to {name} is {download}, then it replaces it (same account, beatmaps and scores)."
                    : $"Not installed yet: {download}, installed like any app (Start menu, installed apps).";
                LazerButton.Content = LazerClient.OtherStreamInstalled(next) ? "Switch" : "Install";
            }
        }

        private void OnLazerStreamPicked(object sender, SelectionChangedEventArgs e)
        {
            if (LazerState == null) return; // still building the window
            var stream = (string)((ComboBoxItem)LazerStreamList.SelectedItem).Tag;
            if (stream == (settings.LazerNext ? "next" : "tumthai")) return;
            settings.LazerStream = stream;
            settings.Save();
            RefreshLazer();
        }

        private async void OnLazer(object sender, RoutedEventArgs e)
        {
            bool next = settings.LazerNext;
            string name = LazerClient.Name(next);
            await Run(async token =>
            {
                if (LazerClient.GetInstalledExe(next) == null)
                {
                    SetStatus($"Downloading {name}...");
                    await LazerClient.InstallAsync(manifest, DownloadProgress(), new Progress<string>(text => SetStatus(text)), token, next);
                }

                SetStatus($"Starting {name}...");
                LazerClient.Launch(next);
                Launched(name);
            });
            RefreshLazer();
        }

        // ── Stable ──────────────────────────────────────────────────────────────────────────

        private void RefreshStable()
        {
            var osu = StableClient.FindOsu(settings);
            StablePath.Text = osu != null ? $"osu! found: {osu}" : "osu!.exe wasn't found. Choose where it is:";
            StablePath.Foreground = osu != null ? (Brush)FindResource("Text") : (Brush)FindResource("Error");
        }

        private void OnPatcherToggle(object sender, RoutedEventArgs e)
        {
            bool on = PatcherBox.IsChecked == true;
            settings.WithPatcher = on;
            // Keep PatcherMode in sync so a future upgrade to the tri-state UI reads something sensible.
            settings.PatcherMode = on ? "stable" : "off";
            settings.Save();
        }

        private void OnPickOsu(object sender, RoutedEventArgs e)
        {
            var dialog = new OpenFileDialog
            {
                Title = "Choose osu!.exe",
                Filter = "osu!.exe|osu!.exe|Programs (*.exe)|*.exe",
                FileName = "osu!.exe",
            };
            if (dialog.ShowDialog(this) != true) return;

            settings.OsuPath = dialog.FileName;
            settings.Save();
            RefreshAll();
        }

        private async void OnStable(object sender, RoutedEventArgs e)
        {
            var osu = StableClient.FindOsu(settings);
            if (osu == null)
            {
                OnPickOsu(sender, e);
                osu = StableClient.FindOsu(settings);
                if (osu == null) return;
            }

            if (StableClient.IsOsuRunning())
            {
                SetStatus("osu! is already running. Close it, then press Play.", true);
                return;
            }

            await Run(async token =>
            {
                if (StableClient.NeedsUpdate(manifest, settings))
                    SetStatus("Getting the latest patcher...");
                await StableClient.PrepareAsync(manifest, settings, DownloadProgress(), token);

                SetStatus("Starting osu!...");
                await StableClient.LaunchAsync(osu, settings.UsePatcher, settings);
                Launched("osu!");
            });
        }

        // ── Legacy ──────────────────────────────────────────────────────────────────────────

        private void FillLegacyList()
        {
            var items = (manifest?.Legacy ?? Enumerable.Empty<LegacyBuild>())
                .Select(entry => new LegacyItem { Entry = entry })
                .ToList();

            // Installed builds no longer in the list (or no list at all) can still be played.
            foreach (var build in LegacyClient.InstalledBuilds())
            {
                if (!items.Any(i => string.Equals(i.Build, build, StringComparison.OrdinalIgnoreCase)))
                    items.Add(new LegacyItem { Entry = new LegacyBuild { Build = build, Note = "Installed, no longer in the download list." } });
            }

            var previous = (LegacyList.SelectedItem as LegacyItem)?.Build ?? settings.LastLegacyBuild;
            LegacyList.ItemsSource = items;
            LegacyList.SelectedItem = items.FirstOrDefault(i => string.Equals(i.Build, previous, StringComparison.OrdinalIgnoreCase))
                                      ?? items.FirstOrDefault();
        }

        private LegacyItem SelectedLegacy => LegacyList.SelectedItem as LegacyItem;

        private void OnLegacyPicked(object sender, SelectionChangedEventArgs e) => RefreshLegacy();

        private void RefreshLegacy()
        {
            var item = SelectedLegacy;
            if (item == null)
            {
                LegacyNote.Text = manifest == null ? "The list of builds will show once the update server can be reached." : "";
                LegacyState.Text = "";
                LegacyButton.IsEnabled = false;
                LegacyFolderButton.IsEnabled = false;
                return;
            }

            LegacyNote.Text = item.Entry.Note ?? "";
            var installed = LegacyClient.IsInstalled(item.Build);
            LegacyFolderButton.IsEnabled = installed;
            LegacyButton.IsEnabled = busy == null && (installed || item.Entry.Url != null);

            if (installed && LegacyClient.IsOutdated(item.Entry, settings))
                LegacyState.Text = $"Installed. An update is ready ({Mb(item.Entry.Size)}); Play gets it first.";
            else if (installed)
                LegacyState.Text = "Installed.";
            else
                LegacyState.Text = item.Entry.Size > 0 ? $"Not downloaded yet: {Mb(item.Entry.Size)}." : "Not downloaded yet.";

            LegacyButton.Content = installed ? "Play" : "Download and play";
        }

        private async void OnLegacy(object sender, RoutedEventArgs e)
        {
            var item = SelectedLegacy;
            if (item == null) return;

            if (LegacyClient.IsRunning(item.Build))
            {
                SetStatus($"{item.Build} is already running.", true);
                return;
            }

            await Run(async token =>
            {
                if (item.Entry.Url != null && (!LegacyClient.IsInstalled(item.Build) || LegacyClient.IsOutdated(item.Entry, settings)))
                {
                    SetStatus($"Downloading {item.Build}...");
                    await LegacyClient.InstallAsync(item.Entry, settings, DownloadProgress(), ExtractProgress($"Unpacking {item.Build}..."), token);
                }

                settings.LastLegacyBuild = item.Build;
                settings.Save();

                SetStatus($"Starting {item.Build}...");
                LegacyClient.Launch(item.Build, settings);
                Launched(item.Build);
            });
            RefreshLegacy();
        }

        private void OnLegacyFolder(object sender, RoutedEventArgs e)
        {
            if (SelectedLegacy is LegacyItem item && LegacyClient.IsInstalled(item.Build))
                LegacyClient.OpenFolder(item.Build);
        }

        // ── Settings ────────────────────────────────────────────────────────────────────────

        private void OnOpenData(object sender, RoutedEventArgs e)
        {
            Paths.Ensure(Paths.Root);
            Process.Start(new ProcessStartInfo("explorer.exe", $"\"{Paths.Root}\"") { UseShellExecute = true });
        }

        private async void OnRefresh(object sender, RoutedEventArgs e) => await LoadManifestAsync(true);

        private void OnAdvanced(object sender, RoutedEventArgs e)
        {
            bool open = AdvancedPanel.Visibility != Visibility.Visible;
            AdvancedPanel.Visibility = open ? Visibility.Visible : Visibility.Collapsed;
            AdvancedButton.Content = open ? "Advanced options  ▴" : "Advanced options  ▾";
        }

        private void OnLoggingToggle(object sender, RoutedEventArgs e)
        {
            settings.Logging = LoggingBox.IsChecked == true;
            settings.Save();
            Log.Info("Record logs: " + (settings.Logging ? "on" : "off"));
        }

        private async void OnExportLogs(object sender, RoutedEventArgs e)
        {
            await Run(async token =>
            {
                SetStatus("Collecting the logs...");
                var path = await Task.Run(() => LogExport.Create(settings), token);
                SetStatus($"Logs saved to {path}. Send that file with your report.");
                Process.Start(new ProcessStartInfo("explorer.exe", $"/select,\"{path}\"") { UseShellExecute = true });
            });
        }

        private List<string> banFlagged = new List<string>();

        private async void OnCheckBanFlag(object sender, RoutedEventArgs e)
        {
            await Run(async token =>
            {
                SetStatus("Looking for a ban flag...");
                banFlagged = await Task.Run(() => OsuDatabase.FindFlagged(settings), token);
                ClearBanFlagButton.Visibility = banFlagged.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
                SetStatus(banFlagged.Count > 0
                    ? $"Found a ban flag in {banFlagged.Count} osu! folder(s). Press Remove the ban flag to clear it."
                    : "No ban flag found.");
            });
        }

        private async void OnClearBanFlag(object sender, RoutedEventArgs e)
        {
            await Run(async token =>
            {
                if (StableClient.IsOsuRunning())
                {
                    SetStatus("Close osu! first: it writes osu!.db again when it exits.", true);
                    return;
                }

                await Task.Run(() => banFlagged.ForEach(OsuDatabase.Clear), token);
                var count = banFlagged.Count;
                banFlagged = new List<string>();
                ClearBanFlagButton.Visibility = Visibility.Collapsed;
                SetStatus($"Ban flag removed from {count} osu! folder(s). A backup is next to each, as osu!.db.bak.");
            });
        }

        private void OnLink(object sender, RequestNavigateEventArgs e)
        {
            Process.Start(new ProcessStartInfo(e.Uri.AbsoluteUri) { UseShellExecute = true });
            e.Handled = true;
        }

        private async void OnUpdateLauncher(object sender, RoutedEventArgs e)
        {
            await Run(async token =>
            {
                SetStatus("Downloading the new launcher...");
                await SelfUpdater.UpdateAsync(manifest, DownloadProgress(), token);
                SetStatus("Restarting...");
                Application.Current.Shutdown();
            });
        }

        // ── Running a job (one at a time) ───────────────────────────────────────────────────

        private async Task Run(Func<CancellationToken, Task> job)
        {
            if (busy != null) return;
            busy = new CancellationTokenSource();
            SetBusy(true);

            try
            {
                await job(busy.Token);
            }
            catch (OperationCanceledException)
            {
                SetStatus("Cancelled.");
            }
            catch (LaunchFailedException ex)
            {
                Log.Error("launch", ex);
                SetStatus(ex.Message, true);
            }
            catch (Exception ex)
            {
                Log.Error("job", ex);
                SetStatus(ex.Message, true);
            }
            finally
            {
                busy.Dispose();
                busy = null;
                SetBusy(false);
            }
        }

        private void SetBusy(bool isBusy)
        {
            LazerButton.IsEnabled = !isBusy;
            StableButton.IsEnabled = !isBusy;
            UpdateButton.IsEnabled = !isBusy;
            LegacyList.IsEnabled = !isBusy;
            if (!isBusy) ProgressRow.Visibility = Visibility.Collapsed;
            RefreshLegacy();
        }

        private IProgress<DownloadProgress> DownloadProgress() => new Progress<DownloadProgress>(p =>
        {
            ProgressRow.Visibility = Visibility.Visible;
            CancelButton.IsEnabled = true;
            Progress.IsIndeterminate = p.Total <= 0;
            Progress.Value = p.Fraction;
            ProgressText.Text = p.ToString();
        });

        private IProgress<double> ExtractProgress(string message) => new Progress<double>(fraction =>
        {
            SetStatus(message);
            ProgressRow.Visibility = Visibility.Visible;
            CancelButton.IsEnabled = false; // half-unpacked folders are worse than waiting a moment
            Progress.IsIndeterminate = false;
            Progress.Value = fraction;
            ProgressText.Text = $"{fraction:P0}";
        });

        private void Launched(string what)
        {
            SetStatus($"{what} is starting. Have fun!");
            WindowState = WindowState.Minimized;
        }

        private void OnCancel(object sender, RoutedEventArgs e) => busy?.Cancel();

        private void SetStatus(string text, bool error = false)
        {
            if (!Dispatcher.CheckAccess())
            {
                Dispatcher.Invoke(() => SetStatus(text, error));
                return;
            }
            StatusText.Text = text;
            StatusText.Foreground = (Brush)FindResource(error ? "Error" : "Muted");
            if (error)
                Log.Info("Shown: " + text);
        }

        private static string Mb(long bytes) => $"{bytes / 1048576.0:0} MB";

        // ── Window ──────────────────────────────────────────────────────────────────────────

        private void OnNav(object sender, RoutedEventArgs e)
        {
            if (PageLazer == null) return; // still building the window
            var tab = (string)((RadioButton)sender).Tag;
            PageLazer.Visibility = tab == "lazer" ? Visibility.Visible : Visibility.Collapsed;
            PageStable.Visibility = tab == "stable" ? Visibility.Visible : Visibility.Collapsed;
            PageLegacy.Visibility = tab == "legacy" ? Visibility.Visible : Visibility.Collapsed;
            PageSettings.Visibility = tab == "settings" ? Visibility.Visible : Visibility.Collapsed;
            settings.LastTab = tab;
        }

        private void OnDrag(object sender, MouseButtonEventArgs e)
        {
            if (e.ButtonState == MouseButtonState.Pressed) DragMove();
        }

        private void OnMinimise(object sender, RoutedEventArgs e) => WindowState = WindowState.Minimized;

        private void OnClose(object sender, RoutedEventArgs e) => Close();

        private void OnClosing(object sender, CancelEventArgs e)
        {
            busy?.Cancel();
            settings.Save();
        }
    }
}
