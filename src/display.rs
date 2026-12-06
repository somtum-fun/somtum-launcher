//! Whether the window can open here, and making it able to where it can't as things are.
//!
//! The window loads the desktop's libraries when it opens (Wayland's, or X11's, and xkbcommon). NixOS keeps them
//! in /nix/store, where programs from elsewhere don't look, so there it can't open as it is. Then, in order:
//! - Wayland's libraries missing but X11's there (XWayland): open on X11.
//! - NixOS: find them in /nix/store and start again with them on LD_LIBRARY_PATH (games get the old one back).
//! - Else: no window. The caller then tries steam-run (retry_in_steam_run, also when the window itself failed to
//!   open), and shows the menu in the terminal with how to fix it when that can't help.

use std::ffi::CString;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::logs::log;
use crate::sys::{find_steam_run, is_nixos, steam_run_choice};

const WAYLAND_LIBS: &[&str] = &["libwayland-client.so.0", "libwayland-cursor.so.0", "libxkbcommon.so.0"];
const X11_LIBS: &[&str] =
    &["libX11.so.6", "libX11-xcb.so.1", "libXcursor.so.1", "libXi.so.6", "libxcb.so.1", "libxkbcommon.so.0", "libxkbcommon-x11.so.0"];

/// Set when this launcher started itself again for the window: don't try a second time.
const RETRIED: &str = "SOMTUM_WINDOW_RETRY";
/// The LD_LIBRARY_PATH / NIX_LD_LIBRARY_PATH from before that, which games get back.
const OLD_LD: &str = "SOMTUM_OLD_LD_LIBRARY_PATH";
const OLD_NIX_LD: &str = "SOMTUM_OLD_NIX_LD_LIBRARY_PATH";
/// Set when this launcher runs inside steam-run: the games are in it already.
pub const IN_STEAM_RUN: &str = "SOMTUM_IN_STEAM_RUN";

fn can_load(name: &str) -> bool {
    let Ok(c) = CString::new(name) else { return false };
    // SAFETY: dlopen/dlclose with a valid C string; the handle is closed straight away.
    unsafe {
        let handle = libc::dlopen(c.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
        if handle.is_null() {
            return false;
        }
        libc::dlclose(handle);
    }
    true
}

fn missing(libs: &[&str]) -> Vec<&'static str> {
    let all: Vec<&'static str> = WAYLAND_LIBS.iter().chain(X11_LIBS).copied().collect();
    libs.iter().filter(|l| !can_load(l)).filter_map(|l| all.iter().find(|a| *a == l).copied()).collect()
}

