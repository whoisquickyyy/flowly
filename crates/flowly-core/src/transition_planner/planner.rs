use std::time::Instant;

use crate::audio_analyzer::{AnalysisReliability, AudioAnalysisV2};

use super::models::{
    AutoMixSettingsInput, AutoMixTimelineMode, KeyCompatibilityLevel, TransitionEqPlanMode,
    TransitionFilterMode, TransitionFxStyle, TransitionLoopMode, TransitionPlan,
    TransitionPlanRequest, TransitionRecipe, TransitionStrategy, TransitionTimeStretchMode,
    TransitionVolumeProfile, TRANSITION_PLANNER_VERSION, TRANSITION_PLAN_SCHEMA_VERSION,
};

fn sanitize_finite(v: f64, fallback: f64) -> f64 {
    if v.is_finite() {
        v
    } else {
        fallback
    }
}

pub fn compute_settings_fingerprint(s: &AutoMixSettingsInput) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    let mut mix = |bytes: &[u8]| {
        for &b in bytes {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
    };
    mix(&[
        s.enabled as u8,
        s.smart_automix_enabled as u8,
        s.preserve_pitch_tempo_sync as u8,
        s.timeline_mode as u8,
    ]);
    mix(&sanitize_finite(s.preferred_crossfade_sec, 4.0).to_bits().to_le_bytes());
    mix(&sanitize_finite(s.target_lufs, -14.0).to_bits().to_le_bytes());
    mix(&sanitize_finite(s.max_tempo_shift_ratio, 0.06).to_bits().to_le_bytes());
    h
}

pub fn evaluate_camelot_compatibility(
    from_cam: Option<&str>,
    to_cam: Option<&str>,
) -> KeyCompatibilityLevel {
    let (Some(a), Some(b)) = (from_cam, to_cam) else {
        return KeyCompatibilityLevel::Unknown;
    };
    let Some((num_a, let_a)) = parse_camelot(a) else {
        return KeyCompatibilityLevel::Unknown;
    };
    let Some((num_b, let_b)) = parse_camelot(b) else {
        return KeyCompatibilityLevel::Unknown;
    };

    if num_a == num_b && let_a == let_b {
        return KeyCompatibilityLevel::HarmonicMatch;
    }
    if num_a == num_b && let_a != let_b {
        // Relative major/minor
        return KeyCompatibilityLevel::HarmonicMatch;
    }
    let dist = ((num_a as i32 - num_b as i32).rem_euclid(12)).min((num_b as i32 - num_a as i32).rem_euclid(12));
    if let_a == let_b && dist == 1 {
        return KeyCompatibilityLevel::HarmonicMatch;
    }
    if let_a == let_b && (dist == 2 || dist == 5) {
        return KeyCompatibilityLevel::EnergyBoost;
    }
    if dist <= 2 {
        return KeyCompatibilityLevel::Compatible;
    }
    KeyCompatibilityLevel::Clash
}

fn parse_camelot(s: &str) -> Option<(u8, char)> {
    let trimmed = s.trim();
    if trimmed.len() < 2 {
        return None;
    }
    let (num_str, ch_str) = trimmed.split_at(trimmed.len() - 1);
    let num: u8 = num_str.parse().ok()?;
    let ch = ch_str.chars().next()?.to_ascii_uppercase();
    if (1..=12).contains(&num) && (ch == 'A' || ch == 'B') {
        Some((num, ch))
    } else {
        None
    }
}

pub fn compute_canonical_normalization_gain(
    integrated_lufs: f64,
    true_peak_linear: Option<f64>,
    target_lufs: f64,
    overlap_headroom_db: f64,
) -> (f64, f64, f64) {
    if !integrated_lufs.is_finite() || integrated_lufs <= -70.0 {
        return (0.0, 1.0, overlap_headroom_db);
    }
    let target = if target_lufs.is_finite() {
        target_lufs.clamp(-24.0, -6.0)
    } else {
        -14.0
    };
    let mut gain_db = (target - integrated_lufs).clamp(-15.0, 6.0);
    let mut headroom = overlap_headroom_db.max(0.0);
    if let Some(tp_lin) = true_peak_linear {
        if tp_lin.is_finite() && tp_lin > 1e-6 {
            let peak_db = 20.0 * tp_lin.log10();
            let max_safe_gain_db = (-1.0 - headroom) - peak_db;
            if gain_db > max_safe_gain_db {
                gain_db = max_safe_gain_db.clamp(-15.0, 6.0);
                headroom = (-1.0 - (peak_db + gain_db)).max(0.5);
            }
        }
    }
    let linear = 10.0f64.powf(gain_db / 20.0).clamp(0.18, 2.0);
    (
        (gain_db * 100.0).round() / 100.0,
        (linear * 1000.0).round() / 1000.0,
        (headroom * 100.0).round() / 100.0,
    )
}

fn compute_loudness_gain_linear(
    analysis: Option<&AudioAnalysisV2>,
    target_lufs: f64,
    overlap_headroom_db: f64,
) -> (f64, f64) {
    let Some(a) = analysis else {
        return (1.0, overlap_headroom_db);
    };
    if a.loudness_reliability == AnalysisReliability::Unavailable {
        return (1.0, overlap_headroom_db);
    }
    let Some(lufs) = a.integrated_lufs else {
        return (1.0, overlap_headroom_db);
    };
    let tp_lin = a
        .sample_peak_db
        .filter(|p| p.is_finite())
        .map(|p_db| 10.0f64.powf(p_db / 20.0));
    let (_db, linear, headroom) =
        compute_canonical_normalization_gain(lufs, tp_lin, target_lufs, overlap_headroom_db);
    (linear, headroom)
}

fn snap_to_beat_or_downbeat(target_sec: f64, analysis: Option<&AudioAnalysisV2>, max_dist: f64) -> f64 {
    let Some(a) = analysis else { return target_sec };
    if a.beat_grid_reliability == AnalysisReliability::Unavailable {
        return target_sec;
    }
    let candidates = if !a.downbeats_sec.is_empty() {
        &a.downbeats_sec
    } else {
        &a.beat_grid_sec
    };
    let mut best = target_sec;
    let mut best_d = max_dist;
    for &b in candidates {
        let d = (b - target_sec).abs();
        if d < best_d {
            best_d = d;
            best = b;
        }
    }
    best
}

