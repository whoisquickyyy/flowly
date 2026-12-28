use std::f32::consts::PI;
use std::sync::atomic::{AtomicBool, Ordering};

use ebur128::{EbuR128, Mode};

use super::models::{
    AnalysisReliability, AudioAnalysisV2, TrackPhraseSegment, AUDIO_ANALYSIS_SCHEMA_VERSION,
};

const TARGET_ANALYSIS_SR: f64 = 11025.0;
const ONSET_HOP_SAMPLES: usize = 110; // ~10 ms at 11025 Hz (100.227 Hz frame rate)
const ONSET_FFT_SIZE: usize = 512;
const CHROMA_FFT_SIZE: usize = 4096;
const CHROMA_HOP_FRAMES: usize = 20; // every ~200 ms

// Krumhansl-Schmuckler key profiles
const KS_MAJOR: [f64; 12] = [
    6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88,
];
const KS_MINOR: [f64; 12] = [
    6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17,
];

const NOTE_NAMES: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];
const CAMELOT_MAJOR: [&str; 12] = [
    "8B", "3B", "10B", "5B", "12B", "7B", "2B", "9B", "4B", "11B", "6B", "1B",
];
const CAMELOT_MINOR: [&str; 12] = [
    "5A", "12A", "7A", "2A", "9A", "4A", "11A", "6A", "1A", "8A", "3A", "10A",
];

#[derive(Debug, Clone)]
struct OnsetFrame {
    rms: f32,
    vocal_rms: f32,
    flux: f32,
    low_flux: f32,
}

pub struct StreamingAnalyzerState {
    track_id: String,
    sample_rate_hz: u32,
    channels: u16,
    expected_duration_sec: f64,
    total_input_frames: u64,

    // EBU R128 loudness meter
    ebur: Option<EbuR128>,

    // Resampler state -> 11025 Hz mono
    resample_step: f64,
    resample_phase: f64,
    lp_prev: f32,
    lp_alpha: f32,

    // Ring buffer for onset & chroma FFTs at 11025 Hz
    mono_ring: Vec<f32>,
    samples_since_hop: usize,
    prev_mag: Vec<f32>,
    onset_frames: Vec<OnsetFrame>,
    frame_counter: usize,

    // Accumulated 12-bin chromagram
    chroma_bins: [f64; 12],
    chroma_weight_sum: f64,
    chroma_timeline: Vec<(f64, [f32; 12])>,

    // Reusable scratch buffers
    hann_onset: Vec<f32>,
    hann_chroma: Vec<f32>,
}

impl StreamingAnalyzerState {
    pub fn new(
        track_id: String,
        sample_rate_hz: u32,
        channels: u16,
        expected_duration_sec: f64,
    ) -> Self {
        let sr = sample_rate_hz.max(8000);
        let ch = channels.clamp(1, 2);
        let ebur = EbuR128::new(
            ch as u32,
            sr,
            Mode::I | Mode::LRA | Mode::TRUE_PEAK | Mode::HISTOGRAM,
        )
        .ok();

        let resample_step = sr as f64 / TARGET_ANALYSIS_SR;
        // 1-pole anti-aliasing lowpass at ~4.8 kHz before decimation
        let rc = 1.0 / (2.0 * std::f64::consts::PI * 4800.0);
        let dt = 1.0 / sr as f64;
        let lp_alpha = (dt / (rc + dt)) as f32;

        Self {
            track_id,
            sample_rate_hz: sr,
            channels: ch,
            expected_duration_sec,
            total_input_frames: 0,
            ebur,
            resample_step,
            resample_phase: 0.0,
            lp_prev: 0.0,
            lp_alpha,
            mono_ring: Vec::with_capacity(CHROMA_FFT_SIZE * 2),
            samples_since_hop: 0,
            prev_mag: vec![0.0; ONSET_FFT_SIZE / 2],
            onset_frames: Vec::new(),
            frame_counter: 0,
            chroma_bins: [0.0; 12],
            chroma_weight_sum: 0.0,
            chroma_timeline: Vec::new(),
            hann_onset: hann_window(ONSET_FFT_SIZE),
            hann_chroma: hann_window(CHROMA_FFT_SIZE),
        }
    }

    pub fn push_planar_f32(&mut self, left: &[f32], right: Option<&[f32]>, cancelled: &AtomicBool) {
        if cancelled.load(Ordering::Relaxed) || left.is_empty() {
            return;
        }
        let n = match right {
            Some(r) => left.len().min(r.len()),
            None => left.len(),
        };
        if n == 0 {
            return;
        }

        if let Some(ref mut ebur) = self.ebur {
            if self.channels == 2 {
                if let Some(r) = right {
                    let _ = ebur.add_frames_planar_f32(&[&left[..n], &r[..n]]);
                } else {
                    let _ = ebur.add_frames_planar_f32(&[&left[..n], &left[..n]]);
                }
            } else {
                let _ = ebur.add_frames_planar_f32(&[&left[..n]]);
            }
        }

        self.total_input_frames += n as u64;

        // Downsample to ~11025 Hz mono with 1-pole lowpass
        for i in 0..n {
            if cancelled.load(Ordering::Relaxed) {
                return;
            }
            let sample = match right {
                Some(r) => 0.5 * (left[i] + r[i]),
                None => left[i],
            };
            self.lp_prev += self.lp_alpha * (sample - self.lp_prev);
            self.resample_phase += 1.0;
            if self.resample_phase >= self.resample_step {
                self.resample_phase -= self.resample_step;
                self.push_analysis_sample(self.lp_prev);
            }
        }
    }

    pub fn push_interleaved_f32(&mut self, samples: &[f32], cancelled: &AtomicBool) {
        if cancelled.load(Ordering::Relaxed) || samples.is_empty() {
            return;
        }
        let ch = self.channels as usize;
        let frames = samples.len() / ch;
        if frames == 0 {
            return;
        }

        if let Some(ref mut ebur) = self.ebur {
            let _ = ebur.add_frames_f32(&samples[..frames * ch]);
        }
        self.total_input_frames += frames as u64;

        for f in 0..frames {
            if cancelled.load(Ordering::Relaxed) {
                return;
            }
            let sample = if ch == 2 {
                0.5 * (samples[f * 2] + samples[f * 2 + 1])
            } else {
                samples[f]
            };
            self.lp_prev += self.lp_alpha * (sample - self.lp_prev);
            self.resample_phase += 1.0;
            if self.resample_phase >= self.resample_step {
                self.resample_phase -= self.resample_step;
                self.push_analysis_sample(self.lp_prev);
            }
        }
    }

    fn push_analysis_sample(&mut self, sample: f32) {
        self.mono_ring.push(sample);
        self.samples_since_hop += 1;
        if self.samples_since_hop >= ONSET_HOP_SAMPLES {
            self.samples_since_hop = 0;
            if self.mono_ring.len() >= ONSET_FFT_SIZE {
                self.process_onset_frame();
            }
            if self.frame_counter % CHROMA_HOP_FRAMES == 0 && self.mono_ring.len() >= CHROMA_FFT_SIZE {
                self.process_chroma_frame();
            }
            self.frame_counter += 1;

            // Keep mono_ring bounded to CHROMA_FFT_SIZE
            if self.mono_ring.len() > CHROMA_FFT_SIZE * 2 {
                let drain = self.mono_ring.len() - CHROMA_FFT_SIZE;
                self.mono_ring.drain(0..drain);
            }
        }
    }

