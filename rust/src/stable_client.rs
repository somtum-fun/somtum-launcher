//! Our own stable client (somtum-stable.exe): osu!(stable) rebuilt with the anti-cheat inside. Each stream's build
//! lives in its own folder; the game reads the player's osu! folder (osu!.db, Songs, Skins, settings) through
//! SOMTUM_OSU_DIR, and somtum-stable.json next to the exe for starts without the launcher.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::config::*;
use crate::games::{start, unpack};
use crate::net::{download, manifest, Item};
use crate::out::{fail, say, R};
use crate::settings::{self, Settings};
use crate::stable::winepath;

pub const EXE: &str = "somtum-stable.exe";
pub const STREAMS: [&str; 2] = ["stable40", "cuttingedge"];
const INSTALLED_KEY: &str = "stable_client_installed";

#[derive(Clone, Debug)]
pub struct ClientBuild {
    pub stream: String,
    pub version: String,
    pub item: Option<Item>,
}

/// The manifest's `stable_client`: one entry per stream, `{"stable40": {"version", "url", "size", "sha256"}, ...}`.
pub fn list(data: Option<&Value>) -> Vec<ClientBuild> {
    let Some(map) = data.and_then(|d| d.get("stable_client")).and_then(Value::as_object) else {
        return vec![];
    };
    STREAMS
        .iter()
        .filter_map(|stream| {
            let entry = map.get(*stream)?;
            Some(ClientBuild {
                stream: (*stream).to_string(),
                version: entry.get("version").and_then(Value::as_str).unwrap_or_default().to_string(),
                item: Item::from(Some(entry)),
            })
        })
        .collect()
}

pub fn client_dir(stream: &str) -> PathBuf {
    root().join("stable-client").join(stream)
}

/// The stream picked last (stable40 by default).
pub fn picked_stream(settings: &Settings) -> String {
    settings.str("stable_client_stream").filter(|s| STREAMS.contains(&s.as_str())).unwrap_or_else(|| STREAMS[0].to_string())
}

#[derive(PartialEq, Eq, Debug, Clone, Copy)]
pub enum State {
    Missing,
    /// The list has a newer build.
    Outdated,
    Ready,
}

pub fn state(build: &ClientBuild, settings: &Settings) -> State {
    if !client_dir(&build.stream).join(EXE).exists() {
        return State::Missing;
    }
    let installed = settings.0.get(INSTALLED_KEY).and_then(|m| m.get(&build.stream)).and_then(Value::as_str);
    if installed != build.item.as_ref().map(|i| i.url.as_str()) {
        return State::Outdated;
    }
    State::Ready
}

fn set_installed(stream: &str, url: &str) -> std::io::Result<()> {
    let mut s = Settings::load();
    let entry = s.0.entry(INSTALLED_KEY).or_insert_with(|| Value::Object(Map::new()));
    if !entry.is_object() {
        *entry = Value::Object(Map::new());
    }
    entry.as_object_mut().unwrap().insert(stream.to_string(), Value::String(url.to_string()));
    s.save()
}

/// Removes the stream's installed build: its own folder and the launcher's note of it. The player's osu! folder
/// (songs, skins, settings, scores) is never touched: the client only reads it.
pub fn uninstall(stream: &str) -> R<String> {
    if running() {
        return fail("Close the stable client first, then press Uninstall again.");
    }
    let dir = client_dir(stream);
    if dir.exists() {
        fs::remove_dir_all(&dir)?;
    }
    let mut s = Settings::load();
    if let Some(m) = s.0.get_mut(INSTALLED_KEY).and_then(Value::as_object_mut) {
        m.remove(stream);
    }
    let _ = s.save();
    crate::logs::log(&format!("Somtum.Client {stream} uninstalled ({})", dir.display()));
    Ok(format!("The stable client ({stream}) is uninstalled. Your osu! folder, songs and skins are untouched."))
}

/// osu!'s own native files (sound, graphics, video) that the client needs beside its exe. The client's zip doesn't
/// carry them (they're ppy's); the client refuses to start without the first four and opens its own setup instead.
const NATIVES: [&str; 10] = [
    "bass.dll", "libEGL.dll", "libGLESv2.dll", "d3dcompiler_47.dll", "bass_fx.dll",
    "avcodec-51.dll", "avformat-52.dll", "avutil-49.dll", "pthreadGC2.dll", "Microsoft.Ink.dll",
];

/// Copies the natives the client folder is missing from the player's osu! folder. Returns the critical ones
/// (bass, libEGL, libGLESv2, d3dcompiler_47) that are still missing afterwards.
fn copy_natives(osu_dir: &Path, folder: &Path) -> Vec<&'static str> {
    for name in NATIVES {
        let dst = folder.join(name);
        let src = osu_dir.join(name);
        if !dst.exists() && src.is_file() {
            if let Err(e) = fs::copy(&src, &dst) {
                crate::logs::log(&format!("couldn't copy {name} from {}: {e}", osu_dir.display()));
            }
        }
    }
    NATIVES[..4].iter().copied().filter(|n| !folder.join(n).exists()).collect()
}

