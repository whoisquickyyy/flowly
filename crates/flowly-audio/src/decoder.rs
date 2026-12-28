use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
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

use crate::clock::{AudioClock, DeckId, EngineState};
use crate::resample::AudioResampler;
use crate::ring::{push_interleaved, PcmProducer};
use crate::source::{open_media_source, AudioSourceKind};
use crate::EngineError;

const NO_PENDING_SEEK: u64 = u64::MAX;
const PREBUFFER_FRAMES: usize = 8192;

#[derive(Debug, Clone)]
pub struct TrackMediaInfo {
    pub sample_rate: u32,
    pub channels: u16,
    pub duration_sec: f64,
}

pub struct DecoderHandle {
    stop_flag: Arc<AtomicBool>,
    seek_ms: Arc<AtomicU64>,
    seek_resume_playing: Arc<AtomicBool>,
    target_sample_rate: Arc<AtomicU32>,
    join: Option<JoinHandle<PcmProducer>>,
}

impl DecoderHandle {
    pub fn request_seek(&self, position_sec: f64, resume_playing: bool) {
        let ms = (position_sec.max(0.0) * 1000.0).round() as u64;
        self.seek_resume_playing
            .store(resume_playing, Ordering::Release);
        self.seek_ms.store(ms, Ordering::Release);
    }

    pub fn set_target_sample_rate(&self, sample_rate: u32) {
        self.target_sample_rate
            .store(sample_rate.max(1), Ordering::Release);
    }

    pub fn stop(&mut self) -> Option<PcmProducer> {
        self.stop_flag.store(true, Ordering::Release);
        self.join.take().and_then(|j| j.join().ok())
    }
}

