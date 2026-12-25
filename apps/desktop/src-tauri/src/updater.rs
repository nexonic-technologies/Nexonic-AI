//! Signed in-app updates on macOS, Windows and Linux (tauri-plugin-updater).
//!
//! The app reads `latest.json` from the newest GitHub release, verifies the
//! download against the public key in `tauri.conf.json` (only builds signed
//! with the owner's private key are accepted), installs it and restarts.
//! Nothing is downloaded until the user chooses "Update now".

use serde::Serialize;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use std::sync::Mutex;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use tauri::{Emitter, Manager};
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use tauri_plugin_updater::UpdaterExt;

/// The update found by the last check, kept until the user installs it.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[derive(Default)]
pub struct Pending(pub Mutex<Option<tauri_plugin_updater::Update>>);

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateOffer {
    pub version: String,
    pub current: String,
    pub notes: Option<String>,
    pub date: Option<String>,
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Progress {
    downloaded: u64,
    total: Option<u64>,
}

/// Release notes as shown in the prompt: trimmed, at most `max` characters.
#[cfg(any(test, not(any(target_os = "android", target_os = "ios"))))]
pub fn short_notes(body: Option<&str>, max: usize) -> Option<String> {
    let text = body?.trim();
    if text.is_empty() {
        return None;
    }
    if text.chars().count() <= max {
        return Some(text.to_string());
    }
    let cut: String = text.chars().take(max).collect();
    Some(format!("{}…", cut.trim_end()))
}

/// Checks the newest signed release. `None` means this is the latest version.
#[tauri::command]
pub async fn update_offer(app: tauri::AppHandle) -> Result<Option<UpdateOffer>, String> {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let updater = app.updater().map_err(|e| e.to_string())?;
        let found = updater
            .check()
            .await
            .map_err(|e| format!("Could not check for updates: {e}"))?;
        let Some(update) = found else {
            return Ok(None);
        };
        let offer = UpdateOffer {
            version: update.version.clone(),
            current: update.current_version.clone(),
            notes: short_notes(update.body.as_deref(), 600),
            date: update.date.map(|d| d.to_string()),
        };
        *app.state::<Pending>()
            .0
            .lock()
            .map_err(|_| "update state is unavailable")? = Some(update);
        Ok(Some(offer))
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = app;
        Ok(None)
    }
}

/// Downloads, verifies and installs the update found by `update_offer`,
/// reporting progress as `update-progress` events, then restarts the app.
#[tauri::command]
pub async fn update_install(app: tauri::AppHandle) -> Result<(), String> {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let update = app
            .state::<Pending>()
            .0
            .lock()
            .map_err(|_| "update state is unavailable")?
            // Kept until it is installed, so a dropped connection can be tried again.
            .clone()
            .ok_or("No update is waiting. Check for updates first.")?;
        let events = app.clone();
        let mut downloaded = 0u64;
        update
            .download_and_install(
                move |chunk, total| {
                    downloaded += chunk as u64;
                    let _ = events.emit("update-progress", Progress { downloaded, total });
                },
                || {},
            )
            .await
            .map_err(|e| format!("The update could not be installed: {e}"))?;
        app.restart();
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = app;
        Err(
            "In-app updates apply to desktop builds; install newer Android releases via APK."
                .into(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_are_trimmed_and_capped() {
        assert_eq!(short_notes(None, 10), None);
        assert_eq!(short_notes(Some("   "), 10), None);
        assert_eq!(
            short_notes(Some(" New orb "), 10).as_deref(),
            Some("New orb")
        );
        assert_eq!(
            short_notes(Some("abcdefghijkl"), 5).as_deref(),
            Some("abcde…")
        );
    }
}
