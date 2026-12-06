//! Ambient Assistant (M14, first step): a small floating Core window
//! that stays above other apps. ⌘⇧Space (Ctrl+Shift+Space elsewhere) shows
//! or hides it from anywhere; Escape or its close button hides it again.

#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod desktop {
    use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
    use tauri_plugin_global_shortcut::{Code, Modifiers, Shortcut, ShortcutState};

    pub const LABEL: &str = "ambient";

    /// The shortcut that calls the ambient window.
    pub fn shortcut() -> Shortcut {
        #[cfg(target_os = "macos")]
        let mods = Modifiers::SUPER | Modifiers::SHIFT;
        #[cfg(not(target_os = "macos"))]
        let mods = Modifiers::CONTROL | Modifiers::SHIFT;
        Shortcut::new(Some(mods), Code::Space)
    }

    /// The global-shortcut plugin, wired to show or hide the ambient window.
    pub fn plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
        tauri_plugin_global_shortcut::Builder::new()
            .with_handler(|app, sc, event| {
                if sc == &shortcut() && event.state() == ShortcutState::Pressed {
                    let _ = toggle(app);
                }
            })
            .build()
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

    pub fn shortcut_ok(app: &AppHandle) -> bool {
        use tauri_plugin_global_shortcut::GlobalShortcutExt;
        app.global_shortcut().is_registered(shortcut())
    }

    /// Registers the shortcut at start; a clash is reported on the Ambient page.
    pub fn register(app: &AppHandle) {
        use tauri_plugin_global_shortcut::GlobalShortcutExt;
        if let Err(e) = app.global_shortcut().register(shortcut()) {
            eprintln!("ambient shortcut not registered: {e}");
        }
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub use desktop::{plugin, register, toggle};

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

/// Whether the global shortcut could be registered (another app may own it).
#[tauri::command]
pub fn ambient_shortcut_ok(app: tauri::AppHandle) -> bool {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        desktop::shortcut_ok(&app)
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = app;
        false
    }
}
