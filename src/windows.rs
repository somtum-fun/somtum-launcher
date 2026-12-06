//! Windows: running processes, osu!'s registry entry, TumThai's own installer, stable through the Somtum Patcher,
//! self-update, and installing the launcher (Start menu, desktop, installed apps) as the WPF launcher does.

use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;
use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};

use crate::config::*;
use crate::logs::{game_env, log};
use crate::net::{download, manifest, remove, Item};
use crate::out::{fail, say, Fail, R};
use crate::settings::{self, Settings};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The names (lower case, e.g. "osu!.exe") of the processes running now.
pub fn process_names() -> Vec<String> {
    let mut names = Vec::new();
    // SAFETY: a toolhelp snapshot walked with a correctly sized PROCESSENTRY32W, then closed.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return names;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snapshot, &mut entry) != 0;
        while more {
            let len = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(entry.szExeFile.len());
            names.push(String::from_utf16_lossy(&entry.szExeFile[..len]).to_lowercase());
            more = Process32NextW(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
    }
    names
}

pub fn running(exe: &str) -> bool {
    let exe = exe.to_lowercase();
    process_names().contains(&exe)
}

/// Under Wine: the Patcher's injector deadlocks against osu!'s loader there, so stable goes through
/// --launch-and-inject instead.
pub fn is_wine() -> bool {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    // SAFETY: looking up an export of the already-loaded ntdll.
    unsafe {
        let ntdll = GetModuleHandleA(c"ntdll.dll".as_ptr().cast());
        !ntdll.is_null() && GetProcAddress(ntdll, c"wine_get_version".as_ptr().cast()).is_some()
    }
}

/// Command-line output goes to the terminal the launcher was started from (it's a window program).
pub fn attach_console() {
    use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
    // SAFETY: no arguments to get wrong; failing (no parent console) is fine.
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

// ── osu!(stable) ───────────────────────────────────────────────────────────────────────────────

/// osu!'s installer registers HKCR\osu!\shell\open\command as "<path>\osu!.exe" "%1".
fn registered_osu() -> Option<PathBuf> {
    let key = winreg::RegKey::predef(winreg::enums::HKEY_CLASSES_ROOT).open_subkey(r"osu!\shell\open\command").ok()?;
    let command: String = key.get_value("").ok()?;
    let command = command.trim();
    let path = if let Some(rest) = command.strip_prefix('"') {
        rest.split('"').next()?.to_string()
    } else {
        command.split(' ').next()?.to_string()
    };
    Some(PathBuf::from(path))
}

/// The player's osu!.exe: the one they picked, else the one osu!'s installer registered (then kept).
pub fn find_osu() -> Option<PathBuf> {
    if let Some(p) = Settings::load().str("osu_path").map(PathBuf::from).filter(|p| p.is_file()) {
        return Some(p);
    }
    let found = registered_osu().filter(|p| p.is_file())?;
    let _ = settings::set_str("osu_path", &found.to_string_lossy());
    Some(found)
}

/// "off", "stable" or "experimental" (the WPF launcher's patcher_mode, else its older with_patcher).
pub fn patcher_mode(s: &Settings) -> String {
    match s.str("patcher_mode").as_deref() {
        Some(m @ ("off" | "stable" | "experimental")) => m.to_string(),
        _ if s.0.get("with_patcher") == Some(&Value::Bool(false)) => "off".into(),
        _ => "stable".into(),
    }
}

fn patcher_has_launch(version: Option<&str>) -> bool {
    let parts: Vec<u64> = version.unwrap_or("").split('.').filter_map(|p| p.parse().ok()).collect();
    parts >= vec![1, 5, 38]
}

pub fn stable(with_patcher: bool) -> R<Option<String>> {
    let Some(osu) = find_osu() else {
        return fail("osu! wasn't found. Install osu! from its own website, or choose your osu!.exe.");
    };
    if running("osu!.exe") {
        return fail("osu! is already running. Close it, then try again.");
    }
    let s = Settings::load();
    let data = manifest(false);
    let patcher = data.as_ref().and_then(|d| d.get("patcher"));
    let item = Item::from(patcher);
    let version = patcher.and_then(|p| p.get("version")).and_then(Value::as_str).map(String::from);
    let patcher_exe = stable_dir().join("somtum-patcher.exe");
    match item {
        Some(item) if s.str("patcher_version") != version || !patcher_exe.exists() => {
            download(&item, &patcher_exe, "Getting the latest anti-cheat and patcher...")?;
            for name in ["pkms.dll", "pkms_injector.exe"] {
                remove(&stable_dir().join(name));
            }
            settings::change(&[("patcher_version", version.clone().map(Value::String))])?;
        }
        None if !patcher_exe.exists() => {
            return fail(format!("Can't reach {} to get what stable needs. Check your connection and try again.", dl_host()));
        }
        _ => {}
    }
    let installed = Settings::load().str("patcher_version");
    let wine = is_wine();
    if !wine && !patcher_has_launch(installed.as_deref()) {
        return fail("This launcher needs a newer Somtum Patcher. Please try again later.");
    }

    // osu! leaves .require_update when it wants ppy's updater on the next start: that would replace the files
    // it was prepared with, so it goes before anything starts.
    if let Some(dir) = osu.parent() {
        let _ = fs::remove_file(dir.join(".require_update"));
    }

    say("Starting osu!...");
    let osu_arg = osu.to_string_lossy();
    let mode = if wine { format!("--launch-and-inject=\"{osu_arg}\"") } else { format!("--launch=\"{osu_arg}\"") };
    let mut cmd = Command::new(&patcher_exe);
    cmd.raw_arg(&mode);
    if with_patcher {
        cmd.arg("--with-patcher");
    }
    cmd.current_dir(stable_dir()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW);
    game_env(&mut cmd);
    if let Some((_, file)) = crate::logs::output_file("stable-patcher", &cmd) {
        if let (Ok(out), Ok(err)) = (file.try_clone(), file.try_clone()) {
            cmd.stdout(Stdio::from(out)).stderr(Stdio::from(err));
        }
    }
    let recording = if Settings::load().flag("logging") { " (recording logs)" } else { "" };
    log(&format!(
        "Starting stable{}{}{recording}: {}",
        if with_patcher { " with the patcher" } else { "" },
        if wine { " (Wine: through the patcher)" } else { " (through the patcher)" },
        osu.display()
    ));
    let mut child = cmd.spawn().map_err(|_| launch_failed())?;
    // It exits once osu! has started with everything attached (3 minutes at most).
    let started = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed().as_secs() < 180 => std::thread::sleep(std::time::Duration::from_millis(200)),
            _ => {
                let _ = child.kill();
                return Err(launch_failed());
            }
        }
    };
    // Never say which part refused: one plain message and our Discord. The code goes in the launcher's log.
    log(&format!("Stable's starter finished, exit code {}", status.code().unwrap_or(-1)));
    if !status.success() {
        return Err(launch_failed());
    }
    Ok(Some("osu! started.".into()))
}

