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
        version: None,
        disc: None,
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

// MARK: - Phase 9B-2: Parsers & Provider Tests

fn sample_query(track: &Track) -> LyricsQuery {
    LyricsQuery {
        identity: CanonicalTrackIdentity::from_track(track),
        title: track.title.clone(),
        artist: track.artist.clone(),
        album: track.album.clone(),
        duration_sec: track.duration,
        options: LyricsFetchOptions::default(),
    }
}

async fn spawn_mock_http<F>(handler: F) -> String
where
    F: Fn(&str) -> (u16, &'static str, String) + Send + Sync + 'static,
{
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handler = Arc::new(handler);

    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let h = handler.clone();
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or("");
                let path = first_line.split_whitespace().nth(1).unwrap_or("/");
                let (status, content_type, body) = h(path);
                let reason = match status {
                    200 => "OK",
                    404 => "Not Found",
                    503 => "Service Unavailable",
                    _ => "OK",
                };
                let resp = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(resp.as_bytes()).await;
            });
        }
    });

    format!("http://{addr}")
}

#[test]
fn parse_lrc_handles_enhanced_cyrillic_offset_multi_and_malformed() {
    use crate::lyrics_v2::parsers::parse_lrc;

    let raw = "\
[ar:Квики]
[offset:-250]
[bad:timestamp]
[00:10.00][00:40.00]Припев / Chorus
[00:15.50]<00:15.50>Привет <00:16.10>мир
[00:25.00]
[99:99.xx]broken line
";
    let parsed = parse_lrc(raw);
    assert_eq!(parsed.provider_offset_ms, -250);
    assert_eq!(parsed.sync_type, LyricsSyncType::WordSynced);
    // Expected sorted lines: 10.0s, 15.5s, 25.0s (instrumental break), 40.0s, plus unsynced malformed-ts line
    assert_eq!(parsed.lines.len(), 5);
    assert_eq!(parsed.lines[0].start_ms, Some(10_000));
    assert_eq!(parsed.lines[0].text, "Припев / Chorus");
    assert_eq!(parsed.lines[1].start_ms, Some(15_500));
    assert_eq!(parsed.lines[1].text, "Привет мир");
    assert_eq!(parsed.lines[1].words.len(), 2);
    assert_eq!(parsed.lines[1].words[0].text, "Привет");
    assert_eq!(parsed.lines[1].words[0].start_ms, 15_500);
    assert_eq!(parsed.lines[1].words[1].text, "мир");
    assert_eq!(parsed.lines[1].words[1].start_ms, 16_100);
    assert_eq!(parsed.lines[2].start_ms, Some(25_000));
    assert!(parsed.lines[2].is_instrumental_break);
    assert_eq!(parsed.lines[3].start_ms, Some(40_000));
    assert_eq!(parsed.lines[3].text, "Припев / Chorus");
    assert_eq!(parsed.lines[4].start_ms, None);
    assert_eq!(parsed.lines[4].text, "broken line");
}

#[test]
fn parse_ttml_distinguishes_word_sync_and_line_sync() {
    use crate::lyrics_v2::parsers::parse_ttml;

    let word_ttml = r#"
    <tt xmlns="http://www.w3.org/ns/ttml">
      <body>
        <div>
          <p begin="00:00:05.000" end="00:00:08.500">
            <span begin="00:00:05.100" end="00:00:05.600">Hello </span>
            <span begin="00:00:05.700" end="00:00:06.200">мир</span>
          </p>
        </div>
      </body>
    </tt>"#;
    let parsed = parse_ttml(word_ttml);
    assert_eq!(parsed.sync_type, LyricsSyncType::WordSynced);
    assert_eq!(parsed.lines.len(), 1);
    assert_eq!(parsed.lines[0].start_ms, Some(5_000));
    assert_eq!(parsed.lines[0].words.len(), 2);
    assert_eq!(parsed.lines[0].words[0].start_ms, 5_100);
    assert_eq!(parsed.lines[0].words[1].text, "мир");

    let line_ttml =
        r#"<tt><body><div><p begin="12.5s" end="15.0s">Only line</p></div></body></tt>"#;
    let parsed_line = parse_ttml(line_ttml);
    assert_eq!(parsed_line.sync_type, LyricsSyncType::LineSynced);
    assert_eq!(parsed_line.lines.len(), 1);
    assert_eq!(parsed_line.lines[0].start_ms, Some(12_500));
    assert_eq!(parsed_line.lines[0].text, "Only line");
}

#[test]
fn lyrics_plus_parses_syllabus_json() {
    use crate::lyrics_v2::providers_impl::LyricsPlusProvider;

    let json = serde_json::json!({
        "lyrics": [
            {
                "time": 1000,
                "duration": 2000,
                "text": "One two",
                "syllabus": [
                    { "time": 1000, "duration": 900, "text": "One " },
                    { "time": 2000, "duration": 900, "text": "two" }
                ]
            }
        ]
    });
    let parsed = LyricsPlusProvider::parse_syllabus_json(&json).expect("valid syllabus");
    assert_eq!(parsed.sync_type, LyricsSyncType::WordSynced);
    assert_eq!(parsed.lines.len(), 1);
    assert_eq!(parsed.lines[0].words.len(), 2);
    assert_eq!(parsed.lines[0].words[0].text, "One");
    assert_eq!(parsed.lines[0].words[1].start_ms, 2000);
}

