use crate::audio_analyzer::{AnalysisReliability, AudioAnalysisV2};
use crate::transition_planner::planner::build_transition_plan;
use crate::transition_planner::{
    AutoMixSettingsInput, KeyCompatibilityLevel, TransitionPlanRequest, TransitionStrategy,
};

use super::models::{CompatibilityWeights, MixCandidateInput, MixCompatibilityScore};

pub fn score_candidate_pair(
    from_track_id: &str,
    from_artist: &str,
    from_analysis: Option<&AudioAnalysisV2>,
    from_duration_sec: f64,
    cand: &MixCandidateInput,
    recent_artists: &[String],
    settings: &AutoMixSettingsInput,
    weights: &CompatibilityWeights,
    account_epoch: u64,
    queue_generation: u64,
) -> MixCompatibilityScore {
    let plan_req = TransitionPlanRequest {
        from_track_id: from_track_id.to_string(),
        to_track_id: cand.track_id.clone(),
        from_analysis: from_analysis.cloned(),
        to_analysis: cand.analysis.clone(),
        from_duration_sec,
        from_position_sec: (from_duration_sec * 0.5).max(0.0),
        to_duration_sec: cand.duration_sec,
        settings: settings.clone(),
        manual_override: None,
        account_epoch,
        queue_generation,
    };
    let plan = build_transition_plan(&plan_req);

    let to_a = cand.analysis.as_ref();
    let has_both_analyses = from_analysis.is_some() && to_a.is_some();

    // 1. Tempo & Beat Grid (35%)
    let (tempo_score, tempo_conf) = match (from_analysis, to_a) {
        (Some(fa), Some(ta))
            if fa.bpm_reliability != AnalysisReliability::Unavailable
                && ta.bpm_reliability != AnalysisReliability::Unavailable =>
        {
            let ratio_delta = (plan.target_tempo_ratio - 1.0).abs();
            let raw_bpm_delta = match (plan.from_bpm, plan.to_bpm) {
                (Some(fb), Some(tb)) if fb > 30.0 && tb > 30.0 => {
                    let d1 = (fb / tb - 1.0).abs();
                    let d2 = (fb / (tb * 2.0) - 1.0).abs();
                    let d3 = (fb / (tb * 0.5) - 1.0).abs();
                    d1.min(d2).min(d3)
                }
                _ => 1.0,
            };
            let max_shift = settings.max_tempo_shift_ratio.clamp(0.02, 0.12);
            let mut s = if raw_bpm_delta <= max_shift {
                // Slightly prefer natural small difference (0.5–4%) over monotonous 0.0% clone
                95.0 - (ratio_delta / max_shift) * 20.0
            } else if raw_bpm_delta <= max_shift * 1.8 {
                45.0 - ((raw_bpm_delta - max_shift) / max_shift) * 20.0
            } else {
                18.0
            };
            let from_eff_stab = if fa.tail_tempo_stability > 0.0 {
                fa.tail_tempo_stability.max(fa.tempo_stability)
            } else {
                fa.tempo_stability
            };
            let to_eff_stab = if ta.head_tempo_stability > 0.0 {
                ta.head_tempo_stability.max(ta.tempo_stability)
            } else {
                ta.tempo_stability
            };
            if from_eff_stab < 0.65 || to_eff_stab < 0.65 {
                s *= 0.60;
            }
            if fa.beat_grid_reliability == AnalysisReliability::Unavailable
                || ta.beat_grid_reliability == AnalysisReliability::Unavailable
                || fa.beat_grid_confidence < 0.35
                || ta.beat_grid_confidence < 0.35
            {
                s *= 0.70;
            }
            let conf = fa.bpm_confidence.min(ta.bpm_confidence);
            (s.clamp(0.0, 100.0), conf)
        }
        _ => (50.0, 0.25), // Missing analysis -> neutral prior, lower confidence
    };

    // 2. Harmonic Compatibility (25%)
    let (harmonic_score, key_conf) = match plan.key_compatibility {
        KeyCompatibilityLevel::HarmonicMatch => (95.0, 0.90),
        KeyCompatibilityLevel::EnergyBoost => (85.0, 0.85),
        KeyCompatibilityLevel::Compatible => (72.0, 0.75),
        KeyCompatibilityLevel::Clash => (24.0, 0.80),
        KeyCompatibilityLevel::Unknown => (52.0, 0.25),
    };

    // 3. Energy Compatibility (20%)
    let (energy_score, energy_conf) = match plan.energy_delta {
        Some(delta) => {
            let abs_d = delta.abs();
            let s = if abs_d <= 0.15 {
                94.0
            } else if abs_d <= 0.28 {
                78.0
            } else if abs_d <= 0.42 {
                58.0
            } else {
                38.0
            };
            (s, 0.85)
        }
        None => (55.0, 0.25),
    };

    // 4. Entry / Exit Compatibility (15%)
    let entry_exit_score = match (from_analysis, to_a) {
        (Some(fa), Some(ta)) => {
            let mut s: f64 = 55.0;
            if fa.cue_reliability != AnalysisReliability::Unavailable {
                s += 15.0;
            }
            if ta.cue_reliability != AnalysisReliability::Unavailable {
                s += 15.0;
            }
            if plan.skipped_outro_sec >= 4.0 || plan.skipped_intro_sec >= 2.0 {
                s += 10.0;
            }
            if matches!(
                plan.strategy,
                TransitionStrategy::PhraseMix | TransitionStrategy::BeatBlend | TransitionStrategy::BassSwap
            ) {
                s += 5.0;
            }
            s.clamp(0.0, 100.0)
        }
        _ => 50.0,
    };

    // 5. Structure & Vocal Proxy (5%)
    let structure_vocal_score = match (from_analysis, to_a) {
        (Some(fa), Some(ta)) => {
            let vocal_clash = fa.tail_vocal + ta.head_vocal;
            if vocal_clash < 0.55 {
                92.0
            } else if vocal_clash < 0.90 {
                68.0
            } else {
                35.0
            }
        }
        _ => 50.0,
    };

    let w_sum = (weights.tempo_beat_grid
        + weights.harmonic
        + weights.energy
        + weights.entry_exit
        + weights.structure_vocal)
        .max(1e-6);

    let mut total_score = (tempo_score * weights.tempo_beat_grid
        + harmonic_score * weights.harmonic
        + energy_score * weights.energy
        + entry_exit_score * weights.entry_exit
        + structure_vocal_score * weights.structure_vocal)
        / w_sum;

    // Strategy tiering (Tempo-First): genuinely mixable beatmatched transitions
    // outrank EnergyMatch / SmoothFade when compatible analyzed candidates exist.
    match plan.strategy {
        TransitionStrategy::PhraseMix => total_score += 8.0,
        TransitionStrategy::BeatBlend => total_score += 6.0,
        TransitionStrategy::BassSwap => total_score += 4.0,
        TransitionStrategy::EnergyMatch => total_score -= 12.0,
        TransitionStrategy::SmoothFade => total_score -= 16.0,
        _ => {}
    }

    // Dynamic decaying artist diversity penalty (index 0 = most recent)
    let cand_artist_norm = cand.artist.trim().to_lowercase();
    if !cand_artist_norm.is_empty() {
        let same_as_current = cand_artist_norm == from_artist.trim().to_lowercase();
        let mut artist_penalty = if same_as_current { 8.0 } else { 0.0 };
        for (pos, recent_art) in recent_artists.iter().take(12).enumerate() {
            if recent_art.trim().to_lowercase() == cand_artist_norm {
                artist_penalty += 9.0 * (-0.22 * (pos as f64)).exp();
            }
        }
        total_score -= artist_penalty.min(26.0);
    }

    let mut display_score = total_score.clamp(0.0, 100.0);
    // Starvation protection: prevent postponing any track indefinitely
    if cand.deferred_count >= 4 {
        display_score = (display_score + ((cand.deferred_count - 3) as f64 * 25.0)).min(150.0);
    }

    let confidence = ((tempo_conf * 0.45 + key_conf * 0.30 + energy_conf * 0.25)
        * if has_both_analyses { 1.0 } else { 0.45 })
    .clamp(0.0, 1.0);

    let reason = if cand.deferred_count >= 4 {
        "Anti-starvation priority boost".to_string()
    } else if !has_both_analyses {
        "Partial/missing analysis prior".to_string()
    } else {
        format!(
            "{:?} • tempo={:.0} key={:.0} energy={:.0}",
            plan.strategy, tempo_score, harmonic_score, energy_score
        )
    };

    MixCompatibilityScore {
        track_id: cand.track_id.clone(),
        total_score: (display_score.min(100.0) * 10.0).round() / 10.0,
        confidence: (confidence * 100.0).round() / 100.0,
        tempo_score: (tempo_score * 10.0).round() / 10.0,
        harmonic_score: (harmonic_score * 10.0).round() / 10.0,
        energy_score: (energy_score * 10.0).round() / 10.0,
        entry_exit_score: (entry_exit_score * 10.0).round() / 10.0,
        structure_vocal_score: (structure_vocal_score * 10.0).round() / 10.0,
        predicted_strategy: plan.strategy,
        half_double_matched: plan.half_double_matched,
        has_analysis: cand.analysis.is_some(),
        selection_reason: reason,
    }
}

/// Dynamic decaying penalty for recently played tracks (`recent_track_ids[0]` = most recent).
#[inline]
pub fn decaying_track_repeat_penalty(track_id: &str, recent_track_ids: &[String]) -> f64 {
    if let Some(pos) = recent_track_ids.iter().position(|r| r == track_id) {
        (42.0 * (-0.08 * (pos as f64)).exp()).max(10.0)
    } else {
        0.0
    }
}
