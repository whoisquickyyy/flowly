use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use reqwest::Client;
use tokio::sync::oneshot;

use crate::lyrics_v2::cache::{now_epoch_ms, LyricsCacheStore, UserLyricsOffsetStore};
use crate::lyrics_v2::engine::{LyricsEngine, LyricsFetchToken};
use crate::lyrics_v2::matching::{score_candidate, LyricsCandidateMeta, MIN_CONFIDENCE_THRESHOLD};
use crate::lyrics_v2::models::{
    CanonicalTrackIdentity, LyricsDocument, LyricsFetchOptions, LyricsLine, LyricsResultState,
    LyricsSyncType, LyricsWord, LYRICS_CACHE_SCHEMA_VERSION,
};
use crate::lyrics_v2::provider::{
    LyricsProvider, LyricsProviderError, LyricsQuery, ProviderOutcome,
};
use crate::models::{SourceKind, Track};

fn sample_track(id: &str, title: &str, artist: &str, duration: u32) -> Track {
    Track {
        id: id.to_string(),
        title: title.to_string(),
        artist: artist.to_string(),
        album: "Album".to_string(),
        artwork: String::new(),
        duration,
        source: SourceKind::Yandex,
        genre: None,
        release_year: None,
        playback_url: None,
        external_url: String::new(),
        audio_quality: None,
        rating: None,
        accent_color: "#FF2D55".to_string(),
        background_video_url: None,
    }
}

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir =
        std::env::temp_dir().join(format!("flowly_lyrics_v2_test_{}_{}", name, now_epoch_ms()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

struct MockProvider {
    id: &'static str,
    priority: u8,
    word_sync: bool,
    delay: Duration,
    calls: Arc<AtomicUsize>,
    behavior: MockBehavior,
}

enum MockBehavior {
    LineSynced,
    WordSynced,
    Instrumental,
    NotFound,
    TemporaryError,
}

#[async_trait]
impl LyricsProvider for MockProvider {
    fn id(&self) -> &'static str {
        self.id
    }

    fn priority(&self) -> u8 {
        self.priority
    }

    fn supports_word_sync(&self) -> bool {
        self.word_sync
    }

    async fn fetch(
        &self,
        _client: &Client,
        query: &LyricsQuery,
    ) -> Result<ProviderOutcome, LyricsProviderError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if !self.delay.is_zero() {
            tokio::time::sleep(self.delay).await;
        }
        match self.behavior {
            MockBehavior::LineSynced => Ok(ProviderOutcome::Found(LyricsDocument {
                schema_version: LYRICS_CACHE_SCHEMA_VERSION,
                canonical_key: query.identity.cache_key(&query.options),
                sync_type: LyricsSyncType::LineSynced,
                state: LyricsResultState::Found,
                source: self.id.to_string(),
                confidence: 0.95,
                provider_offset_ms: 120,
                language: Some("en".into()),
                lines: vec![LyricsLine {
                    start_ms: Some(1000),
                    end_ms: Some(3000),
                    text: "Hello world".into(),
                    words: Vec::new(),
                    is_instrumental_break: false,
                }],
                cached_at_epoch_ms: now_epoch_ms(),
            })),
            MockBehavior::WordSynced => Ok(ProviderOutcome::Found(LyricsDocument {
                schema_version: LYRICS_CACHE_SCHEMA_VERSION,
                canonical_key: query.identity.cache_key(&query.options),
                sync_type: LyricsSyncType::WordSynced,
                state: LyricsResultState::Found,
                source: self.id.to_string(),
                confidence: 0.98,
                provider_offset_ms: 0,
                language: Some("en".into()),
                lines: vec![LyricsLine {
                    start_ms: Some(1000),
                    end_ms: Some(3000),
                    text: "Hello world".into(),
                    words: vec![
                        LyricsWord {
                            start_ms: 1000,
                            end_ms: Some(1800),
                            text: "Hello".into(),
                        },
                        LyricsWord {
                            start_ms: 1900,
                            end_ms: Some(2900),
                            text: "world".into(),
                        },
                    ],
                    is_instrumental_break: false,
                }],
                cached_at_epoch_ms: now_epoch_ms(),
            })),
            MockBehavior::Instrumental => Ok(ProviderOutcome::Instrumental {
                source: self.id.to_string(),
                confidence: 0.99,
            }),
            MockBehavior::NotFound => Ok(ProviderOutcome::NotFound),
            MockBehavior::TemporaryError => {
                Err(LyricsProviderError::Temporary("503 upstream".into()))
            }
        }
    }
}

#[test]
fn canonical_identity_and_cache_key_incorporate_provider_and_options() {
    let t1 = sample_track("ym:12345", "Trip (Remaster)", "Yung Lean", 180);
    let t2 = sample_track("sc:12345", "Trip (Remaster)", "Yung Lean", 180);

    let id1 = CanonicalTrackIdentity::from_track(&t1);
    let id2 = CanonicalTrackIdentity::from_track(&t2);
    assert_ne!(id1.track_key(), id2.track_key());

    let opt_a = LyricsFetchOptions {
        prefer_word_sync: true,
        ..Default::default()
    };
    let opt_b = LyricsFetchOptions {
        prefer_word_sync: false,
        ..Default::default()
    };
    assert_ne!(id1.cache_key(&opt_a), id1.cache_key(&opt_b));
}

