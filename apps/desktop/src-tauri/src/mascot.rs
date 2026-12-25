//! Persistent Interactive Nexo Desktop Mascot (M69): floats in the desktop
//! corner when Nexonic AI is minimized or running in the background tray,
//! carries Nexo's full brain, voice, memory, Custom Rules, and screen/browser
//! context tools, and obeys user-configurable access boundaries.

use serde::{Deserialize, Serialize};
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};
use tauri::{AppHandle, Emitter, State};

use crate::AppState;

pub const MASCOT_KEY: &str = "mascot.prefs";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MascotPrefs {
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default = "yes")]
    pub auto_on_minimize: bool,
    #[serde(default = "yes")]
    pub always_on_top: bool,
    #[serde(default = "default_screen_access")]
    pub screen_access: String,
    #[serde(default)]
    pub camera_gaze: bool,
    #[serde(default = "yes")]
    pub proactive_tips: bool,
    #[serde(default = "yes")]
    pub fun_activities: bool,
    #[serde(default = "yes")]
    pub sound_fx: bool,
    #[serde(default = "default_side")]
    pub side: String,
}

fn yes() -> bool {
    true
}

fn default_screen_access() -> String {
    "ask".into()
}

fn default_side() -> String {
    "right".into()
}

impl Default for MascotPrefs {
    fn default() -> Self {
        Self {
            enabled: true,
            auto_on_minimize: true,
            always_on_top: true,
            screen_access: default_screen_access(),
            camera_gaze: false,
            proactive_tips: true,
            fun_activities: true,
            sound_fx: true,
            side: default_side(),
        }
    }
}

pub fn sanitize_prefs(mut p: MascotPrefs) -> MascotPrefs {
    p.screen_access = match p.screen_access.as_str() {
        "off" | "ask" | "read_only" => p.screen_access,
        _ => default_screen_access(),
    };
    p.side = match p.side.as_str() {
        "left" | "right" => p.side,
        _ => default_side(),
    };
    p
}

pub fn load_prefs(state: &AppState) -> MascotPrefs {
    state
        .memory
        .lock()
        .ok()
        .and_then(|m| m.get_value(MASCOT_KEY).ok().flatten())
        .and_then(|raw| serde_json::from_str::<MascotPrefs>(&raw).ok())
        .map(sanitize_prefs)
        .unwrap_or_default()
}

