# Somtum Launcher

One program to play on [somtum.fun](https://osu.blueskychan.dev): **TumThai** (our lazer client), your own
**osu!(stable)** with our anti-cheat and the Relax/Autopilot patcher, and the **legacy** clients from 2008 to 2015.

> somtum.fun is a fan-run server. It is not affiliated with ppy Pty Ltd; osu! is a trademark of ppy Pty Ltd.

## What it does

| Tab | Play does |
|---|---|
| TumThai | Installs TumThai's portable build once (into `%LocalAppData%\somtum\lazer`), then starts it. TumThai updates itself. A TumThai installed with its own installer is used instead. |
| Stable | Starts your own `osu!.exe` (installed from osu!'s website) on somtum.fun with pkms, our anti-cheat, through the Somtum Patcher's injector, with or without the Relax/Autopilot patcher. |
| Legacy | Downloads the chosen patched build the first time (into `%LocalAppData%\somtum\legacy\<build>`), then starts it. Remembers the last one. |
| Settings | Where osu!.exe is, the download folder, links. |

Everything comes from [dl.blueskychan.dev/manifest.json](https://dl.blueskychan.dev/manifest.json), the list
the website's download page uses too:

- **Stable** uses the Somtum Patcher listed there (`patcher`): the launcher downloads it when its version
  changes and unpacks pkms and its injector from it. So pkms updates without a new launcher, and the launcher
  itself carries no anti-cheat.
- **The launcher updates itself** from the list's `self` entry (`version`, `windows_x64.url`/`size`).

It keeps its files in `%LocalAppData%\somtum\` only, sends nothing anywhere except downloads from
dl.blueskychan.dev, and doesn't start with Windows.

## Linux

`linux/somtum` is the Linux launcher: one Python 3 script (nothing to install besides Python).

```sh
curl -L https://dl.blueskychan.dev/launcher/somtum-linux-1.0.0 -o somtum
python3 somtum install      # ~/.local/bin/somtum, and "Somtum Launcher" and "TumThai" in the app menu
somtum                      # a menu (zenity from the app menu when it's installed)
somtum lazer | somtum stable [--no-patcher] | somtum legacy [BUILD] | somtum legacy --list | somtum update
```

- **TumThai:** downloads the AppImage into `~/.local/share/somtum/lazer` and keeps it on the list's version (the
  AppImage doesn't update itself).
- **Stable:** needs [osu-winello](https://github.com/NelloKudo/osu-winello) (it installs osu! with a Wine made
  for it). The launcher gets the Somtum Patcher from the list, has it unpack pkms and its injector
  (`osu-wine --wine somtum-patcher.exe --inject-only=0`), then runs the injector in osu-winello's prefix.
  **Not tested yet**: whether pkms and the patcher work under osu-winello's Wine.
- **Legacy:** the patched builds in `~/.local/share/somtum/legacy/<build>`, run with osu-winello's Wine (or the
  system's `wine`). Tested: b337 runs and loads its pkms under Wine 10.

Release: bump `VERSION` in the script, copy it to `~/.cache/somtum-dist/launcher/somtum-linux`, set
`LAUNCHER_LINUX_VERSION` in `publish.py` and run it (the manifest's `self.linux_x64`).

## Building

```sh
./build.sh   # Somtum.Launcher/bin/Release/somtum-launcher.exe, one file
```

It's a WPF app on .NET Framework 4.7.2 (in every Windows 10 and 11), and builds on Linux too with a .NET SDK
that has WindowsDesktop support.

## Publishing

Copy the exe to `dl.blueskychan.dev/launcher/somtum-launcher-<version>.exe` and add to `manifest.json`:

```json
"self": { "version": "1.0.0", "windows_x64": { "url": "https://dl.blueskychan.dev/launcher/somtum-launcher-1.0.0.exe", "size": 174592 } }
```

Bump `<Version>` in `Somtum.Launcher.csproj` for every release: launchers older than `self.version` offer the update.

## Contributing

Fork the repository, make your change and open a pull request. Our team believes in using AI as an
assistant, always under human review. Low-effort AI-generated ("slop") pull requests may be closed
without notice.