#[test]
fn unified_confidence_scoring_enforces_duration_thresholds() {
    let exact = LyricsCandidateMeta {
        title: "Trip".into(),
        artist: "Yung Lean".into(),
        duration_sec: Some(181),
    };
    let exact_score = score_candidate("Trip", "Yung Lean", 180, &exact);
    assert!(exact_score >= 0.95, "expected >= 0.95, got {exact_score}");

    let borderline = LyricsCandidateMeta {
        title: "Trip".into(),
        artist: "Yung Lean".into(),
        duration_sec: Some(185),
    };
    let border_score = score_candidate("Trip", "Yung Lean", 180, &borderline);
    assert!(
        border_score >= MIN_CONFIDENCE_THRESHOLD,
        "expected >= {MIN_CONFIDENCE_THRESHOLD}, got {border_score}"
    );

    let mismatch_dur = LyricsCandidateMeta {
        title: "Trip".into(),
        artist: "Yung Lean".into(),
        duration_sec: Some(192), // delta 12s > 8s
    };
    assert_eq!(
        score_candidate("Trip", "Yung Lean", 180, &mismatch_dur),
        0.0
    );
}

#[test]
fn cache_never_stores_temporary_failure_and_validates_schema_version() {
    let dir = temp_dir("cache");
    let cache = LyricsCacheStore::new(&dir);
    let key = "test_key";

    cache.put(
        key,
        LyricsDocument::temporary_failure(key.into(), "network"),
    );
    assert!(cache.get(key).is_none());

    let mut old_schema = LyricsDocument::not_found(key.into(), now_epoch_ms());
    old_schema.schema_version = 1;
    // Write raw old schema to disk to simulate upgrade
    let disk_file = dir
        .join("lyrics_v2")
        .join(format!("v{}_{}.json", LYRICS_CACHE_SCHEMA_VERSION, key));
    std::fs::write(&disk_file, serde_json::to_vec(&old_schema).unwrap()).unwrap();
    assert!(cache.get(key).is_none());

    cache.put(key, LyricsDocument::not_found(key.into(), now_epoch_ms()));
    let hit = cache.get(key).expect("NotFound should be cached");
    assert_eq!(hit.state, LyricsResultState::NotFound);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn user_offset_store_persists_independently() {
    let dir = temp_dir("offsets");
    let store = UserLyricsOffsetStore::new(&dir);
    assert_eq!(store.get("ym:42"), 0);

    store.set("ym:42", -450);
    assert_eq!(store.get("ym:42"), -450);

    let reloaded = UserLyricsOffsetStore::new(&dir);
    assert_eq!(reloaded.get("ym:42"), -450);

    reloaded.set("ym:42", 0);
    assert_eq!(reloaded.get("ym:42"), 0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn deduplicates_requests_and_cancellation_of_one_consumer_does_not_cancel_another() {
    let dir = temp_dir("dedup");
    let calls = Arc::new(AtomicUsize::new(0));
    let provider = Arc::new(MockProvider {
        id: "MockLine",
        priority: 1,
        word_sync: false,
        delay: Duration::from_millis(80),
        calls: calls.clone(),
        behavior: MockBehavior::LineSynced,
    });

    let engine = Arc::new(LyricsEngine::new(&dir, &dir, vec![provider]));
    let track = sample_track("ym:100", "Track A", "Artist A", 200);
    let opts = LyricsFetchOptions {
        prefer_word_sync: false,
        ..Default::default()
    };

    let token_a = LyricsFetchToken::new();
    let token_b = LyricsFetchToken::new();

    let e1 = engine.clone();
    let t1 = track.clone();
    let o1 = opts.clone();
    let ta = token_a.clone();
    let h1 = tokio::spawn(async move { e1.fetch::<fn(LyricsDocument)>(&t1, o1, &ta, None).await });

    let e2 = engine.clone();
    let t2 = track.clone();
    let o2 = opts.clone();
    let tb = token_b.clone();
    let h2 = tokio::spawn(async move { e2.fetch::<fn(LyricsDocument)>(&t2, o2, &tb, None).await });

    tokio::time::sleep(Duration::from_millis(15)).await;
    token_a.cancel();

    let res_a = h1.await.unwrap();
    let res_b = h2.await.unwrap();

    assert!(res_a.is_none(), "cancelled consumer A should receive None");
    let doc_b = res_b.expect("consumer B must still receive shared result");
    assert_eq!(doc_b.state, LyricsResultState::Found);
    assert_eq!(doc_b.provider_offset_ms, 120);
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "provider should be called only once"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn temporary_failure_state_is_explicit_and_not_cached() {
    let dir = temp_dir("temp_fail");
    let calls = Arc::new(AtomicUsize::new(0));
    let provider = Arc::new(MockProvider {
        id: "MockFail",
        priority: 1,
        word_sync: false,
        delay: Duration::ZERO,
        calls: calls.clone(),
        behavior: MockBehavior::TemporaryError,
    });

    let engine = LyricsEngine::new(&dir, &dir, vec![provider]);
    let track = sample_track("ym:200", "Track B", "Artist B", 180);
    let token = LyricsFetchToken::new();

    let res1 = engine
        .fetch::<fn(LyricsDocument)>(&track, LyricsFetchOptions::default(), &token, None)
        .await
        .unwrap();
    assert_eq!(res1.state, LyricsResultState::TemporaryFailure);
    assert_eq!(engine.cache_store().memory_len(), 0);

    let res2 = engine
        .fetch::<fn(LyricsDocument)>(&track, LyricsFetchOptions::default(), &token, None)
        .await
        .unwrap();
    assert_eq!(res2.state, LyricsResultState::TemporaryFailure);
    assert_eq!(
        calls.load(Ordering::SeqCst),
        2,
        "TemporaryFailure must not be cached"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn instrumental_state_is_explicit() {
    let dir = temp_dir("instrumental");
    let calls = Arc::new(AtomicUsize::new(0));
    let provider = Arc::new(MockProvider {
        id: "MockInst",
        priority: 1,
        word_sync: false,
        delay: Duration::ZERO,
        calls,
        behavior: MockBehavior::Instrumental,
    });

    let engine = LyricsEngine::new(&dir, &dir, vec![provider]);
    let track = sample_track("ym:300", "Intro", "Artist C", 90);
    let token = LyricsFetchToken::new();

    let res = engine
        .fetch::<fn(LyricsDocument)>(&track, LyricsFetchOptions::default(), &token, None)
        .await
        .unwrap();
    assert_eq!(res.state, LyricsResultState::Instrumental);
    assert_eq!(res.sync_type, LyricsSyncType::Instrumental);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn not_found_state_is_explicit_and_cached() {
    let dir = temp_dir("not_found");
    let calls = Arc::new(AtomicUsize::new(0));
    let provider = Arc::new(MockProvider {
        id: "MockMissing",
        priority: 1,
        word_sync: false,
        delay: Duration::ZERO,
        calls: calls.clone(),
        behavior: MockBehavior::NotFound,
    });

    let engine = LyricsEngine::new(&dir, &dir, vec![provider]);
    let track = sample_track("ym:350", "Missing Track", "Artist M", 150);
    let token = LyricsFetchToken::new();

    let res1 = engine
        .fetch::<fn(LyricsDocument)>(&track, LyricsFetchOptions::default(), &token, None)
        .await
        .unwrap();
    assert_eq!(res1.state, LyricsResultState::NotFound);
    assert_eq!(engine.cache_store().memory_len(), 1);

    let res2 = engine
        .fetch::<fn(LyricsDocument)>(&track, LyricsFetchOptions::default(), &token, None)
        .await
        .unwrap();
    assert_eq!(res2.state, LyricsResultState::NotFound);
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "NotFound should be served from cache"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn progressive_upgrade_returns_line_synced_fast_and_upgrades_to_word_synced() {
    let dir = temp_dir("upgrade");
    let line_calls = Arc::new(AtomicUsize::new(0));
    let word_calls = Arc::new(AtomicUsize::new(0));

    let line_provider = Arc::new(MockProvider {
        id: "FastLine",
        priority: 1,
        word_sync: false,
        delay: Duration::from_millis(10),
        calls: line_calls,
        behavior: MockBehavior::LineSynced,
    });
    let word_provider = Arc::new(MockProvider {
        id: "SlowWord",
        priority: 2,
        word_sync: true,
        delay: Duration::from_millis(90),
        calls: word_calls,
        behavior: MockBehavior::WordSynced,
    });

    let engine = LyricsEngine::new(&dir, &dir, vec![line_provider, word_provider]);
    let track = sample_track("ym:400", "Track D", "Artist D", 210);
    let token = LyricsFetchToken::new();

    let (tx, rx) = oneshot::channel::<LyricsDocument>();
    let initial = engine
        .fetch(
            &track,
            LyricsFetchOptions {
                prefer_word_sync: true,
                ..Default::default()
            },
            &token,
            Some(move |upgraded: LyricsDocument| {
                let _ = tx.send(upgraded);
            }),
        )
        .await
        .unwrap();

    assert_eq!(initial.sync_type, LyricsSyncType::LineSynced);
    assert!(initial.lines[0].words.is_empty());

    let upgraded = tokio::time::timeout(Duration::from_secs(1), rx)
        .await
        .expect("upgrade callback should fire")
        .unwrap();
    assert_eq!(upgraded.sync_type, LyricsSyncType::WordSynced);
    assert_eq!(upgraded.lines[0].words.len(), 2);

    // Subsequent fetch should immediately hit upgraded WordSynced in cache
    let cached = engine
        .fetch::<fn(LyricsDocument)>(&track, LyricsFetchOptions::default(), &token, None)
        .await
        .unwrap();
    assert_eq!(cached.sync_type, LyricsSyncType::WordSynced);

    let _ = std::fs::remove_dir_all(&dir);
}
