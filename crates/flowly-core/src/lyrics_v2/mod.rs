pub mod cache;
pub mod engine;
pub mod matching;
pub mod models;
pub mod provider;
#[cfg(test)]
mod tests;

pub use cache::{LyricsCacheStore, UserLyricsOffsetStore};
pub use engine::{LyricsEngine, LyricsFetchToken};
pub use matching::{score_candidate, LyricsCandidateMeta, MIN_CONFIDENCE_THRESHOLD};
pub use models::{
    CanonicalTrackIdentity, LyricsDocument, LyricsFetchOptions, LyricsLine, LyricsResultState,
    LyricsSyncType, LyricsWord, LYRICS_CACHE_SCHEMA_VERSION,
};
pub use provider::{LyricsProvider, LyricsProviderError, LyricsQuery, ProviderOutcome};
