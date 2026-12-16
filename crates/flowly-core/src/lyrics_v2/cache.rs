use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::lyrics_v2::models::{LyricsDocument, LyricsResultState, LYRICS_CACHE_SCHEMA_VERSION};

const MAX_MEMORY_ENTRIES: usize = 128;
const FOUND_TTL_MS: u64 = 30 * 24 * 60 * 60 * 1000;
const NOT_FOUND_TTL_MS: u64 = 24 * 60 * 60 * 1000;

pub fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub struct LyricsCacheStore {
    disk_dir: PathBuf,
    memory: Mutex<MemoryLru>,
}

struct MemoryLru {
    entries: HashMap<String, LyricsDocument>,
    order: VecDeque<String>,
}

impl MemoryLru {
    fn new() -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    fn get(&mut self, key: &str, now_ms: u64) -> Option<LyricsDocument> {
        let doc = self.entries.get(key)?.clone();
        if !is_entry_valid(&doc, now_ms) {
            self.entries.remove(key);
            self.order.retain(|k| k != key);
            return None;
        }
        self.order.retain(|k| k != key);
        self.order.push_back(key.to_string());
        Some(doc)
    }

    fn insert(&mut self, key: String, doc: LyricsDocument) {
        if self.entries.contains_key(&key) {
            self.order.retain(|k| k != &key);
        } else if self.entries.len() >= MAX_MEMORY_ENTRIES {
            if let Some(oldest) = self.order.pop_front() {
                self.entries.remove(&oldest);
            }
        }
        self.order.push_back(key.clone());
        self.entries.insert(key, doc);
    }

    fn len(&self) -> usize {
        self.entries.len()
    }
}

fn is_entry_valid(doc: &LyricsDocument, now_ms: u64) -> bool {
    if doc.schema_version != LYRICS_CACHE_SCHEMA_VERSION {
        return false;
    }
    if doc.state == LyricsResultState::TemporaryFailure {
        return false;
    }
    let ttl = match doc.state {
        LyricsResultState::Found | LyricsResultState::Instrumental => FOUND_TTL_MS,
        LyricsResultState::NotFound => NOT_FOUND_TTL_MS,
        LyricsResultState::TemporaryFailure => return false,
    };
    now_ms.saturating_sub(doc.cached_at_epoch_ms) <= ttl
}

impl LyricsCacheStore {
    pub fn new(cache_root: &Path) -> Self {
        let disk_dir = cache_root.join("lyrics_v2");
        let _ = std::fs::create_dir_all(&disk_dir);
        Self {
            disk_dir,
            memory: Mutex::new(MemoryLru::new()),
        }
    }

    fn disk_path(&self, cache_key: &str) -> PathBuf {
        self.disk_dir.join(format!(
            "v{}_{}.json",
            LYRICS_CACHE_SCHEMA_VERSION, cache_key
        ))
    }

    pub fn get(&self, cache_key: &str) -> Option<LyricsDocument> {
        let now_ms = now_epoch_ms();
        {
            let mut guard = self.memory.lock().ok()?;
            if let Some(doc) = guard.get(cache_key, now_ms) {
                return Some(doc);
            }
        }

        let path = self.disk_path(cache_key);
        let raw = std::fs::read(&path).ok()?;
        let doc: LyricsDocument = serde_json::from_slice(&raw).ok()?;
        if !is_entry_valid(&doc, now_ms) {
            let _ = std::fs::remove_file(&path);
            return None;
        }

        if let Ok(mut guard) = self.memory.lock() {
            guard.insert(cache_key.to_string(), doc.clone());
        }
        Some(doc)
    }

    pub fn put(&self, cache_key: &str, mut doc: LyricsDocument) {
        // Never cache temporary network/server failures as definitive results.
        if doc.state == LyricsResultState::TemporaryFailure {
            return;
        }
        doc.schema_version = LYRICS_CACHE_SCHEMA_VERSION;
        if doc.cached_at_epoch_ms == 0 {
            doc.cached_at_epoch_ms = now_epoch_ms();
        }

        if let Ok(mut guard) = self.memory.lock() {
            guard.insert(cache_key.to_string(), doc.clone());
        }

        let path = self.disk_path(cache_key);
        if let Ok(bytes) = serde_json::to_vec(&doc) {
            let tmp = path.with_extension("tmp");
            if std::fs::write(&tmp, bytes).is_ok() {
                let _ = std::fs::rename(&tmp, &path);
            }
        }
    }

    pub fn memory_len(&self) -> usize {
        self.memory.lock().map(|g| g.len()).unwrap_or(0)
    }
}

/// Persistent user-configured per-track lyrics sync offset storage (in milliseconds).
/// Stored separately from LyricsCacheStore so cache clears or provider upgrades never overwrite user offsets.
pub struct UserLyricsOffsetStore {
    file_path: PathBuf,
    offsets: Mutex<HashMap<String, i32>>,
}

impl UserLyricsOffsetStore {
    pub fn new(data_root: &Path) -> Self {
        let _ = std::fs::create_dir_all(data_root);
        let file_path = data_root.join("lyrics_v2_offsets.json");
        let loaded = std::fs::read(&file_path)
            .ok()
            .and_then(|b| serde_json::from_slice::<HashMap<String, i32>>(&b).ok())
            .unwrap_or_default();

        Self {
            file_path,
            offsets: Mutex::new(loaded),
        }
    }

    pub fn get(&self, track_key: &str) -> i32 {
        self.offsets
            .lock()
            .ok()
            .and_then(|g| g.get(track_key).copied())
            .unwrap_or(0)
    }

    pub fn set(&self, track_key: &str, offset_ms: i32) {
        let snapshot = {
            let Ok(mut guard) = self.offsets.lock() else {
                return;
            };
            if offset_ms == 0 {
                guard.remove(track_key);
            } else {
                guard.insert(track_key.to_string(), offset_ms.clamp(-15_000, 15_000));
            }
            guard.clone()
        };

        if let Ok(bytes) = serde_json::to_vec(&snapshot) {
            let tmp = self.file_path.with_extension("tmp");
            if std::fs::write(&tmp, bytes).is_ok() {
                let _ = std::fs::rename(&tmp, &self.file_path);
            }
        }
    }
}