    fn process_onset_frame(&mut self) {
        let start = self.mono_ring.len() - ONSET_FFT_SIZE;
        let slice = &self.mono_ring[start..];

        let mut rms_sq = 0.0f32;
        let mut re = vec![0.0f32; ONSET_FFT_SIZE];
        let mut im = vec![0.0f32; ONSET_FFT_SIZE];
        for i in 0..ONSET_FFT_SIZE {
            let s = slice[i];
            rms_sq += s * s;
            re[i] = s * self.hann_onset[i];
        }
        let rms = (rms_sq / ONSET_FFT_SIZE as f32).sqrt();

        fft_radix2(&mut re, &mut im);

        let bin_hz = TARGET_ANALYSIS_SR / ONSET_FFT_SIZE as f64; // ~21.53 Hz/bin
        let half = ONSET_FFT_SIZE / 2;
        let mut flux = 0.0f32;
        let mut low_flux = 0.0f32;
        let mut vocal_sq = 0.0f32;

        for b in 1..half {
            let mag = (re[b] * re[b] + im[b] * im[b]).sqrt();
            let log_mag = (1.0 + 100.0 * mag).ln();
            let prev = self.prev_mag[b];
            let diff = (log_mag - prev).max(0.0);
            self.prev_mag[b] = log_mag;

            flux += diff;
            let hz = b as f64 * bin_hz;
            if hz <= 160.0 {
                low_flux += diff;
            } else if (300.0..=3400.0).contains(&hz) {
                vocal_sq += mag * mag;
            }
        }

        let norm = (ONSET_FFT_SIZE as f32).max(1.0);
        // Parseval + Hann energy factor (0.375): two-sided power = 2 * sum|X[b]|^2 / (0.375 * N^2)
        let pars_norm = (0.375 * norm * norm).max(1.0);
        self.onset_frames.push(OnsetFrame {
            rms,
            vocal_rms: ((2.0 * vocal_sq) / pars_norm).sqrt(),
            flux,
            low_flux,
        });
    }

    fn process_chroma_frame(&mut self) {
        let start = self.mono_ring.len() - CHROMA_FFT_SIZE;
        let slice = &self.mono_ring[start..];

        let mut rms_sq = 0.0f32;
        let mut re = vec![0.0f32; CHROMA_FFT_SIZE];
        let mut im = vec![0.0f32; CHROMA_FFT_SIZE];
        for i in 0..CHROMA_FFT_SIZE {
            let s = slice[i];
            rms_sq += s * s;
            re[i] = s * self.hann_chroma[i];
        }
        let rms = (rms_sq / CHROMA_FFT_SIZE as f32).sqrt();
        if rms < 0.005 {
            return;
        }

        fft_radix2(&mut re, &mut im);

        let bin_hz = TARGET_ANALYSIS_SR / CHROMA_FFT_SIZE as f64; // ~2.69 Hz/bin
        let min_bin = (65.0 / bin_hz).ceil() as usize; // ~C2
        let max_bin = ((2100.0 / bin_hz).floor() as usize).min(CHROMA_FFT_SIZE / 2 - 1);

        let mut local_chroma = [0.0f64; 12];
        for b in min_bin..=max_bin {
            let mag = (re[b] * re[b] + im[b] * im[b]).sqrt() as f64;
            if mag <= 1e-6 {
                continue;
            }
            let freq = b as f64 * bin_hz;
            let midi = 69.0 + 12.0 * (freq / 440.0).log2();
            let pc = ((midi.round() as i32).rem_euclid(12)) as usize;
            local_chroma[pc] += mag;
        }

        let sum: f64 = local_chroma.iter().sum();
        if sum > 1e-6 {
            let weight = rms as f64;
            let mut norm_frame = [0.0f32; 12];
            for i in 0..12 {
                let normalized = local_chroma[i] / sum;
                self.chroma_bins[i] += normalized * weight;
                norm_frame[i] = normalized as f32;
            }
            self.chroma_weight_sum += weight;
            let frame_rate = TARGET_ANALYSIS_SR / ONSET_HOP_SAMPLES as f64;
            let time_sec = self.onset_frames.len() as f64 / frame_rate;
            self.chroma_timeline.push((time_sec, norm_frame));
        }
    }

    pub fn finish(self, cancelled: &AtomicBool) -> Option<AudioAnalysisV2> {
        if cancelled.load(Ordering::Relaxed) {
            return None;
        }

        let actual_duration_sec = if self.total_input_frames > 0 {
            self.total_input_frames as f64 / self.sample_rate_hz as f64
        } else {
            self.expected_duration_sec
        };

        let mut limitations: Vec<String> = Vec::new();
        let frame_rate = TARGET_ANALYSIS_SR / ONSET_HOP_SAMPLES as f64;

        // Loudness via EBU R128
        let (integrated_lufs, loudness_range_lu, sample_peak_db, loudness_reliability) =
            compute_loudness(&self.ebur, self.channels, actual_duration_sec, &mut limitations);

        // Multi-LOD waveforms & energy curve
        let (waveform_overview, waveform_detail, head_peaks, tail_peaks, energy_curve, average_energy) =
            compute_waveforms_and_energy(&self.onset_frames, frame_rate);

        let (head_vocal, tail_vocal) = compute_vocal_ratios(&self.onset_frames, frame_rate);

        let is_silent = average_energy < 0.004;
        if is_silent {
            limitations.push("Track is silent or near-silent".to_string());
        }
        if actual_duration_sec < 8.0 {
            limitations.push("Short track (< 8s): rhythmic analysis unavailable".to_string());
        }

        // BPM & Tempo Stability
        let (bpm, bpm_confidence, bpm_reliability, tempo_stability, half_double_ambiguous) =
            if actual_duration_sec < 8.0 || is_silent || self.onset_frames.len() < 400 {
                (None, 0.0, AnalysisReliability::Unavailable, 0.0, false)
            } else {
                estimate_bpm(&self.onset_frames, frame_rate, &mut limitations)
            };

        if cancelled.load(Ordering::Relaxed) {
            return None;
        }

        // Beat Grid & Downbeats
        let (beat_grid_sec, downbeats_sec, first_downbeat_sec, beat_grid_confidence, beat_grid_reliability) =
            if let Some(bpm_val) = bpm {
                if bpm_reliability != AnalysisReliability::Unavailable {
                    track_beats_and_downbeats(&self.onset_frames, frame_rate, bpm_val, &mut limitations)
                } else {
                    (Vec::new(), Vec::new(), None, 0.0, AnalysisReliability::Unavailable)
                }
            } else {
                (Vec::new(), Vec::new(), None, 0.0, AnalysisReliability::Unavailable)
            };

        let downbeat_confidence = if beat_grid_sec.len() >= 8 && !downbeats_sec.is_empty() {
            let expected_bars = (beat_grid_sec.len() as f64 / 4.0).max(1.0);
            let coverage = (downbeats_sec.len() as f64 / expected_bars).clamp(0.0, 1.0);
            ((beat_grid_confidence * 0.7 + coverage * 0.3) * 100.0).round() / 100.0
        } else {
            0.0
        };

        let (head_tempo_stability, tail_tempo_stability) = if let Some(bpm_val) = bpm {
            estimate_head_tail_tempo_stability(&self.onset_frames, frame_rate, bpm_val, tempo_stability)
        } else {
            (0.0, 0.0)
        };

        // Harmonic Key & Camelot
        let (key_name, camelot_key, key_confidence, key_reliability) =
            if is_silent || actual_duration_sec < 3.0 || self.chroma_weight_sum < 1e-6 {
                (None, None, 0.0, AnalysisReliability::Unavailable)
            } else {
                estimate_key(&self.chroma_bins, &mut limitations)
            };

        // Cues & Structure (Phase 18D: downbeat + chroma + spectral + rhythmic novelty & repetition)
        let (head_cue_sec, tail_cue_sec, cue_reliability, phrases) = compute_cues_and_phrases(
            &self.onset_frames,
            frame_rate,
            actual_duration_sec,
            &beat_grid_sec,
            &downbeats_sec,
            beat_grid_reliability,
            &self.chroma_timeline,
            is_silent,
        );
        if !phrases.is_empty() {
            limitations.push(
                "Structure labels & vocal density are spectral/rhythmic heuristics (no Neural Stems)"
                    .to_string(),
            );
        }

        Some(AudioAnalysisV2 {
            schema_version: AUDIO_ANALYSIS_SCHEMA_VERSION,
            track_id: self.track_id,
            duration_sec: actual_duration_sec,
            sample_rate_hz: self.sample_rate_hz,
            channels: self.channels,
            bpm,
            bpm_confidence,
            bpm_reliability,
            tempo_stability,
            head_tempo_stability,
            tail_tempo_stability,
            half_double_ambiguous,
            beat_grid_sec,
            downbeats_sec,
            first_downbeat_sec,
            beat_grid_confidence,
            downbeat_confidence,
            beat_grid_reliability,
            key_name,
            camelot_key,
            key_confidence,
            key_reliability,
            integrated_lufs,
            loudness_range_lu,
            sample_peak_db,
            loudness_reliability,
            waveform_overview,
            waveform_detail,
            head_peaks,
            tail_peaks,
            energy_curve,
            average_energy,
            head_vocal,
            tail_vocal,
            phrases,
            head_cue_sec,
            tail_cue_sec,
            cue_reliability,
            limitations,
        })
    }
}

