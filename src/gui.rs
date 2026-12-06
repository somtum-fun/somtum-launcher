//! The launcher's window (iced: wgpu hardware rendering when available, tiny-skia software fallback otherwise).
//! Navigation rail on the left, client/settings page on the right, status and progress bar below.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::Ordering;
use std::time::Duration;

use iced::futures::channel::oneshot;
use iced::widget::{
    button, checkbox, column, container, horizontal_space, image, pick_list, progress_bar, row, scrollable, text,
    text_input, Column, Space,
};
use iced::{font, window, Alignment, Background, Border, Color, Element, Font, Length, Padding, Size, Subscription, Task, Theme};
use serde_json::Value;

use crate::banflag;
use crate::config::*;
use crate::games::{self, LazerState, LegacyState};
use crate::install;
use crate::logs::{self, log};
use crate::net::manifest;
use crate::out::{self, Fail, R};
use crate::settings::{self, Settings};
use crate::stable;
use crate::stable_client;
use crate::sys::{self, which};

const LOGO: &[u8] = include_bytes!("../linux/assets/logo.png");
const ICON: &[u8] = include_bytes!("../linux/assets/somtum-launcher-256.png");
/// Advanced options' ▸, drawn rather than typed: many fonts (Fira Sans, Noto Sans, Segoe UI) have no ▸/▾,
/// and the window showed a box where none of the installed ones did.
const ARROW: &[u8] = include_bytes!("../assets/arrow.png");

// Clean dark desktop palette.
const BG: Color = rgb(0x1B1B1E);
const RAIL: Color = rgb(0x151518);
const RAIL_LINE: Color = rgb(0x26262B);
const CARD: Color = rgb(0x232327);
const INPUT_BG: Color = rgb(0x1A1A1E);
const FG: Color = rgb(0xEFEFF2);
const SUBTLE: Color = rgb(0x9C9CA6);
const MUTED: Color = rgb(0x6E6E78);
const GREEN: Color = rgb(0x9CCB6B);
const GREEN_HOVER: Color = rgb(0xB2DC86);
const GREEN_DARK: Color = rgb(0x14200C);
const AMBER: Color = rgb(0xE8B04A);
const BLUE: Color = rgb(0x7CC4EE);
const NAV_HOVER: Color = rgb(0x202025);
const NAV_ON: Color = rgb(0x252C20);
const QUIET: Color = rgb(0x2D2D33);
const QUIET_HOVER: Color = rgb(0x383840);
const LINE: Color = rgb(0x303036);
const LINE_HOVER: Color = rgb(0x474750);
const CODE: Color = rgb(0x18181B);
const RED: Color = rgb(0xF2645A);

const fn rgb(hex: u32) -> Color {
    Color::from_rgb(((hex >> 16) & 0xFF) as f32 / 255.0, ((hex >> 8) & 0xFF) as f32 / 255.0, (hex & 0xFF) as f32 / 255.0)
}

const fn rgba(hex: u32, alpha: f32) -> Color {
    Color::from_rgba(
        ((hex >> 16) & 0xFF) as f32 / 255.0,
        ((hex >> 8) & 0xFF) as f32 / 255.0,
        (hex & 0xFF) as f32 / 255.0,
        alpha,
    )
}

/// The desktop's own fonts (what `fc-match` says its sans-serif and monospace are), like other apps on it;
/// Fira Sans (built into iced) where fontconfig can't tell.
fn system_font(alias: &str) -> Option<&'static str> {
    let family = sys::command_output("fc-match", &[alias, "-f", "%{family[0]}"], Duration::from_secs(3));
    (!family.is_empty()).then(|| &*Box::leak(family.into_boxed_str()))
}

fn ui_family() -> &'static str {
    static F: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    // Windows: its own UI font (every Windows since Vista has it; Wine doesn't).
    F.get_or_init(|| {
        if cfg!(windows) {
            if windows_font("segoeui.ttf") {
                "Segoe UI"
            } else {
                "Fira Sans"
            }
        } else {
            system_font("sans-serif").unwrap_or("Fira Sans")
        }
    })
}

/// Windows: whether a font file is installed (for everyone, or for this user). A family that isn't there would
/// show no text at all, so the window only names fonts it has.
fn windows_font(file: &str) -> bool {
    let system = std::env::var_os("WINDIR").map(|w| PathBuf::from(w).join("Fonts").join(file));
    let user = Some(local_app_data().join("Microsoft/Windows/Fonts").join(file));
    [system, user].into_iter().flatten().any(|p| p.is_file())
}

fn logo() -> image::Handle {
    static H: std::sync::OnceLock<image::Handle> = std::sync::OnceLock::new();
    H.get_or_init(|| image::Handle::from_bytes(LOGO)).clone()
}

fn arrow() -> image::Handle {
    static H: std::sync::OnceLock<image::Handle> = std::sync::OnceLock::new();
    H.get_or_init(|| image::Handle::from_bytes(ARROW)).clone()
}

fn ui_font() -> Font {
    Font::with_name(ui_family())
}

/// Headings: the desktop font's semibold or bold, whichever it has; its regular weight when it has neither
/// (asking for a weight a font lacks would show another font in its place).
fn bold() -> Font {
    static F: std::sync::OnceLock<Font> = std::sync::OnceLock::new();
    *F.get_or_init(|| {
        if cfg!(windows) {
            let weight = if ui_family() == "Segoe UI" && windows_font("seguisb.ttf") { font::Weight::Semibold } else { font::Weight::Normal };
            return Font { weight, ..ui_font() };
        }
        let family = ui_family();
        let found = sys::command_output("fc-match", &[&format!("{family}:weight=180"), "-f", "%{family[0]}|%{weight}"], Duration::from_secs(3));
        let weight = match found.split_once('|') {
            Some((f, w)) if f == family => match w.parse::<f32>().unwrap_or(0.0) as i32 {
                180..=199 => font::Weight::Semibold,
                200.. => font::Weight::Bold,
                _ => font::Weight::Normal,
            },
            _ => font::Weight::Normal,
        };
        Font { weight, ..ui_font() }
    })
}

/// Body text at 14px, as in the C# launcher (iced's own default is 16, which made everything look big).
fn text_settings() -> iced::Settings {
    iced::Settings { default_text_size: iced::Pixels(14.0), ..Default::default() }
}

