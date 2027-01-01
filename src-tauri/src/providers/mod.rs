pub mod soundcloud;
pub use flowly_core::providers::{yandex, MusicProvider, ProviderError};

use std::collections::HashMap;

use crate::auth::StoredSecrets;
use crate::models::{
    GroupedSearchResult, LibrarySection, Playlist, ProxyConfig, ProxyMode, SourceKind,
    SourceStatus, Track,
};

use soundcloud::SoundCloudProvider;
use yandex::YandexMusicProvider;

/// Временный рубильник SoundCloud: `false` полностью отключает все сетевые запросы к СК/воркеру,
/// чтобы не тормозить приложение до переноса на свой сервер. Для возврата достаточно поставить `true`.
pub const ENABLE_SOUNDCLOUD: bool = false;

/// URL Cloudflare Worker для проксирования SoundCloud API/CDN в режиме Direct.
pub fn sc_worker_endpoint(target: &str) -> String {
    let worker = option_env!("FLOWLY_SC_OAUTH_URL")
        .map(|s| s.trim().trim_end_matches('/'))
        .filter(|s| !s.is_empty())
        .unwrap_or("https://flowly-sc-oauth.demashein.workers.dev");
    let encoded: String = url::form_urlencoded::byte_serialize(target.as_bytes()).collect();
    format!("{}/sc-proxy?url={}", worker, encoded)
}

/// В Direct-режиме оборачивает target через Worker (обход блокировок),
/// в остальных режимах клиент ходит напрямую через настроенный прокси.
pub fn wrap_sc_url(mode: &ProxyMode, target: &str) -> String {
    if *mode == ProxyMode::Direct {
        sc_worker_endpoint(target)
    } else {
        target.to_string()
    }
}

pub struct ProviderRegistry {
    pub yandex: YandexMusicProvider,
    pub soundcloud: SoundCloudProvider,
    statuses: HashMap<SourceKind, (Option<bool>, Option<u64>, Option<String>)>,
}

impl ProviderRegistry {
    pub fn from_secrets(secrets: &StoredSecrets) -> Self {
        let yandex_proxy = secrets
            .proxies
            .get(&SourceKind::Yandex)
            .cloned()
            .unwrap_or_else(ProxyConfig::direct);
        let sc_proxy = secrets
            .proxies
            .get(&SourceKind::SoundCloud)
            .cloned()
            .unwrap_or_else(|| ProxyConfig::local_socks5(1080));

        let mut yandex = YandexMusicProvider::new(
            yandex_proxy,
            secrets.yandex_token.clone(),
            secrets.yandex_account.clone(),
        );
        let yandex_os = if cfg!(target_os = "windows") {
            "win32"
        } else {
            std::env::consts::OS
        };
        yandex.set_device_os(yandex_os);
        if let Some(ref did) = secrets.yandex_device_id {
            yandex.set_device_id(did.clone());
        }
        yandex.set_quality(secrets.yandex_quality.unwrap_or(0));
        if let (Some(ref sid), Some(saved_at)) = (&secrets.wave_session_id, secrets.wave_saved_at) {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            if now.saturating_sub(saved_at) < 9 * 3600 {
                yandex.restore_wave_session(sid.clone(), secrets.wave_last_track_id.clone());
            }
        }

        Self {
            yandex,
            soundcloud: SoundCloudProvider::new(
                sc_proxy,
                secrets.soundcloud_token.clone(),
                secrets.soundcloud_client_id.clone(),
                secrets.soundcloud_account.clone(),
            ),
            statuses: HashMap::new(),
        }
    }

    pub fn update_proxy(
        &mut self,
        source: SourceKind,
        config: ProxyConfig,
    ) -> Result<(), ProviderError> {
        match source {
            SourceKind::Yandex => self.yandex.set_proxy_config(config)?,
            SourceKind::SoundCloud => self.soundcloud.set_proxy_config(config)?,
            SourceKind::Local => {}
        }
        self.statuses.remove(&source);
        Ok(())
    }

    pub async fn test_connection(&mut self, source: SourceKind) -> SourceStatus {
        let res = match source {
            SourceKind::Yandex => self.yandex.check_connection().await,
            SourceKind::SoundCloud => self.soundcloud.check_connection().await,
            SourceKind::Local => Ok(1),
        };
        match res {
            Ok(ms) => {
                self.statuses.insert(source, (Some(true), Some(ms), None));
            }
            Err(err) => {
                self.statuses
                    .insert(source, (Some(false), None, Some(err.to_string())));
            }
        }
        self.status_for(source)
    }