#[tokio::test]
async fn lrclib_provider_handles_instrumental_mismatch_and_503() {
    use crate::lyrics_v2::providers_impl::LrclibProvider;

    // 1) Instrumental response from /api/get
    let base_inst = spawn_mock_http(|path| {
        if path.starts_with("/api/get") {
            (
                200,
                "application/json",
                r#"{"instrumental":true,"syncedLyrics":null,"plainLyrics":null}"#.to_string(),
            )
        } else {
            (404, "application/json", "{}".to_string())
        }
    })
    .await;

    let track = sample_track("1", "Intro", "Artist", 180);
    let query = sample_query(&track);
    let client = Client::new();
    let provider = LrclibProvider::with_base_url(base_inst);
    let outcome = provider.fetch(&client, &query).await.unwrap();
    assert!(matches!(outcome, ProviderOutcome::Instrumental { .. }));

    // 2) /api/get 404 -> /api/search rejects wrong artist/duration
    let base_mismatch = spawn_mock_http(|path| {
        if path.starts_with("/api/search") {
            (
                200,
                "application/json",
                r#"[{"trackName":"Intro (Hardstyle Remix)","artistName":"DJ Random","duration":310,"syncedLyrics":"[00:01.00]Wrong"}]"#.to_string(),
            )
        } else {
            (404, "application/json", "{}".to_string())
        }
    })
    .await;
    let provider_mismatch = LrclibProvider::with_base_url(base_mismatch);
    let outcome_mismatch = provider_mismatch.fetch(&client, &query).await.unwrap();
    assert!(matches!(outcome_mismatch, ProviderOutcome::NotFound));

    // 3) 503 returns Temporary error (not NotFound)
    let base_503 = spawn_mock_http(|_| (503, "text/plain", "busy".to_string())).await;
    let provider_503 = LrclibProvider::with_base_url(base_503);
    let err = provider_503.fetch(&client, &query).await.unwrap_err();
    assert!(matches!(err, LyricsProviderError::Temporary(_)));
}

#[tokio::test]
async fn kugou_provider_validates_duration_and_decodes_base64_lrc() {
    use crate::lyrics_v2::providers_impl::KugouProvider;
    use base64::Engine;

    let lrc_b64 = base64::engine::general_purpose::STANDARD.encode("[00:02.00]Куплеты\n");
    let base = spawn_mock_http(move |path| {
        if path.starts_with("/search") {
            (
                200,
                "application/json",
                serde_json::json!({
                    "candidates": [
                        {
                            "id": "bad",
                            "accesskey": "k0",
                            "song": "Не буди",
                            "singer": "Другой",
                            "duration": 300000
                        },
                        {
                            "id": "good",
                            "accesskey": "k1",
                            "song": "Не буди",
                            "singer": "Квики",
                            "duration": 180000
                        }
                    ]
                })
                .to_string(),
            )
        } else if path.starts_with("/download") && path.contains("id=good") {
            (
                200,
                "application/json",
                serde_json::json!({ "content": lrc_b64 }).to_string(),
            )
        } else {
            (404, "application/json", "{}".to_string())
        }
    })
    .await;

    let track = sample_track("kg-1", "Не буди", "Квики", 180);
    let query = sample_query(&track);
    let provider = KugouProvider::with_base_url(base);
    let outcome = provider.fetch(&Client::new(), &query).await.unwrap();
    match outcome {
        ProviderOutcome::Found(doc) => {
            assert_eq!(doc.sync_type, LyricsSyncType::LineSynced);
            assert_eq!(doc.lines.len(), 1);
            assert_eq!(doc.lines[0].text, "Куплеты");
        }
        other => panic!("expected Found, got {other:?}"),
    }
}