fn launch_failed() -> Fail {
    Fail(format!("Launch failed. Please try again, and if it keeps happening, ask on our Discord ({DISCORD})."))
}

// ── TumThai: installed with its own installer (Velopack), then it updates itself ────────────────

/// The setting holding the package id of the TumThai setup this launcher last installed: the installer
/// decides the folder, so what the download is called is what we go looking for afterwards.
const LAZER_PACK_SETTING: &str = "lazer_pack_id";

/// The package ids TumThai may be installed under, most likely first: the one we installed last (the
/// download server may serve another flavour's packages), then this build's own.
fn lazer_pack_ids() -> Vec<String> {
    let mut ids: Vec<String> = Settings::load().str(LAZER_PACK_SETTING).into_iter().collect();
    if !ids.iter().any(|id| id == LAZER_PACK_ID) {
        ids.push(LAZER_PACK_ID.to_string());
    }
    ids
}

/// Where a Velopack package put itself: the InstallLocation in the uninstall entry its own installer wrote
/// (wherever that is), else %LocalAppData%\<package id>. Only a real install (it has `current\`) counts.
fn velopack_dir(id: &str) -> Option<PathBuf> {
    let registered = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey(format!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{id}"))
        .ok()
        .and_then(|key| key.get_value::<String, _>("InstallLocation").ok())
        .map(PathBuf::from)
        .filter(|dir| crate::velopack::is_install(dir));
    registered.or_else(|| Some(local_app_data().join(id)).filter(|dir| crate::velopack::is_install(dir)))
}

/// Velopack's launch stub of the installed TumThai: named after the package's main exe (tumthai.exe), or
/// after its title (TumThai.exe, TumThai Dev.exe) in older installs. None when none is installed.
pub fn lazer_stub() -> Option<PathBuf> {
    let preferred = ["tumthai.exe".to_string(), format!("{LAZER_NAME}.exe")];
    lazer_pack_ids().iter().filter_map(|id| velopack_dir(id)).find_map(|dir| crate::velopack::stub_at(&dir, &preferred))
}

/// An older launcher's portable copy of a stream (%LocalAppData%\somtum\lazer, lazer-next).
fn lazer_portable(next: bool) -> PathBuf {
    lazer_dir(next).join(format!("{LAZER_NAME}.exe"))
}

/// The installed TumThai's version (Velopack's current\sq.version), e.g. "2026.1107.1" or "2026.1107.1-next".
pub fn installed_version(stub: &Path) -> Option<String> {
    crate::velopack::version_at(stub.parent()?)
}

/// The stream's TumThai to start, with its version, or None when it isn't installed.
pub fn lazer_installed(next: bool) -> Option<(PathBuf, String)> {
    if let Some(stub) = lazer_stub() {
        let version = installed_version(&stub).unwrap_or_else(|| "?".into());
        return (version.contains("-next") == next).then_some((stub, version));
    }
    let portable = lazer_portable(next);
    portable.exists().then(|| (portable, "?".into()))
}

/// Whether TumThai is installed as an app, but in the other stream (installing this one replaces it).
pub fn lazer_other_stream(next: bool) -> bool {
    lazer_stub().and_then(|stub| installed_version(&stub)).is_some_and(|v| v.contains("-next") != next)
}

pub fn lazer_running() -> bool {
    running("tumthai.exe")
}

pub fn lazer(next: bool) -> R<Option<String>> {
    let name = if next { LAZER_NEXT_NAME } else { LAZER_NAME };
    if lazer_installed(next).is_none() {
        let data = manifest(false);
        let release = data.as_ref().and_then(|d| d.get(if next { "lazer_next" } else { "lazer" }));
        let Some(setup) = Item::from(release.and_then(|r| r.get("windows_x64"))) else {
            return fail(format!("Can't reach {} to download {name}. Check your connection and try again.", dl_host()));
        };
        // Which package this setup is: the folder it installs into is named after it, so remember it before
        // looking for the install (a server may serve packages built under another name than this build's).
        let pack_id = crate::velopack::pack_id_from_setup(&setup.url);
        let exe = downloads().join(if next { "TumThaiNext-Setup.exe" } else { "TumThai-Setup.exe" });
        download(&setup, &exe, &format!("Downloading {name}..."))?;
        say(&format!("Installing {name}..."));
        // --silent: no dialogs. It installs into %LocalAppData%\<app> (over the other stream if that's there) and
        // adds the Start menu and installed-apps entries.
        let mut setup = Command::new(&exe);
        setup.arg("--silent").creation_flags(CREATE_NO_WINDOW);
        // Record logs: the installer's own detailed log (Velopack's --verbose --log).
        if crate::logs::recording() {
            let dir = log_dir().join("games");
            let _ = fs::create_dir_all(&dir);
            let file = dir.join(format!("tumthai-installer-{}.log", chrono::Local::now().format("%Y%m%d-%H%M%S")));
            setup.arg("--verbose").arg("--log").arg(&file);
            log(&format!("{name}'s installer log: {}", file.display()));
        }
        log(&format!("Installing {name}: {} --silent", exe.display()));
        let status = setup.status();
        log(&format!(
            "{name}'s installer finished: {}",
            match &status {
                Ok(s) => format!("exit code {}", s.code().unwrap_or(-1)),
                Err(e) => format!("didn't start ({e})"),
            }
        ));
        remove(&exe);
        if let Some(id) = &pack_id {
            if Settings::load().str(LAZER_PACK_SETTING).as_ref() != Some(id) {
                log(&format!("{name}'s package is {id}"));
                let _ = settings::set_str(LAZER_PACK_SETTING, id);
            }
        }
        match status {
            Ok(s) if s.success() => {}
            // The installer can stop with an error after it has put the files in place (a previous install
            // still open, for one). What counts is whether the stream is there now.
            Ok(s) if lazer_installed(next).is_some() => {
                log(&format!("{name}'s installer reported {} but the install is there", s.code().unwrap_or(-1)));
            }
            Ok(_) if lazer_running() => {
                return fail(format!("{name} is open. Close it, then try again."));
            }
            Ok(s) => return fail(format!("{name}'s installer stopped with an error ({}).", s.code().unwrap_or(-1))),
            Err(e) => return fail(format!("{name}'s installer didn't start ({e}).")),
        }
        if lazer_installed(next).is_none() {
            let where_ = lazer_stub().map(|s| s.display().to_string()).unwrap_or_else(|| "nowhere we know of".into());
            log(&format!("{name} not found after installing (looked for {}; found {where_})", lazer_pack_ids().join(", ")));
            return fail(format!("{name} didn't install. Try its installer from the download page."));
        }
    }
    let (exe, version) = lazer_installed(next).unwrap();
    log(&format!("Starting {name} {version}: {}", exe.display()));
    say(&format!("Starting {name}..."));
    let mut cmd = Command::new(&exe);
    cmd.current_dir(exe.parent().unwrap_or(Path::new(".")));
    let (child, output) = crate::games::spawn_logged(&mut cmd, "tumthai").map_err(|e| Fail(format!("{name} couldn't start ({e}).")))?;
    crate::games::watch(child, name, output)?;
    Ok(Some(format!("{name} started.")))
}

// ── The launcher itself ────────────────────────────────────────────────────────────────────────

const EXE_NAME: &str = "somtum-launcher.exe";

pub fn install_folder() -> PathBuf {
    local_app_data().join("Programs").join(APP_NAME)
}

pub fn installed_exe() -> PathBuf {
    install_folder().join(EXE_NAME)
}

fn same(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

pub fn is_installed_copy() -> bool {
    same(&crate::games::exe_path(), &installed_exe())
}

/// A plain download started by double-click: not the installed copy, not portable, not the setup (which installs
/// itself without asking). Then the launcher asks Install / Portable / Not now.
pub fn should_offer_install() -> bool {
    let name = crate::games::exe_path().file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    !is_installed_copy() && !is_portable() && !name.contains("setup")
}

/// Turns this copy portable: the "portable" marker next to the exe (config::is_portable) moves its data to "data\".
pub fn make_portable() -> std::io::Result<()> {
    fs::write(crate::config::exe_dir().join("portable"), b"This launcher keeps its data in the data folder next to it.\r\n")
}

/// Whether this run should install itself: the setup download ("setup" in its name), or --install.
pub fn should_install(args: &[String]) -> bool {
    let name = crate::games::exe_path().file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    !is_installed_copy() && !is_portable() && (args.iter().any(|a| a == "--install") || name.contains("setup"))
}

fn shortcut_paths() -> [PathBuf; 2] {
    let appdata = lazer_data_parent();
    [
        appdata.join(r"Microsoft\Windows\Start Menu\Programs").join(format!("{APP_NAME}.lnk")),
        crate::logs::desktop_dir().join(format!("{APP_NAME}.lnk")),
    ]
}

/// A .lnk through Windows' own shell object (PowerShell's WScript.Shell; no extra library).
fn shortcut(path: &Path, target: &Path) -> R<()> {
    let q = |p: &Path| p.to_string_lossy().replace('\'', "''");
    let script = format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');$s.TargetPath='{}';$s.WorkingDirectory='{}';\
         $s.IconLocation='{},0';$s.Description='Play on {SERVER_NAME}';$s.Save()",
        q(path),
        q(target),
        q(target.parent().unwrap_or(Path::new("."))),
        q(target)
    );
    let ok = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .is_ok_and(|s| s.success());
    if ok {
        Ok(())
    } else {
        fail("The shortcuts couldn't be made.")
    }
}

fn uninstall_key() -> String {
    format!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{UNINSTALL_KEY}")
}

fn register() -> std::io::Result<()> {
    let (key, _) = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).create_subkey(uninstall_key())?;
    let exe = installed_exe().to_string_lossy().into_owned();
    key.set_value("DisplayName", &APP_NAME)?;
    key.set_value("DisplayVersion", &VERSION)?;
    key.set_value("Publisher", &SERVER_NAME)?;
    key.set_value("DisplayIcon", &exe)?;
    key.set_value("InstallLocation", &install_folder().to_string_lossy().into_owned())?;
    key.set_value("UninstallString", &format!("\"{exe}\" --uninstall"))?;
    key.set_value("URLInfoAbout", &format!("https://osu.{SERVER_NAME}/home/download"))?;
    key.set_value("NoModify", &1u32)?;
    key.set_value("NoRepair", &1u32)?;
    let size = fs::metadata(installed_exe()).map(|m| (m.len() / 1024) as u32).unwrap_or(0);
    key.set_value("EstimatedSize", &size)
}