fn best_tempo_match(
    from_bpm: f64,
    to_bpm: f64,
    max_shift_ratio: f64,
) -> Option<(f64, bool)> {
    if !from_bpm.is_finite() || !to_bpm.is_finite() || from_bpm <= 30.0 || to_bpm <= 30.0 {
        return None;
    }
    let candidates = [
        (to_bpm, false),
        (to_bpm * 2.0, true),
        (to_bpm * 0.5, true),
    ];
    let mut best_ratio = 1.0f64;
    let mut best_delta = f64::INFINITY;
    let mut matched_hd = false;

    for (cand_bpm, is_hd) in candidates {
        let ratio = from_bpm / cand_bpm;
        let delta = (ratio - 1.0).abs();
        if delta < best_delta {
            best_delta = delta;
            best_ratio = ratio;
            matched_hd = is_hd;
        }
    }

    if best_delta <= max_shift_ratio {
        Some(((best_ratio * 10000.0).round() / 10000.0, matched_hd))
    } else {
        None
    }
}

fn select_musical_exit_end(
    from_a: Option<&AudioAnalysisV2>,
    from_pos: f64,
    from_dur: f64,
    duration_sec: f64,
) -> f64 {
    let min_end = (from_pos + duration_sec + 0.5).min(from_dur);
    let Some(fa) = from_a else { return from_dur };
    if from_dur < 35.0 || min_end >= from_dur - 1.5 {
        return from_dur;
    }

    let mut candidates: Vec<(f64, f64)> = vec![(from_dur, 0.2)]; // (end_sec, score)

    // Candidate from tail_cue_sec (energy drop / outro)
    let tail_end = (fa.tail_cue_sec + duration_sec * 0.65).clamp(min_end, from_dur);
    let tail_skip = (from_dur - tail_end).clamp(0.0, 32.0);
    if tail_skip >= 4.0 && fa.tail_vocal < 0.45 {
        let mut s = 0.55 + (tail_skip / 30.0).min(0.35);
        if fa.tail_vocal < 0.25 {
            s += 0.20;
        }
        candidates.push((tail_end, s));
    }

    // Candidates from phrase segments in the last 32 seconds
    for seg in &fa.phrases {
        let dist_from_end = from_dur - seg.start_sec;
        if (10.0..=32.0).contains(&dist_from_end) && seg.start_sec + duration_sec >= min_end {
            let cand_end = (seg.start_sec + duration_sec).clamp(min_end, from_dur);
            if seg.label == "outro"
                || seg.label == "bridge"
                || seg.label == "instrumental_pause"
                || seg.energy < 0.52
            {
                let mut s = 0.70 + (1.0 - seg.energy as f64) * 0.4;
                if fa.tail_vocal < 0.30 {
                    s += 0.15;
                }
                candidates.push((cand_end, s));
            } else if seg.energy >= 0.72 {
                // Penalize cutting high-energy chorus
                candidates.push((cand_end, -0.5));
            }
        }
    }

    let best_end = candidates
        .into_iter()
        .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
        .map(|c| c.0)
        .unwrap_or(from_dur);

    snap_to_beat_or_downbeat(best_end, Some(fa), 0.75).clamp(min_end, from_dur)
}

fn select_musical_entry_start(
    to_a: Option<&AudioAnalysisV2>,
    to_dur: f64,
    duration_sec: f64,
) -> f64 {
    let Some(ta) = to_a else { return 0.0 };
    let max_in = ((to_dur - duration_sec - 2.0).max(0.0)).min((to_dur * 0.24).min(24.0));
    if max_in < 1.0 {
        return 0.0;
    }

    let mut candidates: Vec<(f64, f64)> = vec![(0.0, 0.25)];

    let head_cue = ta.head_cue_sec.clamp(0.0, max_in);
    if head_cue >= 0.5 && ta.head_vocal < 0.40 {
        candidates.push((head_cue, 0.65));
    }

    // Check if incoming track has a quiet intro phrase we can smoothly enter near its end
    if let Some(first) = ta.phrases.first() {
        if first.label == "intro" && first.energy < 0.48 && ta.head_vocal < 0.30 {
            let entry = first.end_sec.clamp(0.0, max_in);
            if entry >= 4.0 {
                candidates.push((entry, 0.85));
            }
        }
    }

    // Check for an early drop within strict skip limit (<= 28s, never cutting huge portions)
    for seg in &ta.phrases {
        if seg.label == "drop"
            && seg.start_sec >= 4.0
            && seg.start_sec <= max_in.min(28.0)
            && seg.energy >= 0.72
        {
            candidates.push((seg.start_sec, 0.88));
            break;
        }
    }

    let best_in = candidates
        .into_iter()
        .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
        .map(|c| c.0)
        .unwrap_or(0.0);

    snap_to_beat_or_downbeat(best_in, Some(ta), 0.75).clamp(0.0, max_in)
}

fn adaptive_min_listen_sec(from_a: Option<&AudioAnalysisV2>, from_dur: f64) -> f64 {
    let base = (from_dur * 0.28).clamp(18.0, 42.0);
    if let Some(fa) = from_a {
        if fa.phrases.len() >= 2 {
            let first_main_end = fa.phrases[1].end_sec;
            return first_main_end.max(base).clamp(18.0, 45.0);
        }
    }
    base
}

