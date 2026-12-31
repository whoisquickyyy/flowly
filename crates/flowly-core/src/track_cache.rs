use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use tokio::io::AsyncWriteExt;

const DEFAULT_CACHE_LIMIT_MB: u64 = 1024; // 1 GB по умолчанию
const MAX_AUDIO_FILE_BYTES: u64 = 200 * 1024 * 1024; // 200 MB safety cap per track
const PROTECTED_RING_CAP: usize = 3; // active + preloaded + outgoing deck

/// Detects audio container format from header bytes (scanning up to 4 KB for MP3 sync).
pub fn detect_audio_ext(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() < 12 {
        return None;
    }
    if bytes.starts_with(b"fLaC") {
        return Some("flac");
    }
    if &bytes[4..8] == b"ftyp" {
        return Some("m4a");
    }
    if bytes.starts_with(b"OggS") {
        return Some("ogg");
    }
    if bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WAVE" {
        return Some("wav");
    }
    if bytes.starts_with(b"ID3") || (bytes[0] == 0xFF && (bytes[1] & 0xE0) == 0xE0) {
        return Some("mp3");
    }
    // Scan up to 4 KB for ID3 tag or MP3 frame sync (handles leading zero-padding in UGC MP3s)
    let limit = bytes.len().min(4096);
    if limit >= 3 {
        if bytes[..limit].windows(3).any(|w| w == b"ID3") {
            return Some("mp3");
        }
        for w in bytes[..limit].windows(2) {
            if w[0] == 0xFF && (w[1] & 0xE0) == 0xE0 && (w[1] & 0x06) != 0x00 {
                return Some("mp3");
            }
        }
    }
    None
}

/// Reads up to 4 KB of a file to validate its audio header without loading the whole file into RAM.
pub fn read_audio_header_ext(path: &Path) -> Option<&'static str> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut buf = [0u8; 4096];
    let n = file.read(&mut buf).ok()?;
    detect_audio_ext(&buf[..n])
}

/// Bounded LRU streaming audio cache with atomic writes, in-flight deduplication,
/// account/provider/quality key isolation, and active-playback protection.
pub struct AudioCacheV2 {
    dir: PathBuf,
    limit_mb: AtomicU64,
    tmp_seq: AtomicU64,
    inflight: tokio::sync::Mutex<HashMap<String, std::sync::Weak<tokio::sync::Mutex<()>>>>,
    evict_lock: std::sync::Mutex<()>,
    protected_recent: std::sync::Mutex<Vec<PathBuf>>,
    protected_explicit: std::sync::Mutex<HashMap<PathBuf, usize>>,
}

