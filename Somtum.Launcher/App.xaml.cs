using System;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Threading;
using System.Windows;
using Somtum.Launcher.Services;

namespace Somtum.Launcher
{
    public partial class App : Application
    {
        public static readonly Version Version = Assembly.GetExecutingAssembly().GetName().Version;

        private Mutex singleInstance;

        private void OnStartup(object sender, StartupEventArgs e)
        {
            // Advanced options from a terminal: no window.
            if (Cli.IsCommand(e.Args))
            {
                Shutdown(Cli.Run(e.Args));
                return;
            }

            // The installer is this program: SomtumLauncher-Setup.exe (or --install) installs, --uninstall
            // (from Windows' installed apps) uninstalls.
            if (e.Args.Contains("--uninstall"))
            {
                Installer.Uninstall();
                Shutdown();
                return;
            }

            if (Installer.ShouldInstall(e.Args))
            {
                Installer.Install();
                Shutdown();
                return;
            }

            Installer.RefreshVersion();

            Log.Start();
            AppDomain.CurrentDomain.UnhandledException += (_, args) => Log.Info("CRASH " + args.ExceptionObject);
            DispatcherUnhandledException += (_, args) => Log.Error("unhandled (window)", args.Exception);

            // One launcher at a time: a second one would fight over the same downloads.
            singleInstance = new Mutex(true, Server.SingleInstance, out var first);
            if (!first)
            {
                MessageBox.Show(Server.AppName + " is already open.", Server.AppName, MessageBoxButton.OK, MessageBoxImage.Information);
                Shutdown();
                return;
            }

            // A previous self-update leaves nothing behind when it worked; clear what a failed one left.
            try
            {
                if (Directory.Exists(Paths.Pending)) Directory.Delete(Paths.Pending, true);
            }
            catch
            {
                // In use: the next start clears it.
            }

            // Files an update had to move aside because they were in use.
            Zip.CleanMovedAside(Paths.Legacy);
            Zip.CleanMovedAside(Paths.Lazer);

            new MainWindow().Show();
        }

        protected override void OnExit(ExitEventArgs e)
        {
            singleInstance?.Dispose();
            base.OnExit(e);
        }
    }
}
