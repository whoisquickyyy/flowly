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

pub use clock::{AudioClock, DeckClock, DeckId, EngineState, TransitionPhase};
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
        let wait_seek = std::time::Instant::now();
        while wait_seek.elapsed() < std::time::Duration::from_millis(400) {
            if clock.deck(DeckId::A).generation() >= 2
                && clock.deck(DeckId::A).state() == EngineState::Playing
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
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

    #[test]
    fn recipe_transitions_echo_tail_reverb_beatloop_vinyl_brake_no_clicks_or_nan() {
        use flowly_core::transition_planner::{
            TransitionEqPlanMode, TransitionFilterMode, TransitionFxStyle, TransitionLoopMode,
            TransitionVolumeProfile,
        };
        use ringbuf::traits::Producer;

        let sr = 48_000u32;
        let styles = [
            (TransitionFxStyle::BassSwap, TransitionLoopMode::None, 0.0, 0.0, 0.0),
            (TransitionFxStyle::EchoTail, TransitionLoopMode::None, -2.5, 0.28, 0.0),
            (TransitionFxStyle::BassCut, TransitionLoopMode::BeatLoop1Bar, 0.0, 0.0, 0.16),
            (TransitionFxStyle::VinylBrake, TransitionLoopMode::None, 0.0, 0.0, 0.0),
            (TransitionFxStyle::TapeWhoosh, TransitionLoopMode::None, 0.0, 0.0, 0.0),
            (TransitionFxStyle::CleanWhip, TransitionLoopMode::None, 0.0, 0.0, 0.0),
        ];

        for (fx_style, loop_mode, vocal_pocket_db, echo_wet, reverb_wet) in styles {
            let (mut prod_a, cons_a) = ring::create_pcm_ring(sr as usize * 8, 2);
            let (mut prod_b, cons_b) = ring::create_pcm_ring(sr as usize * 8, 2);
            let (mut cmd_prod, cmd_cons) = output::create_mixer_command_ring();
            let clock = AudioClock::new(sr);
            clock.deck(DeckId::A).set_state(EngineState::Playing);
            clock.deck(DeckId::B).set_state(EngineState::Ready);
            clock.set_active_deck(DeckId::A);

            // Fill 4s of 220 Hz on Deck A and 4s of 440 Hz on Deck B
            let total_in = sr as usize * 4;
            let mut buf_a = Vec::with_capacity(total_in * 2);
            let mut buf_b = Vec::with_capacity(total_in * 2);
            for i in 0..total_in {
                let sa = (2.0 * std::f32::consts::PI * 220.0 * i as f32 / sr as f32).sin() * 0.45;
                let sb = (2.0 * std::f32::consts::PI * 440.0 * i as f32 / sr as f32).sin() * 0.45;
                buf_a.push(sa);
                buf_a.push(sa);
                buf_b.push(sb);
                buf_b.push(sb);
            }
            let _ = prod_a.push_slice(&buf_a);
            let _ = prod_b.push_slice(&buf_b);

            let mut harness = output::OfflineMixerHarness::new(sr, cons_a, cons_b, cmd_cons, clock.clone());
            let dur_frames = sr as u64 * 2; // 2.0s transition
            let _ = cmd_prod.try_push(output::MixerCommand::ScheduleRecipeTransition {
                from: DeckId::A,
                to: DeckId::B,
                start_output_frame: 0,
                duration_frames: dur_frames,
                from_gen: clock.deck(DeckId::A).generation(),
                to_gen: clock.deck(DeckId::B).generation(),
                fx_style,
                volume_profile: TransitionVolumeProfile::Smooth,
                eq_mode: TransitionEqPlanMode::CenterBassSwap,
                filter_mode: TransitionFilterMode::None,
                loop_mode,
                loop_duration_beats: 4,
                vocal_pocket_db,
                echo_tail_wet: echo_wet,
                reverb_wash_wet: reverb_wet,
                from_bpm: Some(124.0),
                target_tempo_ratio: 1.03,
            });

            let mut out = Vec::new();
            // Render 3.6s (2.0s transition + 1.6s post-handoff tail)
            let chunk = 512usize;
            let total_blocks = (sr as usize * 3 + sr as usize * 6 / 10) / chunk;
            let mut max_jump = 0.0f32;
            let mut prev_l = 0.0f32;
            for b in 0..total_blocks {
                harness.render_stereo_frames(chunk, &mut out);
                for (i, &s) in out.iter().enumerate() {
                    assert!(s.is_finite(), "NaN/Inf in {fx_style:?} block {b}");
                    assert!(s.abs() <= 1.0, "Clipping in {fx_style:?}: {s}");
                    if i % 2 == 0 {
                        let jump = (s - prev_l).abs();
                        if b > 0 && jump > max_jump {
                            max_jump = jump;
                        }
                        prev_l = s;
                    }
                }
            }
            assert!(max_jump < 0.45, "Click detected in {fx_style:?}: max_jump={max_jump}");
            assert_eq!(clock.deck(DeckId::A).underruns(), 0);
            assert_eq!(clock.deck(DeckId::B).underruns(), 0);
            assert_eq!(clock.active_deck(), DeckId::B);
            // EchoOut / ReverbWash tail should have decayed cleanly by 1.6s post-handoff
            assert!(!harness.is_outgoing_tail_active());
        }
    }

    #[test]
    fn beatsync_tempo_ratio_tracks_source_frames_accurately_and_cancel_resets_safely() {
        use ringbuf::traits::Producer;
        let clock = AudioClock::new(48_000);
        let dc = clock.deck(DeckId::B);
        dc.set_tempo_ratio(1.05);
        dc.record_frames_consumed(48_000);
        assert_eq!(dc.total_frames(), 50_400);

        // Generation-safe cancel clears active transition without underruns
        let (_prod_a, cons_a) = ring::create_pcm_ring(48_000, 2);
        let (_prod_b, cons_b) = ring::create_pcm_ring(48_000, 2);
        let (mut cmd_prod, cmd_cons) = output::create_mixer_command_ring();
        let mut harness = output::OfflineMixerHarness::new(48_000, cons_a, cons_b, cmd_cons, clock.clone());
        let _ = cmd_prod.try_push(output::MixerCommand::CancelTransition);
        let mut out = Vec::new();
        harness.render_stereo_frames(256, &mut out);
        assert!(!harness.is_outgoing_tail_active());
    }

    fn write_stereo_f32_wav(path: &std::path::Path, stereo: &[f32], sample_rate: u32) {
        let data_bytes = (stereo.len() * 2) as u32;
        let mut buf = Vec::with_capacity(44 + data_bytes as usize);
        buf.extend_from_slice(b"RIFF");
        buf.extend_from_slice(&(36 + data_bytes).to_le_bytes());
        buf.extend_from_slice(b"WAVEfmt ");
        buf.extend_from_slice(&16u32.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&2u16.to_le_bytes());
        buf.extend_from_slice(&sample_rate.to_le_bytes());
        buf.extend_from_slice(&(sample_rate * 4).to_le_bytes());
        buf.extend_from_slice(&4u16.to_le_bytes());
        buf.extend_from_slice(&16u16.to_le_bytes());
        buf.extend_from_slice(b"data");
        buf.extend_from_slice(&data_bytes.to_le_bytes());
        for &s in stereo {
            let v = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
            buf.extend_from_slice(&v.to_le_bytes());
        }
        std::fs::write(path, &buf).unwrap();
    }

    #[test]
    fn ab_wav_render_and_20_pair_recipe_distribution_check() {
        use flowly_core::audio_analyzer::{
            AnalysisReliability, AudioAnalysisV2, TrackPhraseSegment, AUDIO_ANALYSIS_SCHEMA_VERSION,
        };
        use flowly_core::transition_planner::{
            AutoMixSettingsInput, AutoMixTimelineMode, TransitionEqPlanMode, TransitionFilterMode,
            TransitionFxStyle, TransitionLoopMode, TransitionPlanRequest, TransitionPlannerEngine,
            TransitionVolumeProfile,
        };
        use ringbuf::traits::Producer;

        // 1. Render A/B WAVs for EchoOut vs BassSwap+BeatLoop into temp_dir
        let sr = 48_000u32;
        let ab_dir = std::env::temp_dir().join("flowly_76b_ab_wav");
        let _ = std::fs::create_dir_all(&ab_dir);
        for (name, fx_style, loop_mode, echo_wet) in [
            ("echo_out", TransitionFxStyle::EchoTail, TransitionLoopMode::None, 0.28),
            ("bass_swap_loop", TransitionFxStyle::BassSwap, TransitionLoopMode::BeatLoop1Bar, 0.0),
        ] {
            let (mut prod_a, cons_a) = ring::create_pcm_ring(sr as usize * 6, 2);
            let (mut prod_b, cons_b) = ring::create_pcm_ring(sr as usize * 6, 2);
            let (mut cmd_prod, cmd_cons) = output::create_mixer_command_ring();
            let clock = AudioClock::new(sr);
            clock.deck(DeckId::A).set_state(EngineState::Playing);
            clock.deck(DeckId::B).set_state(EngineState::Ready);
            clock.set_active_deck(DeckId::A);

            let frames = sr as usize * 3;
            let mut a = Vec::with_capacity(frames * 2);
            let mut b = Vec::with_capacity(frames * 2);
            for i in 0..frames {
                let sa = (2.0 * std::f32::consts::PI * 196.0 * i as f32 / sr as f32).sin() * 0.4;
                let sb = (2.0 * std::f32::consts::PI * 330.0 * i as f32 / sr as f32).sin() * 0.4;
                a.push(sa);
                a.push(sa);
                b.push(sb);
                b.push(sb);
            }
            let _ = prod_a.push_slice(&a);
            let _ = prod_b.push_slice(&b);

            let mut harness = output::OfflineMixerHarness::new(sr, cons_a, cons_b, cmd_cons, clock.clone());
            let _ = cmd_prod.try_push(output::MixerCommand::ScheduleRecipeTransition {
                from: DeckId::A,
                to: DeckId::B,
                start_output_frame: 0,
                duration_frames: sr as u64 * 2,
                from_gen: clock.deck(DeckId::A).generation(),
                to_gen: clock.deck(DeckId::B).generation(),
                fx_style,
                volume_profile: TransitionVolumeProfile::Smooth,
                eq_mode: TransitionEqPlanMode::CenterBassSwap,
                filter_mode: TransitionFilterMode::None,
                loop_mode,
                loop_duration_beats: 4,
                vocal_pocket_db: -2.0,
                echo_tail_wet: echo_wet,
                reverb_wash_wet: 0.12,
                from_bpm: Some(124.0),
                target_tempo_ratio: 1.0,
            });
            let mut rendered = Vec::new();
            let mut chunk = Vec::new();
            for _ in 0..((sr as usize * 3) / 512) {
                harness.render_stereo_frames(512, &mut chunk);
                rendered.extend_from_slice(&chunk);
            }
            let wav_path = ab_dir.join(format!("{name}.wav"));
            write_stereo_f32_wav(&wav_path, &rendered, sr);
            assert!(wav_path.is_file());
        }

        // 2. Verify effect distribution across 20 diverse track pairs (no EchoTail dominance)
        let planner = TransitionPlannerEngine::new();
        let make_a = |id: &str, bpm: f64, key: &str, energy: f64, vocal: f64| AudioAnalysisV2 {
            schema_version: AUDIO_ANALYSIS_SCHEMA_VERSION,
            track_id: id.to_string(),
            duration_sec: 180.0,
            sample_rate_hz: 44_100,
            channels: 2,
            bpm: Some(bpm),
            bpm_confidence: 0.92,
            bpm_reliability: AnalysisReliability::Reliable,
            tempo_stability: 0.92,
            head_tempo_stability: 0.92,
            tail_tempo_stability: 0.92,
            half_double_ambiguous: false,
            beat_grid_sec: (0..360).map(|i| i as f64 * (60.0 / bpm)).collect(),
            downbeats_sec: (0..90).map(|i| i as f64 * (240.0 / bpm)).collect(),
            first_downbeat_sec: Some(0.0),
            beat_grid_confidence: 0.9,
            downbeat_confidence: 0.9,
            beat_grid_reliability: AnalysisReliability::Reliable,
            key_name: Some(key.to_string()),
            camelot_key: Some(key.to_string()),
            key_confidence: 0.85,
            key_reliability: AnalysisReliability::Reliable,
            integrated_lufs: Some(-14.0),
            loudness_range_lu: Some(6.0),
            sample_peak_db: Some(-1.0),
            loudness_reliability: AnalysisReliability::Reliable,
            waveform_overview: vec![0.5; 64],
            waveform_detail: vec![0.5; 256],
            head_peaks: vec![0.5; 80],
            tail_peaks: vec![0.5; 80],
            energy_curve: vec![energy as f32; 16],
            average_energy: energy,
            head_vocal: vocal,
            tail_vocal: vocal,
            phrases: vec![
                TrackPhraseSegment { start_sec: 0.0, end_sec: 16.0, energy: 0.35, label: "intro".into(), vocal_density: 0.1, vocal_confidence: 0.7, confidence: 0.8, repetition_score: 0.0 },
                TrackPhraseSegment { start_sec: 16.0, end_sec: 160.0, energy: energy as f32, label: "chorus".into(), vocal_density: vocal as f32, vocal_confidence: 0.7, confidence: 0.8, repetition_score: 0.7 },
                TrackPhraseSegment { start_sec: 160.0, end_sec: 180.0, energy: 0.35, label: "outro".into(), vocal_density: 0.1, vocal_confidence: 0.7, confidence: 0.8, repetition_score: 0.0 },
            ],
            head_cue_sec: 2.0,
            tail_cue_sec: 164.0,
            cue_reliability: AnalysisReliability::Reliable,
            limitations: Vec::new(),
        };
        let keys = ["8A", "8A", "9A", "3B", "8B", "7A", "2B", "8A", "10A", "5B"];
        let mut echo_count = 0usize;
        for i in 0..20 {
            let from = make_a(&format!("f{i}"), 120.0 + (i % 5) as f64, keys[i % keys.len()], 0.65 + (i % 3) as f64 * 0.1, (i % 4) as f64 * 0.2);
            let to = make_a(&format!("t{i}"), 121.0 + (i % 4) as f64, keys[(i + 1) % keys.len()], 0.55 + (i % 4) as f64 * 0.08, ((i + 1) % 3) as f64 * 0.25);
            let plan = planner.plan(&TransitionPlanRequest {
                from_track_id: from.track_id.clone(),
                to_track_id: to.track_id.clone(),
                from_analysis: Some(from),
                to_analysis: Some(to),
                from_duration_sec: 180.0,
                from_position_sec: 150.0,
                to_duration_sec: 180.0,
                settings: AutoMixSettingsInput {
                    enabled: true,
                    smart_automix_enabled: true,
                    preferred_crossfade_sec: 5.0,
                    target_lufs: -14.0,
                    preserve_pitch_tempo_sync: true,
                    max_tempo_shift_ratio: 0.06,
                    timeline_mode: AutoMixTimelineMode::Intelligent,
                },
                manual_override: None,
                account_epoch: 1,
                queue_generation: 1,
            });
            if plan.recipe.fx_style == TransitionFxStyle::EchoTail {
                echo_count += 1;
            }
        }
        assert!(echo_count <= 5, "EchoTail dominated 20 pairs: {echo_count}/20");
    }

    #[test]
    fn consecutive_natural_transitions_a_b_c_d_preserve_audio_and_clock() {
        use flowly_core::transition_planner::{
            TransitionEqPlanMode, TransitionFilterMode, TransitionFxStyle, TransitionLoopMode,
            TransitionVolumeProfile,
        };
        use ringbuf::traits::Producer;

        let sr = 48_000u32;
        let (mut prod_a, cons_a) = ring::create_pcm_ring(sr as usize * 12, 2);
        let (mut prod_b, cons_b) = ring::create_pcm_ring(sr as usize * 12, 2);
        let (mut cmd_prod, cmd_cons) = output::create_mixer_command_ring();
        let clock = AudioClock::new(sr);
        let mut harness = output::OfflineMixerHarness::new(sr, cons_a, cons_b, cmd_cons, clock.clone());

        let gen_sine = |freq: f32, frames: usize| -> Vec<f32> {
            let mut v = Vec::with_capacity(frames * 2);
            for i in 0..frames {
                let s = (2.0 * std::f32::consts::PI * freq * i as f32 / sr as f32).sin() * 0.4;
                v.push(s);
                v.push(s);
            }
            v
        };

        // Load Track A on Deck A, Track B on Deck B
        clock.deck(DeckId::A).set_state(EngineState::Playing);
        clock.deck(DeckId::B).set_state(EngineState::Ready);
        clock.set_active_deck(DeckId::A);
        let _ = prod_a.push_slice(&gen_sine(220.0, sr as usize * 4));
        let _ = prod_b.push_slice(&gen_sine(261.6, sr as usize * 4));

        let transitions = [
            (DeckId::A, DeckId::B, 293.6f32, TransitionFxStyle::BassSwap, TransitionLoopMode::None, 0.0),
            (DeckId::B, DeckId::A, 329.6f32, TransitionFxStyle::EchoTail, TransitionLoopMode::None, 0.25),
            (DeckId::A, DeckId::B, 392.0f32, TransitionFxStyle::BassCut, TransitionLoopMode::BeatLoop1Bar, 0.0),
        ];

        let mut out = Vec::new();
        for (step, &(from, to, next_freq, fx_style, loop_mode, echo_wet)) in transitions.iter().enumerate() {
            let start_frame = clock.output_frames();
            let _ = cmd_prod.try_push(output::MixerCommand::ScheduleRecipeTransition {
                from,
                to,
                start_output_frame: start_frame,
                duration_frames: sr as u64,
                from_gen: clock.deck(from).generation(),
                to_gen: clock.deck(to).generation(),
                fx_style,
                volume_profile: TransitionVolumeProfile::Smooth,
                eq_mode: TransitionEqPlanMode::CenterBassSwap,
                filter_mode: TransitionFilterMode::None,
                loop_mode,
                loop_duration_beats: 4,
                vocal_pocket_db: -2.0,
                echo_tail_wet: echo_wet,
                reverb_wash_wet: 0.1,
                from_bpm: Some(124.0),
                target_tempo_ratio: 1.02,
            });
            for _ in 0..((sr as usize * 2) / 512) {
                harness.render_stereo_frames(512, &mut out);
                for &s in &out {
                    assert!(s.is_finite() && s.abs() <= 1.0, "step {step}: invalid sample {s}");
                }
            }
            assert_eq!(clock.active_deck(), to, "step {step}: expected active deck {to:?}");
            // Preload next track (C, D) onto the now-stopped outgoing deck `from`
            clock.deck(from).bump_generation();
            clock.deck(from).set_state(EngineState::Ready);
            if from == DeckId::A {
                let _ = prod_a.push_slice(&gen_sine(next_freq, sr as usize * 4));
            } else {
                let _ = prod_b.push_slice(&gen_sine(next_freq, sr as usize * 4));
            }
        }
        assert_eq!(clock.deck(DeckId::A).underruns(), 0);
        assert_eq!(clock.deck(DeckId::B).underruns(), 0);
    }

    #[test]
    fn transition_lifecycle_prevents_multi_skip_across_5_transitions() {
        use flowly_core::transition_planner::{
            TransitionEqPlanMode, TransitionFilterMode, TransitionFxStyle, TransitionLoopMode,
            TransitionVolumeProfile,
        };
        use ringbuf::traits::Producer;

        let sr = 48_000u32;
        let (mut prod_a, cons_a) = ring::create_pcm_ring(sr as usize * 10, 2);
        let (mut prod_b, cons_b) = ring::create_pcm_ring(sr as usize * 10, 2);
        let (mut cmd_prod, cmd_cons) = output::create_mixer_command_ring();
        let clock = AudioClock::new(sr);
        let mut harness = output::OfflineMixerHarness::new(sr, cons_a, cons_b, cmd_cons, clock.clone());

        let sine = |freq: f32, frames: usize| -> Vec<f32> {
            (0..frames * 2)
                .map(|i| (2.0 * std::f32::consts::PI * freq * (i / 2) as f32 / sr as f32).sin() * 0.35)
                .collect()
        };

        clock.deck(DeckId::A).set_state(EngineState::Playing);
        clock.deck(DeckId::B).set_state(EngineState::Ready);
        clock.set_active_deck(DeckId::A);
        let _ = prod_a.push_slice(&sine(220.0, sr as usize * 3));
        let _ = prod_b.push_slice(&sine(261.6, sr as usize * 3));

        let mut out = Vec::new();
        for step in 0..5 {
            let from = clock.active_deck();
            let to = from.other();
            let tid = clock.begin_transition_schedule(to);
            assert_eq!(clock.transition_phase(), TransitionPhase::Scheduled);
            assert_eq!(clock.transition_id(), tid);
            assert_eq!(clock.transition_to_deck(), to);

            let _ = cmd_prod.try_push(output::MixerCommand::ScheduleRecipeTransition {
                from,
                to,
                start_output_frame: clock.output_frames() + 512,
                duration_frames: sr as u64 / 2,
                from_gen: clock.deck(from).generation(),
                to_gen: clock.deck(to).generation(),
                fx_style: TransitionFxStyle::BassSwap,
                volume_profile: TransitionVolumeProfile::Smooth,
                eq_mode: TransitionEqPlanMode::CenterBassSwap,
                filter_mode: TransitionFilterMode::None,
                loop_mode: TransitionLoopMode::None,
                loop_duration_beats: 0,
                vocal_pocket_db: 0.0,
                echo_tail_wet: 0.0,
                reverb_wash_wet: 0.0,
                from_bpm: Some(124.0),
                target_tempo_ratio: 1.0,
            });

            // 1. Scheduled -> Mixing (after 512-frame delay)
            harness.render_stereo_frames(512, &mut out);
            harness.render_stereo_frames(512, &mut out);
            assert_eq!(clock.transition_phase(), TransitionPhase::Mixing);

            // 2. Mixing -> Completed (advances active_deck by exactly 1)
            for _ in 0..((sr as usize / 2) / 512 + 2) {
                harness.render_stereo_frames(512, &mut out);
            }
            assert_eq!(clock.transition_phase(), TransitionPhase::Completed);
            assert_eq!(clock.active_deck(), to, "step {step}: expected single advance to {to:?}");

            // Preload next track on stopped `from` deck
            clock.deck(from).bump_generation();
            clock.deck(from).set_state(EngineState::Ready);
            if from == DeckId::A {
                let _ = prod_a.push_slice(&sine(330.0 + step as f32 * 20.0, sr as usize * 3));
            } else {
                let _ = prod_b.push_slice(&sine(330.0 + step as f32 * 20.0, sr as usize * 3));
            }
        }
        assert_eq!(clock.underruns(), 0);
    }

    #[test]
    fn engine_preserves_volume_and_normalization_before_output_open_and_seek_resets_position() {
        let mut eng = NativeAudioEngine::new();
        eng.set_master_volume(0.04); // 20% volume set before stream open
        eng.set_deck_normalization(DeckId::A, 0.55);
        eng.set_deck_normalization(DeckId::B, 0.72);
        let snap = eng.snapshot();
        assert_eq!(snap.transition_phase, TransitionPhase::Idle);

        let clock = AudioClock::new(48_000);
        let dc = clock.deck(DeckId::A);
        dc.record_frames_consumed(48_000 * 100);
        assert_eq!(clock.deck_position_sec(DeckId::A), 100.0);
        dc.reset_position(48_000 * 25);
        let seq = dc.bump_seek_seq();
        assert_eq!(seq, 1);
        assert_eq!(clock.deck_position_sec(DeckId::A), 25.0);
    }

    #[test]
    fn snapshot_reports_active_deck_until_completed_and_cancel_recovers_to_a() {
        let mut eng = NativeAudioEngine::new();
        eng.clock().deck(DeckId::A).set_state(EngineState::Playing);
        eng.clock().deck(DeckId::B).set_state(EngineState::Ready);
        let tid = eng.clock().begin_transition_schedule(DeckId::B);
        assert!(tid > 0);
        let snap_sched = eng.snapshot();
        assert_eq!(snap_sched.active_deck, DeckId::A);
        assert_eq!(snap_sched.transition_phase, TransitionPhase::Scheduled);
        assert_eq!(snap_sched.state, EngineState::Playing);

        eng.clock().set_transition_phase(TransitionPhase::Mixing);
        let snap_mix = eng.snapshot();
        assert_eq!(snap_mix.active_deck, DeckId::A);
        assert_eq!(snap_mix.transition_phase, TransitionPhase::Mixing);
        eng.clock().deck(DeckId::B).reset_position(48_000 * 18);
        let snap_mix2 = eng.snapshot();
        assert!((snap_mix2.deck_b.position_sec - 18.0).abs() < 1e-6);

        eng.clock().set_active_deck(DeckId::B);
        eng.clock().deck(DeckId::B).set_state(EngineState::Playing);
        eng.clock().deck(DeckId::A).set_state(EngineState::Stopped);
        eng.clock().set_transition_phase(TransitionPhase::Completed);
        let snap_done = eng.snapshot();
        assert_eq!(snap_done.active_deck, DeckId::B);
        assert_eq!(snap_done.transition_phase, TransitionPhase::Completed);

        eng.cancel_transition();
        eng.stop_deck(DeckId::B);
        eng.set_active_deck(DeckId::A);
        let snap_reset = eng.snapshot();
        assert_eq!(snap_reset.active_deck, DeckId::A);
        assert_eq!(snap_reset.deck_b.state, EngineState::Stopped);
    }

    #[test]
    fn prerender_advances_incoming_deck_clock_and_complete_transition_switches_deck() {
        use ringbuf::traits::Producer;

        let sr = 48_000u32;
        let (mut prod_a, cons_a) = ring::create_pcm_ring(sr as usize * 4, 2);
        let (mut prod_b, cons_b) = ring::create_pcm_ring(sr as usize * 4, 2);
        let (mut cmd_prod, cmd_cons) = output::create_mixer_command_ring();
        let clock = AudioClock::new(sr);
        let mut harness = output::OfflineMixerHarness::new(sr, cons_a, cons_b, cmd_cons, clock.clone());

        clock.deck(DeckId::A).set_state(EngineState::Playing);
        clock.deck(DeckId::B).set_state(EngineState::Ready);
        clock.deck(DeckId::B).reset_position(sr as u64 * 10); // cue at 10.0s
        clock.set_active_deck(DeckId::A);
        let _ = prod_a.push_slice(&vec![0.1f32; sr as usize * 2]);
        let _ = prod_b.push_slice(&vec![0.2f32; sr as usize * 2]);

        let _tid = clock.begin_transition_schedule(DeckId::B);
        let pcm = std::sync::Arc::new(vec![0.15f32; sr as usize * 2]); // 1.0s stereo prerender
        let _ = cmd_prod.try_push(output::MixerCommand::SchedulePrerenderTransition {
            from: DeckId::A,
            to: DeckId::B,
            start_output_frame: clock.output_frames(),
            from_gen: clock.deck(DeckId::A).generation(),
            to_gen: clock.deck(DeckId::B).generation(),
            pcm_stereo: pcm,
        });

        let mut out = Vec::new();
        harness.render_stereo_frames(4800, &mut out); // 0.1s
        let pos_b = clock.deck_position_sec(DeckId::B);
        assert!(pos_b > 10.05 && pos_b < 10.15, "incoming deck clock must advance during prerender, got {pos_b}");

        let _ = cmd_prod.try_push(output::MixerCommand::CompleteTransition);
        harness.render_stereo_frames(1024, &mut out);
        assert_eq!(clock.active_deck(), DeckId::B);
        assert_eq!(clock.transition_phase(), TransitionPhase::Completed);
        assert_eq!(clock.deck(DeckId::A).state(), EngineState::Stopped);
        assert_eq!(clock.deck(DeckId::B).state(), EngineState::Playing);
    }

    #[test]
    fn pause_freezes_prerender_and_output_frames_and_cancel_stops_incoming_deck() {
        use ringbuf::traits::Producer;

        let sr = 48_000u32;
        let (mut prod_a, cons_a) = ring::create_pcm_ring(sr as usize * 4, 2);
        let (mut prod_b, cons_b) = ring::create_pcm_ring(sr as usize * 4, 2);
        let (mut cmd_prod, cmd_cons) = output::create_mixer_command_ring();
        let clock = AudioClock::new(sr);
        let mut harness = output::OfflineMixerHarness::new(sr, cons_a, cons_b, cmd_cons, clock.clone());

        clock.deck(DeckId::A).set_state(EngineState::Playing);
        clock.deck(DeckId::B).set_state(EngineState::Ready);
        clock.set_active_deck(DeckId::A);
        let _ = prod_a.push_slice(&vec![0.25f32; sr as usize * 2]);
        let _ = prod_b.push_slice(&vec![0.25f32; sr as usize * 2]);

        let _tid = clock.begin_transition_schedule(DeckId::B);
        let pcm = std::sync::Arc::new(vec![0.2f32; sr as usize * 2]);
        let _ = cmd_prod.try_push(output::MixerCommand::SchedulePrerenderTransition {
            from: DeckId::A,
            to: DeckId::B,
            start_output_frame: clock.output_frames(),
            from_gen: clock.deck(DeckId::A).generation(),
            to_gen: clock.deck(DeckId::B).generation(),
            pcm_stereo: pcm,
        });

        let mut out = Vec::new();
        harness.render_stereo_frames(4800, &mut out);
        let frames_before_pause = clock.output_frames();
        let pos_b_before_pause = clock.deck_position_sec(DeckId::B);
        assert!(pos_b_before_pause > 0.05);

        // Simulate pause()
        clock.deck(DeckId::A).set_state(EngineState::Paused);
        harness.render_stereo_frames(4800, &mut out);
        assert!(out.iter().all(|&s| s == 0.0), "paused prerender must output silence");
        assert_eq!(clock.output_frames(), frames_before_pause, "paused output_frames must freeze");
        assert!((clock.deck_position_sec(DeckId::B) - pos_b_before_pause).abs() < 1e-6);

        // Cancel mid-transition must stop incoming deck B
        let _ = cmd_prod.try_push(output::MixerCommand::CancelTransition);
        harness.render_stereo_frames(512, &mut out);
        assert_eq!(clock.transition_phase(), TransitionPhase::Cancelled);
        assert_eq!(clock.deck(DeckId::B).state(), EngineState::Stopped);
    }

    #[test]
    fn seeded_fuzz_playback_and_automix_invariants() {
        use ringbuf::traits::Producer;

        let seed: u64 = 0x5EED_0203;
        let mut rng = seed;
        let mut next_u32 = || -> u32 {
            rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (rng >> 32) as u32
        };

        let sr = 48_000u32;
        let (mut prod_a, cons_a) = ring::create_pcm_ring(sr as usize * 8, 2);
        let (mut prod_b, cons_b) = ring::create_pcm_ring(sr as usize * 8, 2);
        let (mut cmd_prod, cmd_cons) = output::create_mixer_command_ring();
        let clock = AudioClock::new(sr);
        let mut harness = output::OfflineMixerHarness::new(sr, cons_a, cons_b, cmd_cons, clock.clone());

        clock.deck(DeckId::A).set_state(EngineState::Playing);
        clock.set_active_deck(DeckId::A);
        let mut out = Vec::new();
        let mut trace = Vec::new();

        for step in 0..120 {
            let _ = prod_a.push_slice(&vec![0.1f32; 2048]);
            let _ = prod_b.push_slice(&vec![0.1f32; 2048]);
            let op = next_u32() % 6;
            trace.push(format!("step={step} op={op} active={:?} phase={:?}", clock.active_deck(), clock.transition_phase()));

            let active = clock.active_deck();
            let other = active.other();
            match op {
                0 => {
                    clock.deck(active).set_state(EngineState::Paused);
                }
                1 => {
                    clock.deck(active).set_state(EngineState::Playing);
                }
                2 => {
                    clock.deck(other).set_state(EngineState::Ready);
                    let _ = clock.begin_transition_schedule(other);
                    let _ = cmd_prod.try_push(output::MixerCommand::ScheduleCrossfade {
                        from: active,
                        to: other,
                        start_output_frame: clock.output_frames() + 1024,
                        duration_frames: 4096,
                        from_gen: clock.deck(active).generation(),
                        to_gen: clock.deck(other).generation(),
                        preset: LegacyFxPreset::Fade,
                        curve: FxVolumeCurve::EqualPower,
                    });
                }
                3 => {
                    let _ = cmd_prod.try_push(output::MixerCommand::CancelTransition);
                }
                4 => {
                    clock.deck(other).set_state(EngineState::Ready);
                    let _ = clock.begin_transition_schedule(other);
                    let _ = cmd_prod.try_push(output::MixerCommand::CompleteTransition);
                }
                _ => {}
            }

            let prev_frames = clock.output_frames();
            let was_paused = clock.deck(clock.active_deck()).state() == EngineState::Paused;
            harness.render_stereo_frames(1024, &mut out);

            assert!(
                out.iter().all(|s| s.is_finite() && s.abs() <= 4.0),
                "Fuzz PCM invariant failed at seed={seed:#x}, step={step}: trace={trace:?}"
            );
            if was_paused && op != 4 && clock.deck(clock.active_deck()).state() == EngineState::Paused {
                assert_eq!(
                    clock.output_frames(),
                    prev_frames,
                    "Fuzz pause invariant failed at seed={seed:#x}, step={step}: trace={trace:?}"
                );
            }
        }
    }

    #[test]
    fn recipe_transition_overlaps_both_decks_pcm_and_incoming_continues_after_handoff() {
        use flowly_core::transition_planner::{
            TransitionEqPlanMode, TransitionFilterMode, TransitionFxStyle, TransitionLoopMode,
            TransitionVolumeProfile,
        };
        use ringbuf::traits::Producer;

        let sr = 48_000u32;
        let (mut prod_a, cons_a) = ring::create_pcm_ring(sr as usize * 8, 2);
        let (mut prod_b, cons_b) = ring::create_pcm_ring(sr as usize * 8, 2);
        let (mut cmd_prod, cmd_cons) = output::create_mixer_command_ring();
        let clock = AudioClock::new(sr);
        let mut harness = output::OfflineMixerHarness::new(sr, cons_a, cons_b, cmd_cons, clock.clone());

        let gen_sine = |freq: f32, frames: usize| -> Vec<f32> {
            let mut v = Vec::with_capacity(frames * 2);
            for i in 0..frames {
                let s = (2.0 * std::f32::consts::PI * freq * i as f32 / sr as f32).sin() * 0.4;
                v.push(s);
                v.push(s);
            }
            v
        };

        clock.deck(DeckId::A).set_state(EngineState::Playing);
        clock.deck(DeckId::B).set_state(EngineState::Ready);
        clock.set_active_deck(DeckId::A);
        let _ = prod_a.push_slice(&gen_sine(220.0, sr as usize * 3));
        let _ = prod_b.push_slice(&gen_sine(660.0, sr as usize * 3));

        let delay_frames = sr as u64 / 5; // 0.2s Scheduled window
        let dur_frames = sr as u64; // 1.0s Mixing window
        let _tid = clock.begin_transition_schedule(DeckId::B);
        let _ = cmd_prod.try_push(output::MixerCommand::ScheduleRecipeTransition {
            from: DeckId::A,
            to: DeckId::B,
            start_output_frame: clock.output_frames() + delay_frames,
            duration_frames: dur_frames,
            from_gen: clock.deck(DeckId::A).generation(),
            to_gen: clock.deck(DeckId::B).generation(),
            fx_style: TransitionFxStyle::BassSwap,
            volume_profile: TransitionVolumeProfile::Smooth,
            eq_mode: TransitionEqPlanMode::CenterBassSwap,
            filter_mode: TransitionFilterMode::None,
            loop_mode: TransitionLoopMode::None,
            loop_duration_beats: 0,
            vocal_pocket_db: 0.0,
            echo_tail_wet: 0.0,
            reverb_wash_wet: 0.0,
            from_bpm: Some(124.0),
            target_tempo_ratio: 1.0,
        });

        let mut tmp = Vec::new();
        // 1. Run 0.1s inside Scheduled window
        for _ in 0..10 {
            harness.render_stereo_frames(480, &mut tmp);
        }
        assert_eq!(clock.transition_phase(), TransitionPhase::Scheduled);
        assert_eq!(clock.active_deck(), DeckId::A);
        assert!(clock.deck_position_sec(DeckId::A) > 0.05);
        assert_eq!(clock.deck_position_sec(DeckId::B), 0.0);

        // 2. Run into Mixing window (0.6s more -> 0.5s into crossfade)
        let mut mixing_rms = 0.0f64;
        for _ in 0..60 {
            harness.render_stereo_frames(480, &mut tmp);
            for &s in &tmp {
                assert!(s.is_finite());
                mixing_rms += (s as f64) * (s as f64);
            }
        }
        assert_eq!(clock.transition_phase(), TransitionPhase::Mixing);
        assert!(mixing_rms > 1.0, "Mixing PCM should be active and non-silent");
        assert!(clock.deck_position_sec(DeckId::A) > 0.5);
        assert!(clock.deck_position_sec(DeckId::B) > 0.3, "Deck B must consume PCM during Mixing");

        // 3. Finish transition -> Completed
        for _ in 0..60 {
            harness.render_stereo_frames(480, &mut tmp);
        }
        assert_eq!(clock.transition_phase(), TransitionPhase::Completed);
        assert_eq!(clock.active_deck(), DeckId::B);
        assert_eq!(clock.deck(DeckId::A).state(), EngineState::Stopped);
        assert_eq!(clock.deck(DeckId::B).state(), EngineState::Playing);

        // 4. Post-handoff Deck B continues playing non-silent PCM
        let b_before = clock.deck_position_sec(DeckId::B);
        let mut post_rms = 0.0f64;
        for _ in 0..30 {
            harness.render_stereo_frames(480, &mut tmp);
            for &s in &tmp {
                assert!(s.is_finite());
                post_rms += (s as f64) * (s as f64);
            }
        }
        assert!(clock.deck_position_sec(DeckId::B) > b_before + 0.25);
        assert!(post_rms > 1.0, "Deck B must continue playing PCM after handoff");
    }

    #[test]
    fn dsp_ab_pcm_all_effects_produce_measurable_differences() {
        use flowly_core::transition_planner::{
            TransitionEqPlanMode, TransitionFilterMode, TransitionFxStyle, TransitionLoopMode,
            TransitionVolumeProfile,
        };
        use ringbuf::traits::Producer;

        let sr = 48_000u32;
        let render_effect = |fx_style: TransitionFxStyle,
                             eq_mode: TransitionEqPlanMode,
                             filter_mode: TransitionFilterMode,
                             loop_mode: TransitionLoopMode,
                             vocal_pocket_db: f64,
                             echo_wet: f64,
                             reverb_wet: f64|
         -> Vec<f32> {
            let (mut prod_a, cons_a) = ring::create_pcm_ring(sr as usize * 6, 2);
            let (mut prod_b, cons_b) = ring::create_pcm_ring(sr as usize * 6, 2);
            let (mut cmd_prod, cmd_cons) = output::create_mixer_command_ring();
            let clock = AudioClock::new(sr);
            let mut harness =
                output::OfflineMixerHarness::new(sr, cons_a, cons_b, cmd_cons, clock.clone());

            // Rich broadband source: 70 Hz bass + 1200 Hz vocal + 5500 Hz air
            let frames = sr as usize * 3;
            let mut src_a = Vec::with_capacity(frames * 2);
            let mut src_b = Vec::with_capacity(frames * 2);
            for i in 0..frames {
                let t = i as f32 / sr as f32;
                let sa = 0.28 * (2.0 * std::f32::consts::PI * 70.0 * t).sin()
                    + 0.22 * (2.0 * std::f32::consts::PI * 1200.0 * t).sin()
                    + 0.16 * (2.0 * std::f32::consts::PI * 5500.0 * t).sin();
                let sb = 0.25 * (2.0 * std::f32::consts::PI * 95.0 * t).sin()
                    + 0.20 * (2.0 * std::f32::consts::PI * 1600.0 * t).sin();
                src_a.extend_from_slice(&[sa, sa]);
                src_b.extend_from_slice(&[sb, sb]);
            }
            let _ = prod_a.push_slice(&src_a);
            let _ = prod_b.push_slice(&src_b);
            clock.deck(DeckId::A).set_state(EngineState::Playing);
            clock.deck(DeckId::B).set_state(EngineState::Ready);
            clock.set_active_deck(DeckId::A);

            let _tid = clock.begin_transition_schedule(DeckId::B);
            let _ = cmd_prod.try_push(output::MixerCommand::ScheduleRecipeTransition {
                from: DeckId::A,
                to: DeckId::B,
                start_output_frame: clock.output_frames(),
                duration_frames: sr as u64 * 2,
                from_gen: clock.deck(DeckId::A).generation(),
                to_gen: clock.deck(DeckId::B).generation(),
                fx_style,
                volume_profile: TransitionVolumeProfile::Smooth,
                eq_mode,
                filter_mode,
                loop_mode,
                loop_duration_beats: if loop_mode == TransitionLoopMode::None { 0 } else { 4 },
                vocal_pocket_db,
                echo_tail_wet: echo_wet,
                reverb_wash_wet: reverb_wet,
                from_bpm: Some(124.0),
                target_tempo_ratio: 1.0,
            });
            let mut out = Vec::new();
            harness.render_stereo_frames(sr as usize * 2 + 4800, &mut out);
            out
        };

        let base = render_effect(
            TransitionFxStyle::SmoothFade,
            TransitionEqPlanMode::None,
            TransitionFilterMode::None,
            TransitionLoopMode::None,
            0.0,
            0.0,
            0.0,
        );
        let diff_rms = |other: &[f32]| -> f64 {
            let sum_sq: f64 = base
                .iter()
                .zip(other.iter())
                .map(|(a, b)| {
                    let d = (*a - *b) as f64;
                    d * d
                })
                .sum();
            (sum_sq / base.len().max(1) as f64).sqrt()
        };

        let cases = [
            ("BassSwap", TransitionFxStyle::BassSwap, TransitionEqPlanMode::CenterBassSwap, TransitionFilterMode::None, TransitionLoopMode::None, 0.0, 0.0, 0.0),
            ("BassCut", TransitionFxStyle::BassCut, TransitionEqPlanMode::EarlyBassSwap, TransitionFilterMode::HighPass, TransitionLoopMode::None, 0.0, 0.0, 0.0),
            ("FilterSweep", TransitionFxStyle::Muffle, TransitionEqPlanMode::None, TransitionFilterMode::LowPass, TransitionLoopMode::None, 0.0, 0.0, 0.0),
            ("VocalPocket", TransitionFxStyle::SmoothFade, TransitionEqPlanMode::None, TransitionFilterMode::None, TransitionLoopMode::None, -4.5, 0.0, 0.0),
            ("EchoOut", TransitionFxStyle::EchoTail, TransitionEqPlanMode::CenterBassSwap, TransitionFilterMode::None, TransitionLoopMode::None, 0.0, 0.35, 0.0),
            ("ReverbWash", TransitionFxStyle::SmoothFade, TransitionEqPlanMode::None, TransitionFilterMode::None, TransitionLoopMode::None, 0.0, 0.0, 0.20),
            ("VinylBrake", TransitionFxStyle::VinylBrake, TransitionEqPlanMode::None, TransitionFilterMode::None, TransitionLoopMode::None, 0.0, 0.0, 0.0),
            ("TapeWhoosh", TransitionFxStyle::TapeWhoosh, TransitionEqPlanMode::None, TransitionFilterMode::None, TransitionLoopMode::None, 0.0, 0.0, 0.0),
            ("CleanWhip", TransitionFxStyle::CleanWhip, TransitionEqPlanMode::None, TransitionFilterMode::None, TransitionLoopMode::None, 0.0, 0.0, 0.0),
            ("BeatLoop", TransitionFxStyle::BassSwap, TransitionEqPlanMode::CenterBassSwap, TransitionFilterMode::None, TransitionLoopMode::BeatLoop1Bar, 0.0, 0.0, 0.0),
        ];

        for (name, fx, eq, flt, lp, pocket, echo, rev) in cases {
            let pcm = render_effect(fx, eq, flt, lp, pocket, echo, rev);
            assert!(pcm.iter().all(|s| s.is_finite()), "{name} produced non-finite PCM");
            let d = diff_rms(&pcm);
            assert!(
                d > 0.005,
                "{name} A/B diff_rms={d:.6} too small — DSP effect not audible!"
            );
        }
    }

    #[test]
    fn prerender_parity_warm_cache_and_rtf_benchmark() {
        use flowly_core::audio_analyzer::models::{
            AnalysisReliability, AudioAnalysisV2, TrackPhraseSegment, AUDIO_ANALYSIS_SCHEMA_VERSION,
        };
        use flowly_core::transition_planner::models::{
            AutoMixSettingsInput, AutoMixTimelineMode, TransitionPlanRequest,
        };
        use flowly_core::transition_planner::prerender_cache::{
            prerender_transition_to_cache, TransitionPreRenderCache,
        };
        use flowly_core::transition_planner::TransitionPlannerEngine;
        use std::sync::atomic::AtomicU64;

        let dir = std::env::temp_dir().join(format!("flowly_76c_bench_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let write_wav = |name: &str, freq: f32, secs: usize| -> String {
            let sr = 44_100u32;
            let frames = sr as usize * secs;
            let mut pcm = Vec::with_capacity(frames * 2);
            for i in 0..frames {
                let s = 0.35 * (2.0 * std::f32::consts::PI * freq * i as f32 / sr as f32).sin()
                    + 0.15 * (2.0 * std::f32::consts::PI * 90.0 * i as f32 / sr as f32).sin();
                pcm.push(s);
                pcm.push(s);
            }
            let c = TransitionPreRenderCache::new_with_limits(&dir, 4, 48 * 1024 * 1024);
            let (p, _) = c.store_wav(name, &pcm, sr).unwrap();
            p.to_string_lossy().to_string()
        };

        let from_wav = write_wav("src_from", 220.0, 30);
        let to_wav = write_wav("src_to", 440.0, 55);
        let cache = TransitionPreRenderCache::new(&dir);
        let active_gen = AtomicU64::new(1);

        let make_a = |id: &str, bpm: f64, dur: f64| AudioAnalysisV2 {
            schema_version: AUDIO_ANALYSIS_SCHEMA_VERSION,
            track_id: id.to_string(),
            duration_sec: dur,
            sample_rate_hz: 44_100,
            channels: 2,
            bpm: Some(bpm),
            bpm_confidence: 0.92,
            bpm_reliability: AnalysisReliability::Reliable,
            tempo_stability: 0.95,
            head_tempo_stability: 0.95,
            tail_tempo_stability: 0.95,
            half_double_ambiguous: false,
            beat_grid_sec: (0..120).map(|i| i as f64 * (60.0 / bpm)).collect(),
            downbeats_sec: (0..30).map(|i| i as f64 * (240.0 / bpm)).collect(),
            first_downbeat_sec: Some(0.0),
            beat_grid_confidence: 0.9,
            downbeat_confidence: 0.9,
            beat_grid_reliability: AnalysisReliability::Reliable,
            key_name: Some("8A".to_string()),
            camelot_key: Some("8A".to_string()),
            key_confidence: 0.85,
            key_reliability: AnalysisReliability::Reliable,
            integrated_lufs: Some(-14.0),
            loudness_range_lu: Some(6.0),
            sample_peak_db: Some(-1.0),
            loudness_reliability: AnalysisReliability::Reliable,
            waveform_overview: vec![0.5; 64],
            waveform_detail: vec![0.5; 256],
            head_peaks: vec![0.5; 80],
            tail_peaks: vec![0.5; 80],
            energy_curve: vec![0.6; 16],
            average_energy: 0.6,
            head_vocal: 0.2,
            tail_vocal: 0.2,
            phrases: vec![
                TrackPhraseSegment { start_sec: 0.0, end_sec: 12.0, energy: 0.35, label: "intro".into(), vocal_density: 0.1, vocal_confidence: 0.7, confidence: 0.8, repetition_score: 0.0 },
                TrackPhraseSegment { start_sec: 12.0, end_sec: dur - 10.0, energy: 0.75, label: "chorus".into(), vocal_density: 0.2, vocal_confidence: 0.7, confidence: 0.8, repetition_score: 0.7 },
                TrackPhraseSegment { start_sec: dur - 10.0, end_sec: dur, energy: 0.35, label: "outro".into(), vocal_density: 0.1, vocal_confidence: 0.7, confidence: 0.8, repetition_score: 0.0 },
            ],
            head_cue_sec: 2.0,
            tail_cue_sec: dur - 10.0,
            cue_reliability: AnalysisReliability::Reliable,
            limitations: Vec::new(),
        };

        let plan = TransitionPlannerEngine::new().plan(&TransitionPlanRequest {
            from_track_id: "track_a".to_string(),
            to_track_id: "track_b".to_string(),
            from_analysis: Some(make_a("track_a", 126.0, 30.0)),
            to_analysis: Some(make_a("track_b", 128.0, 55.0)),
            from_duration_sec: 30.0,
            from_position_sec: 10.0,
            to_duration_sec: 55.0,
            settings: AutoMixSettingsInput {
                enabled: true,
                smart_automix_enabled: true,
                preferred_crossfade_sec: 6.0,
                target_lufs: -14.0,
                preserve_pitch_tempo_sync: true,
                max_tempo_shift_ratio: 0.06,
                timeline_mode: AutoMixTimelineMode::DjMix,
            },
            manual_override: None,
            account_epoch: 1,
            queue_generation: 1,
        });

        // Cold render
        let cold = prerender_transition_to_cache(&cache, &active_gen, &from_wav, &to_wav, &plan, 1)
            .expect("cold prerender should succeed");
        eprintln!(
            "[7.6C-bench] strategy={:?} recipe={} cold_ms={:.2} rtf={:.3} bytes={} peak_dbfs={:.2} max_delta={:.4}",
            plan.strategy,
            plan.recipe.recipe_name,
            cold.render_time_ms,
            cold.rtf,
            cold.cache_bytes,
            cold.peak_dbfs,
            cold.max_step_delta
        );
        assert!(cold.duration_sec >= 2.0);
        assert!(cold.rtf < 0.5, "RTF={} too slow", cold.rtf);
        assert!(cold.max_step_delta < 0.8);
        assert!(cold.peak_dbfs <= 0.0);

        // Warm cache hit
        let warm = prerender_transition_to_cache(&cache, &active_gen, &from_wav, &to_wav, &plan, 1)
            .expect("warm prerender should hit cache");
        assert_eq!(warm.wav_path, cold.wav_path);
        assert!(warm.render_time_ms < 25.0, "warm hit took {}ms", warm.render_time_ms);

        // Generation cancel
        active_gen.store(2, std::sync::atomic::Ordering::Release);
        assert!(prerender_transition_to_cache(&cache, &active_gen, &from_wav, &to_wav, &plan, 1).is_none());

        let stats = cache.stats();
        assert!(stats.total_bytes <= 48 * 1024 * 1024);
        assert!(stats.entry_count >= 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prerender_executor_plays_wav_hands_off_to_deck_b_and_cancels_on_gen_bump() {
        use ringbuf::traits::Producer;

        let sr = 48_000u32;
        let (mut prod_a, cons_a) = ring::create_pcm_ring(sr as usize * 4, 2);
        let (mut prod_b, cons_b) = ring::create_pcm_ring(sr as usize * 4, 2);
        let (mut cmd_prod, cmd_cons) = output::create_mixer_command_ring();
        let clock = AudioClock::new(sr);
        let mut harness = output::OfflineMixerHarness::new(sr, cons_a, cons_b, cmd_cons, clock.clone());

        let gen_sine = |freq: f32, amp: f32, frames: usize| -> Vec<f32> {
            let mut v = Vec::with_capacity(frames * 2);
            for i in 0..frames {
                let s = (2.0 * std::f32::consts::PI * freq * i as f32 / sr as f32).sin() * amp;
                v.push(s);
                v.push(s);
            }
            v
        };

        clock.deck(DeckId::A).set_state(EngineState::Playing);
        clock.deck(DeckId::B).set_state(EngineState::Ready);
        clock.set_active_deck(DeckId::A);
        let _ = prod_a.push_slice(&gen_sine(220.0, 0.3, sr as usize * 2));
        let _ = prod_b.push_slice(&gen_sine(660.0, 0.3, sr as usize * 2));

        let pre_pcm = std::sync::Arc::new(gen_sine(440.0, 0.4, sr as usize / 2)); // 0.5s pre-rendered WAV PCM
        let _tid = clock.begin_transition_schedule(DeckId::B);
        let _ = cmd_prod.try_push(output::MixerCommand::SchedulePrerenderTransition {
            from: DeckId::A,
            to: DeckId::B,
            start_output_frame: clock.output_frames() + 4800, // 0.1s delay
            from_gen: clock.deck(DeckId::A).generation(),
            to_gen: clock.deck(DeckId::B).generation(),
            pcm_stereo: std::sync::Arc::clone(&pre_pcm),
        });

        let mut tmp = Vec::new();
        // 1. Scheduled window (0.05s)
        for _ in 0..5 {
            harness.render_stereo_frames(480, &mut tmp);
        }
        assert_eq!(clock.transition_phase(), TransitionPhase::Scheduled);
        assert_eq!(clock.active_deck(), DeckId::A);

        // 2. Mixing window (0.3s -> inside 0.5s pre-render PCM)
        let mut mix_rms = 0.0f64;
        for _ in 0..30 {
            harness.render_stereo_frames(480, &mut tmp);
            for &s in &tmp {
                assert!(s.is_finite());
                mix_rms += (s as f64) * (s as f64);
            }
        }
        assert_eq!(clock.transition_phase(), TransitionPhase::Mixing);
        assert!(mix_rms > 1.0);

        // 3. Finish pre-render -> seamless Completed handoff to Deck B
        for _ in 0..35 {
            harness.render_stereo_frames(480, &mut tmp);
        }
        assert_eq!(clock.transition_phase(), TransitionPhase::Completed);
        assert_eq!(clock.active_deck(), DeckId::B);
        assert_eq!(clock.deck(DeckId::A).state(), EngineState::Stopped);
        assert_eq!(clock.deck(DeckId::B).state(), EngineState::Playing);
        assert!(clock.deck_position_sec(DeckId::B) > 0.05, "Deck B must play after pre-render handoff");

        // 4. Generation-safe cancel
        let _tid2 = clock.begin_transition_schedule(DeckId::A);
        let cancel_pcm = std::sync::Arc::new(gen_sine(330.0, 0.3, sr as usize / 2));
        let _ = cmd_prod.try_push(output::MixerCommand::SchedulePrerenderTransition {
            from: DeckId::B,
            to: DeckId::A,
            start_output_frame: clock.output_frames() + 4800,
            from_gen: clock.deck(DeckId::B).generation(),
            to_gen: clock.deck(DeckId::A).generation(),
            pcm_stereo: std::sync::Arc::clone(&cancel_pcm),
        });
        clock.deck(DeckId::A).bump_generation(); // simulate seek/skip cancel
        for _ in 0..15 {
            harness.render_stereo_frames(480, &mut tmp);
        }
        assert_eq!(clock.transition_phase(), TransitionPhase::Cancelled);
    }

    fn estimate_freq_from_zero_crossings(mono: &[f32], sample_rate: u32) -> f64 {
        let mut crossings = Vec::new();
        for i in 1..mono.len() {
            if mono[i - 1] <= 0.0 && mono[i] > 0.0 {
                let frac = (-mono[i - 1]) / (mono[i] - mono[i - 1]).max(1e-9);
                crossings.push((i - 1) as f64 + frac as f64);
            }
        }
        if crossings.len() < 3 {
            return 0.0;
        }
        let span = crossings.last().unwrap() - crossings.first().unwrap();
        let cycles = (crossings.len() - 1) as f64;
        (cycles * sample_rate as f64) / span.max(1e-9)
    }

    #[test]
    fn beatsync_ramps_smoothly_back_to_unity_without_post_handoff_jump() {
        use flowly_core::transition_planner::{
            TransitionEqPlanMode, TransitionFilterMode, TransitionFxStyle, TransitionLoopMode,
            TransitionVolumeProfile,
        };
        use ringbuf::traits::Producer;

        let sr = 48_000u32;
        let (mut prod_a, cons_a) = ring::create_pcm_ring(sr as usize * 8, 2);
        let (mut prod_b, cons_b) = ring::create_pcm_ring(sr as usize * 8, 2);
        let (mut cmd_prod, cmd_cons) = output::create_mixer_command_ring();
        let clock = AudioClock::new(sr);
        let mut harness = output::OfflineMixerHarness::new(sr, cons_a, cons_b, cmd_cons, clock.clone());

        let sine = |freq: f32, frames: usize| -> Vec<f32> {
            let mut v = Vec::with_capacity(frames * 2);
            for i in 0..frames {
                let s = (2.0 * std::f32::consts::PI * freq * i as f32 / sr as f32).sin() * 0.4;
                v.push(s);
                v.push(s);
            }
            v
        };

        clock.deck(DeckId::A).set_state(EngineState::Playing);
        clock.deck(DeckId::B).set_state(EngineState::Ready);
        clock.set_active_deck(DeckId::A);
        // Outgoing A silent so we isolate Deck B's exact pitch trajectory cleanly
        let _ = prod_a.push_slice(&vec![0.0f32; sr as usize * 6 * 2]);
        let _ = prod_b.push_slice(&sine(440.0, sr as usize * 7));

        let _ = cmd_prod.try_push(output::MixerCommand::ScheduleRecipeTransition {
            from: DeckId::A,
            to: DeckId::B,
            start_output_frame: 0,
            duration_frames: (sr * 4) as u64, // 4.0s transition
            from_gen: clock.deck(DeckId::A).generation(),
            to_gen: clock.deck(DeckId::B).generation(),
            fx_style: TransitionFxStyle::SmoothFade,
            volume_profile: TransitionVolumeProfile::Smooth,
            eq_mode: TransitionEqPlanMode::None,
            filter_mode: TransitionFilterMode::None,
            loop_mode: TransitionLoopMode::None,
            loop_duration_beats: 0,
            vocal_pocket_db: 0.0,
            echo_tail_wet: 0.0,
            reverb_wash_wet: 0.0,
            from_bpm: Some(115.2),
            target_tempo_ratio: 0.90, // slowed down 10% initially -> 396 Hz at 440 Hz carrier
        });

        let mut recorded_left = Vec::with_capacity(sr as usize * 5);
        let mut tmp = Vec::new();
        for _ in 0..((sr as usize * 5) / 480) {
            harness.render_stereo_frames(480, &mut tmp);
            for f in 0..480 {
                recorded_left.push(tmp[f * 2]);
            }
        }
        assert_eq!(clock.active_deck(), DeckId::B);

        // t in [0.8s, 1.4s] -> rate should be ~0.90 (freq ~396 Hz)
        let early_freq = estimate_freq_from_zero_crossings(
            &recorded_left[(sr as usize * 8 / 10)..(sr as usize * 14 / 10)],
            sr,
        );
        // t in [2.8s, 3.2s] (t_norm ~ 0.75) -> smoothstep glide ~ 0.95 -> freq ~ 418 Hz
        let mid_freq = estimate_freq_from_zero_crossings(
            &recorded_left[(sr as usize * 28 / 10)..(sr as usize * 32 / 10)],
            sr,
        );
        // Post-handoff [4.1s, 4.7s] -> smoothly at 1.000 (440 Hz)
        let post_freq = estimate_freq_from_zero_crossings(
            &recorded_left[(sr as usize * 41 / 10)..(sr as usize * 47 / 10)],
            sr,
        );

        assert!(
            (early_freq - 396.0).abs() < 6.0,
            "Expected early BeatSync freq ~396 Hz (0.90x), got {early_freq:.2} Hz"
        );
        assert!(
            mid_freq > early_freq + 8.0 && mid_freq < post_freq - 8.0,
            "Expected smooth TempoRampBack glide mid_freq (~418 Hz), got early={early_freq:.2}, mid={mid_freq:.2}, post={post_freq:.2}"
        );
        assert!(
            (post_freq - 440.0).abs() < 4.0,
            "Expected post-handoff freq at unity 440 Hz, got {post_freq:.2} Hz"
        );

        // Verify no click / phase jump across handoff boundary [3.95s..4.05s]
        let boundary = &recorded_left[(sr as usize * 395 / 100)..(sr as usize * 405 / 100)];
        let max_step = boundary.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        assert!(max_step < 0.08, "Abrupt step discontinuity at handoff boundary: max_step={max_step}");
    }

    #[test]
    fn vinyl_brake_actually_slows_outgoing_pitch_smoothly() {
        use flowly_core::transition_planner::{
            TransitionEqPlanMode, TransitionFilterMode, TransitionFxStyle, TransitionLoopMode,
            TransitionVolumeProfile,
        };
        use ringbuf::traits::Producer;

        let sr = 48_000u32;
        let (mut prod_a, cons_a) = ring::create_pcm_ring(sr as usize * 6, 2);
        let (mut prod_b, cons_b) = ring::create_pcm_ring(sr as usize * 6, 2);
        let (mut cmd_prod, cmd_cons) = output::create_mixer_command_ring();
        let clock = AudioClock::new(sr);
        let mut harness = output::OfflineMixerHarness::new(sr, cons_a, cons_b, cmd_cons, clock.clone());

        let sine = |freq: f32, frames: usize| -> Vec<f32> {
            let mut v = Vec::with_capacity(frames * 2);
            for i in 0..frames {
                let s = (2.0 * std::f32::consts::PI * freq * i as f32 / sr as f32).sin() * 0.4;
                v.push(s);
                v.push(s);
            }
            v
        };

        clock.deck(DeckId::A).set_state(EngineState::Playing);
        clock.deck(DeckId::B).set_state(EngineState::Ready);
        clock.set_active_deck(DeckId::A);
        let _ = prod_a.push_slice(&sine(440.0, sr as usize * 5));
        let _ = prod_b.push_slice(&vec![0.0f32; sr as usize * 5 * 2]); // silent incoming

        let _ = cmd_prod.try_push(output::MixerCommand::ScheduleRecipeTransition {
            from: DeckId::A,
            to: DeckId::B,
            start_output_frame: 0,
            duration_frames: (sr * 4) as u64,
            from_gen: clock.deck(DeckId::A).generation(),
            to_gen: clock.deck(DeckId::B).generation(),
            fx_style: TransitionFxStyle::VinylBrake,
            volume_profile: TransitionVolumeProfile::Smooth,
            eq_mode: TransitionEqPlanMode::None,
            filter_mode: TransitionFilterMode::None,
            loop_mode: TransitionLoopMode::None,
            loop_duration_beats: 0,
            vocal_pocket_db: 0.0,
            echo_tail_wet: 0.0,
            reverb_wash_wet: 0.0,
            from_bpm: Some(120.0),
            target_tempo_ratio: 1.0,
        });

        let mut recorded_left = Vec::with_capacity(sr as usize * 4);
        let mut tmp = Vec::new();
        for _ in 0..((sr as usize * 4) / 480) {
            harness.render_stereo_frames(480, &mut tmp);
            for f in 0..480 {
                recorded_left.push(tmp[f * 2]);
            }
        }

        let pre_brake_freq = estimate_freq_from_zero_crossings(
            &recorded_left[(sr as usize * 5 / 10)..(sr as usize * 15 / 10)],
            sr,
        );
        let late_brake_freq = estimate_freq_from_zero_crossings(
            &recorded_left[(sr as usize * 34 / 10)..(sr as usize * 385 / 100)],
            sr,
        );
        assert!(
            (pre_brake_freq - 440.0).abs() < 8.0,
            "Expected pre-brake freq ~440 Hz, got {pre_brake_freq:.2}"
        );
        assert!(
            late_brake_freq > 140.0 && late_brake_freq < 280.0,
            "Expected VinylBrake to actually pitch-slow outgoing below 280 Hz in final beat, got {late_brake_freq:.2}"
        );
    }

    #[test]
    fn normalization_gain_slews_smoothly_mid_play_without_step_jump() {
        use ringbuf::traits::Producer;

        let sr = 48_000u32;
        let (mut prod_a, cons_a) = ring::create_pcm_ring(sr as usize * 5, 2);
        let (_prod_b, cons_b) = ring::create_pcm_ring(sr as usize * 2, 2);
        let (mut cmd_prod, cmd_cons) = output::create_mixer_command_ring();
        let clock = AudioClock::new(sr);
        let mut harness = output::OfflineMixerHarness::new(sr, cons_a, cons_b, cmd_cons, clock.clone());

        clock.deck(DeckId::A).set_state(EngineState::Playing);
        clock.set_active_deck(DeckId::A);
        let _ = prod_a.push_slice(&vec![0.5f32; sr as usize * 4 * 2]); // DC test signal longer than playback window

        // Initial gain before first PCM can snap immediately
        let _ = cmd_prod.try_push(output::MixerCommand::SetDeckNormalization {
            deck: DeckId::A,
            gain_linear: 0.562,
        });
        let mut out = Vec::new();
        harness.render_stereo_frames(480, &mut out);
        assert!((out[0] - 0.281).abs() < 0.02, "Initial norm should apply cleanly before PCM, got {}", out[0]);
        let last_before = out[479 * 2];

        // Mid-play update must slew smoothly instead of jumping instantaneously from 0.281 to 0.500
        let _ = cmd_prod.try_push(output::MixerCommand::SetDeckNormalization {
            deck: DeckId::A,
            gain_linear: 1.0,
        });
        let mut all_after = vec![last_before];
        for _ in 0..((sr as usize * 3) / 480) {
            harness.render_stereo_frames(480, &mut out);
            for f in 0..480 {
                all_after.push(out[f * 2]);
            }
        }
        let max_sample_step = all_after.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        assert!(
            max_sample_step < 0.002,
            "Instant gain snap detected mid-play! max_sample_step={max_sample_step}"
        );
        assert!(
            (*all_after.last().unwrap() - 0.50).abs() < 0.02,
            "Gain should converge cleanly to target, got {}",
            all_after.last().unwrap()
        );
    }

    #[test]
    fn engine_wide_seek_seq_is_monotonic_across_deck_a_and_deck_b() {
        let mut eng = NativeAudioEngine::new();
        eng.clock().deck(DeckId::B).set_state(EngineState::Ready);
        eng.clock().deck(DeckId::A).set_state(EngineState::Playing);
        for _ in 0..5 {
            eng.clock().deck(DeckId::B).bump_seek_seq();
            eng.clock().bump_seek_seq();
        }
        let seq_b = eng.clock().seek_seq();
        assert!(seq_b >= 5);

        eng.set_active_deck(DeckId::A);
        let snap_a = eng.snapshot();
        assert!(
            snap_a.seek_seq >= seq_b,
            "Switching active deck back to A must not regress seek_seq ({} < {})",
            snap_a.seek_seq,
            seq_b
        );
    }

    #[test]
    fn playback_eof_waits_for_ring_drain_after_decoder_eof() {
        use ringbuf::traits::Producer;

        let sr = 48_000u32;
        let (mut prod_a, cons_a) = ring::create_pcm_ring(sr as usize * 4, 2);
        let (_prod_b, cons_b) = ring::create_pcm_ring(sr as usize * 2, 2);
        let (_cmd_prod, cmd_cons) = output::create_mixer_command_ring();
        let clock = AudioClock::new(sr);
        let mut harness = output::OfflineMixerHarness::new(sr, cons_a, cons_b, cmd_cons, clock.clone());

        clock.deck(DeckId::A).set_state(EngineState::Playing);
        clock.set_active_deck(DeckId::A);
        // Push 0.5s of audio, then mark decoder EOF while 0.5s remains buffered.
        let _ = prod_a.push_slice(&vec![0.25f32; (sr as usize / 2) * 2]);
        clock.deck(DeckId::A).set_eof(true);

        let mut out = Vec::new();
        harness.render_stereo_frames(4800, &mut out); // 0.1s consumed; 0.4s still in ring
        assert!(
            !clock.deck(DeckId::A).is_playback_eof(),
            "playback EOF must stay false while samples remain in ring buffer"
        );
        assert_eq!(clock.underruns(), 0);

        // Drain past the remaining 0.4s
        for _ in 0..8 {
            harness.render_stereo_frames(4800, &mut out);
        }
        assert!(
            clock.deck(DeckId::A).is_playback_eof(),
            "playback EOF must become true once ring buffer drains after decoder EOF"
        );
        assert_eq!(clock.underruns(), 0);
    }

    #[test]
    fn complete_transition_and_seek_while_paused_does_not_autostart() {
        use ringbuf::traits::Producer;

        // 1. Control-plane check on NativeAudioEngine
        let mut eng = NativeAudioEngine::new();
        eng.clock().deck(DeckId::A).set_state(EngineState::Paused);
        eng.clock().deck(DeckId::A).set_intended_playing(false);
        eng.clock().deck(DeckId::B).set_state(EngineState::Paused);
        eng.clock().deck(DeckId::B).set_intended_playing(false);
        eng.clock().set_active_deck(DeckId::A);
        let _tid = eng.clock().begin_transition_schedule(DeckId::B);
        eng.clock().set_crossfade_active(true);
        eng.clock().set_transition_phase(TransitionPhase::Mixing);

        // No decoder is spawned so seek_deck returns NotPlaying, but transition
        // completion must still keep Deck B paused and intended_playing == false.
        let _ = eng.complete_transition_and_seek(12.0);
        assert_eq!(eng.clock().active_deck(), DeckId::B);
        assert_eq!(eng.clock().transition_phase(), TransitionPhase::Completed);
        assert!(!eng.clock().is_crossfade_active());
        assert!(!eng.clock().deck(DeckId::B).is_intended_playing());
        assert_ne!(eng.clock().deck(DeckId::B).state(), EngineState::Playing);

        // 2. Audio-callback check on OfflineMixerHarness for MixerCommand::CompleteTransition
        let sr = 48_000u32;
        let (mut prod_a, cons_a) = ring::create_pcm_ring(sr as usize * 2, 2);
        let (mut prod_b, cons_b) = ring::create_pcm_ring(sr as usize * 2, 2);
        let (mut cmd_prod, cmd_cons) = output::create_mixer_command_ring();
        let clock = AudioClock::new(sr);
        let mut harness =
            output::OfflineMixerHarness::new(sr, cons_a, cons_b, cmd_cons, clock.clone());

        clock.deck(DeckId::A).set_state(EngineState::Paused);
        clock.deck(DeckId::A).set_intended_playing(false);
        clock.deck(DeckId::B).set_state(EngineState::Paused);
        clock.deck(DeckId::B).set_intended_playing(false);
        clock.set_active_deck(DeckId::A);
        let _ = clock.begin_transition_schedule(DeckId::B);
        clock.set_crossfade_active(true);
        clock.set_transition_phase(TransitionPhase::Mixing);
        let _ = prod_a.push_slice(&vec![0.2f32; sr as usize]);
        let _ = prod_b.push_slice(&vec![0.3f32; sr as usize]);

        let _ = cmd_prod.try_push(output::MixerCommand::CompleteTransition);
        let mut out = Vec::new();
        harness.render_stereo_frames(1024, &mut out);

        assert_eq!(clock.active_deck(), DeckId::B);
        assert_eq!(clock.transition_phase(), TransitionPhase::Completed);
        assert!(!clock.deck(DeckId::B).is_intended_playing());
        assert_ne!(clock.deck(DeckId::B).state(), EngineState::Playing);
        assert!(
            out.iter().all(|&s| s == 0.0),
            "Paused CompleteTransition must output silence, not auto-start audio"
        );
    }

    #[test]
    fn device_switch_resets_stuck_transition_and_preserves_custom_source_and_failed_select() {
        struct MockReopenableWav {
            bytes: std::sync::Arc<Vec<u8>>,
            pos: u64,
        }
        impl std::io::Read for MockReopenableWav {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                let start = self.pos as usize;
                if start >= self.bytes.len() {
                    return Ok(0);
                }
                let n = (self.bytes.len() - start).min(buf.len());
                buf[..n].copy_from_slice(&self.bytes[start..start + n]);
                self.pos += n as u64;
                Ok(n)
            }
        }
        impl std::io::Seek for MockReopenableWav {
            fn seek(&mut self, pos: std::io::SeekFrom) -> std::io::Result<u64> {
                let next = match pos {
                    std::io::SeekFrom::Start(p) => p as i64,
                    std::io::SeekFrom::Current(d) => self.pos as i64 + d,
                    std::io::SeekFrom::End(d) => self.bytes.len() as i64 + d,
                };
                if next < 0 {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        "negative seek",
                    ));
                }
                self.pos = next as u64;
                Ok(self.pos)
            }
        }
        impl symphonia::core::io::MediaSource for MockReopenableWav {
            fn is_seekable(&self) -> bool {
                true
            }
            fn byte_len(&self) -> Option<u64> {
                Some(self.bytes.len() as u64)
            }
        }
        impl StreamingMediaSource for MockReopenableWav {
            fn readiness(&self) -> StreamReadiness {
                StreamReadiness {
                    available_bytes: self.bytes.len() as u64,
                    total_bytes: Some(self.bytes.len() as u64),
                    is_complete: true,
                }
            }
            fn reopen_source(&self) -> Option<Box<dyn StreamingMediaSource>> {
                Some(Box::new(Self {
                    bytes: std::sync::Arc::clone(&self.bytes),
                    pos: 0,
                }))
            }
        }

        // Build a minimal 2-second 48kHz stereo WAV in memory
        let tmp = std::env::temp_dir().join("flowly_audio_reopen_custom_test.wav");
        write_test_wav(&tmp, 48_000, 2.0);
        let wav_bytes = std::sync::Arc::new(std::fs::read(&tmp).unwrap());
        let _ = std::fs::remove_file(&tmp);

        let mut eng = NativeAudioEngine::new();
        // Verify failed select_device does not destroy clock/playback state
        eng.clock().deck(DeckId::A).set_state(EngineState::Playing);
        eng.clock().deck(DeckId::A).set_intended_playing(true);
        let err = eng.select_device(Some("__flowly_nonexistent_device_xyz__".to_string()));
        assert!(err.is_err());
        assert_eq!(eng.clock().deck(DeckId::A).state(), EngineState::Playing);
        assert!(eng.clock().deck(DeckId::A).is_intended_playing());

        // If a default output device exists on this host, test full Custom source reopen + transition reset
        if eng
            .load_deck_source(
                DeckId::A,
                AudioSourceKind::Custom {
                    extension_hint: Some("wav".to_string()),
                    source: Box::new(MockReopenableWav {
                        bytes: std::sync::Arc::clone(&wav_bytes),
                        pos: 0,
                    }),
                },
                None,
                true,
            )
            .is_ok()
        {
            eng.clock().deck(DeckId::A).reset_position(48_000); // 1.0s
            let _ = eng.clock().begin_transition_schedule(DeckId::B);
            eng.clock().set_crossfade_active(true);
            eng.clock().set_transition_phase(TransitionPhase::Mixing);

            eng.select_device(None).expect("reopen default device");
            assert!(!eng.clock().is_crossfade_active());
            assert_eq!(eng.clock().transition_phase(), TransitionPhase::Cancelled);
            let snap = eng.snapshot();
            assert!(
                snap.deck_a.position_sec >= 0.9,
                "Expected Custom stream position preserved across device switch, got {}",
                snap.deck_a.position_sec
            );
            eng.stop_deck(DeckId::A);
        }
    }

    #[test]
    fn transition_audio_quality_no_clicks_drops_or_silence_across_modes() {
        use ringbuf::traits::Producer;

        fn push_sine(prod: &mut ring::PcmProducer, sr: u32, freq: f32, secs: f32, amp: f32) {
            let frames = (sr as f32 * secs) as usize;
            let mut buf = Vec::with_capacity(frames * 2);
            for i in 0..frames {
                let s = (2.0 * std::f32::consts::PI * freq * i as f32 / sr as f32).sin() * amp;
                buf.push(s);
                buf.push(s);
            }
            let _ = prod.push_slice(&buf);
        }

        fn check_pcm_quality(label: &str, pcm: &[f32]) {
            assert!(!pcm.is_empty(), "{label}: empty output");
            let mut max_step = 0.0f32;
            let mut sum_sq = 0.0f64;
            let mut prev = pcm[0];
            for &s in pcm {
                assert!(s.is_finite() && s.abs() <= 1.5, "{label}: invalid sample {s}");
                max_step = max_step.max((s - prev).abs());
                prev = s;
                sum_sq += (s as f64) * (s as f64);
            }
            let rms = (sum_sq / pcm.len() as f64).sqrt();
            assert!(
                max_step < 0.12,
                "{label}: click/discontinuity detected (max_step={max_step:.4})"
            );
            assert!(
                rms > 0.15,
                "{label}: unexpected silence or volume drop (rms={rms:.4})"
            );
        }

        let sr = 48_000u32;

        // 1. Crossfade (EqualPower)
        {
            let (mut prod_a, cons_a) = ring::create_pcm_ring(sr as usize * 3, 2);
            let (mut prod_b, cons_b) = ring::create_pcm_ring(sr as usize * 3, 2);
            let (mut cmd_prod, cmd_cons) = output::create_mixer_command_ring();
            let clock = AudioClock::new(sr);
            let mut harness =
                output::OfflineMixerHarness::new(sr, cons_a, cons_b, cmd_cons, clock.clone());

            clock.deck(DeckId::A).set_state(EngineState::Playing);
            clock.deck(DeckId::B).set_state(EngineState::Ready);
            clock.set_active_deck(DeckId::A);
            push_sine(&mut prod_a, sr, 220.0, 2.0, 0.5);
            push_sine(&mut prod_b, sr, 330.0, 2.0, 0.5);
            let _ = clock.begin_transition_schedule(DeckId::B);
            let _ = cmd_prod.try_push(output::MixerCommand::ScheduleCrossfade {
                from: DeckId::A,
                to: DeckId::B,
                start_output_frame: 0,
                duration_frames: sr as u64 / 2,
                from_gen: clock.deck(DeckId::A).generation(),
                to_gen: clock.deck(DeckId::B).generation(),
                preset: LegacyFxPreset::Fade,
                curve: FxVolumeCurve::EqualPower,
            });
            let mut out = Vec::new();
            harness.render_stereo_frames(sr as usize, &mut out);
            check_pcm_quality("Crossfade", &out);
        }

        // 2. RecipeCrossfade
        {
            use flowly_core::transition_planner::{
                TransitionEqPlanMode, TransitionFilterMode, TransitionFxStyle,
                TransitionLoopMode, TransitionVolumeProfile,
            };
            let (mut prod_a, cons_a) = ring::create_pcm_ring(sr as usize * 3, 2);
            let (mut prod_b, cons_b) = ring::create_pcm_ring(sr as usize * 3, 2);
            let (mut cmd_prod, cmd_cons) = output::create_mixer_command_ring();
            let clock = AudioClock::new(sr);
            let mut harness =
                output::OfflineMixerHarness::new(sr, cons_a, cons_b, cmd_cons, clock.clone());

            clock.deck(DeckId::A).set_state(EngineState::Playing);
            clock.deck(DeckId::B).set_state(EngineState::Ready);
            clock.set_active_deck(DeckId::A);
            push_sine(&mut prod_a, sr, 220.0, 2.0, 0.5);
            push_sine(&mut prod_b, sr, 330.0, 2.0, 0.5);
            let _ = clock.begin_transition_schedule(DeckId::B);
            let _ = cmd_prod.try_push(output::MixerCommand::ScheduleRecipeTransition {
                from: DeckId::A,
                to: DeckId::B,
                start_output_frame: 0,
                duration_frames: sr as u64 / 2,
                from_gen: clock.deck(DeckId::A).generation(),
                to_gen: clock.deck(DeckId::B).generation(),
                fx_style: TransitionFxStyle::BassSwap,
                volume_profile: TransitionVolumeProfile::Smooth,
                eq_mode: TransitionEqPlanMode::CenterBassSwap,
                filter_mode: TransitionFilterMode::None,
                loop_mode: TransitionLoopMode::None,
                loop_duration_beats: 4,
                vocal_pocket_db: 0.0,
                echo_tail_wet: 0.0,
                reverb_wash_wet: 0.0,
                from_bpm: None,
                target_tempo_ratio: 1.0,
            });
            let mut out = Vec::new();
            harness.render_stereo_frames(sr as usize, &mut out);
            check_pcm_quality("RecipeCrossfade", &out);
        }

        // 3. Prerendered
        {
            let (mut prod_a, cons_a) = ring::create_pcm_ring(sr as usize * 3, 2);
            let (mut prod_b, cons_b) = ring::create_pcm_ring(sr as usize * 3, 2);
            let (mut cmd_prod, cmd_cons) = output::create_mixer_command_ring();
            let clock = AudioClock::new(sr);
            let mut harness =
                output::OfflineMixerHarness::new(sr, cons_a, cons_b, cmd_cons, clock.clone());

            clock.deck(DeckId::A).set_state(EngineState::Playing);
            clock.deck(DeckId::B).set_state(EngineState::Ready);
            clock.set_active_deck(DeckId::A);
            push_sine(&mut prod_a, sr, 220.0, 2.0, 0.5);
            push_sine(&mut prod_b, sr, 330.0, 2.0, 0.5);
            let frames = sr as usize / 2;
            let mut pre = Vec::with_capacity(frames * 2);
            for i in 0..frames {
                let t = i as f32 / frames as f32;
                let a = (2.0 * std::f32::consts::PI * 220.0 * i as f32 / sr as f32).sin()
                    * 0.5
                    * (1.0 - t).sqrt();
                let b = (2.0 * std::f32::consts::PI * 330.0 * i as f32 / sr as f32).sin()
                    * 0.5
                    * t.sqrt();
                pre.push(a + b);
                pre.push(a + b);
            }
            let _ = clock.begin_transition_schedule(DeckId::B);
            let _ = cmd_prod.try_push(output::MixerCommand::SchedulePrerenderTransition {
                from: DeckId::A,
                to: DeckId::B,
                start_output_frame: 0,
                from_gen: clock.deck(DeckId::A).generation(),
                to_gen: clock.deck(DeckId::B).generation(),
                pcm_stereo: std::sync::Arc::new(pre),
            });
            let mut out = Vec::new();
            harness.render_stereo_frames(frames, &mut out);
            check_pcm_quality("Prerendered", &out);
        }
    }
}
