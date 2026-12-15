use std::time::Instant;

use super::compatibility::score_candidate_pair;
use super::models::{
    MixCompatibilityScore, SmartQueueDecision, SmartQueueRequest,
};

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
            selected_score: None,
            original_next_score: None,
            selection_reason: "No upcoming candidates".to_string(),
            fallback_reason: Some("Empty queue window".to_string()),
            planning_time_us: start_ts.elapsed().as_micros() as u64,
            account_epoch: req.account_epoch,
            queue_generation: req.queue_generation,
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
            selected_score: None,
            original_next_score: None,
            selection_reason: "Protected context order preserved".to_string(),
            fallback_reason: Some("Protected context (Album/Wave)".to_string()),
            planning_time_us: start_ts.elapsed().as_micros() as u64,
            account_epoch: req.account_epoch,
            queue_generation: req.queue_generation,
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
            selected_score: Some(original_next_score.clone()),
            original_next_score: Some(original_next_score),
            selection_reason: "Manual Play Next track preserved".to_string(),
            fallback_reason: None,
            planning_time_us: start_ts.elapsed().as_micros() as u64,
            account_epoch: req.account_epoch,
            queue_generation: req.queue_generation,
        };
    }

    if analyzed_count == 0 || req.current_analysis.is_none() {
        return SmartQueueDecision {
            selected_track_id: Some(slice[0].track_id.clone()),
            selected_original_index: slice[0].original_index,
            reordered_track_ids: orig_ids,
            candidate_count: window as u32,
            analyzed_candidate_count: analyzed_count,
            selected_score: Some(original_next_score.clone()),
            original_next_score: Some(original_next_score),
            selection_reason: "Original order preserved (analysis unavailable)".to_string(),
            fallback_reason: Some("Missing analysis for Smart Queue".to_string()),
            planning_time_us: start_ts.elapsed().as_micros() as u64,
            account_epoch: req.account_epoch,
            queue_generation: req.queue_generation,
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
            // Penalize recently played track IDs if alternatives exist
            let mut rank_score = s.total_score;
            if req.recent_track_ids.iter().any(|r| r == &c.track_id) {
                rank_score -= 18.0;
            }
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
            scored[cand_idx].2 = 0.72 * scored[cand_idx].2 + 0.28 * best_followup;
        }
    }

    // Deterministic winner selection (tie-break by original index)
    let (best_idx, best_score, _) = scored
        .into_iter()
        .max_by(|a, b| {
            a.2.partial_cmp(&b.2)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.0.cmp(&a.0))
        })
        .unwrap();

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
        selected_score: Some(best_score),
        original_next_score: Some(original_next_score),
        selection_reason: reason,
        fallback_reason: None,
        planning_time_us: start_ts.elapsed().as_micros() as u64,
        account_epoch: req.account_epoch,
        queue_generation: req.queue_generation,
    }
}
