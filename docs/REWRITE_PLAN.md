# Somtum Launcher rewrite: Rust for modern systems, C for old Windows

Private: it names the anti-cheat, so it lives here and not in the public `somtum-patcher` repo next to
`LAUNCHER_PLAN.md` (which describes the 1.0 launcher that exists today).

## Status (2026-11-07)

- Step 1: owner (2026-11-07): **no one plays on Windows XP yet**, so Classic waits until someone does.
- Step 2: **done on somtum-build, not published yet.** `publish.py` writes `sha256` next to every `size` and
  refuses to write a manifest with a download missing either (backup: `publish.py.bak-20261107-sha256`).
  Checked with a dry run into a temporary folder. The schema is `docs/manifest.schema.json`.
- Step 3: **done** in `rust/` (see its README): every command of the Python script, same settings, folders and
  menu entries; downloads resume and check `sha256`. 8 unit tests; smoke-tested against dl.blueskychan.dev
  (list, legacy download/unpack/start with a stand-in Wine, interrupted TumThai download resumed, update,
  install, ban-flag, export-logs). 2.2 MB, needs only glibc.
- Step 4: **the window is done** (iced 0.13, software rendering: no GPU driver, GTK or Python). Same layout, colours
  and pages as the GTK window; downloads show progress and can be cancelled; `somtum lazer` from the app menu
  opens the window when there's a download to do. Checked under Xvfb with screenshots and clicks.
  `rust/build.sh` (somtum-build) builds somtum.fun + Dev, x86_64 + aarch64, against glibc 2.28 (runs on Debian 10,
  Ubuntu 20.04, Fedora 41; ~8 MB, needs only glibc), plus `linux/bootstrap.py` per server.
- **Release design (not released yet):** `self.linux_x64` is what every Python launcher updates to (on ARM too) and
  what the download page runs (`python3 somtum-linux-<v> install`), so from 2.0 it is `linux/bootstrap.py`: it fetches
  `self.linux_x86_64` / `self.linux_aarch64` (the Rust binaries; size + sha256 checked), puts it in its own place
  and runs it. Tested: `python3 somtum-linux-2.0.0 install` ends with the Rust launcher in ~/.local/bin and the menu
  entries. `publish.py` has `LAUNCHER_LINUX_RUST` (False = the Python script as before); dry runs of both match.
- **Released on dev (dl.blueskychan.dev) 2026-11-07 as Linux 2.0.0.** For a new version: on somtum-build `cd ~/launcher-rs/rust && ./build.sh`, set `LAUNCHER_LINUX_RUST = True` and the dev
  `LAUNCHER_LINUX_VERSION = '2.0.0'` in publish.py, publish dev. Later, the download page can offer the binary directly
  (`chmod +x` + `./somtum-linux-... install`) instead of the python3 line.
