use std::collections::{HashMap, HashSet};
use std::sync::atomic::AtomicU64;

use flowly_core::models::{PlaybackOrderMode, PlayerState, RepeatMode, Track};
use flowly_core::smart_queue::compatibility::decaying_track_repeat_penalty;
use flowly_core::smart_queue::models::{AccountRecentHistory, MixCandidateInput, SmartQueueRequest};
use flowly_core::smart_queue::{
    compute_adaptive_window_quota, plan_smart_queue, plan_smart_queue_chain,
};
use flowly_core::smart_queue::timeline::{
    PlaybackTimeline, TimelineOrderMode, TimelineRepeatMode,
};
use flowly_core::transition_planner::AutoMixSettingsInput;

use crate::player::{AppState, SmartQueueDiagnostics};

pub fn to_timeline_order(mode: PlaybackOrderMode) -> TimelineOrderMode {
    match mode {
        PlaybackOrderMode::Original => TimelineOrderMode::Original,
        PlaybackOrderMode::Shuffle => TimelineOrderMode::Shuffle,
        PlaybackOrderMode::SmartMix => TimelineOrderMode::SmartMix,
    }
}

pub fn to_timeline_repeat(repeat: RepeatMode) -> TimelineRepeatMode {
    match repeat {
        RepeatMode::Off => TimelineRepeatMode::Off,
        RepeatMode::All => TimelineRepeatMode::All,
        RepeatMode::One => TimelineRepeatMode::One,
    }
}

pub fn order_mode_label(mode: PlaybackOrderMode) -> &'static str {
    match mode {
        PlaybackOrderMode::Original => "original",
        PlaybackOrderMode::Shuffle => "shuffle",
        PlaybackOrderMode::SmartMix => "smartMix",
    }
}

pub fn make_seed(salt: u64) -> u64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9E37_79B9_7F4A_7C15);
    nanos ^ salt.wrapping_mul(0xBF58_476D_1CE4_E5B9)
}

/// O(N) synchronization of `player.queue`, `shuffle_order`, and `queue_entry_ids`
/// from the authoritative `PlaybackTimeline`.
pub fn sync_player_from_timeline(
    player: &mut PlayerState,
    tl: &PlaybackTimeline,
    _seq: &AtomicU64,
) {
    let mut by_id: HashMap<String, Track> = HashMap::with_capacity(player.queue.len() + 1);
    if let Some(ref cur) = player.current_track {
        by_id.insert(cur.id.clone(), cur.clone());
    }
    for t in player.queue.iter() {
        by_id
            .entry(t.id.clone())
            .and_modify(|existing| {
                if existing.playback_url.is_none() && t.playback_url.is_some() {
                    *existing = t.clone();
                }
            })
            .or_insert_with(|| t.clone());
    }

    let mut next_queue = Vec::with_capacity(tl.entries.len());
    let mut next_entry_ids = Vec::with_capacity(tl.entries.len());
    for e in &tl.entries {
        if let Some(tr) = by_id.get(&e.track_id) {
            next_queue.push(tr.clone());
            next_entry_ids.push(format!("tl:{}", e.entry_id));
        }
    }

    player.queue = next_queue;
    player.queue_entry_ids = next_entry_ids;
    player.queue_generation = tl.queue_generation;
    player.queue_revision = player.queue_revision.wrapping_add(1).max(1);

    if let Some(cur_entry) = tl.current() {
        player.current_queue_entry_id = Some(format!("tl:{}", cur_entry.entry_id));
        if player
            .current_track
            .as_ref()
            .is_some_and(|c| c.id == cur_entry.track_id && c.playback_url.is_some())
        {
            // Keep active resolved playback_url intact so the active audio deck is never reset
        } else if let Some(tr) = by_id.get(&cur_entry.track_id) {
            player.current_track = Some(tr.clone());
        }
    } else {
        player.current_queue_entry_id = None;
    }

    if player.order_mode != PlaybackOrderMode::Original && tl.current_index + 1 < tl.entries.len() {
        player.shuffle_order = tl.entries[(tl.current_index + 1)..]
            .iter()
            .map(|e| e.track_id.clone())
            .collect();
    } else {
        player.shuffle_order.clear();
    }
    player.shuffle = player.order_mode != PlaybackOrderMode::Original;
}

/// Runs `plan_smart_queue` on the uncommitted tail of `PlaybackTimeline` when `SmartMix` is active.
/// Uses bounded window (16) and lookahead depth (3) for O(1) planning regardless of collection size.
pub fn apply_smart_mix_on_timeline(
    tl: &mut PlaybackTimeline,
    player: &PlayerState,
    play_history: &[Track],
    analysis_v2: &crate::analysis_v2::AnalysisCoordinator,
    effects: &flowly_core::models::AudioEffectsConfig,
    account_epoch: u64,
) -> Option<SmartQueueDiagnostics> {
    apply_smart_mix_on_timeline_with_history(
        tl,
        player,
        play_history,
        None,
        analysis_v2,
        effects,
        account_epoch,
    )
}

