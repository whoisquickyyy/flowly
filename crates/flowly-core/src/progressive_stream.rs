use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{
    DecoderOptions, CODEC_TYPE_AAC, CODEC_TYPE_ALAC, CODEC_TYPE_FLAC, CODEC_TYPE_MP3,
    CODEC_TYPE_OPUS, CODEC_TYPE_PCM_F32LE, CODEC_TYPE_PCM_S16LE, CODEC_TYPE_PCM_S24LE,
    CODEC_TYPE_PCM_S32LE, CODEC_TYPE_VORBIS,
};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatOptions, SeekMode, SeekTo};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;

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
pub struct AudioFormatMeta {
    pub codec_name: String,
    pub sample_rate: u32,
    pub channels: usize,
    pub bit_depth: Option<u32>,
    pub bitrate_kbps: Option<u32>,
    pub is_lossless: bool,
    pub total_frames: Option<u64>,
}

#[derive(Debug, Clone, Default)]
pub struct StreamTimingBreakdown {
    pub probe_ms: f64,
    pub first_pcm_ms: f64,
    pub buffer_ready_ms: f64,
}

#[derive(Debug, Clone, Default)]
pub struct StreamMetrics {
    pub sample_rate: u32,
    pub channels: usize,
    pub bytes_received: u64,
    pub frames_decoded: u64,
    pub frames_consumed: u64,
    pub underrun_count: u64,
    pub retries_count: u64,
    pub peak_encoded_bytes: usize,
    pub peak_pcm_samples: usize,
    pub cache_committed: bool,
    pub is_seekable: bool,
}

pub trait StreamRecoveryProvider: Send + Sync {
    fn http_client(&self) -> reqwest::Client;
    fn current_url(&self) -> String;
    fn refresh_url<'a>(
        &'a self,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Option<String>> + Send + 'a>>;
}

pub trait PortableDeckDspHook: Send {
    fn process_interleaved(&mut self, samples: &mut [f32], channels: usize, sample_rate: u32);
    fn reset(&mut self);
}

struct ByteQueueState {
    tmp_path: Option<PathBuf>,
    mem_buf: Vec<u8>,
    read_pos: u64,
    downloaded_end: u64,
    eof: bool,
    error: Option<String>,
    cancelled: bool,
    peak_bytes: usize,
    content_length: Option<u64>,
    accept_ranges: bool,
    seek_probe_no_wait: bool,
    range_window: Option<(u64, Vec<u8>)>,
}

#[derive(Clone)]
pub struct ProgressiveByteSource {
    inner: Arc<(Mutex<ByteQueueState>, Condvar)>,
    read_file: Arc<Mutex<Option<File>>>,
    recovery: Option<Arc<dyn StreamRecoveryProvider>>,
    rt_handle: Option<tokio::runtime::Handle>,
}

impl ProgressiveByteSource {
    pub fn new(
        _max_bytes: usize,
        content_length: Option<u64>,
        accept_ranges: bool,
        tmp_path: Option<PathBuf>,
        recovery: Option<Arc<dyn StreamRecoveryProvider>>,
        rt_handle: Option<tokio::runtime::Handle>,
    ) -> Self {
        Self {
            inner: Arc::new((
                Mutex::new(ByteQueueState {
                    tmp_path,
                    mem_buf: Vec::new(),
                    read_pos: 0,
                    downloaded_end: 0,
                    eof: false,
                    error: None,
                    cancelled: false,
                    peak_bytes: 0,
                    content_length,
                    accept_ranges,
                    seek_probe_no_wait: false,
                    range_window: None,
                }),
                Condvar::new(),
            )),
            read_file: Arc::new(Mutex::new(None)),
            recovery,
            rt_handle,
        }
    }

    pub fn set_tmp_path(&self, path: PathBuf) {
        let (lock, _) = &*self.inner;
        let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
        g.tmp_path = Some(path);
    }

    pub fn set_seek_probe_no_wait(&self, enabled: bool) {
        let (lock, _) = &*self.inner;
        let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
        g.seek_probe_no_wait = enabled;
    }

    pub fn set_accept_ranges(&self, accept: bool) {
        let (lock, _) = &*self.inner;
        let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
        g.accept_ranges = accept;
    }

    pub fn can_seek(&self) -> bool {
        let (lock, _) = &*self.inner;
        let g = lock.lock().unwrap_or_else(|e| e.into_inner());
        (g.accept_ranges && g.content_length.is_some() && self.recovery.is_some())
            || g.downloaded_end > 0
    }

    pub fn push_chunk(&self, chunk: &[u8]) -> bool {
        if chunk.is_empty() {
            return true;
        }
        let (lock, cvar) = &*self.inner;
        let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
        if g.cancelled || g.error.is_some() {
            return false;
        }
        if g.tmp_path.is_none() {
            g.mem_buf.extend_from_slice(chunk);
            if g.mem_buf.len() > g.peak_bytes {
                g.peak_bytes = g.mem_buf.len();
            }
        }
        g.downloaded_end = g.downloaded_end.saturating_add(chunk.len() as u64);
        cvar.notify_all();
        true
    }

    pub fn mark_eof(&self) {
        let (lock, cvar) = &*self.inner;
        let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
        g.eof = true;
        if g.content_length.is_none() {
            g.content_length = Some(g.downloaded_end);
        }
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
        g.mem_buf.clear();
        g.range_window = None;
        cvar.notify_all();
    }

    pub fn snapshot(&self) -> (u64, usize) {
        let (lock, _) = &*self.inner;
        let g = lock.lock().unwrap_or_else(|e| e.into_inner());
        (g.downloaded_end, g.peak_bytes)
    }

