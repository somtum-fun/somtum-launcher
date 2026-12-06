# Somtum Launcher

One single-binary launcher (Windows x64 & Linux x86_64/aarch64) to play on [somtum.fun](https://somtum.fun):
**TumThai** & **TumThai!Next** (our `osu!lazer` clients), **Somtum Client** (`osu!(stable)` using your existing
beatmaps, skins and settings), and the **legacy** clients from 2008 to 2015.

> somtum.fun is a fan-run server. It is not affiliated with ppy Pty Ltd; osu! is a trademark of ppy Pty Ltd.

## What it does

| Tab | What Play does |
|---|---|
| **TumThai** | Installs and starts **TumThai** or **TumThai!Next** (Windows: Velopack installer or existing install; Linux: AppImage, or unpacked `.tar.gz` folder on NixOS / systems without FUSE). |
| **Stable** | Downloads, updates and starts **Somtum Client** (`stable40` or `cuttingedge`), sharing Songs, Skins and settings from your existing `osu!` installation. |
| **Legacy** | Downloads the chosen patched 2008–2015 build on first play, verifies files, remembers the last build played, and starts it. |
| **Settings** | Wine & compatibility options (Linux), `osu!` folder and custom launch prefixes, log recording & one-click log export, and `osu!.db` server ban-flag inspection/removal. |

Everything is fetched from [`dl.somtum.fun/manifest.json`](https://dl.somtum.fun/manifest.json) (schema:
[`docs/manifest.schema.json`](docs/manifest.schema.json)) with SHA-256 verification and download resumption.
Files live strictly inside `%LocalAppData%\somtum\` on Windows (or `data\` next to the executable when a file named
`portable` sits beside it) and `$XDG_DATA_HOME/somtum` (`~/.local/share/somtum`) on Linux. Nothing starts with your
computer and no telemetry is sent.

## Installing

### Windows (10 / 11, x64)

Download the launcher from [somtum.fun](https://somtum.fun). On first start you can install it to your user profile
(Start menu entry + Installed Apps uninstaller) or run it portably.

### Linux (standalone install)

One-line install (no root, no Python or GTK needed — x86_64 and aarch64, glibc 2.28+):

```sh
curl -fsSL https://dl.somtum.fun/launcher/install.sh | sh
```

This places `somtum` in `~/.local/bin/somtum` and installs desktop entries and icons for **Somtum Launcher** and
**TumThai** under `~/.local/share/`.

### Arch Linux (AUR)

Two PKGBUILDs live under [`linux/aur/`](linux/aur/):

```sh
# Prebuilt binary from GitHub Releases:
yay -S somtum-launcher-bin
# Or build from source (needs rust/cargo):
yay -S somtum-launcher
```

Both build/install `/usr/bin/somtum`, the `.desktop` entries, AppStream metainfo and icons with the `packaged` Cargo
feature enabled so updates are managed cleanly by `pacman`/`yay`.

### NixOS

`flake.nix` builds the launcher with `--features packaged` and wraps it in `buildFHSEnv` with the GL/Vulkan, audio,
X11/Wayland, font and `winetricks` dependencies needed by TumThai and Wine on NixOS:

```sh
nix run github:somtum-fun/somtum-launcher           # one-shot
nix build github:somtum-fun/somtum-launcher         # ./result/bin/somtum
nix develop github:somtum-fun/somtum-launcher       # cargo + deps for contributors
```

Or from a local checkout: `nix run . -- lazer`, `nix build .`. [nix-gaming](https://github.com/fufexan/nix-gaming)
also ships a `wine-osu` package if you prefer pointing Settings → "Run osu! with" at a system `osu-wine`.

## Running `osu!(stable)` & legacy builds on Linux: Wine environments

Settings → "Run osu! with" (`somtum set wine-env auto|winello|somtum`):

- **Automatic** (default) — uses **osu-winello** when installed and set up, otherwise falls back to **Somtum's Wine**.
- **osu-winello** — uses [osu-winello](https://github.com/NelloKudo/osu-winello) (`osu-wine` on `PATH` or
  `~/.local/bin/osu-wine`), including profile `.cfg` settings (`$XDG_DATA_HOME/osuconfig/configs/*.cfg`).
- **Somtum's Wine** — downloads NelloKudo's WineBuilder `wine-osu` (wow64), verified by SHA-256 from our manifest and
  unpacked under `~/.local/share/somtum/wine`. `somtum wine install` sets up the prefix via `winetricks`
  (`dotnet48`, `dotnet20`, `gdiplus_winxp`, `meiryo`, `dxvk`, `win10`) and fetches `osu!.exe` automatically.
  `somtum wine status` prints the active environment, and `somtum wine share-songs` symlinks `osu-winello`'s
  `Songs`/`Skins` into Somtum's prefix without deleting anything. Requires `winetricks` on `PATH` (pulled in
  automatically by the AUR packages and Nix flake).

## Command-line usage

Running `somtum` without arguments opens the window (using GPU-accelerated `wgpu` rendering with automatic software
`tiny-skia` fallback, or an interactive terminal/zenity menu on headless sessions). All actions also work from a
terminal:

| Action | Linux | Windows (`start /wait` in `cmd` to wait) |
|---|---|---|
| Launch TumThai / TumThai!Next | `somtum lazer [--next\|--tumthai]` | `somtum.exe lazer [--next\|--tumthai]` |
| Launch Somtum Client (`stable`) | `somtum stable-client [--stream stable40\|cuttingedge]` | `somtum.exe stable-client [--stream ...]` |
| Launch a 2008–2015 legacy build | `somtum legacy [BUILD]` / `--list` | `somtum.exe legacy [BUILD]` / `--list` |
| Manage Somtum's Wine (Linux) | `somtum wine [install\|status\|share-songs]` | — |
| Inspect / clear `osu!.db` ban flag | `somtum ban-flag [--remove]` | `somtum.exe --ban-flag [--remove]` |
| Record game logs | `somtum set logging on\|off` | `somtum.exe --logging on\|off` |
| Export diagnostic logs zip | `somtum export-logs` | `somtum.exe --export-logs` |
| Self-update launcher | `somtum update` | *(automatic via sidebar)* |

Run `somtum --help` for all flags (`--steam-run`, `--no-icu`, `somtum set ...`).

## Building from source

Requires a stable Rust toolchain (`rustc` / `cargo`):

```sh
cargo test
cargo clippy --release -- -D warnings
cargo build --release
# Distribution package mode (disables self-updater & ~/.local desktop writes):
cargo build --release --features packaged
```

The compiled binary is placed at `target/release/somtum` (`somtum.exe` on Windows). To cross-compile the full Linux
(`x86_64` + `aarch64` against glibc 2.28 via `cargo-zigbuild`) and Windows (`x86_64-pc-windows-gnu` via MinGW-w64)
release set, see [`./build.sh`](build.sh).

For testing against a custom manifest, set `SOMTUM_MANIFEST_URL=https://example.com/manifest.json`.

### Layout

| Path | Purpose |
|---|---|
| `src/main.rs` | CLI entry point, settings commands, terminal/zenity fallback menu |
| `src/gui.rs` | Desktop UI (`iced`, `wgpu` + `tiny-skia` fallback): TumThai, Stable, Legacy, Settings |
| `src/config.rs` | Server constants, XDG / `%LocalAppData%` / portable directory layout |
| `src/net.rs` | `manifest.json` caching, HTTP downloads with resume and SHA-256 verification |
| `src/games.rs` | TumThai (AppImage, `.tar.gz` folder, Velopack) and 2008–2015 legacy client management |
| `src/stable_client.rs` | Standalone Somtum Client (`stable40` / `cuttingedge`) install, update and launch |
| `src/wine.rs`, `src/winello_cfg.rs` | Linux Wine environments (`osu-winello` & Somtum's Wine) and `.cfg` parser |
| `src/velopack.rs`, `src/windows.rs` | Windows Velopack detection, `.NET Framework` checks, shortcuts & registry |
| `src/banflag.rs`, `src/logs.rs` | `osu!.db` ban-flag reader/cleaner and diagnostic log bundler |
| `linux/` | Icons, `.desktop` & AppStream packaging, AUR `PKGBUILD`s, `install.sh` & `bootstrap.py` |
| `docs/manifest.schema.json` | JSON Schema for `manifest.json` |

## Contributing

Fork the repository, make your change and open a pull request. Our team believes in using AI as an assistant, always
under human review. Low-effort AI-generated ("slop") pull requests may be closed without notice.

## Licence

MIT, see [LICENSE](LICENSE). The somtum.fun and TumThai logos are the server's own; osu! is a trademark of ppy Pty Ltd.