pub fn apply_smart_mix_on_timeline_with_history(
    tl: &mut PlaybackTimeline,
    player: &PlayerState,
    play_history: &[Track],
    persistent_history: Option<&AccountRecentHistory>,
    analysis_v2: &crate::analysis_v2::AnalysisCoordinator,
    effects: &flowly_core::models::AudioEffectsConfig,
    account_epoch: u64,
) -> Option<SmartQueueDiagnostics> {
    if tl.order_mode != TimelineOrderMode::SmartMix || player.playback_context.is_wave() {
        return None;
    }
    let cur = player.current_track.as_ref()?;
    let mutable_start = tl.committed_frontier + 1;
    if tl.current_index < tl.committed_frontier || mutable_start >= tl.entries.len() {
        let reason = if tl.current_index < tl.committed_frontier {
            "Committed future preserved (navigated back)"
        } else {
            "No uncommitted tail"
        };
        return Some(SmartQueueDiagnostics {
            order_mode: order_mode_label(player.order_mode).to_string(),
            context_key: player.playback_context.context_key(),
            collection_size: tl.unshuffled_entries.len(),
            queue_size: player.queue.len(),
            selection_reason: reason.to_string(),
            fallback_reason: Some(reason.to_string()),
            no_reorder_reason: Some(reason.to_string()),
            queue_revision: player.queue_revision,
            ..Default::default()
        });
    }

    let by_id: HashMap<&str, &Track> = player
        .queue
        .iter()
        .map(|t| (t.id.as_str(), t))
        .collect();

    let tail_entries = &tl.entries[mutable_start..];
    let before_top_10: Vec<String> = tail_entries
        .iter()
        .take(10)
        .map(|e| e.track_id.clone())
        .collect();

    // Build merged recent history (index 0 = most recent) from in-memory play_history + persistent account history
    let mut recent_track_ids: Vec<String> = Vec::with_capacity(64);
    let mut seen_recent_ids: HashSet<String> = HashSet::new();
    let mut recent_artists: Vec<String> = Vec::with_capacity(24);
    for t in play_history.iter().rev().take(40) {
        if seen_recent_ids.insert(t.id.clone()) {
            recent_track_ids.push(t.id.clone());
        }
        if !t.artist.trim().is_empty() && recent_artists.len() < 16 {
            recent_artists.push(t.artist.clone());
        }
    }
    if let Some(ph) = persistent_history {
        for e in ph.entries.iter().take(64) {
            if seen_recent_ids.insert(e.track_id.clone()) {
                recent_track_ids.push(e.track_id.clone());
            }
            if !e.artist.trim().is_empty() && recent_artists.len() < 16 {
                recent_artists.push(e.artist.clone());
            }
            if recent_track_ids.len() >= 64 {
                break;
            }
        }
    }
    if !cur.artist.trim().is_empty() {
        recent_artists.insert(0, cur.artist.clone());
        if recent_artists.len() > 16 {
            recent_artists.truncate(16);
        }
    }

    // Scan Music Index across the entire collection tail (O(N) fast HashMap lookup):
    // separate analyzed vs unexplored tracks so both enter the adaptive 16-slot window.
    let mut analyzed_in_queue = 0usize;
    let cur_analysis = analysis_v2.get_cached(&cur.id);
    if cur_analysis.is_some() {
        analyzed_in_queue += 1;
    }
    let mut analyzed_tail_indices = Vec::new();
    let mut unexplored_tail_indices = Vec::new();
    for (idx, e) in tail_entries.iter().enumerate() {
        if analysis_v2.get_cached(&e.track_id).is_some() {
            analyzed_in_queue += 1;
            analyzed_tail_indices.push(idx);
        } else {
            unexplored_tail_indices.push(idx);
        }
    }
    for e in &tl.entries[..mutable_start] {
        if e.track_id != cur.id && analysis_v2.get_cached(&e.track_id).is_some() {
            analyzed_in_queue += 1;
        }
    }
    let coverage_pct = if player.queue.is_empty() {
        0.0
    } else {
        ((analyzed_in_queue as f32 / player.queue.len() as f32) * 100.0 * 10.0).round() / 10.0
    };

    let quota = compute_adaptive_window_quota(
        16,
        analyzed_tail_indices.len(),
        unexplored_tail_indices.len(),
    );
    let mix_seed = make_seed(tl.queue_generation ^ account_epoch);

    // Sample up to 64 representative analyzed tracks across the entire collection tail,
    // then pre-rank with real recent history so compatible, non-repeated tracks enter the window.
    let sampled_analyzed: Vec<usize> = if analyzed_tail_indices.len() <= 64 {
        analyzed_tail_indices
    } else {
        flowly_core::smart_queue::shuffle::sample_representative_candidate_indices(
            analyzed_tail_indices.len(),
            64,
            mix_seed,
        )
        .into_iter()
        .map(|i| analyzed_tail_indices[i])
        .collect()
    };

    let settings = AutoMixSettingsInput {
        enabled: effects.crossfade_sec > 0,
        smart_automix_enabled: true,
        preferred_crossfade_sec: effects.crossfade_sec as f64,
        target_lufs: effects.loudness_target_lufs,
        preserve_pitch_tempo_sync: true,
        max_tempo_shift_ratio: 0.06,
        timeline_mode: Default::default(),
    };

    let mut ranked_analyzed: Vec<(usize, f64)> = sampled_analyzed
        .into_iter()
        .map(|tail_idx| {
            let e = &tail_entries[tail_idx];
            let tr = by_id.get(e.track_id.as_str()).copied();
            let a = analysis_v2.get_cached(&e.track_id);
            let cand = MixCandidateInput {
                track_id: e.track_id.clone(),
                artist: tr.map(|t| t.artist.clone()).unwrap_or_default(),
                original_index: tail_idx as u32,
                analysis: a,
                duration_sec: tr.map(|t| t.duration as f64).unwrap_or(180.0),
                is_manual_pinned: e.is_manual_pinned,
                deferred_count: 0,
            };
            let mut s = if cur_analysis.is_some() {
                flowly_core::smart_queue::compatibility::score_candidate_pair(
                    &cur.id,
                    &cur.artist,
                    cur_analysis.as_ref(),
                    cur.duration as f64,
                    &cand,
                    &recent_artists,
                    &settings,
                    &Default::default(),
                    account_epoch,
                    tl.queue_generation,
                )
                .total_score
            } else {
                50.0
            };
            s -= decaying_track_repeat_penalty(&e.track_id, &recent_track_ids);
            (tail_idx, s)
        })
        .collect();
    ranked_analyzed.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

    // Sample unexplored tracks across the collection tail, preferring tracks not recently played
    let sampled_unexplored: Vec<usize> = if unexplored_tail_indices.is_empty() {
        Vec::new()
    } else {
        let take_n = (quota.unexplored_quota * 2).min(unexplored_tail_indices.len());
        let mut pool: Vec<usize> = flowly_core::smart_queue::shuffle::sample_representative_candidate_indices(
            unexplored_tail_indices.len(),
            take_n,
            mix_seed ^ 0xA5A5_5A5A_1234_5678,
        )
        .into_iter()
        .map(|i| unexplored_tail_indices[i])
        .collect();
        pool.sort_by_key(|&idx| {
            let tid = &tail_entries[idx].track_id;
            if recent_track_ids.iter().any(|r| r == tid) {
                1u8
            } else {
                0u8
            }
        });
        pool
    };

    // Build mixed candidate pool: manual pins -> analyzed quota -> unexplored quota -> backfill
    let mut selected_indices: Vec<usize> = Vec::with_capacity(16);
    let mut used_idx: HashSet<usize> = HashSet::with_capacity(16);
    for (idx, e) in tail_entries.iter().enumerate() {
        if e.is_manual_pinned && selected_indices.len() < 16 && used_idx.insert(idx) {
            selected_indices.push(idx);
        }
    }
    let mut analyzed_added = 0usize;
    for &(idx, _) in &ranked_analyzed {
        if selected_indices.len() >= 16 || analyzed_added >= quota.analyzed_quota {
            break;
        }
        if used_idx.insert(idx) {
            selected_indices.push(idx);
            analyzed_added += 1;
        }
    }
    let mut unexplored_added = 0usize;
    for &idx in &sampled_unexplored {
        if selected_indices.len() >= 16 || unexplored_added >= quota.unexplored_quota {
            break;
        }
        if used_idx.insert(idx) {
            selected_indices.push(idx);
            unexplored_added += 1;
        }
    }
    for &(idx, _) in &ranked_analyzed {
        if selected_indices.len() >= 16 {
            break;
        }
        if used_idx.insert(idx) {
            selected_indices.push(idx);
        }
    }
    for idx in 0..tail_entries.len() {
        if selected_indices.len() >= 16 {
            break;
        }
        if used_idx.insert(idx) {
            selected_indices.push(idx);
        }
    }

    let window = selected_indices.len();
    let mut entry_by_track: HashMap<String, Vec<u64>> = HashMap::with_capacity(window);
    let mut pool_candidates: Vec<MixCandidateInput> = Vec::with_capacity(window);
    for (pos, &tail_idx) in selected_indices.iter().enumerate() {
        let e = &tail_entries[tail_idx];
        let tr = by_id.get(e.track_id.as_str()).copied();
        let analysis = analysis_v2.get_cached(&e.track_id);
        pool_candidates.push(MixCandidateInput {
            track_id: e.track_id.clone(),
            artist: tr.map(|t| t.artist.clone()).unwrap_or_default(),
            original_index: pos as u32,
            analysis,
            duration_sec: tr.map(|t| t.duration as f64).unwrap_or(180.0),
            is_manual_pinned: e.is_manual_pinned,
            deferred_count: 0,
        });
        entry_by_track
            .entry(e.track_id.clone())
            .or_default()
            .push(e.entry_id);
    }

    let req = SmartQueueRequest {
        current_track_id: cur.id.clone(),
        current_artist: cur.artist.clone(),
        current_analysis: cur_analysis,
        current_duration_sec: cur.duration as f64,
        candidates: pool_candidates,
        recent_artists,
        recent_track_ids: recent_track_ids.clone(),
        settings,
        weights: None,
        window_size: window as u32,
        lookahead_depth: 3,
        account_epoch,
        queue_generation: tl.queue_generation,
        is_protected_context: player.playback_context.is_wave(),
    };

    let (first_decision, mut chained_ids, total_plan_us) =
        plan_smart_queue_chain(&req, 10, quota.unexplored_cadence, mix_seed);

    let mut effective_reason = first_decision.selection_reason.clone();
    if first_decision.fallback_reason.is_some() {
        // Never leave Original order when Smart Mix lacks analysis: use seeded history-aware shuffle
        let mut pinned_ids: Vec<String> = Vec::new();
        let mut fresh_ids: Vec<String> = Vec::new();
        let mut recent_ids: Vec<String> = Vec::new();
        for e in tail_entries {
            if e.is_manual_pinned {
                pinned_ids.push(e.track_id.clone());
            } else if recent_track_ids.iter().any(|r| r == &e.track_id) {
                recent_ids.push(e.track_id.clone());
            } else {
                fresh_ids.push(e.track_id.clone());
            }
        }
        flowly_core::smart_queue::shuffle::fisher_yates_shuffle(&mut fresh_ids, mix_seed);
        flowly_core::smart_queue::shuffle::fisher_yates_shuffle(
            &mut recent_ids,
            mix_seed ^ 0x9E37_79B9_7F4A_7C15,
        );
        chained_ids = pinned_ids;
        chained_ids.extend(fresh_ids);
        chained_ids.extend(recent_ids);
        effective_reason = "Seeded history-aware shuffle (analysis unavailable)".to_string();
    }

    // Map chained_ids back to entry_ids for apply_smart_queue_reorder
    let mut reordered_entry_ids = Vec::with_capacity(chained_ids.len());
    if first_decision.fallback_reason.is_some() {
        let mut all_tail_by_track: HashMap<&str, Vec<u64>> = HashMap::with_capacity(tail_entries.len());
        for e in tail_entries {
            all_tail_by_track.entry(e.track_id.as_str()).or_default().push(e.entry_id);
        }
        for tid in &chained_ids {
            if let Some(ids) = all_tail_by_track.get_mut(tid.as_str()) {
                if !ids.is_empty() {
                    reordered_entry_ids.push(ids.remove(0));
                }
            }
        }
    } else {
        for tid in &chained_ids {
            if let Some(ids) = entry_by_track.get_mut(tid) {
                if !ids.is_empty() {
                    reordered_entry_ids.push(ids.remove(0));
                }
            }
        }
    }
    let applied = tl.apply_smart_queue_reorder(tl.queue_generation, &reordered_entry_ids);
    let after_top_10: Vec<String> = tl.entries[mutable_start..]
        .iter()
        .take(10)
        .map(|e| e.track_id.clone())
        .collect();
    let changed_positions_count = before_top_10
        .iter()
        .zip(after_top_10.iter())
        .filter(|(a, b)| a != b)
        .count();
    let no_reorder_reason = if changed_positions_count == 0 {
        first_decision
            .fallback_reason
            .clone()
            .or_else(|| if !applied { Some("Reorder rejected by timeline guard".to_string()) } else { Some("Upcoming order already optimal".to_string()) })
    } else {
        None
    };

    Some(SmartQueueDiagnostics {
        order_mode: order_mode_label(player.order_mode).to_string(),
        context_key: player.playback_context.context_key(),
        collection_size: tl.unshuffled_entries.len(),
        queue_size: player.queue.len(),
        music_index_coverage_pct: coverage_pct,
        analyzed_tracks_in_queue: analyzed_in_queue,
        candidate_count: first_decision.candidate_count,
        analyzed_candidate_count: first_decision.analyzed_candidate_count,
        selected_track_id: first_decision.selected_track_id,
        selection_reason: effective_reason,
        bpm_compat_score: first_decision.selected_score.as_ref().map(|s| s.tempo_score),
        harmonic_compat_score: first_decision.selected_score.as_ref().map(|s| s.harmonic_score),
        predicted_strategy: first_decision
            .selected_score
            .as_ref()
            .map(|s| format!("{:?}", s.predicted_strategy)),
        fallback_reason: first_decision.fallback_reason,
        planning_time_us: total_plan_us,
        queue_revision: player.queue_revision,
        before_top_10,
        after_top_10,
        changed_positions_count,
        no_reorder_reason,
        seed: Some(mix_seed),
        history_penalty: Some(first_decision.selected_history_penalty),
        near_tie_count: Some(first_decision.near_tie_count),
        near_tie_selected: Some(first_decision.near_tie_selected),
        compatibility_score: first_decision.selected_score.as_ref().map(|s| s.total_score),
    })
}

