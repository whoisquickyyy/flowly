use std::collections::VecDeque;
use std::io::{Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

use crate::track_cache::AudioCacheV2;

pub const STREAM_STATE_BUFFERING: u8 = 0;
pub const STREAM_STATE_READY: u8 = 1;
pub const STREAM_STATE_UNDERRUN: u8 = 2;
pub const STREAM_STATE_EOF: u8 = 3;
pub const STREAM_STATE_ERROR: u8 = 4;
pub const STREAM_STATE_CANCELLED: u8 = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamState {
    Buffering,
    Ready,
    UnderrunRecovering,
    Eof,
    NetworkError(String),
    Cancelled,
}

impl StreamState {
    pub fn from_code(code: u8, err: Option<String>) -> Self {
        match code {
            STREAM_STATE_READY => Self::Ready,
            STREAM_STATE_UNDERRUN => Self::UnderrunRecovering,
            STREAM_STATE_EOF => Self::Eof,
            STREAM_STATE_ERROR => Self::NetworkError(err.unwrap_or_else(|| "Stream error".into())),
            STREAM_STATE_CANCELLED => Self::Cancelled,
            _ => Self::Buffering,
        }
    }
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

/// Lock-free Single-Producer Single-Consumer (SPSC) bounded PCM ring buffer.
/// Producer: Symphonia decoder thread (`push_interleaved`).
/// Consumer: Real-time `AVAudioSourceNode` render thread (`read_deinterleaved_rt` — zero locks, zero allocations).
pub struct BoundedPcmRingBuffer {
    storage: Box<[AtomicU32]>,
    capacity_samples: usize,
    write_idx: AtomicUsize,
    read_idx: AtomicUsize,
    sample_rate: AtomicU32,
    channels: AtomicUsize,
    state_code: AtomicU8,
    frames_decoded: AtomicU64,
    frames_consumed: AtomicU64,
    underrun_count: AtomicU64,
    peak_samples: AtomicUsize,
    decoder_eof: AtomicBool,
    prebuffer_frames: usize,
    last_error: Mutex<Option<String>>,
    backpressure_wait: (Mutex<()>, Condvar),
}

impl BoundedPcmRingBuffer {
    pub fn new(max_frames: usize, prebuffer_frames: usize) -> Self {
        // Reserve 1 extra slot to distinguish full vs empty in lock-free ring
        let capacity_samples = (max_frames.max(4096) * 2) + 1;
        let storage: Vec<AtomicU32> = (0..capacity_samples).map(|_| AtomicU32::new(0)).collect();
        Self {
            storage: storage.into_boxed_slice(),
            capacity_samples,
            write_idx: AtomicUsize::new(0),
            read_idx: AtomicUsize::new(0),
            sample_rate: AtomicU32::new(0),
            channels: AtomicUsize::new(2),
            state_code: AtomicU8::new(STREAM_STATE_BUFFERING),
            frames_decoded: AtomicU64::new(0),
            frames_consumed: AtomicU64::new(0),
            underrun_count: AtomicU64::new(0),
            peak_samples: AtomicUsize::new(0),
            decoder_eof: AtomicBool::new(false),
            prebuffer_frames,
            last_error: Mutex::new(None),
            backpressure_wait: (Mutex::new(()), Condvar::new()),
        }
    }

    pub fn set_format(&self, sample_rate: u32, channels: usize) {
        self.sample_rate.store(sample_rate, Ordering::Release);
        self.channels.store(channels.clamp(1, 2), Ordering::Release);
    }

    #[inline]
    fn used_samples(&self, w: usize, r: usize) -> usize {
        if w >= r {
            w - r
        } else {
            self.capacity_samples - (r - w)
        }
    }

    #[inline]
    fn free_samples(&self, w: usize, r: usize) -> usize {
        (self.capacity_samples - 1).saturating_sub(self.used_samples(w, r))
    }

    /// Producer-only push with bounded backpressure. Never called on audio render thread.
    pub fn push_interleaved(&self, interleaved: &[f32], cancelled: &AtomicBool) -> bool {
        if interleaved.is_empty() {
            return true;
        }
        let ch = self.channels.load(Ordering::Acquire).max(1);
        let mut offset = 0usize;
        while offset < interleaved.len() {
            if cancelled.load(Ordering::Acquire) {
                return false;
            }
            let w = self.write_idx.load(Ordering::Relaxed);
            let r = self.read_idx.load(Ordering::Acquire);
            let free = self.free_samples(w, r);
            // Keep frame alignment
            let free_aligned = (free / ch) * ch;
            if free_aligned == 0 {
                let st = self.state_code.load(Ordering::Acquire);
                if st == STREAM_STATE_BUFFERING || st == STREAM_STATE_UNDERRUN {
                    self.state_code.store(STREAM_STATE_READY, Ordering::Release);
                }
                let (lock, cvar) = &self.backpressure_wait;
                let g = lock.lock().unwrap_or_else(|e| e.into_inner());
                let _ = cvar.wait_timeout(g, std::time::Duration::from_millis(8));
                continue;
            }

            let to_write = free_aligned.min(interleaved.len() - offset);
            let mut cur_w = w;
            for &s in &interleaved[offset..offset + to_write] {
                self.storage[cur_w].store(s.to_bits(), Ordering::Relaxed);
                cur_w += 1;
                if cur_w == self.capacity_samples {
                    cur_w = 0;
                }
            }
            self.write_idx.store(cur_w, Ordering::Release);
            offset += to_write;

            let decoded = self
                .frames_decoded
                .fetch_add((to_write / ch) as u64, Ordering::Relaxed)
                + (to_write / ch) as u64;
            let used = self.used_samples(cur_w, r);
            let prev_peak = self.peak_samples.load(Ordering::Relaxed);
            if used > prev_peak {
                self.peak_samples.store(used, Ordering::Relaxed);
            }
            let st = self.state_code.load(Ordering::Acquire);
            if (st == STREAM_STATE_BUFFERING || st == STREAM_STATE_UNDERRUN)
                && (decoded as usize >= self.prebuffer_frames || used >= self.capacity_samples / 2)
            {
                self.state_code.store(STREAM_STATE_READY, Ordering::Release);
            }
        }
        true
    }

    pub fn mark_decoder_eof(&self) {
        self.decoder_eof.store(true, Ordering::Release);
        let w = self.write_idx.load(Ordering::Acquire);
        let r = self.read_idx.load(Ordering::Acquire);
        if self.used_samples(w, r) == 0 {
            self.state_code.store(STREAM_STATE_EOF, Ordering::Release);
        } else {
            self.state_code.store(STREAM_STATE_READY, Ordering::Release);
        }
    }

    pub fn mark_error(&self, err: String) {
        if let Ok(mut g) = self.last_error.lock() {
            *g = Some(err);
        }
        self.state_code.store(STREAM_STATE_ERROR, Ordering::Release);
    }

    pub fn mark_cancelled(&self) {
        self.state_code
            .store(STREAM_STATE_CANCELLED, Ordering::Release);
        let (_, cvar) = &self.backpressure_wait;
        cvar.notify_all();
    }

    /// Strictly lock-free real-time render callback pull (zero locks, zero allocations, zero Condvar).
    /// De-interleaves mono or stereo samples directly into `out_left` / `out_right` and fills any
    /// remaining frames with silence (`0.0`).
    #[inline]
    pub fn read_deinterleaved_rt(
        &self,
        out_left: &mut [f32],
        out_right: Option<&mut [f32]>,
    ) -> (usize, u8) {
        let req_frames = out_left.len();
        let st = self.state_code.load(Ordering::Acquire);
        if st == STREAM_STATE_CANCELLED {
            out_left.fill(0.0);
            if let Some(r_buf) = out_right {
                r_buf.fill(0.0);
            }
            return (0, STREAM_STATE_CANCELLED);
        }

        let w = self.write_idx.load(Ordering::Acquire);
        let r = self.read_idx.load(Ordering::Relaxed);
        let ch = self.channels.load(Ordering::Acquire).max(1);
        let avail_samples = self.used_samples(w, r);
        let avail_frames = avail_samples / ch;

        if st == STREAM_STATE_ERROR && avail_frames == 0 {
            out_left.fill(0.0);
            if let Some(r_buf) = out_right {
                r_buf.fill(0.0);
            }
            return (0, STREAM_STATE_ERROR);
        }

        if avail_frames == 0 {
            out_left.fill(0.0);
            if let Some(r_buf) = out_right {
                r_buf.fill(0.0);
            }
            if self.decoder_eof.load(Ordering::Acquire) {
                self.state_code.store(STREAM_STATE_EOF, Ordering::Release);
                return (0, STREAM_STATE_EOF);
            }
            if st == STREAM_STATE_READY {
                self.underrun_count.fetch_add(1, Ordering::Relaxed);
                self.state_code
                    .store(STREAM_STATE_UNDERRUN, Ordering::Release);
                return (0, STREAM_STATE_UNDERRUN);
            }
            return (0, st);
        }

        let to_read = avail_frames.min(req_frames);
        let mut cur_r = r;
        match (ch, out_right) {
            (1, Some(r_buf)) => {
                for i in 0..to_read {
                    let s = f32::from_bits(self.storage[cur_r].load(Ordering::Relaxed));
                    out_left[i] = s;
                    r_buf[i] = s;
                    cur_r += 1;
                    if cur_r == self.capacity_samples {
                        cur_r = 0;
                    }
                }
                if to_read < req_frames {
                    out_left[to_read..].fill(0.0);
                    r_buf[to_read..].fill(0.0);
                }
            }
            (1, None) => {
                for dst in out_left.iter_mut().take(to_read) {
                    *dst = f32::from_bits(self.storage[cur_r].load(Ordering::Relaxed));
                    cur_r += 1;
                    if cur_r == self.capacity_samples {
                        cur_r = 0;
                    }
                }
                if to_read < req_frames {
                    out_left[to_read..].fill(0.0);
                }
            }
            (_, Some(r_buf)) => {
                for i in 0..to_read {
                    let l = f32::from_bits(self.storage[cur_r].load(Ordering::Relaxed));
                    cur_r += 1;
                    if cur_r == self.capacity_samples {
                        cur_r = 0;
                    }
                    let rv = f32::from_bits(self.storage[cur_r].load(Ordering::Relaxed));
                    cur_r += 1;
                    if cur_r == self.capacity_samples {
                        cur_r = 0;
                    }
                    out_left[i] = l;
                    r_buf[i] = rv;
                }
                if to_read < req_frames {
                    out_left[to_read..].fill(0.0);
                    r_buf[to_read..].fill(0.0);
                }
            }
            (_, None) => {
                for dst in out_left.iter_mut().take(to_read) {
                    let l = f32::from_bits(self.storage[cur_r].load(Ordering::Relaxed));
                    cur_r += 1;
                    if cur_r == self.capacity_samples {
                        cur_r = 0;
                    }
                    let rv = f32::from_bits(self.storage[cur_r].load(Ordering::Relaxed));
                    cur_r += 1;
                    if cur_r == self.capacity_samples {
                        cur_r = 0;
                    }
                    *dst = 0.5 * (l + rv);
                }
                if to_read < req_frames {
                    out_left[to_read..].fill(0.0);
                }
            }
        }

        self.read_idx.store(cur_r, Ordering::Release);
        self.frames_consumed
            .fetch_add(to_read as u64, Ordering::Relaxed);
        let new_st = if self.used_samples(w, cur_r) < ch && self.decoder_eof.load(Ordering::Acquire)
        {
            self.state_code.store(STREAM_STATE_EOF, Ordering::Release);
            STREAM_STATE_EOF
        } else {
            st
        };
        (to_read, new_st)
    }

    pub fn try_read_pcm_block(
        &self,
        out: &mut [f32],
        dsp_hook: Option<&mut dyn PortableDeckDspHook>,
    ) -> (usize, StreamState) {
        let ch = self.channels.load(Ordering::Acquire).max(1);
        let req_frames = out.len() / ch;
        let w = self.write_idx.load(Ordering::Acquire);
        let r = self.read_idx.load(Ordering::Relaxed);
        let avail_frames = self.used_samples(w, r) / ch;
        let st_code = self.state_code.load(Ordering::Acquire);
        if avail_frames == 0 {
            let (frames, code) = self.read_deinterleaved_rt(&mut out[..req_frames], None);
            return (frames, StreamState::from_code(code, self.last_error_text()));
        }
        let to_read = avail_frames.min(req_frames);
        let mut cur_r = r;
        let to_samples = to_read * ch;
        for dst in out.iter_mut().take(to_samples) {
            *dst = f32::from_bits(self.storage[cur_r].load(Ordering::Relaxed));
            cur_r += 1;
            if cur_r == self.capacity_samples {
                cur_r = 0;
            }
        }
        self.read_idx.store(cur_r, Ordering::Release);
        self.frames_consumed
            .fetch_add(to_read as u64, Ordering::Relaxed);
        let sr = self.sample_rate.load(Ordering::Acquire);
        if let Some(dsp) = dsp_hook {
            if to_samples > 0 && sr > 0 {
                dsp.process_interleaved(&mut out[..to_samples], ch, sr);
            }
        }
        let out_code = if self.used_samples(w, cur_r) < ch && self.decoder_eof.load(Ordering::Acquire)
        {
            self.state_code.store(STREAM_STATE_EOF, Ordering::Release);
            STREAM_STATE_EOF
        } else {
            st_code
        };
        (to_read, StreamState::from_code(out_code, self.last_error_text()))
    }

    fn last_error_text(&self) -> Option<String> {
        self.last_error.lock().ok().and_then(|g| g.clone())
    }

    pub fn state(&self) -> StreamState {
        StreamState::from_code(
            self.state_code.load(Ordering::Acquire),
            self.last_error_text(),
        )
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate.load(Ordering::Acquire)
    }

    pub fn channels(&self) -> usize {
        self.channels.load(Ordering::Acquire)
    }

    pub fn available_frames(&self) -> usize {
        let w = self.write_idx.load(Ordering::Acquire);
        let r = self.read_idx.load(Ordering::Acquire);
        let ch = self.channels.load(Ordering::Acquire).max(1);
        self.used_samples(w, r) / ch
    }

    pub fn metrics(&self) -> StreamMetrics {
        StreamMetrics {
            sample_rate: self.sample_rate.load(Ordering::Acquire),
            channels: self.channels.load(Ordering::Acquire),
            bytes_received: 0,
            frames_decoded: self.frames_decoded.load(Ordering::Relaxed),
            frames_consumed: self.frames_consumed.load(Ordering::Relaxed),
            underrun_count: self.underrun_count.load(Ordering::Relaxed),
            peak_encoded_bytes: 0,
            peak_pcm_samples: self.peak_samples.load(Ordering::Relaxed),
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

/// Lock-free C ABI pull called directly from `AVAudioSourceNode` render block on iOS.
/// # Safety
/// `handle_ptr` must be a valid pointer to `ProgressiveStreamSession` kept alive until
/// `AVAudioSourceNode` is stopped/detached, and `out_left` (and optional `out_right`)
/// must point to valid buffers of at least `frame_count` `f32` elements.
#[no_mangle]
pub unsafe extern "C" fn flowly_stream_pull_pcm(
    handle_ptr: u64,
    expected_gen: u64,
    out_left: *mut f32,
    out_right: *mut f32,
    frame_count: u32,
    out_frames_written: *mut u32,
    out_state: *mut u8,
) -> bool {
    if handle_ptr == 0 || out_left.is_null() || frame_count == 0 {
        return false;
    }
    let session = &*(handle_ptr as *const ProgressiveStreamSession);
    let n = frame_count as usize;
    let left_slice = std::slice::from_raw_parts_mut(out_left, n);
    let right_opt = if out_right.is_null() {
        None
    } else {
        Some(std::slice::from_raw_parts_mut(out_right, n))
    };

    if session.generation != expected_gen || session.cancelled.load(Ordering::Acquire) {
        left_slice.fill(0.0);
        if let Some(r) = right_opt {
            r.fill(0.0);
        }
        if !out_frames_written.is_null() {
            *out_frames_written = 0;
        }
        if !out_state.is_null() {
            *out_state = STREAM_STATE_CANCELLED;
        }
        return false;
    }

    let (written, st) = session.pcm.read_deinterleaved_rt(left_slice, right_opt);
    if !out_frames_written.is_null() {
        *out_frames_written = written as u32;
    }
    if !out_state.is_null() {
        *out_state = st;
    }
    true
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
        out.extend_from_slice(&1u16.to_le_bytes());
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
    async fn throttled_http_progressive_decode_and_c_abi_pull_before_eof() {
        let payload = make_test_wav_bytes(44_100, 1.2);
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
                for chunk in payload_srv.chunks(24 * 1024) {
                    let _ = sock.write_all(chunk).await;
                    tokio::time::sleep(Duration::from_millis(40)).await;
                }
            }
        });

        let cache_dir = std::env::temp_dir().join(format!("flowly_prog_spsc_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cache_dir);
        let cache = Arc::new(AudioCacheV2::new(cache_dir.clone(), 50));
        let active_gen = Arc::new(AtomicU64::new(1));

        let resp = reqwest::Client::new()
            .get(format!("http://{addr}/track.wav"))
            .send()
            .await
            .unwrap();
        let t0 = Instant::now();
        let session = ProgressiveStreamSession::start_from_response(
            resp,
            Some(Arc::clone(&cache)),
            Some("ym_u1_q0_prog_spsc".to_string()),
            Some("wav".to_string()),
            StreamConfig {
                max_encoded_buffer_bytes: 128 * 1024,
                max_pcm_frames: 44_100,
                initial_prebuffer_frames: 2048,
                generation: 1,
            },
            Arc::clone(&active_gen),
        );

        while !matches!(session.pcm.state(), StreamState::Ready | StreamState::Eof) {
            assert!(t0.elapsed() < Duration::from_secs(2));
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let m_early = session.metrics();
        assert!(m_early.bytes_received < payload.len() as u64);

        // Pull via C ABI lock-free function just like AVAudioSourceNode
        let raw_ptr = Arc::as_ptr(&session) as u64;
        let mut left = vec![0.0f32; 1024];
        let mut right = vec![0.0f32; 1024];
        let mut total_read = 0usize;
        loop {
            let mut written: u32 = 0;
            let mut st: u8 = 0;
            let ok = unsafe {
                flowly_stream_pull_pcm(
                    raw_ptr,
                    1,
                    left.as_mut_ptr(),
                    right.as_mut_ptr(),
                    1024,
                    &mut written,
                    &mut st,
                )
            };
            assert!(ok);
            total_read += written as usize;
            if st == STREAM_STATE_EOF {
                break;
            }
            tokio::time::sleep(Duration::from_millis(8)).await;
        }
        assert!(total_read > 40_000);

        for _ in 0..30 {
            if session.metrics().cache_committed {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(session.metrics().cache_committed);
        assert!(cache.lookup("ym_u1_q0_prog_spsc").is_some());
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

        let cache_dir = std::env::temp_dir().join(format!("flowly_prog_cancel2_{}", std::process::id()));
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
            Some("ym_u1_q0_cancel2".to_string()),
            Some("wav".to_string()),
            StreamConfig::default(),
            Arc::clone(&active_gen),
        );
        tokio::time::sleep(Duration::from_millis(40)).await;
        session.cancel();
        tokio::time::sleep(Duration::from_millis(50)).await;

        assert_eq!(session.pcm.state(), StreamState::Cancelled);
        assert!(cache.lookup("ym_u1_q0_cancel2").is_none());
        let has_tmp = std::fs::read_dir(&cache_dir)
            .into_iter()
            .flatten()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().contains(".tmp."));
        assert!(!has_tmp);
        let _ = std::fs::remove_dir_all(&cache_dir);
    }
}
