use std::fs::File;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use ringbuf::traits::Observer;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatOptions, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;

use crate::clock::AudioClock;
use crate::ring::{push_interleaved, PcmProducer};
use crate::EngineError;

const NO_PENDING_SEEK: u64 = u64::MAX;

#[derive(Debug, Clone)]
pub struct TrackMediaInfo {
    pub sample_rate: u32,
    pub channels: u16,
    pub duration_sec: f64,
}

pub struct DecoderHandle {
    stop_flag: Arc<AtomicBool>,
    seek_ms: Arc<AtomicU64>,
    eof_flag: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl DecoderHandle {
    pub fn request_seek(&self, position_sec: f64) {
        let ms = (position_sec.max(0.0) * 1000.0).round() as u64;
        self.eof_flag.store(false, Ordering::Release);
        self.seek_ms.store(ms, Ordering::Release);
    }

    pub fn is_eof(&self) -> bool {
        self.eof_flag.load(Ordering::Acquire)
    }

    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Drop for DecoderHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

struct LinearStereoResampler {
    src_rate: u32,
    dst_rate: u32,
    phase: f64,
    prev_l: f32,
    prev_r: f32,
    has_prev: bool,
}

impl LinearStereoResampler {
    fn new(src_rate: u32, dst_rate: u32) -> Self {
        Self {
            src_rate: src_rate.max(1),
            dst_rate: dst_rate.max(1),
            phase: 0.0,
            prev_l: 0.0,
            prev_r: 0.0,
            has_prev: false,
        }
    }

    fn reset(&mut self) {
        self.phase = 0.0;
        self.prev_l = 0.0;
        self.prev_r = 0.0;
        self.has_prev = false;
    }

    fn process(&mut self, input_stereo: &[f32], out_stereo: &mut Vec<f32>) {
        out_stereo.clear();
        if input_stereo.len() < 2 {
            return;
        }
        if self.src_rate == self.dst_rate {
            out_stereo.extend_from_slice(input_stereo);
            return;
        }

        let in_frames = input_stereo.len() / 2;
        let step = self.src_rate as f64 / self.dst_rate as f64;

        if !self.has_prev {
            self.prev_l = input_stereo[0];
            self.prev_r = input_stereo[1];
            self.has_prev = true;
        }

        while self.phase < in_frames as f64 {
            let idx = self.phase.floor() as isize;
            let frac = (self.phase - idx as f64) as f32;
            let (l0, r0, l1, r1) = if idx <= 0 {
                (self.prev_l, self.prev_r, input_stereo[0], input_stereo[1])
            } else {
                let i0 = ((idx as usize) - 1).min(in_frames - 1) * 2;
                let i1 = (idx as usize).min(in_frames - 1) * 2;
                (
                    input_stereo[i0],
                    input_stereo[i0 + 1],
                    input_stereo[i1],
                    input_stereo[i1 + 1],
                )
            };
            out_stereo.push(l0 + (l1 - l0) * frac);
            out_stereo.push(r0 + (r1 - r0) * frac);
            self.phase += step;
        }

        self.phase -= in_frames as f64;
        let last = (in_frames - 1) * 2;
        self.prev_l = input_stereo[last];
        self.prev_r = input_stereo[last + 1];
    }
}

fn to_interleaved_stereo(raw: &[f32], src_channels: usize, stereo_buf: &mut Vec<f32>) {
    stereo_buf.clear();
    match src_channels {
        0 => {}
        1 => {
            stereo_buf.reserve(raw.len() * 2);
            for &s in raw {
                stereo_buf.push(s);
                stereo_buf.push(s);
            }
        }
        2 => {
            stereo_buf.extend_from_slice(raw);
        }
        ch => {
            let frames = raw.len() / ch;
            stereo_buf.reserve(frames * 2);
            for f in 0..frames {
                let base = f * ch;
                stereo_buf.push(raw[base]);
                stereo_buf.push(raw[base + 1]);
            }
        }
    }
}

pub fn spawn_file_decoder(
    path: &Path,
    device_sample_rate: u32,
    mut producer: PcmProducer,
    clock: AudioClock,
) -> Result<(TrackMediaInfo, DecoderHandle), EngineError> {
    let file = File::open(path).map_err(|e| EngineError::Io(e.to_string()))?;
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }

    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions {
                enable_gapless: true,
                ..Default::default()
            },
            &MetadataOptions::default(),
        )
        .map_err(|e| EngineError::Decode(e.to_string()))?;

    let format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or_else(|| EngineError::Decode("No supported audio track found".to_string()))?;

    let track_id = track.id;
    let codec_params = track.codec_params.clone();
    let src_sample_rate = codec_params.sample_rate.unwrap_or(device_sample_rate).max(1);
    let src_channels = codec_params
        .channels
        .map(|c| c.count() as u16)
        .unwrap_or(2)
        .max(1);
    let duration_sec = match (codec_params.n_frames, codec_params.time_base) {
        (Some(n_frames), Some(tb)) => {
            let t = tb.calc_time(n_frames);
            t.seconds as f64 + t.frac
        }
        (Some(n_frames), None) => n_frames as f64 / src_sample_rate as f64,
        _ => 0.0,
    };

