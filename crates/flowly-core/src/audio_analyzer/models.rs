use serde::{Deserialize, Serialize};

pub const AUDIO_ANALYSIS_SCHEMA_VERSION: u32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
pub enum AnalysisReliability {
    Reliable,
    LowConfidence,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
pub struct TrackPhraseSegment {
    pub start_sec: f64,
    pub end_sec: f64,
    pub energy: f32,
    pub label: String,
    #[serde(default)]
    pub vocal_density: f32,
    #[serde(default)]
    pub vocal_confidence: f32,
    #[serde(default)]
    pub confidence: f32,
    #[serde(default)]
    pub repetition_score: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
pub struct AudioAnalysisV2 {
    pub schema_version: u32,
    pub track_id: String,
    pub duration_sec: f64,
    pub sample_rate_hz: u32,
    pub channels: u16,

    // BPM & tempo
    pub bpm: Option<f64>,
    pub bpm_confidence: f64,
    pub bpm_reliability: AnalysisReliability,
    pub tempo_stability: f64,
    #[serde(default)]
    pub head_tempo_stability: f64,
    #[serde(default)]
    pub tail_tempo_stability: f64,
    pub half_double_ambiguous: bool,

    // Beat grid & downbeats
    pub beat_grid_sec: Vec<f64>,
    pub downbeats_sec: Vec<f64>,
    pub first_downbeat_sec: Option<f64>,
    pub beat_grid_confidence: f64,
    #[serde(default)]
    pub downbeat_confidence: f64,
    pub beat_grid_reliability: AnalysisReliability,

    // Harmonic key
    pub key_name: Option<String>,
    pub camelot_key: Option<String>,
    pub key_confidence: f64,
    pub key_reliability: AnalysisReliability,

    // Loudness (ITU-R BS.1770 / EBU R128)
    pub integrated_lufs: Option<f64>,
    pub loudness_range_lu: Option<f64>,
    #[serde(alias = "true_peak_db")]
    pub sample_peak_db: Option<f64>,
    pub loudness_reliability: AnalysisReliability,

    // Multi-LOD waveform
    pub waveform_overview: Vec<f32>,
    pub waveform_detail: Vec<f32>,
    pub head_peaks: Vec<f32>,
    pub tail_peaks: Vec<f32>,

    // Energy, vocal & structure
    pub energy_curve: Vec<f32>,
    pub average_energy: f64,
    pub head_vocal: f64,
    pub tail_vocal: f64,
    pub phrases: Vec<TrackPhraseSegment>,

    // Cue points
    pub head_cue_sec: f64,
    pub tail_cue_sec: f64,
    pub cue_reliability: AnalysisReliability,

    // Explicit limitations / diagnostics
    pub limitations: Vec<String>,
}
