use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::Arc;

use symphonia::core::io::MediaSource;

use crate::EngineError;

/// Readiness metadata for progressive/streaming sources (`AudioCacheV2` / HTTP).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamReadiness {
    pub available_bytes: u64,
    pub total_bytes: Option<u64>,
    pub is_complete: bool,
}

/// Abstract streaming audio source so `flowly-audio` can stream from local files,
/// progressive `AudioCacheV2` `.part` files, or HTTP Range streams without loading
/// the entire track into RAM.
pub enum AudioSourceKind {
    LocalFile(PathBuf),
    Custom {
        extension_hint: Option<String>,
        source: Box<dyn StreamingMediaSource>,
    },
}

pub trait StreamingMediaSource: MediaSource + Send + Sync {
    fn readiness(&self) -> StreamReadiness;

    /// Optionally create a fresh stream handle positioned at byte 0 so
    /// `NativeAudioEngine` can reopen custom/HTTP streams on device switches.
    fn reopen_source(&self) -> Option<Box<dyn StreamingMediaSource>> {
        None
    }
}

pub struct LocalFileSource {
    file: File,
    byte_len: u64,
}

impl LocalFileSource {
    pub fn open(path: &PathBuf) -> Result<Self, EngineError> {
        let file = File::open(path).map_err(|e| EngineError::Io(e.to_string()))?;
        let byte_len = file
            .metadata()
            .map(|m| m.len())
            .map_err(|e| EngineError::Io(e.to_string()))?;
        Ok(Self { file, byte_len })
    }
}

impl Read for LocalFileSource {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.file.read(buf)
    }
}

impl Seek for LocalFileSource {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        self.file.seek(pos)
    }
}

impl MediaSource for LocalFileSource {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.byte_len)
    }
}

impl StreamingMediaSource for LocalFileSource {
    fn readiness(&self) -> StreamReadiness {
        StreamReadiness {
            available_bytes: self.byte_len,
            total_bytes: Some(self.byte_len),
            is_complete: true,
        }
    }
}

/// Progressive byte-range readiness handle for future `AudioCacheV2` / HTTP
/// integration (PC 7.5.4). Allows Symphonia to stream while downloading.
#[derive(Debug, Clone)]
pub struct ProgressiveReadinessHandle {
    pub available_bytes: Arc<std::sync::atomic::AtomicU64>,
    pub total_bytes: Option<u64>,
    pub complete: Arc<std::sync::atomic::AtomicBool>,
}

impl ProgressiveReadinessHandle {
    pub fn snapshot(&self) -> StreamReadiness {
        StreamReadiness {
            available_bytes: self
                .available_bytes
                .load(std::sync::atomic::Ordering::Acquire),
            total_bytes: self.total_bytes,
            is_complete: self.complete.load(std::sync::atomic::Ordering::Acquire),
        }
    }
}

pub fn open_media_source(
    kind: AudioSourceKind,
) -> Result<(Box<dyn MediaSource>, Option<String>), EngineError> {
    match kind {
        AudioSourceKind::LocalFile(path) => {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_string());
            let src = LocalFileSource::open(&path)?;
            Ok((Box::new(src), ext))
        }
        AudioSourceKind::Custom {
            extension_hint,
            source,
        } => Ok((source, extension_hint)),
    }
}