    pub fn all_statuses(&self) -> Vec<SourceStatus> {
        if ENABLE_SOUNDCLOUD {
            [SourceKind::Yandex, SourceKind::SoundCloud]
                .into_iter()
                .map(|k| self.status_for(k))
                .collect()
        } else {
            vec![self.status_for(SourceKind::Yandex)]
        }
    }

    pub fn status_for(&self, source: SourceKind) -> SourceStatus {
        let (proxy, auth) = match source {
            SourceKind::Yandex => (self.yandex.proxy_config().clone(), self.yandex.auth_status()),
            SourceKind::SoundCloud => (
                self.soundcloud.proxy_config().clone(),
                self.soundcloud.auth_status(),
            ),
            SourceKind::Local => (
                ProxyConfig::direct(),
                crate::models::AuthStatus {
                    source: SourceKind::Local,
                    connected: true,
                    account_name: Some("Локальная папка".into()),
                    capabilities: crate::models::ProviderCapabilities {
                        can_search: true,
                        can_stream_in_app: true,
                        can_remote_control: false,
                        can_seek: true,
                        can_control_volume: true,
                        can_read_library: true,
                        can_read_playlists: false,
                        auth_method: "local".into(),
                        playback_note: "Локальные аудиофайлы".into(),
                    },
                },
            ),
        };
        let (is_reachable, latency_ms, last_error) = self
            .statuses
            .get(&source)
            .cloned()
            .unwrap_or((None, None, None));

        SourceStatus {
            source,
            name: source.display_name().to_string(),
            proxy,
            is_reachable,
            latency_ms,
            last_error,
            auth,
        }
    }

    pub async fn search_grouped(
        &self,
        query: &str,
        source_filter: Option<SourceKind>,
    ) -> Vec<GroupedSearchResult> {
        self.search_grouped_page(query, 0, source_filter).await
    }

    pub async fn search_grouped_page(
        &self,
        query: &str,
        page: u32,
        source_filter: Option<SourceKind>,
    ) -> Vec<GroupedSearchResult> {
        let q = query.trim();
        let mut out = Vec::new();

        let targets = match source_filter {
            Some(s) => vec![s],
            None => vec![SourceKind::Yandex, SourceKind::SoundCloud],
        };

        for src in targets {
            match src {
                SourceKind::Yandex => match self.yandex.search_all_page(q, page).await {
                    Ok((tracks, best, artists, albums, playlists)) => out.push(GroupedSearchResult {
                        source: src,
                        source_name: src.display_name().to_string(),
                        tracks,
                        best,
                        artists,
                        albums,
                        playlists,
                        error: None,
                    }),
                    Err(ProviderError::Unauthorized) => {
                        out.push(GroupedSearchResult {
                            source: src,
                            source_name: src.display_name().to_string(),
                            tracks: Vec::new(),
                            best: None,
                            artists: Vec::new(),
                            albums: Vec::new(),
                            playlists: Vec::new(),
                            error: Some("Вы не авторизованы".into()),
                        });
                    }
                    Err(e) => out.push(GroupedSearchResult {
                        source: src,
                        source_name: src.display_name().to_string(),
                        tracks: Vec::new(),
                        best: None,
                        artists: Vec::new(),
                        albums: Vec::new(),
                        playlists: Vec::new(),
                        error: Some(e.to_string()),
                    }),
                },
                SourceKind::SoundCloud => {
                    let res = if page == 0 {
                        self.soundcloud.search(q).await
                    } else {
                        Ok(Vec::new())
                    };
                    match res {
                        Ok(tracks) => out.push(GroupedSearchResult {
                            source: src,
                            source_name: src.display_name().to_string(),
                            tracks,
                            best: None,
                            artists: Vec::new(),
                            albums: Vec::new(),
                            playlists: Vec::new(),
                            error: None,
                        }),
                        Err(ProviderError::Unauthorized) => {
                            out.push(GroupedSearchResult {
                                source: src,
                                source_name: src.display_name().to_string(),
                                tracks: Vec::new(),
                                best: None,
                                artists: Vec::new(),
                                albums: Vec::new(),
                                playlists: Vec::new(),
                                error: Some("Вы не авторизованы".into()),
                            });
                        }
                        Err(e) => out.push(GroupedSearchResult {
                            source: src,
                            source_name: src.display_name().to_string(),
                            tracks: Vec::new(),
                            best: None,
                            artists: Vec::new(),
                            albums: Vec::new(),
                            playlists: Vec::new(),
                            error: Some(e.to_string()),
                        }),
                    }
                }
                SourceKind::Local => out.push(GroupedSearchResult {
                    source: src,
                    source_name: src.display_name().to_string(),
                    tracks: Vec::new(),
                    best: None,
                    artists: Vec::new(),
                    albums: Vec::new(),
                    playlists: Vec::new(),
                    error: None,
                }),
            }
        }
        out
    }

