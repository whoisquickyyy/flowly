pub mod cache;
pub mod dsp;
pub mod models;

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use cache::AnalysisCache;
pub use dsp::measure_stereo_lufs_and_true_peak;
use dsp::StreamingAnalyzerState;
pub use models::{
    AnalysisReliability, AudioAnalysisV2, TrackPhraseSegment, AUDIO_ANALYSIS_SCHEMA_VERSION,
};

pub struct AudioAnalyzerEngine {
    cache: Arc<AnalysisCache>,
    active: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
}

impl AudioAnalyzerEngine {
    pub fn new(cache_root: &Path) -> Self {
        Self {
            cache: Arc::new(AnalysisCache::new(cache_root)),
            active: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn get_cached(&self, track_id: &str) -> Option<AudioAnalysisV2> {
        self.cache.get(track_id)
    }

    pub fn cache_analysis(&self, analysis: &AudioAnalysisV2) {
        let _ = self.cache.put(analysis);
    }

    pub fn is_analyzing(&self, track_id: &str) -> bool {
        self.active
            .lock()
            .map(|m| m.get(track_id).map(|f| !f.load(Ordering::Relaxed)).unwrap_or(false))
            .unwrap_or(false)
    }

    pub fn cancel(&self, track_id: &str) {
        if let Ok(m) = self.active.lock() {
            if let Some(flag) = m.get(track_id) {
                flag.store(true, Ordering::Relaxed);
            }
        }
    }

    pub fn clear_cache(&self) {
        self.cache.clear();
    }

    pub fn begin_session(
        &self,
        track_id: String,
        sample_rate_hz: u32,
        channels: u16,
        expected_duration_sec: f64,
    ) -> AudioAnalyzerSession {
        let cancelled = Arc::new(AtomicBool::new(false));
        if let Ok(mut m) = self.active.lock() {
            if let Some(prev) = m.insert(track_id.clone(), cancelled.clone()) {
                prev.store(true, Ordering::Relaxed);
            }
        }
        AudioAnalyzerSession {
            track_id,
            state: Mutex::new(Some(StreamingAnalyzerState::new(
                String::new(),
                sample_rate_hz,
                channels,
                expected_duration_sec,
            ))),
            cancelled,
            cache: self.cache.clone(),
            active: self.active.clone(),
        }
    }
}

pub struct AudioAnalyzerSession {
    track_id: String,
    state: Mutex<Option<StreamingAnalyzerState>>,
    cancelled: Arc<AtomicBool>,
    cache: Arc<AnalysisCache>,
    active: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
}

impl AudioAnalyzerSession {
    pub fn push_planar_f32(&self, left: &[f32], right: Option<&[f32]>) {
        if self.cancelled.load(Ordering::Relaxed) {
            return;
        }
        if let Ok(mut guard) = self.state.lock() {
            if let Some(ref mut st) = *guard {
                st.push_planar_f32(left, right, &self.cancelled);
            }
        }
    }

    pub fn push_interleaved_f32(&self, samples: &[f32]) {
        if self.cancelled.load(Ordering::Relaxed) {
            return;
        }
        if let Ok(mut guard) = self.state.lock() {
            if let Some(ref mut st) = *guard {
                st.push_interleaved_f32(samples, &self.cancelled);
            }
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    pub fn finish(&self) -> Option<AudioAnalysisV2> {
        let taken = self.state.lock().ok().and_then(|mut g| g.take());
        if let Ok(mut m) = self.active.lock() {
            if let Some(cur) = m.get(&self.track_id) {
                if Arc::ptr_eq(cur, &self.cancelled) {
                    m.remove(&self.track_id);
                }
            }
        }
        let st = taken?;
        if self.cancelled.load(Ordering::Relaxed) {
            return None;
        }
        let mut analysis = st.finish(&self.cancelled)?;
        analysis.track_id = self.track_id.clone();
        self.cache.put(&analysis);
        Some(analysis)
    }
}

impl Drop for AudioAnalyzerSession {
    fn drop(&mut self) {
        if let Ok(mut m) = self.active.lock() {
            if let Some(cur) = m.get(&self.track_id) {
                if Arc::ptr_eq(cur, &self.cancelled) {
                    m.remove(&self.track_id);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    fn temp_cache_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "flowly_analyzer_test_{}_{}",
            name,
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    fn synth_beat_track(sr: u32, duration_sec: f64, bpm: f64, accent_every_4: bool) -> Vec<f32> {
        let total = (sr as f64 * duration_sec) as usize;
        let mut out = vec![0.0f32; total];
        let beat_interval = (sr as f64 * 60.0 / bpm) as usize;
        let pulse_len = (sr as f64 * 0.045) as usize;

        let mut beat_idx = 0usize;
        let mut pos = (sr as f64 * 0.25) as usize; // start at 0.25s
        while pos < total {
            let is_downbeat = accent_every_4 && (beat_idx % 4 == 0);
            let amp = if is_downbeat { 0.85 } else { 0.45 };
            let freq = if is_downbeat { 70.0 } else { 220.0 };
            for i in 0..pulse_len.min(total - pos) {
                let t = i as f32 / sr as f32;
                let env = (-t * 55.0).exp();
                out[pos + i] += amp * env * (2.0 * PI * freq * t).sin();
            }
            pos += beat_interval;
            beat_idx += 1;
        }
        out
    }

    fn synth_chord(sr: u32, duration_sec: f64, freqs: &[f32], amp: f32) -> Vec<f32> {
        let total = (sr as f64 * duration_sec) as usize;
        let mut out = vec![0.0f32; total];
        let norm = amp / freqs.len().max(1) as f32;
        for i in 0..total {
            let t = i as f32 / sr as f32;
            let mut s = 0.0f32;
            for &f in freqs {
                s += (2.0 * PI * f * t).sin();
            }
            out[i] = s * norm;
        }
        out
    }

    fn feed_chunks(session: &AudioAnalyzerSession, mono: &[f32], chunk_size: usize) {
        for chunk in mono.chunks(chunk_size) {
            session.push_planar_f32(chunk, Some(chunk));
        }
    }

    #[test]
    fn bpm_and_beat_grid_120_bpm_clicks() {
        let dir = temp_cache_dir("bpm120");
        let engine = AudioAnalyzerEngine::new(&dir);
        let sr = 44100;
        let pcm = synth_beat_track(sr, 24.0, 120.0, true);

        let session = engine.begin_session("t_120".into(), sr, 2, 24.0);
        feed_chunks(&session, &pcm, 8192);
        let res = session.finish().expect("analysis should succeed");

        let bpm = res.bpm.expect("bpm should be detected");
        assert!(
            (bpm - 120.0).abs() <= 1.5,
            "expected ~120 BPM, got {}",
            bpm
        );
        assert_ne!(res.bpm_reliability, AnalysisReliability::Unavailable);
        assert!(res.beat_grid_sec.len() >= 36);
        assert!(!res.downbeats_sec.is_empty());
        assert_ne!(res.beat_grid_reliability, AnalysisReliability::Unavailable);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bpm_92_no_high_bpm_bias() {
        let dir = temp_cache_dir("bpm92");
        let engine = AudioAnalyzerEngine::new(&dir);
        let sr = 44100;
        let pcm = synth_beat_track(sr, 24.0, 92.0, true);

        let session = engine.begin_session("t_92".into(), sr, 2, 24.0);
        feed_chunks(&session, &pcm, 8192);
        let res = session.finish().expect("analysis should succeed");

        let bpm = res.bpm.expect("bpm should be detected");
        assert!(
            (bpm - 92.0).abs() <= 2.0,
            "expected ~92 BPM (no high-BPM bias), got {}",
            bpm
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn half_double_tempo_disambiguation() {
        let dir = temp_cache_dir("halfdouble");
        let engine = AudioAnalyzerEngine::new(&dir);
        let sr = 44100;
        let kick = synth_beat_track(sr, 24.0, 90.0, true);
        let mut hat = synth_beat_track(sr, 24.0, 180.0, false);
        for (h, k) in hat.iter_mut().zip(kick.iter()) {
            *h = 0.2 * *h + 0.8 * *k;
        }

        let session = engine.begin_session("t_hd".into(), sr, 2, 24.0);
        feed_chunks(&session, &hat, 8192);
        let res = session.finish().expect("analysis should succeed");

        let bpm = res.bpm.expect("bpm should be detected");
        assert!(
            (bpm - 90.0).abs() <= 2.5 || (bpm - 180.0).abs() <= 2.5,
            "expected 90 or 180 BPM, got {}",
            bpm
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn key_detection_c_major_and_a_minor() {
        let dir = temp_cache_dir("key");
        let engine = AudioAnalyzerEngine::new(&dir);
        let sr = 44100;

        // C major: C4 (261.63), E4 (329.63), G4 (392.00)
        let c_maj = synth_chord(sr, 10.0, &[261.63, 329.63, 392.00], 0.5);
        let s1 = engine.begin_session("t_cmaj".into(), sr, 2, 10.0);
        feed_chunks(&s1, &c_maj, 8192);
        let r1 = s1.finish().expect("c major analysis");
        assert_eq!(r1.key_name.as_deref(), Some("C major"));
        assert_eq!(r1.camelot_key.as_deref(), Some("8B"));
        assert_ne!(r1.key_reliability, AnalysisReliability::Unavailable);

        // A minor: A3 (220.00), C4 (261.63), E4 (329.63)
        let a_min = synth_chord(sr, 10.0, &[220.00, 261.63, 329.63], 0.5);
        let s2 = engine.begin_session("t_amin".into(), sr, 2, 10.0);
        feed_chunks(&s2, &a_min, 8192);
        let r2 = s2.finish().expect("a minor analysis");
        assert_eq!(r2.key_name.as_deref(), Some("A minor"));
        assert_eq!(r2.camelot_key.as_deref(), Some("8A"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn loudness_ebur128_sine_wave() {
        let dir = temp_cache_dir("lufs");
        let engine = AudioAnalyzerEngine::new(&dir);
        let sr = 44100;
        // Amplitude 0.2 -> peak ~ -14 dBFS, RMS ~ -17 dBFS -> ~ -14 LUFS
        let pcm = synth_chord(sr, 10.0, &[1000.0], 0.2);

        let s = engine.begin_session("t_lufs".into(), sr, 2, 10.0);
        feed_chunks(&s, &pcm, 8192);
        let r = s.finish().expect("lufs analysis");

        let lufs = r.integrated_lufs.expect("LUFS should be present");
        assert!(
            (-18.0..-10.0).contains(&lufs),
            "expected LUFS near -14, got {}",
            lufs
        );
        let peak = r.sample_peak_db.expect("peak should be present");
        assert!((-15.0..-13.0).contains(&peak), "expected peak ~-14 dBFS, got {}", peak);
        assert_eq!(r.loudness_reliability, AnalysisReliability::Reliable);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn silence_returns_unavailable() {
        let dir = temp_cache_dir("silence");
        let engine = AudioAnalyzerEngine::new(&dir);
        let sr = 44100;
        let pcm = vec![0.0f32; sr as usize * 12];

        let s = engine.begin_session("t_sil".into(), sr, 2, 12.0);
        feed_chunks(&s, &pcm, 8192);
        let r = s.finish().expect("silence should return Unavailable state");

        assert!(r.bpm.is_none());
        assert_eq!(r.bpm_reliability, AnalysisReliability::Unavailable);
        assert_eq!(r.beat_grid_reliability, AnalysisReliability::Unavailable);
        assert_eq!(r.key_reliability, AnalysisReliability::Unavailable);
        assert_eq!(r.loudness_reliability, AnalysisReliability::Unavailable);
        assert!(r.limitations.iter().any(|l| l.contains("silent")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn short_track_returns_unavailable() {
        let dir = temp_cache_dir("short");
        let engine = AudioAnalyzerEngine::new(&dir);
        let sr = 44100;
        let pcm = synth_beat_track(sr, 4.0, 120.0, true);

        let s = engine.begin_session("t_short".into(), sr, 2, 4.0);
        feed_chunks(&s, &pcm, 8192);
        let r = s.finish().expect("short track returns Unavailable rhythm");

        assert!(r.bpm.is_none());
        assert_eq!(r.bpm_reliability, AnalysisReliability::Unavailable);
        assert_eq!(r.beat_grid_reliability, AnalysisReliability::Unavailable);
        assert!(r.limitations.iter().any(|l| l.contains("Short track")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn variable_tempo_low_stability() {
        let dir = temp_cache_dir("vartempo");
        let engine = AudioAnalyzerEngine::new(&dir);
        let sr = 44100;
        let mut pcm = synth_beat_track(sr, 15.0, 95.0, true);
        pcm.extend(synth_beat_track(sr, 15.0, 138.0, true));

        let s = engine.begin_session("t_var".into(), sr, 2, 30.0);
        feed_chunks(&s, &pcm, 8192);
        let r = s.finish().expect("variable tempo analysis");

        assert!(
            r.tempo_stability < 0.70,
            "expected low tempo stability, got {}",
            r.tempo_stability
        );
        assert!(r.limitations.iter().any(|l| l.contains("Variable tempo")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cancellation_discards_result_and_does_not_cache() {
        let dir = temp_cache_dir("cancel");
        let engine = AudioAnalyzerEngine::new(&dir);
        let sr = 44100;
        let pcm = synth_beat_track(sr, 12.0, 120.0, true);

        let s = engine.begin_session("t_cancel".into(), sr, 2, 12.0);
        s.push_planar_f32(&pcm[..8192], Some(&pcm[..8192]));
        assert!(engine.is_analyzing("t_cancel"));
        s.cancel();
        assert!(s.is_cancelled());
        assert!(s.finish().is_none());
        assert!(!engine.is_analyzing("t_cancel"));
        assert!(engine.get_cached("t_cancel").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn persistent_versioned_cache_roundtrip() {
        let dir = temp_cache_dir("cache");
        let sr = 44100;
        let pcm = synth_beat_track(sr, 12.0, 124.0, true);

        {
            let engine1 = AudioAnalyzerEngine::new(&dir);
            let s = engine1.begin_session("yandex:998877".into(), sr, 2, 12.0);
            feed_chunks(&s, &pcm, 8192);
            let r1 = s.finish().expect("finish");
            assert_eq!(r1.schema_version, AUDIO_ANALYSIS_SCHEMA_VERSION);
        }

        let engine2 = AudioAnalyzerEngine::new(&dir);
        let cached = engine2
            .get_cached("yandex:998877")
            .expect("should load from persistent disk cache");
        assert_eq!(cached.track_id, "yandex:998877");
        assert_eq!(cached.schema_version, AUDIO_ANALYSIS_SCHEMA_VERSION);
        assert!(cached.bpm.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn synth_syncopated_trap_pcm(sr: u32, duration_sec: f64, bpm: f64) -> Vec<f32> {
        let total = (sr as f64 * duration_sec) as usize;
        let mut out = vec![0.0f32; total];
        let beat_samples = (sr as f64 * 60.0 / bpm).round() as usize;
        let eighth = beat_samples / 2;
        let mut idx = 0usize;
        let mut step = 0usize;
        while idx < total {
            let is_beat = step % 2 == 0;
            let is_snare = step % 4 == 2;
            let is_syncopated_hat = step % 3 == 1 || step % 2 == 1;
            let burst_len = (sr as f64 * 0.045) as usize;
            for k in 0..burst_len.min(total - idx) {
                let t = k as f32 / sr as f32;
                let env = (-t * 45.0).exp();
                let mut sample = 0.0f32;
                if is_beat {
                    sample += (2.0 * std::f32::consts::PI * 62.0 * t).sin() * 0.65;
                }
                if is_snare {
                    sample += (2.0 * std::f32::consts::PI * 210.0 * t).sin() * 0.40;
                }
                if is_syncopated_hat {
                    sample += (2.0 * std::f32::consts::PI * 5200.0 * t).sin() * 0.22;
                }
                out[idx + k] += sample * env;
            }
            idx += eighth.max(1);
            step += 1;
        }
        out
    }

    fn plan_from_analyses(from: AudioAnalysisV2, to: AudioAnalysisV2) -> crate::transition_planner::TransitionPlan {
        use crate::transition_planner::planner::build_transition_plan;
        use crate::transition_planner::{AutoMixSettingsInput, TransitionPlanRequest};
        let req = TransitionPlanRequest {
            from_track_id: from.track_id.clone(),
            to_track_id: to.track_id.clone(),
            from_duration_sec: from.duration_sec,
            to_duration_sec: to.duration_sec,
            from_position_sec: (from.duration_sec - 20.0).max(0.0),
            from_analysis: Some(from),
            to_analysis: Some(to),
            settings: AutoMixSettingsInput {
                enabled: true,
                smart_automix_enabled: true,
                preferred_crossfade_sec: 4.0,
                target_lufs: -14.0,
                preserve_pitch_tempo_sync: true,
                max_tempo_shift_ratio: 0.06,
                timeline_mode: Default::default(),
            },
            manual_override: None,
            account_epoch: 1,
            queue_generation: 1,
        };
        build_transition_plan(&req)
    }

    #[test]
    fn pcm_to_planner_steady_and_syncopated_trap_succeed_with_beatmatch() {
        use crate::transition_planner::TransitionStrategy;
        let dir = temp_cache_dir("pcm_planner_trap");
        let engine = AudioAnalyzerEngine::new(&dir);
        let sr = 44100;

        let pcm_a = synth_beat_track(sr, 45.0, 120.0, true);
        let s_a = engine.begin_session("pcm_steady_a".into(), sr, 2, 45.0);
        feed_chunks(&s_a, &pcm_a, 16384);
        let a = s_a.finish().expect("steady A");

        let pcm_b = synth_syncopated_trap_pcm(sr, 45.0, 122.0);
        let s_b = engine.begin_session("pcm_trap_b".into(), sr, 2, 45.0);
        feed_chunks(&s_b, &pcm_b, 16384);
        let b = s_b.finish().expect("trap B");

        assert!(a.tempo_stability >= 0.65, "steady stability={}", a.tempo_stability);
        assert!(b.tail_tempo_stability.max(b.tempo_stability) >= 0.65, "trap stability={}/{}", b.tempo_stability, b.head_tempo_stability);

        let plan = plan_from_analyses(a, b);
        assert!(
            matches!(plan.strategy, TransitionStrategy::BeatBlend | TransitionStrategy::PhraseMix | TransitionStrategy::BassSwap),
            "expected musical beatmatch, got {:?} ({:?})",
            plan.strategy,
            plan.failed_condition_detail
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pcm_to_planner_half_double_and_quiet_intro_and_phrase_pauses() {
        use crate::transition_planner::TransitionStrategy;
        let dir = temp_cache_dir("pcm_planner_cases");
        let engine = AudioAnalyzerEngine::new(&dir);
        let sr = 44100;

        // Quiet 12s ambient intro + 36s steady 128 BPM beat
        let mut quiet_intro_pcm = vec![0.002f32; (sr as f64 * 12.0) as usize];
        quiet_intro_pcm.extend(synth_beat_track(sr, 36.0, 128.0, true));
        let s_in = engine.begin_session("pcm_quiet_intro".into(), sr, 2, 48.0);
        feed_chunks(&s_in, &quiet_intro_pcm, 16384);
        let a_quiet_intro = s_in.finish().expect("quiet intro");

        // Steady 64 BPM (half-time of 128 BPM) with a 4s phrase pause in the middle
        let mut pause_pcm = synth_beat_track(sr, 22.0, 64.0, true);
        pause_pcm.extend(vec![0.0f32; (sr as f64 * 4.0) as usize]);
        pause_pcm.extend(synth_beat_track(sr, 22.0, 64.0, true));
        let s_pause = engine.begin_session("pcm_pause_half".into(), sr, 2, 48.0);
        feed_chunks(&s_pause, &pause_pcm, 16384);
        let a_pause_half = s_pause.finish().expect("pause half");

        let plan = plan_from_analyses(a_quiet_intro, a_pause_half);
        assert!(
            matches!(plan.strategy, TransitionStrategy::BeatBlend | TransitionStrategy::PhraseMix | TransitionStrategy::BassSwap),
            "expected musical beatmatch across quiet intro + phrase pause + half/double, got {:?} ({:?})",
            plan.strategy,
            plan.failed_condition_detail
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pcm_to_planner_varying_tempo_falls_back_with_diagnostic_detail() {
        use crate::transition_planner::TransitionStrategy;
        let dir = temp_cache_dir("pcm_planner_varying");
        let engine = AudioAnalyzerEngine::new(&dir);
        let sr = 44100;

        let mut var_pcm = synth_beat_track(sr, 18.0, 92.0, true);
        var_pcm.extend(synth_beat_track(sr, 18.0, 142.0, true));
        let s_var = engine.begin_session("pcm_var".into(), sr, 2, 36.0);
        feed_chunks(&s_var, &var_pcm, 16384);
        let a_var = s_var.finish().expect("varying tempo");

        let steady_pcm = synth_beat_track(sr, 36.0, 120.0, true);
        let s_st = engine.begin_session("pcm_steady".into(), sr, 2, 36.0);
        feed_chunks(&s_st, &steady_pcm, 16384);
        let a_st = s_st.finish().expect("steady");

        let plan = plan_from_analyses(a_var, a_st);
        assert!(
            matches!(plan.strategy, TransitionStrategy::SmoothFade | TransitionStrategy::EnergyMatch),
            "expected fallback strategy, got {:?}",
            plan.strategy
        );
        assert!(plan.failed_condition_detail.is_some());
        assert!(!plan.rejected_strategies.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn schema_v4_lazy_cache_migration_loads_v3_and_v2() {
        let dir = temp_cache_dir("lazy_migration_v4");
        let v3_dir = dir.join("audio_analysis_v3");
        std::fs::create_dir_all(&v3_dir).unwrap();

        let mut hasher = sha2::Sha256::new();
        use sha2::Digest;
        hasher.update(b"track:v3_legacy");
        let hex: String = hasher.finalize().iter().map(|b| format!("{:02x}", b)).collect();

        // Simulate a v3 JSON without Phase 18D fields (vocal_density, vocal_confidence, confidence, repetition_score)
        let v3_json = serde_json::json!({
            "schema_version": 3,
            "track_id": "track:v3_legacy",
            "duration_sec": 180.0,
            "sample_rate_hz": 44100,
            "channels": 2,
            "bpm": 124.0,
            "bpm_confidence": 0.9,
            "bpm_reliability": "Reliable",
            "tempo_stability": 0.95,
            "head_tempo_stability": 0.94,
            "tail_tempo_stability": 0.94,
            "half_double_ambiguous": false,
            "beat_grid_sec": [0.5, 0.98],
            "downbeats_sec": [0.5],
            "first_downbeat_sec": 0.5,
            "beat_grid_confidence": 0.85,
            "downbeat_confidence": 0.8,
            "beat_grid_reliability": "Reliable",
            "key_name": "A minor",
            "camelot_key": "8A",
            "key_confidence": 0.8,
            "key_reliability": "Reliable",
            "integrated_lufs": -9.0,
            "loudness_range_lu": 6.0,
            "sample_peak_db": -0.5,
            "loudness_reliability": "Reliable",
            "waveform_overview": [0.5, 0.6],
            "waveform_detail": [0.5, 0.6],
            "head_peaks": [0.4],
            "tail_peaks": [0.3],
            "energy_curve": [0.4, 0.8, 0.3],
            "average_energy": 0.65,
            "head_vocal": 0.2,
            "tail_vocal": 0.15,
            "phrases": [
                { "start_sec": 0.0, "end_sec": 12.0, "energy": 0.35, "label": "intro" }
            ],
            "head_cue_sec": 0.5,
            "tail_cue_sec": 168.0,
            "cue_reliability": "Reliable",
            "limitations": []
        });
        std::fs::write(v3_dir.join(format!("{}.json", hex)), serde_json::to_vec(&v3_json).unwrap()).unwrap();

        let engine = AudioAnalyzerEngine::new(&dir);
        let loaded = engine.get_cached("track:v3_legacy").expect("v3 cache should migrate lazily");
        assert_eq!(loaded.track_id, "track:v3_legacy");
        assert_eq!(loaded.schema_version, 3);
        assert_eq!(loaded.phrases.len(), 1);
        assert_eq!(loaded.phrases[0].label, "intro");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn structure_analysis_detects_phrases_repetition_and_honest_vocal_confidence() {
        let dir = temp_cache_dir("structure_v4");
        let engine = AudioAnalyzerEngine::new(&dir);
        let sr = 44100u32;

        // Build a 48s structured track at 120 BPM:
        // 0..8s: quiet intro (low amplitude)
        // 8..16s: buildup (rising mid-high tone + beat)
        // 16..28s: high-energy drop/chorus (strong beat + 440Hz harmony)
        // 28..32s: instrumental pause (quiet ambient pad, no kick)
        // 32..42s: repeated chorus (same harmony & beat)
        // 42..48s: outro (decay)
        let mut pcm = Vec::new();
        let intro = synth_beat_track(sr, 8.0, 120.0, false).into_iter().map(|s| s * 0.25).collect::<Vec<_>>();
        pcm.extend(intro);

        let buildup_len = (sr as f64 * 8.0) as usize;
        let mut buildup = synth_beat_track(sr, 8.0, 120.0, true);
        for (i, s) in buildup.iter_mut().enumerate() {
            let progress = i as f32 / buildup_len as f32;
            let t = i as f32 / sr as f32;
            *s = *s * (0.35 + 0.55 * progress) + (2.0 * std::f32::consts::PI * 1100.0 * t).sin() * 0.22 * progress;
        }
        pcm.extend(buildup);

        let mut chorus = synth_beat_track(sr, 12.0, 120.0, true);
        for (i, s) in chorus.iter_mut().enumerate() {
            let t = i as f32 / sr as f32;
            *s = (*s * 0.9 + (2.0 * std::f32::consts::PI * 440.0 * t).sin() * 0.25).clamp(-0.98, 0.98);
        }
        pcm.extend(chorus.clone());

        let pause = vec![0.005f32; (sr as f64 * 4.0) as usize];
        pcm.extend(pause);

        pcm.extend(chorus[..(sr as f64 * 10.0) as usize].to_vec());
        let outro = synth_beat_track(sr, 6.0, 120.0, false).into_iter().map(|s| s * 0.20).collect::<Vec<_>>();
        pcm.extend(outro);

        let s = engine.begin_session("structured_v4".into(), sr, 2, 48.0);
        feed_chunks(&s, &pcm, 16384);
        let r = s.finish().expect("structured analysis");

        assert_eq!(r.schema_version, AUDIO_ANALYSIS_SCHEMA_VERSION);
        assert!(r.phrases.len() >= 4, "expected >= 4 phrases, got {}", r.phrases.len());
        assert!(
            r.phrases.iter().any(|p| p.label == "intro"),
            "expected intro phrase in {:?}",
            r.phrases.iter().map(|p| &p.label).collect::<Vec<_>>()
        );
        assert!(
            r.phrases.iter().any(|p| p.label == "outro" || p.label == "instrumental_pause"),
            "expected outro or instrumental_pause in {:?}",
            r.phrases.iter().map(|p| &p.label).collect::<Vec<_>>()
        );
        assert!(
            r.phrases.iter().any(|p| p.repetition_score > 0.45),
            "expected repeated chorus to have repetition_score > 0.45, got {:?}",
            r.phrases.iter().map(|p| p.repetition_score).collect::<Vec<_>>()
        );
        for p in &r.phrases {
            assert!(p.confidence >= 0.0 && p.confidence <= 1.0);
            assert!(p.vocal_density >= 0.0 && p.vocal_density <= 1.0);
            // Honest cap: without Neural Stems, heuristic vocal_confidence must never claim 1.0 certainty
            assert!(p.vocal_confidence <= 0.75, "vocal_confidence too high without stems: {}", p.vocal_confidence);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn schema_v5_lazy_cache_migration_loads_v4_with_reanalysis_required() {
        let dir = temp_cache_dir("lazy_migration_v5");
        let v4_dir = dir.join("audio_analysis_v4");
        std::fs::create_dir_all(&v4_dir).unwrap();

        let mut hasher = sha2::Sha256::new();
        use sha2::Digest;
        hasher.update(b"track:v4_saturated_vocal");
        let hex: String = hasher.finalize().iter().map(|b| format!("{:02x}", b)).collect();

        // Simulate pre-405acb1 v4 JSON with saturated vocal_density / head_vocal / tail_vocal == 1.0
        let v4_json = r#"{
            "schema_version": 4,
            "track_id": "track:v4_saturated_vocal",
            "duration_sec": 180.0,
            "sample_rate_hz": 44100,
            "channels": 2,
            "bpm": 124.0,
            "bpm_confidence": 0.9,
            "bpm_reliability": "Reliable",
            "tempo_stability": 0.95,
            "head_tempo_stability": 0.94,
            "tail_tempo_stability": 0.94,
            "half_double_ambiguous": false,
            "beat_grid_sec": [0.5, 0.98],
            "downbeats_sec": [0.5],
            "first_downbeat_sec": 0.5,
            "beat_grid_confidence": 0.85,
            "downbeat_confidence": 0.8,
            "beat_grid_reliability": "Reliable",
            "key_name": "A minor",
            "camelot_key": "8A",
            "key_confidence": 0.8,
            "key_reliability": "Reliable",
            "integrated_lufs": -9.0,
            "loudness_range_lu": 6.0,
            "sample_peak_db": -0.5,
            "loudness_reliability": "Reliable",
            "waveform_overview": [0.5, 0.6],
            "waveform_detail": [0.5, 0.6],
            "head_peaks": [0.4],
            "tail_peaks": [0.3],
            "energy_curve": [0.4, 0.8, 0.3],
            "average_energy": 0.65,
            "head_vocal": 1.0,
            "tail_vocal": 1.0,
            "phrases": [
                { "start_sec": 0.0, "end_sec": 12.0, "energy": 0.35, "label": "intro", "vocal_density": 1.0, "vocal_confidence": 0.6, "confidence": 0.8, "repetition_score": 0.0 }
            ],
            "head_cue_sec": 0.5,
            "tail_cue_sec": 168.0,
            "cue_reliability": "Reliable",
            "limitations": []
        }"#;
        std::fs::write(v4_dir.join(format!("{}.json", hex)), v4_json.as_bytes()).unwrap();

        let engine = AudioAnalyzerEngine::new(&dir);
        let loaded = engine
            .get_cached("track:v4_saturated_vocal")
            .expect("v4 cache should migrate lazily as fallback");
        assert_eq!(loaded.track_id, "track:v4_saturated_vocal");
        assert!(
            AUDIO_ANALYSIS_SCHEMA_VERSION >= 5 && loaded.schema_version < AUDIO_ANALYSIS_SCHEMA_VERSION,
            "pre-405acb1 v4 cache must remain usable lazily while triggering v5 re-analysis (schema={})",
            AUDIO_ANALYSIS_SCHEMA_VERSION
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
