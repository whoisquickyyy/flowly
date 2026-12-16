use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::clock::{AudioClock, EngineState};
use crate::decoder::{spawn_file_decoder, DecoderHandle, TrackMediaInfo};
use crate::fx_hook::{NoopTransitionFxStage, TransitionFxStage};
use crate::output::{
    default_output_sample_rate, list_output_devices, open_output_stream, AudioDeviceInfo,
    OutputStreamHandle,
};
use crate::ring::create_pcm_ring;
use crate::EngineError;

/// Default bounded ring capacity: 4 seconds of stereo audio @ 48 kHz (~1.5 MB).
pub const DEFAULT_RING_CAPACITY_FRAMES: usize = 48_000 * 4;

#[derive(Debug, Clone)]
pub struct PlaybackSnapshot {
    pub state: EngineState,
    pub position_sec: f64,
    pub duration_sec: f64,
    pub sample_rate: u32,
    pub underrun_count: u64,
    pub callback_count: u64,
    pub generation: u64,
    pub eof: bool,
}

pub struct NativeAudioEngine {
    clock: AudioClock,
    output: Option<OutputStreamHandle>,
    decoder: Option<DecoderHandle>,
    media_info: Option<TrackMediaInfo>,
    ring_capacity_frames: usize,
    eof_flag: Arc<AtomicBool>,
}

impl NativeAudioEngine {
    pub fn new() -> Self {
        Self {
            clock: AudioClock::new(48_000),
            output: None,
            decoder: None,
            media_info: None,
            ring_capacity_frames: DEFAULT_RING_CAPACITY_FRAMES,
            eof_flag: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn list_devices(&self) -> Result<Vec<AudioDeviceInfo>, EngineError> {
        list_output_devices()
    }

    pub fn clock(&self) -> &AudioClock {
        &self.clock
    }

    pub fn play_file(&mut self, path: &Path) -> Result<TrackMediaInfo, EngineError> {
        self.play_file_with_fx(path, Box::new(NoopTransitionFxStage))
    }

    pub fn play_file_with_fx(
        &mut self,
        path: &Path,
        fx_stage: Box<dyn TransitionFxStage>,
    ) -> Result<TrackMediaInfo, EngineError> {
        self.stop();

        let device_rate = default_output_sample_rate().unwrap_or(48_000);
        let (producer, consumer) = create_pcm_ring(self.ring_capacity_frames, 2);

        self.clock.reset_position(0);
        self.clock.reset_counters();
        self.clock.bump_generation();
        self.eof_flag.store(false, Ordering::Release);

        let (info, decoder) = spawn_file_decoder(path, device_rate, producer, self.clock.clone())?;
        // Pre-buffer briefly so initial CPAL callback doesn't see an empty ring.
        std::thread::sleep(std::time::Duration::from_millis(25));

        let output = open_output_stream(
            consumer,
            self.clock.clone(),
            fx_stage,
            Arc::clone(&self.eof_flag),
        )?;

        self.clock.set_state(EngineState::Playing);
        self.media_info = Some(info.clone());
        self.decoder = Some(decoder);
        self.output = Some(output);

        Ok(info)
    }

    pub fn pause(&self) {
        if self.clock.state() == EngineState::Playing {
            self.clock.set_state(EngineState::Paused);
        }
    }

    pub fn resume(&self) {
        if self.clock.state() == EngineState::Paused {
            self.clock.set_state(EngineState::Playing);
        }
    }

    pub fn seek(&mut self, position_sec: f64) -> Result<(), EngineError> {
        let Some(decoder) = self.decoder.as_ref() else {
            return Err(EngineError::NotPlaying);
        };
        let clamped = if let Some(info) = &self.media_info {
            if info.duration_sec > 0.0 {
                position_sec.clamp(0.0, info.duration_sec)
            } else {
                position_sec.max(0.0)
            }
        } else {
            position_sec.max(0.0)
        };
        decoder.request_seek(clamped);
        Ok(())
    }

    pub fn stop(&mut self) {
        self.clock.set_state(EngineState::Stopped);
        self.clock.request_ring_clear();
        self.output.take();
        if let Some(mut dec) = self.decoder.take() {
            dec.stop();
        }
        self.media_info = None;
        self.clock.reset_position(0);
    }

    pub fn snapshot(&self) -> PlaybackSnapshot {
        let eof = self
            .decoder
            .as_ref()
            .map(|d| d.is_eof())
            .unwrap_or(false);
        PlaybackSnapshot {
            state: self.clock.state(),
            position_sec: self.clock.position_sec(),
            duration_sec: self.media_info.as_ref().map(|m| m.duration_sec).unwrap_or(0.0),
            sample_rate: self.clock.sample_rate(),
            underrun_count: self.clock.underruns(),
            callback_count: self.clock.callbacks(),
            generation: self.clock.generation(),
            eof,
        }
    }
}

impl Default for NativeAudioEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for NativeAudioEngine {
    fn drop(&mut self) {
        self.stop();
    }
}
