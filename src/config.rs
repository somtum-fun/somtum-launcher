//! Server names, identifiers, and paths where the launcher keeps its files.

use std::path::PathBuf;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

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
#[cfg_attr(unix, allow(dead_code))]
pub const LAZER_PACK_ID: &str = "TumThai";
#[cfg_attr(unix, allow(dead_code))]
pub const UNINSTALL_KEY: &str = "SomtumLauncher";
pub const LAZER_DATA_DIRS: [&str; 2] = ["TumThai", "osu-tumthai"];

pub const DISCORD: &str = "https://discord.gg/U6Ztb3mRyz";
pub const WINELLO: &str = "https://github.com/NelloKudo/osu-winello";
/// How long the saved download list is used before asking for a fresh one: short, so a new release shows up
/// at once (the saved copy still covers a failed download).
pub const CACHE_SECONDS: u64 = 60;

pub fn dl_host() -> String {
    format!("dl.{SERVER_NAME}")
}

fn manifest_filename() -> &'static str {
    if option_env!("SOMTUM_MANIFEST_PUBLIC_KEY").is_some() {
        "manifest.signed.json"
    } else {
        "manifest.json"
    }
}

/// The download list. `SOMTUM_MANIFEST_URL` points it elsewhere, for testing.
pub fn manifest_url() -> String {
    std::env::var("SOMTUM_MANIFEST_URL").unwrap_or_else(|_| format!("https://{}/{}", dl_host(), manifest_filename()))
}

fn home() -> PathBuf {
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

/// Windows: the folder this exe is in.
pub fn exe_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from)).unwrap_or_default()
}

/// Windows: the portable launcher (a file named "portable" next to the exe) keeps everything in "data" next to it.
pub fn is_portable() -> bool {
    cfg!(windows) && exe_dir().join("portable").exists()
}

/// Windows: %LocalAppData% (local, not roaming: the clients are hundreds of MB).
pub fn local_app_data() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| home().join("AppData/Local"))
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

/// The launcher's own folder: `$XDG_DATA_HOME/somtum` on Linux, `%LocalAppData%\somtum` on Windows (the same
/// folder, settings and installed clients as the WPF launcher there), or `data` next to a portable launcher.
pub fn root() -> PathBuf {
    if cfg!(windows) {
        if is_portable() {
            exe_dir().join("data")
        } else {
            local_app_data().join(DATA_NAME)
        }
    } else {
        data_home().join(DATA_NAME)
    }
}

/// Where TumThai keeps its data folder (with its logs): `$XDG_DATA_HOME` on Linux, `%AppData%` on Windows.
pub fn lazer_data_parent() -> PathBuf {
    if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| home().join("AppData/Roaming"))
    } else {
        data_home()
    }
}

pub fn settings_file() -> PathBuf {
    root().join("settings.json")
}

pub fn manifest_cache() -> PathBuf {
    root().join(manifest_filename())
}

pub fn lazer_dir(next: bool) -> PathBuf {
    root().join(if next { "lazer-next" } else { "lazer" })
}

pub fn lazer_appimage(next: bool) -> PathBuf {
    lazer_dir(next).join(if next { "TumThaiNext.AppImage" } else { "TumThai.AppImage" })
}

/// Linux without FUSE (or NixOS): TumThai unpacked from the list's .tar.gz instead of the AppImage; started by its AppRun.
pub fn lazer_folder(next: bool) -> PathBuf {
    lazer_dir(next).join("app")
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

#[cfg_attr(feature = "packaged", allow(dead_code))]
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