fn mono() -> Font {
    static F: std::sync::OnceLock<Font> = std::sync::OnceLock::new();
    *F.get_or_init(|| {
        if cfg!(windows) {
            return if windows_font("consola.ttf") { Font::with_name("Consolas") } else { ui_font() };
        }
        system_font("monospace").map(Font::with_name).unwrap_or(Font::MONOSPACE)
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Lazer,
    Stable,
    Legacy,
    Settings,
}

impl Page {
    fn key(self) -> &'static str {
        match self {
            Page::Lazer => "lazer",
            Page::Stable => "stable",
            Page::Legacy => "legacy",
            Page::Settings => "settings",
        }
    }

    fn from_key(key: &str) -> Option<Page> {
        match key {
            // 1.0.3's own TumThai!Next page.
            "lazer" | "lazer_next" => Some(Page::Lazer),
            "stable" => Some(Page::Stable),
            "legacy" => Some(Page::Legacy),
            "settings" => Some(Page::Settings),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BadgeKind {
    Ready,
    Update,
    Running,
    Missing,
}

/// A choice in a dropdown: the key kept in the settings and what the player reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    key: String,
    label: String,
}

impl std::fmt::Display for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

fn choices(list: &[(&str, &str)]) -> Vec<Choice> {
    list.iter().map(|(k, l)| Choice { key: k.to_string(), label: l.to_string() }).collect()
}

fn pick(list: &[Choice], key: &str) -> Choice {
    list.iter().find(|c| c.key == key).unwrap_or(&list[0]).clone()
}

#[derive(Clone, Copy, Debug)]
pub enum Field {
    /// Windows: the player's osu!.exe.
    OsuPath,
    OsuWine,
    WinePath,
    SteamRunPath,
    /// Linux: words put in front of TumThai, e.g. gamemoderun mangohud.
    LaunchPrefix,
}

/// What to do once a piece of work has finished well.
#[derive(Debug, Clone)]
pub enum After {
    Nothing,
    Close,
    BanFound(Vec<PathBuf>),
    BanCleared,
    Updated(Option<String>),
}

#[derive(Debug, Clone)]
pub enum Msg {
    Nav(Page),
    Loaded(Option<Value>, bool),
    Tick,
    /// Every 2 seconds: triggers an off-thread check of running games.
    Poll,
    Polled(bool, bool),
    Stream(Choice),
    Lazer,
    ClientStream(Choice),
    Client,
    LegacyPick(Choice),
    Legacy,
    LegacyFolder,
    Input(Field, String),
    Choose(Field),
    Chosen(Field, Option<String>),
    WineChoice(Choice),
    #[cfg(unix)]
    WineEnv(Choice),
    #[cfg(unix)]
    InstallSomtumWine,
    #[cfg(unix)]
    ShareSongs,
    #[cfg(unix)]
    EditWinelloConfig,
    SteamRun(Choice),
    NoIcu(bool),
    Advanced,
    Logging(bool),
    ExportLogs,
    CheckBan,
    ClearBan,
    /// Somtum.Client: the first press asks, the second (UninstallClient(true)) removes it; false cancels.
    UninstallClient(bool),
    UninstallAsk,
    OpenFolder(PathBuf),
    CheckUpdates,
    Install,
    UpdateLauncher,
    Cancel,
    Link(String),
    /// Windows: turn on the .NET Framework 3.5 feature the legacy builds need.
    InstallNet35,
    Done(Result<(Option<String>, After), String>),
}

/// What's on disk and in the list, looked up when something changes (never on redraw).
#[derive(Default)]
struct Snapshot {
    settings: Settings,
    next: bool,
    lazer: Option<LazerState>,
    lazer_needs: bool,
    steam_in_use: Option<PathBuf>,
    steam_found: Option<PathBuf>,
    steam_placeholder: String,
    nixos: bool,
    icu_missing: bool,
    osu_wine: Option<PathBuf>,
    osu_wine_placeholder: String,
    #[cfg(unix)]
    winello_cfg: Option<String>,
    #[cfg(unix)]
    winello_state: Option<crate::wine::EnvState>,
    #[cfg(unix)]
    somtum_wine_state: Option<crate::wine::EnvState>,
    #[cfg(unix)]
    active_wine_env: Option<crate::wine::WineEnv>,
    installed: bool,
    legacy_state: Option<LegacyState>,
    /// TumThai (either stream) / osu! (stable or a legacy build) running now.
    running_lazer: bool,
    running_osu: bool,
    /// Our stable client: the stream picked, its build in the list and its state, the player's osu! folder.
    client_stream: String,
    client_build: Option<stable_client::ClientBuild>,
    client_state: Option<stable_client::State>,
    client_installed: bool,
    osu_dir: Option<PathBuf>,
    /// Windows: the stream's installed TumThai and its version; whether the other stream is installed instead.
    win_lazer: Option<(PathBuf, String)>,
    win_other_stream: bool,
    /// .NET Framework 2.0/3.5 (legacy builds) and 4.x (our stable client): only Windows can be missing them.
    net35: bool,
    net4: bool,
}

#[allow(clippy::needless_return)]
fn lazer_running() -> bool {
    #[cfg(windows)]
    return crate::windows::lazer_running();
    #[cfg(unix)]
    return sys::appimage_running(&[lazer_appimage(false), lazer_appimage(true)])
        || sys::folder_running(&[lazer_folder(false), lazer_folder(true)]);
}

struct App {
    page: Page,
    auto_lazer: bool,
    data: Option<Value>,
    loaded: bool,
    snap: Snapshot,
    builds: Vec<games::Build>,
    build_choices: Vec<Choice>,
    build: Option<Choice>,
    streams: Vec<Choice>,
    client_streams: Vec<Choice>,
    wine_choices: Vec<Choice>,
    #[cfg(unix)]
    wine_env_choices: Vec<Choice>,
    steam_choices: Vec<Choice>,
    osu_path_input: String,
    osu_wine_input: String,
    wine_path_input: String,
    steam_run_input: String,
    launch_prefix_input: String,
    advanced: bool,
    ban_flagged: Vec<PathBuf>,
    busy: bool,
    poll_in_flight: bool,
    confirm_uninstall: bool,
    status: String,
    status_error: bool,
    progress: Option<(String, Option<f32>, String)>,
    update: Option<String>,
    restart_ready: bool,
    can_choose: bool,
}

/// Runs `work` on its own thread; the window carries on and hears back through the task.
fn job<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> impl std::future::Future<Output = T> {
    let (tx, rx) = oneshot::channel();
    std::thread::spawn(move || {
        let _ = tx.send(work());
    });
    async move { rx.await.expect("the work's thread stopped") }
}

fn mb(size: Option<u64>) -> String {
    size.map(|s| format!(" ({:.0} MB)", s as f64 / 1048576.0)).unwrap_or_default()
}

#[cfg(unix)]
fn short_env_status(label: &str, st: &crate::wine::EnvState, active_here: bool) -> String {
    use crate::wine::EnvState;
    let tag = if active_here { " (in use)" } else { "" };
    match st {
        EnvState::Usable => format!("{label}: ready{tag}"),
        EnvState::NotInstalled(_) => format!("{label}: not installed"),
        EnvState::OsuMissing(_) => format!("{label}: osu! not set up yet"),
        EnvState::NotOnArch(_) => format!("{label}: not available on ARM"),
        EnvState::FlatpakSandbox(_) => format!("{label}: unavailable inside Flatpak"),
        EnvState::Broken(r) => format!("{label}: {r}"),
    }
}

impl App {
    fn new(page: Option<Page>, auto_lazer: bool) -> (App, Task<Msg>) {
        let s = Settings::load();
        let page = page.or_else(|| s.str("last_page").and_then(|k| Page::from_key(&k))).unwrap_or(Page::Lazer);
        let streams = choices(&[("tumthai", LAZER_NAME), ("next", LAZER_NEXT_NAME)]);
        let mut app = App {
            page,
            auto_lazer,
            data: None,
            loaded: false,
            snap: Snapshot::default(),
            builds: vec![],
            build_choices: vec![],
            build: None,
            streams,
            client_streams: choices(&[("stable40", "Stable"), ("cuttingedge", "Cutting Edge")]),
            wine_choices: choices(&[
                ("auto", "Automatic: osu-winello's, else the system's"),
                ("osu-wine", "osu-winello's Wine"),
                ("wine", "The system's wine"),
                ("custom", "Another Wine (choose it)"),
            ]),
            #[cfg(unix)]
            wine_env_choices: choices(&[
                ("auto", "Automatic (osu-winello when usable, else Somtum's Wine)"),
                ("winello", "osu-winello"),
                ("somtum", "Somtum's Wine"),
            ]),
            steam_choices: choices(&[("auto", "Automatic: on NixOS, when steam-run is installed"), ("always", "Always"), ("never", "Never")]),
            osu_path_input: s.str("osu_path").unwrap_or_default(),
            osu_wine_input: s.str("osu_wine").unwrap_or_default(),
            wine_path_input: s.str("legacy_wine_path").unwrap_or_default(),
            steam_run_input: s.str("steam_run_path").unwrap_or_default(),
            launch_prefix_input: s.str("lazer_launch_prefix").unwrap_or_default(),
            // Open when logging is on, so it's plain that it is.
            advanced: s.flag("logging"),
            ban_flagged: vec![],
            busy: false,
            poll_in_flight: false,
            confirm_uninstall: false,
            status: "Checking for updates...".into(),
            status_error: false,
            progress: None,
            update: None,
            restart_ready: false,
            can_choose: cfg!(windows) || which("zenity").is_some() || which("kdialog").is_some(),
        };
        app.refresh_state(true);
        (app, App::load(false))
    }

    fn load(force: bool) -> Task<Msg> {
        Task::perform(job(move || manifest(force)), move |data| Msg::Loaded(data, force))
    }

    fn refresh(&mut self) {
        self.refresh_state(false);
    }

    /// Recomputes disk/manifest snapshot; only checks running processes synchronously on initial startup (`with_procs`),
    /// leaving ongoing process detection to the background `Msg::Poll` task so UI interactions never stall.
    fn refresh_state(&mut self, with_procs: bool) {
        let settings = Settings::load();
        let next = games::lazer_next_picked(&settings);
        let lazer = games::lazer_state(self.data.as_ref(), &settings, next);
        let client_stream = stable_client::picked_stream(&settings);
        let client_installed = stable_client::client_dir(&client_stream).join(stable_client::EXE).exists();
        let client_build = stable_client::list(self.data.as_ref()).into_iter().find(|b| b.stream == client_stream);
        let client_state = client_build
            .as_ref()
            .map(|b| stable_client::state(b, &settings))
            .or_else(|| client_installed.then_some(stable_client::State::Ready));
        let (running_lazer, running_osu) = if with_procs {
            (lazer_running(), sys::osu_running() || stable_client::running())
        } else {
            (self.snap.running_lazer, self.snap.running_osu)
        };
        let osu_wine_placeholder = if self.snap.osu_wine_placeholder.is_empty() {
            which("osu-wine").unwrap_or_else(|| bin_dir().join("osu-wine")).to_string_lossy().into_owned()
        } else {
            self.snap.osu_wine_placeholder.clone()
        };
        let steam_placeholder = if self.snap.steam_placeholder.is_empty() {
            which("steam-run").map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|| "/path/to/steam-run".into())
        } else {
            self.snap.steam_placeholder.clone()
        };
        self.snap = Snapshot {
            client_stream,
            client_build,
            client_state,
            client_installed,
            osu_dir: stable_client::find_osu_dir(),
            next,
            lazer_needs: games::lazer_needs_download(&lazer),
            lazer: Some(lazer),
            steam_in_use: sys::steam_run_in_use(&[]),
            steam_found: sys::find_steam_run(),
            steam_placeholder,
            nixos: sys::is_nixos(),
            icu_missing: sys::icu_missing(),
            osu_wine: stable::find_osu_wine(),
            osu_wine_placeholder,
            #[cfg(unix)]
            winello_cfg: crate::winello_cfg::WinelloConfig::load().summary(),
            #[cfg(unix)]
            winello_state: Some(crate::wine::winello_state()),
            #[cfg(unix)]
            somtum_wine_state: Some(crate::wine::somtum_wine_state()),
            #[cfg(unix)]
            active_wine_env: Some(crate::wine::active_env(&settings)),
            installed: install::is_installed(),
            legacy_state: self.selected_build().map(|b| games::legacy_state(b, &settings)),
            running_lazer,
            running_osu,
            #[cfg(windows)]
            win_lazer: crate::windows::lazer_installed(next),
            #[cfg(not(windows))]
            win_lazer: None,
            #[cfg(windows)]
            win_other_stream: crate::windows::lazer_other_stream(next),
            #[cfg(not(windows))]
            win_other_stream: false,
            net35: games::net_framework().0,
            net4: games::net_framework().1,
            settings,
        };
    }

    fn selected_build(&self) -> Option<&games::Build> {
        let key = &self.build.as_ref()?.key;
        self.builds.iter().find(|b| &b.build == key)
    }

    fn set_status(&mut self, text: impl Into<String>, error: bool) {
        self.status = text.into();
        self.status_error = error;
    }

    /// Long work: off the window's thread, one at a time; errors go in the status line.
    fn run(&mut self, work: impl FnOnce() -> R<(Option<String>, After)> + Send + 'static) -> Task<Msg> {
        if self.busy {
            return Task::none();
        }
        self.busy = true;
        let sink = out::open_ui();
        sink.cancel.store(false, Ordering::Relaxed);
        *sink.status.lock().unwrap() = None;
        self.set_status("", false);
        Task::perform(
            job(move || {
                work().map_err(|Fail(e)| {
                    log(&format!("Shown: {e}"));
                    e
                })
            }),
            Msg::Done,
        )
    }

    fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Nav(page) => {
                self.page = page;
                if self.snap.settings.str("last_page").as_deref() != Some(page.key()) {
                    let _ = settings::set_str("last_page", page.key());
                    self.snap.settings.0.insert("last_page".into(), Value::String(page.key().into()));
                }
                #[cfg(unix)]
                if page == Page::Settings || page == Page::Stable {
                    self.snap.winello_cfg = crate::winello_cfg::WinelloConfig::load().summary();
                }
            }
            Msg::Loaded(data, force) => {
                self.data = data;
                self.loaded = true;
                self.builds = games::legacy_list(self.data.as_ref());
                let labels: Vec<Choice> = self
                    .builds
                    .iter()
                    .map(|b| Choice {
                        key: b.build.clone(),
                        label: if b.year.is_empty() { b.build.clone() } else { format!("{}  ·  {}", b.year, b.build) },
                    })
                    .collect();
                if labels != self.build_choices {
                    self.build_choices = labels;
                    let last = Settings::load().str("last_legacy_build");
                    self.build = self
                        .build_choices
                        .iter()
                        .find(|c| Some(&c.key) == last.as_ref())
                        .or(self.build_choices.first())
                        .cloned();
                }
                if !self.restart_ready {
                    self.update = install::latest_launcher(self.data.as_ref()).map(|(v, _)| v);
                }
                self.refresh();
                if !self.busy {
                    if self.data.is_none() {
                        self.set_status(format!("Can't reach {}. Check your connection.", dl_host()), true);
                    } else if force {
                        let status = if let Some(v) = &self.update {
                            format!("Launcher {v} is available — click \"Update to {v}\" in the sidebar.")
                        } else if self.snap.lazer_needs && self.snap.lazer.as_ref().is_some_and(|l| l.have.is_some()) {
                            let name = if self.snap.next { LAZER_NEXT_NAME } else { LAZER_NAME };
                            let ver = self.snap.lazer.as_ref().and_then(|l| l.latest.as_deref()).unwrap_or("");
                            format!("{name} {ver} is available.").trim().to_string()
                        } else if self.snap.client_state == Some(stable_client::State::Outdated) {
                            "A Stable client update is available.".to_string()
                        } else {
                            "Up to date.".to_string()
                        };
                        self.set_status(status, false);
                    } else {
                        self.set_status("", false);
                    }
                }
                if self.auto_lazer {
                    self.auto_lazer = false;
                    return self.run(|| games::lazer(&[], None).map(|t| (t, After::Close)));
                }
            }
            Msg::Tick => {
                if let Some(sink) = out::ui() {
                    self.progress = sink.progress.lock().unwrap().clone();
                    if let Some(line) = sink.status.lock().unwrap().take() {
                        self.set_status(line, false);
                    }
                }
            }
            Msg::Stream(choice) => {
                let next = choice.key == "next";
                if self.snap.next != next {
                    let _ = settings::set_str("lazer_stream", &choice.key);
                    self.refresh();
                }
            }
            Msg::Lazer => return self.run(|| games::lazer(&[], None).map(|t| (t, After::Nothing))),
            Msg::Poll => {
                if !self.poll_in_flight {
                    self.poll_in_flight = true;
                    return Task::perform(
                        job(|| (lazer_running(), sys::osu_running() || stable_client::running())),
                        |(lazer, osu)| Msg::Polled(lazer, osu),
                    );
                }
            }
            Msg::Polled(lazer, osu) => {
                self.poll_in_flight = false;
                self.snap.running_lazer = lazer;
                self.snap.running_osu = osu;
            }
            Msg::ClientStream(choice) => {
                if self.snap.client_stream != choice.key {
                    let _ = settings::set_str("stable_client_stream", &choice.key);
                    self.refresh();
                }
            }
            Msg::Client => {
                if self.snap.osu_dir.is_none() {
                    self.refresh();
                    if self.snap.osu_dir.is_none() {
                        self.set_status("Your osu! folder wasn't found yet.", true);
                        return Task::none();
                    }
                }
                return self.run(|| stable_client::stable_client(&[]).map(|t| (t, After::Nothing)));
            }
            Msg::LegacyPick(choice) => {
                self.build = Some(choice);
                self.refresh();
            }
            Msg::Legacy => {
                if let Some(b) = self.selected_build() {
                    let name = b.build.clone();
                    return self.run(move || games::legacy(&[name]).map(|t| (t, After::Nothing)));
                }
            }
            Msg::LegacyFolder => {
                let folder = self.selected_build().map(|b| legacy_dir().join(&b.build)).filter(|f| f.is_dir()).unwrap_or_else(root);
                open_folder(&folder);
            }
            Msg::Input(field, value) => self.set_field(field, value),
            Msg::Choose(field) => {
                return Task::perform(job(move || choose_file(field)), move |path| Msg::Chosen(field, path));
            }
            Msg::Chosen(field, Some(path)) => self.set_field(field, path),
            Msg::Chosen(_, None) => {}
            Msg::WineChoice(choice) => {
                let _ = settings::change(&[("legacy_wine", (choice.key != "auto").then(|| Value::String(choice.key.clone())))]);
                self.refresh();
            }
            #[cfg(unix)]
            Msg::WineEnv(choice) => {
                match crate::wine::set_wine_env(&choice.key) {
                    Ok(()) => self.refresh(),
                    Err(e) => {
                        self.status = e.0;
                        self.status_error = true;
                    }
                }
            }
            #[cfg(unix)]
            Msg::InstallSomtumWine => {
                let data = self.data.clone();
                return self.run(move || {
                    crate::wine::install_somtum_wine(data.as_ref())?;
                    crate::wine::install_osu(data.as_ref())?;
                    Ok((Some("Somtum's Wine is ready.".into()), After::Nothing))
                });
            }
            #[cfg(unix)]
            Msg::ShareSongs => {
                return self.run(|| crate::wine::share_songs_skins().map(|t| (Some(t), After::Nothing)));
            }
            #[cfg(unix)]
            Msg::EditWinelloConfig => {
                let osu_wine = self.snap.osu_wine.clone();
                match crate::winello_cfg::edit_config(osu_wine.as_deref()) {
                    Ok(msg) => {
                        self.snap.winello_cfg = crate::winello_cfg::WinelloConfig::load().summary();
                        self.set_status(msg, false);
                    }
                    Err(Fail(e)) => self.set_status(e, true),
                }
            }
            Msg::SteamRun(choice) => {
                let _ = settings::change(&[("steam_run", (choice.key != "auto").then(|| Value::String(choice.key.clone())))]);
                self.refresh();
            }
            Msg::NoIcu(on) => {
                let _ = settings::change(&[("lazer_no_icu", on.then_some(Value::Bool(true)))]);
                self.refresh();
            }
            Msg::Advanced => self.advanced = !self.advanced,
            Msg::Logging(on) => {
                let _ = settings::change(&[("logging", on.then_some(Value::Bool(true)))]);
                log(&format!("Record logs: {}", if on { "on" } else { "off" }));
                self.refresh();
            }
            Msg::ExportLogs => return self.run(|| logs::export_logs().map(|t| (Some(t), After::Nothing))),
            Msg::CheckBan => return self.run(|| Ok((None, After::BanFound(stable::find_ban_flags())))),
            Msg::UninstallAsk => self.confirm_uninstall = true,
            Msg::UninstallClient(go) => {
                self.confirm_uninstall = false;
                if go {
                    let stream = self.snap.client_stream.clone();
                    return self.run(move || stable_client::uninstall(&stream).map(|t| (Some(t), After::Nothing)));
                }
            }
            Msg::ClearBan => {
                let paths = self.ban_flagged.clone();
                return self.run(move || {
                    if sys::osu_running() {
                        return out::fail("Close osu! first: it writes osu!.db again when it exits.");
                    }
                    for p in &paths {
                        banflag::clear_ban_flag(p)?;
                    }
                    Ok((
                        Some(format!(
                            "Ban flag removed from {} osu! folder(s). A backup is next to each, as osu!.db.bak.",
                            paths.len()
                        )),
                        After::BanCleared,
                    ))
                });
            }
            Msg::OpenFolder(folder) => open_folder(&folder),
            Msg::CheckUpdates => return App::load(true),
            Msg::Install => return self.run(|| install::install().map(|t| (t, After::Nothing))),
            Msg::UpdateLauncher => {
                if self.restart_ready {
                    let _ = games::spawn_detached(&mut Command::new(games::exe_path()));
                    return iced::exit();
                }
                return self.run(|| install::update().map(|v| (None, After::Updated(v))));
            }
            Msg::Cancel => {
                if let Some(sink) = out::ui() {
                    sink.cancel.store(true, Ordering::Relaxed);
                }
                self.set_status("Cancelling...", false);
            }
            Msg::Link(url) => open_link(&url),
            Msg::InstallNet35 => {
                #[cfg(windows)]
                match crate::windows::install_net35() {
                    Ok(()) => self.set_status(
                        "Windows is turning on .NET Framework 3.5 (allow the admin prompt; it can take a few minutes). \
                         When its window says it's done, press Check again.",
                        false,
                    ),
                    Err(e) => self.set_status(format!("Couldn't start the .NET 3.5 install: {e}"), true),
                }
            }
            Msg::Done(result) => {
                self.busy = false;
                self.progress = None;
                if let Some(sink) = out::ui() {
                    *sink.progress.lock().unwrap() = None;
                    *sink.status.lock().unwrap() = None;
                }
                match result {
                    Err(e) => self.set_status(e, true),
                    Ok((text, after)) => {
                        if let Some(t) = text {
                            self.set_status(t, false);
                        }
                        match after {
                            After::Nothing => {}
                            After::Close => return iced::exit(),
                            After::BanFound(paths) => {
                                self.set_status(
                                    if paths.is_empty() {
                                        "No ban flag found.".to_string()
                                    } else {
                                        format!(
                                            "Found a ban flag in {} osu! folder(s). Press Remove the ban flag to clear it.",
                                            paths.len()
                                        )
                                    },
                                    false,
                                );
                                self.ban_flagged = paths;
                            }
                            After::BanCleared => self.ban_flagged.clear(),
                            After::Updated(Some(version)) => {
                                self.restart_ready = true;
                                self.set_status(format!("{APP_NAME} {version} is ready: restart it to use it."), false);
                            }
                            After::Updated(None) => {}
                        }
                    }
                }
                self.refresh_state(true);
            }
        }
        Task::none()
    }

    /// Lightweight per-field update: persists `settings.json` and updates only the affected path state
    /// without spawning child processes (`pgrep`) or scanning unrelated directories on every keystroke.
    fn set_field(&mut self, field: Field, value: String) {
        let trimmed = value.trim().to_string();
        let stored = (!trimmed.is_empty()).then(|| Value::String(trimmed));
        let key = match field {
            Field::OsuPath => {
                self.osu_path_input = value;
                "osu_path"
            }
            Field::OsuWine => {
                self.osu_wine_input = value;
                "osu_wine"
            }
            Field::WinePath => {
                self.wine_path_input = value;
                "legacy_wine_path"
            }
            Field::SteamRunPath => {
                self.steam_run_input = value;
                "steam_run_path"
            }
            Field::LaunchPrefix => {
                self.launch_prefix_input = value;
                "lazer_launch_prefix"
            }
        };
        if let Some(v) = stored.clone() {
            self.snap.settings.0.insert(key.into(), v);
        } else {
            self.snap.settings.0.remove(key);
        }
        let _ = settings::change(&[(key, stored)]);
        match field {
            Field::OsuPath => {
                self.snap.osu_dir = stable_client::find_osu_dir();
            }
            Field::OsuWine => {
                self.snap.osu_wine = stable::find_osu_wine();
                #[cfg(unix)]
                {
                    self.snap.winello_state = Some(crate::wine::winello_state());
                    self.snap.active_wine_env = Some(crate::wine::active_env(&self.snap.settings));
                }
            }
            Field::SteamRunPath => {
                self.snap.steam_found = sys::find_steam_run();
                self.snap.steam_in_use = sys::steam_run_in_use(&[]);
            }
            Field::WinePath | Field::LaunchPrefix => {}
        }
    }

    fn subscription(&self) -> Subscription<Msg> {
        let poll = iced::time::every(Duration::from_secs(2)).map(|_| Msg::Poll);
        if self.busy {
            Subscription::batch([poll, iced::time::every(Duration::from_millis(100)).map(|_| Msg::Tick)])
        } else {
            poll
        }
    }

    // ── the window ─────────────────────────────────────────────────────────────────────────────

    fn view(&self) -> Element<'_, Msg> {
        SHOWN.store(true, Ordering::Relaxed);
        let brand = container(image(logo()).width(160).height(58).content_fit(iced::ContentFit::Contain))
            .padding(Padding { top: 24.0, right: 18.0, bottom: 20.0, left: 18.0 });
        let mut rail = column![brand];
        let mut nav = Column::new().spacing(2);
        for (page, label) in [
            (Page::Lazer, "TumThai"),
            (Page::Stable, "Stable"),
            (Page::Legacy, "Legacy"),
            (Page::Settings, "Settings"),
        ] {
            nav = nav.push(nav_button(label, self.page == page, Msg::Nav(page)));
        }
        rail = rail.push(nav).push(Space::with_height(Length::Fill));

        let mut bottom = Column::new()
            .padding(Padding { top: 12.0, right: 16.0, bottom: 18.0, left: 16.0 })
            .spacing(8);
        bottom = bottom.push(divider());
        bottom = bottom.push(Space::with_height(2));
        if self.restart_ready {
            bottom = bottom.push(accent_quiet("Restart to finish", Some(Msg::UpdateLauncher)));
        } else if let Some(v) = &self.update {
            bottom = bottom.push(accent_quiet(format!("Update to {v}"), (!self.busy).then_some(Msg::UpdateLauncher)));
        }
        bottom = bottom.push(
            column![
                text(format!("Launcher {VERSION}")).size(12).color(SUBTLE).wrapping(text::Wrapping::None),
                text(SERVER_NAME).size(11).color(MUTED).wrapping(text::Wrapping::None),
            ]
            .spacing(2),
        );
        rail = rail.push(bottom);
        let rail = container(rail).width(204).height(Length::Fill).style(|_| container::Style {
            background: Some(Background::Color(RAIL)),
            ..Default::default()
        });
        let rail_sep = container(Space::with_width(1)).width(1).height(Length::Fill).style(|_| container::Style {
            background: Some(Background::Color(RAIL_LINE)),
            ..Default::default()
        });

        let page = match self.page {
            Page::Lazer => self.lazer_page(),
            Page::Stable => self.stable_page(),
            Page::Legacy => self.legacy_page(),
            Page::Settings => self.settings_page(),
        };
        let page = scrollable(container(page).width(Length::Fill).padding(Padding { top: 26.0, right: 32.0, bottom: 20.0, left: 32.0 }))
            .direction(scrollable::Direction::Vertical(
                scrollable::Scrollbar::new().width(6).scroller_width(6).margin(3),
            ))
            .style(scrollbar_style)
            .height(Length::Fill)
            .width(Length::Fill);

        let mut status = Column::new().padding(Padding { top: 6.0, right: 32.0, bottom: 18.0, left: 32.0 });
        if !self.status.is_empty() || self.progress.is_some() {
            status = status.push(divider()).push(Space::with_height(10));
        }
        if !self.status.is_empty() {
            status = status.push(text(&self.status).size(13).color(if self.status_error { RED } else { SUBTLE }));
        }
        if let Some((_, fraction, line)) = &self.progress {
            let bar = progress_bar(0.0..=1.0, fraction.unwrap_or(0.0)).height(6).style(|_| progress_bar::Style {
                background: Background::Color(QUIET),
                bar: Background::Color(GREEN),
                border: Border { radius: 3.0.into(), ..Default::default() },
            });
            status = status.push(Space::with_height(8)).push(
                row![column![bar, small(line.clone())].spacing(6).width(Length::Fill), quiet("Cancel", Some(Msg::Cancel))]
                    .spacing(14)
                    .align_y(Alignment::Center),
            );
        }
        let right = column![page, status].width(Length::Fill).height(Length::Fill);
        container(row![rail, rail_sep, right])
            .style(|_| container::Style {
                background: Some(Background::Color(BG)),
                text_color: Some(FG),
                ..Default::default()
            })
            .into()
    }

    fn lazer_page(&self) -> Column<'_, Msg> {
        let snap = &self.snap;
        let name = if snap.next { LAZER_NEXT_NAME } else { LAZER_NAME };
        let blurb = if snap.next {
            "TumThai's performance stream, on tumthai-framework: input, audio and update rates up to 16000 Hz (or a custom \
             rate), display refresh rate control, Vulkan, a latency counter, an osu!stable look for the interface, and \
             gameplay warmed up ahead of time for fewer stutters. Same account, beatmaps and scores; switch back any time."
                .to_string()
        } else if cfg!(windows) {
            format!("Our osu!(lazer) client, made for {SERVER_NAME}. Installed once, then it keeps itself up to date.")
        } else {
            format!("Our osu!(lazer) client, made for {SERVER_NAME}. The launcher downloads its AppImage once and keeps it up to date.")
        };
        let lazer = snap.lazer.as_ref();
        let have = lazer.and_then(|l| l.have.clone());
        let latest = lazer.and_then(|l| l.latest.clone()).unwrap_or_default();
        let build = lazer.and_then(|l| l.build.clone());
        let (state, label, pill) = if cfg!(windows) {
            let other = if snap.next { LAZER_NAME } else { LAZER_NEXT_NAME };
            let setup = self
                .data
                .as_ref()
                .and_then(|d| d.get(if snap.next { "lazer_next" } else { "lazer" }))
                .and_then(|r| crate::net::Item::from(r.get("windows_x64")));
            match (&snap.win_lazer, setup) {
                (Some((_, v)), _) => (format!("Installed: {v}. It keeps itself up to date."), "Play", BadgeKind::Ready),
                (None, _) if snap.win_other_stream => (
                    format!("Installing {name} replaces {other} (same game: your scores and settings stay)."),
                    "Install",
                    BadgeKind::Missing,
                ),
                (None, Some(s)) => (
                    format!("Not installed yet. Install downloads {name}{} and installs it, then starts it.", mb(s.size)),
                    "Install",
                    BadgeKind::Missing,
                ),
                (None, None) => (
                    "Not installed yet. The list of downloads isn't loaded: check your connection.".to_string(),
                    "Install",
                    BadgeKind::Missing,
                ),
            }
        } else {
            self.linux_lazer_state(name, &have, &latest, &build)
        };
        let pill = if snap.running_lazer { BadgeKind::Running } else { pill };
        let note = if cfg!(windows) {
            String::new()
        } else if snap.settings.flag("lazer_no_icu") {
            "Starting without ICU (Settings): text, dates and sorting can come out wrong. Installing ICU properly is better.".to_string()
        } else if snap.steam_in_use.is_some() {
            "Starting through steam-run (Settings), which gives it the libraries NixOS keeps elsewhere.".to_string()
        } else if snap.nixos && snap.steam_found.is_none() {
            "This looks like NixOS. Install steam-run (pkgs.steam-run) and the launcher will use it; without it, TumThai probably won't start."
                .to_string()
        } else if snap.icu_missing {
            format!("ICU wasn't found, so {LAZER_NAME} may not start. Install it (libicu), or turn on \"Start without ICU\" in Settings.")
        } else {
            String::new()
        };

        let stream = pick(&self.streams, if snap.next { "next" } else { "tumthai" });
        let header = column![
            title_with_badge(name, pill),
            subtle(blurb),
        ]
        .spacing(8);

        let mut page = column![header].spacing(14);
        if snap.next {
            page = page.push(warning_card(format!(
                "{LAZER_NEXT_NAME} gets new things first, so it's usually less stable than {LAZER_NAME}. Play it at your \
                 own risk: if something breaks, switch back to {LAZER_NAME} and tell us on Discord."
            )));
        }

        let label = if snap.running_lazer { "Running" } else { label };
        let mut launch_card = column![
            pick_list(self.streams.as_slice(), Some(stream), Msg::Stream)
                .width(320)
                .style(dropdown)
                .menu_style(dropdown_menu),
            Space::with_height(4),
            text(state),
        ]
        .spacing(6);
        if !note.is_empty() {
            launch_card = launch_card.push(small(note));
        }
        launch_card = launch_card
            .push(Space::with_height(8))
            .push(play(label, (!self.busy && !snap.running_lazer).then_some(Msg::Lazer)));

        page.push(card(launch_card))
    }

    fn linux_lazer_state(&self, name: &str, have: &Option<String>, latest: &str, build: &Option<crate::net::Item>) -> (String, &'static str, BadgeKind) {
        match (have, build) {
            (None, None) => (
                "Not installed yet. The list of downloads isn't loaded: check your connection.".to_string(),
                "Install",
                BadgeKind::Missing,
            ),
            (None, Some(b)) => (
                format!("Not installed yet. Install downloads {name} {latest}{}, then starts it.", mb(b.size)),
                "Install",
                BadgeKind::Missing,
            ),
            (Some(h), _) if self.snap.lazer_needs => (
                format!("Installed: {h}. {name} {latest} is out: Play updates it first."),
                "Update",
                BadgeKind::Update,
            ),
            (Some(h), _) if !latest.is_empty() => (format!("Installed: {h}. Up to date."), "Play", BadgeKind::Ready),
            (Some(h), _) => (format!("Installed: {h}."), "Play", BadgeKind::Ready),
        }
    }

    fn stable_page(&self) -> Column<'_, Msg> {
        let snap = &self.snap;
        let pill = if snap.running_osu {
            BadgeKind::Running
        } else if snap.osu_dir.is_none() {
            BadgeKind::Missing
        } else {
            match snap.client_state {
                Some(stable_client::State::Outdated) => BadgeKind::Update,
                Some(stable_client::State::Ready) => BadgeKind::Ready,
                _ => BadgeKind::Missing,
            }
        };

        let header = column![
            title_with_badge("Stable", pill),
            subtle(format!(
                "osu!(stable) built for {SERVER_NAME}, with the anti-cheat inside: no patcher to start. It keeps its own folder and \
                 plays from your osu! folder's songs, skins and settings."
            )),
        ]
        .spacing(8);

        let mut page = column![header, self.client_card()].spacing(14);

        if snap.osu_dir.is_none() {
            if cfg!(windows) {
                page = page.push(card(
                    column![
                        subhead("Your osu!.exe"),
                        small("Point the launcher at your existing osu!.exe so it can share your Songs, Skins and settings."),
                        Space::with_height(2),
                        self.entry("C:\\...\\osu!.exe", &self.osu_path_input, Field::OsuPath),
                    ]
                    .spacing(6),
                ));
            } else {
                let setup_body = match &snap.osu_wine {
                    None => column![
                        subhead("Set up osu-winello"),
                        text("osu-winello isn't installed yet. Install it first:"),
                        Space::with_height(4),
                        code_box("git clone https://github.com/NelloKudo/osu-winello.git\ncd osu-winello\nchmod +x ./osu-winello.sh\n./osu-winello.sh"),
                        Space::with_height(4),
                        row![
                            link("osu-winello on GitHub", WINELLO),
                            text("  ·  then press Check again").color(SUBTLE)
                        ]
                        .align_y(Alignment::Center),
                    ]
                    .spacing(6),
                    Some(wine) => column![
                        subhead("Finish osu! setup"),
                        text(format!("osu-winello: {}", wine.display())),
                        small("osu! hasn't been started yet: start it once with osu-wine, then press Check again."),
                    ]
                    .spacing(6),
                };
                page = page.push(card(setup_body));
            }
        }
        page
    }

    /// Our own stable client card: its stream, what's installed, and Play (which downloads it first when needed).
    fn client_card(&self) -> Element<'_, Msg> {
        let snap = &self.snap;
        let picked = pick(&self.client_streams, &snap.client_stream);
        let (state, label) = match (&snap.client_build, snap.client_state) {
            (_, _) if snap.osu_dir.is_none() => (
                if cfg!(windows) {
                    "It plays from your osu! folder (songs, skins, settings), which wasn't found: install osu! from its own website \
                     and start it once, or choose your osu!.exe below."
                        .to_string()
                } else {
                    "It plays from your osu! folder (songs, skins, settings), which wasn't found: install osu! with osu-winello \
                     and start it once."
                        .to_string()
                },
                "Check again",
            ),
            (None, None) => (
                if self.loaded { "Not in the list yet." } else { "Loading the list..." }.to_string(),
                "Play",
            ),
            (Some(b), None | Some(stable_client::State::Missing)) => (
                format!("Not downloaded yet{}. Install downloads it, then starts it.", mb(b.item.as_ref().and_then(|i| i.size))),
                "Install",
            ),
            (Some(b), Some(stable_client::State::Outdated)) => (
                format!("Installed. A newer build is out{}: Play updates it first.", mb(b.item.as_ref().and_then(|i| i.size))),
                "Update",
            ),
            (_, Some(_)) => ("Installed.".to_string(), "Play"),
        };

        let mut body = column![
            pick_list(self.client_streams.as_slice(), Some(picked), Msg::ClientStream)
                .width(320)
                .style(dropdown)
                .menu_style(dropdown_menu),
        ]
        .spacing(6);

        if let Some(dir) = &snap.osu_dir {
            body = body.push(small(format!("osu! folder: {}", dir.display())));
        }
        #[cfg(unix)]
        if let Some(cfg) = &snap.winello_cfg {
            body = body.push(small(format!("osu-winello config: {cfg}")));
        }

        if !snap.net4 {
            body = body
                .push(Space::with_height(4))
                .push(text("Our stable client needs .NET Framework 4. Install .NET Framework 4.8 from Microsoft, then press Check again."))
                .push(Space::with_height(10))
                .push(
                    row![
                        play(label, None),
                        link("Get .NET Framework 4.8", "https://dotnet.microsoft.com/download/dotnet-framework/net48"),
                        quiet("Check again", Some(Msg::CheckUpdates))
                    ]
                    .spacing(12)
                    .align_y(Alignment::Center),
                );
            return card(body);
        }

        let folder = Some(stable_client::client_dir(&snap.client_stream)).filter(|f| f.is_dir()).unwrap_or_else(root);
        let installed = snap.client_installed;
        let idle = !self.busy && !snap.running_osu;
        let mut actions = row![
            self.osu_play(label, Msg::Client),
            quiet("Open folder", Some(Msg::OpenFolder(folder)))
        ]
        .spacing(10)
        .align_y(Alignment::Center);

        #[cfg(unix)]
        {
            actions = actions.push(quiet("Edit winello config", (!self.busy).then_some(Msg::EditWinelloConfig)));
        }
        if installed && !self.confirm_uninstall {
            actions = actions.push(quiet("Uninstall", idle.then_some(Msg::UninstallAsk)));
        }

        body = body.push(Space::with_height(4)).push(text(state)).push(Space::with_height(10)).push(actions);
        if installed && self.confirm_uninstall {
            body = body.push(Space::with_height(4)).push(
                row![
                    small("Remove the stable client? Your osu! folder stays."),
                    quiet("Yes, uninstall", idle.then_some(Msg::UninstallClient(true))),
                    quiet("Cancel", Some(Msg::UninstallClient(false))),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            );
        }
        card(body)
    }

    /// A Play button for osu! (stable or a legacy build): "Running" and grey while osu! runs.
    fn osu_play<'a>(&self, label: &str, msg: Msg) -> Element<'a, Msg> {
        if self.snap.running_osu {
            play("Running", None)
        } else {
            play(label, (!self.busy).then_some(msg))
        }
    }

    fn legacy_page(&self) -> Column<'_, Msg> {
        let (state, label, pill) = match (self.selected_build(), &self.snap.legacy_state) {
            (None, _) => (
                if self.loaded { "No builds in the list right now." } else { "Loading the list of builds..." }.to_string(),
                "Play",
                BadgeKind::Missing,
            ),
            (Some(b), Some(LegacyState::Missing)) => (
                format!("Not downloaded yet{}. Install downloads it, then starts it.", mb(b.item.as_ref().and_then(|i| i.size))),
                "Install",
                BadgeKind::Missing,
            ),
            (Some(b), Some(LegacyState::Outdated)) => (
                format!("Installed. A newer patch is out{}: Play updates it first.", mb(b.item.as_ref().and_then(|i| i.size))),
                "Update",
                BadgeKind::Update,
            ),
            (Some(_), _) => ("Installed.".to_string(), "Play", BadgeKind::Ready),
        };
        let pill = if self.snap.running_osu { BadgeKind::Running } else { pill };

        let header = column![
            title_with_badge("Legacy", pill),
            subtle(if cfg!(windows) {
                format!("osu! as it was from 2008 to 2015, patched for {SERVER_NAME}. Each build downloads the first time you play it.")
            } else {
                format!(
                    "osu! as it was from 2008 to 2015, patched for {SERVER_NAME}. Each build downloads the first time you play it, \
                     and runs under Wine."
                )
            }),
        ]
        .spacing(8);

        let mut build_card = column![
            pick_list(self.build_choices.as_slice(), self.build.clone(), Msg::LegacyPick)
                .placeholder("Pick a build")
                .width(320)
                .style(dropdown)
                .menu_style(dropdown_menu),
        ]
        .spacing(6);

        if let Some(b) = self.selected_build().filter(|b| !b.note.is_empty()) {
            build_card = build_card.push(subtle(b.note.clone()));
        }

        if !self.snap.net35 {
            build_card = build_card
                .push(Space::with_height(4))
                .push(text(
                    "These builds need .NET Framework 3.5. It's part of Windows, just switched off: turn it on below \
                     (Windows asks for admin rights, then downloads it), then press Check again.",
                ))
                .push(Space::with_height(10))
                .push(
                    row![
                        play(label, None),
                        quiet("Install .NET 3.5", (!self.busy).then_some(Msg::InstallNet35)),
                        quiet("Check again", Some(Msg::CheckUpdates))
                    ]
                    .spacing(12)
                    .align_y(Alignment::Center),
                );
        } else {
            build_card = build_card.push(Space::with_height(4)).push(text(state)).push(Space::with_height(10)).push(
                row![
                    if self.selected_build().is_some() { self.osu_play(label, Msg::Legacy) } else { play(label, None) },
                    quiet("Open folder", Some(Msg::LegacyFolder))
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            );
        }

        let mut page = column![header].spacing(14);
        if !cfg!(windows) {
            page = page.push(warning_card(
                "Legacy builds (2008–2015) on Linux / Wine are experimental and may not work as expected \
                 (crashes, audio or graphics glitches, or .NET errors) until we find a better way to run them.\n\n\
                 If an \"Application Error\" box from .NET pops up while osu! is still running, don't press OK \
                 (that closes the game) — just click back on the game window and carry on."
                    .into(),
            ));
        }
        page.push(card(build_card))
    }

    /// A path field, with Choose... when the desktop has a file picker (zenity or kdialog).
    fn entry<'a>(&self, placeholder: &str, value: &str, field: Field) -> Element<'a, Msg> {
        let input = text_input(placeholder, value)
            .on_input(move |v| Msg::Input(field, v))
            .padding([8, 10])
            .style(input_style)
            .width(Length::Fill);
        if self.can_choose && !matches!(field, Field::LaunchPrefix) {
            row![input, quiet("Choose...", Some(Msg::Choose(field)))].spacing(10).align_y(Alignment::Center).into()
        } else {
            input.into()
        }
    }

    fn settings_page(&self) -> Column<'_, Msg> {
        let snap = &self.snap;
        let s = &snap.settings;

        let header = column![heading("Settings")];

        if cfg!(windows) {
            let paths_card = card(
                column![
                    card_heading("Paths & launch options"),
                    subhead("osu! folder (osu!.exe)"),
                    self.entry("C:\\...\\osu!.exe", &self.osu_path_input, Field::OsuPath),
                    Space::with_height(6),
                    divider(),
                    Space::with_height(4),
                    subhead("Launcher files"),
                    text(root().display().to_string()).size(13).font(mono()),
                    Space::with_height(4),
                    row![
                        quiet("Open folder", Some(Msg::OpenFolder(root()))),
                        quiet("Check for updates", (!self.busy).then_some(Msg::CheckUpdates)),
                        quiet(install_label(snap.installed), (!self.busy && !is_portable()).then_some(Msg::Install)),
                    ]
                    .spacing(10),
                ]
                .spacing(6),
            );
            return column![header, paths_card, self.troubleshooting_card(), self.footer_links()].spacing(14);
        }

        // ── Card 1: Wine & compatibility (Linux) ──────────────────────────────────────────────────
        let osu_wine_hint = match &snap.osu_wine {
            Some(w) => format!("In use: {}", w.display()),
            None => "Not found. Leave this empty to use the one osu-winello installs.".into(),
        };
        let wine_choice = pick(&self.wine_choices, s.str("legacy_wine").as_deref().unwrap_or("auto"));
        let steam_choice = pick(&self.steam_choices, s.str("steam_run").as_deref().unwrap_or("auto"));
        let steam_hint = if let Some(p) = &snap.steam_in_use {
            format!("In use: {}", p.display())
        } else if let Some(p) = &snap.steam_found {
            format!("Found: {}. Not used with this setting.", p.display())
        } else if steam_choice.key == "never" {
            "Not found, and turned off anyway.".into()
        } else if snap.nixos {
            "This looks like NixOS, but steam-run wasn't found: add pkgs.steam-run to your system, or choose it above.".into()
        } else {
            "Not found. Only needed on NixOS and the like.".into()
        };
        let icu_hint = if s.flag("lazer_no_icu") {
            String::new()
        } else if snap.steam_in_use.is_some() {
            "steam-run brings its own ICU: leave this off.".into()
        } else if snap.icu_missing {
            format!("ICU wasn't found on this system, so {LAZER_NAME} may not start.")
        } else {
            "ICU was found: leave this off.".into()
        };

        let mut wine_card = column![card_heading("Wine & compatibility")].spacing(8);

        #[cfg(unix)]
        {
            use crate::wine::{EnvState, WineEnv};
            let active = snap.active_wine_env.unwrap_or(WineEnv::Automatic);
            let chosen = WineEnv::from_setting(s.str("wine_env").as_deref());
            let env_choice = pick(&self.wine_env_choices, chosen.setting());
            let winello_state = snap.winello_state.clone().unwrap_or(EnvState::Usable);
            let somtum_state = snap.somtum_wine_state.clone().unwrap_or(EnvState::Usable);

            wine_card = wine_card
                .push(subhead("Run osu! with"))
                .push(small(
                    "Pick the Wine environment for osu!(stable) and the legacy builds. Automatic uses \
                     osu-winello when it's usable, otherwise Somtum's own Wine.",
                ))
                .push(pick_list(self.wine_env_choices.as_slice(), Some(env_choice), Msg::WineEnv).style(dropdown).menu_style(dropdown_menu))
                .push(small(short_env_status("osu-winello", &winello_state, matches!(active, WineEnv::Winello))))
                .push(small(short_env_status("Somtum's Wine", &somtum_state, matches!(active, WineEnv::Somtum))));

            let needs_somtum_install = matches!(somtum_state, EnvState::NotInstalled(_) | EnvState::OsuMissing(_))
                && !matches!(somtum_state, EnvState::NotOnArch(_));
            let can_share = matches!(winello_state, EnvState::Usable) && matches!(somtum_state, EnvState::Usable);
            if needs_somtum_install || can_share {
                let mut buttons = row![].spacing(10);
                if needs_somtum_install {
                    buttons = buttons.push(quiet("Install Somtum's Wine", (!self.busy).then_some(Msg::InstallSomtumWine)));
                }
                if can_share {
                    buttons = buttons.push(quiet("Share Songs/Skins", (!self.busy).then_some(Msg::ShareSongs)));
                }
                wine_card = wine_card.push(buttons);
            }
            wine_card = wine_card.push(Space::with_height(4)).push(divider()).push(Space::with_height(2));
        }

        wine_card = wine_card
            .push(subhead("osu-winello"))
            .push(self.entry(&snap.osu_wine_placeholder, &self.osu_wine_input, Field::OsuWine))
            .push(small(osu_wine_hint));

        #[cfg(unix)]
        {
            let cfg_text = match &snap.winello_cfg {
                Some(path) => format!("Config: {path}"),
                None => format!("No custom config in {}/osuconfig/configs yet.", data_home().display()),
            };
            wine_card = wine_card
                .push(small(cfg_text))
                .push(row![quiet("Edit winello config", (!self.busy).then_some(Msg::EditWinelloConfig))].spacing(10));
        }

        wine_card = wine_card
            .push(Space::with_height(4))
            .push(divider())
            .push(Space::with_height(2))
            .push(subhead("Wine for legacy builds"))
            .push(pick_list(self.wine_choices.as_slice(), Some(wine_choice.clone()), Msg::WineChoice).style(dropdown).menu_style(dropdown_menu));
        if wine_choice.key == "custom" {
            wine_card = wine_card.push(self.entry("/path/to/wine", &self.wine_path_input, Field::WinePath));
        }

        wine_card = wine_card
            .push(Space::with_height(4))
            .push(divider())
            .push(Space::with_height(2))
            .push(subhead("steam-run (NixOS)"))
            .push(small(format!(
                "On NixOS the games can't find their libraries, because the system doesn't keep them where other distributions \
                 do. steam-run lends them those folders, as it does for Steam's games. Used for {LAZER_NAME}, stable and the legacy builds."
            )))
            .push(pick_list(self.steam_choices.as_slice(), Some(steam_choice), Msg::SteamRun).style(dropdown).menu_style(dropdown_menu))
            .push(self.entry(&snap.steam_placeholder, &self.steam_run_input, Field::SteamRunPath))
            .push(small(steam_hint))
            .push(Space::with_height(4))
            .push(divider())
            .push(Space::with_height(2))
            .push(subhead(&format!("ICU for {LAZER_NAME}")))
            .push(checkbox("Start without ICU", s.flag("lazer_no_icu")).on_toggle(Msg::NoIcu))
            .push(indented(small(format!(
                "{LAZER_NAME} needs ICU, the library .NET uses for text, dates and sorting. Where it isn't there (NixOS, and some \
                 other distributions) the game stops at startup. This starts it in .NET's invariant mode instead \
                 (DOTNET_SYSTEM_GLOBALIZATION_INVARIANT=1), which gets it running."
            ))))
            .push(indented(small(
                "Installing ICU properly is better: without it, text, dates and sorting can come out wrong, and this is not a \
                 well-tested way to play. On NixOS, steam-run above brings its own ICU and is the better fix.",
            )));
        if !icu_hint.is_empty() {
            wine_card = wine_card.push(small(icu_hint));
        }

        // ── Card 2: Paths & launch options ────────────────────────────────────────────────────────
        let paths_card = card(
            column![
                card_heading("Paths & launch options"),
                subhead(&format!("Start {LAZER_NAME} with")),
                small(format!(
                    "Programs to put in front of {LAZER_NAME} when it starts, separated by spaces, like Steam's launch options: \
                     for example gamemoderun (Feral GameMode), mangohud (the FPS overlay), or both. Settings such as \
                     MANGOHUD_CONFIG=fps_only can go first. Leave it empty to start {LAZER_NAME} as it is."
                )),
                self.entry("gamemoderun mangohud", &self.launch_prefix_input, Field::LaunchPrefix),
                Space::with_height(6),
                divider(),
                Space::with_height(2),
                subhead("Launcher files"),
                text(root().display().to_string()).size(13).font(mono()),
                Space::with_height(2),
                row![
                    quiet("Open folder", Some(Msg::OpenFolder(root()))),
                    quiet("Check for updates", (!self.busy).then_some(Msg::CheckUpdates)),
                    quiet(install_label(snap.installed), (!self.busy).then_some(Msg::Install)),
                ]
                .spacing(10),
            ]
            .spacing(6),
        );

        column![header, card(wine_card), paths_card, self.troubleshooting_card(), self.footer_links()].spacing(14)
    }

    fn troubleshooting_card(&self) -> Element<'_, Msg> {
        let s = &self.snap.settings;
        let mut body = column![
            card_heading("Troubleshooting & logs"),
            checkbox("Record logs (for crash reports)", s.flag("logging")).on_toggle(Msg::Logging),
            indented(small(format!(
                "While this is on, everything the launcher starts writes a log: each game's own output (Wine and osu-wine \
                 on Linux, {LAZER_NAME}, the stable client, the legacy builds), {LAZER_NAME}'s installer, and the anti-cheat. \
                 It helps us find what crashed. It can cost a little performance, so turn it off once you've sent your report."
            ))),
            Space::with_height(4),
            row![quiet("Export logs", (!self.busy).then_some(Msg::ExportLogs))].spacing(10),
            small(
                "Puts every log (the launcher's, the games', osu!'s and the legacy builds') in one zip on your Desktop, ready \
                 to send with a report. No passwords are in it.",
            ),
            Space::with_height(4),
            divider(),
            button(
                row![
                    image(arrow()).width(10).height(10).rotation(iced::Rotation::Floating(iced::Radians(if self.advanced {
                        std::f32::consts::FRAC_PI_2
                    } else {
                        0.0
                    }))),
                    text("Advanced options").size(13).color(FG).wrapping(text::Wrapping::None),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding([4, 0])
            .style(|_, _| button::Style { background: None, text_color: FG, ..Default::default() })
            .on_press(Msg::Advanced),
        ]
        .spacing(6);

        if self.advanced {
            let mut ban_row = row![quiet("Check for a ban flag", (!self.busy).then_some(Msg::CheckBan))].spacing(10);
            if !self.ban_flagged.is_empty() {
                ban_row = ban_row.push(quiet("Remove the ban flag", (!self.busy).then_some(Msg::ClearBan)));
            }
            body = body.push(ban_row).push(small(
                "A server's ban makes osu! refuse to log in anywhere for a day. If you want to play on another server, this \
                 finds that flag in osu!.db and removes it. It only changes your computer: a ban on a server stays. osu!.db \
                 is backed up first, as osu!.db.bak.",
            ));
        }

        card(body)
    }

    fn footer_links(&self) -> Element<'_, Msg> {
        column![
            Space::with_height(2),
            row![
                link("Website", &format!("https://osu.{SERVER_NAME}")),
                text("  ·  ").color(SUBTLE),
                link("Discord", DISCORD),
                text("  ·  ").color(SUBTLE),
                link("Help", &format!("https://osu.{SERVER_NAME}/wiki/Help_centre")),
            ]
            .align_y(Alignment::Center),
            small(format!(
                "{SERVER_NAME} is a fan-run server. It is not affiliated with ppy Pty Ltd; osu! is a trademark of ppy Pty Ltd."
            )),
        ]
        .spacing(6)
        .into()
    }
}

