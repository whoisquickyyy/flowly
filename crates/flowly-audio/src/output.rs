use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, Stream, StreamConfig};

use crate::clock::{AudioClock, EngineState};
use crate::fx_hook::TransitionFxStage;
use crate::ring::{drain_consumer, pop_interleaved_or_silence, PcmConsumer};
use crate::EngineError;

#[derive(Debug, Clone)]
pub struct AudioDeviceInfo {
    pub name: String,
    pub is_default: bool,
}

pub struct OutputStreamHandle {
    _stream: Stream,
    pub sample_rate: u32,
    pub channels: u16,
}

pub fn list_output_devices() -> Result<Vec<AudioDeviceInfo>, EngineError> {
    let host = cpal::default_host();
    let default_name = host
        .default_output_device()
        .and_then(|d| d.description().ok())
        .map(|d| d.name().to_string());
    let devices = host
        .output_devices()
        .map_err(|e| EngineError::Device(e.to_string()))?;

    let mut result = Vec::new();
    for dev in devices {
        if let Ok(desc) = dev.description() {
            let name = desc.name().to_string();
            let is_default = default_name.as_deref() == Some(name.as_str());
            result.push(AudioDeviceInfo { name, is_default });
        }
    }
    Ok(result)
}

pub fn default_output_sample_rate() -> Result<u32, EngineError> {
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or_else(|| EngineError::Device("No default audio output device".to_string()))?;
    let cfg = device
        .default_output_config()
        .map_err(|e| EngineError::Device(e.to_string()))?;
    Ok(cfg.sample_rate().max(1))
}

/// Open a CPAL output stream whose realtime callback is strictly allocation-free,
/// lock-free, I/O-free, and IPC-free.
pub fn open_output_stream(
    mut consumer: PcmConsumer,
    clock: AudioClock,
    mut fx_stage: Box<dyn TransitionFxStage>,
    eof_flag: Arc<AtomicBool>,
) -> Result<OutputStreamHandle, EngineError> {
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or_else(|| EngineError::Device("No default audio output device".to_string()))?;

    let supported = device
        .default_output_config()
        .map_err(|e| EngineError::Device(e.to_string()))?;

    let sample_rate = supported.sample_rate().max(1);
    let device_channels = supported.channels().max(1);
    let sample_format = supported.sample_format();

    clock.set_sample_rate(sample_rate);

    let config = StreamConfig {
        channels: device_channels,
        sample_rate: supported.sample_rate(),
        buffer_size: cpal::BufferSize::Default,
    };

    let mut last_clear_seq = clock.clear_ring_seq();
    // Pre-allocated scratch buffer for stereo -> multi-channel adaptation without callback allocations.
    let mut stereo_scratch = [0.0f32; 8192];

    let err_fn = |_err| {
        // Realtime error callback: intentionally no allocation / I/O.
    };

    let stream = match sample_format {
        SampleFormat::F32 => device.build_output_stream(
            &config,
            move |output: &mut [f32], _| {
                process_f32_callback(
                    output,
                    device_channels,
                    sample_rate,
                    &mut consumer,
                    &clock,
                    fx_stage.as_mut(),
                    &eof_flag,
                    &mut last_clear_seq,
                    &mut stereo_scratch,
                );
            },
            err_fn,
            None,
        ),
        SampleFormat::I16 => device.build_output_stream(
            &config,
            move |output: &mut [i16], _| {
                let mut f32_tmp = [0.0f32; 8192];
                let mut offset = 0;
                while offset < output.len() {
                    let chunk = (output.len() - offset).min(f32_tmp.len());
                    process_f32_callback(
                        &mut f32_tmp[..chunk],
                        device_channels,
                        sample_rate,
                        &mut consumer,
                        &clock,
                        fx_stage.as_mut(),
                        &eof_flag,
                        &mut last_clear_seq,
                        &mut stereo_scratch,
                    );
                    for i in 0..chunk {
                        let clamped = f32_tmp[i].clamp(-1.0, 1.0);
                        output[offset + i] = (clamped * i16::MAX as f32) as i16;
                    }
                    offset += chunk;
                }
            },
            err_fn,
            None,
        ),
        other => {
            return Err(EngineError::Output(format!(
                "Unsupported output sample format: {other:?}"
            )));
        }
    }
    .map_err(|e| EngineError::Output(e.to_string()))?;

    stream
        .play()
        .map_err(|e| EngineError::Output(e.to_string()))?;

    Ok(OutputStreamHandle {
        _stream: stream,
        sample_rate,
        channels: device_channels,
    })
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn process_f32_callback(
    output: &mut [f32],
    device_channels: u16,
    sample_rate: u32,
    consumer: &mut PcmConsumer,
    clock: &AudioClock,
    fx_stage: &mut dyn TransitionFxStage,
    eof_flag: &AtomicBool,
    last_clear_seq: &mut u64,
    stereo_scratch: &mut [f32; 8192],
) {
    clock.record_callback();

    let current_clear = clock.clear_ring_seq();
    if current_clear != *last_clear_seq {
        drain_consumer(consumer);
        fx_stage.reset();
        *last_clear_seq = current_clear;
    }

    if clock.state() != EngineState::Playing {
        output.fill(0.0);
        return;
    }

    let ch = device_channels as usize;
    if ch == 2 {
        let (read_samples, had_underrun) = pop_interleaved_or_silence(consumer, output);
        let frames_read = (read_samples / 2) as u64;
        if frames_read > 0 {
            let pos = clock.position_sec();
            fx_stage.process_interleaved(output, sample_rate, 2, pos);
            clock.record_frames_consumed(frames_read);
        }
        if had_underrun && !eof_flag.load(Ordering::Acquire) {
            clock.record_underrun();
        }
        return;
    }

    // Non-stereo output device adaptation using fixed stack/pre-allocated scratch (0 heap allocations).
    let total_frames = output.len() / ch.max(1);
    let max_stereo_frames = stereo_scratch.len() / 2;
    let mut frame_offset = 0;
    while frame_offset < total_frames {
        let batch_frames = (total_frames - frame_offset).min(max_stereo_frames);
        let stereo_slice = &mut stereo_scratch[..batch_frames * 2];
        let (read_samples, had_underrun) = pop_interleaved_or_silence(consumer, stereo_slice);
        let frames_read = (read_samples / 2) as u64;
        if frames_read > 0 {
            let pos = clock.position_sec();
            fx_stage.process_interleaved(stereo_slice, sample_rate, 2, pos);
            clock.record_frames_consumed(frames_read);
        }
        if had_underrun && !eof_flag.load(Ordering::Acquire) {
            clock.record_underrun();
        }
        for f in 0..batch_frames {
            let l = stereo_slice[f * 2];
            let r = stereo_slice[f * 2 + 1];
            let dst = (frame_offset + f) * ch;
            if ch == 1 {
                output[dst] = 0.5 * (l + r);
            } else {
                output[dst] = l;
                output[dst + 1] = r;
                for c in 2..ch {
                    output[dst + c] = 0.0;
                }
            }
        }
        frame_offset += batch_frames;
    }
}
