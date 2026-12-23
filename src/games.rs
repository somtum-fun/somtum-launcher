//! TumThai (lazer) and the legacy 2008-2015 builds.

use std::fs;
use std::io::IsTerminal;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
#[cfg(unix)]
use std::os::unix::process::CommandExt;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;

use crate::config::*;
use crate::logs::{game_env, log};
use crate::net::{download, manifest, Item};
use crate::out::{ask, fail, interactive, say, zenity, Fail, R};
use crate::settings::{self, Settings};
#[cfg(unix)]
use crate::stable::{find_osu_wine, osu_wine};
use crate::stable::{start_otd_relay, winepath};
use crate::sys::{icu_bypass, icu_help, icu_missing, is_arm, steam_run_prefix};
#[cfg(unix)]
use crate::sys::{appimage_ok, is_nixos};
#[cfg(unix)]
use crate::sys::which;

/// Starts a game on its own, so closing the launcher (or its terminal) doesn't close it.
pub fn spawn_detached(cmd: &mut Command) -> std::io::Result<()> {
    cmd.stdout(Stdio::null()).stderr(Stdio::null());
    detach(cmd).spawn().map(|_| ())
}

/// spawn_detached for a game: with Record logs on, its output goes to logs/games/<name>-<time>.log.
pub fn spawn_logged(cmd: &mut Command, name: &str) -> std::io::Result<(std::process::Child, Option<PathBuf>)> {
    crate::display::clean_child_env(cmd);
    let output = crate::logs::output_file(name, cmd);
    match &output {
        Some((_, file)) => {
            let err = file.try_clone()?;
            cmd.stdout(Stdio::from(file.try_clone()?)).stderr(Stdio::from(err));
        }
        None => {
            cmd.stdout(Stdio::null()).stderr(Stdio::null());
        }
    }
    let child = detach(cmd).spawn()?;
    log(&format!("{name} started (pid {})", child.id()));
    Ok((child, output.map(|(path, _)| path)))
}

/// Gives a game a few seconds: one that closes with an error straight away is reported (instead of "started"),
/// pointing at its output. Then its exit code and run time go in the launcher's log whenever it ends.
pub fn watch(mut child: std::process::Child, name: &str, output: Option<PathBuf>) -> R<()> {
    let started = std::time::Instant::now();
    while started.elapsed() < std::time::Duration::from_secs(4) {
        match child.try_wait() {
            Ok(Some(status)) => {
                log(&format!("{name} ended after {:.1} s, exit code {}", started.elapsed().as_secs_f32(), exit_text(&status)));
                if status.success() {
                    return Ok(()); // a starter that hands over to the game (Velopack's stub, a wrapper)
                }
                let more = match &output {
                    Some(path) => format!("Its output is in {}.", path.display()),
                    None => "Turn on Record logs (Settings → Advanced) and try again to see why.".into(),
                };
                return fail(format!("{name} closed right after starting (exit code {}). {more}", exit_text(&status)));
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(200)),
            Err(_) => return Ok(()),
        }
    }
    let name = name.to_string();
    std::thread::spawn(move || {
        if let Ok(status) = child.wait() {
            log(&format!("{name} ended after {:.0} s, exit code {}", started.elapsed().as_secs_f32(), exit_text(&status)));
        }
    });
    Ok(())
}

fn exit_text(status: &std::process::ExitStatus) -> String {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return format!("signal {signal}");
        }
    }
    match status.code() {
        Some(code) if !(0..=255).contains(&code) => format!("0x{:08X}", code as u32),
        Some(code) => code.to_string(),
        None => "unknown".into(),
    }
}

fn detach(cmd: &mut Command) -> &mut Command {
    cmd.stdin(Stdio::null());
    crate::display::clean_child_env(cmd);
    // Its own session (Linux) / process group without our console (Windows).
    #[cfg(unix)]
    // SAFETY: setsid is async-signal-safe.
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    #[cfg(windows)]
    cmd.creation_flags(0x0000_0008 | 0x0000_0200); // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP
    cmd
}