// ── small builders ─────────────────────────────────────────────────────────────────────────────

fn heading<'a>(t: &str) -> iced::widget::Text<'a> {
    text(t.to_string()).size(25).font(bold()).color(FG)
}

fn card_heading<'a>(t: &str) -> iced::widget::Text<'a> {
    text(t.to_string()).size(16).font(bold()).color(FG)
}

fn subhead<'a>(t: &str) -> iced::widget::Text<'a> {
    text(t.to_string()).size(14).font(bold()).color(FG)
}

fn subtle<'a>(t: impl Into<String>) -> iced::widget::Text<'a> {
    text(t.into()).color(SUBTLE)
}

fn small<'a>(t: impl Into<String>) -> iced::widget::Text<'a> {
    text(t.into()).size(12).color(SUBTLE)
}

fn indented<'a>(e: iced::widget::Text<'a>) -> container::Container<'a, Msg> {
    container(e).padding(Padding { left: 26.0, top: 2.0, ..Default::default() })
}

fn divider<'a>() -> Element<'a, Msg> {
    container(Space::with_height(1))
        .width(Length::Fill)
        .height(1)
        .style(|_| container::Style {
            background: Some(Background::Color(LINE)),
            ..Default::default()
        })
        .into()
}

fn card<'a>(content: impl Into<Element<'a, Msg>>) -> Element<'a, Msg> {
    container(content)
        .width(Length::Fill)
        .padding(20)
        .style(|_| container::Style {
            background: Some(Background::Color(CARD)),
            border: Border { radius: 9.0.into(), width: 1.0, color: LINE },
            ..Default::default()
        })
        .into()
}

