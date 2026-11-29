//! Background runtime, first step (M40): reminders and routines run while
//! Nexonic AI is running, even with its window closed. Closing the window
//! keeps the app in the menu bar (the user can turn that off), it can open at
//! login, and a due reminder shows a macOS notification banner.
//!
//! The list itself is written by the Activity Center (encrypted kv
//! `routines`); this thread checks it every 20 seconds, marks what ran, and
//! tells the window so Sharee can say it or answer it.

use std::time::Duration;

use chrono::{Datelike, Local, NaiveDate, NaiveDateTime, NaiveTime};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_notification::NotificationExt;

use crate::AppState;

pub const ROUTINES_KEY: &str = "routines";
const KEEP_KEY: &str = "background.keep_running";
/// A routine more than this late (the app was not running) is listed as missed.
const LATE_SECS: i64 = 60 * 60;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Routine {
    pub id: String,
    pub kind: String,
    pub text: String,
    pub time: String,
    pub repeat: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weekday: Option<u32>,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_run: Option<String>,
}

fn day_key(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

/// When `r` is due on the day of `now`, if it is due that day.
pub fn due_at(r: &Routine, now: NaiveDateTime) -> Option<NaiveDateTime> {
    let t = NaiveTime::parse_from_str(&r.time, "%H:%M").ok()?;
    let today = now.date();
    let wd = today.weekday().num_days_from_sunday();
    let ok = match r.repeat.as_str() {
        "once" => r.date.as_deref() == Some(day_key(today).as_str()),
        "weekdays" => (1..=5).contains(&wd),
        "weekly" => r.weekday == Some(wd),
        "daily" => true,
        _ => false,
    };
    ok.then(|| today.and_time(t))
}

/// Routines to run now and routines that were missed; both are marked done
/// for today in `list` (a one-time routine switches off).
pub fn check(list: &mut [Routine], now: NaiveDateTime) -> (Vec<Routine>, Vec<Routine>) {
    let today = day_key(now.date());
    let (mut run, mut missed) = (Vec::new(), Vec::new());
    for r in list.iter_mut() {
        if !r.enabled || r.last_run.as_deref() == Some(today.as_str()) {
            continue;
        }
        let Some(at) = due_at(r, now) else { continue };
        if now < at {
            continue;
        }
        let late = (now - at).num_seconds() > LATE_SECS;
        r.last_run = Some(today.clone());
        if r.repeat == "once" {
            r.enabled = false;
        }
        if late {
            missed.push(r.clone());
        } else {
            run.push(r.clone());
        }
    }
    (run, missed)
}

fn tick(app: &AppHandle) {
    let state = app.state::<AppState>();
    let (run, missed) = {
        let Ok(mut mem) = state.memory.lock() else {
            return;
        };
        let Ok(Some(raw)) = mem.get_value(ROUTINES_KEY) else {
            return;
        };
        let Ok(mut list) = serde_json::from_str::<Vec<Routine>>(&raw) else {
            return;
        };
        let (run, missed) = check(&mut list, Local::now().naive_local());
        if run.is_empty() && missed.is_empty() {
            return;
        }
        if let Ok(json) = serde_json::to_string(&list) {
            let _ = mem.put(ROUTINES_KEY, &json);
        }
        (run, missed)
    };
    for r in &run {
        let (title, body) = if r.kind == "ask" {
            ("Sharee", format!("Your routine: {}", r.text))
        } else {
            ("Reminder", r.text.clone())
        };
        let _ = app.notification().builder().title(title).body(body).show();
        let _ = app.emit("routine-due", r);
    }
    for r in &missed {
        let _ = app.emit("routine-missed", r);
    }
    let _ = app.emit("routines-changed", ());
}

/// Starts the 20-second check (once, at launch).
pub fn start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(20));
        tick(&app);
    });
}

