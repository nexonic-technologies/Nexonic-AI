//! Saved conversations (M118): each one in its own encrypted file next to the memory, so they do
//! not make every save of the memory slower. The key and the list of titles are in the encrypted
//! memory itself. Only while "Remember conversations" is on.

use std::path::PathBuf;

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::State;

use crate::remote::{open, random_bytes, seal};
use crate::AppState;

const LIST: &str = "chats.list";
const SECRET: &str = "chats.key";
const MAX_CHATS: usize = 300;
const MAX_BYTES: usize = 3_000_000;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Chat {
    pub id: String,
    pub title: String,
    pub at: u64,
    /// Messages from you.
    pub count: u32,
    /// Where the searched words are, only in search results.
    #[serde(skip_deserializing, skip_serializing_if = "String::is_empty")]
    pub found: String,
}

fn valid(id: &str) -> bool {
    (6..=40).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn file(state: &AppState, id: &str) -> Result<PathBuf, String> {
    if !valid(id) {
        return Err("That is not a saved chat.".into());
    }
    let dir = state
        .db_path()
        .and_then(|p| p.parent())
        .ok_or("Chats cannot be saved while the encrypted memory is not available.")?
        .join("chats");
    Ok(dir.join(format!("{id}.nxc")))
}

fn list(state: &AppState) -> Result<Vec<Chat>, String> {
    let mem = state.memory.lock().map_err(|e| e.to_string())?;
    Ok(crate::learn::load_kv(&mem, LIST))
}

fn secret(state: &AppState) -> Result<[u8; 32], String> {
    let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
    let saved = mem.get_value(SECRET).map_err(|e| e.to_string())?;
    if let Some(k) = saved
        .and_then(|k| B64.decode(k).ok())
        .and_then(|k| <[u8; 32]>::try_from(k).ok())
    {
        return Ok(k);
    }
    let k = random_bytes::<32>()?;
    mem.put(SECRET, &B64.encode(k)).map_err(|e| e.to_string())?;
    Ok(k)
}

fn read(state: &AppState, key: &[u8; 32], id: &str) -> Result<Value, String> {
    let raw = std::fs::read(file(state, id)?).map_err(|_| "That chat is gone.".to_string())?;
    let sealed = serde_json::from_slice(&raw).map_err(|_| "That chat is damaged.".to_string())?;
    open(key, id, &sealed).map_err(|_| "That chat is damaged.".to_string())
}

fn save(state: &AppState, id: &str, title: &str, turns: &Value) -> Result<(), String> {
    let path = file(state, id)?;
    let said = |who: &str| {
        turns
            .as_array()
            .into_iter()
            .flatten()
            .filter(|t| t["who"] == who && t["internal"] != true)
            .count()
    };
    if said("You") == 0 {
        return Ok(());
    }
    let sealed = seal(&secret(state)?, id, turns)?.to_string();
    if sealed.len() > MAX_BYTES {
        return Err("This chat is too long to save.".into());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    // Whole or not at all: a crash in the middle leaves the older one.
    let part = path.with_extension("part");
    std::fs::write(&part, sealed).map_err(|e| e.to_string())?;
    nexonic_memory_engine::persist::restrict_private_file(&part);
    std::fs::rename(&part, &path).map_err(|e| e.to_string())?;

    let title: String = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let chat = Chat {
        id: id.into(),
        title: title.chars().take(80).collect(),
        at: crate::now_secs(),
        count: said("You") as u32,
        ..Default::default()
    };
    let mut old: Vec<String> = Vec::new();
    {
        let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
        let mut all: Vec<Chat> = crate::learn::load_kv(&mem, LIST);
        all.retain(|c| c.id != id);
        all.insert(0, chat);
        if all.len() > MAX_CHATS {
            old = all.drain(MAX_CHATS..).map(|c| c.id).collect();
        }
        crate::learn::store_kv(&mut mem, LIST, &all)?;
    }
    for id in old {
        let _ = file(state, &id).map(std::fs::remove_file);
    }
    Ok(())
}

/// The words around the first place where `q` (lower case) is.
fn around(text: &str, q: &str) -> Option<String> {
    let low = text.to_lowercase();
    let at = low.find(q)?;
    // Lower case can change the length of a text: count characters instead of bytes.
    let from = low[..at].chars().count().saturating_sub(40);
    let cut: String = text
        .chars()
        .skip(from)
        .take(q.chars().count() + 100)
        .collect();
    Some(cut.split_whitespace().collect::<Vec<_>>().join(" "))
}

fn search(state: &AppState, q: &str) -> Result<Vec<Chat>, String> {
    let all = list(state)?;
    let q = q.trim().to_lowercase();
    if q.is_empty() {
        return Ok(all);
    }
    let key = secret(state)?;
    Ok(all
        .into_iter()
        .filter_map(|mut c| {
            let turns = read(state, &key, &c.id).ok()?;
            let hit = turns.as_array()?.iter().find_map(|t| {
                (t["internal"] != true)
                    .then(|| t["text"].as_str())
                    .flatten()
                    .and_then(|t| around(t, &q))
            });
            if hit.is_none() && !c.title.to_lowercase().contains(&q) {
                return None;
            }
            c.found = hit.unwrap_or_default();
            Some(c)
        })
        .take(50)
        .collect())
}

fn forget(state: &AppState, id: &str) -> Result<(), String> {
    let gone: Vec<String> = if id == "all" {
        list(state)?.into_iter().map(|c| c.id).collect()
    } else {
        vec![id.to_string()]
    };
    for id in &gone {
        match std::fs::remove_file(file(state, id)?) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.to_string()),
            _ => {}
        }
    }
    let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
    let mut all: Vec<Chat> = crate::learn::load_kv(&mem, LIST);
    all.retain(|c| !gone.contains(&c.id));
    crate::learn::store_kv(&mut mem, LIST, &all)
}