fn hann_window(n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| 0.5 * (1.0 - (2.0 * PI * i as f32 / (n as f32 - 1.0)).cos()))
        .collect()
}

/// In-place iterative Cooley-Tukey radix-2 FFT (`n` must be a power of 2).
fn fft_radix2(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    debug_assert!(n.is_power_of_two() && im.len() == n);

    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }

    let mut len = 2usize;
    while len <= n {
        let half = len >> 1;
        let ang = -2.0 * PI / len as f32;
        let wlen_re = ang.cos();
        let wlen_im = ang.sin();
        for i in (0..n).step_by(len) {
            let mut w_re = 1.0f32;
            let mut w_im = 0.0f32;
            for k in 0..half {
                let u_re = re[i + k];
                let u_im = im[i + k];
                let v_re = re[i + k + half] * w_re - im[i + k + half] * w_im;
                let v_im = re[i + k + half] * w_im + im[i + k + half] * w_re;
                re[i + k] = u_re + v_re;
                im[i + k] = u_im + v_im;
                re[i + k + half] = u_re - v_re;
                im[i + k + half] = u_im - v_im;
                let next_re = w_re * wlen_re - w_im * wlen_im;
                w_im = w_re * wlen_im + w_im * wlen_re;
                w_re = next_re;
            }
        }
        len <<= 1;
    }
}

fn compute_loudness(
    ebur: &Option<EbuR128>,
    channels: u16,
    duration_sec: f64,
    limitations: &mut Vec<String>,
) -> (Option<f64>, Option<f64>, Option<f64>, AnalysisReliability) {
    let Some(ref meter) = ebur else {
        limitations.push("EBU R128 loudness meter unavailable".to_string());
        return (None, None, None, AnalysisReliability::Unavailable);
    };
    if duration_sec < 3.0 {
        limitations.push("Track < 3s: EBU R128 loudness unavailable".to_string());
        return (None, None, None, AnalysisReliability::Unavailable);
    }

    let lufs = meter
        .loudness_global()
        .ok()
        .filter(|v| v.is_finite() && *v > -65.0);
    let lra = meter
        .loudness_range()
        .ok()
        .filter(|v| v.is_finite() && *v >= 0.0);

    let mut max_peak = 0.0f64;
    for ch in 0..channels {
        if let Ok(p) = meter.true_peak(ch as u32).or_else(|_| meter.sample_peak(ch as u32)) {
            if p.is_finite() && p > max_peak {
                max_peak = p;
            }
        }
    }
    let peak_db = if max_peak > 1e-9 {
        Some((20.0 * max_peak.log10() * 10.0).round() / 10.0)
    } else {
        None
    };

    match lufs {
        Some(l) => {
            let l_round = (l * 10.0).round() / 10.0;
            let lra_round = lra.map(|v| (v * 10.0).round() / 10.0);
            let rel = if duration_sec < 8.0 {
                AnalysisReliability::LowConfidence
            } else {
                AnalysisReliability::Reliable
            };
            (Some(l_round), lra_round, peak_db, rel)
        }
        None => {
            limitations.push("Loudness below gating threshold (-65 LUFS)".to_string());
            (None, None, peak_db, AnalysisReliability::Unavailable)
        }
    }
}

/// Measure integrated EBU R128 loudness (LUFS) and oversampled True Peak linear on interleaved stereo f32 PCM.
pub fn measure_stereo_lufs_and_true_peak(stereo: &[f32], sample_rate: u32) -> (f64, f64) {
    let Ok(mut meter) = EbuR128::new(2, sample_rate.max(8000), Mode::I | Mode::TRUE_PEAK) else {
        return (-23.0, 0.0);
    };
    if meter.add_frames_f32(stereo).is_err() {
        return (-23.0, 0.0);
    }
    let lufs = meter
        .loudness_global()
        .ok()
        .filter(|v| v.is_finite() && *v > -70.0)
        .unwrap_or(-23.0);
    let mut max_tp = 0.0f64;
    for ch in 0..2 {
        if let Ok(tp) = meter.true_peak(ch) {
            if tp.is_finite() && tp > max_tp {
                max_tp = tp;
            }
        }
    }
    (lufs, max_tp)
}

fn resample_rms_bins(frames: &[OnsetFrame], bins: usize) -> Vec<f32> {
    if frames.is_empty() || bins == 0 {
        return vec![0.0; bins];
    }
    let mut out = Vec::with_capacity(bins);
    let mut max_val = 0.001f32;
    for b in 0..bins {
        let start = b * frames.len() / bins;
        let end = ((b + 1) * frames.len() / bins).max(start + 1).min(frames.len());
        let mut sum_sq = 0.0f32;
        for f in &frames[start..end] {
            sum_sq += f.rms * f.rms;
        }
        let rms = (sum_sq / (end - start) as f32).sqrt();
        if rms > max_val {
            max_val = rms;
        }
        out.push(rms);
    }
    out.into_iter()
        .map(|v| (v / max_val).clamp(0.02, 1.0))
        .collect()
}

