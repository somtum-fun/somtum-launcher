//! osu!(stable) through osu-winello, the OpenTabletDriver relay, and osu!.db's ban flag.

use std::fs;
use std::io::{IsTerminal, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::FileTypeExt;
use std::os::unix::io::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::config::*;
use crate::games::{exe_path, spawn_detached};
use crate::logs::{game_env, log};
use crate::net::{download, manifest, remove, Item};
use crate::out::{ask, fail, say, Fail, R};
use crate::settings::{self, Settings};
use crate::sys::{is_executable, osu_running, realpath, steam_run_prefix, which};

/// osu-winello's osu-wine: the one chosen in the settings, else the one on PATH or in ~/.local/bin.
pub fn find_osu_wine() -> Option<PathBuf> {
    if let Some(chosen) = Settings::load().str("osu_wine") {
        let p = PathBuf::from(chosen);
        if is_executable(&p) {
            return Some(p);
        }
    }
    let default = bin_dir().join("osu-wine");
    which("osu-wine").or_else(|| default.exists().then_some(default))
}

pub fn osu_wine() -> R<PathBuf> {
    find_osu_wine().ok_or_else(|| {
        Fail(format!(
            "osu!(stable) on Linux needs osu-winello, which installs osu! with a Wine made for it.\n\
             Install it first ({WINELLO}):\n\n  \
             git clone https://github.com/NelloKudo/osu-winello.git\n  \
             cd osu-winello\n  \
             chmod +x ./osu-winello.sh\n  \
             ./osu-winello.sh\n\n\
             Then run this again."
        ))
    })
}

/// Where osu-winello installed osu!, as Wine sees it (it saves this itself), or None.
pub fn find_osu_exe() -> Option<String> {
    let text = fs::read_to_string(data_home().join("osuconfig/.osu-exe-winepath")).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// A Linux path as Wine sees it (osu-winello maps / to Z:).
pub fn winepath(path: &Path) -> String {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().unwrap_or_default().join(path)
    };
    format!("Z:{}", normalize(&abs).to_string_lossy().replace('/', "\\"))
}

/// `os.path.abspath`'s cleanup: no `.` or `..` parts, without looking at the disk.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::from("/");
    for part in path.components() {
        match part {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::Normal(p) => out.push(p),
            _ => {}
        }
    }
    out
}

