use serde::{Deserialize, Serialize};

use crate::audio_analyzer::AudioAnalysisV2;
use crate::transition_planner::{AutoMixSettingsInput, TransitionStrategy};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
pub struct CompatibilityWeights {
    pub tempo_beat_grid: f64,
    pub harmonic: f64,
    pub energy: f64,
    pub entry_exit: f64,
    pub structure_vocal: f64,
}

impl Default for CompatibilityWeights {
    fn default() -> Self {
        Self {
            tempo_beat_grid: 0.35,
            harmonic: 0.25,
            energy: 0.20,
            entry_exit: 0.15,
            structure_vocal: 0.05,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
pub struct MixCandidateInput {
    pub track_id: String,
    pub artist: String,
    pub original_index: u32,
    pub analysis: Option<AudioAnalysisV2>,
    pub duration_sec: f64,
    pub is_manual_pinned: bool,
    pub deferred_count: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
pub struct MixCompatibilityScore {
    pub track_id: String,
    pub total_score: f64,
    pub confidence: f64,
    pub tempo_score: f64,
    pub harmonic_score: f64,
    pub energy_score: f64,
    pub entry_exit_score: f64,
    pub structure_vocal_score: f64,
    pub predicted_strategy: TransitionStrategy,
    pub half_double_matched: bool,
    pub has_analysis: bool,
    pub selection_reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
pub struct SmartQueueRequest {
    pub current_track_id: String,
    pub current_artist: String,
    pub current_analysis: Option<AudioAnalysisV2>,
    pub current_duration_sec: f64,
    pub candidates: Vec<MixCandidateInput>,
    pub recent_artists: Vec<String>,
    pub recent_track_ids: Vec<String>,
    pub settings: AutoMixSettingsInput,
    pub weights: Option<CompatibilityWeights>,
    pub window_size: u32,
    pub lookahead_depth: u32,
    pub account_epoch: u64,
    pub queue_generation: u64,
    pub is_protected_context: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
pub struct SmartQueueDecision {
    pub selected_track_id: Option<String>,
    pub selected_original_index: u32,
    pub reordered_track_ids: Vec<String>,
    pub candidate_count: u32,
    pub analyzed_candidate_count: u32,
    pub selected_score: Option<MixCompatibilityScore>,
    pub original_next_score: Option<MixCompatibilityScore>,
    pub selection_reason: String,
    pub fallback_reason: Option<String>,
    pub planning_time_us: u64,
    pub account_epoch: u64,
    pub queue_generation: u64,
}
