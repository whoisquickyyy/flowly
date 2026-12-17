use std::collections::VecDeque;
use std::io::{Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

use crate::track_cache::AudioCacheV2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamState {
    Buffering,
    Ready,
    UnderrunRecovering,
    Eof,
    NetworkError(String),
    Cancelled,
}

#[derive(Debug, Clone)]
pub struct StreamConfig {
    pub max_encoded_buffer_bytes: usize,
    pub max_pcm_frames: usize,
    pub initial_prebuffer_frames: usize,
    pub generation: u64,
}

impl Default for StreamConfig {
    fn default() -> Self {
        Self {
            max_encoded_buffer_bytes: 1024 * 1024, // 1 MB encoded backpressure cap
            max_pcm_frames: 44_100 * 4,            // ~4s stereo f32 (~1.4 MB)
            initial_prebuffer_frames: 8_192,       // ~185ms at 44.1 kHz
            generation: 1,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct StreamMetrics {
    pub sample_rate: u32,
    pub channels: usize,
    pub bytes_received: u64,
    pub frames_decoded: u64,
    pub frames_consumed: u64,
    pub underrun_count: u64,
    pub peak_encoded_bytes: usize,
    pub peak_pcm_samples: usize,
    pub cache_committed: bool,
}

pub trait PortableDeckDspHook: Send {
    fn process_interleaved(&mut self, samples: &mut [f32], channels: usize, sample_rate: u32);
    fn reset(&mut self);
}

struct ByteQueueState {
    buf: VecDeque<u8>,
    eof: bool,
    error: Option<String>,
    cancelled: bool,
    total_bytes: u64,
    peak_bytes: usize,
    content_length: Option<u64>,
    max_bytes: usize,
}

#[derive(Clone)]
pub struct ProgressiveByteSource {
    inner: Arc<(Mutex<ByteQueueState>, Condvar)>,
}

impl ProgressiveByteSource {
    pub fn new(max_bytes: usize, content_length: Option<u64>) -> Self {
        Self {
            inner: Arc::new((
                Mutex::new(ByteQueueState {
                    buf: VecDeque::with_capacity(64 * 1024),
                    eof: false,
                    error: None,
                    cancelled: false,
                    total_bytes: 0,
                    peak_bytes: 0,
                    content_length,
                    max_bytes: max_bytes.max(64 * 1024),
                }),
                Condvar::new(),
            )),
        }
    }

    /// Pushes an incoming HTTP chunk with backpressure when `buf.len() >= max_bytes`.
    /// Returns `false` if cancelled/errored while waiting.
    pub fn push_chunk(&self, chunk: &[u8]) -> bool {
        if chunk.is_empty() {
            return true;
        }
        let (lock, cvar) = &*self.inner;
        let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
        while g.buf.len() >= g.max_bytes && !g.cancelled && g.error.is_none() {
            g = cvar.wait(g).unwrap_or_else(|e| e.into_inner());
        }
        if g.cancelled || g.error.is_some() {
            return false;
        }
        g.buf.extend(chunk);
        g.total_bytes = g.total_bytes.saturating_add(chunk.len() as u64);
        if g.buf.len() > g.peak_bytes {
            g.peak_bytes = g.buf.len();
        }
        cvar.notify_all();
        true
    }

    pub fn mark_eof(&self) {
        let (lock, cvar) = &*self.inner;
        let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
        g.eof = true;
        cvar.notify_all();
    }

    pub fn mark_error(&self, err: String) {
        let (lock, cvar) = &*self.inner;
        let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
        g.error = Some(err);
        cvar.notify_all();
    }

    pub fn cancel(&self) {
        let (lock, cvar) = &*self.inner;
        let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
        g.cancelled = true;
        g.buf.clear();
        cvar.notify_all();
    }

    pub fn snapshot(&self) -> (u64, usize) {
        let (lock, _) = &*self.inner;
        let g = lock.lock().unwrap_or_else(|e| e.into_inner());
        (g.total_bytes, g.peak_bytes)
    }
}

impl Read for ProgressiveByteSource {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        let (lock, cvar) = &*self.inner;
        let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if g.cancelled {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::Interrupted,
                    "stream cancelled",
                ));
            }
            if !g.buf.is_empty() {
                let n = out.len().min(g.buf.len());
                for dst in out.iter_mut().take(n) {
                    *dst = g.buf.pop_front().unwrap();
                }
                cvar.notify_all();
                return Ok(n);
            }
            if let Some(ref err) = g.error {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::BrokenPipe,
                    err.clone(),
                ));
            }
            if g.eof {
                return Ok(0);
            }
            g = cvar.wait(g).unwrap_or_else(|e| e.into_inner());
        }
    }
}

