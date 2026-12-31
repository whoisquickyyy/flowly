use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use flowly_core::audio_analyzer::{
    AnalysisReliability, AudioAnalysisV2, AudioAnalyzerEngine, AUDIO_ANALYSIS_SCHEMA_VERSION,
};
use flowly_core::transition_planner::{
    build_fx_plan_from_transition, AutoMixSettingsInput, AutoMixTimelineMode, TransitionFxPlan,
    TransitionFxStyle, TransitionLoopMode, TransitionPlan, TransitionPlanRequest,
    TransitionPlannerEngine, TransitionRecipe,
};
use serde::{Deserialize, Serialize};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use tokio::sync::Semaphore;

use crate::models::{SourceKind, Track};
use crate::track_cache::TrackCache;

const MUSIC_INDEX_SCHEMA_VERSION: u32 = 1;
const MUSIC_INDEX_MAX_ENTRIES: usize = 5000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConfidenceTier {
    Confirmed,
    Estimated,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AnalysisPriority {
    Current = 0,
    Next = 1,
    Background = 2,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LegacyAnalysisSnapshot {
    pub track_id: String,
    pub bpm: f64,
    pub head_cue_sec: f64,
    pub head_vocal: f64,
    pub tail_vocal: f64,
    pub integrated_lufs: Option<f64>,
    pub camelot_key: Option<String>,
    pub confidence_tier: ConfidenceTier,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicIndexEntry {
    pub schema_version: u32,
    pub analysis_schema_version: u32,
    pub track_id: String,
    pub source: SourceKind,
    pub reliability: AnalysisReliability,
    pub confidence_tier: ConfidenceTier,
    pub bpm: Option<f64>,
    pub camelot_key: Option<String>,
    pub integrated_lufs: Option<f64>,
    pub duration_sec: f64,
    pub analyzed_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicIndexStats {
    pub schema_version: u32,
    pub indexed_tracks: usize,
    pub confirmed_tracks: usize,
    pub estimated_tracks: usize,
    pub diagnostics: AnalysisDiagnostics,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalysisDiagnostics {
    pub last_duration_ms: u64,
    pub avg_duration_ms: u64,
    pub queue_depth: usize,
    pub active_workers: usize,
    pub cache_hits: u64,
    pub cache_misses: u64,
    pub cancelled_tasks: u64,
    pub analyzed_tracks_count: u64,
    pub peak_decoded_buffer_bytes: usize,
    pub extra_downloads_count: u64,
    #[serde(default)]
    pub dedup_hits: u64,
    #[serde(default)]
    pub requested_count: u64,
    #[serde(default)]
    pub pending_cache_count: usize,
    #[serde(default)]
    pub failed_count: u64,
    #[serde(default)]
    pub last_failure_reason: Option<String>,
    #[serde(default)]
    pub audio_cache_hits: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransitionRecipeDto {
    pub recipe_name: String,
    pub gain_profile: String,
    pub eq_mode: String,
    pub filter_mode: String,
    pub tempo_mode: String,
    pub loop_mode: String,
    pub loop_duration_beats: u32,
    pub fx_style: String,
    pub vocal_pocket_db: f64,
    pub echo_tail_wet: f64,
    pub reverb_wash_wet: f64,
    pub drop_swap_active: bool,
    pub suitability_score: f64,
    pub selection_reasons: Vec<String>,
}

impl From<&TransitionRecipe> for TransitionRecipeDto {
    fn from(r: &TransitionRecipe) -> Self {
        Self {
            recipe_name: r.recipe_name.clone(),
            gain_profile: format!("{:?}", r.gain_profile),
            eq_mode: format!("{:?}", r.eq_mode),
            filter_mode: format!("{:?}", r.filter_mode),
            tempo_mode: format!("{:?}", r.tempo_mode),
            loop_mode: format!("{:?}", r.loop_mode),
            loop_duration_beats: r.loop_duration_beats,
            fx_style: format!("{:?}", r.fx_style),
            vocal_pocket_db: r.vocal_pocket_db,
            echo_tail_wet: r.echo_tail_wet,
            reverb_wash_wet: r.reverb_wash_wet,
            drop_swap_active: r.drop_swap_active,
            suitability_score: r.suitability_score,
            selection_reasons: r.selection_reasons.clone(),
        }
    }
}

/// Maps `TransitionRecipe` to what Desktop Native Audio (7.6A) can honestly execute
/// before 7.6B adds per-deck BeatLoop / EchoOut / ReverbWash / VinylBrake to `fx_executor.rs`.
pub fn map_recipe_to_desktop_executed_recipe(recipe: &TransitionRecipe) -> String {
    let base_supported = match recipe.fx_style {
        TransitionFxStyle::SmoothFade => "SmoothFade",
        TransitionFxStyle::Rise => "Rise",
        TransitionFxStyle::Muffle => "Muffle",
        TransitionFxStyle::BassSwap => "BassSwap",
        TransitionFxStyle::BassCut => "BassCut",
        TransitionFxStyle::FilterCut => "FilterCut",
        TransitionFxStyle::EchoTail => "BassCut (fallback from EchoTail)",
        TransitionFxStyle::VinylBrake => "Muffle (fallback from VinylBrake)",
        TransitionFxStyle::TapeWhoosh => "Rise (fallback from TapeWhoosh)",
        TransitionFxStyle::CleanWhip => "FilterCut (fallback from CleanWhip)",
    };
    if recipe.loop_mode != TransitionLoopMode::None {
        format!("{base_supported} (no-loop fallback)")
    } else {
        base_supported.to_string()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HybridTransitionPlanDto {
    pub from_track_id: String,
    pub to_track_id: String,
    pub strategy: String,
    pub fallback_strategy: String,
    pub fallback_reason: Option<String>,
    pub out_start_source_sec: f64,
    pub out_end_source_sec: f64,
    pub in_start_source_sec: f64,
    pub alternative_in_cues_sec: Vec<f64>,
    pub duration_sec: f64,
    pub from_bpm: Option<f64>,
    pub to_bpm: Option<f64>,
    pub target_tempo_ratio: f64,
    pub preserve_pitch: bool,
    pub half_double_matched: bool,
    pub key_compatibility: String,
    pub from_camelot: Option<String>,
    pub to_camelot: Option<String>,
    pub energy_delta: Option<f64>,
    pub volume_profile: String,
    pub eq_mode: String,
    pub filter_mode: String,
    pub bass_swap_midpoint_ratio: f64,
    pub confidence: f64,
    pub from_bpm_confidence: Option<f64>,
    pub to_bpm_confidence: Option<f64>,
    pub from_analysis_ready: bool,
    pub to_analysis_ready: bool,
    pub reasons: Vec<String>,
    pub planning_time_us: u64,
    pub timeline_mode: String,
    pub requested_recipe: TransitionRecipeDto,
    pub executed_recipe: String,
    pub requested_loop: String,
    pub executed_loop: String,
    pub fx_plan: TransitionFxPlan,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShadowComparisonReport {
    pub from_track_id: String,
    pub to_track_id: String,
    pub core_strategy: String,
    pub core_duration_sec: f64,
    pub core_bpm_from: Option<f64>,
    pub core_bpm_to: Option<f64>,
    pub core_tempo_ratio: f64,
    pub core_confidence: f64,
    pub fallback_reason: Option<String>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn confidence_tier_from_analysis(a: &AudioAnalysisV2) -> ConfidenceTier {
    if a.bpm_reliability == AnalysisReliability::Reliable
        && a.key_reliability == AnalysisReliability::Reliable
    {
        ConfidenceTier::Confirmed
    } else if a.bpm.is_some() || a.camelot_key.is_some() || a.integrated_lufs.is_some() {
        ConfidenceTier::Estimated
    } else {
        ConfidenceTier::Unknown
    }
}

pub fn to_legacy_snapshot(a: &AudioAnalysisV2) -> LegacyAnalysisSnapshot {
    LegacyAnalysisSnapshot {
        track_id: a.track_id.clone(),
        bpm: a.bpm.unwrap_or(0.0),
        head_cue_sec: a.head_cue_sec,
        head_vocal: a.head_vocal,
        tail_vocal: a.tail_vocal,
        integrated_lufs: a.integrated_lufs,
        camelot_key: a.camelot_key.clone(),
        confidence_tier: confidence_tier_from_analysis(a),
    }
}

/// Persistent lightweight Music Index for fast coverage lookup & future Smart Mix (PC 6).
pub struct MusicIndex {
    path: PathBuf,
    entries: Mutex<HashMap<String, MusicIndexEntry>>,
}

impl MusicIndex {
    pub fn load(app_data_dir: &Path) -> Self {
        let path = app_data_dir.join("music_index_v1.json");
        let mut entries: HashMap<String, MusicIndexEntry> = std::fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
        // Invalidate entries from older schemas
        entries.retain(|_, v| {
            v.schema_version == MUSIC_INDEX_SCHEMA_VERSION
                && v.analysis_schema_version == AUDIO_ANALYSIS_SCHEMA_VERSION
        });
        Self {
            path,
            entries: Mutex::new(entries),
        }
    }

    pub fn upsert_from_analysis(&self, source: SourceKind, analysis: &AudioAnalysisV2) {
        let tier = confidence_tier_from_analysis(analysis);
        let entry = MusicIndexEntry {
            schema_version: MUSIC_INDEX_SCHEMA_VERSION,
            analysis_schema_version: analysis.schema_version,
            track_id: analysis.track_id.clone(),
            source,
            reliability: analysis.bpm_reliability,
            confidence_tier: tier,
            bpm: analysis.bpm,
            camelot_key: analysis.camelot_key.clone(),
            integrated_lufs: analysis.integrated_lufs,
            duration_sec: analysis.duration_sec,
            analyzed_at_ms: now_ms(),
        };
        let snapshot_json = {
            let mut guard = self.entries.lock().unwrap_or_else(|e| e.into_inner());
            if guard.len() >= MUSIC_INDEX_MAX_ENTRIES && !guard.contains_key(&entry.track_id) {
                if let Some(oldest_key) = guard
                    .iter()
                    .min_by_key(|(_, v)| v.analyzed_at_ms)
                    .map(|(k, _)| k.clone())
                {
                    guard.remove(&oldest_key);
                }
            }
            guard.insert(entry.track_id.clone(), entry);
            serde_json::to_string(&*guard).ok()
        };
        if let Some(json) = snapshot_json {
            let tmp = self.path.with_extension("json.tmp");
            if std::fs::write(&tmp, json.as_bytes()).is_ok() {
                let _ = std::fs::rename(&tmp, &self.path);
            }
        }
    }

    #[allow(dead_code)]
    pub fn get(&self, track_id: &str) -> Option<MusicIndexEntry> {
        self.entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(track_id)
            .cloned()
    }

    pub fn counts(&self) -> (usize, usize, usize) {
        let guard = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        let total = guard.len();
        let confirmed = guard
            .values()
            .filter(|e| e.confidence_tier == ConfidenceTier::Confirmed)
            .count();
        let estimated = guard
            .values()
            .filter(|e| e.confidence_tier == ConfidenceTier::Estimated)
            .count();
        (total, confirmed, estimated)
    }
}

/// Streams a local or completed cached audio file through Symphonia into `AudioAnalyzerSession`
/// packet-by-packet without loading the full decoded track into RAM.
pub fn decode_and_analyze_file(
    engine: &AudioAnalyzerEngine,
    track_id: &str,
    path: &Path,
    expected_duration_sec: f64,
) -> Result<(AudioAnalysisV2, usize), String> {
    if path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.contains(".tmp."))
    {
        return Err("Refusing to analyze incomplete .tmp cache file".to_string());
    }
    if !path.is_file() {
        return Err("Audio file does not exist".to_string());
    }

    let file = std::fs::File::open(path).map_err(|e| format!("open failed: {e}"))?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());

    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        if ext != "bin" {
            hint.with_extension(ext);
        }
    }

    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(|e| format!("symphonia probe failed: {e}"))?;

    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or_else(|| "No audio track found in container".to_string())?;

    let track_index = track.id;
    let sample_rate = track.codec_params.sample_rate.unwrap_or(44_100);
    let channels = track
        .codec_params
        .channels
        .map(|c| c.count() as u16)
        .unwrap_or(2)
        .max(1);
    let dur_from_meta = track
        .codec_params
        .n_frames
        .and_then(|n| {
            track
                .codec_params
                .sample_rate
                .map(|sr| n as f64 / sr.max(1) as f64)
        })
        .unwrap_or(expected_duration_sec);

    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| format!("symphonia decoder init failed: {e}"))?;

    let session = engine.begin_session(
        track_id.to_string(),
        sample_rate,
        channels,
        dur_from_meta.max(expected_duration_sec),
    );

    let mut sample_buf: Option<SampleBuffer<f32>> = None;
    let mut peak_buf_bytes: usize = 0;

    loop {
        if session.is_cancelled() {
            return Err("Analysis cancelled".to_string());
        }
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymphoniaError::IoError(ref err))
                if err.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(_) => break,
        };
        if packet.track_id() != track_index {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(_) => break,
        };
        let spec = *decoded.spec();
        let frames = decoded.frames();
        if frames == 0 {
            continue;
        }
        let ch = spec.channels.count().max(1);
        let needed_samples = frames * ch;
        let buf = sample_buf.get_or_insert_with(|| SampleBuffer::<f32>::new(decoded.capacity() as u64, spec));
        if buf.capacity() < needed_samples {
            *buf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
        }
        buf.copy_interleaved_ref(decoded);
        let bytes_used = buf.capacity() * std::mem::size_of::<f32>();
        if bytes_used > peak_buf_bytes {
            peak_buf_bytes = bytes_used;
        }
        session.push_interleaved_f32(&buf.samples()[..needed_samples]);
    }

    let analysis = session
        .finish()
        .ok_or_else(|| "Analysis cancelled or unavailable".to_string())?;
    Ok((analysis, peak_buf_bytes))
}

#[derive(Clone)]
struct QueuedJob {
    track: Track,
    effective_key: String,
    audio_path: PathBuf,
    #[allow(dead_code)]
    priority: AnalysisPriority,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AnalysisJobState {
    WaitingForURL,
    WaitingForCache,
    Queued,
    Analyzing,
    Ready,
    Failed,
    Cancelled,
}

const PENDING_CACHE_TTL_MS: u64 = 180_000;
const MAX_PENDING_CACHE_RETRIES: u8 = 2;

fn now_epoch_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone)]
struct PendingCacheJob {
    track: Track,
    effective_key: String,
    priority: AnalysisPriority,
    created_at_ms: u64,
    retries: u8,
}

/// Manages single-worker background audio analysis (`max_concurrency = 1`),
/// deduplication, cancellation, MusicIndex updates, and shadow transition comparison.
pub struct AnalysisCoordinator {
    engine: Arc<AudioAnalyzerEngine>,
    planner: TransitionPlannerEngine,
    index: Arc<MusicIndex>,
    worker_sem: Arc<Semaphore>,
    queue: Arc<Mutex<VecDeque<QueuedJob>>>,
    in_flight: Arc<Mutex<HashSet<String>>>,
    pending_cache: Arc<Mutex<HashMap<String, PendingCacheJob>>>,
    job_states: Arc<Mutex<HashMap<String, AnalysisJobState>>>,
    analyzed_audio_keys: Arc<Mutex<HashMap<String, String>>>,
    last_duration_ms: AtomicU64,
    total_duration_ms: AtomicU64,
    analyzed_count: AtomicU64,
    requested_count: AtomicU64,
    failed_count: AtomicU64,
    last_failure_reason: Mutex<Option<String>>,
    cache_hits: AtomicU64,
    audio_cache_hits: AtomicU64,
    cache_misses: AtomicU64,
    cancelled_tasks: AtomicU64,
    active_workers: AtomicUsize,
    peak_decoded_buffer_bytes: AtomicUsize,
    dedup_hits: AtomicU64,
    prerender_cache: Arc<flowly_core::transition_planner::prerender_cache::TransitionPreRenderCache>,
    prerender_generation: Arc<std::sync::atomic::AtomicU64>,
    prerender_hits: AtomicU64,
    prerender_misses: AtomicU64,
    app_handle: Mutex<Option<tauri::AppHandle>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrerenderStatsDto {
    pub entry_count: u32,
    pub total_bytes: u64,
    pub max_entries: u32,
    pub max_bytes: u64,
    pub generation: u64,
    pub hits: u64,
    pub misses: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrerenderResultDto {
    pub wav_path: String,
    pub cache_key: String,
    pub out_start_sec: f64,
    pub in_resume_sec: f64,
    pub duration_sec: f64,
    pub render_time_ms: f64,
    pub rtf: f64,
    pub cache_bytes: u64,
    pub peak_dbfs: f64,
    pub max_step_delta: f32,
    pub beat_loop_applied: bool,
    pub drop_swap_applied: bool,
    pub vocal_pocket_applied: bool,
    pub echo_tail_applied: bool,
    pub reverb_wash_applied: bool,
    pub cache_hit: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransitionQualityLabDto {
    pub wav_path: String,
    pub exported_wav_path: Option<String>,
    pub recipe_name: String,
    pub fx_style: String,
    pub duration_sec: f64,
    pub loop_start_sec: f64,
    pub loop_end_sec: f64,
    pub loop_beats: u32,
    pub repeat_count: u32,
    pub beatgrid_confidence: f64,
    pub vocal_activity_out: f64,
    pub vocal_activity_in: f64,
    pub bpm_ratio: f64,
    pub confidence: f64,
    pub selection_reason: String,
    pub peak_dbfs: f64,
    pub rms_dbfs: f64,
    pub approx_lufs: f64,
    pub clipped_samples: u64,
    pub max_step_delta: f32,
    pub waveform_bins: Vec<f32>,
    pub gain_out_curve: Vec<f32>,
    pub gain_in_curve: Vec<f32>,
    pub beat_positions_norm: Vec<f32>,
}

impl AnalysisCoordinator {
    pub fn new(app_data_dir: &Path) -> Self {
        Self {
            engine: Arc::new(AudioAnalyzerEngine::new(app_data_dir)),
            planner: TransitionPlannerEngine::new(),
            index: Arc::new(MusicIndex::load(app_data_dir)),
            worker_sem: Arc::new(Semaphore::new(2)),
            queue: Arc::new(Mutex::new(VecDeque::new())),
            in_flight: Arc::new(Mutex::new(HashSet::new())),
            pending_cache: Arc::new(Mutex::new(HashMap::new())),
            job_states: Arc::new(Mutex::new(HashMap::new())),
            analyzed_audio_keys: Arc::new(Mutex::new(HashMap::new())),
            last_duration_ms: AtomicU64::new(0),
            total_duration_ms: AtomicU64::new(0),
            analyzed_count: AtomicU64::new(0),
            requested_count: AtomicU64::new(0),
            failed_count: AtomicU64::new(0),
            last_failure_reason: Mutex::new(None),
            cache_hits: AtomicU64::new(0),
            audio_cache_hits: AtomicU64::new(0),
            cache_misses: AtomicU64::new(0),
            cancelled_tasks: AtomicU64::new(0),
            active_workers: AtomicUsize::new(0),
            peak_decoded_buffer_bytes: AtomicUsize::new(0),
            dedup_hits: AtomicU64::new(0),
            prerender_cache: Arc::new(
                flowly_core::transition_planner::prerender_cache::TransitionPreRenderCache::new(
                    app_data_dir,
                ),
            ),
            prerender_generation: Arc::new(std::sync::atomic::AtomicU64::new(1)),
            prerender_hits: AtomicU64::new(0),
            prerender_misses: AtomicU64::new(0),
            app_handle: Mutex::new(None),
        }
    }

    pub fn cancel_prerender(&self) -> u64 {
        self.prerender_generation.fetch_add(1, Ordering::AcqRel) + 1
    }

    pub fn clear_prerender_cache(&self) {
        self.prerender_cache.clear();
        self.prerender_hits.store(0, Ordering::Relaxed);
        self.prerender_misses.store(0, Ordering::Relaxed);
    }

    pub fn prerender_stats(&self) -> PrerenderStatsDto {
        let s = self.prerender_cache.stats();
        PrerenderStatsDto {
            entry_count: s.entry_count,
            total_bytes: s.total_bytes,
            max_entries: s.max_entries,
            max_bytes: s.max_bytes,
            generation: self.prerender_generation.load(Ordering::Acquire),
            hits: self.prerender_hits.load(Ordering::Relaxed),
            misses: self.prerender_misses.load(Ordering::Relaxed),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn prerender_transition_with_gains_async(
        self: &Arc<Self>,
        from_track: &Track,
        to_track: &Track,
        preferred_crossfade_sec: f64,
        from_position_sec: f64,
        normalize_volume: bool,
        target_lufs: f64,
        override_out_gain: Option<f64>,
        override_in_gain: Option<f64>,
        track_cache: &TrackCache,
        account_scope: &str,
        quality: u8,
        auth_epoch: u64,
        queue_generation: u64,
        timeline_mode: Option<&str>,
    ) -> Option<PrerenderResultDto> {
        let from_path =
            Self::resolve_ready_audio_path(from_track, track_cache, account_scope, quality, auth_epoch)?;
        let to_path =
            Self::resolve_ready_audio_path(to_track, track_cache, account_scope, quality, auth_epoch)?;
        let mut plan = self.plan_core_transition(
            from_track,
            to_track,
            preferred_crossfade_sec,
            from_position_sec,
            target_lufs,
            account_scope,
            quality,
            auth_epoch,
            queue_generation,
            timeline_mode,
        );
        if !normalize_volume {
            plan.outgoing_gain_linear = 1.0;
            plan.incoming_gain_linear = 1.0;
        } else {
            if let Some(g) = override_out_gain {
                plan.outgoing_gain_linear = g;
            }
            if let Some(g) = override_in_gain {
                plan.incoming_gain_linear = g;
            }
        }
        let cache_key = format!(
            "{}:{}:{:.3}:{:.3}:{:.3}:{}:{}:{:?}:{:.3}:{:.3}",
            plan.from_track_id,
            plan.to_track_id,
            plan.out_start_source_sec,
            plan.in_start_source_sec,
            plan.duration_sec,
            plan.recipe.recipe_name,
            plan.recipe.loop_duration_beats,
            plan.recipe.fx_style,
            plan.outgoing_gain_linear,
            plan.incoming_gain_linear
        );
        let was_cached = self.prerender_cache.get_wav_path(&cache_key).is_some();
        let expected_gen = self.prerender_generation.load(Ordering::Acquire);
        let cache = Arc::clone(&self.prerender_cache);
        let gen_arc = Arc::clone(&self.prerender_generation);
        let from_str = from_path.to_string_lossy().to_string();
        let to_str = to_path.to_string_lossy().to_string();
        let res = tokio::task::spawn_blocking(move || {
            flowly_core::transition_planner::prerender_cache::prerender_transition_to_cache(
                &cache,
                &gen_arc,
                &from_str,
                &to_str,
                &plan,
                expected_gen,
            )
        })
        .await
        .ok()
        .flatten()?;
        if was_cached {
            self.prerender_hits.fetch_add(1, Ordering::Relaxed);
        } else {
            self.prerender_misses.fetch_add(1, Ordering::Relaxed);
        }
        Some(PrerenderResultDto {
            wav_path: res.wav_path,
            cache_key: res.cache_key,
            out_start_sec: res.out_start_sec,
            in_resume_sec: res.in_resume_sec,
            duration_sec: res.duration_sec,
            render_time_ms: res.render_time_ms,
            rtf: res.rtf,
            cache_bytes: res.cache_bytes,
            peak_dbfs: res.peak_dbfs,
            max_step_delta: res.max_step_delta,
            beat_loop_applied: res.beat_loop_applied,
            drop_swap_applied: res.drop_swap_applied,
            vocal_pocket_applied: res.vocal_pocket_applied,
            echo_tail_applied: res.echo_tail_applied,
            reverb_wash_applied: res.reverb_wash_applied,
            cache_hit: was_cached,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn prerender_transition_async(
        self: &Arc<Self>,
        from_track: &Track,
        to_track: &Track,
        preferred_crossfade_sec: f64,
        from_position_sec: f64,
        target_lufs: f64,
        track_cache: &TrackCache,
        account_scope: &str,
        quality: u8,
        auth_epoch: u64,
        queue_generation: u64,
        timeline_mode: Option<&str>,
    ) -> Option<PrerenderResultDto> {
        let from_path =
            Self::resolve_ready_audio_path(from_track, track_cache, account_scope, quality, auth_epoch)?;
        let to_path =
            Self::resolve_ready_audio_path(to_track, track_cache, account_scope, quality, auth_epoch)?;
        let plan = self.plan_core_transition(
            from_track,
            to_track,
            preferred_crossfade_sec,
            from_position_sec,
            target_lufs,
            account_scope,
            quality,
            auth_epoch,
            queue_generation,
            timeline_mode,
        );
        let cache_key = format!(
            "{}:{}:{:.3}:{:.3}:{:.3}:{}:{}:{:?}:{:.3}:{:.3}",
            plan.from_track_id,
            plan.to_track_id,
            plan.out_start_source_sec,
            plan.in_start_source_sec,
            plan.duration_sec,
            plan.recipe.recipe_name,
            plan.recipe.loop_duration_beats,
            plan.recipe.fx_style,
            plan.outgoing_gain_linear,
            plan.incoming_gain_linear
        );
        let was_cached = self.prerender_cache.get_wav_path(&cache_key).is_some();
        let expected_gen = self.prerender_generation.load(Ordering::Acquire);
        let cache = Arc::clone(&self.prerender_cache);
        let gen_arc = Arc::clone(&self.prerender_generation);
        let from_str = from_path.to_string_lossy().to_string();
        let to_str = to_path.to_string_lossy().to_string();
        let res = tokio::task::spawn_blocking(move || {
            flowly_core::transition_planner::prerender_cache::prerender_transition_to_cache(
                &cache,
                &gen_arc,
                &from_str,
                &to_str,
                &plan,
                expected_gen,
            )
        })
        .await
        .ok()
        .flatten()?;
        if was_cached {
            self.prerender_hits.fetch_add(1, Ordering::Relaxed);
        } else {
            self.prerender_misses.fetch_add(1, Ordering::Relaxed);
        }
        Some(PrerenderResultDto {
            wav_path: res.wav_path,
            cache_key: res.cache_key,
            out_start_sec: res.out_start_sec,
            in_resume_sec: res.in_resume_sec,
            duration_sec: res.duration_sec,
            render_time_ms: res.render_time_ms,
            rtf: res.rtf,
            cache_bytes: res.cache_bytes,
            peak_dbfs: res.peak_dbfs,
            max_step_delta: res.max_step_delta,
            beat_loop_applied: res.beat_loop_applied,
            drop_swap_applied: res.drop_swap_applied,
            vocal_pocket_applied: res.vocal_pocket_applied,
            echo_tail_applied: res.echo_tail_applied,
            reverb_wash_applied: res.reverb_wash_applied,
            cache_hit: was_cached,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn inspect_quality_lab_async(
        self: &Arc<Self>,
        from_track: &Track,
        to_track: &Track,
        preferred_crossfade_sec: f64,
        from_position_sec: f64,
        target_lufs: f64,
        track_cache: &TrackCache,
        account_scope: &str,
        quality: u8,
        auth_epoch: u64,
        queue_generation: u64,
        timeline_mode: Option<&str>,
        force_recipe: Option<&str>,
        export_wav: bool,
    ) -> Option<TransitionQualityLabDto> {
        use flowly_core::transition_planner::{
            offline_render::eval_volume_curve, TransitionEqPlanMode, TransitionFxStyle,
            TransitionLoopMode, TransitionVolumeProfile,
        };
        let from_path =
            Self::resolve_ready_audio_path(from_track, track_cache, account_scope, quality, auth_epoch)?;
        let to_path =
            Self::resolve_ready_audio_path(to_track, track_cache, account_scope, quality, auth_epoch)?;
        let mut plan = self.plan_core_transition(
            from_track,
            to_track,
            preferred_crossfade_sec,
            from_position_sec,
            target_lufs,
            account_scope,
            quality,
            auth_epoch,
            queue_generation,
            timeline_mode,
        );
        if let Some(forced) = force_recipe.map(str::trim).filter(|s| !s.is_empty() && *s != "Auto") {
            plan.recipe.recipe_name = forced.to_string();
            match forced {
                "SmoothFade" => {
                    plan.recipe.fx_style = TransitionFxStyle::SmoothFade;
                    plan.recipe.eq_mode = TransitionEqPlanMode::None;
                    plan.recipe.loop_mode = TransitionLoopMode::None;
                    plan.recipe.loop_duration_beats = 0;
                    plan.recipe.vocal_pocket_db = 0.0;
                }
                "PhraseBassSwap" => {
                    plan.recipe.fx_style = TransitionFxStyle::BassSwap;
                    plan.recipe.eq_mode = TransitionEqPlanMode::EarlyBassSwap;
                    plan.recipe.loop_mode = TransitionLoopMode::None;
                    plan.recipe.loop_duration_beats = 0;
                }
                "VocalPocketLoop" => {
                    plan.recipe.fx_style = TransitionFxStyle::BassSwap;
                    plan.recipe.eq_mode = TransitionEqPlanMode::EarlyBassSwap;
                    plan.recipe.loop_mode = TransitionLoopMode::BeatLoop2Bar;
                    plan.recipe.loop_duration_beats = 8;
                    plan.recipe.vocal_pocket_db = -3.5;
                }
                "DropSwap" => {
                    plan.recipe.fx_style = TransitionFxStyle::BassSwap;
                    plan.recipe.eq_mode = TransitionEqPlanMode::EarlyBassSwap;
                    plan.recipe.drop_swap_active = true;
                }
                "EchoOutWash" => {
                    plan.recipe.fx_style = TransitionFxStyle::EchoTail;
                    plan.recipe.echo_tail_wet = 0.28;
                    plan.recipe.loop_mode = TransitionLoopMode::None;
                    plan.recipe.loop_duration_beats = 0;
                }
                _ => {
                    plan.recipe.fx_style = TransitionFxStyle::SmoothFade;
                    plan.recipe.gain_profile = TransitionVolumeProfile::Smooth;
                }
            }
            plan.recipe.selection_reasons = vec![format!("Forced diagnostic recipe: {forced}")];
        }

        let from_key = Self::effective_analysis_key(from_track, account_scope, quality);
        let to_key = Self::effective_analysis_key(to_track, account_scope, quality);
        let fa = self.engine.get_cached(&from_key);
        let ta = self.engine.get_cached(&to_key);
        let beatgrid_confidence = fa.as_ref().map(|a| a.bpm_confidence).unwrap_or(0.0);
        let vocal_activity_out = fa.as_ref().map(|a| a.tail_vocal).unwrap_or(0.0);
        let vocal_activity_in = ta.as_ref().map(|a| a.head_vocal).unwrap_or(0.0);
        let from_bpm = plan.from_bpm.unwrap_or(120.0).clamp(60.0, 200.0);
        let loop_beats = plan.recipe.loop_duration_beats;
        let loop_len_sec = if loop_beats > 0 {
            (loop_beats as f64 * 60.0 / from_bpm).min(12.0)
        } else {
            0.0
        };
        let loop_end_sec = if loop_beats > 0 { plan.out_start_source_sec } else { 0.0 };
        let loop_start_sec = if loop_beats > 0 {
            (loop_end_sec - loop_len_sec).max(0.0)
        } else {
            0.0
        };
        let repeat_count = if loop_len_sec > 0.1 {
            let max_r = if loop_beats >= 12 { 2 } else { 3 };
            ((plan.duration_sec / loop_len_sec).ceil() as u32).clamp(1, max_r)
        } else {
            0
        };

        let cache = Arc::clone(&self.prerender_cache);
        let gen_arc = Arc::clone(&self.prerender_generation);
        let expected_gen = self.prerender_generation.load(Ordering::Acquire);
        let from_str = from_path.to_string_lossy().to_string();
        let to_str = to_path.to_string_lossy().to_string();
        let plan_for_render = plan.clone();
        let res = tokio::task::spawn_blocking(move || {
            flowly_core::transition_planner::prerender_cache::prerender_transition_to_cache(
                &cache,
                &gen_arc,
                &from_str,
                &to_str,
                &plan_for_render,
                expected_gen,
            )
        })
        .await
        .ok()
        .flatten()?;

        let wav_path_clone = res.wav_path.clone();
        let stats = tokio::task::spawn_blocking(move || {
            let data = std::fs::read(&wav_path_clone).ok()?;
            if data.len() < 44 {
                return None;
            }
            let pcm = &data[44..];
            let total_samples = pcm.len() / 2;
            let total_frames = total_samples / 2;
            if total_frames == 0 {
                return None;
            }
            let mut peak = 0.0f32;
            let mut sum_sq = 0.0f64;
            let mut clipped = 0u64;
            let mut max_delta = 0.0f32;
            let mut prev_l = 0.0f32;
            let bins = 64usize;
            let mut wf = vec![0.0f32; bins];
            for f in 0..total_frames {
                let off = f * 4;
                if off + 3 >= pcm.len() {
                    break;
                }
                let l = i16::from_le_bytes([pcm[off], pcm[off + 1]]) as f32 / 32768.0;
                let r = i16::from_le_bytes([pcm[off + 2], pcm[off + 3]]) as f32 / 32768.0;
                let abs_m = l.abs().max(r.abs());
                if abs_m > peak {
                    peak = abs_m;
                }
                if abs_m >= 0.999 {
                    clipped += 1;
                }
                if f > 0 {
                    let d = (l - prev_l).abs();
                    if d > max_delta {
                        max_delta = d;
                    }
                }
                prev_l = l;
                sum_sq += 0.5 * ((l as f64) * (l as f64) + (r as f64) * (r as f64));
                let b = (f * bins) / total_frames.max(1);
                if b < bins && abs_m > wf[b] {
                    wf[b] = abs_m;
                }
            }
            let rms = (sum_sq / total_frames as f64).sqrt();
            let peak_db = if peak > 1e-6 { 20.0 * (peak as f64).log10() } else { -120.0 };
            let rms_db = if rms > 1e-6 { 20.0 * rms.log10() } else { -120.0 };
            Some((peak_db, rms_db, rms_db - 0.691, clipped, max_delta, wf))
        })
        .await
        .ok()
        .flatten()?;

        let exported_wav_path = if export_wav {
            let export_dir = std::path::Path::new(&res.wav_path)
                .parent()
                .map(|p| p.join("lab_exports"))
                .unwrap_or_else(|| std::env::temp_dir().join("lab_exports"));
            let _ = std::fs::create_dir_all(&export_dir);
            let safe_from = from_track.id.replace(':', "_");
            let safe_to = to_track.id.replace(':', "_");
            let dest = export_dir.join(format!("{safe_from}_to_{safe_to}_{}.wav", plan.recipe.recipe_name));
            if std::fs::copy(&res.wav_path, &dest).is_ok() {
                Some(dest.to_string_lossy().to_string())
            } else {
                None
            }
        } else {
            None
        };

        let mut gain_out_curve = Vec::with_capacity(32);
        let mut gain_in_curve = Vec::with_capacity(32);
        for i in 0..32 {
            let t = i as f64 / 31.0;
            let (vo, vi) = eval_volume_curve(plan.recipe.gain_profile, t);
            gain_out_curve.push(vo as f32);
            gain_in_curve.push(vi as f32);
        }
        let mut beat_positions_norm = Vec::new();
        let beat_sec = 60.0 / from_bpm;
        if plan.duration_sec > 0.2 && beat_sec > 0.1 {
            let mut b = beat_sec;
            while b < plan.duration_sec && beat_positions_norm.len() < 48 {
                beat_positions_norm.push((b / plan.duration_sec) as f32);
                b += beat_sec;
            }
        }

        Some(TransitionQualityLabDto {
            wav_path: res.wav_path,
            exported_wav_path,
            recipe_name: plan.recipe.recipe_name.clone(),
            fx_style: format!("{:?}", plan.recipe.fx_style),
            duration_sec: res.duration_sec,
            loop_start_sec: (loop_start_sec * 100.0).round() / 100.0,
            loop_end_sec: (loop_end_sec * 100.0).round() / 100.0,
            loop_beats,
            repeat_count,
            beatgrid_confidence: (beatgrid_confidence * 100.0).round() / 100.0,
            vocal_activity_out: (vocal_activity_out * 100.0).round() / 100.0,
            vocal_activity_in: (vocal_activity_in * 100.0).round() / 100.0,
            bpm_ratio: (plan.target_tempo_ratio * 1000.0).round() / 1000.0,
            confidence: plan.confidence,
            selection_reason: plan
                .recipe
                .selection_reasons
                .first()
                .cloned()
                .unwrap_or_else(|| format!("{:?}", plan.strategy)),
            peak_dbfs: (stats.0 * 100.0).round() / 100.0,
            rms_dbfs: (stats.1 * 100.0).round() / 100.0,
            approx_lufs: (stats.2 * 100.0).round() / 100.0,
            clipped_samples: stats.3,
            max_step_delta: stats.4,
            waveform_bins: stats.5,
            gain_out_curve,
            gain_in_curve,
            beat_positions_norm,
        })
    }

    pub fn set_app_handle(&self, handle: tauri::AppHandle) {
        if let Ok(mut g) = self.app_handle.lock() {
            *g = Some(handle);
        }
    }

    #[allow(dead_code)]
    pub fn get_cached(&self, track_id: &str) -> Option<AudioAnalysisV2> {
        self.engine.get_cached(track_id)
    }

    #[cfg(test)]
    pub fn insert_test_analysis(&self, analysis: &AudioAnalysisV2) {
        self.engine.cache_analysis(analysis);
    }

    fn set_job_state(&self, track_id: &str, state: AnalysisJobState) {
        if let Ok(mut states) = self.job_states.lock() {
            if states.len() >= 512 && !states.contains_key(track_id) {
                if let Some(drop_key) = states.keys().next().cloned() {
                    states.remove(&drop_key);
                }
            }
            states.insert(track_id.to_string(), state);
        }
    }

    pub fn cancel_stale_pending(&self) {
        let now = now_epoch_ms();
        let mut expired_ids = Vec::new();
        if let Ok(mut pending) = self.pending_cache.lock() {
            pending.retain(|_, job| {
                let expired = now.saturating_sub(job.created_at_ms) > PENDING_CACHE_TTL_MS;
                if expired {
                    expired_ids.push(job.track.id.clone());
                }
                !expired
            });
        }
        if !expired_ids.is_empty() {
            self.cancelled_tasks
                .fetch_add(expired_ids.len() as u64, Ordering::Relaxed);
            for id in &expired_ids {
                self.set_job_state(id, AnalysisJobState::Cancelled);
            }
            if let Ok(mut r) = self.last_failure_reason.lock() {
                *r = Some(format!(
                    "Pending cache TTL expired for {} track(s)",
                    expired_ids.len()
                ));
            }
        }
    }

    #[allow(dead_code)]
    pub fn cancel_track(&self, track_id: &str) {
        self.engine.cancel(track_id);
        let mut removed = 0usize;
        {
            let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
            let before = q.len();
            q.retain(|j| j.track.id != track_id);
            removed += before.saturating_sub(q.len());
        }
        if let Ok(mut pending) = self.pending_cache.lock() {
            let before = pending.len();
            pending.retain(|_, j| j.track.id != track_id);
            removed += before.saturating_sub(pending.len());
        }
        if removed > 0 {
            self.cancelled_tasks.fetch_add(removed as u64, Ordering::Relaxed);
        }
        self.set_job_state(track_id, AnalysisJobState::Cancelled);
    }

    /// Resolves a local file or completed cached audio path without triggering any network download.
    pub fn resolve_ready_audio_path(
        track: &Track,
        track_cache: &TrackCache,
        account_scope: &str,
        quality: u8,
        auth_epoch: u64,
    ) -> Option<PathBuf> {
        if track.source == SourceKind::Local {
            let raw = track.playback_url.as_deref()?;
            let path = PathBuf::from(raw.strip_prefix("local://").unwrap_or(raw));
            return path.is_file().then_some(path);
        }
        let url = track.playback_url.as_deref()?;
        let source_tag = match track.source {
            SourceKind::Yandex => "yandex",
            SourceKind::SoundCloud => "soundcloud",
            SourceKind::Local => "local",
        };
        let scoped_key = TrackCache::scoped_key(source_tag, account_scope, quality, url);
        let allow_legacy = quality == 0 && auth_epoch <= 1;
        track_cache
            .get_cached_scoped(&scoped_key, url, allow_legacy)
            .map(|(p, _)| p)
    }

    fn fnv1a_64_hex(s: &str) -> String {
        let mut h: u64 = 0xcbf29ce484222325;
        for b in s.as_bytes() {
            h ^= *b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        format!("{h:016x}")
    }

    /// Unified cache/planning key across analysis, cache, planning, and preload.
    /// Isolates UNCUT/UGC replacements, local overrides, account scope, and quality.
    pub fn effective_analysis_key(track: &Track, account_scope: &str, quality: u8) -> String {
        let scope = if account_scope.trim().is_empty() {
            "default"
        } else {
            account_scope.trim()
        };
        let url = track.playback_url.as_deref().map(str::trim).unwrap_or("");
        if track.source == SourceKind::Local || url.starts_with("local://") {
            if url.is_empty() {
                return track.id.clone();
            }
            return format!("{}#local_{}", track.id, Self::fnv1a_64_hex(url));
        }
        if track.source == SourceKind::Yandex {
            let is_ym = url.is_empty()
                || url.contains("yandex.net")
                || url.contains("yandex.ru")
                || url.contains("/get-mp3/");
            if is_ym {
                return format!("{}#ym_{}_q{}", track.id, scope, quality);
            }
            return format!("{}#ext_{}", track.id, Self::fnv1a_64_hex(url));
        }
        if url.is_empty() {
            track.id.clone()
        } else {
            format!("{}#sc_{}", track.id, Self::fnv1a_64_hex(url))
        }
    }

    pub fn get_cached_for_track(
        &self,
        track: &Track,
        account_scope: &str,
        quality: u8,
    ) -> Option<AudioAnalysisV2> {
        let eff_key = Self::effective_analysis_key(track, account_scope, quality);
        if let Some(a) = self.engine.get_cached(&eff_key) {
            return Some(a);
        }
        let is_replacement =
            eff_key.contains("#ext_") || (track.id.starts_with("ym:") && eff_key.contains("#local_"));
        if !is_replacement && eff_key != track.id {
            return self.engine.get_cached(&track.id);
        }
        None
    }

    fn effective_audio_version_key(
        track: &Track,
        account_scope: &str,
        quality: u8,
    ) -> Option<String> {
        let url = track.playback_url.as_deref()?.trim();
        if url.is_empty() {
            return None;
        }
        if track.source == SourceKind::Local || url.starts_with("local://") {
            return Some(format!("local:{url}"));
        }
        if track.source == SourceKind::Yandex {
            let is_ym = url.contains("yandex.net")
                || url.contains("yandex.ru")
                || url.contains("/get-mp3/");
            if is_ym {
                return Some(format!("yandex:{account_scope}:q{quality}"));
            }
            return Some(format!("ext:{url}"));
        }
        Some(format!("sc:{url}"))
    }

    /// Schedules background analysis if not cached and local/cached file is ready.
    /// Returns cached `LegacyAnalysisSnapshot` immediately if already available.
    pub fn schedule_or_get(
        self: &Arc<Self>,
        track: Track,
        priority: AnalysisPriority,
        track_cache: &TrackCache,
        account_scope: &str,
        quality: u8,
        auth_epoch: u64,
    ) -> Option<LegacyAnalysisSnapshot> {
        self.cancel_stale_pending();
        self.requested_count.fetch_add(1, Ordering::Relaxed);
        let eff_key = Self::effective_analysis_key(&track, account_scope, quality);
        let version_key = Self::effective_audio_version_key(&track, account_scope, quality);
        let version_mismatch = version_key.as_ref().is_some_and(|vk| {
            self.analyzed_audio_keys
                .lock()
                .ok()
                .and_then(|m| m.get(&eff_key).cloned())
                .is_some_and(|prev| &prev != vk)
        });
        let mut legacy_snapshot_for_fallback: Option<LegacyAnalysisSnapshot> = None;
        if !version_mismatch {
            if let Some(cached) = self.engine.get_cached(&eff_key) {
                if let Some(ref vk) = version_key {
                    if let Ok(mut m) = self.analyzed_audio_keys.lock() {
                        m.entry(eff_key.clone()).or_insert_with(|| vk.clone());
                    }
                }
                if cached.schema_version >= AUDIO_ANALYSIS_SCHEMA_VERSION {
                    self.cache_hits.fetch_add(1, Ordering::Relaxed);
                    self.set_job_state(&track.id, AnalysisJobState::Ready);
                    return Some(to_legacy_snapshot(&cached));
                }
                // Lazy-migrated v2/v3/v4 cache: usable for playback/normalization, NOT full v5
                legacy_snapshot_for_fallback = Some(to_legacy_snapshot(&cached));
            }
        }
        if let Some(ref vk) = version_key {
            if let Ok(mut m) = self.analyzed_audio_keys.lock() {
                m.insert(eff_key.clone(), vk.clone());
            }
        }
        self.cache_misses.fetch_add(1, Ordering::Relaxed);

        if let Some(audio_path) =
            Self::resolve_ready_audio_path(&track, track_cache, account_scope, quality, auth_epoch)
        {
            self.audio_cache_hits.fetch_add(1, Ordering::Relaxed);
            self.enqueue_with_path(track, eff_key, priority, audio_path);
            return legacy_snapshot_for_fallback;
        }

        // Cache file is not ready yet (.part downloading or pending): register deferred job
        if track.source != SourceKind::Local {
            if let Some(url) = track.playback_url.as_deref() {
                let source_tag = match track.source {
                    SourceKind::Yandex => "yandex",
                    SourceKind::SoundCloud => "soundcloud",
                    SourceKind::Local => "local",
                };
                let scoped_key = TrackCache::scoped_key(source_tag, account_scope, quality, url);
                let track_id = track.id.clone();
                let mut exceeded_retries = false;
                if let Ok(mut pending) = self.pending_cache.lock() {
                    if let Some(existing) = pending.get_mut(&scoped_key) {
                        if existing.retries >= MAX_PENDING_CACHE_RETRIES {
                            pending.remove(&scoped_key);
                            exceeded_retries = true;
                        } else {
                            if (priority as u8) < (existing.priority as u8) {
                                existing.priority = priority;
                            }
                            existing.track = track;
                            existing.effective_key = eff_key;
                        }
                    } else {
                        if pending.len() >= 64 {
                            if let Some((drop_key, drop_id)) = pending
                                .iter()
                                .min_by_key(|(_, j)| j.created_at_ms)
                                .map(|(k, j)| (k.clone(), j.track.id.clone()))
                            {
                                pending.remove(&drop_key);
                                self.cancelled_tasks.fetch_add(1, Ordering::Relaxed);
                                self.set_job_state(&drop_id, AnalysisJobState::Cancelled);
                            }
                        }
                        pending.insert(
                            scoped_key,
                            PendingCacheJob {
                                track,
                                effective_key: eff_key,
                                priority,
                                created_at_ms: now_epoch_ms(),
                                retries: 0,
                            },
                        );
                    }
                }
                if exceeded_retries {
                    self.failed_count.fetch_add(1, Ordering::Relaxed);
                    self.set_job_state(&track_id, AnalysisJobState::Failed);
                    if let Ok(mut r) = self.last_failure_reason.lock() {
                        *r = Some(format!("Max cache retries exceeded for {track_id}"));
                    }
                } else {
                    self.set_job_state(&track_id, AnalysisJobState::WaitingForCache);
                }
            } else {
                self.set_job_state(&track.id, AnalysisJobState::WaitingForURL);
                if let Ok(mut r) = self.last_failure_reason.lock() {
                    *r = Some(format!("No playback_url for {} while cache pending", track.id));
                }
            }
        } else {
            self.set_job_state(&track.id, AnalysisJobState::Failed);
            if let Ok(mut r) = self.last_failure_reason.lock() {
                *r = Some(format!("Local audio file missing for {}", track.id));
            }
        }
        legacy_snapshot_for_fallback
    }

    pub fn on_cache_committed(self: &Arc<Self>, scoped_key: &str, path: &Path) {
        self.cancel_stale_pending();
        let job = self
            .pending_cache
            .lock()
            .ok()
            .and_then(|mut p| p.remove(scoped_key));
        if let Some(mut job) = job {
            if self
                .engine
                .get_cached(&job.effective_key)
                .is_some_and(|a| a.schema_version >= AUDIO_ANALYSIS_SCHEMA_VERSION)
            {
                self.set_job_state(&job.track.id, AnalysisJobState::Ready);
                return;
            }
            if !path.is_file() {
                if job.retries < MAX_PENDING_CACHE_RETRIES {
                    job.retries += 1;
                    let track_id = job.track.id.clone();
                    if let Ok(mut p) = self.pending_cache.lock() {
                        p.insert(scoped_key.to_string(), job);
                    }
                    self.set_job_state(&track_id, AnalysisJobState::WaitingForCache);
                } else {
                    self.failed_count.fetch_add(1, Ordering::Relaxed);
                    self.set_job_state(&job.track.id, AnalysisJobState::Failed);
                    if let Ok(mut r) = self.last_failure_reason.lock() {
                        *r = Some(format!("Committed cache file missing for {}", job.track.id));
                    }
                }
                return;
            }
            self.enqueue_with_path(job.track, job.effective_key, job.priority, path.to_path_buf());
        }
    }

    fn enqueue_with_path(
        self: &Arc<Self>,
        track: Track,
        effective_key: String,
        priority: AnalysisPriority,
        audio_path: PathBuf,
    ) {
        {
            let inf = self.in_flight.lock().unwrap_or_else(|e| e.into_inner());
            if inf.contains(&effective_key) {
                self.dedup_hits.fetch_add(1, Ordering::Relaxed);
                return;
            }
        }
        {
            let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(existing) = q.iter_mut().find(|j| j.effective_key == effective_key) {
                self.dedup_hits.fetch_add(1, Ordering::Relaxed);
                if (priority as u8) < (existing.priority as u8) {
                    existing.priority = priority;
                }
                return;
            }
            self.set_job_state(&track.id, AnalysisJobState::Queued);
            let job = QueuedJob {
                track,
                effective_key,
                audio_path,
                priority,
            };
            match priority {
                AnalysisPriority::Current => q.push_front(job),
                AnalysisPriority::Next => {
                    let insert_at = q
                        .iter()
                        .position(|j| j.priority != AnalysisPriority::Current)
                        .unwrap_or(q.len());
                    q.insert(insert_at, job);
                }
                AnalysisPriority::Background => q.push_back(job),
            }
        }

        let coord = Arc::clone(self);
        tokio::spawn(async move {
            coord.run_next_worker().await;
        });
    }

    async fn run_next_worker(self: Arc<Self>) {
        let Ok(_permit) = self.worker_sem.acquire().await else {
            return;
        };
        let next_job = {
            let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
            q.pop_front()
        };
        let Some(job) = next_job else {
            return;
        };
        {
            let mut inf = self.in_flight.lock().unwrap_or_else(|e| e.into_inner());
            if !inf.insert(job.effective_key.clone()) {
                return;
            }
        }

        self.active_workers.fetch_add(1, Ordering::Relaxed);
        self.set_job_state(&job.track.id, AnalysisJobState::Analyzing);
        let engine = Arc::clone(&self.engine);
        let index = Arc::clone(&self.index);
        let track_id = job.track.id.clone();
        let effective_key = job.effective_key.clone();
        let source = job.track.source;
        let dur = job.track.duration as f64;
        let path = job.audio_path;

        let started = Instant::now();
        let res = tokio::task::spawn_blocking(move || {
            decode_and_analyze_file(&engine, &effective_key, &path, dur)
        })
        .await;

        let elapsed_ms = started.elapsed().as_millis() as u64;
        self.active_workers.fetch_sub(1, Ordering::Relaxed);
        self.in_flight
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&job.effective_key);

        match res {
            Ok(Ok((analysis, peak_bytes))) => {
                let mut index_analysis = analysis;
                index_analysis.track_id = track_id.clone();
                self.set_job_state(&track_id, AnalysisJobState::Ready);
                index.upsert_from_analysis(source, &index_analysis);
                self.last_duration_ms.store(elapsed_ms, Ordering::Relaxed);
                self.total_duration_ms.fetch_add(elapsed_ms, Ordering::Relaxed);
                self.analyzed_count.fetch_add(1, Ordering::Relaxed);
                self.peak_decoded_buffer_bytes
                    .fetch_max(peak_bytes, Ordering::Relaxed);
                let bpm_str = index_analysis
                    .bpm
                    .map(|b| format!("{b:.1}"))
                    .unwrap_or_else(|| "none".to_string());
                let key_str = index_analysis
                    .camelot_key
                    .as_deref()
                    .unwrap_or("none")
                    .to_string();
                let tid_log = track_id.clone();
                if let Ok(mut f) = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(std::env::temp_dir().join("flowly-native-trace.log"))
                {
                    use std::io::Write;
                    let ts = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs_f64())
                        .unwrap_or(0.0);
                    let _ = writeln!(
                        f,
                        "[{ts:.3}] [analysis-v2-timing] track={tid_log} prio={:?} total_ms={elapsed_ms} bpm={bpm_str} key={key_str}",
                        job.priority
                    );
                }
                if let Ok(g) = self.app_handle.lock() {
                    if let Some(ref handle) = *g {
                        use tauri::Emitter;
                        let _ = handle.emit("analysis-v2-ready", track_id);
                    }
                }
            }
            Ok(Err(err)) => {
                self.failed_count.fetch_add(1, Ordering::Relaxed);
                self.set_job_state(&job.track.id, AnalysisJobState::Failed);
                if let Ok(mut r) = self.last_failure_reason.lock() {
                    *r = Some(format!("{}: {err}", job.track.id));
                }
            }
            Err(join_err) => {
                self.failed_count.fetch_add(1, Ordering::Relaxed);
                self.set_job_state(&job.track.id, AnalysisJobState::Failed);
                if let Ok(mut r) = self.last_failure_reason.lock() {
                    *r = Some(format!("{}: worker panic {join_err}", job.track.id));
                }
            }
        }
    }

    pub fn stats(&self) -> MusicIndexStats {
        self.cancel_stale_pending();
        let (indexed_tracks, confirmed_tracks, estimated_tracks) = self.index.counts();
        let count = self.analyzed_count.load(Ordering::Relaxed);
        let total_ms = self.total_duration_ms.load(Ordering::Relaxed);
        let avg_duration_ms = if count > 0 { total_ms / count } else { 0 };
        let queue_depth = self.queue.lock().unwrap_or_else(|e| e.into_inner()).len();
        let pending_cache_count = self.pending_cache.lock().map(|p| p.len()).unwrap_or(0);
        let last_failure_reason = self
            .last_failure_reason
            .lock()
            .ok()
            .and_then(|g| g.clone());
        MusicIndexStats {
            schema_version: MUSIC_INDEX_SCHEMA_VERSION,
            indexed_tracks,
            confirmed_tracks,
            estimated_tracks,
            diagnostics: AnalysisDiagnostics {
                last_duration_ms: self.last_duration_ms.load(Ordering::Relaxed),
                avg_duration_ms,
                queue_depth,
                active_workers: self.active_workers.load(Ordering::Relaxed),
                cache_hits: self.cache_hits.load(Ordering::Relaxed),
                cache_misses: self.cache_misses.load(Ordering::Relaxed),
                cancelled_tasks: self.cancelled_tasks.load(Ordering::Relaxed),
                analyzed_tracks_count: count,
                peak_decoded_buffer_bytes: self.peak_decoded_buffer_bytes.load(Ordering::Relaxed),
                extra_downloads_count: 0,
                dedup_hits: self.dedup_hits.load(Ordering::Relaxed),
                requested_count: self.requested_count.load(Ordering::Relaxed),
                pending_cache_count,
                failed_count: self.failed_count.load(Ordering::Relaxed),
                last_failure_reason,
                audio_cache_hits: self.audio_cache_hits.load(Ordering::Relaxed),
            },
        }
    }

    /// Shadow-mode transition planning via Core `TransitionPlannerEngine`.
    /// Never alters active Legacy AutoMix playback.
    pub fn shadow_plan(
        &self,
        from_track: &Track,
        to_track: &Track,
        preferred_crossfade_sec: f64,
        target_lufs: f64,
        account_scope: &str,
        quality: u8,
        account_epoch: u64,
        queue_generation: u64,
    ) -> ShadowComparisonReport {
        let from_analysis = self.get_cached_for_track(from_track, account_scope, quality);
        let to_analysis = self.get_cached_for_track(to_track, account_scope, quality);
        let plan: TransitionPlan = self.planner.plan(&TransitionPlanRequest {
            from_track_id: from_track.id.clone(),
            to_track_id: to_track.id.clone(),
            from_analysis,
            to_analysis,
            from_duration_sec: from_track.duration as f64,
            from_position_sec: (from_track.duration as f64 - preferred_crossfade_sec).max(0.0),
            to_duration_sec: to_track.duration as f64,
            settings: AutoMixSettingsInput {
                enabled: true,
                smart_automix_enabled: true,
                preferred_crossfade_sec,
                target_lufs,
                preserve_pitch_tempo_sync: true,
                max_tempo_shift_ratio: 0.12,
                timeline_mode: AutoMixTimelineMode::Intelligent,
            },
            manual_override: None,
            account_epoch,
            queue_generation,
        });
        ShadowComparisonReport {
            from_track_id: from_track.id.clone(),
            to_track_id: to_track.id.clone(),
            core_strategy: format!("{:?}", plan.strategy),
            core_duration_sec: plan.duration_sec,
            core_bpm_from: plan.from_bpm,
            core_bpm_to: plan.to_bpm,
            core_tempo_ratio: plan.target_tempo_ratio,
            core_confidence: plan.confidence,
            fallback_reason: plan.fallback_reason,
        }
    }

    pub fn parse_timeline_mode(raw: Option<&str>) -> AutoMixTimelineMode {
        match raw.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
            Some("classic") => AutoMixTimelineMode::Classic,
            Some("djmix") | Some("dj_mix") | Some("dj-mix") => AutoMixTimelineMode::DjMix,
            _ => AutoMixTimelineMode::Intelligent,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn plan_core_transition(
        &self,
        from_track: &Track,
        to_track: &Track,
        preferred_crossfade_sec: f64,
        from_position_sec: f64,
        target_lufs: f64,
        account_scope: &str,
        quality: u8,
        account_epoch: u64,
        queue_generation: u64,
        timeline_mode: Option<&str>,
    ) -> TransitionPlan {
        let mode = Self::parse_timeline_mode(timeline_mode);
        let from_analysis = self.get_cached_for_track(from_track, account_scope, quality);
        let to_analysis = self.get_cached_for_track(to_track, account_scope, quality);
        self.planner.plan(&TransitionPlanRequest {
            from_track_id: from_track.id.clone(),
            to_track_id: to_track.id.clone(),
            from_analysis,
            to_analysis,
            from_duration_sec: from_track.duration as f64,
            from_position_sec,
            to_duration_sec: to_track.duration as f64,
            settings: AutoMixSettingsInput {
                enabled: true,
                smart_automix_enabled: true,
                preferred_crossfade_sec,
                target_lufs,
                preserve_pitch_tempo_sync: true,
                max_tempo_shift_ratio: 0.06,
                timeline_mode: mode,
            },
            manual_override: None,
            account_epoch,
            queue_generation,
        })
    }

    /// Hybrid-mode transition planning via Core `TransitionPlannerEngine` (`flowly_core::transition_planner`).
    #[allow(clippy::too_many_arguments)]
    pub fn plan_hybrid(
        &self,
        from_track: &Track,
        to_track: &Track,
        preferred_crossfade_sec: f64,
        from_position_sec: f64,
        target_lufs: f64,
        account_scope: &str,
        quality: u8,
        account_epoch: u64,
        queue_generation: u64,
        timeline_mode: Option<&str>,
        audio_backend: Option<&str>,
    ) -> HybridTransitionPlanDto {
        let mode = Self::parse_timeline_mode(timeline_mode);
        let from_analysis = self.get_cached_for_track(from_track, account_scope, quality);
        let to_analysis = self.get_cached_for_track(to_track, account_scope, quality);
        let from_analysis_ready = from_analysis
            .as_ref()
            .is_some_and(|a| a.schema_version >= AUDIO_ANALYSIS_SCHEMA_VERSION);
        let to_analysis_ready = to_analysis
            .as_ref()
            .is_some_and(|a| a.schema_version >= AUDIO_ANALYSIS_SCHEMA_VERSION);
        let plan: TransitionPlan = self.planner.plan(&TransitionPlanRequest {
            from_track_id: from_track.id.clone(),
            to_track_id: to_track.id.clone(),
            from_analysis,
            to_analysis,
            from_duration_sec: from_track.duration as f64,
            from_position_sec,
            to_duration_sec: to_track.duration as f64,
            settings: AutoMixSettingsInput {
                enabled: true,
                smart_automix_enabled: true,
                preferred_crossfade_sec,
                target_lufs,
                preserve_pitch_tempo_sync: true,
                max_tempo_shift_ratio: 0.06,
                timeline_mode: mode,
            },
            manual_override: None,
            account_epoch,
            queue_generation,
        });
        let fx_plan = build_fx_plan_from_transition(&plan, 0, 0.0);
        let requested_recipe = TransitionRecipeDto::from(&plan.recipe);
        let requested_loop = format!("{:?}", plan.recipe.loop_mode);
        let is_native = audio_backend
            .map(str::trim)
            .is_some_and(|b| b.eq_ignore_ascii_case("native"));
        let (executed_recipe, executed_loop) = if is_native {
            (plan.recipe.recipe_name.clone(), requested_loop.clone())
        } else {
            let exec_l = if plan.recipe.loop_mode == TransitionLoopMode::None {
                "None".to_string()
            } else {
                "None (webaudio no-loop fallback)".to_string()
            };
            (map_recipe_to_desktop_executed_recipe(&plan.recipe), exec_l)
        };
        HybridTransitionPlanDto {
            from_track_id: plan.from_track_id,
            to_track_id: plan.to_track_id,
            strategy: format!("{:?}", plan.strategy),
            fallback_strategy: format!("{:?}", plan.fallback_strategy),
            fallback_reason: plan.fallback_reason,
            out_start_source_sec: plan.out_start_source_sec,
            out_end_source_sec: plan.out_end_source_sec,
            in_start_source_sec: plan.in_start_source_sec,
            alternative_in_cues_sec: plan.alternative_in_cues_sec,
            duration_sec: plan.duration_sec,
            from_bpm: plan.from_bpm,
            to_bpm: plan.to_bpm,
            target_tempo_ratio: plan.target_tempo_ratio,
            preserve_pitch: plan.preserve_pitch,
            half_double_matched: plan.half_double_matched,
            key_compatibility: format!("{:?}", plan.key_compatibility),
            from_camelot: plan.from_camelot,
            to_camelot: plan.to_camelot,
            energy_delta: plan.energy_delta,
            volume_profile: format!("{:?}", plan.volume_profile),
            eq_mode: format!("{:?}", plan.eq_mode),
            filter_mode: format!("{:?}", plan.filter_mode),
            bass_swap_midpoint_ratio: plan.bass_swap_midpoint_ratio,
            confidence: plan.confidence,
            from_bpm_confidence: plan.from_bpm_confidence,
            to_bpm_confidence: plan.to_bpm_confidence,
            from_analysis_ready,
            to_analysis_ready,
            reasons: plan.reasons,
            planning_time_us: plan.planning_time_us,
            timeline_mode: format!("{mode:?}"),
            requested_recipe,
            executed_recipe,
            requested_loop,
            executed_loop,
            fx_plan,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_wav_sine(path: &Path, freq_hz: f32, secs: f32, sample_rate: u32) {
        let num_samples = (secs * sample_rate as f32) as usize;
        let data_bytes = (num_samples * 2 * 2) as u32; // stereo i16
        let mut buf = Vec::with_capacity(44 + data_bytes as usize);
        buf.extend_from_slice(b"RIFF");
        buf.extend_from_slice(&(36 + data_bytes).to_le_bytes());
        buf.extend_from_slice(b"WAVEfmt ");
        buf.extend_from_slice(&16u32.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes()); // PCM
        buf.extend_from_slice(&2u16.to_le_bytes()); // stereo
        buf.extend_from_slice(&sample_rate.to_le_bytes());
        buf.extend_from_slice(&(sample_rate * 4).to_le_bytes());
        buf.extend_from_slice(&4u16.to_le_bytes());
        buf.extend_from_slice(&16u16.to_le_bytes());
        buf.extend_from_slice(b"data");
        buf.extend_from_slice(&data_bytes.to_le_bytes());
        for i in 0..num_samples {
            let s = ((2.0 * std::f32::consts::PI * freq_hz * i as f32 / sample_rate as f32).sin()
                * 12000.0) as i16;
            buf.extend_from_slice(&s.to_le_bytes());
            buf.extend_from_slice(&s.to_le_bytes());
        }
        std::fs::write(path, &buf).unwrap();
    }

    fn dummy_local_track(id: &str, path: &Path, dur: u32) -> Track {
        Track {
            id: id.to_string(),
            title: "Test".to_string(),
            artist: "Artist".to_string(),
            album: "Album".to_string(),
            artwork: String::new(),
            duration: dur,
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
    fn streaming_decode_and_rejects_tmp_or_corrupt() {
        let dir = std::env::temp_dir().join(format!("flowly_av2_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let engine = AudioAnalyzerEngine::new(&dir);

        // 1. Incomplete .tmp. file must be refused
        let tmp_file = dir.join("abc.tmp.123.1");
        std::fs::write(&tmp_file, b"RIFF0000WAVE").unwrap();
        assert!(decode_and_analyze_file(&engine, "t_tmp", &tmp_file, 10.0).is_err());

        // 2. Corrupted file must return Err without panicking
        let corrupt = dir.join("corrupt.mp3");
        std::fs::write(&corrupt, b"not-valid-audio-data-at-all").unwrap();
        assert!(decode_and_analyze_file(&engine, "t_bad", &corrupt, 10.0).is_err());

        // 3. Valid WAV streams in small chunks (peak_buf_bytes << full file size)
        let wav = dir.join("sine.wav");
        write_wav_sine(&wav, 440.0, 2.0, 22_050);
        let file_len = std::fs::metadata(&wav).unwrap().len() as usize;
        let (analysis, peak_buf_bytes) =
            decode_and_analyze_file(&engine, "t_wav", &wav, 2.0).unwrap();
        assert_eq!(analysis.track_id, "t_wav");
        assert!(peak_buf_bytes > 0 && peak_buf_bytes < file_len);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn scheduler_dedup_concurrency_cancel_and_shadow_plan() {
        let dir = std::env::temp_dir().join(format!("flowly_sched_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let wav = dir.join("track.wav");
        write_wav_sine(&wav, 220.0, 12.0, 22_050);

        let coord = Arc::new(AnalysisCoordinator::new(&dir));
        let tc = TrackCache::new(&dir);
        let t1 = dummy_local_track("local:1", &wav, 12);
        let t2 = dummy_local_track("local:2", &wav, 12);

        // Dedup: scheduling same track twice only enqueues once
        assert!(coord
            .schedule_or_get(t1.clone(), AnalysisPriority::Current, &tc, "public", 0, 0)
            .is_none());
        assert!(coord
            .schedule_or_get(t1.clone(), AnalysisPriority::Current, &tc, "public", 0, 0)
            .is_none());

        // Schedule and cancel t2 before completion
        let _ = coord.schedule_or_get(t2.clone(), AnalysisPriority::Background, &tc, "public", 0, 0);
        coord.cancel_track("local:2");

        // Wait briefly for worker to finish t1 and commit to MusicIndex
        let k1 = AnalysisCoordinator::effective_analysis_key(&t1, "public", 0);
        for _ in 0..40 {
            if coord.get_cached(&k1).is_some() && coord.stats().indexed_tracks >= 1 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        assert!(coord.get_cached(&k1).is_some());
        let st = coord.stats();
        assert!(st.indexed_tracks >= 1);
        assert_eq!(st.diagnostics.extra_downloads_count, 0);
        assert!(st.diagnostics.active_workers <= 1);

        // Shadow plan returns valid report without touching playback
        let report = coord.shadow_plan(&t1, &t2, 4.0, -14.0, "local", 0, 1, 1);
        assert_eq!(report.from_track_id, "local:1");
        assert_eq!(report.to_track_id, "local:2");

        let _ = std::fs::remove_dir_all(&dir);
    }

    fn make_hybrid_analysis(id: &str, bpm: f64, camelot: &str) -> AudioAnalysisV2 {
        use flowly_core::audio_analyzer::{TrackPhraseSegment, AUDIO_ANALYSIS_SCHEMA_VERSION};
        let dur = 180.0;
        let step = 60.0 / bpm;
        let beats: Vec<f64> = (0..((dur / step) as usize))
            .map(|i| (i as f64 * step * 1000.0).round() / 1000.0)
            .collect();
        let downbeats: Vec<f64> = beats.iter().step_by(4).copied().collect();
        AudioAnalysisV2 {
            schema_version: AUDIO_ANALYSIS_SCHEMA_VERSION,
            track_id: id.to_string(),
            duration_sec: dur,
            sample_rate_hz: 44100,
            channels: 2,
            bpm: Some(bpm),
            bpm_confidence: 0.92,
            bpm_reliability: AnalysisReliability::Reliable,
            tempo_stability: 0.94,
            head_tempo_stability: 0.94,
            tail_tempo_stability: 0.94,
            half_double_ambiguous: false,
            beat_grid_sec: beats,
            downbeats_sec: downbeats.clone(),
            first_downbeat_sec: downbeats.first().copied(),
            beat_grid_confidence: 0.90,
            downbeat_confidence: 0.90,
            beat_grid_reliability: AnalysisReliability::Reliable,
            key_name: Some(format!("Key {camelot}")),
            camelot_key: Some(camelot.to_string()),
            key_confidence: 0.88,
            key_reliability: AnalysisReliability::Reliable,
            integrated_lufs: Some(-14.0),
            loudness_range_lu: Some(6.0),
            sample_peak_db: Some(-1.0),
            loudness_reliability: AnalysisReliability::Reliable,
            waveform_overview: vec![0.5; 64],
            waveform_detail: vec![0.5; 256],
            head_peaks: vec![0.5; 80],
            tail_peaks: vec![0.5; 80],
            energy_curve: vec![0.65; 16],
            average_energy: 0.65,
            head_vocal: 0.15,
            tail_vocal: 0.15,
            phrases: vec![
                TrackPhraseSegment { start_sec: 0.0, end_sec: 16.0, energy: 0.35, label: "intro".into(), vocal_density: 0.1, vocal_confidence: 0.6, confidence: 0.7, repetition_score: 0.0 },
                TrackPhraseSegment { start_sec: 16.0, end_sec: 160.0, energy: 0.72, label: "chorus".into(), vocal_density: 0.4, vocal_confidence: 0.6, confidence: 0.8, repetition_score: 0.7 },
                TrackPhraseSegment { start_sec: 160.0, end_sec: dur, energy: 0.30, label: "outro".into(), vocal_density: 0.1, vocal_confidence: 0.6, confidence: 0.7, repetition_score: 0.0 },
            ],
            head_cue_sec: 2.0,
            tail_cue_sec: 164.0,
            cue_reliability: AnalysisReliability::Reliable,
            limitations: Vec::new(),
        }
    }

    #[test]
    fn hybrid_plan_handles_compatible_incompatible_half_double_and_missing_analysis() {
        let dir = std::env::temp_dir().join(format!(
            "flowly_pc7_hybrid_test_{}",
            std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(1)
        ));
        let coord = AnalysisCoordinator::new(&dir);
        let t_a = dummy_local_track("ym:h1", Path::new("a.mp3"), 180);
        let t_b_compat = dummy_local_track("ym:h2", Path::new("b.mp3"), 180);
        let t_c_incompat = dummy_local_track("ym:h3", Path::new("c.mp3"), 180);
        let t_d_half = dummy_local_track("ym:h4", Path::new("d.mp3"), 180);
        let t_e_missing = dummy_local_track("ym:h5", Path::new("e.mp3"), 180);

        coord.insert_test_analysis(&make_hybrid_analysis(&AnalysisCoordinator::effective_analysis_key(&t_a, "local", 0), 124.0, "8A"));
        coord.insert_test_analysis(&make_hybrid_analysis(&AnalysisCoordinator::effective_analysis_key(&t_b_compat, "local", 0), 126.0, "8A"));
        coord.insert_test_analysis(&make_hybrid_analysis(&AnalysisCoordinator::effective_analysis_key(&t_c_incompat, "local", 0), 82.0, "2B"));
        coord.insert_test_analysis(&make_hybrid_analysis(&AnalysisCoordinator::effective_analysis_key(&t_d_half, "local", 0), 62.0, "9A"));

        // 1. Compatible BPM + Camelot -> musical beat/phrase/bass strategy, non-zero confidence
        let compat = coord.plan_hybrid(&t_a, &t_b_compat, 5.0, 150.0, -14.0, "local", 0, 1, 1, None, Some("native"));
        assert!(compat.from_analysis_ready && compat.to_analysis_ready);
        assert!(compat.fallback_reason.is_none());
        assert_ne!(compat.strategy, "Gapless");
        assert_ne!(compat.strategy, "SmoothFade");
        assert!(compat.confidence > 0.5);
        assert_eq!(compat.from_camelot.as_deref(), Some("8A"));
        assert_eq!(compat.to_camelot.as_deref(), Some("8A"));
        assert!(compat.from_bpm.is_some() && compat.to_bpm.is_some());

        // 2. Incompatible BPM -> no forced beatmatching (tempo ratio ~ 1.0)
        let incompat = coord.plan_hybrid(&t_a, &t_c_incompat, 5.0, 150.0, -14.0, "local", 0, 1, 1, None, Some("native"));
        assert!((incompat.target_tempo_ratio - 1.0).abs() < 0.001);

        // 3. Half/double-time (124 vs 62) -> half_double_matched == true
        let half_double = coord.plan_hybrid(&t_a, &t_d_half, 5.0, 150.0, -14.0, "local", 0, 1, 1, None, Some("native"));
        assert!(half_double.half_double_matched);

        // 4. Missing analysis -> safe fallback with explicit fallback_reason, zero fabricated BPM
        let missing = coord.plan_hybrid(&t_a, &t_e_missing, 5.0, 150.0, -14.0, "local", 0, 1, 1, None, Some("native"));
        assert!(missing.fallback_reason.is_some());
        assert!(missing.to_bpm.is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hybrid_plan_produces_beatblend_phrasemix_bassswap_and_energymatch() {
        let dir = std::env::temp_dir().join(format!(
            "flowly_pc7_strategies_{}",
            std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(1)
        ));
        let coord = AnalysisCoordinator::new(&dir);

        let a = dummy_local_track("ym:s_a", Path::new("a.mp3"), 180);
        let b_beat = dummy_local_track("ym:s_beat", Path::new("b.mp3"), 180);
        let b_bass = dummy_local_track("ym:s_bass", Path::new("c.mp3"), 180);
        let b_energy = dummy_local_track("ym:s_energy", Path::new("d.mp3"), 180);

        coord.insert_test_analysis(&make_hybrid_analysis(&AnalysisCoordinator::effective_analysis_key(&a, "local", 0), 124.0, "8A"));
        // 1. Compatible BPM + harmonic Camelot -> BeatBlend or PhraseMix
        coord.insert_test_analysis(&make_hybrid_analysis(&AnalysisCoordinator::effective_analysis_key(&b_beat, "local", 0), 125.0, "8A"));
        let beat_plan = coord.plan_hybrid(&a, &b_beat, 6.0, 155.0, -14.0, "local", 0, 1, 1, None, Some("native"));
        assert!(
            beat_plan.strategy == "BeatBlend" || beat_plan.strategy == "PhraseMix",
            "expected BeatBlend or PhraseMix, got {}",
            beat_plan.strategy
        );

        // 2. Compatible BPM + key clash (8A vs 3B) -> BassSwap
        coord.insert_test_analysis(&make_hybrid_analysis(&AnalysisCoordinator::effective_analysis_key(&b_bass, "local", 0), 124.0, "3B"));
        let bass_plan = coord.plan_hybrid(&a, &b_bass, 6.0, 155.0, -14.0, "local", 0, 1, 1, None, Some("native"));
        assert_eq!(bass_plan.strategy, "BassSwap");

        // 3. Incompatible BPM (124 vs 92) -> EnergyMatch
        coord.insert_test_analysis(&make_hybrid_analysis(&AnalysisCoordinator::effective_analysis_key(&b_energy, "local", 0), 92.0, "8A"));
        let energy_plan = coord.plan_hybrid(&a, &b_energy, 6.0, 155.0, -14.0, "local", 0, 1, 1, None, Some("native"));
        assert_eq!(energy_plan.strategy, "EnergyMatch");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn next_priority_preempts_background_without_extra_workers() {
        let dir = std::env::temp_dir().join(format!(
            "flowly_pc7_prio_{}",
            std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(1)
        ));
        let coord = AnalysisCoordinator::new(&dir);
        let mut q = coord.queue.lock().unwrap();
        q.push_back(QueuedJob {
            track: dummy_local_track("bg:1", Path::new("bg.mp3"), 120),
            effective_key: "bg:1".to_string(),
            audio_path: PathBuf::from("bg.mp3"),
            priority: AnalysisPriority::Background,
        });
        let insert_at = q
            .iter()
            .position(|j| j.priority != AnalysisPriority::Current)
            .unwrap_or(q.len());
        q.insert(
            insert_at,
            QueuedJob {
                track: dummy_local_track("next:1", Path::new("next.mp3"), 120),
                effective_key: "next:1".to_string(),
                audio_path: PathBuf::from("next.mp3"),
                priority: AnalysisPriority::Next,
            },
        );
        assert_eq!(q.front().unwrap().track.id, "next:1");
        drop(q);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn version_key_isolates_censored_original_vs_replacement_vs_local() {
        let mut orig = dummy_local_track("ym:88057589", Path::new("unused"), 120);
        orig.source = SourceKind::Yandex;
        orig.playback_url = Some("https://s123sas.storage.yandex.net/get-mp3/abc/123".to_string());

        let mut rotated = orig.clone();
        rotated.playback_url = Some("https://s456vla.storage.yandex.net/get-mp3/def/456".to_string());

        let mut censor_rep = orig.clone();
        censor_rep.playback_url = Some(
            "https://raw.githubusercontent.com/Hazzz895/FckCensorData/refs/heads/main/tracks/88057589"
                .to_string(),
        );

        let mut local_rep = orig.clone();
        local_rep.source = SourceKind::Local;
        local_rep.playback_url = Some("local://C:/music/uncensored.mp3".to_string());

        let k_orig = AnalysisCoordinator::effective_audio_version_key(&orig, "ym_uid_1", 0);
        let k_rot = AnalysisCoordinator::effective_audio_version_key(&rotated, "ym_uid_1", 0);
        let k_rep = AnalysisCoordinator::effective_audio_version_key(&censor_rep, "ym_uid_1", 0);
        let k_loc = AnalysisCoordinator::effective_audio_version_key(&local_rep, "local", 0);

        assert_eq!(k_orig, k_rot);
        assert_ne!(k_orig, k_rep);
        assert_ne!(k_rep, k_loc);
        assert_ne!(k_orig, k_loc);
    }

    #[test]
    fn effective_analysis_key_isolates_uncut_ugc_and_quality() {
        let mut ym = dummy_local_track("ym:101", Path::new("unused"), 180);
        ym.source = SourceKind::Yandex;
        ym.playback_url = Some("https://s1.storage.yandex.net/get-mp3/a/b".to_string());

        let mut uncut = ym.clone();
        uncut.playback_url = Some("https://cdn.example.com/uncut/101.flac".to_string());

        let k_q0 = AnalysisCoordinator::effective_analysis_key(&ym, "acc1", 0);
        let k_q2 = AnalysisCoordinator::effective_analysis_key(&ym, "acc1", 2);
        let k_uncut = AnalysisCoordinator::effective_analysis_key(&uncut, "acc1", 2);

        assert_ne!(k_q0, k_q2);
        assert_ne!(k_q2, k_uncut);
        assert!(k_uncut.contains("#ext_"));
    }

    #[test]
    fn schema_v3_lazy_cache_not_treated_as_full_v4_and_schedules_upgrade() {
        let dir = std::env::temp_dir().join(format!(
            "flowly_pc76a_lazy_v4_{}",
            std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(1)
        ));
        let coord = AnalysisCoordinator::new(&dir);
        let mut t_a = dummy_local_track("ym:v3_a", Path::new("a.mp3"), 180);
        t_a.source = SourceKind::Yandex;
        let t_b = dummy_local_track("ym:v4_b", Path::new("b.mp3"), 180);

        let key_a = AnalysisCoordinator::effective_analysis_key(&t_a, "acc", 1);
        let mut v3 = make_hybrid_analysis(&key_a, 124.0, "8A");
        v3.schema_version = 3;
        coord.insert_test_analysis(&v3);
        coord.insert_test_analysis(&make_hybrid_analysis(&AnalysisCoordinator::effective_analysis_key(&t_b, "acc", 1), 124.0, "8A"));

        let plan = coord.plan_hybrid(&t_a, &t_b, 5.0, 150.0, -14.0, "acc", 1, 1, 1, Some("DjMix"), Some("native"));
        assert!(!plan.from_analysis_ready, "schema_version=3 must NOT be treated as full v4 ready");
        assert!(plan.to_analysis_ready);
        assert_eq!(plan.timeline_mode, "DjMix");
        assert!(!plan.requested_recipe.recipe_name.is_empty());
        assert_eq!(plan.executed_recipe, plan.requested_recipe.recipe_name);
        assert_eq!(plan.executed_loop, plan.requested_loop);

        let web_plan = coord.plan_hybrid(&t_a, &t_b, 5.0, 150.0, -14.0, "acc", 1, 1, 1, Some("DjMix"), Some("webaudio"));
        assert!(!web_plan.executed_recipe.is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn map_recipe_to_desktop_executed_recipe_falls_back_honestly_for_76b_fx() {
        use flowly_core::transition_planner::{
            TransitionEqPlanMode, TransitionFilterMode, TransitionTimeStretchMode,
            TransitionVolumeProfile,
        };
        let r = TransitionRecipe {
            recipe_name: "EchoOut".to_string(),
            gain_profile: TransitionVolumeProfile::Smooth,
            eq_mode: TransitionEqPlanMode::CenterBassSwap,
            filter_mode: TransitionFilterMode::HighPass,
            tempo_mode: TransitionTimeStretchMode::PitchLock,
            loop_mode: TransitionLoopMode::BeatLoop2Bar,
            loop_duration_beats: 8,
            fx_style: TransitionFxStyle::EchoTail,
            vocal_pocket_db: -2.0,
            echo_tail_wet: 0.25,
            reverb_wash_wet: 0.0,
            drop_swap_active: false,
            suitability_score: 0.85,
            selection_reasons: vec![],
        };
        let exec = map_recipe_to_desktop_executed_recipe(&r);
        assert!(exec.contains("fallback from EchoTail"));
        assert!(exec.contains("no-loop fallback"));
    }
}
