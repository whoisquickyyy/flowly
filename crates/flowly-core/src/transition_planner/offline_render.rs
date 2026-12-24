use std::f64::consts::PI;

use super::models::{
    FfiDspFrame, TransitionEqPlanMode, TransitionFxStyle, TransitionPlan, TransitionVolumeProfile,
};

#[derive(Debug, Clone)]
pub struct OfflineRenderReport {
    pub total_frames: usize,
    pub peak_linear: f32,
    pub peak_dbfs: f64,
    pub max_step_delta: f32,
    pub clipped_samples: usize,
    pub overlap_frames: usize,
}

/// Evaluates the Phase 12C volume curve pair `(out_factor, in_factor)` at normalized `t in [0, 1]`.
pub fn eval_volume_curve(profile: TransitionVolumeProfile, t: f64) -> (f64, f64) {
    let t = t.clamp(0.0, 1.0);
    match profile {
        TransitionVolumeProfile::Overlap => {
            let out_f = if t < 0.72 { 1.0 } else { ((1.0 - t) / 0.28).max(0.0) };
            let in_f = if t > 0.25 { 1.0 } else { (t / 0.25).min(1.0) };
            (out_f, in_f)
        }
        TransitionVolumeProfile::Fade => {
            let out_f = (1.0 - t * 1.85).max(0.0);
            let in_f = ((t - 0.45) / 0.55).max(0.0);
            (out_f, in_f)
        }
        TransitionVolumeProfile::Smooth => {
            let out_f = (t * PI * 0.5).cos();
            let in_f = (t * PI * 0.5).sin();
            (out_f, in_f)
        }
    }
}

/// Evaluates the Phase 12C bass-swap low-band attenuation `[0, 1]` for outgoing and incoming decks.
pub fn eval_bass_swap_gains(mode: TransitionEqPlanMode, t: f64) -> (f64, f64) {
    let t = t.clamp(0.0, 1.0);
    match mode {
        TransitionEqPlanMode::CenterBassSwap => {
            let out_cut = (t * 2.2).min(1.0);
            let in_raise = ((t - 0.35) / 0.65).clamp(0.0, 1.0);
            (1.0 - out_cut, in_raise)
        }
        TransitionEqPlanMode::EarlyBassSwap => {
            let out_cut = (t * 3.5).min(1.0);
            let in_raise = ((t - 0.12) / 0.50).clamp(0.0, 1.0);
            (1.0 - out_cut, in_raise)
        }
        TransitionEqPlanMode::LateBassSwap => {
            let out_cut = ((t - 0.35) / 0.50).clamp(0.0, 1.0);
            let in_raise = ((t - 0.58) / 0.42).clamp(0.0, 1.0);
            (1.0 - out_cut, in_raise)
        }
        TransitionEqPlanMode::None => (1.0, 1.0),
    }
}