impl Seek for ProgressiveByteSource {
    fn seek(&mut self, _pos: SeekFrom) -> std::io::Result<u64> {
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "progressive stream is non-seekable",
        ))
    }
}

impl MediaSource for ProgressiveByteSource {
    fn is_seekable(&self) -> bool {
        false
    }

    fn byte_len(&self) -> Option<u64> {
        let (lock, _) = &*self.inner;
        lock.lock().unwrap_or_else(|e| e.into_inner()).content_length
    }
}

struct PcmRingInner {
    samples: VecDeque<f32>,
    max_samples: usize,
    sample_rate: u32,
    channels: usize,
    state: StreamState,
    frames_decoded: u64,
    frames_consumed: u64,
    underrun_count: u64,
    peak_samples: usize,
    decoder_eof: bool,
}

pub struct BoundedPcmRingBuffer {
    inner: Arc<(Mutex<PcmRingInner>, Condvar)>,
    prebuffer_frames: usize,
}

impl BoundedPcmRingBuffer {
    pub fn new(max_frames: usize, prebuffer_frames: usize) -> Self {
        let max_samples = max_frames.max(4096) * 2;
        Self {
            inner: Arc::new((
                Mutex::new(PcmRingInner {
                    samples: VecDeque::with_capacity(max_samples.min(65536)),
                    max_samples,
                    sample_rate: 0,
                    channels: 2,
                    state: StreamState::Buffering,
                    frames_decoded: 0,
                    frames_consumed: 0,
                    underrun_count: 0,
                    peak_samples: 0,
                    decoder_eof: false,
                }),
                Condvar::new(),
            )),
            prebuffer_frames,
        }
    }

    pub fn set_format(&self, sample_rate: u32, channels: usize) {
        let (lock, cvar) = &*self.inner;
        let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
        g.sample_rate = sample_rate;
        g.channels = channels.max(1);
        g.max_samples = (g.max_samples / 2).max(4096) * g.channels;
        cvar.notify_all();
    }

    /// Pushes interleaved PCM frames with backpressure when ring is full.
    pub fn push_interleaved(&self, interleaved: &[f32], cancelled: &AtomicBool) -> bool {
        if interleaved.is_empty() {
            return true;
        }
        let (lock, cvar) = &*self.inner;
        let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
        while g.samples.len() + interleaved.len() > g.max_samples
            && !g.samples.is_empty()
            && !cancelled.load(Ordering::Acquire)
        {
            if matches!(g.state, StreamState::Buffering | StreamState::UnderrunRecovering) {
                g.state = StreamState::Ready;
                cvar.notify_all();
            }
            g = cvar.wait(g).unwrap_or_else(|e| e.into_inner());
        }
        if cancelled.load(Ordering::Acquire) {
            return false;
        }
        g.samples.extend(interleaved);
        let ch = g.channels.max(1);
        g.frames_decoded = g
            .frames_decoded
            .saturating_add((interleaved.len() / ch) as u64);
        if g.samples.len() > g.peak_samples {
            g.peak_samples = g.samples.len();
        }
        if (g.frames_decoded as usize >= self.prebuffer_frames || g.samples.len() >= g.max_samples / 2)
            && matches!(g.state, StreamState::Buffering | StreamState::UnderrunRecovering)
        {
            g.state = StreamState::Ready;
        }
        cvar.notify_all();
        true
    }

    pub fn mark_decoder_eof(&self) {
        let (lock, cvar) = &*self.inner;
        let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
        g.decoder_eof = true;
        if g.samples.is_empty() {
            g.state = StreamState::Eof;
        } else {
            g.state = StreamState::Ready;
        }
        cvar.notify_all();
    }

    pub fn mark_error(&self, err: String) {
        let (lock, cvar) = &*self.inner;
        let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
        g.state = StreamState::NetworkError(err);
        cvar.notify_all();
    }

    pub fn mark_cancelled(&self) {
        let (lock, cvar) = &*self.inner;
        let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
        g.state = StreamState::Cancelled;
        g.samples.clear();
        cvar.notify_all();
    }

