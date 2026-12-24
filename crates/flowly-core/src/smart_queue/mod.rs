pub mod compatibility;
pub mod models;
pub mod playlist_mix;
pub mod queue_engine;
pub mod shuffle;
pub mod timeline;

pub use models::{
    AccountRecentHistory, CompatibilityWeights, MixCandidateInput, MixCompatibilityScore,
    RecentPlayEntry, SmartQueueDecision, SmartQueueRequest,
};
pub use playlist_mix::{
    plan_playlist_mix, PlaylistMixCandidateInput, PlaylistMixResult, PlaylistMixTransitionSummary,
};
pub use queue_engine::{
    compute_adaptive_window_quota, pick_unexplored_candidate_index, plan_smart_queue,
    plan_smart_queue_chain, AdaptiveWindowQuota,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio_analyzer::{
        AnalysisReliability, AudioAnalysisV2, TrackPhraseSegment, AUDIO_ANALYSIS_SCHEMA_VERSION,
    };
    use crate::transition_planner::{AutoMixSettingsInput, TransitionStrategy};
    use std::collections::HashSet;

    fn default_settings() -> AutoMixSettingsInput {
        AutoMixSettingsInput {
            enabled: true,
            smart_automix_enabled: true,
            preferred_crossfade_sec: 5.0,
            target_lufs: -14.0,
            preserve_pitch_tempo_sync: true,
            max_tempo_shift_ratio: 0.06,
            timeline_mode: Default::default(),
        }
    }

    fn make_analysis(
        id: &str,
        bpm: Option<f64>,
        camelot: Option<&str>,
        energy: f64,
        conf: f64,
    ) -> AudioAnalysisV2 {
        let dur = 180.0;
        let beats: Vec<f64> = if let Some(b) = bpm {
            let step = 60.0 / b;
            (0..((dur / step) as usize))
                .map(|i| (i as f64 * step * 1000.0).round() / 1000.0)
                .collect()
        } else {
            Vec::new()
        };
        let downbeats: Vec<f64> = beats.iter().step_by(4).copied().collect();
        AudioAnalysisV2 {
            schema_version: AUDIO_ANALYSIS_SCHEMA_VERSION,
            track_id: id.to_string(),
            duration_sec: dur,
            sample_rate_hz: 44100,
            channels: 2,
            bpm,
            bpm_confidence: conf,
            bpm_reliability: if bpm.is_some() && conf >= 0.48 {
                AnalysisReliability::Reliable
            } else if bpm.is_some() && conf >= 0.25 {
                AnalysisReliability::LowConfidence
            } else {
                AnalysisReliability::Unavailable
            },
            tempo_stability: 0.92,
            head_tempo_stability: 0.92,
            tail_tempo_stability: 0.92,
            half_double_ambiguous: false,
            beat_grid_sec: beats,
            downbeats_sec: downbeats.clone(),
            first_downbeat_sec: downbeats.first().copied(),
            beat_grid_confidence: conf,
            downbeat_confidence: conf,
            beat_grid_reliability: if bpm.is_some() && conf >= 0.30 {
                AnalysisReliability::Reliable
            } else {
                AnalysisReliability::Unavailable
            },
            key_name: camelot.map(|c| format!("Key {}", c)),
            camelot_key: camelot.map(|s| s.to_string()),
            key_confidence: conf,
            key_reliability: if camelot.is_some() && conf >= 0.35 {
                AnalysisReliability::Reliable
            } else {
                AnalysisReliability::Unavailable
            },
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
            head_vocal: 0.2,
            tail_vocal: 0.2,
            phrases: vec![
                TrackPhraseSegment { start_sec: 0.0, end_sec: 12.0, energy: 0.35, label: "intro".into(), vocal_density: 0.1, vocal_confidence: 0.5, confidence: 0.7, repetition_score: 0.0 },
                TrackPhraseSegment { start_sec: 12.0, end_sec: 165.0, energy: energy as f32, label: "chorus".into(), vocal_density: 0.4, vocal_confidence: 0.5, confidence: 0.7, repetition_score: 0.7 },
                TrackPhraseSegment { start_sec: 165.0, end_sec: dur, energy: 0.3, label: "outro".into(), vocal_density: 0.1, vocal_confidence: 0.5, confidence: 0.7, repetition_score: 0.0 },
            ],
            head_cue_sec: 1.0,
            tail_cue_sec: 166.0,
            cue_reliability: AnalysisReliability::Reliable,
            limitations: Vec::new(),
        }
    }

    fn cand(id: &str, artist: &str, idx: u32, a: Option<AudioAnalysisV2>) -> MixCandidateInput {
        MixCandidateInput {
            track_id: id.to_string(),
            artist: artist.to_string(),
            original_index: idx,
            analysis: a,
            duration_sec: 180.0,
            is_manual_pinned: false,
            deferred_count: 0,
        }
    }

    fn base_req(cur_a: Option<AudioAnalysisV2>, cands: Vec<MixCandidateInput>) -> SmartQueueRequest {
        SmartQueueRequest {
            current_track_id: "cur".into(),
            current_artist: "CurArtist".into(),
            current_analysis: cur_a,
            current_duration_sec: 180.0,
            candidates: cands,
            recent_artists: Vec::new(),
            recent_track_ids: Vec::new(),
            settings: default_settings(),
            weights: None,
            window_size: 12,
            lookahead_depth: 2,
            account_epoch: 1,
            queue_generation: 1,
            is_protected_context: false,
        }
    }

    #[test]
    fn picks_compatible_bpm_over_incompatible_next() {
        let cur = make_analysis("cur", Some(124.0), Some("8A"), 0.65, 0.85);
        let c1 = cand("c1", "A1", 0, Some(make_analysis("c1", Some(90.0), Some("2A"), 0.65, 0.85)));
        let c2 = cand("c2", "A2", 1, Some(make_analysis("c2", Some(125.0), Some("9A"), 0.65, 0.85)));
        let d = plan_smart_queue(&base_req(Some(cur), vec![c1, c2]));

        assert_eq!(d.selected_track_id.as_deref(), Some("c2"));
        assert_eq!(d.reordered_track_ids, vec!["c2", "c1"]);
        assert!(d.selected_score.as_ref().unwrap().total_score > d.original_next_score.as_ref().unwrap().total_score);
    }

    #[test]
    fn half_double_tempo_is_scored_compatible() {
        let cur = make_analysis("cur", Some(170.0), Some("8A"), 0.70, 0.85);
        let c1 = cand("c1", "A1", 0, Some(make_analysis("c1", Some(115.0), Some("8A"), 0.70, 0.85)));
        let c2 = cand("c2", "A2", 1, Some(make_analysis("c2", Some(85.5), Some("8A"), 0.70, 0.85)));
        let d = plan_smart_queue(&base_req(Some(cur), vec![c1, c2]));

        assert_eq!(d.selected_track_id.as_deref(), Some("c2"));
        assert!(d.selected_score.as_ref().unwrap().half_double_matched);
    }

    #[test]
    fn harmonic_compatibility_prefers_camelot_match_when_bpm_equal() {
        let cur = make_analysis("cur", Some(124.0), Some("8A"), 0.65, 0.85);
        let c1 = cand("c1", "A1", 0, Some(make_analysis("c1", Some(124.0), Some("2A"), 0.65, 0.85))); // tritone clash
        let c2 = cand("c2", "A2", 1, Some(make_analysis("c2", Some(124.0), Some("8B"), 0.65, 0.85))); // relative major
        let d = plan_smart_queue(&base_req(Some(cur), vec![c1, c2]));

        assert_eq!(d.selected_track_id.as_deref(), Some("c2"));
        assert!(d.selected_score.unwrap().harmonic_score > 90.0);
    }

    #[test]
    fn energy_progression_prefers_smooth_energy_delta() {
        let cur = make_analysis("cur", Some(124.0), Some("8A"), 0.70, 0.85);
        let c1 = cand("c1", "A1", 0, Some(make_analysis("c1", Some(124.0), Some("8A"), 0.15, 0.85)));
        let c2 = cand("c2", "A2", 1, Some(make_analysis("c2", Some(124.0), Some("8A"), 0.75, 0.85)));
        let d = plan_smart_queue(&base_req(Some(cur), vec![c1, c2]));

        assert_eq!(d.selected_track_id.as_deref(), Some("c2"));
    }

    #[test]
    fn missing_analysis_preserves_original_order_safely() {
        let cur = make_analysis("cur", Some(124.0), Some("8A"), 0.65, 0.85);
        let c1 = cand("c1", "A1", 0, None);
        let c2 = cand("c2", "A2", 1, None);
        let d = plan_smart_queue(&base_req(Some(cur), vec![c1, c2]));

        assert_eq!(d.selected_track_id.as_deref(), Some("c1"));
        assert_eq!(d.reordered_track_ids, vec!["c1", "c2"]);
        assert!(d.fallback_reason.is_some());
    }

    #[test]
    fn low_confidence_reduces_score_and_falls_back_cleanly() {
        let cur = make_analysis("cur", Some(124.0), Some("8A"), 0.65, 0.85);
        let c1 = cand("c1", "A1", 0, Some(make_analysis("c1", Some(124.0), Some("8A"), 0.65, 0.15)));
        let c2 = cand("c2", "A2", 1, Some(make_analysis("c2", Some(124.0), Some("8A"), 0.65, 0.88)));
        let d = plan_smart_queue(&base_req(Some(cur), vec![c1, c2]));

        assert_eq!(d.selected_track_id.as_deref(), Some("c2"));
        assert_eq!(d.selected_score.unwrap().predicted_strategy, TransitionStrategy::PhraseMix);
    }

    #[test]
    fn bounded_window_and_no_lost_or_duplicate_tracks() {
        let cur = make_analysis("cur", Some(124.0), Some("8A"), 0.65, 0.85);
        let mut cands = Vec::new();
        for i in 0..20 {
            let bpm = if i == 18 { 124.0 } else { 90.0 }; // outside window 12!
            cands.push(cand(&format!("c{i}"), &format!("A{i}"), i as u32, Some(make_analysis(&format!("c{i}"), Some(bpm), Some("8A"), 0.65, 0.85))));
        }
        let d = plan_smart_queue(&base_req(Some(cur), cands));
        assert_eq!(d.candidate_count, 12);
        assert_eq!(d.reordered_track_ids.len(), 20);
        let set: HashSet<_> = d.reordered_track_ids.iter().collect();
        assert_eq!(set.len(), 20);
        assert_ne!(d.selected_track_id.as_deref(), Some("c18"));
    }

    #[test]
    fn starvation_protection_eventually_selects_deferred_track() {
        let cur = make_analysis("cur", Some(124.0), Some("8A"), 0.65, 0.85);
        let mut c1 = cand("c1", "A1", 0, Some(make_analysis("c1", Some(90.0), Some("2A"), 0.65, 0.85)));
        c1.deferred_count = 6;
        let c2 = cand("c2", "A2", 1, Some(make_analysis("c2", Some(124.0), Some("8A"), 0.65, 0.85)));
        let d = plan_smart_queue(&base_req(Some(cur), vec![c1, c2]));

        assert_eq!(d.selected_track_id.as_deref(), Some("c1"));
        assert!(d.selection_reason.contains("Anti-starvation"));
    }

    #[test]
    fn manual_play_next_pinned_track_is_preserved() {
        let cur = make_analysis("cur", Some(124.0), Some("8A"), 0.65, 0.85);
        let mut c1 = cand("c1", "A1", 0, Some(make_analysis("c1", Some(90.0), Some("2A"), 0.65, 0.85)));
        c1.is_manual_pinned = true;
        let c2 = cand("c2", "A2", 1, Some(make_analysis("c2", Some(124.0), Some("8A"), 0.65, 0.85)));
        let d = plan_smart_queue(&base_req(Some(cur), vec![c1, c2]));

        assert_eq!(d.selected_track_id.as_deref(), Some("c1"));
        assert!(d.selection_reason.contains("Manual Play Next"));
    }

    #[test]
    fn protected_context_rotor_or_album_preserves_exact_order() {
        let cur = make_analysis("cur", Some(124.0), Some("8A"), 0.65, 0.85);
        let c1 = cand("c1", "A1", 0, Some(make_analysis("c1", Some(90.0), Some("2A"), 0.65, 0.85)));
        let c2 = cand("c2", "A2", 1, Some(make_analysis("c2", Some(124.0), Some("8A"), 0.65, 0.85)));
        let mut req = base_req(Some(cur), vec![c1, c2]);
        req.is_protected_context = true;
        let d = plan_smart_queue(&req);

        assert_eq!(d.selected_track_id.as_deref(), Some("c1"));
        assert_eq!(d.reordered_track_ids, vec!["c1", "c2"]);
        assert!(d.fallback_reason.is_some());
    }

    #[test]
    fn queue_generation_and_determinism_preserved() {
        let cur = make_analysis("cur", Some(124.0), Some("8A"), 0.65, 0.85);
        let c1 = cand("c1", "A1", 0, Some(make_analysis("c1", Some(95.0), Some("8A"), 0.65, 0.85)));
        let c2 = cand("c2", "A2", 1, Some(make_analysis("c2", Some(125.0), Some("8A"), 0.65, 0.85)));
        let mut req = base_req(Some(cur), vec![c1, c2]);
        req.queue_generation = 42;
        let d1 = plan_smart_queue(&req);
        let d2 = plan_smart_queue(&req);

        assert_eq!(d1.queue_generation, 42);
        assert_eq!(d1.selected_track_id, d2.selected_track_id);
        assert_eq!(d1.reordered_track_ids, d2.reordered_track_ids);
    }

    #[test]
    fn tempo_first_avoids_162_to_111_energy_match_when_beatmatch_available() {
        // Real bug scenario: 162 BPM 2B should NOT pick 111.1 BPM 1B (EnergyMatch)
        // when a compatible 158 BPM (or 81 BPM half-time) candidate is available.
        let cur = make_analysis("weezer", Some(162.0), Some("2B"), 0.65, 0.90);
        let c_energy_match = cand("daisy", "2hollis", 0, Some(make_analysis("daisy", Some(111.1), Some("1B"), 0.65, 0.90)));
        let c_compatible = cand("compat", "ArtistC", 1, Some(make_analysis("compat", Some(158.0), Some("5A"), 0.65, 0.90)));
        let mut req = base_req(Some(cur), vec![c_energy_match, c_compatible]);
        req.lookahead_depth = 3;
        let d = plan_smart_queue(&req);

        assert_eq!(d.selected_track_id.as_deref(), Some("compat"));
        assert_eq!(d.compatible_candidate_count, 1);
        assert!(matches!(
            d.selected_score.unwrap().predicted_strategy,
            TransitionStrategy::PhraseMix | TransitionStrategy::BeatBlend | TransitionStrategy::BassSwap
        ));
    }

    #[test]
    fn playlist_mix_reorders_preserves_duplicates_and_pinned_pairs() {
        let items = vec![
            PlaylistMixCandidateInput {
                entry_id: "e1".into(),
                track_id: "t_dup".into(),
                artist: "A".into(),
                duration_sec: 180.0,
                original_index: 0,
                analysis: Some(make_analysis("t_dup", Some(120.0), Some("8A"), 0.65, 0.9)),
                has_manual_transition: false,
                is_pinned_with_prev: false,
            },
            PlaylistMixCandidateInput {
                entry_id: "e2".into(),
                track_id: "t_far".into(),
                artist: "B".into(),
                duration_sec: 180.0,
                original_index: 1,
                analysis: Some(make_analysis("t_far", Some(90.0), Some("2A"), 0.65, 0.9)),
                has_manual_transition: false,
                is_pinned_with_prev: false,
            },
            PlaylistMixCandidateInput {
                entry_id: "e3".into(),
                track_id: "t_match".into(),
                artist: "C".into(),
                duration_sec: 180.0,
                original_index: 2,
                analysis: Some(make_analysis("t_match", Some(122.0), Some("8A"), 0.65, 0.9)),
                has_manual_transition: true,
                is_pinned_with_prev: false,
            },
            PlaylistMixCandidateInput {
                entry_id: "e4".into(),
                track_id: "t_dup".into(), // intentional duplicate track_id
                artist: "A".into(),
                duration_sec: 180.0,
                original_index: 3,
                analysis: Some(make_analysis("t_dup", Some(120.0), Some("8A"), 0.65, 0.9)),
                has_manual_transition: false,
                is_pinned_with_prev: true, // pinned right after e3
            },
        ];

        let res = plan_playlist_mix(&items, &default_settings());
        assert_eq!(res.total_count, 4);
        assert_eq!(res.reordered_entry_ids.len(), 4);
        // e3 should be chosen right after e1 (120 -> 122 BPM), and e4 stays pinned right after e3
        assert_eq!(res.reordered_entry_ids, vec!["e1", "e3", "e4", "e2"]);
        assert_eq!(res.transitions.len(), 3);
        assert!(res.compatible_pairs_count >= 2);
    }

    #[test]
    fn adaptive_window_quota_scales_from_11_5_to_16_0() {
        let q_low = compute_adaptive_window_quota(16, 10, 90);
        assert_eq!((q_low.analyzed_quota, q_low.unexplored_quota, q_low.unexplored_cadence), (10, 6, 3));
        let q_11_5 = compute_adaptive_window_quota(16, 20, 200);
        assert_eq!((q_11_5.analyzed_quota, q_11_5.unexplored_quota, q_11_5.unexplored_cadence), (11, 5, 3));
        let q_mid = compute_adaptive_window_quota(16, 40, 60);
        assert_eq!((q_mid.analyzed_quota, q_mid.unexplored_quota, q_mid.unexplored_cadence), (12, 4, 4));
        let q_high = compute_adaptive_window_quota(16, 70, 30);
        assert_eq!((q_high.analyzed_quota, q_high.unexplored_quota, q_high.unexplored_cadence), (13, 3, 5));
        let q_full = compute_adaptive_window_quota(16, 100, 0);
        assert_eq!((q_full.analyzed_quota, q_full.unexplored_quota, q_full.unexplored_cadence), (16, 0, 0));
    }

    #[test]
    fn smart_queue_chain_guarantees_unexplored_inclusion_and_near_tie_diversity() {
        let cur = make_analysis("cur", Some(124.0), Some("8A"), 0.65, 0.85);
        let mut cands = Vec::new();
        for i in 0..11 {
            cands.push(cand(
                &format!("a{i}"),
                &format!("ArtistA{i}"),
                i as u32,
                Some(make_analysis(&format!("a{i}"), Some(124.0), Some("8A"), 0.65, 0.85)),
            ));
        }
        for i in 0..5 {
            cands.push(cand(
                &format!("u{i}"),
                &format!("ArtistU{i}"),
                (11 + i) as u32,
                None,
            ));
        }
        let mut req1 = base_req(Some(cur.clone()), cands.clone());
        req1.queue_generation = 1;
        let (_, chain1, _) = plan_smart_queue_chain(&req1, 10, 3, 1001);
        let unexplored_in_top10 = chain1.iter().take(10).filter(|id| id.starts_with('u')).count();
        assert!(unexplored_in_top10 >= 2, "expected unexplored tracks in top 10, got {unexplored_in_top10}");

        let mut req2 = base_req(Some(cur), cands);
        req2.queue_generation = 2;
        let (_, chain2, _) = plan_smart_queue_chain(&req2, 10, 3, 2002);
        assert_ne!(chain1[..6], chain2[..6], "near-tie selection should vary across sessions");
    }

    #[test]
    fn reconcile_queue_order_preserves_unshuffled_and_protect_next_entry_locks_prepared_track() {
        let ids: Vec<String> = (0..6).map(|i| format!("t{i}")).collect();
        let mut tl = timeline::PlaybackTimeline::new("acc1", &ids, timeline::TimelineOrderMode::Shuffle, 99);
        let original_unshuffled: Vec<String> = tl.unshuffled_entries.iter().map(|e| e.track_id.clone()).collect();
        assert_eq!(original_unshuffled, ids);

        let cur_id = tl.current().unwrap().track_id.clone();
        let modified: Vec<String> = tl.entries.iter().filter(|e| e.track_id != "t3").map(|e| e.track_id.clone()).collect();
        tl.reconcile_queue_order(&modified, Some(&cur_id));
        let restored_ids: Vec<String> = tl.unshuffled_entries.iter().map(|e| e.track_id.clone()).collect();
        assert_eq!(restored_ids, vec!["t0", "t1", "t2", "t4", "t5"]);

        tl.set_order_mode(timeline::TimelineOrderMode::SmartMix, 123);
        let prepared_next = tl.entries[1].clone();
        tl.protect_next_entry();
        let reversed_tail: Vec<u64> = tl.entries[1..].iter().map(|e| e.entry_id).rev().collect();
        let applied = tl.apply_smart_queue_reorder(tl.queue_generation, &reversed_tail);
        assert!(!applied, "protect_next_entry must lock prepared next entry against reorder");
        assert_eq!(tl.entries[1].entry_id, prepared_next.entry_id, "prepared next track must not be replaced");
    }
}
