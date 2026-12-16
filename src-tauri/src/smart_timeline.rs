use std::collections::{HashMap, HashSet};
use std::sync::atomic::AtomicU64;

use flowly_core::models::{PlaybackOrderMode, PlayerState, RepeatMode, Track};
use flowly_core::smart_queue::models::{MixCandidateInput, SmartQueueRequest};
use flowly_core::smart_queue::plan_smart_queue;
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
    if tl.order_mode != TimelineOrderMode::SmartMix || player.playback_context.is_wave() {
        return None;
    }
    let cur = player.current_track.as_ref()?;
    let mutable_start = tl.committed_frontier + 1;
    if tl.current_index < tl.committed_frontier || mutable_start >= tl.entries.len() {
        return Some(SmartQueueDiagnostics {
            order_mode: order_mode_label(player.order_mode).to_string(),
            context_key: player.playback_context.context_key(),
            collection_size: tl.unshuffled_entries.len(),
            queue_size: player.queue.len(),
            selection_reason: "Committed history preserved".to_string(),
            fallback_reason: Some("No uncommitted tail".to_string()),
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
    let window = tail_entries.len().min(16);
    let mut candidates = Vec::with_capacity(window);
    let mut entry_by_track: HashMap<String, Vec<u64>> = HashMap::with_capacity(window);

    for (idx, e) in tail_entries[..window].iter().enumerate() {
        let tr = by_id.get(e.track_id.as_str()).copied();
        let analysis = analysis_v2.get_cached(&e.track_id);
        candidates.push(MixCandidateInput {
            track_id: e.track_id.clone(),
            artist: tr.map(|t| t.artist.clone()).unwrap_or_default(),
            original_index: idx as u32,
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

    let cur_analysis = analysis_v2.get_cached(&cur.id);
    let mut analyzed_in_queue = usize::from(cur_analysis.is_some());
    for t in &player.queue {
        if t.id != cur.id && analysis_v2.get_cached(&t.id).is_some() {
            analyzed_in_queue += 1;
        }
    }
    let coverage_pct = if player.queue.is_empty() {
        0.0
    } else {
        ((analyzed_in_queue as f32 / player.queue.len() as f32) * 100.0 * 10.0).round() / 10.0
    };

    let recent_artists: Vec<String> = play_history
        .iter()
        .rev()
        .take(5)
        .map(|t| t.artist.clone())
        .chain(std::iter::once(cur.artist.clone()))
        .collect();
    let recent_track_ids: Vec<String> = play_history
        .iter()
        .rev()
        .take(25)
        .map(|t| t.id.clone())
        .collect();

    let req = SmartQueueRequest {
        current_track_id: cur.id.clone(),
        current_artist: cur.artist.clone(),
        current_analysis: cur_analysis,
        current_duration_sec: cur.duration as f64,
        candidates,
        recent_artists,
        recent_track_ids,
        settings: AutoMixSettingsInput {
            enabled: effects.crossfade_sec > 0,
            smart_automix_enabled: true,
            preferred_crossfade_sec: effects.crossfade_sec as f64,
            target_lufs: effects.loudness_target_lufs,
            preserve_pitch_tempo_sync: true,
            max_tempo_shift_ratio: 0.06,
        },
        weights: None,
        window_size: window as u32,
        lookahead_depth: 3,
        account_epoch,
        queue_generation: tl.queue_generation,
        is_protected_context: player.playback_context.is_wave(),
    };

    let decision = plan_smart_queue(&req);

    // Map reordered_track_ids back to entry_ids for apply_smart_queue_reorder
    let mut reordered_entry_ids = Vec::with_capacity(decision.reordered_track_ids.len());
    for tid in &decision.reordered_track_ids {
        if let Some(ids) = entry_by_track.get_mut(tid) {
            if !ids.is_empty() {
                reordered_entry_ids.push(ids.remove(0));
            }
        }
    }
    let _ = tl.apply_smart_queue_reorder(tl.queue_generation, &reordered_entry_ids);

    Some(SmartQueueDiagnostics {
        order_mode: order_mode_label(player.order_mode).to_string(),
        context_key: player.playback_context.context_key(),
        collection_size: tl.unshuffled_entries.len(),
        queue_size: player.queue.len(),
        music_index_coverage_pct: coverage_pct,
        analyzed_tracks_in_queue: analyzed_in_queue,
        candidate_count: decision.candidate_count,
        analyzed_candidate_count: decision.analyzed_candidate_count,
        selected_track_id: decision.selected_track_id,
        selection_reason: decision.selection_reason,
        bpm_compat_score: decision.selected_score.as_ref().map(|s| s.tempo_score),
        harmonic_compat_score: decision.selected_score.as_ref().map(|s| s.harmonic_score),
        predicted_strategy: decision
            .selected_score
            .as_ref()
            .map(|s| format!("{:?}", s.predicted_strategy)),
        fallback_reason: decision.fallback_reason,
        planning_time_us: decision.planning_time_us,
        queue_revision: player.queue_revision,
    })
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
            let diag = apply_smart_mix_on_timeline(
                tl,
                &player,
                &hist,
                &state.analysis_v2,
                &effects,
                account_epoch,
            );
            sync_player_from_timeline(&mut player, tl, &state.queue_entry_seq);
            if let Some(mut d) = diag {
                d.queue_revision = player.queue_revision;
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
) -> Result<PlayerState, String> {
    if new_tracks.is_empty() {
        return Ok(state.player.read().await.clone());
    }
    let wave_on = *state.wave_active.read().await;
    if wave_on {
        return Ok(state.player.read().await.clone());
    }
    let account_epoch = {
        let reg = state.registry.read().await;
        reg.yandex.auth_epoch()
    };
    let hist = state.play_history.read().await.clone();
    let effects = state.effects.read().await.clone();

    let (snapshot, tl_to_save) = {
        let mut player = state.player.write().await;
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
                let diag = apply_smart_mix_on_timeline(
                    tl,
                    &player,
                    &hist,
                    &state.analysis_v2,
                    &effects,
                    account_epoch,
                );
                sync_player_from_timeline(&mut player, tl, &state.queue_entry_seq);
                if let Some(mut d) = diag {
                    d.queue_revision = player.queue_revision;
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
                TrackPhraseSegment { start_sec: 0.0, end_sec: 12.0, energy: 0.35, label: "intro".into() },
                TrackPhraseSegment { start_sec: 12.0, end_sec: 165.0, energy: energy as f32, label: "chorus".into() },
                TrackPhraseSegment { start_sec: 165.0, end_sec: dur, energy: 0.3, label: "outro".into() },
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
}
