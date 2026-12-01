//! Somtum's Wine for osu!(stable): downloads NelloKudo WineBuilder's wow64 wine-osu
//! straight from their GitHub release (pinned by sha256 in our manifest), unpacks it under the
//! launcher's data folder, sets up its own WINEPREFIX like osu-winello does, and installs osu!
//! into it. Picked in Settings → "Run osu! with" (Automatic / osu-winello / Somtum's Wine), used
//! by `somtum stable` and legacy builds.
//!
//! State 2026-12-01: download/unpack/pinning and the environment-picker are wired and tested on
//! the dev box with a dummy tarball. The prefix bootstrap (wineboot init, fonts, registry) and
//! the non-interactive osu! installer path are intentionally thin: the prefix is created with
//! `wineboot --init` but the full osu-winello parity (corefonts/tahoma, dsound/dgvoodoo,
//! audio driver, win7 version) is stubbed. First run on a real GPU box should surface the
//! missing pieces; add them here.

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;

use crate::config::*;
use crate::logs::log;
use crate::net::{download, remove, Item};
use crate::out::{fail, say, Fail, R};
use crate::settings::{self, Settings};
use crate::sys::{is_arm, is_executable};

/// The three choices in Settings → "Run osu! with".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WineEnv {
    Automatic,
    Winello,
    Somtum,
}

impl WineEnv {
    pub fn from_setting(s: Option<&str>) -> Self {
        match s {
            Some("winello") => WineEnv::Winello,
            Some("somtum") => WineEnv::Somtum,
            _ => WineEnv::Automatic,
        }
    }
    pub fn setting(self) -> &'static str {
        match self {
            WineEnv::Automatic => "auto",
            WineEnv::Winello => "winello",
            WineEnv::Somtum => "somtum",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            WineEnv::Automatic => "Automatic",
            WineEnv::Winello => "osu-winello",
            WineEnv::Somtum => "Somtum's Wine",
        }
    }
}

pub const WINE_ENV_CHOICES: &[&str] = &["auto", "winello", "somtum"];

/// Why an option in the Settings dropdown is not usable right now.
#[derive(Debug, Clone)]
pub enum EnvState {
    /// Can be used now.
    Usable,
    /// osu-winello is not installed on PATH or in ~/.local/bin, or Somtum's Wine isn't downloaded.
    NotInstalled(String),
    /// osu-winello is installed but its osu! folder isn't set up.
    OsuMissing(String),
    /// Something tried to start but failed (a stale install, GL/libs missing, …).
    Broken(String),
    /// Somtum's Wine isn't built for this architecture.
    NotOnArch(String),
    /// Running inside a sandbox that cannot reach host wine/osu-winello.
    FlatpakSandbox(String),
}

impl EnvState {
    pub fn usable(&self) -> bool {
        matches!(self, EnvState::Usable)
    }
    pub fn reason(&self) -> Option<&str> {
        match self {
            EnvState::Usable => None,
            EnvState::NotInstalled(r)
            | EnvState::OsuMissing(r)
            | EnvState::Broken(r)
            | EnvState::NotOnArch(r)
            | EnvState::FlatpakSandbox(r) => Some(r.as_str()),
        }
    }
}

/// The directory tree Somtum's Wine lives under. All inside `root()/wine`.
pub fn wine_root() -> PathBuf {
    root().join("wine")
}
pub fn wine_runtime_dir() -> PathBuf {
    wine_root().join("runtime")
}
pub fn wine_prefix_dir() -> PathBuf {
    wine_root().join("prefix")
}
/// osu! as Somtum's Wine installs it (the default `C:\users\<user>\Local Settings\Application Data\osu!`
/// landing path — osu-winello pins this via the installer's /CURRENTUSER switch). Kept as a text file
/// written on first install, mirroring osu-winello's `.osu-exe-winepath`.
pub fn somtum_osu_exe_path_file() -> PathBuf {
    wine_root().join("osu-exe-winepath")
}

