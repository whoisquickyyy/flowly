use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum EngineState {
    Stopped = 0,
    Playing = 1,
    Paused = 2,
}

impl EngineState {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Playing,
            2 => Self::Paused,
            _ => Self::Stopped,
        }
    }
}

/// Lock-free realtime audio clock shared between the CPAL audio callback,
/// the Symphonia decoder thread, and UI/control callers.
#[derive(Debug)]
pub struct AudioClock {
    inner: Arc<AudioClockInner>,
}

#[derive(Debug)]
struct AudioClockInner {
    state: AtomicU8,
    sample_rate: AtomicU64,
    played_frames: AtomicU64,
    seek_base_frames: AtomicU64,
    underrun_count: AtomicU64,
    callback_count: AtomicU64,
    generation: AtomicU64,
    clear_ring_seq: AtomicU64,
}

impl Clone for AudioClock {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl AudioClock {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            inner: Arc::new(AudioClockInner {
                state: AtomicU8::new(EngineState::Stopped as u8),
                sample_rate: AtomicU64::new(sample_rate.max(1) as u64),
                played_frames: AtomicU64::new(0),
                seek_base_frames: AtomicU64::new(0),
                underrun_count: AtomicU64::new(0),
                callback_count: AtomicU64::new(0),
                generation: AtomicU64::new(1),
                clear_ring_seq: AtomicU64::new(0),
            }),
        }
    }

    pub fn state(&self) -> EngineState {
        EngineState::from_u8(self.inner.state.load(Ordering::Acquire))
    }

    pub fn set_state(&self, state: EngineState) {
        self.inner.state.store(state as u8, Ordering::Release);
    }

    pub fn sample_rate(&self) -> u32 {
        self.inner.sample_rate.load(Ordering::Acquire) as u32
    }

    pub fn set_sample_rate(&self, sample_rate: u32) {
        self.inner
            .sample_rate
            .store(sample_rate.max(1) as u64, Ordering::Release);
    }

    pub fn generation(&self) -> u64 {
        self.inner.generation.load(Ordering::Acquire)
    }

    pub fn bump_generation(&self) -> u64 {
        self.inner.generation.fetch_add(1, Ordering::AcqRel) + 1
    }

    pub fn request_ring_clear(&self) -> u64 {
        self.inner.clear_ring_seq.fetch_add(1, Ordering::AcqRel) + 1
    }

    pub fn clear_ring_seq(&self) -> u64 {
        self.inner.clear_ring_seq.load(Ordering::Acquire)
    }

    pub fn reset_position(&self, frame_offset: u64) {
        self.inner.played_frames.store(0, Ordering::Release);
        self.inner
            .seek_base_frames
            .store(frame_offset, Ordering::Release);
    }

    #[inline]
    pub fn record_frames_consumed(&self, frames: u64) {
        self.inner.played_frames.fetch_add(frames, Ordering::Relaxed);
    }

    #[inline]
    pub fn record_underrun(&self) {
        self.inner.underrun_count.fetch_add(1, Ordering::Relaxed);
    }

    #[inline]
    pub fn record_callback(&self) {
        self.inner.callback_count.fetch_add(1, Ordering::Relaxed);
    }

    pub fn total_frames(&self) -> u64 {
        self.inner.seek_base_frames.load(Ordering::Acquire)
            + self.inner.played_frames.load(Ordering::Acquire)
    }

    pub fn position_sec(&self) -> f64 {
        let sr = self.sample_rate().max(1) as f64;
        self.total_frames() as f64 / sr
    }

    pub fn underruns(&self) -> u64 {
        self.inner.underrun_count.load(Ordering::Acquire)
    }

    pub fn callbacks(&self) -> u64 {
        self.inner.callback_count.load(Ordering::Acquire)
    }

    pub fn reset_counters(&self) {
        self.inner.underrun_count.store(0, Ordering::Release);
        self.inner.callback_count.store(0, Ordering::Release);
    }
}