/// Renders an offline mono/stereo transition mix from two PCM signals according to `TransitionPlan`
/// and verifies peak ceiling, soft-limiter protection, and envelope continuity (click-free).
pub fn render_offline_transition(
    from_pcm: &[f32],
    to_pcm: &[f32],
    sample_rate: u32,
    plan: &TransitionPlan,
) -> (Vec<f32>, OfflineRenderReport) {
    let sr = sample_rate as f64;
    let out_start_frame = (plan.out_start_source_sec * sr).round() as usize;
    let out_end_frame = ((plan.out_end_source_sec * sr).round() as usize).min(from_pcm.len());
    let in_start_frame = ((plan.in_start_source_sec * sr).round() as usize).min(to_pcm.len());
    let overlap_frames = out_end_frame.saturating_sub(out_start_frame);

    let render_pre = (2.0 * sr) as usize;
    let pre_start = out_start_frame.saturating_sub(render_pre);
    let pre_frames = out_start_frame.saturating_sub(pre_start);
    let post_frames = ((2.0 * sr) as usize).min(to_pcm.len().saturating_sub(in_start_frame + overlap_frames));
    let total_frames = pre_frames + overlap_frames + post_frames;

    let mut mix = Vec::with_capacity(total_frames);
    let mut peak: f32 = 0.0;
    let mut max_step_delta: f32 = 0.0;
    let mut clipped = 0usize;
    let mut prev_sample = 0.0f32;

    // 1-pole 120 Hz lowpass/highpass split for bass-swap simulation
    let rc = 1.0 / (2.0 * PI * 120.0);
    let alpha = (1.0 / sr) / (rc + 1.0 / sr);
    let mut lp_out = 0.0f64;
    let mut lp_in = 0.0f64;

    // Soft-knee limiter at -2.0 dBFS (~0.794) with -0.5 dBFS ceiling (~0.944)
    let threshold = 0.794f64;
    let ceiling = 0.944f64;

    let mut in_cursor = in_start_frame as f64;

    for i in 0..total_frames {
        let mut s_out = 0.0f64;
        let mut s_in = 0.0f64;

        if i < pre_frames {
            let idx = pre_start + i;
            if idx < from_pcm.len() {
                s_out = from_pcm[idx] as f64 * plan.outgoing_gain_linear;
            }
        } else if i < pre_frames + overlap_frames {
            let o_idx = i - pre_frames;
            let t = if overlap_frames > 0 {
                o_idx as f64 / overlap_frames as f64
            } else {
                1.0
            };

            let (vol_out, vol_in) = eval_volume_curve(plan.volume_profile, t);
            let (bass_out, bass_in) = eval_bass_swap_gains(plan.eq_mode, t);

            let f_idx = out_start_frame + o_idx;
            if f_idx < from_pcm.len() {
                let raw = from_pcm[f_idx] as f64;
                lp_out += alpha * (raw - lp_out);
                let hp_out = raw - lp_out;
                s_out = (hp_out + lp_out * bass_out) * vol_out * plan.outgoing_gain_linear;
            }

            // Smoothstep tempo glide back to 1.0 over second half of overlap
            let cur_ratio = if (plan.target_tempo_ratio - 1.0).abs() > 0.004 {
                let u = ((t - 0.5) / 0.5).clamp(0.0, 1.0);
                let glide = u * u * (3.0 - 2.0 * u);
                plan.target_tempo_ratio + glide * (1.0 - plan.target_tempo_ratio)
            } else {
                1.0
            };

            let idx0 = (in_cursor.floor() as usize).min(to_pcm.len().saturating_sub(1));
            let idx1 = (idx0 + 1).min(to_pcm.len().saturating_sub(1));
            let frac = in_cursor - in_cursor.floor();
            let raw_in = to_pcm[idx0] as f64 * (1.0 - frac) + to_pcm[idx1] as f64 * frac;
            in_cursor += cur_ratio;

            lp_in += alpha * (raw_in - lp_in);
            let hp_in = raw_in - lp_in;
            s_in = (hp_in + lp_in * bass_in) * vol_in * plan.incoming_gain_linear;
        } else {
            let idx = (in_cursor.round() as usize).min(to_pcm.len().saturating_sub(1));
            s_in = to_pcm[idx] as f64 * plan.incoming_gain_linear;
            in_cursor += 1.0;
        }

        let mut summed = s_out + s_in;
        let abs_s = summed.abs();
        if abs_s > threshold {
            // Soft limiting compression above -2 dBFS
            let excess = abs_s - threshold;
            let compressed = threshold + (excess / (1.0 + excess * 4.0)).min(ceiling - threshold);
            summed = summed.signum() * compressed;
        }

        let out_f32 = summed as f32;
        if out_f32.abs() > peak {
            peak = out_f32.abs();
        }
        if out_f32.abs() > 0.999 {
            clipped += 1;
        }
        if i > 0 {
            let delta = (out_f32 - prev_sample).abs();
            if delta > max_step_delta {
                max_step_delta = delta;
            }
        }
        prev_sample = out_f32;
        mix.push(out_f32);
    }

    let peak_dbfs = if peak > 1e-9 {
        20.0 * (peak as f64).log10()
    } else {
        -120.0
    };

    (
        mix,
        OfflineRenderReport {
            total_frames,
            peak_linear: peak,
            peak_dbfs,
            max_step_delta,
            clipped_samples: clipped,
            overlap_frames,
        },
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegacyDspPreset {
    SmoothFade,
    Rise,
    Muffle,
    BassSwap,
    BassCut,
    FilterCut,
    VinylBrake,
    TapeWhoosh,
    CleanWhip,
    EchoTail,
}

#[inline]
pub fn eval_equal_power_gains(t: f64) -> (f64, f64) {
    let u = t.clamp(0.0, 1.0);
    let out_g = (u * std::f64::consts::FRAC_PI_2).cos().max(0.0).powf(1.15);
    let in_g = (u * std::f64::consts::FRAC_PI_2).sin().max(0.0).powf(1.15);
    (out_g, in_g)
}

#[inline]
pub fn eval_s_curve_gains(t: f64) -> (f64, f64) {
    let u = t.clamp(0.0, 1.0);
    let s = u * u * (3.0 - 2.0 * u);
    eval_equal_power_gains(s)
}

#[inline]
pub fn eval_exp_freq(from_hz: f64, to_hz: f64, t: f64) -> f64 {
    let u = t.clamp(0.0, 1.0);
    let f0 = from_hz.max(20.0);
    let f1 = to_hz.max(20.0);
    f0 * (f1 / f0).powf(u)
}

#[inline]
pub fn eval_dsp_frame(style: TransitionFxStyle, t: f64) -> FfiDspFrame {
    let u = if t.is_finite() { t.clamp(0.0, 1.0) } else { 0.0 };
    let (eq_out, eq_in) = eval_equal_power_gains(u);

    match style {
        TransitionFxStyle::SmoothFade => FfiDspFrame {
            out_gain: eq_out as f32,
            in_gain: eq_in as f32,
            out_bass_db: 0.0,
            in_bass_db: 0.0,
            out_filter_hz: 20000.0,
            out_filter_is_highpass: false,
            out_filter_bypass: true,
            out_rate: 1.0,
            delay_wet_pct: 0.0,
            trigger_whoosh: false,
        },
        TransitionFxStyle::Rise => {
            let (out_g, in_g) = eval_volume_curve(TransitionVolumeProfile::Overlap, u);
            let (b_out, b_in) = eval_bass_swap_gains(TransitionEqPlanMode::EarlyBassSwap, u);
            FfiDspFrame {
                out_gain: out_g as f32,
                in_gain: in_g as f32,
                out_bass_db: (-24.0 * (1.0 - b_out)) as f32,
                in_bass_db: (-24.0 * (1.0 - b_in)) as f32,
                out_filter_hz: eval_exp_freq(60.0, 2800.0, u) as f32,
                out_filter_is_highpass: true,
                out_filter_bypass: false,
                out_rate: 1.0,
                delay_wet_pct: 0.0,
                trigger_whoosh: false,
            }
        }
        TransitionFxStyle::Muffle => FfiDspFrame {
            out_gain: eq_out as f32,
            in_gain: eq_in as f32,
            out_bass_db: 0.0,
            in_bass_db: 0.0,
            out_filter_hz: eval_exp_freq(18000.0, 250.0, u) as f32,
            out_filter_is_highpass: false,
            out_filter_bypass: false,
            out_rate: 1.0,
            delay_wet_pct: 0.0,
            trigger_whoosh: false,
        },
        TransitionFxStyle::BassSwap => {
            let (out_g, in_g) = eval_volume_curve(TransitionVolumeProfile::Overlap, u);
            let (b_out, b_in) = eval_bass_swap_gains(TransitionEqPlanMode::CenterBassSwap, u);
            FfiDspFrame {
                out_gain: out_g as f32,
                in_gain: in_g as f32,
                out_bass_db: (-24.0 * (1.0 - b_out)) as f32,
                in_bass_db: (-24.0 * (1.0 - b_in)) as f32,
                out_filter_hz: 20000.0,
                out_filter_is_highpass: false,
                out_filter_bypass: true,
                out_rate: 1.0,
                delay_wet_pct: 0.0,
                trigger_whoosh: false,
            }
        }
        TransitionFxStyle::BassCut => {
            let (b_out, b_in) = eval_bass_swap_gains(TransitionEqPlanMode::EarlyBassSwap, u);
            FfiDspFrame {
                out_gain: eq_out as f32,
                in_gain: eq_in as f32,
                out_bass_db: (-24.0 * (1.0 - b_out)) as f32,
                in_bass_db: (-24.0 * (1.0 - b_in)) as f32,
                out_filter_hz: eval_exp_freq(40.0, 1400.0, u) as f32,
                out_filter_is_highpass: true,
                out_filter_bypass: false,
                out_rate: 1.0,
                delay_wet_pct: 0.0,
                trigger_whoosh: false,
            }
        }
        TransitionFxStyle::FilterCut => {
            let (out_g, in_g) = eval_volume_curve(TransitionVolumeProfile::Fade, u);
            let (b_out, b_in) = eval_bass_swap_gains(TransitionEqPlanMode::LateBassSwap, u);
            FfiDspFrame {
                out_gain: out_g as f32,
                in_gain: in_g as f32,
                out_bass_db: (-24.0 * (1.0 - b_out)) as f32,
                in_bass_db: (-24.0 * (1.0 - b_in)) as f32,
                out_filter_hz: eval_exp_freq(4500.0, 280.0, u) as f32,
                out_filter_is_highpass: false,
                out_filter_bypass: false,
                out_rate: 1.0,
                delay_wet_pct: 0.0,
                trigger_whoosh: false,
            }
        }
        TransitionFxStyle::VinylBrake => {
            // Matches Desktop vinyl-brake: rate drops 1.0 -> 0.25 by t^2, lowpass 4000 -> 240 Hz
            let out_g = (1.0 - u / 0.92).clamp(0.0, 1.0);
            let in_g = ((u - 0.28) / 0.52).clamp(0.0, 1.0);
            let rate = (1.0 - 0.75 * (u * u)).clamp(0.25, 1.0);
            FfiDspFrame {
                out_gain: out_g as f32,
                in_gain: in_g as f32,
                out_bass_db: 0.0,
                in_bass_db: 0.0,
                out_filter_hz: eval_exp_freq(4000.0, 240.0, u) as f32,
                out_filter_is_highpass: false,
                out_filter_bypass: false,
                out_rate: rate as f32,
                delay_wet_pct: 0.0,
                trigger_whoosh: false,
            }
        }
        TransitionFxStyle::TapeWhoosh => {
            // Matches Desktop tape-whoosh: highpass 80 -> 2200 Hz + bandpass whoosh buffer at start
            let out_g = (1.0 - u / 0.82).clamp(0.0, 1.0);
            let in_g = ((u - 0.35) / 0.55).clamp(0.0, 1.0);
            FfiDspFrame {
                out_gain: out_g as f32,
                in_gain: in_g as f32,
                out_bass_db: 0.0,
                in_bass_db: 0.0,
                out_filter_hz: eval_exp_freq(80.0, 2200.0, u) as f32,
                out_filter_is_highpass: true,
                out_filter_bypass: false,
                out_rate: 1.0,
                delay_wet_pct: 0.0,
                trigger_whoosh: u <= 0.02,
            }
        }
        TransitionFxStyle::CleanWhip => {
            // Matches Desktop clean-whip: crisp outgoing cut + separation + punchy incoming
            let out_g = (1.0 - u / 0.38).clamp(0.0, 1.0);
            let in_g = ((u - 0.55) / 0.34).clamp(0.0, 1.0);
            FfiDspFrame {
                out_gain: out_g as f32,
                in_gain: in_g as f32,
                out_bass_db: 0.0,
                in_bass_db: 0.0,
                out_filter_hz: 20000.0,
                out_filter_is_highpass: false,
                out_filter_bypass: true,
                out_rate: 1.0,
                delay_wet_pct: 0.0,
                trigger_whoosh: false,
            }
        }
        TransitionFxStyle::EchoTail => {
            // Matches Desktop echo-tail: lowpass 4500 -> 360 Hz + wet delay tail (68% -> 18%)
            let out_g = (1.0 - u / 0.90).clamp(0.0, 1.0);
            let in_g = ((u - 0.38) / 0.50).clamp(0.0, 1.0);
            let wet = 68.0 * (1.0 - u * 0.72);
            FfiDspFrame {
                out_gain: out_g as f32,
                in_gain: in_g as f32,
                out_bass_db: 0.0,
                in_bass_db: 0.0,
                out_filter_hz: eval_exp_freq(4500.0, 360.0, u) as f32,
                out_filter_is_highpass: false,
                out_filter_bypass: false,
                out_rate: 1.0,
                delay_wet_pct: wet.clamp(0.0, 100.0) as f32,
                trigger_whoosh: false,
            }
        }
    }
}

pub fn bake_dsp_curve(style: TransitionFxStyle, steps: u32) -> Vec<FfiDspFrame> {
    let n = steps.clamp(2, 256);
    (0..n)
        .map(|i| {
            let t = i as f64 / (n - 1) as f64;
            eval_dsp_frame(style, t)
        })
        .collect()
}

#[cfg(test)]
mod legacy_dsp_tests {
    use super::*;

    #[test]
    fn phase18_all_10_dsp_presets_bake_cleanly_and_match_bounds() {
        let presets = [
            TransitionFxStyle::SmoothFade,
            TransitionFxStyle::Rise,
            TransitionFxStyle::Muffle,
            TransitionFxStyle::BassSwap,
            TransitionFxStyle::BassCut,
            TransitionFxStyle::FilterCut,
            TransitionFxStyle::VinylBrake,
            TransitionFxStyle::TapeWhoosh,
            TransitionFxStyle::CleanWhip,
            TransitionFxStyle::EchoTail,
        ];
        for preset in presets {
            let curve = bake_dsp_curve(preset, 32);
            assert_eq!(curve.len(), 32);
            for f in &curve {
                assert!(f.out_gain.is_finite() && (0.0..=1.0).contains(&f.out_gain));
                assert!(f.in_gain.is_finite() && (0.0..=1.0).contains(&f.in_gain));
                assert!(f.out_filter_hz.is_finite() && f.out_filter_hz >= 20.0);
                assert!(f.out_rate.is_finite() && (0.25..=1.0).contains(&f.out_rate));
                assert!(f.delay_wet_pct.is_finite() && (0.0..=100.0).contains(&f.delay_wet_pct));
            }
        }
        let vinyl = bake_dsp_curve(TransitionFxStyle::VinylBrake, 16);
        assert!((vinyl.first().unwrap().out_rate - 1.0).abs() < 1e-4);
        assert!((vinyl.last().unwrap().out_rate - 0.25).abs() < 1e-4);

        let echo = bake_dsp_curve(TransitionFxStyle::EchoTail, 16);
        assert!(echo.first().unwrap().delay_wet_pct >= 65.0);
        assert!(echo.last().unwrap().delay_wet_pct > 0.0);

        let whoosh = bake_dsp_curve(TransitionFxStyle::TapeWhoosh, 16);
        assert!(whoosh[0].trigger_whoosh);
        assert!(!whoosh[15].trigger_whoosh);
    }

    #[test]
    fn equal_power_and_exp_freq_match_desktop_v0122() {
        let (out0, in0) = eval_equal_power_gains(0.0);
        assert!((out0 - 1.0).abs() < 1e-6 && in0.abs() < 1e-6);
        let (out_mid, in_mid) = eval_equal_power_gains(0.5);
        assert!((out_mid - in_mid).abs() < 1e-6);
        assert!(out_mid < 0.7071, "pow(1.15) avoids +3dB mid-crossfade bump");
        let (out1, in1) = eval_equal_power_gains(1.0);
        assert!(out1.abs() < 1e-6 && (in1 - 1.0).abs() < 1e-6);

        let f_mid = eval_exp_freq(18000.0, 250.0, 0.5);
        assert!((f_mid - (18000.0_f64 * 250.0).sqrt()).abs() < 0.5);
    }
}
