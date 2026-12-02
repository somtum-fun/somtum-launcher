//! Velopack installs (TumThai's own installer on Windows): which package a setup belongs to, whether a
//! folder holds an install, and what is in it. Pure path and string work, so it is testable anywhere.

use std::path::{Path, PathBuf};

/// The package id in a Velopack setup's name: `TumThaiFreedomdive-2026.1202.2-next-win-Setup.exe` (a URL with
/// a query string is fine) → `TumThaiFreedomdive`. Velopack names every setup `<id>[-<version>]-win-Setup.exe`
/// and installs into a folder named after `<id>`, so the download tells us where its install will be — even
/// when a server serves another flavour's packages, which a fixed name per build would miss.
pub fn pack_id_from_setup(url: &str) -> Option<String> {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let lower = name.to_lowercase();
    let stem = lower.strip_suffix(".exe")?;
    // "<id>-<version>-win-Setup", and the older "<id>-Setup" / "<id>Setup".
    let cut = stem.find("-win-setup").or_else(|| stem.rfind("-setup")).or_else(|| stem.rfind("setup"))?;
    // Everything before the first part that starts a version number ("2026.1202.2") is the id.
    let head = &name[..cut];
    let mut id = String::new();
    for part in head.split('-') {
        if part.starts_with(|c: char| c.is_ascii_digit()) {
            break;
        }
        if !id.is_empty() {
            id.push('-');
        }
        id.push_str(part);
    }
    (!id.is_empty()).then_some(id)
}

/// Whether a folder holds a Velopack install (`current\` with the package's files in it).
pub fn is_install(dir: &Path) -> bool {
    dir.join("current").is_dir()
}

/// A value from Velopack's `current\sq.version` (its nuspec), e.g. tag "version" → "2026.1202.2-next".
pub fn tag(text: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let start = text.find(&open)? + open.len();
    let end = text[start..].find(&format!("</{tag}>"))? + start;
    Some(text[start..end].trim().to_string())
}

/// The installed package's version, from `current\sq.version`.
pub fn version_at(dir: &Path) -> Option<String> {
    tag(&std::fs::read_to_string(dir.join("current").join("sq.version")).ok()?, "version")
}

/// The launch stub Velopack puts next to `current\`: named after the package's main exe (tumthai.exe) or,
/// in older installs, after its title ("TumThai Dev.exe"). Any other single exe there does as well, so a
/// package renamed between builds still starts.
pub fn stub_at(dir: &Path, preferred: &[String]) -> Option<PathBuf> {
    for name in preferred {
        let path = dir.join(name);
        if path.is_file() {
            return Some(path);
        }
    }
    if !is_install(dir) {
        return None;
    }
    let mut others: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))
                // Update.exe is Velopack's updater, not the game.
                && !p.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("Update.exe"))
        })
        .collect();
    others.sort();
    others.into_iter().next()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_id_from_setup_names() {
        let id = |u: &str| pack_id_from_setup(u);
        // The name on the download server decides where the install lands, whatever this build is called.
        assert_eq!(id("https://dl.freedomdive.dev/lazer/TumThaiDev-2026.1202.1-next-win-Setup.exe"), Some("TumThaiDev".into()));
        assert_eq!(id("https://dl.freedomdive.dev/lazer/TumThaiFreedomdive-2026.1202.2-next-win-Setup.exe?r=e6ae60"), Some("TumThaiFreedomdive".into()));
        assert_eq!(id("https://dl.somtum.fun/lazer/TumThai-2026.1202.2-win-Setup.exe"), Some("TumThai".into()));
        assert_eq!(id(r"C:\Users\p\Downloads\TumThaiNext-Setup.exe"), Some("TumThaiNext".into()));
        assert_eq!(id("TumThaiDevSetup.exe"), Some("TumThaiDev".into()));
        assert_eq!(id("https://dl.somtum.fun/lazer/TumThai-2026.1202.2-win-Portable.zip"), None);
        assert_eq!(id("setup.exe"), None);
    }

    #[test]
    fn reads_an_install() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("TumThaiDev");
        assert!(!is_install(&app));
        assert_eq!(stub_at(&app, &["tumthai.exe".to_string()]), None);
        std::fs::create_dir_all(app.join("current")).unwrap();
        std::fs::write(app.join("current").join("sq.version"), "<package><id>TumThaiDev</id><version>2026.1202.1-next</version></package>").unwrap();
        std::fs::write(app.join("Update.exe"), b"").unwrap();
        std::fs::write(app.join("TumThai Dev.exe"), b"").unwrap();
        assert!(is_install(&app));
        assert_eq!(version_at(&app).as_deref(), Some("2026.1202.1-next"));
        // No tumthai.exe: the title-named stub is found, never Velopack's Update.exe.
        assert_eq!(stub_at(&app, &["tumthai.exe".to_string()]), Some(app.join("TumThai Dev.exe")));
        std::fs::write(app.join("tumthai.exe"), b"").unwrap();
        assert_eq!(stub_at(&app, &["tumthai.exe".to_string()]), Some(app.join("tumthai.exe")));
    }
}