/// Keeps the installed-apps entry's version current (after a self-update).
pub fn refresh_version() {
    if !is_installed_copy() {
        return;
    }
    if let Ok(key) = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey_with_flags(uninstall_key(), winreg::enums::KEY_SET_VALUE) {
        let _ = key.set_value("DisplayVersion", &VERSION);
    }
}

/// Installs this copy (or updates the installed one), with shortcuts and an installed-apps entry, and starts it.
pub fn install() -> R<Option<String>> {
    fs::create_dir_all(install_folder())?;
    if !is_installed_copy() {
        if running_copy_of(&installed_exe()) {
            return fail(format!("{APP_NAME} is open. Close it, then try again."));
        }
        fs::copy(crate::games::exe_path(), installed_exe())?;
    }
    for link in shortcut_paths() {
        shortcut(&link, &installed_exe())?;
    }
    register()?;
    log(&format!("Installed to {}", installed_exe().display()));
    Ok(Some(format!("Installed: {APP_NAME} is in the Start menu and on your desktop.")))
}

fn running_copy_of(exe: &Path) -> bool {
    // The installed copy is locked while it runs: renaming it to itself fails then.
    exe.exists() && fs::rename(exe, exe).is_err()
}

/// Uninstalls: shortcuts, the installed-apps entry and the program (and, when asked, what it downloaded).
pub fn uninstall(remove_data: bool) {
    for link in shortcut_paths() {
        let _ = fs::remove_file(link);
    }
    let _ = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).delete_subkey_all(uninstall_key());
    // This exe is running: a hidden cmd removes the folder once it has closed.
    let mut targets = format!("\"{}\"", install_folder().display());
    if remove_data {
        targets += &format!(" \"{}\"", root().display());
    }
    let _ = Command::new("cmd.exe")
        .raw_arg(format!("/c timeout /t 2 /nobreak >nul & rmdir /s /q {targets}"))
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