fn compute_waveforms_and_energy(
    frames: &[OnsetFrame],
    frame_rate: f64,
) -> (Vec<f32>, Vec<f32>, Vec<f32>, Vec<f32>, Vec<f32>, f64) {
    if frames.is_empty() {
        return (
            vec![0.0; 64],
            vec![0.0; 256],
            vec![0.0; 80],
            vec![0.0; 80],
            vec![0.0; 32],
            0.0,
        );
    }

    let overview = resample_rms_bins(frames, 64);
    let detail = resample_rms_bins(frames, 256);

    let window_frames = (24.0 * frame_rate).round() as usize;
    let head_end = window_frames.min(frames.len());
    let tail_start = frames.len().saturating_sub(window_frames);

    let head_peaks = resample_rms_bins(&frames[..head_end], 80);
    let tail_peaks = resample_rms_bins(&frames[tail_start..], 80);

    let energy_bins = ((frames.len() as f64 / frame_rate / 3.0).round() as usize).clamp(8, 128);
    let energy_curve = resample_rms_bins(frames, energy_bins);

    let avg_rms = frames.iter().map(|f| f.rms as f64).sum::<f64>() / frames.len() as f64;
    // Map typical mastered RMS (0.01..0.38) to perceptual 0..1 energy without pinning -8..-5 LUFS tracks to 1.0
    let average_energy = (avg_rms / 0.36).clamp(0.0, 1.0);

    (
        overview,
        detail,
        head_peaks,
        tail_peaks,
        energy_curve,
        (average_energy * 100.0).round() / 100.0,
    )
}

fn compute_vocal_ratios(frames: &[OnsetFrame], frame_rate: f64) -> (f64, f64) {
    let window = (24.0 * frame_rate).round() as usize;
    let head_slice = &frames[..window.min(frames.len())];
    let tail_slice = &frames[frames.len().saturating_sub(window)..];

    let ratio = |slice: &[OnsetFrame]| -> f64 {
        let mut total = 0.0f64;
        let mut vocal = 0.0f64;
        for f in slice {
            total += (f.rms * f.rms) as f64;
            vocal += (f.vocal_rms * f.vocal_rms) as f64;
        }
        if total <= 1e-8 {
            return 0.0;
        }
        (vocal / total * 1.45).clamp(0.0, 1.0)
    };

    (ratio(head_slice), ratio(tail_slice))
}

fn build_onset_envelope(frames: &[OnsetFrame]) -> (Vec<f64>, Vec<f64>) {
    let n = frames.len();
    let mut env = vec![0.0f64; n];
    let mut low_env = vec![0.0f64; n];

    // Local moving average subtraction (21-frame ~ 210 ms)
    let half_w = 10usize;
    let mut raw = vec![0.0f64; n];
    let mut raw_low = vec![0.0f64; n];
    for i in 0..n {
        raw[i] = 0.65 * frames[i].flux as f64 + 0.35 * frames[i].low_flux as f64;
        raw_low[i] = frames[i].low_flux as f64;
    }

    for i in 0..n {
        let lo = i.saturating_sub(half_w);
        let hi = (i + half_w + 1).min(n);
        let cnt = (hi - lo) as f64;
        let mean: f64 = raw[lo..hi].iter().sum::<f64>() / cnt;
        let mean_low: f64 = raw_low[lo..hi].iter().sum::<f64>() / cnt;
        env[i] = (raw[i] - mean).max(0.0);
        low_env[i] = (raw_low[i] - mean_low).max(0.0);
    }

    (env, low_env)
}

fn normalized_autocorrelation(sig: &[f64], min_lag: usize, max_lag: usize) -> Vec<f64> {
    let n = sig.len();
    let mut acf = vec![0.0f64; max_lag + 1];
    for lag in min_lag..=max_lag {
        let len = n.saturating_sub(lag);
        if len < 32 {
            continue;
        }
        let mut dot = 0.0f64;
        for t in 0..len {
            dot += sig[t] * sig[t + lag];
        }
        // Crucial: normalize by overlap window length so high BPM (small lag) is NOT biased!
        acf[lag] = dot / len as f64;
    }
    acf
}

fn estimate_bpm(
    frames: &[OnsetFrame],
    frame_rate: f64,
    limitations: &mut Vec<String>,
) -> (Option<f64>, f64, AnalysisReliability, f64, bool) {
    let (env, low_env) = build_onset_envelope(frames);
    let min_bpm = 55.0;
    let max_bpm = 195.0;
    let min_lag = ((frame_rate * 60.0 / max_bpm).floor() as usize).max(20);
    let max_lag = ((frame_rate * 60.0 / min_bpm).ceil() as usize).min(env.len() / 2);

    if min_lag + 4 >= max_lag {
        limitations.push("Insufficient frames for BPM estimation".to_string());
        return (None, 0.0, AnalysisReliability::Unavailable, 0.0, false);
    }

    let acf = normalized_autocorrelation(&env, min_lag, max_lag);
    let low_acf = normalized_autocorrelation(&low_env, min_lag, max_lag);

    // Score each lag with harmonic reinforcement + gentle perceptual tempo prior (~120 BPM)
    let mut scored = vec![0.0f64; max_lag + 1];
    let mut vals: Vec<f64> = Vec::with_capacity(max_lag - min_lag + 1);

    for lag in min_lag..=max_lag {
        let bpm = 60.0 * frame_rate / lag as f64;
        let prior = (-0.5 * ((bpm / 120.0).ln() / 0.45).powi(2)).exp();
        let h2 = if lag * 2 <= max_lag { acf[lag * 2] } else { 0.0 };
        let h3 = if lag * 3 <= max_lag { acf[lag * 3] } else { 0.0 };
        let comb = acf[lag] + 0.35 * h2 + 0.15 * h3 + 0.25 * low_acf[lag];
        let s = comb * (0.7 + 0.3 * prior);
        scored[lag] = s;
        vals.push(acf[lag]);
    }

    let mut best_lag = min_lag;
    let mut best_score = -1.0f64;
    for lag in min_lag..=max_lag {
        if scored[lag] > best_score {
            best_score = scored[lag];
            best_lag = lag;
        }
    }

    // Half/double tempo disambiguation using raw (un-prioritized) acf + low-band kick periodicity
    let mut half_double_ambiguous = false;
    let double_lag = best_lag * 2; // half BPM
    let half_lag = best_lag / 2; // double BPM

    if double_lag <= max_lag {
        let bpm_half = 60.0 * frame_rate / double_lag as f64;
        let ratio = if scored[best_lag] > 1e-9 {
            scored[double_lag] / scored[best_lag]
        } else {
            0.0
        };
        if ratio > 0.85 {
            half_double_ambiguous = true;
        }
        // Prefer half-tempo (e.g. 90 instead of 180) if kick/low-band periodicity is stronger there
        if (75.0..=150.0).contains(&bpm_half) && ratio > 0.92 && low_acf[double_lag] >= low_acf[best_lag] * 0.95 {
            best_lag = double_lag;
        }
    }
    if half_lag >= min_lag {
        let ratio = if scored[best_lag] > 1e-9 {
            scored[half_lag] / scored[best_lag]
        } else {
            0.0
        };
        if ratio > 0.85 {
            half_double_ambiguous = true;
        }
    }

    // Parabolic interpolation around best_lag
    let refined_lag = if best_lag > min_lag && best_lag < max_lag {
        let y0 = acf[best_lag - 1];
        let y1 = acf[best_lag];
        let y2 = acf[best_lag + 1];
        let denom = y0 - 2.0 * y1 + y2;
        if denom.abs() > 1e-12 {
            best_lag as f64 + (0.5 * (y0 - y2) / denom).clamp(-0.5, 0.5)
        } else {
            best_lag as f64
        }
    } else {
        best_lag as f64
    };

    let raw_bpm = 60.0 * frame_rate / refined_lag;
    let bpm_rounded = (raw_bpm * 10.0).round() / 10.0;

    // Confidence from peak-to-median ratio of raw ACF
    vals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let median = vals[vals.len() / 2].max(1e-9);
    let peak_acf = acf[best_lag];
    let prominence = ((peak_acf / median) - 1.0).max(0.0);
    let confidence = (prominence / 2.2).clamp(0.0, 1.0);
    let confidence_round = (confidence * 100.0).round() / 100.0;

    // Tempo stability across 3 windows if >= 24 seconds
    let tempo_stability = estimate_tempo_stability(&env, frame_rate, bpm_rounded, min_lag, max_lag);
    if tempo_stability < 0.65 {
        limitations.push("Variable tempo detected across track".to_string());
    }
    if half_double_ambiguous {
        limitations.push("Half/double tempo ambiguity possible".to_string());
    }

    let reliability = if confidence_round < 0.25 {
        limitations.push("BPM confidence too low".to_string());
        return (None, confidence_round, AnalysisReliability::Unavailable, tempo_stability, half_double_ambiguous);
    } else if confidence_round < 0.48 || tempo_stability < 0.60 {
        AnalysisReliability::LowConfidence
    } else {
        AnalysisReliability::Reliable
    };

    (
        Some(bpm_rounded),
        confidence_round,
        reliability,
        tempo_stability,
        half_double_ambiguous,
    )
}