/// The command to start a game with. On Linux it runs under a small `sh` that waits for it: steam-run's sandbox
/// (bwrap --die-with-parent) kills the game when its parent goes, and on Linux that parent is the *thread* that started
/// it, which here ends a few seconds later (and the launcher itself may be closed while the game runs). The `sh` lives
/// exactly as long as the game, and passes its exit code on. (A second command after it keeps `sh` from exec-ing it.)
fn parent_shell(command: &[String]) -> Command {
    #[cfg(unix)]
    {
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", "\"$@\"; status=$?; exit $status", "sh"]).args(command);
        cmd
    }
    #[cfg(not(unix))]
    {
        let mut cmd = Command::new(&command[0]);
        cmd.args(&command[1..]);
        cmd
    }
}

pub fn start(command: &[String], cwd: &Path, with_game_env: bool, envs: &[(&str, &str)]) -> R<()> {
    log(&format!("Starting: {} (in {})", command.join(" "), cwd.display()));
    let mut cmd = parent_shell(command);
    cmd.current_dir(cwd);
    if with_game_env {
        game_env(&mut cmd);
    }
    for (k, v) in envs {
        if *k == "DISPLAY" && v.is_empty() {
            cmd.env_remove(k);
        } else {
            cmd.env(k, v);
        }
    }
    // Named after what's started (the AppImage or the .exe, not the steam-run, Wine or trailing flags).
    let target = command
        .iter()
        .rev()
        .find(|s| {
            let lower = s.to_ascii_lowercase();
            lower.ends_with(".exe") || lower.ends_with(".appimage") || s.ends_with("/AppRun")
        })
        .or_else(|| command.iter().rev().find(|s| !s.starts_with('-')))
        .or_else(|| command.last())
        .map(String::as_str)
        .unwrap_or("game");
    let name = target.rsplit(['/', '\\']).next().unwrap_or(target);
    let name = name.rsplit_once('.').map(|(stem, _)| stem).unwrap_or(name);
    let (child, output) = spawn_logged(&mut cmd, name).map_err(|e| Fail(format!("{} couldn't start ({e}).", command[0])))?;
    watch(child, name, output)
}

/// Linux: what the player wants in front of TumThai (Settings, e.g. "gamemoderun mangohud"), split on spaces.
/// Leading VAR=value words go through `env`, as in Steam's launch options.
pub fn launch_prefix(settings: &Settings) -> Vec<String> {
    let words: Vec<String> = settings.str("lazer_launch_prefix").unwrap_or_default().split_whitespace().map(String::from).collect();
    if words.first().is_some_and(|w| w.contains('=')) {
        std::iter::once("env".to_string()).chain(words).collect()
    } else {
        words
    }
}

/// The anti-cheat ships next to every legacy build and our stable client. When it's gone, an antivirus took it
/// (Windows Defender quarantines it as a false positive): starting anyway would only end in "verification timed
/// out", so say what to do instead. Returns true when it's there.
#[allow(dead_code)]
pub fn pkms_present(folder: &Path) -> bool {
    folder.join("pkms.dll").exists()
}

/// Which .NET Framework runtimes are there: (2.0/3.5 for the legacy builds, 4.x for our stable client). Only Windows
/// can be missing them: under Wine the prefix brings its own.
pub fn net_framework() -> (bool, bool) {
    #[cfg(windows)]
    return crate::windows::net_framework();
    #[cfg(not(windows))]
    return (true, true);
}

pub const NET35_MISSING: &str = "The 2008-2015 builds need .NET Framework 3.5. It's part of Windows, just switched off: turn \
it on with \"Install .NET 3.5\" on the Legacy page (Windows asks for admin rights, then downloads it), or in Windows Features \
(Control Panel > Programs > Turn Windows features on or off > .NET Framework 3.5). Then press Play again.";

pub const NET4_MISSING: &str = "Our stable client needs .NET Framework 4. Install .NET Framework 4.8 from Microsoft \
(https://dotnet.microsoft.com/download/dotnet-framework/net48), then press Play again.";

#[allow(dead_code)]
pub const PKMS_MISSING: &str = "Your antivirus (Windows Security / Defender) removed somtum.fun's anti-cheat (pkms.dll), so you \
can't log in or submit scores.\n\nRestore it: Windows Security > Virus & threat protection > Protection history > pkms.dll > \
Actions > Restore (or Allow on device). Then press Play again: the launcher downloads this build again if the file is still \
missing.";

