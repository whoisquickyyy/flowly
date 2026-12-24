use std::collections::HashSet;

use crate::audio_analyzer::AudioAnalysisV2;
use crate::transition_planner::planner::build_transition_plan;
use crate::transition_planner::{
    AutoMixSettingsInput, ManualTransitionInput, TransitionPlanRequest, TransitionStrategy,
};

use super::compatibility::score_candidate_pair;
use super::models::{CompatibilityWeights, MixCandidateInput};

#[derive(Debug, Clone, uniffi::Record)]
pub struct PlaylistMixCandidateInput {
    pub entry_id: String,
    pub track_id: String,
    pub artist: String,
    pub duration_sec: f64,
    pub original_index: u32,
    pub analysis: Option<AudioAnalysisV2>,
    pub has_manual_transition: bool,
    pub is_pinned_with_prev: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct PlaylistMixTransitionSummary {
    pub from_entry_id: String,
    pub to_entry_id: String,
    pub from_track_id: String,
    pub to_track_id: String,
    pub strategy: TransitionStrategy,
    pub duration_sec: f64,
    pub compatibility_score: f64,
    pub from_bpm: Option<f64>,
    pub to_bpm: Option<f64>,
    pub from_camelot: Option<String>,
    pub to_camelot: Option<String>,
    pub fallback_reason: Option<String>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct PlaylistMixResult {
    pub reordered_entry_ids: Vec<String>,
    pub transitions: Vec<PlaylistMixTransitionSummary>,
    pub analyzed_count: u32,
    pub total_count: u32,
    pub compatible_pairs_count: u32,
    pub musical_transition_ratio: f64,
}

fn is_musical_strategy(s: TransitionStrategy) -> bool {
    matches!(
        s,
        TransitionStrategy::PhraseMix
            | TransitionStrategy::BeatBlend
            | TransitionStrategy::BassSwap
            | TransitionStrategy::Manual
    )
}

/// Optimizes the full playlist order for musical compatibility while preserving
/// pinned pairs, manual transitions, and intentional duplicate track IDs via `entry_id`.
pub fn plan_playlist_mix(
    tracks: &[PlaylistMixCandidateInput],
    settings: &AutoMixSettingsInput,
) -> PlaylistMixResult {
    let total = tracks.len();
    if total <= 1 {
        return PlaylistMixResult {
            reordered_entry_ids: tracks.iter().map(|t| t.entry_id.clone()).collect(),
            transitions: Vec::new(),
            analyzed_count: tracks.iter().filter(|t| t.analysis.is_some()).count() as u32,
            total_count: total as u32,
            compatible_pairs_count: 0,
            musical_transition_ratio: 0.0,
        };
    }

    let analyzed_count = tracks.iter().filter(|t| t.analysis.is_some()).count() as u32;
    let weights = CompatibilityWeights::default();

    // Group tracks into atomic chains when `is_pinned_with_prev` is set so pinned pairs stay adjacent
    let mut chains: Vec<Vec<usize>> = Vec::new();
    for (idx, t) in tracks.iter().enumerate() {
        if t.is_pinned_with_prev && !chains.is_empty() {
            chains.last_mut().unwrap().push(idx);
        } else {
            chains.push(vec![idx]);
        }
    }

    let mut used_chains = vec![false; chains.len()];
    let mut ordered_indices: Vec<usize> = Vec::with_capacity(total);

    // Start with the first chain (preserving playlist opener)
    used_chains[0] = true;
    ordered_indices.extend_from_slice(&chains[0]);

    let mut recent_artists: Vec<String> = Vec::new();
    for &i in &chains[0] {
        recent_artists.push(tracks[i].artist.clone());
    }

    while ordered_indices.len() < total {
        let cur_idx = *ordered_indices.last().unwrap();
        let cur = &tracks[cur_idx];

        let mut best_chain: Option<usize> = None;
        let mut best_score = f64::NEG_INFINITY;

        for (c_idx, chain) in chains.iter().enumerate() {
            if used_chains[c_idx] {
                continue;
            }
            let head = &tracks[chain[0]];
            let cand_input = MixCandidateInput {
                track_id: head.track_id.clone(),
                artist: head.artist.clone(),
                original_index: head.original_index,
                analysis: head.analysis.clone(),
                duration_sec: head.analysis.as_ref().map(|a| a.duration_sec).unwrap_or(head.duration_sec),
                is_manual_pinned: head.has_manual_transition,
                deferred_count: 0,
            };
            let s = score_candidate_pair(
                &cur.track_id,
                &cur.artist,
                cur.analysis.as_ref(),
                cur.analysis.as_ref().map(|a| a.duration_sec).unwrap_or(cur.duration_sec),
                &cand_input,
                &recent_artists,
                settings,
                &weights,
                1,
                1,
            );
            let mut rank = s.total_score;
            if head.analysis.is_none() && cur.analysis.is_some() {
                rank -= 14.0;
            }
            if rank > best_score {
                best_score = rank;
                best_chain = Some(c_idx);
            }
        }

        if let Some(chosen) = best_chain {
            used_chains[chosen] = true;
            for &i in &chains[chosen] {
                ordered_indices.push(i);
                recent_artists.push(tracks[i].artist.clone());
                if recent_artists.len() > 4 {
                    recent_artists.remove(0);
                }
            }
        } else {
            break;
        }
    }

    // Build transition summaries for every adjacent pair
    let mut transitions = Vec::with_capacity(ordered_indices.len().saturating_sub(1));
    let mut compatible_pairs = 0u32;

    for pair in ordered_indices.windows(2) {
        let out_t = &tracks[pair[0]];
        let in_t = &tracks[pair[1]];
        let out_dur = out_t.analysis.as_ref().map(|a| a.duration_sec).unwrap_or(out_t.duration_sec);
        let in_dur = in_t.analysis.as_ref().map(|a| a.duration_sec).unwrap_or(in_t.duration_sec);
        let manual = if in_t.has_manual_transition {
            Some(ManualTransitionInput {
                bars: 8,
                out_shift_sec: 0.0,
                in_shift_sec: 0.0,
                volume_curve: crate::transition_planner::TransitionVolumeProfile::Smooth,
                eq_mode: crate::transition_planner::TransitionEqPlanMode::CenterBassSwap,
                filter_mode: crate::transition_planner::TransitionFilterMode::None,
                fx_style: None,
                bpm_sync_enabled: true,
            })
        } else {
            None
        };
        let plan = build_transition_plan(&TransitionPlanRequest {
            from_track_id: out_t.track_id.clone(),
            to_track_id: in_t.track_id.clone(),
            from_analysis: out_t.analysis.clone(),
            to_analysis: in_t.analysis.clone(),
            from_duration_sec: out_dur,
            from_position_sec: (out_dur - 20.0).max(0.0),
            to_duration_sec: in_dur,
            settings: settings.clone(),
            manual_override: manual,
            account_epoch: 1,
            queue_generation: 1,
        });
        let cand_input = MixCandidateInput {
            track_id: in_t.track_id.clone(),
            artist: in_t.artist.clone(),
            original_index: in_t.original_index,
            analysis: in_t.analysis.clone(),
            duration_sec: in_dur,
            is_manual_pinned: in_t.has_manual_transition,
            deferred_count: 0,
        };
        let score = score_candidate_pair(
            &out_t.track_id,
            &out_t.artist,
            out_t.analysis.as_ref(),
            out_dur,
            &cand_input,
            &[],
            settings,
            &weights,
            1,
            1,
        );
        if is_musical_strategy(plan.strategy) {
            compatible_pairs += 1;
        }
        transitions.push(PlaylistMixTransitionSummary {
            from_entry_id: out_t.entry_id.clone(),
            to_entry_id: in_t.entry_id.clone(),
            from_track_id: out_t.track_id.clone(),
            to_track_id: in_t.track_id.clone(),
            strategy: plan.strategy,
            duration_sec: plan.duration_sec,
            compatibility_score: score.total_score,
            from_bpm: out_t.analysis.as_ref().and_then(|a| a.bpm),
            to_bpm: in_t.analysis.as_ref().and_then(|a| a.bpm),
            from_camelot: out_t.analysis.as_ref().and_then(|a| a.camelot_key.clone()),
            to_camelot: in_t.analysis.as_ref().and_then(|a| a.camelot_key.clone()),
            fallback_reason: plan.fallback_reason,
        });
    }

    let ratio = if transitions.is_empty() {
        0.0
    } else {
        (compatible_pairs as f64 / transitions.len() as f64 * 100.0).round() / 100.0
    };

    let reordered_entry_ids: Vec<String> = ordered_indices
        .into_iter()
        .map(|i| tracks[i].entry_id.clone())
        .collect();

    // Sanity guarantee: never lose or duplicate entry_ids
    debug_assert_eq!(reordered_entry_ids.len(), total);
    debug_assert_eq!(reordered_entry_ids.iter().collect::<HashSet<_>>().len(), total);

    PlaylistMixResult {
        reordered_entry_ids,
        transitions,
        analyzed_count,
        total_count: total as u32,
        compatible_pairs_count: compatible_pairs,
        musical_transition_ratio: ratio,
    }
}
