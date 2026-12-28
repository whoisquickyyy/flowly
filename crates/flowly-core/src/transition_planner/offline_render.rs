use std::f64::consts::PI;

use super::models::{
    FfiDspFrame, TransitionEqPlanMode, TransitionFxStyle, TransitionLoopMode, TransitionPlan,
    TransitionVolumeProfile,
};

#[derive(Debug, Clone)]
pub struct CompositeRenderResult {
    pub pcm_stereo: Vec<f32>,
    pub report: OfflineRenderReport,
    pub out_start_sec: f64,
    pub in_resume_sec: f64,
    pub duration_sec: f64,
    pub beat_loop_applied: bool,
    pub drop_swap_applied: bool,
    pub vocal_pocket_applied: bool,
    pub echo_tail_applied: bool,
    pub reverb_wash_applied: bool,
}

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
            let out_f = (1.0 - t / 0.72).clamp(0.0, 1.0);
            let in_f = ((t - 0.24) / 0.66).clamp(0.0, 1.0);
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
/// Uses equal-power cosine/sine crossover so `b_out^2 + b_in^2 == 1.0` (prevents mid-transition bass hole and double-bass mud).
pub fn eval_bass_swap_gains(mode: TransitionEqPlanMode, t: f64) -> (f64, f64) {
    let t = t.clamp(0.0, 1.0);
    let (center, width) = match mode {
        TransitionEqPlanMode::CenterBassSwap => (0.48, 0.34),
        TransitionEqPlanMode::EarlyBassSwap => (0.30, 0.32),
        TransitionEqPlanMode::LateBassSwap => (0.62, 0.32),
        TransitionEqPlanMode::None => return (1.0, 1.0),
    };
    let start = center - width * 0.5;
    let p = ((t - start) / width).clamp(0.0, 1.0);
    let ang = p * std::f64::consts::FRAC_PI_2;
    (ang.cos(), ang.sin())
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

/// Renders a stereo composite transition directly from interleaved `[L, R, ...]` PCM slices
/// using the shared `eval_dsp_frame` curves plus `TransitionRecipe` layers (BeatLoop, VocalPocket,
/// EchoOut, ReverbWash, VinylBrake, BassSwap, FilterSweep, and Tempo Ramp-Back).
pub fn render_composite_transition_stereo(
    from_stereo: &[f32],
    to_stereo: &[f32],
    sample_rate: u32,
    plan: &TransitionPlan,
) -> CompositeRenderResult {
    let sr = (sample_rate.max(8000)) as f64;
    let from_frames = from_stereo.len() / 2;
    let to_frames = to_stereo.len() / 2;

    let out_start_frame = ((plan.out_start_source_sec * sr).round() as usize).min(from_frames);
    let out_end_frame = ((plan.out_end_source_sec * sr).round() as usize).min(from_frames);
    let in_start_frame = ((plan.in_start_source_sec * sr).round() as usize).min(to_frames);
    let overlap_frames = out_end_frame.saturating_sub(out_start_frame).max(1);

    let recipe = &plan.recipe;
    let echo_active = (recipe.fx_style == TransitionFxStyle::EchoTail || recipe.echo_tail_wet > 0.01)
        && overlap_frames > (0.2 * sr) as usize;
    let reverb_active = recipe.reverb_wash_wet > 0.01 && overlap_frames > (0.2 * sr) as usize;
    let vocal_pocket_active = recipe.vocal_pocket_db < -0.5;
    let beat_loop_active = recipe.loop_mode != TransitionLoopMode::None && recipe.loop_duration_beats > 0;
    let tail_frames = if echo_active || reverb_active { (0.60 * sr) as usize } else { 0 };
    let total_frames = overlap_frames + tail_frames;

    // Seamless BeatLoop window from outgoing track right before out_start_frame,
    // snapped to a nearby zero-crossing / low-energy micro-boundary (±4ms) with equal-power wrap
    // and bounded repeat count + musical exit.
    let from_bpm = plan.from_bpm.unwrap_or(124.0).clamp(60.0, 200.0);
    let loop_beats = recipe.loop_duration_beats.clamp(4, 16) as f64;
    let loop_len_frames = ((loop_beats * (60.0 / from_bpm) * sr).round() as usize)
        .clamp((0.5 * sr) as usize, (12.0 * sr) as usize);
    let raw_loop_end = out_start_frame;
    let raw_loop_start = raw_loop_end.saturating_sub(loop_len_frames.min(raw_loop_end));
    let snap_window = ((0.004 * sr) as usize).max(16);
    let snap_zero_cross = |center: usize| -> usize {
        if from_frames < 4 {
            return center;
        }
        let lo = center.saturating_sub(snap_window);
        let hi = (center + snap_window).min(from_frames - 1);
        let mut best_idx = center.min(from_frames - 1);
        let mut best_energy = f32::MAX;
        for idx in lo..=hi {
            let e = from_stereo[idx * 2].abs() + from_stereo[idx * 2 + 1].abs();
            if e < best_energy {
                best_energy = e;
                best_idx = idx;
            }
        }
        best_idx
    };
    let loop_start_frame = snap_zero_cross(raw_loop_start);
    let loop_end_frame = snap_zero_cross(raw_loop_end).max(loop_start_frame);
    let loop_available = loop_end_frame.saturating_sub(loop_start_frame);
    let can_loop = beat_loop_active && loop_available >= (0.4 * sr) as usize;
    let loop_xfade = ((0.018 * sr) as usize).min(loop_available / 4).max(1);
    let max_loop_repeats: usize = if loop_beats >= 12.0 { 2 } else { 3 };
    let max_loop_frames = loop_available.saturating_mul(max_loop_repeats);

    // 1-pole 120 Hz bass split
    let rc_bass = 1.0 / (2.0 * PI * 120.0);
    let alpha_bass = (1.0 / sr) / (rc_bass + 1.0 / sr);
    let mut lp_bass_out = [0.0f64; 2];
    let mut lp_bass_in = [0.0f64; 2];

    // 1-pole sweep filter state for outgoing
    let mut lp_fx_out = [0.0f64; 2];
    // Vocal pocket ~1.8 kHz band-pass/cut state (biquad-lite 2-pole)
    let mut vp_bp = [0.0f64; 2];
    let mut vp_lp = [0.0f64; 2];
    let vp_f = (2.0 * PI * 1800.0 / sr).min(0.8);
    let vp_q = 0.65f64;

    // Tempo-synced stereo delay line for EchoOut (1/4, dotted 1/8, or 1/8 based on BPM)
    let delay_sec = if from_bpm >= 132.0 {
        60.0 / from_bpm
    } else if from_bpm >= 96.0 {
        45.0 / from_bpm
    } else {
        30.0 / from_bpm
    }
    .clamp(0.16, 0.48);
    let delay_samples = ((delay_sec * sr).round() as usize).max(1);
    let mut delay_buf = vec![[0.0f64; 2]; delay_samples];
    let mut delay_idx = 0usize;
    let mut lp_delay = [0.0f64; 2];
    let alpha_delay_lp = (1.0 / sr) / ((1.0 / (2.0 * PI * 3400.0)) + 1.0 / sr);

    // Lightweight 4-comb stereo wash for ReverbWash
    let comb_lens = [1553usize, 1913, 2267, 2711];
    let mut combs_l: Vec<Vec<f64>> = comb_lens.iter().map(|&n| vec![0.0; n]).collect();
    let mut combs_r: Vec<Vec<f64>> = comb_lens.iter().map(|&n| vec![0.0; n + 37]).collect();
    let mut comb_idx = [0usize; 4];

    let mut out_pcm = Vec::with_capacity(total_frames * 2);
    let mut peak: f32 = 0.0;
    let mut max_step_delta: f32 = 0.0;
    let mut clipped = 0usize;
    let mut prev_l = 0.0f32;
    let mut prev_r = 0.0f32;

    let threshold = 0.794f64;
    let ceiling = 0.944f64;
    let mut out_cursor = out_start_frame as f64;
    let mut in_cursor = in_start_frame as f64;
    let mut last_overlap_echo_wet = 0.0f64;
    let mut last_overlap_rev_wet = 0.0f64;

    let sample_stereo = |buf: &[f32], max_f: usize, pos: f64| -> [f64; 2] {
        if max_f == 0 {
            return [0.0, 0.0];
        }
        let clamped = pos.clamp(0.0, (max_f - 1) as f64);
        let i0 = clamped.floor() as usize;
        let i1 = (i0 + 1).min(max_f - 1);
        let frac = clamped - i0 as f64;
        let l = buf[i0 * 2] as f64 * (1.0 - frac) + buf[i1 * 2] as f64 * frac;
        let r = buf[i0 * 2 + 1] as f64 * (1.0 - frac) + buf[i1 * 2 + 1] as f64 * frac;
        [l, r]
    };

    for i in 0..total_frames {
        let in_overlap = i < overlap_frames;
        let t = if in_overlap {
            i as f64 / overlap_frames as f64
        } else {
            1.0
        };
        let dsp = eval_dsp_frame(recipe.fx_style, t);
        let (mode_vol_out, mode_vol_in) = eval_volume_curve(recipe.gain_profile, t);
        let (mode_bass_out, mode_bass_in) = eval_bass_swap_gains(recipe.eq_mode, t);
        let (vol_out, vol_in, bass_out, bass_in) = match recipe.fx_style {
            TransitionFxStyle::EchoTail
            | TransitionFxStyle::VinylBrake
            | TransitionFxStyle::TapeWhoosh
            | TransitionFxStyle::CleanWhip
            | TransitionFxStyle::FilterCut => (
                dsp.out_gain as f64,
                dsp.in_gain as f64,
                10.0f64.powf(dsp.out_bass_db as f64 / 20.0),
                10.0f64.powf(dsp.in_bass_db as f64 / 20.0),
            ),
            _ => (mode_vol_out, mode_vol_in, mode_bass_out, mode_bass_in),
        };

        let mut wet_out = [0.0f64; 2];
        let mut wet_in = [0.0f64; 2];

        if in_overlap {
            // Outgoing sample (bounded BeatLoop with equal-power crossfade & musical exit, or linear cursor)
            let raw_out = if can_loop && i < max_loop_frames {
                let lp = i % loop_available;
                let primary = sample_stereo(from_stereo, from_frames, (loop_start_frame + lp) as f64);
                out_cursor = (loop_start_frame + lp) as f64;
                if lp < loop_xfade && i >= loop_available {
                    let cont = sample_stereo(
                        from_stereo,
                        from_frames,
                        (loop_end_frame + lp) as f64,
                    );
                    let ang = (lp as f64 / loop_xfade as f64) * std::f64::consts::FRAC_PI_2;
                    let g_cont = ang.cos();
                    let g_prim = ang.sin();
                    [
                        cont[0] * g_cont + primary[0] * g_prim,
                        cont[1] * g_cont + primary[1] * g_prim,
                    ]
                } else {
                    primary
                }
            } else {
                let s = sample_stereo(from_stereo, from_frames, out_cursor);
                let out_rate = if recipe.fx_style == TransitionFxStyle::VinylBrake {
                    (dsp.out_rate as f64).clamp(0.25, 1.0)
                } else {
                    1.0
                };
                out_cursor += out_rate;
                s
            };

            // Incoming sample with smooth tempo ramp-back
            let cur_ratio = if (plan.target_tempo_ratio - 1.0).abs() > 0.004 {
                let u = ((t - 0.5) / 0.5).clamp(0.0, 1.0);
                let glide = u * u * (3.0 - 2.0 * u);
                plan.target_tempo_ratio + glide * (1.0 - plan.target_tempo_ratio)
            } else {
                1.0
            };
            let raw_in = sample_stereo(to_stereo, to_frames, in_cursor);
            in_cursor += cur_ratio;

            for ch in 0..2 {
                // Bass swap split
                lp_bass_out[ch] += alpha_bass * (raw_out[ch] - lp_bass_out[ch]);
                let hp_bass_out = raw_out[ch] - lp_bass_out[ch];
                let mut o = hp_bass_out + lp_bass_out[ch] * bass_out;

                // Filter sweep on outgoing
                if !dsp.out_filter_bypass {
                    let fc = (dsp.out_filter_hz as f64).clamp(20.0, 20000.0);
                    let rc_fx = 1.0 / (2.0 * PI * fc);
                    let a_fx = (1.0 / sr) / (rc_fx + 1.0 / sr);
                    lp_fx_out[ch] += a_fx * (o - lp_fx_out[ch]);
                    o = if dsp.out_filter_is_highpass {
                        o - lp_fx_out[ch]
                    } else {
                        lp_fx_out[ch]
                    };
                }

                // Vocal pocket (~1.8 kHz normalized SVF ducking)
                if vocal_pocket_active {
                    let hp_vp = o - vp_lp[ch] - vp_q * vp_bp[ch];
                    vp_bp[ch] += vp_f * hp_vp;
                    vp_lp[ch] += vp_f * vp_bp[ch];
                    let duck_db = recipe.vocal_pocket_db * (t * PI).sin();
                    let duck_lin = 10.0f64.powf(duck_db / 20.0);
                    o += (vp_bp[ch] * vp_q) * (duck_lin - 1.0);
                }

                wet_out[ch] = o * vol_out * plan.outgoing_gain_linear;

                lp_bass_in[ch] += alpha_bass * (raw_in[ch] - lp_bass_in[ch]);
                let hp_bass_in = raw_in[ch] - lp_bass_in[ch];
                wet_in[ch] = (hp_bass_in + lp_bass_in[ch] * bass_in) * vol_in * plan.incoming_gain_linear;
            }
        } else {
            // Post-overlap tail (incoming continues clean at 1.0 rate while EchoOut decays)
            let raw_in = sample_stereo(to_stereo, to_frames, in_cursor);
            in_cursor += 1.0;
            wet_in = [
                raw_in[0] * plan.incoming_gain_linear,
                raw_in[1] * plan.incoming_gain_linear,
            ];
        }

        // EchoOut stereo delay (band-limited send, clean 0.30 feedback so repeats don't muddy bass)
        let mut echo_sig = [0.0f64; 2];
        if echo_active {
            let delayed = delay_buf[delay_idx];
            let send = if in_overlap {
                [
                    (wet_out[0] - lp_bass_out[0] * vol_out * plan.outgoing_gain_linear) * 0.85,
                    (wet_out[1] - lp_bass_out[1] * vol_out * plan.outgoing_gain_linear) * 0.85,
                ]
            } else {
                [0.0, 0.0]
            };
            for ch in 0..2 {
                lp_delay[ch] += alpha_delay_lp * ((send[ch] + delayed[ch] * 0.30) - lp_delay[ch]);
            }
            delay_buf[delay_idx] = lp_delay;
            delay_idx = (delay_idx + 1) % delay_samples;
            let wet = if in_overlap {
                let w = if recipe.fx_style == TransitionFxStyle::EchoTail {
                    (dsp.delay_wet_pct as f64 / 100.0).clamp(0.0, 0.34)
                } else {
                    recipe.echo_tail_wet.min(0.28) * (t * PI).sin()
                };
                last_overlap_echo_wet = w;
                w
            } else {
                let rem = (1.0 - ((i - overlap_frames) as f64 / tail_frames.max(1) as f64)).clamp(0.0, 1.0);
                last_overlap_echo_wet * rem * rem
            };
            echo_sig = [delayed[0] * wet, delayed[1] * wet];
        }

        // ReverbWash 4-comb stereo wash with smooth tail decay
        let mut rev_sig = [0.0f64; 2];
        if reverb_active {
            let rev_wet = if in_overlap {
                let w = recipe.reverb_wash_wet * (t * PI).sin();
                last_overlap_rev_wet = w;
                w
            } else {
                let rem = (1.0 - ((i - overlap_frames) as f64 / tail_frames.max(1) as f64)).clamp(0.0, 1.0);
                last_overlap_rev_wet * rem * rem
            };
            let mut sum_l = 0.0;
            let mut sum_r = 0.0;
            for c in 0..4 {
                let idx_l = comb_idx[c] % combs_l[c].len();
                let idx_r = comb_idx[c] % combs_r[c].len();
                let dl = combs_l[c][idx_l];
                let dr = combs_r[c][idx_r];
                combs_l[c][idx_l] = wet_out[0] * 0.5 + dl * 0.62;
                combs_r[c][idx_r] = wet_out[1] * 0.5 + dr * 0.62;
                comb_idx[c] += 1;
                sum_l += dl;
                sum_r += dr;
            }
            rev_sig = [sum_l * 0.25 * rev_wet, sum_r * 0.25 * rev_wet];
        }

        for ch in 0..2 {
            let mut summed = wet_out[ch] + wet_in[ch] + echo_sig[ch] + rev_sig[ch];
            let abs_s = summed.abs();
            if abs_s > threshold {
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
                let prev = if ch == 0 { prev_l } else { prev_r };
                let delta = (out_f32 - prev).abs();
                if delta > max_step_delta {
                    max_step_delta = delta;
                }
            }
            if ch == 0 {
                prev_l = out_f32;
            } else {
                prev_r = out_f32;
            }
            out_pcm.push(out_f32);
        }
    }

    let peak_dbfs = if peak > 1e-9 {
        20.0 * (peak as f64).log10()
    } else {
        -120.0
    };

    CompositeRenderResult {
        pcm_stereo: out_pcm,
        report: OfflineRenderReport {
            total_frames,
            peak_linear: peak,
            peak_dbfs,
            max_step_delta,
            clipped_samples: clipped,
            overlap_frames,
        },
        out_start_sec: plan.out_start_source_sec,
        in_resume_sec: (in_cursor / sr * 1000.0).round() / 1000.0,
        duration_sec: (total_frames as f64 / sr * 1000.0).round() / 1000.0,
        beat_loop_applied: can_loop,
        drop_swap_applied: recipe.drop_swap_active,
        vocal_pocket_applied: vocal_pocket_active,
        echo_tail_applied: echo_active,
        reverb_wash_applied: reverb_active,
    }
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
                out_filter_hz: eval_exp_freq(50.0, 1100.0, u) as f32,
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
                out_filter_hz: eval_exp_freq(35.0, 320.0, u) as f32,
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
                out_filter_hz: eval_exp_freq(6500.0, 420.0, u) as f32,
                out_filter_is_highpass: false,
                out_filter_bypass: false,
                out_rate: 1.0,
                delay_wet_pct: 0.0,
                trigger_whoosh: false,
            }
        }
        TransitionFxStyle::VinylBrake => {
            // Musical vinyl brake: hold normal speed until u=0.50, then smooth deceleration 1.0 -> 0.42 while incoming blends cleanly
            let out_g = (1.0 - ((u - 0.20).max(0.0) / 0.78).powf(1.3)).clamp(0.0, 1.0);
            let in_g = ((u - 0.20) / 0.58).clamp(0.0, 1.0);
            let brake_u = ((u - 0.50) / 0.50).clamp(0.0, 1.0);
            let rate = (1.0 - 0.58 * (brake_u * brake_u)).clamp(0.42, 1.0);
            FfiDspFrame {
                out_gain: out_g as f32,
                in_gain: in_g as f32,
                out_bass_db: 0.0,
                in_bass_db: 0.0,
                out_filter_hz: eval_exp_freq(5000.0, 320.0, u) as f32,
                out_filter_is_highpass: false,
                out_filter_bypass: false,
                out_rate: rate as f32,
                delay_wet_pct: 0.0,
                trigger_whoosh: false,
            }
        }
        TransitionFxStyle::TapeWhoosh => {
            // Smooth airy highpass sweep (80 -> 1500 Hz) while incoming glides in cleanly under whoosh
            let out_g = (1.0 - u / 0.80).clamp(0.0, 1.0);
            let in_g = ((u - 0.18) / 0.68).clamp(0.0, 1.0);
            FfiDspFrame {
                out_gain: out_g as f32,
                in_gain: in_g as f32,
                out_bass_db: 0.0,
                in_bass_db: 0.0,
                out_filter_hz: eval_exp_freq(80.0, 1500.0, u) as f32,
                out_filter_is_highpass: true,
                out_filter_bypass: false,
                out_rate: 1.0,
                delay_wet_pct: 0.0,
                trigger_whoosh: u <= 0.02,
            }
        }
        TransitionFxStyle::CleanWhip => {
            // Crisp DJ snap-whip without dead silence hole: outgoing whips out 0..0.54 with LP sweep, incoming punches in 0.34..0.84
            let out_g = (1.0 - u / 0.54).clamp(0.0, 1.0);
            let in_g = ((u - 0.34) / 0.50).clamp(0.0, 1.0);
            FfiDspFrame {
                out_gain: out_g as f32,
                in_gain: in_g as f32,
                out_bass_db: 0.0,
                in_bass_db: 0.0,
                out_filter_hz: eval_exp_freq(16000.0, 1800.0, u) as f32,
                out_filter_is_highpass: false,
                out_filter_bypass: false,
                out_rate: 1.0,
                delay_wet_pct: 0.0,
                trigger_whoosh: false,
            }
        }
        TransitionFxStyle::EchoTail => {
            // Musical EchoOut: equal-power crossfade + clean low-cut (110 -> 950 Hz) + bell wet (0 -> 28% -> 13%)
            let wet = 28.0 * (u * PI * 0.85).sin().max(0.0);
            FfiDspFrame {
                out_gain: eq_out as f32,
                in_gain: eq_in as f32,
                out_bass_db: (-18.0 * u.min(1.0)) as f32,
                in_bass_db: 0.0,
                out_filter_hz: eval_exp_freq(110.0, 950.0, u) as f32,
                out_filter_is_highpass: true,
                out_filter_bypass: false,
                out_rate: 1.0,
                delay_wet_pct: wet.clamp(0.0, 34.0) as f32,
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
        assert!((vinyl.last().unwrap().out_rate - 0.42).abs() < 1e-4);

        let echo = bake_dsp_curve(TransitionFxStyle::EchoTail, 16);
        assert!(echo.first().unwrap().delay_wet_pct < 5.0);
        assert!(echo.iter().any(|f| f.delay_wet_pct >= 25.0 && f.delay_wet_pct <= 34.0));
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

    #[test]
    fn clean_whip_and_bass_swap_eliminate_silence_and_bass_holes() {
        // CleanWhip must never leave both decks silent simultaneously
        for step in 0..=50 {
            let t = step as f64 / 50.0;
            let f = eval_dsp_frame(TransitionFxStyle::CleanWhip, t);
            assert!(
                f.out_gain + f.in_gain >= 0.25,
                "Silence hole in CleanWhip at t={t:.2}: out={}, in={}",
                f.out_gain,
                f.in_gain
            );
        }
        // BassSwap equal-power crossover must maintain constant sub-bass power (b_out^2 + b_in^2 == 1.0)
        for mode in [
            TransitionEqPlanMode::CenterBassSwap,
            TransitionEqPlanMode::EarlyBassSwap,
            TransitionEqPlanMode::LateBassSwap,
        ] {
            for step in 0..=50 {
                let t = step as f64 / 50.0;
                let (b_out, b_in) = eval_bass_swap_gains(mode, t);
                let p = b_out * b_out + b_in * b_in;
                assert!((p - 1.0).abs() < 1e-6, "Bass power dip/surge for {mode:?} at t={t:.2}: {p}");
            }
        }
    }
}
