//! Background runtime: reminders and routines run while Nexonic AI is open
//! or minimized to the system tray. A due reminder shows a system notification
//! banner and forwards into the window so Nexo can speak or answer it.
//!
//! The list itself is written by the Activity Center (encrypted kv
//! `routines`); this thread checks it every 20 seconds, marks what ran, and
//! tells the window so Nexo can say it or answer it.

use std::time::Duration;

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
    #[serde(default)]
    pub require_approval: bool,
}

/// The local moment the check runs at.
#[derive(Debug, Clone, PartialEq)]
pub struct Now {
    /// "YYYY-MM-DD"
    pub day: String,
    /// 0 = Sunday … 6 = Saturday
    pub weekday: u32,
    /// Seconds since local midnight.
    pub secs: i64,
}

impl Now {
    pub fn local() -> Self {
        let z = jiff::Zoned::now();
        Now {
            day: format!("{:04}-{:02}-{:02}", z.year(), z.month(), z.day()),
            weekday: z.weekday().to_sunday_zero_offset() as u32,
            secs: i64::from(z.hour()) * 3600 + i64::from(z.minute()) * 60 + i64::from(z.second()),
        }
    }
}

/// Seconds since midnight when `r` is due on `now`'s day, if it is due that day.
pub fn due_at(r: &Routine, now: &Now) -> Option<i64> {
    let (h, m) = r.time.split_once(':')?;
    if r.time.len() != 5
        || !h.bytes().all(|b| b.is_ascii_digit())
        || !m.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let (h, m): (i64, i64) = (h.parse().ok()?, m.parse().ok()?);
    if !(0..24).contains(&h) || !(0..60).contains(&m) {
        return None;
    }
    let ok = match r.repeat.as_str() {
        "once" => r.date.as_deref() == Some(now.day.as_str()),
        "weekdays" => (1..=5).contains(&now.weekday),
        "weekly" => r.weekday == Some(now.weekday),
        "daily" => true,
        _ => false,
    };
    ok.then_some(h * 3600 + m * 60)
}

