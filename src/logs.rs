//! The launcher's log, and `export-logs`: every log in one zip on the Desktop.

use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

use zip::write::SimpleFileOptions;

use crate::config::*;
use crate::out::R;
use crate::settings::Settings;
use crate::stable::{find_osu_exe, find_osu_wine, winepath};
use crate::sys::{command_output, distro_name, kernel, machine};

/// One line in the launcher's log (logs/launcher.log), for a crash report. Never in the way of anything.
pub fn log(line: &str) {
    let _ = (|| -> std::io::Result<()> {
        let dir = log_dir();
        fs::create_dir_all(&dir)?;
        let path = dir.join("launcher.log");
        if fs::metadata(&path).is_ok_and(|m| m.len() > 2 * 1024 * 1024) {
            fs::rename(&path, dir.join("launcher.old.log"))?;
        }
        let mut f = OpenOptions::new().create(true).append(true).open(path)?;
        writeln!(f, "{} {}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"), line.trim_end())
    })();
}

pub fn log_start() {
    log(&"-".repeat(64));
    log(&format!("{APP_NAME} {VERSION} for {SERVER_NAME}"));
    log(&format!("System: {}, kernel {}, {}", distro_name(), kernel(), machine()));
}

/// Record logs (Settings → Advanced): the games write logs, and what the launcher starts has its output kept.
pub fn recording() -> bool {
    Settings::load().flag("logging")
}

/// Where a started program's output goes while Record logs is on: logs/games/<name>-<time>.log, which starts with
/// what was run (program, arguments, folder, the variables the launcher set). The newest 10 per name are kept.
pub fn output_file(name: &str, cmd: &Command) -> Option<(PathBuf, fs::File)> {
    if !recording() {
        return None;
    }
    let dir = log_dir().join("games");
    fs::create_dir_all(&dir).ok()?;
    let safe: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c.to_ascii_lowercase() } else { '_' }).collect();
    prune(&dir, &safe, 9);
    let path = dir.join(format!("{safe}-{}.log", chrono::Local::now().format("%Y%m%d-%H%M%S")));
    let mut f = fs::File::create(&path).ok()?;
    let args: Vec<String> = cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
    let _ = writeln!(f, "# {APP_NAME} {VERSION}, {}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S %z"));
    let _ = writeln!(f, "# program: {}", cmd.get_program().to_string_lossy());
    let _ = writeln!(f, "# arguments: {}", args.join(" "));
    if let Some(dir) = cmd.get_current_dir() {
        let _ = writeln!(f, "# folder: {}", dir.display());
    }
    for (k, v) in cmd.get_envs() {
        let _ = writeln!(f, "# env: {}={}", k.to_string_lossy(), v.map(|v| v.to_string_lossy().into_owned()).unwrap_or_else(|| "(removed)".into()));
    }
    let _ = writeln!(f, "# ---- output ----");
    log(&format!("{name}'s output: {}", path.display()));
    Some((path, f))
}

/// Keeps the newest `keep` logs/games/<name>-*.log.
fn prune(dir: &Path, name: &str, keep: usize) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    let mut files: Vec<(PathBuf, SystemTime)> = entries
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(&format!("{name}-")))
        .filter_map(|e| Some((e.path(), e.metadata().ok()?.modified().ok()?)))
        .collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.1));
    for (path, _) in files.into_iter().skip(keep) {
        let _ = fs::remove_file(path);
    }
}

/// What a Wine game is started with: with Record logs on, where it writes its log (pkms, the legacy builds).
pub fn game_env(cmd: &mut Command) {
    if recording() {
        let _ = fs::create_dir_all(log_dir());
        cmd.env("SOMTUM_LOG", "1").env("SOMTUM_LOG_DIR", winepath(&log_dir()));
        // Wine: its errors, and each DLL it loads (what a game crash or the anti-cheat's module check is about).
        if std::env::var_os("WINEDEBUG").is_none() {
            cmd.env("WINEDEBUG", "fixme-all,err+all,+loaddll");
        }
    }
}

pub fn desktop_dir() -> PathBuf {
    let home = home_dir();
    if cfg!(windows) {
        // OneDrive moves the desktop when its backup is on.
        let onedrive = std::env::var_os("OneDrive").map(|d| PathBuf::from(d).join("Desktop"));
        return [onedrive, Some(home.join("Desktop"))].into_iter().flatten().find(|d| d.is_dir()).unwrap_or(home);
    }
    let found = command_output("xdg-user-dir", &["DESKTOP"], Duration::from_secs(5));
    if !found.is_empty() && Path::new(&found).is_dir() && Path::new(&found) != home {
        return PathBuf::from(found);
    }
    let desktop = home.join("Desktop");
    if desktop.is_dir() {
        desktop
    } else {
        home
    }
}

