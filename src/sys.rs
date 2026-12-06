//! The computer: programs on PATH, the distribution, steam-run (NixOS) and ICU.

use std::collections::HashMap;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::Duration;

use crate::config::LAZER_NAME;
use crate::out::{fail, say, R};
use crate::settings::Settings;

#[cfg(unix)]
pub fn is_executable(path: &Path) -> bool {
    path.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(windows)]
pub fn is_executable(path: &Path) -> bool {
    path.is_file()
}

/// A program on PATH, like `shutil.which`.
pub fn which(name: &str) -> Option<PathBuf> {
    if name.contains('/') {
        let p = PathBuf::from(name);
        return is_executable(&p).then_some(p);
    }
    let path = std::env::var_os("PATH")?;
    let names: Vec<String> = if cfg!(windows) && !name.contains('.') { vec![format!("{name}.exe")] } else { vec![name.to_string()] };
    std::env::split_paths(&path).flat_map(|dir| names.iter().map(move |n| dir.join(n))).find(|p| is_executable(p))
}

/// `realpath`: the path with links resolved, or as it is when it doesn't exist.
pub fn realpath(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// A command's output, '' when it can't run. Stops waiting after `timeout`.
pub fn command_output(program: &str, args: &[&str], timeout: Duration) -> String {
    let Ok(mut child) = Command::new(program).args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() else {
        return String::new();
    };
    let started = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() < timeout => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return String::new();
            }
        }
    }
    let mut text = String::new();
    if let Some(mut stdout) = child.stdout.take() {
        let _ = std::io::Read::read_to_string(&mut stdout, &mut text);
    }
    text.trim().to_string()
}

/// `/etc/os-release` as a map (ID, ID_LIKE, NAME, ...), empty when there's none.
pub fn os_release() -> HashMap<String, String> {
    parse_os_release(&std::fs::read_to_string("/etc/os-release").unwrap_or_default())
}

pub fn parse_os_release(text: &str) -> HashMap<String, String> {
    text.lines()
        .filter_map(|line| {
            let (key, value) = line.trim().split_once('=')?;
            Some((key.to_string(), value.trim_matches(|c| c == '"' || c == '\'').to_string()))
        })
        .collect()
}

pub fn distro_name() -> String {
    if cfg!(windows) {
        return "Windows".into();
    }
    let distro = os_release();
    distro.get("PRETTY_NAME").or_else(|| distro.get("NAME")).cloned().unwrap_or_else(|| "Linux".into())
}

pub fn kernel() -> String {
    std::fs::read_to_string("/proc/sys/kernel/osrelease").map(|s| s.trim().to_string()).unwrap_or_default()
}

pub fn machine() -> &'static str {
    std::env::consts::ARCH
}

pub fn is_arm() -> bool {
    matches!(machine(), "aarch64" | "arm64")
}

/// NixOS (not just the Nix package manager on another distribution).
pub fn is_nixos() -> bool {
    static N: OnceLock<bool> = OnceLock::new();
    *N.get_or_init(|| Path::new("/etc/NIXOS").exists() || os_release().get("ID").is_some_and(|id| id == "nixos"))
}

/// Whether AppImages can start here: they mount themselves with FUSE (/dev/fuse plus fusermount). Containers, some
/// minimal installs and NixOS (without appimage-run) lack it; TumThai then comes as a plain folder (the .tar.gz).
pub fn appimage_ok() -> bool {
    static OK: OnceLock<bool> = OnceLock::new();
    *OK.get_or_init(|| Path::new("/dev/fuse").exists() && (which("fusermount3").is_some() || which("fusermount").is_some()))
}

/// Linux: whether a program from inside one of these folders is running (TumThai unpacked from its .tar.gz).
#[cfg(unix)]
pub fn folder_running(folders: &[std::path::PathBuf]) -> bool {
    let Ok(entries) = std::fs::read_dir("/proc") else { return false };
    entries.flatten().any(|e| {
        e.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit())
            && std::fs::read_link(e.path().join("exe")).is_ok_and(|exe| folders.iter().any(|f| exe.starts_with(f)))
    })
}

