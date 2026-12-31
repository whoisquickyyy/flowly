use std::path::{Path, PathBuf};
use std::sync::Arc;

use flowly_core::lyrics_v2::cache::now_epoch_ms;
use flowly_core::lyrics_v2::parsers::{parse_lrc, parse_plain};
use flowly_core::lyrics_v2::providers_impl::{
    BetterLyricsProvider, BiniLyricsProvider, KugouProvider, LrcRedProvider, LrclibProvider,
    LyricsPlusProvider, YandexLyricsProvider,
};
use flowly_core::lyrics_v2::{
    CanonicalTrackIdentity, LyricsDocument, LyricsEngine, LyricsResultState, LyricsSyncType,
    LYRICS_CACHE_SCHEMA_VERSION,
};
use lofty::prelude::{Accessor, ItemKey, TagExt, TaggedFileExt};
use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;

use crate::models::{SourceKind, Track};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricsWord {
    pub time_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_ms: Option<u64>,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricsLine {
    pub time_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_ms: Option<u64>,
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<LyricsWord>,
    #[serde(default)]
    pub is_instrumental_break: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricsResponse {
    pub synced: bool,
    pub source: String,
    pub lines: Vec<LyricsLine>,
    #[serde(default)]
    pub sync_type: Option<LyricsSyncType>,
    #[serde(default)]
    pub state: Option<LyricsResultState>,
    #[serde(default)]
    pub confidence: Option<f32>,
    #[serde(default)]
    pub provider_offset_ms: i32,
    #[serde(default)]
    pub user_offset_ms: i32,
    #[serde(default)]
    pub canonical_key: Option<String>,
}

pub fn build_desktop_lyrics_engine(
    data_dir: &Path,
    lyrics_token: Arc<RwLock<Option<String>>>,
) -> Arc<LyricsEngine> {
    let cache_dir = data_dir.join("lyrics_v2_cache");
    Arc::new(LyricsEngine::new(
        data_dir,
        &cache_dir,
        vec![
            Arc::new(YandexLyricsProvider::new(lyrics_token)),
            Arc::new(LrclibProvider::default()),
            Arc::new(KugouProvider::default()),
            Arc::new(LrcRedProvider::default()),
            Arc::new(BiniLyricsProvider::default()),
            Arc::new(LyricsPlusProvider::default()),
            Arc::new(BetterLyricsProvider::apple()),
            Arc::new(BetterLyricsProvider::qq()),
        ],
    ))
}

fn local_audio_path(track: &Track) -> Option<PathBuf> {
    if track.source != SourceKind::Local {
        return None;
    }
    let raw = track.playback_url.as_deref()?;
    let path_str = raw.strip_prefix("local://").unwrap_or(raw);
    if path_str.trim().is_empty() {
        return None;
    }
    Some(PathBuf::from(path_str))
}

/// Loads sidecar `.lrc` or embedded audio metadata lyrics for local files.
pub fn try_load_local_lyrics(track: &Track) -> Option<LyricsDocument> {
    let audio_path = local_audio_path(track)?;
    let canonical_key = CanonicalTrackIdentity::from_track(track).track_key();

    // 1. Sidecar .lrc file next to audio file
    let lrc_path = audio_path.with_extension("lrc");
    if lrc_path.is_file() {
        if let Ok(raw) = std::fs::read_to_string(&lrc_path) {
            let parsed = parse_lrc(&raw);
            if !parsed.lines.is_empty() {
                return Some(LyricsDocument {
                    schema_version: LYRICS_CACHE_SCHEMA_VERSION,
                    canonical_key,
                    sync_type: parsed.sync_type,
                    state: LyricsResultState::Found,
                    source: "Local LRC".to_string(),
                    confidence: 1.0,
                    provider_offset_ms: parsed.provider_offset_ms,
                    language: None,
                    lines: parsed.lines,
                    cached_at_epoch_ms: now_epoch_ms(),
                });
            }
        }
    }

    // 2. Embedded lyrics tag via lofty (USLT / SYLT / LYRICS)
    if audio_path.is_file() {
        if let Ok(tagged) = lofty::read_from_path(&audio_path) {
            if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
                let raw_lyrics = tag
                    .get_string(&ItemKey::Lyrics)
                    .map(|s| s.to_string())
                    .or_else(|| tag.comment().map(|c| c.to_string()).filter(|c| c.contains('[') && c.lines().count() > 3));
                if let Some(raw) = raw_lyrics {
                    let parsed = parse_lrc(&raw);
                    let parsed = if !parsed.lines.is_empty() && parsed.sync_type != LyricsSyncType::None {
                        parsed
                    } else {
                        parse_plain(&raw)
                    };
                    if !parsed.lines.is_empty() {
                        return Some(LyricsDocument {
                            schema_version: LYRICS_CACHE_SCHEMA_VERSION,
                            canonical_key,
                            sync_type: parsed.sync_type,
                            state: LyricsResultState::Found,
                            source: "Embedded Tags".to_string(),
                            confidence: 1.0,
                            provider_offset_ms: parsed.provider_offset_ms,
                            language: None,
                            lines: parsed.lines,
                            cached_at_epoch_ms: now_epoch_ms(),
                        });
                    }
                }
            }
        }
    }

    None
}

pub fn document_to_response(doc: &LyricsDocument, user_offset_ms: i32) -> LyricsResponse {
    let synced = matches!(
        doc.sync_type,
        LyricsSyncType::LineSynced | LyricsSyncType::WordSynced
    );
    let lines = doc
        .lines
        .iter()
        .map(|l| LyricsLine {
            time_ms: l.start_ms,
            end_ms: l.end_ms,
            text: l.text.clone(),
            words: if doc.sync_type == LyricsSyncType::WordSynced {
                l.words
                    .iter()
                    .map(|w| LyricsWord {
                        time_ms: w.start_ms,
                        end_ms: w.end_ms,
                        text: w.text.clone(),
                    })
                    .collect()
            } else {
                Vec::new()
            },
            is_instrumental_break: l.is_instrumental_break,
        })
        .collect();

    LyricsResponse {
        synced,
        source: doc.source.clone(),
        lines,
        sync_type: Some(doc.sync_type),
        state: Some(doc.state),
        confidence: Some(doc.confidence),
        provider_offset_ms: doc.provider_offset_ms,
        user_offset_ms,
        canonical_key: Some(doc.canonical_key.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flowly_core::lyrics_v2::models::{LyricsLine as CoreLine, LyricsWord as CoreWord};

    fn dummy_local_track(path: &Path) -> Track {
        Track {
            id: "local:test".to_string(),
            title: "Song".to_string(),
            artist: "Artist".to_string(),
            album: "Album".to_string(),
            artwork: String::new(),
            duration: 180,
            source: SourceKind::Local,
            genre: None,
            release_year: None,
            playback_url: Some(format!("local://{}", path.to_string_lossy())),
            external_url: String::new(),
            audio_quality: None,
            rating: None,
            accent_color: "#a855f7".to_string(),
            background_video_url: None,
            version: None,
            disc: None,
        }
    }

    #[test]
    fn loads_sidecar_lrc_for_local_track() {
        let dir = std::env::temp_dir().join(format!("flowly_local_lrc_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let audio = dir.join("track.flac");
        let lrc = dir.join("track.lrc");
        std::fs::write(&audio, b"dummy").unwrap();
        std::fs::write(&lrc, "[00:05.00]First line\n[00:10.50]Second line\n").unwrap();

        let track = dummy_local_track(&audio);
        let doc = try_load_local_lyrics(&track).expect("must load sidecar .lrc");
        assert_eq!(doc.source, "Local LRC");
        assert_eq!(doc.sync_type, LyricsSyncType::LineSynced);
        assert_eq!(doc.lines.len(), 2);
        assert_eq!(doc.lines[0].start_ms, Some(5000));

        let resp = document_to_response(&doc, -250);
        assert!(resp.synced);
        assert_eq!(resp.user_offset_ms, -250);
        assert!(resp.lines[0].words.is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn document_to_response_never_fakes_word_sync_for_line_synced() {
        let doc = LyricsDocument {
            schema_version: LYRICS_CACHE_SCHEMA_VERSION,
            canonical_key: "k1".to_string(),
            sync_type: LyricsSyncType::LineSynced,
            state: LyricsResultState::Found,
            source: "LRCLib".to_string(),
            confidence: 0.9,
            provider_offset_ms: 100,
            language: None,
            lines: vec![CoreLine {
                start_ms: Some(1000),
                end_ms: Some(3000),
                text: "Hello world".to_string(),
                words: vec![CoreWord {
                    start_ms: 1000,
                    end_ms: Some(2000),
                    text: "Hello".to_string(),
                }],
                is_instrumental_break: false,
            }],
            cached_at_epoch_ms: 1,
        };
        let resp = document_to_response(&doc, 0);
        assert!(resp.synced);
        assert_eq!(resp.sync_type, Some(LyricsSyncType::LineSynced));
        assert!(resp.lines[0].words.is_empty());
    }
}
