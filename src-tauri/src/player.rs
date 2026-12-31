use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::RwLock;

use crate::auth::{SecretStore, SoundCloudOAuthState};
use crate::discord_rpc::{DiscordRpcConfig, DiscordRpcHandle};
use crate::models::{AudioEffectsConfig, PlayerState, SourceKind, Track};
use crate::providers::ProviderRegistry;
use crate::recap::RecapStore;

#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowDiversityStats {
    pub window_size: usize,
    pub track_count: usize,
    pub unique_tracks: usize,
    pub unique_artists: usize,
    pub top_artist_name: String,
    pub top_artist_count: usize,
    pub top_artist_concentration: f32,
    pub cross_session_repeats: usize,
    pub consecutive_artist_repeats: usize,
    pub previously_skipped_count: usize,
}

#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RotorDiagnostics {
    pub wave_generation: u64,
    pub feedback_sent: u64,
    pub feedback_accepted: u64,
    pub feedback_failed: u64,
    pub deferred_feedback_count: usize,
    pub recent_history_size: usize,
    pub duplicate_tracks_count: u64,
    pub cross_session_repeats: u64,
    pub unique_artists_count: usize,
    pub max_artist_concentration: f32,
    pub batch_refresh_count: u64,
    pub raw_batch_windows: Vec<WindowDiversityStats>,
    pub queue_windows: Vec<WindowDiversityStats>,
    pub last_feedback_error: Option<String>,
    pub plays_accepted: u64,
    pub plays_failed: u64,
    pub rotor_feedback_queued: u64,
    pub rotor_feedback_sent: u64,
    pub rotor_feedback_accepted: u64,
    pub rotor_feedback_failed: u64,
    pub track_started_ok: u64,
    pub track_started_err: u64,
    pub skip_queued: u64,
    pub track_finished_queued: u64,
    pub dislike_queued: u64,
    pub http_status_counts: std::collections::HashMap<String, u64>,
}

#[derive(Debug, Clone)]
pub struct WaveDiagSample {
    pub track_id: String,
    pub artist_key: String,
    pub cross_session_repeat: bool,
}

#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SmartQueueDiagnostics {
    pub order_mode: String,
    pub context_key: String,
    pub collection_size: usize,
    pub queue_size: usize,
    pub music_index_coverage_pct: f32,
    pub analyzed_tracks_in_queue: usize,
    pub candidate_count: u32,
    pub analyzed_candidate_count: u32,
    pub selected_track_id: Option<String>,
    pub selection_reason: String,
    pub bpm_compat_score: Option<f64>,
    pub harmonic_compat_score: Option<f64>,
    pub predicted_strategy: Option<String>,
    pub fallback_reason: Option<String>,
    pub planning_time_us: u64,
    pub queue_revision: u64,
    pub before_top_10: Vec<String>,
    pub after_top_10: Vec<String>,
    pub changed_positions_count: usize,
    pub no_reorder_reason: Option<String>,
    #[serde(default)]
    pub seed: Option<u64>,
    #[serde(default)]
    pub history_penalty: Option<f64>,
    #[serde(default)]
    pub near_tie_count: Option<u32>,
    #[serde(default)]
    pub near_tie_selected: Option<bool>,
    #[serde(default)]
    pub compatibility_score: Option<f64>,
}

#[derive(Debug, Default)]
pub struct WaveDiversityTracker {
    pub raw_samples: std::collections::VecDeque<WaveDiagSample>,
    pub queue_samples: std::collections::VecDeque<WaveDiagSample>,
    pub skipped_ids: std::collections::HashSet<String>,
}