impl AudioCacheV2 {
    pub fn new(dir: PathBuf, limit_mb: u64) -> Self {
        let _ = std::fs::create_dir_all(&dir);
        let cache = Self {
            dir,
            limit_mb: AtomicU64::new(limit_mb),
            tmp_seq: AtomicU64::new(1),
            inflight: tokio::sync::Mutex::new(HashMap::new()),
            evict_lock: std::sync::Mutex::new(()),
            protected_recent: std::sync::Mutex::new(Vec::new()),
            protected_explicit: std::sync::Mutex::new(HashMap::new()),
        };
        cache.cleanup_abandoned_tmp(Duration::from_secs(0));
        cache
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn set_limit_mb(&self, mb: u64) {
        self.limit_mb.store(mb, Ordering::Relaxed);
        self.enforce_limit();
    }

    pub fn limit_mb(&self) -> u64 {
        self.limit_mb.load(Ordering::Relaxed)
    }

    pub fn mark_active_path(&self, path: &Path) {
        let mut guard = self
            .protected_recent
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        guard.retain(|p| p != path);
        guard.push(path.to_path_buf());
        if guard.len() > PROTECTED_RING_CAP {
            let drain_count = guard.len() - PROTECTED_RING_CAP;
            guard.drain(0..drain_count);
        }
    }

    pub fn protect_path(&self, path: PathBuf) {
        let mut guard = self
            .protected_explicit
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        *guard.entry(path).or_insert(0) += 1;
    }

    pub fn unprotect_path(&self, path: &Path) {
        let mut guard = self
            .protected_explicit
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(cnt) = guard.get_mut(path) {
            if *cnt <= 1 {
                guard.remove(path);
            } else {
                *cnt -= 1;
            }
        }
    }

    fn is_protected(&self, path: &Path) -> bool {
        let in_recent = self
            .protected_recent
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .any(|p| p == path);
        if in_recent {
            return true;
        }
        self.protected_explicit
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(path)
            .copied()
            .unwrap_or(0)
            > 0
    }

    /// Acquires a per-key mutex so concurrent requests for the same `cache_key` deduplicate.
    pub async fn key_lock(&self, cache_key: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut map = self.inflight.lock().await;
        if let Some(lock) = map.get(cache_key).and_then(|w| w.upgrade()) {
            return lock;
        }
        if map.len() > 256 {
            map.retain(|_, w| w.strong_count() > 0);
        }
        let lock = Arc::new(tokio::sync::Mutex::new(()));
        map.insert(cache_key.to_string(), Arc::downgrade(&lock));
        lock
    }

    /// Looks up a valid cached audio file by `cache_key`, touching `mtime` for LRU.
    pub fn lookup(&self, cache_key: &str) -> Option<PathBuf> {
        for ext in ["mp3", "m4a", "flac"] {
            let candidate = self.dir.join(format!("{cache_key}.{ext}"));
            if !candidate.exists() {
                continue;
            }
            if read_audio_header_ext(&candidate) == Some(ext) {
                if let Ok(file) = std::fs::OpenOptions::new().write(true).open(&candidate) {
                    let _ = file.set_modified(SystemTime::now());
                }
                self.mark_active_path(&candidate);
                return Some(candidate);
            } else {
                let _ = std::fs::remove_file(&candidate);
            }
        }
        None
    }
}

/// Incremental streaming writer for `AudioCacheV2` that writes to a `.tmp` file
/// and atomically commits on completion, or cleans up `.tmp` on abort/drop.
pub struct StreamCacheWriter<'a> {
    cache: &'a AudioCacheV2,
    cache_key: String,
    tmp_path: PathBuf,
    file: Option<tokio::fs::File>,
    header_buf: Vec<u8>,
    detected_ext: Option<&'static str>,
    total_bytes: u64,
    committed: bool,
    _guard: tokio::sync::OwnedMutexGuard<()>,
}

impl<'a> StreamCacheWriter<'a> {
    pub async fn write_chunk(&mut self, chunk: &[u8]) -> Result<(), String> {
        if chunk.is_empty() {
            return Ok(());
        }
        self.total_bytes = self.total_bytes.saturating_add(chunk.len() as u64);
        if self.total_bytes > MAX_AUDIO_FILE_BYTES {
            return Err("Audio payload exceeds maximum cache size".to_string());
        }
        if self.header_buf.len() < 16 {
            let need = (16 - self.header_buf.len()).min(chunk.len());
            self.header_buf.extend_from_slice(&chunk[..need]);
            if self.header_buf.len() >= 12 && self.detected_ext.is_none() {
                self.detected_ext = detect_audio_ext(&self.header_buf);
                if self.detected_ext.is_none() {
                    return Err("Payload is not a supported audio format".to_string());
                }
            }
        }
        if let Some(ref mut file) = self.file {
            file.write_all(chunk)
                .await
                .map_err(|e| format!("Failed writing temp audio file: {e}"))?;
        }
        Ok(())
    }