fn window_tempo_deviation(
    sub: &[f64],
    frame_rate: f64,
    global_bpm: f64,
    min_lag: usize,
    max_lag: usize,
) -> Option<f64> {
    let local_max_lag = max_lag.min(sub.len() / 2);
    if min_lag >= local_max_lag {
        return None;
    }
    let acf = normalized_autocorrelation(sub, min_lag, local_max_lag);
    let mut best_l = min_lag;
    let mut best_v = -1.0f64;
    for l in min_lag..=local_max_lag {
        if acf[l] > best_v {
            best_v = acf[l];
            best_l = l;
        }
    }
    if best_v <= 0.05 {
        return None;
    }

    // Check if the global pulse (1x, 2x, 0.5x) has strong support in this window
    // even when syncopation/trap hi-hats produce a slightly taller sub-harmonic peak.
    let mut min_dev = f64::INFINITY;
    for mult in [1.0, 2.0, 0.5] {
        let target_bpm = global_bpm * mult;
        let target_lag = (60.0 * frame_rate / target_bpm).round() as usize;
        if target_lag >= min_lag && target_lag <= local_max_lag {
            let lo = target_lag.saturating_sub(2).max(min_lag);
            let hi = (target_lag + 2).min(local_max_lag);
            let mut local_peak_l = target_lag;
            let mut local_peak_v = -1.0f64;
            for l in lo..=hi {
                if acf[l] > local_peak_v {
                    local_peak_v = acf[l];
                    local_peak_l = l;
                }
            }
            if local_peak_v >= best_v * 0.70 {
                let candidate_bpm = 60.0 * frame_rate / local_peak_l as f64;
                let dev = (candidate_bpm - target_bpm).abs() / target_bpm;
                if dev < min_dev {
                    min_dev = dev;
                }
            }
        }
    }

    if min_dev.is_finite() {
        return Some(min_dev);
    }

    let local_bpm = 60.0 * frame_rate / best_l as f64;
    let devs = [
        (local_bpm - global_bpm).abs() / global_bpm,
        (local_bpm * 2.0 - global_bpm).abs() / global_bpm,
        (local_bpm * 0.5 - global_bpm).abs() / global_bpm,
    ];
    Some(devs.into_iter().fold(f64::INFINITY, f64::min))
}

fn estimate_tempo_stability(
    env: &[f64],
    frame_rate: f64,
    global_bpm: f64,
    min_lag: usize,
    max_lag: usize,
) -> f64 {
    if env.len() < 1600 || global_bpm <= 0.0 {
        return 1.0;
    }
    let win = (env.len() / 3).max(1200).min(env.len());
    let step = ((env.len() - win) / 3).max(1);
    let mut starts = vec![0usize];
    while let Some(&last) = starts.last() {
        let next = last + step;
        if next + win <= env.len() && starts.len() < 4 {
            starts.push(next);
        } else {
            break;
        }
    }
    if let Some(&last) = starts.last() {
        if last + win < env.len() {
            starts.push(env.len() - win);
        }
    }

    // Filter out quiet/ambient windows (< 22% of median window energy)
    let energies: Vec<f64> = starts
        .iter()
        .map(|&s| {
            let sub = &env[s..s + win];
            sub.iter().sum::<f64>() / sub.len().max(1) as f64
        })
        .collect();
    let mut sorted_e = energies.clone();
    sorted_e.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let med_e = sorted_e[sorted_e.len() / 2].max(1e-9);

    let mut devs = Vec::new();
    for (&s, &e) in starts.iter().zip(energies.iter()) {
        if e < med_e * 0.22 {
            continue;
        }
        if let Some(d) = window_tempo_deviation(&env[s..s + win], frame_rate, global_bpm, min_lag, max_lag) {
            devs.push(d);
        }
    }

    if devs.is_empty() {
        return 0.75;
    }
    devs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    // Use upper-quartile (p75) deviation so a single breakdown doesn't veto an otherwise steady track
    let p75_idx = ((devs.len() - 1) * 3) / 4;
    let rep_dev = devs[p75_idx];

    let stability = (1.0 - (rep_dev / 0.12)).clamp(0.0, 1.0);
    (stability * 100.0).round() / 100.0
}

fn estimate_head_tail_tempo_stability(
    frames: &[OnsetFrame],
    frame_rate: f64,
    global_bpm: f64,
    fallback_global: f64,
) -> (f64, f64) {
    let (env, _) = build_onset_envelope(frames);
    if env.len() < 1200 || global_bpm <= 0.0 {
        return (fallback_global, fallback_global);
    }
    let min_lag = ((frame_rate * 60.0 / 195.0).round() as usize).max(10);
    let max_lag = ((frame_rate * 60.0 / 60.0).round() as usize).min(env.len() / 2);
    if min_lag >= max_lag {
        return (fallback_global, fallback_global);
    }
    let region_len = ((frame_rate * 36.0).round() as usize)
        .min(env.len() / 2)
        .max(1000.min(env.len()));

    // For head, skip an initial quiet intro up to 16s if the drop starts later in the first 36s
    let head_slice = &env[..region_len];
    let head_stab = window_tempo_deviation(head_slice, frame_rate, global_bpm, min_lag, max_lag)
        .map(|d| ((1.0 - (d / 0.12)).clamp(0.0, 1.0) * 100.0).round() / 100.0)
        .unwrap_or(fallback_global);

    let tail_start = env.len().saturating_sub(region_len);
    let tail_slice = &env[tail_start..];
    let tail_stab = window_tempo_deviation(tail_slice, frame_rate, global_bpm, min_lag, max_lag)
        .map(|d| ((1.0 - (d / 0.12)).clamp(0.0, 1.0) * 100.0).round() / 100.0)
        .unwrap_or(fallback_global);

    (head_stab.max(fallback_global * 0.85), tail_stab.max(fallback_global * 0.85))
}