    pub async fn fetch_library(
        &mut self,
        section: LibrarySection,
        source_filter: Option<SourceKind>,
    ) -> Vec<Track> {
        let include_ym = source_filter.is_none() || source_filter == Some(SourceKind::Yandex);
        let include_sc = source_filter.is_none() || source_filter == Some(SourceKind::SoundCloud);

        let ym_fut = async {
            if !include_ym || !self.yandex.auth_status().connected {
                return Vec::new();
            }
            let res = match section {
                LibrarySection::Albums => self.yandex.fetch_liked_albums().await,
                LibrarySection::RecentlyPlayed => Ok(Vec::new()),
                _ => self.yandex.fetch_liked_tracks().await,
            };
            res.unwrap_or_default()
        };

        let sc_fut = async {
            if !ENABLE_SOUNDCLOUD || !include_sc || !self.soundcloud.auth_status().connected {
                return Vec::new();
            }
            let res = match section {
                LibrarySection::RecentlyPlayed => self.soundcloud.fetch_recently_played().await,
                _ => self.soundcloud.fetch_liked_tracks().await,
            };
            res.unwrap_or_default()
        };

        let (mut ym, mut sc) = tokio::join!(ym_fut, sc_fut);
        let mut tracks = Vec::with_capacity(ym.len() + sc.len());
        tracks.append(&mut ym);
        tracks.append(&mut sc);
        tracks
    }

    pub async fn fetch_remote_playlists_with_status(
        &mut self,
    ) -> (Vec<Playlist>, bool, usize, Option<usize>, usize) {
        let mut all = Vec::new();
        let mut is_partial = false;
        let mut loaded_count = 0usize;
        let mut expected_total = None;
        let mut failed_batches = 0usize;

        if self.yandex.auth_status().connected {
            if let Ok(mut res) = self.yandex.fetch_playlists_with_completeness().await {
                is_partial = res.is_partial;
                loaded_count = res.items.len();
                expected_total = res.total_expected;
                if res.is_partial {
                    eprintln!(
                        "[yandex] partial playlists load: {}/{:?}",
                        loaded_count, res.total_expected
                    );
                }
                all.append(&mut res.items);
            }
        }
        if ENABLE_SOUNDCLOUD && self.soundcloud.auth_status().connected {
            if let Ok(mut sc) = self.soundcloud.fetch_playlists().await {
                all.append(&mut sc);
            }
        }
        (all, is_partial, loaded_count, expected_total, failed_batches)
    }

    pub async fn fetch_remote_playlists(&mut self) -> Vec<Playlist> {
        self.fetch_remote_playlists_with_status().await.0
    }

    pub async fn resolve_playback_url(
        &self,
        source: SourceKind,
        track_id: &str,
    ) -> Result<Option<String>, ProviderError> {
        match source {
            SourceKind::Yandex => self.yandex.resolve_playback_url(track_id).await,
            SourceKind::SoundCloud => self.soundcloud.resolve_playback_url(track_id).await,
            SourceKind::Local => Ok(None),
        }
    }

    pub async fn resolve_playback_url_lockfree(
        registry: &std::sync::Arc<tokio::sync::RwLock<Self>>,
        source: SourceKind,
        track_id: &str,
    ) -> Result<Option<String>, ProviderError> {
        match source {
            SourceKind::Local => Ok(None),
            SourceKind::SoundCloud => {
                let sc = {
                    let r = registry.read().await;
                    r.soundcloud.clone()
                };
                sc.resolve_playback_url(track_id).await
            }
            SourceKind::Yandex => {
                let snap = {
                    let r = registry.read().await;
                    match r.yandex.prepare_resolve_playback_url(track_id)? {
                        yandex::ResolveUrlPrepared::Cached(url) => return Ok(Some(url)),
                        yandex::ResolveUrlPrepared::Fetch(s) => s,
                    }
                };
                let url_opt = yandex::YandexMusicProvider::execute_resolve_playback_url(&snap).await?;
                if let Some(ref url) = url_opt {
                    let r = registry.read().await;
                    r.yandex.commit_resolve_playback_url(&snap, url);
                }
                Ok(url_opt)
            }
        }
    }