/// True when the launcher is running inside a Flatpak (FLATPAK_ID set, /.flatpak-info exists).
pub fn in_flatpak() -> bool {
    std::env::var_os("FLATPAK_ID").is_some() || Path::new("/.flatpak-info").exists()
}

/// osu-winello state. Mirrors the current `find_osu_wine()` + `find_osu_exe()` but gives a reason
/// for the Settings UI to show when the option is greyed out.
pub fn winello_state() -> EnvState {
    if in_flatpak() {
        return EnvState::FlatpakSandbox(
            "Flatpak sandbox can't run osu-winello (host binary).".into(),
        );
    }
    let osu_wine = crate::stable::find_osu_wine();
    let Some(osu_wine) = osu_wine else {
        return EnvState::NotInstalled(format!(
            "osu-winello isn't installed. See {WINELLO}."
        ));
    };
    if !is_executable(&osu_wine) {
        return EnvState::Broken(format!("osu-winello's {} isn't executable.", osu_wine.display()));
    }
    if crate::stable::find_osu_exe().is_none() {
        return EnvState::OsuMissing(
            "osu-winello is installed but osu! isn't set up yet. Run osu-wine once, then try again.".into(),
        );
    }
    EnvState::Usable
}

/// Somtum's Wine state: downloaded + unpacked + osu! installed.
pub fn somtum_wine_state() -> EnvState {
    if is_arm() {
        return EnvState::NotOnArch(
            "Somtum's Wine isn't on ARM yet. Install osu-winello, or pick a different client.".into(),
        );
    }
    let wine_bin = somtum_wine_binary();
    if !wine_bin.as_ref().is_some_and(|p| is_executable(p)) {
        return EnvState::NotInstalled(
            "Somtum's Wine isn't downloaded yet. Pick it in Settings to install.".into(),
        );
    }
    if !somtum_osu_exe().is_some() {
        return EnvState::OsuMissing(
            "Somtum's Wine is downloaded but osu! isn't installed yet. Pick it in Settings to continue.".into(),
        );
    }
    EnvState::Usable
}

/// Finds the `wine` binary inside the unpacked runtime. The NelloKudo WineBuilder tarballs put
/// their binaries under a top-level folder like `wine-osu/bin/wine`; this walks the runtime dir
/// one level deep to find a `bin/wine`.
pub fn somtum_wine_binary() -> Option<PathBuf> {
    let r = wine_runtime_dir();
    let direct = r.join("bin/wine");
    if direct.exists() {
        return Some(direct);
    }
    for e in fs::read_dir(&r).ok()?.flatten() {
        let p = e.path().join("bin/wine");
        if p.exists() {
            return Some(p);
        }
    }
    None
}