fn track_beats_and_downbeats(
    frames: &[OnsetFrame],
    frame_rate: f64,
    bpm: f64,
    limitations: &mut Vec<String>,
) -> (Vec<f64>, Vec<f64>, Option<f64>, f64, AnalysisReliability) {
    let (env, low_env) = build_onset_envelope(frames);
    let n = env.len();
    let period = frame_rate * 60.0 / bpm;
    let p_int = period.round() as usize;
    if p_int < 10 || n < p_int * 4 {
        return (Vec::new(), Vec::new(), None, 0.0, AnalysisReliability::Unavailable);
    }

    // 1. Find initial phase maximizing onset alignment over first ~20 beats
    let mut best_phase = 0usize;
    let mut best_phase_score = -1.0f64;
    for phi in 0..p_int {
        let mut score = 0.0f64;
        let mut t = phi as f64;
        let mut count = 0;
        while (t as usize) < n && count < 24 {
            let idx = t.round() as usize;
            if idx < n {
                score += env[idx];
            }
            t += period;
            count += 1;
        }
        if score > best_phase_score {
            best_phase_score = score;
            best_phase = phi;
        }
    }

    // 2. Dynamic-programming-like local peak tracking around expected period
    let mut beats_idx: Vec<usize> = Vec::new();
    let mut cur = best_phase;
    let search_tol = ((period * 0.10).round() as usize).max(2);

    while cur < n {
        beats_idx.push(cur);
        let expected_next = (cur as f64 + period).round() as usize;
        if expected_next >= n {
            break;
        }
        let lo = expected_next.saturating_sub(search_tol);
        let hi = (expected_next + search_tol).min(n - 1);
        let mut best_next = expected_next;
        let mut best_val = f64::NEG_INFINITY;
        for cand in lo..=hi {
            let dist = (cand as f64 - expected_next as f64) / period;
            let val = env[cand] - 0.8 * dist * dist;
            if val > best_val {
                best_val = val;
                best_next = cand;
            }
        }
        cur = best_next;
    }

    if beats_idx.len() < 4 {
        limitations.push("Too few beats detected for beat grid".to_string());
        return (Vec::new(), Vec::new(), None, 0.0, AnalysisReliability::Unavailable);
    }

    // 3. Downbeat detection: find which mod-4 phase has strongest low-band + onset accent
    let mut phase_scores = [0.0f64; 4];
    for (idx, &b) in beats_idx.iter().enumerate() {
        let lo = b.saturating_sub(2);
        let hi = (b + 2).min(n - 1);
        let local_low = low_env[lo..=hi].iter().copied().fold(0.0f64, f64::max);
        let local_env = env[lo..=hi].iter().copied().fold(0.0f64, f64::max);
        phase_scores[idx % 4] += 0.65 * local_low + 0.35 * local_env;
    }
    let best_bar_phase = (0..4)
        .max_by(|&a, &b| phase_scores[a].partial_cmp(&phase_scores[b]).unwrap_or(std::cmp::Ordering::Equal))
        .unwrap_or(0);

    let beat_grid_sec: Vec<f64> = beats_idx
        .iter()
        .map(|&idx| ((idx as f64 / frame_rate) * 1000.0).round() / 1000.0)
        .collect();
    let downbeats_sec: Vec<f64> = beat_grid_sec
        .iter()
        .enumerate()
        .filter(|(i, _)| i % 4 == best_bar_phase)
        .map(|(_, &t)| t)
        .collect();
    let first_downbeat_sec = downbeats_sec.first().copied();

    // 4. Confidence: fraction of beats aligning with onset energy above local mean
    let mean_env = env.iter().sum::<f64>() / n as f64;
    let aligned = beats_idx
        .iter()
        .filter(|&&b| {
            let lo = b.saturating_sub(2);
            let hi = (b + 2).min(n - 1);
            env[lo..=hi].iter().copied().fold(0.0f64, f64::max) > mean_env * 1.1
        })
        .count();
    let conf = ((aligned as f64 / beats_idx.len() as f64) * 100.0).round() / 100.0;

    let reliability = if conf < 0.30 {
        limitations.push("Low beat grid alignment confidence".to_string());
        AnalysisReliability::LowConfidence
    } else {
        AnalysisReliability::Reliable
    };

    (
        beat_grid_sec,
        downbeats_sec,
        first_downbeat_sec,
        conf,
        reliability,
    )
}

fn pearson_corr(a: &[f64; 12], b: &[f64; 12]) -> f64 {
    let mean_a = a.iter().sum::<f64>() / 12.0;
    let mean_b = b.iter().sum::<f64>() / 12.0;
    let mut num = 0.0f64;
    let mut da2 = 0.0f64;
    let mut db2 = 0.0f64;
    for i in 0..12 {
        let da = a[i] - mean_a;
        let db = b[i] - mean_b;
        num += da * db;
        da2 += da * da;
        db2 += db * db;
    }
    let denom = (da2 * db2).sqrt();
    if denom <= 1e-12 {
        0.0
    } else {
        num / denom
    }
}

fn estimate_key(
    chroma: &[f64; 12],
    limitations: &mut Vec<String>,
) -> (Option<String>, Option<String>, f64, AnalysisReliability) {
    let total: f64 = chroma.iter().sum();
    if total <= 1e-9 {
        return (None, None, 0.0, AnalysisReliability::Unavailable);
    }
    let mut norm = [0.0f64; 12];
    for i in 0..12 {
        norm[i] = chroma[i] / total;
    }

    let mut best_corr = -2.0f64;
    let mut second_corr = -2.0f64;
    let mut best_root = 0usize;
    let mut best_is_major = true;

    for root in 0..12 {
        let mut rotated = [0.0f64; 12];
        for i in 0..12 {
            rotated[i] = norm[(root + i) % 12];
        }
        let corr_maj = pearson_corr(&rotated, &KS_MAJOR);
        let corr_min = pearson_corr(&rotated, &KS_MINOR);

        for (is_maj, corr) in [(true, corr_maj), (false, corr_min)] {
            if corr > best_corr {
                second_corr = best_corr;
                best_corr = corr;
                best_root = root;
                best_is_major = is_maj;
            } else if corr > second_corr {
                second_corr = corr;
            }
        }
    }

    let key_name = if best_is_major {
        format!("{} major", NOTE_NAMES[best_root])
    } else {
        format!("{} minor", NOTE_NAMES[best_root])
    };
    let camelot = if best_is_major {
        CAMELOT_MAJOR[best_root].to_string()
    } else {
        CAMELOT_MINOR[best_root].to_string()
    };

    let margin = (best_corr - second_corr).max(0.0);
    let conf = (((best_corr - 0.25) / 0.65) * 0.7 + (margin / 0.20).min(1.0) * 0.3).clamp(0.0, 1.0);
    let conf_round = (conf * 100.0).round() / 100.0;

    if best_corr < 0.35 {
        limitations.push("Low harmonic clarity (atonal or percussive)".to_string());
        return (None, None, conf_round, AnalysisReliability::Unavailable);
    }

    let reliability = if conf_round < 0.45 {
        AnalysisReliability::LowConfidence
    } else {
        AnalysisReliability::Reliable
    };

    (Some(key_name), Some(camelot), conf_round, reliability)
}

