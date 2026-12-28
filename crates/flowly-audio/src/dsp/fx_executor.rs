use std::f64::consts::FRAC_PI_2;

use flowly_core::transition_planner::offline_render::{
    eval_bass_swap_gains, eval_dsp_frame, eval_volume_curve,
};
use flowly_core::transition_planner::{
    TransitionEqPlanMode, TransitionFilterMode, TransitionFxStyle, TransitionLoopMode,
    TransitionVolumeProfile,
};

use super::biquad::{BiquadType, StereoBiquad};
use super::eq::{MasterEqChain, MasterEqSettings};
use super::limiter::MasterLimiter;

pub const CONTROL_FRAMES: usize = 32;
pub const ALLPASS_NEUTRAL_HZ: f64 = 18_000.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegacyFxPreset {
    Fade,
    Rise,
    Muffle,
    BassSwap,
    BassCut,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FxVolumeCurve {
    EqualPower,
    SCurve,
    Linear,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManualSkipStyle {
    VinylBrake,
    TapeWhoosh,
    CleanWhip,
    EchoTail,
    FilterCut,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FxRampKind {
    Set,
    Exponential,
    Linear,
}

#[derive(Debug, Clone, Copy)]
pub struct FxKeyframe {
    pub offset_ratio: f64,
    pub freq_hz: f64,
    pub ramp: FxRampKind,
}

impl FxKeyframe {
    pub const fn zero() -> Self {
        Self {
            offset_ratio: 0.0,
            freq_hz: ALLPASS_NEUTRAL_HZ,
            ramp: FxRampKind::Set,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct FxFilterLaneSpec {
    pub filter_type: BiquadType,
    pub q: f64,
    pub initial_freq_hz: f64,
    pub keyframes: [FxKeyframe; 6],
    pub len: u8,
}

impl FxFilterLaneSpec {
    pub const fn allpass() -> Self {
        Self {
            filter_type: BiquadType::Allpass,
            q: 0.707,
            initial_freq_hz: ALLPASS_NEUTRAL_HZ,
            keyframes: [FxKeyframe::zero(); 6],
            len: 0,
        }
    }

    pub fn evaluate_freq(&self, t: f64) -> f64 {
        let count = self.len as usize;
        if count == 0 || self.filter_type == BiquadType::Allpass {
            return ALLPASS_NEUTRAL_HZ;
        }
        let t = t.clamp(0.0, 1.0);
        let mut prev_t = 0.0;
        let mut prev_f = self.initial_freq_hz.max(10.0);

        for i in 0..count {
            let kf = self.keyframes[i];
            if t <= kf.offset_ratio + 1e-9 {
                return match kf.ramp {
                    FxRampKind::Set => {
                        if (t - kf.offset_ratio).abs() < 1e-6 {
                            kf.freq_hz
                        } else {
                            prev_f
                        }
                    }
                    FxRampKind::Linear => {
                        let span = (kf.offset_ratio - prev_t).max(1e-9);
                        let local = ((t - prev_t) / span).clamp(0.0, 1.0);
                        prev_f + (kf.freq_hz - prev_f) * local
                    }
                    FxRampKind::Exponential => {
                        let span = (kf.offset_ratio - prev_t).max(1e-9);
                        let local = ((t - prev_t) / span).clamp(0.0, 1.0);
                        let f0 = prev_f.max(10.0);
                        let f1 = kf.freq_hz.max(10.0);
                        f0 * (f1 / f0).powf(local)
                    }
                };
            }
            prev_t = kf.offset_ratio;
            prev_f = kf.freq_hz.max(10.0);
        }
        prev_f
    }
}

#[inline]
pub fn sample_volume_curve(curve: FxVolumeCurve, t: f64) -> (f32, f32) {
    let t = t.clamp(0.0, 1.0);
    match curve {
        FxVolumeCurve::Linear => (t as f32, (1.0 - t) as f32),
        FxVolumeCurve::SCurve => {
            let s = t * t * (3.0 - 2.0 * t);
            let in_g = (s * FRAC_PI_2).sin().powf(1.15) as f32;
            let out_g = (s * FRAC_PI_2).cos().powf(1.15) as f32;
            (in_g, out_g)
        }
        FxVolumeCurve::EqualPower => {
            let in_g = (t * FRAC_PI_2).sin().powf(1.15) as f32;
            let out_g = (t * FRAC_PI_2).cos().powf(1.15) as f32;
            (in_g, out_g)
        }
    }
}

pub fn build_filter_lanes(preset: LegacyFxPreset) -> (FxFilterLaneSpec, FxFilterLaneSpec) {
    match preset {
        LegacyFxPreset::Fade => (FxFilterLaneSpec::allpass(), FxFilterLaneSpec::allpass()),
        LegacyFxPreset::Rise => (
            FxFilterLaneSpec {
                filter_type: BiquadType::Lowpass,
                q: 1.1,
                initial_freq_hz: 350.0,
                keyframes: [
                    FxKeyframe { offset_ratio: 0.0, freq_hz: 350.0, ramp: FxRampKind::Set },
                    FxKeyframe { offset_ratio: 1.0, freq_hz: ALLPASS_NEUTRAL_HZ, ramp: FxRampKind::Exponential },
                    FxKeyframe::zero(),
                    FxKeyframe::zero(),
                    FxKeyframe::zero(),
                    FxKeyframe::zero(),
                ],
                len: 2,
            },
            FxFilterLaneSpec {
                filter_type: BiquadType::Highpass,
                q: 0.707,
                initial_freq_hz: 60.0,
                keyframes: [
                    FxKeyframe { offset_ratio: 0.0, freq_hz: 60.0, ramp: FxRampKind::Set },
                    FxKeyframe { offset_ratio: 1.0, freq_hz: 1400.0, ramp: FxRampKind::Exponential },
                    FxKeyframe::zero(),
                    FxKeyframe::zero(),
                    FxKeyframe::zero(),
                    FxKeyframe::zero(),
                ],
                len: 2,
            },
        ),
        LegacyFxPreset::Muffle => (
            FxFilterLaneSpec::allpass(),
            FxFilterLaneSpec {
                filter_type: BiquadType::Lowpass,
                q: 0.9,
                initial_freq_hz: ALLPASS_NEUTRAL_HZ,
                keyframes: [
                    FxKeyframe { offset_ratio: 0.0, freq_hz: ALLPASS_NEUTRAL_HZ, ramp: FxRampKind::Set },
                    FxKeyframe { offset_ratio: 1.0, freq_hz: 250.0, ramp: FxRampKind::Exponential },
                    FxKeyframe::zero(),
                    FxKeyframe::zero(),
                    FxKeyframe::zero(),
                    FxKeyframe::zero(),
                ],
                len: 2,
            },
        ),
        LegacyFxPreset::BassSwap => (
            FxFilterLaneSpec {
                filter_type: BiquadType::Lowpass,
                q: 0.9,
                initial_freq_hz: 120.0,
                keyframes: [
                    FxKeyframe { offset_ratio: 0.5, freq_hz: 120.0, ramp: FxRampKind::Set },
                    FxKeyframe { offset_ratio: 1.0, freq_hz: ALLPASS_NEUTRAL_HZ, ramp: FxRampKind::Exponential },
                    FxKeyframe::zero(),
                    FxKeyframe::zero(),
                    FxKeyframe::zero(),
                    FxKeyframe::zero(),
                ],
                len: 2,
            },
            FxFilterLaneSpec {
                filter_type: BiquadType::Lowpass,
                q: 0.9,
                initial_freq_hz: ALLPASS_NEUTRAL_HZ,
                keyframes: [
                    FxKeyframe { offset_ratio: 0.5, freq_hz: ALLPASS_NEUTRAL_HZ, ramp: FxRampKind::Set },
                    FxKeyframe { offset_ratio: 1.0, freq_hz: 120.0, ramp: FxRampKind::Exponential },
                    FxKeyframe::zero(),
                    FxKeyframe::zero(),
                    FxKeyframe::zero(),
                    FxKeyframe::zero(),
                ],
                len: 2,
            },
        ),
        LegacyFxPreset::BassCut => (
            FxFilterLaneSpec {
                filter_type: BiquadType::Lowpass,
                q: 0.9,
                initial_freq_hz: 120.0,
                keyframes: [
                    FxKeyframe { offset_ratio: 0.5, freq_hz: 120.0, ramp: FxRampKind::Set },
                    FxKeyframe { offset_ratio: 1.0, freq_hz: ALLPASS_NEUTRAL_HZ, ramp: FxRampKind::Exponential },
                    FxKeyframe::zero(),
                    FxKeyframe::zero(),
                    FxKeyframe::zero(),
                    FxKeyframe::zero(),
                ],
                len: 2,
            },
            FxFilterLaneSpec {
                filter_type: BiquadType::Lowpass,
                q: 0.9,
                initial_freq_hz: ALLPASS_NEUTRAL_HZ,
                keyframes: [
                    FxKeyframe { offset_ratio: 0.0, freq_hz: ALLPASS_NEUTRAL_HZ, ramp: FxRampKind::Set },
                    FxKeyframe { offset_ratio: 0.25, freq_hz: 120.0, ramp: FxRampKind::Exponential },
                    FxKeyframe { offset_ratio: 0.6, freq_hz: 120.0, ramp: FxRampKind::Set },
                    FxKeyframe::zero(),
                    FxKeyframe::zero(),
                    FxKeyframe::zero(),
                ],
                len: 3,
            },
        ),
    }
}

/// Zero-allocation pink-noise whoosh generator for `ManualSkipStyle::TapeWhoosh`.
struct WhooshBurst {
    active: bool,
    elapsed_frames: u64,
    total_frames: u64,
    prng: u32,
    pink_last: f32,
    bp: StereoBiquad,
}

impl WhooshBurst {
    fn new(sample_rate: u32) -> Self {
        let mut bp = StereoBiquad::new(sample_rate);
        bp.set_params(BiquadType::Highpass, 240.0, 1.1, 0.0);
        Self {
            active: false,
            elapsed_frames: 0,
            total_frames: 1,
            prng: 0x1234_5678,
            pink_last: 0.0,
            bp,
        }
    }

    fn trigger(&mut self, sample_rate: u32, duration_sec: f64) {
        self.active = true;
        self.elapsed_frames = 0;
        self.total_frames = ((duration_sec * sample_rate as f64).round() as u64).max(1);
        self.pink_last = 0.0;
        self.bp.set_sample_rate(sample_rate);
        self.bp.reset_state();
        self.bp.set_params(BiquadType::Highpass, 240.0, 1.1, 0.0);
    }

    fn reset(&mut self) {
        self.active = false;
        self.elapsed_frames = 0;
        self.pink_last = 0.0;
        self.bp.reset_state();
    }

    #[inline]
    fn next_white(&mut self) -> f32 {
        self.prng ^= self.prng << 13;
        self.prng ^= self.prng >> 17;
        self.prng ^= self.prng << 5;
        ((self.prng as f32) / (u32::MAX as f32)) * 2.0 - 1.0
    }

    fn process_add(&mut self, stereo: &mut [f32]) {
        if !self.active {
            return;
        }
        let frames = stereo.len() / 2;
        for f in 0..frames {
            if self.elapsed_frames >= self.total_frames {
                self.active = false;
                break;
            }
            let t = self.elapsed_frames as f64 / self.total_frames as f64;
            if self.elapsed_frames % CONTROL_FRAMES as u64 == 0 {
                let freq = if t <= 0.42 {
                    240.0 * (4500.0 / 240.0f64).powf(t / 0.42)
                } else {
                    4500.0 * (650.0 / 4500.0f64).powf((t - 0.42) / 0.58)
                };
                self.bp.set_params(BiquadType::Highpass, freq, 1.1, 0.0);
            }
            let gain = if t <= 0.36 {
                (t / 0.36) * 0.28
            } else {
                0.28 * (0.0001 / 0.28f64).powf((t - 0.36) / 0.64)
            } as f32;

            let w = self.next_white();
            self.pink_last = (self.pink_last + 0.14 * w) / 1.14;
            let sample = self.pink_last * 3.0;
            let (fl, fr) = self.bp.process_sample(sample, sample);
            stereo[f * 2] += fl * gain;
            stereo[f * 2 + 1] += fr * gain;
            self.elapsed_frames += 1;
        }
    }
}

/// Pre-allocated stereo feedback delay tail for `ManualSkipStyle::EchoTail`.
struct EchoTailBuffer {
    buf: Box<[f32]>,
    write_idx: usize,
    delay_frames: usize,
    wet_frames_left: u64,
    wet_total_frames: u64,
}

impl EchoTailBuffer {
    fn new(sample_rate: u32) -> Self {
        let max_frames = (sample_rate.max(48_000) as usize) / 2; // 500 ms max
        let delay_frames = ((0.22 * sample_rate as f64).round() as usize).clamp(1, max_frames - 1);
        Self {
            buf: vec![0.0f32; max_frames * 2].into_boxed_slice(),
            write_idx: 0,
            delay_frames,
            wet_frames_left: 0,
            wet_total_frames: 1,
        }
    }

    fn trigger(&mut self, sample_rate: u32, tail_sec: f64) {
        let max_frames = self.buf.len() / 2;
        self.delay_frames = ((0.22 * sample_rate as f64).round() as usize).clamp(1, max_frames - 1);
        self.wet_total_frames = ((tail_sec * sample_rate as f64).round() as u64).max(1);
        self.wet_frames_left = self.wet_total_frames;
    }

    fn reset(&mut self) {
        self.buf.fill(0.0);
        self.write_idx = 0;
        self.wet_frames_left = 0;
    }

    fn process_add(&mut self, out_signal: &mut [f32]) {
        if self.wet_frames_left == 0 {
            return;
        }
        let max_frames = self.buf.len() / 2;
        for frame in out_signal.chunks_exact_mut(2) {
            if self.wet_frames_left == 0 {
                break;
            }
            let wet = 0.68 * (self.wet_frames_left as f32 / self.wet_total_frames as f32);
            let read_idx = (self.write_idx + max_frames - self.delay_frames) % max_frames;
            let dl = self.buf[read_idx * 2];
            let dr = self.buf[read_idx * 2 + 1];
            self.buf[self.write_idx * 2] = (frame[0] + dl * 0.42).clamp(-1.0, 1.0);
            self.buf[self.write_idx * 2 + 1] = (frame[1] + dr * 0.42).clamp(-1.0, 1.0);
            frame[0] += dl * wet;
            frame[1] += dr * wet;
            self.write_idx = (self.write_idx + 1) % max_frames;
            self.wet_frames_left -= 1;
        }
    }
}

/// Pre-allocated per-deck tempo-synced stereo feedback delay for `EchoOut`.
/// Zero allocations in realtime audio callback.
pub struct DeckEchoDelay {
    buf: Box<[f32]>,
    write_idx: usize,
    delay_frames: usize,
    feedback_lp: StereoBiquad,
    tail_frames_left: u64,
    tail_total_frames: u64,
    tail_start_wet: f32,
}

impl DeckEchoDelay {
    pub fn new(sample_rate: u32) -> Self {
        let sr = sample_rate.max(48_000) as usize;
        let max_frames = sr * 2; // 2.0s max
        let mut feedback_lp = StereoBiquad::new(sample_rate);
        feedback_lp.set_params(BiquadType::Lowpass, 3400.0, 0.707, 0.0);
        Self {
            buf: vec![0.0f32; max_frames * 2].into_boxed_slice(),
            write_idx: 0,
            delay_frames: (sr / 4).clamp(1, max_frames - 1),
            feedback_lp,
            tail_frames_left: 0,
            tail_total_frames: 1,
            tail_start_wet: 0.0,
        }
    }

    pub fn configure_tempo(&mut self, sample_rate: u32, bpm: Option<f64>) {
        let max_frames = self.buf.len() / 2;
        let safe_bpm = bpm.filter(|b| b.is_finite() && *b > 30.0).unwrap_or(120.0).clamp(60.0, 190.0);
        let quarter_sec = 60.0 / safe_bpm;
        let delay_sec = if safe_bpm < 95.0 {
            quarter_sec // 1/4
        } else if safe_bpm <= 135.0 {
            quarter_sec * 0.75 // dotted 1/8
        } else {
            quarter_sec * 0.5 // 1/8
        };
        self.delay_frames = ((delay_sec * sample_rate.max(1) as f64).round() as usize).clamp(1, max_frames - 1);
        self.feedback_lp.set_sample_rate(sample_rate);
        self.feedback_lp.set_params(BiquadType::Lowpass, 3400.0, 0.707, 0.0);
    }

    pub fn start_tail(&mut self, sample_rate: u32, tail_sec: f64, wet: f32) {
        let w = wet.clamp(0.0, 0.28);
        if w <= 1e-4 {
            self.tail_frames_left = 0;
            return;
        }
        self.tail_total_frames = ((tail_sec.max(0.1) * sample_rate.max(1) as f64).round() as u64).max(1);
        self.tail_frames_left = self.tail_total_frames;
        self.tail_start_wet = w;
    }

    pub fn is_tail_active(&self) -> bool {
        self.tail_frames_left > 0
    }

    pub fn reset(&mut self) {
        self.buf.fill(0.0);
        self.write_idx = 0;
        self.feedback_lp.reset_state();
        self.tail_frames_left = 0;
    }

    pub fn process_active(&mut self, stereo: &mut [f32], wet: f32) {
        let w = wet.clamp(0.0, 0.28);
        let max_frames = self.buf.len() / 2;
        for frame in stereo.chunks_exact_mut(2) {
            let read_idx = (self.write_idx + max_frames - self.delay_frames) % max_frames;
            let dl = self.buf[read_idx * 2];
            let dr = self.buf[read_idx * 2 + 1];
            let (fl, fr) = self.feedback_lp.process_sample(dl, dr);
            self.buf[self.write_idx * 2] = (frame[0] + fl * 0.44).clamp(-1.0, 1.0);
            self.buf[self.write_idx * 2 + 1] = (frame[1] + fr * 0.44).clamp(-1.0, 1.0);
            if w > 1e-4 {
                frame[0] = (frame[0] + dl * w).clamp(-1.0, 1.0);
                frame[1] = (frame[1] + dr * w).clamp(-1.0, 1.0);
            }
            self.write_idx = (self.write_idx + 1) % max_frames;
        }
    }

    pub fn process_tail_add(&mut self, mix_stereo: &mut [f32]) {
        if self.tail_frames_left == 0 {
            return;
        }
        let max_frames = self.buf.len() / 2;
        for frame in mix_stereo.chunks_exact_mut(2) {
            if self.tail_frames_left == 0 {
                break;
            }
            let env = self.tail_frames_left as f32 / self.tail_total_frames as f32;
            let w = self.tail_start_wet * env * env;
            let read_idx = (self.write_idx + max_frames - self.delay_frames) % max_frames;
            let dl = self.buf[read_idx * 2];
            let dr = self.buf[read_idx * 2 + 1];
            let (fl, fr) = self.feedback_lp.process_sample(dl, dr);
            self.buf[self.write_idx * 2] = (fl * 0.44).clamp(-1.0, 1.0);
            self.buf[self.write_idx * 2 + 1] = (fr * 0.44).clamp(-1.0, 1.0);
            frame[0] = (frame[0] + dl * w).clamp(-1.0, 1.0);
            frame[1] = (frame[1] + dr * w).clamp(-1.0, 1.0);
            self.write_idx = (self.write_idx + 1) % max_frames;
            self.tail_frames_left -= 1;
        }
    }
}

/// Lightweight pre-allocated per-deck stereo reverb wash (<= 18% wet).
pub struct DeckReverbWash {
    combs: [Box<[f32]>; 4],
    comb_idx: [usize; 4],
    comb_len: [usize; 4],
    tail_frames_left: u64,
    tail_total_frames: u64,
    tail_start_wet: f32,
}

impl DeckReverbWash {
    pub fn new(sample_rate: u32) -> Self {
        let scale = sample_rate.max(48_000) as f64 / 44_100.0;
        let base_lens = [1557usize, 1617, 1491, 1422];
        let lens = base_lens.map(|l| ((l as f64 * scale).round() as usize).max(64));
        Self {
            combs: [
                vec![0.0f32; lens[0] * 2].into_boxed_slice(),
                vec![0.0f32; lens[1] * 2].into_boxed_slice(),
                vec![0.0f32; lens[2] * 2].into_boxed_slice(),
                vec![0.0f32; lens[3] * 2].into_boxed_slice(),
            ],
            comb_idx: [0; 4],
            comb_len: lens,
            tail_frames_left: 0,
            tail_total_frames: 1,
            tail_start_wet: 0.0,
        }
    }

    pub fn start_tail(&mut self, sample_rate: u32, tail_sec: f64, wet: f32) {
        let w = wet.clamp(0.0, 0.18);
        if w <= 1e-4 {
            self.tail_frames_left = 0;
            return;
        }
        self.tail_total_frames = ((tail_sec.max(0.1) * sample_rate.max(1) as f64).round() as u64).max(1);
        self.tail_frames_left = self.tail_total_frames;
        self.tail_start_wet = w;
    }

    pub fn is_tail_active(&self) -> bool {
        self.tail_frames_left > 0
    }

    pub fn reset(&mut self) {
        for c in &mut self.combs {
            c.fill(0.0);
        }
        self.comb_idx = [0; 4];
        self.tail_frames_left = 0;
    }

    #[inline]
    fn tick_stereo(&mut self, in_l: f32, in_r: f32) -> (f32, f32) {
        let mut acc_l = 0.0f32;
        let mut acc_r = 0.0f32;
        let fb = 0.72f32;
        for c in 0..4 {
            let len = self.comb_len[c];
            let idx = self.comb_idx[c];
            let dl = self.combs[c][idx * 2];
            let dr = self.combs[c][idx * 2 + 1];
            self.combs[c][idx * 2] = (in_l + dl * fb).clamp(-1.0, 1.0);
            self.combs[c][idx * 2 + 1] = (in_r + dr * fb).clamp(-1.0, 1.0);
            acc_l += dl;
            acc_r += dr;
            self.comb_idx[c] = (idx + 1) % len;
        }
        (acc_l * 0.25, acc_r * 0.25)
    }

    pub fn process_active(&mut self, stereo: &mut [f32], wet: f32) {
        let w = wet.clamp(0.0, 0.18);
        if w <= 1e-4 {
            return;
        }
        for frame in stereo.chunks_exact_mut(2) {
            let (rl, rr) = self.tick_stereo(frame[0], frame[1]);
            frame[0] = (frame[0] * (1.0 - w * 0.5) + rl * w).clamp(-1.0, 1.0);
            frame[1] = (frame[1] * (1.0 - w * 0.5) + rr * w).clamp(-1.0, 1.0);
        }
    }

    pub fn process_tail_add(&mut self, mix_stereo: &mut [f32]) {
        if self.tail_frames_left == 0 {
            return;
        }
        for frame in mix_stereo.chunks_exact_mut(2) {
            if self.tail_frames_left == 0 {
                break;
            }
            let env = self.tail_frames_left as f32 / self.tail_total_frames as f32;
            let w = self.tail_start_wet * env * env;
            let (rl, rr) = self.tick_stereo(0.0, 0.0);
            frame[0] = (frame[0] + rl * w).clamp(-1.0, 1.0);
            frame[1] = (frame[1] + rr * w).clamp(-1.0, 1.0);
            self.tail_frames_left -= 1;
        }
    }
}

/// Pre-allocated seamless PCM BeatLoop buffer (up to 12.0s) with equal-power 15ms wrap crossfade
/// and bounded repeat count with smooth musical exit.
pub struct DeckBeatLoop {
    buf: Box<[f32]>,
    target_frames: usize,
    captured_frames: usize,
    play_idx: usize,
    fade_frames: usize,
    repeat_count: u32,
    max_repeats: u32,
    exiting: bool,
    exit_idx: usize,
    active: bool,
}

impl DeckBeatLoop {
    pub fn new(sample_rate: u32) -> Self {
        let sr = sample_rate.max(48_000) as usize;
        let max_frames = sr * 12;
        Self {
            buf: vec![0.0f32; max_frames * 2].into_boxed_slice(),
            target_frames: 0,
            captured_frames: 0,
            play_idx: 0,
            fade_frames: ((sr * 15) / 1000).clamp(64, 1024), // 15ms equal-power
            repeat_count: 0,
            max_repeats: 3,
            exiting: false,
            exit_idx: 0,
            active: false,
        }
    }

    pub fn arm(&mut self, loop_frames: usize, sample_rate: u32) {
        let max_frames = self.buf.len() / 2;
        self.target_frames = loop_frames.clamp(128, max_frames);
        self.captured_frames = 0;
        self.play_idx = 0;
        self.repeat_count = 0;
        self.max_repeats = if self.target_frames >= sample_rate.max(1) as usize * 5 { 2 } else { 3 };
        self.exiting = false;
        self.exit_idx = 0;
        self.fade_frames = ((sample_rate.max(1) as usize * 15) / 1000).clamp(64, (self.target_frames / 4).max(64));
        self.active = true;
    }

    pub fn reset(&mut self) {
        self.active = false;
        self.target_frames = 0;
        self.captured_frames = 0;
        self.play_idx = 0;
        self.repeat_count = 0;
        self.exiting = false;
        self.exit_idx = 0;
    }

    pub fn process_in_place(&mut self, stereo: &mut [f32]) {
        if !self.active || self.target_frames == 0 {
            return;
        }
        let target = self.target_frames;
        let fade = self.fade_frames;
        for frame in stereo.chunks_exact_mut(2) {
            if self.captured_frames < target {
                self.buf[self.captured_frames * 2] = frame[0];
                self.buf[self.captured_frames * 2 + 1] = frame[1];
                self.captured_frames += 1;
            } else if self.exiting {
                let p = self.play_idx;
                let loop_l = self.buf[p * 2];
                let loop_r = self.buf[p * 2 + 1];
                let t = (self.exit_idx as f32 / fade.max(1) as f32).clamp(0.0, 1.0);
                let ang = t * std::f32::consts::FRAC_PI_2;
                let g_loop = ang.cos();
                let g_live = ang.sin();
                frame[0] = loop_l * g_loop + frame[0] * g_live;
                frame[1] = loop_r * g_loop + frame[1] * g_live;
                self.play_idx = (p + 1) % target;
                self.exit_idx += 1;
                if self.exit_idx >= fade {
                    self.active = false;
                    return;
                }
            } else {
                let p = self.play_idx;
                let mut l = self.buf[p * 2];
                let mut r = self.buf[p * 2 + 1];
                if p < fade && target > fade * 2 {
                    let tail_p = target - fade + p;
                    let ang = (p as f32 / fade as f32) * std::f32::consts::FRAC_PI_2;
                    let g_tail = ang.cos();
                    let g_head = ang.sin();
                    l = self.buf[tail_p * 2] * g_tail + l * g_head;
                    r = self.buf[tail_p * 2 + 1] * g_tail + r * g_head;
                }
                frame[0] = l;
                frame[1] = r;
                let next_p = p + 1;
                if next_p >= target {
                    self.play_idx = 0;
                    self.repeat_count += 1;
                    if self.repeat_count >= self.max_repeats {
                        self.exiting = true;
                        self.exit_idx = 0;
                    }
                } else {
                    self.play_idx = next_p;
                }
            }
        }
    }
}

/// Independent per-deck DSP chain (BassShelf, VocalPocket, FxFilter, EchoDelay, ReverbWash, BeatLoop).
pub struct DeckDspChain {
    pub bass_shelf: StereoBiquad,
    pub vocal_pocket: StereoBiquad,
    pub fx_filter: StereoBiquad,
    pub echo_delay: DeckEchoDelay,
    pub reverb_wash: DeckReverbWash,
    pub beat_loop: DeckBeatLoop,
}

impl DeckDspChain {
    pub fn new(sample_rate: u32) -> Self {
        let mut bass_shelf = StereoBiquad::new(sample_rate);
        bass_shelf.set_params(BiquadType::Lowshelf, 135.0, 0.707, 0.0);
        let mut vocal_pocket = StereoBiquad::new(sample_rate);
        vocal_pocket.set_params(BiquadType::Peaking, 1200.0, 1.1, 0.0);
        Self {
            bass_shelf,
            vocal_pocket,
            fx_filter: StereoBiquad::new(sample_rate),
            echo_delay: DeckEchoDelay::new(sample_rate),
            reverb_wash: DeckReverbWash::new(sample_rate),
            beat_loop: DeckBeatLoop::new(sample_rate),
        }
    }

    pub fn set_sample_rate(&mut self, sample_rate: u32) {
        self.bass_shelf.set_sample_rate(sample_rate);
        self.vocal_pocket.set_sample_rate(sample_rate);
        self.fx_filter.set_sample_rate(sample_rate);
    }

    pub fn reset_filters_and_loop(&mut self) {
        self.bass_shelf.set_params(BiquadType::Lowshelf, 135.0, 0.707, 0.0);
        self.bass_shelf.reset_state();
        self.vocal_pocket.set_params(BiquadType::Peaking, 1200.0, 1.1, 0.0);
        self.vocal_pocket.reset_state();
        self.fx_filter.reset_to_allpass();
        self.fx_filter.reset_state();
        self.beat_loop.reset();
    }

    pub fn hard_reset(&mut self) {
        self.reset_filters_and_loop();
        self.echo_delay.reset();
        self.reverb_wash.reset();
    }

    #[inline]
    pub fn process_sample(&mut self, l: f32, r: f32) -> (f32, f32) {
        let (l, r) = self.bass_shelf.process_sample(l, r);
        let (l, r) = self.vocal_pocket.process_sample(l, r);
        self.fx_filter.process_sample(l, r)
    }
}

/// Complete pre-allocated Dual-Deck DSP processor for the realtime audio callback.
/// Zero heap allocations, zero locks, zero I/O, zero IPC during processing.
pub struct DualDeckDsp {
    sample_rate: u32,
    pub norm_gain_target_a: f32,
    pub norm_gain_target_b: f32,
    pub norm_gain_a: f32,
    pub norm_gain_b: f32,
    pub norm_played_any_a: bool,
    pub norm_played_any_b: bool,
    pub norm_locked_a: bool,
    pub norm_locked_b: bool,
    pub filter_a: StereoBiquad,
    pub filter_b: StereoBiquad,
    pub deck_a: DeckDspChain,
    pub deck_b: DeckDspChain,
    pub master_eq: MasterEqChain,
    pub limiter: MasterLimiter,
    whoosh: WhooshBurst,
    echo_tail: EchoTailBuffer,
}

impl DualDeckDsp {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            sample_rate: sample_rate.max(1),
            norm_gain_target_a: 1.0,
            norm_gain_target_b: 1.0,
            norm_gain_a: 1.0,
            norm_gain_b: 1.0,
            norm_played_any_a: false,
            norm_played_any_b: false,
            norm_locked_a: false,
            norm_locked_b: false,
            filter_a: StereoBiquad::new(sample_rate),
            filter_b: StereoBiquad::new(sample_rate),
            deck_a: DeckDspChain::new(sample_rate),
            deck_b: DeckDspChain::new(sample_rate),
            master_eq: MasterEqChain::new(sample_rate),
            limiter: MasterLimiter::new(sample_rate),
            whoosh: WhooshBurst::new(sample_rate),
            echo_tail: EchoTailBuffer::new(sample_rate),
        }
    }

    pub fn set_deck_normalization(&mut self, is_b: bool, gain_linear: f32) {
        let g = if gain_linear.is_finite() {
            gain_linear.clamp(0.1, 4.0)
        } else {
            1.0
        };
        if is_b {
            if self.norm_locked_b {
                return;
            }
            self.norm_gain_target_b = g;
            if !self.norm_played_any_b {
                self.norm_gain_b = g;
            }
        } else {
            if self.norm_locked_a {
                return;
            }
            self.norm_gain_target_a = g;
            if !self.norm_played_any_a {
                self.norm_gain_a = g;
            }
        }
    }

    pub fn lock_deck_normalization(&mut self, is_b: bool, locked: bool) {
        if is_b {
            self.norm_locked_b = locked;
        } else {
            self.norm_locked_a = locked;
        }
    }

    pub fn reset_norm_played(&mut self, is_b: bool) {
        if is_b {
            self.norm_played_any_b = false;
            self.norm_locked_b = false;
            self.norm_gain_b = self.norm_gain_target_b;
        } else {
            self.norm_played_any_a = false;
            self.norm_locked_a = false;
            self.norm_gain_a = self.norm_gain_target_a;
        }
    }

    #[inline]
    pub fn apply_deck_norm_slewed(&mut self, is_b: bool, stereo: &mut [f32]) {
        let (cur, target, played) = if is_b {
            (
                &mut self.norm_gain_b,
                self.norm_gain_target_b,
                &mut self.norm_played_any_b,
            )
        } else {
            (
                &mut self.norm_gain_a,
                self.norm_gain_target_a,
                &mut self.norm_played_any_a,
            )
        };
        if !*played {
            *cur = target;
            *played = true;
        }
        let diff = (target - *cur).abs();
        if diff <= 1e-5 {
            *cur = target;
            if (*cur - 1.0).abs() > 1e-5 {
                let g = *cur;
                for s in stereo.iter_mut() {
                    *s *= g;
                }
            }
            return;
        }
        // Gentle exponential slew (~1.5-2.0s convergence, strictly click-free)
        let alpha = 1.0 / (self.sample_rate.max(1) as f32 * 0.55);
        for frame in stereo.chunks_exact_mut(2) {
            *cur += (target - *cur) * alpha;
            frame[0] *= *cur;
            frame[1] *= *cur;
        }
    }

    pub fn set_sample_rate(&mut self, sample_rate: u32) {
        self.sample_rate = sample_rate.max(1);
        self.filter_a.set_sample_rate(sample_rate);
        self.filter_b.set_sample_rate(sample_rate);
        self.deck_a.set_sample_rate(sample_rate);
        self.deck_b.set_sample_rate(sample_rate);
        self.master_eq.set_sample_rate(sample_rate);
        self.limiter.set_sample_rate(sample_rate);
    }

    pub fn deck_chain_mut(&mut self, is_b: bool) -> &mut DeckDspChain {
        if is_b {
            &mut self.deck_b
        } else {
            &mut self.deck_a
        }
    }

    pub fn apply_master_eq(&mut self, settings: &MasterEqSettings) {
        self.master_eq.apply_settings(settings);
    }

    pub fn reset_deck_dsp(&mut self, is_b: bool) {
        if is_b {
            self.filter_b.reset_to_allpass();
            self.filter_b.reset_state();
            self.deck_b.hard_reset();
        } else {
            self.filter_a.reset_to_allpass();
            self.filter_a.reset_state();
            self.deck_a.hard_reset();
        }
    }

    pub fn reset_deck_filters_preserve_tail(&mut self, is_b: bool) {
        if is_b {
            self.filter_b.reset_to_allpass();
            self.filter_b.reset_state();
            self.deck_b.reset_filters_and_loop();
        } else {
            self.filter_a.reset_to_allpass();
            self.filter_a.reset_state();
            self.deck_a.reset_filters_and_loop();
        }
    }

    pub fn trigger_recipe_whoosh(&mut self) {
        self.whoosh.trigger(self.sample_rate, 0.45);
    }

    #[inline]
    pub fn evaluate_recipe_control(
        fx_style: TransitionFxStyle,
        volume_profile: TransitionVolumeProfile,
        eq_mode: TransitionEqPlanMode,
        filter_mode: TransitionFilterMode,
        vocal_pocket_db: f64,
        t: f64,
    ) -> (f32, f32, f64, f64, f64, BiquadType, f64, f64) {
        let frame = eval_dsp_frame(fx_style, t);
        let (out_vol, in_vol) = eval_volume_curve(volume_profile, t);
        let (out_bass, in_bass) = eval_bass_swap_gains(eq_mode, t);
        let out_bass_db_from_mode = -24.0 * (1.0 - out_bass).clamp(0.0, 1.0);
        let in_bass_db_from_mode = -24.0 * (1.0 - in_bass).clamp(0.0, 1.0);

        let (out_g, in_g, out_bass_db, in_bass_db) = match fx_style {
            TransitionFxStyle::EchoTail
            | TransitionFxStyle::VinylBrake
            | TransitionFxStyle::TapeWhoosh
            | TransitionFxStyle::CleanWhip
            | TransitionFxStyle::FilterCut => (frame.out_gain, frame.in_gain, frame.out_bass_db as f64, frame.in_bass_db as f64),
            _ => (out_vol as f32, in_vol as f32, out_bass_db_from_mode, in_bass_db_from_mode),
        };

        let (flt_ty, flt_hz) = if !frame.out_filter_bypass {
            (
                if frame.out_filter_is_highpass {
                    BiquadType::Highpass
                } else {
                    BiquadType::Lowpass
                },
                frame.out_filter_hz as f64,
            )
        } else {
            match filter_mode {
                TransitionFilterMode::LowPass => (
                    BiquadType::Lowpass,
                    18_000.0 * (250.0 / 18_000.0_f64).powf(t.clamp(0.0, 1.0)),
                ),
                TransitionFilterMode::HighPass => (
                    BiquadType::Highpass,
                    40.0 * (3500.0 / 40.0_f64).powf(t.clamp(0.0, 1.0)),
                ),
                TransitionFilterMode::None => (BiquadType::Allpass, ALLPASS_NEUTRAL_HZ),
            }
        };

        let pocket = if vocal_pocket_db.abs() > 0.05 {
            let env = (t * std::f64::consts::PI).sin().max(0.0);
            vocal_pocket_db.clamp(-6.0, 0.0) * env
        } else {
            0.0
        };

        (
            out_g,
            in_g,
            out_bass_db,
            in_bass_db,
            pocket,
            flt_ty,
            flt_hz,
            frame.out_rate as f64,
        )
    }

    pub fn compute_beat_loop_frames(
        loop_mode: TransitionLoopMode,
        loop_beats: u32,
        bpm: Option<f64>,
        sample_rate: u32,
    ) -> Option<usize> {
        let beats = match loop_mode {
            TransitionLoopMode::None => return None,
            TransitionLoopMode::BeatLoop1Bar => loop_beats.max(4),
            TransitionLoopMode::BeatLoop2Bar => loop_beats.max(8),
            TransitionLoopMode::BeatLoop4Bar => loop_beats.max(16),
        };
        let safe_bpm = bpm.filter(|b| b.is_finite() && *b > 30.0).unwrap_or(120.0).clamp(60.0, 200.0);
        let sec = (beats as f64 * 60.0 / safe_bpm).min(12.0);
        Some(((sec * sample_rate.max(1) as f64).round() as usize).max(128))
    }

    pub fn reset_all(&mut self) {
        self.reset_deck_dsp(false);
        self.reset_deck_dsp(true);
        self.master_eq.reset();
        self.limiter.reset();
        self.whoosh.reset();
        self.echo_tail.reset();
    }

    pub fn trigger_manual_skip_fx(&mut self, style: ManualSkipStyle) {
        match style {
            ManualSkipStyle::TapeWhoosh => self.whoosh.trigger(self.sample_rate, 0.4),
            ManualSkipStyle::EchoTail => self.echo_tail.trigger(self.sample_rate, 0.95),
            _ => {}
        }
    }

    pub fn evaluate_manual_skip(
        style: ManualSkipStyle,
        elapsed_sec: f64,
    ) -> (f32, f32, f64, BiquadType, f64, f64, BiquadType, f64, f64) {
        let t = elapsed_sec.max(0.0);
        match style {
            ManualSkipStyle::VinylBrake => {
                let out_g = (1.0 - (t / 0.26).min(1.0)) as f32;
                let out_f = 4500.0 * (240.0 / 4500.0f64).powf((t / 0.25).min(1.0));
                let rate_t = (t / 0.25).min(1.0);
                let rate = (1.0 - 0.75 * rate_t * rate_t).max(0.25);
                (1.0, out_g, rate, BiquadType::Allpass, ALLPASS_NEUTRAL_HZ, 0.707, BiquadType::Lowpass, out_f, 0.707)
            }
            ManualSkipStyle::TapeWhoosh => {
                let out_g = (1.0 - (t / 0.28).min(1.0)) as f32;
                let in_g = if t <= 0.12 { 0.0 } else { ((t - 0.12) / 0.18).min(1.0) } as f32;
                let out_f = 80.0 * (2200.0 / 80.0f64).powf((t / 0.26).min(1.0));
                (in_g, out_g, 1.0, BiquadType::Allpass, ALLPASS_NEUTRAL_HZ, 0.707, BiquadType::Highpass, out_f, 1.2)
            }
            ManualSkipStyle::CleanWhip => {
                let out_g = (1.0 - (t / 0.07).min(1.0)) as f32;
                let in_g = if t <= 0.10 { 0.0 } else { ((t - 0.10) / 0.06).min(1.0) } as f32;
                (in_g, out_g, 1.0, BiquadType::Allpass, ALLPASS_NEUTRAL_HZ, 0.707, BiquadType::Allpass, ALLPASS_NEUTRAL_HZ, 0.707)
            }
            ManualSkipStyle::EchoTail => {
                let out_g = (1.0 - (t / 0.42).min(1.0)) as f32;
                let in_g = if t <= 0.18 { 0.0 } else { ((t - 0.18) / 0.22).min(1.0) } as f32;
                let out_f = 4500.0 * (360.0 / 4500.0f64).powf((t / 0.38).min(1.0));
                (in_g, out_g, 1.0, BiquadType::Allpass, ALLPASS_NEUTRAL_HZ, 0.707, BiquadType::Lowpass, out_f, 1.1)
            }
            ManualSkipStyle::FilterCut => {
                let out_g = (1.0 - (t / 0.38).min(1.0)) as f32;
                let in_g = if t <= 0.12 { 0.0 } else { ((t - 0.12) / 0.22).min(1.0) } as f32;
                let in_f = 220.0 * (22.0 / 220.0f64).powf((t / 0.24).min(1.0));
                let out_f = 4500.0 * (140.0 / 4500.0f64).powf((t / 0.36).min(1.0));
                (in_g, out_g, 1.0, BiquadType::Highpass, in_f, 0.8, BiquadType::Lowpass, out_f, 2.4)
            }
        }
    }

    pub fn process_master_bus(&mut self, stereo: &mut [f32]) {
        self.echo_tail.process_add(stereo);
        self.whoosh.process_add(stereo);
        self.master_eq.process_interleaved(stereo);
        self.limiter.process_interleaved(stereo);
    }
}
