use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use sha2::{Digest, Sha256};

use super::models::{AudioAnalysisV2, AUDIO_ANALYSIS_SCHEMA_VERSION};

const RAM_CACHE_CAPACITY: usize = 160;
const DISK_CACHE_MAX_FILES: usize = 500;
const DISK_CACHE_MAX_BYTES: u64 = 32 * 1024 * 1024; // 32 MB

pub struct AnalysisCache {
    dir: PathBuf,
    ram: Mutex<RamLru>,
    disk_lock: Mutex<()>,
}

struct RamLru {
    map: HashMap<String, AudioAnalysisV2>,
    order: VecDeque<String>,
}

impl RamLru {
    fn new() -> Self {
        Self {
            map: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    fn get(&mut self, key: &str) -> Option<AudioAnalysisV2> {
        let val = self.map.get(key)?.clone();
        self.touch(key);
        Some(val)
    }

    fn insert(&mut self, key: String, val: AudioAnalysisV2) {
        if self.map.contains_key(&key) {
            self.map.insert(key.clone(), val);
            self.touch(&key);
            return;
        }
        while self.order.len() >= RAM_CACHE_CAPACITY {
            if let Some(oldest) = self.order.pop_front() {
                self.map.remove(&oldest);
            } else {
                break;
            }
        }
        self.order.push_back(key.clone());
        self.map.insert(key, val);
    }

    fn touch(&mut self, key: &str) {
        if let Some(pos) = self.order.iter().position(|k| k == key) {
            self.order.remove(pos);
        }
        self.order.push_back(key.to_string());
    }

    fn clear(&mut self) {
        self.map.clear();
        self.order.clear();
    }
}

impl AnalysisCache {
    pub fn new(cache_root: &Path) -> Self {
        let dir = cache_root.join(format!("audio_analysis_v{}", AUDIO_ANALYSIS_SCHEMA_VERSION));
        let _ = std::fs::create_dir_all(&dir);
        Self {
            dir,
            ram: Mutex::new(RamLru::new()),
            disk_lock: Mutex::new(()),
        }
    }

    fn file_path(&self, track_id: &str) -> PathBuf {
        let mut hasher = Sha256::new();
        hasher.update(track_id.as_bytes());
        let hash = hasher.finalize();
        let hex: String = hash.iter().map(|b| format!("{:02x}", b)).collect();
        self.dir.join(format!("{}.json", hex))
    }

    pub fn get(&self, track_id: &str) -> Option<AudioAnalysisV2> {
        if let Ok(mut ram) = self.ram.lock() {
            if let Some(hit) = ram.get(track_id) {
                if hit.schema_version == AUDIO_ANALYSIS_SCHEMA_VERSION {
                    return Some(hit);
                }
            }
        }

        let path = self.file_path(track_id);
        let bytes = std::fs::read(&path).ok()?;
        let parsed: AudioAnalysisV2 = serde_json::from_slice(&bytes).ok()?;
        if parsed.schema_version != AUDIO_ANALYSIS_SCHEMA_VERSION || parsed.track_id != track_id {
            let _ = std::fs::remove_file(&path);
            return None;
        }

        if let Ok(mut ram) = self.ram.lock() {
            ram.insert(track_id.to_string(), parsed.clone());
        }
        Some(parsed)
    }

    pub fn put(&self, analysis: &AudioAnalysisV2) {
        if analysis.schema_version != AUDIO_ANALYSIS_SCHEMA_VERSION {
            return;
        }
        if let Ok(mut ram) = self.ram.lock() {
            ram.insert(analysis.track_id.clone(), analysis.clone());
        }

        let Ok(_guard) = self.disk_lock.lock() else {
            return;
        };
        let _ = std::fs::create_dir_all(&self.dir);
        let target = self.file_path(&analysis.track_id);
        let tmp = self.dir.join(format!(
            ".tmp_{}_{}",
            std::process::id(),
            analysis.track_id.chars().filter(|c| c.is_ascii_alphanumeric()).take(12).collect::<String>()
        ));

        if let Ok(json) = serde_json::to_vec(analysis) {
            if std::fs::write(&tmp, &json).is_ok() {
                if std::fs::rename(&tmp, &target).is_err() {
                    let _ = std::fs::remove_file(&tmp);
                }
            }
        }
        self.evict_disk_if_needed();
    }

    pub fn clear(&self) {
        if let Ok(mut ram) = self.ram.lock() {
            ram.clear();
        }
        let Ok(_guard) = self.disk_lock.lock() else {
            return;
        };
        if let Ok(entries) = std::fs::read_dir(&self.dir) {
            for entry in entries.flatten() {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }

    fn evict_disk_if_needed(&self) {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return;
        };
        let mut files: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
        let mut total_bytes: u64 = 0;

        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            if let Ok(meta) = entry.metadata() {
                let len = meta.len();
                let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                total_bytes += len;
                files.push((path, len, mtime));
            }
        }

        if files.len() <= DISK_CACHE_MAX_FILES && total_bytes <= DISK_CACHE_MAX_BYTES {
            return;
        }

        files.sort_by_key(|(_, _, mtime)| *mtime);
        let mut count = files.len();
        for (path, len, _) in files {
            if count <= DISK_CACHE_MAX_FILES && total_bytes <= DISK_CACHE_MAX_BYTES {
                break;
            }
            if std::fs::remove_file(&path).is_ok() {
                total_bytes = total_bytes.saturating_sub(len);
                count = count.saturating_sub(1);
            }
        }
    }
}
