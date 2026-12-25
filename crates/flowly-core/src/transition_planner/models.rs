use serde::{Deserialize, Serialize};

use crate::audio_analyzer::AudioAnalysisV2;

pub const TRANSITION_PLAN_SCHEMA_VERSION: u32 = 1;
pub const TRANSITION_PLANNER_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
pub enum TransitionStrategy {
    BeatBlend,
    PhraseMix,
    BassSwap,
    EnergyMatch,
    SmoothFade,
    Gapless,
    Manual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
pub enum TransitionVolumeProfile {
    Smooth,
    Overlap,
    Fade,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
pub enum TransitionEqPlanMode {
    CenterBassSwap,
    EarlyBassSwap,
    LateBassSwap,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
pub enum TransitionFilterMode {
    None,
    LowPass,
    HighPass,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
pub enum KeyCompatibilityLevel {
    HarmonicMatch,
    EnergyBoost,
    Compatible,
    Clash,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, uniffi::Enum, Default)]
pub enum AutoMixTimelineMode {
    Classic,
    #[default]
    Intelligent,
    DjMix,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
pub struct AutoMixSettingsInput {
    pub enabled: bool,
    pub smart_automix_enabled: bool,
    pub preferred_crossfade_sec: f64,
    pub target_lufs: f64,
    pub preserve_pitch_tempo_sync: bool,
    pub max_tempo_shift_ratio: f64,
    #[serde(default)]
    pub timeline_mode: AutoMixTimelineMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, uniffi::Enum)]
pub enum TransitionFxStyle {
    SmoothFade,
    Rise,
    Muffle,
    BassSwap,
    BassCut,
    FilterCut,
    VinylBrake,
    TapeWhoosh,
    CleanWhip,
    EchoTail,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, uniffi::Enum)]
pub enum TransitionLoopMode {
    None,
    BeatLoop1Bar,
    BeatLoop2Bar,
    BeatLoop4Bar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, uniffi::Enum)]
pub enum TransitionTimeStretchMode {
    None,
    BeatSyncRamp,
    PitchLock,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
pub struct TransitionRecipe {
    pub recipe_name: String,
    pub gain_profile: TransitionVolumeProfile,
    pub eq_mode: TransitionEqPlanMode,
    pub filter_mode: TransitionFilterMode,
    pub tempo_mode: TransitionTimeStretchMode,
    pub loop_mode: TransitionLoopMode,
    pub loop_duration_beats: u32,
    pub fx_style: TransitionFxStyle,
    pub vocal_pocket_db: f64,
    pub echo_tail_wet: f64,
    pub reverb_wash_wet: f64,
    pub drop_swap_active: bool,
    pub suitability_score: f64,
    pub selection_reasons: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, uniffi::Record)]
pub struct FfiDspFrame {
    pub out_gain: f32,
    pub in_gain: f32,
    pub out_bass_db: f32,
    pub in_bass_db: f32,
    pub out_filter_hz: f32,
    pub out_filter_is_highpass: bool,
    pub out_filter_bypass: bool,
    pub out_rate: f32,
    pub delay_wet_pct: f32,
    pub trigger_whoosh: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
pub struct ManualTransitionInput {
    pub bars: u32,
    pub out_shift_sec: f64,
    pub in_shift_sec: f64,
    pub volume_curve: TransitionVolumeProfile,
    pub eq_mode: TransitionEqPlanMode,
    pub filter_mode: TransitionFilterMode,
    pub fx_style: Option<TransitionFxStyle>,
    pub bpm_sync_enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
pub struct TransitionPlanRequest {
    pub from_track_id: String,
    pub to_track_id: String,
    pub from_analysis: Option<AudioAnalysisV2>,
    pub to_analysis: Option<AudioAnalysisV2>,
    pub from_duration_sec: f64,
    pub from_position_sec: f64,
    pub to_duration_sec: f64,
    pub settings: AutoMixSettingsInput,
    pub manual_override: Option<ManualTransitionInput>,
    pub account_epoch: u64,
    pub queue_generation: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
pub struct TransitionPlan {
    pub schema_version: u32,
    pub planner_version: u32,
    pub from_track_id: String,
    pub to_track_id: String,
    pub from_analysis_version: u32,
    pub to_analysis_version: u32,

    pub strategy: TransitionStrategy,
    pub fallback_strategy: TransitionStrategy,
    pub fallback_reason: Option<String>,

    // Source media time vs render time (future DSP latency compensation in Phase 12C)
    pub out_start_source_sec: f64,
    pub out_end_source_sec: f64,
    pub in_start_source_sec: f64,
    #[serde(default)]
    pub alternative_in_cues_sec: Vec<f64>,
    pub out_start_render_sec: f64,
    pub dsp_latency_compensation_sec: f64,

    pub duration_sec: f64,
    pub duration_bars: Option<u32>,
    pub skipped_outro_sec: f64,
    pub skipped_intro_sec: f64,

    // Tempo & pitch
    pub from_bpm: Option<f64>,
    pub to_bpm: Option<f64>,
    pub target_tempo_ratio: f64,
    pub preserve_pitch: bool,
    pub half_double_matched: bool,

    // Key & energy
    pub key_compatibility: KeyCompatibilityLevel,
    pub from_camelot: Option<String>,
    pub to_camelot: Option<String>,
    pub energy_delta: Option<f64>,

    // Volume, EQ & Loudness
    pub volume_profile: TransitionVolumeProfile,
    pub eq_mode: TransitionEqPlanMode,
    pub filter_mode: TransitionFilterMode,
    pub fx_style: TransitionFxStyle,
    pub bass_swap_midpoint_ratio: f64,
    pub outgoing_gain_linear: f64,
    pub incoming_gain_linear: f64,
    pub headroom_db: f64,
    pub recipe: TransitionRecipe,

    // Diagnostics
    pub confidence: f64,
    pub reasons: Vec<String>,
    pub from_global_tempo_stability: Option<f64>,
    pub to_global_tempo_stability: Option<f64>,
    pub from_local_tempo_stability: Option<f64>,
    pub to_local_tempo_stability: Option<f64>,
    pub from_bpm_confidence: Option<f64>,
    pub to_bpm_confidence: Option<f64>,
    pub from_beat_grid_confidence: Option<f64>,
    pub to_beat_grid_confidence: Option<f64>,
    pub from_downbeat_confidence: Option<f64>,
    pub to_downbeat_confidence: Option<f64>,
    pub half_double_interpretation: String,
    pub failed_condition_detail: Option<String>,
    pub rejected_strategies: Vec<String>,
    pub planning_time_us: u64,

    // Cache invalidation metadata
    pub account_epoch: u64,
    pub queue_generation: u64,
    pub settings_fingerprint: u64,
}
