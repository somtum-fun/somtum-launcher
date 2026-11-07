# Somtum Launcher (Rust)

The launcher's rewrite (plan: [`../docs/REWRITE_PLAN.md`](../docs/REWRITE_PLAN.md)). One binary, no Python, GTK
or pip: the Linux launcher (`../linux/somtum`) with the same window, commands, settings file, folders and app menu
entries, so it replaces the script in place. Windows comes after the Linux release.

What's new against the Python script: downloads carry on after an interruption, and are checked against the
manifest's `sha256` when it has one.

## Release build

`./build.sh` on somtum-build: tests, clippy, then somtum.fun + Dev for x86_64 and aarch64 against glibc 2.28
(cargo-zigbuild), and `../linux/bootstrap.py` per server, into `~/.cache/somtum-dist/launcher[-dev]/`.

## Build (on somtum-build, never on the blueskychan VM)

```sh
rsync -a --delete --exclude target ~/somtum-dev/somtum-launcher/{rust,linux} somtum-build:launcher-rs/
ssh somtum-build 'cd launcher-rs/rust && cargo test && cargo clippy --release -- -D warnings && cargo build --release'
# Somtum Launcher Dev (blueskychan.dev): add --features dev
```

`linux/assets/*.png` are compiled in (icons), so sync `linux/` too.

## Layout

| File | What |
|---|---|
| `config.rs` | Server (somtum.fun, or blueskychan.dev with `--features dev`), names, folders |
| `out.rs` | Messages and progress: terminal, or zenity when started from the app menu |
| `settings.rs` | `settings.json` (same keys as the Python launcher; unknown keys kept) |
| `net.rs` | `manifest.json` (30-minute cache, offline fallback), downloads (resume, size, sha256) |
| `sys.rs` | PATH, distribution, NixOS + steam-run, ICU |
| `games.rs` | TumThai (both streams), legacy builds (unpack, Wine choice) |
| `stable.rs` | stable through osu-winello and the Patcher, OpenTabletDriver relay, osu!.db ban flag |
| `install.rs` | Self-update, `~/.local/bin`, icons and app menu entries |
| `logs.rs` | `logs/launcher.log`, `export-logs` |
| `gui.rs` | The window (iced, tiny-skia): rail, TumThai / Stable / Legacy / Settings, status and progress |
| `display.rs` | Whether the window can open (Wayland / X11 libraries); on NixOS finds them in /nix/store or uses steam-run |

Testing: `SOMTUM_MANIFEST_URL` points the launcher (and the bootstrap) at another manifest.
