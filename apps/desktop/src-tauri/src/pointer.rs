//! Nexo's own pointer on the user's screen (M112): shows where Nexo clicks, and points, circles
//! and writes short notes when it explains something ("where do I change this?").
//!
//! A see-through window over the whole screen that lets every click through. It holds no data
//! and disappears again shortly after its last use.

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};

use crate::desk::Spot;
use crate::AppState;

const KEY: &str = "pointer.enabled";

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum Show {
    /// Nexo clicked or scrolled here.
    Touch {
        x: f64,
        y: f64,
        kind: String,
    },
    /// A circle, box, arrow or plain pointer at something, with a few words.
    Mark {
        shape: String,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        text: String,
        secs: u32,
    },
    /// A line of text at the bottom of the screen.
    Note {
        text: String,
        secs: u32,
    },
    Clear,
    /// The work is done: the pointer fades out, marks stay until their time is up.
    Rest,
}

/// `circle | Save | Click here when you are done`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ask {
    pub shape: String,
    pub target: String,
    pub text: String,
}

pub fn parse(raw: &str) -> Result<Ask, String> {
    let mut parts = raw.splitn(3, '|').map(str::trim);
    let shape = parts.next().unwrap_or("").to_lowercase();
    let short = |s: &str| s.chars().take(160).collect::<String>();
    let second = parts.next().unwrap_or("");
    let third = parts.next().unwrap_or("");
    let ask = |target: &str, text: &str| Ask {
        shape: shape.clone(),
        target: target.to_string(),
        text: short(text),
    };
    match shape.as_str() {
        "clear" => Ok(ask("", "")),
        "note" if !second.is_empty() => {
            // A note may itself contain a "|".
            let text = if third.is_empty() {
                second.to_string()
            } else {
                format!("{second} | {third}")
            };
            Ok(ask("", &text))
        }
        "point" | "circle" | "box" | "arrow" if !second.is_empty() => Ok(ask(second, third)),
        "note" | "point" | "circle" | "box" | "arrow" => Err("What should I point at?".into()),
        _ => Err("Use show point, circle, box, arrow, note or clear.".into()),
    }
}

/// How long something stays: long enough to read it.
fn reading_time(text: &str) -> u32 {
    (10 + text.chars().count() as u32 / 12).min(30)
}

