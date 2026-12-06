//! osu-winello profile configuration (`$XDG_DATA_HOME/osuconfig/configs/*.cfg`).
//!
//! Upstream `osu-wine` sources `"$XDG_DATA_HOME/osuconfig/configs/"*.cfg` and applies `PRE_LAUNCH_ARGS`
//! and `POST_LAUNCH_ARGS` inside `LaunchOsu()`, but `osu-wine --wine ...` jumps straight to `"$WINE"` and
//! skips `LaunchOsu()` completely. Loading those `.cfg` files here keeps wrapper commands (`gamemode-hold`,
//! `gamemoderun`, `mangohud`, `steam-run`, …), environment tweaks (`WINENTSYNC`, `DISPLAY=`, Mesa/NVIDIA
//! variables, `WINE_ENABLE_ABS_TABLET_HACK`, …) and safe osu! arguments working across stable, the Somtum
//! stable client, and legacy builds — for both `osu-winello` and Somtum's Wine.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::config::{data_home, home_dir};
use crate::logs::log;

/// Variables owned by a specific Wine installation/prefix: skipped when applying a winello `.cfg`
/// onto Somtum's own Wine prefix so Somtum's `WINEPREFIX` and binary paths stay intact.
const PREFIX_OWNED_VARS: &[&str] = &[
    "WINEPREFIX",
    "WINE",
    "WINESERVER",
    "WINE_INSTALL_PATH",
    "WINETRICKS",
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WinelloConfig {
    /// Wrapper words placed in front of Wine on the host (from `LAUNCH_ARGS` + `PRE_LAUNCH_ARGS`).
    pub pre_launch_args: Vec<String>,
    /// Extra arguments appended to the game executable (from `POST_LAUNCH_ARGS`, with `-devserver` stripped).
    pub post_launch_args: Vec<String>,
    /// `CUSTOMEDITOR` if set in `.cfg`.
    pub custom_editor: Option<String>,
    /// All other environment variable assignments in `.cfg` order (later assignments overwrite earlier ones).
    pub env_vars: Vec<(String, String)>,
    /// Loaded `.cfg` files in lexicographical order.
    pub files: Vec<PathBuf>,
}

impl WinelloConfig {
    /// Loads `*.cfg` from `$XDG_DATA_HOME/osuconfig/configs` (falling back to `osuconfig/stuff`
    /// excluding `winello-default.cfg` when `osuconfig/configs` does not exist).
    pub fn load() -> Self {
        Self::load_from(&data_home(), &home_dir())
    }

    pub fn load_from(xdg_data_home: &Path, home: &Path) -> Self {
        let files = find_config_files(xdg_data_home);
        let mut raw: Vec<(String, String)> = Vec::new();
        for path in &files {
            if let Ok(content) = fs::read_to_string(path) {
                parse_cfg_into(&mut raw, &content, home, xdg_data_home);
            }
        }
        Self::from_raw(raw, files, home)
    }

    fn from_raw(raw: Vec<(String, String)>, files: Vec<PathBuf>, home: &Path) -> Self {
        let mut launch_args = String::new();
        let mut pre_raw = String::new();
        let mut post_raw = String::new();
        let mut custom_editor = None;
        let mut env_vars = Vec::new();

        for (k, v) in raw {
            match k.as_str() {
                "LAUNCH_ARGS" => launch_args = v,
                "PRE_LAUNCH_ARGS" => pre_raw = v,
                "POST_LAUNCH_ARGS" => post_raw = v,
                "CUSTOMEDITOR" => {
                    let trimmed = v.trim().to_string();
                    custom_editor = (!trimmed.is_empty()).then_some(trimmed);
                }
                _ => env_vars.push((k, v)),
            }
        }

        // Matches winello-default.cfg: PRE_LAUNCH_ARGS="${LAUNCH_ARGS:-} ${PRE_LAUNCH_ARGS:-}"
        let combined_pre = match (launch_args.trim().is_empty(), pre_raw.trim().is_empty()) {
            (true, true) => String::new(),
            (false, true) => launch_args,
            (true, false) => pre_raw,
            (false, false) => format!("{launch_args} {pre_raw}"),
        };
        let mut pre_launch_args = shell_split(&combined_pre, home);
        if pre_launch_args.first().is_some_and(|w| is_env_assignment(w)) {
            pre_launch_args.insert(0, "env".to_string());
        }

        let post_tokens = shell_split(&post_raw, home);
        let post_launch_args = strip_devserver(post_tokens);

        Self {
            pre_launch_args,
            post_launch_args,
            custom_editor,
            env_vars,
            files,
        }
    }

    /// True if `pre_launch_args` already invokes `steam-run` (or `steam-run-native`), so the launcher
    /// must not prepend a second `steam-run` wrapper.
    pub fn has_steam_run(&self) -> bool {
        self.pre_launch_args.iter().any(|arg| {
            Path::new(arg)
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n == "steam-run" || n == "steam-run-native")
        })
    }

    /// Logs the active `.cfg` files when at least one was loaded.
    pub fn log_loaded(&self) {
        if !self.files.is_empty() {
            let list: Vec<String> = self.files.iter().map(|p| p.display().to_string()).collect();
            log(&format!("Using osu-winello configs: {}", list.join(", ")));
        }
    }

    /// Key/value pairs to pass to a spawned Wine process. When `own_prefix` is true (Somtum's Wine),
    /// prefix-identity variables (`WINEPREFIX`, `WINE`, …) from winello's `.cfg` are skipped.
    pub fn env_pairs(&self, own_prefix: bool) -> Vec<(&str, &str)> {
        self.env_vars
            .iter()
            .filter(|(k, _)| !own_prefix || !PREFIX_OWNED_VARS.contains(&k.as_str()))
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect()
    }

    /// Applies `env_vars` onto `cmd`, removing `DISPLAY` when set to `""` (`DISPLAY=` in `.cfg` for
    /// native `winewayland.drv`).
    pub fn apply_to_command(&self, cmd: &mut Command, own_prefix: bool) {
        for (k, v) in self.env_pairs(own_prefix) {
            if k == "DISPLAY" && v.is_empty() {
                cmd.env_remove("DISPLAY");
            } else {
                cmd.env(k, v);
            }
        }
    }

    /// Short human-readable summary of loaded `.cfg` files for Settings / Stable UI.
    pub fn summary(&self) -> Option<String> {
        if self.files.is_empty() {
            return None;
        }
        let names: Vec<String> = self
            .files
            .iter()
            .map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string()))
            .collect();
        if self.files.len() == 1 {
            Some(self.files[0].display().to_string())
        } else {
            Some(format!("{} ({})", names.join(", "), self.files[0].parent().unwrap_or(Path::new("")).display()))
        }
    }
}