/// Whether closing the window keeps Nexonic AI running in the menu bar (on by default).
pub fn keep_running(state: &AppState) -> bool {
    state
        .memory
        .lock()
        .ok()
        .and_then(|m| m.get_value(KEEP_KEY).ok().flatten())
        .map(|v| v != "false")
        .unwrap_or(true)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundSettings {
    pub keep_running: bool,
    pub open_at_login: bool,
}

fn settings(app: &AppHandle, state: &AppState) -> BackgroundSettings {
    use tauri_plugin_autostart::ManagerExt;
    BackgroundSettings {
        keep_running: keep_running(state),
        open_at_login: app.autolaunch().is_enabled().unwrap_or(false),
    }
}

#[tauri::command]
pub fn background_settings(app: AppHandle, state: State<'_, AppState>) -> BackgroundSettings {
    settings(&app, &state)
}

#[tauri::command]
pub fn background_set(
    app: AppHandle,
    state: State<'_, AppState>,
    keep_running: Option<bool>,
    open_at_login: Option<bool>,
) -> Result<BackgroundSettings, String> {
    use tauri_plugin_autostart::ManagerExt;
    if let Some(on) = keep_running {
        let mut m = state.memory.lock().map_err(|e| e.to_string())?;
        m.put(KEEP_KEY, if on { "true" } else { "false" })
            .map_err(|e| e.to_string())?;
    }
    if let Some(on) = open_at_login {
        let al = app.autolaunch();
        if on { al.enable() } else { al.disable() }
            .map_err(|e| format!("Could not change Open at login: {e}"))?;
    }
    Ok(settings(&app, &state))
}

/// Shows the main window (from the menu bar or the Dock).
pub fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// The menu-bar icon: open the window, the ambient window, or quit.
pub fn tray(app: &AppHandle) -> tauri::Result<()> {
    use tauri::menu::{MenuBuilder, MenuItemBuilder};
    use tauri::tray::TrayIconBuilder;
    let open = MenuItemBuilder::with_id("open", "Open Nexonic AI").build(app)?;
    let ambient = MenuItemBuilder::with_id("ambient", "Ambient Assistant")
        .accelerator("Cmd+Shift+Space")
        .build(app)?;
    let quit = MenuItemBuilder::with_id("quit", "Quit Nexonic AI").build(app)?;
    let menu = MenuBuilder::new(app)
        .items(&[&open, &ambient])
        .separator()
        .item(&quit)
        .build()?;
    let mut tray = TrayIconBuilder::with_id("nexonic")
        .tooltip("Nexonic AI")
        .menu(&menu)
        .on_menu_event(|app, e| match e.id().as_ref() {
            "open" => show_main(app),
            "ambient" => {
                let _ = crate::ambient::toggle(app);
            }
            "quit" => app.exit(0),
            _ => {}
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(repeat: &str, time: &str) -> Routine {
        Routine {
            id: "a".into(),
            kind: "remind".into(),
            text: "Drink water".into(),
            time: time.into(),
            repeat: repeat.into(),
            date: None,
            weekday: None,
            enabled: true,
            last_run: None,
        }
    }

    fn at(d: u32, h: u32, m: u32) -> NaiveDateTime {
        // November 2026: the 30th is a Monday, the 29th a Sunday.
        NaiveDate::from_ymd_opt(2026, 11, d)
            .unwrap()
            .and_hms_opt(h, m, 0)
            .unwrap()
    }

    #[test]
    fn due_routines_run_once_a_day() {
        let mut list = vec![r("daily", "09:00")];
        let (run, missed) = check(&mut list, at(30, 9, 5));
        assert_eq!((run.len(), missed.len()), (1, 0));
        assert_eq!(list[0].last_run.as_deref(), Some("2026-11-30"));
        assert_eq!(check(&mut list, at(30, 9, 6)).0.len(), 0);
        assert_eq!(check(&mut list, at(30, 8, 0)).0.len(), 0);
    }

    #[test]
    fn days_and_lateness() {
        assert_eq!(check(&mut [r("daily", "09:30")], at(30, 9, 5)).0.len(), 0);
        assert_eq!(check(&mut [r("daily", "07:00")], at(30, 9, 5)).1.len(), 1);
        assert_eq!(
            check(&mut [r("weekdays", "09:00")], at(29, 9, 5)).0.len(),
            0
        );
        let mut weekly = r("weekly", "09:00");
        weekly.weekday = Some(1);
        assert_eq!(check(&mut [weekly], at(30, 9, 5)).0.len(), 1);
        let mut once = vec![r("once", "09:00")];
        once[0].date = Some("2026-11-30".into());
        assert_eq!(check(&mut once, at(30, 9, 5)).0.len(), 1);
        assert!(!once[0].enabled);
        assert_eq!(check(&mut [r("daily", "9am")], at(30, 9, 5)).0.len(), 0);
    }

    #[test]
    fn reads_what_the_activity_center_writes() {
        let raw = r#"[{"id":"x","kind":"ask","text":"Plan my day","time":"08:30","repeat":"weekdays","enabled":true,"lastRun":"2026-11-27"}]"#;
        let list: Vec<Routine> = serde_json::from_str(raw).unwrap();
        assert_eq!(list[0].last_run.as_deref(), Some("2026-11-27"));
        let back = serde_json::to_string(&list).unwrap();
        assert!(back.contains("\"lastRun\":\"2026-11-27\"") && !back.contains("\"weekday\""));
    }
}
