use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use reqwest::Client;
use tokio::sync::{watch, Mutex};

use crate::lyrics_v2::cache::{now_epoch_ms, LyricsCacheStore, UserLyricsOffsetStore};
use crate::lyrics_v2::models::{
    CanonicalTrackIdentity, LyricsDocument, LyricsFetchOptions, LyricsResultState, LyricsSyncType,
};
use crate::lyrics_v2::provider::{LyricsProvider, LyricsQuery, ProviderOutcome};
use crate::models::Track;

#[derive(Clone, Default)]
pub struct LyricsFetchToken {
    cancelled: Arc<AtomicBool>,
}

impl LyricsFetchToken {
    pub fn new() -> Self {
        Self {
            cancelled: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}

pub struct LyricsEngine {
    http_client: Client,
    providers: Vec<Arc<dyn LyricsProvider>>,
    cache: Arc<LyricsCacheStore>,
    offsets: Arc<UserLyricsOffsetStore>,
    in_flight: Arc<Mutex<HashMap<String, watch::Receiver<Option<LyricsDocument>>>>>,
}

impl LyricsEngine {
    pub fn new(
        data_dir: &Path,
        cache_dir: &Path,
        mut providers: Vec<Arc<dyn LyricsProvider>>,
    ) -> Self {
        let doh = crate::network::proxy::shared_doh();
        let http_client = Client::builder()
            .connect_timeout(Duration::from_secs(4))
            .timeout(Duration::from_secs(7))
            .tcp_nodelay(true)
            .dns_resolver(doh)
            .user_agent("FlowlyMusicPlayer/0.2.0 (https://github.com/flowly)")
            .build()
            .unwrap_or_else(|_| Client::new());

        providers.sort_by_key(|p| p.priority());

        Self {
            http_client,
            providers,
            cache: Arc::new(LyricsCacheStore::new(cache_dir)),
            offsets: Arc::new(UserLyricsOffsetStore::new(data_dir)),
            in_flight: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn user_offset_ms(&self, track: &Track) -> i32 {
        let key = CanonicalTrackIdentity::from_track(track).track_key();
        self.offsets.get(&key)
    }

    pub fn set_user_offset_ms(&self, track: &Track, offset_ms: i32) {
        let key = CanonicalTrackIdentity::from_track(track).track_key();
        self.offsets.set(&key, offset_ms);
    }

    pub fn cache_store(&self) -> &LyricsCacheStore {
        &self.cache
    }

    /// Fetch lyrics with request deduplication, safe per-consumer cancellation,
    /// and optional progressive upgrade from LineSynced to WordSynced.
    pub async fn fetch<F>(
        &self,
        track: &Track,
        options: LyricsFetchOptions,
        token: &LyricsFetchToken,
        on_upgrade: Option<F>,
    ) -> Option<LyricsDocument>
    where
        F: FnOnce(LyricsDocument) + Send + 'static,
    {
        if token.is_cancelled() {
            return None;
        }

        let identity = CanonicalTrackIdentity::from_track(track);
        let cache_key = identity.cache_key(&options);

        if !options.force_refresh {
            if let Some(cached) = self.cache.get(&cache_key) {
                return if token.is_cancelled() {
                    None
                } else {
                    Some(cached)
                };
            }
        }

        if !options.allow_network {
            return Some(LyricsDocument::not_found(cache_key, now_epoch_ms()));
        }

        let query = LyricsQuery {
            identity,
            title: track.title.clone(),
            artist: track.artist.clone(),
            album: track.album.clone(),
            duration_sec: track.duration,
            options: options.clone(),
        };

        // Join existing in-flight fetch or spawn a new shared fetch.
        // Cancelling one consumer's `token` never aborts the shared fetch for other consumers.
        let mut rx = {
            let mut guard = self.in_flight.lock().await;
            if let Some(existing) = guard.get(&cache_key) {
                existing.clone()
            } else {
                let (tx, rx) = watch::channel(None);
                guard.insert(cache_key.clone(), rx.clone());

                let client = self.http_client.clone();
                let providers = self.providers.clone();
                let cache = self.cache.clone();
                let in_flight = self.in_flight.clone();
                let key_clone = cache_key.clone();
                let query_clone = query.clone();

                tokio::spawn(async move {
                    let doc =
                        Self::execute_primary_fetch(&client, &providers, &query_clone, &key_clone)
                            .await;

                    if doc.state != LyricsResultState::TemporaryFailure {
                        cache.put(&key_clone, doc.clone());
                    }

                    let _ = tx.send(Some(doc));
                    let mut guard = in_flight.lock().await;
                    guard.remove(&key_clone);
                });

                rx
            }
        };

        // Wait for the shared fetch while respecting this consumer's cancellation token.
        let primary_doc = loop {
            if token.is_cancelled() {
                return None;
            }
            if let Some(doc) = rx.borrow().clone() {
                break doc;
            }
            tokio::select! {
                res = rx.changed() => {
                    if res.is_err() {
                        return None;
                    }
                }
                _ = tokio::time::sleep(Duration::from_millis(25)) => {
                    if token.is_cancelled() {
                        return None;
                    }
                }
            }
        };

        if token.is_cancelled() {
            return None;
        }

        // Progressive upgrade: if we returned LineSynced quickly and word-sync providers exist,
        // run word-sync in background without blocking the initial LineSynced response.
        if options.prefer_word_sync
            && primary_doc.state == LyricsResultState::Found
            && primary_doc.sync_type == LyricsSyncType::LineSynced
        {
            let word_providers: Vec<Arc<dyn LyricsProvider>> = self
                .providers
                .iter()
                .filter(|p| p.supports_word_sync())
                .cloned()
                .collect();

            if !word_providers.is_empty() {
                let client = self.http_client.clone();
                let cache = self.cache.clone();
                let token_clone = token.clone();
                let key_clone = cache_key.clone();
                tokio::spawn(async move {
                    for provider in word_providers {
                        if let Ok(ProviderOutcome::Found(mut doc)) =
                            provider.fetch(&client, &query).await
                        {
                            if doc.sync_type == LyricsSyncType::WordSynced && !doc.lines.is_empty()
                            {
                                doc.canonical_key = key_clone.clone();
                                doc.cached_at_epoch_ms = now_epoch_ms();
                                cache.put(&key_clone, doc.clone());
                                if !token_clone.is_cancelled() {
                                    if let Some(cb) = on_upgrade {
                                        cb(doc);
                                    }
                                }
                                break;
                            }
                        }
                    }
                });
            }
        }

        Some(primary_doc)
    }

    async fn execute_primary_fetch(
        client: &Client,
        providers: &[Arc<dyn LyricsProvider>],
        query: &LyricsQuery,
        cache_key: &str,
    ) -> LyricsDocument {
        let mut had_temporary_failure = false;
        let mut plain_fallback: Option<LyricsDocument> = None;

        // Primary providers (non-word-sync fast tier first, or all if mode explicitly targets one)
        let primary_providers: Vec<&Arc<dyn LyricsProvider>> = providers
            .iter()
            .filter(|p| {
                if query.options.provider_mode == "auto" {
                    !p.supports_word_sync()
                } else {
                    p.id() == query.options.provider_mode
                }
            })
            .collect();

        for provider in primary_providers {
            match provider.fetch(client, query).await {
                Ok(ProviderOutcome::Found(mut doc)) => {
                    doc.canonical_key = cache_key.to_string();
                    doc.state = LyricsResultState::Found;
                    if doc.cached_at_epoch_ms == 0 {
                        doc.cached_at_epoch_ms = now_epoch_ms();
                    }
                    if doc.sync_type == LyricsSyncType::LineSynced
                        || doc.sync_type == LyricsSyncType::WordSynced
                    {
                        return doc;
                    }
                    if plain_fallback.is_none() {
                        plain_fallback = Some(doc);
                    }
                }
                Ok(ProviderOutcome::Instrumental { source, confidence }) => {
                    return LyricsDocument::instrumental(
                        cache_key.to_string(),
                        source,
                        confidence,
                        now_epoch_ms(),
                    );
                }
                Ok(ProviderOutcome::NotFound) => {}
                Err(_) => {
                    had_temporary_failure = true;
                }
            }
        }

        if let Some(plain) = plain_fallback {
            return plain;
        }

        if had_temporary_failure {
            LyricsDocument::temporary_failure(cache_key.to_string(), "Временная ошибка сети")
        } else {
            LyricsDocument::not_found(cache_key.to_string(), now_epoch_ms())
        }
    }
}