fn warning_card<'a>(body: String) -> Element<'a, Msg> {
    container(text(body).size(13).color(AMBER))
        .width(Length::Fill)
        .padding([13, 16])
        .style(|_| container::Style {
            background: Some(Background::Color(rgba(0xE8B04A, 0.08))),
            border: Border { radius: 9.0.into(), width: 1.0, color: rgba(0xE8B04A, 0.28) },
            ..Default::default()
        })
        .into()
}

fn code_box<'a>(code: &str) -> Element<'a, Msg> {
    container(text(code.to_string()).font(mono()).size(12))
        .width(Length::Fill)
        .padding([10, 14])
        .style(|_| container::Style {
            background: Some(Background::Color(CODE)),
            border: Border { radius: 8.0.into(), width: 1.0, color: LINE },
            ..Default::default()
        })
        .into()
}

fn badge<'a>(kind: BadgeKind) -> Element<'a, Msg> {
    let (label, fg, bg) = match kind {
        BadgeKind::Ready => ("Ready", GREEN, rgba(0x9CCB6B, 0.14)),
        BadgeKind::Update => ("Update available", AMBER, rgba(0xE8B04A, 0.14)),
        BadgeKind::Running => ("Running", BLUE, rgba(0x7CC4EE, 0.15)),
        BadgeKind::Missing => ("Not installed", SUBTLE, rgba(0xFFFFFF, 0.06)),
    };
    container(text(label).size(12).font(bold()).color(fg).wrapping(text::Wrapping::None))
        .padding([3, 10])
        .style(move |_| container::Style {
            background: Some(Background::Color(bg)),
            border: Border { radius: 999.0.into(), ..Default::default() },
            ..Default::default()
        })
        .into()
}

