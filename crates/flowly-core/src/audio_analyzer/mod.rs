pub mod cache;
pub mod dsp;
pub mod models;

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use cache::AnalysisCache;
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
}
