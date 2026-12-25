use std::f64::consts::FRAC_PI_2;

use serde::{Deserialize, Serialize};

use super::models::{
    TransitionEqPlanMode, TransitionPlan, TransitionStrategy, TransitionVolumeProfile,
};

pub const TRANSITION_FX_PLAN_SCHEMA_VERSION: u32 = 1;
pub const DEFAULT_FX_CURVE_STEPS: u32 = 32;
pub const ALLPASS_NEUTRAL_FREQ_HZ: f64 = 18_000.0;
pub const INSTANT_CUT_THRESHOLD_SEC: f64 = 0.1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "kebab-case")]
pub enum LegacyFxPreset {
    Fade,
    Rise,
    Muffle,
    BassSwap,
    BassCut,
}

impl LegacyFxPreset {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fade => "fade",
            Self::Rise => "rise",
            Self::Muffle => "muffle",
            Self::BassSwap => "bass-swap",
            Self::BassCut => "bass-cut",
        }
    }

    pub fn from_preset_str(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "rise" => Self::Rise,
            "muffle" => Self::Muffle,
            "bass-swap" | "bass_swap" | "bassswap" => Self::BassSwap,
            "bass-cut" | "bass_cut" | "basscut" => Self::BassCut,
            _ => Self::Fade,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "kebab-case")]
pub enum FxVolumeCurve {
    EqualPower,
    SCurve,
    Linear,
}

impl FxVolumeCurve {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::EqualPower => "equal-power",
            Self::SCurve => "s-curve",
            Self::Linear => "linear",
        }
    }

    pub fn from_curve_str(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "linear" => Self::Linear,
            "s-curve" | "s_curve" | "scurve" => Self::SCurve,
            _ => Self::EqualPower,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "lowercase")]
pub enum FxFilterType {
    Allpass,
    Lowpass,
    Highpass,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "lowercase")]
