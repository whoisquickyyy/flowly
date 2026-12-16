use std::time::Instant;

use super::compatibility::{decaying_track_repeat_penalty, score_candidate_pair};
use super::models::{
    MixCandidateInput, MixCompatibilityScore, SmartQueueDecision, SmartQueueRequest,
};

#[inline]
fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = x;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

#[inline]
fn fnv1a_64(s: &str) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdaptiveWindowQuota {
    pub analyzed_quota: usize,
    pub unexplored_quota: usize,
    pub unexplored_cadence: usize,
}

/// Computes an adaptive `analyzed / unexplored` quota for a 16-slot candidate window
/// starting at `11 analyzed / 5 unexplored` at low Music Index coverage and gradually
/// shifting toward `16 / 0` as coverage approaches 100%.
pub fn compute_adaptive_window_quota(
    window_size: usize,
    analyzed_total: usize,
    unexplored_total: usize,
) -> AdaptiveWindowQuota {
    let total = analyzed_total + unexplored_total;
    if total == 0 || window_size == 0 {
        return AdaptiveWindowQuota {
            analyzed_quota: 0,
            unexplored_quota: 0,
            unexplored_cadence: 0,
        };
    }
    let cov = analyzed_total as f64 / total as f64;
    let (base_unexplored, base_analyzed_cap, cadence) = if unexplored_total == 0 {
        (0usize, window_size, 0usize)
    } else if cov < 0.05 {
        (8, 8, 2)
    } else if cov <= 0.15 {
        (5, 11, 3)
    } else if cov <= 0.50 {
        (4, 12, 4)
    } else if cov <= 0.85 {
        (3, 13, 5)
    } else {
        (2, 14, 6)
    };

    let scaled_unexplored = if window_size == 16 {
        base_unexplored
    } else {
        ((base_unexplored * window_size) + 8) / 16
    };
    let scaled_analyzed_cap = if window_size == 16 {
        base_analyzed_cap
    } else {
        ((base_analyzed_cap * window_size) + 8) / 16
    };
    let mut unexplored_quota = scaled_unexplored.min(unexplored_total).min(window_size);
    let mut analyzed_quota = window_size
        .saturating_sub(unexplored_quota)
        .min(analyzed_total)
        .min(scaled_analyzed_cap);

    let used = analyzed_quota + unexplored_quota;
    if used < window_size {
        let extra_unexplored = (window_size - used).min(unexplored_total.saturating_sub(unexplored_quota));
        unexplored_quota += extra_unexplored;
        let still_needed = window_size - (analyzed_quota + unexplored_quota);
        analyzed_quota += still_needed.min(analyzed_total.saturating_sub(analyzed_quota));
    }

    AdaptiveWindowQuota {
        analyzed_quota,
        unexplored_quota,
        unexplored_cadence: if unexplored_quota > 0 { cadence } else { 0 },
    }
}

