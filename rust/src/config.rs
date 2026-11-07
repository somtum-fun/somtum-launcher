//! Which server this build plays on, its names, and where its files go.
//!
//! somtum.fun by default; built with `--features dev` it is Somtum Launcher Dev for blueskychan.dev, with its own
//! folders, command, menu entries and TumThai Dev, so both can be installed side by side.

use std::path::PathBuf;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(feature = "dev")]
mod names {
    pub const DEV: bool = true;
    pub const SERVER_NAME: &str = "blueskychan.dev";
    pub const APP_NAME: &str = "Somtum Launcher Dev";
    pub const LAZER_NAME: &str = "TumThai Dev";
    pub const LAZER_NEXT_NAME: &str = "TumThai!Next Dev";
    pub const DATA_NAME: &str = "somtum-dev";
    pub const APP_ID: &str = "fun.somtum.LauncherDev";
    pub const LAZER_ID: &str = "fun.somtum.TumThaiDev";
    pub const LAZER_NEXT_ID: &str = "fun.somtum.TumThaiNextDev";
    pub const ICON_LAUNCHER: &str = "somtum-launcher-dev";
    pub const ICON_LAZER: &str = "tumthai-dev";
    /// TumThai's data folder (its logs/ is in it), and the one it had before 2026-10-25.
    pub const LAZER_DATA_DIRS: [&str; 2] = ["TumThaiDev", "osu-tumthai-dev"];
}

#[cfg(not(feature = "dev"))]
mod names {
    pub const DEV: bool = false;
    pub const SERVER_NAME: &str = "somtum.fun";
    pub const APP_NAME: &str = "Somtum Launcher";
    pub const LAZER_NAME: &str = "TumThai";
    pub const LAZER_NEXT_NAME: &str = "TumThai!Next";
    pub const DATA_NAME: &str = "somtum";
    pub const APP_ID: &str = "fun.somtum.Launcher";
    pub const LAZER_ID: &str = "fun.somtum.TumThai";
    pub const LAZER_NEXT_ID: &str = "fun.somtum.TumThaiNext";
    pub const ICON_LAUNCHER: &str = "somtum-launcher";
    pub const ICON_LAZER: &str = "tumthai";
    pub const LAZER_DATA_DIRS: [&str; 2] = ["TumThai", "osu-tumthai"];
}

pub use names::*;

pub const DISCORD: &str = "https://discord.gg/U6Ztb3mRyz";
pub const WINELLO: &str = "https://github.com/NelloKudo/osu-winello";
/// How long the saved download list is used before asking for a fresh one.
pub const CACHE_SECONDS: u64 = 30 * 60;

pub fn dl_host() -> String {
    format!("dl.{SERVER_NAME}")
}

/// The download list. `SOMTUM_MANIFEST_URL` points it elsewhere, for testing.
pub fn manifest_url() -> String {
    std::env::var("SOMTUM_MANIFEST_URL").unwrap_or_else(|_| format!("https://{}/manifest.json", dl_host()))
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

/// `$XDG_DATA_HOME`, else `~/.local/share`.
pub fn data_home() -> PathBuf {
    match std::env::var_os("XDG_DATA_HOME") {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => home().join(".local/share"),
    }
}

pub fn local_share() -> PathBuf {
    home().join(".local/share")
}

pub fn root() -> PathBuf {
    data_home().join(DATA_NAME)
}

pub fn settings_file() -> PathBuf {
    root().join("settings.json")
}

pub fn manifest_cache() -> PathBuf {
    root().join("manifest.json")
}

pub fn lazer_dir(next: bool) -> PathBuf {
    root().join(if next { "lazer-next" } else { "lazer" })
}

pub fn lazer_appimage(next: bool) -> PathBuf {
    lazer_dir(next).join(if next { "TumThaiNext.AppImage" } else { "TumThai.AppImage" })
}

pub fn stable_dir() -> PathBuf {
    root().join("stable")
}

pub fn legacy_dir() -> PathBuf {
    root().join("legacy")
}

pub fn downloads() -> PathBuf {
    root().join("downloads")
}

pub fn log_dir() -> PathBuf {
    root().join("logs")
}

pub fn bin_dir() -> PathBuf {
    home().join(".local/bin")
}

pub fn installed() -> PathBuf {
    bin_dir().join(DATA_NAME)
}

pub fn apps_dir() -> PathBuf {
    data_home().join("applications")
}

pub fn icons_dir() -> PathBuf {
    data_home().join("icons/hicolor")
}

pub fn otd_relay_socket() -> PathBuf {
    root().join("otd-ipc")
}

pub fn home_dir() -> PathBuf {
    home()
}