#[allow(clippy::too_many_arguments)]
fn select_transition_candidate_pair(
    from_a: Option<&AudioAnalysisV2>,
    to_a: Option<&AudioAnalysisV2>,
    from_pos: f64,
    from_dur: f64,
    to_dur: f64,
    duration_sec: f64,
    key_compat: KeyCompatibilityLevel,
    mode: AutoMixTimelineMode,
) -> (f64, f64, Option<String>, Vec<f64>) {
    match mode {
        AutoMixTimelineMode::Classic => {
            let min_end = (from_pos + duration_sec + 0.5).min(from_dur);
            let out_end = select_musical_exit_end(from_a, from_pos, from_dur, duration_sec)
                .max((from_dur - 18.0).max(min_end));
            let in_start = select_musical_entry_start(to_a, to_dur, duration_sec).min(10.0);
            (in_start, out_end, None, vec![0.0])
        }
        AutoMixTimelineMode::Intelligent => {
            let in_start = select_musical_entry_start(to_a, to_dur, duration_sec);
            let out_end = select_musical_exit_end(from_a, from_pos, from_dur, duration_sec);
            (in_start, out_end, None, vec![0.0])
        }
        AutoMixTimelineMode::DjMix => {
            let (Some(fa), Some(ta)) = (from_a, to_a) else {
                return (0.0, from_dur, None, vec![0.0]);
            };
            if fa.beat_grid_reliability == AnalysisReliability::Unavailable
                || ta.beat_grid_reliability == AnalysisReliability::Unavailable
                || fa.phrases.len() < 3
                || ta.phrases.len() < 3
                || from_dur < 48.0
                || to_dur < 48.0
            {
                let in_start = select_musical_entry_start(to_a, to_dur, duration_sec);
                let out_end = select_musical_exit_end(from_a, from_pos, from_dur, duration_sec);
                return (in_start, out_end, None, vec![0.0]);
            }

            let min_listen = adaptive_min_listen_sec(from_a, from_dur);
            let min_listen_end = (from_pos + duration_sec + 0.5).max(min_listen + duration_sec).min(from_dur);
            let max_in_start = (to_dur * 0.65).min(to_dur - duration_sec - 18.0).max(0.0);

            let mut ranked: Vec<(f64, f64, f64, &'static str)> = Vec::new();
            for fp in &fa.phrases {
                let out_end = fp.end_sec;
                if out_end < min_listen_end || out_end > from_dur {
                    continue;
                }
                if fp.label == "intro" {
                    continue;
                }
                for tp in &ta.phrases {
                    let in_start = tp.start_sec;
                    if in_start > max_in_start {
                        continue;
                    }
                    let (arch, base_score) = match (fp.label.as_str(), tp.label.as_str()) {
                        ("buildup", "drop") => ("DropSwap", 0.94),
                        ("chorus", "drop") => ("DropSwap", 0.88),
                        ("chorus", "chorus") | ("drop", "chorus") | ("drop", "drop") => ("ChorusSwap", 0.90),
                        ("instrumental_pause", _) | ("bridge", "verse") | ("bridge", "chorus") => {
                            ("InstrumentalBridge", 0.84)
                        }
                        ("bridge", "drop") | ("verse", "chorus") => ("EnergyLift", 0.82),
                        ("chorus", "verse") | ("outro", "intro") => ("PhraseCut", 0.78),
                        ("verse", "verse") => ("MidTrackBlend", 0.80),
                        _ => ("MidTrackBlend", 0.65),
                    };

                    let mut score = base_score;
                    if fp.repetition_score >= 0.60 {
                        score += 0.16;
                    }
                    if in_start >= 12.0 && out_end <= from_dur - 18.0 {
                        score += 0.12;
                    }
                    score += ((fp.confidence + tp.confidence) * 0.5) as f64 * 0.15;
                    match key_compat {
                        KeyCompatibilityLevel::HarmonicMatch => score += 0.18,
                        KeyCompatibilityLevel::Compatible => score += 0.10,
                        KeyCompatibilityLevel::Clash => score -= 0.25,
                        _ => {}
                    }
                    let vocal_clash = fp.vocal_density >= 0.55 && tp.vocal_density >= 0.55;
                    let final_arch = if vocal_clash {
                        score -= 0.18;
                        "LoopBridge"
                    } else {
                        arch
                    };

                    ranked.push((in_start, out_end, score, final_arch));
                }
            }

            ranked.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
            if let Some(&(raw_in, raw_out, _, arch)) = ranked.first() {
                let snapped_in = snap_to_beat_or_downbeat(raw_in, Some(ta), 0.75).clamp(0.0, max_in_start);
                let snapped_out = snap_to_beat_or_downbeat(raw_out, Some(fa), 0.75).clamp(min_listen_end, from_dur);
                let mut alts: Vec<f64> = Vec::new();
                for &(alt_in, _, _, _) in ranked.iter().skip(1) {
                    let s_alt = snap_to_beat_or_downbeat(alt_in, Some(ta), 0.75).clamp(0.0, max_in_start);
                    if (s_alt - snapped_in).abs() >= 2.0
                        && alts.iter().all(|&x| (x - s_alt).abs() >= 2.0)
                    {
                        alts.push((s_alt * 1000.0).round() / 1000.0);
                        if alts.len() >= 2 {
                            break;
                        }
                    }
                }
                if !alts.contains(&0.0) {
                    alts.push(0.0);
                }
                (snapped_in, snapped_out, Some(arch.to_string()), alts)
            } else {
                let in_start = select_musical_entry_start(to_a, to_dur, duration_sec);
                let out_end = select_musical_exit_end(from_a, from_pos, from_dur, duration_sec);
                (in_start, out_end, None, vec![0.0])
            }
        }
    }
}

pub fn build_transition_plan(req: &TransitionPlanRequest) -> TransitionPlan {
    let start_ts = Instant::now();

    let from_dur = sanitize_finite(req.from_duration_sec, 0.0).max(0.0);
    let to_dur = sanitize_finite(req.to_duration_sec, 0.0).max(0.0);
    let from_pos = sanitize_finite(req.from_position_sec, 0.0).clamp(0.0, from_dur);
    let remaining_sec = (from_dur - from_pos).max(0.0);

    let max_shift = sanitize_finite(req.settings.max_tempo_shift_ratio, 0.06).clamp(0.01, 0.12);
    let target_lufs = sanitize_finite(req.settings.target_lufs, -14.0).clamp(-24.0, -6.0);
    let pref_fade = sanitize_finite(req.settings.preferred_crossfade_sec, 4.0).clamp(1.0, 16.0);

    let from_a = req.from_analysis.as_ref();
    let to_a = req.to_analysis.as_ref();

    let from_bpm = from_a.and_then(|a| {
        if a.bpm_reliability != AnalysisReliability::Unavailable {
            a.bpm.filter(|v| v.is_finite() && *v > 30.0)
        } else {
            None
        }
    });
    let to_bpm = to_a.and_then(|a| {
        if a.bpm_reliability != AnalysisReliability::Unavailable {
            a.bpm.filter(|v| v.is_finite() && *v > 30.0)
        } else {
            None
        }
    });

    let from_cam = from_a.and_then(|a| {
        if a.key_reliability != AnalysisReliability::Unavailable {
            a.camelot_key.clone()
        } else {
            None
        }
    });
    let to_cam = to_a.and_then(|a| {
        if a.key_reliability != AnalysisReliability::Unavailable {
            a.camelot_key.clone()
        } else {
            None
        }
    });
    let key_compat = evaluate_camelot_compatibility(from_cam.as_deref(), to_cam.as_deref());

    let energy_delta = match (from_a, to_a) {
        (Some(f), Some(t)) if f.average_energy.is_finite() && t.average_energy.is_finite() => {
            Some(((t.average_energy - f.average_energy) * 100.0).round() / 100.0)
        }
        _ => None,
    };

    let (out_gain, out_hr) = compute_loudness_gain_linear(from_a, target_lufs, 1.0);
    let (in_gain, in_hr) = compute_loudness_gain_linear(to_a, target_lufs, 1.0);
    let headroom_db = out_hr.max(in_hr);

    let mut reasons: Vec<String> = Vec::new();
    let mut fallback_reason: Option<String> = None;
    let mut failed_condition_detail: Option<String> = None;
    let mut rejected_strategies: Vec<String> = Vec::new();
    let fallback_strategy = TransitionStrategy::SmoothFade;

    let from_global_tempo_stability = from_a.map(|a| a.tempo_stability);
    let to_global_tempo_stability = to_a.map(|a| a.tempo_stability);
    let from_local_tempo_stability = from_a.map(|a| {
        if a.tail_tempo_stability > 0.0 {
            a.tail_tempo_stability.max(a.tempo_stability)
        } else {
            a.tempo_stability
        }
    });
    let to_local_tempo_stability = to_a.map(|a| {
        if a.head_tempo_stability > 0.0 {
            a.head_tempo_stability.max(a.tempo_stability)
        } else {
            a.tempo_stability
        }
    });
    let from_bpm_confidence = from_a.map(|a| a.bpm_confidence);
    let to_bpm_confidence = to_a.map(|a| a.bpm_confidence);
    let from_beat_grid_confidence = from_a.map(|a| a.beat_grid_confidence);
    let to_beat_grid_confidence = to_a.map(|a| a.beat_grid_confidence);
    let from_downbeat_confidence = from_a.map(|a| a.downbeat_confidence);
    let to_downbeat_confidence = to_a.map(|a| a.downbeat_confidence);

    let mut strategy = TransitionStrategy::SmoothFade;
    let mut duration_sec = pref_fade;
    let mut duration_bars: Option<u32> = None;
    let mut target_tempo_ratio = 1.0;
    let mut half_double_matched = false;
    let mut volume_profile = TransitionVolumeProfile::Smooth;
    let mut eq_mode = TransitionEqPlanMode::CenterBassSwap;
    let mut filter_mode = TransitionFilterMode::None;
    let mut fx_style = TransitionFxStyle::SmoothFade;
    let mut bass_swap_midpoint_ratio = 0.5;
    let mut confidence = 0.5;
    let mut in_start_source_sec = 0.0;
    let mut out_end_source_sec = from_dur;
    let mut alternative_in_cues_sec: Vec<f64> = vec![0.0];

    // 1. Manual override always takes highest priority
    if let Some(ref manual) = req.manual_override {
        strategy = TransitionStrategy::Manual;
        let ref_bpm = to_bpm.or(from_bpm).unwrap_or(120.0).clamp(60.0, 190.0);
        let raw_dur = (manual.bars.max(1) as f64 * 4.0 * (60.0 / ref_bpm)).clamp(1.5, 16.0);
        duration_sec = raw_dur.min(remaining_sec.max(0.0));
        duration_bars = Some(manual.bars.max(1));
        in_start_source_sec = sanitize_finite(manual.in_shift_sec, 0.0).clamp(0.0, (to_dur - 1.0).max(0.0));
        let out_shift = sanitize_finite(manual.out_shift_sec, 0.0).max(0.0);
        out_end_source_sec = (from_dur - out_shift).clamp(from_pos, from_dur);
        volume_profile = manual.volume_curve;
        eq_mode = manual.eq_mode;
        filter_mode = manual.filter_mode;
        if let Some(style) = manual.fx_style {
            fx_style = style;
        } else {
            fx_style = match filter_mode {
                TransitionFilterMode::LowPass => TransitionFxStyle::Muffle,
                TransitionFilterMode::HighPass => TransitionFxStyle::Rise,
                TransitionFilterMode::None => match eq_mode {
                    TransitionEqPlanMode::EarlyBassSwap => TransitionFxStyle::BassCut,
                    TransitionEqPlanMode::LateBassSwap => TransitionFxStyle::FilterCut,
                    TransitionEqPlanMode::CenterBassSwap => TransitionFxStyle::BassSwap,
                    TransitionEqPlanMode::None => TransitionFxStyle::SmoothFade,
                },
            };
        }
        bass_swap_midpoint_ratio = match eq_mode {
            TransitionEqPlanMode::EarlyBassSwap => 0.35,
            TransitionEqPlanMode::LateBassSwap => 0.65,
            TransitionEqPlanMode::CenterBassSwap => 0.50,
            TransitionEqPlanMode::None => 0.50,
        };
        if manual.bpm_sync_enabled {
            if let (Some(fb), Some(tb)) = (from_bpm, to_bpm) {
                if let Some((ratio, hd)) = best_tempo_match(fb, tb, max_shift.max(0.08)) {
                    target_tempo_ratio = ratio;
                    half_double_matched = hd;
                }
            }
        }
        confidence = 1.0;
        reasons.push("Manual user transition rule applied".to_string());
    } else if !req.settings.enabled {
        // 2. AutoMix disabled -> Gapless
        strategy = TransitionStrategy::Gapless;
        duration_sec = 0.0;
        eq_mode = TransitionEqPlanMode::None;
        volume_profile = TransitionVolumeProfile::Smooth;
        confidence = 1.0;
        reasons.push("AutoMix disabled: gapless handoff".to_string());
    } else if from_dur < 12.0 || to_dur < 12.0 || remaining_sec < 2.0 {
        // 3. Short track or insufficient remaining time
        if remaining_sec < 1.5 || to_dur < 6.0 {
            strategy = TransitionStrategy::Gapless;
            duration_sec = 0.0;
            eq_mode = TransitionEqPlanMode::None;
            fallback_reason = Some("Insufficient remaining time or very short track".to_string());
        } else {
            strategy = TransitionStrategy::SmoothFade;
            duration_sec = (remaining_sec * 0.65).clamp(1.2, pref_fade);
            eq_mode = TransitionEqPlanMode::None;
            fallback_reason = Some("Short track or limited remaining time".to_string());
        }
        confidence = 0.4;
        reasons.push("Clamped transition for short/ending track".to_string());
    } else {
        // 4. Intelligent AutoMix selection
        let bpm_reliable = from_a.map(|a| a.bpm_reliability != AnalysisReliability::Unavailable).unwrap_or(false)
            && to_a.map(|a| a.bpm_reliability != AnalysisReliability::Unavailable).unwrap_or(false);
        let tempo_stable = from_local_tempo_stability.map(|s| s >= 0.65).unwrap_or(false)
            && to_local_tempo_stability.map(|s| s >= 0.65).unwrap_or(false);
        let beatgrid_reliable = from_a.map(|a| a.beat_grid_reliability != AnalysisReliability::Unavailable).unwrap_or(false)
            && to_a.map(|a| a.beat_grid_reliability != AnalysisReliability::Unavailable).unwrap_or(false);

        if !req.settings.smart_automix_enabled {
            strategy = TransitionStrategy::SmoothFade;
            duration_sec = pref_fade.min(remaining_sec * 0.8);
            eq_mode = TransitionEqPlanMode::None;
            confidence = 0.75;
            reasons.push("Standard crossfade mode".to_string());
        } else if from_a.is_none() || to_a.is_none() {
            strategy = if energy_delta.map(|d| d.abs() < 0.25).unwrap_or(false) {
                TransitionStrategy::EnergyMatch
            } else {
                TransitionStrategy::SmoothFade
            };
            duration_sec = pref_fade.min(remaining_sec * 0.8);
            eq_mode = TransitionEqPlanMode::None;
            fallback_reason = Some("Audio analysis not ready: beatmatching skipped".to_string());
            failed_condition_detail = Some(format!(
                "analysis_missing (from_ready={}, to_ready={})",
                from_a.is_some(),
                to_a.is_some()
            ));
            rejected_strategies.push("PhraseMix/BeatBlend/BassSwap: audio analysis unavailable".to_string());
            confidence = 0.40;
            reasons.push(fallback_reason.clone().unwrap());
        } else if !bpm_reliable || !beatgrid_reliable {
            strategy = if energy_delta.map(|d| d.abs() < 0.25).unwrap_or(false) {
                TransitionStrategy::EnergyMatch
            } else {
                TransitionStrategy::SmoothFade
            };
            duration_sec = pref_fade.min(remaining_sec * 0.8);
            eq_mode = TransitionEqPlanMode::None;
            fallback_reason = Some("Low BPM or beat grid reliability: beatmatching skipped".to_string());
            failed_condition_detail = Some(format!(
                "bpm_reliable={} (from={:.2}, to={:.2}), beatgrid_reliable={} (from={:.2}, to={:.2})",
                bpm_reliable,
                from_bpm_confidence.unwrap_or(0.0),
                to_bpm_confidence.unwrap_or(0.0),
                beatgrid_reliable,
                from_beat_grid_confidence.unwrap_or(0.0),
                to_beat_grid_confidence.unwrap_or(0.0)
            ));
            rejected_strategies.push("PhraseMix/BeatBlend/BassSwap: BPM or beat grid unavailable".to_string());
            confidence = 0.45;
            reasons.push(fallback_reason.clone().unwrap());
        } else if !tempo_stable {
            strategy = TransitionStrategy::SmoothFade;
            duration_sec = pref_fade.min(remaining_sec * 0.8);
            eq_mode = TransitionEqPlanMode::None;
            fallback_reason = Some("Unstable tempo detected: safe smooth fade selected".to_string());
            failed_condition_detail = Some(format!(
                "local_tempo_stability < 0.65 (from_local={:.2}/global={:.2}, to_local={:.2}/global={:.2})",
                from_local_tempo_stability.unwrap_or(0.0),
                from_global_tempo_stability.unwrap_or(0.0),
                to_local_tempo_stability.unwrap_or(0.0),
                to_global_tempo_stability.unwrap_or(0.0)
            ));
            rejected_strategies.push("PhraseMix/BeatBlend/BassSwap: local transition tempo stability < 0.65".to_string());
            confidence = 0.50;
            reasons.push(fallback_reason.clone().unwrap());
        } else if let (Some(fb), Some(tb)) = (from_bpm, to_bpm) {
            if let Some((ratio, hd)) = best_tempo_match(fb, tb, max_shift) {
                target_tempo_ratio = ratio;
                half_double_matched = hd;

                // Pick bar duration (4, 8, or 16 bars) clamped to remaining time & [2.5, 16.0]
                let bar_sec = 4.0 * (60.0 / fb);
                let low_vocal = from_a.map(|a| a.tail_vocal < 0.35).unwrap_or(false)
                    && to_a.map(|a| a.head_vocal < 0.35).unwrap_or(false);
                let desired_bars: u32 = if key_compat == KeyCompatibilityLevel::Clash {
                    4
                } else if key_compat == KeyCompatibilityLevel::HarmonicMatch
                    && low_vocal
                    && fb >= 135.0
                {
                    16
                } else if key_compat == KeyCompatibilityLevel::HarmonicMatch
                    || key_compat == KeyCompatibilityLevel::Compatible
                    || energy_delta.map(|d| d.abs() < 0.22).unwrap_or(true)
                {
                    8
                } else {
                    4
                };
                let candidate_dur = (desired_bars as f64 * bar_sec).clamp(2.5, 16.0);
                let max_allowed = (remaining_sec * 0.8).max(2.0);
                if candidate_dur <= max_allowed {
                    duration_sec = candidate_dur;
                    duration_bars = Some(desired_bars);
                } else {
                    duration_sec = (4.0 * bar_sec).min(max_allowed).max(1.8);
                    duration_bars = Some(4);
                }

                // Candidate Planner across 3 AutoMix modes: Classic / Intelligent / DjMix
                let (cand_in, cand_out, cand_archetype, cand_alts) = select_transition_candidate_pair(
                    from_a,
                    to_a,
                    from_pos,
                    from_dur,
                    to_dur,
                    duration_sec,
                    key_compat,
                    req.settings.timeline_mode,
                );
                in_start_source_sec = cand_in;
                out_end_source_sec = cand_out;
                alternative_in_cues_sec = cand_alts;
                if let Some(ref arch) = cand_archetype {
                    reasons.push(format!("Adaptive DJ Candidate: {}", arch));
                }

                // Strategy choice based on phrase/energy/key
                let high_energy = from_a.map(|a| a.average_energy >= 0.55).unwrap_or(false)
                    || to_a.map(|a| a.average_energy >= 0.55).unwrap_or(false);
                let has_phrases = from_a.map(|a| a.phrases.len() >= 3).unwrap_or(false);

                if key_compat == KeyCompatibilityLevel::Clash {
                    strategy = TransitionStrategy::BassSwap;
                    volume_profile = TransitionVolumeProfile::Smooth;
                    eq_mode = TransitionEqPlanMode::EarlyBassSwap;
                    bass_swap_midpoint_ratio = 0.35;
                    duration_sec = duration_sec.min(6.0);
                    reasons.push("Key clash mitigated with shorter Bass Swap".to_string());
                } else if has_phrases
                    && (key_compat == KeyCompatibilityLevel::HarmonicMatch
                        || key_compat == KeyCompatibilityLevel::Compatible)
                {
                    strategy = TransitionStrategy::PhraseMix;
                    volume_profile = TransitionVolumeProfile::Overlap;
                    eq_mode = TransitionEqPlanMode::CenterBassSwap;
                    reasons.push("Harmonic/phrase alignment supports Phrase Mix".to_string());
                } else if high_energy {
                    strategy = TransitionStrategy::BassSwap;
                    volume_profile = TransitionVolumeProfile::Overlap;
                    eq_mode = TransitionEqPlanMode::CenterBassSwap;
                    reasons.push("High energy rhythmic tracks suited for Bass Swap".to_string());
                } else {
                    strategy = TransitionStrategy::BeatBlend;
                    volume_profile = TransitionVolumeProfile::Smooth;
                    eq_mode = TransitionEqPlanMode::CenterBassSwap;
                    reasons.push("Beat-aligned Beat Blend selected".to_string());
                }

                let bpm_conf = from_a.map(|a| a.bpm_confidence).unwrap_or(0.5)
                    .min(to_a.map(|a| a.bpm_confidence).unwrap_or(0.5));
                confidence = (0.65 + 0.35 * bpm_conf).clamp(0.0, 1.0);
                if hd {
                    reasons.push("Half/double tempo relationship matched".to_string());
                }
            } else {
                // Tempo delta exceeds safe pitch-preserving range -> do not force beatmatching
                strategy = if energy_delta.map(|d| d.abs() < 0.25).unwrap_or(false) {
                    TransitionStrategy::EnergyMatch
                } else {
                    TransitionStrategy::SmoothFade
                };
                duration_sec = pref_fade.min(remaining_sec * 0.8);
                eq_mode = TransitionEqPlanMode::None;
                fallback_reason = Some("Tempo difference too large for beatmatching".to_string());
                failed_condition_detail = Some(format!(
                    "tempo_delta > max_shift ({:.1}% vs max {:.1}%): from={:.1} BPM, to={:.1} BPM",
                    ((fb - tb).abs() / tb.max(1.0)) * 100.0,
                    max_shift * 100.0,
                    fb,
                    tb
                ));
                rejected_strategies.push("PhraseMix/BeatBlend/BassSwap: BPM delta exceeds max_tempo_shift_ratio".to_string());
                confidence = 0.55;
                reasons.push(fallback_reason.clone().unwrap());
            }
        }
    }

    duration_sec = sanitize_finite(duration_sec, 0.0).clamp(0.0, remaining_sec.max(0.0));
    out_end_source_sec = sanitize_finite(out_end_source_sec, from_dur).clamp(from_pos, from_dur);
    let out_start_source_sec = (out_end_source_sec - duration_sec).clamp(from_pos, out_end_source_sec);
    let dsp_latency_compensation_sec = 0.0; // Reserved for Phase 12C TimePitch/reverb compensation
    let out_start_render_sec = (out_start_source_sec - dsp_latency_compensation_sec).max(0.0);

    let resolved_fx_style = if req.manual_override.is_some() {
        fx_style
    } else if strategy == TransitionStrategy::Gapless {
        TransitionFxStyle::SmoothFade
    } else {
        recommend_dsp_preset(from_a, to_a, key_compat)
    };

    let recipe = compose_transition_recipe(
        req,
        from_a,
        to_a,
        strategy,
        key_compat,
        volume_profile,
        eq_mode,
        filter_mode,
        resolved_fx_style,
        target_tempo_ratio,
        in_start_source_sec,
        duration_sec,
        confidence,
    );

    TransitionPlan {
        schema_version: TRANSITION_PLAN_SCHEMA_VERSION,
        planner_version: TRANSITION_PLANNER_VERSION,
        from_track_id: req.from_track_id.clone(),
        to_track_id: req.to_track_id.clone(),
        from_analysis_version: from_a.map(|a| a.schema_version).unwrap_or(0),
        to_analysis_version: to_a.map(|a| a.schema_version).unwrap_or(0),
        strategy,
        fallback_strategy,
        fallback_reason,
        out_start_source_sec: (out_start_source_sec * 1000.0).round() / 1000.0,
        out_end_source_sec: (out_end_source_sec * 1000.0).round() / 1000.0,
        in_start_source_sec: (in_start_source_sec * 1000.0).round() / 1000.0,
        alternative_in_cues_sec,
        out_start_render_sec: (out_start_render_sec * 1000.0).round() / 1000.0,
        dsp_latency_compensation_sec,
        duration_sec: (duration_sec * 1000.0).round() / 1000.0,
        duration_bars,
        skipped_outro_sec: ((from_dur - out_end_source_sec).max(0.0) * 1000.0).round() / 1000.0,
        skipped_intro_sec: (in_start_source_sec.max(0.0) * 1000.0).round() / 1000.0,
        from_bpm,
        to_bpm,
        target_tempo_ratio: sanitize_finite(target_tempo_ratio, 1.0).clamp(0.90, 1.10),
        preserve_pitch: req.settings.preserve_pitch_tempo_sync,
        half_double_matched,
        key_compatibility: key_compat,
        from_camelot: from_cam,
        to_camelot: to_cam,
        energy_delta,
        volume_profile,
        eq_mode: recipe.eq_mode,
        filter_mode: recipe.filter_mode,
        fx_style: recipe.fx_style,
        bass_swap_midpoint_ratio,
        outgoing_gain_linear: out_gain,
        incoming_gain_linear: in_gain,
        headroom_db,
        recipe,
        confidence: (sanitize_finite(confidence, 0.5).clamp(0.0, 1.0) * 100.0).round() / 100.0,
        reasons,
        from_global_tempo_stability,
        to_global_tempo_stability,
        from_local_tempo_stability,
        to_local_tempo_stability,
        from_bpm_confidence,
        to_bpm_confidence,
        from_beat_grid_confidence,
        to_beat_grid_confidence,
        from_downbeat_confidence,
        to_downbeat_confidence,
        half_double_interpretation: if half_double_matched {
            "Half/Double 2x".to_string()
        } else if from_a.map(|a| a.half_double_ambiguous).unwrap_or(false)
            || to_a.map(|a| a.half_double_ambiguous).unwrap_or(false)
        {
            "Ambiguous (1:1 used)".to_string()
        } else {
            "Direct 1:1".to_string()
        },
        failed_condition_detail,
        rejected_strategies,
        planning_time_us: start_ts.elapsed().as_micros() as u64,
        account_epoch: req.account_epoch,
        queue_generation: req.queue_generation,
        settings_fingerprint: compute_settings_fingerprint(&req.settings),
    }
}

/// Intelligent preset selection from AnalysisV2 & Song DNA (key, energy, beatgrid confidence).
pub fn recommend_dsp_preset(
    from_a: Option<&AudioAnalysisV2>,
    to_a: Option<&AudioAnalysisV2>,
    key_compat: KeyCompatibilityLevel,
) -> TransitionFxStyle {
    let (Some(fa), Some(ta)) = (from_a, to_a) else {
        return TransitionFxStyle::SmoothFade;
    };
    let energy_delta = ta.average_energy - fa.average_energy;
    let reliable_grid = fa.beat_grid_reliability != AnalysisReliability::Unavailable
        && ta.beat_grid_reliability != AnalysisReliability::Unavailable;
    let confident_clash = key_compat == KeyCompatibilityLevel::Clash
        && fa.key_confidence >= 0.55
        && ta.key_confidence >= 0.55;

    if confident_clash {
        if energy_delta < -0.22 {
            return TransitionFxStyle::EchoTail;
        }
        return if reliable_grid {
            TransitionFxStyle::BassCut
        } else {
            TransitionFxStyle::CleanWhip
        };
    }

    if energy_delta > 0.20 {
        return if reliable_grid {
            TransitionFxStyle::Rise
        } else {
            TransitionFxStyle::TapeWhoosh
        };
    }

    if energy_delta < -0.22 {
        return TransitionFxStyle::EchoTail;
    }

    if reliable_grid && (fa.average_energy >= 0.22 || ta.average_energy >= 0.22) {
        return TransitionFxStyle::BassSwap;
    }

    TransitionFxStyle::SmoothFade
}

#[allow(clippy::too_many_arguments)]
fn compose_transition_recipe(
    req: &TransitionPlanRequest,
    from_a: Option<&AudioAnalysisV2>,
    to_a: Option<&AudioAnalysisV2>,
    strategy: TransitionStrategy,
    key_compat: KeyCompatibilityLevel,
    gain_profile: TransitionVolumeProfile,
    eq_mode: TransitionEqPlanMode,
    filter_mode: TransitionFilterMode,
    fx_style: TransitionFxStyle,
    target_tempo_ratio: f64,
    in_start_source_sec: f64,
    duration_sec: f64,
    base_confidence: f64,
) -> TransitionRecipe {
    let tempo_mode = if (target_tempo_ratio - 1.0).abs() > 0.004 {
        if req.settings.preserve_pitch_tempo_sync {
            TransitionTimeStretchMode::PitchLock
        } else {
            TransitionTimeStretchMode::BeatSyncRamp
        }
    } else {
        TransitionTimeStretchMode::None
    };

    if let Some(m) = &req.manual_override {
        return TransitionRecipe {
            recipe_name: "ManualCustom".to_string(),
            gain_profile,
            eq_mode: m.eq_mode,
            filter_mode: m.filter_mode,
            tempo_mode,
            loop_mode: TransitionLoopMode::None,
            loop_duration_beats: 0,
            fx_style: m.fx_style.unwrap_or(fx_style),
            vocal_pocket_db: 0.0,
            echo_tail_wet: if m.fx_style == Some(TransitionFxStyle::EchoTail) { 0.40 } else { 0.0 },
            reverb_wash_wet: 0.0,
            drop_swap_active: false,
            suitability_score: 1.0,
            selection_reasons: vec!["Manual Mix Studio rule overrides AutoMix".to_string()],
        };
    }

    if strategy == TransitionStrategy::Gapless {
        return TransitionRecipe {
            recipe_name: "Gapless".to_string(),
            gain_profile,
            eq_mode: TransitionEqPlanMode::None,
            filter_mode: TransitionFilterMode::None,
            tempo_mode: TransitionTimeStretchMode::None,
            loop_mode: TransitionLoopMode::None,
            loop_duration_beats: 0,
            fx_style: TransitionFxStyle::SmoothFade,
            vocal_pocket_db: 0.0,
            echo_tail_wet: 0.0,
            reverb_wash_wet: 0.0,
            drop_swap_active: false,
            suitability_score: base_confidence,
            selection_reasons: vec!["Gapless continuity".to_string()],
        };
    }

    let mut reasons = Vec::new();
    let mut vocal_pocket_db = 0.0f64;
    let mut loop_mode = TransitionLoopMode::None;
    let mut loop_duration_beats = 0u32;
    let mut echo_tail_wet = 0.0f64;
    let mut reverb_wash_wet = 0.0f64;
    let mut drop_swap_active = false;
    let mut out_eq = eq_mode;
    let mut out_filter = filter_mode;
    let mut out_fx = fx_style;

    let (Some(fa), Some(ta)) = (from_a, to_a) else {
        return TransitionRecipe {
            recipe_name: "SmoothFade".to_string(),
            gain_profile,
            eq_mode,
            filter_mode,
            tempo_mode,
            loop_mode,
            loop_duration_beats,
            fx_style,
            vocal_pocket_db,
            echo_tail_wet,
            reverb_wash_wet,
            drop_swap_active,
            suitability_score: 0.5,
            selection_reasons: vec!["Fallback: incomplete track analysis".to_string()],
        };
    };

    let reliable_grid = fa.beat_grid_reliability != AnalysisReliability::Unavailable
        && ta.beat_grid_reliability != AnalysisReliability::Unavailable;
    let strong_grid = fa.beat_grid_reliability == AnalysisReliability::Reliable
        && ta.beat_grid_reliability != AnalysisReliability::Unavailable
        && fa.bpm_confidence >= 0.65
        && ta.bpm_confidence >= 0.65;

    // 1. Vocal awareness & phrase-aware loop selection:
    // Carve a mid-band pocket if both edges have vocal energy, and ONLY enable BeatLoop
    // when the outgoing loop region has low vocal activity and strong beatgrid confidence.
    let vocal_clash = fa.tail_vocal >= 0.55 && ta.head_vocal >= 0.55;
    let out_anchor = fa.tail_cue_sec.min(req.from_duration_sec);
    let local_out_vocal = fa
        .phrases
        .iter()
        .filter(|p| p.end_sec >= out_anchor - 8.0 && p.start_sec <= out_anchor + 4.0)
        .map(|p| p.vocal_density as f64)
        .fold(fa.tail_vocal, f64::max);
    let in_instrumental_phrase = fa.phrases.iter().any(|p| {
        p.end_sec >= out_anchor - 8.0
            && p.start_sec <= out_anchor + 4.0
            && matches!(p.label.as_str(), "outro" | "intro" | "instrumental" | "buildup" | "drop")
            && p.vocal_density < 0.45
    });
    let loop_bpm = fa.bpm.unwrap_or(120.0).clamp(60.0, 200.0);
    let grid_score = match fa.beat_grid_reliability {
        AnalysisReliability::Reliable => 1.0,
        AnalysisReliability::LowConfidence => 0.55,
        AnalysisReliability::Unavailable => 0.2,
    };
    let loop_confidence = (0.45 * fa.bpm_confidence.clamp(0.0, 1.0)
        + 0.30 * grid_score
        + 0.25 * (1.0 - local_out_vocal.clamp(0.0, 1.0)))
        .clamp(0.0, 1.0);

    if vocal_clash {
        vocal_pocket_db = -3.5;
        reasons.push(format!(
            "Vocal pocket -3.5dB (tail_vocal={:.2}, head_vocal={:.2})",
            fa.tail_vocal, ta.head_vocal
        ));
    }

    let wants_loop = (vocal_clash || fa.tail_cue_sec > req.from_duration_sec - 8.0)
        && duration_sec >= 5.5;
    if wants_loop {
        if strong_grid && local_out_vocal < 0.45 && (in_instrumental_phrase || local_out_vocal < 0.35) && loop_confidence >= 0.58 {
            let (chosen_mode, chosen_beats) = if loop_bpm >= 145.0 && duration_sec >= 8.0 {
                (TransitionLoopMode::BeatLoop4Bar, 16)
            } else if loop_bpm >= 95.0 && duration_sec >= 5.5 {
                (TransitionLoopMode::BeatLoop2Bar, 8)
            } else {
                (TransitionLoopMode::BeatLoop1Bar, 4)
            };
            loop_mode = chosen_mode;
            loop_duration_beats = chosen_beats;
            if out_eq == TransitionEqPlanMode::None {
                out_eq = TransitionEqPlanMode::EarlyBassSwap;
                out_fx = TransitionFxStyle::BassSwap;
            }
            reasons.push(format!(
                "Adaptive {chosen_beats}-beat loop (conf={loop_confidence:.2}, vocal={local_out_vocal:.2}, bpm={loop_bpm:.1}) + beat-aligned BassSwap"
            ));
        } else {
            reasons.push(format!(
                "Skipped BeatLoop (vocal={local_out_vocal:.2}, conf={loop_confidence:.2}) -> clean blend fallback"
            ));
        }
    }

    // 2. DropSwap: only if incoming has an early drop (<= 28s) and outgoing has buildup/chorus
    let has_early_drop = ta.phrases.iter().any(|p| {
        p.label == "drop"
            && p.start_sec >= 4.0
            && p.start_sec <= 28.0
            && (in_start_source_sec - p.start_sec).abs() <= 2.5
            && p.energy >= 0.72
    });
    let has_outgoing_buildup = fa.phrases.iter().any(|p| {
        (p.label == "buildup" || p.label == "chorus") && p.end_sec >= req.from_duration_sec - 28.0
    });
    if has_early_drop
        && has_outgoing_buildup
        && reliable_grid
        && key_compat != KeyCompatibilityLevel::Clash
        && !vocal_clash
    {
        drop_swap_active = true;
        out_eq = TransitionEqPlanMode::EarlyBassSwap;
        out_fx = TransitionFxStyle::BassSwap;
        reasons.push("DropSwap aligned to early incoming drop (<= 28s)".to_string());
    }

    // 3. Key clash / big energy drop -> clean BassCut/FilterCut first; EchoOut only for genuine big energy drops
    let energy_delta = ta.average_energy - fa.average_energy;
    let confident_clash = key_compat == KeyCompatibilityLevel::Clash
        && fa.key_confidence >= 0.55
        && ta.key_confidence >= 0.55;
    if energy_delta < -0.22 {
        echo_tail_wet = 0.28;
        out_fx = TransitionFxStyle::EchoTail;
        reasons.push("Large energy drop: musical EchoOut tail".to_string());
    } else if confident_clash {
        if reliable_grid {
            out_eq = TransitionEqPlanMode::EarlyBassSwap;
            out_fx = TransitionFxStyle::BassCut;
            reasons.push("Confident key clash: clean BassCut separation".to_string());
        } else {
            out_filter = TransitionFilterMode::HighPass;
            reverb_wash_wet = 0.14;
            out_fx = TransitionFxStyle::FilterCut;
            reasons.push("Confident key clash (ungridded): gentle FilterCut + light wash".to_string());
        }
    }

    let recipe_name = if drop_swap_active {
        "DropSwap".to_string()
    } else if vocal_clash && loop_mode != TransitionLoopMode::None {
        "VocalPocketLoop".to_string()
    } else if echo_tail_wet > 0.0 {
        "EchoOutWash".to_string()
    } else if reliable_grid && (out_eq != TransitionEqPlanMode::None || out_fx == TransitionFxStyle::BassSwap) {
        reasons.push("Clean phrase-aligned BassSwap (no unnecessary FX)".to_string());
        "PhraseBassSwap".to_string()
    } else {
        reasons.push("Clean harmonic blend".to_string());
        "HarmonicBlend".to_string()
    };

    let mut score = base_confidence * 0.65;
    if reliable_grid {
        score += 0.15;
    }
    if key_compat == KeyCompatibilityLevel::HarmonicMatch || key_compat == KeyCompatibilityLevel::Compatible {
        score += 0.15;
    }
    if !vocal_clash {
        score += 0.05;
    }
    let suitability_score = (score.clamp(0.1, 1.0) * 100.0).round() / 100.0;

    TransitionRecipe {
        recipe_name,
        gain_profile,
        eq_mode: out_eq,
        filter_mode: out_filter,
        tempo_mode,
        loop_mode,
        loop_duration_beats: loop_duration_beats.min(16),
        fx_style: out_fx,
        vocal_pocket_db,
        echo_tail_wet,
        reverb_wash_wet,
        drop_swap_active,
        suitability_score,
        selection_reasons: reasons,
    }
}