fn on_off(on: bool) -> &'static str {
    if on {
        "on"
    } else {
        "off"
    }
}

fn system_summary() -> String {
    let s = Settings::load();
    let graphics: Vec<String> = command_output("lspci", &[], Duration::from_secs(10))
        .lines()
        .filter(|l| l.contains("VGA") || l.contains("3D"))
        .map(String::from)
        .collect();
    let wine = command_output("wine", &["--version"], Duration::from_secs(10));
    let mut builds: Vec<String> = fs::read_dir(legacy_dir())
        .map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    builds.sort();
    let lines = [
        format!("Exported: {}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S %z")),
        format!("Launcher: {APP_NAME} {VERSION} for {SERVER_NAME}"),
        format!("System: {}, kernel {}, {}", distro_name(), kernel(), machine()),
        format!("Graphics: {}", if graphics.is_empty() { "unknown".into() } else { graphics.join("; ") }),
        format!("Wine (system): {}", if wine.is_empty() { "not found" } else { &wine }),
        format!(
            "osu-winello's Wine: {}",
            match find_osu_wine() {
                Some(p) => {
                    let v = command_output(&p.to_string_lossy(), &["n", "--wine", "--version"], Duration::from_secs(10));
                    format!("{} ({})", p.display(), if v.is_empty() { "version unknown" } else { &v })
                }
                None => "not found".into(),
            }
        ),
        format!("osu-winello's osu!: {}", find_osu_exe().unwrap_or_else(|| "not found".into())),
        format!(
            "osu-winello configs: {}",
            if cfg!(unix) {
                crate::winello_cfg::WinelloConfig::load().summary().unwrap_or_else(|| "none".into())
            } else {
                "n/a".into()
            }
        ),
        format!("Wine for legacy: {}", s.str("legacy_wine").unwrap_or_else(|| "auto".into())),
        format!(
            "steam-run: {}; start without ICU: {}",
            s.str("steam_run").unwrap_or_else(|| "auto".into()),
            on_off(s.flag("lazer_no_icu"))
        ),
        format!("Record logs: {}", on_off(s.flag("logging"))),
        format!(
            "{LAZER_NAME}: {}; {LAZER_NEXT_NAME}: {}",
            s.str("lazer_version").unwrap_or_else(|| "not downloaded".into()),
            s.str("lazer_next_version").unwrap_or_else(|| "not downloaded".into())
        ),
        format!("Patcher: {}", s.str("patcher_version").unwrap_or_else(|| "not downloaded".into())),
        format!("Legacy builds: {}", if builds.is_empty() { "none".into() } else { builds.join(", ") }),
    ];
    lines.join("\n") + "\n"
}

/// .log files under `folder` from the last 14 days, newest first, at most 60.
fn recent_logs(folder: &Path, recursive: bool) -> Vec<(PathBuf, SystemTime)> {
    let cutoff = SystemTime::now() - Duration::from_secs(14 * 86400);
    let mut found = Vec::new();
    let mut stack = vec![folder.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let Ok(kind) = e.file_type() else { continue };
            let path = e.path();
            if kind.is_dir() {
                if recursive {
                    stack.push(path);
                }
            } else if e.file_name().to_string_lossy().to_lowercase().ends_with(".log") {
                if let Ok(t) = e.metadata().and_then(|m| m.modified()) {
                    if t >= cutoff {
                        found.push((path, t));
                    }
                }
            }
        }
    }
    found.sort_by_key(|f| std::cmp::Reverse(f.1));
    found.truncate(60);
    found
}

fn add<W: Write + Seek>(z: &mut zip::ZipWriter<W>, folder: &Path, into: &str, recursive: bool) {
    if !folder.is_dir() {
        return;
    }
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (full, _) in recent_logs(folder, recursive) {
        let result = (|| -> std::io::Result<()> {
            let mut f = fs::File::open(&full)?;
            let size = f.metadata()?.len();
            const MAX: u64 = 8 * 1024 * 1024;
            if size > MAX {
                f.seek(SeekFrom::End(-(MAX as i64)))?;
            }
            let mut data = Vec::new();
            f.read_to_end(&mut data)?;
            let rel = full.strip_prefix(folder).unwrap_or(&full).to_string_lossy().into_owned();
            z.start_file(format!("{into}/{rel}"), options).map_err(std::io::Error::other)?;
            z.write_all(&data)
        })();
        if let Err(e) = result {
            log(&format!("Leaving {} out of the logs: {e}", full.display()));
        }
    }
}

