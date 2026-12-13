use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::SystemTime;

const DEFAULT_CACHE_LIMIT_MB: u64 = 1024; // 1 GB по умолчанию

#[derive(Clone)]
pub struct TrackCache {
    dir: PathBuf,
    app_data_dir: PathBuf,
    enabled: std::sync::Arc<AtomicBool>,
    limit_mb: std::sync::Arc<AtomicU64>,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheStats {
    pub audio_bytes: u64,
    pub audio_files: usize,
    pub loudness_bytes: u64,
    pub limit_mb: u64,
    pub enabled: bool,
}

impl TrackCache {
    pub fn new_with_dir(app_data_dir: &Path, custom_dir: Option<&Path>) -> Self {
        let dir = custom_dir
            .map(|p| p.join("track_cache"))
            .unwrap_or_else(|| app_data_dir.join("track_cache"));
        let _ = std::fs::create_dir_all(&dir);
        Self {
            dir,
            app_data_dir: app_data_dir.to_path_buf(),
            enabled: std::sync::Arc::new(AtomicBool::new(true)),
            limit_mb: std::sync::Arc::new(AtomicU64::new(DEFAULT_CACHE_LIMIT_MB)),
        }
    }

    pub fn new(app_data_dir: &Path) -> Self {
        Self::new_with_dir(app_data_dir, None)
    }

    pub fn dir_path(&self) -> String {
        self.dir.to_string_lossy().to_string()
    }

    pub fn set_limit_mb(&self, mb: u64) {
        self.limit_mb.store(mb, Ordering::Relaxed);
        if mb == 0 {
            self.enabled.store(false, Ordering::Relaxed);
        } else {
            self.enabled.store(true, Ordering::Relaxed);
            self.enforce_limit();
        }
    }

    pub fn stats(&self) -> CacheStats {
        let mut audio_bytes = 0u64;
        let mut audio_files = 0usize;
        if let Ok(entries) = std::fs::read_dir(&self.dir) {
            for entry in entries.flatten() {
                if let Ok(meta) = entry.metadata() {
                    if meta.is_file() {
                        audio_bytes += meta.len();
                        if entry.path().extension().and_then(|e| e.to_str()) == Some("bin") {
                            audio_files += 1;
                        }
                    }
                }
            }
        }
        let loudness_bytes = std::fs::metadata(self.app_data_dir.join("loudness_cache.json"))
            .map(|m| m.len())
            .unwrap_or(0);
        CacheStats {
            audio_bytes,
            audio_files,
            loudness_bytes,
            limit_mb: self.limit_mb.load(Ordering::Relaxed),
            enabled: self.is_enabled(),
        }
    }

    pub fn clear_audio(&self) {
        if let Ok(entries) = std::fs::read_dir(&self.dir) {
            for entry in entries.flatten() {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }

    pub fn set_enabled(&self, on: bool) {
        self.enabled.store(on, Ordering::Relaxed);
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    fn key_hash(url: &str) -> String {
        use sha2::{Digest, Sha256};
        let mut hasher = Sha256::new();
        hasher.update(url.as_bytes());
        let res = hasher.finalize();
        res.iter().take(16).map(|b| format!("{:02x}", b)).collect()
    }

    pub fn entry_paths(&self, cache_key: &str) -> (PathBuf, PathBuf) {
        let h = Self::key_hash(cache_key);
        (
            self.dir.join(format!("{}.bin", h)),
            self.dir.join(format!("{}.mime", h)),
        )
    }

    pub fn get_cached(&self, cache_key: &str) -> Option<(PathBuf, String)> {
        if !self.is_enabled() {
            return None;
        }
        let (bin, mime_file) = self.entry_paths(cache_key);
        if !bin.exists() {
            return None;
        }
        let meta = std::fs::metadata(&bin).ok()?;
        if meta.len() < 16 * 1024 {
            return None;
        }
        let mime = std::fs::read_to_string(&mime_file)
            .unwrap_or_else(|_| "audio/mpeg".to_string())
            .trim()
            .to_string();
        Some((bin, mime))
    }

    pub async fn store_bytes(&self, cache_key: &str, mime: &str, data: &[u8]) {
        if !self.is_enabled() || data.len() < 16 * 1024 || data.len() > 60 * 1024 * 1024 {
            return;
        }
        let (bin, mime_file) = self.entry_paths(cache_key);
        let tmp = bin.with_extension("tmp");
        if tokio::fs::write(&tmp, data).await.is_ok() {
            let _ = tokio::fs::write(&mime_file, mime.as_bytes()).await;
            let _ = tokio::fs::rename(&tmp, &bin).await;
            self.enforce_limit();
        }
    }

    fn enforce_limit(&self) {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return;
        };
        let mut files: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
        let mut total: u64 = 0;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("bin") {
                continue;
            }
            if let Ok(meta) = entry.metadata() {
                let sz = meta.len();
                total += sz;
                let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                files.push((path, sz, mtime));
            }
        }
        let limit_mb = self.limit_mb.load(Ordering::Relaxed);
        if limit_mb == 0 || limit_mb >= 999_999 {
            return;
        }
        let max_bytes = limit_mb.saturating_mul(1024 * 1024);
        if total <= max_bytes {
            return;
        }
        files.sort_by_key(|(_, _, t)| *t);
        for (path, sz, _) in files {
            if total <= max_bytes * 85 / 100 {
                break;
            }
            let mime_path = path.with_extension("mime");
            let _ = std::fs::remove_file(&path);
            let _ = std::fs::remove_file(&mime_path);
            total = total.saturating_sub(sz);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn cache_store_get_and_evict() {
        let dir = std::env::temp_dir().join(format!("flowly_cache_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cache = TrackCache::new(&dir);
        cache.set_limit_mb(1);

        let payload = vec![7u8; 600 * 1024]; // 600 KB
        cache.store_bytes("https://example.com/1.mp3", "audio/mpeg", &payload).await;
        assert!(cache.get_cached("https://example.com/1.mp3").is_some());

        // Second 600 KB pushes total over 1 MB and triggers eviction
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        cache.store_bytes("https://example.com/2.mp3", "audio/mpeg", &payload).await;
        assert!(cache.stats().audio_bytes <= 1024 * 1024);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
