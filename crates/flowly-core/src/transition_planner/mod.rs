pub mod models;
pub mod offline_render;
pub mod planner;
pub mod prerender_cache;

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

pub use models::{
    AutoMixSettingsInput, AutoMixTimelineMode, KeyCompatibilityLevel, ManualTransitionInput,
    TransitionEqPlanMode, TransitionFilterMode, TransitionFxStyle, TransitionLoopMode,
    TransitionPlan, TransitionPlanRequest, TransitionRecipe, TransitionStrategy,
    TransitionTimeStretchMode, TransitionVolumeProfile, TRANSITION_PLANNER_VERSION,
    TRANSITION_PLAN_SCHEMA_VERSION,
};
use planner::{build_transition_plan, compute_settings_fingerprint};

const PLAN_CACHE_CAPACITY: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct PlanCacheKey {
    from_track_id: String,
    to_track_id: String,
    from_analysis_ver: u32,
    to_analysis_ver: u32,
    settings_fp: u64,
    manual_fp: u64,
    account_epoch: u64,
    queue_generation: u64,
}

fn manual_fingerprint(m: Option<&ManualTransitionInput>) -> u64 {
    let Some(m) = m else { return 0 };
    let mut h: u64 = 0xcbf29ce484222325;
    let mut mix = |bytes: &[u8]| {
        for &b in bytes {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
    };
    mix(&m.bars.to_le_bytes());
    mix(&m.out_shift_sec.to_bits().to_le_bytes());
    mix(&m.in_shift_sec.to_bits().to_le_bytes());
    mix(&[m.volume_curve as u8, m.eq_mode as u8, m.filter_mode as u8, m.bpm_sync_enabled as u8]);
    h
}

pub struct TransitionPlannerEngine {
    cache: Mutex<PlanLru>,
}

struct PlanLru {
    map: HashMap<PlanCacheKey, TransitionPlan>,
    order: VecDeque<PlanCacheKey>,
}

impl PlanLru {
    fn new() -> Self {
        Self {
            map: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    fn get(&mut self, key: &PlanCacheKey) -> Option<TransitionPlan> {
        let val = self.map.get(key)?.clone();
        if let Some(pos) = self.order.iter().position(|k| k == key) {
            self.order.remove(pos);
        }
        self.order.push_back(key.clone());
        Some(val)
    }

    fn insert(&mut self, key: PlanCacheKey, val: TransitionPlan) {
        if self.map.contains_key(&key) {
            self.map.insert(key.clone(), val);
            if let Some(pos) = self.order.iter().position(|k| k == &key) {
                self.order.remove(pos);
            }
            self.order.push_back(key);
            return;
        }
        while self.order.len() >= PLAN_CACHE_CAPACITY {
            if let Some(oldest) = self.order.pop_front() {
                self.map.remove(&oldest);
            } else {
                break;
            }
        }
        self.order.push_back(key.clone());
        self.map.insert(key, val);
    }

    fn invalidate_stale(&mut self, account_epoch: u64, queue_generation: u64) {
        self.order.retain(|k| {
            let keep = k.account_epoch == account_epoch && k.queue_generation == queue_generation;
            if !keep {
                self.map.remove(k);
            }
            keep
        });
    }

    fn clear(&mut self) {
        self.map.clear();
        self.order.clear();
    }
}

impl Default for TransitionPlannerEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl TransitionPlannerEngine {
    pub fn new() -> Self {
        Self {
            cache: Mutex::new(PlanLru::new()),
        }
    }

    pub fn plan(&self, req: &TransitionPlanRequest) -> TransitionPlan {
        let key = PlanCacheKey {
            from_track_id: req.from_track_id.clone(),
            to_track_id: req.to_track_id.clone(),
            from_analysis_ver: req.from_analysis.as_ref().map(|a| a.schema_version).unwrap_or(0),
            to_analysis_ver: req.to_analysis.as_ref().map(|a| a.schema_version).unwrap_or(0),
            settings_fp: compute_settings_fingerprint(&req.settings),
            manual_fp: manual_fingerprint(req.manual_override.as_ref()),
            account_epoch: req.account_epoch,
            queue_generation: req.queue_generation,
        };

        if let Ok(mut lru) = self.cache.lock() {
            if let Some(hit) = lru.get(&key) {
                return hit;
            }
        }

        let plan = build_transition_plan(req);
        if let Ok(mut lru) = self.cache.lock() {
            lru.insert(key, plan.clone());
        }
        plan
    }

    pub fn invalidate_for_context(&self, account_epoch: u64, queue_generation: u64) {
        if let Ok(mut lru) = self.cache.lock() {
            lru.invalidate_stale(account_epoch, queue_generation);
        }
    }

    pub fn clear(&self) {
        if let Ok(mut lru) = self.cache.lock() {
            lru.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio_analyzer::{
        AnalysisReliability, AudioAnalysisV2, TrackPhraseSegment, AUDIO_ANALYSIS_SCHEMA_VERSION,
    };

    fn default_settings() -> AutoMixSettingsInput {
        AutoMixSettingsInput {
            enabled: true,
            smart_automix_enabled: true,
            preferred_crossfade_sec: 5.0,
            target_lufs: -14.0,
            preserve_pitch_tempo_sync: true,
            max_tempo_shift_ratio: 0.06,
            timeline_mode: AutoMixTimelineMode::Intelligent,
        }
    }

    fn make_analysis(
        id: &str,
        bpm: Option<f64>,
        camelot: Option<&str>,
        lufs: Option<f64>,
        duration: f64,
    ) -> AudioAnalysisV2 {
        let beats: Vec<f64> = if let Some(b) = bpm {
            let step = 60.0 / b;
            (0..((duration / step) as usize))
                .map(|i| (i as f64 * step * 1000.0).round() / 1000.0)
                .collect()
        } else {
            Vec::new()
        };
        let downbeats: Vec<f64> = beats.iter().step_by(4).copied().collect();

        AudioAnalysisV2 {
            schema_version: AUDIO_ANALYSIS_SCHEMA_VERSION,
            track_id: id.to_string(),
            duration_sec: duration,
            sample_rate_hz: 44100,
            channels: 2,
            bpm,
            bpm_confidence: if bpm.is_some() { 0.85 } else { 0.0 },
            bpm_reliability: if bpm.is_some() {
                AnalysisReliability::Reliable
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
            beat_grid_confidence: if bpm.is_some() { 0.82 } else { 0.0 },
            downbeat_confidence: if bpm.is_some() { 0.80 } else { 0.0 },
            beat_grid_reliability: if bpm.is_some() {
                AnalysisReliability::Reliable
            } else {
                AnalysisReliability::Unavailable
            },
            key_name: camelot.map(|c| format!("Key {}", c)),
            camelot_key: camelot.map(|s| s.to_string()),
            key_confidence: if camelot.is_some() { 0.80 } else { 0.0 },
            key_reliability: if camelot.is_some() {
                AnalysisReliability::Reliable
            } else {
                AnalysisReliability::Unavailable
            },
            integrated_lufs: lufs,
            loudness_range_lu: Some(6.0),
            sample_peak_db: Some(-1.0),
            loudness_reliability: if lufs.is_some() {
                AnalysisReliability::Reliable
            } else {
                AnalysisReliability::Unavailable
            },
            waveform_overview: vec![0.5; 64],
            waveform_detail: vec![0.5; 256],
            head_peaks: vec![0.5; 80],
            tail_peaks: vec![0.5; 80],
            energy_curve: vec![0.6; 16],
            average_energy: 0.65,
            head_vocal: 0.2,
            tail_vocal: 0.2,
            phrases: vec![
                TrackPhraseSegment { start_sec: 0.0, end_sec: 16.0, energy: 0.4, label: "intro".into(), vocal_density: 0.1, vocal_confidence: 0.5, confidence: 0.7, repetition_score: 0.0 },
                TrackPhraseSegment { start_sec: 16.0, end_sec: 160.0, energy: 0.8, label: "chorus".into(), vocal_density: 0.4, vocal_confidence: 0.5, confidence: 0.7, repetition_score: 0.7 },
                TrackPhraseSegment { start_sec: 160.0, end_sec: duration, energy: 0.4, label: "outro".into(), vocal_density: 0.1, vocal_confidence: 0.5, confidence: 0.7, repetition_score: 0.0 },
            ],
            head_cue_sec: 2.0,
            tail_cue_sec: (duration - 12.0).max(0.0),
            cue_reliability: AnalysisReliability::Reliable,
            limitations: Vec::new(),
        }
    }

    fn base_req(from: Option<AudioAnalysisV2>, to: Option<AudioAnalysisV2>) -> TransitionPlanRequest {
        TransitionPlanRequest {
            from_track_id: "t1".into(),
            to_track_id: "t2".into(),
            from_analysis: from,
            to_analysis: to,
            from_duration_sec: 180.0,
            from_position_sec: 120.0,
            to_duration_sec: 180.0,
            settings: default_settings(),
            manual_override: None,
            account_epoch: 1,
            queue_generation: 1,
        }
    }

    #[test]
    fn compatible_bpm_and_key_selects_phrase_or_beat_mix() {
        let engine = TransitionPlannerEngine::new();
        let f = make_analysis("t1", Some(124.0), Some("8A"), Some(-12.0), 180.0);
        let t = make_analysis("t2", Some(126.0), Some("9A"), Some(-15.0), 180.0);
        let plan = engine.plan(&base_req(Some(f), Some(t)));

        assert!(matches!(
            plan.strategy,
            TransitionStrategy::PhraseMix | TransitionStrategy::BeatBlend
        ));
        assert_eq!(plan.key_compatibility, KeyCompatibilityLevel::HarmonicMatch);
        assert!((plan.target_tempo_ratio - (124.0 / 126.0)).abs() < 0.002);
        assert!(plan.duration_sec >= 2.5);
        assert!(plan.confidence >= 0.75);
        assert!(plan.fallback_reason.is_none());
    }

    #[test]
    fn half_double_tempo_matches_cleanly() {
        let engine = TransitionPlannerEngine::new();
        let f = make_analysis("t1", Some(170.0), Some("8A"), Some(-14.0), 180.0);
        let t = make_analysis("t2", Some(86.0), Some("8A"), Some(-14.0), 180.0);
        let plan = engine.plan(&base_req(Some(f), Some(t)));

        assert!(plan.half_double_matched);
        assert!((plan.target_tempo_ratio - (170.0 / 172.0)).abs() < 0.005);
        assert_ne!(plan.strategy, TransitionStrategy::SmoothFade);
    }

    #[test]
    fn large_tempo_difference_avoids_forced_beatmatching() {
        let engine = TransitionPlannerEngine::new();
        let f = make_analysis("t1", Some(90.0), Some("8A"), Some(-14.0), 180.0);
        let t = make_analysis("t2", Some(135.0), Some("8A"), Some(-14.0), 180.0);
        let plan = engine.plan(&base_req(Some(f), Some(t)));

        assert!((plan.target_tempo_ratio - 1.0).abs() < 1e-6);
        assert!(matches!(
            plan.strategy,
            TransitionStrategy::EnergyMatch | TransitionStrategy::SmoothFade
        ));
        assert!(plan.fallback_reason.is_some());
    }

    #[test]
    fn unstable_tempo_falls_back_to_smooth_fade() {
        let engine = TransitionPlannerEngine::new();
        let mut f = make_analysis("t1", Some(120.0), Some("8A"), Some(-14.0), 180.0);
        f.tempo_stability = 0.45;
        f.tail_tempo_stability = 0.45;
        let t = make_analysis("t2", Some(120.0), Some("8A"), Some(-14.0), 180.0);
        let plan = engine.plan(&base_req(Some(f), Some(t)));

        assert_eq!(plan.strategy, TransitionStrategy::SmoothFade);
        assert!((plan.target_tempo_ratio - 1.0).abs() < 1e-6);
        assert!(plan.fallback_reason.as_deref().unwrap_or("").contains("Unstable"));
    }

    #[test]
    fn low_reliability_analysis_skips_beatmatching() {
        let engine = TransitionPlannerEngine::new();
        let mut f = make_analysis("t1", Some(120.0), Some("8A"), Some(-14.0), 180.0);
        f.bpm_reliability = AnalysisReliability::Unavailable;
        let t = make_analysis("t2", Some(120.0), Some("8A"), Some(-14.0), 180.0);
        let plan = engine.plan(&base_req(Some(f), Some(t)));

        assert!((plan.target_tempo_ratio - 1.0).abs() < 1e-6);
        assert!(matches!(
            plan.strategy,
            TransitionStrategy::EnergyMatch | TransitionStrategy::SmoothFade
        ));
        assert!(plan.fallback_reason.is_some());
    }

    #[test]
    fn missing_beat_grid_skips_beatmatching() {
        let engine = TransitionPlannerEngine::new();
        let mut f = make_analysis("t1", Some(120.0), Some("8A"), Some(-14.0), 180.0);
        f.beat_grid_reliability = AnalysisReliability::Unavailable;
        f.beat_grid_sec.clear();
        let t = make_analysis("t2", Some(120.0), Some("8A"), Some(-14.0), 180.0);
        let plan = engine.plan(&base_req(Some(f), Some(t)));

        assert!((plan.target_tempo_ratio - 1.0).abs() < 1e-6);
        assert!(plan.fallback_reason.is_some());
    }

    #[test]
    fn short_tracks_clamp_safely() {
        let engine = TransitionPlannerEngine::new();
        let f = make_analysis("t1", Some(120.0), Some("8A"), Some(-14.0), 7.0);
        let t = make_analysis("t2", Some(120.0), Some("8A"), Some(-14.0), 7.0);
        let mut req = base_req(Some(f), Some(t));
        req.from_duration_sec = 7.0;
        req.from_position_sec = 2.0;
        req.to_duration_sec = 7.0;
        let plan = engine.plan(&req);

        assert_eq!(plan.strategy, TransitionStrategy::SmoothFade);
        assert!(plan.duration_sec <= 5.0);
        assert!(plan.out_end_source_sec <= 7.0);
    }

    #[test]
    fn insufficient_remaining_time_falls_back_to_gapless() {
        let engine = TransitionPlannerEngine::new();
        let f = make_analysis("t1", Some(120.0), Some("8A"), Some(-14.0), 180.0);
        let t = make_analysis("t2", Some(120.0), Some("8A"), Some(-14.0), 180.0);
        let mut req = base_req(Some(f), Some(t));
        req.from_position_sec = 179.2;
        let plan = engine.plan(&req);

        assert_eq!(plan.strategy, TransitionStrategy::Gapless);
        assert_eq!(plan.duration_sec, 0.0);
    }

    #[test]
    fn incompatible_keys_mitigated_with_bass_swap() {
        let engine = TransitionPlannerEngine::new();
        let f = make_analysis("t1", Some(124.0), Some("1A"), Some(-14.0), 180.0);
        let t = make_analysis("t2", Some(124.0), Some("7A"), Some(-14.0), 180.0);
        let plan = engine.plan(&base_req(Some(f), Some(t)));

        assert_eq!(plan.key_compatibility, KeyCompatibilityLevel::Clash);
        assert_eq!(plan.strategy, TransitionStrategy::BassSwap);
        assert_eq!(plan.eq_mode, TransitionEqPlanMode::EarlyBassSwap);
    }

    #[test]
    fn coordinates_and_bounds_are_valid() {
        let engine = TransitionPlannerEngine::new();
        let f = make_analysis("t1", Some(128.0), Some("8B"), Some(-10.0), 200.0);
        let t = make_analysis("t2", Some(128.0), Some("8B"), Some(-16.0), 200.0);
        let mut req = base_req(Some(f), Some(t));
        req.from_duration_sec = 200.0;
        req.from_position_sec = 150.0;
        req.to_duration_sec = 200.0;

        let plan = engine.plan(&req);
        assert!(plan.out_start_source_sec >= req.from_position_sec);
        assert!(plan.out_end_source_sec >= plan.out_start_source_sec);
        assert!(plan.out_end_source_sec <= req.from_duration_sec);
        assert!(plan.in_start_source_sec < req.to_duration_sec);
        assert_eq!(plan.out_start_render_sec, plan.out_start_source_sec - plan.dsp_latency_compensation_sec);
    }

    #[test]
    fn manual_override_has_highest_priority() {
        let engine = TransitionPlannerEngine::new();
        let f = make_analysis("t1", Some(90.0), Some("1A"), Some(-14.0), 180.0);
        let t = make_analysis("t2", Some(140.0), Some("6A"), Some(-14.0), 180.0);
        let mut req = base_req(Some(f), Some(t));
        req.manual_override = Some(ManualTransitionInput {
            bars: 8,
            out_shift_sec: 4.0,
            in_shift_sec: 6.0,
            volume_curve: TransitionVolumeProfile::Overlap,
            eq_mode: TransitionEqPlanMode::LateBassSwap,
            filter_mode: TransitionFilterMode::HighPass,
            fx_style: None,
            bpm_sync_enabled: false,
        });

        let plan = engine.plan(&req);
        assert_eq!(plan.strategy, TransitionStrategy::Manual);
        assert_eq!(plan.duration_bars, Some(8));
        assert_eq!(plan.in_start_source_sec, 6.0);
        assert_eq!(plan.eq_mode, TransitionEqPlanMode::LateBassSwap);
        assert_eq!(plan.filter_mode, TransitionFilterMode::HighPass);
    }

    #[test]
    fn stale_plan_invalidated_on_queue_or_account_change() {
        let engine = TransitionPlannerEngine::new();
        let f = make_analysis("t1", Some(124.0), Some("8A"), Some(-14.0), 180.0);
        let t = make_analysis("t2", Some(124.0), Some("8A"), Some(-14.0), 180.0);

        let req1 = base_req(Some(f.clone()), Some(t.clone()));
        let p1 = engine.plan(&req1);
        assert_eq!(p1.queue_generation, 1);

        engine.invalidate_for_context(2, 5);
        let mut req2 = base_req(Some(f), Some(t));
        req2.account_epoch = 2;
        req2.queue_generation = 5;
        let p2 = engine.plan(&req2);
        assert_eq!(p2.account_epoch, 2);
        assert_eq!(p2.queue_generation, 5);
    }

    #[test]
    fn nan_and_invalid_inputs_never_produce_nan() {
        let engine = TransitionPlannerEngine::new();
        let mut f = make_analysis("t1", Some(f64::NAN), Some("99Z"), Some(f64::INFINITY), 180.0);
        f.average_energy = f64::NAN;
        let mut req = base_req(Some(f), None);
        req.from_duration_sec = f64::NAN;
        req.from_position_sec = f64::NEG_INFINITY;
        req.settings.preferred_crossfade_sec = f64::NAN;

        let plan = engine.plan(&req);
        assert!(plan.duration_sec.is_finite());
        assert!(plan.target_tempo_ratio.is_finite());
        assert!(plan.confidence.is_finite());
        assert!(plan.outgoing_gain_linear.is_finite());
        assert!(plan.incoming_gain_linear.is_finite());
        assert!(plan.headroom_db.is_finite());
    }

    fn synth_sine(sr: u32, dur_sec: f64, freq: f32, amp: f32) -> Vec<f32> {
        let total = (sr as f64 * dur_sec) as usize;
        (0..total)
            .map(|i| amp * (2.0 * std::f32::consts::PI * freq * (i as f32 / sr as f32)).sin())
            .collect()
    }

    #[test]
    fn offline_render_compatible_bpm_no_clipping_or_clicks() {
        let engine = TransitionPlannerEngine::new();
        let f = make_analysis("t1", Some(124.0), Some("8A"), Some(-10.0), 30.0);
        let t = make_analysis("t2", Some(126.0), Some("9A"), Some(-11.0), 30.0);
        let mut req = base_req(Some(f), Some(t));
        req.from_duration_sec = 30.0;
        req.from_position_sec = 12.0;
        req.to_duration_sec = 30.0;

        let plan = engine.plan(&req);
        let pcm_a = synth_sine(44100, 30.0, 220.0, 0.75);
        let pcm_b = synth_sine(44100, 30.0, 330.0, 0.75);
        let (_mix, report) = offline_render::render_offline_transition(&pcm_a, &pcm_b, 44100, &plan);

        assert!(report.overlap_frames > 0);
        assert_eq!(report.clipped_samples, 0, "mix must not clip");
        assert!(report.peak_dbfs <= -0.4, "peak {} exceeded ceiling", report.peak_dbfs);
        assert!(report.max_step_delta < 0.15, "click detected: delta {}", report.max_step_delta);
    }

    #[test]
    fn offline_render_half_double_and_volume_curves() {
        let engine = TransitionPlannerEngine::new();
        let f = make_analysis("t1", Some(170.0), Some("8A"), Some(-14.0), 30.0);
        let t = make_analysis("t2", Some(86.0), Some("8A"), Some(-14.0), 30.0);
        let mut req = base_req(Some(f), Some(t));
        req.from_duration_sec = 30.0;
        req.from_position_sec = 12.0;
        req.to_duration_sec = 30.0;

        let plan = engine.plan(&req);
        assert!(plan.half_double_matched);
        let pcm_a = synth_sine(44100, 30.0, 110.0, 0.65);
        let pcm_b = synth_sine(44100, 30.0, 440.0, 0.65);
        let (_mix, report) = offline_render::render_offline_transition(&pcm_a, &pcm_b, 44100, &plan);
        assert_eq!(report.clipped_samples, 0);

        // Check equal-power sum identity at midpoint t=0.5: cos^2 + sin^2 == 1.0
        let (out_s, in_s) = offline_render::eval_volume_curve(TransitionVolumeProfile::Smooth, 0.5);
        assert!(((out_s * out_s + in_s * in_s) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn offline_render_manual_and_gapless_handoff() {
        let engine = TransitionPlannerEngine::new();
        let f = make_analysis("t1", Some(120.0), Some("8A"), Some(-14.0), 25.0);
        let t = make_analysis("t2", Some(120.0), Some("8A"), Some(-14.0), 25.0);
        let mut req = base_req(Some(f), Some(t));
        req.from_duration_sec = 25.0;
        req.from_position_sec = 10.0;
        req.to_duration_sec = 25.0;
        req.settings.enabled = false;

        let gapless_plan = engine.plan(&req);
        assert_eq!(gapless_plan.strategy, TransitionStrategy::Gapless);
        let pcm_a = synth_sine(44100, 25.0, 200.0, 0.5);
        let pcm_b = synth_sine(44100, 25.0, 200.0, 0.5);
        let (_mix, report) = offline_render::render_offline_transition(&pcm_a, &pcm_b, 44100, &gapless_plan);
        assert_eq!(report.overlap_frames, 0);
        assert_eq!(report.clipped_samples, 0);
    }

    #[test]
    fn early_musical_exit_and_nonzero_entry_skip_quiet_outer_phrases() {
        let engine = TransitionPlannerEngine::new();
        let mut f = make_analysis("t1", Some(128.0), Some("8A"), Some(-14.0), 200.0);
        f.tail_vocal = 0.15;
        f.tail_cue_sec = 176.0;
        f.phrases = vec![
            TrackPhraseSegment { start_sec: 0.0, end_sec: 16.0, energy: 0.4, label: "intro".into(), vocal_density: 0.1, vocal_confidence: 0.5, confidence: 0.7, repetition_score: 0.0 },
            TrackPhraseSegment { start_sec: 16.0, end_sec: 174.0, energy: 0.85, label: "chorus".into(), vocal_density: 0.4, vocal_confidence: 0.5, confidence: 0.7, repetition_score: 0.7 },
            TrackPhraseSegment { start_sec: 174.0, end_sec: 200.0, energy: 0.25, label: "outro".into(), vocal_density: 0.1, vocal_confidence: 0.5, confidence: 0.7, repetition_score: 0.0 },
        ];
        let mut t = make_analysis("t2", Some(128.0), Some("8A"), Some(-14.0), 200.0);
        t.head_vocal = 0.15;
        t.head_cue_sec = 4.0;
        t.phrases = vec![
            TrackPhraseSegment { start_sec: 0.0, end_sec: 12.0, energy: 0.30, label: "intro".into(), vocal_density: 0.1, vocal_confidence: 0.5, confidence: 0.7, repetition_score: 0.0 },
            TrackPhraseSegment { start_sec: 12.0, end_sec: 180.0, energy: 0.85, label: "chorus".into(), vocal_density: 0.4, vocal_confidence: 0.5, confidence: 0.7, repetition_score: 0.7 },
        ];

        let mut req = base_req(Some(f), Some(t));
        req.from_duration_sec = 200.0;
        req.from_position_sec = 120.0;
        req.to_duration_sec = 200.0;
        let plan = engine.plan(&req);

        assert!(plan.skipped_outro_sec >= 8.0, "expected early exit, skipped_outro={}", plan.skipped_outro_sec);
        assert!(plan.skipped_intro_sec >= 8.0, "expected non-zero entry, skipped_intro={}", plan.skipped_intro_sec);
    }

    #[test]
    fn protects_high_energy_chorus_and_vocal_intro() {
        let engine = TransitionPlannerEngine::new();
        let mut f = make_analysis("t1", Some(128.0), Some("8A"), Some(-14.0), 200.0);
        f.tail_vocal = 0.75;
        f.tail_cue_sec = 192.0;
        f.phrases = vec![
            TrackPhraseSegment { start_sec: 170.0, end_sec: 200.0, energy: 0.90, label: "chorus".into(), vocal_density: 0.75, vocal_confidence: 0.65, confidence: 0.8, repetition_score: 0.6 },
        ];
        let mut t = make_analysis("t2", Some(128.0), Some("8A"), Some(-14.0), 200.0);
        t.head_vocal = 0.70;
        t.head_cue_sec = 0.5;
        t.phrases = vec![
            TrackPhraseSegment { start_sec: 0.0, end_sec: 14.0, energy: 0.35, label: "intro".into(), vocal_density: 0.70, vocal_confidence: 0.65, confidence: 0.8, repetition_score: 0.0 },
        ];

        let mut req = base_req(Some(f), Some(t));
        req.from_duration_sec = 200.0;
        req.from_position_sec = 120.0;
        req.to_duration_sec = 200.0;
        let plan = engine.plan(&req);

        assert!(plan.skipped_outro_sec < 6.0, "should not cut high-energy chorus");
        assert!(plan.skipped_intro_sec < 2.0, "should not skip vocal intro");
    }

    #[test]
    fn replan_after_analysis_ready_upgrades_from_smooth_fade() {
        let engine = TransitionPlannerEngine::new();
        let f = make_analysis("t1", Some(140.0), Some("8A"), Some(-14.0), 180.0);
        let req_missing = base_req(Some(f.clone()), None);
        let p_initial = engine.plan(&req_missing);
        assert_eq!(p_initial.strategy, TransitionStrategy::SmoothFade);

        let mut t = make_analysis("t2", Some(140.0), Some("8A"), Some(-14.0), 180.0);
        t.head_vocal = 0.15;
        let mut f2 = f;
        f2.tail_vocal = 0.15;
        let req_ready = base_req(Some(f2), Some(t));
        let p_upgraded = engine.plan(&req_ready);
        assert_eq!(p_upgraded.strategy, TransitionStrategy::PhraseMix);
        assert_eq!(p_upgraded.duration_bars, Some(16));
    }

    #[test]
    fn recipe_avoids_vocal_clash_with_vocal_pocket_and_bounded_loop() {
        let engine = TransitionPlannerEngine::new();
        let mut f = make_analysis("v1", Some(126.0), Some("8A"), Some(-14.0), 190.0);
        f.tail_vocal = 0.78;
        f.tail_cue_sec = 184.0;
        f.phrases = vec![
            TrackPhraseSegment { start_sec: 165.0, end_sec: 190.0, energy: 0.72, label: "chorus".into(), vocal_density: 0.78, vocal_confidence: 0.68, confidence: 0.85, repetition_score: 0.7 },
        ];
        let mut t = make_analysis("v2", Some(126.0), Some("8A"), Some(-14.0), 190.0);
        t.head_vocal = 0.76;
        t.head_cue_sec = 1.0;
        t.phrases = vec![
            TrackPhraseSegment { start_sec: 0.0, end_sec: 14.0, energy: 0.65, label: "verse".into(), vocal_density: 0.76, vocal_confidence: 0.68, confidence: 0.85, repetition_score: 0.2 },
        ];

        let mut req = base_req(Some(f), Some(t));
        req.from_duration_sec = 190.0;
        req.from_position_sec = 120.0;
        req.to_duration_sec = 190.0;
        let plan = engine.plan(&req);

        assert!(plan.recipe.vocal_pocket_db <= -1.5, "expected vocal pocket ducking, got {}", plan.recipe.vocal_pocket_db);
        assert!(plan.recipe.loop_duration_beats <= 16, "beat loop must be strictly bounded <= 16 beats");
    }

    #[test]
    fn drop_swap_respects_skip_limit_and_never_cuts_huge_portion() {
        let engine = TransitionPlannerEngine::new();
        let mut f = make_analysis("d1", Some(128.0), Some("8A"), Some(-14.0), 200.0);
        f.tail_vocal = 0.15;
        f.phrases = vec![
            TrackPhraseSegment { start_sec: 168.0, end_sec: 184.0, energy: 0.80, label: "buildup".into(), vocal_density: 0.15, vocal_confidence: 0.6, confidence: 0.85, repetition_score: 0.2 },
            TrackPhraseSegment { start_sec: 184.0, end_sec: 200.0, energy: 0.35, label: "outro".into(), vocal_density: 0.10, vocal_confidence: 0.6, confidence: 0.85, repetition_score: 0.0 },
        ];

        // Case A: Drop is too deep into incoming track (75s) -> MUST NOT skip 75s
        let mut t_far = make_analysis("d2_far", Some(128.0), Some("8A"), Some(-14.0), 200.0);
        t_far.head_vocal = 0.15;
        t_far.phrases = vec![
            TrackPhraseSegment { start_sec: 0.0, end_sec: 75.0, energy: 0.45, label: "verse".into(), vocal_density: 0.2, vocal_confidence: 0.6, confidence: 0.85, repetition_score: 0.2 },
            TrackPhraseSegment { start_sec: 75.0, end_sec: 110.0, energy: 0.92, label: "drop".into(), vocal_density: 0.1, vocal_confidence: 0.6, confidence: 0.90, repetition_score: 0.7 },
        ];
        let mut req_far = base_req(Some(f.clone()), Some(t_far));
        req_far.from_track_id = "d1".into();
        req_far.to_track_id = "d2_far".into();
        req_far.from_duration_sec = 200.0;
        req_far.from_position_sec = 120.0;
        req_far.to_duration_sec = 200.0;
        let plan_far = engine.plan(&req_far);
        assert!(!plan_far.recipe.drop_swap_active);
        assert!(plan_far.skipped_intro_sec <= 28.0, "skipped too much intro: {}", plan_far.skipped_intro_sec);

        // Case B: Early drop at 16s -> DropSwap allowed without cutting huge portion
        let mut t_near = make_analysis("d2_near", Some(128.0), Some("8A"), Some(-14.0), 200.0);
        t_near.head_vocal = 0.15;
        t_near.phrases = vec![
            TrackPhraseSegment { start_sec: 0.0, end_sec: 16.0, energy: 0.40, label: "intro".into(), vocal_density: 0.1, vocal_confidence: 0.6, confidence: 0.85, repetition_score: 0.0 },
            TrackPhraseSegment { start_sec: 16.0, end_sec: 48.0, energy: 0.92, label: "drop".into(), vocal_density: 0.1, vocal_confidence: 0.6, confidence: 0.90, repetition_score: 0.7 },
        ];
        let mut req_near = base_req(Some(f), Some(t_near));
        req_near.from_track_id = "d1".into();
        req_near.to_track_id = "d2_near".into();
        req_near.from_duration_sec = 200.0;
        req_near.from_position_sec = 120.0;
        req_near.to_duration_sec = 200.0;
        let plan_near = engine.plan(&req_near);
        assert!(
            plan_near.recipe.drop_swap_active,
            "expected DropSwap for early 16s drop, got recipe={:?}, in_start={}, strategy={:?}",
            plan_near.recipe, plan_near.in_start_source_sec, plan_near.strategy
        );
        assert!(plan_near.skipped_intro_sec <= 28.0);
    }

    #[test]
    fn harmony_and_phrase_aligned_pair_uses_minimal_clean_recipe() {
        let engine = TransitionPlannerEngine::new();
        let mut f = make_analysis("c1", Some(124.0), Some("8A"), Some(-14.0), 200.0);
        f.tail_vocal = 0.12;
        f.average_energy = 0.58;
        let mut t = make_analysis("c2", Some(124.0), Some("8A"), Some(-14.0), 200.0);
        t.head_vocal = 0.12;
        t.average_energy = 0.60;

        let mut req = base_req(Some(f), Some(t));
        req.from_duration_sec = 200.0;
        req.from_position_sec = 120.0;
        req.to_duration_sec = 200.0;
        let plan = engine.plan(&req);

        assert_eq!(plan.recipe.echo_tail_wet, 0.0);
        assert_eq!(plan.recipe.reverb_wash_wet, 0.0);
        assert_eq!(plan.recipe.loop_mode, TransitionLoopMode::None);
        assert!(plan.recipe.suitability_score >= 0.75);
    }

    #[test]
    fn manual_override_takes_priority_over_intelligent_recipe() {
        let engine = TransitionPlannerEngine::new();
        let f = make_analysis("m1", Some(124.0), Some("8A"), Some(-14.0), 200.0);
        let t = make_analysis("m2", Some(124.0), Some("8A"), Some(-14.0), 200.0);
        let mut req = base_req(Some(f), Some(t));
        req.from_duration_sec = 200.0;
        req.from_position_sec = 120.0;
        req.to_duration_sec = 200.0;
        req.manual_override = Some(ManualTransitionInput {
            bars: 4,
            out_shift_sec: 0.0,
            in_shift_sec: 0.0,
            volume_curve: TransitionVolumeProfile::Smooth,
            bpm_sync_enabled: false,
            fx_style: Some(TransitionFxStyle::VinylBrake),
            eq_mode: TransitionEqPlanMode::None,
            filter_mode: TransitionFilterMode::None,
        });
        let plan = engine.plan(&req);
        assert_eq!(plan.strategy, TransitionStrategy::Manual);
        assert_eq!(plan.recipe.recipe_name, "ManualCustom");
        assert_eq!(plan.recipe.fx_style, TransitionFxStyle::VinylBrake);
    }

    #[test]
    fn composite_offline_render_executes_beatloop_vocal_pocket_echo_reverb_and_exact_resume() {
        let engine = TransitionPlannerEngine::new();
        let mut f = make_analysis("pr1", Some(125.0), Some("8A"), Some(-14.0), 40.0);
        f.tail_vocal = 0.78;
        f.tail_cue_sec = 34.0;
        let mut t = make_analysis("pr2", Some(120.0), Some("8A"), Some(-14.0), 40.0);
        t.head_vocal = 0.76;
        t.head_cue_sec = 1.0;

        let mut req = base_req(Some(f), Some(t));
        req.from_track_id = "pr1".into();
        req.to_track_id = "pr2".into();
        req.from_duration_sec = 40.0;
        req.from_position_sec = 20.0;
        req.to_duration_sec = 40.0;
        let mut plan = engine.plan(&req);
        plan.recipe.loop_mode = TransitionLoopMode::BeatLoop2Bar;
        plan.recipe.loop_duration_beats = 8;
        plan.recipe.vocal_pocket_db = -3.5;
        plan.recipe.echo_tail_wet = 0.35;
        plan.recipe.reverb_wash_wet = 0.20;

        let sr = 44100u32;
        let frames = sr as usize * 40;
        let pcm_a: Vec<f32> = (0..frames * 2)
            .map(|i| ((i / 2) as f32 * 0.05).sin() * 0.40)
            .collect();
        let pcm_b: Vec<f32> = (0..frames * 2)
            .map(|i| ((i / 2) as f32 * 0.07).sin() * 0.40)
            .collect();

        let rendered = offline_render::render_composite_transition_stereo(&pcm_a, &pcm_b, sr, &plan);
        assert!(rendered.report.total_frames > 0);
        assert_eq!(rendered.report.clipped_samples, 0);
        assert!(rendered.report.max_step_delta < 0.28, "click detected: {}", rendered.report.max_step_delta);
        assert!(rendered.beat_loop_applied);
        assert!(rendered.vocal_pocket_applied);
        assert!(rendered.echo_tail_applied);
        assert!(rendered.reverb_wash_applied);
        assert!(rendered.in_resume_sec > plan.in_start_source_sec);
    }

    #[test]
    fn prerender_cache_lru_evicts_oldest_and_respects_generation_cancel() {
        use std::sync::atomic::AtomicU64;
        let dir = std::env::temp_dir().join(format!("flowly_prerender_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cache = prerender_cache::TransitionPreRenderCache::new_with_limits(&dir, 2, 1024 * 1024);

        let dummy_samples = vec![0.1f32; 44100 * 2]; // 1s stereo
        cache.store_wav("k1", &dummy_samples, 44100).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(15));
        cache.store_wav("k2", &dummy_samples, 44100).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(15));
        cache.store_wav("k3", &dummy_samples, 44100).unwrap();

        assert!(cache.get_wav_path("k1").is_none(), "oldest k1 should be evicted");
        assert!(cache.get_wav_path("k2").is_some());
        assert!(cache.get_wav_path("k3").is_some());

        let active_gen = AtomicU64::new(5);
        assert!(!prerender_cache::is_generation_current(&active_gen, 4));
        assert!(prerender_cache::is_generation_current(&active_gen, 5));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn candidate_planner_supports_dj_mix_middle_to_middle_and_three_modes() {
        let engine = TransitionPlannerEngine::new();
        let mut f = make_analysis("dj_a", Some(126.0), Some("8A"), Some(-14.0), 200.0);
        f.tail_vocal = 0.15;
        f.phrases = vec![
            TrackPhraseSegment { start_sec: 0.0, end_sec: 16.0, energy: 0.35, label: "intro".into(), vocal_density: 0.1, vocal_confidence: 0.6, confidence: 0.85, repetition_score: 0.0 },
            TrackPhraseSegment { start_sec: 16.0, end_sec: 56.0, energy: 0.60, label: "verse".into(), vocal_density: 0.5, vocal_confidence: 0.6, confidence: 0.85, repetition_score: 0.3 },
            TrackPhraseSegment { start_sec: 56.0, end_sec: 92.0, energy: 0.88, label: "chorus".into(), vocal_density: 0.2, vocal_confidence: 0.6, confidence: 0.90, repetition_score: 0.85 },
            TrackPhraseSegment { start_sec: 92.0, end_sec: 120.0, energy: 0.45, label: "bridge".into(), vocal_density: 0.1, vocal_confidence: 0.6, confidence: 0.85, repetition_score: 0.1 },
            TrackPhraseSegment { start_sec: 120.0, end_sec: 164.0, energy: 0.90, label: "chorus".into(), vocal_density: 0.2, vocal_confidence: 0.6, confidence: 0.90, repetition_score: 0.85 },
            TrackPhraseSegment { start_sec: 164.0, end_sec: 200.0, energy: 0.30, label: "outro".into(), vocal_density: 0.1, vocal_confidence: 0.6, confidence: 0.85, repetition_score: 0.0 },
        ];
        let mut t = make_analysis("dj_b", Some(126.0), Some("8A"), Some(-14.0), 200.0);
        t.head_vocal = 0.15;
        t.phrases = vec![
            TrackPhraseSegment { start_sec: 0.0, end_sec: 20.0, energy: 0.30, label: "intro".into(), vocal_density: 0.1, vocal_confidence: 0.6, confidence: 0.85, repetition_score: 0.0 },
            TrackPhraseSegment { start_sec: 20.0, end_sec: 60.0, energy: 0.62, label: "verse".into(), vocal_density: 0.2, vocal_confidence: 0.6, confidence: 0.85, repetition_score: 0.3 },
            TrackPhraseSegment { start_sec: 60.0, end_sec: 104.0, energy: 0.90, label: "chorus".into(), vocal_density: 0.2, vocal_confidence: 0.6, confidence: 0.90, repetition_score: 0.85 },
            TrackPhraseSegment { start_sec: 104.0, end_sec: 168.0, energy: 0.65, label: "verse".into(), vocal_density: 0.4, vocal_confidence: 0.6, confidence: 0.85, repetition_score: 0.3 },
            TrackPhraseSegment { start_sec: 168.0, end_sec: 200.0, energy: 0.30, label: "outro".into(), vocal_density: 0.1, vocal_confidence: 0.6, confidence: 0.85, repetition_score: 0.0 },
        ];

        // 1. Classic: nearly full playback
        let mut req_classic = base_req(Some(f.clone()), Some(t.clone()));
        req_classic.from_track_id = "dj_a".into();
        req_classic.to_track_id = "dj_b".into();
        req_classic.from_duration_sec = 200.0;
        req_classic.from_position_sec = 10.0;
        req_classic.to_duration_sec = 200.0;
        req_classic.settings.timeline_mode = AutoMixTimelineMode::Classic;
        let p_classic = engine.plan(&req_classic);
        assert!(p_classic.out_end_source_sec >= 180.0, "Classic should play nearly full track, got {}", p_classic.out_end_source_sec);
        assert!(p_classic.in_start_source_sec <= 12.0, "Classic should enter near start, got {}", p_classic.in_start_source_sec);

        // 2. DJ Mix: allows middle-to-middle transition (exiting ~92s/120s and entering ~60s chorus) while respecting min listen >= 32s
        let mut req_dj = req_classic.clone();
        req_dj.settings.timeline_mode = AutoMixTimelineMode::DjMix;
        let p_dj = engine.plan(&req_dj);
        assert!(p_dj.out_start_source_sec >= 32.0, "DJ Mix must respect min listen duration");
        assert!(p_dj.out_end_source_sec <= 165.0, "DJ Mix should allow mid-track exit, got {}", p_dj.out_end_source_sec);
        assert!(p_dj.in_start_source_sec >= 18.0, "DJ Mix should allow mid-track entry (verse/chorus), got {}", p_dj.in_start_source_sec);
    }

    #[test]
    fn dj_mix_unreliable_analysis_falls_back_to_classic_smooth_fade() {
        let engine = TransitionPlannerEngine::new();
        let mut f = make_analysis("u1", None, None, None, 200.0);
        f.beat_grid_reliability = AnalysisReliability::Unavailable;
        let mut t = make_analysis("u2", None, None, None, 200.0);
        t.beat_grid_reliability = AnalysisReliability::Unavailable;

        let mut req = base_req(Some(f), Some(t));
        req.from_track_id = "u1".into();
        req.to_track_id = "u2".into();
        req.from_duration_sec = 200.0;
        req.from_position_sec = 10.0;
        req.to_duration_sec = 200.0;
        req.settings.timeline_mode = AutoMixTimelineMode::DjMix;
        let p = engine.plan(&req);
        assert!(matches!(p.strategy, TransitionStrategy::SmoothFade | TransitionStrategy::EnergyMatch));
        assert_eq!(p.in_start_source_sec, 0.0);
    }

    #[test]
    fn adaptive_min_listen_scales_with_track_duration_and_provides_alternative_cues() {
        let engine = TransitionPlannerEngine::new();
        let mut f_short = make_analysis("sh_a", Some(126.0), Some("8A"), Some(-14.0), 75.0);
        f_short.tail_vocal = 0.12;
        f_short.phrases = vec![
            TrackPhraseSegment { start_sec: 0.0, end_sec: 10.0, energy: 0.35, label: "intro".into(), vocal_density: 0.1, vocal_confidence: 0.6, confidence: 0.85, repetition_score: 0.0 },
            TrackPhraseSegment { start_sec: 10.0, end_sec: 28.0, energy: 0.85, label: "chorus".into(), vocal_density: 0.2, vocal_confidence: 0.6, confidence: 0.90, repetition_score: 0.80 },
            TrackPhraseSegment { start_sec: 28.0, end_sec: 55.0, energy: 0.88, label: "chorus".into(), vocal_density: 0.2, vocal_confidence: 0.6, confidence: 0.90, repetition_score: 0.85 },
            TrackPhraseSegment { start_sec: 55.0, end_sec: 75.0, energy: 0.30, label: "outro".into(), vocal_density: 0.1, vocal_confidence: 0.6, confidence: 0.85, repetition_score: 0.0 },
        ];
        let mut t_short = make_analysis("sh_b", Some(126.0), Some("8A"), Some(-14.0), 140.0);
        t_short.head_vocal = 0.12;
        t_short.phrases = vec![
            TrackPhraseSegment { start_sec: 0.0, end_sec: 12.0, energy: 0.30, label: "intro".into(), vocal_density: 0.1, vocal_confidence: 0.6, confidence: 0.85, repetition_score: 0.0 },
            TrackPhraseSegment { start_sec: 12.0, end_sec: 38.0, energy: 0.65, label: "verse".into(), vocal_density: 0.2, vocal_confidence: 0.6, confidence: 0.85, repetition_score: 0.3 },
            TrackPhraseSegment { start_sec: 38.0, end_sec: 72.0, energy: 0.90, label: "chorus".into(), vocal_density: 0.2, vocal_confidence: 0.6, confidence: 0.90, repetition_score: 0.85 },
            TrackPhraseSegment { start_sec: 72.0, end_sec: 140.0, energy: 0.30, label: "outro".into(), vocal_density: 0.1, vocal_confidence: 0.6, confidence: 0.85, repetition_score: 0.0 },
        ];

        let mut req = base_req(Some(f_short), Some(t_short));
        req.from_track_id = "sh_a".into();
        req.to_track_id = "sh_b".into();
        req.from_duration_sec = 75.0;
        req.from_position_sec = 4.0;
        req.to_duration_sec = 140.0;
        req.settings.timeline_mode = AutoMixTimelineMode::DjMix;

        let p = engine.plan(&req);
        assert!(p.out_start_source_sec >= 18.0, "must still respect adaptive min listen >= 18s");
        assert!(p.out_end_source_sec <= 60.0, "short 75s track should allow exiting before 60s, got {}", p.out_end_source_sec);
        assert!(!p.alternative_in_cues_sec.is_empty(), "expected alternative cue fallbacks");
        assert_eq!(p.alternative_in_cues_sec.last().copied(), Some(0.0));
    }

    #[test]
    fn recommend_dsp_preset_selects_intelligent_presets_for_normal_energy_tracks() {
        let mut f = make_analysis("r1", Some(124.0), Some("8A"), Some(-14.0), 180.0);
        f.average_energy = 0.38;
        let mut t = make_analysis("r2", Some(124.0), Some("9A"), Some(-14.0), 180.0);
        t.average_energy = 0.40;
        assert_eq!(
            planner::recommend_dsp_preset(Some(&f), Some(&t), KeyCompatibilityLevel::HarmonicMatch),
            crate::transition_planner::models::TransitionFxStyle::BassSwap
        );
        assert_eq!(
            planner::recommend_dsp_preset(Some(&f), Some(&t), KeyCompatibilityLevel::Unknown),
            crate::transition_planner::models::TransitionFxStyle::BassSwap
        );
        t.average_energy = 0.56; // +0.18 energy lift
        assert_eq!(
            planner::recommend_dsp_preset(Some(&f), Some(&t), KeyCompatibilityLevel::Compatible),
            crate::transition_planner::models::TransitionFxStyle::Rise
        );
        t.average_energy = 0.20; // -0.18 energy drop
        assert_eq!(
            planner::recommend_dsp_preset(Some(&f), Some(&t), KeyCompatibilityLevel::Compatible),
            crate::transition_planner::models::TransitionFxStyle::EchoTail
        );
    }
}
