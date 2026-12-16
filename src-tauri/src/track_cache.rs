use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::SystemTime;

pub use flowly_core::track_cache::{AudioCacheV2, StreamCacheWriter};

const DEFAULT_CACHE_LIMIT_MB: u64 = 1024; // 1 GB по умолчанию

#[derive(Clone)]
pub struct TrackCache {
    dir: PathBuf,
    app_data_dir: PathBuf,
    enabled: Arc<AtomicBool>,
    limit_mb: Arc<AtomicU64>,
    v2: Arc<AudioCacheV2>,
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

fn mime_from_path(path: &Path) -> String {
    match path.extension().and_then(|e| e.to_str()) {
        Some("flac") => "audio/flac".to_string(),
        Some("m4a") => "audio/mp4".to_string(),
        _ => "audio/mpeg".to_string(),
    }
}

fn sanitize_segment(s: &str) -> String {
    let out: String = s
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if out.is_empty() {
        "default".to_string()
    } else {
        out
    }
}

impl TrackCache {
    pub fn new_with_dir(app_data_dir: &Path, custom_dir: Option<&Path>) -> Self {
        let dir = custom_dir
            .map(|p| p.join("track_cache"))
            .unwrap_or_else(|| app_data_dir.join("track_cache"));
        let _ = std::fs::create_dir_all(&dir);
        let v2 = Arc::new(AudioCacheV2::new(dir.clone(), DEFAULT_CACHE_LIMIT_MB));
        Self {
            dir,
            app_data_dir: app_data_dir.to_path_buf(),
            enabled: Arc::new(AtomicBool::new(true)),
            limit_mb: Arc::new(AtomicU64::new(DEFAULT_CACHE_LIMIT_MB)),
            v2,
        }
    }

    pub fn new(app_data_dir: &Path) -> Self {
        Self::new_with_dir(app_data_dir, None)
    }