/// The player's osu! folder: where their osu!.exe is (Windows), or osu-winello's (Linux).
#[allow(clippy::needless_return)]
pub fn find_osu_dir() -> Option<PathBuf> {
    if let Some(dir) = Settings::load().str("stable_client_osu_dir").map(PathBuf::from).filter(|d| looks_like_osu(d)) {
        return Some(dir);
    }
    #[cfg(windows)]
    return crate::windows::find_osu().and_then(|p| p.parent().map(PathBuf::from)).filter(|d| looks_like_osu(d));
    #[cfg(unix)]
    return winello_osu_dir()
        .filter(|d| looks_like_osu(d))
        .or_else(|| somtum_wine_osu_dir().filter(|d| looks_like_osu(d)));
}

#[cfg(unix)]
fn somtum_wine_osu_dir() -> Option<PathBuf> {
    let exe = crate::wine::somtum_osu_exe()?;
    let unix = exe.strip_prefix("Z:")?.replace('\\', "/");
    Path::new(&unix).parent().map(PathBuf::from)
}

/// osu-winello keeps the folder it installed osu! in (a Linux path) in osuconfig/osupath.
#[cfg(unix)]
fn winello_osu_dir() -> Option<PathBuf> {
    let text = fs::read_to_string(data_home().join("osuconfig/osupath")).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| PathBuf::from(text))
}

/// A folder osu! has played from: it has osu!.db or Songs.
pub fn looks_like_osu(dir: &Path) -> bool {
    dir.join("osu!.db").is_file() || dir.join("Songs").is_dir()
}

/// The osu! folder as the game sees it: as it is on Windows, Wine's Z:\... on Linux.
fn game_path(dir: &Path) -> String {
    if cfg!(windows) {
        dir.to_string_lossy().into_owned()
    } else {
        winepath(dir)
    }
}

/// somtum-stable.json next to the exe: the osu! folder for starts without the launcher.
pub fn write_config(folder: &Path, osu_dir: &str) -> std::io::Result<()> {
    let text = serde_json::to_string_pretty(&serde_json::json!({ "osu_dir": osu_dir })).unwrap_or_default();
    let path = folder.join("somtum-stable.json");
    let tmp = folder.join("somtum-stable.json.tmp");
    fs::write(&tmp, text + "\n")?;
    fs::rename(tmp, path)
}