    /// Lock-free Rotor 2.0 wave fetch: prepares snapshot under short read lock,
    /// executes network request without holding any registry lock, then atomically commits
    /// if `wave_generation` and `auth_epoch` still match. Never falls back to liked tracks.
    pub async fn fetch_wave_batch_lockfree(
        registry: &std::sync::Arc<tokio::sync::RwLock<Self>>,
        source_filter: Option<SourceKind>,
        exclude_ids: &std::collections::HashSet<String>,
        ym_seed: Option<&str>,
        sc_weights: &std::collections::HashMap<String, f32>,
    ) -> Result<Vec<Track>, ProviderError> {
        Self::fetch_wave_batch_lockfree_with_raw(
            registry,
            source_filter,
            exclude_ids,
            ym_seed,
            sc_weights,
        )
        .await
        .map(|(tracks, _raw)| tracks)
    }

    pub async fn fetch_wave_batch_lockfree_with_raw(
        registry: &std::sync::Arc<tokio::sync::RwLock<Self>>,
        source_filter: Option<SourceKind>,
        exclude_ids: &std::collections::HashSet<String>,
        ym_seed: Option<&str>,
        sc_weights: &std::collections::HashMap<String, f32>,
    ) -> Result<(Vec<Track>, Vec<Track>), ProviderError> {
        let (want_ym, want_sc, snapshot, start_epoch, start_wave_gen) = {
            let r = registry.read().await;
            let want_ym = (source_filter.is_none() || source_filter == Some(SourceKind::Yandex))
                && r.yandex.auth_status().connected;
            let want_sc = ENABLE_SOUNDCLOUD
                && (source_filter.is_none() || source_filter == Some(SourceKind::SoundCloud))
                && r.soundcloud.auth_status().connected;
            let snap = if want_ym {
                Some(r.yandex.prepare_rotor_fetch(None)?)
            } else {
                None
            };
            (
                want_ym,
                want_sc,
                snap,
                r.yandex.auth_epoch(),
                r.yandex.wave_generation(),
            )
        };

        if !want_ym && !want_sc {
            return Err(ProviderError::Unauthorized);
        }

        let ym_res = if let Some(snap) = snapshot {
            match yandex::YandexMusicProvider::execute_rotor_fetch(snap, exclude_ids, ym_seed).await
            {
                Ok(outcome) => {
                    let mut r = registry.write().await;
                    if r.yandex.auth_epoch() != start_epoch
                        || r.yandex.wave_generation() != start_wave_gen
                    {
                        return Err(ProviderError::Api(
                            "Устаревший ответ волны отброшен".to_string(),
                        ));
                    }
                    let batch = r.yandex.commit_rotor_fetch(outcome)?;
                    let mut seen = exclude_ids.clone();
                    let filtered = yandex::YandexMusicProvider::finalize_rotor_batch(
                        &batch.tracks,
                        &mut seen,
                    )?;
                    Ok((filtered, batch.raw_tracks))
                }
                Err(e) => Err(e),
            }
        } else {
            Ok((Vec::new(), Vec::new()))
        };

        let sc = if want_sc {
            let (mut sc_snap, start_seeds) = {
                let r = registry.read().await;
                (r.soundcloud.clone(), r.soundcloud.wave_seeds_snapshot())
            };
            let mut list = sc_snap
                .fetch_wave_tracks_with_options(exclude_ids, sc_weights)
                .await
                .unwrap_or_default();
            {
                let mut r = registry.write().await;
                if r.soundcloud.wave_seeds_snapshot() == start_seeds {
                    r.soundcloud.replace_wave_seen(sc_snap.take_wave_seen());
                }
            }
            list.retain(|t| !exclude_ids.contains(&t.id));
            list
        } else {
            Vec::new()
        };

        let (ym, ym_raw) = match ym_res {
            Ok(pair) => pair,
            Err(e) if sc.is_empty() => return Err(e),
            Err(_) => (Vec::new(), Vec::new()),
        };

        let mut mixed = Vec::new();
        let mut seen = exclude_ids.clone();
        let max_len = ym.len().max(sc.len());
        for i in 0..max_len {
            if i < ym.len() && seen.insert(ym[i].id.clone()) {
                mixed.push(ym[i].clone());
            }
            if i < sc.len() && seen.insert(sc[i].id.clone()) {
                mixed.push(sc[i].clone());
            }
        }

        mixed.truncate(60);
        let filtered = apply_skip_penalties(mixed, sc_weights);
        Ok((spread_same_artist(filtered), ym_raw))
    }