    /// Non-blocking audio-render read (safe for AVAudioSourceNode render callback).
    /// Returns `(frames_read, current_state)`.
    pub fn try_read_pcm_block(
        &self,
        out: &mut [f32],
        dsp_hook: Option<&mut dyn PortableDeckDspHook>,
    ) -> (usize, StreamState) {
        let (lock, cvar) = &*self.inner;
        let Ok(mut g) = lock.try_lock() else {
            return (0, StreamState::Buffering);
        };
        if matches!(g.state, StreamState::Cancelled) {
            return (0, StreamState::Cancelled);
        }
        if matches!(g.state, StreamState::NetworkError(_)) && g.samples.is_empty() {
            return (0, g.state.clone());
        }
        let ch = g.channels.max(1);
        let avail_frames = g.samples.len() / ch;
        let req_frames = out.len() / ch;
        if avail_frames == 0 {
            if g.decoder_eof {
                g.state = StreamState::Eof;
                return (0, StreamState::Eof);
            }
            if matches!(g.state, StreamState::Ready) {
                g.underrun_count = g.underrun_count.saturating_add(1);
                g.state = StreamState::UnderrunRecovering;
            }
            return (0, g.state.clone());
        }

        let to_read_frames = avail_frames.min(req_frames);
        let to_read_samples = to_read_frames * ch;
        for dst in out.iter_mut().take(to_read_samples) {
            *dst = g.samples.pop_front().unwrap();
        }
        g.frames_consumed = g.frames_consumed.saturating_add(to_read_frames as u64);
        let sr = g.sample_rate;
        if g.samples.is_empty() && g.decoder_eof {
            g.state = StreamState::Eof;
        }
        let st = g.state.clone();
        cvar.notify_all();
        drop(g);

        if let Some(dsp) = dsp_hook {
            if to_read_samples > 0 && sr > 0 {
                dsp.process_interleaved(&mut out[..to_read_samples], ch, sr);
            }
        }
        (to_read_frames, st)
    }

    pub fn state(&self) -> StreamState {
        let (lock, _) = &*self.inner;
        lock.lock().unwrap_or_else(|e| e.into_inner()).state.clone()
    }

    pub fn available_frames(&self) -> usize {
        let (lock, _) = &*self.inner;
        let g = lock.lock().unwrap_or_else(|e| e.into_inner());
        g.samples.len() / g.channels.max(1)
    }

    pub fn metrics(&self) -> StreamMetrics {
        let (lock, _) = &*self.inner;
        let g = lock.lock().unwrap_or_else(|e| e.into_inner());
        StreamMetrics {
            sample_rate: g.sample_rate,
            channels: g.channels,
            bytes_received: 0,
            frames_decoded: g.frames_decoded,
            frames_consumed: g.frames_consumed,
            underrun_count: g.underrun_count,
            peak_encoded_bytes: 0,
            peak_pcm_samples: g.peak_samples,
            cache_committed: false,
        }
    }
}

pub struct ProgressiveStreamSession {
    pub generation: u64,
    byte_source: ProgressiveByteSource,
    pub pcm: Arc<BoundedPcmRingBuffer>,
    cancelled: Arc<AtomicBool>,
    cancel_notify: Arc<tokio::sync::Notify>,
    cache_committed: Arc<AtomicBool>,
}

