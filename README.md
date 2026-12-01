# Somtum Launcher

One program to play on [somtum.fun](https://somtum.fun): **TumThai** (our lazer client), your own
**osu!(stable)** with our anti-cheat and the Relax/Autopilot patcher, and the **legacy** clients from 2008 to 2015.

> somtum.fun is a fan-run server. It is not affiliated with ppy Pty Ltd; osu! is a trademark of ppy Pty Ltd.

## From a terminal

Advanced options work without the window:

| | Windows | Linux |
|---|---|---|
| Find the ban flag in `osu!.db` | `somtum-launcher.exe --ban-flag` | `somtum ban-flag` |
| Remove it (keeps `osu!.db.bak`) | `somtum-launcher.exe --ban-flag --remove` | `somtum ban-flag --remove` |
| Export logs | `somtum-launcher.exe --export-logs` | `somtum export-logs` |
| Record logs | `somtum-launcher.exe --logging on\|off` | `somtum set logging on\|off` |

On Windows the prompt comes back before the output: use `start /wait somtum-launcher.exe ...` in cmd to wait for it.

## What it does

| Tab | Play does |
|---|---|
| TumThai | Installs TumThai's portable build once (into `%LocalAppData%\somtum\lazer`), then starts it. TumThai updates itself. A TumThai installed with its own installer is used instead. |
| Stable | Starts your own `osu!.exe` (installed from osu!'s website) on somtum.fun with pkms, our anti-cheat, through the Somtum Patcher's injector, with or without the Relax/Autopilot patcher. |
| Legacy | Downloads the chosen patched build the first time (into `%LocalAppData%\somtum\legacy\<build>`), then starts it. Remembers the last one. |
| Settings | Where osu!.exe is, the download folder, links. |

Everything comes from [dl.somtum.fun/manifest.json](https://dl.somtum.fun/manifest.json), the list
the website's download page uses too:

- **Stable** uses the Somtum Patcher listed there (`patcher`): the launcher downloads it when its version
  changes and unpacks pkms and its injector from it. So pkms updates without a new launcher, and the launcher
  itself carries no anti-cheat.
- **The launcher updates itself** from the list's `self` entry (`version`, `windows_x64.url`/`size`).

It keeps its files in `%LocalAppData%\somtum\` only, sends nothing anywhere except downloads from
dl.somtum.fun, and doesn't start with Windows.

## Linux

`linux/somtum` is the Linux launcher: one Python 3 file, with a window like the Windows launcher's (GTK 4).

```sh
curl -L https://dl.somtum.fun/launcher/somtum-linux-2.0.0 -o somtum
python3 somtum install      # ~/.local/bin/somtum, and "Somtum Launcher" and "TumThai" in the app menu, with our icons
somtum                      # the window: TumThai, Stable, Legacy (2008-2015), Settings
somtum lazer | somtum stable [--no-patcher] | somtum legacy [BUILD] | somtum legacy --list | somtum update
somtum menu                 # the old menu, in the terminal (or zenity)
```

**Requirements:** Python 3 and, for the window, GTK 4 for Python (GNOME desktops have it; libadwaita is used when
it's there). Without it, `somtum` says how to get it and falls back to the menu in the terminal (or zenity):

| Distribution | Install |
|---|---|
| Debian, Ubuntu, Mint | `sudo apt install python3-gi gir1.2-gtk-4.0` |
| Fedora | `sudo dnf install python3-gobject gtk4` |
| Arch, Manjaro | `sudo pacman -S python-gobject gtk4` |
| openSUSE | `sudo zypper install python3-gobject typelib-1_0-Gtk-4_0` |

- **The window:** the same layout and colours as on Windows: the somtum.fun logo and the pages on the left, Install /
  Update / Play, download progress with Cancel, and the launcher's own update ("Update launcher", then "Restart to
  finish"). Downloads and Wine run off the window's thread, so it never freezes. Settings: osu-winello's `osu-wine`
  (found by itself, or chosen), the Wine for the legacy clients (automatic, osu-winello's, the system's, or another),
  the data folder, "Check for updates" and "Add to app menu".
- **TumThai:** downloads the AppImage into `~/.local/share/somtum/lazer` and keeps it on the list's version (the
  AppImage doesn't update itself). From the app menu, `somtum lazer` shows the window only when there's a download.
- **Stable:** needs [osu-winello](https://github.com/NelloKudo/osu-winello) (it installs osu! with a Wine made
  for it). The launcher gets the Somtum Patcher from the list, has it unpack pkms and its injector
  (`osu-wine --wine somtum-patcher.exe --inject-only=0`), then runs the injector in osu-winello's prefix.
  **Not tested yet**: whether pkms and the patcher work under osu-winello's Wine.
- **Legacy:** the patched builds in `~/.local/share/somtum/legacy/<build>`, run with osu-winello's Wine (or the
  system's `wine`, or the one chosen in Settings). Tested: b337 runs and loads its pkms under Wine 10.
- **Icons:** `install` puts `somtum-launcher.png` and `tumthai.png` (48, 128, 256) into
  `~/.local/share/icons/hicolor/` and writes `fun.somtum.Launcher.desktop` and `fun.somtum.TumThai.desktop`
  (with `StartupWMClass`, so GNOME shows the window with its icon). An installed launcher brings these up to date by
  itself after an update, and replaces 1.0.0's entries (which had a generic icon).
- **The images** are in `linux/assets/` (the logo from `Somtum.Launcher/Assets/logo.png`, TumThai's icon from
  osu-tumthai's `lazer.ico`) and are embedded in the script, so it stays one file: after changing one, run
  `python3 linux/embed-assets.py`.

Release: bump `VERSION` in the script, copy it to `~/.cache/somtum-dist/launcher/somtum-linux`, set
`LAUNCHER_LINUX_VERSION` in `publish.py` and run it (the manifest's `self.linux_x64`).

## Installing on Linux from a distribution package

### Arch (AUR)

Two PKGBUILDs under [`linux/aur/`](linux/aur/):

```sh
# Binary from the GitHub release:
yay -S somtum-launcher-bin
# Or build from source (needs rust/cargo):
yay -S somtum-launcher
```

Both install the same binary at `/usr/bin/somtum`, the two `.desktop` entries, the AppStream
metainfo and the icons. The AUR package is built with the `packaged` cargo feature, so the
launcher never writes to `~/.local/bin` or `~/.local/share/applications` — update it with
`pacman`/`yay`.

### NixOS

A `flake.nix` at the repo root packages the launcher wrapped in `buildFHSEnv` so the Wine the
launcher downloads can find GL/Vulkan/audio/X11/Wayland/font libraries on NixOS:

```sh
nix run github:somtum-fun/somtum-launcher           # one-shot
nix build github:somtum-fun/somtum-launcher         # ./result/bin/somtum
nix develop github:somtum-fun/somtum-launcher       # cargo + deps for contributors
```

Or from a checkout: `nix run . -- lazer`, `nix build .`. Add the flake to your system config
for a permanent install. [nix-gaming](https://github.com/fufexan/nix-gaming) ships a Nix
`wine-osu` that is an alternative to Somtum's downloaded Wine; point Settings → "Run osu! with"
at your system `osu-wine` if you prefer theirs.

### Flatpak

Planned, later. The `packaged` feature already covers the launcher side; a Flatpak manifest
will live under `linux/flatpak/` once the publishing story is ready.

## Running osu!(stable) on Linux: Wine environments

Settings → "Run osu! with" (`somtum set wine-env auto|winello|somtum`):

- **Automatic** (default) — uses **osu-winello** when it's installed and its osu! folder is set
  up; otherwise falls back to **Somtum's Wine**.
- **osu-winello** — requires [osu-winello](https://github.com/NelloKudo/osu-winello) on PATH
  (or `~/.local/bin/osu-wine`). Install with the one-liner on their README.
- **Somtum's Wine** — downloaded on first use: NelloKudo's WineBuilder `wine-osu` (wow64), pinned
  by sha256 in our manifest and unpacked under `~/.local/share/somtum/wine`. `somtum wine install`
  does the whole thing in one go: downloads Wine, creates the prefix (wineboot + the winetricks
  verbs osu-winello uses: dotnet48, dotnet20, gdiplus_winxp, meiryo, dxvk, win10), fetches
  `osu!.exe` directly from `m1.ppy.sh/r/osu!.exe` and lets osu! self-update on first start — so
  no interactive installer. `somtum wine status` prints what would be used now and why.
  `somtum wine share-songs` symlinks osu-winello's Songs/Skins into Somtum's prefix (never
  deletes anything).

  **Needs `winetricks` on PATH.** The AUR packages pull it in automatically; the Nix flake ships
  it in the FHS env. On other distributions install it from your package manager
  (`apt install winetricks`, `dnf install winetricks`, …).

Options that are not usable in the launcher window are greyed with the reason (not installed,
installed but osu! not set up, not on ARM, Flatpak sandbox can't run host programs).

The legacy 2008–2015 builds use the same choice.

## Building

```sh
./build.sh   # Somtum.Launcher/bin/Release/somtum-launcher.exe, one file
```

It's a WPF app on .NET Framework 4.7.2 (in every Windows 10 and 11), and builds on Linux too with a .NET SDK
that has WindowsDesktop support.

## Publishing

Copy the exe to `dl.somtum.fun/launcher/somtum-launcher-<version>.exe` and add to `manifest.json`:

```json
"self": { "version": "1.0.0", "windows_x64": { "url": "https://dl.somtum.fun/launcher/somtum-launcher-1.0.0.exe", "size": 174592 } }
```

Bump `<Version>` in `Somtum.Launcher.csproj` for every release: launchers older than `self.version` offer the update.

## Contributing

Fork the repository, make your change and open a pull request. Our team believes in using AI as an
assistant, always under human review. Low-effort AI-generated ("slop") pull requests may be closed
without notice.

## Licence

MIT, see [LICENSE](LICENSE). The somtum.fun and TumThai logos are the server's own; osu! is a trademark of ppy Pty Ltd.