    pub fn v2(&self) -> &Arc<AudioCacheV2> {
        &self.v2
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
            self.v2.set_limit_mb(mb);
            self.enforce_legacy_limit();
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
                        if matches!(
                            entry.path().extension().and_then(|e| e.to_str()),
                            Some("bin" | "mp3" | "m4a" | "flac")
                        ) {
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
        self.v2.clear_all();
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

    /// Builds an isolated AudioCacheV2 key scoped by provider, account, quality, and URL/ID.
    pub fn scoped_key(source: &str, account_scope: &str, quality: u8, url_or_id: &str) -> String {
        format!(
            "v2_{}_{}_q{}_{}",
            sanitize_segment(source),
            sanitize_segment(account_scope),
            quality,
            Self::key_hash(url_or_id)
        )
    }

    pub fn entry_paths(&self, cache_key: &str) -> (PathBuf, PathBuf) {
        let h = Self::key_hash(cache_key);
        (
            self.dir.join(format!("{}.bin", h)),
            self.dir.join(format!("{}.mime", h)),
        )
    }

    pub fn protect_path(&self, path: PathBuf) {
        self.v2.protect_path(path);
    }

    pub fn unprotect_path(&self, path: &Path) {
        self.v2.unprotect_path(path);
    }

    pub fn protect_guard(&self, path: PathBuf) -> ProtectedPathGuard {
        self.v2.protect_path(path.clone());
        ProtectedPathGuard {
            v2: Arc::clone(&self.v2),
            path,
        }
    }

    /// Looks up a cached file in AudioCacheV2 first (by `scoped_key`), and only falls back
    /// to legacy `.bin`/`.mime` format (by `legacy_key`) when `allow_legacy` is true
    /// (i.e. default quality 0 and initial account epoch), keeping accounts/qualities isolated.
    pub fn get_cached_scoped(
        &self,
        scoped_key: &str,
        legacy_key: &str,
        allow_legacy: bool,
    ) -> Option<(PathBuf, String)> {
        if !self.is_enabled() {
            return None;
        }
        if let Some(path) = self.v2.lookup(scoped_key) {
            let mime = mime_from_path(&path);
            return Some((path, mime));
        }
        if !allow_legacy {
            return None;
        }
        self.get_legacy_cached(legacy_key)
    }

    fn get_legacy_cached(&self, cache_key: &str) -> Option<(PathBuf, String)> {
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
        self.v2.mark_active_path(&bin);
        Some((bin, mime))
    }

    pub fn get_cached(&self, cache_key: &str) -> Option<(PathBuf, String)> {
        if !self.is_enabled() {
            return None;
        }
        let v2_key = format!("v2_pub_{}", Self::key_hash(cache_key));
        if let Some(path) = self.v2.lookup(&v2_key) {
            let mime = mime_from_path(&path);
            return Some((path, mime));
        }
        self.get_legacy_cached(cache_key)
    }

    /// Attempts to start a non-blocking streaming tee write for `scoped_key`.
    /// Returns `None` if cache is disabled or another request is already writing this key.
    pub async fn try_begin_stream_write(&self, scoped_key: &str) -> Option<StreamCacheWriter<'_>> {
        if !self.is_enabled() {
            return None;
        }
        let lock = self.v2.key_lock(scoped_key).await;
        if lock.try_lock().is_err() {
            return None;
        }
        self.v2.begin_stream_write(scoped_key).await.ok()
    }

    pub async fn store_bytes(&self, cache_key: &str, mime: &str, data: &[u8]) {
        if !self.is_enabled() || data.len() < 16 * 1024 || data.len() > 60 * 1024 * 1024 {
            return;
        }
        let v2_key = format!("v2_pub_{}", Self::key_hash(cache_key));
        if self.v2.store_bytes_atomic(&v2_key, data).is_ok() {
            return;
        }
        let (bin, mime_file) = self.entry_paths(cache_key);
        let tmp = bin.with_extension("tmp");
        if tokio::fs::write(&tmp, data).await.is_ok() {
            let _ = tokio::fs::write(&mime_file, mime.as_bytes()).await;
            let _ = tokio::fs::rename(&tmp, &bin).await;
            self.enforce_legacy_limit();
        }
    }

    fn enforce_legacy_limit(&self) {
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
                let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                total += sz;
                files.push((path, sz, mtime));
            }
        }
        let limit_bytes = self.limit_mb.load(Ordering::Relaxed) * 1024 * 1024;
        if limit_bytes == 0 || total <= limit_bytes {
            return;
        }
        files.sort_by_key(|(_, _, t)| *t);
        for (path, sz, _) in files {
            if total <= limit_bytes {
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
        let mut payload = b"ID3\x03\x00\x00\x00\x00\x00\x00\x00\x00".to_vec();
        payload.resize(32 * 1024, 0xAB);

        cache
            .store_bytes("https://example.com/a.mp3", "audio/mpeg", &payload)
            .await;
        let hit = cache.get_cached("https://example.com/a.mp3");
        assert!(hit.is_some());
        let (path, mime) = hit.unwrap();
        assert_eq!(mime, "audio/mpeg");
        assert_eq!(std::fs::read(&path).unwrap().len(), payload.len());

        cache.clear_audio();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn preserves_legacy_bin_and_mime_cache_alongside_v2() {
        let dir = std::env::temp_dir().join(format!("flowly_legacy_cache_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cache = TrackCache::new(&dir);
        let legacy_url = "https://legacy.example/track.mp3";
        let (bin, mime_file) = cache.entry_paths(legacy_url);
        let payload = vec![0x55u8; 24 * 1024];
        std::fs::write(&bin, &payload).unwrap();
        std::fs::write(&mime_file, b"audio/mp4").unwrap();

        let hit = cache.get_cached_scoped("v2_yandex_u1_q0_abc", legacy_url, true);
        assert!(hit.is_some());
        let (found_path, found_mime) = hit.unwrap();
        assert_eq!(found_path, bin);
        assert_eq!(found_mime, "audio/mp4");
        assert!(cache.stats().audio_files >= 1);

        // Must NOT leak legacy cache when quality > 0 or account was switched (allow_legacy = false)
        assert!(cache
            .get_cached_scoped("v2_yandex_u1_q2_abc", legacy_url, false)
            .is_none());
        assert!(cache
            .get_cached_scoped("v2_yandex_u2_q0_abc", legacy_url, false)
            .is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }
}

pub struct ProtectedPathGuard {
    v2: Arc<AudioCacheV2>,
    path: PathBuf,
}

impl Drop for ProtectedPathGuard {
    fn drop(&mut self) {
        self.v2.unprotect_path(&self.path);
    }
}
