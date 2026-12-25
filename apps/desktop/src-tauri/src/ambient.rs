//! Ambient Assistant (M14, first step): a small floating Core window
//! that stays above other apps. A shortcut of the user's choice (⌘⇧Space, or
//! Ctrl+Shift+Space elsewhere, unless changed) shows or hides it from anywhere;
//! Escape or its close button hides it again. A second shortcut (M119) starts talking with Nexo
//! from any app, or stops it.

use serde::Serialize;
use tauri::State;

use crate::AppState;

pub const DEFAULT_SHORTCUT: &str = "CmdOrCtrl+Shift+Space";
const DEFAULT_TALK: &str = "Alt+Shift+Space";

/// What a shortcut is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Use {
    #[default]
    Window,
    Talk,
}

impl Use {
    fn key(self) -> &'static str {
        match self {
            Use::Window => "ambient.shortcut",
            Use::Talk => "talk.shortcut",
        }
    }
    fn usual(self) -> &'static str {
        match self {
            Use::Window => DEFAULT_SHORTCUT,
            Use::Talk => DEFAULT_TALK,
        }
    }
}

/// The shortcut the user chose, else the usual one.
pub fn chosen(state: &AppState, what: Use) -> String {
    state
        .memory
        .lock()
        .ok()
        .and_then(|m| m.get_value(what.key()).ok().flatten())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| what.usual().into())
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutView {
    pub shortcut: String,
    pub is_default: bool,
    /// False when another app owns it.
    pub works: bool,
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod desktop {
    use std::sync::Mutex;
    use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
    use tauri_plugin_global_shortcut::{
        Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState,
    };

    pub const LABEL: &str = "ambient";

    use super::Use;

    /// The shortcuts registered now, if the system gave them to us: window, talk.
    static ACTIVE: Mutex<[Option<Shortcut>; 2]> = Mutex::new([None, None]);

    fn escape() -> Shortcut {
        Shortcut::new(None, Code::Escape)
    }

    /// A combination with at least one modifier (a bare letter would be taken from every app).
    pub fn parse(text: &str) -> Result<Shortcut, String> {
        let sc: Shortcut = text
            .trim()
            .parse()
            .map_err(|_| "Use a combination like CmdOrCtrl+Shift+Space.".to_string())?;
        if sc.mods.is_empty() || sc.mods == Modifiers::SHIFT {
            return Err("Add Ctrl, Alt or ⌘ to the shortcut.".into());
        }
        Ok(sc)
    }

    /// The global-shortcut plugin: the ambient window, and Escape while Nexo works in an app.
    pub fn plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
        tauri_plugin_global_shortcut::Builder::new()
            .with_handler(|app, sc, event| {
                if event.state() != ShortcutState::Pressed {
                    return;
                }
                if sc == &escape() {
                    crate::hands::escape(app);
                    return;
                }
                let active = ACTIVE.lock().map(|a| *a).unwrap_or_default();
                if active[Use::Window as usize].as_ref() == Some(sc) {
                    let _ = toggle(app);
                } else if active[Use::Talk as usize].as_ref() == Some(sc) {
                    crate::mascot::emit_to_orb(app, "nexo-talk", ());
                }
            })
            .build()
    }

    /// Listens for Escape everywhere (only while Nexo works), or stops doing so.
    pub fn escape_key(app: &AppHandle, on: bool) {
        let gs = app.global_shortcut();
        let _ = if on {
            gs.register(escape())
        } else {
            gs.unregister(escape())
        };
    }

    fn build(app: &AppHandle) -> tauri::Result<tauri::WebviewWindow> {
        WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html?ambient=1".into()))
            .title("Nexonic AI · Ambient")
            .inner_size(380.0, 540.0)
            .min_inner_size(320.0, 420.0)
            .decorations(false)
            .always_on_top(true)
            .visible_on_all_workspaces(true)
            .skip_taskbar(true)
            .resizable(true)
            .visible(false)
            .background_color(tauri::window::Color(11, 15, 20, 255))
            .build()
    }

    /// Shows the window (creating it the first time) or hides it when it is up.
    pub fn toggle(app: &AppHandle) -> tauri::Result<bool> {
        let win = match app.get_webview_window(LABEL) {
            Some(w) => w,
            None => build(app)?,
        };
        if win.is_visible()? && win.is_focused()? {
            win.hide()?;
            Ok(false)
        } else {
            win.show()?;
            win.set_focus()?;
            Ok(true)
        }
    }

    pub fn hide(app: &AppHandle) -> Result<(), String> {
        if let Some(w) = app.get_webview_window(LABEL) {
            w.hide().map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn open_main(app: &AppHandle) -> Result<(), String> {
        if let Some(w) = app.get_webview_window(LABEL) {
            let _ = w.hide();
        }
        let main = app
            .get_webview_window("main")
            .ok_or("the main window is closed")?;
        main.unminimize().map_err(|e| e.to_string())?;
        main.show().map_err(|e| e.to_string())?;
        main.set_focus().map_err(|e| e.to_string())
    }

    pub fn works(what: Use) -> bool {
        ACTIVE.lock().is_ok_and(|a| a[what as usize].is_some())
    }

    /// Makes `text` the shortcut. The old one stays when the new one cannot be had.
    pub fn set(app: &AppHandle, what: Use, text: &str) -> Result<(), String> {
        let new = parse(text)?;
        let gs = app.global_shortcut();
        let mut active = ACTIVE.lock().map_err(|e| e.to_string())?;
        if active[what as usize] == Some(new) {
            return Ok(());
        }
        if active.contains(&Some(new)) {
            return Err("Nexo already uses that shortcut for something else.".into());
        }
        gs.register(new)
            .map_err(|_| "Another app already uses that shortcut. Try a different one.")?;
        if let Some(old) = active[what as usize].replace(new) {
            let _ = gs.unregister(old);
        }
        Ok(())
    }

    /// Registers the shortcuts at start; a clash is reported on the Ambient page.
    pub fn register(app: &AppHandle) {
        for what in [Use::Window, Use::Talk] {
            let chosen = super::chosen(&app.state::<crate::AppState>(), what);
            if let Err(e) = set(app, what, &chosen) {
                eprintln!("shortcut {chosen} not registered: {e}");
            }
        }
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub use desktop::{escape_key, plugin, register, toggle};

#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn escape_key(_: &tauri::AppHandle, _: bool) {}

/// Shows or hides the ambient window; returns whether it is now showing.
#[tauri::command]
pub fn ambient_toggle(app: tauri::AppHandle) -> Result<bool, String> {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        desktop::toggle(&app).map_err(|e| e.to_string())
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = app;
        Ok(false)
    }
}

#[tauri::command]
pub fn ambient_hide(app: tauri::AppHandle) -> Result<(), String> {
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

/// Brings the main Nexonic AI window forward (from the ambient window).
#[tauri::command]
pub fn ambient_open_main(app: tauri::AppHandle) -> Result<(), String> {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        desktop::open_main(&app)
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = app;
        Ok(())
    }
}

fn view(state: &AppState, what: Use) -> ShortcutView {
    let shortcut = chosen(state, what);
    ShortcutView {
        is_default: shortcut == what.usual(),
        shortcut,
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        works: desktop::works(what),
        #[cfg(any(target_os = "android", target_os = "ios"))]
        works: false,
    }
}

/// The global shortcut and whether the system gave it to us (another app may own it).
#[tauri::command]
pub fn ambient_shortcut(state: State<'_, AppState>, what: Option<Use>) -> ShortcutView {
    view(&state, what.unwrap_or_default())
}

/// Changes the global shortcut; empty text goes back to the usual one.
#[tauri::command]
pub fn ambient_shortcut_set(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    shortcut: String,
    what: Option<Use>,
) -> Result<ShortcutView, String> {
    let what = what.unwrap_or_default();
    let text = Some(shortcut.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or(what.usual());
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    desktop::set(&app, what, text)?;
    #[cfg(any(target_os = "android", target_os = "ios"))]
    let _ = app;
    {
        let mut m = state.memory.lock().map_err(|e| e.to_string())?;
        m.put(what.key(), text).map_err(|e| e.to_string())?;
    }
    Ok(view(&state, what))
}

#[cfg(test)]
mod tests {
    use super::desktop::parse;
    use super::*;

    #[test]
    fn shortcuts_need_a_real_modifier() {
        assert!(parse(DEFAULT_SHORTCUT).is_ok() && parse(DEFAULT_TALK).is_ok());
        assert!(parse("Alt+Space").is_ok() && parse("CmdOrCtrl+Alt+N").is_ok());
        assert!(parse("Space").is_err() && parse("Shift+A").is_err());
        assert!(parse("").is_err() && parse("Ctrl+Nonsense").is_err());
    }
}
