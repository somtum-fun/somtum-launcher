//! The launcher itself: updating, and its place in ~/.local/bin and the app menu. With
//! `--features packaged`, the distribution owns both: update() and install() become stubs
//! that tell the player to use their package manager, and the rest of this module is dormant.
#![cfg_attr(feature = "packaged", allow(dead_code, unused_imports))]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::Value;

use crate::config::*;
use crate::games::exe_path;
use crate::net::{download, manifest, Item};
use crate::out::{has_display, say, tell, R};
use crate::sys::{is_arm, newer, realpath, which};

const ICONS: [(&str, [&[u8]; 3]); 2] = [
    (
        "somtum-launcher",
        [
            include_bytes!("../../linux/assets/somtum-launcher-48.png"),
            include_bytes!("../../linux/assets/somtum-launcher-128.png"),
            include_bytes!("../../linux/assets/somtum-launcher-256.png"),
        ],
    ),
    (
        "tumthai",
        [
            include_bytes!("../../linux/assets/tumthai-48.png"),
            include_bytes!("../../linux/assets/tumthai-128.png"),
            include_bytes!("../../linux/assets/tumthai-256.png"),
        ],
    ),
];
const SIZES: [u32; 3] = [48, 128, 256];

/// This launcher's entry in the manifest's `self`. (`linux_x64` is the Python launchers': since 2.0 a small
/// Python bootstrap that brings them here, see linux/bootstrap.py.)
fn self_key() -> &'static str {
    if is_arm() {
        "linux_aarch64"
    } else {
        "linux_x86_64"
    }
}

/// The list's newer launcher for this machine, with its version.
pub fn latest_launcher(data: Option<&Value>) -> Option<(String, Item)> {
    let release = data?.get("self")?.get(self_key())?;
    let version = release.get("version")?.as_str()?.to_string();
    let item = Item::from(Some(release))?;
    newer(&version, VERSION).then_some((version, item))
}

/// Packaged builds (AUR, Nix, …) hand updating to the distribution: this is a stub that says so.
#[cfg(feature = "packaged")]
pub fn update() -> R<Option<String>> {
    tell(
        &format!("{APP_NAME} is installed by your system's package manager; update it from there."),
        false,
    );
    Ok(None)
}

#[cfg(not(feature = "packaged"))]
pub fn update() -> R<Option<String>> {
    let data = manifest(true);
    let known = data.as_ref().and_then(|d| d.get("self")).and_then(|s| s.get(self_key())).and_then(|r| r.get("url")).is_some();
    if !known {
        tell("Can't check for a new launcher right now.", false);
        return Ok(None);
    }
    let Some((latest, item)) = latest_launcher(data.as_ref()) else {
        tell(&format!("{APP_NAME} {VERSION} is the latest."), false);
        return Ok(None);
    };
    let path = exe_path();
    let mut new = path.as_os_str().to_owned();
    new.push(".new");
    let new = std::path::PathBuf::from(new);
    download(&item, &new, &format!("Downloading {APP_NAME} {latest}..."))?;
    fs::set_permissions(&new, fs::Permissions::from_mode(0o755))?;
    fs::rename(&new, &path)?;
    // The new version brings its own icons and app menu entries: let it put them in place now.
    let _ = Command::new(&path).arg("refresh-install").stdin(Stdio::null()).status();
    tell(&format!("{APP_NAME} is now {latest}."), false);
    Ok(Some(latest))
}

/// The icons at 48, 128 and 256 into an icon theme folder (hicolor).
fn write_icons(base: &Path) -> std::io::Result<()> {
    for (image, sizes) in ICONS {
        let icon = if image == "tumthai" { ICON_LAZER } else { ICON_LAUNCHER };
        for (size, data) in SIZES.iter().zip(sizes) {
            let folder = base.join(format!("{size}x{size}/apps"));
            fs::create_dir_all(&folder)?;
            let target = folder.join(format!("{icon}.png"));
            if fs::read(&target).is_ok_and(|d| d == data) {
                continue;
            }
            let tmp = folder.join(format!("{icon}.png.tmp"));
            fs::write(&tmp, data)?;
            fs::rename(tmp, target)?;
        }
    }
    Ok(())
}

pub fn desktop_files(target: &Path, terminal: &str) -> Vec<(String, String)> {
    let target = target.to_string_lossy();
    let exec = if target.contains(' ') { format!("\"{target}\"") } else { target.into_owned() };
    let marker = format!("X-Somtum-Launcher-Version={VERSION}\n");
    vec![
        (
            format!("{APP_ID}.desktop"),
            format!(
                "[Desktop Entry]\nType=Application\nName={APP_NAME}\n\
                 Comment=Play on {SERVER_NAME}: {LAZER_NAME}, osu!(stable) and the 2008-2015 clients\n\
                 Exec={exec}\nIcon={ICON_LAUNCHER}\nTerminal={terminal}\nCategories=Game;\n\
                 Keywords=osu;somtum;tumthai;rhythm;\nStartupNotify=true\nStartupWMClass={APP_ID}\n{marker}"
            ),
        ),
        (
            format!("{LAZER_ID}.desktop"),
            format!(
                "[Desktop Entry]\nType=Application\nName={LAZER_NAME}\nComment={SERVER_NAME}'s lazer client\n\
                 Exec={exec} lazer\nIcon={ICON_LAZER}\nTerminal={terminal}\nCategories=Game;\n\
                 Keywords=osu;lazer;somtum;rhythm;\nStartupNotify=true\nStartupWMClass=tumthai\n{marker}"
            ),
        ),
    ]
}