fn enabled(state: &AppState) -> bool {
    state
        .memory
        .lock()
        .ok()
        .and_then(|m| m.get_value(KEY).ok().flatten())
        // Without a compositor (possible on Linux) a see-through window is black: opt in there.
        .map_or(!cfg!(target_os = "linux"), |v| v == "true")
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod window {
    use super::*;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    use tauri::{
        Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
        WebviewWindowBuilder,
    };

    const LABEL: &str = "pointer";
    /// What was shown before the page was ready to hear it.
    static WAITING: Mutex<Option<Vec<Show>>> = Mutex::new(Some(Vec::new()));
    static USED: Mutex<Option<Instant>> = Mutex::new(None);

    /// A screen in the units `Spot` uses, and how many of them make one page pixel.
    struct Screen {
        area: Spot,
        unit: f64,
        monitor: tauri::Monitor,
    }

    fn screens(app: &AppHandle) -> Vec<Screen> {
        app.available_monitors()
            .unwrap_or_default()
            .into_iter()
            .map(|m| {
                let s = m.scale_factor();
                let (p, z) = (*m.position(), *m.size());
                // macOS speaks in points, the other systems in pixels.
                let unit = if cfg!(target_os = "macos") { s } else { 1.0 };
                Screen {
                    area: Spot {
                        x: f64::from(p.x) / unit,
                        y: f64::from(p.y) / unit,
                        w: f64::from(z.width) / unit,
                        h: f64::from(z.height) / unit,
                    },
                    unit: if cfg!(target_os = "macos") { 1.0 } else { s },
                    monitor: m,
                }
            })
            .collect()
    }

    fn open(app: &AppHandle) -> Result<WebviewWindow, String> {
        if let Some(w) = app.get_webview_window(LABEL) {
            return Ok(w);
        }
        *WAITING.lock().unwrap_or_else(|e| e.into_inner()) = Some(Vec::new());
        let w =
            WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html?pointer=1".into()))
                .title("Nexo pointer")
                .decorations(false)
                .transparent(true)
                .shadow(false)
                .always_on_top(true)
                .visible_on_all_workspaces(true)
                .skip_taskbar(true)
                .resizable(false)
                .focused(false)
                .focusable(false)
                .visible(false)
                // Windows pictures the screen, not the window: keep the pointer out of them.
                .content_protected(cfg!(target_os = "windows"))
                .background_color(tauri::window::Color(0, 0, 0, 0))
                .build()
                .map_err(|e| e.to_string())?;
        w.set_ignore_cursor_events(true)
            .map_err(|e| e.to_string())?;
        Ok(w)
    }

    /// Puts the window over the screen that has `at` (else the main one) and shows `what` there.
    pub fn show(app: &AppHandle, at: Option<(f64, f64)>, make: impl FnOnce(f64, f64, f64) -> Show) {
        if !enabled(&app.state::<AppState>()) {
            return;
        }
        let all = screens(app);
        let inside = |s: &Screen, p: (f64, f64)| {
            let a = s.area;
            p.0 >= a.x && p.1 >= a.y && p.0 < a.x + a.w && p.1 < a.y + a.h
        };
        let Some(on) = at
            .and_then(|p| all.iter().find(|s| inside(s, p)))
            .or(all.first())
        else {
            return;
        };
        let Ok(w) = open(app) else { return };
        let (p, z) = (*on.monitor.position(), *on.monitor.size());
        if w.outer_position().ok() != Some(p) || w.outer_size().ok() != Some(z) {
            let _ = w.set_position(PhysicalPosition::new(p.x, p.y));
            let _ = w.set_size(PhysicalSize::new(z.width, z.height));
        }
        if !w.is_visible().unwrap_or(false) {
            let _ = w.show();
            let _ = w.set_ignore_cursor_events(true);
        }
        *USED.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
        let what = make(on.area.x, on.area.y, on.unit);
        let mut waiting = WAITING.lock().unwrap_or_else(|e| e.into_inner());
        match waiting.as_mut() {
            Some(q) => {
                if q.len() < 20 {
                    q.push(what);
                }
            }
            None => {
                let _ = w.emit_to(LABEL, "pointer", what);
            }
        }
    }

    pub fn emit_if_open(app: &AppHandle, what: Show) {
        if app.get_webview_window(LABEL).is_some() {
            let _ = app.emit_to(LABEL, "pointer", what);
        }
    }

    pub fn ready() -> Vec<Show> {
        WAITING
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .unwrap_or_default()
    }

    /// Closes the window a while after its last use (called from the background check).
    pub fn tidy(app: &AppHandle) {
        let mut used = USED.lock().unwrap_or_else(|e| e.into_inner());
        if used.is_some_and(|t| t.elapsed() > Duration::from_secs(40)) {
            *used = None;
            if let Some(w) = app.get_webview_window(LABEL) {
                let _ = w.destroy();
            }
        }
    }
}

#[cfg(any(target_os = "android", target_os = "ios"))]
mod window {
    use super::*;
    pub fn show(_: &AppHandle, _: Option<(f64, f64)>, _: impl FnOnce(f64, f64, f64) -> Show) {}
    pub fn emit_if_open(_: &AppHandle, _: Show) {}
    pub fn ready() -> Vec<Show> {
        Vec::new()
    }
    pub fn tidy(_: &AppHandle) {}
}

pub use window::tidy;

/// Nexo did something at this point.
pub fn touched(app: &AppHandle, at: (f64, f64), kind: &str) {
    let kind = kind.to_string();
    window::show(app, Some(at), |ox, oy, unit| Show::Touch {
        x: (at.0 - ox) / unit,
        y: (at.1 - oy) / unit,
        kind,
    });
}

pub fn note(app: &AppHandle, text: &str, secs: u32) {
    let text = text.to_string();
    window::show(app, None, |_, _, _| Show::Note { text, secs });
}

pub fn rest(app: &AppHandle) {
    window::emit_if_open(app, Show::Rest);
}

/// `TOOL: show …`: points at something in the app the user works in. Blocking.
pub fn run(app: &AppHandle, raw: &str) -> Result<String, String> {
    let ask = parse(raw)?;
    if !enabled(&tauri::Manager::state::<AppState>(app)) {
        return Err("Nexo's pointer is off. Turn it on in Computer Control.".into());
    }
    match ask.shape.as_str() {
        "clear" => {
            window::emit_if_open(app, Show::Clear);
            return Ok("Cleared the marks on screen.".into());
        }
        "note" => {
            note(app, &ask.text, reading_time(&ask.text));
            return Ok(format!("Showed a note: {}", ask.text));
        }
        _ => {}
    }
    let spot = match crate::computer::resolve_point("click", &ask.target)? {
        (kind, p) if kind == "clickat" => {
            let (x, y) = p.split_once(',').ok_or("bad point")?;
            Spot {
                x: x.parse::<f64>().map_err(|e| e.to_string())? - 14.0,
                y: y.parse::<f64>().map_err(|e| e.to_string())? - 14.0,
                w: 28.0,
                h: 28.0,
            }
        }
        (_, name) => crate::desk::locate(app, &name)?,
    };
    let (shape, text) = (ask.shape.clone(), ask.text.clone());
    window::show(app, Some(spot.middle()), |ox, oy, unit| Show::Mark {
        shape,
        x: (spot.x - ox) / unit,
        y: (spot.y - oy) / unit,
        w: spot.w / unit,
        h: spot.h / unit,
        secs: reading_time(&text),
        text,
    });
    Ok(format!(
        "Pointed at \"{}\" on the user's screen{}.",
        ask.target,
        if ask.text.is_empty() {
            String::new()
        } else {
            format!(" with the note: {}", ask.text)
        }
    ))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PointerPrefs {
    pub enabled: bool,
}

#[tauri::command]
pub fn pointer_prefs(state: State<'_, AppState>) -> PointerPrefs {
    PointerPrefs {
        enabled: enabled(&state),
    }
}

#[tauri::command]
pub fn pointer_set(state: State<'_, AppState>, on: bool) -> Result<PointerPrefs, String> {
    let mut m = state.memory.lock().map_err(|e| e.to_string())?;
    m.put(KEY, if on { "true" } else { "false" })
        .map_err(|e| e.to_string())?;
    Ok(PointerPrefs { enabled: on })
}

/// The pointer's page is listening: returns what it missed.
#[tauri::command]
pub fn pointer_ready() -> Vec<Show> {
    window::ready()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn understands_what_to_show() {
        assert_eq!(
            parse("Circle | Save | Click here | then close").unwrap(),
            Ask {
                shape: "circle".into(),
                target: "Save".into(),
                text: "Click here | then close".into()
            }
        );
        assert_eq!(parse("note | Two | parts").unwrap().text, "Two | parts");
        assert_eq!(parse("clear").unwrap().shape, "clear");
        assert_eq!(parse("arrow | at 40,20").unwrap().target, "at 40,20");
        assert!(parse("circle").is_err() && parse("dance | x").is_err() && parse("").is_err());
        assert_eq!(
            parse(&format!("note | {}", "a".repeat(500)))
                .unwrap()
                .text
                .len(),
            160
        );
        assert!(reading_time("") >= 10 && reading_time(&"a".repeat(900)) == 30);
    }
}