fn title_with_badge<'a>(title: &str, kind: BadgeKind) -> Element<'a, Msg> {
    row![heading(title), badge(kind)].spacing(12).align_y(Alignment::Center).into()
}

fn nav_button<'a>(label: &str, on: bool, msg: Msg) -> Element<'a, Msg> {
    let label_el = text(label.to_string())
        .size(14)
        .font(if on { bold() } else { ui_font() })
        .wrapping(text::Wrapping::None);

    let b = button(label_el)
        .width(Length::Fill)
        .padding([9, 14])
        .on_press(msg)
        .style(move |_, status| {
            let hover = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: Some(Background::Color(if on {
                    NAV_ON
                } else if hover {
                    NAV_HOVER
                } else {
                    Color::TRANSPARENT
                })),
                text_color: if on {
                    GREEN
                } else if hover {
                    FG
                } else {
                    SUBTLE
                },
                border: Border { radius: 7.0.into(), ..Default::default() },
                ..Default::default()
            }
        });
    container(b).padding([1, 12]).into()
}

fn play<'a>(label: &str, msg: Option<Msg>) -> Element<'a, Msg> {
    button(
        container(text(label.to_string()).size(17).font(bold()).wrapping(text::Wrapping::None))
            .center_x(Length::Fill),
    )
    .width(176)
    .padding([11, 20])
    .on_press_maybe(msg)
    .style(|_, status| {
        let (bg, fg) = match status {
            button::Status::Disabled => (rgb(0x36363D), rgb(0x7A7A85)),
            button::Status::Hovered | button::Status::Pressed => (GREEN_HOVER, GREEN_DARK),
            _ => (GREEN, GREEN_DARK),
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: fg,
            border: Border { radius: 8.0.into(), ..Default::default() },
            ..Default::default()
        }
    })
    .into()
}

