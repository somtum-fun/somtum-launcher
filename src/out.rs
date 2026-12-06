//! Output: a terminal, or zenity when started from the app menu. Errors the player should read.

use std::io::{IsTerminal, Write};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use crate::config::APP_NAME;
use crate::sys::which;

/// Something the player should read, shown as it is.
#[derive(Debug)]
pub struct Fail(pub String);

impl std::fmt::Display for Fail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<std::io::Error> for Fail {
    fn from(e: std::io::Error) -> Self {
        Fail(format!("Something went wrong: {e}"))
    }
}

impl From<zip::result::ZipError> for Fail {
    fn from(e: zip::result::ZipError) -> Self {
        Fail(format!("The download couldn't be unpacked ({e}). Please try again."))
    }
}

pub type R<T> = Result<T, Fail>;

pub fn fail<T>(text: impl Into<String>) -> R<T> {
    Err(Fail(text.into()))
}

pub fn has_display() -> bool {
    cfg!(windows)
        || ["DISPLAY", "WAYLAND_DISPLAY"].iter().any(|v| std::env::var_os(v).is_some_and(|v| !v.is_empty()))
}

pub fn interactive() -> bool {
    std::io::stdin().is_terminal()
}

/// Started from the app menu (no terminal) on a desktop with zenity: messages and progress go to zenity
/// (not while the launcher's window is open: it shows them itself).
pub fn zenity() -> bool {
    static Z: OnceLock<bool> = OnceLock::new();
    ui().is_none() && *Z.get_or_init(|| !interactive() && which("zenity").is_some() && has_display())
}

/// What the launcher's window shows while it's open: the last status line and the download's progress, and
/// whether Cancel was pressed. Work runs on its own thread and writes here; the window reads it.
#[derive(Default)]
pub struct Sink {
    pub status: Mutex<Option<String>>,
    /// (title, fraction or None when the size isn't known, the MB/speed/time line); None when nothing runs.
    pub progress: Mutex<Option<(String, Option<f32>, String)>>,
    pub cancel: AtomicBool,
}

static SINK: OnceLock<Sink> = OnceLock::new();

/// Turns on the window's sink (once the window opens).
pub fn open_ui() -> &'static Sink {
    SINK.get_or_init(Sink::default)
}

pub fn ui() -> Option<&'static Sink> {
    SINK.get()
}

pub fn say(text: &str) {
    if let Some(sink) = ui() {
        *sink.status.lock().unwrap() = Some(text.to_string());
    }
    // No terminal or a closed pipe (| head): nothing to do.
    let mut out = std::io::stdout();
    let _ = writeln!(out, "{text}");
    let _ = out.flush();
}

/// A message the player must see, also when there's no terminal.
pub fn tell(text: &str, error: bool) {
    say(text);
    if ui().is_some() {
        return;
    }
    if zenity() {
        let _ = Command::new("zenity")
            .args([if error { "--error" } else { "--info" }, &format!("--title={APP_NAME}"), "--no-wrap"])
            .arg(format!("--text={}", zenity_escape(text)))
            .status();
    } else if !interactive() && has_display() {
        crate::gui::message(text, error);
    }
}

/// zenity's --text is Pango markup.
pub fn zenity_escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// A download's progress: a bar in the terminal, or zenity's progress window.
pub struct Progress {
    title: String,
    started: Instant,
    last: Option<Instant>,
    zenity: Option<Child>,
}

impl Progress {
    pub fn new(title: &str) -> Self {
        if let Some(sink) = ui() {
            *sink.progress.lock().unwrap() = Some((title.to_string(), Some(0.0), String::new()));
        }
        let zenity = if zenity() {
            Command::new("zenity")
                .args(["--progress", &format!("--title={APP_NAME}"), &format!("--text={}", zenity_escape(title)), "--auto-close", "--width=420"])
                .stdin(Stdio::piped())
                .spawn()
                .ok()
        } else {
            None
        };
        Progress { title: title.to_string(), started: Instant::now(), last: None, zenity }
    }

    pub fn update(&mut self, done: u64, total: u64) -> R<()> {
        if ui().is_some_and(|s| s.cancel.load(Ordering::Relaxed)) {
            return fail("Cancelled.");
        }
        let now = Instant::now();
        if let Some(last) = self.last {
            if now.duration_since(last).as_secs_f64() < 0.2 && done != total {
                return Ok(());
            }
        }
        self.last = Some(now);
        let line = progress_line(done, total, now.duration_since(self.started).as_secs_f64());
        let percent = (done * 100).checked_div(total).unwrap_or(0);
        if let Some(sink) = ui() {
            let fraction = (total > 0).then(|| done as f32 / total as f32);
            *sink.progress.lock().unwrap() = Some((self.title.clone(), fraction, line));
        } else if let Some(child) = &mut self.zenity {
            let text = format!("{percent}\n# {}\\n{line}\n", zenity_escape(&self.title));
            let ok = child.stdin.as_mut().is_some_and(|s| s.write_all(text.as_bytes()).and_then(|_| s.flush()).is_ok());
            let closed = matches!(child.try_wait(), Ok(Some(_)));
            if !ok || (closed && percent < 100) {
                return fail("Cancelled.");
            }
        } else {
            let mut out = std::io::stdout();
            let _ = write!(out, "\r  {percent:3}% · {line}     ");
            let _ = out.flush();
        }
        Ok(())
    }

    pub fn close(mut self) {
        if let Some(sink) = ui() {
            *sink.progress.lock().unwrap() = None;
        } else if let Some(mut child) = self.zenity.take() {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(b"100\n");
            }
            let _ = child.wait();
        } else {
            say("");
        }
    }
}

pub fn progress_line(done: u64, total: u64, seconds: f64) -> String {
    const MB: f64 = 1048576.0;
    let speed = done as f64 / seconds.max(0.001);
    if total == 0 {
        return format!("{:.0} MB", done as f64 / MB);
    }
    let mut line = format!("{:.0} of {:.0} MB · {:.1} MB/s", done as f64 / MB, total as f64 / MB, speed / MB);
    if speed > 0.0 {
        let left = (total.saturating_sub(done) as f64 / speed) as u64;
        line += &format!(" · {}:{:02} left", left / 60, left % 60);
    }
    line
}

/// One line from the player (terminal only).
pub fn ask(prompt: &str) -> String {
    let mut out = std::io::stdout();
    let _ = write!(out, "{prompt}");
    let _ = out.flush();
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
    line.trim().to_string()
}
