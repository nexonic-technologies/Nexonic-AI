//! Looking at the screen, when the user asks (Phase D, M25).
//!
//! The bundled helper `nexonic-see` (services/see) captures the window the
//! user was working in once, with ScreenCaptureKit, and reads its text with
//! Apple's Vision framework on the Mac. It runs only when Screen is granted in
//! the app's own permissions. The picture comes back only as a small preview
//! for the user; nothing is written to disk, and only the text the user
//! chooses to send reaches Core.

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
    /// M106: where the captured window is on screen and the picture's size, so a
    /// point in the picture can be clicked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<Frame>,
    /// False when the window looks exactly like the last time.
    #[serde(default = "yes")]
    pub changed: bool,
}

fn yes() -> bool {
    true
}

/// Screen rectangle (points, top-left origin) of a captured window and the size of its picture.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub image_w: f64,
    pub image_h: f64,
}

/// The last look at the screen (its frame and picture), for clicking a point and
/// for showing the picture to a brain that can see.
static LAST: std::sync::Mutex<Option<(Frame, String)>> = std::sync::Mutex::new(None);

pub fn last_frame() -> Option<Frame> {
    LAST.lock().ok().and_then(|g| g.as_ref().map(|(f, _)| *f))
}

/// A point in the last picture → a screen point. `None` when outside the picture.
pub fn picture_to_screen(f: &Frame, px: f64, py: f64) -> Option<(f64, f64)> {
    if f.image_w < 1.0
        || f.image_h < 1.0
        || !(0.0..=f.image_w).contains(&px)
        || !(0.0..=f.image_h).contains(&py)
    {
        return None;
    }
    Some((f.x + px * f.w / f.image_w, f.y + py * f.h / f.image_h))
}

/// The picture from the last look, for a brain that can see (M106).
#[tauri::command]
pub fn see_last_picture() -> Option<String> {
    LAST.lock()
        .ok()
        .and_then(|g| g.as_ref().map(|(_, p)| p.clone()))
        .filter(|p| !p.is_empty())
}

pub(crate) fn remember(seen: &Seen) {
    if let (Some(f), Ok(mut g)) = (seen.frame, LAST.lock()) {
        *g = Some((f, seen.preview.clone()));
    }
}

/// The helper may only hand back a small JPEG for the user's eyes.
#[cfg(any(test, target_os = "macos"))]
pub(crate) fn check_preview(s: Seen) -> Result<Seen, String> {
    if s.preview.is_empty() || s.preview.starts_with("data:image/jpeg;base64,") {
        Ok(s)
    } else {
        Err("The screen helper returned an unexpected picture.".into())
    }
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

/// The page of the app that has the switch for `cap`.
pub(crate) fn switch_at(cap: Capability) -> &'static str {
    match cap {
        Capability::ComputerAutomation => "Computer Control",
        Capability::BackgroundReasoning => "Privacy & Permissions",
        _ => "Awareness & System",
    }
}

/// The user's own switch for `cap`; `what` names it.
pub(crate) fn allowed(state: &AppState, cap: Capability, what: &str) -> Result<(), String> {
    let mut p = state.permissions.lock().map_err(|e| e.to_string())?;
    match p.check(&Actor::User, cap, None) {
        Decision::Allowed => Ok(()),
        Decision::Denied(_) if p.is_stopped() => {
            Err("Emergency stop is on. Resume in Awareness & System first.".into())
        }
        Decision::Denied(_) => Err(format!("{what} is off. Turn it on in {}.", switch_at(cap))),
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
    let seen = capture(app.clone(), state).await?;
    remember(&seen);
    // M109: Perception, fed into the core.
    let what = if seen.title.trim().is_empty() {
        seen.app.clone()
    } else {
        format!("{} — {}", seen.app, seen.title)
    };
    crate::cognition::pulse_later(&app, "Perception", format!("Looked at {what}"), true);
    Ok(seen)
}

async fn capture(app: AppHandle, state: State<'_, AppState>) -> Result<Seen, String> {
    allowed(&state, Capability::Screen, "Screen")?;
    tauri::async_runtime::spawn_blocking(move || crate::desk::look(&app))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {

    #[test]
    fn maps_picture_points_to_the_screen() {
        let f = Frame {
            x: 100.0,
            y: 50.0,
            w: 1200.0,
            h: 800.0,
            image_w: 960.0,
            image_h: 640.0,
        };
        assert_eq!(picture_to_screen(&f, 480.0, 320.0), Some((700.0, 450.0)));
        assert_eq!(picture_to_screen(&f, 0.0, 0.0), Some((100.0, 50.0)));
        assert_eq!(picture_to_screen(&f, 961.0, 10.0), None);
        let seen: Seen = serde_json::from_str(r#"{"app":"Mail","title":"","text":"","lines":0,"truncated":false,"preview":"","frame":{"x":1,"y":2,"w":3,"h":4,"imageW":5,"imageH":6}}"#).unwrap();
        assert_eq!(seen.frame.unwrap().image_h, 6.0);
    }

    use super::*;

    #[test]
    fn reads_what_the_helper_saw() {
        let out = r#"{"type":"seen","id":3,"app":"Safari","title":"Docs","text":"Hello\nWorld","lines":2,"truncated":false,"changed":false,"preview":"data:image/jpeg;base64,AAAA"}"#;
        let s = check_preview(serde_json::from_str(out).unwrap()).unwrap();
        assert_eq!(s.app, "Safari");
        assert_eq!(s.text, "Hello\nWorld");
        assert!(!s.changed);
        let bad = Seen {
            preview: "javascript:alert(1)".into(),
            ..s
        };
        assert!(check_preview(bad).is_err(), "only JPEG previews");
    }
}