#[tauri::command]
pub async fn chats_list(state: State<'_, AppState>, query: String) -> Result<Vec<Chat>, String> {
    search(&state, &query)
}

#[tauri::command]
pub async fn chats_save(
    state: State<'_, AppState>,
    id: String,
    title: String,
    turns: Value,
) -> Result<(), String> {
    let remembers = {
        let mem = state.memory.lock().map_err(|e| e.to_string())?;
        crate::recall::consent(&mem)
    };
    if !remembers {
        return Ok(());
    }
    save(&state, &id, &title, &turns)
}

#[tauri::command]
pub async fn chats_open(state: State<'_, AppState>, id: String) -> Result<Value, String> {
    read(&state, &secret(&state)?, &id)
}

/// Deletes one chat, or "all".
#[tauri::command]
pub async fn chats_forget(state: State<'_, AppState>, id: String) -> Result<Vec<Chat>, String> {
    forget(&state, &id)?;
    list(&state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn chats_are_kept_encrypted_found_and_forgotten() {
        let dir = std::env::temp_dir().join(format!("nexo-chats-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let state = AppState::open_persistent(
            &dir.join("m.db"),
            &nexonic_memory_engine::persist::generate_key(),
        )
        .unwrap();
        let turns = json!([
            {"who": "You", "text": "Where is the RENT contract?"},
            {"who": "You", "text": "agent step about oranges", "internal": true},
            {"who": "Nexo", "text": "In Documents, it ends in March. İstanbul کرایہ"}
        ]);
        save(&state, "abc123", "  Rent\ncontract ", &turns).unwrap();
        save(&state, "def456", "Empty", &json!([])).unwrap();
        let all = list(&state).unwrap();
        assert_eq!(all.len(), 1, "nothing said, nothing saved");
        assert_eq!((all[0].title.as_str(), all[0].count), ("Rent contract", 1));
        let raw = std::fs::read_to_string(dir.join("chats/abc123.nxc")).unwrap();
        assert!(!raw.contains("contract"));
        assert_eq!(
            read(&state, &secret(&state).unwrap(), "abc123").unwrap(),
            turns
        );
        // A file put in the place of another is noticed.
        std::fs::copy(dir.join("chats/abc123.nxc"), dir.join("chats/zzz999.nxc")).unwrap();
        assert!(read(&state, &secret(&state).unwrap(), "zzz999").is_err());

        assert!(search(&state, "march").unwrap()[0]
            .found
            .contains("ends in March"));
        assert!(search(&state, "کرایہ").unwrap()[0].found.contains("کرایہ"));
        assert!(search(&state, "oranges").unwrap().is_empty());
        save(&state, "ghi789", "Second", &turns).unwrap();
        assert_eq!(list(&state).unwrap()[0].id, "ghi789", "the newest is first");
        forget(&state, "abc123").unwrap();
        assert!(!dir.join("chats/abc123.nxc").exists());
        forget(&state, "all").unwrap();
        assert!(list(&state).unwrap().is_empty() && !dir.join("chats/ghi789.nxc").exists());
        for bad in ["", "../../x", "a/b/c/d", "short"] {
            assert!(file(&state, bad).is_err(), "{bad}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