/// Discovers `*.cfg` files in `$XDG_DATA_HOME/osuconfig/configs` (sorted lexicographically),
/// or falls back to `$XDG_DATA_HOME/osuconfig/stuff` (excluding `winello-default.cfg`) if
/// `osuconfig/configs` does not exist.
pub fn find_config_files(xdg_data_home: &Path) -> Vec<PathBuf> {
    let configs_dir = xdg_data_home.join("osuconfig/configs");
    if configs_dir.exists() {
        return list_cfg_files(&configs_dir, None);
    }
    let stuff_dir = xdg_data_home.join("osuconfig/stuff");
    if stuff_dir.exists() {
        return list_cfg_files(&stuff_dir, Some("winello-default.cfg"));
    }
    Vec::new()
}

fn list_cfg_files(dir: &Path, exclude: Option<&str>) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
                return false;
            };
            name.ends_with(".cfg") && exclude != Some(name) && p.is_file()
        })
        .collect();
    files.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
    files
}

fn upsert_var(vars: &mut Vec<(String, String)>, key: String, value: String, append: bool) {
    if let Some((_, existing)) = vars.iter_mut().find(|(k, _)| *k == key) {
        if append {
            existing.push_str(&value);
        } else {
            *existing = value;
        }
    } else {
        vars.push((key, value));
    }
}

fn unset_var(vars: &mut Vec<(String, String)>, key: &str) {
    vars.retain(|(k, _)| k != key);
    if key == "DISPLAY" {
        vars.push(("DISPLAY".into(), String::new()));
    }
}

fn lookup_var(name: &str, vars: &[(String, String)], home: &Path, xdg_data_home: &Path) -> Option<String> {
    if let Some((_, v)) = vars.iter().rev().find(|(k, _)| k == name) {
        return Some(v.clone());
    }
    match name {
        "HOME" => Some(home.to_string_lossy().into_owned()),
        "XDG_DATA_HOME" => Some(xdg_data_home.to_string_lossy().into_owned()),
        _ => std::env::var(name).ok(),
    }
}