#[cfg_attr(any(target_os = "android", target_os = "ios"), allow(dead_code))]
pub fn should_auto_pop(prefs: &MascotPrefs, backgrounded: bool) -> bool {
    prefs.enabled && prefs.auto_on_minimize && backgrounded
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod desktop {
    use super::*;
    use tauri::{Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder};

    pub const LABEL: &str = "mascot";
    const MAX_PENDING_EVENTS: usize = 16;
    pub(super) static ORB_READY: AtomicBool = AtomicBool::new(false);
    pub(super) static PENDING_ORB_EVENTS: Mutex<Vec<(String, serde_json::Value)>> =
        Mutex::new(Vec::new());

    pub fn queue_or_emit(app: &AppHandle, event: &str, val: serde_json::Value) -> bool {
        if ORB_READY.load(Ordering::Acquire) {
            return false;
        }
        let mut q = PENDING_ORB_EVENTS.lock().unwrap_or_else(|e| e.into_inner());
        if ORB_READY.load(Ordering::Acquire) {
            return false;
        }
        if q.len() >= MAX_PENDING_EVENTS {
            q.remove(0);
        }
        q.push((event.to_string(), val));
        let _ = app;
        true
    }

    pub fn flush_ready(app: &AppHandle) {
        let queued = {
            let mut q = PENDING_ORB_EVENTS.lock().unwrap_or_else(|e| e.into_inner());
            ORB_READY.store(true, Ordering::Release);
            std::mem::take(&mut *q)
        };
        for (event, val) in queued {
            let _ = app.emit_to(LABEL, &event, val);
        }
    }

    pub fn mark_unready() {
        let mut q = PENDING_ORB_EVENTS.lock().unwrap_or_else(|e| e.into_inner());
        ORB_READY.store(false, Ordering::Release);
        q.clear();
    }
    // M97: the window is just big enough for the orb; it grows while the chat or a
    // speech bubble is open, keeping the orb's corner where it was.
    const WIN_W: f64 = 200.0;
    const WIN_H: f64 = 230.0;
    const WIN_W_OPEN: f64 = 380.0;
    const WIN_H_OPEN: f64 = 560.0;

    fn place_corner(win: &tauri::WebviewWindow, side: &str) {
        let Ok(Some(mon)) = win.primary_monitor() else {
            return;
        };
        let area = mon.work_area();
        let scale = win.scale_factor().unwrap_or(1.0);
        // The window is larger while the chat or a speech bubble is open.
        let size = win
            .outer_size()
            .map(|s| (s.width as i32, s.height as i32))
            .unwrap_or(((WIN_W * scale) as i32, (WIN_H * scale) as i32));
        let (x, y) = corner_position(
            (
                area.position.x,
                area.position.y,
                area.size.width as i32,
                area.size.height as i32,
            ),
            size,
            (18.0 * scale) as i32,
            side == "left",
        );
        let _ = win.set_position(PhysicalPosition::new(x, y));
    }

    fn ensure_window(app: &AppHandle, prefs: &MascotPrefs) -> tauri::Result<tauri::WebviewWindow> {
        if let Some(w) = app.get_webview_window(LABEL) {
            let _ = w.set_always_on_top(prefs.always_on_top);
            return Ok(w);
        }
        {
            let _q = PENDING_ORB_EVENTS.lock().unwrap_or_else(|e| e.into_inner());
            ORB_READY.store(false, Ordering::Release);
        }
        let w =
            WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html?mascot=1".into()))
                .title("Nexo Mascot")
                .inner_size(WIN_W, WIN_H)
                .min_inner_size(WIN_W, WIN_H)
                .decorations(false)
                .transparent(true)
                .shadow(false)
                .always_on_top(prefs.always_on_top)
                .visible_on_all_workspaces(true)
                .skip_taskbar(true)
                .resizable(false)
                .visible(false)
                .background_color(tauri::window::Color(0, 0, 0, 0))
                .build()?;
        place_corner(&w, &prefs.side);
        Ok(w)
    }

    pub fn show(app: &AppHandle) -> Result<bool, String> {
        let state = app.state::<AppState>();
        let prefs = load_prefs(&state);
        if !prefs.enabled {
            return Ok(false);
        }
        // The page says once that it is listening (`mascot_ready`), so an orb that
        // exists stays ready: only a new window has to wait for that.
        let w = ensure_window(app, &prefs).map_err(|e| e.to_string())?;
        // On screen already: leave it where the user put it.
        if !w.is_visible().unwrap_or(false) {
            place_corner(&w, &prefs.side);
        }
        w.show().map_err(|e| e.to_string())?;
        let _ = app.emit("mascot-visibility", true);
        Ok(true)
    }

    pub fn hide(app: &AppHandle) -> Result<(), String> {
        if let Some(w) = app.get_webview_window(LABEL) {
            w.hide().map_err(|e| e.to_string())?;
        }
        let _ = app.emit("mascot-visibility", false);
        Ok(())
    }

    pub fn toggle(app: &AppHandle) -> Result<bool, String> {
        let state = app.state::<AppState>();
        let prefs = load_prefs(&state);
        if let Some(w) = app.get_webview_window(LABEL) {
            if w.is_visible().unwrap_or(false) {
                w.hide().map_err(|e| e.to_string())?;
                let _ = app.emit("mascot-visibility", false);
                return Ok(false);
            }
        }
        if !prefs.enabled {
            return Ok(false);
        }
        show(app)
    }

    pub fn on_main_backgrounded(app: &AppHandle, backgrounded: bool) {
        let state = app.state::<AppState>();
        let prefs = load_prefs(&state);
        if !prefs.enabled {
            let _ = hide(app);
            return;
        }
        if should_auto_pop(&prefs, backgrounded) {
            let _ = show(app);
        } else if !backgrounded && prefs.auto_on_minimize {
            let _ = hide(app);
        }
    }

    /// Grows or shrinks the orb window. The corner the orb sits in (bottom-right,
    /// or bottom-left when docked left) stays fixed, and the window stays on screen.
    pub fn set_expanded(app: &AppHandle, expanded: bool) -> Result<(), String> {
        let Some(w) = app.get_webview_window(LABEL) else {
            return Ok(());
        };
        let state = app.state::<AppState>();
        let prefs = load_prefs(&state);
        let scale = w.scale_factor().unwrap_or(1.0);
        let (lw, lh) = if expanded {
            (WIN_W_OPEN, WIN_H_OPEN)
        } else {
            (WIN_W, WIN_H)
        };
        let (nw, nh) = ((lw * scale) as i32, (lh * scale) as i32);
        let pos = w.outer_position().map_err(|e| e.to_string())?;
        let size = w.outer_size().map_err(|e| e.to_string())?;
        if size.width as i32 == nw && size.height as i32 == nh {
            return Ok(());
        }
        let (x, y) = anchored_position(
            (pos.x, pos.y, size.width as i32, size.height as i32),
            (nw, nh),
            prefs.side == "left",
            w.current_monitor().ok().flatten().map(|m| {
                let a = m.work_area();
                (
                    a.position.x,
                    a.position.y,
                    a.size.width as i32,
                    a.size.height as i32,
                )
            }),
        );
        w.set_size(tauri::PhysicalSize::new(nw as u32, nh as u32))
            .map_err(|e| e.to_string())?;
        w.set_position(PhysicalPosition::new(x, y))
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn apply_prefs_to_window(app: &AppHandle, prefs: &MascotPrefs) {
        if !prefs.enabled {
            let _ = hide(app);
            return;
        }
        if let Some(w) = app.get_webview_window(LABEL) {
            let _ = w.set_always_on_top(prefs.always_on_top);
            place_corner(&w, &prefs.side);
        }
    }
}

/// New top-left for a resized window whose bottom corner on the orb's side stays put,
/// clamped to the monitor's work area. Rects are (x, y, w, h) in physical pixels.
#[cfg_attr(any(target_os = "android", target_os = "ios"), allow(dead_code))]
pub fn anchored_position(
    old: (i32, i32, i32, i32),
    new_size: (i32, i32),
    left: bool,
    work: Option<(i32, i32, i32, i32)>,
) -> (i32, i32) {
    let (ox, oy, ow, oh) = old;
    let (nw, nh) = new_size;
    let mut x = if left { ox } else { ox + ow - nw };
    let mut y = oy + oh - nh;
    if let Some((wx, wy, ww, wh)) = work {
        x = x.clamp(wx, (wx + ww - nw).max(wx));
        y = y.clamp(wy, (wy + wh - nh).max(wy));
    }
    (x, y)
}

/// The bottom corner of the screen's free area for a window of `size`, `pad` from its edges.
#[cfg_attr(any(target_os = "android", target_os = "ios"), allow(dead_code))]
pub fn corner_position(
    work: (i32, i32, i32, i32),
    size: (i32, i32),
    pad: i32,
    left: bool,
) -> (i32, i32) {
    let (wx, wy, ww, wh) = work;
    let (w, h) = size;
    let x = if left { wx + pad } else { wx + ww - w - pad };
    (x.max(wx), (wy + wh - h - pad).max(wy))
}

#[tauri::command]
pub fn mascot_set_expanded(app: AppHandle, expanded: bool) -> Result<(), String> {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        desktop::set_expanded(&app, expanded)
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = (app, expanded);
        Ok(())
    }
}

/// "Hey Nexo" was heard: bring up the orb, which answers. Returns the window that
/// should answer (the main window only when the orb is turned off).
pub fn show_for_wake(app: &AppHandle) -> &'static str {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        match desktop::show(app) {
            Ok(true) => desktop::LABEL,
            _ => "main",
        }
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = app;
        "main"
    }
}

