//! M41: Workspace and Sharee personalization.
//!
//! Stores the user's preferred name (how Sharee addresses them), custom
//! workspace title, colour palette preset (`classic`, `aurora`, `cobalt`, `violet`),
//! and default mode in encrypted SQLite (`personalization`). Preferred name is
//! subtly added to system instructions; everything stays strictly on this Mac.

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};

use crate::learn::{load_kv, store_kv};
use crate::AppState;

pub const PERSONALIZATION_KEY: &str = "personalization";
pub const DEFAULT_WORKSPACE_TITLE: &str = "My Intelligence Environment";
/// The assistant's name until the user picks their own.
pub const DEFAULT_ASSISTANT_NAME: &str = "Sharee";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Personalization {
    pub user_name: String,
    /// What the user calls their assistant (default "Sharee"). The assistant
    /// uses it as its own name; the internal agent id stays "Sharee".
    pub assistant_name: String,
    pub workspace_title: String,
    pub accent: String,
    pub default_mode: String,
}

impl Default for Personalization {
    fn default() -> Self {
        Self {
            user_name: String::new(),
            assistant_name: DEFAULT_ASSISTANT_NAME.into(),
            workspace_title: DEFAULT_WORKSPACE_TITLE.into(),
            accent: "classic".into(),
            default_mode: "world".into(),
        }
    }
}