#[allow(clippy::needless_return)]
pub fn running() -> bool {
    #[cfg(windows)]
    return crate::windows::running(EXE);
    #[cfg(unix)]
    return std::process::Command::new("pgrep")
        .args(["-f", r"somtum-stable\.exe"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
}

/// `somtum stable-client [--stream stable40|cuttingedge] [--list]`: installs or updates the stream's build, then
/// starts it on the player's osu! folder.
pub fn stable_client(args: &[String]) -> R<Option<String>> {
    let data = manifest(false);
    let builds = list(data.as_ref());

    if args.iter().any(|a| a == "--list") {
        let s = Settings::load();
        for b in &builds {
            let mark = if state(b, &s) != State::Missing { " (installed)" } else { "" };
            say(&format!("{}  {}{mark}", b.stream, b.version));
        }
        return Ok(None);
    }

    if let Some(i) = args.iter().position(|a| a == "--stream") {
        let Some(stream) = args.get(i + 1).filter(|s| STREAMS.contains(&s.as_str())) else {
            return fail(format!("--stream: {}.", STREAMS.join(" or ")));
        };
        settings::set_str("stable_client_stream", stream)?;
    }
    let s = Settings::load();
    let stream = picked_stream(&s);

    let Some(osu_dir) = find_osu_dir() else {
        return fail(if cfg!(windows) {
            "Your osu! folder wasn't found (it needs osu!.db or Songs). Install osu! from its own website and start it once, or choose your osu!.exe in the launcher."
        } else {
            "Your osu! folder wasn't found (it needs osu!.db or Songs). Install osu! with osu-winello and start it once."
        });
    };
    if running() || crate::sys::osu_running() {
        return fail("osu! is already running. Close it, then try again.");
    }

    #[cfg(unix)]
    let winello_cfg = crate::winello_cfg::WinelloConfig::load();
    #[cfg(unix)]
    let (wine, somtum_envs, own_prefix) = {
        let mut command = if winello_cfg.has_steam_run() {
            vec![]
        } else {
            crate::sys::steam_run_prefix(args, false)?
        };
        command.extend(winello_cfg.pre_launch_args.iter().cloned());
        match crate::wine::active_env(&s) {
            crate::wine::WineEnv::Somtum if crate::wine::somtum_wine_state().usable() => {
                let bin = crate::wine::somtum_wine_binary()
                    .ok_or_else(|| crate::out::Fail("Somtum's Wine binary disappeared.".into()))?;
                command.push(bin.to_string_lossy().into_owned());
                (command, crate::wine::somtum_env_vars(), true)
            }
            _ => {
                command.extend([
                    crate::stable::osu_wine()?.to_string_lossy().into_owned(),
                    "n".into(),
                    "--wine".into(),
                ]);
                (command, vec![], false)
            }
        }
    };
    #[cfg(windows)]
    let wine: Vec<String> = vec![];

    let folder = client_dir(&stream);
    let build = builds.iter().find(|b| b.stream == stream);
    match build {
        Some(b) if state(b, &s) != State::Ready => {
            let Some(item) = &b.item else {
                return fail(format!("The {stream} client has no download in the list right now. Please try again later."));
            };
            let zip_path = downloads().join(format!("somtum-stable-{stream}.zip"));
            download(item, &zip_path, &format!("Downloading the {stream} client..."))?;
            say("Unpacking...");
            unpack(&zip_path, &folder)?;
            let _ = fs::remove_file(&zip_path);
            set_installed(&stream, &item.url)?;
        }
        Some(_) => {}
        None if !folder.join(EXE).exists() => {
            return fail(format!("There's no {stream} client in the list yet. Please try again later."));
        }
        None => {}
    }

    if !crate::games::net_framework().1 {
        return fail(crate::games::NET4_MISSING);
    }
    if !crate::games::pkms_present(&folder) {
        // Forget the install so the next Play downloads it again (after the player allowed the file).
        let mut s = Settings::load();
        if let Some(m) = s.0.get_mut(INSTALLED_KEY).and_then(Value::as_object_mut) {
            m.remove(&stream);
        }
        let _ = s.save();
        crate::logs::log(&format!("pkms.dll missing in {}", folder.display()));
        return fail(crate::games::PKMS_MISSING);
    }
    let missing = copy_natives(&osu_dir, &folder);
    if !missing.is_empty() {
        return fail(format!(
            "Your osu! folder ({}) is missing {}. Start osu! from its own launcher once so it downloads them, then try again.",
            osu_dir.display(),
            missing.join(", ")
        ));
    }
    let osu_path = game_path(&osu_dir);
    write_config(&folder, &osu_path)?;
    crate::stable::start_otd_relay();
    #[cfg(unix)]
    winello_cfg.log_loaded();
    say("Starting osu!...");
    let mut command = wine;
    command.push(if cfg!(windows) { folder.join(EXE).to_string_lossy().into_owned() } else { winepath(&folder.join(EXE)) });
    #[cfg(unix)]
    command.extend(winello_cfg.post_launch_args.iter().cloned());
    #[cfg_attr(windows, allow(unused_mut))]
    let mut envs: Vec<(&str, &str)> = vec![("SOMTUM_OSU_DIR", osu_path.as_str())];
    #[cfg(unix)]
    {
        envs.extend(somtum_envs.iter().map(|(k, v)| (k.as_str(), v.as_str())));
        envs.extend(winello_cfg.env_pairs(own_prefix));
    }
    start(&command, &folder, true, &envs)?;
    Ok(Some("osu! started.".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_from_manifest() {
        let v = serde_json::json!({"stable_client": {
            "cuttingedge": {"version": "b20261118.1somtum1cuttingedge", "url": "https://x/c.zip", "size": 5, "sha256": "ab"},
            "stable40": {"version": "b20261118.1somtum1", "url": "https://x/s.zip", "size": 6, "sha256": "cd"},
            "beta40": {"version": "x", "url": "https://x/b.zip", "size": 1, "sha256": "ef"}
        }});
        let l = list(Some(&v));
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].stream, "stable40");
        assert_eq!(l[0].version, "b20261118.1somtum1");
        assert_eq!(l[1].item.as_ref().unwrap().size, Some(5));
        assert!(list(Some(&serde_json::json!({}))).is_empty());
    }

    #[test]
    fn osu_folder_needs_db_or_songs() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!looks_like_osu(dir.path()));
        fs::create_dir(dir.path().join("Songs")).unwrap();
        assert!(looks_like_osu(dir.path()));
    }

    #[test]
    fn config_names_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        write_config(dir.path(), "Z:\\home\\a\\osu!").unwrap();
        let v: Value = serde_json::from_slice(&fs::read(dir.path().join("somtum-stable.json")).unwrap()).unwrap();
        assert_eq!(v["osu_dir"], "Z:\\home\\a\\osu!");
    }
}