/// Whether a process whose command line matches osu!.exe is running.
#[cfg(unix)]
pub fn osu_running() -> bool {
    Command::new("pgrep")
        .args(["-f", r"osu!\.exe"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(windows)]
pub fn osu_running() -> bool {
    crate::windows::running("osu!.exe")
}

/// Linux: whether TumThai (one of these AppImages) is running: the AppImage runtime gives its processes
/// APPIMAGE=<the file> and APPDIR=<where it's mounted>. Everything the game starts inherits those, a browser or file
/// manager opened from it too, and those can outlive it: so only a process whose program is inside the AppImage
/// (under its APPDIR) counts, or "Running" would stay on after the game closed.
#[cfg(unix)]
pub fn appimage_running(appimages: &[std::path::PathBuf]) -> bool {
    let wanted: Vec<Vec<u8>> = appimages.iter().map(|p| format!("APPIMAGE={}", p.display()).into_bytes()).collect();
    let Ok(entries) = std::fs::read_dir("/proc") else { return false };
    entries.flatten().any(|e| {
        let name = e.file_name();
        name.to_string_lossy().bytes().all(|b| b.is_ascii_digit())
            && std::fs::read(e.path().join("environ"))
                .is_ok_and(|env| runs_from_appimage(&env, std::fs::read_link(e.path().join("exe")).ok().as_deref(), &wanted))
    })
}

/// Whether a process (its environ, and its program when that can be read) is one of the wanted AppImages' own.
#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;

#[cfg(unix)]
fn runs_from_appimage(environ: &[u8], exe: Option<&std::path::Path>, wanted: &[Vec<u8>]) -> bool {
    let vars: Vec<&[u8]> = environ.split(|b| *b == 0).collect();
    if !vars.iter().any(|v| wanted.iter().any(|w| *v == w.as_slice())) {
        return false;
    }
    let appdir = vars.iter().find_map(|v| v.strip_prefix(b"APPDIR=")).map(|d| std::path::Path::new(std::ffi::OsStr::from_bytes(d)));
    match (appdir, exe) {
        // a program from somewhere else, started by the game (a browser, a file manager): not the game
        (Some(dir), Some(exe)) if !dir.as_os_str().is_empty() => exe.starts_with(dir),
        // can't tell: count it, as before
        _ => true,
    }
}

/// Dotted version numbers: whether `version` is newer than `than` ("1.0.10" > "1.0.9", ignoring `-fd`/`-dev` tags).
pub fn newer(version: &str, than: &str) -> bool {
    fn parts(v: &str) -> Option<Vec<u64>> {
        let base = v.split(['-', '+']).next().unwrap_or(v);
        base.split('.').map(|x| x.parse().ok()).collect()
    }
    match (parts(version), parts(than)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

// ── steam-run: for NixOS and other distributions without the usual Linux folders ──────────────
// Our downloads (TumThai's AppImage, Wine and the old builds) are ordinary Linux programs that look for
// their libraries in /usr/lib and friends. NixOS keeps everything in /nix/store, so they don't start
// there. steam-run (pkgs.steam-run) lends them the folders they expect, the same way Steam's games run.

pub const STEAM_RUN_CHOICES: [&str; 3] = ["auto", "always", "never"];

pub const STEAM_RUN_HELP: &str = "steam-run wasn't found. On NixOS, add it to your system:\n\n  \
    environment.systemPackages = [ pkgs.steam-run ];\n\nthen rebuild (sudo nixos-rebuild switch). \
    To try it once, without installing:\n\n  nix-shell -p steam-run";

/// steam-run: the one chosen in the settings, else the one on PATH.
pub fn find_steam_run() -> Option<PathBuf> {
    if let Some(chosen) = Settings::load().str("steam_run_path") {
        let p = PathBuf::from(chosen);
        return is_executable(&p).then_some(p);
    }
    which("steam-run").or_else(|| which("steam-run-native"))
}

/// What the settings say, with --steam-run / --no-steam-run on the command line winning.
pub fn steam_run_choice(args: &[String]) -> String {
    if args.iter().any(|a| a == "--steam-run") {
        return "always".into();
    }
    if args.iter().any(|a| a == "--no-steam-run") {
        return "never".into();
    }
    match Settings::load().str("steam_run") {
        Some(c) if STEAM_RUN_CHOICES.contains(&c.as_str()) => c,
        _ => "auto".into(),
    }
}

pub fn steam_run_wanted(args: &[String]) -> bool {
    let choice = steam_run_choice(args);
    choice == "always" || (choice == "auto" && is_nixos())
}

pub fn steam_run_in_use(args: &[String]) -> Option<PathBuf> {
    if steam_run_wanted(args) {
        find_steam_run()
    } else {
        None
    }
}

/// What goes in front of a game's command: [steam-run], or nothing when it isn't wanted or needed.
pub fn steam_run_prefix(args: &[String], quiet: bool) -> R<Vec<String>> {
    // The launcher runs inside steam-run already (for its window): so do the games it starts.
    if !steam_run_wanted(args) || std::env::var_os(crate::display::IN_STEAM_RUN).is_some() {
        return Ok(vec![]);
    }
    if let Some(found) = find_steam_run() {
        if !quiet {
            say(&format!("Starting through {}.", found.display()));
        }
        return Ok(vec![found.to_string_lossy().into_owned()]);
    }
    if steam_run_choice(args) == "always" {
        return fail(STEAM_RUN_HELP);
    }
    // NixOS without it: say so, but still try, in case this one happens to work.
    if !quiet {
        say(&format!(
            "This looks like NixOS, where games need steam-run to find their libraries, but steam-run wasn't found.\n{STEAM_RUN_HELP}"
        ));
    }
    Ok(vec![])
}

// ── ICU: .NET needs it, and some distributions don't give TumThai a libicu it can find ─────────

/// Some(true/false) when it can be told whether .NET will find ICU (libicuuc), else None.
pub fn has_icu() -> Option<bool> {
    static ICU: OnceLock<Option<bool>> = OnceLock::new();
    *ICU.get_or_init(look_for_icu)
}

fn look_for_icu() -> Option<bool> {
    let mut folders: Vec<String> =
        std::env::var("LD_LIBRARY_PATH").unwrap_or_default().split(':').filter(|f| !f.is_empty()).map(String::from).collect();
    folders.extend(["/usr/lib", "/usr/lib64", "/lib", "/lib64", "/usr/local/lib"].map(String::from));
    folders.push(format!("/usr/lib/{}-linux-gnu", machine()));
    let mut looked = false;
    for folder in folders {
        let Ok(entries) = std::fs::read_dir(&folder) else { continue };
        looked = true;
        if entries.flatten().any(|e| e.file_name().to_string_lossy().starts_with("libicuuc.so")) {
            return Some(true);
        }
    }
    if which("ldconfig").is_some() || Path::new("/sbin/ldconfig").exists() {
        let program = if which("ldconfig").is_some() { "ldconfig" } else { "/sbin/ldconfig" };
        let found = command_output(program, &["-p"], Duration::from_secs(15));
        if !found.is_empty() {
            looked = true;
            if found.contains("libicuuc.so") {
                return Some(true);
            }
        }
    }
    if looked {
        Some(false)
    } else {
        None
    }
}

/// Whether TumThai is likely to stop at startup for want of ICU.
pub fn icu_missing() -> bool {
    match has_icu() {
        // Nothing to look at: on NixOS that's normal (everything lives in /nix/store), elsewhere assume it's fine.
        None => is_nixos(),
        Some(found) => !found,
    }
}

pub fn icu_help() -> String {
    format!(
        "{LAZER_NAME} (and .NET) needs ICU for text, dates and sorting.\n\
         The proper fix is to install it:\n  \
         Debian, Ubuntu, Mint:  sudo apt install libicu-dev\n  \
         Fedora:                sudo dnf install libicu\n  \
         Arch, Manjaro:         sudo pacman -S icu\n  \
         NixOS:                 start through steam-run (Settings), or add pkgs.icu\n\
         If you can't, turn on \"Start without ICU\" in Settings (or: somtum set no-icu on). \
         {LAZER_NAME} then starts in .NET's invariant mode, which gets it running, but text, dates \
         and sorting can come out wrong and it isn't a well-tested way to play."
    )
}

/// Whether to start TumThai without ICU: the setting, or --no-icu on the command line.
pub fn icu_bypass(args: &[String]) -> bool {
    args.iter().any(|a| a == "--no-icu") || Settings::load().flag("lazer_no_icu")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(newer("1.0.10", "1.0.9"));
        assert!(newer("2.0.0", "1.0.9"));
        assert!(newer("2.3.18-fd", "2.3.17"));
        assert!(!newer("2.3.18-fd", "2.3.18"));
        assert!(!newer("1.0.9", "1.0.9"));
        assert!(!newer("1.0", "1.0.0"));
        assert!(!newer("x", "1.0"));
    }

    #[test]
    fn os_release_lines() {
        let m = parse_os_release("NAME=\"Arch Linux\"\nID=arch\n# comment\nPRETTY_NAME='Arch'\n");
        assert_eq!(m["NAME"], "Arch Linux");
        assert_eq!(m["ID"], "arch");
        assert_eq!(m["PRETTY_NAME"], "Arch");
    }
}

#[cfg(all(test, unix))]
mod appimage_tests {
    use super::runs_from_appimage;
    use std::path::Path;

    fn env(vars: &[&str]) -> Vec<u8> {
        vars.join("\0").into_bytes()
    }

    #[test]
    fn the_game_counts_and_what_it_opened_does_not() {
        let wanted = vec![b"APPIMAGE=/home/a/TumThai.AppImage".to_vec()];
        let e = env(&["HOME=/home/a", "APPIMAGE=/home/a/TumThai.AppImage", "APPDIR=/tmp/.mount_TumThaXYZ"]);
        assert!(runs_from_appimage(&e, Some(Path::new("/tmp/.mount_TumThaXYZ/usr/bin/tumthai")), &wanted));
        assert!(!runs_from_appimage(&e, Some(Path::new("/usr/lib/firefox/firefox")), &wanted));
        // unreadable program, or no APPDIR: counted, as before
        assert!(runs_from_appimage(&e, None, &wanted));
        assert!(runs_from_appimage(&env(&["APPIMAGE=/home/a/TumThai.AppImage"]), Some(Path::new("/usr/bin/x")), &wanted));
        // another AppImage
        assert!(!runs_from_appimage(&env(&["APPIMAGE=/home/a/Other.AppImage", "APPDIR=/tmp/.mount_O"]), Some(Path::new("/tmp/.mount_O/x")), &wanted));
    }
}