    pub async fn generate_wave_queue_excluding(
        &mut self,
        source_filter: Option<SourceKind>,
        exclude_ids: &std::collections::HashSet<String>,
        ym_seed: Option<&str>,
        sc_weights: &std::collections::HashMap<String, f32>,
    ) -> Vec<Track> {
        let want_ym = (source_filter.is_none() || source_filter == Some(SourceKind::Yandex))
            && self.yandex.auth_status().connected;
        let want_sc = ENABLE_SOUNDCLOUD
            && (source_filter.is_none() || source_filter == Some(SourceKind::SoundCloud))
            && self.soundcloud.auth_status().connected;

        let yandex_fut = async {
            if want_ym {
                self.yandex
                    .fetch_wave_tracks_excluding(exclude_ids, ym_seed)
                    .await
                    .unwrap_or_default()
            } else {
                Vec::new()
            }
        };
        let sc_fut = async {
            if want_sc {
                let mut list = self
                    .soundcloud
                    .fetch_wave_tracks_with_options(exclude_ids, sc_weights)
                    .await
                    .unwrap_or_default();
                list.retain(|t| !exclude_ids.contains(&t.id));
                list
            } else {
                Vec::new()
            }
        };
        let (ym, sc) = tokio::join!(yandex_fut, sc_fut);

        // Яндекс-ротор и SoundWave уже отранжированы — сохраняем порядок выгрузки

        // Перемешиваем треки со всех подключённых площадок (round-robin) с дедупликацией
        let mut mixed = Vec::new();
        let mut seen = exclude_ids.clone();
        let max_len = ym.len().max(sc.len());
        for i in 0..max_len {
            if i < ym.len() && seen.insert(ym[i].id.clone()) {
                mixed.push(ym[i].clone());
            }
            if i < sc.len() && seen.insert(sc[i].id.clone()) {
                mixed.push(sc[i].clone());
            }
        }

        mixed.truncate(60);
        let filtered = apply_skip_penalties(mixed, sc_weights);
        spread_same_artist(filtered)
    }

    #[allow(dead_code)]
    pub async fn generate_wave_queue(&mut self, source_filter: Option<SourceKind>) -> Vec<Track> {
        let empty = std::collections::HashSet::new();
        let empty_w = std::collections::HashMap::new();
        self.generate_wave_queue_excluding(source_filter, &empty, None, &empty_w)
            .await
    }
}

/// Ослабляет или отсекает треки артистов/жанров, которых пользователь скипал (отрицательный вес в wave_weights).
fn apply_skip_penalties(tracks: Vec<Track>, weights: &HashMap<String, f32>) -> Vec<Track> {
    if weights.is_empty() || tracks.len() <= 4 {
        return tracks;
    }
    let track_penalty = |t: &Track| -> f32 {
        let a_key = format!("artist:{}", t.artist.to_lowercase());
        let a_w = weights.get(&a_key).copied().unwrap_or(0.0);
        let g_w = t
            .genre
            .as_deref()
            .map(|g| weights.get(&format!("genre:{}", g.to_lowercase())).copied().unwrap_or(0.0))
            .unwrap_or(0.0);
        a_w + g_w * 0.5
    };

    // Если артист заскипан >= 2 раз (вес <= -1.4), стараемся не включать его в волну вообще
    let non_skipped: Vec<Track> = tracks
        .iter()
        .filter(|t| track_penalty(t) > -1.4)
        .cloned()
        .collect();
    let mut base = if non_skipped.len() >= 5 {
        non_skipped
    } else {
        tracks
    };

    // Треки с мягким штрафом (от -1.4 до -0.2) сдвигаем ниже, чтобы включались реже
    base.sort_by(|a, b| {
        let pa = track_penalty(a).min(0.0);
        let pb = track_penalty(b).min(0.0);
        pb.partial_cmp(&pa).unwrap_or(std::cmp::Ordering::Equal)
    });
    base
}