pub fn record_smart_mix_decision(
    recorders: &std::sync::Mutex<crate::diagnostics_recorders::DiagnosticsRecorders>,
    player: &PlayerState,
    collection_size: usize,
    diag: &SmartQueueDiagnostics,
) {
    let Ok(mut drec) = recorders.lock() else {
        return;
    };
    let now_ms_q = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let sel_id = diag.selected_track_id.clone();
    let sel_tr = sel_id
        .as_deref()
        .and_then(|id| player.queue.iter().find(|t| t.id == id));
    let bucket = match diag.compatibility_score {
        Some(sc) if diag.analyzed_candidate_count > 0 => {
            if sc >= 70.0 {
                "analyzed_compatible"
            } else {
                "analyzed_incompatible"
            }
        }
        _ => "unknown",
    };
    drec.record_queue_event(crate::diagnostics_recorders::QueueEvent {
        timestamp_ms: now_ms_q,
        event_kind: "smart_mix_decision".to_string(),
        collection_id: player.playback_context.context_key(),
        collection_size,
        loaded_count: player.queue.len(),
        order_mode: order_mode_label(player.order_mode).to_string(),
        seed: diag.seed,
        queue_revision: player.queue_revision,
        queue_generation: player.queue_generation,
        selected_track_id: sel_id,
        selected_title: sel_tr.map(|t| t.title.clone()),
        selected_artist: sel_tr.map(|t| t.artist.clone()),
        selection_reason: Some(diag.selection_reason.clone()),
        analyzed_pool_size: Some(diag.analyzed_candidate_count as usize),
        unexplored_pool_size: Some(
            (diag.candidate_count as usize).saturating_sub(diag.analyzed_candidate_count as usize),
        ),
        compatibility_score: diag.compatibility_score,
        history_penalty: diag.history_penalty,
        near_tie_count: diag.near_tie_count.map(|n| n as usize),
        near_tie_selected: diag.near_tie_selected,
        music_index_coverage_pct: Some(diag.music_index_coverage_pct),
        unexplored_ratio_pct: Some(100.0 - diag.music_index_coverage_pct),
        is_repeat: false,
        is_unexplored: diag.analyzed_candidate_count == 0,
        compatibility_bucket: bucket.to_string(),
        current_track_id: player.current_track.as_ref().map(|t| t.id.clone()),
        planned_next_track_id: diag.after_top_10.first().cloned(),
        actual_next_track_id: None,
    });
}