pub struct AppState {
    pub player: Arc<RwLock<PlayerState>>,
    pub registry: Arc<RwLock<ProviderRegistry>>,
    pub effects: RwLock<AudioEffectsConfig>,
    pub vault: RwLock<SecretStore>,
    pub recap: RwLock<RecapStore>,
    pub app_data_dir: PathBuf,
    pub audio_proxy_port: u16,
    pub wave_active: RwLock<bool>,
    pub wave_source: RwLock<Option<SourceKind>>,
    pub play_history: RwLock<Vec<Track>>,
    pub forward_history: RwLock<Vec<Track>>,
    pub shuffle_bag: RwLock<Vec<String>>,
    pub wave_weights: RwLock<std::collections::HashMap<String, f32>>,
    pub discord_rpc: DiscordRpcHandle,
    pub track_cache: crate::track_cache::TrackCache,
    pub loudness_cache: Arc<crate::loudness::LoudnessCache>,
    pub sc_oauth: Arc<RwLock<SoundCloudOAuthState>>,
    /// Сериализует авто-refresh SoundCloud-токена (чтобы не гонять параллельно)
    pub sc_refresh_lock: tokio::sync::Mutex<()>,
    /// Сериализует подкачку батчей Моей волны (single-flight без дублирующих запросов)
    pub wave_refill_lock: tokio::sync::Mutex<()>,
    pub queue_entry_seq: Arc<std::sync::atomic::AtomicU64>,
    pub current_play_id: Arc<RwLock<Option<String>>>,
    /// Троттл сохранения сессии (позиция/playing в vault) — не чаще раза в 5 секунд
    pub session_save_at: std::sync::Mutex<Option<std::time::Instant>>,
    pub lyrics_token: Arc<RwLock<Option<String>>>,
    pub lyrics_engine: Arc<flowly_core::lyrics_v2::LyricsEngine>,
    pub active_lyrics_fetch: Arc<tokio::sync::Mutex<(u64, Option<flowly_core::lyrics_v2::LyricsFetchToken>)>>,
    pub analysis_v2: Arc<crate::analysis_v2::AnalysisCoordinator>,
    pub rotor_diag: Arc<std::sync::Mutex<RotorDiagnostics>>,
    pub wave_diversity: Arc<std::sync::Mutex<WaveDiversityTracker>>,
    pub wave_recorder: Arc<std::sync::Mutex<crate::wave_recorder::WaveRecorder>>,
    pub diagnostics_recorders: Arc<std::sync::Mutex<crate::diagnostics_recorders::DiagnosticsRecorders>>,
    pub timeline: RwLock<Option<flowly_core::smart_queue::timeline::PlaybackTimeline>>,
    pub smart_queue_diag: Arc<std::sync::Mutex<Option<SmartQueueDiagnostics>>>,
    pub native_audio: Arc<tokio::sync::Mutex<crate::native_audio::NativeAudioController>>,
    pub playback_request_seq: Arc<std::sync::atomic::AtomicU64>,
    pub native_load_watermark: Arc<std::sync::Mutex<(u64, u64)>>,
}

impl AppState {
    pub fn new(app_data_dir: PathBuf, audio_proxy_port: u16) -> Self {
        let loudness_cache = Arc::new(crate::loudness::LoudnessCache::load(&app_data_dir));
        let store = SecretStore::load(app_data_dir.clone());
        let custom_cache = store
            .data
            .custom_cache_dir
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from);
        let track_cache = crate::track_cache::TrackCache::new_with_dir(&app_data_dir, custom_cache.as_deref());
        if let Some(limit_mb) = store.data.audio_cache_limit_mb {
            track_cache.set_limit_mb(limit_mb);
        }
        let recap_store = RecapStore::load(app_data_dir.clone());
        crate::network::doh::set_doh_config(
            store.data.doh_enabled.unwrap_or(true),
            store.data.doh_provider.as_deref().unwrap_or("cloudflare"),
        );
        let mut registry = ProviderRegistry::from_secrets(&store.data);
        if !store.data.wave_recent_history.is_empty() {
            registry
                .yandex
                .restore_wave_history(&store.data.wave_recent_history);
        }
        let restored_wave_active = store.data.wave_active && store.data.last_track.is_some();
        let restored_wave_source = store.data.wave_source;
        if restored_wave_active {
            if let Some(ref sid) = store.data.wave_session_id {
                let now_sec = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let fresh = store
                    .data
                    .wave_saved_at
                    .map(|t| now_sec.saturating_sub(t) < 24 * 3600)
                    .unwrap_or(false);
                if fresh && !sid.is_empty() {
                    registry
                        .yandex
                        .restore_wave_session(sid.clone(), store.data.wave_last_track_id.clone());
                }
            }
        }
        if restored_wave_active && !store.data.wave_seeds.is_empty() {
            let ym_seeds: Vec<String> = store
                .data
                .wave_seeds
                .iter()
                .filter(|s| !s.starts_with("sc:"))
                .cloned()
                .collect();
            let sc_seeds: Vec<String> = store
                .data
                .wave_seeds
                .iter()
                .filter(|s| s.starts_with("sc:"))
                .cloned()
                .collect();
            if !ym_seeds.is_empty() {
                registry.yandex.set_wave_tuned_seeds(ym_seeds);
            }
            if !sc_seeds.is_empty() {
                registry.soundcloud.set_wave_seeds(sc_seeds);
            }
        }

