use async_trait::async_trait;
use reqwest::Client;

use crate::lyrics_v2::models::{CanonicalTrackIdentity, LyricsDocument, LyricsFetchOptions};

#[derive(Debug, Clone)]
pub struct LyricsQuery {
    pub identity: CanonicalTrackIdentity,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_sec: u32,
    pub options: LyricsFetchOptions,
}

#[derive(Debug, Clone)]
pub enum ProviderOutcome {
    Found(LyricsDocument),
    Instrumental { source: String, confidence: f32 },
    NotFound,
}

#[derive(Debug, thiserror::Error)]
pub enum LyricsProviderError {
    #[error("temporary network/server failure: {0}")]
    Temporary(String),
    #[error("invalid response payload: {0}")]
    InvalidResponse(String),
}

#[async_trait]
pub trait LyricsProvider: Send + Sync {
    fn id(&self) -> &'static str;
    fn priority(&self) -> u8;
    fn supports_word_sync(&self) -> bool {
        false
    }

    async fn fetch(
        &self,
        client: &Client,
        query: &LyricsQuery,
    ) -> Result<ProviderOutcome, LyricsProviderError>;
}