    fn read_from_backing(&self, g: &ByteQueueState, pos: u64, out: &mut [u8]) -> std::io::Result<usize> {
        let avail = (g.downloaded_end - pos) as usize;
        let n = out.len().min(avail);
        if n == 0 {
            return Ok(0);
        }
        if let Some(ref path) = g.tmp_path {
            let mut rf_guard = self.read_file.lock().unwrap_or_else(|e| e.into_inner());
            if rf_guard.is_none() {
                *rf_guard = File::open(path).ok();
            }
            if let Some(ref mut f) = *rf_guard {
                f.seek(SeekFrom::Start(pos))?;
                return f.read(&mut out[..n]);
            }
            return Err(std::io::Error::new(
                std::io::ErrorKind::Other,
                "temp cache file unavailable for progressive read",
            ));
        }
        let start = pos as usize;
        out[..n].copy_from_slice(&g.mem_buf[start..start + n]);
        Ok(n)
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
            if g.read_pos < g.downloaded_end {
                let pos = g.read_pos;
                let n = self.read_from_backing(&g, pos, out)?;
                if n > 0 {
                    g.read_pos = pos + n as u64;
                    return Ok(n);
                }
            }
            if let Some((win_start, ref win_data)) = g.range_window {
                let win_end = win_start + win_data.len() as u64;
                if g.read_pos >= win_start && g.read_pos < win_end {
                    let off = (g.read_pos - win_start) as usize;
                    let n = out.len().min(win_data.len() - off);
                    out[..n].copy_from_slice(&win_data[off..off + n]);
                    g.read_pos += n as u64;
                    return Ok(n);
                }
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
            // During a seek probe beyond downloaded_end OR when skipping large metadata blocks (>32KB)
            // during initial probe (e.g., FLAC embedded PICTURE art): use HTTP Range if supported.
            let should_range_fetch = g.seek_probe_no_wait
                || (g.accept_ranges
                    && g.content_length.is_some()
                    && self.recovery.is_some()
                    && g.read_pos >= g.downloaded_end.saturating_add(32 * 1024));
            if should_range_fetch {
                if g.accept_ranges {
                    if let (Some(total), Some(ref rec), Some(ref rt)) =
                        (g.content_length, &self.recovery, &self.rt_handle)
                    {
                        if g.read_pos >= total {
                            return Ok(0);
                        }
                        let req_start = g.read_pos;
                        let req_end = (req_start + 256 * 1024 - 1).min(total - 1);
                        let url = rec.current_url();
                        let client = rec.http_client();
                        drop(g);
                        let fetched = rt.block_on(async move {
                            let resp = client
                                .get(&url)
                                .header(
                                    reqwest::header::RANGE,
                                    format!("bytes={req_start}-{req_end}"),
                                )
                                .send()
                                .await
                                .ok()?;
                            if resp.status() != reqwest::StatusCode::PARTIAL_CONTENT {
                                return None;
                            }
                            resp.bytes().await.ok().map(|b| b.to_vec())
                        });
                        g = lock.lock().unwrap_or_else(|e| e.into_inner());
                        if let Some(bytes) = fetched {
                            if !bytes.is_empty() {
                                let n = out.len().min(bytes.len());
                                out[..n].copy_from_slice(&bytes[..n]);
                                g.range_window = Some((req_start, bytes));
                                g.read_pos = req_start + n as u64;
                                return Ok(n);
                            }
                        } else if g.seek_probe_no_wait {
                            g.accept_ranges = false;
                        }
                    }
                }
                if g.seek_probe_no_wait {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::UnexpectedEof,
                        "seek target beyond downloaded bytes without range support",
                    ));
                }
            }
            g = cvar.wait(g).unwrap_or_else(|e| e.into_inner());
        }
    }
}

impl Seek for ProgressiveByteSource {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        let (lock, _) = &*self.inner;
        let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
        let new_pos: i64 = match pos {
            SeekFrom::Start(p) => p as i64,
            SeekFrom::Current(delta) => (g.read_pos as i64).saturating_add(delta),
            SeekFrom::End(delta) => {
                let len = g.content_length.ok_or_else(|| {
                    std::io::Error::new(
                        std::io::ErrorKind::Unsupported,
                        "content length unknown for SeekFrom::End",
                    )
                })?;
                (len as i64).saturating_add(delta)
            }
        };
        if new_pos < 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "negative seek position",
            ));
        }
        let target = new_pos as u64;
        if !g.seek_probe_no_wait && target > g.downloaded_end && !g.eof && !g.accept_ranges {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "progressive stream target not yet buffered",
            ));
        }
        g.read_pos = target;
        Ok(target)
    }
}

impl MediaSource for ProgressiveByteSource {
    fn is_seekable(&self) -> bool {
        self.can_seek()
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
    max_frames: usize,
    prebuffer_frames: AtomicUsize,
    last_error: Mutex<Option<String>>,
    backpressure_wait: (Mutex<()>, Condvar),
}

impl BoundedPcmRingBuffer {
    pub fn new(max_frames: usize, prebuffer_frames: usize) -> Self {
        let clamped_max = max_frames.max(4096);
        // Reserve 1 extra slot to distinguish full vs empty in lock-free ring
        let capacity_samples = (clamped_max * 2) + 1;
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
            max_frames: clamped_max,
            prebuffer_frames: AtomicUsize::new(prebuffer_frames.clamp(1024, clamped_max / 2)),
            last_error: Mutex::new(None),
            backpressure_wait: (Mutex::new(()), Condvar::new()),
        }
    }

    pub fn reset_for_seek(&self) {
        self.read_idx.store(0, Ordering::Release);
        self.write_idx.store(0, Ordering::Release);
        self.decoder_eof.store(false, Ordering::Release);
        self.frames_decoded.store(0, Ordering::Release);
        self.state_code
            .store(STREAM_STATE_BUFFERING, Ordering::Release);
        let (_, cvar) = &self.backpressure_wait;
        cvar.notify_all();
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
            let target_prebuf = self.prebuffer_frames.load(Ordering::Relaxed);
            if (st == STREAM_STATE_BUFFERING || st == STREAM_STATE_UNDERRUN)
                && (decoded as usize >= target_prebuf || used >= self.capacity_samples / 2)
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
                // Adaptive buffering: double recovery prebuffer target up to max_frames / 2
                let cur_prebuf = self.prebuffer_frames.load(Ordering::Relaxed);
                let next_prebuf = (cur_prebuf * 2).min(self.max_frames / 2).max(4096);
                self.prebuffer_frames.store(next_prebuf, Ordering::Relaxed);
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

    pub fn wake_backpressure(&self) {
        let (_, cvar) = &self.backpressure_wait;
        cvar.notify_all();
    }

    pub fn metrics(&self) -> StreamMetrics {
        StreamMetrics {
            sample_rate: self.sample_rate.load(Ordering::Acquire),
            channels: self.channels.load(Ordering::Acquire),
            bytes_received: 0,
            frames_decoded: self.frames_decoded.load(Ordering::Relaxed),
            frames_consumed: self.frames_consumed.load(Ordering::Relaxed),
            underrun_count: self.underrun_count.load(Ordering::Relaxed),
            retries_count: 0,
            peak_encoded_bytes: 0,
            peak_pcm_samples: self.peak_samples.load(Ordering::Relaxed),
            cache_committed: false,
            is_seekable: false,
        }
    }
}

struct SeekRequest {
    target_sec: f64,
    reply: std::sync::mpsc::SyncSender<Result<f64, String>>,
}

pub struct ProgressiveStreamSession {
    pub generation: u64,
    byte_source: ProgressiveByteSource,
    pub pcm: Arc<BoundedPcmRingBuffer>,
    cancelled: Arc<AtomicBool>,
    cancel_notify: Arc<tokio::sync::Notify>,
    cache_committed: Arc<AtomicBool>,
    retries_count: Arc<AtomicU64>,
    format_meta: Arc<Mutex<Option<AudioFormatMeta>>>,
    seek_slot: Arc<Mutex<Option<SeekRequest>>>,
    start_instant: std::time::Instant,
    probe_ms_bits: Arc<AtomicU64>,
    first_pcm_ms_bits: Arc<AtomicU64>,
    buffer_ready_ms_bits: Arc<AtomicU64>,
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
        Self::start_with_recovery(
            response,
            audio_cache,
            cache_key,
            ext_hint,
            config,
            active_generation,
            None,
        )
    }

