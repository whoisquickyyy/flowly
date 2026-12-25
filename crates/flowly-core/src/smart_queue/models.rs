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
    pub compatible_candidate_count: u32,
    pub selected_score: Option<MixCompatibilityScore>,
    pub original_next_score: Option<MixCompatibilityScore>,
    pub selection_reason: String,
    pub fallback_reason: Option<String>,
    pub planning_time_us: u64,
    pub account_epoch: u64,
    pub queue_generation: u64,
    pub near_tie_count: u32,
    pub near_tie_selected: bool,
    pub selected_history_penalty: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct RecentPlayEntry {
    pub track_id: String,
    pub artist: String,
    pub played_at_epoch_sec: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct AccountRecentHistory {
    pub account_key: String,
    pub entries: Vec<RecentPlayEntry>,
}

impl AccountRecentHistory {
    pub fn new(account_key: impl Into<String>) -> Self {
        Self {
            account_key: account_key.into(),
            entries: Vec::new(),
        }
    }

    pub fn record_play(
        &mut self,
        track_id: &str,
        artist: &str,
        played_at_epoch_sec: u64,
        max_entries: usize,
    ) {
        if track_id.trim().is_empty() {
            return;
        }
        self.entries.retain(|e| e.track_id != track_id);
        self.entries.insert(
            0,
            RecentPlayEntry {
                track_id: track_id.to_string(),
                artist: artist.to_string(),
                played_at_epoch_sec,
            },
        );
        if max_entries > 0 && self.entries.len() > max_entries {
            self.entries.truncate(max_entries);
        }
    }

    pub fn recent_track_ids(&self, limit: usize) -> Vec<String> {
        self.entries
            .iter()
            .take(limit)
            .map(|e| e.track_id.clone())
            .collect()
    }

    pub fn recent_artists(&self, limit: usize) -> Vec<String> {
        self.entries
            .iter()
            .take(limit)
            .filter(|e| !e.artist.trim().is_empty())
            .map(|e| e.artist.clone())
            .collect()
    }
}