fn var(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

/// The compositor's socket is there (WAYLAND_DISPLAY is a name in XDG_RUNTIME_DIR, or a full path).
fn wayland_socket() -> bool {
    let Some(display) = var("WAYLAND_DISPLAY") else { return false };
    let path = if display.starts_with('/') {
        PathBuf::from(display)
    } else {
        match var("XDG_RUNTIME_DIR") {
            Some(dir) => Path::new(&dir).join(display),
            None => return false,
        }
    };
    path.exists()
}

/// Gets the window ready to open. Returns Ok when it can, Err(why) when it can't (then show the menu);
/// may start the launcher again (and not return) to give it the libraries it needs.
pub fn prepare(args: &[String]) -> Result<(), String> {
    let wayland = wayland_socket();
    let x11 = var("DISPLAY").is_some();
    let mut wayland_missing: Vec<&str> = missing(WAYLAND_LIBS);
    if var("WAYLAND_DISPLAY").is_some() && !wayland && wayland_missing.is_empty() {
        wayland_missing.push("no compositor at WAYLAND_DISPLAY");
    }
    let x11_missing = missing(X11_LIBS);
    if wayland && wayland_missing.is_empty() {
        return Ok(());
    }
    if x11 && x11_missing.is_empty() {
        if var("WAYLAND_DISPLAY").is_some() {
            // Without this the window would try Wayland and stop there.
            log(&format!("Window: Wayland can't be used ({}), opening on X11", wayland_missing.join(", ")));
            std::env::remove_var("WAYLAND_DISPLAY");
        }
        return Ok(());
    }
    let need: Vec<&str> = if wayland { wayland_missing.clone() } else { x11_missing.clone() };
    let why = format!("missing {}", need.join(", "));
    if var(RETRIED).is_some() {
        return Err(why);
    }
    log(&format!("Window: {why}"));

    if is_nixos() {
        if let Some(dirs) = nix_store_dirs(&need) {
            log(&format!("Window: starting again with {}", dirs.join(":")));
            let old = var("LD_LIBRARY_PATH").unwrap_or_default();
            let old_nix = var("NIX_LD_LIBRARY_PATH").unwrap_or_default();
            let join = |old: &str| if old.is_empty() { dirs.join(":") } else { format!("{}:{old}", dirs.join(":")) };
            let error = Command::new(crate::games::exe_path())
                .args(args)
                .env(RETRIED, "1")
                .env(OLD_LD, &old)
                .env(OLD_NIX_LD, &old_nix)
                .env("LD_LIBRARY_PATH", join(&old))
                .env("NIX_LD_LIBRARY_PATH", join(&old_nix))
                .exec();
            log(&format!("Window: couldn't start again ({error})"));
        }
    }
    Err(why)
}

/// The window couldn't open (its libraries, or the window itself): start again inside steam-run, which gives
/// programs the usual library folders, when it's installed, not chosen off, and not in use already.
/// Returns only when that didn't happen.
pub fn retry_in_steam_run(args: &[String], why: &str) {
    if var(IN_STEAM_RUN).is_some() || steam_run_choice(args) == "never" {
        return;
    }
    let Some(steam_run) = find_steam_run() else { return };
    log(&format!("Window: couldn't open ({why}), starting again inside {}", steam_run.display()));
    let mut cmd = Command::new(&steam_run);
    cmd.arg(crate::games::exe_path()).args(args);
    // The library path from before any /nix/store folders were added: steam-run's own folders are the fix now.
    clean_child_env(&mut cmd);
    let error = cmd.env(RETRIED, "1").env(IN_STEAM_RUN, "1").exec();
    log(&format!("Window: couldn't start inside steam-run ({error})"));
}

/// For each library, a folder in /nix/store that has it (any version: they keep their ABI). None when one is missing.
fn nix_store_dirs(libs: &[&str]) -> Option<Vec<String>> {
    let hint = |lib: &str| -> &'static str {
        match lib {
            "libwayland-client.so.0" | "libwayland-cursor.so.0" => "-wayland-1",
            "libxkbcommon.so.0" | "libxkbcommon-x11.so.0" => "-libxkbcommon-",
            "libX11.so.6" | "libX11-xcb.so.1" => "-libX11-",
            "libXcursor.so.1" => "-libXcursor-",
            "libXi.so.6" => "-libXi-",
            "libxcb.so.1" => "-libxcb-",
            _ => "",
        }
    };
    let mut entries: Vec<PathBuf> = std::fs::read_dir("/nix/store").ok()?.flatten().map(|e| e.path()).collect();
    // Newest-looking first (names end in the version).
    entries.sort();
    entries.reverse();
    let mut dirs: Vec<String> = Vec::new();
    for lib in libs {
        let found = entries.iter().find(|p| {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            !hint(lib).is_empty() && name.contains(hint(lib)) && !name.ends_with(".drv") && p.join("lib").join(lib).exists()
        })?;
        let dir = found.join("lib").to_string_lossy().into_owned();
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    // Optional GPU loader libraries so wgpu can use hardware acceleration on NixOS when available
    // (iced falls back to tiny-skia automatically when they aren't).
    for (lib, pkg) in [("libvulkan.so.1", "-vulkan-loader-"), ("libEGL.so.1", "-libglvnd-")] {
        if let Some(found) = entries.iter().find(|p| {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            name.contains(pkg) && !name.ends_with(".drv") && p.join("lib").join(lib).exists()
        }) {
            let dir = found.join("lib").to_string_lossy().into_owned();
            if !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
    }
    Some(dirs)
}

/// What a game or helper starts with: the environment from before the launcher changed it for its window.
pub fn clean_child_env(cmd: &mut Command) {
    if std::env::var_os(OLD_LD).is_some() {
        for (name, old) in [("LD_LIBRARY_PATH", OLD_LD), ("NIX_LD_LIBRARY_PATH", OLD_NIX_LD)] {
            match var(old) {
                Some(v) => cmd.env(name, v),
                None => cmd.env_remove(name),
            };
        }
    }
    cmd.env_remove(OLD_LD).env_remove(OLD_NIX_LD).env_remove(RETRIED);
}

pub fn help() -> String {
    "The launcher's window couldn't open: this system doesn't give it the desktop's libraries (Wayland or X11). \
     On NixOS, add pkgs.wayland, pkgs.libxkbcommon and pkgs.xorg.libX11 (with libXcursor, libXi, libxcb) to \
     programs.nix-ld.libraries, or install steam-run. Everything works from this menu meanwhile."
        .to_string()
}