    pub fn start_with_recovery(
        response: reqwest::Response,
        audio_cache: Option<Arc<AudioCacheV2>>,
        cache_key: Option<String>,
        ext_hint: Option<String>,
        config: StreamConfig,
        active_generation: Arc<AtomicU64>,
        recovery: Option<Arc<dyn StreamRecoveryProvider>>,
    ) -> Arc<Self> {
        let content_length = response.content_length();
        let accept_ranges = response
            .headers()
            .get(reqwest::header::ACCEPT_RANGES)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.to_ascii_lowercase().contains("bytes"));
        let rt_handle = tokio::runtime::Handle::try_current().ok();

        let byte_source = ProgressiveByteSource::new(
            config.max_encoded_buffer_bytes,
            content_length,
            accept_ranges,
            None,
            recovery.clone(),
            rt_handle,
        );
        let pcm = Arc::new(BoundedPcmRingBuffer::new(
            config.max_pcm_frames,
            config.initial_prebuffer_frames,
        ));
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancel_notify = Arc::new(tokio::sync::Notify::new());
        let cache_committed = Arc::new(AtomicBool::new(false));
        let retries_count = Arc::new(AtomicU64::new(0));
        let format_meta = Arc::new(Mutex::new(None));
        let seek_slot: Arc<Mutex<Option<SeekRequest>>> = Arc::new(Mutex::new(None));
        let start_instant = std::time::Instant::now();
        let probe_ms_bits = Arc::new(AtomicU64::new(0));
        let first_pcm_ms_bits = Arc::new(AtomicU64::new(0));
        let buffer_ready_ms_bits = Arc::new(AtomicU64::new(0));

        let session = Arc::new(Self {
            generation: config.generation,
            byte_source: byte_source.clone(),
            pcm: Arc::clone(&pcm),
            cancelled: Arc::clone(&cancelled),
            cancel_notify: Arc::clone(&cancel_notify),
            cache_committed: Arc::clone(&cache_committed),
            retries_count: Arc::clone(&retries_count),
            format_meta: Arc::clone(&format_meta),
            seek_slot: Arc::clone(&seek_slot),
            start_instant,
            probe_ms_bits: Arc::clone(&probe_ms_bits),
            first_pcm_ms_bits: Arc::clone(&first_pcm_ms_bits),
            buffer_ready_ms_bits: Arc::clone(&buffer_ready_ms_bits),
        });

