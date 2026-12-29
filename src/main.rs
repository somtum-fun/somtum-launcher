//! Somtum Launcher: plays somtum.fun's clients (Linux and Windows).

// A window program on Windows (no console flashing up); command-line runs attach to the terminal they came from.
#![cfg_attr(windows, windows_subsystem = "windows")]
// Some of the Linux launcher's helpers have no use on Windows.
#![cfg_attr(windows, allow(dead_code, unused_imports))]

mod banflag;
mod config;
#[cfg_attr(windows, path = "display_windows.rs")]
mod display;
mod games;
mod gui;
#[cfg_attr(windows, path = "install_windows.rs")]
mod install;
mod logs;
mod net;
mod out;
mod settings;
#[cfg_attr(windows, path = "stable_windows.rs")]
mod stable;
mod stable_client;
mod sys;
// Only Windows installs Velopack packages; the helpers are here (and tested) on both.
#[cfg_attr(unix, allow(dead_code))]
mod velopack;
#[cfg_attr(windows, allow(dead_code))]
mod winello_cfg;
#[cfg(unix)]
mod wine;
#[cfg(windows)]
mod windows;

use serde_json::Value;

use config::*;
use out::{fail, has_display, interactive, say, tell, zenity, R};
use settings::Settings;

const HELP: &str = "\
  somtum                      the launcher's window (on a desktop); else a menu in the terminal
  somtum lazer [--next|--tumthai]
                              TumThai, in the stream picked (or the one asked for, which is then kept):
                              installs or updates its AppImage, then starts it
  somtum lazer-next           the same with TumThai!Next, TumThai's performance stream
  somtum stable [--no-patcher]
                              your osu!(stable) through osu-winello, with our anti-cheat and, unless
                              --no-patcher, the Relax/Autopilot patcher
  somtum stable-client [--stream stable40|cuttingedge]
                              our own stable client with the anti-cheat inside, on your osu! folder's songs,
                              skins and settings (downloaded the first time, in its own folder); the stream
                              asked for is kept
  somtum stable-client --list the streams
  somtum legacy [BUILD]       a patched 2008-2015 build (downloaded the first time); no BUILD: the last one
  somtum legacy --list        the builds
  somtum menu                 the menu
  somtum update               updates this launcher
  somtum install              puts somtum in ~/.local/bin and adds it (and TumThai) to your app menu
  somtum set                  the settings below
  somtum wine [install|status]
                              Somtum's Wine: download it + install osu! into it (install), or print
                              which Wine environment would be used now and why (status)
  somtum wine share-songs     symlink osu-winello's Songs and Skins into Somtum's Wine prefix (nothing is deleted)
  somtum --version

