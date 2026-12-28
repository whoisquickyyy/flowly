pub mod fx_plan;
pub mod models;
pub mod offline_render;
pub mod planner;
pub mod prerender_cache;

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

pub use fx_plan::{
    build_filter_lanes_for_preset, build_fx_plan_for_preset, build_fx_plan_from_transition,
    build_gain_automation, map_transition_plan_to_fx_style, sample_volume_curve,
    FxCancelReason, FxExecutionPhase, FxFilterKeyframe, FxFilterLane, FxFilterType,
    FxGainAutomation, FxRampKind, FxTransitionLifecycle, FxVolumeCurve, LegacyFxPreset,
    TransitionFxPlan, ALLPASS_NEUTRAL_FREQ_HZ, DEFAULT_FX_CURVE_STEPS, INSTANT_CUT_THRESHOLD_SEC,
    TRANSITION_FX_PLAN_SCHEMA_VERSION,
};

pub use models::{
    AutoMixSettingsInput, AutoMixTimelineMode, KeyCompatibilityLevel, ManualTransitionInput,
    TransitionEqPlanMode, TransitionFilterMode, TransitionFxStyle, TransitionLoopMode,
    TransitionPlan, TransitionPlanRequest, TransitionRecipe, TransitionStrategy,
    TransitionTimeStretchMode, TransitionVolumeProfile, TRANSITION_PLANNER_VERSION,
    TRANSITION_PLAN_SCHEMA_VERSION,
};
pub use planner::compute_canonical_normalization_gain;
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
    recent_fx: Mutex<VecDeque<TransitionFxStyle>>,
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
            recent_fx: Mutex::new(VecDeque::with_capacity(4)),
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

        let mut plan = build_transition_plan(req);
        if req.manual_override.is_none() && plan.strategy != TransitionStrategy::Gapless {
            if let Ok(mut recent) = self.recent_fx.lock() {
                let repeated_echo = plan.recipe.fx_style == TransitionFxStyle::EchoTail
                    && recent.contains(&TransitionFxStyle::EchoTail);
                let back_to_back_same = recent.back() == Some(&plan.recipe.fx_style);
                if repeated_echo {
                    plan.recipe.fx_style = TransitionFxStyle::FilterCut;
                    plan.fx_style = TransitionFxStyle::FilterCut;
                    plan.recipe.recipe_name = "FilterCut".to_string();
                    plan.recipe.echo_tail_wet = 0.0;
                    plan.recipe.reverb_wash_wet = 0.0;
                    plan.recipe.selection_reasons.push(
                        "Variety tie-break: avoided back-to-back EchoTail in favor of clean FilterCut".to_string(),
                    );
                } else if back_to_back_same && plan.recipe.fx_style == TransitionFxStyle::BassSwap {
                    plan.recipe.fx_style = TransitionFxStyle::SmoothFade;
                    plan.fx_style = TransitionFxStyle::SmoothFade;
                    plan.recipe.recipe_name = "CleanBlend".to_string();
                    plan.recipe.selection_reasons.push(
                        "Variety tie-break: alternated BassSwap with CleanBlend".to_string(),
                    );
                }
                if recent.len() >= 3 {
                    recent.pop_front();
                }
                recent.push_back(plan.recipe.fx_style);
            }
        }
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
            crate::transition_planner::models::TransitionFxStyle::BassSwap
        );
        t.average_energy = 0.60; // +0.22 energy lift -> Rise
        assert_eq!(
            planner::recommend_dsp_preset(Some(&f), Some(&t), KeyCompatibilityLevel::Compatible),
            crate::transition_planner::models::TransitionFxStyle::Rise
        );
        t.average_energy = 0.14; // -0.24 energy drop -> EchoTail
        assert_eq!(
            planner::recommend_dsp_preset(Some(&f), Some(&t), KeyCompatibilityLevel::Compatible),
            crate::transition_planner::models::TransitionFxStyle::EchoTail
        );
    }

    #[test]
    fn recipe_distribution_across_20_pairs_prefers_clean_mix_and_avoids_echo_tail_dominance() {
        let engine = TransitionPlannerEngine::new();
        let bpms = [92.0, 118.0, 124.0, 128.0, 136.0];
        let keys = ["8A", "9A", "8B", "3A", "1A", "5B"];
        let energies = [0.35, 0.42, 0.50, 0.45, 0.38];

        let mut echo_count = 0usize;
        let mut clean_count = 0usize;
        let mut total = 0usize;

        for i in 0..20 {
            let mut f = make_analysis(&format!("p_a_{i}"), Some(bpms[i % 5]), Some(keys[i % 6]), Some(-14.0), 180.0);
            f.average_energy = energies[i % 5];
            f.key_confidence = if i % 4 == 0 { 0.40 } else { 0.80 }; // some noisy keys
            f.tail_vocal = if i % 5 == 0 { 0.72 } else { 0.18 };

            let mut t = make_analysis(&format!("p_b_{i}"), Some(bpms[(i + 1) % 5]), Some(keys[(i + 2) % 6]), Some(-14.0), 180.0);
            t.average_energy = energies[(i + 1) % 5];
            t.key_confidence = if i % 4 == 0 { 0.42 } else { 0.82 };
            t.head_vocal = if i % 5 == 0 { 0.70 } else { 0.16 };

            let mut req = base_req(Some(f), Some(t));
            req.from_track_id = format!("p_a_{i}");
            req.to_track_id = format!("p_b_{i}");
            let plan = engine.plan(&req);
            total += 1;
            if plan.recipe.fx_style == TransitionFxStyle::EchoTail || plan.recipe.echo_tail_wet > 0.01 {
                echo_count += 1;
            } else {
                clean_count += 1;
            }
        }

        assert_eq!(total, 20);
        assert!(
            echo_count <= 6,
            "EchoTail dominated {} / 20 transitions! Clean={}",
            echo_count,
            clean_count
        );
        assert!(
            clean_count >= 14,
            "Expected clean musical mixing on >= 14/20 pairs, got {}",
            clean_count
        );
    }

    #[test]
    fn ab_audio_examples_and_20_pair_distribution_report() {
        let engine = TransitionPlannerEngine::new();
        let bpms = [92.0, 118.0, 124.0, 128.0, 136.0];
        let keys = ["8A", "9A", "8B", "3A", "1A", "5B"];
        let energies = [0.35, 0.42, 0.50, 0.20, 0.60];
        let mut counts: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();

        for i in 0..20 {
            let mut f = make_analysis(&format!("ab_a_{i}"), Some(bpms[i % 5]), Some(keys[i % 6]), Some(-14.0), 180.0);
            f.average_energy = energies[i % 5];
            f.key_confidence = if i % 4 == 0 { 0.40 } else { 0.80 };
            f.tail_vocal = if i % 5 == 0 { 0.72 } else { 0.18 };

            let mut t = make_analysis(&format!("ab_b_{i}"), Some(bpms[(i + 1) % 5]), Some(keys[(i + 2) % 6]), Some(-14.0), 180.0);
            t.average_energy = energies[(i + 2) % 5];
            t.key_confidence = if i % 4 == 0 { 0.42 } else { 0.82 };
            t.head_vocal = if i % 5 == 0 { 0.70 } else { 0.16 };

            let mut req = base_req(Some(f), Some(t));
            req.from_track_id = format!("ab_a_{i}");
            req.to_track_id = format!("ab_b_{i}");
            let plan = engine.plan(&req);
            *counts.entry(format!("{:?}", plan.recipe.fx_style)).or_insert(0) += 1;
            if i < 6 {
                println!(
                    "Pair {:02}: recipe={} fx={:?} reasons={:?}",
                    i + 1,
                    plan.recipe.recipe_name,
                    plan.recipe.fx_style,
                    plan.recipe.selection_reasons
                );
            }
        }
        println!("20-pair distribution: {:?}", counts);

        if std::env::var("FLOWLY_GENERATE_AB_WAV").as_deref() != Ok("1") {
            return;
        }

        let out_dir = std::path::PathBuf::from(
            "/Users/dmitrij/.gemini/antigravity/brain/fdd1c89c-c398-4da5-8a98-edad67231101/scratch",
        );
        let _ = std::fs::create_dir_all(&out_dir);

        let sr = 44100usize;
        let dur_sec = 8.0_f64;
        let total_frames = (sr as f64 * dur_sec) as usize;
        let mut out_pcm = Vec::with_capacity(total_frames * 2);
        let mut in_pcm = Vec::with_capacity(total_frames * 2);

        // Synthesize musical rhythmic test tones (A: 124 BPM bass+chords, B: 124 BPM brighter synth+bass)
        for i in 0..total_frames {
            let t = i as f64 / sr as f64;
            let beat = (t * 124.0 / 60.0).fract();
            let kick = if beat < 0.12 {
                let k_env = (1.0 - beat / 0.12).powi(2);
                (2.0 * std::f64::consts::PI * (55.0 + 90.0 * (1.0 - beat / 0.12)) * t).sin() * k_env * 0.48
            } else {
                0.0
            };
            let chord_a = (2.0 * std::f64::consts::PI * 220.0 * t).sin() * 0.16
                + (2.0 * std::f64::consts::PI * 261.63 * t).sin() * 0.12
                + (2.0 * std::f64::consts::PI * 329.63 * t).sin() * 0.10;
            let s_a = (kick + chord_a) as f32;
            out_pcm.push(s_a);
            out_pcm.push(s_a);

            let arp_freq = match ((t * 124.0 / 30.0) as usize) % 4 {
                0 => 293.66,
                1 => 349.23,
                2 => 440.0,
                _ => 523.25,
            };
            let synth_b = (2.0 * std::f64::consts::PI * arp_freq * t).sin() * 0.18
                + (2.0 * std::f64::consts::PI * (arp_freq * 2.0) * t).sin() * 0.06;
            let s_b = (kick * 0.95 + synth_b) as f32;
            in_pcm.push(s_b);
            in_pcm.push(s_b);
        }

        // Helper to write 16-bit stereo WAV
        let write_wav = |path: &std::path::Path, stereo: &[f32]| {
            let mut bytes = Vec::with_capacity(44 + stereo.len() * 2);
            let data_bytes = (stereo.len() * 2) as u32;
            bytes.extend_from_slice(b"RIFF");
            bytes.extend_from_slice(&(36 + data_bytes).to_le_bytes());
            bytes.extend_from_slice(b"WAVEfmt ");
            bytes.extend_from_slice(&16u32.to_le_bytes());
            bytes.extend_from_slice(&1u16.to_le_bytes()); // PCM
            bytes.extend_from_slice(&2u16.to_le_bytes()); // stereo
            bytes.extend_from_slice(&(sr as u32).to_le_bytes());
            bytes.extend_from_slice(&((sr * 4) as u32).to_le_bytes());
            bytes.extend_from_slice(&4u16.to_le_bytes());
            bytes.extend_from_slice(&16u16.to_le_bytes());
            bytes.extend_from_slice(b"data");
            bytes.extend_from_slice(&data_bytes.to_le_bytes());
            for &s in stereo {
                let q = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
                bytes.extend_from_slice(&q.to_le_bytes());
            }
            std::fs::write(path, bytes).expect("write wav");
        };

        // 1. BEFORE simulation: old 68% wet muddy delay on combined mix (slapback + smearing)
        let mut before_pcm = vec![0.0_f32; total_frames * 2];
        let delay_samples = (0.242 * sr as f64) as usize;
        let mut d_buf_l = vec![0.0_f32; delay_samples];
        let mut d_buf_r = vec![0.0_f32; delay_samples];
        let mut d_idx = 0usize;
        let mut lp_l = 0.0_f32;
        let mut lp_r = 0.0_f32;
        for i in 0..total_frames {
            let u = i as f64 / total_frames as f64;
            let (og, ig) = crate::transition_planner::offline_render::eval_equal_power_gains(u);
            let mix_l = out_pcm[i * 2] * og as f32 + in_pcm[i * 2] * ig as f32;
            let mix_r = out_pcm[i * 2 + 1] * og as f32 + in_pcm[i * 2 + 1] * ig as f32;
            let wet = (0.68 * (1.0 - u * 0.45)) as f32;
            let dl = d_buf_l[d_idx];
            let dr = d_buf_r[d_idx];
            lp_l += 0.14 * (mix_l + dl * 0.46 - lp_l);
            lp_r += 0.14 * (mix_r + dr * 0.46 - lp_r);
            d_buf_l[d_idx] = lp_l;
            d_buf_r[d_idx] = lp_r;
            d_idx = (d_idx + 1) % delay_samples;
            before_pcm[i * 2] = (mix_l + dl * wet).clamp(-0.98, 0.98);
            before_pcm[i * 2 + 1] = (mix_r + dr * wet).clamp(-0.98, 0.98);
        }
        write_wav(&out_dir.join("before_echo_68pct_lp_master.wav"), &before_pcm);

        let mut ab_req = base_req(
            Some(make_analysis("ab_out", Some(124.0), Some("8A"), Some(-14.0), 180.0)),
            Some(make_analysis("ab_in", Some(124.0), Some("8A"), Some(-14.0), 180.0)),
        );
        ab_req.from_track_id = "ab_out".to_string();
        ab_req.to_track_id = "ab_in".to_string();

        // 2. AFTER: new EchoTail (isolated outgoing deck, tempo-synced, 28% bell wet, HP-swept)
        let mut echo_plan = engine.plan(&ab_req);
        echo_plan.out_start_source_sec = 0.0;
        echo_plan.out_end_source_sec = dur_sec;
        echo_plan.in_start_source_sec = 0.0;
        echo_plan.duration_sec = dur_sec;
        echo_plan.fx_style = TransitionFxStyle::EchoTail;
        echo_plan.recipe = TransitionRecipe {
            recipe_name: "EchoOut".to_string(),
            gain_profile: TransitionVolumeProfile::Fade,
            eq_mode: TransitionEqPlanMode::EarlyBassSwap,
            filter_mode: TransitionFilterMode::HighPass,
            tempo_mode: TransitionTimeStretchMode::None,
            loop_mode: TransitionLoopMode::None,
            loop_duration_beats: 0,
            fx_style: TransitionFxStyle::EchoTail,
            vocal_pocket_db: 0.0,
            echo_tail_wet: 0.28,
            reverb_wash_wet: 0.0,
            drop_swap_active: false,
            suitability_score: 0.90,
            selection_reasons: vec!["A/B test EchoOut".to_string()],
        };
        let after_echo = crate::transition_planner::offline_render::render_composite_transition_stereo(
            &out_pcm,
            &in_pcm,
            sr as u32,
            &echo_plan,
        );
        write_wav(&out_dir.join("after_echo_28pct_hp_isolated.wav"), &after_echo.pcm_stereo);

        // 3. AFTER: clean BassSwap (no delay/reverb)
        let mut clean_plan = engine.plan(&ab_req);
        clean_plan.out_start_source_sec = 0.0;
        clean_plan.out_end_source_sec = dur_sec;
        clean_plan.in_start_source_sec = 0.0;
        clean_plan.duration_sec = dur_sec;
        clean_plan.fx_style = TransitionFxStyle::BassSwap;
        clean_plan.recipe = TransitionRecipe {
            recipe_name: "BassSwap".to_string(),
            gain_profile: TransitionVolumeProfile::Smooth,
            eq_mode: TransitionEqPlanMode::CenterBassSwap,
            filter_mode: TransitionFilterMode::None,
            tempo_mode: TransitionTimeStretchMode::None,
            loop_mode: TransitionLoopMode::None,
            loop_duration_beats: 0,
            fx_style: TransitionFxStyle::BassSwap,
            vocal_pocket_db: 0.0,
            echo_tail_wet: 0.0,
            reverb_wash_wet: 0.0,
            drop_swap_active: false,
            suitability_score: 0.95,
            selection_reasons: vec!["A/B test BassSwap".to_string()],
        };
        let clean_mix = crate::transition_planner::offline_render::render_composite_transition_stereo(
            &out_pcm,
            &in_pcm,
            sr as u32,
            &clean_plan,
        );
        write_wav(&out_dir.join("after_clean_bass_swap.wav"), &clean_mix.pcm_stereo);
        println!("Generated A/B WAV files in {}", out_dir.display());
    }

    #[test]
    fn render_10_diverse_transitions_and_loop_ab_wavs() {
        let engine = TransitionPlannerEngine::new();
        let sr = 48_000usize;
        let track_sec = 20.0f64;
        let total_frames = (track_sec * sr as f64) as usize;
        let synth_groove = |bpm: f64, bass_hz: f64, lead_hz: f64, vocal_amt: f32| -> Vec<f32> {
            let beat_samples = (60.0 / bpm * sr as f64).round() as usize;
            let mut out = vec![0.0f32; total_frames * 2];
            for i in 0..total_frames {
                let t = i as f64 / sr as f64;
                let beat_pos = (i % beat_samples.max(1)) as f64 / beat_samples.max(1) as f64;
                let kick = (-beat_pos * 14.0).exp() as f32 * (2.0 * std::f64::consts::PI * bass_hz * t).sin() as f32 * 0.42;
                let chord = (2.0 * std::f64::consts::PI * lead_hz * t).sin() as f32 * 0.14;
                let vocal = vocal_amt * (2.0 * std::f64::consts::PI * (lead_hz * 1.5) * t).sin() as f32 * (0.5 + 0.5 * (t * 3.0).sin() as f32) * 0.16;
                let s = (kick + chord + vocal).clamp(-0.9, 0.9);
                out[i * 2] = s;
                out[i * 2 + 1] = s * 0.96;
            }
            out
        };

        let pairs: Vec<(&str, f64, &str, f64, f64, &str, f64, f64, &str)> = vec![
            ("01_lofi_hiphop_85_88", 85.0, "4A", 0.15, 88.0, "4A", 0.12, -14.0, "outro"),
            ("02_house_124_126_loop", 124.0, "8A", 0.20, 126.0, "8A", 0.15, -13.0, "outro"),
            ("03_edm_dropswap_128_128", 128.0, "9B", 0.18, 128.0, "9B", 0.10, -11.0, "buildup"),
            ("04_phonk_trap_140_142", 140.0, "1A", 0.25, 142.0, "2A", 0.20, -10.5, "outro"),
            ("05_dnb_174_172_loop16", 174.0, "11A", 0.22, 172.0, "11A", 0.18, -11.0, "outro"),
            ("06_half_double_92_184", 92.0, "6A", 0.20, 184.0, "6A", 0.20, -13.0, "outro"),
            ("07_vocal_clash_skip_loop_118_120", 118.0, "7A", 0.80, 120.0, "7A", 0.78, -12.5, "chorus"),
            ("08_energy_drop_echo_130_102", 130.0, "5A", 0.30, 102.0, "5A", 0.20, -12.0, "outro"),
            ("09_key_clash_basscut_122_124", 122.0, "8A", 0.25, 124.0, "3B", 0.25, -12.0, "outro"),
            ("10_synthpop_112_114", 112.0, "10B", 0.35, 114.0, "10A", 0.30, -13.5, "instrumental"),
        ];

        let export_dir = std::env::var("FLOWLY_EXPORT_77_WAVS").ok().map(std::path::PathBuf::from);
        if let Some(ref dir) = export_dir {
            let _ = std::fs::create_dir_all(dir);
        }

        for (label, f_bpm, f_key, f_voc, t_bpm, t_key, t_voc, lufs, phrase_lbl) in pairs {
            let mut fa = make_analysis(label, Some(f_bpm), Some(f_key), Some(lufs), 180.0);
            fa.tail_vocal = f_voc;
            fa.tail_cue_sec = 176.0;
            fa.average_energy = if label.contains("energy_drop") { 0.88 } else { 0.68 };
            fa.phrases = vec![TrackPhraseSegment {
                start_sec: 164.0,
                end_sec: 180.0,
                energy: if phrase_lbl == "buildup" { 0.82 } else { 0.45 },
                label: phrase_lbl.to_string(),
                vocal_density: f_voc as f32,
                vocal_confidence: 0.8,
                confidence: 0.85,
                repetition_score: 0.4,
            }];
            let mut ta = make_analysis(&format!("{label}_to"), Some(t_bpm), Some(t_key), Some(lufs), 180.0);
            ta.head_vocal = t_voc;
            ta.head_cue_sec = 0.0;
            ta.average_energy = if label.contains("energy_drop") { 0.42 } else { 0.68 };
            if label.contains("dropswap") {
                ta.phrases = vec![TrackPhraseSegment {
                    start_sec: 6.0,
                    end_sec: 32.0,
                    energy: 0.88,
                    label: "drop".to_string(),
                    vocal_density: 0.1,
                    vocal_confidence: 0.8,
                    confidence: 0.9,
                    repetition_score: 0.6,
                }];
            }

            let mut req = base_req(Some(fa), Some(ta));
            req.from_track_id = label.into();
            req.to_track_id = format!("{label}_to");
            req.from_duration_sec = 180.0;
            req.from_position_sec = 150.0;
            req.to_duration_sec = 180.0;
            req.settings.preferred_crossfade_sec = 8.0;
            let mut plan = engine.plan(&req);

            if label.contains("vocal_clash_skip_loop") {
                assert_eq!(plan.recipe.loop_duration_beats, 0, "must NOT loop heavy vocal chorus");
                assert!(plan.recipe.vocal_pocket_db <= -1.5, "should still carve vocal pocket");
            }

            plan.out_start_source_sec = 11.0;
            plan.out_end_source_sec = 19.0;
            plan.in_start_source_sec = 0.0;
            plan.duration_sec = 7.5;

            let out_pcm = synth_groove(f_bpm, 55.0, 220.0, f_voc as f32);
            let in_pcm = synth_groove(t_bpm, 62.0, 261.6, t_voc as f32);
            let rendered = crate::transition_planner::offline_render::render_composite_transition_stereo(
                &out_pcm,
                &in_pcm,
                sr as u32,
                &plan,
            );
            assert!(rendered.report.peak_dbfs < -0.1, "{label} clipped: {}", rendered.report.peak_dbfs);
            assert!(rendered.pcm_stereo.iter().all(|s| s.is_finite()), "{label} has NaN");
            if let Some(ref dir) = export_dir {
                let path = dir.join(format!("{label}.wav"));
                let mut f = std::fs::File::create(&path).unwrap();
                use std::io::Write;
                let data_bytes = (rendered.pcm_stereo.len() * 2) as u32;
                f.write_all(b"RIFF").unwrap();
                f.write_all(&(36 + data_bytes).to_le_bytes()).unwrap();
                f.write_all(b"WAVEfmt ").unwrap();
                f.write_all(&16u32.to_le_bytes()).unwrap();
                f.write_all(&1u16.to_le_bytes()).unwrap();
                f.write_all(&2u16.to_le_bytes()).unwrap();
                f.write_all(&(sr as u32).to_le_bytes()).unwrap();
                f.write_all(&((sr * 4) as u32).to_le_bytes()).unwrap();
                f.write_all(&4u16.to_le_bytes()).unwrap();
                f.write_all(&16u16.to_le_bytes()).unwrap();
                f.write_all(b"data").unwrap();
                f.write_all(&data_bytes.to_le_bytes()).unwrap();
                for s in &rendered.pcm_stereo {
                    let q = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
                    f.write_all(&q.to_le_bytes()).unwrap();
                }
            }
        }
    }

    #[test]
    fn canonical_loudness_protects_true_peak_and_consistency() {
        let (db_loud, lin_loud, _) =
            compute_canonical_normalization_gain(-5.0, Some(1.0), -14.0, 1.0);
        assert!((db_loud - (-9.0)).abs() < 0.01);
        assert!((lin_loud - 0.355).abs() < 0.01);

        // Quiet track with near-0dBFS true peak must stay safely capped below -2.0 dBTP
        let (db_quiet, lin_quiet, _) =
            compute_canonical_normalization_gain(-20.0, Some(0.90), -14.0, 1.0);
        assert!(db_quiet < 0.0, "High-peak quiet track must not boost into clipping: db={db_quiet}");
        assert!(lin_quiet < 1.0);
    }
}