pub enum FxRampKind {
    Set,
    Exponential,
    Linear,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum FxExecutionPhase {
    Planned,
    Armed,
    Executing,
    Completed,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum FxCancelReason {
    Seek,
    Skip,
    Pause,
    QueueChange,
    ModeChange,
    Superseded,
    Error,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct FxFilterKeyframe {
    pub at_now: bool,
    pub offset_ratio: f64,
    pub freq_hz: f64,
    pub ramp: FxRampKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct FxFilterLane {
    pub filter_type: FxFilterType,
    pub q: Option<f64>,
    pub initial_freq_hz: f64,
    pub keyframes: Vec<FxFilterKeyframe>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct FxGainAutomation {
    pub curve: FxVolumeCurve,
    pub steps: u32,
    pub in_curve: Vec<f32>,
    pub out_curve: Vec<f32>,
    pub hold_during_delay: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct FxTransitionLifecycle {
    pub transition_id: u64,
    pub phase: FxExecutionPhase,
    pub pre_start_reset_to_allpass: bool,
    pub cancel_previous_automation: bool,
    pub requires_audio_clock: bool,
    pub cancellable_on_seek: bool,
    pub cancellable_on_skip: bool,
    pub cancellable_on_queue_change: bool,
    pub preserve_on_pause: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct TransitionFxPlan {
    pub schema_version: u32,
    pub preset: LegacyFxPreset,
    pub volume_curve: FxVolumeCurve,
    pub duration_sec: f64,
    pub delay_sec: f64,
    pub is_instant_cut: bool,
    pub gain: FxGainAutomation,
    pub incoming_filter: FxFilterLane,
    pub outgoing_filter: FxFilterLane,
    pub lifecycle: FxTransitionLifecycle,
    pub incoming_gain_linear: f64,
    pub outgoing_gain_linear: f64,
    pub headroom_db: f64,
}

/// Sample normalized `(incoming, outgoing)` linear gain at `t in [0.0, 1.0]`.
/// Matches the existing WebAudio Legacy curves bit-for-bit.
pub fn sample_volume_curve(curve: FxVolumeCurve, t: f64) -> (f64, f64) {
    let t = t.clamp(0.0, 1.0);
    match curve {
        FxVolumeCurve::Linear => (t, 1.0 - t),
        FxVolumeCurve::SCurve => {
            let s = t * t * (3.0 - 2.0 * t);
            let in_g = (s * FRAC_PI_2).sin().powf(1.15);
            let out_g = (s * FRAC_PI_2).cos().powf(1.15);
            (in_g, out_g)
        }
        FxVolumeCurve::EqualPower => {
            let in_g = (t * FRAC_PI_2).sin().powf(1.15);
            let out_g = (t * FRAC_PI_2).cos().powf(1.15);
            (in_g, out_g)
        }
    }
}

pub fn build_gain_automation(
    curve: FxVolumeCurve,
    steps: u32,
    delay_sec: f64,
    is_instant_cut: bool,
) -> FxGainAutomation {
    if is_instant_cut {
        return FxGainAutomation {
            curve,
            steps: 1,
            in_curve: vec![1.0],
            out_curve: vec![0.0],
            hold_during_delay: false,
        };
    }

    let safe_steps = steps.max(2);
    let mut in_curve = Vec::with_capacity(safe_steps as usize);
    let mut out_curve = Vec::with_capacity(safe_steps as usize);
    let denom = (safe_steps - 1) as f64;
    for i in 0..safe_steps {
        let t = i as f64 / denom;
        let (in_g, out_g) = sample_volume_curve(curve, t);
        in_curve.push(in_g as f32);
        out_curve.push(out_g as f32);
    }

    FxGainAutomation {
        curve,
        steps: safe_steps,
        in_curve,
        out_curve,
        hold_during_delay: delay_sec > 0.0,
    }
}

fn allpass_lane() -> FxFilterLane {
    FxFilterLane {
        filter_type: FxFilterType::Allpass,
        q: None,
        initial_freq_hz: ALLPASS_NEUTRAL_FREQ_HZ,
        keyframes: Vec::new(),
    }
}

pub fn build_filter_lanes_for_preset(
    preset: LegacyFxPreset,
    is_instant_cut: bool,
) -> (FxFilterLane, FxFilterLane) {
    if is_instant_cut {
        return (allpass_lane(), allpass_lane());
    }

    match preset {
        LegacyFxPreset::Fade => (allpass_lane(), allpass_lane()),
        LegacyFxPreset::Rise => (
            FxFilterLane {
                filter_type: FxFilterType::Lowpass,
                q: Some(1.1),
                initial_freq_hz: 350.0,
                keyframes: vec![
                    FxFilterKeyframe {
                        at_now: false,
                        offset_ratio: 0.0,
                        freq_hz: 350.0,
                        ramp: FxRampKind::Set,
                    },
                    FxFilterKeyframe {
                        at_now: false,
                        offset_ratio: 1.0,
                        freq_hz: ALLPASS_NEUTRAL_FREQ_HZ,
                        ramp: FxRampKind::Exponential,
                    },
                ],
            },
            FxFilterLane {
                filter_type: FxFilterType::Highpass,
                q: None,
                initial_freq_hz: 60.0,
                keyframes: vec![
                    FxFilterKeyframe {
                        at_now: true,
                        offset_ratio: 0.0,
                        freq_hz: 60.0,
                        ramp: FxRampKind::Set,
                    },
                    FxFilterKeyframe {
                        at_now: false,
                        offset_ratio: 0.0,
                        freq_hz: 60.0,
                        ramp: FxRampKind::Set,
                    },
                    FxFilterKeyframe {
                        at_now: false,
                        offset_ratio: 1.0,
                        freq_hz: 1_400.0,
                        ramp: FxRampKind::Exponential,
                    },
                ],
            },
        ),
        LegacyFxPreset::Muffle => (
            allpass_lane(),
            FxFilterLane {
                filter_type: FxFilterType::Lowpass,
                q: Some(0.9),
                initial_freq_hz: ALLPASS_NEUTRAL_FREQ_HZ,
                keyframes: vec![
                    FxFilterKeyframe {
                        at_now: true,
                        offset_ratio: 0.0,
                        freq_hz: ALLPASS_NEUTRAL_FREQ_HZ,
                        ramp: FxRampKind::Set,
                    },
                    FxFilterKeyframe {
                        at_now: false,
                        offset_ratio: 0.0,
                        freq_hz: ALLPASS_NEUTRAL_FREQ_HZ,
                        ramp: FxRampKind::Set,
                    },
                    FxFilterKeyframe {
                        at_now: false,
                        offset_ratio: 1.0,
                        freq_hz: 250.0,
                        ramp: FxRampKind::Exponential,
                    },
                ],
            },
        ),
        LegacyFxPreset::BassSwap => (
            FxFilterLane {
                filter_type: FxFilterType::Lowpass,
                q: Some(0.9),
                initial_freq_hz: 120.0,
                keyframes: vec![
                    FxFilterKeyframe {
                        at_now: true,
                        offset_ratio: 0.0,
                        freq_hz: 120.0,
                        ramp: FxRampKind::Set,
                    },
                    FxFilterKeyframe {
                        at_now: false,
                        offset_ratio: 0.5,
                        freq_hz: 120.0,
                        ramp: FxRampKind::Set,
                    },
                    FxFilterKeyframe {
                        at_now: false,
                        offset_ratio: 1.0,
                        freq_hz: ALLPASS_NEUTRAL_FREQ_HZ,
                        ramp: FxRampKind::Exponential,
                    },
                ],
            },
            FxFilterLane {
                filter_type: FxFilterType::Lowpass,
                q: Some(0.9),
                initial_freq_hz: ALLPASS_NEUTRAL_FREQ_HZ,
                keyframes: vec![
                    FxFilterKeyframe {
                        at_now: true,
                        offset_ratio: 0.0,
                        freq_hz: ALLPASS_NEUTRAL_FREQ_HZ,
                        ramp: FxRampKind::Set,
                    },
                    FxFilterKeyframe {
                        at_now: false,
                        offset_ratio: 0.5,
                        freq_hz: ALLPASS_NEUTRAL_FREQ_HZ,
                        ramp: FxRampKind::Set,
                    },
                    FxFilterKeyframe {
                        at_now: false,
                        offset_ratio: 1.0,
                        freq_hz: 120.0,
                        ramp: FxRampKind::Exponential,
                    },
                ],
            },
        ),
        LegacyFxPreset::BassCut => (
            FxFilterLane {
                filter_type: FxFilterType::Lowpass,
                q: Some(0.9),
                initial_freq_hz: 120.0,
                keyframes: vec![
                    FxFilterKeyframe {
                        at_now: true,
                        offset_ratio: 0.0,
                        freq_hz: 120.0,
                        ramp: FxRampKind::Set,
                    },
                    FxFilterKeyframe {
                        at_now: false,
                        offset_ratio: 0.5,
                        freq_hz: 120.0,
                        ramp: FxRampKind::Set,
                    },
                    FxFilterKeyframe {
                        at_now: false,
                        offset_ratio: 1.0,
                        freq_hz: ALLPASS_NEUTRAL_FREQ_HZ,
                        ramp: FxRampKind::Exponential,
                    },
                ],
            },
            FxFilterLane {
                filter_type: FxFilterType::Lowpass,
                q: Some(0.9),
                initial_freq_hz: ALLPASS_NEUTRAL_FREQ_HZ,
                keyframes: vec![
                    FxFilterKeyframe {
                        at_now: true,
                        offset_ratio: 0.0,
                        freq_hz: ALLPASS_NEUTRAL_FREQ_HZ,
                        ramp: FxRampKind::Set,
                    },
                    FxFilterKeyframe {
                        at_now: false,
                        offset_ratio: 0.0,
                        freq_hz: ALLPASS_NEUTRAL_FREQ_HZ,
                        ramp: FxRampKind::Set,
                    },
                    FxFilterKeyframe {
                        at_now: false,
                        offset_ratio: 0.25,
                        freq_hz: 120.0,
                        ramp: FxRampKind::Exponential,
                    },
                    FxFilterKeyframe {
                        at_now: false,
                        offset_ratio: 0.6,
                        freq_hz: 120.0,
                        ramp: FxRampKind::Set,
                    },
                ],
            },
        ),
    }
}

pub fn build_fx_plan_for_preset(
    preset: LegacyFxPreset,
    volume_curve: FxVolumeCurve,
    duration_sec: f64,
    delay_sec: f64,
    transition_id: u64,
) -> TransitionFxPlan {
    let safe_duration = if duration_sec.is_finite() && duration_sec > 0.0 {
        duration_sec
    } else {
        0.0
    };
    let safe_delay = if delay_sec.is_finite() && delay_sec > 0.0 {
        delay_sec
    } else {
        0.0
    };
    let is_instant_cut = safe_duration <= INSTANT_CUT_THRESHOLD_SEC;
    let effective_duration = if is_instant_cut { 0.0 } else { safe_duration };
    let effective_delay = if is_instant_cut { 0.0 } else { safe_delay };
    let (incoming_filter, outgoing_filter) = build_filter_lanes_for_preset(preset, is_instant_cut);
    let gain = build_gain_automation(
        volume_curve,
        DEFAULT_FX_CURVE_STEPS,
        effective_delay,
        is_instant_cut,
    );

    TransitionFxPlan {
        schema_version: TRANSITION_FX_PLAN_SCHEMA_VERSION,
        preset,
        volume_curve,
        duration_sec: effective_duration,
        delay_sec: effective_delay,
        is_instant_cut,
        gain,
        incoming_filter,
        outgoing_filter,
        lifecycle: FxTransitionLifecycle {
            transition_id,
            phase: FxExecutionPhase::Planned,
            pre_start_reset_to_allpass: true,
            cancel_previous_automation: true,
            requires_audio_clock: !is_instant_cut,
            cancellable_on_seek: true,
            cancellable_on_skip: true,
            cancellable_on_queue_change: true,
            preserve_on_pause: true,
        },
        incoming_gain_linear: 1.0,
        outgoing_gain_linear: 1.0,
        headroom_db: 0.0,
    }
}

pub fn map_transition_plan_to_fx_style(plan: &TransitionPlan) -> (LegacyFxPreset, FxVolumeCurve) {
    match plan.strategy {
        TransitionStrategy::BeatBlend => {
            let preset = if plan.eq_mode != TransitionEqPlanMode::None {
                LegacyFxPreset::BassSwap
            } else {
                LegacyFxPreset::Muffle
            };
            (preset, FxVolumeCurve::EqualPower)
        }
        TransitionStrategy::BassSwap => (LegacyFxPreset::BassSwap, FxVolumeCurve::EqualPower),
        TransitionStrategy::PhraseMix => (LegacyFxPreset::Rise, FxVolumeCurve::EqualPower),
        TransitionStrategy::EnergyMatch => (LegacyFxPreset::Muffle, FxVolumeCurve::SCurve),
        TransitionStrategy::SmoothFade
        | TransitionStrategy::Gapless
        | TransitionStrategy::Manual => {
            let curve = if plan.volume_profile == TransitionVolumeProfile::Smooth {
                FxVolumeCurve::SCurve
            } else {
                FxVolumeCurve::EqualPower
            };
            (LegacyFxPreset::Fade, curve)
        }
    }
}

pub fn build_fx_plan_from_transition(
    plan: &TransitionPlan,
    transition_id: u64,
    delay_sec: f64,
) -> TransitionFxPlan {
    let (preset, volume_curve) = map_transition_plan_to_fx_style(plan);
    let dur = if plan.duration_sec.is_finite() && plan.duration_sec >= 0.0 {
        plan.duration_sec.clamp(0.2, 14.0)
    } else {
        6.0
    };
    let mut fx = build_fx_plan_for_preset(preset, volume_curve, dur, delay_sec, transition_id);
    fx.incoming_gain_linear = if plan.incoming_gain_linear.is_finite() {
        plan.incoming_gain_linear
    } else {
        1.0
    };
    fx.outgoing_gain_linear = if plan.outgoing_gain_linear.is_finite() {
        plan.outgoing_gain_linear
    } else {
        1.0
    };
    fx.headroom_db = if plan.headroom_db.is_finite() {
        plan.headroom_db
    } else {
        0.0
    };
    fx
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transition_planner::models::{
        KeyCompatibilityLevel, TransitionFilterMode, TransitionFxStyle, TransitionLoopMode,
        TransitionRecipe, TransitionTimeStretchMode, TRANSITION_PLANNER_VERSION,
        TRANSITION_PLAN_SCHEMA_VERSION,
    };

    fn sample_transition_plan(strategy: TransitionStrategy) -> TransitionPlan {
        TransitionPlan {
            schema_version: TRANSITION_PLAN_SCHEMA_VERSION,
            planner_version: TRANSITION_PLANNER_VERSION,
            from_track_id: "ym:1".to_string(),
            to_track_id: "ym:2".to_string(),
            from_analysis_version: 2,
            to_analysis_version: 2,
            strategy,
            fallback_strategy: TransitionStrategy::SmoothFade,
            fallback_reason: None,
            out_start_source_sec: 120.0,
            out_end_source_sec: 128.0,
            in_start_source_sec: 4.0,
            alternative_in_cues_sec: Vec::new(),
            out_start_render_sec: 120.0,
            dsp_latency_compensation_sec: 0.0,
            duration_sec: 8.0,
            duration_bars: Some(4),
            skipped_outro_sec: 10.0,
            skipped_intro_sec: 4.0,
            from_bpm: Some(124.0),
            to_bpm: Some(124.0),
            target_tempo_ratio: 1.0,
            preserve_pitch: true,
            half_double_matched: false,
            key_compatibility: KeyCompatibilityLevel::HarmonicMatch,
            from_camelot: Some("8A".to_string()),
            to_camelot: Some("8A".to_string()),
            energy_delta: Some(0.05),
            volume_profile: TransitionVolumeProfile::Overlap,
            eq_mode: TransitionEqPlanMode::CenterBassSwap,
            filter_mode: TransitionFilterMode::LowPass,
            fx_style: TransitionFxStyle::BassSwap,
            bass_swap_midpoint_ratio: 0.5,
            outgoing_gain_linear: 0.92,
            incoming_gain_linear: 0.95,
            headroom_db: -1.5,
            recipe: TransitionRecipe {
                recipe_name: "BassSwap".to_string(),
                gain_profile: TransitionVolumeProfile::Overlap,
                eq_mode: TransitionEqPlanMode::CenterBassSwap,
                filter_mode: TransitionFilterMode::LowPass,
                tempo_mode: TransitionTimeStretchMode::PitchLock,
                loop_mode: TransitionLoopMode::None,
                loop_duration_beats: 0,
                fx_style: TransitionFxStyle::BassSwap,
                vocal_pocket_db: 0.0,
                echo_tail_wet: 0.0,
                reverb_wash_wet: 0.0,
                drop_swap_active: false,
                suitability_score: 0.9,
                selection_reasons: vec!["Test recipe".to_string()],
            },
            confidence: 0.9,
            reasons: vec!["Compatible BPM and key".to_string()],
            from_global_tempo_stability: None,
            to_global_tempo_stability: None,
            from_local_tempo_stability: None,
            to_local_tempo_stability: None,
            from_bpm_confidence: None,
            to_bpm_confidence: None,
            from_beat_grid_confidence: None,
            to_beat_grid_confidence: None,
            from_downbeat_confidence: None,
            to_downbeat_confidence: None,
            half_double_interpretation: "none".to_string(),
            failed_condition_detail: None,
            rejected_strategies: Vec::new(),
            planning_time_us: 15,
            account_epoch: 1,
            queue_generation: 1,
            settings_fingerprint: 0,
        }
    }

    #[test]
    fn legacy_presets_preserve_exact_filter_and_gain_contracts() {
        for preset in [
            LegacyFxPreset::Fade,
            LegacyFxPreset::Rise,
            LegacyFxPreset::Muffle,
            LegacyFxPreset::BassSwap,
            LegacyFxPreset::BassCut,
        ] {
            let fx = build_fx_plan_for_preset(preset, FxVolumeCurve::EqualPower, 6.0, 0.25, 42);
            assert_eq!(fx.schema_version, TRANSITION_FX_PLAN_SCHEMA_VERSION);
            assert_eq!(fx.preset, preset);
            assert!(!fx.is_instant_cut);
            assert_eq!(fx.gain.steps, 32);
            assert_eq!(fx.gain.in_curve.len(), 32);
            assert_eq!(fx.gain.out_curve.len(), 32);
            assert!(fx.gain.hold_during_delay);
            assert!((fx.gain.in_curve[0] - 0.0).abs() < 1e-6);
            assert!((fx.gain.in_curve[31] - 1.0).abs() < 1e-6);
            assert!((fx.gain.out_curve[0] - 1.0).abs() < 1e-6);
            assert!((fx.gain.out_curve[31] - 0.0).abs() < 1e-6);
            assert!(fx.lifecycle.pre_start_reset_to_allpass);
            assert!(fx.lifecycle.cancel_previous_automation);
            assert!(fx.lifecycle.preserve_on_pause);
            assert_eq!(fx.lifecycle.transition_id, 42);
        }

        let rise = build_fx_plan_for_preset(
            LegacyFxPreset::Rise,
            FxVolumeCurve::EqualPower,
            6.0,
            0.0,
            1,
        );
        assert_eq!(rise.incoming_filter.filter_type, FxFilterType::Lowpass);
        assert_eq!(rise.incoming_filter.q, Some(1.1));
        assert_eq!(rise.incoming_filter.initial_freq_hz, 350.0);
        assert_eq!(rise.outgoing_filter.filter_type, FxFilterType::Highpass);
        assert_eq!(rise.outgoing_filter.initial_freq_hz, 60.0);

        let bass_cut = build_fx_plan_for_preset(
            LegacyFxPreset::BassCut,
            FxVolumeCurve::EqualPower,
            6.0,
            0.0,
            2,
        );
        assert_eq!(bass_cut.outgoing_filter.keyframes.len(), 4);
        assert_eq!(bass_cut.outgoing_filter.keyframes[2].offset_ratio, 0.25);
        assert_eq!(bass_cut.outgoing_filter.keyframes[3].offset_ratio, 0.6);
    }

    #[test]
    fn instant_cut_disables_filters_and_delay() {
        let fx = build_fx_plan_for_preset(
            LegacyFxPreset::BassSwap,
            FxVolumeCurve::SCurve,
            0.05,
            1.5,
            9,
        );
        assert!(fx.is_instant_cut);
        assert_eq!(fx.duration_sec, 0.0);
        assert_eq!(fx.delay_sec, 0.0);
        assert!(!fx.gain.hold_during_delay);
        assert_eq!(fx.gain.in_curve, vec![1.0]);
        assert_eq!(fx.gain.out_curve, vec![0.0]);
        assert_eq!(fx.incoming_filter.filter_type, FxFilterType::Allpass);
        assert_eq!(fx.outgoing_filter.filter_type, FxFilterType::Allpass);
    }

    #[test]
    fn maps_hybrid_strategies_without_changing_legacy_fx_mapping() {
        let beat = build_fx_plan_from_transition(
            &sample_transition_plan(TransitionStrategy::BeatBlend),
            11,
            0.0,
        );
        assert_eq!(beat.preset, LegacyFxPreset::BassSwap);
        assert_eq!(beat.volume_curve, FxVolumeCurve::EqualPower);
        assert!((beat.headroom_db - (-1.5)).abs() < 1e-6);

        let phrase = build_fx_plan_from_transition(
            &sample_transition_plan(TransitionStrategy::PhraseMix),
            12,
            0.0,
        );
        assert_eq!(phrase.preset, LegacyFxPreset::Rise);

        let energy = build_fx_plan_from_transition(
            &sample_transition_plan(TransitionStrategy::EnergyMatch),
            13,
            0.0,
        );
        assert_eq!(energy.preset, LegacyFxPreset::Muffle);
        assert_eq!(energy.volume_curve, FxVolumeCurve::SCurve);
    }
}