        let mut player = PlayerState::default();
        if restored_wave_active {
            player.playback_context = crate::models::PlaybackContext::WavePersonal;
        }
        if let Some(v) = store.data.volume {
            player.volume = v.min(100);
        }
        if let Some(mode) = store.data.order_mode {
            player.order_mode = mode;
            player.shuffle = mode != crate::models::PlaybackOrderMode::Original;
        } else if let Some(sh) = store.data.shuffle {
            player.shuffle = sh;
            player.order_mode = if sh {
                crate::models::PlaybackOrderMode::Shuffle
            } else {
                crate::models::PlaybackOrderMode::Original
            };
        }
        if let Some(rp) = store.data.repeat {
            player.repeat = rp;
        }
        if let Some(mut last) = store.data.last_track.clone() {
            if last.source != SourceKind::Local {
                last.playback_url = None;
            }
            player.current_track = Some(last);
            // Сессия восстанавливается 1 в 1: очередь как была, без подмен лайками
            player.queue = if store.data.last_queue.is_empty() {
                vec![player.current_track.clone().unwrap()]
            } else {
                store.data.last_queue.clone()
            };
            if let Some(pos) = store.data.last_position_sec {
                let dur = player
                    .current_track
                    .as_ref()
                    .map(|t| t.duration.saturating_sub(1))
                    .unwrap_or(0);
                player.position_sec = pos.min(dur);
            }
        }

        let mut init_bag = Vec::new();
        if player.shuffle && player.queue.len() > 1 {
            init_bag = crate::commands::build_shuffle_bag(
                &player.queue,
                player.current_track.as_ref(),
                &[],
            );
            player.shuffle_order = init_bag.iter().rev().cloned().collect();
        }

        let effects = store.data.effects.clone().unwrap_or_default();
        let discord_rpc = DiscordRpcHandle::spawn(DiscordRpcConfig {
            enabled: store.data.discord_rpc_enabled.unwrap_or(true),
            client_id: store.data.discord_client_id.clone().unwrap_or_default(),
            mode: store
                .data
                .discord_rpc_mode
                .clone()
                .unwrap_or_else(|| "track".to_string()),
            status: store
                .data
                .discord_rpc_status
                .clone()
                .unwrap_or_else(|| "app".to_string()),
            hide_paused: store.data.discord_rpc_hide_paused.unwrap_or(true),
            show_button: store.data.discord_rpc_show_button.unwrap_or(true),
        });

        let sc_oauth = SoundCloudOAuthState::from_secrets(&store.data);
        let lyrics_token = Arc::new(RwLock::new(store.data.yandex_token.clone()));
        let lyrics_engine = crate::lyrics::build_desktop_lyrics_engine(&app_data_dir, Arc::clone(&lyrics_token));
        let analysis_v2 = Arc::new(crate::analysis_v2::AnalysisCoordinator::new(&app_data_dir));
        let (wg, def_len, hist_len) = registry.yandex.wave_diagnostics_snapshot();
        let rotor_diag = Arc::new(std::sync::Mutex::new(RotorDiagnostics {
            wave_generation: wg,
            deferred_feedback_count: def_len,
            recent_history_size: hist_len,
            ..Default::default()
        }));