fn quiet<'a>(label: impl Into<String>, msg: Option<Msg>) -> Element<'a, Msg> {
    button(text(label.into()).size(13).wrapping(text::Wrapping::None))
        .padding([8, 14])
        .on_press_maybe(msg)
        .style(|_, status| {
            let hover = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: Some(Background::Color(if hover { QUIET_HOVER } else { QUIET })),
                text_color: if matches!(status, button::Status::Disabled) { MUTED } else { FG },
                border: Border {
                    radius: 7.0.into(),
                    width: 1.0,
                    color: if hover { LINE_HOVER } else { LINE },
                },
                ..Default::default()
            }
        })
        .into()
}

fn accent_quiet<'a>(label: impl Into<String>, msg: Option<Msg>) -> Element<'a, Msg> {
    button(
        container(text(label.into()).size(12).font(bold()).wrapping(text::Wrapping::None))
            .center_x(Length::Fill),
    )
    .width(Length::Fill)
    .padding([7, 10])
    .on_press_maybe(msg)
    .style(|_, status| {
        let hover = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(Background::Color(if hover { rgba(0x9CCB6B, 0.22) } else { rgba(0x9CCB6B, 0.13) })),
            text_color: GREEN,
            border: Border { radius: 7.0.into(), width: 1.0, color: rgba(0x9CCB6B, 0.30) },
            ..Default::default()
        }
    })
    .into()
}

