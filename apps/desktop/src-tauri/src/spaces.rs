//! Scoped & Resettable Project Memory Spaces + Editable Proactive Stream Notes (M71).
//!
//! Keeps core Nexo memory (`Private(Nexo)`, `Collective`, `learned`) completely
//! separate from per-project memory spaces so any project space can be activated,
//! inspected, or reset/deleted cleanly without touching core Nexo memory.
//! Background read-only observations (`triggers.rs`, `proactive.rs`) feed the
//! editable Proactive Stream (`memory.stream`).

use std::sync::atomic::{AtomicU64, Ordering};

use nexonic_memory_engine::persist::PersistentMemory;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};

use crate::{now_secs, AppState};

pub const SPACES_KEY: &str = "memory.spaces";
pub const ACTIVE_SPACE_KEY: &str = "memory.active_space";
pub const STREAM_KEY: &str = "memory.stream";

const MAX_SPACES: usize = 16;
const MAX_NOTES_PER_SPACE: usize = 50;
const MAX_STREAM_NOTES: usize = 30;

static NEXT_SPACE_SEQ: AtomicU64 = AtomicU64::new(1);

fn make_id(prefix: &str) -> String {
    let seq = NEXT_SPACE_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{}-{seq}", now_secs())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SpaceNote {
    pub id: String,
    pub at: u64,
    pub text: String,
    #[serde(default)]
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSpace {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub notes: Vec<SpaceNote>,
    pub updated_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StreamObservation {
    pub id: String,
    pub at: u64,
    pub title: String,
    pub note: String,
    /// `"folder_watch"` | `"web_diff"` | `"proactive"` | `"manual"`
    pub source: String,
    #[serde(default)]
    pub edited: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpacesState {
    pub spaces: Vec<ProjectSpace>,
    pub active_space_id: Option<String>,
    pub stream: Vec<StreamObservation>,
}

pub fn load_spaces(mem: &PersistentMemory) -> Vec<ProjectSpace> {
    mem.get_value(SPACES_KEY)
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str::<Vec<ProjectSpace>>(&s).ok())
        .unwrap_or_default()
}

pub fn save_spaces(mem: &mut PersistentMemory, list: &[ProjectSpace]) -> Result<(), String> {
    let json = serde_json::to_string(list).map_err(|e| e.to_string())?;
    mem.put(SPACES_KEY, &json).map_err(|e| e.to_string())
}

pub fn load_active_space_id(mem: &PersistentMemory) -> Option<String> {
    mem.get_value(ACTIVE_SPACE_KEY)
        .ok()
        .flatten()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub fn save_active_space_id(mem: &mut PersistentMemory, id: Option<&str>) -> Result<(), String> {
    mem.put(ACTIVE_SPACE_KEY, id.unwrap_or(""))
        .map_err(|e| e.to_string())
}

pub fn load_stream(mem: &PersistentMemory) -> Vec<StreamObservation> {
    mem.get_value(STREAM_KEY)
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str::<Vec<StreamObservation>>(&s).ok())
        .unwrap_or_default()
}

pub fn save_stream(mem: &mut PersistentMemory, list: &[StreamObservation]) -> Result<(), String> {
    let json = serde_json::to_string(list).map_err(|e| e.to_string())?;
    mem.put(STREAM_KEY, &json).map_err(|e| e.to_string())
}

pub fn add_stream_observation_in_mem(
    mem: &mut PersistentMemory,
    title: &str,
    note: &str,
    source: &str,
) -> Option<StreamObservation> {
    let clean_note: String = note
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(280)
        .collect();
    if clean_note.is_empty() {
        return None;
    }
    let clean_title: String = title
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(72)
        .collect();
    let item = StreamObservation {
        id: make_id("obs"),
        at: now_secs(),
        title: if clean_title.is_empty() {
            "Background observation".into()
        } else {
            clean_title
        },
        note: clean_note,
        source: source.trim().chars().take(24).collect(),
        edited: false,
    };
    let mut list = load_stream(mem);
    list.push(item.clone());
    if list.len() > MAX_STREAM_NOTES {
        let drop_n = list.len() - MAX_STREAM_NOTES;
        list.drain(..drop_n);
    }
    if save_stream(mem, &list).is_err() {
        return None;
    }
    Some(item)
}

pub fn add_note_to_active_space_in_mem(
    mem: &mut PersistentMemory,
    text: &str,
    source: &str,
) -> bool {
    let Some(active_id) = load_active_space_id(mem) else {
        return false;
    };
    let clean: String = text.trim().chars().take(420).collect();
    if clean.is_empty() {
        return false;
    }
    let mut list = load_spaces(mem);
    let Some(sp) = list.iter_mut().find(|s| s.id == active_id) else {
        return false;
    };
    sp.notes.push(SpaceNote {
        id: make_id("sn"),
        at: now_secs(),
        text: clean,
        source: source.trim().chars().take(32).collect(),
    });
    if sp.notes.len() > MAX_NOTES_PER_SPACE {
        let drop_n = sp.notes.len() - MAX_NOTES_PER_SPACE;
        sp.notes.drain(..drop_n);
    }
    sp.updated_at = now_secs();
    save_spaces(mem, &list).is_ok()
}

pub fn spaces_prompt_section(mem: &PersistentMemory) -> Option<String> {
    let mut sections = Vec::new();
    if let Some(active_id) = load_active_space_id(mem) {
        let spaces = load_spaces(mem);
        if let Some(sp) = spaces.iter().find(|s| s.id == active_id) {
            let mut body = format!("Active project memory space — {}:", sp.name);
            if !sp.description.is_empty() {
                body.push_str(&format!("\nFocus: {}", sp.description));
            }
            if sp.notes.is_empty() {
                body.push_str("\n- (No notes saved in this project space yet.)");
            } else {
                for n in sp.notes.iter().rev().take(6) {
                    body.push_str(&format!("\n- {}", n.text));
                }
            }
            sections.push(body);
        }
    }
    let stream = load_stream(mem);
    if !stream.is_empty() {
        let mut st =
            String::from("Recent proactive stream observations (read-only background scans):");
        for o in stream.iter().rev().take(4) {
            st.push_str(&format!("\n- [{}] {}: {}", o.source, o.title, o.note));
        }
        sections.push(st);
    }
    if sections.is_empty() {
        None
    } else {
        Some(format!("\n\n{}", sections.join("\n\n")))
    }
}

pub(crate) fn spaces_prompt(state: &AppState) -> Option<String> {
    let mem = state.memory.lock().ok()?;
    spaces_prompt_section(&mem)
}

fn snapshot(state: &AppState) -> SpacesState {
    state
        .memory
        .lock()
        .map(|m| SpacesState {
            spaces: load_spaces(&m),
            active_space_id: load_active_space_id(&m),
            stream: load_stream(&m),
        })
        .unwrap_or(SpacesState {
            spaces: Vec::new(),
            active_space_id: None,
            stream: Vec::new(),
        })
}

#[tauri::command]
pub fn spaces_state(state: State<'_, AppState>) -> SpacesState {
    snapshot(&state)
}

#[tauri::command]
pub fn spaces_create(
    app: AppHandle,
    state: State<'_, AppState>,
    name: String,
    description: String,
) -> Result<SpacesState, String> {
    let clean_name: String = name
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(64)
        .collect();
    if clean_name.chars().count() < 2 {
        return Err("Project space name must be at least 2 characters.".into());
    }
    let clean_desc: String = description.trim().chars().take(180).collect();
    {
        let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
        let mut list = load_spaces(&mem);
        if list.len() >= MAX_SPACES {
            return Err(format!("Maximum {MAX_SPACES} project spaces allowed."));
        }
        let id = make_id("sp");
        list.push(ProjectSpace {
            id: id.clone(),
            name: clean_name,
            description: clean_desc,
            notes: Vec::new(),
            updated_at: now_secs(),
        });
        save_spaces(&mut mem, &list)?;
        save_active_space_id(&mut mem, Some(&id))?;
    }
    let snap = snapshot(&state);
    let _ = app.emit("spaces-changed", &snap);
    Ok(snap)
}

#[tauri::command]
pub fn spaces_select(
    app: AppHandle,
    state: State<'_, AppState>,
    id: Option<String>,
) -> Result<SpacesState, String> {
    {
        let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
        if let Some(ref target) = id {
            let exists = load_spaces(&mem).iter().any(|s| &s.id == target);
            if !exists {
                return Err("Project space not found.".into());
            }
            save_active_space_id(&mut mem, Some(target))?;
        } else {
            save_active_space_id(&mut mem, None)?;
        }
    }
    let snap = snapshot(&state);
    let _ = app.emit("spaces-changed", &snap);
    Ok(snap)
}

#[tauri::command]
pub fn spaces_add_note(
    app: AppHandle,
    state: State<'_, AppState>,
    space_id: String,
    text: String,
    source: Option<String>,
) -> Result<SpacesState, String> {
    let clean: String = text.trim().chars().take(420).collect();
    if clean.is_empty() {
        return Err("Project note cannot be empty.".into());
    }
    {
        let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
        let mut list = load_spaces(&mem);
        let sp = list
            .iter_mut()
            .find(|s| s.id == space_id)
            .ok_or("Project space not found.")?;
        sp.notes.push(SpaceNote {
            id: make_id("sn"),
            at: now_secs(),
            text: clean,
            source: source
                .unwrap_or_else(|| "manual".into())
                .trim()
                .chars()
                .take(32)
                .collect(),
        });
        if sp.notes.len() > MAX_NOTES_PER_SPACE {
            let drop_n = sp.notes.len() - MAX_NOTES_PER_SPACE;
            sp.notes.drain(..drop_n);
        }
        sp.updated_at = now_secs();
        save_spaces(&mut mem, &list)?;
    }
    let snap = snapshot(&state);
    let _ = app.emit("spaces-changed", &snap);
    Ok(snap)
}

#[tauri::command]
pub fn spaces_reset(
    app: AppHandle,
    state: State<'_, AppState>,
    space_id: String,
) -> Result<SpacesState, String> {
    {
        let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
        let mut list = load_spaces(&mem);
        let sp = list
            .iter_mut()
            .find(|s| s.id == space_id)
            .ok_or("Project space not found.")?;
        sp.notes.clear();
        sp.updated_at = now_secs();
        save_spaces(&mut mem, &list)?;
    }
    let snap = snapshot(&state);
    let _ = app.emit("spaces-changed", &snap);
    Ok(snap)
}

#[tauri::command]
pub fn spaces_delete(
    app: AppHandle,
    state: State<'_, AppState>,
    space_id: String,
) -> Result<SpacesState, String> {
    {
        let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
        let mut list = load_spaces(&mem);
        let before = list.len();
        list.retain(|s| s.id != space_id);
        if list.len() == before {
            return Err("Project space not found.".into());
        }
        save_spaces(&mut mem, &list)?;
        if load_active_space_id(&mem).as_deref() == Some(&space_id) {
            save_active_space_id(&mut mem, None)?;
        }
    }
    let snap = snapshot(&state);
    let _ = app.emit("spaces-changed", &snap);
    Ok(snap)
}

#[tauri::command]
pub fn stream_edit_note(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    note: String,
) -> Result<SpacesState, String> {
    let clean: String = note.trim().chars().take(280).collect();
    if clean.is_empty() {
        return Err("Observation note cannot be empty.".into());
    }
    {
        let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
        let mut list = load_stream(&mem);
        let obs = list
            .iter_mut()
            .find(|o| o.id == id)
            .ok_or("Observation not found.")?;
        obs.note = clean;
        obs.edited = true;
        save_stream(&mut mem, &list)?;
    }
    let snap = snapshot(&state);
    let _ = app.emit("spaces-changed", &snap);
    Ok(snap)
}

#[tauri::command]
pub fn stream_delete_note(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<SpacesState, String> {
    {
        let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
        let mut list = load_stream(&mem);
        let before = list.len();
        list.retain(|o| o.id != id);
        if list.len() == before {
            return Err("Observation not found.".into());
        }
        save_stream(&mut mem, &list)?;
    }
    let snap = snapshot(&state);
    let _ = app.emit("spaces-changed", &snap);
    Ok(snap)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexonic_memory_engine::{AgentId, Domain, Kind, NewMemory};
    use std::collections::BTreeSet;

    #[test]
    fn scoped_space_resets_without_touching_core_nexo_memory() {
        let key = [11u8; 32];
        let mut mem = PersistentMemory::open_in_memory(&key).unwrap();

        mem.remember(NewMemory {
            domain: Domain::Private(AgentId::Nexo),
            kind: Kind::Semantic,
            text: "Core preference: concise Urdu answers".into(),
            source: "chat".into(),
            confidence: 0.9,
            never_share_with: BTreeSet::new(),
        })
        .unwrap();

        let sp = ProjectSpace {
            id: "sp-1".into(),
            name: "Website Launch".into(),
            description: "Q4 SEO push".into(),
            notes: vec![SpaceNote {
                id: "sn-1".into(),
                at: 100,
                text: "Draft landing page headline".into(),
                source: "manual".into(),
            }],
            updated_at: 100,
        };
        save_spaces(&mut mem, &[sp]).unwrap();
        save_active_space_id(&mut mem, Some("sp-1")).unwrap();
        add_stream_observation_in_mem(&mut mem, "Downloads", "New spec PDF found", "folder_watch");

        let prompt = spaces_prompt_section(&mem).unwrap();
        assert!(prompt.contains("Website Launch"));
        assert!(prompt.contains("Draft landing page headline"));
        assert!(prompt.contains("New spec PDF found"));

        // Reset space notes
        let mut loaded = load_spaces(&mem);
        loaded[0].notes.clear();
        save_spaces(&mut mem, &loaded).unwrap();
        assert!(load_spaces(&mem)[0].notes.is_empty());

        // Core Nexo memory remains intact
        let core = mem.search(nexonic_memory_engine::Reader::Agent(AgentId::Nexo), "Urdu");
        assert_eq!(core.len(), 1);
    }
}
