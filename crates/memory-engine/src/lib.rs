//! Unified and confidential memory for Nexo.
//!
//! Two domains are separated cleanly by the storage API itself, not by prompts:
//!
//! * `Private(Nexo)` — working notes for Nexo (and readable/editable by the user).
//! * `Collective` — shared workspace memory readable by Nexo and the user.
//!
//! A record can also be marked confidential (`never_share_with` excluding Nexo),
//! meaning it stays strictly user-only: it can't be promoted to collective
//! memory, can't be included in summaries or recall for Nexo, and is removed
//! from every derived index when deleted.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

pub mod persist;

/// Stable agent identifier for the single Nexo intelligence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AgentId {
    Nexo,
}

/// Who is reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reader {
    User,
    Agent(AgentId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Domain {
    Private(AgentId),
    Collective,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Episodic,
    Semantic,
    Procedural,
    Preference,
    Prospective,
    Reflective,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MemoryId(pub u64);

#[derive(Debug, Clone, PartialEq)]
pub struct Memory {
    pub id: MemoryId,
    pub domain: Domain,
    pub kind: Kind,
    pub text: String,
    /// Where it came from (conversation id, file, observation…).
    pub source: String,
    /// 0.0–1.0.
    pub confidence: f32,
    /// Agents this record must never reach, whatever the domain.
    pub never_share_with: BTreeSet<AgentId>,
    /// Unix seconds.
    pub created_at: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MemoryError {
    NotFound,
    /// The reader may not see this record. Deliberately the same for
    /// "doesn't exist" and "not yours" so isolation leaks nothing.
    Forbidden,
    /// Confidential records can't move into collective memory.
    ConfidentialityConflict,
    InvalidConfidence,
    /// Storage or encryption failure (persistent store only).
    Storage(String),
}

impl fmt::Display for MemoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for MemoryError {}

/// Input for a new record.
#[derive(Debug, Clone)]
pub struct NewMemory {
    pub domain: Domain,
    pub kind: Kind,
    pub text: String,
    pub source: String,
    pub confidence: f32,
    pub never_share_with: BTreeSet<AgentId>,
}

/// In-memory store with isolation guarantees matching `persist::PersistentMemory`.
#[derive(Debug, Default)]
pub struct MemoryStore {
    next: u64,
    records: BTreeMap<MemoryId, Memory>,
    /// Derived keyword index (stands in for vector/summary indexes): every
    /// derived structure must be updated on delete.
    index: BTreeMap<String, BTreeSet<MemoryId>>,
}

fn can_read(reader: Reader, m: &Memory) -> bool {
    match reader {
        Reader::User => true,
        Reader::Agent(a) => {
            if m.never_share_with.contains(&a) {
                return false;
            }
            match m.domain {
                Domain::Collective => true,
                Domain::Private(owner) => owner == a,
            }
        }
    }
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() > 1)
        .map(|w| w.to_lowercase())
}

impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn remember(&mut self, new: NewMemory) -> Result<MemoryId, MemoryError> {
        if !(0.0..=1.0).contains(&new.confidence) {
            return Err(MemoryError::InvalidConfidence);
        }
        if new.domain == Domain::Collective && !new.never_share_with.is_empty() {
            return Err(MemoryError::ConfidentialityConflict);
        }
        self.next = self
            .next
            .checked_add(1)
            .ok_or_else(|| MemoryError::Storage("memory id space exhausted".into()))?;
        let id = MemoryId(self.next);
        for w in words(&new.text) {
            self.index.entry(w).or_default().insert(id);
        }
        self.records.insert(
            id,
            Memory {
                id,
                domain: new.domain,
                kind: new.kind,
                text: new.text,
                source: new.source,
                confidence: new.confidence,
                never_share_with: new.never_share_with,
                created_at: now_secs(),
            },
        );
        Ok(id)
    }

    /// Re-inserts a record loaded from storage, keeping its id.
    pub fn restore(&mut self, m: Memory) {
        self.next = self.next.max(m.id.0);
        for w in words(&m.text) {
            self.index.entry(w).or_default().insert(m.id);
        }
        self.records.insert(m.id, m);
    }

    /// Records `reader` may see, newest first.
    pub fn recent(&self, reader: Reader, limit: usize) -> Vec<&Memory> {
        let mut v: Vec<&Memory> = self
            .records
            .values()
            .filter(|m| can_read(reader, m))
            .collect();
        v.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(b.id.cmp(&a.id)));
        v.truncate(limit);
        v
    }

    pub fn get(&self, reader: Reader, id: MemoryId) -> Result<&Memory, MemoryError> {
        match self.records.get(&id) {
            Some(m) if can_read(reader, m) => Ok(m),
            _ => Err(MemoryError::Forbidden),
        }
    }

    /// Keyword search, filtered by what `reader` may see.
    pub fn search(&self, reader: Reader, query: &str) -> Vec<&Memory> {
        let mut hits: BTreeSet<MemoryId> = BTreeSet::new();
        for w in words(query) {
            if let Some(ids) = self.index.get(&w) {
                hits.extend(ids.iter().copied());
            }
        }
        hits.iter()
            .filter_map(|id| self.records.get(id))
            .filter(|m| can_read(reader, m))
            .collect()
    }

    /// Text an agent may be given as context (e.g. a summary of what the other
    /// agent knows). Only records readable by `for_reader` are included.
    pub fn context_for(&self, for_reader: Reader) -> Vec<&str> {
        self.records
            .values()
            .filter(|m| can_read(for_reader, m))
            .map(|m| m.text.as_str())
            .collect()
    }

    /// Moves a private record into collective memory. Only its owner (or the
    /// user) may do this, and never for a confidential record.
    pub fn share(&mut self, by: Reader, id: MemoryId) -> Result<(), MemoryError> {
        let m = self.records.get_mut(&id).ok_or(MemoryError::Forbidden)?;
        let owner_ok = match (by, m.domain) {
            (Reader::User, _) => true,
            (Reader::Agent(a), Domain::Private(owner)) => a == owner,
            (Reader::Agent(_), Domain::Collective) => false,
        };
        if !owner_ok {
            return Err(MemoryError::Forbidden);
        }
        if !m.never_share_with.is_empty() {
            return Err(MemoryError::ConfidentialityConflict);
        }
        m.domain = Domain::Collective;
        Ok(())
    }

    /// The user corrects a record's text. Only the user may do this (agents
    /// never rewrite memories); the keyword index follows the new text, and a
    /// correction by the user is fully trusted.
    pub fn correct(&mut self, by: Reader, id: MemoryId, text: &str) -> Result<(), MemoryError> {
        if by != Reader::User {
            return Err(MemoryError::Forbidden);
        }
        let text = text.trim();
        if text.is_empty() {
            return Err(MemoryError::Storage("memory text must not be empty".into()));
        }
        let m = self.records.get_mut(&id).ok_or(MemoryError::NotFound)?;
        m.text = text.to_string();
        m.confidence = 1.0;
        let new_words: BTreeSet<String> = words(text).collect();
        self.index.retain(|w, ids| {
            if !new_words.contains(w) {
                ids.remove(&id);
            }
            !ids.is_empty()
        });
        for w in new_words {
            self.index.entry(w).or_default().insert(id);
        }
        Ok(())
    }

    /// Deletes a record and every derived index entry that points at it.
    pub fn forget(&mut self, by: Reader, id: MemoryId) -> Result<(), MemoryError> {
        let m = match self.records.get(&id) {
            Some(m) => m,
            None => {
                return Err(match by {
                    Reader::User => MemoryError::NotFound,
                    Reader::Agent(_) => MemoryError::Forbidden,
                });
            }
        };
        if !can_read(by, m) {
            return Err(MemoryError::Forbidden);
        }
        self.records.remove(&id);
        self.index.retain(|_, ids| {
            ids.remove(&id);
            !ids.is_empty()
        });
        Ok(())
    }

    pub fn len(&self) -> usize {
        self.records.len()
    }

    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    #[cfg(test)]
    fn index_mentions(&self, id: MemoryId) -> bool {
        self.index.values().any(|ids| ids.contains(&id))
    }
}