/// Разносит треки одного и того же артиста, чтобы в волне не шли 2+ трека подряд от одного исполнителя.
fn spread_same_artist(tracks: Vec<Track>) -> Vec<Track> {
    if tracks.len() <= 2 {
        return tracks;
    }
    let primary_artist = |t: &Track| -> String {
        t.artist
            .split(&[',', '&'][..])
            .next()
            .unwrap_or(&t.artist)
            .split(" feat.")
            .next()
            .unwrap_or(&t.artist)
            .trim()
            .to_lowercase()
    };

    let mut pool: std::collections::VecDeque<Track> = tracks.into_iter().collect();
    let mut out: Vec<Track> = Vec::with_capacity(pool.len());
    let mut artist_counts: HashMap<String, usize> = HashMap::new();

    while !pool.is_empty() {
        let recent_1 = out.last().map(primary_artist);
        let recent_2 = if out.len() >= 2 {
            Some(primary_artist(&out[out.len() - 2]))
        } else {
            None
        };

        // Ищем первый трек, чьего артиста не было в последних 2 слотах и который встречался < 2 раз
        let pick_idx = pool
            .iter()
            .position(|t| {
                let a = primary_artist(t);
                Some(&a) != recent_1.as_ref()
                    && Some(&a) != recent_2.as_ref()
                    && artist_counts.get(&a).copied().unwrap_or(0) < 2
            })
            .or_else(|| {
                pool.iter().position(|t| {
                    let a = primary_artist(t);
                    Some(&a) != recent_1.as_ref() && Some(&a) != recent_2.as_ref()
                })
            })
            .or_else(|| {
                pool.iter().position(|t| Some(&primary_artist(t)) != recent_1.as_ref())
            })
            .unwrap_or(0);

        if let Some(t) = pool.remove(pick_idx) {
            let a = primary_artist(&t);
            *artist_counts.entry(a).or_insert(0) += 1;
            out.push(t);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{PlaybackContext, PlayerState, RepeatMode};

    #[test]
    fn playback_context_isolation_and_title_independence() {
        let p1 = PlaybackContext::Playlist {
            id: "42".into(),
            title: "Old Title".into(),
        };
        let p2 = PlaybackContext::Playlist {
            id: "42".into(),
            title: "Renamed Title".into(),
        };
        assert_eq!(p1.context_key(), p2.context_key());
        assert!(!p1.is_wave());
        assert!(!PlaybackContext::LikedTracks.is_wave());
        assert!(!PlaybackContext::LocalLibrary.is_wave());
        assert!(!PlaybackContext::Together {
            room_id: "r1".into()
        }
        .is_wave());
        assert!(PlaybackContext::WavePersonal.is_wave());
        assert_eq!(
            PlaybackContext::WavePersonal.yandex_play_context(),
            ("radio", "user:onyourwave".to_string())
        );

        // Legacy PlayerState JSON without playback_context or queue_generation
        let legacy_json = serde_json::json!({
            "current_track": null,
            "is_playing": false,
            "position_sec": 0,
            "volume": 80,
            "shuffle": false,
            "repeat": "off",
            "queue": []
        });
        let restored: PlayerState = serde_json::from_value(legacy_json).unwrap();
        assert_eq!(restored.playback_context, PlaybackContext::Neutral);
        assert_eq!(restored.queue_generation, 0);
        assert_eq!(restored.repeat, RepeatMode::Off);
    }

    #[tokio::test]
    async fn lockfree_rotor_does_not_hold_write_lock_and_discards_stale_response() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = [0u8; 1024];
                let _ = sock.read(&mut buf).await;
                // Delay response so main task can mutate registry without deadlocking
                tokio::time::sleep(std::time::Duration::from_millis(80)).await;
                let body = r#"{"result":{"radioSessionId":"s1","batchId":"b1","sequence":[]}}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });

        let mut reg = ProviderRegistry::from_secrets(&StoredSecrets::default());
        reg.yandex
            .set_credentials(Some("tok".into()), Some("u".into()), Some(1));
        reg.yandex.set_rotor_base_url(format!("http://{addr}"));
        let reg_arc = std::sync::Arc::new(tokio::sync::RwLock::new(reg));

        let reg_clone = std::sync::Arc::clone(&reg_arc);
        let fetch_task = tokio::spawn(async move {
            let ex = std::collections::HashSet::new();
            let w = std::collections::HashMap::new();
            ProviderRegistry::fetch_wave_batch_lockfree(&reg_clone, None, &ex, None, &w).await
        });

        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        // Must acquire write lock immediately while HTTP is in-flight!
        {
            let mut guard = tokio::time::timeout(
                std::time::Duration::from_millis(30),
                reg_arc.write(),
            )
            .await
            .expect("registry write lock must NOT be held during Rotor HTTP fetch");
            guard.yandex.reset_rotor();
        }

        let res = fetch_task.await.unwrap();
        assert!(res.is_err(), "stale Rotor response must be discarded after reset_rotor");
    }
}