fn snap_to_nearest_beat(time_sec: f64, beats: &[f64], max_dist_sec: f64) -> f64 {
    let mut best = time_sec;
    let mut best_d = max_dist_sec;
    for &b in beats {
        let d = (b - time_sec).abs();
        if d < best_d {
            best_d = d;
            best = b;
        }
    }
    best
}

fn mean_chroma_in_range(chroma_timeline: &[(f64, [f32; 12])], start_sec: f64, end_sec: f64) -> [f32; 12] {
    let mut acc = [0.0f32; 12];
    let mut count = 0usize;
    for &(t, ref c) in chroma_timeline {
        if t >= start_sec && t <= end_sec {
            for i in 0..12 {
                acc[i] += c[i];
            }
            count += 1;
        }
    }
    if count > 0 {
        let norm: f32 = acc.iter().map(|v| v * v).sum::<f32>().sqrt();
        if norm > 1e-6 {
            for v in &mut acc {
                *v /= norm;
            }
        }
    }
    acc
}

fn cosine_sim_12(a: &[f32; 12], b: &[f32; 12]) -> f32 {
    let na: f32 = a.iter().map(|v| v * v).sum::<f32>().sqrt();
    let nb: f32 = b.iter().map(|v| v * v).sum::<f32>().sqrt();
    if na <= 1e-6 || nb <= 1e-6 {
        return 0.0;
    }
    let dot: f32 = a.iter().zip(b.iter()).map(|(x, y)| x * y).sum();
    (dot / (na * nb)).clamp(0.0, 1.0)
}

