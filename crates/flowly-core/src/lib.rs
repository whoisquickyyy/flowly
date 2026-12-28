pub mod ai;
pub mod audio_analyzer;
pub mod lyrics;
pub mod lyrics_v2;
pub mod models;
pub mod network;
pub mod progressive_stream;
pub mod providers;

pub use progressive_stream::flowly_stream_pull_pcm;
pub mod smart_queue;
pub mod track_cache;
pub mod transition_planner;
pub mod wave_recorder;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::runtime::Runtime;
use tokio::sync::RwLock;

use audio_analyzer::{AudioAnalysisV2, AudioAnalyzerEngine, AudioAnalyzerSession};
use lyrics_v2::engine::{LyricsEngine, LyricsFetchToken};
use smart_queue::{
    plan_playlist_mix, plan_smart_queue, PlaylistMixCandidateInput, PlaylistMixResult,
    SmartQueueDecision, SmartQueueRequest,
};
use transition_planner::{TransitionPlan, TransitionPlanRequest, TransitionPlannerEngine};
use lyrics_v2::models::{LyricsDocument, LyricsFetchOptions, LyricsResultState, LyricsSyncType};
use lyrics_v2::providers_impl::{
    BetterLyricsProvider, BiniLyricsProvider, KugouProvider, LrcRedProvider, LrclibProvider,
    LyricsPlusProvider, YandexLyricsProvider,
};
use models::{
    AlbumDetails, ArtistRelease, ArtistYandexInfo, ProxyConfig, SimilarArtist, SourceKind, Track,
};
use providers::yandex::YandexMusicProvider;
use providers::{MusicProvider, ProviderError};
use wave_recorder::{WaveRecordedEvent, WaveRecorderSummary, WaveSessionRecorder};

uniffi::setup_scaffolding!();

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum FlowlyError {
    #[error("Network error: {msg}")]
    Network { msg: String },
    #[error("Auth required: {msg}")]
    Auth { msg: String },
    #[error("Not found: {msg}")]
    NotFound { msg: String },
    #[error("Internal error: {msg}")]
    Internal { msg: String },
}