    pub async fn commit(mut self) -> Result<PathBuf, String> {
        if let Some(mut file) = self.file.take() {
            file.flush()
                .await
                .map_err(|e| format!("Failed flushing temp audio file: {e}"))?;
        }
        let ext = self
            .detected_ext
            .or_else(|| detect_audio_ext(&self.header_buf))
            .ok_or_else(|| "Payload is not a supported audio format".to_string())?;
        if self.total_bytes < 16 * 1024 {
            return Err("Payload too small to cache".to_string());
        }
        let out_path = self.cache.dir.join(format!("{}.{ext}", self.cache_key));
        tokio::fs::rename(&self.tmp_path, &out_path)
            .await
            .map_err(|e| format!("Failed to commit cached audio: {e}"))?;
        self.committed = true;
        self.cache.mark_active_path(&out_path);
        self.cache.cleanup_abandoned_tmp(Duration::from_secs(300));
        self.cache.enforce_limit();
        Ok(out_path)
    }

    pub async fn abort(mut self) {
        self.file.take();
        let _ = tokio::fs::remove_file(&self.tmp_path).await;
        self.committed = true;
    }
}

impl Drop for StreamCacheWriter<'_> {
    fn drop(&mut self) {
        if !self.committed {
            self.file.take();
            let _ = std::fs::remove_file(&self.tmp_path);
        }
    }
}

impl AudioCacheV2 {
    /// Streams an HTTP audio response into a temporary file, validates its magic header,
    /// atomically renames it into place, and enforces the LRU budget.
    pub async fn stream_response_to_cache(
        &self,
        cache_key: &str,
        mut response: reqwest::Response,
    ) -> Result<PathBuf, String> {
        let _ = tokio::fs::create_dir_all(&self.dir).await;
        let seq = self.tmp_seq.fetch_add(1, Ordering::Relaxed);
        let tmp_path = self
            .dir
            .join(format!("{cache_key}.tmp.{}.{seq}", std::process::id()));

        let mut file = tokio::fs::File::create(&tmp_path)
            .await
            .map_err(|e| format!("Failed to create temp audio file: {e}"))?;

        let mut header_buf = Vec::with_capacity(16);
        let mut total_bytes: u64 = 0;
        let mut detected_ext: Option<&'static str> = None;

        loop {
            let chunk_opt = match response.chunk().await {
                Ok(c) => c,
                Err(e) => {
                    drop(file);
                    let _ = tokio::fs::remove_file(&tmp_path).await;
                    return Err(format!("Network stream error: {e}"));
                }
            };
            let Some(chunk) = chunk_opt else {
                break;
            };
            total_bytes = total_bytes.saturating_add(chunk.len() as u64);
            if total_bytes > MAX_AUDIO_FILE_BYTES {
                drop(file);
                let _ = tokio::fs::remove_file(&tmp_path).await;
                return Err("Audio payload exceeds maximum cache size".to_string());
            }
            if header_buf.len() < 16 {
                let need = (16 - header_buf.len()).min(chunk.len());
                header_buf.extend_from_slice(&chunk[..need]);
                if header_buf.len() >= 12 && detected_ext.is_none() {
                    detected_ext = detect_audio_ext(&header_buf);
                    if detected_ext.is_none() {
                        drop(file);
                        let _ = tokio::fs::remove_file(&tmp_path).await;
                        return Err(
                            "Downloaded payload is not a supported audio format".to_string()
                        );
                    }
                }
            }
            if let Err(e) = file.write_all(&chunk).await {
                drop(file);
                let _ = tokio::fs::remove_file(&tmp_path).await;
                return Err(format!("Failed writing temp audio file: {e}"));
            }
        }

        if let Err(e) = file.flush().await {
            drop(file);
            let _ = tokio::fs::remove_file(&tmp_path).await;
            return Err(format!("Failed flushing temp audio file: {e}"));
        }
        drop(file);

        let ext = match detected_ext.or_else(|| detect_audio_ext(&header_buf)) {
            Some(e) => e,
            None => {
                let _ = tokio::fs::remove_file(&tmp_path).await;
                return Err("Downloaded payload is not a supported audio format".to_string());
            }
        };

        let out_path = self.dir.join(format!("{cache_key}.{ext}"));
        if let Err(e) = tokio::fs::rename(&tmp_path, &out_path).await {
            let _ = tokio::fs::remove_file(&tmp_path).await;
            return Err(format!("Failed to commit cached audio: {e}"));
        }

        self.mark_active_path(&out_path);
        self.cleanup_abandoned_tmp(Duration::from_secs(300));
        self.enforce_limit();
        Ok(out_path)
    }