/// Show the orb (or fall back to `"main"` if the orb is disabled / mobile) and emit `event`
/// reliably — queuing until `mascot_ready` runs if the orb webview was just spawned.
pub fn emit_to_orb<P: serde::Serialize + Clone>(app: &AppHandle, event: &str, payload: P) {
    let target = show_for_wake(app);
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    if target == desktop::LABEL {
        if let Ok(val) = serde_json::to_value(&payload) {
            if !desktop::queue_or_emit(app, event, val.clone()) {
                let _ = app.emit_to(target, event, val);
            }
            return;
        }
    }
    let _ = app.emit_to(target, event, payload);
}

#[tauri::command]
pub fn mascot_ready(app: AppHandle) {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    desktop::flush_ready(&app);
    #[cfg(any(target_os = "android", target_os = "ios"))]
    let _ = app;
}

#[cfg_attr(any(target_os = "android", target_os = "ios"), allow(dead_code))]
pub fn mark_orb_unready() {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    desktop::mark_unready();
}

#[cfg_attr(any(target_os = "android", target_os = "ios"), allow(dead_code))]
pub fn on_main_backgrounded(app: &AppHandle, backgrounded: bool) {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    desktop::on_main_backgrounded(app, backgrounded);
    #[cfg(any(target_os = "android", target_os = "ios"))]
    let _ = (app, backgrounded);
}