Any of lazer, stable, stable-client and legacy also take:
  --steam-run / --no-steam-run    start the game inside steam-run (NixOS and other distributions that
                                  don't keep libraries where the games look), whatever the setting says
  --no-icu                        start TumThai without ICU (lazer only)

And, kept in the settings:
  somtum set steam-run auto|always|never   auto: used on NixOS when steam-run is installed; the launcher's
                                           own window also starts again inside it when it can't open
                                           (any distribution, unless never)
  somtum set no-icu on|off                 TumThai without ICU: it starts where libicu is missing, but
                                           text, dates and sorting can come out wrong. Install ICU instead
                                           where you can (on NixOS, steam-run brings its own).
  somtum set logging on|off                everything started writes a log, for a crash report: each game's
                                           output (Wine/osu-wine, TumThai, the stable client, the legacy
                                           builds), TumThai's installer and the anti-cheat; it can cost a
                                           little performance. Crashes right at start are reported either way
  somtum set wine-env auto|winello|somtum  Run osu! with: Automatic (osu-winello when usable; else Somtum's Wine),
                                           osu-winello only, or Somtum's own Wine (downloaded on first use)

  somtum export-logs                       every log in one zip on your Desktop, ready to send with a report
  somtum ban-flag [--remove]               finds (or removes) the flag a server's ban leaves in osu!.db, which
                                           stops osu! logging in on any server for a day; a ban on a server
                                           stays. osu!.db is kept as osu!.db.bak

Everything comes from the server's manifest.json, the list the website's download page uses too.
Files go in ~/.local/share/somtum (or $XDG_DATA_HOME/somtum) only. Nothing starts with your computer.

somtum.fun is a fan-run server. It is not affiliated with ppy Pty Ltd; osu! is a trademark of ppy Pty Ltd.";

fn set_help() -> String {
    format!(
        "somtum set steam-run auto|always|never   steam-run for the games (NixOS)\n\
         somtum set no-icu on|off                 start {LAZER_NAME} without ICU\n\
         somtum set logging on|off                everything started writes a log (games' output, installer), for a crash report\n\
         somtum set wine-env auto|winello|somtum  Run osu! with: Automatic / osu-winello / Somtum's Wine (Linux)\n\
         somtum set                               what they are now"
    )
}

fn on_off(on: bool) -> &'static str {
    if on {
        "on"
    } else {
        "off"
    }
}

fn show_settings() {
    let s = Settings::load();
    let found = sys::find_steam_run();
    let in_use = sys::steam_run_in_use(&[]);
    let state = match (&in_use, &found) {
        (Some(p), _) => format!(" (in use: {})", p.display()),
        (None, Some(p)) => format!(" (found: {}, not used)", p.display()),
        _ => " (not found)".into(),
    };
    say(&format!("steam-run: {}{state}", s.str("steam_run").unwrap_or_else(|| "auto".into())));
    say(&format!("logging:   {}", on_off(s.flag("logging"))));
    let icu = if s.flag("lazer_no_icu") {
        String::new()
    } else {
        format!(" (ICU {})", if sys::icu_missing() { "not found" } else { "found" })
    };
    say(&format!("no-icu:    {}{icu}", on_off(s.flag("lazer_no_icu"))));
    #[cfg(unix)]
    {
        let chosen = wine::WineEnv::from_setting(s.str("wine_env").as_deref());
        let active = wine::active_env(&s);
        say(&format!("wine-env:  {} (active: {})", chosen.setting(), active.label()));
    }
    if sys::is_nixos() {
        say("\nThis is NixOS.");
    }
    say(&format!("\n{}", set_help()));
}

fn set_setting(args: &[String]) -> R<Option<String>> {
    if args.is_empty() {
        show_settings();
        return Ok(None);
    }
    let key = args[0].as_str();
    let value = args.get(1).map(|v| v.to_lowercase()).unwrap_or_default();
    let on = |v: &str| v == "on";
    match key {
        "steam-run" => {
            if !sys::STEAM_RUN_CHOICES.contains(&value.as_str()) {
                return fail(format!("steam-run: auto, always or never.\n\n{}", set_help()));
            }
            settings::change(&[("steam_run", (value != "auto").then(|| Value::String(value.clone())))])?;
            if value != "never" && sys::find_steam_run().is_none() {
                say(&format!("{}\n", sys::STEAM_RUN_HELP));
            }
        }
        #[cfg(unix)]
        "wine-env" => {
            if !wine::WINE_ENV_CHOICES.contains(&value.as_str()) {
                return fail(format!("wine-env: auto, winello or somtum.\n\n{}", set_help()));
            }
            wine::set_wine_env(&value)?;
        }
        "logging" | "no-icu" => {
            if value != "on" && value != "off" {
                return fail(format!("{key}: on or off.\n\n{}", set_help()));
            }
            let name = if key == "logging" { "logging" } else { "lazer_no_icu" };
            settings::change(&[(name, on(&value).then_some(Value::Bool(true)))])?;
            if key == "logging" {
                logs::log(&format!("Record logs: {value}"));
            } else if on(&value) {
                say("Installing ICU properly is better: text, dates and sorting can come out wrong without it.\n");
            }
        }
        _ => return fail(format!("Unknown setting \"{key}\".\n\n{}", set_help())),
    }
    show_settings();
    Ok(None)
}

#[cfg(unix)]
fn wine_command(args: &[String]) -> R<Option<String>> {
    match args.first().map(String::as_str) {
        None | Some("status") => {
            let s = Settings::load();
            let chosen = wine::WineEnv::from_setting(s.str("wine_env").as_deref());
            let active = wine::active_env(&s);
            say(&format!("Run osu! with: {} (set: {})", active.label(), chosen.setting()));
            let say_state = |label: &str, st: wine::EnvState| match st {
                wine::EnvState::Usable => say(&format!("  {label}: usable")),
                other => say(&format!("  {label}: {}", other.reason().unwrap_or("not usable"))),
            };
            say_state("osu-winello", wine::winello_state());
            say_state("Somtum's Wine", wine::somtum_wine_state());
            if let Some(cfg) = winello_cfg::WinelloConfig::load().summary() {
                say(&format!("  winello config: {cfg}"));
            }
            Ok(None)
        }
        Some("install") => {
            let data = net::manifest(true);
            wine::install_somtum_wine(data.as_ref())?;
            wine::install_osu(data.as_ref())?;
            Ok(Some("Somtum's Wine is ready.".into()))
        }
        Some("share-songs") => wine::share_songs_skins().map(Some),
        Some(other) => fail(format!("Unknown wine subcommand \"{other}\". Try: install, status, share-songs")),
    }
}

fn menu() -> R<Option<String>> {
    let choices = [
        ("lazer", format!("{LAZER_NAME} (lazer)")),
        ("lazer-next", format!("{LAZER_NEXT_NAME} (TumThai's performance stream)")),
        ("stable-client", "Somtum stable client (osu!(stable) with the anti-cheat inside)".into()),
        ("stable", "osu!(stable), with the Relax/Autopilot patcher".into()),
        ("stable-plain", "osu!(stable), without the patcher".into()),
        ("legacy", "Legacy client (2008-2015)".into()),
        ("update", "Update this launcher".into()),
        ("ban-flag", "Check for a ban flag".into()),
    ];
    let choice: String = if zenity() {
        let mut cmd = std::process::Command::new("zenity");
        cmd.args([
            "--list",
            &format!("--title={APP_NAME}"),
            &format!("--text={SERVER_NAME} · launcher {VERSION}"),
            "--column=",
            "--column=Play",
            "--hide-column=1",
            "--print-column=1",
            "--width=440",
            "--height=400",
        ]);
        for (key, label) in &choices {
            cmd.args([key, label.as_str()]);
        }
        cmd.output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
    } else if interactive() {
        say(&format!("{APP_NAME} {VERSION} · {SERVER_NAME}\n"));
        for (i, (_, label)) in choices.iter().enumerate() {
            say(&format!("  {}. {label}", i + 1));
        }
        let answer = out::ask("\nPlay: ");
        answer
            .parse::<usize>()
            .ok()
            .filter(|n| (1..=choices.len()).contains(n))
            .map(|n| choices[n - 1].0.to_string())
            .unwrap_or_default()
    } else {
        return fail(format!("Run this from a terminal, or install zenity. See: {DATA_NAME} --help"));
    };
    match choice.as_str() {
        "" => Ok(None),
        "stable-plain" => stable::stable(&["--no-patcher".into()]),
        "legacy" => {
            let builds = games::legacy_list(net::manifest(false).as_ref());
            match games::pick_legacy(&builds, Settings::load().str("last_legacy_build")) {
                Some(picked) => games::legacy(&[picked]),
                None => Ok(None),
            }
        }
        "lazer" => games::lazer(&["--tumthai".into()], None),
        other => run(other, &[]),
    }
}

fn run(command: &str, args: &[String]) -> R<Option<String>> {
    match command {
        "lazer" => games::lazer(args, None),
        "lazer-next" | "lazer_next" => games::lazer(args, Some(true)),
        "stable" => stable::stable(args),
        "stable-client" => stable_client::stable_client(args),
        "legacy" => games::legacy(args),
        "update" => install::update().map(|_| None),
        "install" => install::install(),
        "refresh-install" => {
            install::refresh_install();
            Ok(None)
        }
        "set" => set_setting(args),
        "otd-relay" => stable::otd_relay(),
        "export-logs" => logs::export_logs().map(|text| {
            say(&text);
            None
        }),
        "ban-flag" => banflag::ban_flag(args),
        "menu" => menu(),
        #[cfg(unix)]
        "wine" => wine_command(args),
        _ => fail(format!("Unknown command \"{command}\". Try: {DATA_NAME} --help")),
    }
}

/// Windows: output to the terminal it was started from, the setup download installing itself, and --uninstall.
/// True when that was all there was to do.
#[cfg(windows)]
fn windows_start(args: &[String]) -> bool {
    if !args.is_empty() {
        windows::attach_console();
    }
    if args.first().map(String::as_str) == Some("--uninstall") {
        let ask = |text: &str| {
            rfd::MessageDialog::new()
                .set_title(APP_NAME)
                .set_description(text)
                .set_buttons(rfd::MessageButtons::YesNo)
                .show()
                == rfd::MessageDialogResult::Yes
        };
        if ask(&format!("Uninstall {APP_NAME}?")) {
            let data = root().exists()
                && ask(&format!(
                    "Also delete what it downloaded (TumThai's old copies, the legacy builds and their songs and scores)?\n\n{}",
                    root().display()
                ));
            windows::uninstall(data);
        }
        return true;
    }
    // Started from a plain download (not the installed copy, not portable, not the setup): ask, like GPU-Z does.
    if args.is_empty() && windows::should_offer_install() {
        let choice = rfd::MessageDialog::new()
            .set_title(APP_NAME)
            .set_level(rfd::MessageLevel::Info)
            .set_description(format!(
                "Install {APP_NAME} on this PC?\n\n\
                 Install: copies it to your user folder with a Start menu and desktop shortcut, and keeps it updated.\n\n\
                 Portable: runs from this file and keeps everything in a \"data\" folder next to it (good for a USB stick).\n\n\
                 Not now: just runs it this time and asks again next time."
            ))
            .set_buttons(rfd::MessageButtons::YesNoCancelCustom("Install".into(), "Portable".into(), "Not now".into()))
            .show();
        let picked = |label: &str, fallback: rfd::MessageDialogResult| match &choice {
            rfd::MessageDialogResult::Custom(c) => c == label,
            other => *other == fallback,
        };
        if picked("Install", rfd::MessageDialogResult::Yes) {
            logs::log_start();
            match windows::install() {
                Ok(_) => {
                    let _ = games::spawn_detached(std::process::Command::new(windows::installed_exe()).current_dir(windows::install_folder()));
                }
                Err(e) => tell(&format!("{APP_NAME} couldn't be installed: {e}"), true),
            }
            return true;
        }
        if picked("Portable", rfd::MessageDialogResult::No) {
            if let Err(e) = windows::make_portable() {
                tell(&format!("{APP_NAME} can't run portable from this folder ({e}). Move it to a folder you can write to, or install it."), true);
            }
        }
    }
    if windows::should_install(args) {
        logs::log_start();
        match windows::install() {
            Ok(_) => {
                let _ = games::spawn_detached(std::process::Command::new(windows::installed_exe()).current_dir(windows::install_folder()));
            }
            Err(e) => tell(&format!("{APP_NAME} couldn't be installed: {e}"), true),
        }
        return true;
    }
    false
}

fn lazer_download_due() -> bool {
    let s = Settings::load();
    let state = games::lazer_state(net::manifest(false).as_ref(), &s, games::lazer_next_picked(&s));
    games::lazer_needs_download(&state)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(windows)]
    if windows_start(&args) {
        return;
    }
    match args.first().map(String::as_str) {
        Some("-h" | "--help" | "help") => {
            say(&format!("{APP_NAME} {VERSION}: plays {SERVER_NAME}'s clients.\n\n{HELP}"));
            return;
        }
        Some("-v" | "--version") => {
            // Keep the full version label together so release tooling can check cross-built binaries.
            say(concat!("Somtum Launcher ", env!("CARGO_PKG_VERSION")));
            return;
        }
        _ => {}
    }
    if args.first().map(String::as_str) != Some("otd-relay") {
        logs::log_start();
        if !args.is_empty() {
            logs::log(&format!("Command: somtum {}", args.join(" ")));
        }
    }
    install::refresh_install(); // never in the way of playing
    let result = match args.split_first() {
        None if has_display() => match display::prepare(&args).and_then(|_| gui::run(None, false)) {
            Ok(()) => Ok(None),
            Err(e) => {
                if !gui::shown() {
                    display::retry_in_steam_run(&args, &e);
                }
                logs::log(&format!("No window ({e}): the menu instead"));
                if interactive() {
                    say(&format!("{}\n", display::help()));
                }
                menu()
            }
        },
        None => menu(),
        // From the app menu with a download to do: show it in the window, which closes once TumThai starts.
        Some((command, rest)) if command == "lazer" && rest.is_empty() && !interactive() && has_display() && lazer_download_due() => {
            match display::prepare(&args).and_then(|_| gui::run(Some(gui::Page::Lazer), true)) {
                Ok(()) => Ok(None),
                Err(e) => {
                    if !gui::shown() {
                        display::retry_in_steam_run(&args, &e);
                    }
                    run(command, rest)
                }
            }
        }
        Some((command, rest)) => run(command, rest),
    };
    if let Err(e) = result {
        logs::log(&format!("Shown: {e}"));
        tell(&e.0, true);
        std::process::exit(1);
    }
}