- **2.1.0 on dev (2026-11-08):** Play buttons show "Running" and grey out while that game runs (TumThai: its
  AppImage's APPIMAGE / tumthai.exe; osu!: stable and legacy). **Windows build (step 5) as a test download**:
  `launcher/somtum-launcher-rs-dev-2.1.0.exe`, manifest `self.windows_x86_64` (the WPF launcher's `windows_x64*` entries
  are untouched, so nobody updates into it yet). Same folder and settings keys as the WPF launcher (`osu_path`,
  `patcher_mode`), TumThai through its Velopack installer, stable through the Patcher's `--launch` (Patcher 1.5.38+),
  self-update by renaming the running exe, installer/shortcuts/installed-apps entry, `--uninstall`. Checked under Wine 10.
  Note: under a Wine prefix without fonts the text doesn't show (iced's own font isn't used as a fallback); real
  Windows always has Segoe UI.
- Next for Windows: try it on real Windows, then switch `self.windows_x64*` to it (and the download page's Setup /
  portable files).

## Why

Today there are two launchers that do the same job:

| | Windows | Linux |
|---|---|---|
| Code | `Somtum.Launcher/` (WPF, .NET Framework 4.7.2, ~2.9k lines C#/XAML) | `linux/somtum` (one Python script, ~4.3k lines, GTK 4 through PyGObject) |
| Runs on | Windows 7 SP1 and later | Linux with Python 3 and GTK 4 for Python |

Problems:

- **Linux install pain.** The script needs only Python's standard library plus PyGObject, but PyGObject is the
  hard part: `pip install PyGObject` compiles against cairo and gobject-introspection headers and fails on
  many machines; the distro packages have a different name on every distro, and older distros have no GTK 4.
- **Every feature is written twice** (stream picker, ban-flag tool, log export, OpenTabletDriver relay,
  steam-run, ...), in two languages.
- **Windows XP is not covered.** pkms 0.9.9 and the patched legacy builds run on XP, but the launcher
  (.NET Framework 4.7.2) does not, so XP players install legacy builds by hand.

## The split

| Launcher | Language | Systems | Clients it handles |
|---|---|---|---|
| **Somtum Launcher** (main) | Rust | Windows 10+ (x64), Linux (x86_64, aarch64) | TumThai (+ TumThai!Next), stable, legacy |
| **Somtum Launcher Classic** | C (Win32 + BearSSL) | Windows XP SP3 through 8.1 (x86) | legacy builds only |

Why the line is drawn there:

- Rust's standard library supports Windows 10 and later (the Windows 7 target is community-supported, tier 3).
- Windows XP's built-in TLS can't connect to Cloudflare, so anything that runs on XP has to carry its own TLS.
  pkms already does that with BearSSL; Classic reuses that code. .NET (any version) on XP uses the system TLS,
  which is why C# is not an option for Classic.
- TumThai needs Windows 10+ anyway, and modern stable on XP is not something we support, so Classic only needs
  the legacy builds.

The two launchers **share data formats, not code**: both read `manifest.json` and `legacy-files.json` from dl.

## Rules

1. **Classic stays small.** Feature list below is the whole list. New features go in the main launcher only.
   If Classic starts growing, we are maintaining two launchers again.
2. **No pkms detail in UI, logs or errors** (same hard rules as `LAUNCHER_PLAN.md`): "Launch failed, please try
   again" and a Discord pointer. Classic links pkms's TLS code, so its repo stays private.
3. **Files only in the launcher's own data folder**: `%LocalAppData%\somtum\` on Windows (Classic on XP:
   `%USERPROFILE%\Local Settings\Application Data\somtum\`, what `CSIDL_LOCAL_APPDATA` returns),
   `$XDG_DATA_HOME/somtum` (default `~/.local/share/somtum`) on Linux. Same layout as today, so existing installs
   carry over without re-downloading.
4. **Dev and prod from one source**: a build-time switch (`SOMTUM_SERVER=dev`, a Cargo feature for Rust, a
   `-DSOMTUM_DEV` define for C) picks host, names and data folder (`somtum-dev`), like `Services/Server.cs` today.
5. **No telemetry, nothing starts with the computer.**
6. **Brand**: "Somtum Launcher" / "Somtum Launcher Classic", never "osu!..." (trademark C&D, 2026-10-06).

## Shared contract: manifest

The main launcher and Classic both depend on the manifest written by `~/.cache/somtum-dist/tools/publish.py`.
Current top-level keys: `self`, `lazer`, `lazer_next`, `patcher`, `anticheat`, `legacy`.

Changes for the rewrite:

- **Write the format down** as `docs/manifest.schema.json` (JSON Schema) in this repo, and have `publish.py`
  validate against it before writing, so a manifest change can't silently break Classic (which has no
  self-update until its own entry exists and can't be patched quickly on players' machines).
- **Add `sha256`** next to every `size` (`self.*`, `lazer*.*`, `patcher`, `anticheat`, `legacy[]`). Today only
  `legacy-files.json` has hashes; downloads are checked by size only.
- **New entries:**
  - `self.windows_x64` / `self.linux_x64` / new `self.linux_arm64`: the Rust builds (same keys as today, so the
    current launchers update straight into the Rust one; see Migration).
  - `self_classic`: `{ "version", "windows_x86": { "url", "size", "sha256" } }`.
- Keep the `?r=<hash>` cache-busting in URLs (Cloudflare caches dl).

## Main launcher (Rust)

### Stack

| Need | Crate |
|---|---|
| Window/UI | **iced** (first choice; Elm-style, draws its own widgets, wgpu with a software fallback) or **Slint**. Not gtk4-rs, not Tauri (both bring back system library dependencies). |
| HTTP + TLS | `ureq` with `rustls` (no OpenSSL; certificates from `webpki-roots` plus the system store) |
| JSON | `serde`, `serde_json` |
| Zip | `zip` |
| Hashes | `sha2` |
| Paths | `directories` |
| CLI | `clap` (keeps today's `somtum lazer|stable|legacy|update|set|export-logs|ban-flag ...` commands) |
| Logs | `tracing` to the same log file as today |

Linux builds: `x86_64-unknown-linux-gnu` and `aarch64-unknown-linux-gnu` built against an old glibc
(`cargo zigbuild --target x86_64-unknown-linux-gnu.2.28`) so they run on older distros, or musl if the UI
stack allows it. Runtime needs only what any desktop has: X11 or Wayland, and Vulkan/GL (software fallback
otherwise). No Python, no GTK, no pip.

Without a display (SSH, `DISPLAY` and `WAYLAND_DISPLAY` unset), keep the terminal menu the Python script has.

### Layout

```
somtum-launcher-rs/          (crate workspace, in this repo under rust/ or its own repo)
├── core/        manifest, download (resume + sha256), install/extract, settings, self-update, logs, paths
├── clients/     lazer.rs, stable.rs, legacy.rs   (per-platform code behind cfg(windows)/cfg(unix))
├── tools/       ban_flag.rs (osu!.db), export_logs.rs, otd_relay.rs (Linux)
├── ui/          iced app: rail (TumThai / Stable / Legacy / Settings), one page each
└── cli/         main.rs: no args = window, else the commands
```

### Feature parity checklist

Port from both launchers; the list is what the window or CLI does today:

- [ ] Manifest fetch with cache and offline fallback ("Can't reach dl... using what's installed").
- [ ] TumThai: stream picker (TumThai / TumThai!Next), install/update (Windows: portable zip, Velopack updates
      it after; Linux: AppImage), use an existing installed TumThai, `--no-icu`, Linux app-menu entry.
- [ ] Stable, Windows: download the Patcher from `manifest.patcher` when it changes, launch through it (as
      launcher 1.0.11 does), RX/AP toggle.
- [ ] Stable, Linux: through osu-winello (`osu-wine`), pkms injector in the same prefix, `--no-patcher`; show
      how to install osu-winello when it's missing; ban-flag check finds osu-winello's osu! folder.
- [ ] Legacy: build list grouped by year with notes, remembers the last build, download and extract over the
      build folder (keeps songs/scores/settings), check files against `legacy-files.json`, launch (Linux:
      Wine prefix as today).
- [ ] pkms updates through `manifest.anticheat`.
- [ ] Settings: steam-run auto/always/never, no-icu, logging on/off.
- [ ] Advanced: ban-flag find/remove (keeps `osu!.db.bak`), Record logs / Export logs (incl. Windows Error
      Reporting entries on Windows).
- [ ] OpenTabletDriver relay (Linux).
- [ ] Self-update (Windows: download beside, swap after exit; Linux: replace the binary in place, it is not
      locked while running).
- [ ] `somtum install` on Linux (to `~/.local/bin` + .desktop entries).
- [ ] Windows installer + portable zip, same names as today's `windows_x64_setup` / `windows_x64_portable`.

### Effort

The Windows launcher is ~2.9k lines and the Linux one ~4.3k, with a lot of overlap. Expect roughly 4-6k lines
of Rust; most of the work is the UI and the Linux Wine/osu-winello paths.

## Somtum Launcher Classic (C)

### Scope (the whole list)

1. Fetch `manifest.json` and `legacy-files.json` over HTTPS (BearSSL, the same trust anchors and pins pkms uses
   on XP).
2. Show the legacy builds (year, note), remember the last one.
3. Download a build's zip (resume, size + sha256), extract over its folder, check every exe/DLL against
   `legacy-files.json`, re-download on mismatch.
4. Keep pkms current from `manifest.anticheat` the same way.
5. Launch the build.
6. Update itself from `self_classic`.
7. Export logs to a zip on the Desktop.

Not in Classic: TumThai, stable, RX/AP, ban-flag tool, settings beyond logging on/off.

### Stack

- Plain Win32 (`CreateWindowEx`, common controls v6 via the manifest) for the window: one list, one button,
  a progress bar, a status line. Dark colours drawn with owner-draw where cheap; plain is fine.
- WinSock + **BearSSL** (reuse pkms's XP TLS module; keep the code in sync by vendoring the same files).
- JSON: `cJSON` (MIT) or `jsmn`.
- Zip: `miniz` (public domain/MIT).
- SHA-256: BearSSL's own.
- No CRT features newer than XP: build with MinGW-w64 (`i686-w64-mingw32`, the same toolchain as pkms) with
  `-D_WIN32_WINNT=0x0501`, link msvcrt statically where possible, and check the import table for Vista+ APIs
  (the check pkms's build already does).
- Target size: under 1 MB, one exe, no installer.

### Effort

About 1.5-3k lines of C, most of it the download/extract/verify path. The TLS part is already done in pkms.

## Download page and wiki

- osu-web's download page (`TomYumDownloads`): Windows 7/8/8.1 visitors (`Windows NT 6.1/6.2/6.3` in the
  User-Agent) get Classic as the Windows download, with the main launcher offered underneath. Windows 10+ gets
  the main launcher.
- XP browsers can't load the site (TLS), so the wiki gets a plain "Playing on Windows XP" page with Classic's
  dl link, which an XP machine can't fetch either: say to download it on another computer and copy it over.
- The main launcher refuses to start on Windows below 10 (it would anyway) with a message linking Classic.

## Migration

- **Windows 10+:** release the Rust launcher under the same `self.windows_x64*` entries; today's WPF launcher
  self-updates into it. Same data folder, so installed clients and settings are kept (Rust reads the existing
  `settings.json`).
- **Windows 7/8.1 on the WPF launcher:** they would update into a Rust build that doesn't start on their system.
  Before the switch, ship one last WPF release that checks the Windows version and, below 10, offers Classic
  instead of updating. Classic only handles legacy, so their TumThai and stable stop being managed: say so
  in that message.
- **Linux:** release under `self.linux_x64`; the Python launcher's `somtum update` replaces itself with the
  Rust binary (the file at the same path, still called `somtum`). `somtum install` entries stay valid.
- Keep the WPF and Python launchers in the repo, frozen, for one release cycle after the switch, then delete.

## Build and publish

- Both build on **somtum-build** (`build-machine.md`): Rust toolchain + `cargo-zigbuild` for Linux, the
  `x86_64-pc-windows-gnu` target for Windows (or MSVC through `cargo-xwin`); MinGW-w64 i686 for Classic.
- `publish.py`: new `LAUNCHER_CLASSIC_VERSION`, `put` the files, fill `self_classic`, write `sha256`
  everywhere, validate against the schema. Dev (`SOMTUM_SERVER=dev`) and prod as today.
- Windows code signing: none today; nothing changes. SmartScreen warnings stay the same.

## Order

1. **Check the numbers first:** how many sessions on somtum.fun come from Windows XP and from 7/8.x (pkms reports
   the Windows version). This decides whether Classic is built now, later, or replaced by a wiki page.
2. Manifest schema + `sha256` in `publish.py` (small, useful on its own).
3. Rust `core` + `cli` on Linux, reaching parity with the Python script's commands.
4. Rust UI on Linux; ship as Linux 2.0 on dev (blueskychan.dev), then somtum.fun.
5. Rust on Windows to parity with WPF; last WPF release with the Windows-version check; ship.
6. Classic, if step 1 says it's worth it.

## Testing

- Linux: fresh Ubuntu 22.04, Fedora current, Arch, NixOS (steam-run), Steam Deck; no GTK or Python installed
  for the GUI to start.
- Windows: 10 and 11 fresh VMs; update from WPF 1.0.x into the Rust build with clients already installed.
- Classic: real XP SP3 (x86), Windows 7 SP1, 8.1: TLS to dl works, a 2008, 2012 and 2015 build download, verify
  and play with pkms on somtum.fun and on blueskychan.dev.
- Offline: hosts-file block of dl, cached manifest used, installed clients still launch.
- Tampered zip (one byte changed): rejected by sha256, re-downloaded.