/// Joins backslash-continued lines (outside single quotes) before line-by-line parsing.
fn join_continuations(content: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut in_single = false;

    for raw_line in content.lines() {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let mut chars = line.chars().peekable();
        let mut continued = false;
        while let Some(c) = chars.next() {
            if c == '\'' {
                in_single = !in_single;
                current.push(c);
            } else if c == '\\' && !in_single {
                if chars.peek().is_none() {
                    continued = true;
                } else if let Some(next) = chars.next() {
                    current.push('\\');
                    current.push(next);
                }
            } else {
                current.push(c);
            }
        }
        if !continued {
            out.push(std::mem::take(&mut current));
            in_single = false;
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

fn is_ident_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

fn is_ident_continue(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn is_env_assignment(word: &str) -> bool {
    let Some((key, _)) = word.split_once('=') else {
        return false;
    };
    let mut chars = key.chars();
    chars.next().is_some_and(is_ident_start) && chars.all(is_ident_continue)
}

fn parse_cfg_into(vars: &mut Vec<(String, String)>, content: &str, home: &Path, xdg_data_home: &Path) {
    for line in join_continuations(content) {
        parse_line_into(vars, &line, home, xdg_data_home);
    }
}

fn parse_line_into(vars: &mut Vec<(String, String)>, line: &str, home: &Path, xdg_data_home: &Path) {
    let bytes = line.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        while i < bytes.len() && matches!(bytes[i], b' ' | b'\t' | b'\r' | b';') {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] == b'#' {
            break;
        }

        // Optional leading `export` or `unset` keyword.
        if line[i..].starts_with("export")
            && line[i + 6..].chars().next().is_none_or(|c| c == ' ' || c == '\t' || c == ';')
        {
            i += 6;
            continue;
        }
        if line[i..].starts_with("unset")
            && line[i + 5..].chars().next().is_some_and(|c| c == ' ' || c == '\t')
        {
            i += 5;
            while i < bytes.len() {
                while i < bytes.len() && matches!(bytes[i], b' ' | b'\t') {
                    i += 1;
                }
                if i >= bytes.len() || bytes[i] == b'#' || bytes[i] == b';' {
                    break;
                }
                let start = i;
                while i < bytes.len() && is_ident_continue(bytes[i] as char) {
                    i += 1;
                }
                if i > start {
                    unset_var(vars, &line[start..i]);
                } else {
                    while i < bytes.len() && !matches!(bytes[i], b' ' | b'\t' | b';') {
                        i += 1;
                    }
                }
            }
            continue;
        }

        // Parse KEY= or KEY+=
        let key_start = i;
        if !is_ident_start(bytes[i] as char) {
            skip_shell_word(line, &mut i);
            continue;
        }
        while i < bytes.len() && is_ident_continue(bytes[i] as char) {
            i += 1;
        }
        let key = &line[key_start..i];
        let append = if line[i..].starts_with("+=") {
            i += 2;
            true
        } else if line[i..].starts_with('=') {
            i += 1;
            false
        } else {
            // Not an assignment token; skip to next whitespace.
            skip_shell_word(line, &mut i);
            continue;
        };

        let value = parse_value(line, &mut i, vars, home, xdg_data_home);
        upsert_var(vars, key.to_string(), value, append);
    }
}

fn skip_shell_word(line: &str, i: &mut usize) {
    let mut in_single = false;
    let mut in_double = false;
    while *i < line.len() {
        let c = line[*i..].chars().next().unwrap();
        if in_single {
            *i += c.len_utf8();
            if c == '\'' {
                in_single = false;
            }
        } else if in_double {
            *i += c.len_utf8();
            if c == '\\' && *i < line.len() {
                let next = line[*i..].chars().next().unwrap();
                *i += next.len_utf8();
            } else if c == '"' {
                in_double = false;
            }
        } else {
            if matches!(c, ' ' | '\t' | '\r' | ';') {
                break;
            }
            *i += c.len_utf8();
            if c == '\'' {
                in_single = true;
            } else if c == '"' {
                in_double = true;
            } else if c == '\\' && *i < line.len() {
                let next = line[*i..].chars().next().unwrap();
                *i += next.len_utf8();
            }
        }
    }
}

fn parse_value(
    line: &str,
    i: &mut usize,
    vars: &[(String, String)],
    home: &Path,
    xdg_data_home: &Path,
) -> String {
    let mut out = String::new();
    let mut at_tilde_boundary = true;

    while *i < line.len() {
        let c = line[*i..].chars().next().unwrap();
        match c {
            ' ' | '\t' | '\r' | ';' => break,
            '\'' => {
                *i += 1;
                at_tilde_boundary = false;
                while *i < line.len() {
                    let sc = line[*i..].chars().next().unwrap();
                    *i += sc.len_utf8();
                    if sc == '\'' {
                        break;
                    }
                    out.push(sc);
                }
            }
            '"' => {
                *i += 1;
                at_tilde_boundary = false;
                while *i < line.len() {
                    let dc = line[*i..].chars().next().unwrap();
                    *i += dc.len_utf8();
                    if dc == '"' {
                        break;
                    } else if dc == '\\' && *i < line.len() {
                        let next = line[*i..].chars().next().unwrap();
                        if matches!(next, '"' | '\\' | '$' | '`') {
                            *i += next.len_utf8();
                            out.push(next);
                        } else {
                            out.push('\\');
                        }
                    } else if dc == '$' {
                        out.push_str(&expand_dollar(line, i, vars, home, xdg_data_home));
                    } else {
                        out.push(dc);
                    }
                }
            }
            '\\' => {
                *i += 1;
                at_tilde_boundary = false;
                if *i < line.len() {
                    let next = line[*i..].chars().next().unwrap();
                    *i += next.len_utf8();
                    out.push(next);
                }
            }
            '~' if at_tilde_boundary => {
                let rest = &line[*i + 1..];
                if rest.is_empty()
                    || rest.starts_with('/')
                    || rest.starts_with(':')
                    || rest.starts_with(' ')
                    || rest.starts_with('\t')
                {
                    *i += 1;
                    out.push_str(&home.to_string_lossy());
                    at_tilde_boundary = false;
                } else {
                    *i += 1;
                    out.push('~');
                    at_tilde_boundary = false;
                }
            }
            '$' => {
                *i += 1;
                at_tilde_boundary = false;
                out.push_str(&expand_dollar(line, i, vars, home, xdg_data_home));
            }
            ':' => {
                *i += 1;
                out.push(':');
                at_tilde_boundary = true;
            }
            other => {
                *i += other.len_utf8();
                out.push(other);
                at_tilde_boundary = false;
            }
        }
    }
    out
}

/// Expands `$VAR`, `${VAR}`, `${VAR:-fallback}`, or `${VAR-fallback}` starting right after `$`.
fn expand_dollar(
    line: &str,
    i: &mut usize,
    vars: &[(String, String)],
    home: &Path,
    xdg_data_home: &Path,
) -> String {
    if *i >= line.len() {
        return "$".into();
    }
    if line[*i..].starts_with('{') {
        *i += 1;
        let start = *i;
        let mut depth = 1usize;
        while *i < line.len() && depth > 0 {
            let c = line[*i..].chars().next().unwrap();
            *i += c.len_utf8();
            if c == '{' {
                depth += 1;
            } else if c == '}' {
                depth -= 1;
            }
        }
        let end = if depth == 0 { *i - 1 } else { *i };
        let inner = &line[start..end];
        if let Some((name, fallback)) = inner.split_once(":-") {
            return match lookup_var(name, vars, home, xdg_data_home) {
                Some(v) if !v.is_empty() => v,
                _ => fallback.to_string(),
            };
        }
        if let Some((name, fallback)) = inner.split_once('-') {
            return lookup_var(name, vars, home, xdg_data_home).unwrap_or_else(|| fallback.to_string());
        }
        return lookup_var(inner, vars, home, xdg_data_home).unwrap_or_default();
    }

    let start = *i;
    if is_ident_start(line[*i..].chars().next().unwrap()) {
        while *i < line.len() {
            let c = line[*i..].chars().next().unwrap();
            if is_ident_continue(c) {
                *i += c.len_utf8();
            } else {
                break;
            }
        }
        let name = &line[start..*i];
        return lookup_var(name, vars, home, xdg_data_home).unwrap_or_default();
    }
    "$".into()
}

/// Splits a shell argument string (such as `PRE_LAUNCH_ARGS` or `POST_LAUNCH_ARGS`) into words,
/// respecting single quotes, double quotes, backslash escapes, and leading `~/`.
pub fn shell_split(input: &str, home: &Path) -> Vec<String> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut in_word = false;
    let mut in_single = false;
    let mut in_double = false;
    let mut chars = input.chars().peekable();

    while let Some(c) = chars.next() {
        if in_single {
            if c == '\'' {
                in_single = false;
            } else {
                cur.push(c);
            }
        } else if in_double {
            if c == '"' {
                in_double = false;
            } else if c == '\\' {
                if let Some(&next) = chars.peek() {
                    if matches!(next, '"' | '\\' | '$' | '`') {
                        cur.push(chars.next().unwrap());
                    } else {
                        cur.push('\\');
                    }
                } else {
                    cur.push('\\');
                }
            } else {
                cur.push(c);
            }
        } else {
            match c {
                ' ' | '\t' | '\r' | '\n' => {
                    if in_word {
                        args.push(std::mem::take(&mut cur));
                        in_word = false;
                    }
                }
                '#' if !in_word => break,
                '\'' => {
                    in_word = true;
                    in_single = true;
                }
                '"' => {
                    in_word = true;
                    in_double = true;
                }
                '\\' => {
                    in_word = true;
                    if let Some(next) = chars.next() {
                        cur.push(next);
                    }
                }
                '~' if !in_word && matches!(chars.peek(), None | Some('/' | ' ' | '\t')) => {
                    in_word = true;
                    cur.push_str(&home.to_string_lossy());
                }
                other => {
                    in_word = true;
                    cur.push(other);
                }
            }
        }
    }
    if in_word {
        args.push(cur);
    }
    args
}

/// Strips `-devserver <host>`, `--devserver <host>`, `-devserver=<host>`, and `--devserver=<host>`
/// from `POST_LAUNCH_ARGS` so a leftover devserver flag in a player's winello config never redirects
/// Somtum's clients to another server.
pub fn strip_devserver(args: Vec<String>) -> Vec<String> {
    let mut out = Vec::with_capacity(args.len());
    let mut it = args.into_iter();
    while let Some(arg) = it.next() {
        let lower = arg.to_ascii_lowercase();
        if lower == "-devserver" || lower == "--devserver" {
            let _ = it.next();
            continue;
        }
        if lower.starts_with("-devserver=") || lower.starts_with("--devserver=") {
            continue;
        }
        out.push(arg);
    }
    out
}

/// Opens the player's `osu-winello` config file for editing from the desktop window.
#[cfg(unix)]
pub fn edit_config(osu_wine: Option<&Path>) -> crate::out::R<String> {
    use crate::games::spawn_detached;
    use crate::out::fail;
    use crate::sys::which;

    let configs_dir = data_home().join("osuconfig/configs");
    fs::create_dir_all(&configs_dir)?;

    let mut cfg = WinelloConfig::load();
    if cfg.files.is_empty() {
        let template = data_home().join("osuconfig/update/stuff/example.cfg");
        let target = if template.is_file() {
            let dst = configs_dir.join("example.cfg");
            let _ = fs::copy(&template, &dst);
            dst
        } else {
            let dst = configs_dir.join("user.cfg");
            if !dst.exists() {
                fs::write(
                    &dst,
                    "# osu-winello launch options (read by Somtum Launcher and osu-wine)\n\
                     #\n\
                     # Wrapper programs placed before Wine (e.g. gamemoderun, mangohud, prime-run):\n\
                     # PRE_LAUNCH_ARGS=\"gamemoderun\"\n\
                     #\n\
                     # Uncomment to use the native Wayland driver (winewayland.drv):\n\
                     # DISPLAY=\n\
                     #\n\
                     # OpenTabletDriver absolute mode hack on Wayland (2 = on, 0 = off):\n\
                     # WINE_ENABLE_ABS_TABLET_HACK=2\n",
                )?;
            }
            dst
        };
        cfg.files.push(target);
    }

    let tui_editors = ["nano", "vim", "nvim", "vi", "micro", "hx", "helix", "kak", "ne"];
    if let Some(editor) = &cfg.custom_editor {
        let base = Path::new(editor).file_name().and_then(|n| n.to_str()).unwrap_or(editor.as_str());
        if !tui_editors.contains(&base) && which(editor).is_some() {
            if let Some(ow) = osu_wine.filter(|_| cfg.files.len() == 1 && cfg.files[0].parent() == Some(configs_dir.as_path())) {
                spawn_detached(Command::new(ow).args(["n", "--edit-config"]))?;
            } else {
                spawn_detached(Command::new(editor).args(&cfg.files))?;
            }
            return Ok(format!("Opened {}", cfg.files[0].display()));
        }
        if tui_editors.contains(&base) && which(editor).is_some() {
            for (term, flag) in [
                ("xdg-terminal-exec", None),
                ("konsole", Some("-e")),
                ("kgx", Some("--")),
                ("gnome-terminal", Some("--")),
                ("kitty", None),
                ("alacritty", Some("-e")),
                ("foot", None),
                ("xfce4-terminal", Some("-x")),
                ("xterm", Some("-e")),
            ] {
                if which(term).is_some() {
                    let mut cmd = Command::new(term);
                    if let Some(f) = flag {
                        cmd.arg(f);
                    }
                    cmd.arg(editor).args(&cfg.files);
                    if spawn_detached(&mut cmd).is_ok() {
                        return Ok(format!("Opened {} in {editor}", cfg.files[0].display()));
                    }
                }
            }
        }
    }

    if which("xdg-open").is_some() {
        // When a single config lives in osuconfig/configs, run `osu-wine n --edit-config` with
        // CUSTOMEDITOR=xdg-open so osu-wine doesn't fall back to headless `nano` with no terminal.
        if let Some(ow) = osu_wine.filter(|_| cfg.files.len() == 1 && cfg.files[0].parent() == Some(configs_dir.as_path())) {
            let mut cmd = Command::new(ow);
            cmd.args(["n", "--edit-config"]).env("CUSTOMEDITOR", "xdg-open");
            spawn_detached(&mut cmd)?;
        } else {
            spawn_detached(Command::new("xdg-open").arg(&cfg.files[0]))?;
        }
        return Ok(format!("Opened {}", cfg.files[0].display()));
    }

    fail(format!("No desktop editor found. Edit {} directly.", cfg.files[0].display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_owner_winello_config_and_deduplicates_steam_run() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("share");
        let home = tmp.path().join("home");
        let cfgs = data.join("osuconfig/configs");
        fs::create_dir_all(&cfgs).unwrap();

        fs::write(
            cfgs.join("10-main.cfg"),
            r#"# osu-winello profile
CUSTOMEDITOR=kate
PRE_LAUNCH_ARGS="/home/mind/.local/bin/gamemode-hold steam-run"   # gamemode requested on host + steam-run
POST_LAUNCH_ARGS="-devserver gatari.pw -nosplash"
WINE_USE_CACHY="true"
WINE_ENABLE_ABS_TABLET_HACK=2
DISPLAY=   # native winewayland.drv
export WINENTSYNC=1 WINEFSYNC=0
WINEDEBUG="-wineboot"
__GLX_VENDOR_LIBRARY_NAME=mesa __EGL_VENDOR_LIBRARY_FILENAMES=/usr/share/glvnd/egl_vendor.d/50_mesa.json
MESA_LOADER_DRIVER_OVERRIDE=zink GALLIUM_DRIVER=zink
LIBGL_KOPPER_DRI2=1
"#,
        )
        .unwrap();

        let cfg = WinelloConfig::load_from(&data, &home);
        assert_eq!(cfg.files, vec![cfgs.join("10-main.cfg")]);
        assert_eq!(cfg.custom_editor.as_deref(), Some("kate"));
        assert_eq!(cfg.pre_launch_args, vec!["/home/mind/.local/bin/gamemode-hold", "steam-run"]);
        assert!(cfg.has_steam_run());
        assert_eq!(cfg.post_launch_args, vec!["-nosplash"]);

        let map: std::collections::HashMap<_, _> = cfg.env_vars.iter().cloned().collect();
        assert_eq!(map.get("WINE_USE_CACHY").map(String::as_str), Some("true"));
        assert_eq!(map.get("WINE_ENABLE_ABS_TABLET_HACK").map(String::as_str), Some("2"));
        assert_eq!(map.get("DISPLAY").map(String::as_str), Some(""));
        assert_eq!(map.get("WINENTSYNC").map(String::as_str), Some("1"));
        assert_eq!(map.get("WINEFSYNC").map(String::as_str), Some("0"));
        assert_eq!(map.get("WINEDEBUG").map(String::as_str), Some("-wineboot"));
        assert_eq!(map.get("__GLX_VENDOR_LIBRARY_NAME").map(String::as_str), Some("mesa"));
        assert_eq!(
            map.get("__EGL_VENDOR_LIBRARY_FILENAMES").map(String::as_str),
            Some("/usr/share/glvnd/egl_vendor.d/50_mesa.json")
        );
        assert_eq!(map.get("MESA_LOADER_DRIVER_OVERRIDE").map(String::as_str), Some("zink"));
        assert_eq!(map.get("GALLIUM_DRIVER").map(String::as_str), Some("zink"));
        assert_eq!(map.get("LIBGL_KOPPER_DRI2").map(String::as_str), Some("1"));
    }

    #[test]
    fn lexicographical_override_and_devserver_forms() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("share");
        let home = PathBuf::from("/home/player");
        let cfgs = data.join("osuconfig/configs");
        fs::create_dir_all(&cfgs).unwrap();

        fs::write(
            cfgs.join("a.cfg"),
            "LAUNCH_ARGS='mangohud'\nWINENTSYNC=1\nPOST_LAUNCH_ARGS='--devserver=akatsuki.gg -repair'\n",
        )
        .unwrap();
        fs::write(
            cfgs.join("b.cfg"),
            "PRE_LAUNCH_ARGS=\"~/bin/gamemode-hold\"\nWINENTSYNC=0\nWINEPREFIX=/custom/prefix\n",
        )
        .unwrap();

        let cfg = WinelloConfig::load_from(&data, &home);
        assert_eq!(cfg.files, vec![cfgs.join("a.cfg"), cfgs.join("b.cfg")]);
        assert_eq!(cfg.pre_launch_args, vec!["mangohud", "/home/player/bin/gamemode-hold"]);
        assert!(!cfg.has_steam_run());
        assert_eq!(cfg.post_launch_args, vec!["-repair"]);

        let winello_pairs = cfg.env_pairs(false);
        assert!(winello_pairs.contains(&("WINENTSYNC", "0")));
        assert!(winello_pairs.contains(&("WINEPREFIX", "/custom/prefix")));

        // Somtum's Wine skips WINEPREFIX from winello's cfg while keeping WINENTSYNC=0.
        let somtum_pairs = cfg.env_pairs(true);
        assert!(somtum_pairs.contains(&("WINENTSYNC", "0")));
        assert!(!somtum_pairs.iter().any(|(k, _)| *k == "WINEPREFIX"));
    }

    #[test]
    fn falls_back_to_legacy_stuff_dir_excluding_winello_default() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("share");
        let home = PathBuf::from("/home/player");
        let stuff = data.join("osuconfig/stuff");
        fs::create_dir_all(&stuff).unwrap();

        fs::write(stuff.join("winello-default.cfg"), "CUSTOMEDITOR=nano\nWINENTSYNC=99\n").unwrap();
        fs::write(
            stuff.join("example.cfg"),
            "PRE_LAUNCH_ARGS=\"MANGOHUD=1 gamemoderun\"\nPOST_LAUNCH_ARGS=\"-devserver gatari.pw\"\n",
        )
        .unwrap();

        let cfg = WinelloConfig::load_from(&data, &home);
        assert_eq!(cfg.files, vec![stuff.join("example.cfg")]);
        assert_eq!(cfg.custom_editor, None);
        assert_eq!(cfg.pre_launch_args, vec!["env", "MANGOHUD=1", "gamemoderun"]);
        assert!(cfg.post_launch_args.is_empty());
    }

    #[test]
    fn display_empty_removes_display_from_command_env() {
        let cfg = WinelloConfig {
            env_vars: vec![("DISPLAY".into(), String::new()), ("WINENTSYNC".into(), "1".into())],
            ..Default::default()
        };
        let mut cmd = Command::new("true");
        cfg.apply_to_command(&mut cmd, false);
        let envs: Vec<_> = cmd.get_envs().collect();
        assert!(envs.iter().any(|(k, v)| *k == "DISPLAY" && v.is_none()));
        assert!(envs.iter().any(|(k, v)| *k == "WINENTSYNC" && *v == Some(std::ffi::OsStr::new("1"))));
    }
}