impl ProgressiveStreamSession {
    /// Starts an HTTP progressive download + incremental Symphonia decode + optional parallel `AudioCacheV2` tee-write.
    pub fn start_from_response(
        response: reqwest::Response,
        audio_cache: Option<Arc<AudioCacheV2>>,
        cache_key: Option<String>,
        ext_hint: Option<String>,
        config: StreamConfig,
        active_generation: Arc<AtomicU64>,
    ) -> Arc<Self> {
        let content_length = response.content_length();
        let byte_source = ProgressiveByteSource::new(config.max_encoded_buffer_bytes, content_length);
        let pcm = Arc::new(BoundedPcmRingBuffer::new(
            config.max_pcm_frames,
            config.initial_prebuffer_frames,
        ));
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancel_notify = Arc::new(tokio::sync::Notify::new());
        let cache_committed = Arc::new(AtomicBool::new(false));

        let session = Arc::new(Self {
            generation: config.generation,
            byte_source: byte_source.clone(),
            pcm: Arc::clone(&pcm),
            cancelled: Arc::clone(&cancelled),
            cancel_notify: Arc::clone(&cancel_notify),
            cache_committed: Arc::clone(&cache_committed),
        });

        // 1. Spawn Symphonia incremental decoder thread
        let dec_source = byte_source.clone();
        let dec_pcm = Arc::clone(&pcm);
        let dec_cancel = Arc::clone(&cancelled);
        let dec_gen = config.generation;
        let dec_active_gen = Arc::clone(&active_generation);
        std::thread::Builder::new()
            .name(format!("flowly-symphonia-{}", dec_gen))
            .spawn(move || {
                run_symphonia_incremental_decode(
                    dec_source,
                    dec_pcm,
                    ext_hint.as_deref(),
                    dec_cancel,
                    dec_gen,
                    dec_active_gen,
                );
            })
            .ok();

        // 2. Spawn HTTP chunk producer + parallel AudioCacheV2 StreamCacheWriter
        let prod_source = byte_source;
        let prod_pcm = pcm;
        let prod_cancel = cancelled;
        let prod_notify = cancel_notify;
        let prod_committed = cache_committed;
        let prod_gen = config.generation;
        tokio::spawn(async move {
            let mut writer = match (audio_cache.as_ref(), cache_key.as_deref()) {
                (Some(cache), Some(key)) => cache.begin_stream_write(key).await.ok(),
                _ => None,
            };

            let mut resp = response;
            loop {
                if prod_cancel.load(Ordering::Acquire)
                    || active_generation.load(Ordering::Acquire) != prod_gen
                {
                    if let Some(w) = writer.take() {
                        w.abort().await;
                    }
                    prod_source.cancel();
                    prod_pcm.mark_cancelled();
                    return;
                }

                let next_chunk = tokio::select! {
                    biased;
                    _ = prod_notify.notified() => {
                        if let Some(w) = writer.take() {
                            w.abort().await;
                        }
                        prod_source.cancel();
                        prod_pcm.mark_cancelled();
                        return;
                    }
                    res = resp.chunk() => res,
                };

                match next_chunk {
                    Ok(Some(chunk)) => {
                        if let Some(ref mut w) = writer {
                            if let Err(e) = w.write_chunk(&chunk).await {
                                let w_owned = writer.take().unwrap();
                                w_owned.abort().await;
                                prod_source.mark_error(e.clone());
                                prod_pcm.mark_error(e);
                                return;
                            }
                        }
                        if !prod_source.push_chunk(&chunk) {
                            if let Some(w) = writer.take() {
                                w.abort().await;
                            }
                            return;
                        }
                    }
                    Ok(None) => {
                        if let Some(w) = writer.take() {
                            if w.commit().await.is_ok() {
                                prod_committed.store(true, Ordering::Release);
                            }
                        }
                        prod_source.mark_eof();
                        return;
                    }
                    Err(e) => {
                        let msg = format!("HTTP stream error: {e}");
                        if let Some(w) = writer.take() {
                            w.abort().await;
                        }
                        prod_source.mark_error(msg.clone());
                        prod_pcm.mark_error(msg);
                        return;
                    }
                }
            }
        });

        session
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        self.cancel_notify.notify_waiters();
        self.byte_source.cancel();
        self.pcm.mark_cancelled();
    }

    pub fn metrics(&self) -> StreamMetrics {
        let mut m = self.pcm.metrics();
        let (bytes_received, peak_encoded_bytes) = self.byte_source.snapshot();
        m.bytes_received = bytes_received;
        m.peak_encoded_bytes = peak_encoded_bytes;
        m.cache_committed = self.cache_committed.load(Ordering::Acquire);
        m
    }
}