/// Routines to run now and routines that were missed; both are marked done
/// for today in `list` (a one-time routine switches off).
pub fn check(list: &mut [Routine], now: &Now) -> (Vec<Routine>, Vec<Routine>) {
    let (mut run, mut missed) = (Vec::new(), Vec::new());
    for r in list.iter_mut() {
        if !r.enabled || r.last_run.as_deref() == Some(now.day.as_str()) {
            continue;
        }
        // A one-time reminder whose day went by while the app was closed: say so
        // instead of keeping it in the list forever.
        if r.repeat == "once"
            && r.date
                .as_deref()
                .is_some_and(|d| d.len() == 10 && d < now.day.as_str())
        {
            r.last_run = Some(now.day.clone());
            r.enabled = false;
            missed.push(r.clone());
            continue;
        }
        let Some(at) = due_at(r, now) else { continue };
        if now.secs < at {
            continue;
        }
        let late = now.secs - at > LATE_SECS;
        r.last_run = Some(now.day.clone());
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
        let (run, missed) = check(&mut list, &Now::local());
        if run.is_empty() && missed.is_empty() {
            return;
        }
        let Ok(json) = serde_json::to_string(&list) else {
            return;
        };
        if mem.put(ROUTINES_KEY, &json).is_err() {
            return;
        }
        (run, missed)
    };
    let ai = crate::personalize::assistant_name(&state);
    if !run.is_empty() {
        if let Ok(mut mem) = state.memory.lock() {
            for r in &run {
                crate::triggers::record_timeline_in_mem(
                    &mut mem,
                    "routine",
                    &r.text,
                    &format!("Routine fired ({}, {})", r.kind, r.repeat),
                    "done",
                    None,
                );
            }
        }
    }
    for r in &run {
        let (title, body) = if r.kind == "ask" {
            (ai.as_str(), format!("Your routine: {}", r.text))
        } else {
            ("Reminder", r.text.clone())
        };
        let _ = app.notification().builder().title(title).body(&body).show();
        if r.kind != "ask" {
            crate::telegram::tell(app, title, &body);
        } else if crate::home::on() {
            // No window to ask in: Nexo does it alone and reports.
            crate::home::planned(app, &r.text);
        }
        let _ = app.emit("routine-due", r);
        crate::cognition::pulse_later(app, "Planning", format!("Routine due: {}", r.text), true);
    }
    for r in &missed {
        if r.repeat == "once" {
            let _ = app
                .notification()
                .builder()
                .title("Missed reminder")
                .body(&r.text)
                .show();
            crate::telegram::tell(app, "Missed reminder", &r.text);
        }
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
        crate::desk::rest();
        crate::pointer::tidy(&app);
        crate::web::tidy(&app);
        crate::proactive::maybe_tick(&app);
        crate::triggers::maybe_tick(&app);
        crate::briefing::tick(&app);
        crate::goals::tick(&app);
        crate::ideas::tick(&app);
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
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let open_at_login = {
        use tauri_plugin_autostart::ManagerExt;
        app.autolaunch().is_enabled().unwrap_or(false)
    };
    #[cfg(any(target_os = "android", target_os = "ios"))]
    let open_at_login = {
        let _ = app;
        false
    };
    BackgroundSettings {
        keep_running: keep_running(state),
        open_at_login,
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
    if let Some(on) = keep_running {
        let mut m = state.memory.lock().map_err(|e| e.to_string())?;
        m.put(KEEP_KEY, if on { "true" } else { "false" })
            .map_err(|e| e.to_string())?;
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    if let Some(on) = open_at_login {
        use tauri_plugin_autostart::ManagerExt;
        let al = app.autolaunch();
        if on { al.enable() } else { al.disable() }
            .map_err(|e| format!("Could not change Open at login: {e}"))?;
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    let _ = open_at_login;
    Ok(settings(&app, &state))
}

/// Shows the main window (from the menu bar or the Dock).
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// The menu-bar icon: open the window, the ambient window, or quit.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn tray(app: &AppHandle) -> tauri::Result<()> {
    use tauri::menu::{MenuBuilder, MenuItemBuilder};
    use tauri::tray::TrayIconBuilder;
    let open = MenuItemBuilder::with_id("open", "Open Nexonic AI").build(app)?;
    let mascot_item = MenuItemBuilder::with_id("mascot", "Nexo Mascot").build(app)?;
    let ambient = MenuItemBuilder::with_id("ambient", "Ambient Assistant")
        .accelerator(crate::ambient::chosen(
            &app.state::<AppState>(),
            crate::ambient::Use::Window,
        ))
        .build(app)?;
    let updates = MenuItemBuilder::with_id("updates", "Check for Updates…").build(app)?;
    let quit = MenuItemBuilder::with_id("quit", "Quit Nexonic AI").build(app)?;
    let menu = MenuBuilder::new(app)
        .items(&[&open, &mascot_item, &ambient])
        .separator()
        .item(&updates)
        .separator()
        .item(&quit)
        .build()?;
    let mut tray = TrayIconBuilder::with_id("nexonic")
        .tooltip("Nexonic AI")
        .menu(&menu)
        .on_menu_event(|app, e| match e.id().as_ref() {
            "open" => show_main(app),
            "mascot" => {
                let _ = crate::mascot::mascot_toggle(app.clone());
            }
            "ambient" => {
                let _ = crate::ambient::toggle(app);
            }
            "updates" => {
                show_main(app);
                let _ = app.emit("menu-check-updates", ());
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
            require_approval: false,
        }
    }

    fn at(d: u32, h: i64, m: i64) -> Now {
        // November 2026: the 30th is a Monday, the 29th a Sunday.
        Now {
            day: format!("2026-11-{d:02}"),
            weekday: if d == 29 { 0 } else { 1 },
            secs: h * 3600 + m * 60,
        }
    }

    #[test]
    fn due_routines_run_once_a_day() {
        let mut list = vec![r("daily", "09:00")];
        let (run, missed) = check(&mut list, &at(30, 9, 5));
        assert_eq!((run.len(), missed.len()), (1, 0));
        assert_eq!(list[0].last_run.as_deref(), Some("2026-11-30"));
        assert_eq!(check(&mut list, &at(30, 9, 6)).0.len(), 0);
        assert_eq!(check(&mut list, &at(30, 8, 0)).0.len(), 0);
    }

    #[test]
    fn days_and_lateness() {
        assert_eq!(check(&mut [r("daily", "09:30")], &at(30, 9, 5)).0.len(), 0);
        assert_eq!(check(&mut [r("daily", "07:00")], &at(30, 9, 5)).1.len(), 1);
        assert_eq!(
            check(&mut [r("weekdays", "09:00")], &at(29, 9, 5)).0.len(),
            0
        );
        let mut weekly = r("weekly", "09:00");
        weekly.weekday = Some(1);
        assert_eq!(check(&mut [weekly], &at(30, 9, 5)).0.len(), 1);
        let mut once = vec![r("once", "09:00")];
        once[0].date = Some("2026-11-30".into());
        assert_eq!(check(&mut once, &at(30, 9, 5)).0.len(), 1);
        assert!(!once[0].enabled);
        assert_eq!(check(&mut [r("daily", "9am")], &at(30, 9, 5)).0.len(), 0);
        // The computer was off on that day: missed, and not kept forever.
        let mut past = vec![r("once", "09:00")];
        past[0].date = Some("2026-11-29".into());
        let (run, missed) = check(&mut past, &at(30, 8, 0));
        assert_eq!((run.len(), missed.len()), (0, 1));
        assert!(!past[0].enabled);
        assert_eq!(check(&mut past, &at(30, 9, 5)).1.len(), 0);
        // Still to come.
        past[0].enabled = true;
        past[0].last_run = None;
        past[0].date = Some("2026-12-01".into());
        assert_eq!(check(&mut past, &at(30, 9, 5)).1.len(), 0);
        assert!(past[0].enabled);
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