pub fn plan_smart_queue(req: &SmartQueueRequest) -> SmartQueueDecision {
    let start_ts = Instant::now();
    let window = (req.window_size.clamp(4, 16) as usize).min(req.candidates.len());
    let orig_ids: Vec<String> = req.candidates.iter().map(|c| c.track_id.clone()).collect();

    if req.candidates.is_empty() || window == 0 {
        return SmartQueueDecision {
            selected_track_id: None,
            selected_original_index: 0,
            reordered_track_ids: orig_ids,
            candidate_count: 0,
            analyzed_candidate_count: 0,
            compatible_candidate_count: 0,
            selected_score: None,
            original_next_score: None,
            selection_reason: "No upcoming candidates".to_string(),
            fallback_reason: Some("Empty queue window".to_string()),
            planning_time_us: start_ts.elapsed().as_micros() as u64,
            account_epoch: req.account_epoch,
            queue_generation: req.queue_generation,
            near_tie_count: 0,
            near_tie_selected: false,
            selected_history_penalty: 0.0,
        };
    }

    if req.is_protected_context {
        return SmartQueueDecision {
            selected_track_id: Some(req.candidates[0].track_id.clone()),
            selected_original_index: req.candidates[0].original_index,
            reordered_track_ids: orig_ids,
            candidate_count: window as u32,
            analyzed_candidate_count: req.candidates[..window]
                .iter()
                .filter(|c| c.analysis.is_some())
                .count() as u32,
            compatible_candidate_count: 0,
            selected_score: None,
            original_next_score: None,
            selection_reason: "Protected context order preserved".to_string(),
            fallback_reason: Some("Protected context (Album/Wave)".to_string()),
            planning_time_us: start_ts.elapsed().as_micros() as u64,
            account_epoch: req.account_epoch,
            queue_generation: req.queue_generation,
            near_tie_count: 0,
            near_tie_selected: false,
            selected_history_penalty: 0.0,
        };
    }

    let weights = req.weights.clone().unwrap_or_default();
    let slice = &req.candidates[..window];
    let analyzed_count = slice.iter().filter(|c| c.analysis.is_some()).count() as u32;

    let original_next_score = score_candidate_pair(
        &req.current_track_id,
        &req.current_artist,
        req.current_analysis.as_ref(),
        req.current_duration_sec,
        &slice[0],
        &req.recent_artists,
        &req.settings,
        &weights,
        req.account_epoch,
        req.queue_generation,
    );

    if slice[0].is_manual_pinned {
        return SmartQueueDecision {
            selected_track_id: Some(slice[0].track_id.clone()),
            selected_original_index: slice[0].original_index,
            reordered_track_ids: orig_ids,
            candidate_count: window as u32,
            analyzed_candidate_count: analyzed_count,
            compatible_candidate_count: 0,
            selected_score: Some(original_next_score.clone()),
            original_next_score: Some(original_next_score),
            selection_reason: "Manual Play Next track preserved".to_string(),
            fallback_reason: None,
            planning_time_us: start_ts.elapsed().as_micros() as u64,
            account_epoch: req.account_epoch,
            queue_generation: req.queue_generation,
            near_tie_count: 0,
            near_tie_selected: false,
            selected_history_penalty: 0.0,
        };
    }

    if analyzed_count == 0 || req.current_analysis.is_none() {
        return SmartQueueDecision {
            selected_track_id: Some(slice[0].track_id.clone()),
            selected_original_index: slice[0].original_index,
            reordered_track_ids: orig_ids,
            candidate_count: window as u32,
            analyzed_candidate_count: analyzed_count,
            compatible_candidate_count: 0,
            selected_score: Some(original_next_score.clone()),
            original_next_score: Some(original_next_score),
            selection_reason: "Original order preserved (analysis unavailable)".to_string(),
            fallback_reason: Some("Missing analysis for Smart Queue".to_string()),
            planning_time_us: start_ts.elapsed().as_micros() as u64,
            account_epoch: req.account_epoch,
            queue_generation: req.queue_generation,
            near_tie_count: 0,
            near_tie_selected: false,
            selected_history_penalty: 0.0,
        };
    }

    // Score all candidates in window
    let mut scored: Vec<(usize, MixCompatibilityScore, f64)> = slice
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let mut s = score_candidate_pair(
                &req.current_track_id,
                &req.current_artist,
                req.current_analysis.as_ref(),
                req.current_duration_sec,
                c,
                &req.recent_artists,
                &req.settings,
                &weights,
                req.account_epoch,
                req.queue_generation,
            );
            // Dynamic decaying penalty for recently played track IDs if alternatives exist
            let mut rank_score = s.total_score;
            rank_score -= decaying_track_repeat_penalty(&c.track_id, &req.recent_track_ids);
            if c.is_manual_pinned {
                rank_score += 25.0;
            }
            s.total_score = (s.total_score * 10.0).round() / 10.0;
            (i, s, rank_score)
        })
        .collect();

    // Bounded lookahead (depth >= 2): evaluate follow-up transitions for top 3 analyzed candidates
    if req.lookahead_depth >= 2 && window >= 3 {
        let mut top_indices: Vec<usize> = scored
            .iter()
            .filter(|(i, _, _)| slice[*i].analysis.is_some())
            .map(|(i, _, _)| *i)
            .collect();
        top_indices.sort_by(|&a, &b| {
            scored[b]
                .2
                .partial_cmp(&scored[a].2)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.cmp(&b))
        });
        top_indices.truncate(3);

        for &cand_idx in &top_indices {
            let cand = &slice[cand_idx];
            let mut best_followup = 50.0f64;
            for (j, next_cand) in slice.iter().enumerate() {
                if j == cand_idx || next_cand.analysis.is_none() {
                    continue;
                }
                let f_score = score_candidate_pair(
                    &cand.track_id,
                    &cand.artist,
                    cand.analysis.as_ref(),
                    cand.duration_sec,
                    next_cand,
                    &req.recent_artists,
                    &req.settings,
                    &weights,
                    req.account_epoch,
                    req.queue_generation,
                );
                if f_score.total_score > best_followup {
                    best_followup = f_score.total_score;
                }
            }
            if req.lookahead_depth >= 3 {
                // 3rd-hop lookahead: verify the second hop also has a viable musical continuation
                if let Some((second_idx, _)) = slice
                    .iter()
                    .enumerate()
                    .filter(|(j, nc)| *j != cand_idx && nc.analysis.is_some())
                    .max_by(|(_, a), (_, b)| {
                        let sa = score_candidate_pair(&cand.track_id, &cand.artist, cand.analysis.as_ref(), cand.duration_sec, a, &req.recent_artists, &req.settings, &weights, req.account_epoch, req.queue_generation).total_score;
                        let sb = score_candidate_pair(&cand.track_id, &cand.artist, cand.analysis.as_ref(), cand.duration_sec, b, &req.recent_artists, &req.settings, &weights, req.account_epoch, req.queue_generation).total_score;
                        sa.partial_cmp(&sb).unwrap_or(std::cmp::Ordering::Equal)
                    })
                {
                    let second = &slice[second_idx];
                    let mut best_hop3 = 50.0f64;
                    for (k, third) in slice.iter().enumerate() {
                        if k == cand_idx || k == second_idx || third.analysis.is_none() {
                            continue;
                        }
                        let h3 = score_candidate_pair(
                            &second.track_id,
                            &second.artist,
                            second.analysis.as_ref(),
                            second.duration_sec,
                            third,
                            &req.recent_artists,
                            &req.settings,
                            &weights,
                            req.account_epoch,
                            req.queue_generation,
                        );
                        if h3.total_score > best_hop3 {
                            best_hop3 = h3.total_score;
                        }
                    }
                    best_followup = 0.70 * best_followup + 0.30 * best_hop3;
                }
            }
            scored[cand_idx].2 = 0.72 * scored[cand_idx].2 + 0.28 * best_followup;
        }
    }

    let compatible_count = scored
        .iter()
        .filter(|(_, s, _)| {
            matches!(
                s.predicted_strategy,
                crate::transition_planner::TransitionStrategy::PhraseMix
                    | crate::transition_planner::TransitionStrategy::BeatBlend
                    | crate::transition_planner::TransitionStrategy::BassSwap
            )
        })
        .count() as u32;

    // Seeded near-tie winner selection among candidates within 5.0 points of the top score
    let max_rank = scored
        .iter()
        .map(|(_, _, r)| *r)
        .fold(f64::NEG_INFINITY, f64::max);
    let near_tie_delta = 5.0;
    let mut near_ties: Vec<(usize, MixCompatibilityScore, f64)> = scored
        .into_iter()
        .filter(|(i, _, r)| slice[*i].is_manual_pinned || *r >= max_rank - near_tie_delta)
        .collect();
    near_ties.sort_by(|a, b| {
        b.2.partial_cmp(&a.2)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.0.cmp(&b.0))
    });

    let near_tie_count = near_ties.len() as u32;
    let pick_slot = if near_ties.len() > 1 && !slice[near_ties[0].0].is_manual_pinned {
        let seed = req.queue_generation
            ^ req.account_epoch.wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ fnv1a_64(&req.current_track_id)
            ^ (req.recent_track_ids.len() as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        (splitmix64(seed) as usize) % near_ties.len()
    } else {
        0
    };
    let near_tie_selected = near_tie_count > 1;
    let (best_idx, best_score, _) = near_ties.swap_remove(pick_slot);
    let selected_history_penalty =
        decaying_track_repeat_penalty(&req.candidates[best_idx].track_id, &req.recent_track_ids);

    // Build reordered window preserving EVERY track ID without duplicates or losses
    let mut reordered: Vec<String> = Vec::with_capacity(req.candidates.len());
    reordered.push(req.candidates[best_idx].track_id.clone());
    for (i, c) in req.candidates.iter().enumerate() {
        if i != best_idx {
            reordered.push(c.track_id.clone());
        }
    }

    let reason = if best_idx == 0 {
        format!("Original next already optimal ({})", best_score.selection_reason)
    } else {
        format!(
            "Selected pos #{} -> {} ({})",
            best_idx + 1,
            req.candidates[best_idx].track_id,
            best_score.selection_reason
        )
    };

    SmartQueueDecision {
        selected_track_id: Some(req.candidates[best_idx].track_id.clone()),
        selected_original_index: req.candidates[best_idx].original_index,
        reordered_track_ids: reordered,
        candidate_count: window as u32,
        analyzed_candidate_count: analyzed_count,
        compatible_candidate_count: compatible_count,
        selected_score: Some(best_score),
        original_next_score: Some(original_next_score),
        selection_reason: reason,
        fallback_reason: None,
        planning_time_us: start_ts.elapsed().as_micros() as u64,
        account_epoch: req.account_epoch,
        queue_generation: req.queue_generation,
        near_tie_count,
        near_tie_selected,
        selected_history_penalty,
    }
}