#[tokio::test]
async fn yandex_provider_prefers_lrc_and_falls_back_to_supplement() {
    use crate::lyrics_v2::providers_impl::YandexLyricsProvider;

    // Case 1: /tracks/{id}/lyrics returns downloadUrl -> LRC
    let base_lrc = Arc::new(std::sync::Mutex::new(String::new()));
    let base_lrc_ref = base_lrc.clone();
    let url_lrc = spawn_mock_http(move |path| {
        if path.starts_with("/tracks/42/lyrics") {
            let host = base_lrc_ref.lock().unwrap().clone();
            (
                200,
                "application/json",
                serde_json::json!({
                    "result": { "downloadUrl": format!("{host}/dl/42.lrc") }
                })
                .to_string(),
            )
        } else if path == "/dl/42.lrc" {
            (
                200,
                "text/plain",
                "[00:05.00]Строка из Яндекса\n".to_string(),
            )
        } else {
            (404, "application/json", "{}".to_string())
        }
    })
    .await;
    *base_lrc.lock().unwrap() = url_lrc.clone();

    let track = sample_track("42", "Трек", "Артист", 180);
    let query = sample_query(&track);
    let provider = YandexLyricsProvider::with_base_url(
        url_lrc,
        Arc::new(tokio::sync::RwLock::new(Some("tok".to_string()))),
    );
    let outcome = provider.fetch(&Client::new(), &query).await.unwrap();
    match outcome {
        ProviderOutcome::Found(doc) => {
            assert_eq!(doc.sync_type, LyricsSyncType::LineSynced);
            assert_eq!(doc.lines[0].text, "Строка из Яндекса");
        }
        other => panic!("expected Found LRC, got {other:?}"),
    }

    // Case 2: /lyrics 404 -> /supplement returns plain fullLyrics
    let url_supp = spawn_mock_http(|path| {
        if path == "/tracks/42/supplement" {
            (
                200,
                "application/json",
                r#"{"result":{"lyrics":{"fullLyrics":"Первая строка\nВторая строка"}}}"#
                    .to_string(),
            )
        } else {
            (404, "application/json", "{}".to_string())
        }
    })
    .await;
    let provider_supp = YandexLyricsProvider::with_base_url(
        url_supp,
        Arc::new(tokio::sync::RwLock::new(Some("tok".to_string()))),
    );
    let outcome_supp = provider_supp.fetch(&Client::new(), &query).await.unwrap();
    match outcome_supp {
        ProviderOutcome::Found(doc) => {
            assert_eq!(doc.sync_type, LyricsSyncType::None);
            assert_eq!(doc.lines.len(), 2);
            assert_eq!(doc.lines[1].text, "Вторая строка");
        }
        other => panic!("expected Found plain fallback, got {other:?}"),
    }
}

#[tokio::test]
async fn lrc_red_provider_fetches_word_synced_ttml_by_isrc() {
    use crate::lyrics_v2::providers_impl::LrcRedProvider;

    let base = spawn_mock_http(|path| {
        if path.starts_with("/search.json") {
            (
                200,
                "application/json",
                serde_json::json!({
                    "hits": [
                        {
                            "title": "Trip",
                            "artist": "Yung Lean",
                            "duration": 178,
                            "isrc": "SE5R51900101"
                        }
                    ]
                })
                .to_string(),
            )
        } else if path == "/s/SE5R51900101.ttml" {
            (
                200,
                "application/xml",
                r#"<tt><body><div><p begin="00:01.000" end="00:03.000"><span begin="00:01.000" end="00:01.500">Trip </span><span begin="00:01.600" end="00:02.100">trip</span></p></div></body></tt>"#.to_string(),
            )
        } else {
            (404, "text/plain", "".to_string())
        }
    })
    .await;

    let track = sample_track("yt-1", "Trip", "Yung Lean", 178);
    let query = sample_query(&track);
    let provider = LrcRedProvider::with_base_url(base);
    let outcome = provider.fetch(&Client::new(), &query).await.unwrap();
    match outcome {
        ProviderOutcome::Found(doc) => {
            assert_eq!(doc.sync_type, LyricsSyncType::WordSynced);
            assert_eq!(doc.lines[0].words.len(), 2);
        }
        other => panic!("expected Found word-synced, got {other:?}"),
    }
}

#[test]
fn ttml_and_lrc_preserve_syllable_boundaries_without_extra_spaces() {
    use crate::lyrics_v2::parsers::{parse_lrc, parse_ttml};

    let ttml = r#"<tt><body><div><p begin="00:01.000" end="00:03.000"><span begin="00:01.000" end="00:01.200">Hel</span><span begin="00:01.200" end="00:01.500">lo</span> <span begin="00:01.500" end="00:01.800">I</span><span begin="00:01.800" end="00:02.100">&apos;ll</span> <span begin="00:02.100" end="00:02.400">во</span><span begin="00:02.400" end="00:02.700">да</span></p></div></body></tt>"#;
    let parsed_ttml = parse_ttml(ttml);
    assert_eq!(parsed_ttml.sync_type, LyricsSyncType::WordSynced);
    assert_eq!(parsed_ttml.lines[0].text, "Hello I'll вода");
    assert_eq!(parsed_ttml.lines[0].words.len(), 6);
    assert_eq!(parsed_ttml.lines[0].words[0].text, "Hel");
    assert_eq!(parsed_ttml.lines[0].words[1].text, "lo");

    let lrc = "[00:01.00]<00:01.00>Hel<00:01.20>lo <00:01.50>во<00:01.80>да";
    let parsed_lrc = parse_lrc(lrc);
    assert_eq!(parsed_lrc.sync_type, LyricsSyncType::WordSynced);
    assert_eq!(parsed_lrc.lines[0].text, "Hello вода");
    assert_eq!(parsed_lrc.lines[0].words.len(), 4);
}
