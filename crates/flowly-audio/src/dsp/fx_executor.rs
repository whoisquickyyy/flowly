use std::f64::consts::FRAC_PI_2;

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

/// Complete pre-allocated Dual-Deck DSP processor for the realtime audio callback.
/// Zero heap allocations, zero locks, zero I/O, zero IPC during processing.
pub struct DualDeckDsp {
    sample_rate: u32,
    pub norm_gain_a: f32,
    pub norm_gain_b: f32,
    pub filter_a: StereoBiquad,
    pub filter_b: StereoBiquad,
    pub master_eq: MasterEqChain,
    pub limiter: MasterLimiter,
    whoosh: WhooshBurst,
    echo_tail: EchoTailBuffer,
}

impl DualDeckDsp {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            sample_rate: sample_rate.max(1),
            norm_gain_a: 1.0,
            norm_gain_b: 1.0,
            filter_a: StereoBiquad::new(sample_rate),
            filter_b: StereoBiquad::new(sample_rate),
            master_eq: MasterEqChain::new(sample_rate),
            limiter: MasterLimiter::new(sample_rate),
            whoosh: WhooshBurst::new(sample_rate),
            echo_tail: EchoTailBuffer::new(sample_rate),
        }
    }

    pub fn set_sample_rate(&mut self, sample_rate: u32) {
        self.sample_rate = sample_rate.max(1);
        self.filter_a.set_sample_rate(sample_rate);
        self.filter_b.set_sample_rate(sample_rate);
        self.master_eq.set_sample_rate(sample_rate);
        self.limiter.set_sample_rate(sample_rate);
    }

    pub fn apply_master_eq(&mut self, settings: &MasterEqSettings) {
        self.master_eq.apply_settings(settings);
    }

    pub fn reset_deck_dsp(&mut self, is_b: bool) {
        if is_b {
            self.filter_b.reset_to_allpass();
            self.filter_b.reset_state();
        } else {
            self.filter_a.reset_to_allpass();
            self.filter_a.reset_state();
        }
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
