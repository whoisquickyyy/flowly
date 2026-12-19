pub mod clock;
pub mod decoder;
pub mod dsp;
pub mod engine;
pub mod fx_hook;
pub mod output;
pub mod resample;
pub mod ring;
pub mod source;
pub mod supervisor;

pub use clock::{AudioClock, DeckClock, DeckId, EngineState};
pub use decoder::TrackMediaInfo;
pub use dsp::{
    BiquadType, DualDeckDsp, FxVolumeCurve, LegacyFxPreset, ManualSkipStyle, MasterEqChain,
    MasterEqSettings, MasterLimiter, StereoBiquad,
};
pub use engine::{
    DeckSnapshot, NativeAudioEngine, PlaybackSnapshot, DEFAULT_RING_CAPACITY_FRAMES,
};
pub use fx_hook::{NoopTransitionFxStage, TransitionFxStage};
pub use resample::AudioResampler;
pub use source::{AudioSourceKind, ProgressiveReadinessHandle, StreamReadiness, StreamingMediaSource};
pub use supervisor::{AudioDeviceInfo, DeviceSupervisor};

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("Audio device error: {0}")]
    Device(String),
    #[error("Audio output error: {0}")]
    Output(String),
    #[error("Audio decode error: {0}")]
    Decode(String),
    #[error("I/O error: {0}")]
    Io(String),
    #[error("No active playback session")]
    NotPlaying,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ring::{create_pcm_ring, drain_consumer, pop_interleaved_or_silence, push_interleaved};
    use std::path::PathBuf;

    fn write_test_wav(path: &PathBuf, sample_rate: u32, secs: f32) {
        let frames = (sample_rate as f32 * secs) as usize;
        let data_bytes = (frames * 2 * 2) as u32;
        let mut buf = Vec::with_capacity(44 + data_bytes as usize);
        buf.extend_from_slice(b"RIFF");
        buf.extend_from_slice(&(36 + data_bytes).to_le_bytes());
        buf.extend_from_slice(b"WAVEfmt ");
        buf.extend_from_slice(&16u32.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes()); // PCM
        buf.extend_from_slice(&2u16.to_le_bytes()); // stereo
        buf.extend_from_slice(&sample_rate.to_le_bytes());
        buf.extend_from_slice(&(sample_rate * 4).to_le_bytes());
        buf.extend_from_slice(&4u16.to_le_bytes());
        buf.extend_from_slice(&16u16.to_le_bytes());
        buf.extend_from_slice(b"data");
        buf.extend_from_slice(&data_bytes.to_le_bytes());
        for i in 0..frames {
            let s = ((i as f32 * 440.0 * 2.0 * std::f32::consts::PI / sample_rate as f32).sin()
                * 12000.0) as i16;
            buf.extend_from_slice(&s.to_le_bytes());
            buf.extend_from_slice(&s.to_le_bytes());
        }
        std::fs::write(path, buf).unwrap();
    }

    #[test]
    fn spsc_ring_handles_push_pop_underrun_and_drain() {
        let (mut prod, mut cons) = create_pcm_ring(1024, 2);
        let input = [0.25f32, -0.25, 0.5, -0.5];
        assert_eq!(push_interleaved(&mut prod, &input), 4);

        let mut out = [0.0f32; 6];
        let (read, underrun) = pop_interleaved_or_silence(&mut cons, &mut out);
        assert_eq!(read, 4);
        assert!(underrun);
        assert_eq!(&out[..4], &input);
        assert_eq!(&out[4..], &[0.0, 0.0]);

        assert_eq!(push_interleaved(&mut prod, &input), 4);
        drain_consumer(&mut cons);
        let (read2, underrun2) = pop_interleaved_or_silence(&mut cons, &mut out);
        assert_eq!(read2, 0);
        assert!(underrun2);
    }

    #[test]
    fn audio_clock_tracks_independent_decks_and_timing_error() {
        let clock = AudioClock::new(48_000);
        clock.deck(DeckId::A).set_state(EngineState::Playing);
        clock.deck(DeckId::A).record_frames_consumed(24_000);
        clock.deck(DeckId::B).set_state(EngineState::Ready);
        clock.deck(DeckId::B).reset_position(48_000 * 3);

        assert!((clock.deck_position_sec(DeckId::A) - 0.5).abs() < 1e-6);
        assert!((clock.deck_position_sec(DeckId::B) - 3.0).abs() < 1e-6);

        clock.record_transition_timing(96_000, 96_000);
        assert_eq!(clock.transition_timing_error_ms(), 0.0);
    }

    #[test]
    fn rubato_resampler_converts_44100_to_48000_and_bypasses_unity() {
        let bypass = AudioResampler::new(48_000, 48_000);
        assert!(bypass.is_bypass());

        let mut resampler = AudioResampler::new(44_100, 48_000);
        assert!(!resampler.is_bypass());
        let mut input = Vec::with_capacity(2048 * 2);
        for i in 0..2048 {
            let v = (i as f32 * 0.05).sin();
            input.push(v);
            input.push(v);
        }
        let mut output = Vec::new();
        resampler.process(&input, &mut output);
        assert!(output.len() > input.len());
    }

    #[test]
    fn decoder_streams_and_seeks_without_losing_generation_guard() {
        let tmp = std::env::temp_dir().join("flowly_audio_pc752_test.wav");
        write_test_wav(&tmp, 44_100, 1.5);

        let (prod, mut cons) = create_pcm_ring(48_000 * 2, 2);
        let clock = AudioClock::new(48_000);
        let (info, mut dec) = crate::decoder::spawn_source_decoder(
            DeckId::A,
            AudioSourceKind::LocalFile(tmp.clone()),
            48_000,
            prod,
            clock.clone(),
            true,
        )
        .unwrap();
        assert_eq!(info.sample_rate, 44_100);
        assert_eq!(info.channels, 2);
        assert!((info.duration_sec - 1.5).abs() < 0.05);

        std::thread::sleep(std::time::Duration::from_millis(80));
        let mut out = [0.0f32; 512];
        let (read, _) = pop_interleaved_or_silence(&mut cons, &mut out);
        assert!(read > 0);

        dec.request_seek(0.75, true);
        std::thread::sleep(std::time::Duration::from_millis(80));
        assert!(clock.deck(DeckId::A).generation() >= 2);
        assert_eq!(clock.deck(DeckId::A).state(), EngineState::Playing);

        let reclaimed = dec.stop();
        assert!(reclaimed.is_some());
        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn dsp_biquad_eq_limiter_and_fx_curves_are_finite_and_unity_bypass() {
        // 1. Unity bypass on MasterEqChain
        let mut eq = MasterEqChain::new(48_000);
        assert!(eq.is_unity_bypass());
        let mut buf = [0.25f32, -0.25, 0.5, -0.5];
        let orig = buf;
        eq.process_interleaved(&mut buf);
        assert_eq!(buf, orig);

        // Enabled flat -> still unity bypass
        eq.apply_settings(&MasterEqSettings {
            enabled: true,
            preamp_db: 0.0,
            bands_db: [0.0; 10],
            bass_boost_db: 0.0,
        });
        assert!(eq.is_unity_bypass());

        // 2. MasterLimiter protects against clipping and NaN
        let mut lim = MasterLimiter::new(48_000);
        let mut hot = [2.5f32, -3.0, f32::NAN, f32::INFINITY, 0.4, -0.4];
        lim.process_interleaved(&mut hot);
        for &s in &hot {
            assert!(s.is_finite());
            assert!(s.abs() <= 1.0);
        }

        // 3. All Legacy FX presets and ManualSkip styles produce finite, bounded audio
        let mut dsp = DualDeckDsp::new(48_000);
        for preset in [
            LegacyFxPreset::Fade,
            LegacyFxPreset::Rise,
            LegacyFxPreset::Muffle,
            LegacyFxPreset::BassSwap,
            LegacyFxPreset::BassCut,
        ] {
            let (in_lane, out_lane) = dsp::build_filter_lanes(preset);
            for step in 0..=10 {
                let t = step as f64 / 10.0;
                let fin = in_lane.evaluate_freq(t);
                let fout = out_lane.evaluate_freq(t);
                assert!(fin.is_finite() && fin >= 10.0);
                assert!(fout.is_finite() && fout >= 10.0);
                let (gi, go) = dsp::sample_volume_curve(FxVolumeCurve::EqualPower, t);
                assert!(gi.is_finite() && go.is_finite());
            }
        }

        dsp.trigger_manual_skip_fx(ManualSkipStyle::TapeWhoosh);
        dsp.trigger_manual_skip_fx(ManualSkipStyle::EchoTail);
        let mut mix = [0.2f32; 256];
        dsp.process_master_bus(&mut mix);
        for &s in &mix {
            assert!(s.is_finite() && s.abs() <= 1.0);
        }
        dsp.reset_all();
    }

    #[test]
    fn resampler_44100_to_48000_and_active_eq_have_no_glitches() {
        let mut resampler = AudioResampler::new(44_100, 48_000);
        let total_in_frames = 4096;
        let mut input = Vec::with_capacity(total_in_frames * 2);
        for i in 0..total_in_frames {
            let s = (2.0 * std::f32::consts::PI * 440.0 * i as f32 / 44_100.0).sin() * 0.5;
            input.push(s);
            input.push(s);
        }
        let mut out = Vec::new();
        resampler.process(&input, &mut out);
        assert!(out.len() > 2000);
        for &s in &out {
            assert!(s.is_finite());
            assert!(s.abs() <= 0.65, "unexpected resampler overshoot: {s}");
        }

        let mut eq = MasterEqChain::new(48_000);
        eq.apply_settings(&MasterEqSettings {
            enabled: true,
            preamp_db: -3.0,
            bands_db: [4.0, 2.0, 0.0, -1.0, 0.0, 1.0, 2.0, 3.0, 2.0, 1.0],
            bass_boost_db: 6.0,
        });
        assert!(!eq.is_unity_bypass());
        eq.process_interleaved(&mut out);
        let mut lim = MasterLimiter::new(48_000);
        lim.process_interleaved(&mut out);
        for &s in &out {
            assert!(s.is_finite());
            assert!(s.abs() <= 1.0);
        }
    }
}
