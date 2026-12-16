pub mod clock;
pub mod decoder;
pub mod engine;
pub mod fx_hook;
pub mod output;
pub mod ring;

pub use clock::{AudioClock, EngineState};
pub use decoder::TrackMediaInfo;
pub use engine::{NativeAudioEngine, PlaybackSnapshot, DEFAULT_RING_CAPACITY_FRAMES};
pub use fx_hook::{NoopTransitionFxStage, TransitionFxStage};
pub use output::AudioDeviceInfo;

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
    fn audio_clock_tracks_position_seek_and_generation() {
        let clock = AudioClock::new(48_000);
        assert_eq!(clock.state(), EngineState::Stopped);
        clock.set_state(EngineState::Playing);
        clock.record_frames_consumed(24_000);
        assert!((clock.position_sec() - 0.5).abs() < 1e-6);

        let g1 = clock.generation();
        let g2 = clock.bump_generation();
        assert_eq!(g2, g1 + 1);
        clock.reset_position(48_000 * 10);
        assert!((clock.position_sec() - 10.0).abs() < 1e-6);
    }

    #[test]
    fn decoder_streams_and_seeks_local_wav() {
        let tmp = std::env::temp_dir().join("flowly_audio_test_sine.wav");
        write_test_wav(&tmp, 44_100, 1.5);

        let (prod, mut cons) = create_pcm_ring(48_000 * 2, 2);
        let clock = AudioClock::new(48_000);
        let (info, mut dec) =
            crate::decoder::spawn_file_decoder(&tmp, 48_000, prod, clock.clone()).unwrap();
        assert_eq!(info.sample_rate, 44_100);
        assert_eq!(info.channels, 2);
        assert!((info.duration_sec - 1.5).abs() < 0.05);

        std::thread::sleep(std::time::Duration::from_millis(60));
        let mut out = [0.0f32; 512];
        let (read, _) = pop_interleaved_or_silence(&mut cons, &mut out);
        assert!(read > 0);

        dec.request_seek(0.75);
        std::thread::sleep(std::time::Duration::from_millis(60));
        assert!(clock.generation() >= 2);

        dec.stop();
        let _ = std::fs::remove_file(&tmp);
    }
}
