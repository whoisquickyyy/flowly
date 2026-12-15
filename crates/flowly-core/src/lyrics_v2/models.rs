use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::lyrics_v2::matching::{clean_title, normalize_text, primary_artist};
use crate::models::{SourceKind, Track};

pub const LYRICS_CACHE_SCHEMA_VERSION: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LyricsSyncType {
    None,
    LineSynced,
    WordSynced,
    Instrumental,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LyricsResultState {
    Found,
    Instrumental,
    NotFound,
    TemporaryFailure,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricsWord {
    pub start_ms: u64,
    pub end_ms: Option<u64>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricsLine {
    pub start_ms: Option<u64>,
    pub end_ms: Option<u64>,
    pub text: String,
    #[serde(default)]
    pub words: Vec<LyricsWord>,
    #[serde(default)]
    pub is_instrumental_break: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricsDocument {
    pub schema_version: u32,
    pub canonical_key: String,
    pub sync_type: LyricsSyncType,
    pub state: LyricsResultState,
    pub source: String,
    pub confidence: f32,
    /// Provider-reported or source-specific sync offset (kept separate from user offset and visual lookahead).
    pub provider_offset_ms: i32,
    pub language: Option<String>,
    pub lines: Vec<LyricsLine>,
    pub cached_at_epoch_ms: u64,
}

impl LyricsDocument {
    pub fn temporary_failure(canonical_key: String, source: impl Into<String>) -> Self {
        Self {
            schema_version: LYRICS_CACHE_SCHEMA_VERSION,
            canonical_key,
            sync_type: LyricsSyncType::None,
            state: LyricsResultState::TemporaryFailure,
            source: source.into(),
            confidence: 0.0,
            provider_offset_ms: 0,
            language: None,
            lines: Vec::new(),
            cached_at_epoch_ms: 0,
        }
    }

    pub fn not_found(canonical_key: String, now_ms: u64) -> Self {
        Self {
            schema_version: LYRICS_CACHE_SCHEMA_VERSION,
            canonical_key,
            sync_type: LyricsSyncType::None,
            state: LyricsResultState::NotFound,
            source: "Не найдено".into(),
            confidence: 0.0,
            provider_offset_ms: 0,
            language: None,
            lines: Vec::new(),
            cached_at_epoch_ms: now_ms,
        }
    }

    pub fn instrumental(
        canonical_key: String,
        source: impl Into<String>,
        confidence: f32,
        now_ms: u64,
    ) -> Self {
        Self {
            schema_version: LYRICS_CACHE_SCHEMA_VERSION,
            canonical_key,
            sync_type: LyricsSyncType::Instrumental,
            state: LyricsResultState::Instrumental,
            source: source.into(),
            confidence,
            provider_offset_ms: 0,
            language: None,
            lines: Vec::new(),
            cached_at_epoch_ms: now_ms,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricsFetchOptions {
    pub prefer_word_sync: bool,
    pub allow_network: bool,
    pub force_refresh: bool,
    pub provider_mode: String,
}

impl Default for LyricsFetchOptions {
    fn default() -> Self {
        Self {
            prefer_word_sync: true,
            allow_network: true,
            force_refresh: false,
            provider_mode: "auto".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CanonicalTrackIdentity {
    pub source_kind: SourceKind,
    pub source_track_id: String,
    pub normalized_artist: String,
    pub normalized_title: String,
    pub duration_sec: u32,
}

impl CanonicalTrackIdentity {
    pub fn from_track(track: &Track) -> Self {
        let source_prefix = match track.source {
            SourceKind::Yandex => "ym",
            SourceKind::SoundCloud => "sc",
            SourceKind::Local => "local",
        };
        let raw_id = track
            .id
            .strip_prefix("ym:")
            .or_else(|| track.id.strip_prefix("sc:"))
            .unwrap_or(&track.id);

        let canonical_id = if track.id.starts_with("ym:") || track.id.starts_with("sc:") {
            track.id.clone()
        } else {
            format!("{source_prefix}:{raw_id}")
        };

        Self {
            source_kind: track.source,
            source_track_id: canonical_id,
            normalized_artist: normalize_text(&primary_artist(&track.artist)),
            normalized_title: normalize_text(&clean_title(&track.title)),
            duration_sec: track.duration,
        }
    }

    /// Stable provider-aware track key (used for persistent user offset storage).
    pub fn track_key(&self) -> String {
        if self.source_kind != SourceKind::Local && !self.source_track_id.is_empty() {
            self.source_track_id.clone()
        } else {
            format!(
                "local:{}:{}:{}",
                self.normalized_artist, self.normalized_title, self.duration_sec
            )
        }
    }

    /// Versioned cache key incorporating canonical track identity, schema version, and fetch options.
    pub fn cache_key(&self, options: &LyricsFetchOptions) -> String {
        let raw = format!(
            "v{}|{}|{}|{}|{}|mode={}|word={}",
            LYRICS_CACHE_SCHEMA_VERSION,
            self.track_key(),
            self.normalized_artist,
            self.normalized_title,
            self.duration_sec,
            options.provider_mode,
            options.prefer_word_sync
        );
        let digest = Sha256::digest(raw.as_bytes());
        hex_encode(&digest)
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}