/// 1.0.0's app menu entries (with the generic joystick icon), replaced by the ones above, and 1.0.3's
/// TumThai!Next entry (it's TumThai's other stream now: TumThai's entry starts the one picked).
fn old_desktop_files() -> Vec<String> {
    let mut old: Vec<String> = if DEV { vec![] } else { vec!["somtum-launcher.desktop".into(), "somtum-tumthai.desktop".into()] };
    old.push(format!("{LAZER_NEXT_ID}.desktop"));
    old
}

/// Terminal= for the app menu entries: the launcher has its own window, so false on a desktop.
/// Without a display (over ssh) that can't be told, so the entries keep what they have.
fn menu_terminal(current: &str) -> &'static str {
    if has_display() {
        "false"
    } else if current.contains("\nTerminal=true\n") {
        "true"
    } else {
        "false"
    }
}

fn write_menu_entries(target: &Path, terminal: &str) -> std::io::Result<()> {
    write_icons(&icons_dir())?;
    fs::create_dir_all(apps_dir())?;
    for (file, text) in desktop_files(target, terminal) {
        fs::write(apps_dir().join(file), text)?;
    }
    for old in old_desktop_files() {
        let _ = fs::remove_file(apps_dir().join(old));
    }
    // Tells the desktop about the new icons and entries (it finds them anyway, just later).
    let quiet = |program: &str, args: &[&std::ffi::OsStr]| {
        let _ = Command::new(program).args(args).stdout(Stdio::null()).stderr(Stdio::null()).status();
    };
    if which("gtk-update-icon-cache").is_some() && icons_dir().join("index.theme").exists() {
        quiet("gtk-update-icon-cache", &["-q".as_ref(), "-f".as_ref(), icons_dir().as_os_str()]);
    } else {
        // GTK rescans a theme folder whose time changed.
        let _ = fs::File::open(icons_dir()).and_then(|f| f.set_modified(std::time::SystemTime::now()));
    }
    if which("update-desktop-database").is_some() {
        quiet("update-desktop-database", &["-q".as_ref(), apps_dir().as_os_str()]);
    }
    Ok(())
}

/// Packaged builds: the system package manager owns the binary and the desktop entry. The launcher
/// never writes to ~/.local/bin or ~/.local/share, and `install`/`refresh-install` are no-ops that tell
/// the player where to look.
#[cfg(feature = "packaged")]
pub fn is_installed() -> bool {
    true
}

#[cfg(feature = "packaged")]
pub fn install() -> R<Option<String>> {
    tell(
        &format!("{APP_NAME} is installed by your system's package manager; nothing to do here."),
        false,
    );
    Ok(None)
}

#[cfg(feature = "packaged")]
pub fn refresh_install() {}

#[cfg(not(feature = "packaged"))]
#[cfg(not(feature = "packaged"))]
pub fn is_installed() -> bool {
    installed().exists()
        && std::iter::once(format!("{APP_ID}.desktop")).chain(old_desktop_files()).any(|f| apps_dir().join(f).exists())
}

#[cfg(not(feature = "packaged"))]
pub fn install() -> R<Option<String>> {
    fs::create_dir_all(bin_dir())?;
    let target = installed();
    if exe_path() != realpath(&target) {
        let mut tmp = target.as_os_str().to_owned();
        tmp.push(".new");
        fs::copy(exe_path(), &tmp)?;
        fs::rename(&tmp, &target)?;
    }
    fs::set_permissions(&target, fs::Permissions::from_mode(0o755))?;
    let current = fs::read_to_string(apps_dir().join(format!("{APP_ID}.desktop"))).unwrap_or_default();
    write_menu_entries(&target, menu_terminal(&current))?;
    say(&format!("Installed: {}, and \"{APP_NAME}\" and \"{LAZER_NAME}\" in your app menu.", target.display()));
    let on_path = std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d == bin_dir()));
    if !on_path {
        say(&format!("Add {} to your PATH to run \"{DATA_NAME}\" from a terminal.", bin_dir().display()));
    }
    Ok(Some("Added to your app menu.".into()))
}

/// After an update: the installed launcher brings its app menu entries and icons up to date (quietly).
#[cfg(not(feature = "packaged"))]
pub fn refresh_install() {
    if exe_path() != realpath(&installed()) || !is_installed() {
        return;
    }
    let current = fs::read_to_string(apps_dir().join(format!("{APP_ID}.desktop"))).unwrap_or_default();
    let terminal = menu_terminal(&current);
    let icons = [ICON_LAUNCHER, ICON_LAZER]
        .iter()
        .all(|i| SIZES.iter().all(|s| icons_dir().join(format!("{s}x{s}/apps/{i}.png")).exists()));
    let wanted = &desktop_files(&installed(), terminal)[0].1;
    if &current == wanted && icons {
        return;
    }
    let _ = write_menu_entries(&installed(), terminal);
}