impl Drop for DecoderHandle {
    fn drop(&mut self) {
        let _ = self.stop();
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

pub fn spawn_source_decoder(
    deck: DeckId,
    source_kind: AudioSourceKind,
    device_sample_rate: u32,
    mut producer: PcmProducer,
    clock: AudioClock,
    start_playing: bool,
) -> Result<(TrackMediaInfo, DecoderHandle), EngineError> {
    let (media_source, ext_hint) = open_media_source(source_kind)?;
    let mut hint = Hint::new();
    if let Some(ext) = ext_hint.as_deref() {
        hint.with_extension(ext);
    }

    let mss = MediaSourceStream::new(media_source, Default::default());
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
    let time_base = codec_params.time_base;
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
    let seek_resume_playing = Arc::new(AtomicBool::new(start_playing));
    let target_sample_rate = Arc::new(AtomicU32::new(device_sample_rate.max(1)));

    let stop_clone = Arc::clone(&stop_flag);
    let seek_clone = Arc::clone(&seek_ms);
    let seek_resume_clone = Arc::clone(&seek_resume_playing);
    let target_rate_clone = Arc::clone(&target_sample_rate);

    {
        let dc = clock.deck(deck);
        dc.set_eof(false);
        dc.set_playback_eof(false);
        dc.set_state(EngineState::Buffering);
    }

    let join = thread::Builder::new()
        .name(format!("flowly-decoder-{deck:?}"))
        .spawn(move || {
            let mut format = format;
            let mut decoder = decoder;
            let mut sample_buf: Option<SampleBuffer<f32>> = None;
            let mut stereo_buf = Vec::with_capacity(8192);
            let mut resampled_buf = Vec::with_capacity(8192);
            let mut current_dst_rate = target_rate_clone.load(Ordering::Acquire);
            let mut resampler = AudioResampler::new(src_sample_rate, current_dst_rate);
            let mut buffering_target_state = if start_playing {
                EngineState::Playing
            } else {
                EngineState::Ready
            };
            let mut eof_error_logged = false;

            while !stop_clone.load(Ordering::Acquire) {
                let base_dst_rate = target_rate_clone.load(Ordering::Acquire);
                if base_dst_rate != current_dst_rate {
                    current_dst_rate = base_dst_rate;
                    resampler = AudioResampler::new(src_sample_rate, current_dst_rate);
                }

                let pending_seek = seek_clone.swap(NO_PENDING_SEEK, Ordering::AcqRel);
                if pending_seek != NO_PENDING_SEEK {
                    let seek_sec = pending_seek as f64 / 1000.0;
                    let resume_playing = seek_resume_clone.load(Ordering::Acquire);
                    let dc = clock.deck(deck);
                    dc.set_state(EngineState::Buffering);
                    dc.set_eof(false);
                    dc.set_playback_eof(false);
                    let clear_seq = dc.request_ring_clear();
                    buffering_target_state = if resume_playing {
                        EngineState::Playing
                    } else {
                        EngineState::Ready
                    };

                    let target_time =
                        Time::new(seek_sec.floor() as u64, seek_sec - seek_sec.floor());
                    let seek_res = format
                        .seek(
                            SeekMode::Accurate,
                            SeekTo::Time {
                                time: target_time,
                                track_id: Some(track_id),
                            },
                        )
                        .or_else(|err| {
                            eprintln!(
                                "[flowly-audio] accurate seek to {seek_sec:.2}s on {deck:?} failed ({err}), retrying coarse"
                            );
                            format.seek(
                                SeekMode::Coarse,
                                SeekTo::Time {
                                    time: target_time,
                                    track_id: Some(track_id),
                                },
                            )
                        });
                    match seek_res {
                        Ok(seeked) => {
                            eof_error_logged = false;
                            decoder.reset();
                            resampler.reset();
                            let actual_sec = time_base
                                .map(|tb| {
                                    let t = tb.calc_time(seeked.actual_ts);
                                    t.seconds as f64 + t.frac
                                })
                                .filter(|s| s.is_finite() && *s >= 0.0)
                                .unwrap_or(seek_sec);
                            let frame_offset =
                                (actual_sec * base_dst_rate as f64).round() as u64;
                            dc.reset_position(frame_offset);
                            dc.bump_generation();
                        }
                        Err(err) => {
                            eprintln!(
                                "[flowly-audio] seek to {seek_sec:.2}s on {deck:?} failed: {err}"
                            );
                        }
                    }
                    // Wait for the realtime callback to acknowledge draining stale PCM
                    // before pushing new seeked samples (eliminates post-seek underrun).
                    let ack_wait_start = std::time::Instant::now();
                    while dc.clear_ack_seq() < clear_seq
                        && !stop_clone.load(Ordering::Acquire)
                        && ack_wait_start.elapsed() < Duration::from_millis(50)
                    {
                        thread::sleep(Duration::from_millis(1));
                    }
                }

                if producer.vacant_len() < 4096 {
                    let dc = clock.deck(deck);
                    let total = (producer.occupied_len() + producer.vacant_len()).max(1) as f32;
                    dc.set_buffer_fill_ratio(producer.occupied_len() as f32 / total);
                    if dc.state() == EngineState::Buffering {
                        dc.set_state(buffering_target_state);
                    }
                    thread::sleep(Duration::from_millis(8));
                    continue;
                }

                let packet = match format.next_packet() {
                    Ok(p) => {
                        eof_error_logged = false;
                        p
                    }
                    Err(SymphoniaError::ResetRequired) => {
                        decoder.reset();
                        resampler.reset();
                        continue;
                    }
                    Err(SymphoniaError::IoError(ref err))
                        if err.kind() == std::io::ErrorKind::UnexpectedEof =>
                    {
                        let dc = clock.deck(deck);
                        dc.set_eof(true);
                        if dc.state() == EngineState::Buffering {
                            dc.set_state(buffering_target_state);
                        }
                        thread::sleep(Duration::from_millis(30));
                        continue;
                    }
                    Err(err) => {
                        if !eof_error_logged {
                            eof_error_logged = true;
                            eprintln!("[flowly-audio] decoder packet error on {deck:?}: {err}");
                        }
                        let dc = clock.deck(deck);
                        dc.set_eof(true);
                        if dc.state() == EngineState::Buffering {
                            dc.set_state(buffering_target_state);
                        }
                        thread::sleep(Duration::from_millis(30));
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

                        let dc = clock.deck(deck);
                        let total = (producer.occupied_len() + producer.vacant_len()).max(1) as f32;
                        dc.set_buffer_fill_ratio(producer.occupied_len() as f32 / total);
                        if dc.state() == EngineState::Buffering
                            && producer.occupied_len() >= PREBUFFER_FRAMES * 2
                        {
                            dc.set_state(buffering_target_state);
                        }

                        if offset < resampled_buf.len() {
                            thread::sleep(Duration::from_millis(6));
                        }
                    }
                }
            }
            producer
        })
        .map_err(|e| EngineError::Output(e.to_string()))?;

    Ok((
        info,
        DecoderHandle {
            stop_flag,
            seek_ms,
            seek_resume_playing,
            target_sample_rate,
            join: Some(join),
        },
    ))
}