#[tauri::command]
pub fn mascot_prefs_get(state: State<'_, AppState>) -> MascotPrefs {
    load_prefs(&state)
}

#[tauri::command]
pub fn mascot_prefs_set(
    app: AppHandle,
    state: State<'_, AppState>,
    prefs: MascotPrefs,
) -> Result<MascotPrefs, String> {
    let clean = sanitize_prefs(prefs);
    let json = serde_json::to_string(&clean).map_err(|e| e.to_string())?;
    {
        let mut m = state.memory.lock().map_err(|e| e.to_string())?;
        m.put(MASCOT_KEY, &json).map_err(|e| e.to_string())?;
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    desktop::apply_prefs_to_window(&app, &clean);
    let _ = app.emit("mascot-prefs-changed", &clean);
    Ok(clean)
}

#[tauri::command]
pub fn mascot_toggle(app: AppHandle) -> Result<bool, String> {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        desktop::toggle(&app)
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = app;
        Ok(false)
    }
}

#[tauri::command]
pub fn mascot_show(app: AppHandle) -> Result<bool, String> {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        desktop::show(&app)
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = app;
        Ok(false)
    }
}

#[tauri::command]
pub fn mascot_hide(app: AppHandle) -> Result<(), String> {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        desktop::hide(&app)
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = app;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mascot_prefs_default_and_sanitize() {
        let def = MascotPrefs::default();
        assert!(def.enabled);
        assert!(def.auto_on_minimize);
        assert_eq!(def.screen_access, "ask");
        assert!(!def.camera_gaze);
        assert_eq!(def.side, "right");

        let dirty = MascotPrefs {
            screen_access: "invalid".into(),
            side: "center".into(),
            ..def.clone()
        };
        let clean = sanitize_prefs(dirty);
        assert_eq!(clean.screen_access, "ask");
        assert_eq!(clean.side, "right");
    }

    #[test]
    fn the_orb_sits_in_the_corner_at_any_size() {
        let work = (0, 25, 1440, 850);
        assert_eq!(
            corner_position(work, (200, 230), 18, false),
            (1440 - 200 - 18, 25 + 850 - 230 - 18)
        );
        // Open chat: still completely on screen.
        let (x, y) = corner_position(work, (380, 560), 18, false);
        assert!(x + 380 <= 1440 && y + 560 <= 875);
        assert_eq!(corner_position(work, (380, 560), 18, true).0, 18);
        // A screen smaller than the window: never above or left of it.
        assert_eq!(
            corner_position((0, 0, 300, 300), (380, 560), 18, false),
            (0, 0)
        );
    }

    #[test]
    fn resize_keeps_the_orb_corner_and_stays_on_screen() {
        // bottom-right anchored: growing moves the top-left up and left
        assert_eq!(
            anchored_position((1000, 700, 200, 230), (380, 560), false, None),
            (820, 370)
        );
        // bottom-left anchored keeps x
        assert_eq!(
            anchored_position((20, 700, 200, 230), (380, 560), true, None),
            (20, 370)
        );
        // clamped into the work area
        assert_eq!(
            anchored_position(
                (0, 100, 200, 230),
                (380, 560),
                false,
                Some((0, 25, 1440, 875))
            ),
            (0, 25)
        );
        // shrinking back returns to the original corner
        assert_eq!(
            anchored_position((820, 370, 380, 560), (200, 230), false, None),
            (1000, 700)
        );
    }

    #[test]
    fn should_auto_pop_respects_enabled_and_auto_on_minimize() {
        let mut p = MascotPrefs::default();
        assert!(should_auto_pop(&p, true));
        assert!(!should_auto_pop(&p, false));
        p.auto_on_minimize = false;
        assert!(!should_auto_pop(&p, true));
        p.auto_on_minimize = true;
        p.enabled = false;
        assert!(!should_auto_pop(&p, true));
    }
}