fn link<'a>(label: &str, url: &str) -> Element<'a, Msg> {
    button(text(label.to_string()).color(GREEN).wrapping(text::Wrapping::None))
        .padding(0)
        .on_press(Msg::Link(url.to_string()))
        .style(|_, status| button::Style {
            background: None,
            text_color: if matches!(status, button::Status::Hovered | button::Status::Pressed) { GREEN_HOVER } else { GREEN },
            ..Default::default()
        })
        .into()
}

fn input_style(_: &Theme, status: text_input::Status) -> text_input::Style {
    let border_color = match status {
        text_input::Status::Focused => GREEN,
        text_input::Status::Hovered => LINE_HOVER,
        _ => LINE,
    };
    text_input::Style {
        background: Background::Color(INPUT_BG),
        border: Border { radius: 7.0.into(), width: 1.0, color: border_color },
        icon: SUBTLE,
        placeholder: MUTED,
        value: FG,
        selection: rgba(0x9CCB6B, 0.30),
    }
}

fn scrollbar_style(_: &Theme, status: scrollable::Status) -> scrollable::Style {
    let (thumb, rail_bg) = match status {
        scrollable::Status::Dragged { is_vertical_scrollbar_dragged: true, .. } => (GREEN, Some(Background::Color(rgba(0xFFFFFF, 0.04)))),
        scrollable::Status::Hovered { is_vertical_scrollbar_hovered: true, .. } => (rgb(0x5E5E6B), Some(Background::Color(rgba(0xFFFFFF, 0.03)))),
        scrollable::Status::Hovered { .. } => (rgb(0x43434D), None),
        _ => (rgb(0x36363F), None),
    };
    let rail = scrollable::Rail {
        background: rail_bg,
        border: Border { radius: 3.0.into(), ..Default::default() },
        scroller: scrollable::Scroller {
            color: thumb,
            border: Border { radius: 3.0.into(), ..Default::default() },
        },
    };
    scrollable::Style {
        container: container::Style::default(),
        vertical_rail: rail,
        horizontal_rail: rail,
        gap: None,
    }
}