        let wave_recorder = Arc::new(std::sync::Mutex::new(
            crate::wave_recorder::WaveRecorder::load(&app_data_dir),
        ));
        let diagnostics_recorders = Arc::new(std::sync::Mutex::new(
            crate::diagnostics_recorders::DiagnosticsRecorders::load(&app_data_dir),
        ));

        let account_key = registry.yandex.account_scope();
        let restored_timeline = if !restored_wave_active && !player.queue.is_empty() {
            store
                .data
                .timeline_state
                .as_ref()
                .and_then(|tl| tl.restore_for_account(&account_key))
                .or_else(|| {
                    let ids: Vec<String> = player.queue.iter().map(|t| t.id.clone()).collect();
                    let t_mode = match player.order_mode {
                        crate::models::PlaybackOrderMode::Original => {
                            flowly_core::smart_queue::timeline::TimelineOrderMode::Original
                        }
                        crate::models::PlaybackOrderMode::Shuffle => {
                            flowly_core::smart_queue::timeline::TimelineOrderMode::Shuffle
                        }
                        crate::models::PlaybackOrderMode::SmartMix => {
                            flowly_core::smart_queue::timeline::TimelineOrderMode::SmartMix
                        }
                    };
                    let mut tl = flowly_core::smart_queue::timeline::PlaybackTimeline::new(
                        account_key.clone(),
                        &ids,
                        t_mode,
                        0x5EED_6000,
                    );
                    tl.repeat_mode = match player.repeat {
                        crate::models::RepeatMode::Off => {
                            flowly_core::smart_queue::timeline::TimelineRepeatMode::Off
                        }
                        crate::models::RepeatMode::All => {
                            flowly_core::smart_queue::timeline::TimelineRepeatMode::All
                        }
                        crate::models::RepeatMode::One => {
                            flowly_core::smart_queue::timeline::TimelineRepeatMode::One
                        }
                    };
                    if let Some(ref cur) = player.current_track {
                        let _ = tl.jump_to_track_id(&cur.id);
                    }
                    Some(tl)
                })
        } else {
            None
        };

        let queue_entry_seq = Arc::new(std::sync::atomic::AtomicU64::new(1));
        if let Some(ref tl) = restored_timeline {
            crate::smart_timeline::sync_player_from_timeline(&mut player, tl, &queue_entry_seq);
        }

        Self {
            player: Arc::new(RwLock::new(player)),
            registry: Arc::new(RwLock::new(registry)),
            effects: RwLock::new(effects),
            vault: RwLock::new(store),
            recap: RwLock::new(recap_store),
            app_data_dir,
            audio_proxy_port,
            wave_active: RwLock::new(restored_wave_active),
            wave_source: RwLock::new(restored_wave_source),
            play_history: RwLock::new(Vec::new()),
            forward_history: RwLock::new(Vec::new()),
            shuffle_bag: RwLock::new(init_bag),
            wave_weights: RwLock::new(std::collections::HashMap::new()),
            session_save_at: std::sync::Mutex::new(None),
            discord_rpc,
            track_cache,
            loudness_cache,
            sc_oauth: Arc::new(RwLock::new(sc_oauth)),
            sc_refresh_lock: tokio::sync::Mutex::new(()),
            wave_refill_lock: tokio::sync::Mutex::new(()),
            queue_entry_seq,
            current_play_id: Arc::new(RwLock::new(None)),
            lyrics_token,
            lyrics_engine,
            active_lyrics_fetch: Arc::new(tokio::sync::Mutex::new((0, None))),
            analysis_v2,
            rotor_diag,
            wave_diversity: Arc::new(std::sync::Mutex::new(WaveDiversityTracker::default())),
            wave_recorder,
            diagnostics_recorders,
            timeline: RwLock::new(restored_timeline),
            smart_queue_diag: Arc::new(std::sync::Mutex::new(None)),
            native_audio: Arc::new(tokio::sync::Mutex::new(crate::native_audio::NativeAudioController::new())),
            playback_request_seq: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            native_load_watermark: Arc::new(std::sync::Mutex::new((0, 0))),
        }
    }
}