fn compute_cues_and_phrases(
    frames: &[OnsetFrame],
    frame_rate: f64,
    duration_sec: f64,
    beat_grid_sec: &[f64],
    downbeats_sec: &[f64],
    beat_reliability: AnalysisReliability,
    chroma_timeline: &[(f64, [f32; 12])],
    is_silent: bool,
) -> (f64, f64, AnalysisReliability, Vec<TrackPhraseSegment>) {
    if frames.is_empty() || is_silent {
        return (0.0, duration_sec, AnalysisReliability::Unavailable, Vec::new());
    }

    let threshold = 0.022f32; // ~ -33 dBFS
    let max_head_frames = ((15.0 * frame_rate) as usize).min(frames.len());
    let mut head_cue_sec = 0.0;
    for (i, f) in frames[..max_head_frames].iter().enumerate() {
        if f.rms >= threshold {
            head_cue_sec = ((i as f64 / frame_rate) - 0.05).max(0.0);
            break;
        }
    }

    let mut tail_cue_sec = (duration_sec - 12.0).max(head_cue_sec + 1.0);
    let min_tail_idx = ((duration_sec * 0.55) * frame_rate) as usize;
    for i in (min_tail_idx.min(frames.len())..frames.len()).rev() {
        if frames[i].rms >= threshold * 1.4 {
            let candidate = (i as f64 / frame_rate) - 4.0;
            if candidate > head_cue_sec + 4.0 {
                tail_cue_sec = candidate.min(duration_sec - 1.5);
            }
            break;
        }
    }

    if beat_reliability != AnalysisReliability::Unavailable && !beat_grid_sec.is_empty() {
        head_cue_sec = snap_to_nearest_beat(head_cue_sec, beat_grid_sec, 0.35);
        tail_cue_sec = snap_to_nearest_beat(tail_cue_sec, beat_grid_sec, 0.50);
    }

    head_cue_sec = (head_cue_sec * 100.0).round() / 100.0;
    tail_cue_sec = (tail_cue_sec.max(head_cue_sec) * 100.0).round() / 100.0;

    // Phase 18D: Structural phrase segmentation using downbeats + energy/chroma/spectral/rhythmic novelty
    let downbeat_aligned = beat_reliability != AnalysisReliability::Unavailable && downbeats_sec.len() >= 4;
    let mut candidates: Vec<f64> = if downbeat_aligned {
        // Use every 2nd downbeat (or every downbeat for shorter tracks) as candidate boundary
        let step = if duration_sec > 90.0 { 2 } else { 1 };
        let mut pts = vec![0.0];
        for (idx, &db) in downbeats_sec.iter().enumerate() {
            if idx % step == 0 && db > 2.5 && db < duration_sec - 2.5 {
                pts.push(db);
            }
        }
        pts.push(duration_sec);
        pts
    } else {
        let step_sec = 4.0f64;
        let count = ((duration_sec / step_sec).ceil() as usize).max(1);
        let mut pts = Vec::with_capacity(count + 1);
        for i in 0..=count {
            pts.push(((i as f64) * step_sec).min(duration_sec));
        }
        pts
    };
    candidates.dedup_by(|a, b| (*a - *b).abs() < 0.25);

    let max_rms = frames.iter().map(|f| f.rms).fold(0.001f32, f32::max);
    let max_flux = frames.iter().map(|f| f.flux).fold(0.001f32, f32::max);
    let max_low_flux = frames.iter().map(|f| f.low_flux).fold(0.001f32, f32::max);

    let window_stats = |t0: f64, t1: f64| -> (f32, f32, f32, f32, f32) {
        let i0 = ((t0 * frame_rate).floor() as usize).min(frames.len());
        let i1 = ((t1 * frame_rate).ceil() as usize).min(frames.len());
        if i1 <= i0 {
            return (0.0, 0.0, 0.0, 0.0, 0.0);
        }
        let slice = &frames[i0..i1];
        let n = slice.len() as f32;
        let rms = slice.iter().map(|f| f.rms).sum::<f32>() / n;
        let vocal_rms = slice.iter().map(|f| f.vocal_rms).sum::<f32>() / n;
        let flux = slice.iter().map(|f| f.flux).sum::<f32>() / n;
        let low_flux = slice.iter().map(|f| f.low_flux).sum::<f32>() / n;
        let vocal_ratio = if rms > 1e-5 { (vocal_rms / rms).clamp(0.0, 1.5) } else { 0.0 };
        (
            (rms / max_rms).clamp(0.0, 1.0),
            vocal_ratio,
            (flux / max_flux).clamp(0.0, 1.0),
            (low_flux / max_low_flux).clamp(0.0, 1.0),
            rms,
        )
    };

    // Select boundaries at novelty peaks (min segment ~5.0s, max 32 segments)
    let mut boundaries: Vec<(f64, f32)> = vec![(0.0, 1.0)];
    if candidates.len() > 2 {
        let mut novelties: Vec<(usize, f32)> = Vec::new();
        for idx in 1..(candidates.len() - 1) {
            let t_prev = (candidates[idx] - 4.0).max(0.0);
            let t_mid = candidates[idx];
            let t_next = (candidates[idx] + 4.0).min(duration_sec);
            let (e_b, v_b, f_b, lf_b, _) = window_stats(t_prev, t_mid);
            let (e_a, v_a, f_a, lf_a, _) = window_stats(t_mid, t_next);
            let c_b = mean_chroma_in_range(chroma_timeline, t_prev, t_mid);
            let c_a = mean_chroma_in_range(chroma_timeline, t_mid, t_next);
            let chroma_diff = 1.0 - cosine_sim_12(&c_b, &c_a);
            let novelty = (e_a - e_b).abs() * 0.32
                + (lf_a - lf_b).abs() * 0.25
                + (f_a - f_b).abs() * 0.15
                + chroma_diff * 0.20
                + (v_a - v_b).abs().min(1.0) * 0.08;
            novelties.push((idx, novelty));
        }

        let min_seg_sec = if duration_sec < 30.0 { 3.5 } else { 6.0 };
        let max_seg_sec = 18.0;
        let mut last_t = 0.0;
        for (i, &(cand_idx, nov)) in novelties.iter().enumerate() {
            let t = candidates[cand_idx];
            if t - last_t < min_seg_sec || duration_sec - t < 3.0 {
                continue;
            }
            let prev_nov = if i > 0 { novelties[i - 1].1 } else { 0.0 };
            let next_nov = if i + 1 < novelties.len() { novelties[i + 1].1 } else { 0.0 };
            let is_local_peak = nov >= prev_nov && nov >= next_nov && nov >= 0.14;
            let force_split = t - last_t >= max_seg_sec;
            if (is_local_peak || force_split) && boundaries.len() < 31 {
                boundaries.push((t, nov.clamp(0.15, 1.0)));
                last_t = t;
            }
        }
    }
    boundaries.push((duration_sec, 1.0));

    struct RawPhrase {
        start_sec: f64,
        end_sec: f64,
        energy: f32,
        slope: f32,
        low_flux_norm: f32,
        vocal_density: f32,
        vocal_confidence: f32,
        confidence: f32,
        chroma: [f32; 12],
        repetition_score: f32,
    }

    let mut raw: Vec<RawPhrase> = Vec::with_capacity(boundaries.len().saturating_sub(1));
    for w in 0..(boundaries.len() - 1) {
        let s_t = boundaries[w].0;
        let e_t = boundaries[w + 1].0;
        let mid_t = (s_t + e_t) * 0.5;
        let (norm_e, vocal_ratio, _flux_norm, low_flux_norm, avg_rms) = window_stats(s_t, e_t);
        let (e_first, _, _, _, _) = window_stats(s_t, mid_t);
        let (e_second, _, _, _, _) = window_stats(mid_t, e_t);
        let slope = e_second - e_first;

        // Heuristic vocal density: suppress when percussive low_flux dominates or energy is near silence
        let transient_penalty = (low_flux_norm * 0.45).clamp(0.0, 0.40);
        let vocal_density = if avg_rms < 0.015 {
            0.0
        } else {
            ((vocal_ratio * 0.85 - transient_penalty) / 0.85).clamp(0.0, 1.0)
        };
        // Honest cap without Neural Stems: <= 0.72
        let vocal_confidence = if avg_rms < 0.012 {
            0.25
        } else {
            (0.42 + (1.0 - transient_penalty) * 0.30).clamp(0.25, 0.72)
        };

        let boundary_conf = boundaries[w].1;
        let grid_bonus = if downbeat_aligned { 0.25 } else { 0.05 };
        let confidence = (0.45 + grid_bonus + boundary_conf * 0.30).clamp(0.25, 0.95);

        raw.push(RawPhrase {
            start_sec: (s_t * 100.0).round() / 100.0,
            end_sec: (e_t * 100.0).round() / 100.0,
            energy: (norm_e * 100.0).round() / 100.0,
            slope,
            low_flux_norm,
            vocal_density: (vocal_density * 100.0).round() / 100.0,
            vocal_confidence: (vocal_confidence * 100.0).round() / 100.0,
            confidence: (confidence * 100.0).round() / 100.0,
            chroma: mean_chroma_in_range(chroma_timeline, s_t, e_t),
            repetition_score: 0.0,
        });
    }

    // Repetition score across non-adjacent phrases (chroma + energy + rhythmic similarity)
    for i in 0..raw.len() {
        let mut best_sim = 0.0f32;
        for j in 0..raw.len() {
            if i == j || (i as isize - j as isize).abs() <= 1 {
                continue;
            }
            let c_sim = cosine_sim_12(&raw[i].chroma, &raw[j].chroma);
            let e_sim = 1.0 - (raw[i].energy - raw[j].energy).abs();
            let lf_sim = 1.0 - (raw[i].low_flux_norm - raw[j].low_flux_norm).abs();
            let combined = (c_sim * 0.55 + e_sim * 0.25 + lf_sim * 0.20).clamp(0.0, 1.0);
            if combined > best_sim {
                best_sim = combined;
            }
        }
        raw[i].repetition_score = (best_sim * 100.0).round() / 100.0;
    }

    let mut phrases = Vec::with_capacity(raw.len());
    for i in 0..raw.len() {
        let cur = &raw[i];
        let prev_e = if i > 0 { raw[i - 1].energy } else { cur.energy };
        let next_e = if i + 1 < raw.len() { raw[i + 1].energy } else { cur.energy };
        let prev_lf = if i > 0 { raw[i - 1].low_flux_norm } else { cur.low_flux_norm };

        let label = if i == 0 && cur.energy < 0.62 {
            "intro"
        } else if i == raw.len() - 1 && cur.energy < 0.62 {
            "outro"
        } else if (cur.energy < 0.28 || (cur.low_flux_norm < 0.18 && cur.energy < 0.45))
            && cur.vocal_density < 0.30
        {
            "instrumental_pause"
        } else if cur.slope > 0.12 && next_e >= cur.energy + 0.10 && i + 1 < raw.len() {
            "buildup"
        } else if i > 0
            && cur.energy >= 0.65
            && (cur.energy - prev_e >= 0.18 || (cur.low_flux_norm - prev_lf >= 0.20 && prev_e < 0.55))
        {
            "drop"
        } else if cur.energy >= 0.68 || (cur.repetition_score >= 0.72 && cur.energy >= 0.52) {
            "chorus"
        } else if cur.energy < 0.45 || (cur.repetition_score < 0.45 && i > 0 && i + 1 < raw.len()) {
            "bridge"
        } else {
            "verse"
        };

        phrases.push(TrackPhraseSegment {
            start_sec: cur.start_sec,
            end_sec: cur.end_sec,
            energy: cur.energy,
            label: label.to_string(),
            vocal_density: cur.vocal_density,
            vocal_confidence: cur.vocal_confidence,
            confidence: cur.confidence,
            repetition_score: cur.repetition_score,
        });
    }

    let cue_rel = if duration_sec >= 8.0 {
        AnalysisReliability::Reliable
    } else {
        AnalysisReliability::LowConfidence
    };

    (head_cue_sec, tail_cue_sec, cue_rel, phrases)
}