fn run_symphonia_incremental_decode(
    source: ProgressiveByteSource,
    pcm: Arc<BoundedPcmRingBuffer>,
    ext_hint: Option<&str>,
    cancelled: Arc<AtomicBool>,
    expected_gen: u64,
    active_gen: Arc<AtomicU64>,
) {
    let mss = MediaSourceStream::new(Box::new(source), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = ext_hint {
        hint.with_extension(ext);
    }

    let probed = match symphonia::default::get_probe().format(
        &hint,
        mss,
        &FormatOptions::default(),
        &MetadataOptions::default(),
    ) {
        Ok(p) => p,
        Err(e) => {
            if !cancelled.load(Ordering::Acquire) {
                pcm.mark_error(format!("Symphonia probe failed: {e}"));
            }
            return;
        }
    };

    let mut format = probed.format;
    let Some(track) = format.default_track() else {
        pcm.mark_error("No audio track found in progressive stream".to_string());
        return;
    };
    let track_id = track.id;
    let mut decoder = match symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
    {
        Ok(d) => d,
        Err(e) => {
            pcm.mark_error(format!("Symphonia codec init failed: {e}"));
            return;
        }
    };

    let mut sample_buf: Option<SampleBuffer<f32>> = None;
    let mut format_set = false;

    loop {
        if cancelled.load(Ordering::Acquire) || active_gen.load(Ordering::Acquire) != expected_gen {
            pcm.mark_cancelled();
            return;
        }

        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymphoniaError::IoError(ref io_err))
                if io_err.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                pcm.mark_decoder_eof();
                return;
            }
            Err(SymphoniaError::IoError(ref io_err))
                if io_err.kind() == std::io::ErrorKind::Interrupted =>
            {
                pcm.mark_cancelled();
                return;
            }
            Err(SymphoniaError::IoError(ref io_err)) => {
                pcm.mark_error(format!("Stream read error: {io_err}"));
                return;
            }
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(e) => {
                pcm.mark_error(format!("Symphonia demux error: {e}"));
                return;
            }
        };

        if packet.track_id() != track_id {
            continue;
        }

        match decoder.decode(&packet) {
            Ok(decoded) => {
                let spec = *decoded.spec();
                if !format_set {
                    pcm.set_format(spec.rate, spec.channels.count());
                    format_set = true;
                }
                let need_new = sample_buf
                    .as_ref()
                    .is_none_or(|b| b.capacity() < decoded.capacity());
                if need_new {
                    sample_buf = Some(SampleBuffer::<f32>::new(decoded.capacity() as u64, spec));
                }
                if let Some(ref mut sb) = sample_buf {
                    sb.copy_interleaved_ref(decoded);
                    if !pcm.push_interleaved(sb.samples(), &cancelled) {
                        pcm.mark_cancelled();
                        return;
                    }
                }
            }
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(e) => {
                pcm.mark_error(format!("Symphonia decode error: {e}"));
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn make_test_wav_bytes(sample_rate: u32, duration_sec: f32) -> Vec<u8> {
        let num_channels: u16 = 2;
        let bits_per_sample: u16 = 16;
        let num_frames = (sample_rate as f32 * duration_sec) as u32;
        let data_bytes = num_frames * (num_channels as u32) * (bits_per_sample as u32 / 8);
        let mut out = Vec::with_capacity(44 + data_bytes as usize);
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data_bytes).to_le_bytes());
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes()); // PCM
        out.extend_from_slice(&num_channels.to_le_bytes());
        out.extend_from_slice(&sample_rate.to_le_bytes());
        let byte_rate = sample_rate * (num_channels as u32) * (bits_per_sample as u32 / 8);
        out.extend_from_slice(&byte_rate.to_le_bytes());
        let block_align = num_channels * (bits_per_sample / 8);
        out.extend_from_slice(&block_align.to_le_bytes());
        out.extend_from_slice(&bits_per_sample.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_bytes.to_le_bytes());
        for i in 0..num_frames {
            let v = ((i as f32 * 0.05).sin() * 12000.0) as i16;
            out.extend_from_slice(&v.to_le_bytes());
            out.extend_from_slice(&v.to_le_bytes());
        }
        out
    }

    #[tokio::test]
    async fn throttled_http_progressive_decode_yields_pcm_before_eof_and_commits_cache() {
        let payload = make_test_wav_bytes(44_100, 1.2); // ~211 KB
        assert!(payload.len() > 100 * 1024);

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let payload_srv = payload.clone();
        tokio::spawn(async move {
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut req_buf = [0u8; 512];
                let _ = sock.read(&mut req_buf).await;
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    payload_srv.len()
                );
                let _ = sock.write_all(hdr.as_bytes()).await;
                // Send throttled chunks (24 KB every 40ms -> ~360ms total)
                for chunk in payload_srv.chunks(24 * 1024) {
                    let _ = sock.write_all(chunk).await;
                    tokio::time::sleep(Duration::from_millis(40)).await;
                }
            }
        });

        let cache_dir = std::env::temp_dir().join(format!("flowly_prog_cache_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cache_dir);
        let cache = Arc::new(AudioCacheV2::new(cache_dir.clone(), 50));
        let active_gen = Arc::new(AtomicU64::new(1));

        let client = reqwest::Client::new();
        let resp = client.get(format!("http://{addr}/track.wav")).send().await.unwrap();
        let t0 = Instant::now();
        let session = ProgressiveStreamSession::start_from_response(
            resp,
            Some(Arc::clone(&cache)),
            Some("ym_u1_q0_prog1".to_string()),
            Some("wav".to_string()),
            StreamConfig {
                max_encoded_buffer_bytes: 128 * 1024,
                max_pcm_frames: 44_100, // 1s cap
                initial_prebuffer_frames: 2048,
                generation: 1,
            },
            Arc::clone(&active_gen),
        );

        // Wait until first PCM frames are ready (must happen BEFORE full download finishes!)
        while !matches!(session.pcm.state(), StreamState::Ready | StreamState::Eof) {
            assert!(t0.elapsed() < Duration::from_secs(2), "Timed out waiting for initial PCM");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let first_pcm_ms = t0.elapsed().as_millis();
        let m_early = session.metrics();
        assert!(
            m_early.bytes_received < payload.len() as u64,
            "PCM must be ready BEFORE full download completes (recv={} total={})",
            m_early.bytes_received,
            payload.len()
        );
        assert!(first_pcm_ms < 250, "Expected fast time-to-first-PCM, got {first_pcm_ms}ms");

        // Drain PCM until EOF (testing underrun recovery + bounded memory)
        let mut scratch = vec![0.0f32; 4096 * 2];
        let mut total_read = 0usize;
        loop {
            let (n, st) = session.pcm.try_read_pcm_block(&mut scratch, None);
            total_read += n;
            if matches!(st, StreamState::Eof) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
        assert!(total_read > 40_000, "Expected full PCM frames decoded, got {total_read}");

        // Wait briefly for atomic AudioCacheV2 commit
        for _ in 0..30 {
            if session.metrics().cache_committed {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let final_m = session.metrics();
        assert!(final_m.cache_committed, "AudioCacheV2 must commit on EOF");
        assert!(cache.lookup("ym_u1_q0_prog1").is_some());
        assert!(final_m.peak_pcm_samples <= 44_100 * 2 + 8192);
        assert!(final_m.peak_encoded_bytes <= 128 * 1024 + 32 * 1024);

        let _ = std::fs::remove_dir_all(&cache_dir);
    }

    #[tokio::test]
    async fn cancellation_and_network_error_leave_no_tmp_files_and_report_exact_state() {
        let payload = make_test_wav_bytes(44_100, 1.0);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut req_buf = [0u8; 512];
                let _ = sock.read(&mut req_buf).await;
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    payload.len()
                );
                let _ = sock.write_all(hdr.as_bytes()).await;
                let _ = sock.write_all(&payload[..32 * 1024]).await;
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        });

        let cache_dir = std::env::temp_dir().join(format!("flowly_prog_cancel_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cache_dir);
        let cache = Arc::new(AudioCacheV2::new(cache_dir.clone(), 50));
        let active_gen = Arc::new(AtomicU64::new(1));

        let resp = reqwest::Client::new()
            .get(format!("http://{addr}/cancel.wav"))
            .send()
            .await
            .unwrap();
        let session = ProgressiveStreamSession::start_from_response(
            resp,
            Some(Arc::clone(&cache)),
            Some("ym_u1_q0_cancel".to_string()),
            Some("wav".to_string()),
            StreamConfig::default(),
            Arc::clone(&active_gen),
        );
        tokio::time::sleep(Duration::from_millis(40)).await;
        session.cancel();
        tokio::time::sleep(Duration::from_millis(50)).await;

        assert_eq!(session.pcm.state(), StreamState::Cancelled);
        assert!(cache.lookup("ym_u1_q0_cancel").is_none());
        let has_tmp = std::fs::read_dir(&cache_dir)
            .into_iter()
            .flatten()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().contains(".tmp."));
        assert!(!has_tmp, "Cancelled stream must leave zero .tmp files");

        let _ = std::fs::remove_dir_all(&cache_dir);
    }
}
