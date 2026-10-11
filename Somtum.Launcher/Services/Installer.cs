using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Windows;
using Microsoft.Win32;

namespace Somtum.Launcher.Services
{
    /// <summary>
    /// Installing and uninstalling, for the per-user installer (SomtumLauncher-Setup.exe is this same
    /// program: run under a name with "setup" in it, or with --install, it installs itself). No
    /// administrator rights: %LocalAppData%\Programs\Somtum Launcher, Start menu and desktop shortcuts,
    /// and an entry in Windows' installed apps (HKCU) whose uninstall runs us with --uninstall.
    /// </summary>
    internal static class Installer
    {
        private const string app_name = "Somtum Launcher";
        private const string exe_name = "somtum-launcher.exe";
        private const string uninstall_key = @"Software\Microsoft\Windows\CurrentVersion\Uninstall\SomtumLauncher";

        public static string InstallFolder =>
            Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Programs", app_name);

        public static string InstalledExe => Path.Combine(InstallFolder, exe_name);

        private static string CurrentExe => Process.GetCurrentProcess().MainModule.FileName;

        private static string StartMenuShortcut =>
            Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Programs), app_name + ".lnk");

        private static string DesktopShortcut =>
            Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory), app_name + ".lnk");

        /// <summary>Whether this copy is the installed one.</summary>
        public static bool IsInstalledCopy =>
            string.Equals(Path.GetFullPath(CurrentExe), Path.GetFullPath(InstalledExe), StringComparison.OrdinalIgnoreCase);

        /// <summary>Whether this run should install (the setup download, or --install).</summary>
        public static bool ShouldInstall(string[] args) =>
            !IsInstalledCopy && !Paths.IsPortable
            && (args.Contains("--install") || Path.GetFileName(CurrentExe).IndexOf("setup", StringComparison.OrdinalIgnoreCase) >= 0);

        /// <summary>Installs (or updates the installed copy) and starts it. Returns false when it couldn't.</summary>
        public static bool Install()
        {
            try
            {
                Directory.CreateDirectory(InstallFolder);

                // An installed launcher that's open would keep its exe locked.
                foreach (var process in Process.GetProcessesByName(Path.GetFileNameWithoutExtension(exe_name)))
                {
                    using (process)
                    {
                        if (process.Id == Process.GetCurrentProcess().Id)
                            continue;
                        string path = null;
                        try { path = process.MainModule.FileName; } catch { }
                        if (path != null && string.Equals(Path.GetFullPath(path), Path.GetFullPath(InstalledExe), StringComparison.OrdinalIgnoreCase))
                        {
                            MessageBox.Show("Somtum Launcher is open. Close it, then run the installer again.", app_name, MessageBoxButton.OK, MessageBoxImage.Information);
                            return false;
                        }
                    }
                }

                File.Copy(CurrentExe, InstalledExe, true);
                Shortcut(StartMenuShortcut, InstalledExe);
                Shortcut(DesktopShortcut, InstalledExe);
                Register();

                Process.Start(new ProcessStartInfo(InstalledExe) { WorkingDirectory = InstallFolder, UseShellExecute = false });
                return true;
            }
            catch (Exception e)
            {
                MessageBox.Show($"Somtum Launcher couldn't be installed: {e.Message}", app_name, MessageBoxButton.OK, MessageBoxImage.Error);
                return false;
            }
        }

        /// <summary>Uninstalls: shortcuts, the installed-apps entry and the program; the downloaded clients if the player says so.</summary>
        public static void Uninstall()
        {
            if (MessageBox.Show("Uninstall Somtum Launcher?", app_name, MessageBoxButton.YesNo, MessageBoxImage.Question) != MessageBoxResult.Yes)
                return;

            var removeData = Directory.Exists(Paths.Root)
                && MessageBox.Show(
                    $"Also delete what it downloaded (TumThai, the legacy builds and their songs and scores)?\n\n{Paths.Root}",
                    app_name, MessageBoxButton.YesNo, MessageBoxImage.Question) == MessageBoxResult.Yes;

            foreach (var shortcut in new[] { StartMenuShortcut, DesktopShortcut })
            {
                try { if (File.Exists(shortcut)) File.Delete(shortcut); } catch { }
            }

            try { Registry.CurrentUser.DeleteSubKeyTree(uninstall_key, false); } catch { }

            // This exe is running: a hidden cmd removes the folder once it has closed.
            var targets = $"\"{InstallFolder}\"" + (removeData ? $" \"{Paths.Root}\"" : string.Empty);
            Process.Start(new ProcessStartInfo("cmd.exe",
                $"/c timeout /t 2 /nobreak >nul & rmdir /s /q {targets}")
            {
                CreateNoWindow = true,
                UseShellExecute = false,
                WindowStyle = ProcessWindowStyle.Hidden,
            });

            MessageBox.Show("Somtum Launcher is uninstalled.", app_name, MessageBoxButton.OK, MessageBoxImage.Information);
        }

        /// <summary>Keeps the installed-apps entry's version current (after a self-update).</summary>
        public static void RefreshVersion()
        {
            if (!IsInstalledCopy)
                return;
            try
            {
                using (var key = Registry.CurrentUser.OpenSubKey(uninstall_key, true))
                    key?.SetValue("DisplayVersion", App.Version.ToString(3));
            }
            catch
            {
                // Only the version shown in installed apps.
            }
        }

        private static void Register()
        {
            using (var key = Registry.CurrentUser.CreateSubKey(uninstall_key))
            {
                key.SetValue("DisplayName", app_name);
                key.SetValue("DisplayVersion", App.Version.ToString(3));
                key.SetValue("Publisher", "somtum.fun");
                key.SetValue("DisplayIcon", InstalledExe);
                key.SetValue("InstallLocation", InstallFolder);
                key.SetValue("UninstallString", $"\"{InstalledExe}\" --uninstall");
                key.SetValue("URLInfoAbout", "https://osu.blueskychan.dev/home/download");
                key.SetValue("NoModify", 1, RegistryValueKind.DWord);
                key.SetValue("NoRepair", 1, RegistryValueKind.DWord);
                key.SetValue("EstimatedSize", (int)(new FileInfo(InstalledExe).Length / 1024), RegistryValueKind.DWord);
            }
        }

        /// <summary>A .lnk through Windows' own shell object (no extra library).</summary>
        private static void Shortcut(string path, string target)
        {
            var shellType = Type.GetTypeFromProgID("WScript.Shell") ?? throw new InvalidOperationException("Windows' shell isn't available.");
            var shell = Activator.CreateInstance(shellType);
            var link = shellType.InvokeMember("CreateShortcut", BindingFlags.InvokeMethod, null, shell, new object[] { path });
            var linkType = link.GetType();
            linkType.InvokeMember("TargetPath", BindingFlags.SetProperty, null, link, new object[] { target });
            linkType.InvokeMember("WorkingDirectory", BindingFlags.SetProperty, null, link, new object[] { Path.GetDirectoryName(target) });
            linkType.InvokeMember("IconLocation", BindingFlags.SetProperty, null, link, new object[] { target + ",0" });
            linkType.InvokeMember("Description", BindingFlags.SetProperty, null, link, new object[] { "Play on somtum.fun" });
            linkType.InvokeMember("Save", BindingFlags.InvokeMethod, null, link, null);
        }
    }
}