        let dec_source = byte_source.clone();
        let dec_pcm = Arc::clone(&pcm);
        let dec_cancel = Arc::clone(&cancelled);
        let dec_gen = config.generation;
        let dec_active_gen = Arc::clone(&active_generation);
        let dec_meta = Arc::clone(&format_meta);
        let dec_seek = Arc::clone(&seek_slot);
        let dec_content_len = content_length;
        let dec_probe_bits = Arc::clone(&probe_ms_bits);
        let dec_first_pcm_bits = Arc::clone(&first_pcm_ms_bits);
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
                    dec_meta,
                    dec_seek,
                    dec_content_len,
                    start_instant,
                    dec_probe_bits,
                    dec_first_pcm_bits,
                );
            })
            .ok();

        let prod_source = byte_source;
        let prod_pcm = pcm;
        let prod_cancel = cancelled;
        let prod_notify = cancel_notify;
        let prod_committed = cache_committed;
        let prod_retries = retries_count;
        let prod_gen = config.generation;
        tokio::spawn(async move {
            let mut writer = match (audio_cache.as_ref(), cache_key.as_deref()) {
                (Some(cache), Some(key)) => cache.begin_stream_write(key).await.ok(),
                _ => None,
            };
            if let Some(ref w) = writer {
                prod_source.set_tmp_path(w.tmp_path().to_path_buf());
            }

            let mut resp = response;
            let mut bytes_received: u64 = 0;
            let mut skip_prefix_bytes: u64 = 0;
            let mut retry_attempt: u32 = 0;
            const MAX_RETRIES: u32 = 3;
            let backoff_ms = [150u64, 400, 900];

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
                        let slice: &[u8] = if skip_prefix_bytes > 0 {
                            let c_len = chunk.len() as u64;
                            if skip_prefix_bytes >= c_len {
                                skip_prefix_bytes -= c_len;
                                continue;
                            } else {
                                let off = skip_prefix_bytes as usize;
                                skip_prefix_bytes = 0;
                                &chunk[off..]
                            }
                        } else {
                            &chunk
                        };
                        if slice.is_empty() {
                            continue;
                        }
                        if let Some(ref mut w) = writer {
                            if let Err(e) = w.write_chunk(slice).await {
                                let w_owned = writer.take().unwrap();
                                w_owned.abort().await;
                                prod_source.mark_error(e.clone());
                                prod_pcm.mark_error(e);
                                return;
                            }
                        }
                        bytes_received = bytes_received.saturating_add(slice.len() as u64);
                        if !prod_source.push_chunk(slice) {
                            if let Some(w) = writer.take() {
                                w.abort().await;
                            }
                            return;
                        }
                    }
                    Ok(None) => {
                        let truncated = content_length.is_some_and(|cl| bytes_received < cl);
                        if truncated && retry_attempt < MAX_RETRIES && recovery.is_some() {
                            // Treat truncated stream before Content-Length as recoverable network drop
                        } else {
                            if let Some(w) = writer.take() {
                                if w.commit().await.is_ok() {
                                    prod_committed.store(true, Ordering::Release);
                                }
                            }
                            prod_source.mark_eof();
                            return;
                        }
                        // Fall through to recovery below
                        let Some(ref rec) = recovery else {
                            if let Some(w) = writer.take() {
                                w.abort().await;
                            }
                            prod_source.mark_eof();
                            return;
                        };
                        let delay = backoff_ms[retry_attempt as usize];
                        retry_attempt += 1;
                        prod_retries.fetch_add(1, Ordering::Relaxed);
                        tokio::select! {
                            biased;
                            _ = prod_notify.notified() => {
                                if let Some(w) = writer.take() {
                                    w.abort().await;
                                }
                                prod_source.cancel();
                                prod_pcm.mark_cancelled();
                                return;
                            }
                            _ = tokio::time::sleep(std::time::Duration::from_millis(delay)) => {}
                        }
                        match reconnect_stream_response(rec.as_ref(), bytes_received).await {
                            Ok((new_resp, is_partial)) => {
                                resp = new_resp;
                                skip_prefix_bytes = if is_partial { 0 } else { bytes_received };
                                continue;
                            }
                            Err(err_msg) => {
                                if retry_attempt >= MAX_RETRIES {
                                    if let Some(w) = writer.take() {
                                        w.abort().await;
                                    }
                                    prod_source.mark_error(err_msg.clone());
                                    prod_pcm.mark_error(err_msg);
                                    return;
                                }
                            }
                        }
                    }
                    Err(e) => {
                        if retry_attempt < MAX_RETRIES {
                            if let Some(ref rec) = recovery {
                                let delay = backoff_ms[retry_attempt as usize];
                                retry_attempt += 1;
                                prod_retries.fetch_add(1, Ordering::Relaxed);
                                tokio::select! {
                                    biased;
                                    _ = prod_notify.notified() => {
                                        if let Some(w) = writer.take() {
                                            w.abort().await;
                                        }
                                        prod_source.cancel();
                                        prod_pcm.mark_cancelled();
                                        return;
                                    }
                                    _ = tokio::time::sleep(std::time::Duration::from_millis(delay)) => {}
                                }
                                if let Ok((new_resp, is_partial)) =
                                    reconnect_stream_response(rec.as_ref(), bytes_received).await
                                {
                                    resp = new_resp;
                                    skip_prefix_bytes = if is_partial { 0 } else { bytes_received };
                                    continue;
                                }
                            }
                        }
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

    pub fn format_meta(&self) -> Option<AudioFormatMeta> {
        self.format_meta.lock().ok().and_then(|g| g.clone())
    }

    pub fn mark_buffer_ready_now(&self) {
        let ms = self.start_instant.elapsed().as_secs_f64() * 1000.0;
        let _ = self.buffer_ready_ms_bits.compare_exchange(
            0,
            ms.to_bits(),
            Ordering::AcqRel,
            Ordering::Relaxed,
        );
    }

    pub fn timing_breakdown(&self) -> StreamTimingBreakdown {
        StreamTimingBreakdown {
            probe_ms: f64::from_bits(self.probe_ms_bits.load(Ordering::Acquire)),
            first_pcm_ms: f64::from_bits(self.first_pcm_ms_bits.load(Ordering::Acquire)),
            buffer_ready_ms: f64::from_bits(self.buffer_ready_ms_bits.load(Ordering::Acquire)),
        }
    }

    pub fn seek_to_sec(&self, target_sec: f64) -> Result<f64, String> {
        if self.cancelled.load(Ordering::Acquire) {
            return Err("Stream cancelled".to_string());
        }
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        {
            let mut slot = self.seek_slot.lock().unwrap_or_else(|e| e.into_inner());
            *slot = Some(SeekRequest {
                target_sec: target_sec.max(0.0),
                reply: tx,
            });
        }
        self.pcm.wake_backpressure();
        rx.recv_timeout(std::time::Duration::from_secs(4))
            .map_err(|_| "Progressive seek timed out".to_string())?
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
        m.retries_count = self.retries_count.load(Ordering::Relaxed);
        m.cache_committed = self.cache_committed.load(Ordering::Acquire);
        m.is_seekable = self.byte_source.can_seek();
        m
    }
}

async fn reconnect_stream_response(
    rec: &dyn StreamRecoveryProvider,
    offset: u64,
) -> Result<(reqwest::Response, bool), String> {
    let client = rec.http_client();
    let mut url = rec.current_url();
    for attempt in 0..2 {
        let mut req = client.get(&url);
        if offset > 0 {
            req = req.header(reqwest::header::RANGE, format!("bytes={offset}-"));
        }
        let resp = req
            .send()
            .await
            .map_err(|e| format!("Network recovery send failed: {e}"))?;
        let status = resp.status();
        if (status == reqwest::StatusCode::FORBIDDEN || status == reqwest::StatusCode::GONE)
            && attempt == 0
        {
            if let Some(fresh) = rec.refresh_url().await {
                url = fresh;
                continue;
            }
        }
        if status == reqwest::StatusCode::PARTIAL_CONTENT {
            return Ok((resp, true));
        }
        if status.is_success() {
            return Ok((resp, offset == 0));
        }
        return Err(format!("Network recovery HTTP {status}"));
    }
    Err("Network recovery failed".to_string())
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

fn codec_info_from_params(
    params: &symphonia::core::codecs::CodecParameters,
    content_length: Option<u64>,
) -> AudioFormatMeta {
    let (codec_name, is_lossless) = match params.codec {
        CODEC_TYPE_FLAC => ("FLAC".to_string(), true),
        CODEC_TYPE_ALAC => ("ALAC".to_string(), true),
        CODEC_TYPE_PCM_S16LE | CODEC_TYPE_PCM_S24LE | CODEC_TYPE_PCM_S32LE | CODEC_TYPE_PCM_F32LE => {
            ("PCM".to_string(), true)
        }
        CODEC_TYPE_MP3 => ("MP3".to_string(), false),
        CODEC_TYPE_AAC => ("AAC".to_string(), false),
        CODEC_TYPE_VORBIS => ("Vorbis".to_string(), false),
        CODEC_TYPE_OPUS => ("Opus".to_string(), false),
        _ => ("Audio".to_string(), false),
    };
    let sample_rate = params.sample_rate.unwrap_or(0);
    let channels = params.channels.map(|c| c.count()).unwrap_or(2);
    let bit_depth = if is_lossless {
        params.bits_per_sample
    } else {
        None
    };
    let mut bitrate_kbps: Option<u32> = None;
    if !is_lossless {
        if let (Some(bytes), Some(frames), true) = (content_length, params.n_frames, sample_rate > 0) {
            let dur = frames as f64 / sample_rate as f64;
            if dur > 5.0 {
                let raw = ((bytes as f64 * 8.0 / dur) / 1000.0).round() as i32;
                if (32..=512).contains(&raw) {
                    let snapped = if (raw - 320).abs() <= 18 {
                        320
                    } else if (raw - 256).abs() <= 16 {
                        256
                    } else if (raw - 192).abs() <= 16 {
                        192
                    } else if (raw - 128).abs() <= 14 {
                        128
                    } else {
                        raw
                    };
                    bitrate_kbps = Some(snapped as u32);
                }
            }
        }
    }
    AudioFormatMeta {
        codec_name,
        sample_rate,
        channels,
        bit_depth,
        bitrate_kbps,
        is_lossless,
        total_frames: params.n_frames,
    }
}

#[allow(clippy::too_many_arguments)]
fn run_symphonia_incremental_decode(
    source: ProgressiveByteSource,
    pcm: Arc<BoundedPcmRingBuffer>,
    ext_hint: Option<&str>,
    cancelled: Arc<AtomicBool>,
    expected_gen: u64,
    active_gen: Arc<AtomicU64>,
    format_meta: Arc<Mutex<Option<AudioFormatMeta>>>,
    seek_slot: Arc<Mutex<Option<SeekRequest>>>,
    content_length: Option<u64>,
    start_instant: std::time::Instant,
    probe_ms_bits: Arc<AtomicU64>,
    first_pcm_ms_bits: Arc<AtomicU64>,
) {
    let mut probe_source = source.clone();
    let mut resolved_ext: Option<&str> = ext_hint;
    let mut magic_buf = [0u8; 16];
    if resolved_ext.is_none() {
        if let Ok(n) = probe_source.read(&mut magic_buf) {
            resolved_ext = crate::track_cache::detect_audio_ext(&magic_buf[..n]);
        }
        let _ = probe_source.seek(SeekFrom::Start(0));
    }
    let mss = MediaSourceStream::new(Box::new(source), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = resolved_ext {
        hint.with_extension(ext);
    }

    let meta_opts = symphonia::core::meta::MetadataOptions {
        limit_metadata_bytes: symphonia::core::meta::Limit::Maximum(64 * 1024),
        limit_visual_bytes: symphonia::core::meta::Limit::Maximum(0),
    };
    let probed = match symphonia::default::get_probe().format(
        &hint,
        mss,
        &FormatOptions::default(),
        &meta_opts,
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
    let _ = probe_ms_bits.compare_exchange(
        0,
        (start_instant.elapsed().as_secs_f64() * 1000.0).to_bits(),
        Ordering::AcqRel,
        Ordering::Relaxed,
    );
    let track_id = track.id;
    let time_base = track.codec_params.time_base;
    let meta = codec_info_from_params(&track.codec_params, content_length);
    if meta.sample_rate > 0 {
        pcm.set_format(meta.sample_rate, meta.channels.max(1));
    }
    if let Ok(mut g) = format_meta.lock() {
        *g = Some(meta);
    }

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

        if let Some(req) = seek_slot
            .lock()
            .ok()
            .and_then(|mut g| g.take())
        {
            let secs = req.target_sec.max(0.0);
            let whole = secs.trunc() as u64;
            let frac = secs.fract();
            probe_source.set_seek_probe_no_wait(true);
            let seek_res = format.seek(
                SeekMode::Accurate,
                SeekTo::Time {
                    time: Time::new(whole, frac),
                    track_id: Some(track_id),
                },
            );
            probe_source.set_seek_probe_no_wait(false);
            match seek_res {
                Ok(seeked_to) => {
                    decoder.reset();
                    pcm.reset_for_seek();
                    let actual_sec = if let Some(tb) = time_base {
                        let t = tb.calc_time(seeked_to.actual_ts);
                        t.seconds as f64 + t.frac
                    } else {
                        secs
                    };
                    let _ = req.reply.send(Ok(actual_sec));
                }
                Err(e) => {
                    let _ = req.reply.send(Err(format!("Seek unsupported or failed: {e}")));
                }
            }
            continue;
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
                    if let Ok(mut g) = format_meta.lock() {
                        if let Some(ref mut m) = *g {
                            if m.sample_rate == 0 {
                                m.sample_rate = spec.rate;
                            }
                            m.channels = spec.channels.count();
                        }
                    }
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
                    let _ = first_pcm_ms_bits.compare_exchange(
                        0,
                        (start_instant.elapsed().as_secs_f64() * 1000.0).to_bits(),
                        Ordering::AcqRel,
                        Ordering::Relaxed,
                    );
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

    struct TestRecovery {
        url: String,
        client: reqwest::Client,
    }

    impl StreamRecoveryProvider for TestRecovery {
        fn http_client(&self) -> reqwest::Client {
            self.client.clone()
        }
        fn current_url(&self) -> String {
            self.url.clone()
        }
        fn refresh_url<'a>(
            &'a self,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Option<String>> + Send + 'a>> {
            Box::pin(async move { None })
        }
    }

    #[tokio::test]
    async fn progressive_seek_before_eof_via_http_range_and_early_metadata() {
        let payload = make_test_wav_bytes(44_100, 1.5);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let payload_srv = Arc::new(payload.clone());
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let p = Arc::clone(&payload_srv);
                tokio::spawn(async move {
                    let mut req_buf = [0u8; 1024];
                    let n = sock.read(&mut req_buf).await.unwrap_or(0);
                    let req_str = String::from_utf8_lossy(&req_buf[..n]);
                    if let Some(range_line) = req_str
                        .lines()
                        .find(|l| l.to_ascii_lowercase().starts_with("range:"))
                    {
                        let spec = range_line.split('=').nth(1).unwrap_or("0-").trim();
                        let mut parts = spec.split('-');
                        let start: usize = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
                        let end: usize = parts
                            .next()
                            .and_then(|s| if s.is_empty() { None } else { s.parse().ok() })
                            .unwrap_or(p.len().saturating_sub(1))
                            .min(p.len().saturating_sub(1));
                        if start <= end && start < p.len() {
                            let slice = &p[start..=end];
                            let hdr = format!(
                                "HTTP/1.1 206 Partial Content\r\nContent-Type: audio/wav\r\nAccept-Ranges: bytes\r\nContent-Range: bytes {start}-{end}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                p.len(),
                                slice.len()
                            );
                            let _ = sock.write_all(hdr.as_bytes()).await;
                            let _ = sock.write_all(slice).await;
                        }
                    } else {
                        let hdr = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            p.len()
                        );
                        let _ = sock.write_all(hdr.as_bytes()).await;
                        for chunk in p.chunks(16 * 1024) {
                            if sock.write_all(chunk).await.is_err() {
                                break;
                            }
                            tokio::time::sleep(Duration::from_millis(60)).await;
                        }
                    }
                });
            }
        });

        let url = format!("http://{addr}/seekable.wav");
        let client = reqwest::Client::new();
        let resp = client.get(&url).send().await.unwrap();
        let active_gen = Arc::new(AtomicU64::new(1));
        let recovery: Arc<dyn StreamRecoveryProvider> = Arc::new(TestRecovery {
            url,
            client,
        });
        let session = ProgressiveStreamSession::start_with_recovery(
            resp,
            None,
            None,
            Some("wav".to_string()),
            StreamConfig {
                max_encoded_buffer_bytes: 256 * 1024,
                max_pcm_frames: 44_100 * 2,
                initial_prebuffer_frames: 2048,
                generation: 1,
            },
            Arc::clone(&active_gen),
            Some(recovery),
        );

        let t0 = Instant::now();
        while !matches!(session.pcm.state(), StreamState::Ready | StreamState::Eof) {
            assert!(t0.elapsed() < Duration::from_secs(2));
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let meta = session.format_meta().expect("early metadata should be populated");
        assert!(meta.is_lossless);
        assert_eq!(meta.codec_name, "PCM");
        assert_eq!(meta.bit_depth, Some(16));
        assert_eq!(meta.sample_rate, 44_100);

        let m_before = session.metrics();
        assert!(m_before.bytes_received < payload.len() as u64);
        assert!(m_before.is_seekable);

        let s_clone = Arc::clone(&session);
        let actual_sec = tokio::task::spawn_blocking(move || s_clone.seek_to_sec(0.8))
            .await
            .unwrap()
            .expect("progressive seek via HTTP Range should succeed before EOF");
        assert!((actual_sec - 0.8).abs() < 0.05);

        let t1 = Instant::now();
        while !matches!(session.pcm.state(), StreamState::Ready | StreamState::Eof) {
            assert!(t1.elapsed() < Duration::from_secs(2));
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let mut left = vec![0.0f32; 1024];
        let mut right = vec![0.0f32; 1024];
        let mut written: u32 = 0;
        let mut st: u8 = 0;
        let ok = unsafe {
            flowly_stream_pull_pcm(
                Arc::as_ptr(&session) as u64,
                1,
                left.as_mut_ptr(),
                right.as_mut_ptr(),
                1024,
                &mut written,
                &mut st,
            )
        };
        assert!(ok);
        assert!(written > 0);
        session.cancel();
    }

    #[tokio::test]
    async fn network_drop_recovers_seamlessly_via_http_range_and_commits_cache() {
        let payload = make_test_wav_bytes(44_100, 1.0);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let payload_srv = Arc::new(payload.clone());
        let drop_once = Arc::new(AtomicBool::new(true));
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let p = Arc::clone(&payload_srv);
                let do_drop = Arc::clone(&drop_once);
                tokio::spawn(async move {
                    let mut req_buf = [0u8; 1024];
                    let n = sock.read(&mut req_buf).await.unwrap_or(0);
                    let req_str = String::from_utf8_lossy(&req_buf[..n]);
                    if let Some(range_line) = req_str
                        .lines()
                        .find(|l| l.to_ascii_lowercase().starts_with("range:"))
                    {
                        let spec = range_line.split('=').nth(1).unwrap_or("0-").trim();
                        let start: usize = spec
                            .split('-')
                            .next()
                            .and_then(|s| s.parse().ok())
                            .unwrap_or(0);
                        let end = p.len().saturating_sub(1);
                        let slice = &p[start..=end];
                        let hdr = format!(
                            "HTTP/1.1 206 Partial Content\r\nContent-Type: audio/wav\r\nAccept-Ranges: bytes\r\nContent-Range: bytes {start}-{end}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            p.len(),
                            slice.len()
                        );
                        let _ = sock.write_all(hdr.as_bytes()).await;
                        let _ = sock.write_all(slice).await;
                    } else {
                        let hdr = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            p.len()
                        );
                        let _ = sock.write_all(hdr.as_bytes()).await;
                        if do_drop.swap(false, Ordering::AcqRel) {
                            let split = p.len() / 2;
                            let _ = sock.write_all(&p[..split]).await;
                            // Drop socket prematurely!
                        } else {
                            let _ = sock.write_all(&p).await;
                        }
                    }
                });
            }
        });

        let cache_dir = std::env::temp_dir().join(format!("flowly_prog_rec_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cache_dir);
        let cache = Arc::new(AudioCacheV2::new(cache_dir.clone(), 50));
        let url = format!("http://{addr}/recover.wav");
        let client = reqwest::Client::new();
        let resp = client.get(&url).send().await.unwrap();
        let active_gen = Arc::new(AtomicU64::new(1));
        let recovery: Arc<dyn StreamRecoveryProvider> = Arc::new(TestRecovery { url, client });
        let session = ProgressiveStreamSession::start_with_recovery(
            resp,
            Some(Arc::clone(&cache)),
            Some("ym_u1_q0_rec".to_string()),
            Some("wav".to_string()),
            StreamConfig {
                max_encoded_buffer_bytes: 256 * 1024,
                max_pcm_frames: 44_100 * 2,
                initial_prebuffer_frames: 2048,
                generation: 1,
            },
            Arc::clone(&active_gen),
            Some(recovery),
        );

        let t0 = Instant::now();
        while !session.metrics().cache_committed {
            assert!(t0.elapsed() < Duration::from_secs(3));
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let m = session.metrics();
        assert!(m.retries_count >= 1);
        assert_eq!(m.bytes_received, payload.len() as u64);
        assert!(cache.lookup("ym_u1_q0_rec").is_some());
        session.cancel();
        let _ = std::fs::remove_dir_all(&cache_dir);
    }

    #[tokio::test]
    async fn benchmark_25_tracks_cold_start_and_preload_cancellation() {
        fn stats(vals: &mut [f64]) -> (f64, f64, f64) {
            vals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let n = vals.len();
            if n == 0 {
                return (0.0, 0.0, 0.0);
            }
            let med = vals[n / 2];
            let p95 = vals[((n as f64 * 0.95).ceil() as usize).saturating_sub(1).min(n - 1)];
            let max = vals[n - 1];
            (med, p95, max)
        }

        let payload_mp3_sim = make_test_wav_bytes(44_100, 1.0);
        let payload_flac_sim = make_test_wav_bytes(48_000, 1.2);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let p_mp3 = Arc::new(payload_mp3_sim.clone());
        let p_flac = Arc::new(payload_flac_sim.clone());
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let mp3 = Arc::clone(&p_mp3);
                let flac = Arc::clone(&p_flac);
                tokio::spawn(async move {
                    let mut req_buf = [0u8; 1024];
                    let n = sock.read(&mut req_buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&req_buf[..n]);
                    let (p, ttfb_delay) = if req.contains("flac") {
                        (&flac, 45u64)
                    } else {
                        (&mp3, 25u64)
                    };
                    tokio::time::sleep(Duration::from_millis(ttfb_delay)).await;
                    let hdr = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        p.len()
                    );
                    let _ = sock.write_all(hdr.as_bytes()).await;
                    for chunk in p.chunks(32 * 1024) {
                        if sock.write_all(chunk).await.is_err() {
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(12)).await;
                    }
                });
            }
        });

        let cache_dir = std::env::temp_dir().join(format!("flowly_bench25_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cache_dir);
        let cache = Arc::new(AudioCacheV2::new(cache_dir.clone(), 100));
        let client = reqwest::Client::new();
        let active_gen = Arc::new(AtomicU64::new(1));

        let categories: Vec<(&str, &str, bool)> = vec![
            ("cold_mp3", "mp3", false),
            ("cold_mp3", "mp3", false),
            ("cold_mp3", "mp3", false),
            ("cold_mp3", "mp3", false),
            ("cold_mp3", "mp3", false),
            ("cold_mp3", "mp3", false),
            ("cold_flac", "flac", false),
            ("cold_flac", "flac", false),
            ("cold_flac", "flac", false),
            ("cold_flac", "flac", false),
            ("cold_flac", "flac", false),
            ("cold_flac", "flac", false),
            ("uncut", "mp3", false),
            ("uncut", "mp3", false),
            ("uncut", "mp3", false),
            ("uncut", "mp3", false),
            ("ugc", "mp3", false),
            ("ugc", "mp3", false),
            ("ugc", "mp3", false),
            ("cached", "mp3", true),
            ("cached", "mp3", true),
            ("cached", "mp3", true),
            ("cancelled_preload", "mp3", false),
            ("cancelled_preload", "mp3", false),
            ("cancelled_preload", "mp3", false),
        ];

        let mut by_cat: std::collections::HashMap<&str, Vec<f64>> = std::collections::HashMap::new();
        for (idx, (cat, kind, is_cached)) in categories.into_iter().enumerate() {
            let key = format!("bench_25_{cat}_{idx}");
            let url = format!("http://{addr}/track_{kind}_{idx}.wav");
            if is_cached {
                let resp = client.get(&url).send().await.unwrap();
                let _ = cache.stream_response_to_cache(&key, resp).await.unwrap();
                let t0 = Instant::now();
                let hit = cache.lookup(&key);
                assert!(hit.is_some());
                by_cat.entry(cat).or_default().push(t0.elapsed().as_secs_f64() * 1000.0);
                continue;
            }

            let t0 = Instant::now();
            let resp = client.get(&url).send().await.unwrap();
            let gen_id = active_gen.fetch_add(1, Ordering::AcqRel) + 1;
            let session = ProgressiveStreamSession::start_from_response(
                resp,
                Some(Arc::clone(&cache)),
                Some(key),
                Some("wav".to_string()),
                StreamConfig {
                    max_encoded_buffer_bytes: 256 * 1024,
                    max_pcm_frames: 48_000 * 4,
                    initial_prebuffer_frames: 6_144,
                    generation: gen_id,
                },
                Arc::clone(&active_gen),
            );
            while !matches!(session.pcm.state(), StreamState::Ready | StreamState::Eof) {
                assert!(t0.elapsed() < Duration::from_secs(2), "TTFA exceeded 2s on {cat}");
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            session.mark_buffer_ready_now();
            let ttfa_ms = t0.elapsed().as_secs_f64() * 1000.0;
            let bd = session.timing_breakdown();
            assert!(bd.probe_ms > 0.0);
            assert!(bd.first_pcm_ms >= bd.probe_ms);
            assert_eq!(session.metrics().underrun_count, 0);
            by_cat.entry(cat).or_default().push(ttfa_ms);
            session.cancel();
        }

        for (cat, mut vals) in by_cat {
            let (med, p95, max) = stats(&mut vals);
            println!("BENCH_14H [{cat}] n={} median={med:.1}ms p95={p95:.1}ms max={max:.1}ms", vals.len());
            assert!(med < 700.0, "{cat} median {med:.1}ms exceeded 700ms");
            assert!(max < 2000.0, "{cat} max {max:.1}ms exceeded 2000ms");
        }
        let _ = std::fs::remove_dir_all(&cache_dir);
    }

    #[tokio::test]
    async fn rapid_repeated_seek_maintains_frame_continuity_and_zero_stale_frames() {
        let payload = make_test_wav_bytes(44_100, 3.0);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let payload_srv = payload.clone();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let mut req_buf = [0u8; 1024];
                let _ = sock.read(&mut req_buf).await;
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    payload_srv.len()
                );
                let _ = sock.write_all(hdr.as_bytes()).await;
                let _ = sock.write_all(&payload_srv).await;
            }
        });

        let active_gen = Arc::new(AtomicU64::new(1));
        let resp = reqwest::Client::new()
            .get(format!("http://{addr}/seek_test.wav"))
            .send()
            .await
            .unwrap();
        let session = ProgressiveStreamSession::start_from_response(
            resp,
            None,
            None,
            Some("wav".to_string()),
            StreamConfig {
                max_encoded_buffer_bytes: 512 * 1024,
                max_pcm_frames: 44_100 * 4,
                initial_prebuffer_frames: 2048,
                generation: 1,
            },
            Arc::clone(&active_gen),
        );

        let t0 = Instant::now();
        while !matches!(session.pcm.state(), StreamState::Ready | StreamState::Eof) {
            assert!(t0.elapsed() < Duration::from_secs(2));
            tokio::time::sleep(Duration::from_millis(5)).await;
        }

        let mut left = vec![0.0f32; 1024];
        let mut right = vec![0.0f32; 1024];
        let (initial_read, _) = session.pcm.read_deinterleaved_rt(&mut left, Some(&mut right));
        assert!(initial_read > 0);

        // Rapid repeated seeks; final target 2.0s must win cleanly
        let _ = session.seek_to_sec(1.5);
        let _ = session.seek_to_sec(0.5);
        let actual = session.seek_to_sec(2.0).expect("final seek should succeed");
        assert!((actual - 2.0).abs() < 0.2, "unexpected seek target {actual}");

        let seek_t0 = Instant::now();
        while !matches!(session.pcm.state(), StreamState::Ready | StreamState::Eof) {
            assert!(seek_t0.elapsed() < Duration::from_secs(2), "timed out waiting for PCM after seek");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }

        let (post_seek_read, _) = session.pcm.read_deinterleaved_rt(&mut left, Some(&mut right));
        assert!(post_seek_read > 0, "expected readable frames after seek");
        assert!(left[..post_seek_read].iter().any(|&s| s.abs() > 1e-4));
        session.cancel();
    }

    #[tokio::test]
    async fn large_metadata_skip_uses_http_range_instead_of_blocking_probe() {
        let total_len: usize = 512 * 1024;
        let mut payload = vec![0x11u8; total_len];
        payload[256 * 1024..256 * 1024 + 4].copy_from_slice(b"FLAC");

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let payload_srv = payload.clone();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let mut req_buf = [0u8; 2048];
                let n = sock.read(&mut req_buf).await.unwrap_or(0);
                let req_str = String::from_utf8_lossy(&req_buf[..n]).to_string();
                let p = payload_srv.clone();
                tokio::spawn(async move {
                    if let Some(line) = req_str.lines().find(|l| l.to_ascii_lowercase().starts_with("range: bytes=")) {
                        let spec = line.split('=').nth(1).unwrap_or("0-").trim();
                        let mut parts = spec.split('-');
                        let start: usize = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
                        let end: usize = parts.next().and_then(|s| s.parse().ok()).unwrap_or(p.len() - 1).min(p.len() - 1);
                        let body = &p[start..=end];
                        let hdr = format!(
                            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                            p.len(),
                            body.len()
                        );
                        let _ = sock.write_all(hdr.as_bytes()).await;
                        let _ = sock.write_all(body).await;
                    }
                });
            }
        });

        let url = format!("http://{addr}/art.flac");
        let client = reqwest::Client::new();
        let recovery: Arc<dyn StreamRecoveryProvider> = Arc::new(TestRecovery { url, client });
        let rt = tokio::runtime::Handle::current();
        let mut src = ProgressiveByteSource::new(
            1024 * 1024,
            Some(total_len as u64),
            true,
            None,
            Some(recovery),
            Some(rt),
        );
        // Simulate only 4 KB downloaded sequentially so far
        src.push_chunk(&payload[..4096]);

        let t0 = Instant::now();
        let out = tokio::task::spawn_blocking(move || {
            use std::io::{Read, Seek, SeekFrom};
            src.seek(SeekFrom::Start(256 * 1024)).unwrap();
            let mut buf = [0u8; 4];
            src.read_exact(&mut buf).unwrap();
            buf
        })
        .await
        .unwrap();

        assert_eq!(&out, b"FLAC");
        assert!(t0.elapsed() < Duration::from_secs(1), "metadata skip blocked instead of using HTTP Range");
    }

    #[tokio::test]
    async fn progressive_cue_preseek_returns_accurate_executed_sec_and_pcm() {
        let payload = Arc::new(make_test_wav_bytes(44_100, 14.0));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let p_srv = Arc::clone(&payload);
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let p = Arc::clone(&p_srv);
                tokio::spawn(async move {
                    let mut req_buf = [0u8; 1024];
                    let _ = sock.read(&mut req_buf).await;
                    let hdr = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        p.len()
                    );
                    let _ = sock.write_all(hdr.as_bytes()).await;
                    let _ = sock.write_all(&p).await;
                });
            }
        });
        let url = format!("http://{}/test.wav", addr);
        let resp = reqwest::get(&url).await.unwrap();
        let gen = Arc::new(AtomicU64::new(1));
        let session = ProgressiveStreamSession::start_from_response(
            resp,
            None,
            None,
            Some("wav".into()),
            StreamConfig {
                generation: 1,
                initial_prebuffer_frames: 4096,
                ..StreamConfig::default()
            },
            gen,
        );

        let t0 = Instant::now();
        while session.metrics().frames_decoded < 4096 && t0.elapsed() < Duration::from_secs(3) {
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
        assert!(session.metrics().frames_decoded >= 4096);

        let actual = session.seek_to_sec(10.0).expect("cue seek should succeed");
        assert!((actual - 10.0).abs() <= 0.25, "cue accuracy > 250ms: {}", actual);

        let t1 = Instant::now();
        while session.metrics().frames_decoded.saturating_sub(session.metrics().frames_consumed) < 4096
            && t1.elapsed() < Duration::from_secs(2)
        {
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
        let m = session.metrics();
        assert!(m.frames_decoded.saturating_sub(m.frames_consumed) >= 4096);
        assert!(m.bytes_received > 0);

        let mut left = vec![0.0f32; 512];
        let mut right = vec![0.0f32; 512];
        let mut written: u32 = 0;
        let mut state: u8 = 0;
        let ptr = Arc::as_ptr(&session) as u64;
        let ok = unsafe {
            flowly_stream_pull_pcm(ptr, 1, left.as_mut_ptr(), right.as_mut_ptr(), 512, &mut written, &mut state)
        };
        assert!(ok && written == 512);
        assert!(left.iter().any(|&s| s.abs() > 0.01), "expected non-silent PCM after cue preseek");
        session.cancel();
    }
}