    let decoder = symphonia::default::get_codecs()
        .make(&codec_params, &DecoderOptions::default())
        .map_err(|e| EngineError::Decode(e.to_string()))?;

    let info = TrackMediaInfo {
        sample_rate: src_sample_rate,
        channels: src_channels,
        duration_sec,
    };

    let stop_flag = Arc::new(AtomicBool::new(false));
    let seek_ms = Arc::new(AtomicU64::new(NO_PENDING_SEEK));
    let eof_flag = Arc::new(AtomicBool::new(false));

    let stop_clone = Arc::clone(&stop_flag);
    let seek_clone = Arc::clone(&seek_ms);
    let eof_clone = Arc::clone(&eof_flag);

    let join = thread::Builder::new()
        .name("flowly-audio-decoder".to_string())
        .spawn(move || {
            let mut format = format;
            let mut decoder = decoder;
            let mut sample_buf: Option<SampleBuffer<f32>> = None;
            let mut stereo_buf = Vec::with_capacity(8192);
            let mut resampled_buf = Vec::with_capacity(8192);
            let mut resampler = LinearStereoResampler::new(src_sample_rate, device_sample_rate);

            while !stop_clone.load(Ordering::Acquire) {
                let pending_seek = seek_clone.swap(NO_PENDING_SEEK, Ordering::AcqRel);
                if pending_seek != NO_PENDING_SEEK {
                    let seek_sec = pending_seek as f64 / 1000.0;
                    let target_time = Time::new(
                        seek_sec.floor() as u64,
                        seek_sec - seek_sec.floor(),
                    );
                    if format
                        .seek(
                            SeekMode::Accurate,
                            SeekTo::Time {
                                time: target_time,
                                track_id: Some(track_id),
                            },
                        )
                        .is_ok()
                    {
                        decoder.reset();
                        resampler.reset();
                        clock.request_ring_clear();
                        let frame_offset = (seek_sec * device_sample_rate as f64).round() as u64;
                        clock.reset_position(frame_offset);
                        clock.bump_generation();
                    }
                    eof_clone.store(false, Ordering::Release);
                    // Brief pause so the audio callback processes `clear_ring_seq` before new samples arrive.
                    thread::sleep(Duration::from_millis(5));
                }

                if producer.vacant_len() < 4096 {
                    thread::sleep(Duration::from_millis(2));
                    continue;
                }

                let packet = match format.next_packet() {
                    Ok(p) => p,
                    Err(SymphoniaError::ResetRequired) => {
                        decoder.reset();
                        resampler.reset();
                        continue;
                    }
                    Err(SymphoniaError::IoError(ref err))
                        if err.kind() == std::io::ErrorKind::UnexpectedEof =>
                    {
                        eof_clone.store(true, Ordering::Release);
                        thread::sleep(Duration::from_millis(10));
                        continue;
                    }
                    Err(_) => {
                        eof_clone.store(true, Ordering::Release);
                        thread::sleep(Duration::from_millis(10));
                        continue;
                    }
                };

                if packet.track_id() != track_id {
                    continue;
                }

                let decoded = match decoder.decode(&packet) {
                    Ok(d) => d,
                    Err(SymphoniaError::DecodeError(_)) => continue,
                    Err(SymphoniaError::ResetRequired) => {
                        decoder.reset();
                        resampler.reset();
                        continue;
                    }
                    Err(_) => break,
                };

                let spec = *decoded.spec();
                let frames = decoded.frames();
                if frames == 0 {
                    continue;
                }

                let need_realloc = sample_buf
                    .as_ref()
                    .map(|b| b.capacity() < frames * spec.channels.count())
                    .unwrap_or(true);
                if need_realloc {
                    sample_buf = Some(SampleBuffer::<f32>::new(frames as u64, spec));
                }

                if let Some(buf) = sample_buf.as_mut() {
                    buf.copy_interleaved_ref(decoded);
                    to_interleaved_stereo(buf.samples(), spec.channels.count(), &mut stereo_buf);
                    resampler.process(&stereo_buf, &mut resampled_buf);

                    let mut offset = 0;
                    while offset < resampled_buf.len() && !stop_clone.load(Ordering::Acquire) {
                        if seek_clone.load(Ordering::Acquire) != NO_PENDING_SEEK {
                            break;
                        }
                        let pushed = push_interleaved(&mut producer, &resampled_buf[offset..]);
                        offset += pushed;
                        if offset < resampled_buf.len() {
                            thread::sleep(Duration::from_millis(2));
                        }
                    }
                }
            }
        })
        .map_err(|e| EngineError::Output(e.to_string()))?;

    Ok((
        info,
        DecoderHandle {
            stop_flag,
            seek_ms,
            eof_flag,
            join: Some(join),
        },
    ))
}