pub fn stable(args: &[String]) -> R<Option<String>> {
    start_otd_relay();
    let wine = osu_wine()?;
    let Some(osu_exe) = find_osu_exe() else {
        return fail("osu-winello's osu! folder wasn't found. Start osu! once with osu-wine, then try again.");
    };
    let s = Settings::load();
    let with_patcher = !args.iter().any(|a| a == "--no-patcher");
    let prefix = steam_run_prefix(args, false)?;

    if osu_running() {
        return fail("osu! is already running. Close it, then try again.");
    }

    // The Somtum Patcher has pkms and its injector inside; it unpacks them next to itself when it starts.
    let data = manifest(false);
    let patcher = data.as_ref().and_then(|d| d.get("patcher"));
    let item = Item::from(patcher);
    let version = patcher.and_then(|p| p.get("version")).and_then(|v| v.as_str()).map(String::from);
    let patcher_exe = stable_dir().join("somtum-patcher.exe");
    match item {
        Some(item) if s.str("patcher_version") != version || !patcher_exe.exists() => {
            download(&item, &patcher_exe, "Getting the latest anti-cheat and patcher...")?;
            for name in ["pkms.dll", "pkms_injector.exe"] {
                remove(&stable_dir().join(name));
            }
            settings::change(&[("patcher_version", version.map(serde_json::Value::String))])?;
        }
        None if !patcher_exe.exists() => {
            return fail(format!("Can't reach {} to get what stable needs. Check your connection and try again.", dl_host()));
        }
        _ => {}
    }

    say("Starting osu!...");
    // Under Wine the injector's remote-thread load deadlocks against osu!'s loader, so the Patcher's
    // --launch-and-inject mode starts osu! and loads everything in-process instead (as the Windows
    // launcher does under Wine).
    let mut command = prefix;
    command.extend([
        wine.to_string_lossy().into_owned(),
        "--wine".into(),
        winepath(&patcher_exe),
        format!("--launch-and-inject={osu_exe}"),
    ]);
    if with_patcher {
        command.push("--with-patcher".into());
    }
    let recording = if Settings::load().flag("logging") { " (recording logs)" } else { "" };
    log(&format!("Starting stable: {}{recording}", command.join(" ")));
    let mut cmd = Command::new(&command[0]);
    cmd.args(&command[1..]).current_dir(stable_dir()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    game_env(&mut cmd);
    crate::display::clean_child_env(&mut cmd);
    let status = cmd.status().map_err(|e| Fail(format!("{} couldn't start ({e}).", command[0])))?;
    // Never say which part refused: one plain message and our Discord. The code goes in the launcher's log.
    log(&format!("Stable's starter finished, exit code {}", status.code().unwrap_or(-1)));
    if !status.success() {
        return fail(format!("Launch failed. Please try again, and if it keeps happening, ask on our Discord ({DISCORD})."));
    }
    Ok(Some("osu! started.".into()))
}

// ── OpenTabletDriver relay ────────────────────────────────────────────────────────────────────
// steam-run (NixOS) gives the game a private /tmp inside a user namespace: the daemon's socket in the host
// /tmp isn't visible there. The relay runs on the host and listens on ROOT/otd-ipc (the home folder is shared
// with the sandbox) while an OpenTabletDriver daemon is running, forwarding each connection to it.

/// The running OpenTabletDriver daemon's IPC socket on the host, or None.
/// .NET puts it in the daemon's $TMPDIR, else /tmp, as CoreFxPipe_OpenTabletDriver.Daemon.
pub fn otd_daemon_socket() -> Option<PathBuf> {
    for entry in fs::read_dir("/proc").ok()?.flatten() {
        let pid = entry.file_name();
        let pid = pid.to_string_lossy();
        if !pid.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let Ok(cmdline) = fs::read(format!("/proc/{pid}/cmdline")) else { continue };
        let found = |needle: &[u8]| cmdline.windows(needle.len()).any(|w| w == needle);
        if !found(b"OpenTabletDriver.Daemon") && !found(b"otd-daemon") {
            continue;
        }
        let mut tmp = "/tmp".to_string();
        if let Ok(environ) = fs::read(format!("/proc/{pid}/environ")) {
            for var in environ.split(|b| *b == 0) {
                if let Some(v) = var.strip_prefix(b"TMPDIR=") {
                    if v.starts_with(b"/") {
                        let v = String::from_utf8_lossy(v).trim_end_matches('/').to_string();
                        tmp = if v.is_empty() { "/tmp".into() } else { v };
                    }
                }
            }
        }
        for path in [format!("{tmp}/CoreFxPipe_OpenTabletDriver.Daemon"), "/tmp/CoreFxPipe_OpenTabletDriver.Daemon".into()] {
            if fs::metadata(&path).is_ok_and(|m| m.file_type().is_socket()) {
                return Some(PathBuf::from(path));
            }
        }
    }
    None
}

/// Starts `somtum otd-relay` in the background. Never stops the game.
pub fn start_otd_relay() {
    let socket = otd_relay_socket();
    if socket.as_os_str().len() >= 108 {
        return;
    }
    let have_daemon = otd_daemon_socket().is_some();
    if spawn_detached(Command::new(exe_path()).arg("otd-relay")).is_err() {
        return;
    }
    if have_daemon {
        for _ in 0..25 {
            if socket.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

fn pump(a: UnixStream, b: UnixStream) {
    let (Ok(mut a2), Ok(mut b2)) = (a.try_clone(), b.try_clone()) else { return };
    let (mut a, mut b) = (a, b);
    let t = std::thread::spawn(move || {
        let _ = std::io::copy(&mut a2, &mut b2);
        let _ = b2.shutdown(std::net::Shutdown::Both);
        let _ = a2.shutdown(std::net::Shutdown::Both);
    });
    let _ = std::io::copy(&mut b, &mut a);
    let _ = a.shutdown(std::net::Shutdown::Both);
    let _ = b.shutdown(std::net::Shutdown::Both);
    let _ = t.join();
}

/// The relay itself. One per user: a second copy finds the lock taken and leaves. Keeps ROOT/otd-ipc bound
/// while the daemon is up and osu! runs (2 minutes to appear).
pub fn otd_relay() -> R<Option<String>> {
    fs::create_dir_all(root())?;
    let socket = otd_relay_socket();
    let lock = fs::File::create(root().join("otd-ipc.lock"))?;
    // SAFETY: flock on a file descriptor we own.
    if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Ok(None);
    }
    let started = Instant::now();
    let mut seen_osu = false;
    let mut last_check: Option<Instant> = None;
    let mut server: Option<UnixListener> = None;
    loop {
        if last_check.is_none_or(|t| t.elapsed() >= Duration::from_secs(10)) {
            last_check = Some(Instant::now());
            if osu_running() {
                seen_osu = true;
            } else if seen_osu || started.elapsed() > Duration::from_secs(120) {
                break;
            }
        }
        if otd_daemon_socket().is_some() {
            if server.is_none() {
                remove(&socket);
                // The socket is the daemon's front door: this user only.
                // SAFETY: umask only changes this process's file creation mask.
                let old = unsafe { libc::umask(0o177) };
                let bound = UnixListener::bind(&socket);
                unsafe { libc::umask(old) };
                let listener = bound?;
                listener.set_nonblocking(true)?;
                server = Some(listener);
            }
        } else if server.take().is_some() {
            remove(&socket);
        }
        let Some(listener) = &server else {
            std::thread::sleep(Duration::from_secs(3));
            continue;
        };
        // Accept for up to 3 seconds, then look at the daemon and osu! again.
        let until = Instant::now() + Duration::from_secs(3);
        while Instant::now() < until {
            match listener.accept() {
                Ok((client, _)) => {
                    let _ = client.set_nonblocking(false);
                    std::thread::spawn(move || {
                        // Looked up per connection: the daemon may have restarted.
                        if let Some(path) = otd_daemon_socket() {
                            if let Ok(upstream) = UnixStream::connect(path) {
                                pump(client, upstream);
                            }
                        }
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(50)),
                Err(_) => break,
            }
        }
    }
    remove(&socket);
    drop(lock);
    Ok(None)
}

// ── osu!.db's ban flag ────────────────────────────────────────────────────────────────────────
// When a server answers a login with -3 ("You are banned"), osu! saves "no logins" at byte 8 (0 = locked,
// 1 = fine) and stays locked on every server for a day. Older files have no such flag: byte 8 is something
// else there. Clearing it only changes this computer: a ban on a server stays.

const OSU_DB_FLAG_FROM: u32 = 20121023;
const OSU_DB_FLAG_OFFSET: u64 = 8;

pub fn osu_db_flagged(path: &Path) -> bool {
    let mut head = [0u8; OSU_DB_FLAG_OFFSET as usize + 1];
    let Ok(mut f) = fs::File::open(path) else { return false };
    if f.read_exact(&mut head).is_err() {
        return false;
    }
    u32::from_le_bytes([head[0], head[1], head[2], head[3]]) >= OSU_DB_FLAG_FROM && head[OSU_DB_FLAG_OFFSET as usize] == 0
}

/// Every osu!.db with the flag set: osu-winello's, other osu folders in ~/.local/share, the legacy builds.
pub fn find_ban_flags() -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = Vec::new();
    // osu-winello keeps osu! one folder down, in osu-wine/osu!; its own files say where if it was moved.
    let mut roots = vec![local_share()];
    if data_home() != local_share() {
        roots.push(data_home());
    }
    for r in roots {
        let Ok(entries) = fs::read_dir(&r) else { continue };
        for e in entries.flatten() {
            if !e.file_name().to_string_lossy().starts_with("osu") {
                continue;
            }
            folders.push(e.path());
            if let Ok(inner) = fs::read_dir(e.path()) {
                folders.extend(inner.flatten().map(|i| i.path()));
            }
        }
    }
    if let Ok(entries) = fs::read_dir(legacy_dir()) {
        folders.extend(entries.flatten().map(|e| e.path()));
    }
    if let Ok(p) = fs::read_to_string(data_home().join("osuconfig/osupath")) {
        folders.push(PathBuf::from(p.trim()));
    }
    if let Some(exe) = find_osu_exe() {
        if exe.get(..2).is_some_and(|d| d.eq_ignore_ascii_case("Z:")) {
            if let Some(dir) = Path::new(&exe[2..].replace('\\', "/")).parent() {
                folders.push(dir.to_path_buf());
            }
        }
    }
    let mut paths: Vec<PathBuf> = folders.iter().map(|f| realpath(&f.join("osu!.db"))).filter(|p| osu_db_flagged(p)).collect();
    paths.sort();
    paths.dedup();
    paths
}

/// Clears the flag, keeping the file as it was in osu!.db.bak.
pub fn clear_ban_flag(path: &Path) -> R<()> {
    if !osu_db_flagged(path) {
        return Ok(());
    }
    let mut bak = path.as_os_str().to_owned();
    bak.push(".bak");
    fs::copy(path, PathBuf::from(bak))?;
    let mut f = fs::OpenOptions::new().write(true).open(path)?;
    f.seek(SeekFrom::Start(OSU_DB_FLAG_OFFSET))?;
    f.write_all(&[1])?;
    log(&format!("Ban flag cleared in {}", path.display()));
    Ok(())
}

/// `somtum ban-flag [--remove]`; in a terminal without --remove it asks before removing.
pub fn ban_flag(args: &[String]) -> R<Option<String>> {
    if let Some(unknown) = args.iter().find(|a| *a != "--remove") {
        return fail(format!("Unknown option \"{unknown}\". Use: somtum ban-flag [--remove]"));
    }
    let paths = find_ban_flags();
    if paths.is_empty() {
        say("No ban flag found.");
        return Ok(None);
    }
    for p in &paths {
        say(&format!("Ban flag found in {}", p.display()));
    }
    let mut remove_it = !args.is_empty();
    if !remove_it && std::io::stdin().is_terminal() {
        remove_it = matches!(ask("Remove it? [y/N] ").to_lowercase().as_str(), "y" | "yes");
    } else if !remove_it {
        say("To remove it: somtum ban-flag --remove");
    }
    if !remove_it {
        return Ok(None);
    }
    if osu_running() {
        return fail("Close osu! first: it writes osu!.db again when it exits.");
    }
    for p in &paths {
        clear_ban_flag(p)?;
    }
    say("Done. A backup is next to each, as osu!.db.bak.");
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wine_paths() {
        assert_eq!(winepath(Path::new("/home/a/b/../c")), "Z:\\home\\a\\c");
        assert_eq!(winepath(Path::new("/x/./osu!.exe")), "Z:\\x\\osu!.exe");
    }

    #[test]
    fn ban_flag_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("osu!.db");
        let mut data = 20140609u32.to_le_bytes().to_vec();
        data.extend([0, 0, 0, 0, 0, 9, 9]);
        fs::write(&p, &data).unwrap();
        assert!(osu_db_flagged(&p));
        clear_ban_flag(&p).unwrap();
        assert!(!osu_db_flagged(&p));
        assert_eq!(fs::read(&p).unwrap()[8], 1);
        assert_eq!(fs::read(dir.path().join("osu!.db.bak")).unwrap(), data);
        // Before the flag existed, byte 8 means something else.
        let mut old = 20120101u32.to_le_bytes().to_vec();
        old.extend([0; 6]);
        fs::write(&p, &old).unwrap();
        assert!(!osu_db_flagged(&p));
    }
}