/// The list's newer Rust launcher for Windows, with its version.
pub fn latest_launcher(data: Option<&Value>) -> Option<(String, Item)> {
    let release = data?.get("self")?.get("windows_x86_64")?;
    let version = release.get("version")?.as_str()?.to_string();
    let item = Item::from(Some(release))?;
    crate::sys::newer(&version, VERSION).then_some((version, item))
}

/// Self-update: Windows won't overwrite a running exe, but it does let one be renamed. The running one becomes
/// <name>.old (removed on the next start) and the new one takes its name; a restart then runs the new one.
pub fn update() -> R<Option<String>> {
    let data = manifest(true);
    let Some((latest, item)) = latest_launcher(data.as_ref()) else {
        say(&format!("{APP_NAME} {VERSION} is the latest."));
        return Ok(None);
    };
    let exe = crate::games::exe_path();
    let pending = root().join("pending").join(EXE_NAME);
    download(&item, &pending, &format!("Downloading {APP_NAME} {latest}..."))?;
    let old = exe.with_extension("exe.old");
    let _ = fs::remove_file(&old);
    fs::rename(&exe, &old)?;
    if let Err(e) = fs::rename(&pending, &exe).or_else(|_| fs::copy(&pending, &exe).map(|_| ())) {
        let _ = fs::rename(&old, &exe);
        return Err(e.into());
    }
    let _ = fs::remove_file(&pending);
    say(&format!("{APP_NAME} is now {latest}."));
    Ok(Some(latest))
}