fn has(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

// ── TumThai ───────────────────────────────────────────────────────────────────────────────────

pub struct LazerState {
    /// The installed version (`?` when the AppImage is there but the version wasn't saved), None when missing.
    pub have: Option<String>,
    pub latest: Option<String>,
    /// The list's AppImage for this machine (ARM or x86_64), or its .tar.gz when TumThai comes as a folder here.
    pub build: Option<Item>,
    /// TumThai comes as a plain folder (the .tar.gz) instead of the AppImage: no FUSE here, or NixOS.
    pub folder: bool,
}

/// Linux: the AppImage needs FUSE, and on NixOS it can't find its libraries; the list's .tar.gz (the same files as a
/// folder, started through steam-run on NixOS) works on both. Settings "lazer_package": "appimage" / "folder" force one.
pub fn lazer_wants_folder(settings: &Settings, release: Option<&Value>) -> bool {
    let has_tar = release.is_some_and(|r| r.get(if is_arm() { "linux_arm64_tar" } else { "linux_x64_tar" }).is_some());
    match settings.str("lazer_package").as_deref() {
        Some("appimage") => false,
        Some("folder") => has_tar,
        #[cfg(unix)]
        _ => has_tar && (!appimage_ok() || is_nixos()),
        #[cfg(not(unix))]
        _ => false,
    }
}

pub fn lazer_state(data: Option<&Value>, settings: &Settings, next: bool) -> LazerState {
    let release = data.and_then(|d| d.get(if next { "lazer_next" } else { "lazer" }));
    let folder = lazer_wants_folder(settings, release);
    let installed = if folder { lazer_folder(next).join("AppRun").exists() } else { lazer_appimage(next).exists() };
    let have = installed.then(|| settings.str(if next { "lazer_next_version" } else { "lazer_version" }).unwrap_or_else(|| "?".into()));
    let key = match (is_arm(), folder) {
        (false, false) => "linux_x64",
        (true, false) => "linux_arm64",
        (false, true) => "linux_x64_tar",
        (true, true) => "linux_arm64_tar",
    };
    LazerState {
        have,
        latest: release.and_then(|r| r.get("version")).and_then(Value::as_str).map(String::from),
        build: Item::from(release.and_then(|r| r.get(key))),
        folder,
    }
}

/// Whether TumThai!Next is the TumThai stream picked (the TumThai page, or lazer --next).
pub fn lazer_next_picked(settings: &Settings) -> bool {
    settings.str("lazer_stream").as_deref() == Some("next")
}

pub fn lazer_needs_download(state: &LazerState) -> bool {
    state.build.is_some() && (state.have.is_none() || state.have != state.latest)
}

#[allow(clippy::needless_return)]
pub fn lazer(args: &[String], forced: Option<bool>) -> R<Option<String>> {
    // TumThai and TumThai!Next are one game in two streams: the one asked for is kept as the pick.
    let mut next = forced;
    if next.is_none() && (has(args, "--next") || has(args, "--tumthai")) {
        next = Some(has(args, "--next"));
    }
    if let Some(n) = next {
        settings::set_str("lazer_stream", if n { "next" } else { "tumthai" })?;
    }
    let s = Settings::load();
    let next = next.unwrap_or_else(|| lazer_next_picked(&s));
    // Windows: TumThai's own installer, then it updates itself.
    #[cfg(windows)]
    return {
        let _ = (args, &s);
        crate::windows::lazer(next)
    };
    #[cfg(unix)]
    return lazer_appimage_start(args, &s, next);
}

/// Linux: the AppImage, kept on the list's version by the launcher (it doesn't update itself).
#[cfg(unix)]
fn lazer_appimage_start(args: &[String], s: &Settings, next: bool) -> R<Option<String>> {
    let data = manifest(false);
    let name = if next { LAZER_NEXT_NAME } else { LAZER_NAME };
    let appimage = lazer_appimage(next);
    let state = lazer_state(data.as_ref(), s, next);
    let prefix = steam_run_prefix(args, false)?; // before downloading: no point getting a game that can't start

    // The AppImage doesn't update itself: the launcher keeps it on the list's version.
    if lazer_needs_download(&state) {
        let build = state.build.as_ref().unwrap();
        let latest = state.latest.clone().unwrap_or_default();
        if state.folder {
            let tarball = lazer_dir(next).join("download.tar.gz");
            download(build, &tarball, &format!("Downloading {name} {latest}..."))?;
            unpack_folder(&tarball, &lazer_folder(next))?;
            crate::net::remove(&tarball);
        } else {
            download(build, &appimage, &format!("Downloading {name} {latest}..."))?;
            let mode = fs::metadata(&appimage)?.permissions().mode();
            fs::set_permissions(&appimage, fs::Permissions::from_mode(mode | 0o111))?;
        }
        settings::set_str(if next { "lazer_next_version" } else { "lazer_version" }, &latest)?;
    } else if state.have.is_none() {
        return fail(format!("Can't reach {} to download {name}. Check your connection and try again.", dl_host()));
    }

    // Tells TumThai its updates come from elsewhere (this launcher), so it doesn't look for its own.
    let mut envs = vec![("OSU_EXTERNAL_UPDATE_PROVIDER", "somtum-launcher")];
    // An AppImage without FUSE exits at once (code 127): its runtime can instead unpack itself to a temporary folder
    // and run from there. Only needed until the list has the .tar.gz (then this machine gets the folder anyway).
    if !state.folder && !appimage_ok() {
        envs.push(("APPIMAGE_EXTRACT_AND_RUN", "1"));
        say("FUSE wasn't found, so the AppImage unpacks itself before starting (slower to start).");
    }
    if icu_bypass(args) {
        // .NET's invariant mode: it starts without ICU, but text, dates and sorting can come out wrong.
        envs.push(("DOTNET_SYSTEM_GLOBALIZATION_INVARIANT", "1"));
        say("Starting without ICU (invariant mode). Installing ICU properly is better: see Settings.");
    } else if prefix.is_empty() && icu_missing() {
        // Said, not done: starting in invariant mode behind the player's back would be worse.
        say(&format!("ICU wasn't found, so {name} may not start.\n{}", icu_help()));
    }
    say(&format!("Starting {name}..."));
    let mut command = launch_prefix(&Settings::load());
    command.extend(prefix);
    let program = if state.folder { lazer_folder(next).join("AppRun") } else { appimage };
    command.push(program.to_string_lossy().into_owned());
    start(&command, &lazer_dir(next), false, &envs)?;
    Ok(Some(format!("{name} started.")))
}

/// Unpacks TumThai's .tar.gz next to the old folder, then swaps it in (a failed unpack leaves the old one working).
#[cfg(unix)]
fn unpack_folder(tarball: &Path, folder: &Path) -> R<()> {
    let fresh = folder.with_extension("new");
    let _ = fs::remove_dir_all(&fresh);
    fs::create_dir_all(&fresh)?;
    let ok = Command::new("tar").arg("-xzf").arg(tarball).arg("-C").arg(&fresh).status().is_ok_and(|s| s.success());
    if !ok || !fresh.join("AppRun").exists() {
        let _ = fs::remove_dir_all(&fresh);
        return fail("Unpacking TumThai failed (is tar installed?). Try again.");
    }
    let _ = fs::remove_dir_all(folder);
    fs::rename(&fresh, folder)?;
    Ok(())
}

// ── Legacy (2008-2015) ────────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug)]
pub struct Build {
    pub build: String,
    pub year: String,
    pub note: String,
    pub item: Option<Item>,
}

pub fn legacy_list(data: Option<&Value>) -> Vec<Build> {
    data.and_then(|d| d.get("legacy"))
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|b| {
                    let build = b.get("build")?.as_str().filter(|s| !s.is_empty())?.to_string();
                    Some(Build {
                        build,
                        year: match b.get("year") {
                            Some(Value::Number(n)) => n.to_string(),
                            Some(Value::String(s)) => s.clone(),
                            _ => String::new(),
                        },
                        note: b.get("note").and_then(Value::as_str).unwrap_or_default().to_string(),
                        item: Item::from(Some(b)),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

#[derive(PartialEq, Eq, Debug)]
pub enum LegacyState {
    Missing,
    /// The list has a newer zip.
    Outdated,
    Ready,
}

pub fn legacy_state(entry: &Build, settings: &Settings) -> LegacyState {
    if !legacy_dir().join(&entry.build).join("osu!.exe").exists() {
        return LegacyState::Missing;
    }
    if settings.legacy_installed(&entry.build) != entry.item.as_ref().map(|i| i.url.clone()) {
        return LegacyState::Outdated;
    }
    LegacyState::Ready
}

#[cfg(unix)]
struct LegacyWine {
    args: Vec<String>,
    envs: Vec<(String, String)>,
    own_prefix: bool,
}

/// Wine for the old builds: as chosen in the settings, else osu-winello's when there, else Somtum's Wine / system's.
/// With steam-run and osu-winello PRE_LAUNCH_ARGS in front of it where wanted.
#[cfg(unix)]
fn legacy_wine_unix(args: &[String], winello_cfg: &crate::winello_cfg::WinelloConfig) -> R<LegacyWine> {
    let mut command = if winello_cfg.has_steam_run() {
        vec![]
    } else {
        steam_run_prefix(args, false)?
    };
    command.extend(winello_cfg.pre_launch_args.iter().cloned());
    let chosen = legacy_wine_command()?;
    command.extend(chosen.args);
    Ok(LegacyWine { args: command, envs: chosen.envs, own_prefix: chosen.own_prefix })
}

#[cfg(unix)]
fn legacy_wine_command() -> R<LegacyWine> {
    let s = Settings::load();
    let osu_wine_cmd = || -> R<LegacyWine> {
        Ok(LegacyWine {
            args: vec![osu_wine()?.to_string_lossy().into_owned(), "n".into(), "--wine".into()],
            envs: vec![],
            own_prefix: false,
        })
    };
    match s.str("legacy_wine").as_deref().unwrap_or("auto") {
        "osu-wine" => osu_wine_cmd(),
        "wine" => {
            if which("wine").is_none() {
                return fail("The system's wine wasn't found. Install Wine, or pick another one in the settings.");
            }
            Ok(LegacyWine { args: vec!["wine".into()], envs: vec![], own_prefix: true })
        }
        "custom" => match s.str("legacy_wine_path") {
            Some(p) if crate::sys::is_executable(Path::new(&p)) => {
                Ok(LegacyWine { args: vec![p], envs: vec![], own_prefix: true })
            }
            _ => fail("The Wine chosen in the settings wasn't found. Choose it again, or pick another one."),
        },
        _ => {
            if matches!(crate::wine::active_env(&s), crate::wine::WineEnv::Somtum) && crate::wine::somtum_wine_state().usable() {
                if let Some(bin) = crate::wine::somtum_wine_binary() {
                    return Ok(LegacyWine {
                        args: vec![bin.to_string_lossy().into_owned()],
                        envs: crate::wine::somtum_env_vars(),
                        own_prefix: true,
                    });
                }
            }
            if find_osu_wine().is_some() {
                osu_wine_cmd()
            } else if crate::wine::somtum_wine_state().usable() {
                let bin = crate::wine::somtum_wine_binary()
                    .ok_or_else(|| Fail("Somtum's Wine binary disappeared.".into()))?;
                Ok(LegacyWine {
                    args: vec![bin.to_string_lossy().into_owned()],
                    envs: crate::wine::somtum_env_vars(),
                    own_prefix: true,
                })
            } else if which("wine").is_some() {
                Ok(LegacyWine { args: vec!["wine".into()], envs: vec![], own_prefix: true })
            } else {
                fail(format!(
                    "The legacy clients need Wine with .NET. The easiest way is osu-winello, which sets it up for osu!:\n{WINELLO}"
                ))
            }
        }
    }
}

/// Unpacks a build's zip over its folder: the game keeps songs, scores and settings there.
pub fn unpack(zip_path: &Path, folder: &Path) -> R<()> {
    let mut z = zip::ZipArchive::new(fs::File::open(zip_path)?)?;
    fs::create_dir_all(folder)?;
    for i in 0..z.len() {
        let mut file = z.by_index(i)?;
        let Some(rel) = file.enclosed_name() else {
            return fail("The download has a file outside its folder.");
        };
        let target = folder.join(&rel);
        let base = rel.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if file.is_dir() || (file.size() == 0 && !base.contains('.')) {
            fs::create_dir_all(&target)?;
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        // Never write through a link that points out of the folder.
        if fs::symlink_metadata(&target).is_ok_and(|m| m.file_type().is_symlink()) {
            fs::remove_file(&target)?;
        }
        let mut out = fs::File::create(&target)?;
        std::io::copy(&mut file, &mut out)?;
    }
    Ok(())
}

pub fn legacy(args: &[String]) -> R<Option<String>> {
    let s = Settings::load();
    let data = manifest(false);
    let builds = legacy_list(data.as_ref());

    if has(args, "--list") {
        for b in &builds {
            let mark = if legacy_state(b, &s) != LegacyState::Missing { " (installed)" } else { "" };
            say(&format!("{}  {}{mark}  {}", b.year, b.build, b.note));
        }
        return Ok(None);
    }

    let mut name = args.iter().find(|a| !a.starts_with('-')).cloned().or_else(|| s.str("last_legacy_build"));
    if name.is_none() && (zenity() || interactive()) {
        name = pick_legacy(&builds, None);
    }
    let Some(name) = name else {
        return fail("Which build? See: somtum legacy --list");
    };

    let entry = builds.iter().find(|b| b.build.eq_ignore_ascii_case(&name));
    let folder = legacy_dir().join(entry.map(|e| e.build.as_str()).unwrap_or(&name));
    let exe = folder.join("osu!.exe");
    #[cfg(unix)]
    let winello_cfg = crate::winello_cfg::WinelloConfig::load();
    #[cfg(unix)]
    let LegacyWine { args: wine, envs: somtum_envs, own_prefix } = legacy_wine_unix(args, &winello_cfg)?; // before downloading: no point getting a build that can't start
    #[cfg(windows)]
    let wine: Vec<String> = {
        let _ = args;
        vec![]
    };

    match entry {
        Some(entry) if legacy_state(entry, &s) != LegacyState::Ready => {
            let Some(item) = &entry.item else {
                return fail(format!("{} has no download in the list right now. Please try again later.", entry.build));
            };
            let zip_path = downloads().join(format!("{}.zip", entry.build));
            download(item, &zip_path, &format!("Downloading {}...", entry.build))?;
            say(&format!("Unpacking {}...", entry.build));
            unpack(&zip_path, &folder)?;
            let _ = fs::remove_file(&zip_path);
            let mut s = Settings::load();
            s.set_legacy_installed(&entry.build, &item.url);
            s.save()?;
        }
        Some(_) => {}
        None if !exe.exists() => return fail(format!("{name} isn't in the list of builds. See: somtum legacy --list")),
        None => {}
    }

    if !net_framework().0 {
        return fail(NET35_MISSING);
    }
    if !pkms_present(&folder) {
        // Forget the install so the next Play downloads the build again (after the player allowed the file).
        if let Some(e) = entry {
            let mut s = Settings::load();
            if let Some(m) = s.0.get_mut("legacy_installed").and_then(Value::as_object_mut) {
                m.remove(&e.build);
            }
            let _ = s.save();
        }
        log(&format!("pkms.dll missing in {}", folder.display()));
        return fail(PKMS_MISSING);
    }
    let last = entry.map(|e| e.build.clone()).unwrap_or(name);
    settings::set_str("last_legacy_build", &last)?;
    start_otd_relay();
    #[cfg(unix)]
    winello_cfg.log_loaded();
    say(&format!("Starting {last}..."));
    let mut command = wine;
    command.push(winepath(&exe));
    #[cfg(unix)]
    command.extend(winello_cfg.post_launch_args.iter().cloned());
    #[cfg(unix)]
    let envs: Vec<(&str, &str)> = {
        let mut v: Vec<(&str, &str)> = somtum_envs.iter().map(|(k, val)| (k.as_str(), val.as_str())).collect();
        v.extend(winello_cfg.env_pairs(own_prefix));
        v
    };
    #[cfg(windows)]
    let envs: Vec<(&str, &str)> = vec![];
    start(&command, &folder, true, &envs)?;
    Ok(Some(format!("{last} started.")))
}

/// Asks for a build; Enter (or nothing picked) is the last one played.
pub fn pick_legacy(builds: &[Build], last: Option<String>) -> Option<String> {
    if builds.is_empty() {
        return last;
    }
    if zenity() {
        let mut cmd = Command::new("zenity");
        cmd.args([
            "--list",
            &format!("--title={APP_NAME}"),
            "--text=Pick a build (2008-2015)",
            "--column=Year",
            "--column=Build",
            "--column=Note",
            "--print-column=2",
            "--width=760",
            "--height=520",
        ]);
        for b in builds {
            cmd.args([&b.year, &b.build, &b.note]);
        }
        let out = cmd.stderr(Stdio::null()).output().ok()?;
        if !out.status.success() {
            return None; // cancelled
        }
        let picked = String::from_utf8_lossy(&out.stdout).trim().to_string();
        return if picked.is_empty() { last } else { Some(picked) };
    }
    if !std::io::stdin().is_terminal() {
        return last;
    }
    for (i, b) in builds.iter().enumerate() {
        say(&format!("{:3}. {}  {}", i + 1, b.year, b.build));
    }
    let hint = last.as_ref().map(|l| format!(" (Enter: {l})")).unwrap_or_default();
    let answer = ask(&format!("Number or build{hint}: "));
    if let Ok(n) = answer.parse::<usize>() {
        if (1..=builds.len()).contains(&n) {
            return Some(builds[n - 1].build.clone());
        }
    }
    if answer.is_empty() {
        last
    } else {
        Some(answer)
    }
}

pub fn exe_path() -> PathBuf {
    // Not canonicalized on Windows: that gives \\?\ paths, which shortcuts and the registry would show.
    let exe = std::env::current_exe();
    if cfg!(windows) {
        return exe.unwrap_or_else(|_| PathBuf::from("somtum-launcher.exe"));
    }
    exe.map(|p| crate::sys::realpath(&p)).unwrap_or_else(|_| PathBuf::from("somtum"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_prefix_words() {
        let with = |v: &str| Settings(serde_json::json!({ "lazer_launch_prefix": v }).as_object().cloned().unwrap());
        assert_eq!(launch_prefix(&with("  gamemoderun   mangohud ")), ["gamemoderun", "mangohud"]);
        assert_eq!(launch_prefix(&with("MANGOHUD=1 gamemoderun")), ["env", "MANGOHUD=1", "gamemoderun"]);
        assert!(launch_prefix(&with("")).is_empty());
    }
    use std::io::Write;

    #[test]
    fn list_from_manifest() {
        let v = serde_json::json!({"legacy": [
            {"build": "b20151228.3", "year": 2015, "note": "n", "url": "https://x/a.zip", "size": 5},
            {"year": 2014},
            {"build": "b2013", "year": "2013"}
        ]});
        let l = legacy_list(Some(&v));
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].year, "2015");
        assert_eq!(l[0].item.as_ref().unwrap().size, Some(5));
        assert!(l[1].item.is_none());
    }

    #[test]
    fn unpack_keeps_inside() {
        let dir = tempfile::tempdir().unwrap();
        let zip_path = dir.path().join("a.zip");
        {
            let mut w = zip::ZipWriter::new(fs::File::create(&zip_path).unwrap());
            let o = zip::write::SimpleFileOptions::default();
            w.start_file("osu!.exe", o).unwrap();
            w.write_all(b"MZ").unwrap();
            w.start_file("Data/a.txt", o).unwrap();
            w.write_all(b"x").unwrap();
            w.start_file("Songs", o).unwrap();
            w.finish().unwrap();
        }
        let out = dir.path().join("b");
        unpack(&zip_path, &out).unwrap();
        assert_eq!(fs::read(out.join("osu!.exe")).unwrap(), b"MZ");
        assert!(out.join("Data/a.txt").exists());
        assert!(out.join("Songs").is_dir());

        let evil = dir.path().join("evil.zip");
        {
            let mut w = zip::ZipWriter::new(fs::File::create(&evil).unwrap());
            w.start_file("../x", zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(b"x").unwrap();
            w.finish().unwrap();
        }
        assert!(unpack(&evil, &out).is_err());
        assert!(!dir.path().join("x").exists());
    }
}