#[cfg(test)]
mod correct_tests {
    use super::*;

    fn note(store: &mut MemoryStore, domain: Domain, text: &str) -> MemoryId {
        store
            .remember(NewMemory {
                domain,
                kind: Kind::Semantic,
                text: text.into(),
                source: "test".into(),
                confidence: 0.8,
                never_share_with: BTreeSet::new(),
            })
            .unwrap()
    }

    #[test]
    fn only_the_user_corrects_and_the_index_follows() {
        let mut s = MemoryStore::new();
        let id = note(&mut s, Domain::Private(AgentId::Nexo), "lives in Lahore");
        assert_eq!(
            s.correct(Reader::Agent(AgentId::Nexo), id, "lives in Karachi"),
            Err(MemoryError::Forbidden)
        );
        s.correct(Reader::User, id, "  lives in Islamabad ")
            .unwrap();
        let m = s.get(Reader::User, id).unwrap();
        assert_eq!(m.text, "lives in Islamabad");
        assert!((m.confidence - 1.0).abs() < f32::EPSILON);
        assert!(s.search(Reader::User, "Lahore").is_empty());
        assert_eq!(s.search(Reader::User, "islamabad").len(), 1);
        assert!(s.correct(Reader::User, id, "   ").is_err());
        assert_eq!(
            s.correct(Reader::User, MemoryId(999), "x y"),
            Err(MemoryError::NotFound)
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEXO: Reader = Reader::Agent(AgentId::Nexo);

    fn mem(domain: Domain, text: &str, never: &[AgentId]) -> NewMemory {
        NewMemory {
            domain,
            kind: Kind::Episodic,
            text: text.into(),
            source: "test".into(),
            confidence: 0.9,
            never_share_with: never.iter().copied().collect(),
        }
    }

    #[test]
    fn private_memory_is_readable_by_nexo_and_user() {
        let mut s = MemoryStore::new();
        let id = s
            .remember(mem(Domain::Private(AgentId::Nexo), "birthday plans", &[]))
            .unwrap();
        assert!(s.get(NEXO, id).is_ok());
        assert!(s.get(Reader::User, id).is_ok());
        assert_eq!(s.search(NEXO, "birthday").len(), 1);
        assert_eq!(s.context_for(NEXO), vec!["birthday plans"]);
    }

    #[test]
    fn collective_memory_is_visible_to_nexo_and_user() {
        let mut s = MemoryStore::new();
        let id = s
            .remember(mem(Domain::Collective, "user prefers dark theme", &[]))
            .unwrap();
        assert!(s.get(NEXO, id).is_ok());
        assert!(s.get(Reader::User, id).is_ok());
        assert_eq!(s.search(NEXO, "dark").len(), 1);
    }

    #[test]
    fn never_share_with_cannot_be_promoted_or_leaked() {
        // Confidential user-only record that Nexo must never access.
        let mut s = MemoryStore::new();
        let id = s
            .remember(mem(
                Domain::Private(AgentId::Nexo),
                "salary negotiation",
                &[AgentId::Nexo],
            ))
            .unwrap();
        assert_eq!(
            s.share(Reader::User, id),
            Err(MemoryError::ConfidentialityConflict)
        );
        assert_eq!(s.get(NEXO, id), Err(MemoryError::Forbidden));
        assert!(s.search(NEXO, "salary").is_empty());
        assert!(s.context_for(NEXO).is_empty());
        assert!(s.get(Reader::User, id).is_ok());
    }

    #[test]
    fn confidential_records_cannot_be_written_to_collective() {
        let mut s = MemoryStore::new();
        let r = s.remember(mem(Domain::Collective, "secret", &[AgentId::Nexo]));
        assert_eq!(r, Err(MemoryError::ConfidentialityConflict));
    }

    #[test]
    fn nexo_or_user_can_share_a_non_confidential_private_record() {
        let mut s = MemoryStore::new();
        let id = s
            .remember(mem(Domain::Private(AgentId::Nexo), "rust tip", &[]))
            .unwrap();
        s.share(NEXO, id).unwrap();
        assert_eq!(s.get(NEXO, id).unwrap().domain, Domain::Collective);
    }

    #[test]
    fn forget_removes_record_and_derived_index_entries() {
        let mut s = MemoryStore::new();
        let id = s
            .remember(mem(Domain::Private(AgentId::Nexo), "old address", &[]))
            .unwrap();
        s.forget(Reader::User, id).unwrap();
        assert!(s.is_empty());
        assert!(!s.index_mentions(id));
        assert!(s.search(Reader::User, "address").is_empty());
    }

    #[test]
    fn confidence_must_be_in_range() {
        let mut s = MemoryStore::new();
        let mut m = mem(Domain::Collective, "x y", &[]);
        m.confidence = 1.5;
        assert_eq!(s.remember(m), Err(MemoryError::InvalidConfidence));
    }
}