fn dropdown(_: &Theme, status: pick_list::Status) -> pick_list::Style {
    pick_list::Style {
        text_color: FG,
        placeholder_color: SUBTLE,
        handle_color: SUBTLE,
        background: Background::Color(if matches!(status, pick_list::Status::Hovered | pick_list::Status::Opened) {
            rgb(0x202026)
        } else {
            INPUT_BG
        }),
        border: Border {
            radius: 7.0.into(),
            width: 1.0,
            color: if matches!(status, pick_list::Status::Opened) {
                GREEN
            } else if matches!(status, pick_list::Status::Hovered) {
                LINE_HOVER
            } else {
                LINE
            },
        },
    }
}

fn dropdown_menu(_: &Theme) -> iced::overlay::menu::Style {
    iced::overlay::menu::Style {
        background: Background::Color(rgb(0x202026)),
        border: Border { radius: 8.0.into(), width: 1.0, color: LINE_HOVER },
        text_color: FG,
        selected_text_color: GREEN_DARK,
        selected_background: Background::Color(GREEN),
    }
}

fn theme() -> Theme {
    Theme::custom(
        "Somtum".into(),
        iced::theme::Palette { background: BG, text: FG, primary: GREEN, success: GREEN, danger: RED },
    )
}

fn install_label(installed: bool) -> &'static str {
    match (cfg!(windows), installed) {
        (true, true) => "Update shortcuts",
        (true, false) => "Install (Start menu and desktop)",
        (false, true) => "Update app menu entries",
        (false, false) => "Add to app menu",
    }
}

fn open_folder(folder: &Path) {
    let _ = std::fs::create_dir_all(folder);
    let opener = if cfg!(windows) { "explorer.exe" } else { "xdg-open" };
    let _ = games::spawn_detached(Command::new(opener).arg(folder));
}

fn open_link(url: &str) {
    if cfg!(windows) {
        let _ = games::spawn_detached(Command::new("rundll32.exe").args(["url.dll,FileProtocolHandler", url]));
    } else {
        let _ = games::spawn_detached(Command::new("xdg-open").arg(url));
    }
}

/// A file picked with the system's dialog (Windows), or zenity / kdialog (whichever the Linux desktop has).
#[allow(clippy::needless_return)]
fn choose_file(field: Field) -> Option<String> {
    #[cfg(windows)]
    return match field {
        Field::OsuPath => crate::windows::choose_file("Choose osu!.exe", Some(("osu!", "exe"))),
        _ => crate::windows::choose_file("Choose a program", None),
    };
    #[cfg(unix)]
    return {
        let _ = field;
        choose_linux_file()
    };
}

#[cfg(unix)]
fn choose_linux_file() -> Option<String> {
    let output = if which("zenity").is_some() {
        Command::new("zenity").args(["--file-selection", "--title=Choose a program"]).output().ok()?
    } else {
        Command::new("kdialog").args(["--getopenfilename", &home_dir().to_string_lossy(), "--title", "Choose a program"]).output().ok()?
    };
    let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (output.status.success() && !path.is_empty()).then_some(path)
}

fn window_settings(size: Size, min: Option<Size>, resizable: bool) -> window::Settings {
    window::Settings {
        size,
        min_size: min,
        resizable,
        icon: window::icon::from_file_data(ICON, None).ok(),
        #[cfg(target_os = "linux")]
        platform_specific: window::settings::PlatformSpecific { application_id: APP_ID.to_string(), ..Default::default() },
        ..Default::default()
    }
}

/// The launcher's window. `auto_lazer`: start TumThai right away and close once it's started.
/// Err when no window can be opened here (then the caller falls back to the menu).
/// Set once the window has drawn: a failure after that is the launcher's own, not the window failing to open.
static SHOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the window got as far as drawing (see run).
pub fn shown() -> bool {
    SHOWN.load(Ordering::Relaxed)
}

pub fn run(page: Option<Page>, auto_lazer: bool) -> Result<(), String> {
    // iced stops with a panic when the window can't open (not with an error): caught, so the menu can take over.
    let opened = std::panic::catch_unwind(move || run_window(page, auto_lazer));
    opened.unwrap_or_else(|_| Err("the window couldn't open".into()))
}

fn run_window(page: Option<Page>, auto_lazer: bool) -> Result<(), String> {
    out::open_ui();
    iced::application(APP_NAME, App::update, App::view)
        .subscription(App::subscription)
        .settings(text_settings())
        .default_font(ui_font())
        .theme(|_| theme())
        .window(window_settings(Size::new(880.0, 600.0), Some(Size::new(820.0, 500.0)), true))
        .run_with(move || App::new(page, auto_lazer))
        .map_err(|e| e.to_string())
}

/// A message box on its own, for `somtum lazer` and the like started from the app menu.
pub fn message(body: &str, error: bool) {
    #[derive(Debug, Clone)]
    struct Close;

    fn update(_: &mut (String, bool), _: Close) -> Task<Close> {
        iced::exit()
    }

    fn view(state: &(String, bool)) -> Element<'_, Close> {
        let ok = button(text("OK").size(13).wrapping(text::Wrapping::None))
            .padding([8, 18])
            .on_press(Close)
            .style(|_, status| {
                let hover = matches!(status, button::Status::Hovered | button::Status::Pressed);
                button::Style {
                    background: Some(Background::Color(if hover { QUIET_HOVER } else { QUIET })),
                    text_color: FG,
                    border: Border {
                        radius: 7.0.into(),
                        width: 1.0,
                        color: if hover { LINE_HOVER } else { LINE },
                    },
                    ..Default::default()
                }
            });
        let box_card = container(
            column![
                text(state.0.as_str()).color(if state.1 { RED } else { FG }),
                row![horizontal_space(), ok]
            ]
            .spacing(16),
        )
        .width(Length::Fill)
        .padding(18)
        .style(|_| container::Style {
            background: Some(Background::Color(CARD)),
            border: Border { radius: 9.0.into(), width: 1.0, color: LINE },
            ..Default::default()
        });
        container(box_card)
            .padding(16)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_| container::Style { background: Some(Background::Color(BG)), text_color: Some(FG), ..Default::default() })
            .into()
    }

    let state = (body.to_string(), error);
    if crate::display::prepare(&[]).is_err() {
        return;
    }
    let _ = std::panic::catch_unwind(move || {
        iced::application(APP_NAME, update, view)
            .settings(text_settings())
            .default_font(ui_font())
            .theme(|_| theme())
            .window(window_settings(Size::new(480.0, 210.0), None, false))
            .run_with(move || (state, Task::none()))
    });
}