impl From<ProviderError> for FlowlyError {
    fn from(err: ProviderError) -> Self {
        match err {
            ProviderError::Unauthorized => Self::Auth {
                msg: err.to_string(),
            },
            ProviderError::RateLimited { .. } => Self::Network {
                msg: err.to_string(),
            },
            ProviderError::Network(e) => Self::Network { msg: e.to_string() },
            ProviderError::Http(e) => Self::Network { msg: e.to_string() },
            ProviderError::InvalidResponse(msg) | ProviderError::Api(msg) => Self::Internal { msg },
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiTrack {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub artwork_url: String,
    pub duration_sec: u32,
    pub genre: Option<String>,
    pub release_year: Option<u16>,
    pub external_url: String,
    pub accent_color: String,
    pub is_ai: bool,
    pub has_clean_version: bool,
    pub background_video_url: Option<String>,
    pub is_available: bool,
}

impl From<Track> for FfiTrack {
    fn from(t: Track) -> Self {
        Self {
            id: t.id,
            title: t.title,
            artist: t.artist,
            album: t.album,
            artwork_url: t.artwork,
            duration_sec: t.duration,
            genre: t.genre,
            release_year: t.release_year,
            external_url: t.external_url,
            accent_color: t.accent_color,
            is_ai: false,
            has_clean_version: false,
            background_video_url: t.background_video_url,
            is_available: t.is_available,
        }
    }
}

impl FfiTrack {
    fn to_core_track(&self) -> Track {
        Track {
            id: self.id.clone(),
            title: self.title.clone(),
            artist: self.artist.clone(),
            album: self.album.clone(),
            artwork: self.artwork_url.clone(),
            duration: self.duration_sec,
            source: SourceKind::Yandex,
            genre: self.genre.clone(),
            release_year: self.release_year,
            playback_url: None,
            external_url: self.external_url.clone(),
            audio_quality: None,
            rating: None,
            accent_color: self.accent_color.clone(),
            background_video_url: self.background_video_url.clone(),
            is_available: self.is_available,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiDeviceAuth {
    pub verification_url: String,
    pub user_code: String,
    pub device_code: String,
    pub interval_sec: u64,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiAccountInfo {
    pub account_name: String,
    pub uid: u64,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiLyricsLine {
    pub time_ms: Option<u64>,
    pub text: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiLyricsResponse {
    pub synced: bool,
    pub source: String,
    pub lines: Vec<FfiLyricsLine>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiLyricsSyncType {
    None,
    LineSynced,
    WordSynced,
    Instrumental,
}

impl From<LyricsSyncType> for FfiLyricsSyncType {
    fn from(v: LyricsSyncType) -> Self {
        match v {
            LyricsSyncType::None => Self::None,
            LyricsSyncType::LineSynced => Self::LineSynced,
            LyricsSyncType::WordSynced => Self::WordSynced,
            LyricsSyncType::Instrumental => Self::Instrumental,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiLyricsResultState {
    Found,
    Instrumental,
    NotFound,
    TemporaryFailure,
}

impl From<LyricsResultState> for FfiLyricsResultState {
    fn from(v: LyricsResultState) -> Self {
        match v {
            LyricsResultState::Found => Self::Found,
            LyricsResultState::Instrumental => Self::Instrumental,
            LyricsResultState::NotFound => Self::NotFound,
            LyricsResultState::TemporaryFailure => Self::TemporaryFailure,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiLyricsWord {
    pub start_ms: u64,
    pub end_ms: Option<u64>,
    pub text: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiLyricsLineV2 {
    pub start_ms: Option<u64>,
    pub end_ms: Option<u64>,
    pub text: String,
    pub words: Vec<FfiLyricsWord>,
    pub is_instrumental_break: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiLyricsDocument {
    pub canonical_key: String,
    pub sync_type: FfiLyricsSyncType,
    pub state: FfiLyricsResultState,
    pub source: String,
    pub confidence: f32,
    pub provider_offset_ms: i32,
    pub user_offset_ms: i32,
    pub language: Option<String>,
    pub lines: Vec<FfiLyricsLineV2>,
    pub cached_at_epoch_ms: u64,
}

impl FfiLyricsDocument {
    fn from_core(doc: LyricsDocument, user_offset_ms: i32) -> Self {
        Self {
            canonical_key: doc.canonical_key,
            sync_type: doc.sync_type.into(),
            state: doc.state.into(),
            source: doc.source,
            confidence: doc.confidence,
            provider_offset_ms: doc.provider_offset_ms,
            user_offset_ms,
            language: doc.language,
            lines: doc
                .lines
                .into_iter()
                .map(|l| FfiLyricsLineV2 {
                    start_ms: l.start_ms,
                    end_ms: l.end_ms,
                    text: l.text,
                    words: l
                        .words
                        .into_iter()
                        .map(|w| FfiLyricsWord {
                            start_ms: w.start_ms,
                            end_ms: w.end_ms,
                            text: w.text,
                        })
                        .collect(),
                    is_instrumental_break: l.is_instrumental_break,
                })
                .collect(),
            cached_at_epoch_ms: doc.cached_at_epoch_ms,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiLyricsFetchOptions {
    pub prefer_word_sync: bool,
    pub allow_network: bool,
    pub force_refresh: bool,
    pub provider_mode: String,
}

impl From<FfiLyricsFetchOptions> for LyricsFetchOptions {
    fn from(o: FfiLyricsFetchOptions) -> Self {
        Self {
            prefer_word_sync: o.prefer_word_sync,
            allow_network: o.allow_network,
            force_refresh: o.force_refresh,
            provider_mode: if o.provider_mode.is_empty() {
                "auto".to_string()
            } else {
                o.provider_mode
            },
        }
    }
}

#[uniffi::export(callback_interface)]
pub trait LyricsUpgradeListener: Send + Sync {
    fn on_lyrics_upgraded(&self, track_id: String, document: FfiLyricsDocument);
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiPlaylist {
    pub id: String,
    pub title: String,
    pub description: Option<String>,
    pub artwork_url: Option<String>,
    pub tracks: Vec<FfiTrack>,
    pub owner_name: Option<String>,
    pub owner_uid: Option<String>,
    pub kind: Option<String>,
    pub revision: Option<u32>,
    pub is_own: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiAlbumDetails {
    pub id: String,
    pub title: String,
    pub artist_name: String,
    pub artwork_url: String,
    pub release_type: Option<String>,
    pub year: Option<u16>,
    pub release_date: Option<String>,
    pub genre: Option<String>,
    pub labels: Vec<String>,
    pub discs: Vec<Vec<FfiTrack>>,
    pub external_url: String,
}

impl From<AlbumDetails> for FfiAlbumDetails {
    fn from(d: AlbumDetails) -> Self {
        Self {
            id: d.id,
            title: d.title,
            artist_name: d.artist_name,
            artwork_url: d.artwork,
            release_type: d.release_type,
            year: d.year,
            release_date: d.release_date,
            genre: d.genre,
            labels: d.labels,
            discs: d
                .discs
                .into_iter()
                .map(|disc| disc.into_iter().map(FfiTrack::from).collect())
                .collect(),
            external_url: d.external_url,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiArtistRelease {
    pub id: String,
    pub title: String,
    pub artwork_url: String,
    pub year: Option<u16>,
    pub release_type: Option<String>,
    pub release_date: Option<String>,
    pub track_count: Option<u32>,
    pub external_url: String,
}

impl From<ArtistRelease> for FfiArtistRelease {
    fn from(r: ArtistRelease) -> Self {
        Self {
            id: r.id,
            title: r.title,
            artwork_url: r.artwork,
            year: r.year,
            release_type: r.release_type,
            release_date: r.release_date,
            track_count: r.track_count,
            external_url: r.external_url,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiSimilarArtist {
    pub id: String,
    pub name: String,
    pub artwork_url: Option<String>,
}

impl From<SimilarArtist> for FfiSimilarArtist {
    fn from(s: SimilarArtist) -> Self {
        Self {
            id: s.id,
            name: s.name,
            artwork_url: s.artwork,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiArtistInfo {
    pub id: String,
    pub name: String,
    pub artwork_url: Option<String>,
    pub external_url: String,
    pub monthly_listeners: Option<u64>,
    pub latest_release: Option<FfiArtistRelease>,
    pub popular_tracks: Vec<FfiTrack>,
    pub albums: Vec<FfiArtistRelease>,
    pub singles: Vec<FfiArtistRelease>,
    pub eps: Vec<FfiArtistRelease>,
    pub appearances: Vec<FfiArtistRelease>,
    pub similar_artists: Vec<FfiSimilarArtist>,
    pub genres: Vec<String>,
    pub bio: Option<String>,
}

impl From<ArtistYandexInfo> for FfiArtistInfo {
    fn from(a: ArtistYandexInfo) -> Self {
        Self {
            id: a.id,
            name: a.name,
            artwork_url: a.artwork,
            external_url: a.external_url,
            monthly_listeners: a.monthly_listeners,
            latest_release: a.latest_release.map(FfiArtistRelease::from),
            popular_tracks: a.popular_tracks.into_iter().map(FfiTrack::from).collect(),
            albums: a.albums.into_iter().map(FfiArtistRelease::from).collect(),
            singles: a.singles.into_iter().map(FfiArtistRelease::from).collect(),
            eps: a.eps.into_iter().map(FfiArtistRelease::from).collect(),
            appearances: a.appearances.into_iter().map(FfiArtistRelease::from).collect(),
            similar_artists: a
                .similar_artists
                .into_iter()
                .map(FfiSimilarArtist::from)
                .collect(),
            genres: a.genres,
            bio: a.bio,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiAiResult {
    pub id: String,
    pub is_ai: bool,
    pub score: Option<f64>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiAudioEffects {
    pub eq_enabled: bool,
    pub preset: String,
    pub bands_db: Vec<f32>,
    pub preamp_db: f32,
    pub crossfade_sec: u8,
    pub normalize_volume: bool,
    pub loudness_target_lufs: f64,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiConnectSnapshot {
    pub device_id: String,
    pub device_name: String,
    pub is_active: bool,
    pub track: Option<FfiTrack>,
    pub position_ms: u64,
    pub is_playing: bool,
    pub volume: f32,
    pub wave_seeds: Vec<String>,
    pub censor_bypass: bool,
    pub updated_at_ms: u64,
}

#[uniffi::export(callback_interface)]
pub trait FlowlyEventListener: Send + Sync {
    fn on_wave_updated(&self, tracks: Vec<FfiTrack>);
    fn on_connect_snapshot(&self, snapshot: FfiConnectSnapshot);
    fn on_track_cached(&self, track_id: String, local_path: String);
    fn on_error(&self, message: String);
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiWaveDiagnostics {
    pub session_mode: String,
    pub used_seeds: Vec<String>,
    pub raw_count: u32,
    pub accepted_count: u32,
    pub excluded_queue_count: u32,
    pub excluded_history_count: u32,
    pub filtered_disliked_count: u32,
    pub soft_history_relaxed: bool,
    pub deferred_sent_count: u32,
    pub radio_started_sent: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiWaveBatch {
    pub session_id: String,
    pub batch_id: Option<String>,
    pub generation: u64,
    pub tracks: Vec<FfiTrack>,
    pub raw_tracks: Vec<FfiTrack>,
    pub diagnostics: FfiWaveDiagnostics,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiTrackResolveResult {
    pub local_path: String,
    pub cache_hit: bool,
    pub endpoint_host: String,
    pub url_resolve_ms: f64,
    pub http_ttfb_ms: f64,
    pub download_ms: f64,
    pub retries: u32,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiProgressiveStreamInfo {
    pub stream_id: u64,
    pub raw_ptr: u64,
    pub generation: u64,
    pub cache_key: String,
    pub cached_path: Option<String>,
    pub sample_rate: u32,
    pub channels: u32,
    pub codec_name: String,
    pub bit_depth: Option<u32>,
    pub bitrate_kbps: Option<u32>,
    pub is_lossless: bool,
    pub is_seekable: bool,
    pub endpoint_host: String,
    pub url_resolve_ms: f64,
    pub http_ttfb_ms: f64,
    pub initial_buffer_ms: f64,
    pub probe_ms: f64,
    pub first_pcm_ms: f64,
    pub buffer_ready_ms: f64,
    pub retries_count: u32,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiProgressiveStreamMetrics {
    pub state_code: u8,
    pub available_frames: u64,
    pub frames_decoded: u64,
    pub frames_consumed: u64,
    pub underrun_count: u64,
    pub retries_count: u64,
    pub cache_committed: bool,
    pub is_seekable: bool,
    pub cached_path: Option<String>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiProgressiveSeekResult {
    pub accepted: bool,
    pub actual_sec: f64,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiProgressiveCueResult {
    pub accepted: bool,
    pub requested_cue_sec: f64,
    pub executed_cue_sec: f64,
    pub cue_accuracy_ms: f64,
    pub cue_prepare_ms: f64,
    pub downloaded_bytes: u64,
    pub buffer_ready_ms: f64,
    pub underrun_count: u64,
    pub fallback_reason: Option<String>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiResumeRecoveryResult {
    pub did_refresh: bool,
    pub reason: String,
    pub time_to_ready_ms: f64,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiPostReportResult {
    pub plays_ok: bool,
    pub plays_status: u16,
    pub plays_error: Option<String>,
    pub feedback_ok: bool,
    pub feedback_status: u16,
    pub feedback_error: Option<String>,
}

#[derive(uniffi::Object)]
pub struct FlowlyCore {
    rt: Runtime,
    data_dir: PathBuf,
    cache_dir: PathBuf,
    yandex: Arc<RwLock<YandexMusicProvider>>,
    wave_fetch_lock: Arc<tokio::sync::Mutex<()>>,
    cached_quality: std::sync::atomic::AtomicU8,
    cached_scope: std::sync::RwLock<String>,
    ios_audio_cache: Arc<track_cache::AudioCacheV2>,
    censor_map: Arc<RwLock<Option<HashMap<String, String>>>>,
    listener: Arc<RwLock<Option<Box<dyn FlowlyEventListener>>>>,
    lyrics_token: Arc<RwLock<Option<String>>>,
    lyrics_v2: Arc<LyricsEngine>,
    audio_analyzer: Arc<AudioAnalyzerEngine>,
    transition_planner: Arc<TransitionPlannerEngine>,
    wave_recorder: Arc<WaveSessionRecorder>,
    progressive_streams: std::sync::Mutex<
        HashMap<u64, (String, Arc<progressive_stream::ProgressiveStreamSession>)>,
    >,
    progressive_gen: Arc<std::sync::atomic::AtomicU64>,
    preload_cancels: std::sync::Mutex<HashMap<String, Arc<tokio::sync::Notify>>>,
    prerender_cache: Arc<transition_planner::prerender_cache::TransitionPreRenderCache>,
    prerender_generation: Arc<std::sync::atomic::AtomicU64>,
}

#[uniffi::export]
impl FlowlyCore {
    #[uniffi::constructor]
    pub fn new(data_dir: String, cache_dir: String) -> Result<Arc<Self>, FlowlyError> {
        let rt = Runtime::new().map_err(|e| FlowlyError::Internal {
            msg: format!("Failed to create tokio runtime: {e}"),
        })?;
        let data_path = PathBuf::from(&data_dir);
        let cache_path = PathBuf::from(&cache_dir);
        let _ = std::fs::create_dir_all(&data_path);
        let _ = std::fs::create_dir_all(&cache_path);

        let ios_audio_cache = Arc::new(track_cache::AudioCacheV2::new(
            cache_path.join("ios_audio"),
            1024,
        ));
        let mut yandex = YandexMusicProvider::new(ProxyConfig::direct(), None, None);
        yandex.set_data_dir(&data_path);
        yandex.set_device_id(providers::yandex::load_or_create_device_id(&data_path));
        yandex.set_device_os("iOS");
        // Default to Lossless (FLAC when available, matching Desktop)
        yandex.set_quality(0);
        let initial_quality = yandex.quality();
        let initial_scope = yandex.account_scope();

        let lyrics_token = Arc::new(RwLock::new(None));
        let audio_analyzer = Arc::new(AudioAnalyzerEngine::new(&cache_path));
        let transition_planner = Arc::new(TransitionPlannerEngine::new());
        let wave_recorder = Arc::new(WaveSessionRecorder::default());
        let progressive_streams = std::sync::Mutex::new(HashMap::new());
        let progressive_gen = Arc::new(std::sync::atomic::AtomicU64::new(1));
        let preload_cancels = std::sync::Mutex::new(HashMap::new());
        let lyrics_v2 = Arc::new(LyricsEngine::new(
            &data_path,
            &cache_path,
            vec![
                Arc::new(YandexLyricsProvider::new(lyrics_token.clone())),
                Arc::new(LrclibProvider::default()),
                Arc::new(KugouProvider::default()),
                Arc::new(LrcRedProvider::default()),
                Arc::new(BiniLyricsProvider::default()),
                Arc::new(LyricsPlusProvider::default()),
                Arc::new(BetterLyricsProvider::apple()),
                Arc::new(BetterLyricsProvider::qq()),
            ],
        ));

        let prerender_cache = Arc::new(
            transition_planner::prerender_cache::TransitionPreRenderCache::new(&cache_path),
        );
        let prerender_generation = Arc::new(std::sync::atomic::AtomicU64::new(1));

        Ok(Arc::new(Self {
            rt,
            data_dir: data_path,
            cache_dir: cache_path,
            yandex: Arc::new(RwLock::new(yandex)),
            wave_fetch_lock: Arc::new(tokio::sync::Mutex::new(())),
            cached_quality: std::sync::atomic::AtomicU8::new(initial_quality),
            cached_scope: std::sync::RwLock::new(initial_scope),
            ios_audio_cache,
            censor_map: Arc::new(RwLock::new(None)),
            listener: Arc::new(RwLock::new(None)),
            lyrics_token,
            lyrics_v2,
            audio_analyzer,
            transition_planner,
            wave_recorder,
            progressive_streams,
            progressive_gen,
            preload_cancels,
            prerender_cache,
            prerender_generation,
        }))
    }

    pub fn set_listener(&self, listener: Box<dyn FlowlyEventListener>) {
        let mut guard = self.listener.blocking_write();
        *guard = Some(listener);
    }

    pub fn data_dir(&self) -> String {
        self.data_dir.to_string_lossy().to_string()
    }

    pub fn cache_dir(&self) -> String {
        self.cache_dir.to_string_lossy().to_string()
    }

    pub fn set_yandex_credentials(
        &self,
        token: Option<String>,
        account_name: Option<String>,
        uid: Option<u64>,
    ) {
        *self.lyrics_token.blocking_write() = token.clone();
        let (prev_scope, new_scope) = {
            let mut ym = self.yandex.blocking_write();
            let old_scope = ym.account_scope();
            ym.set_credentials(token.clone(), account_name, uid);
            (old_scope, ym.account_scope())
        };
        if let Ok(mut g) = self.cached_scope.write() {
            *g = new_scope;
        }
        if token.is_none()
            || (uid.is_some() && prev_scope != format!("ym_uid_{}", uid.unwrap_or(0)))
        {
            self.ios_audio_cache.clear_account_scope(&prev_scope);
        }
    }

    pub fn set_audio_quality(&self, quality: u8) {
        let q = quality.min(2);
        self.cached_quality.store(q, std::sync::atomic::Ordering::Release);
        let mut ym = self.yandex.blocking_write();
        ym.set_quality(q);
    }

    pub fn set_wave_seeds(&self, seeds: Vec<String>) {
        let mut ym = self.yandex.blocking_write();
        ym.set_wave_tuned_seeds(seeds);
    }

    pub fn start_yandex_device_auth(&self) -> Result<FfiDeviceAuth, FlowlyError> {
        self.rt.block_on(async {
            let ym = self.yandex.read().await;
            let (device_code, user_code, interval_sec) = ym.start_device_auth().await?;
            Ok(FfiDeviceAuth {
                verification_url: "https://ya.ru/device".to_string(),
                user_code,
                device_code,
                interval_sec,
            })
        })
    }

    pub fn poll_yandex_device_auth(
        &self,
        device_code: String,
    ) -> Result<Option<String>, FlowlyError> {
        self.rt.block_on(async {
            let ym = self.yandex.read().await;
            let token = ym.poll_device_auth(&device_code).await?;
            Ok(token)
        })
    }

    pub fn set_yandex_token(&self, token: String, account_name: Option<String>) {
        if token.trim().is_empty() {
            return;
        }
        let new_scope = {
            let mut ym = self.yandex.blocking_write();
            ym.set_credentials(Some(token.clone()), account_name, None);
            ym.account_scope()
        };
        if let Ok(mut g) = self.cached_scope.write() {
            *g = new_scope;
        }
        *self.lyrics_token.blocking_write() = Some(token);
    }

    pub fn verify_yandex_token(&self, token: String) -> Result<FfiAccountInfo, FlowlyError> {
        self.rt.block_on(async {
            let (client, start_epoch, prev_scope) = {
                let ym = self.yandex.read().await;
                (ym.client().clone(), ym.auth_epoch(), ym.account_scope())
            };
            let (account_name, uid) =
                YandexMusicProvider::fetch_account_status_with_client(&client, &token).await?;
            let updated_scope = {
                let mut ym = self.yandex.write().await;
                if ym.auth_epoch() == start_epoch {
                    ym.set_credentials(Some(token.clone()), Some(account_name.clone()), Some(uid));
                }
                ym.account_scope()
            };
            if let Ok(mut g) = self.cached_scope.write() {
                *g = updated_scope;
            }
            *self.lyrics_token.write().await = Some(token);
            let new_scope = format!("ym_uid_{uid}");
            if prev_scope != new_scope && prev_scope != "ym_anon" {
                self.ios_audio_cache.clear_account_scope(&prev_scope);
            }
            Ok(FfiAccountInfo { account_name, uid })
        })
    }

    /// Запускает новую Rotor-сессию с указанными seeds, сохраняя cross-mood историю.
    /// Не удерживает write lock на `yandex` во время сетевых запросов.
    pub fn wave_start(
        &self,
        seeds: Vec<String>,
        exclude_ids: Vec<String>,
        current_track_id: Option<String>,
    ) -> Result<FfiWaveBatch, FlowlyError> {
        self.rt.block_on(async {
            let (snapshot, my_gen) = {
                let mut ym = self.yandex.write().await;
                ym.set_wave_tuned_seeds(seeds);
                let g = ym.wave_generation();
                (ym.prepare_rotor_fetch(Some(g))?, g)
            };
            let _guard = self.wave_fetch_lock.lock().await;
            let current_gen = self.yandex.read().await.wave_generation();
            if current_gen != my_gen {
                return Err(FlowlyError::Internal {
                    msg: "Stale wave generation".into(),
                });
            }
            let exclude_set: std::collections::HashSet<String> = exclude_ids.into_iter().collect();
            let outcome = YandexMusicProvider::execute_rotor_fetch(
                snapshot,
                &exclude_set,
                current_track_id.as_deref(),
            )
            .await?;
            let mut ym = self.yandex.write().await;
            let batch = ym.commit_rotor_fetch(outcome)?;
            Ok(FfiWaveBatch {
                session_id: batch.session.session_id,
                batch_id: batch.session.batch_id,
                generation: ym.wave_generation(),
                tracks: batch.tracks.into_iter().map(FfiTrack::from).collect(),
                raw_tracks: batch.raw_tracks.into_iter().map(FfiTrack::from).collect(),
                diagnostics: FfiWaveDiagnostics {
                    session_mode: batch.diagnostics.session_mode,
                    used_seeds: batch.diagnostics.used_seeds,
                    raw_count: batch.diagnostics.raw_count,
                    accepted_count: batch.diagnostics.accepted_count,
                    excluded_queue_count: batch.diagnostics.excluded_queue_count,
                    excluded_history_count: batch.diagnostics.excluded_history_count,
                    filtered_disliked_count: batch.diagnostics.filtered_disliked_count,
                    soft_history_relaxed: batch.diagnostics.soft_history_relaxed,
                    deferred_sent_count: batch.diagnostics.deferred_sent_count,
                    radio_started_sent: batch.diagnostics.radio_started_sent,
                },
            })
        })
    }

    /// Продолжает активную Rotor-сессию (prefetch или дозагрузка в конце очереди)
    /// без сброса сессии и без блокировки остальных запросов.
    pub fn wave_next_batch(
        &self,
        expected_generation: Option<u64>,
        current_track_id: Option<String>,
        exclude_ids: Vec<String>,
    ) -> Result<FfiWaveBatch, FlowlyError> {
        self.rt.block_on(async {
            let _guard = self.wave_fetch_lock.lock().await;
            let snapshot = {
                let ym = self.yandex.read().await;
                ym.prepare_rotor_fetch(expected_generation)?
            };
            let exclude_set: std::collections::HashSet<String> = exclude_ids.into_iter().collect();
            let outcome = YandexMusicProvider::execute_rotor_fetch(
                snapshot,
                &exclude_set,
                current_track_id.as_deref(),
            )
            .await?;
            let mut ym = self.yandex.write().await;
            let batch = ym.commit_rotor_fetch(outcome)?;
            Ok(FfiWaveBatch {
                session_id: batch.session.session_id,
                batch_id: batch.session.batch_id,
                generation: ym.wave_generation(),
                tracks: batch.tracks.into_iter().map(FfiTrack::from).collect(),
                raw_tracks: batch.raw_tracks.into_iter().map(FfiTrack::from).collect(),
                diagnostics: FfiWaveDiagnostics {
                    session_mode: batch.diagnostics.session_mode,
                    used_seeds: batch.diagnostics.used_seeds,
                    raw_count: batch.diagnostics.raw_count,
                    accepted_count: batch.diagnostics.accepted_count,
                    excluded_queue_count: batch.diagnostics.excluded_queue_count,
                    excluded_history_count: batch.diagnostics.excluded_history_count,
                    filtered_disliked_count: batch.diagnostics.filtered_disliked_count,
                    soft_history_relaxed: batch.diagnostics.soft_history_relaxed,
                    deferred_sent_count: batch.diagnostics.deferred_sent_count,
                    radio_started_sent: batch.diagnostics.radio_started_sent,
                },
            })
        })
    }

    /// Отправляет событие `trackStarted` для активной Rotor-сессии без удержания блокировки.
    pub fn wave_track_started(&self, track_id: String) -> bool {
        self.wave_track_started_detailed(track_id).feedback_ok
    }

    pub fn wave_track_started_detailed(&self, track_id: String) -> FfiPostReportResult {
        self.rt.block_on(async {
            let req = {
                let ym = self.yandex.read().await;
                ym.prepare_track_started_request(&track_id)
            };
            if let Some((client, url, token, device_header, body)) = req {
                match YandexMusicProvider::send_prepared_post(
                    client,
                    url,
                    token,
                    device_header,
                    body,
                )
                .await
                {
                    Ok(status) => FfiPostReportResult {
                        plays_ok: false,
                        plays_status: 0,
                        plays_error: None,
                        feedback_ok: true,
                        feedback_status: status,
                        feedback_error: None,
                    },
                    Err(err) => {
                        let status = err
                            .strip_prefix("HTTP ")
                            .and_then(|s| s.split(':').next())
                            .and_then(|n| n.parse::<u16>().ok())
                            .unwrap_or(0);
                        FfiPostReportResult {
                            plays_ok: false,
                            plays_status: 0,
                            plays_error: None,
                            feedback_ok: false,
                            feedback_status: status,
                            feedback_error: Some(err),
                        }
                    }
                }
            } else {
                FfiPostReportResult {
                    plays_ok: false,
                    plays_status: 0,
                    plays_error: None,
                    feedback_ok: false,
                    feedback_status: 0,
                    feedback_error: Some("no active wave session".to_string()),
                }
            }
        })
    }

    pub fn export_wave_history(&self) -> Vec<String> {
        let ym = self.yandex.blocking_read();
        ym.export_wave_history()
    }

    pub fn restore_wave_history(&self, ids: Vec<String>) {
        let mut ym = self.yandex.blocking_write();
        ym.restore_wave_history(&ids);
    }

    pub fn wave_recorder_is_recording(&self) -> bool {
        self.wave_recorder.is_recording()
    }

    pub fn wave_recorder_start(&self) {
        self.wave_recorder.start();
    }

    pub fn wave_recorder_stop(&self) {
        self.wave_recorder.stop();
    }

    pub fn wave_recorder_clear(&self) {
        self.wave_recorder.clear();
    }

    pub fn wave_recorder_record(&self, event: WaveRecordedEvent) {
        self.wave_recorder.record(event);
    }

    pub fn wave_recorder_summary(&self) -> WaveRecorderSummary {
        self.wave_recorder.summary()
    }

    pub fn wave_recorder_export_json(&self) -> String {
        self.wave_recorder.export_json()
    }

    pub fn wave_recorder_export_txt(&self) -> String {
        self.wave_recorder.export_txt()
    }

    /// Синхронно кладёт deferred-фидбек (`trackFinished`/`skip`/`dislike`) в буфер текущей сессии
    /// до вызова `wave_next_batch`.
    pub fn wave_queue_feedback(
        &self,
        kind: String,
        track_id: Option<String>,
        played_sec: Option<f64>,
    ) -> bool {
        let mut ym = self.yandex.blocking_write();
        ym.queue_rotor_feedback(&kind, track_id.as_deref(), played_sec)
    }

    pub fn wave_next(&self) -> Result<Vec<FfiTrack>, FlowlyError> {
        let batch = self.wave_next_batch(None, None, Vec::new())?;
        Ok(batch.tracks)
    }

    pub fn report_play(
        &self,
        track_id: String,
        played_sec: f64,
        finished: bool,
        context: String,
        context_item: String,
        is_wave: bool,
    ) {
        let _ = self.report_play_detailed(
            track_id,
            played_sec,
            None,
            finished,
            context,
            context_item,
            is_wave,
        );
    }

    pub fn report_play_detailed(
        &self,
        track_id: String,
        played_sec: f64,
        track_duration_sec: Option<f64>,
        finished: bool,
        context: String,
        context_item: String,
        is_wave: bool,
    ) -> FfiPostReportResult {
        self.rt.block_on(async {
            let play_req = {
                let ym = self.yandex.read().await;
                ym.prepare_play_report_request_with_duration(
                    &track_id,
                    played_sec,
                    track_duration_sec,
                    finished,
                    &context,
                    &context_item,
                    is_wave,
                )
            };
            let mut result = FfiPostReportResult {
                plays_ok: false,
                plays_status: 0,
                plays_error: None,
                feedback_ok: false,
                feedback_status: 0,
                feedback_error: None,
            };
            if let Some((client, url, token, device_header, body)) = play_req {
                match YandexMusicProvider::send_prepared_post(
                    client,
                    url,
                    token,
                    device_header,
                    body,
                )
                .await
                {
                    Ok(status) => {
                        result.plays_ok = true;
                        result.plays_status = status;
                    }
                    Err(err) => {
                        result.plays_status = err
                            .strip_prefix("HTTP ")
                            .and_then(|s| s.split(':').next())
                            .and_then(|n| n.parse::<u16>().ok())
                            .unwrap_or(0);
                        result.plays_error = Some(err);
                    }
                }
            } else {
                result.plays_error = Some("missing auth token".to_string());
            }
            result
        })
    }

    pub fn wave_report_play(&self, track_id: String, played_sec: f64, finished: bool) {
        self.rt.block_on(async {
            let prepared = {
                let mut ym = self.yandex.write().await;
                ym.record_wave_history(&track_id);
                ym.prepare_play_report_request_full(
                    &track_id,
                    played_sec,
                    None,
                    None,
                    finished,
                    "radio",
                    "user:onyourwave",
                    true,
                )
            };
            if let Some((client, url, token, dev_hdr, body)) = prepared {
                let _ = providers::yandex::YandexMusicProvider::send_prepared_post(
                    client, url, token, dev_hdr, body,
                )
                .await;
            }
        });
    }

    pub fn set_track_like(&self, track_id: String, liked: bool) -> Result<(), FlowlyError> {
        self.rt.block_on(async {
            let ym = self.yandex.read().await;
            ym.set_track_like(&track_id, liked).await?;
            Ok(())
        })
    }

    pub fn set_track_dislike_with_context(
        &self,
        track_id: String,
        is_wave: bool,
    ) -> Result<(), FlowlyError> {
        self.rt.block_on(async {
            let ym = self.yandex.read().await;
            ym.set_track_dislike_with_context(&track_id, is_wave)
                .await?;
            Ok(())
        })
    }

    pub fn set_track_dislike(&self, track_id: String) -> Result<(), FlowlyError> {
        self.rt.block_on(async {
            let ym = self.yandex.read().await;
            ym.set_track_dislike(&track_id).await?;
            Ok(())
        })
    }

    pub fn similar_tracks(&self, track_id: String) -> Result<Vec<FfiTrack>, FlowlyError> {
        self.rt.block_on(async {
            let ym = self.yandex.read().await;
            let tracks = ym.fetch_similar_tracks(&track_id).await?;
            Ok(tracks.into_iter().map(FfiTrack::from).collect())
        })
    }

    pub fn search_tracks(&self, query: String) -> Result<Vec<FfiTrack>, FlowlyError> {
        self.rt.block_on(async {
            let ym = self.yandex.read().await;
            let tracks = ym.search(&query).await?;
            Ok(tracks.into_iter().map(FfiTrack::from).collect())
        })
    }

    pub fn fetch_liked_tracks(&self) -> Result<Vec<FfiTrack>, FlowlyError> {
        self.rt.block_on(async {
            let ym = self.yandex.read().await;
            let tracks = ym.fetch_liked_tracks().await?;
            Ok(tracks.into_iter().map(FfiTrack::from).collect())
        })
    }

    pub fn fetch_liked_track_ids(&self) -> Result<Vec<String>, FlowlyError> {
        self.rt.block_on(async {
            let ym = self.yandex.read().await;
            let ids = ym.fetch_liked_track_ids().await?;
            Ok(ids)
        })
    }

    pub fn fetch_liked_track_ids_fresh(&self) -> Result<Vec<String>, FlowlyError> {
        self.rt.block_on(async {
            let ym = self.yandex.read().await;
            let ids = ym.fetch_liked_track_ids_fresh().await?;
            Ok(ids)
        })
    }

    pub fn liked_cache_age_secs(&self) -> Option<u64> {
        self.rt.block_on(async {
            let ym = self.yandex.read().await;
            ym.liked_cache_age_secs()
        })
    }

    pub fn fetch_disliked_track_ids(&self) -> Result<Vec<String>, FlowlyError> {
        self.rt.block_on(async {
            let ym = self.yandex.read().await;
            let ids = ym.fetch_disliked_track_ids().await?;
            Ok(ids)
        })
    }

    pub fn get_disliked_track_ids(&self) -> Vec<String> {
        self.rt.block_on(async {
            let ym = self.yandex.read().await;
            ym.get_disliked_track_ids()
        })
    }

    pub fn remove_track_dislike(&self, track_id: String) -> Result<(), FlowlyError> {
        self.rt.block_on(async {
            let ym = self.yandex.read().await;
            ym.remove_track_dislike(&track_id).await?;
            Ok(())
        })
    }

    pub fn fetch_tracks_by_ids(&self, track_ids: Vec<String>) -> Result<Vec<FfiTrack>, FlowlyError> {
        self.rt.block_on(async {
            let ym = self.yandex.read().await;
            let tracks = ym.fetch_tracks_by_ids(&track_ids).await?;
            Ok(tracks.into_iter().map(FfiTrack::from).collect())
        })
    }

    pub fn fetch_playlists(&self) -> Result<Vec<FfiPlaylist>, FlowlyError> {
        self.rt.block_on(async {
            let ym = self.yandex.read().await;
            let playlists = ym.fetch_playlists().await?;
            Ok(playlists
                .into_iter()
                .map(|p| FfiPlaylist {
                    id: p.id,
                    title: p.title,
                    description: p.description,
                    artwork_url: p.artwork,
                    tracks: p.tracks.into_iter().map(FfiTrack::from).collect(),
                    owner_name: p.owner_name,
                    owner_uid: p.owner_uid,
                    kind: p.kind,
                    revision: p.revision,
                    is_own: p.is_own,
                })
                .collect())
        })
    }

    pub fn fetch_chart_tracks(&self) -> Result<Vec<FfiTrack>, FlowlyError> {
        self.rt.block_on(async {
            let ym = self.yandex.read().await;
            let mut chart_uri: Option<String> = None;

            if let Ok((sk, tabs)) = ym.fetch_landing_skeleton().await {
                let find_chart_uri = |root: &serde_json::Value| -> Option<String> {
                    let blocks = root.pointer("/blocks").and_then(|b| b.as_array())?;
                    for b in blocks {
                        let btype = b["type"].as_str().unwrap_or("");
                        let uri = b
                            .pointer("/data/source/uri")
                            .or_else(|| b.pointer("/source/uri"))
                            .and_then(|u| u.as_str())
                            .unwrap_or("");
                        if btype == "CHART_TRACKS" || uri.contains("chart") {
                            if !uri.is_empty() {
                                return Some(uri.to_string());
                            }
                        }
                    }
                    None
                };

                chart_uri = find_chart_uri(&sk).or_else(|| tabs.as_ref().and_then(find_chart_uri));
            }

            let candidate_uris: Vec<String> = if let Some(uri) = chart_uri {
                vec![uri, "/landing3/chart".to_string()]
            } else {
                vec!["/landing3/chart".to_string()]
            };

            for uri in candidate_uris {
                let Ok(val) = ym.yandex_get(&uri).await else {
                    continue;
                };
                let items_opt = val
                    .pointer("/chart/tracks")
                    .or_else(|| val.pointer("/result/chart/tracks"))
                    .or_else(|| val.pointer("/items"))
                    .and_then(|v| v.as_array());

                if let Some(items) = items_opt {
                    let mut out = Vec::new();
                    for item in items {
                        let t_val = if item.get("track").is_some() {
                            &item["track"]
                        } else if item.get("data").and_then(|d| d.get("track")).is_some() {
                            &item["data"]["track"]
                        } else {
                            item
                        };
                        if let Some(track) = YandexMusicProvider::parse_track(t_val) {
                            out.push(FfiTrack::from(track));
                        }
                    }
                    if !out.is_empty() {
                        return Ok(out);
                    }
                }
            }

            Ok(Vec::new())
        })
    }

    pub fn fetch_lyrics(&self, track: FfiTrack) -> FfiLyricsResponse {
        self.rt.block_on(async {
            let (client, token) = {
                let ym = self.yandex.read().await;
                (ym.client().clone(), ym.token_ref().map(String::from))
            };
            let core_track = track.to_core_track();
            let resp = lyrics::fetch_lyrics(&client, token.as_deref(), "auto", &core_track).await;
            FfiLyricsResponse {
                synced: resp.synced,
                source: resp.source,
                lines: resp
                    .lines
                    .into_iter()
                    .map(|l| FfiLyricsLine {
                        time_ms: l.time_ms,
                        text: l.text,
                    })
                    .collect(),
            }
        })
    }

    pub fn fetch_lyrics_v2(
        &self,
        track: FfiTrack,
        options: FfiLyricsFetchOptions,
        upgrade_listener: Option<Box<dyn LyricsUpgradeListener>>,
    ) -> FfiLyricsDocument {
        let core_track = track.to_core_track();
        let user_offset = self.lyrics_v2.user_offset_ms(&core_track);
        let track_id = track.id.clone();
        let opts: LyricsFetchOptions = options.into();
        let token = LyricsFetchToken::new();

        self.rt.block_on(async {
            let cb = upgrade_listener.map(|listener| {
                let tid = track_id.clone();
                move |upgraded: LyricsDocument| {
                    let ffi_doc = FfiLyricsDocument::from_core(upgraded, user_offset);
                    listener.on_lyrics_upgraded(tid, ffi_doc);
                }
            });

            match self.lyrics_v2.fetch(&core_track, opts, &token, cb).await {
                Some(doc) => FfiLyricsDocument::from_core(doc, user_offset),
                None => FfiLyricsDocument::from_core(
                    LyricsDocument::temporary_failure(String::new(), "Cancelled"),
                    user_offset,
                ),
            }
        })
    }

    pub fn get_lyrics_user_offset_ms(&self, track: FfiTrack) -> i32 {
        let core_track = track.to_core_track();
        self.lyrics_v2.user_offset_ms(&core_track)
    }

    pub fn set_lyrics_user_offset_ms(&self, track: FfiTrack, offset_ms: i32) {
        let core_track = track.to_core_track();
        self.lyrics_v2.set_user_offset_ms(&core_track, offset_ms);
    }

    pub fn check_ai_tracks(&self, ids: Vec<String>) -> Vec<FfiAiResult> {
        self.rt.block_on(async {
            let results = ai::ai_check_tracks(ids).await.unwrap_or_default();
            results
                .into_iter()
                .map(|r| FfiAiResult {
                    id: r.id,
                    is_ai: r.ai,
                    score: r.score,
                })
                .collect()
        })
    }

    pub fn fetch_artist_info(
        &self,
        artist_name: String,
    ) -> Result<Option<FfiArtistInfo>, FlowlyError> {
        self.rt.block_on(async {
            let ym = self.yandex.read().await;
            let info = ym.fetch_artist_info(&artist_name).await?;
            Ok(info.map(FfiArtistInfo::from))
        })
    }

    pub fn fetch_artist_tracks(
        &self,
        artist_id: String,
        page: u32,
        page_size: u32,
    ) -> Result<Vec<FfiTrack>, FlowlyError> {
        self.rt.block_on(async {
            let ym = self.yandex.read().await;
            let tracks = ym.fetch_artist_tracks(&artist_id, page, page_size).await?;
            Ok(tracks.into_iter().map(FfiTrack::from).collect())
        })
    }

    pub fn fetch_liked_artist_ids(&self) -> Result<Vec<String>, FlowlyError> {
        self.rt.block_on(async {
            let ym = self.yandex.read().await;
            Ok(ym.fetch_liked_artist_ids().await?)
        })
    }

    pub fn set_artist_like(&self, artist_id: String, liked: bool) -> Result<(), FlowlyError> {
        self.rt.block_on(async {
            let ym = self.yandex.read().await;
            Ok(ym.set_artist_like(&artist_id, liked).await?)
        })
    }

    pub fn fetch_album_tracks(&self, album_id: String) -> Result<Vec<FfiTrack>, FlowlyError> {
        self.rt.block_on(async {
            let ym = self.yandex.read().await;
            let tracks = ym.fetch_album_tracks(&album_id).await?;
            Ok(tracks.into_iter().map(FfiTrack::from).collect())
        })
    }

    pub fn fetch_album_details(
        &self,
        album_id: String,
    ) -> Result<Option<FfiAlbumDetails>, FlowlyError> {
        self.rt.block_on(async {
            let ym = self.yandex.read().await;
            let details = ym.fetch_album_details(&album_id).await?;
            Ok(details.map(FfiAlbumDetails::from))
        })
    }

    pub fn fetch_liked_album_ids(&self) -> Result<Vec<String>, FlowlyError> {
        self.rt.block_on(async {
            let ym = self.yandex.read().await;
            Ok(ym.fetch_liked_album_ids().await?)
        })
    }

    pub fn set_album_like(&self, album_id: String, liked: bool) -> Result<(), FlowlyError> {
        self.rt.block_on(async {
            let ym = self.yandex.read().await;
            Ok(ym.set_album_like(&album_id, liked).await?)
        })
    }

    pub fn fetch_liked_playlist_ids(&self) -> Result<Vec<String>, FlowlyError> {
        self.rt.block_on(async {
            let ym = self.yandex.read().await;
            Ok(ym.fetch_liked_playlist_ids().await?)
        })
    }

    pub fn set_playlist_like(
        &self,
        owner_uid: String,
        kind: String,
        liked: bool,
    ) -> Result<(), FlowlyError> {
        self.rt.block_on(async {
            let ym = self.yandex.read().await;
            Ok(ym.set_playlist_like(&owner_uid, &kind, liked).await?)
        })
    }

    pub fn rename_yandex_playlist(
        &self,
        kind: String,
        new_title: String,
    ) -> Result<(), FlowlyError> {
        self.rt.block_on(async {
            let ym = self.yandex.read().await;
            Ok(ym.rename_yandex_playlist(&kind, &new_title).await?)
        })
    }

    pub fn remove_track_from_yandex_playlist(
        &self,
        kind: String,
        revision: u32,
        from_index: u32,
        to_index: u32,
    ) -> Result<u32, FlowlyError> {
        self.rt.block_on(async {
            let ym = self.yandex.read().await;
            Ok(ym
                .remove_track_from_yandex_playlist(&kind, revision, from_index, to_index)
                .await?)
        })
    }

    pub fn translate_lines(&self, lines: Vec<String>, target_lang: String) -> Vec<String> {
        if lines.is_empty() {
            return Vec::new();
        }
        self.rt.block_on(async {
            let client = network::proxy::shared_direct_client();

            // Preserve line count by replacing empty lines with a placeholder
            let normalized: Vec<String> = lines
                .iter()
                .map(|l| {
                    if l.trim().is_empty() {
                        "—".to_string()
                    } else {
                        l.clone()
                    }
                })
                .collect();
            let joined = normalized.join("\n");

            if let Ok(resp) = client
                .post("https://translate.googleapis.com/translate_a/single")
                .form(&[
                    ("client", "gtx"),
                    ("sl", "auto"),
                    ("tl", target_lang.as_str()),
                    ("dt", "t"),
                    ("q", joined.as_str()),
                ])
                .send()
                .await
            {
                if let Ok(json) = resp.json::<serde_json::Value>().await {
                    let mut full = String::new();
                    if let Some(chunks) = json.get(0).and_then(|v| v.as_array()) {
                        for chunk in chunks {
                            if let Some(part) = chunk.get(0).and_then(|s| s.as_str()) {
                                full.push_str(part);
                            }
                        }
                    }
                    if !full.is_empty() {
                        return full
                            .split('\n')
                            .map(|s| {
                                let t = s.trim();
                                if t == "—" || t == "-" {
                                    String::new()
                                } else {
                                    t.to_string()
                                }
                            })
                            .collect();
                    }
                }
            }
            Vec::new()
        })
    }

    pub fn fetch_track_videoshot(&self, track_id: String) -> Option<String> {
        self.rt.block_on(async {
            let ym = self.yandex.read().await;
            let raw_id = track_id.strip_prefix("ym:").unwrap_or(&track_id);
            let val = ym.yandex_get(&format!("/tracks/{raw_id}")).await.ok()?;
            val["result"]
                .as_array()
                .and_then(|arr| arr.first())
                .and_then(|t| t["backgroundVideoUri"].as_str())
                .filter(|s| !s.trim().is_empty())
                .map(String::from)
        })
    }

    pub fn audio_cache_mb(&self) -> u64 {
        self.ios_audio_cache.total_bytes() / (1024 * 1024)
    }

    pub fn clear_audio_cache(&self) {
        self.ios_audio_cache.clear_all();
    }

    /// Warms up the fckcensordata map in the background without blocking playback.
    pub fn warm_censor_cache(&self) {
        self.rt.block_on(async {
            {
                if self.censor_map.read().await.is_some() {
                    return;
                }
            }
            if let Ok(val) = ai::censor_fetch_list().await {
                let mut parsed = HashMap::new();
                if let Some(obj) = val.as_object() {
                    for (k, v) in obj {
                        if let Some(clean_id) = v.as_str() {
                            parsed.insert(k.clone(), clean_id.to_string());
                        } else if let Some(clean_id) = v.get("id").and_then(|x| x.as_str()) {
                            parsed.insert(k.clone(), clean_id.to_string());
                        }
                    }
                }
                *self.censor_map.write().await = Some(parsed);
            }
        });
    }

    /// Non-blocking check whether `track_id` already has a valid cached file in `AudioCacheV2`.
    pub fn is_track_cached(&self, track_id: String) -> bool {
        let is_direct_url = track_id.starts_with("http://") || track_id.starts_with("https://");
        let cache_key: String = if is_direct_url {
            use md5::{Digest, Md5};
            let mut h = Md5::new();
            h.update(track_id.as_bytes());
            format!("public_direct_{:x}", h.finalize())
        } else {
            let quality = self.cached_quality.load(std::sync::atomic::Ordering::Acquire);
            let account_scope = self
                .cached_scope
                .read()
                .map(|g| g.clone())
                .unwrap_or_else(|_| "ym_anon".to_string());
            let safe_id: String = track_id
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            format!("{account_scope}_ym_q{quality}_{safe_id}")
        };
        self.ios_audio_cache.lookup(&cache_key).is_some()
    }

    /// Sets DNS resolution order (`doh_first = true` tries DoH before System DNS).
    pub fn set_dns_order_mode(&self, doh_first: bool) {
        network::doh::set_dns_order_mode(if doh_first {
            network::doh::DnsOrderMode::DohFirst
        } else {
            network::doh::DnsOrderMode::SystemFirst
        });
        network::proxy::refresh_direct_client();
        self.rt.block_on(async {
            let mut ym = self.yandex.write().await;
            ym.refresh_http_client();
        });
    }

    /// Runs an isolated side-by-side DNS + Cold/Warm HTTPS TTFB A/B benchmark (SystemFirst vs DohFirst)
    /// without mutating global DNS mode or active HTTP client pools.
    pub fn benchmark_dns_ab(&self) -> String {
        struct ModeResolver {
            inner: Arc<network::doh::DohResolver>,
            mode: network::doh::DnsOrderMode,
        }
        impl reqwest::dns::Resolve for ModeResolver {
            fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
                let host = name.as_str().to_string();
                let inner = Arc::clone(&self.inner);
                let mode = self.mode;
                Box::pin(async move {
                    let ips = inner.resolve_host_with_mode(&host, mode, false).await?;
                    let addrs: reqwest::dns::Addrs =
                        Box::new(ips.into_iter().map(|ip| std::net::SocketAddr::new(ip, 0)));
                    Ok(addrs)
                })
            }
        }

        self.rt.block_on(async {
            let resolver = network::proxy::shared_doh();
            let mut lines = Vec::new();
            for (label, mode) in [
                ("SystemFirst", network::doh::DnsOrderMode::SystemFirst),
                ("DohFirst", network::doh::DnsOrderMode::DohFirst),
            ] {
                for host in ["api.music.yandex.net", "storage.mds.yandex.net"] {
                    let dns_t0 = std::time::Instant::now();
                    let dns_res = resolver.resolve_host_with_mode(host, mode, false).await;
                    let dns_ms = dns_t0.elapsed().as_secs_f64() * 1000.0;
                    let ip_str = match &dns_res {
                        Ok(ips) => ips.first().map(|i| i.to_string()).unwrap_or_else(|| "none".into()),
                        Err(e) => format!("err:{e}"),
                    };
                    let cold_client = reqwest::Client::builder()
                        .read_timeout(std::time::Duration::from_secs(10))
                        .connect_timeout(std::time::Duration::from_secs(8))
                        .http1_only()
                        .no_proxy()
                        .dns_resolver(Arc::new(ModeResolver {
                            inner: Arc::clone(&resolver),
                            mode,
                        }))
                        .build()
                        .unwrap_or_else(|_| reqwest::Client::new());
                    let url = format!("https://{host}/");
                    let c_t0 = std::time::Instant::now();
                    let c_ok = cold_client.head(&url).send().await.is_ok();
                    let cold_ms = c_t0.elapsed().as_secs_f64() * 1000.0;

                    let w_t0 = std::time::Instant::now();
                    let w_ok = cold_client.head(&url).send().await.is_ok();
                    let warm_ms = w_t0.elapsed().as_secs_f64() * 1000.0;

                    lines.push(format!(
                        "{label} {host}: dns={dns_ms:.1}ms ({ip_str}) cold_ttfb={cold_ms:.1}ms(ok={c_ok}) warm_ttfb={warm_ms:.1}ms(ok={w_ok})"
                    ));
                }
            }
            lines.join("\n")
        })
    }

    /// Non-blocking lookup in the in-memory censor map (returns `None` if not warmed yet or currently writing).
    pub fn resolve_clean_track_id(&self, track_id: String) -> Option<String> {
        let guard = self.censor_map.try_read().ok()?;
        let map = guard.as_ref()?;
        let raw = track_id.strip_prefix("ym:").unwrap_or(&track_id);
        map.get(raw).cloned()
    }

    fn is_track_playable_ref(
        &self,
        track: &FfiTrack,
        censor_bypass_enabled: bool,
        is_offline: bool,
    ) -> bool {
        if track.is_available {
            return true;
        }
        if is_offline || self.is_track_cached(track.id.clone()) {
            return true;
        }
        if censor_bypass_enabled && self.resolve_clean_track_id(track.id.clone()).is_some() {
            return true;
        }
        false
    }

    /// Shared availability check accounting for Yandex API flags, local cache/offline copies, and UNCUT versions.
    pub fn is_track_playable(
        &self,
        track: FfiTrack,
        censor_bypass_enabled: bool,
        is_offline: bool,
    ) -> bool {
        self.is_track_playable_ref(&track, censor_bypass_enabled, is_offline)
    }

    /// Filters a track collection preserving order and duplicates without mutating server playlists.
    pub fn filter_available_tracks(
        &self,
        tracks: Vec<FfiTrack>,
        censor_bypass_enabled: bool,
        offline_ids: Vec<String>,
    ) -> Vec<FfiTrack> {
        let offline_set: std::collections::HashSet<&str> =
            offline_ids.iter().map(|s| s.as_str()).collect();
        tracks
            .into_iter()
            .filter(|t| {
                self.is_track_playable_ref(
                    t,
                    censor_bypass_enabled,
                    offline_set.contains(t.id.as_str()),
                )
            })
            .collect()
    }

    /// Resolves the Yandex Music CDN URL for `track_id` (or downloads directly if `track_id`
    /// is already an `http(s)://` URL from FckCensorData), streams it atomically into the bounded
    /// LRU `AudioCacheV2` with per-key deduplication and account/quality isolation, and returns the local file path.
    pub fn resolve_and_cache_track(&self, track_id: String) -> Result<String, FlowlyError> {
        Ok(self.resolve_and_cache_track_detailed(track_id)?.local_path)
    }

    pub fn resolve_and_cache_track_detailed(
        &self,
        track_id: String,
    ) -> Result<FfiTrackResolveResult, FlowlyError> {
        self.resolve_and_cache_track_inner(track_id, None)
    }

    pub fn resolve_and_cache_track_for_preload(
        &self,
        track_id: String,
    ) -> Result<FfiTrackResolveResult, FlowlyError> {
        let notify = Arc::new(tokio::sync::Notify::new());
        if let Ok(mut map) = self.preload_cancels.lock() {
            map.insert(track_id.clone(), Arc::clone(&notify));
        }
        let res = self.resolve_and_cache_track_inner(track_id.clone(), Some(notify));
        if let Ok(mut map) = self.preload_cancels.lock() {
            map.remove(&track_id);
        }
        res
    }

    pub fn cancel_preload_download(&self, track_id: String) {
        if let Ok(mut map) = self.preload_cancels.lock() {
            if let Some(n) = map.remove(&track_id) {
                n.notify_waiters();
            }
        }
    }

    pub fn cancel_all_preload_downloads(&self, except_track_id: Option<String>) {
        if let Ok(mut map) = self.preload_cancels.lock() {
            let keys: Vec<String> = map
                .keys()
                .filter(|k| except_track_id.as_deref() != Some(k.as_str()))
                .cloned()
                .collect();
            for k in keys {
                if let Some(n) = map.remove(&k) {
                    n.notify_waiters();
                }
            }
        }
    }

    /// Returns the Rust Core version and compiled Git SHA for build verification.
    pub fn core_build_id(&self) -> String {
        format!("{}-{}", env!("CARGO_PKG_VERSION"), env!("FLOWLY_GIT_SHA"))
    }

    /// Starts progressive HTTP + Symphonia streaming for a cold track (or returns `cached_path` on cache hit).
    pub fn start_progressive_stream(
        &self,
        track_id: String,
    ) -> Result<FfiProgressiveStreamInfo, FlowlyError> {
        self.start_progressive_stream_with_prebuffer(track_id, 6_144)
    }

    /// Starts progressive HTTP + Symphonia streaming with a caller-specified initial PCM prebuffer (in frames).
    pub fn start_progressive_stream_with_prebuffer(
        &self,
        track_id: String,
        initial_prebuffer_frames: u32,
    ) -> Result<FfiProgressiveStreamInfo, FlowlyError> {
        use std::sync::atomic::Ordering;
        let prebuffer_frames = (initial_prebuffer_frames as usize).clamp(4_096, 88_200);
        self.rt.block_on(async {
            let is_direct_url =
                track_id.starts_with("http://") || track_id.starts_with("https://");
            let fast_scope = self.cached_scope.read().map(|g| g.clone()).unwrap_or_else(|_| "ym_anon".to_string());
            let fast_quality = self.cached_quality.load(Ordering::Relaxed);

            let make_cache_key = |scope: &str, q: u8| -> String {
                if is_direct_url {
                    use md5::{Digest, Md5};
                    let mut h = Md5::new();
                    h.update(track_id.as_bytes());
                    format!("public_direct_{:x}", h.finalize())
                } else {
                    let safe_id: String = track_id
                        .chars()
                        .map(|c| {
                            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                                c
                            } else {
                                '_'
                            }
                        })
                        .collect();
                    format!("{scope}_ym_q{q}_{safe_id}")
                }
            };

            let fast_key = make_cache_key(&fast_scope, fast_quality);
            if let Some(hit) = self.ios_audio_cache.lookup(&fast_key) {
                return Ok(FfiProgressiveStreamInfo {
                    stream_id: 0,
                    raw_ptr: 0,
                    generation: 0,
                    cache_key: fast_key,
                    cached_path: Some(hit.to_string_lossy().to_string()),
                    sample_rate: 0,
                    channels: 0,
                    codec_name: String::new(),
                    bit_depth: None,
                    bitrate_kbps: None,
                    is_lossless: false,
                    is_seekable: true,
                    endpoint_host: "cache://AudioCacheV2".to_string(),
                    url_resolve_ms: 0.0,
                    http_ttfb_ms: 0.0,
                    initial_buffer_ms: 0.0,
                    probe_ms: 0.0,
                    first_pcm_ms: 0.0,
                    buffer_ready_ms: 0.0,
                    retries_count: 0,
                });
            }

            let (start_epoch, account_scope, quality) = {
                let ym = self.yandex.read().await;
                (ym.auth_epoch(), ym.account_scope(), ym.quality())
            };
            let cache_key = make_cache_key(&account_scope, quality);
            if cache_key != fast_key {
                if let Some(hit) = self.ios_audio_cache.lookup(&cache_key) {
                    return Ok(FfiProgressiveStreamInfo {
                        stream_id: 0,
                        raw_ptr: 0,
                        generation: 0,
                        cache_key,
                        cached_path: Some(hit.to_string_lossy().to_string()),
                        sample_rate: 0,
                        channels: 0,
                        codec_name: String::new(),
                        bit_depth: None,
                        bitrate_kbps: None,
                        is_lossless: false,
                        is_seekable: true,
                        endpoint_host: "cache://AudioCacheV2".to_string(),
                        url_resolve_ms: 0.0,
                        http_ttfb_ms: 0.0,
                        initial_buffer_ms: 0.0,
                        probe_ms: 0.0,
                        first_pcm_ms: 0.0,
                        buffer_ready_ms: 0.0,
                        retries_count: 0,
                    });
                }
            }

            let mut retried_expired = false;
            let mut total_url_ms: f64 = 0.0;
            let mut total_retries: u32 = 0;
            let mut last_host = String::new();
            let (resp, ttfb_ms, active_url, active_client) = loop {
                let url_t0 = std::time::Instant::now();
                let (url, client, use_shared_direct) = if is_direct_url {
                    (track_id.clone(), network::proxy::shared_direct_client(), true)
                } else {
                    let ym = self.yandex.read().await;
                    if ym.auth_epoch() != start_epoch {
                        return Err(FlowlyError::Auth {
                            msg: "Account changed during progressive stream resolution".to_string(),
                        });
                    }
                    let is_direct = ym.is_direct_proxy();
                    let url = ym.resolve_playback_url(&track_id).await?.ok_or_else(|| {
                        FlowlyError::NotFound {
                            msg: format!("No playback URL for track {track_id}"),
                        }
                    })?;
                    (url, ym.http_client(), is_direct)
                };
                total_url_ms += url_t0.elapsed().as_secs_f64() * 1000.0;
                if let Ok(parsed) = url::Url::parse(&url) {
                    last_host = parsed.host_str().unwrap_or("cdn").to_string();
                }

                let ttfb_t0 = std::time::Instant::now();
                let (resp_res, attempt_retries) =
                    network::proxy::send_idempotent_with_retry_counted(2, || {
                        let req_client = if use_shared_direct {
                            network::proxy::shared_direct_client()
                        } else {
                            client.clone()
                        };
                        req_client.get(&url).send()
                    })
                    .await;
                total_retries = total_retries.saturating_add(attempt_retries as u32);
                let resp = resp_res.map_err(|e| FlowlyError::Network { msg: e.to_string() })?;
                let ttfb_ms = ttfb_t0.elapsed().as_secs_f64() * 1000.0;

                let status = resp.status();
                if !is_direct_url
                    && !retried_expired
                    && (status == reqwest::StatusCode::FORBIDDEN
                        || status == reqwest::StatusCode::GONE)
                {
                    retried_expired = true;
                    total_retries = total_retries.saturating_add(1);
                    let ym = self.yandex.read().await;
                    ym.invalidate_resolved_url(&track_id);
                    continue;
                }
                if !status.is_success() {
                    return Err(FlowlyError::Network {
                        msg: format!("HTTP {} starting progressive stream", status),
                    });
                }
                break (resp, ttfb_ms, url, client);
            };

            let ext_hint = resp
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .and_then(|ct| {
                    let c = ct.to_lowercase();
                    if c.contains("flac") {
                        Some("flac".to_string())
                    } else if c.contains("mpeg") || c.contains("mp3") {
                        Some("mp3".to_string())
                    } else if c.contains("mp4") || c.contains("aac") {
                        Some("m4a".to_string())
                    } else if c.contains("ogg") {
                        Some("ogg".to_string())
                    } else if c.contains("wav") {
                        Some("wav".to_string())
                    } else {
                        None
                    }
                });

            let stream_id = self.progressive_gen.fetch_add(1, Ordering::AcqRel) + 1;
            // Fast initial prebuffer (~139ms at 44.1kHz) so cold TLS resume doesn't stall Initial Buffer;
            // BoundedPcmRingBuffer adaptively increases recovery prebuffer if an underrun occurs.
            let cfg = progressive_stream::StreamConfig {
                generation: stream_id,
                initial_prebuffer_frames: prebuffer_frames,
                ..Default::default()
            };

            struct YandexStreamRecovery {
                yandex: Arc<tokio::sync::RwLock<YandexMusicProvider>>,
                track_id: String,
                is_direct: bool,
                start_epoch: u64,
                client: reqwest::Client,
                url: std::sync::Mutex<String>,
            }

            impl progressive_stream::StreamRecoveryProvider for YandexStreamRecovery {
                fn http_client(&self) -> reqwest::Client {
                    self.client.clone()
                }
                fn current_url(&self) -> String {
                    self.url.lock().map(|g| g.clone()).unwrap_or_default()
                }
                fn refresh_url<'a>(
                    &'a self,
                ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Option<String>> + Send + 'a>> {
                    Box::pin(async move {
                        if self.is_direct {
                            return None;
                        }
                        let ym = self.yandex.read().await;
                        if ym.auth_epoch() != self.start_epoch {
                            return None;
                        }
                        ym.invalidate_resolved_url(&self.track_id);
                        if let Ok(Some(fresh)) = ym.resolve_playback_url(&self.track_id).await {
                            if let Ok(mut g) = self.url.lock() {
                                *g = fresh.clone();
                            }
                            return Some(fresh);
                        }
                        None
                    })
                }
            }

            let recovery: Arc<dyn progressive_stream::StreamRecoveryProvider> =
                Arc::new(YandexStreamRecovery {
                    yandex: Arc::clone(&self.yandex),
                    track_id: track_id.clone(),
                    is_direct: is_direct_url,
                    start_epoch,
                    client: active_client,
                    url: std::sync::Mutex::new(active_url),
                });

            let buf_t0 = std::time::Instant::now();
            let session = progressive_stream::ProgressiveStreamSession::start_with_recovery(
                resp,
                Some(Arc::clone(&self.ios_audio_cache)),
                Some(cache_key.clone()),
                ext_hint,
                cfg,
                Arc::clone(&self.progressive_gen),
                Some(recovery),
            );

            // Wait for initial prebuffer (target ~150-350ms, bounded at 3s)
            loop {
                let st = session.pcm.state();
                match st {
                    progressive_stream::StreamState::Ready | progressive_stream::StreamState::Eof => {
                        break;
                    }
                    progressive_stream::StreamState::NetworkError(msg) => {
                        session.cancel();
                        return Err(FlowlyError::Network { msg });
                    }
                    progressive_stream::StreamState::Cancelled => {
                        return Err(FlowlyError::Internal {
                            msg: "Progressive stream cancelled".to_string(),
                        });
                    }
                    _ => {
                        if buf_t0.elapsed() > std::time::Duration::from_secs(8) {
                            session.cancel();
                            return Err(FlowlyError::Network {
                                msg: "Timed out buffering initial PCM frames".to_string(),
                            });
                        }
                        tokio::time::sleep(std::time::Duration::from_millis(8)).await;
                    }
                }
            }
            let initial_buffer_ms = buf_t0.elapsed().as_secs_f64() * 1000.0;
            session.mark_buffer_ready_now();
            let breakdown = session.timing_breakdown();
            let sample_rate = session.pcm.sample_rate().max(44_100);
            let channels = session.pcm.channels().max(1) as u32;
            let meta = session.format_meta();
            let metrics = session.metrics();
            let raw_ptr = Arc::as_ptr(&session) as u64;

            if let Ok(mut map) = self.progressive_streams.lock() {
                map.insert(stream_id, (cache_key.clone(), session));
            }

            Ok(FfiProgressiveStreamInfo {
                stream_id,
                raw_ptr,
                generation: stream_id,
                cache_key,
                cached_path: None,
                sample_rate,
                channels,
                codec_name: meta.as_ref().map(|m| m.codec_name.clone()).unwrap_or_else(|| "Audio".to_string()),
                bit_depth: meta.as_ref().and_then(|m| m.bit_depth),
                bitrate_kbps: meta.as_ref().and_then(|m| m.bitrate_kbps),
                is_lossless: meta.as_ref().is_some_and(|m| m.is_lossless),
                is_seekable: metrics.is_seekable,
                endpoint_host: last_host,
                url_resolve_ms: total_url_ms,
                http_ttfb_ms: ttfb_ms,
                initial_buffer_ms,
                probe_ms: breakdown.probe_ms,
                first_pcm_ms: breakdown.first_pcm_ms,
                buffer_ready_ms: breakdown.buffer_ready_ms,
                retries_count: total_retries,
            })
        })
    }

    pub fn progressive_stream_metrics(
        &self,
        stream_id: u64,
    ) -> Option<FfiProgressiveStreamMetrics> {
        let (cache_key, session) = {
            let map = self.progressive_streams.lock().ok()?;
            map.get(&stream_id).cloned()?
        };
        let m = session.metrics();
        let st_code = match session.pcm.state() {
            progressive_stream::StreamState::Buffering => progressive_stream::STREAM_STATE_BUFFERING,
            progressive_stream::StreamState::Ready => progressive_stream::STREAM_STATE_READY,
            progressive_stream::StreamState::UnderrunRecovering => {
                progressive_stream::STREAM_STATE_UNDERRUN
            }
            progressive_stream::StreamState::Eof => progressive_stream::STREAM_STATE_EOF,
            progressive_stream::StreamState::NetworkError(_) => {
                progressive_stream::STREAM_STATE_ERROR
            }
            progressive_stream::StreamState::Cancelled => progressive_stream::STREAM_STATE_CANCELLED,
        };
        let cached_path = if m.cache_committed {
            self.ios_audio_cache
                .lookup(&cache_key)
                .map(|p| p.to_string_lossy().to_string())
        } else {
            None
        };
        Some(FfiProgressiveStreamMetrics {
            state_code: st_code,
            available_frames: session.pcm.available_frames() as u64,
            frames_decoded: m.frames_decoded,
            frames_consumed: m.frames_consumed,
            underrun_count: m.underrun_count,
            retries_count: m.retries_count,
            cache_committed: m.cache_committed,
            is_seekable: m.is_seekable,
            cached_path,
        })
    }

    pub fn seek_progressive_stream(&self, stream_id: u64, target_sec: f64) -> FfiProgressiveSeekResult {
        let session = {
            let Ok(map) = self.progressive_streams.lock() else {
                return FfiProgressiveSeekResult { accepted: false, actual_sec: 0.0 };
            };
            map.get(&stream_id).map(|(_, s)| Arc::clone(s))
        };
        let Some(session) = session else {
            return FfiProgressiveSeekResult { accepted: false, actual_sec: 0.0 };
        };
        match session.seek_to_sec(target_sec) {
            Ok(actual_sec) => FfiProgressiveSeekResult {
                accepted: true,
                actual_sec,
            },
            Err(_) => FfiProgressiveSeekResult {
                accepted: false,
                actual_sec: 0.0,
            },
        }
    }

    pub fn seek_and_prebuffer_progressive_cue(
        &self,
        stream_id: u64,
        target_sec: f64,
        min_buffer_ms: u32,
    ) -> FfiProgressiveCueResult {
        let t0 = std::time::Instant::now();
        let session = {
            let Ok(map) = self.progressive_streams.lock() else {
                return FfiProgressiveCueResult {
                    accepted: false,
                    requested_cue_sec: target_sec,
                    executed_cue_sec: 0.0,
                    cue_accuracy_ms: 0.0,
                    cue_prepare_ms: 0.0,
                    downloaded_bytes: 0,
                    buffer_ready_ms: 0.0,
                    underrun_count: 0,
                    fallback_reason: Some("stream_map_lock_unavailable".to_string()),
                };
            };
            map.get(&stream_id).map(|(_, s)| Arc::clone(s))
        };
        let Some(session) = session else {
            return FfiProgressiveCueResult {
                accepted: false,
                requested_cue_sec: target_sec,
                executed_cue_sec: 0.0,
                cue_accuracy_ms: 0.0,
                cue_prepare_ms: 0.0,
                downloaded_bytes: 0,
                buffer_ready_ms: 0.0,
                underrun_count: 0,
                fallback_reason: Some("progressive_stream_missing".to_string()),
            };
        };

        let actual_sec = match session.seek_to_sec(target_sec) {
            Ok(sec) => sec,
            Err(err) => {
                let m = session.metrics();
                return FfiProgressiveCueResult {
                    accepted: false,
                    requested_cue_sec: target_sec,
                    executed_cue_sec: 0.0,
                    cue_accuracy_ms: 0.0,
                    cue_prepare_ms: (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0,
                    downloaded_bytes: m.bytes_received,
                    buffer_ready_ms: 0.0,
                    underrun_count: m.underrun_count,
                    fallback_reason: Some(err),
                };
            }
        };

        // Wait briefly (up to 1.2s) for minimum PCM window at the new cue without blocking playback
        let min_frames = ((min_buffer_ms.clamp(100, 2000) as f64 / 1000.0) * 44_100.0) as u64;
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(1200);
        loop {
            let m = session.metrics();
            let avail = m.frames_decoded.saturating_sub(m.frames_consumed);
            let st = session.pcm.state();
            if matches!(st, progressive_stream::StreamState::NetworkError(_) | progressive_stream::StreamState::Cancelled) {
                return FfiProgressiveCueResult {
                    accepted: false,
                    requested_cue_sec: target_sec,
                    executed_cue_sec: actual_sec,
                    cue_accuracy_ms: ((actual_sec - target_sec).abs() * 1000.0 * 100.0).round() / 100.0,
                    cue_prepare_ms: (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0,
                    downloaded_bytes: m.bytes_received,
                    buffer_ready_ms: (avail as f64 / 44.1 * 100.0).round() / 100.0,
                    underrun_count: m.underrun_count,
                    fallback_reason: Some(format!("stream_state_{:?}", st)),
                };
            }
            if avail >= min_frames || st == progressive_stream::StreamState::Eof || std::time::Instant::now() >= deadline {
                return FfiProgressiveCueResult {
                    accepted: true,
                    requested_cue_sec: target_sec,
                    executed_cue_sec: actual_sec,
                    cue_accuracy_ms: ((actual_sec - target_sec).abs() * 1000.0 * 100.0).round() / 100.0,
                    cue_prepare_ms: (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0,
                    downloaded_bytes: m.bytes_received,
                    buffer_ready_ms: (avail as f64 / 44.1 * 100.0).round() / 100.0,
                    underrun_count: m.underrun_count,
                    fallback_reason: None,
                };
            }
            std::thread::sleep(std::time::Duration::from_millis(12));
        }
    }

    /// Rebuilds stale HTTP connection pools, DNS cache, and expired CDN URL cache after
    /// long background suspension or network path change without resetting user auth.
    pub fn prepare_network_for_resume(
        &self,
        idle_secs: u64,
        network_changed: bool,
    ) -> FfiResumeRecoveryResult {
        if idle_secs < 60 && !network_changed {
            return FfiResumeRecoveryResult {
                did_refresh: false,
                reason: "short_idle".to_string(),
                time_to_ready_ms: 0.0,
            };
        }
        let t0 = std::time::Instant::now();
        network::doh::clear_dns_cache();
        network::proxy::refresh_direct_client();
        if let Ok(mut ym) = self.yandex.try_write() {
            ym.clear_resolve_cache();
            ym.refresh_http_client();
        } else if let Ok(ym) = self.yandex.try_read() {
            ym.clear_resolve_cache();
        }
        let reason = if network_changed && idle_secs >= 60 {
            "foreground_idle_and_network_change"
        } else if network_changed {
            "network_recovered"
        } else {
            "foreground_idle"
        };
        FfiResumeRecoveryResult {
            did_refresh: true,
            reason: reason.to_string(),
            time_to_ready_ms: t0.elapsed().as_secs_f64() * 1000.0,
        }
    }

    pub fn cancel_progressive_stream(&self, stream_id: u64) {
        if let Ok(map) = self.progressive_streams.lock() {
            if let Some((_, session)) = map.get(&stream_id) {
                session.cancel();
            }
        }
    }

    /// Releases the `Arc<ProgressiveStreamSession>` ONLY after `AVAudioSourceNode` is stopped & detached.
    pub fn release_progressive_stream(&self, stream_id: u64) {
        if let Ok(mut map) = self.progressive_streams.lock() {
            if let Some((_, session)) = map.remove(&stream_id) {
                session.cancel();
            }
        }
    }

    pub fn get_cached_audio_analysis(&self, track_id: String) -> Option<AudioAnalysisV2> {
        self.audio_analyzer.get_cached(&track_id)
    }

    pub fn is_analyzing_audio(&self, track_id: String) -> bool {
        self.audio_analyzer.is_analyzing(&track_id)
    }

    pub fn cancel_audio_analysis(&self, track_id: String) {
        self.audio_analyzer.cancel(&track_id);
    }

    pub fn clear_audio_analysis_cache(&self) {
        self.audio_analyzer.clear_cache();
    }

    pub fn begin_audio_analysis(
        &self,
        track_id: String,
        sample_rate_hz: u32,
        channels: u16,
        duration_sec: f64,
    ) -> Arc<FfiAudioAnalyzerSession> {
        let inner = self
            .audio_analyzer
            .begin_session(track_id, sample_rate_hz, channels, duration_sec);
        Arc::new(FfiAudioAnalyzerSession { inner })
    }

    pub fn plan_transition(&self, req: TransitionPlanRequest) -> TransitionPlan {
        self.transition_planner.plan(&req)
    }

    pub fn bake_dsp_curve(
        &self,
        style: transition_planner::models::TransitionFxStyle,
        steps: u32,
    ) -> Vec<transition_planner::models::FfiDspFrame> {
        transition_planner::offline_render::bake_dsp_curve(style, steps)
    }

    pub fn current_prerender_generation(&self) -> u64 {
        self.prerender_generation.load(std::sync::atomic::Ordering::Acquire)
    }

    pub fn cancel_transition_prerender(&self) -> u64 {
        self.prerender_generation
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel)
            + 1
    }

    pub fn prerender_transition(
        &self,
        from_path: String,
        to_path: String,
        plan: TransitionPlan,
        expected_generation: u64,
    ) -> Option<transition_planner::prerender_cache::FfiPreRenderedTransition> {
        transition_planner::prerender_cache::prerender_transition_to_cache(
            &self.prerender_cache,
            &self.prerender_generation,
            &from_path,
            &to_path,
            &plan,
            expected_generation,
        )
    }

    pub fn clear_transition_prerender_cache(&self) {
        self.prerender_cache.clear();
    }

    pub fn get_transition_prerender_stats(
        &self,
    ) -> transition_planner::prerender_cache::FfiPreRenderCacheStats {
        self.prerender_cache.stats()
    }

    pub fn recommend_dsp_preset(
        &self,
        from_analysis: Option<audio_analyzer::AudioAnalysisV2>,
        to_analysis: Option<audio_analyzer::AudioAnalysisV2>,
    ) -> transition_planner::models::TransitionFxStyle {
        let compat = match (from_analysis.as_ref().and_then(|a| a.camelot_key.as_deref()),
                            to_analysis.as_ref().and_then(|a| a.camelot_key.as_deref())) {
            (Some(c1), Some(c2)) if c1 == c2 => transition_planner::KeyCompatibilityLevel::HarmonicMatch,
            (Some(_), Some(_)) => transition_planner::KeyCompatibilityLevel::Compatible,
            _ => transition_planner::KeyCompatibilityLevel::Unknown,
        };
        transition_planner::planner::recommend_dsp_preset(
            from_analysis.as_ref(),
            to_analysis.as_ref(),
            compat,
        )
    }

    pub fn invalidate_transition_plans(&self, account_epoch: u64, queue_generation: u64) {
        self.transition_planner
            .invalidate_for_context(account_epoch, queue_generation);
    }

    pub fn clear_transition_plans(&self) {
        self.transition_planner.clear();
    }

    pub fn plan_smart_queue(&self, req: SmartQueueRequest) -> SmartQueueDecision {
        plan_smart_queue(&req)
    }

    pub fn plan_playlist_mix(
        &self,
        tracks: Vec<PlaylistMixCandidateInput>,
        settings: transition_planner::AutoMixSettingsInput,
    ) -> PlaylistMixResult {
        plan_playlist_mix(&tracks, &settings)
    }
}

impl FlowlyCore {
    fn resolve_and_cache_track_inner(
        &self,
        track_id: String,
        cancel_notify: Option<Arc<tokio::sync::Notify>>,
    ) -> Result<FfiTrackResolveResult, FlowlyError> {
        self.rt.block_on(async {
            let is_direct_url = track_id.starts_with("http://") || track_id.starts_with("https://");
            let (start_epoch, account_scope, quality) = {
                let ym = self.yandex.read().await;
                (ym.auth_epoch(), ym.account_scope(), ym.quality())
            };

            let cache_key: String = if is_direct_url {
                use md5::{Digest, Md5};
                let mut h = Md5::new();
                h.update(track_id.as_bytes());
                format!("public_direct_{:x}", h.finalize())
            } else {
                let safe_id: String = track_id
                    .chars()
                    .map(|c| {
                        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                            c
                        } else {
                            '_'
                        }
                    })
                    .collect();
                format!("{account_scope}_ym_q{quality}_{safe_id}")
            };

            let key_mutex = self.ios_audio_cache.key_lock(&cache_key).await;
            let _inflight_guard = key_mutex.lock().await;

            if let Some(hit) = self.ios_audio_cache.lookup(&cache_key) {
                return Ok(FfiTrackResolveResult {
                    local_path: hit.to_string_lossy().to_string(),
                    cache_hit: true,
                    endpoint_host: "cache://AudioCacheV2".to_string(),
                    url_resolve_ms: 0.0,
                    http_ttfb_ms: 0.0,
                    download_ms: 0.0,
                    retries: 0,
                });
            }

            let mut retried_expired = false;
            let mut retries: u32 = 0;
            let mut total_url_ms: f64 = 0.0;
            let mut last_ttfb_ms: f64 = 0.0;
            let mut last_dl_ms: f64 = 0.0;
            let mut last_host = String::new();

            let out_path = loop {
                let url_t0 = std::time::Instant::now();
                let (url, client, use_shared_direct) = if is_direct_url {
                    (track_id.clone(), network::proxy::shared_direct_client(), true)
                } else {
                    let ym = self.yandex.read().await;
                    if ym.auth_epoch() != start_epoch {
                        return Err(FlowlyError::Auth {
                            msg: "Account changed during track resolution".to_string(),
                        });
                    }
                    let is_direct = ym.is_direct_proxy();
                    let url = ym.resolve_playback_url(&track_id).await?.ok_or_else(|| {
                        FlowlyError::NotFound {
                            msg: format!("No playback URL for track {track_id}"),
                        }
                    })?;
                    (url, ym.http_client(), is_direct)
                };
                total_url_ms += url_t0.elapsed().as_secs_f64() * 1000.0;
                if let Ok(parsed) = url::Url::parse(&url) {
                    last_host = parsed.host_str().unwrap_or("cdn").to_string();
                }

                let ttfb_t0 = std::time::Instant::now();
                let (resp_res, attempt_retries) =
                    network::proxy::send_idempotent_with_retry_counted(2, || {
                        let req_client = if use_shared_direct {
                            network::proxy::shared_direct_client()
                        } else {
                            client.clone()
                        };
                        req_client.get(&url).send()
                    })
                    .await;
                retries = retries.saturating_add(attempt_retries as u32);
                let resp = resp_res.map_err(|e| FlowlyError::Network { msg: e.to_string() })?;
                last_ttfb_ms = ttfb_t0.elapsed().as_secs_f64() * 1000.0;

                let status = resp.status();
                if !is_direct_url
                    && !retried_expired
                    && (status == reqwest::StatusCode::FORBIDDEN
                        || status == reqwest::StatusCode::GONE)
                {
                    retried_expired = true;
                    retries += 1;
                    let ym = self.yandex.read().await;
                    ym.invalidate_resolved_url(&track_id);
                    continue;
                }

                if !status.is_success() {
                    return Err(FlowlyError::Network {
                        msg: format!("HTTP {} fetching audio", status),
                    });
                }

                if !is_direct_url {
                    let ym = self.yandex.read().await;
                    if ym.auth_epoch() != start_epoch {
                        return Err(FlowlyError::Auth {
                            msg: "Account changed during audio download".to_string(),
                        });
                    }
                }

                let dl_t0 = std::time::Instant::now();
                let path = if let Some(ref notify) = cancel_notify {
                    tokio::select! {
                        biased;
                        _ = notify.notified() => {
                            return Err(FlowlyError::Internal { msg: "Preload cancelled".to_string() });
                        }
                        res = self.ios_audio_cache.stream_response_to_cache(&cache_key, resp) => {
                            res.map_err(|msg| FlowlyError::Internal { msg })?
                        }
                    }
                } else {
                    self.ios_audio_cache
                        .stream_response_to_cache(&cache_key, resp)
                        .await
                        .map_err(|msg| FlowlyError::Internal { msg })?
                };
                last_dl_ms = dl_t0.elapsed().as_secs_f64() * 1000.0;
                break path;
            };

            let path_str = out_path.to_string_lossy().to_string();
            if let Some(listener) = self.listener.read().await.as_ref() {
                listener.on_track_cached(track_id, path_str.clone());
            }

            Ok(FfiTrackResolveResult {
                local_path: path_str,
                cache_hit: false,
                endpoint_host: last_host,
                url_resolve_ms: total_url_ms,
                http_ttfb_ms: last_ttfb_ms,
                download_ms: last_dl_ms,
                retries,
            })
        })
    }
}

#[derive(uniffi::Object)]
pub struct FfiAudioAnalyzerSession {
    inner: AudioAnalyzerSession,
}

#[uniffi::export]
impl FfiAudioAnalyzerSession {
    pub fn push_planar_f32(&self, left: Vec<f32>, right: Option<Vec<f32>>) {
        self.inner.push_planar_f32(&left, right.as_deref());
    }

    pub fn push_interleaved_f32(&self, samples: Vec<f32>) {
        self.inner.push_interleaved_f32(&samples);
    }

    pub fn cancel(&self) {
        self.inner.cancel();
    }

    pub fn is_cancelled(&self) -> bool {
        self.inner.is_cancelled()
    }

    pub fn finish(&self) -> Option<AudioAnalysisV2> {
        self.inner.finish()
    }
}

#[cfg(test)]
mod core_phase11c_tests {
    use super::*;

    #[test]
    fn set_credentials_syncs_lyrics_token_and_clears_on_logout() {
        let base = std::env::temp_dir().join(format!("flowly_core_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data_dir = base.join("data");
        let cache_dir = base.join("cache");
        let core = FlowlyCore::new(
            data_dir.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
        )
        .unwrap();

        core.set_yandex_credentials(Some("secret_tok".into()), Some("Tester".into()), Some(42));
        assert_eq!(
            core.lyrics_token.blocking_read().as_deref(),
            Some("secret_tok")
        );

        core.set_yandex_credentials(None, None, None);
        assert!(core.lyrics_token.blocking_read().is_none());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn prepare_network_for_resume_preserves_auth_and_skips_short_idle() {
        let base = std::env::temp_dir().join(format!("flowly_resume_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let core = FlowlyCore::new(
            base.to_string_lossy().to_string(),
            base.join("cache").to_string_lossy().to_string(),
        )
        .unwrap();

        core.set_yandex_credentials(Some("resume_tok".into()), Some("ResumeUser".into()), Some(99));

        // Short idle without network change must NOT trigger reconnect
        let short = core.prepare_network_for_resume(12, false);
        assert!(!short.did_refresh);
        assert_eq!(short.reason, "short_idle");

        // Long idle (e.g. 4 hours suspended) must refresh pool/DNS/URLs while preserving auth
        let long = core.prepare_network_for_resume(4 * 3600, false);
        assert!(long.did_refresh);
        assert_eq!(long.reason, "foreground_idle");
        assert_eq!(
            core.lyrics_token.blocking_read().as_deref(),
            Some("resume_tok")
        );

        // Network recovery even with short idle must refresh
        let net_rec = core.prepare_network_for_resume(5, true);
        assert!(net_rec.did_refresh);
        assert_eq!(net_rec.reason, "network_recovered");

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn prepare_network_for_resume_does_not_block_on_yandex_read_lock() {
        let base = std::env::temp_dir().join(format!("flowly_resume_nonblock_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let core = std::sync::Arc::new(
            FlowlyCore::new(
                base.to_string_lossy().to_string(),
                base.join("cache").to_string_lossy().to_string(),
            )
            .unwrap(),
        );

        // Hold yandex read lock on runtime (simulating an in-flight stalled request)
        let (tx, rx) = std::sync::mpsc::channel();
        let core_bg = std::sync::Arc::clone(&core);
        let handle = std::thread::spawn(move || {
            core_bg.rt.block_on(async {
                let _guard = core_bg.yandex.read().await;
                let _ = tx.send(());
                tokio::time::sleep(std::time::Duration::from_millis(600)).await;
            });
        });
        rx.recv().unwrap();

        let t0 = std::time::Instant::now();
        let res = core.prepare_network_for_resume(0, true);
        let elapsed_ms = t0.elapsed().as_millis();
        assert!(res.did_refresh);
        assert!(
            elapsed_ms < 200,
            "prepare_network_for_resume blocked for {elapsed_ms}ms behind yandex read lock!"
        );

        handle.join().unwrap();
        let _ = std::fs::remove_dir_all(&base);
    }

    fn make_test_wav_bytes(duration_frames: u32) -> Vec<u8> {
        let sample_rate: u32 = 44_100;
        let channels: u16 = 2;
        let bits_per_sample: u16 = 16;
        let data_bytes = duration_frames * channels as u32 * (bits_per_sample as u32 / 8);
        let mut wav = Vec::with_capacity(44 + data_bytes as usize);
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
        wav.extend_from_slice(b"WAVE");
        wav.extend_from_slice(b"fmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&channels.to_le_bytes());
        wav.extend_from_slice(&sample_rate.to_le_bytes());
        let byte_rate = sample_rate * channels as u32 * (bits_per_sample as u32 / 8);
        wav.extend_from_slice(&byte_rate.to_le_bytes());
        let block_align = channels * (bits_per_sample / 8);
        wav.extend_from_slice(&block_align.to_le_bytes());
        wav.extend_from_slice(&bits_per_sample.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_bytes.to_le_bytes());
        wav.resize(44 + data_bytes as usize, 0);
        wav
    }

    #[test]
    fn start_progressive_stream_retries_transient_503_and_preserves_on_network_change() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let base = std::env::temp_dir().join(format!("flowly_retry_stream_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let core = FlowlyCore::new(
            base.to_string_lossy().to_string(),
            base.join("cache").to_string_lossy().to_string(),
        )
        .unwrap();

        let wav = make_test_wav_bytes(22_050);
        let wav_clone = wav.clone();
        let addr: std::net::SocketAddr = core.rt.block_on(async {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            tokio::spawn(async move {
                for attempt in 0..2 {
                    let (mut sock, _) = listener.accept().await.unwrap();
                    let mut buf = [0u8; 1024];
                    let _ = sock.read(&mut buf).await;
                    if attempt == 0 {
                        let _ = sock
                            .write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                            .await;
                    } else {
                        let hdr = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            wav_clone.len()
                        );
                        let _ = sock.write_all(hdr.as_bytes()).await;
                        let _ = sock.write_all(&wav_clone).await;
                    }
                }
            });
            addr
        });

        let url = format!("http://{addr}/stream.wav");
        let info = core
            .start_progressive_stream_with_prebuffer(url, 12_000)
            .expect("progressive stream should succeed after 503 retry");
        assert!(info.retries_count >= 1, "expected retries_count >= 1, got {}", info.retries_count);
        assert_ne!(info.raw_ptr, 0);

        // Simulate Wi-Fi <-> Cellular interface switch: must refresh pool without cancelling active stream
        let rec = core.prepare_network_for_resume(0, true);
        assert!(rec.did_refresh);
        let metrics = core
            .progressive_stream_metrics(info.stream_id)
            .expect("metrics present");
        assert_ne!(
            metrics.state_code,
            progressive_stream::STREAM_STATE_CANCELLED,
            "active progressive stream must not be cancelled on interface switch"
        );

        core.release_progressive_stream(info.stream_id);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn audio_cache_v2_prefers_flac_over_m4a_and_is_track_cached_works() {
        let base = std::env::temp_dir().join(format!("flowly_flac_pref_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let core = FlowlyCore::new(
            base.to_string_lossy().to_string(),
            base.join("cache").to_string_lossy().to_string(),
        )
        .unwrap();

        assert!(!core.is_track_cached("12345".into()));
        let scope = core.rt.block_on(async { core.yandex.read().await.account_scope() });
        let cache_key = format!("{scope}_ym_q0_12345");
        let cache_dir = base.join("cache").join("ios_audio");
        let _ = std::fs::create_dir_all(&cache_dir);
        // Write valid m4a (ftyp) and valid flac (fLaC) headers (>= 256 bytes) for same key
        let mut m4a = b"\x00\x00\x00\x18ftypM4A ".to_vec();
        m4a.resize(256, 0);
        let mut flac = b"fLaC\x00\x00\x00\x22".to_vec();
        flac.resize(256, 0);
        let _ = std::fs::write(cache_dir.join(format!("{cache_key}.m4a")), &m4a);
        let _ = std::fs::write(cache_dir.join(format!("{cache_key}.flac")), &flac);

        let hit = core.ios_audio_cache.lookup(&cache_key).expect("cache hit");
        assert_eq!(hit.extension().and_then(|e| e.to_str()), Some("flac"));
        assert!(core.is_track_cached("12345".into()));

        // Consistency check: set_audio_quality & set_yandex_credentials keep lock-free cached_quality/scope in sync
        core.set_audio_quality(1);
        assert!(!core.is_track_cached("12345".into()), "q1 must not hit q0 cache");
        core.set_audio_quality(0);
        assert!(core.is_track_cached("12345".into()), "q0 must hit q0 cache");
        core.set_yandex_credentials(Some("tok".into()), Some("User".into()), Some(777));
        assert!(!core.is_track_cached("12345".into()), "new uid scope must isolate cache");

        let _ = std::fs::remove_dir_all(&base);
    }
}