pub async fn build_timeline_for_queue(
    state: &AppState,
    player: &mut PlayerState,
    current_track: &Track,
    play_history: &[Track],
) {
    if player.playback_context.is_wave() {
        *state.timeline.write().await = None;
        return;
    }
    let (account_key, account_epoch) = {
        let reg = state.registry.read().await;
        (reg.yandex.account_scope(), reg.yandex.auth_epoch())
    };
    let ids: Vec<String> = player.queue.iter().map(|t| t.id.clone()).collect();
    let mut tl = PlaybackTimeline::new(
        account_key,
        &ids,
        to_timeline_order(player.order_mode),
        make_seed(player.queue_revision),
    );
    tl.repeat_mode = to_timeline_repeat(player.repeat);
    let _ = tl.jump_to_track_id(&current_track.id);
    // Keep current track at front if Shuffle/SmartMix was initialized fresh
    if player.order_mode != PlaybackOrderMode::Original && tl.current_index > 0 {
        let cur_entry = tl.entries.remove(tl.current_index);
        tl.entries.insert(0, cur_entry);
        tl.current_index = 0;
        tl.committed_frontier = 0;
    }
    let effects = state.effects.read().await.clone();
    let diag = apply_smart_mix_on_timeline(
        &mut tl,
        player,
        play_history,
        &state.analysis_v2,
        &effects,
        account_epoch,
    );
    sync_player_from_timeline(player, &tl, &state.queue_entry_seq);
    if let Some(mut d) = diag {
        d.queue_revision = player.queue_revision;
        if let Ok(mut slot) = state.smart_queue_diag.lock() {
            *slot = Some(d);
        }
    }
    *state.timeline.write().await = Some(tl);
}

pub async fn apply_order_mode(
    state: &AppState,
    mode: PlaybackOrderMode,
) -> Result<PlayerState, String> {
    let wave_on = *state.wave_active.read().await;
    if wave_on {
        let mut player = state.player.write().await;
        player.shuffle = false;
        player.order_mode = PlaybackOrderMode::Original;
        player.shuffle_order.clear();
        state.shuffle_bag.write().await.clear();
        *state.timeline.write().await = None;
        return Ok(player.clone());
    }

    let (account_key, account_epoch) = {
        let reg = state.registry.read().await;
        (reg.yandex.account_scope(), reg.yandex.auth_epoch())
    };
    let persistent_hist = {
        let vault = state.vault.read().await;
        vault.data.recent_history_by_account.get(&account_key).cloned()
    };
    let hist = state.play_history.read().await.clone();
    let effects = state.effects.read().await.clone();

    let (snapshot, tl_to_save) = {
        let mut player = state.player.write().await;
        player.order_mode = mode;
        player.shuffle = mode != PlaybackOrderMode::Original;

        let mut tl_guard = state.timeline.write().await;
        if tl_guard.is_none() && !player.queue.is_empty() {
            let ids: Vec<String> = player.queue.iter().map(|t| t.id.clone()).collect();
            let mut fresh = PlaybackTimeline::new(
                account_key.clone(),
                &ids,
                TimelineOrderMode::Original,
                make_seed(player.queue_revision),
            );
            fresh.repeat_mode = to_timeline_repeat(player.repeat);
            if let Some(ref cur) = player.current_track {
                let _ = fresh.jump_to_track_id(&cur.id);
            }
            *tl_guard = Some(fresh);
        }

        if let Some(ref mut tl) = *tl_guard {
            tl.repeat_mode = to_timeline_repeat(player.repeat);
            let target = to_timeline_order(mode);
            let seed = make_seed(player.queue_revision);
            if target == TimelineOrderMode::SmartMix && tl.order_mode == TimelineOrderMode::Original
            {
                // Keep current prefix intact; Smart Mix optimizes uncommitted tail
                tl.set_order_mode(target, seed);
            } else {
                tl.set_order_mode(target, seed);
            }
            let diag = apply_smart_mix_on_timeline_with_history(
                tl,
                &player,
                &hist,
                persistent_hist.as_ref(),
                &state.analysis_v2,
                &effects,
                account_epoch,
            );
            sync_player_from_timeline(&mut player, tl, &state.queue_entry_seq);
            if let Ok(mut drec) = state.diagnostics_recorders.lock() {
                let now_ms_q = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0);
                drec.record_queue_event(crate::diagnostics_recorders::QueueEvent {
                    timestamp_ms: now_ms_q,
                    event_kind: "mode_change".to_string(),
                    collection_id: player.playback_context.context_key(),
                    collection_size: tl.unshuffled_entries.len(),
                    loaded_count: player.queue.len(),
                    order_mode: order_mode_label(mode).to_string(),
                    seed: Some(seed),
                    queue_revision: player.queue_revision,
                    queue_generation: player.queue_generation,
                    selected_track_id: diag.as_ref().and_then(|d| d.selected_track_id.clone()),
                    selected_title: None,
                    selected_artist: None,
                    selection_reason: diag.as_ref().map(|d| d.selection_reason.clone()),
                    analyzed_pool_size: diag.as_ref().map(|d| d.analyzed_candidate_count as usize),
                    unexplored_pool_size: diag
                        .as_ref()
                        .map(|d| (d.candidate_count as usize).saturating_sub(d.analyzed_candidate_count as usize)),
                    compatibility_score: None,
                    history_penalty: None,
                    near_tie_count: None,
                    near_tie_selected: None,
                    music_index_coverage_pct: diag.as_ref().map(|d| d.music_index_coverage_pct),
                    unexplored_ratio_pct: diag.as_ref().map(|d| 100.0 - d.music_index_coverage_pct),
                    is_repeat: false,
                    is_unexplored: false,
                    compatibility_bucket: "unknown".to_string(),
                    current_track_id: player.current_track.as_ref().map(|t| t.id.clone()),
                    planned_next_track_id: diag.as_ref().and_then(|d| d.after_top_10.first().cloned()),
                    actual_next_track_id: None,
                });
            }
            if let Some(mut d) = diag {
                d.queue_revision = player.queue_revision;
                record_smart_mix_decision(
                    &state.diagnostics_recorders,
                    &player,
                    tl.unshuffled_entries.len(),
                    &d,
                );
                if let Ok(mut slot) = state.smart_queue_diag.lock() {
                    *slot = Some(d);
                }
            } else if let Ok(mut slot) = state.smart_queue_diag.lock() {
                *slot = Some(SmartQueueDiagnostics {
                    order_mode: order_mode_label(mode).to_string(),
                    context_key: player.playback_context.context_key(),
                    collection_size: tl.unshuffled_entries.len(),
                    queue_size: player.queue.len(),
                    selection_reason: format!("Switched mode to {}", order_mode_label(mode)),
                    queue_revision: player.queue_revision,
                    ..Default::default()
                });
            }
        }
        (player.clone(), tl_guard.clone())
    };

    {
        let mut vault = state.vault.write().await;
        vault.data.order_mode = Some(snapshot.order_mode);
        vault.data.shuffle = Some(snapshot.shuffle);
        vault.data.last_queue = snapshot.queue.iter().take(2500).cloned().collect();
        vault.data.timeline_state = tl_to_save;
        let _ = vault.save();
    }
    Ok(snapshot)
}