    /// Writes already-buffered bytes atomically into the cache (useful for tests or small fixtures).
    pub fn store_bytes_atomic(&self, cache_key: &str, bytes: &[u8]) -> Result<PathBuf, String> {
        let ext = detect_audio_ext(bytes)
            .ok_or_else(|| "Payload is not a supported audio format".to_string())?;
        let _ = std::fs::create_dir_all(&self.dir);
        let seq = self.tmp_seq.fetch_add(1, Ordering::Relaxed);
        let tmp_path = self
            .dir
            .join(format!("{cache_key}.tmp.{}.{seq}", std::process::id()));
        std::fs::write(&tmp_path, bytes).map_err(|e| format!("Write failed: {e}"))?;
        let out_path = self.dir.join(format!("{cache_key}.{ext}"));
        if let Err(e) = std::fs::rename(&tmp_path, &out_path) {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(format!("Rename failed: {e}"));
        }
        self.mark_active_path(&out_path);
        self.enforce_limit();
        Ok(out_path)
    }

    /// Starts a streaming tee write to a temporary file while chunks are forwarded to a caller/client.
    pub async fn begin_stream_write(
        &self,
        cache_key: &str,
    ) -> Result<StreamCacheWriter<'_>, String> {
        let _ = tokio::fs::create_dir_all(&self.dir).await;
        let lock = self.key_lock(cache_key).await;
        let guard = lock.lock_owned().await;
        let seq = self.tmp_seq.fetch_add(1, Ordering::Relaxed);
        let tmp_path = self
            .dir
            .join(format!("{cache_key}.tmp.{}.{seq}", std::process::id()));
        let file = tokio::fs::File::create(&tmp_path)
            .await
            .map_err(|e| format!("Failed to create temp audio file: {e}"))?;
        Ok(StreamCacheWriter {
            cache: self,
            cache_key: cache_key.to_string(),
            tmp_path,
            file: Some(file),
            header_buf: Vec::with_capacity(16),
            detected_ext: None,
            total_bytes: 0,
            committed: false,
            _guard: guard,
        })
    }

    /// Counts valid cached audio files in `dir`.
    pub fn total_audio_files(&self) -> usize {
        let mut count = 0usize;
        if let Ok(entries) = std::fs::read_dir(&self.dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if matches!(
                    p.extension().and_then(|e| e.to_str()),
                    Some("mp3" | "m4a" | "flac")
                ) {
                    count += 1;
                }
            }
        }
        count
    }

    pub fn total_bytes(&self) -> u64 {
        let mut total: u64 = 0;
        if let Ok(entries) = std::fs::read_dir(&self.dir) {
            for entry in entries.flatten() {
                if let Ok(meta) = entry.metadata() {
                    if meta.is_file() {
                        total = total.saturating_add(meta.len());
                    }
                }
            }
        }
        total
    }

    pub fn clear_all(&self) {
        let _guard = self.evict_lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Ok(entries) = std::fs::read_dir(&self.dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !self.is_protected(&path) {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
    }

    /// Clears account-scoped cache entries without touching unrelated public or other-account entries.
    pub fn clear_account_scope(&self, account_scope: &str) {
        if account_scope.is_empty() {
            return;
        }
        let prefix = format!("{account_scope}_");
        let _guard = self.evict_lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Ok(entries) = std::fs::read_dir(&self.dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    if name.starts_with(&prefix) && !self.is_protected(&path) {
                        let _ = std::fs::remove_file(&path);
                    }
                }
            }
        }
    }

    pub fn cleanup_abandoned_tmp(&self, min_age: Duration) {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return;
        };
        let now = SystemTime::now();
        for entry in entries.flatten() {
            let path = entry.path();
            let is_tmp = path
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.contains(".tmp."))
                .unwrap_or(false);
            if !is_tmp {
                continue;
            }
            if min_age.is_zero() {
                let _ = std::fs::remove_file(path);
            } else if let Ok(meta) = entry.metadata() {
                let age = meta
                    .modified()
                    .ok()
                    .and_then(|m| now.duration_since(m).ok())
                    .unwrap_or_default();
                if age >= min_age {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
    }

    pub fn enforce_limit(&self) {
        let _guard = self.evict_lock.lock().unwrap_or_else(|e| e.into_inner());
        let limit_mb = self.limit_mb.load(Ordering::Relaxed);
        if limit_mb == 0 || limit_mb >= 999_999 {
            return;
        }
        let max_bytes = limit_mb.saturating_mul(1024 * 1024);
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return;
        };

        let mut files: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
        let mut total: u64 = 0;
        for entry in entries.flatten() {
            let path = entry.path();
            let is_tmp = path
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.contains(".tmp."))
                .unwrap_or(false);
            if is_tmp {
                continue;
            }
            if let Ok(meta) = entry.metadata() {
                if meta.is_file() {
                    let sz = meta.len();
                    total = total.saturating_add(sz);
                    let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                    files.push((path, sz, mtime));
                }
            }
        }

        if total <= max_bytes {
            return;
        }
        let target_bytes = max_bytes * 85 / 100;
        files.sort_by_key(|(_, _, t)| *t);
        for (path, sz, _) in files {
            if total <= target_bytes {
                break;
            }
            if self.is_protected(&path) {
                continue;
            }
            if std::fs::remove_file(&path).is_ok() {
                total = total.saturating_sub(sz);
            }
        }
    }
}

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
        cache
            .store_bytes("https://example.com/1.mp3", "audio/mpeg", &payload)
            .await;
        assert!(cache.get_cached("https://example.com/1.mp3").is_some());

        // Second 600 KB pushes total over 1 MB and triggers eviction
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        cache
            .store_bytes("https://example.com/2.mp3", "audio/mpeg", &payload)
            .await;
        assert!(cache.stats().audio_bytes <= 1024 * 1024);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn audio_cache_v2_format_detection_and_header_read() {
        assert_eq!(
            detect_audio_ext(b"fLaC\x00\x00\x00\x22\x10\x00\x10\x00"),
            Some("flac")
        );
        assert_eq!(
            detect_audio_ext(b"\x00\x00\x00\x18ftypM4A \x00\x00"),
            Some("m4a")
        );
        assert_eq!(
            detect_audio_ext(b"ID3\x04\x00\x00\x00\x00\x00\x00\x00\x00"),
            Some("mp3")
        );
        assert_eq!(
            detect_audio_ext(b"\xFF\xFB\x90\x00\x00\x00\x00\x00\x00\x00\x00\x00"),
            Some("mp3")
        );
        assert_eq!(detect_audio_ext(b"<html>not audio</html>"), None);
        assert_eq!(detect_audio_ext(b"short"), None);
    }

    #[test]
    fn audio_cache_v2_atomic_write_lru_and_protection() {
        let dir = std::env::temp_dir().join(format!("flowly_audiov2_lru_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cache = AudioCacheV2::new(dir.clone(), 1); // 1 MB budget

        let mut p = vec![0u8; 400 * 1024]; // 400 KB each
        p[..4].copy_from_slice(b"ID3\x04");
        let path1 = cache.store_bytes_atomic("ym_uid_1_ym_q1_t1", &p).unwrap();
        // Explicitly protect t1 (simulating active playback deck).
        cache.protect_path(path1.clone());

        std::thread::sleep(Duration::from_millis(15));
        let path2 = cache.store_bytes_atomic("ym_uid_1_ym_q1_t2", &p).unwrap();

        std::thread::sleep(Duration::from_millis(15));
        // Push t2 out of the 3-slot recent ring by storing t3 and t4 (total > 1 MB).
        let _path3 = cache.store_bytes_atomic("ym_uid_1_ym_q1_t3", &p).unwrap();
        std::thread::sleep(Duration::from_millis(15));
        let _path4 = cache.store_bytes_atomic("ym_uid_1_ym_q1_t4", &p).unwrap();
        std::thread::sleep(Duration::from_millis(15));
        // Storing t5 shifts the 3-slot recent ring to [t3, t4, t5], so t2 is now unprotected.
        let _path5 = cache.store_bytes_atomic("ym_uid_1_ym_q1_t5", &p).unwrap();

        // Total would be 1.6 MB > 1.0 MB -> LRU must evict unprotected path2, keeping protected path1!
        assert!(
            path1.exists(),
            "protected active playback file must not be evicted"
        );
        assert!(!path2.exists(), "older unprotected file should be evicted");

        cache.unprotect_path(&path1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn audio_cache_v2_account_isolation_and_tmp_cleanup() {
        let dir = std::env::temp_dir().join(format!("flowly_audiov2_iso_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cache = AudioCacheV2::new(dir.clone(), 100);

        let mut mp3 = vec![0u8; 64];
        mp3[..4].copy_from_slice(b"ID3\x04");
        let u1 = cache.store_bytes_atomic("ym_uid_1_ym_q1_10", &mp3).unwrap();
        let u2 = cache.store_bytes_atomic("ym_uid_2_ym_q1_10", &mp3).unwrap();
        let pub_file = cache.store_bytes_atomic("public_direct_abc", &mp3).unwrap();

        // Create an abandoned temp file
        let tmp_file = dir.join("ym_uid_1_ym_q1_99.tmp.123.1");
        std::fs::write(&tmp_file, b"partial").unwrap();
        cache.cleanup_abandoned_tmp(Duration::from_secs(0));
        assert!(!tmp_file.exists());

        cache.unprotect_path(&u1);
        // Clear account 1 only; must preserve account 2 and public direct entry.
        cache.clear_all_unprotected_test_helper();
        let _ = std::fs::remove_dir_all(&dir);

        let cache2 = AudioCacheV2::new(dir.clone(), 100);
        let u1b = cache2
            .store_bytes_atomic("ym_uid_1_ym_q1_10", &mp3)
            .unwrap();
        let u2b = cache2
            .store_bytes_atomic("ym_uid_2_ym_q1_10", &mp3)
            .unwrap();
        let pub_b = cache2
            .store_bytes_atomic("public_direct_abc", &mp3)
            .unwrap();
        // Reset recent ring so u1b isn't pinned
        cache2.mark_active_path(&u2b);
        cache2.mark_active_path(&pub_b);
        cache2.mark_active_path(&dir.join("dummy"));
        cache2.clear_account_scope("ym_uid_1");
        assert!(!u1b.exists());
        assert!(u2b.exists());
        assert!(pub_b.exists());
        let _ = (u1, u2, pub_file);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn audio_cache_v2_inflight_dedup() {
        let dir = std::env::temp_dir().join(format!("flowly_audiov2_dedup_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cache = Arc::new(AudioCacheV2::new(dir.clone(), 50));

        let lock_a = cache.key_lock("ym_uid_1_ym_q1_55").await;
        let lock_b = cache.key_lock("ym_uid_1_ym_q1_55").await;
        assert!(Arc::ptr_eq(&lock_a, &lock_b));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn stream_cache_writer_commits_and_aborts_cleanly() {
        let dir = std::env::temp_dir().join(format!("flowly_stream_writer_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cache = AudioCacheV2::new(dir.clone(), 50);

        // 1. Commit valid MP3 stream
        let mut w = cache.begin_stream_write("ym_u1_q0_100").await.unwrap();
        let mut payload = b"ID3\x03\x00\x00\x00\x00\x00\x00\x00\x00".to_vec();
        payload.resize(20 * 1024, 0xAB);
        w.write_chunk(&payload[..4096]).await.unwrap();
        w.write_chunk(&payload[4096..]).await.unwrap();
        let committed = w.commit().await.unwrap();
        assert!(committed.exists());
        assert_eq!(cache.lookup("ym_u1_q0_100"), Some(committed.clone()));

        // 2. Abort leaves no .tmp and no entry
        let mut w2 = cache.begin_stream_write("ym_u1_q0_200").await.unwrap();
        w2.write_chunk(&payload[..4096]).await.unwrap();
        w2.abort().await;
        assert!(cache.lookup("ym_u1_q0_200").is_none());
        let has_tmp = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().contains(".tmp."));
        assert!(!has_tmp);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn stream_cache_writer_concurrent_read_and_write() {
        let dir = std::env::temp_dir().join(format!("flowly_stream_rw_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cache = Arc::new(AudioCacheV2::new(dir.clone(), 50));

        let mut payload = b"ID3\x03\x00\x00\x00\x00\x00\x00\x00\x00".to_vec();
        payload.resize(20 * 1024, 0xCD);
        let existing = cache.store_bytes_atomic("ym_u1_q0_rw", &payload).unwrap();

        // Open existing file for reading (simulating Windows active playback lock)
        let _reader = std::fs::File::open(&existing).unwrap();

        let cache_w = Arc::clone(&cache);
        let writer_task = tokio::spawn(async move {
            let mut w = cache_w.begin_stream_write("ym_u1_q0_other").await.unwrap();
            let mut p2 = b"fLaC\x00\x00\x00\x22\x00\x00\x00\x00".to_vec();
            p2.resize(20 * 1024, 0x11);
            w.write_chunk(&p2).await.unwrap();
            w.commit().await.unwrap()
        });
        let other = writer_task.await.unwrap();
        assert!(other.exists());
        assert!(cache.lookup("ym_u1_q0_rw").is_some());

        drop(_reader);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn audio_cache_v2_refcounted_protection() {
        let dir = std::env::temp_dir().join(format!("flowly_refcnt_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cache = AudioCacheV2::new(dir.clone(), 50);
        let mut payload = b"fLaC\x00\x00\x00\x22\x00\x00\x00\x00".to_vec();
        payload.resize(20 * 1024, 0x33);
        let p = cache.store_bytes_atomic("ym_u1_q2_flac", &payload).unwrap();
        cache
            .protected_recent
            .lock()
            .unwrap()
            .clear();

        cache.protect_path(p.clone());
        cache.protect_path(p.clone());
        cache.unprotect_path(&p);
        // Still protected because refcount == 1
        cache.clear_all();
        assert!(p.exists());

        cache.unprotect_path(&p);
        // Now unprotected (refcount == 0)
        cache.clear_all();
        assert!(!p.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn detect_audio_ext_handles_padded_ugc_mp3_and_wav_ogg() {
        let mut padded_mp3 = vec![0u8; 64];
        padded_mp3.extend_from_slice(&[0xFF, 0xFB, 0x90, 0x00, 0x00, 0x00]);
        assert_eq!(detect_audio_ext(&padded_mp3), Some("mp3"));

        let mut id3_offset = vec![0u8; 32];
        id3_offset.extend_from_slice(b"ID3\x03\x00\x00\x00\x00\x00\x00");
        assert_eq!(detect_audio_ext(&id3_offset), Some("mp3"));

        assert_eq!(detect_audio_ext(b"OggS\x00\x02\x00\x00\x00\x00\x00\x00"), Some("ogg"));
        assert_eq!(detect_audio_ext(b"RIFF\x24\x00\x00\x00WAVE"), Some("wav"));
    }
}

#[cfg(test)]
impl AudioCacheV2 {
    fn clear_all_unprotected_test_helper(&self) {
        self.protected_recent
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.clear_all();
    }
}
