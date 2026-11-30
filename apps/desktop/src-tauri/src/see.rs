//! Looking at the screen, when the user asks (Phase D, M25).
//!
//! The bundled helper `nexonic-see` (services/see) captures the window the
//! user was working in once, with ScreenCaptureKit, and reads its text with
//! Apple's Vision framework on the Mac. It runs only when Screen is granted in
//! the app's own permissions. The picture comes back only as a small preview
//! for the user; nothing is written to disk, and only the text the user
//! chooses to send reaches Sharee and Nexa.

use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use nexonic_permissions::{Actor, Capability, Decision};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

use crate::AppState;

const TIMEOUT: Duration = Duration::from_secs(25);
const MAX_HELPER_OUTPUT: u64 = 8 * 1024 * 1024;

/// What the helper saw.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Seen {
    pub app: String,
    pub title: String,
    pub text: String,
    pub lines: usize,
    pub truncated: bool,
    /// JPEG data URL, for the user's eyes only.
    pub preview: String,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum Line {
    Seen(Seen),
    Error { message: String },
}

/// Reads the helper's output: what it saw, or its error in words for the user.
pub fn parse_output(output: &str) -> Result<Seen, String> {
    for line in output.lines() {
        match serde_json::from_str::<Line>(line.trim()) {
            Ok(Line::Seen(s)) => {
                if !s.preview.is_empty() && !s.preview.starts_with("data:image/jpeg;base64,") {
                    return Err("The screen helper returned an unexpected picture.".into());
                }
                return Ok(s);
            }
            Ok(Line::Error { message }) => return Err(message),
            Err(_) => continue,
        }
    }
    Err("The screen helper did not answer.".into())
}

pub(crate) fn helper_path(app: &AppHandle) -> Option<PathBuf> {
    if let Ok(p) = std::env::var("NEXONIC_SEE_HELPER") {
        let p = PathBuf::from(p);
        if p.is_file() {
            return Some(p);
        }
    }
    let p = app.path().resource_dir().ok()?.join("helpers/nexonic-see");
    p.is_file().then_some(p)
}

/// The user's own switch for `cap` in Awareness & System; `what` names it.
pub(crate) fn allowed(state: &AppState, cap: Capability, what: &str) -> Result<(), String> {
    let mut p = state.permissions.lock().map_err(|e| e.to_string())?;
    match p.check(&Actor::User, cap, None) {
        Decision::Allowed => Ok(()),
        Decision::Denied(_) if p.is_stopped() => {
            Err("Emergency stop is on. Resume in Awareness & System first.".into())
        }
        Decision::Denied(_) => Err(format!("{what} is off. Turn it on in Awareness & System.")),
    }
}

/// Runs the helper with `args`; its output is read on a thread (a preview
/// is larger than a pipe buffer) and it is stopped after `TIMEOUT`.
pub(crate) fn run_helper(helper: PathBuf, args: Vec<String>) -> Result<String, String> {
    let mut child = Command::new(helper)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("The helper could not start: {e}"))?;
    let mut stdout = child.stdout.take().ok_or("no helper output")?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout
            .by_ref()
            .take(MAX_HELPER_OUTPUT)
            .read_to_end(&mut buf);
        String::from_utf8_lossy(&buf).into_owned()
    });
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() > TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("The helper took too long.".into());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => return Err(e.to_string()),
        }
    }
    reader
        .join()
        .map_err(|_| "The helper output could not be read.".to_string())
}

/// Captures the window the user was working in once and reads its text.
#[tauri::command]
pub async fn see_screen(app: AppHandle, state: State<'_, AppState>) -> Result<Seen, String> {
    allowed(&state, Capability::Screen, "Screen")?;
    if !cfg!(target_os = "macos") {
        return Err("Looking at the screen needs macOS.".into());
    }
    let helper = helper_path(&app).ok_or(
        "Looking at the screen is not included in this build (development build). Release builds ship it inside the app.",
    )?;
    let args = vec!["look".to_string(), std::process::id().to_string()];
    let out = tauri::async_runtime::spawn_blocking(move || run_helper(helper, args))
        .await
        .map_err(|e| e.to_string())??;
    parse_output(&out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_the_helper_saw() {
        let out = r#"{"type":"seen","app":"Safari","title":"Docs","text":"Hello\nWorld","lines":2,"truncated":false,"preview":"data:image/jpeg;base64,AAAA"}"#;
        let s = parse_output(out).unwrap();
        assert_eq!(s.app, "Safari");
        assert_eq!(s.text, "Hello\nWorld");
        assert_eq!(s.lines, 2);
    }

    #[test]
    fn helper_errors_reach_the_user() {
        let out = r#"{"type":"error","message":"Allow Nexonic AI in System Settings","code":"screenDenied"}"#;
        assert_eq!(
            parse_output(out).unwrap_err(),
            "Allow Nexonic AI in System Settings"
        );
        assert!(parse_output("").is_err());
    }

    #[test]
    fn only_jpeg_previews_are_accepted() {
        let out = r#"{"type":"seen","app":"A","title":"","text":"","lines":0,"truncated":false,"preview":"javascript:alert(1)"}"#;
        assert!(parse_output(out).is_err());
    }
}
