//! Windows: the player's own osu!(stable), started through the Somtum Patcher (see windows.rs). The Linux module's
//! names, so the rest of the launcher calls the same functions.

use std::path::{Path, PathBuf};

use crate::config::legacy_dir;
use crate::out::R;
use crate::settings::Settings;
use crate::windows;

/// No Wine on Windows.
pub fn find_osu_wine() -> Option<PathBuf> {
    None
}

pub fn find_osu_exe() -> Option<String> {
    windows::find_osu().map(|p| p.to_string_lossy().into_owned())
}

/// Windows paths are passed as they are.
pub fn winepath(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

pub fn stable(args: &[String]) -> R<Option<String>> {
    let with_patcher = !args.iter().any(|a| a == "--no-patcher") && windows::patcher_mode(&Settings::load()) != "off";
    windows::stable(with_patcher)
}

/// The OpenTabletDriver relay is for Linux (steam-run's sandbox).
pub fn start_otd_relay() {}

pub fn otd_relay() -> R<Option<String>> {
    Ok(None)
}

/// Every osu!.db with the flag set: the player's stable, and each installed legacy build.
pub fn find_ban_flags() -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = Vec::new();
    if let Some(dir) = windows::find_osu().and_then(|p| p.parent().map(PathBuf::from)) {
        folders.push(dir);
    }
    if let Ok(entries) = std::fs::read_dir(legacy_dir()) {
        folders.extend(entries.flatten().map(|e| e.path()));
    }
    let mut paths: Vec<PathBuf> =
        folders.iter().map(|f| f.join("osu!.db")).filter(|p| crate::banflag::osu_db_flagged(p)).collect();
    paths.sort_by_key(|p| p.to_string_lossy().to_lowercase());
    paths.dedup_by_key(|p| p.to_string_lossy().to_lowercase());
    paths
}