/// Picks an unexplored candidate (`analysis.is_none()`) from `candidates`,
/// penalizing recently played track IDs and artists, with seeded near-tie randomization.
pub fn pick_unexplored_candidate_index(
    candidates: &[MixCandidateInput],
    recent_track_ids: &[String],
    recent_artists: &[String],
    current_artist: &str,
    seed: u64,
) -> Option<usize> {
    let ranked: Vec<(usize, f64)> = candidates
        .iter()
        .enumerate()
        .filter(|(_, c)| c.analysis.is_none())
        .map(|(i, c)| {
            let mut score = 50.0;
            score -= decaying_track_repeat_penalty(&c.track_id, recent_track_ids);
            let cand_artist_norm = c.artist.trim().to_lowercase();
            if !cand_artist_norm.is_empty() {
                if cand_artist_norm == current_artist.trim().to_lowercase() {
                    score -= 10.0;
                }
                for (pos, ra) in recent_artists.iter().take(12).enumerate() {
                    if ra.trim().to_lowercase() == cand_artist_norm {
                        score -= 9.0 * (-0.22 * (pos as f64)).exp();
                    }
                }
            }
            if c.is_manual_pinned {
                score += 25.0;
            }
            (i, score)
        })
        .collect();
    if ranked.is_empty() {
        return None;
    }
    let max_score = ranked
        .iter()
        .map(|(_, s)| *s)
        .fold(f64::NEG_INFINITY, f64::max);
    let mut top: Vec<(usize, f64)> = ranked
        .into_iter()
        .filter(|(_, s)| *s >= max_score - 3.0)
        .collect();
    top.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.0.cmp(&b.0))
    });
    let slot = if top.len() > 1 {
        (splitmix64(seed) as usize) % top.len()
    } else {
        0
    };
    Some(top[slot].0)
}

