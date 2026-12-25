//! Eyes and hands on the user's computer: look at the app they work in, find a control
//! by name or by its visible text, click, type, scroll and press keys there.
//!
//! One small interface over each system's own way of doing it:
//! - **macOS**: the bundled helper `nexonic-see` stays running while Nexo works, so a step
//!   takes milliseconds instead of a program start (`mac.rs`).
//! - **Windows**: UI Automation and the built-in text recognition, called directly (`windows.rs`).
//! - **Linux**: `xdotool`, a window picture and `tesseract` (`linux.rs`).
//!
//! Nothing here asks for permission: callers check the user's switches and rules first.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(any(test, target_os = "macos"))]
mod mac;
#[cfg(target_os = "windows")]
mod windows;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::AppHandle;

use crate::see::Seen;
use crate::sensors::ScreenUiSnapshot;

/// What a step did, in words, and where on screen (for Nexo's own pointer).
#[derive(Debug, Clone, PartialEq)]
pub struct Acted {
    pub did: String,
    pub point: Option<(f64, f64)>,
}

/// A place on screen: points on macOS, pixels elsewhere; top-left origin.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Spot {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Spot {
    pub fn middle(&self) -> (f64, f64) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
}

/// A line of text read from a picture and where it is on screen.
#[cfg(any(test, target_os = "windows", target_os = "linux"))]
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TextAt {
    pub text: String,
    pub spot: Spot,
}

/// The line that says `name`: the exact one, else the only one that contains it. Spaces do not
/// count, as text read from a picture often loses them.
#[cfg(any(test, target_os = "windows", target_os = "linux"))]
pub(crate) fn find_text<'a>(lines: &'a [TextAt], name: &str) -> Option<&'a TextAt> {
    let plain = |s: &str| -> String {
        s.chars()
            .filter(|c| !c.is_whitespace())
            .flat_map(char::to_lowercase)
            .collect()
    };
    let want = plain(name);
    if want.is_empty() {
        return None;
    }
    if let Some(hit) = lines.iter().find(|l| plain(&l.text) == want) {
        return Some(hit);
    }
    let mut with = lines.iter().filter(|l| plain(&l.text).contains(&want));
    let first = with.next()?;
    with.next().is_none().then_some(first)
}

/// Only one step at a time touches the computer.
static BUSY: Mutex<()> = Mutex::new(());
/// Until when (ms since start) the pointer may move because of Nexo, not the user.
static OWN_MOVE_UNTIL: AtomicU64 = AtomicU64::new(0);

fn clock_ms() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_millis() as u64
}

/// Whether a pointer movement seen now can come from Nexo's own click.
pub fn moving_by_itself() -> bool {
    clock_ms() < OWN_MOVE_UNTIL.load(Ordering::Acquire)
}

/// Does one checked step. `kind`: type | keys | scroll | click | double | right (by name), or
/// clickat | doubleat | rightat (a screen point "x,y"). Blocking.
pub fn act(app: &AppHandle, kind: &str, value: &str) -> Result<Acted, String> {
    let _one = BUSY.lock().unwrap_or_else(|e| e.into_inner());
    OWN_MOVE_UNTIL.store(u64::MAX, Ordering::Release);
    let out = act_here(app, kind, value);
    OWN_MOVE_UNTIL.store(clock_ms() + 250, Ordering::Release);
    out
}

#[cfg(target_os = "macos")]
use mac::{act as act_here, locate as locate_here, look as look_here, ui as ui_here};

#[cfg(target_os = "windows")]
use windows::{act as act_here, locate as locate_here, look as look_here, ui as ui_here};

#[cfg(target_os = "linux")]
use linux::{act as act_here, locate as locate_here, look as look_here, ui as ui_here};

#[cfg(any(target_os = "android", target_os = "ios"))]
mod none {
    use super::*;
    const NO: &str = "Working in other apps is available on macOS, Windows and Linux.";
    pub fn act_here(_: &AppHandle, _: &str, _: &str) -> Result<Acted, String> {
        Err(NO.into())
    }
    pub fn look_here(_: &AppHandle) -> Result<Seen, String> {
        Err(NO.into())
    }
    pub fn ui_here(_: &AppHandle) -> Result<ScreenUiSnapshot, String> {
        Err(NO.into())
    }
    pub fn locate_here(_: &AppHandle, _: &str) -> Result<Spot, String> {
        Err(NO.into())
    }
}
#[cfg(any(target_os = "android", target_os = "ios"))]
use none::{act_here, locate_here, look_here, ui_here};

/// A picture of the window the user works in, with its text. Blocking.
pub fn look(app: &AppHandle) -> Result<Seen, String> {
    look_here(app)
}

/// The names of the controls and texts in that window. Blocking.
pub fn ui(app: &AppHandle) -> Result<ScreenUiSnapshot, String> {
    ui_here(app)
}

/// Where a control or text is on screen. Blocking.
pub fn locate(app: &AppHandle, name: &str) -> Result<Spot, String> {
    locate_here(app, name)
}

/// Ends helpers that were not needed for a while (called from the background check).
pub fn rest() {
    #[cfg(target_os = "macos")]
    mac::rest();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str, y: f64) -> TextAt {
        TextAt {
            text: text.into(),
            spot: Spot {
                x: 10.0,
                y,
                w: 100.0,
                h: 20.0,
            },
        }
    }

    #[test]
    fn finds_text_by_its_exact_line_or_the_only_one_with_it() {
        let lines = [
            at("Save", 0.0),
            at("Save as…", 30.0),
            at("Cancel order", 60.0),
        ];
        assert_eq!(find_text(&lines, " save ").unwrap().spot.y, 0.0);
        assert_eq!(find_text(&lines, "cancel").unwrap().spot.y, 60.0);
        assert!(
            find_text(&[at("Save as…", 0.0), at("Save all", 1.0)], "save").is_none(),
            "two possible places: never guess"
        );
        assert!(find_text(&lines, "").is_none());
        assert_eq!(find_text(&lines, "Can cel").unwrap().spot.y, 60.0);
        assert_eq!(lines[0].spot.middle(), (60.0, 10.0));
    }
}