/// Every log in one zip on the Desktop: the launcher's, the games' (with Record logs on), TumThai's own,
/// osu!'s Logs folder and each legacy build's crash log, with a summary of the computer. No passwords.
pub fn export_logs() -> R<String> {
    let path = desktop_dir().join(format!("{DATA_NAME}-logs-{}.zip", chrono::Local::now().format("%Y%m%d-%H%M%S")));
    log(&format!("Exporting logs to {}", path.display()));
    let mut z = zip::ZipWriter::new(fs::File::create(&path)?);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    z.start_file("system.txt", options)?;
    z.write_all(system_summary().as_bytes())?;
    add(&mut z, &log_dir(), "launcher", true);
    for folder in LAZER_DATA_DIRS {
        add(&mut z, &lazer_data_parent().join(folder).join("logs"), &format!("tumthai/{folder}"), true);
    }
    // Windows: TumThai's installer and updater (Velopack) log next to the installed app, wherever that is.
    #[cfg(windows)]
    {
        let dir = crate::windows::lazer_stub()
            .and_then(|stub| stub.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| local_app_data().join(LAZER_PACK_ID));
        add(&mut z, &dir, "tumthai/installer", false);
    }
    if let Some(osu) = find_osu_exe().filter(|_| cfg!(windows)) {
        if let Some(dir) = Path::new(&osu).parent() {
            add(&mut z, &dir.join("Logs"), "stable", true);
        }
    } else if let Some(osu) = find_osu_exe() {
        if osu.get(1..3) == Some(":\\") {
            let unix = osu[2..].replace('\\', "/");
            if let Some(dir) = Path::new(&unix).parent() {
                add(&mut z, &dir.join("Logs"), "stable", true);
            }
        }
    }
    // Our stable client: its own folder (pkms-debug.log lands there when Record logs is off) and the crash
    // reports it keeps in the osu! folder it plays from.
    for stream in crate::stable_client::STREAMS {
        add(&mut z, &crate::stable_client::client_dir(stream), &format!("stable-client/{stream}"), false);
    }
    if let Some(dir) = crate::stable_client::find_osu_dir() {
        add(&mut z, &dir.join("CrashReports"), "stable/CrashReports", false);
        // The folder the stable client plays from: its Logs (runtime/network/performance) even where the osu!.exe
        // lookup above finds nothing (e.g. an osu-winello folder on NixOS).
        add(&mut z, &dir.join("Logs"), "stable-client/Logs", true);
    }
    if let Ok(entries) = fs::read_dir(legacy_dir()) {
        let mut builds: Vec<String> = entries.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        builds.sort();
        for build in builds {
            let dir = legacy_dir().join(&build);
            add(&mut z, &dir, &format!("legacy/{build}"), false);
            add(&mut z, &dir.join("Logs"), &format!("legacy/{build}"), true);
        }
    }
    z.finish()?;
    show_in_files(&path);
    Ok(format!("Logs saved to {}. Send that file with your report.", path.display()))
}

/// Opens the file manager on the file (selected where the file manager can), else on its folder.
pub fn show_in_files(path: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", path.display())).spawn();
    }
    #[cfg(unix)]
    show_in_linux_files(path);
}

#[cfg(unix)]
fn show_in_linux_files(path: &Path) {
    let uri = format!("file://{}", percent_path(path));
    let shown = Command::new("dbus-send")
        .args([
            "--session",
            "--dest=org.freedesktop.FileManager1",
            "--type=method_call",
            "/org/freedesktop/FileManager1",
            "org.freedesktop.FileManager1.ShowItems",
            &format!("array:string:{uri}"),
            "string:",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !shown {
        if let Some(dir) = path.parent() {
            let _ = crate::games::spawn_detached(Command::new("xdg-open").arg(dir));
        }
    }
}

fn percent_path(path: &Path) -> String {
    let mut out = String::new();
    for b in path.to_string_lossy().bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out += &format!("%{b:02X}");
        }
    }
    out
}