/// Plans a multi-step Smart Mix chain (up to `max_steps`) with guaranteed inclusion
/// of unexplored tracks according to `unexplored_cadence` (when unexplored candidates exist).
/// Returns `(first_decision, chained_track_ids, total_planning_us)`.
pub fn plan_smart_queue_chain(
    req: &SmartQueueRequest,
    max_steps: usize,
    unexplored_cadence: usize,
    seed: u64,
) -> (SmartQueueDecision, Vec<String>, u64) {
    let first_decision = plan_smart_queue(req);
    let mut total_plan_us = first_decision.planning_time_us;

    if first_decision.fallback_reason.is_some() || req.candidates.is_empty() {
        return (
            first_decision.clone(),
            first_decision.reordered_track_ids,
            total_plan_us,
        );
    }

    let mut remaining = req.candidates.clone();
    let mut chained_ids = Vec::with_capacity(remaining.len());
    let mut recent_artists = req.recent_artists.clone();
    let mut recent_track_ids = req.recent_track_ids.clone();

    let mut step_cur_id = req.current_track_id.clone();
    let mut step_cur_artist = req.current_artist.clone();
    let mut step_cur_analysis = req.current_analysis.clone();
    let mut last_known_analysis = req.current_analysis.clone();
    let mut step_cur_dur = req.current_duration_sec;

    let steps = max_steps.min(remaining.len());
    for step in 0..steps {
        let is_unexplored_slot = unexplored_cadence > 0
            && step > 0
            && ((step + 1) % unexplored_cadence == 0)
            && !remaining.first().is_some_and(|c| c.is_manual_pinned);

        let picked_pos = if is_unexplored_slot {
            pick_unexplored_candidate_index(
                &remaining,
                &recent_track_ids,
                &recent_artists,
                &step_cur_artist,
                seed ^ (step as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15),
            )
        } else {
            None
        };

        let pos = if let Some(u_pos) = picked_pos {
            Some(u_pos)
        } else {
            let dec = if step == 0 {
                first_decision.clone()
            } else {
                let anchor_analysis = step_cur_analysis.clone().or_else(|| last_known_analysis.clone());
                let d = plan_smart_queue(&SmartQueueRequest {
                    current_track_id: step_cur_id.clone(),
                    current_artist: step_cur_artist.clone(),
                    current_analysis: anchor_analysis,
                    current_duration_sec: step_cur_dur,
                    candidates: remaining.clone(),
                    recent_artists: recent_artists.clone(),
                    recent_track_ids: recent_track_ids.clone(),
                    settings: req.settings.clone(),
                    weights: req.weights.clone(),
                    window_size: remaining.len().min(16) as u32,
                    lookahead_depth: 2,
                    account_epoch: req.account_epoch,
                    queue_generation: req.queue_generation,
                    is_protected_context: false,
                });
                total_plan_us = total_plan_us.saturating_add(d.planning_time_us);
                d
            };
            if dec.fallback_reason.is_some() {
                None
            } else {
                let is_incompatible_analyzed = dec.selected_score.as_ref().is_some_and(|sc| {
                    sc.has_analysis
                        && (sc.total_score < 60.0
                            || sc.predicted_strategy == crate::transition_planner::TransitionStrategy::SmoothFade)
                });
                let picked_idx = dec
                    .selected_track_id
                    .and_then(|pid| remaining.iter().position(|c| c.track_id == pid));
                let is_pinned = picked_idx
                    .and_then(|i| remaining.get(i))
                    .is_some_and(|c| c.is_manual_pinned);
                if is_incompatible_analyzed && !is_pinned {
                    pick_unexplored_candidate_index(
                        &remaining,
                        &recent_track_ids,
                        &recent_artists,
                        &step_cur_artist,
                        seed ^ (step as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9),
                    )
                    .or(picked_idx)
                } else {
                    picked_idx
                }
            }
        };

        let Some(idx) = pos else {
            break;
        };
        let picked = remaining.remove(idx);
        chained_ids.push(picked.track_id.clone());
        if !picked.artist.trim().is_empty() {
            recent_artists.insert(0, picked.artist.clone());
            if recent_artists.len() > 24 {
                recent_artists.truncate(24);
            }
        }
        recent_track_ids.insert(0, picked.track_id.clone());
        if recent_track_ids.len() > 64 {
            recent_track_ids.truncate(64);
        }
        step_cur_id = picked.track_id;
        step_cur_artist = picked.artist;
        if picked.analysis.is_some() {
            last_known_analysis = picked.analysis.clone();
        }
        step_cur_analysis = picked.analysis;
        step_cur_dur = picked.duration_sec;
    }

    for rem in remaining {
        chained_ids.push(rem.track_id);
    }

    (first_decision, chained_ids, total_plan_us)
}