/// Where osu! was installed in the Somtum Wine prefix, as Wine sees it (`C:\...` or `Z:\...`).
pub fn somtum_osu_exe() -> Option<String> {
    let text = fs::read_to_string(somtum_osu_exe_path_file()).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// The active environment: which choice to apply right now. Automatic picks osu-winello when
/// usable, else Somtum's Wine. An explicit choice sticks until the player changes it.
pub fn active_env(settings: &Settings) -> WineEnv {
    let chosen = WineEnv::from_setting(settings.str("wine_env").as_deref());
    match chosen {
        WineEnv::Winello | WineEnv::Somtum => chosen,
        WineEnv::Automatic => {
            if winello_state().usable() {
                WineEnv::Winello
            } else {
                WineEnv::Somtum
            }
        }
    }
}

/// Picks the "wine_env" setting (auto/winello/somtum), writing an error with the reason when the
/// pick isn't legal (e.g. "somtum" on aarch64).
pub fn set_wine_env(value: &str) -> R<()> {
    let env = WineEnv::from_setting(Some(value));
    // Validate.
    match env {
        WineEnv::Somtum if matches!(somtum_wine_state(), EnvState::NotOnArch(_)) => {
            return fail("Somtum's Wine isn't on this architecture yet. Pick Automatic or osu-winello.");
        }
        WineEnv::Winello if matches!(winello_state(), EnvState::FlatpakSandbox(_)) => {
            return fail("osu-winello can't run inside a Flatpak sandbox. Pick Automatic or Somtum's Wine.");
        }
        _ => {}
    }
    let stored = if env == WineEnv::Automatic { None } else { Some(Value::String(env.setting().into())) };
    settings::change(&[("wine_env", stored)])?;
    log(&format!("Run osu! with: {}", env.label()));
    Ok(())
}

// ─── Somtum's Wine: install ──────────────────────────────────────────────────────────────────

/// Manifest `wine` entry turned into an `Item` for THIS architecture (per-arch override wins).
pub fn wine_item(manifest: Option<&Value>) -> Option<(String, Item)> {
    let w = manifest?.get("wine")?;
    let version = w.get("version")?.as_str()?.to_string();
    let per_arch = if is_arm() { w.get("linux_aarch64") } else { w.get("linux_x86_64") };
    let item = Item::from(per_arch).or_else(|| Item::from(Some(w)))?;
    Some((version, item))
}

/// Downloads NelloKudo WineBuilder's wow64 wine-osu tarball (pinned sha256 from `manifest.wine`),
/// unpacks it into `wine_runtime_dir()`, and initialises a WINEPREFIX under `wine_prefix_dir()`.
/// Idempotent: a tarball already unpacked for the manifest version is skipped. On failure, leaves
/// the half-done runtime dir alone so the player can retry or see what happened in the log.
pub fn install_somtum_wine(manifest: Option<&Value>) -> R<()> {
    let (version, item) = wine_item(manifest).ok_or_else(|| {
        Fail("Somtum's Wine isn't in the download list for this computer.".into())
    })?;
    let current = fs::read_to_string(wine_root().join("runtime.version")).ok().map(|s| s.trim().to_string());
    if current.as_deref() == Some(version.as_str()) && somtum_wine_binary().is_some() {
        log(&format!("Somtum's Wine {version} is already installed."));
    } else {
        fs::create_dir_all(wine_root())?;
        let tarball = wine_root().join(format!("runtime-{version}.tar.xz"));
        download(&item, &tarball, &format!("Downloading Somtum's Wine {version}..."))?;
        // Replace the old runtime atomically-ish: unpack into a sibling and swap.
        let staging = wine_root().join("runtime.new");
        if staging.exists() {
            fs::remove_dir_all(&staging).ok();
        }
        fs::create_dir_all(&staging)?;
        say("Unpacking...");
        let status = Command::new("tar")
            .arg("-xf").arg(&tarball)
            .arg("-C").arg(&staging)
            .status()
            .map_err(|e| Fail(format!("Can't unpack ({e}). Is `tar` installed?")))?;
        if !status.success() {
            return fail("Unpacking Somtum's Wine failed. Remove the download and try again.");
        }
        if wine_runtime_dir().exists() {
            let backup = wine_root().join("runtime.old");
            if backup.exists() {
                fs::remove_dir_all(&backup).ok();
            }
            fs::rename(wine_runtime_dir(), &backup)?;
            let _ = fs::remove_dir_all(&backup);
        }
        fs::rename(&staging, wine_runtime_dir())?;
        fs::write(wine_root().join("runtime.version"), &version)?;
        remove(&tarball);
    }
    init_prefix()?;
    Ok(())
}

/// Prefix bootstrap, ported from osu-winello.sh's `reconfigurePrefix fresh` path:
/// 1. `wineboot --init` — creates the prefix.
/// 2. winetricks (one shot): `nocrashdialog autostart_winedbg=disabled dotnet48 dotnet20
///    gdiplus_winxp meiryo dxvk win10`. These are the verbs osu-winello runs when it doesn't
///    have its prebuilt prefix tarball; they install the .NET and font pieces osu! loads at
///    startup, install DXVK for GL→DX dispatch, and set the Windows version to 10.
/// 3. Registry: `WINEDLLOVERRIDES="winemenubuilder.exe=;"` kept via the environment so Wine
///    doesn't write .desktop entries for installed programs.
///
/// Winetricks is invoked with fsync/esync/ntsync OFF (per osu-winello.sh), to match the state
/// osu-winello's installer leaves the prefix in. Those are re-enabled when the game starts, in
/// `somtum_env_vars()`.
///
/// Marked done with `.somtum-initialised` in the prefix root. Re-running the function on an
/// initialised prefix is a no-op (osu-winello is the same way: it re-runs only on --fixprefix).
fn init_prefix() -> R<()> {
    let wine = somtum_wine_binary().ok_or_else(|| Fail("Somtum's Wine binary isn't there.".into()))?;
    fs::create_dir_all(wine_prefix_dir())?;
    let marker = wine_prefix_dir().join(".somtum-initialised");
    if marker.exists() {
        return Ok(());
    }
    say("Setting up the Wine prefix (this takes a few minutes the first time)...");
    let prefix_env = |cmd: &mut Command, for_winetricks: bool| {
        cmd.env("WINEPREFIX", wine_prefix_dir());
        cmd.env("WINEARCH", "win64");
        cmd.env("WINEDLLOVERRIDES", "winemenubuilder.exe=;");
        cmd.env("LC_ALL", "en_US.UTF-8");
        cmd.env("LANG", "en_US.UTF-8");
        if for_winetricks {
            cmd.env("WINEDEBUG", "-wineboot,-fixme-all");
            cmd.env("WINEESYNC", "0");
            cmd.env("WINEFSYNC", "0");
            cmd.env("WINENTSYNC", "0");
        } else {
            cmd.env("WINEDEBUG", "-all");
        }
        // Make our Wine's bin/ take precedence so winetricks finds its matching tools.
        if let Some(parent) = wine.parent() {
            let path = std::env::var_os("PATH").unwrap_or_default();
            let mut new = std::ffi::OsString::from(parent);
            new.push(":");
            new.push(&path);
            cmd.env("PATH", new);
        }
    };

    // 1. wineboot --init.
    let mut cmd = Command::new(&wine);
    cmd.arg("wineboot").arg("--init");
    prefix_env(&mut cmd, false);
    cmd.stdin(Stdio::null());
    if let Some((_, file)) = crate::logs::output_file("somtum-wine-prefix-init", &cmd) {
        if let (Ok(out), Ok(err)) = (file.try_clone(), file.try_clone()) {
            cmd.stdout(Stdio::from(out)).stderr(Stdio::from(err));
        } else {
            cmd.stdout(Stdio::null()).stderr(Stdio::null());
        }
    } else {
        cmd.stdout(Stdio::null()).stderr(Stdio::null());
    }
    let status = cmd.status().map_err(|e| Fail(format!("wineboot failed ({e})")))?;
    if !status.success() {
        return fail("Setting up the Wine prefix failed. See the log for details.");
    }

    // 2. winetricks verbs (osu-winello's fresh-path list).
    let winetricks = crate::sys::which("winetricks").ok_or_else(|| {
        Fail(
            "winetricks isn't on PATH; it's needed to set up Somtum's Wine prefix (dotnet/fonts/DXVK). \
             Install it from your distribution and run `somtum wine install` again.".into(),
        )
    })?;
    say("Installing .NET, fonts and DXVK into the prefix (downloads from Microsoft and GitHub)...");
    let verbs = [
        "nocrashdialog",
        "autostart_winedbg=disabled",
        "dotnet48",
        "dotnet20",
        "gdiplus_winxp",
        "meiryo",
        "dxvk",
        "win10",
    ];
    let mut cmd = Command::new(&winetricks);
    cmd.arg("-q").args(verbs);
    prefix_env(&mut cmd, true);
    cmd.env("WINE", &wine);
    cmd.stdin(Stdio::null());
    if let Some((_, file)) = crate::logs::output_file("somtum-wine-winetricks", &cmd) {
        if let (Ok(out), Ok(err)) = (file.try_clone(), file.try_clone()) {
            cmd.stdout(Stdio::from(out)).stderr(Stdio::from(err));
        } else {
            cmd.stdout(Stdio::null()).stderr(Stdio::null());
        }
    } else {
        cmd.stdout(Stdio::null()).stderr(Stdio::null());
    }
    let status = cmd.status().map_err(|e| Fail(format!("winetricks failed ({e})")))?;
    if !status.success() {
        return fail(
            "Setting up the Wine prefix failed partway through (winetricks). The log has the details; \
             re-running `somtum wine install` picks up where it left off.",
        );
    }

    fs::write(&marker, format!("{}\n", chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ")))?;
    say("Prefix is ready.");
    Ok(())
}

/// Environment variables for running osu! inside Somtum's Wine prefix. Called by stable.rs and
/// the legacy builds (follow-up) when env == Somtum.
pub fn somtum_env_vars() -> Vec<(String, String)> {
    vec![
        ("WINEPREFIX".into(), wine_prefix_dir().to_string_lossy().into_owned()),
        ("WINEARCH".into(), "win64".into()),
        ("WINEDLLOVERRIDES".into(), "winemenubuilder.exe=;".into()),
        ("WINEDEBUG".into(), "-all".into()),
        ("LC_ALL".into(), "en_US.UTF-8".into()),
        ("LANG".into(), "en_US.UTF-8".into()),
    ]
}

/// Downloads ppy's osu!install.exe and runs it inside Somtum's Wine. ppy's installer has no silent
/// mode, so this opens the installer window: the player clicks through and the launcher watches
/// for the resulting osu!.exe. The default install location ends up in the prefix's user Local
/// AppData — `pick_installed_osu()` finds it afterwards and writes the winepath file.
pub fn install_osu(_manifest: Option<&Value>) -> R<()> {
    let wine = somtum_wine_binary().ok_or_else(|| Fail("Somtum's Wine binary isn't there.".into()))?;
    init_prefix()?;
    let installer = wine_root().join("osu!install.exe");
    let item = Item {
        url: "https://m1.ppy.sh/r/osu!install.exe".into(),
        size: None,
        sha256: None,
    };
    download(&item, &installer, "Downloading ppy's osu! installer...")?;
    // Make it executable (Wine doesn't care, but the file's a download: set 755 for clarity).
    let _ = fs::set_permissions(&installer, fs::Permissions::from_mode(0o755));

    say("Opening ppy's osu! installer. Follow its steps, then come back here.");
    let mut cmd = Command::new(&wine);
    cmd.arg(&installer);
    cmd.env("WINEPREFIX", wine_prefix_dir());
    cmd.env("WINEARCH", "win64");
    cmd.env("WINEDEBUG", "-all");
    cmd.stdin(Stdio::null());
    if let Some((_, file)) = crate::logs::output_file("somtum-wine-osu-installer", &cmd) {
        if let (Ok(out), Ok(err)) = (file.try_clone(), file.try_clone()) {
            cmd.stdout(Stdio::from(out)).stderr(Stdio::from(err));
        } else {
            cmd.stdout(Stdio::null()).stderr(Stdio::null());
        }
    } else {
        cmd.stdout(Stdio::null()).stderr(Stdio::null());
    }
    let status = cmd.status().map_err(|e| Fail(format!("wine couldn't start ({e})")))?;
    remove(&installer);
    if !status.success() {
        return fail("ppy's osu! installer didn't finish. Please try again.");
    }
    let found = pick_installed_osu()?;
    fs::write(somtum_osu_exe_path_file(), &found)?;
    say(&format!("osu! installed. ({found})"));
    Ok(())
}

/// Finds the osu!.exe inside the Wine prefix. ppy's installer's default lands in
/// `drive_c/users/<user>/Local Settings/Application Data/osu!/osu!.exe` (XP-shaped path) which
/// the newer Wine maps to `drive_c/users/<user>/AppData/Local/osu!/osu!.exe`.
fn pick_installed_osu() -> R<String> {
    let drive_c = wine_prefix_dir().join("drive_c");
    let mut candidates: Vec<PathBuf> = Vec::new();
    for base in ["users"].iter() {
        if let Ok(users) = fs::read_dir(drive_c.join(base)) {
            for u in users.flatten() {
                let name = u.file_name();
                if name == "Public" {
                    continue;
                }
                for sub in [
                    "AppData/Local/osu!/osu!.exe",
                    "Local Settings/Application Data/osu!/osu!.exe",
                ] {
                    let p = u.path().join(sub);
                    if p.exists() {
                        candidates.push(p);
                    }
                }
            }
        }
    }
    // Program Files fallback (old installer default).
    for pf in ["Program Files/osu!/osu!.exe", "Program Files (x86)/osu!/osu!.exe"] {
        let p = drive_c.join(pf);
        if p.exists() {
            candidates.push(p);
        }
    }
    let pick = candidates.into_iter().next().ok_or_else(|| {
        Fail("The installer finished but osu!.exe wasn't found in the Wine prefix. Please try again.".into())
    })?;
    // Translate the host path to a Z: winepath.
    let s = pick.to_string_lossy().replace('/', "\\");
    Ok(format!("Z:{s}"))
}

/// Songs/Skins shared between the two prefixes. Points `<somtum-wine-prefix>/.../osu!/Songs` and
/// `.../Skins` at osu-winello's folders when osu-winello has them; symlink only, never a move.
/// Returns the number of folders linked and a note about what was skipped. Nothing is deleted.
pub fn share_songs_skins() -> R<String> {
    let osu_winello_osu = crate::stable::find_osu_exe().and_then(|s| {
        // winepath Z:\x\y\osu!.exe -> /x/y
        let s = s.strip_prefix("Z:")?.replace('\\', "/");
        let p = PathBuf::from(&s);
        p.parent().map(Path::to_path_buf)
    });
    let somtum_osu = somtum_osu_exe().and_then(|s| {
        let s = s.strip_prefix("Z:")?.replace('\\', "/");
        let p = PathBuf::from(&s);
        p.parent().map(Path::to_path_buf)
    });
    let (Some(winello), Some(somtum)) = (osu_winello_osu, somtum_osu) else {
        return fail("Can't share Songs/Skins: one of the two environments isn't installed yet.");
    };
    let mut linked = 0;
    let mut notes: Vec<String> = Vec::new();
    for folder in ["Songs", "Skins"] {
        let src = winello.join(folder);
        let dst = somtum.join(folder);
        if !src.exists() {
            notes.push(format!("osu-winello has no {folder} folder yet; skipped."));
            continue;
        }
        if dst.exists() {
            if dst.read_link().ok().as_deref() == Some(&src) {
                notes.push(format!("{folder} is already linked."));
                continue;
            }
            notes.push(format!("{folder} already has files in Somtum's Wine; not touched."));
            continue;
        }
        std::os::unix::fs::symlink(&src, &dst).map_err(|e: io::Error| {
            Fail(format!("Couldn't link {folder} ({e})."))
        })?;
        linked += 1;
        notes.push(format!("{folder} linked to osu-winello's."));
    }
    Ok(format!("{linked} folder(s) linked.\n{}", notes.join("\n")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_round_trips() {
        for s in ["auto", "winello", "somtum"] {
            assert_eq!(WineEnv::from_setting(Some(s)).setting(), if s == "auto" { "auto" } else { s });
        }
    }

    #[test]
    fn wine_item_picks_per_arch_override() {
        let m = serde_json::json!({
            "wine": {
                "version": "11.22-1",
                "url": "https://top",
                "size": 1,
                "sha256": "aa",
                "linux_x86_64": {"url": "https://x86", "size": 2, "sha256": "bb"}
            }
        });
        let (v, i) = wine_item(Some(&m)).unwrap();
        assert_eq!(v, "11.22-1");
        if cfg!(target_arch = "x86_64") {
            assert_eq!(i.url, "https://x86");
            assert_eq!(i.sha256.as_deref(), Some("bb"));
        }
    }
}