pub async fn append_partial_collection_tracks(
    state: &AppState,
    new_tracks: Vec<Track>,
    expected_generation: Option<u64>,
) -> Result<PlayerState, String> {
    if new_tracks.is_empty() {
        return Ok(state.player.read().await.clone());
    }
    let wave_on = *state.wave_active.read().await;
    if wave_on {
        return Ok(state.player.read().await.clone());
    }
    let (account_key, account_epoch) = {
        let reg = state.registry.read().await;
        (reg.yandex.account_scope(), reg.yandex.auth_epoch())
    };
    let persistent_hist = {
        let vault = state.vault.read().await;
        vault.data.recent_history_by_account.get(&account_key).cloned()
    };
    let hist = state.play_history.read().await.clone();
    let effects = state.effects.read().await.clone();

    let (snapshot, tl_to_save) = {
        let mut player = state.player.write().await;
        if expected_generation.is_some_and(|g| g != player.queue_generation) {
            return Ok(player.clone());
        }
        let existing_ids: HashSet<String> = player.queue.iter().map(|t| t.id.clone()).collect();
        let mut added_ids = Vec::new();
        for t in new_tracks {
            if !existing_ids.contains(&t.id) {
                added_ids.push(t.id.clone());
                player.queue.push(t);
            }
        }
        let mut tl_guard = state.timeline.write().await;
        if let Some(ref mut tl) = *tl_guard {
            if !added_ids.is_empty() {
                let _ = tl.append_paginated_tracks(&added_ids, make_seed(player.queue_revision));
                let diag = apply_smart_mix_on_timeline_with_history(
                    tl,
                    &player,
                    &hist,
                    persistent_hist.as_ref(),
                    &state.analysis_v2,
                    &effects,
                    account_epoch,
                );
                sync_player_from_timeline(&mut player, tl, &state.queue_entry_seq);
                if let Ok(mut drec) = state.diagnostics_recorders.lock() {
                    let now_ms_q = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_millis() as u64)
                        .unwrap_or(0);
                    drec.record_queue_event(crate::diagnostics_recorders::QueueEvent {
                        timestamp_ms: now_ms_q,
                        event_kind: "pagination_append".to_string(),
                        collection_id: player.playback_context.context_key(),
                        collection_size: tl.unshuffled_entries.len(),
                        loaded_count: player.queue.len(),
                        order_mode: order_mode_label(player.order_mode).to_string(),
                        seed: None,
                        queue_revision: player.queue_revision,
                        queue_generation: player.queue_generation,
                        selected_track_id: None,
                        selected_title: None,
                        selected_artist: None,
                        selection_reason: Some(format!("Appended {} paginated tracks", added_ids.len())),
                        analyzed_pool_size: diag.as_ref().map(|d| d.analyzed_candidate_count as usize),
                        unexplored_pool_size: diag
                            .as_ref()
                            .map(|d| (d.candidate_count as usize).saturating_sub(d.analyzed_candidate_count as usize)),
                        compatibility_score: None,
                        history_penalty: None,
                        near_tie_count: None,
                        near_tie_selected: None,
                        music_index_coverage_pct: diag.as_ref().map(|d| d.music_index_coverage_pct),
                        unexplored_ratio_pct: diag.as_ref().map(|d| 100.0 - d.music_index_coverage_pct),
                        is_repeat: false,
                        is_unexplored: false,
                        compatibility_bucket: "unknown".to_string(),
                        current_track_id: player.current_track.as_ref().map(|t| t.id.clone()),
                        planned_next_track_id: diag.as_ref().and_then(|d| d.after_top_10.first().cloned()),
                        actual_next_track_id: None,
                    });
                }
                if let Some(mut d) = diag {
                    d.queue_revision = player.queue_revision;
                    record_smart_mix_decision(
                        &state.diagnostics_recorders,
                        &player,
                        tl.unshuffled_entries.len(),
                        &d,
                    );
                    if let Ok(mut slot) = state.smart_queue_diag.lock() {
                        *slot = Some(d);
                    }
                }
            }
        }
        (player.clone(), tl_guard.clone())
    };

    {
        let mut vault = state.vault.write().await;
        vault.data.last_queue = snapshot.queue.iter().take(2500).cloned().collect();
        vault.data.timeline_state = tl_to_save;
        let _ = vault.save();
    }
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flowly_core::audio_analyzer::{
        AnalysisReliability, AudioAnalysisV2, TrackPhraseSegment, AUDIO_ANALYSIS_SCHEMA_VERSION,
    };
    use flowly_core::models::SourceKind;
    use std::time::Instant;

    fn make_track(i: usize) -> Track {
        Track {
            id: format!("ym:t{i}"),
            source: SourceKind::Yandex,
            title: format!("Track {i}"),
            artist: format!("Artist {}", i % 40),
            album: format!("Album {}", i % 15),
            artwork: String::new(),
            duration: 180,
            genre: None,
            release_year: None,
            playback_url: None,
            external_url: format!("https://music.yandex.ru/track/{i}"),
            audio_quality: Some("MP3 320".into()),
            rating: None,
            accent_color: "#ffffff".into(),
            background_video_url: None,
            version: None,
            disc: None,
        }
    }

    fn make_analysis(id: &str, bpm: f64, camelot: &str, energy: f64) -> AudioAnalysisV2 {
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
            bpm_confidence: 0.9,
            bpm_reliability: AnalysisReliability::Reliable,
            tempo_stability: 0.94,
            head_tempo_stability: 0.94,
            tail_tempo_stability: 0.94,
            half_double_ambiguous: false,
            beat_grid_sec: beats,
            downbeats_sec: downbeats.clone(),
            first_downbeat_sec: downbeats.first().copied(),
            beat_grid_confidence: 0.9,
            downbeat_confidence: 0.9,
            beat_grid_reliability: AnalysisReliability::Reliable,
            key_name: Some(format!("Key {camelot}")),
            camelot_key: Some(camelot.to_string()),
            key_confidence: 0.85,
            key_reliability: AnalysisReliability::Reliable,
            integrated_lufs: Some(-14.0),
            loudness_range_lu: Some(6.0),
            sample_peak_db: Some(-1.0),
            loudness_reliability: AnalysisReliability::Reliable,
            waveform_overview: vec![0.5; 64],
            waveform_detail: vec![0.5; 256],
            head_peaks: vec![0.5; 80],
            tail_peaks: vec![0.5; 80],
            energy_curve: vec![energy as f32; 16],
            average_energy: energy,
            head_vocal: 0.15,
            tail_vocal: 0.15,
            phrases: vec![
                TrackPhraseSegment { start_sec: 0.0, end_sec: 12.0, energy: 0.35, label: "intro".into(), vocal_density: 0.1, vocal_confidence: 0.6, confidence: 0.7, repetition_score: 0.0 },
                TrackPhraseSegment { start_sec: 12.0, end_sec: 165.0, energy: energy as f32, label: "chorus".into(), vocal_density: 0.4, vocal_confidence: 0.6, confidence: 0.8, repetition_score: 0.7 },
                TrackPhraseSegment { start_sec: 165.0, end_sec: dur, energy: 0.3, label: "outro".into(), vocal_density: 0.1, vocal_confidence: 0.6, confidence: 0.7, repetition_score: 0.0 },
            ],
            head_cue_sec: 1.0,
            tail_cue_sec: 166.0,
            cue_reliability: AnalysisReliability::Reliable,
            limitations: Vec::new(),
        }
    }

    #[test]
    fn benchmark_timeline_and_smart_queue_scaling() {
        for size in [100usize, 500, 1000, 3168, 10000] {
            let tracks: Vec<Track> = (0..size).map(make_track).collect();
            let ids: Vec<String> = tracks.iter().map(|t| t.id.clone()).collect();
            let t0 = Instant::now();
            let mut tl = PlaybackTimeline::new("ym_bench", &ids, TimelineOrderMode::Shuffle, 42);
            tl.set_order_mode(TimelineOrderMode::SmartMix, 43);

            let candidates: Vec<MixCandidateInput> = tl.entries[1..17.min(tl.entries.len())]
                .iter()
                .enumerate()
                .map(|(i, e)| MixCandidateInput {
                    track_id: e.track_id.clone(),
                    artist: format!("Artist {}", i % 10),
                    original_index: i as u32,
                    analysis: Some(make_analysis(&e.track_id, 120.0 + (i % 6) as f64, "8A", 0.65)),
                    duration_sec: 180.0,
                    is_manual_pinned: false,
                    deferred_count: 0,
                })
                .collect();

            let decision = plan_smart_queue(&SmartQueueRequest {
                current_track_id: tl.entries[0].track_id.clone(),
                current_artist: "Artist 0".into(),
                current_analysis: Some(make_analysis(&tl.entries[0].track_id, 122.0, "8A", 0.68)),
                current_duration_sec: 180.0,
                candidates,
                recent_artists: vec![],
                recent_track_ids: vec![],
                settings: AutoMixSettingsInput {
                    enabled: true,
                    smart_automix_enabled: true,
                    preferred_crossfade_sec: 5.0,
                    target_lufs: -14.0,
                    preserve_pitch_tempo_sync: true,
                    max_tempo_shift_ratio: 0.06,
                    timeline_mode: Default::default(),
                },
                weights: None,
                window_size: 16,
                lookahead_depth: 3,
                account_epoch: 1,
                queue_generation: tl.queue_generation,
                is_protected_context: false,
            });
            let elapsed_us = t0.elapsed().as_micros();
            assert!(decision.selected_track_id.is_some());
            assert_eq!(tl.entries.len(), size);
            let unique: HashSet<&str> = tl.entries.iter().map(|e| e.track_id.as_str()).collect();
            assert_eq!(unique.len(), size);
            println!("BENCHMARK size={size}: total_us={elapsed_us} plan_us={}", decision.planning_time_us);
        }
    }

    #[test]
    fn mode_switch_preserves_current_track_and_rebuilds_only_future_tail() {
        let tracks: Vec<Track> = (0..12).map(make_track).collect();
        let ids: Vec<String> = tracks.iter().map(|t| t.id.clone()).collect();
        let mut tl = PlaybackTimeline::new("ym_1", &ids, TimelineOrderMode::Original, 10);
        let t0 = tl.current().unwrap().track_id.clone();
        let t1 = tl.next(false).unwrap().track_id.clone();
        let t2 = tl.next(false).unwrap().track_id.clone();

        // Switch to Shuffle at index 2 -> played history [t0, t1] and current t2 must NOT change!
        tl.set_order_mode(TimelineOrderMode::Shuffle, 99);
        assert_eq!(tl.entries[0].track_id, t0);
        assert_eq!(tl.entries[1].track_id, t1);
        assert_eq!(tl.current().unwrap().track_id, t2);
        assert_eq!(tl.entries.len(), 12);

        // Switch back to Original -> prefix preserved, tail restored to original order
        tl.set_order_mode(TimelineOrderMode::Original, 100);
        assert_eq!(tl.current().unwrap().track_id, t2);
        assert_eq!(tl.entries[3].track_id, "ym:t3");
    }

    #[test]
    fn mode_switch_preserves_playback_url_playing_state_and_position() {
        let mut tracks: Vec<Track> = (0..10).map(make_track).collect();
        // Queue tracks do not carry resolved playback_url (only current_track does)
        for t in &mut tracks {
            t.playback_url = None;
        }
        let mut active_track = tracks[2].clone();
        active_track.playback_url = Some("https://cdn.example.invalid/active.mp3".to_string());

        let ids: Vec<String> = tracks.iter().map(|t| t.id.clone()).collect();
        let mut tl = PlaybackTimeline::new("ym_1", &ids, TimelineOrderMode::Original, 10);
        let _ = tl.jump_to_track_id(&active_track.id);

        let mut player = PlayerState {
            current_track: Some(active_track.clone()),
            is_playing: true,
            position_sec: 47,
            volume: 85,
            shuffle: false,
            order_mode: PlaybackOrderMode::Original,
            repeat: RepeatMode::All,
            queue: tracks,
            ..Default::default()
        };
        let seq = AtomicU64::new(1);

        for mode in [
            PlaybackOrderMode::Shuffle,
            PlaybackOrderMode::SmartMix,
            PlaybackOrderMode::Original,
        ] {
            player.order_mode = mode;
            tl.set_order_mode(to_timeline_order(mode), 99);
            sync_player_from_timeline(&mut player, &tl, &seq);

            let cur = player.current_track.as_ref().expect("current_track");
            assert_eq!(cur.id, active_track.id);
            assert_eq!(
                cur.playback_url.as_deref(),
                Some("https://cdn.example.invalid/active.mp3"),
                "active playback_url must never be wiped on mode switch ({mode:?})"
            );
            assert!(player.is_playing);
            assert_eq!(player.position_sec, 47);
            assert_eq!(player.volume, 85);
        }
    }

    #[test]
    fn smart_mix_reorders_queue_with_compatible_analyzed_tracks_from_music_index() {
        let dir = std::env::temp_dir().join(format!(
            "flowly_pc6_smart_mix_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(1)
        ));
        let coord = crate::analysis_v2::AnalysisCoordinator::new(&dir);

        // 25 tracks: current is 122 BPM / 8A; incompatible tracks sit at positions 1..18,
        // while compatible 122 BPM / 8A tracks sit deep at positions 19, 20, 21!
        let tracks: Vec<Track> = (0..25).map(make_track).collect();
        let ids: Vec<String> = tracks.iter().map(|t| t.id.clone()).collect();
        coord.insert_test_analysis(&make_analysis("ym:t0", 122.0, "8A", 0.65));
        for i in 1..19 {
            coord.insert_test_analysis(&make_analysis(
                &tracks[i].id,
                85.0 + (i % 5) as f64,
                "2B",
                0.25,
            ));
        }
        for i in 19..22 {
            coord.insert_test_analysis(&make_analysis(&tracks[i].id, 122.0, "8A", 0.66));
        }

        let mut tl = PlaybackTimeline::new("ym_1", &ids, TimelineOrderMode::Original, 1);
        let mut player = PlayerState {
            current_track: Some(tracks[0].clone()),
            is_playing: true,
            order_mode: PlaybackOrderMode::SmartMix,
            queue: tracks.clone(),
            ..Default::default()
        };
        tl.set_order_mode(TimelineOrderMode::SmartMix, 2);

        let diag = apply_smart_mix_on_timeline(
            &mut tl,
            &player,
            &[],
            &coord,
            &flowly_core::models::AudioEffectsConfig::default(),
            1,
        )
        .expect("diagnostics");
        sync_player_from_timeline(&mut player, &tl, &AtomicU64::new(1));

        assert!(diag.changed_positions_count > 0, "Smart Mix must reorder future queue");
        assert!(diag.analyzed_candidate_count > 0);
        // Compatible deep tracks (19..22) must be promoted to the front of upNext!
        assert!(
            ["ym:t19", "ym:t20", "ym:t21"].contains(&player.queue[1].id.as_str()),
            "expected compatible track at pos 1, got {}",
            player.queue[1].id
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn partial_collection_append_does_not_overwrite_played_prefix() {
        let ids: Vec<String> = (0..5).map(|i| format!("ym:t{i}")).collect();
        let mut tl = PlaybackTimeline::new("ym_1", &ids, TimelineOrderMode::Shuffle, 7);
        let first = tl.current().unwrap().track_id.clone();
        let second = tl.next(false).unwrap().track_id.clone();
        let added = tl.append_paginated_tracks(
            &["ym:t5".into(), "ym:t6".into(), "ym:t7".into()],
            77,
        );
        assert_eq!(added, 3);
        assert_eq!(tl.entries.len(), 8);
        assert_eq!(tl.entries[0].track_id, first);
        assert_eq!(tl.entries[1].track_id, second);
    }

    #[test]
    fn missing_analysis_uses_honest_fallback_without_dropping_tracks() {
        let tracks: Vec<Track> = (0..8).map(make_track).collect();
        let ids: Vec<String> = tracks.iter().map(|t| t.id.clone()).collect();
        let tl = PlaybackTimeline::new("ym_1", &ids, TimelineOrderMode::SmartMix, 11);
        let candidates: Vec<MixCandidateInput> = tl.entries[1..]
            .iter()
            .enumerate()
            .map(|(i, e)| MixCandidateInput {
                track_id: e.track_id.clone(),
                artist: format!("Artist {i}"),
                original_index: i as u32,
                analysis: None,
                duration_sec: 180.0,
                is_manual_pinned: false,
                deferred_count: 0,
            })
            .collect();
        let decision = plan_smart_queue(&SmartQueueRequest {
            current_track_id: tl.entries[0].track_id.clone(),
            current_artist: "Artist 0".into(),
            current_analysis: None,
            current_duration_sec: 180.0,
            candidates,
            recent_artists: vec![],
            recent_track_ids: vec![],
            settings: AutoMixSettingsInput {
                enabled: true,
                smart_automix_enabled: true,
                preferred_crossfade_sec: 5.0,
                target_lufs: -14.0,
                preserve_pitch_tempo_sync: true,
                max_tempo_shift_ratio: 0.06,
                timeline_mode: Default::default(),
            },
            weights: None,
            window_size: 16,
            lookahead_depth: 3,
            account_epoch: 1,
            queue_generation: tl.queue_generation,
            is_protected_context: false,
        });
        assert!(decision.fallback_reason.is_some());
        assert_eq!(decision.reordered_track_ids.len(), 7);
    }

    #[test]
    fn mixed_window_and_persistent_history_prevent_repeat_and_include_unexplored() {
        let dir = std::env::temp_dir().join(format!(
            "flowly_pc64_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let coord = crate::analysis_v2::AnalysisCoordinator::new(&dir);
        let mut tracks: Vec<Track> = (0..40).map(make_track).collect();
        tracks[0].playback_url = Some("http://127.0.0.1:9999/active".into());
        // Analyze 20 tracks (50% coverage), leaving 20..40 unexplored
        for i in 0..20 {
            coord.insert_test_analysis(&make_analysis(&format!("ym:t{i}"), 124.0, "8A", 0.65));
        }

        let ids: Vec<String> = tracks.iter().map(|t| t.id.clone()).collect();
        let mut tl = PlaybackTimeline::new("ym_1", &ids, TimelineOrderMode::SmartMix, 123);
        let mut player = PlayerState {
            current_track: Some(tracks[0].clone()),
            queue: tracks.clone(),
            order_mode: PlaybackOrderMode::SmartMix,
            shuffle: true,
            ..Default::default()
        };
        let mut hist = flowly_core::smart_queue::AccountRecentHistory::new("ym_1");
        hist.record_play("ym:t1", "Artist 1", 1000, 200);
        hist.record_play("ym:t2", "Artist 2", 1001, 200);

        let diag = apply_smart_mix_on_timeline_with_history(
            &mut tl,
            &player,
            &[],
            Some(&hist),
            &coord,
            &flowly_core::models::AudioEffectsConfig::default(),
            1,
        )
        .expect("diag");
        sync_player_from_timeline(&mut player, &tl, &AtomicU64::new(1));

        // 1. Active playback_url preserved
        assert_eq!(
            player.current_track.as_ref().and_then(|t| t.playback_url.as_deref()),
            Some("http://127.0.0.1:9999/active")
        );
        // 2. Unexplored tracks (ym:t20..39) actually appear in the top 10 upcoming queue
        let unexplored_in_top10 = diag
            .after_top_10
            .iter()
            .filter(|id| {
                id.strip_prefix("ym:t")
                    .and_then(|n| n.parse::<usize>().ok())
                    .is_some_and(|n| n >= 20)
            })
            .count();
        assert!(unexplored_in_top10 >= 1, "expected unexplored track in top 10, got {:?}", diag.after_top_10);
        // 3. Protected next entry is not overwritten by subsequent Smart Mix replan
        let next_before = tl.entries[1].track_id.clone();
        tl.protect_next_entry();
        let _ = apply_smart_mix_on_timeline_with_history(
            &mut tl,
            &player,
            &[],
            Some(&hist),
            &coord,
            &flowly_core::models::AudioEffectsConfig::default(),
            1,
        );
        assert_eq!(tl.entries[1].track_id, next_before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn regression_3176_tracks_10_analyzed_incompatible_and_repeated_smart_mix() {
        let dir = std::env::temp_dir().join(format!(
            "flowly_pc65_3176_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let coord = crate::analysis_v2::AnalysisCoordinator::new(&dir);
        let tracks: Vec<Track> = (0..3176).map(make_track).collect();
        // Only 10 analyzed tracks (0.3% coverage): current t0 = 124 BPM / 8A,
        // and 9 incompatible analyzed tracks at t1..t9 = 80 BPM / 2B.
        coord.insert_test_analysis(&make_analysis("ym:t0", 124.0, "8A", 0.70));
        for i in 1..10 {
            coord.insert_test_analysis(&make_analysis(&format!("ym:t{i}"), 80.0, "2B", 0.30));
        }

        let ids: Vec<String> = tracks.iter().map(|t| t.id.clone()).collect();
        let mut tl = PlaybackTimeline::new("ym_1", &ids, TimelineOrderMode::Original, 42);
        let mut player = PlayerState {
            current_track: Some(tracks[0].clone()),
            queue: tracks.clone(),
            order_mode: PlaybackOrderMode::SmartMix,
            shuffle: true,
            ..Default::default()
        };
        tl.set_order_mode(TimelineOrderMode::SmartMix, 42);
        let diag = apply_smart_mix_on_timeline_with_history(
            &mut tl,
            &player,
            &[],
            None,
            &coord,
            &flowly_core::models::AudioEffectsConfig::default(),
            1,
        )
        .expect("diag");

        // Incompatible analyzed tracks must NOT monopolize the first 10 positions
        let unexplored_in_top10 = diag
            .after_top_10
            .iter()
            .filter(|id| {
                id.strip_prefix("ym:t")
                    .and_then(|n| n.parse::<usize>().ok())
                    .is_some_and(|n| n >= 10)
            })
            .count();
        assert!(
            unexplored_in_top10 >= 5,
            "expected >= 5 unexplored tracks distributed in top 10, got {:?}",
            diag.after_top_10
        );
        assert!(diag.seed.is_some());
        assert!(diag.history_penalty.is_some());
        assert!(diag.near_tie_selected.is_some());

        // Repeated Smart Mix activations when current track has NO analysis must NOT stay Original
        player.current_track = Some(tracks[500].clone());
        let mut tl2 = PlaybackTimeline::new("ym_1", &ids, TimelineOrderMode::Original, 77);
        let _ = tl2.jump_to_track_id("ym:t500");
        tl2.set_order_mode(TimelineOrderMode::SmartMix, 77);
        let diag2 = apply_smart_mix_on_timeline_with_history(
            &mut tl2,
            &player,
            &[],
            None,
            &coord,
            &flowly_core::models::AudioEffectsConfig::default(),
            1,
        )
        .expect("diag2");
        assert!(
            diag2.selection_reason.contains("Seeded history-aware shuffle"),
            "expected seeded shuffle fallback, got {}",
            diag2.selection_reason
        );
        assert!(diag2.changed_positions_count > 0, "must not preserve Original order");

        // Re-activating Original -> SmartMix produces a fresh valid reorder
        tl2.set_order_mode(TimelineOrderMode::Original, 78);
        tl2.set_order_mode(TimelineOrderMode::SmartMix, 79);
        let diag3 = apply_smart_mix_on_timeline_with_history(
            &mut tl2,
            &player,
            &[],
            None,
            &coord,
            &flowly_core::models::AudioEffectsConfig::default(),
            2,
        )
        .expect("diag3");
        assert!(diag3.changed_positions_count > 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