/// After an update: the old exe goes, and the installed-apps entry shows the new version.
pub fn after_update() {
    let _ = fs::remove_file(crate::games::exe_path().with_extension("exe.old"));
    refresh_version();
}

/// A file picked with Windows' own dialog.
pub fn choose_file(title: &str, filter: Option<(&str, &str)>) -> Option<String> {
    let mut dialog = rfd::FileDialog::new().set_title(title);
    if let Some((name, ext)) = filter {
        dialog = dialog.add_filter(name, &[ext]);
    }
    dialog.pick_file().map(|p| p.to_string_lossy().into_owned())
}

/// Which .NET Framework runtimes Windows has: (2.0/3.5 for the 2008-2015 legacy builds, 4.x for our stable client).
/// Windows 10/11 ship 4.8 but leave 3.5 switched off (an optional feature), so 3.5 is the one usually missing.
pub fn net_framework() -> (bool, bool) {
    let installed = |sub: &str| {
        winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE)
            .open_subkey(format!(r"SOFTWARE\Microsoft\NET Framework Setup\NDP\{sub}"))
            .ok()
            .and_then(|k| k.get_value::<u32, _>("Install").ok())
            == Some(1)
    };
    (installed("v3.5") || installed("v2.0.50727"), installed(r"v4\Full") || installed(r"v4\Client"))
}

/// Turns on Windows' .NET Framework 3.5 feature (Windows asks for admin rights; DISM shows its progress in its own
/// window and downloads the files from Windows Update).
pub fn install_net35() -> std::io::Result<()> {
    Command::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            "Start-Process -Verb RunAs -FilePath dism.exe -ArgumentList '/online','/enable-feature','/featurename:NetFx3','/all'",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
}