fn clean_inline(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn is_valid_accent(raw: &str) -> bool {
    matches!(raw, "classic" | "cyan" | "aurora" | "cobalt" | "violet")
}

pub fn is_valid_mode(raw: &str) -> bool {
    matches!(
        raw,
        "world" | "collaborate" | "analyze" | "create" | "automate"
    )
}

/// Validates and normalizes user personalization settings before persistence.
pub fn validate(input: Personalization) -> Result<Personalization, String> {
    let user_name = clean_inline(&input.user_name);
    if user_name.chars().count() > 40 {
        return Err("Preferred name should be 40 characters or fewer.".into());
    }
    let raw_ai = clean_inline(&input.assistant_name);
    if raw_ai.chars().count() > 24 {
        return Err("Assistant name should be 24 characters or fewer.".into());
    }
    if !raw_ai
        .chars()
        .all(|c| c.is_alphanumeric() || c == ' ' || c == '-' || c == '\'' || c == '.')
    {
        return Err(
            "Assistant name can use letters, numbers, spaces, hyphens, apostrophes and dots."
                .into(),
        );
    }
    let assistant_name = if raw_ai.is_empty() {
        DEFAULT_ASSISTANT_NAME.into()
    } else {
        raw_ai
    };
    let raw_title = clean_inline(&input.workspace_title);
    if raw_title.chars().count() > 48 {
        return Err("Workspace title should be 48 characters or fewer.".into());
    }
    let workspace_title = if raw_title.is_empty() {
        DEFAULT_WORKSPACE_TITLE.into()
    } else {
        raw_title
    };
    let accent = input.accent.trim().to_ascii_lowercase();
    if !is_valid_accent(&accent) {
        return Err("Unknown colour palette.".into());
    }
    let default_mode = input.default_mode.trim().to_ascii_lowercase();
    if !is_valid_mode(&default_mode) {
        return Err("Unknown default workspace mode.".into());
    }
    Ok(Personalization {
        user_name,
        assistant_name,
        workspace_title,
        accent,
        default_mode,
    })
}

/// Subtle prompt instruction so Core addresses the user cleanly by name.
pub fn prompt_section_for(p: &Personalization) -> Option<String> {
    let name = clean_inline(&p.user_name);
    (!name.is_empty()).then(|| {
        format!(
            "\n\nThe user prefers to be addressed as \"{}\".",
            name.replace('"', "'")
        )
    })
}

/// The assistant's chosen name (validated on save), or the default.
pub fn assistant_name(state: &AppState) -> String {
    let p: Personalization = state
        .memory
        .lock()
        .ok()
        .map(|m| load_kv(&m, PERSONALIZATION_KEY))
        .unwrap_or_default();
    let n = clean_inline(&p.assistant_name);
    if n.is_empty() {
        DEFAULT_ASSISTANT_NAME.into()
    } else {
        n
    }
}

/// Reads the preferred-name instruction from encrypted storage.
pub fn prompt_section(state: &AppState) -> Option<String> {
    let p: Personalization = state
        .memory
        .lock()
        .ok()
        .map(|m| load_kv(&m, PERSONALIZATION_KEY))
        .unwrap_or_default();
    prompt_section_for(&p)
}

#[tauri::command]
/// Returns the saved workspace and profile personalization settings.
pub fn personalization_get(state: State<'_, AppState>) -> Personalization {
    state
        .memory
        .lock()
        .map(|m| load_kv(&m, PERSONALIZATION_KEY))
        .unwrap_or_default()
}

#[tauri::command]
/// Validates and persists workspace and profile personalization settings.
pub fn personalization_save(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: Personalization,
) -> Result<Personalization, String> {
    let clean = validate(settings)?;
    {
        let mut m = state.memory.lock().map_err(|e| e.to_string())?;
        store_kv(&mut m, PERSONALIZATION_KEY, &clean)?;
    }
    let _ = app.emit("personalization-changed", &clean);
    Ok(clean)
}

#[tauri::command]
/// Restores personalization settings back to workspace defaults.
pub fn personalization_reset(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Personalization, String> {
    let clean = Personalization::default();
    {
        let mut m = state.memory.lock().map_err(|e| e.to_string())?;
        store_kv(&mut m, PERSONALIZATION_KEY, &clean)?;
    }
    let _ = app.emit("personalization-changed", &clean);
    Ok(clean)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_sanitization_work() {
        let out = validate(Personalization {
            assistant_name: String::new(),
            user_name: "   Shahrukh   Khalid ".into(),
            workspace_title: "   ".into(),
            accent: "AURORA".into(),
            default_mode: "collaborate".into(),
        })
        .unwrap();
        assert_eq!(out.user_name, "Shahrukh Khalid");
        assert_eq!(out.workspace_title, DEFAULT_WORKSPACE_TITLE);
        assert_eq!(out.accent, "aurora");
        assert_eq!(out.default_mode, "collaborate");
    }

    #[test]
    fn invalid_accent_mode_or_length_is_rejected() {
        assert!(validate(Personalization {
            accent: "neon".into(),
            ..Personalization::default()
        })
        .is_err());
        assert!(validate(Personalization {
            default_mode: "arcade".into(),
            ..Personalization::default()
        })
        .is_err());
        assert!(validate(Personalization {
            user_name: "a".repeat(41),
            ..Personalization::default()
        })
        .is_err());
    }

    #[test]
    fn prompt_section_tracks_preferred_name() {
        assert!(prompt_section_for(&Personalization::default()).is_none());
        let note = prompt_section_for(&Personalization {
            user_name: "Shah".into(),
            ..Personalization::default()
        })
        .unwrap();
        assert!(note.contains("\"Shah\""));
    }

    #[test]
    fn persistence_roundtrip_works_in_memory() {
        let state = AppState::in_memory_for_tests().unwrap();
        let clean = validate(Personalization {
            user_name: "Amina".into(),
            assistant_name: "Nova".into(),
            workspace_title: "Amina's Lab".into(),
            accent: "cobalt".into(),
            default_mode: "analyze".into(),
        })
        .unwrap();
        {
            let mut m = state.memory.lock().unwrap();
            store_kv(&mut m, PERSONALIZATION_KEY, &clean).unwrap();
        }
        assert!(prompt_section(&state).unwrap().contains("\"Amina\""));
        assert_eq!(assistant_name(&state), "Nova");
    }

    #[test]
    fn assistant_name_defaults_validates_and_trims() {
        let base = Personalization::default();
        assert_eq!(base.assistant_name, DEFAULT_ASSISTANT_NAME);
        let blank = validate(Personalization {
            assistant_name: "   ".into(),
            ..base.clone()
        })
        .unwrap();
        assert_eq!(blank.assistant_name, "Sharee");
        let named = validate(Personalization {
            assistant_name: "  Jarvis  ".into(),
            ..base.clone()
        })
        .unwrap();
        assert_eq!(named.assistant_name, "Jarvis");
        assert!(validate(Personalization {
            assistant_name: "x".repeat(25),
            ..base.clone()
        })
        .is_err());
        assert!(validate(Personalization {
            assistant_name: "Bad<script>".into(),
            ..base.clone()
        })
        .is_err());
        // Older saved settings without the field still load with the default.
        let old: Personalization = serde_json::from_str(
            r#"{"userName":"Ali","workspaceTitle":"Lab","accent":"classic","defaultMode":"world"}"#,
        )
        .unwrap();
        assert_eq!(old.assistant_name, "Sharee");
    }
}
