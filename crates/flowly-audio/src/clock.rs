use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum DeckId {
    A = 0,
    B = 1,
}

impl DeckId {
    pub fn other(self) -> Self {
        match self {
            Self::A => Self::B,
            Self::B => Self::A,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum EngineState {
    Stopped = 0,
    Playing = 1,
    Paused = 2,
    Buffering = 3,
    Ready = 4,
}

impl EngineState {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Playing,
            2 => Self::Paused,
            3 => Self::Buffering,
            4 => Self::Ready,
            _ => Self::Stopped,
        }
    }
}

#[derive(Debug)]
pub struct DeckClock {
    state: AtomicU8,
    played_frames: AtomicU64,
    seek_base_frames: AtomicU64,
    generation: AtomicU64,
    seek_seq: AtomicU64,
    clear_ring_seq: AtomicU64,
    clear_ack_seq: AtomicU64,
    eof_flag: AtomicBool,
    playback_eof_flag: AtomicBool,
    intended_playing: AtomicBool,
    underrun_count: AtomicU64,
    buffer_fill_bits: AtomicU32,
    tempo_ratio_milli: AtomicU32,
    source_frames_milli: AtomicU64,
}

impl DeckClock {
    fn new() -> Self {
        Self {
            state: AtomicU8::new(EngineState::Stopped as u8),
            played_frames: AtomicU64::new(0),
            seek_base_frames: AtomicU64::new(0),
            generation: AtomicU64::new(1),
            seek_seq: AtomicU64::new(0),
            clear_ring_seq: AtomicU64::new(0),
            clear_ack_seq: AtomicU64::new(0),
            eof_flag: AtomicBool::new(false),
            playback_eof_flag: AtomicBool::new(false),
            intended_playing: AtomicBool::new(false),
            underrun_count: AtomicU64::new(0),
            buffer_fill_bits: AtomicU32::new(0.0f32.to_bits()),
            tempo_ratio_milli: AtomicU32::new(1000),
            source_frames_milli: AtomicU64::new(0),
        }
    }

    pub fn state(&self) -> EngineState {
        EngineState::from_u8(self.state.load(Ordering::Acquire))
    }

    pub fn set_state(&self, state: EngineState) {
        self.state.store(state as u8, Ordering::Release);
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    pub fn bump_generation(&self) -> u64 {
        self.generation.fetch_add(1, Ordering::AcqRel) + 1
    }

    pub fn bump_seek_seq(&self) -> u64 {
        self.seek_seq.fetch_add(1, Ordering::AcqRel) + 1
    }

    pub fn seek_seq(&self) -> u64 {
        self.seek_seq.load(Ordering::Acquire)
    }

    pub fn request_ring_clear(&self) -> u64 {
        self.clear_ring_seq.fetch_add(1, Ordering::AcqRel) + 1
    }

    pub fn clear_ring_seq(&self) -> u64 {
        self.clear_ring_seq.load(Ordering::Acquire)
    }

    pub fn ack_ring_clear(&self, seq: u64) {
        self.clear_ack_seq.store(seq, Ordering::Release);
    }

    pub fn clear_ack_seq(&self) -> u64 {
        self.clear_ack_seq.load(Ordering::Acquire)
    }

    pub fn reset_position(&self, frame_offset: u64) {
        self.played_frames.store(0, Ordering::Release);
        self.source_frames_milli.store(0, Ordering::Release);
        self.seek_base_frames.store(frame_offset, Ordering::Release);
    }

    #[inline]
    pub fn set_tempo_ratio(&self, ratio: f64) {
        let milli = (ratio.clamp(0.40, 1.50) * 1000.0).round() as u32;
        self.tempo_ratio_milli.store(milli.max(400), Ordering::Release);
    }

    #[inline]
    pub fn tempo_ratio(&self) -> f64 {
        self.tempo_ratio_milli.load(Ordering::Acquire) as f64 / 1000.0
    }

    #[inline]
    pub fn record_frames_consumed(&self, frames: u64) {
        self.played_frames.fetch_add(frames, Ordering::Relaxed);
        let milli = self.tempo_ratio_milli.load(Ordering::Relaxed) as u64;
        self.source_frames_milli
            .fetch_add(frames.saturating_mul(milli), Ordering::Relaxed);
    }

    #[inline]
    pub fn record_source_frames_consumed_milli(&self, frames_milli: u64) {
        self.source_frames_milli
            .fetch_add(frames_milli, Ordering::Relaxed);
    }

    #[inline]
    pub fn record_source_and_played_frames(&self, source_frames: u64, played_frames: u64) {
        self.played_frames.fetch_add(played_frames, Ordering::Relaxed);
        self.source_frames_milli
            .fetch_add(source_frames.saturating_mul(1000), Ordering::Relaxed);
    }

    #[inline]
    pub fn record_underrun(&self) {
        self.underrun_count.fetch_add(1, Ordering::Relaxed);
    }

    pub fn underruns(&self) -> u64 {
        self.underrun_count.load(Ordering::Acquire)
    }

    pub fn reset_underruns(&self) {
        self.underrun_count.store(0, Ordering::Release);
    }

    pub fn total_frames(&self) -> u64 {
        self.seek_base_frames.load(Ordering::Acquire)
            + (self.source_frames_milli.load(Ordering::Acquire) / 1000)
    }

    pub fn set_eof(&self, eof: bool) {
        self.eof_flag.store(eof, Ordering::Release);
    }

    pub fn is_eof(&self) -> bool {
        self.eof_flag.load(Ordering::Acquire)
    }

    pub fn set_playback_eof(&self, eof: bool) {
        self.playback_eof_flag.store(eof, Ordering::Release);
    }

    pub fn is_playback_eof(&self) -> bool {
        self.playback_eof_flag.load(Ordering::Acquire)
    }

    pub fn set_intended_playing(&self, playing: bool) {
        self.intended_playing.store(playing, Ordering::Release);
    }

    pub fn is_intended_playing(&self) -> bool {
        self.intended_playing.load(Ordering::Acquire)
    }

    #[inline]
    pub fn set_buffer_fill_ratio(&self, ratio: f32) {
        self.buffer_fill_bits
            .store(ratio.clamp(0.0, 1.0).to_bits(), Ordering::Release);
    }

    #[inline]
    pub fn buffer_fill_ratio(&self) -> f32 {
        f32::from_bits(self.buffer_fill_bits.load(Ordering::Acquire))
    }
}

/// Lock-free sample-based audio clock shared across both decks, the CPAL
/// realtime callback, decoder threads, and the control plane.
#[derive(Debug)]
pub struct AudioClock {
    inner: Arc<AudioClockInner>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum TransitionPhase {
    Idle = 0,
    Scheduled = 1,
    Mixing = 2,
    Completed = 3,
    Cancelled = 4,
}

impl TransitionPhase {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Scheduled,
            2 => Self::Mixing,
            3 => Self::Completed,
            4 => Self::Cancelled,
            _ => Self::Idle,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "Idle",
            Self::Scheduled => "Scheduled",
            Self::Mixing => "Mixing",
            Self::Completed => "Completed",
            Self::Cancelled => "Cancelled",
        }
    }
}

#[derive(Debug)]
struct AudioClockInner {
    sample_rate: AtomicU64,
    active_deck: AtomicU8,
    output_frames: AtomicU64,
    callback_count: AtomicU64,
    crossfade_active: AtomicBool,
    transition_phase: AtomicU8,
    transition_id: AtomicU64,
    next_transition_seq: AtomicU64,
    seek_seq: AtomicU64,
    transition_to_deck: AtomicU8,
    last_transition_planned_frame: AtomicU64,
    last_transition_actual_frame: AtomicU64,
    transition_progress_bits: std::sync::atomic::AtomicU32,
    transition_duration_ms: std::sync::atomic::AtomicU32,
    deck_a: DeckClock,
    deck_b: DeckClock,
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
                sample_rate: AtomicU64::new(sample_rate.max(1) as u64),
                active_deck: AtomicU8::new(DeckId::A as u8),
                output_frames: AtomicU64::new(0),
                callback_count: AtomicU64::new(0),
                crossfade_active: AtomicBool::new(false),
                transition_phase: AtomicU8::new(TransitionPhase::Idle as u8),
                transition_id: AtomicU64::new(0),
                next_transition_seq: AtomicU64::new(0),
                seek_seq: AtomicU64::new(0),
                transition_to_deck: AtomicU8::new(DeckId::B as u8),
                last_transition_planned_frame: AtomicU64::new(0),
                last_transition_actual_frame: AtomicU64::new(0),
                transition_progress_bits: std::sync::atomic::AtomicU32::new(0.0f32.to_bits()),
                transition_duration_ms: std::sync::atomic::AtomicU32::new(0),
                deck_a: DeckClock::new(),
                deck_b: DeckClock::new(),
            }),
        }
    }

    pub fn deck(&self, deck: DeckId) -> &DeckClock {
        match deck {
            DeckId::A => &self.inner.deck_a,
            DeckId::B => &self.inner.deck_b,
        }
    }

    pub fn active_deck(&self) -> DeckId {
        match self.inner.active_deck.load(Ordering::Acquire) {
            1 => DeckId::B,
            _ => DeckId::A,
        }
    }

    pub fn set_active_deck(&self, deck: DeckId) {
        self.inner.active_deck.store(deck as u8, Ordering::Release);
    }

    pub fn sample_rate(&self) -> u32 {
        self.inner.sample_rate.load(Ordering::Acquire) as u32
    }

    pub fn set_sample_rate(&self, sample_rate: u32) {
        self.inner
            .sample_rate
            .store(sample_rate.max(1) as u64, Ordering::Release);
    }

    #[inline]
    pub fn output_frames(&self) -> u64 {
        self.inner.output_frames.load(Ordering::Acquire)
    }

    #[inline]
    pub fn advance_output_frames(&self, frames: u64) {
        self.inner.output_frames.fetch_add(frames, Ordering::Relaxed);
    }

    #[inline]
    pub fn record_callback(&self) {
        self.inner.callback_count.fetch_add(1, Ordering::Relaxed);
    }

    pub fn callbacks(&self) -> u64 {
        self.inner.callback_count.load(Ordering::Acquire)
    }

    pub fn set_crossfade_active(&self, active: bool) {
        self.inner.crossfade_active.store(active, Ordering::Release);
    }

    pub fn is_crossfade_active(&self) -> bool {
        self.inner.crossfade_active.load(Ordering::Acquire)
    }

    pub fn bump_seek_seq(&self) -> u64 {
        self.inner.seek_seq.fetch_add(1, Ordering::AcqRel) + 1
    }

    pub fn seek_seq(&self) -> u64 {
        self.inner.seek_seq.load(Ordering::Acquire)
    }

    pub fn next_transition_id(&self) -> u64 {
        self.inner.next_transition_seq.fetch_add(1, Ordering::AcqRel) + 1
    }

    pub fn begin_transition_schedule(&self, to: DeckId) -> u64 {
        let id = self.next_transition_id();
        self.inner.transition_to_deck.store(to as u8, Ordering::Release);
        self.inner.transition_id.store(id, Ordering::Release);
        self.inner
            .transition_progress_bits
            .store(0.0f32.to_bits(), Ordering::Release);
        self.inner
            .transition_duration_ms
            .store(0, Ordering::Release);
        self.inner
            .transition_phase
            .store(TransitionPhase::Scheduled as u8, Ordering::Release);
        id
    }

    pub fn set_transition_phase(&self, phase: TransitionPhase) {
        if matches!(phase, TransitionPhase::Idle | TransitionPhase::Cancelled) {
            self.inner
                .transition_progress_bits
                .store(0.0f32.to_bits(), Ordering::Release);
        } else if phase == TransitionPhase::Completed {
            self.inner
                .transition_progress_bits
                .store(1.0f32.to_bits(), Ordering::Release);
        }
        self.inner
            .transition_phase
            .store(phase as u8, Ordering::Release);
    }

    #[inline]
    pub fn set_transition_progress(&self, progress: f32, duration_sec: f32) {
        let clamped = if progress.is_finite() {
            progress.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.inner
            .transition_progress_bits
            .store(clamped.to_bits(), Ordering::Release);
        if duration_sec.is_finite() && duration_sec > 0.0 {
            self.inner
                .transition_duration_ms
                .store((duration_sec * 1000.0).round() as u32, Ordering::Release);
        }
    }

    pub fn transition_progress(&self) -> f32 {
        let p = f32::from_bits(self.inner.transition_progress_bits.load(Ordering::Acquire));
        if p.is_finite() { p.clamp(0.0, 1.0) } else { 0.0 }
    }

    pub fn transition_duration_sec(&self) -> f64 {
        self.inner.transition_duration_ms.load(Ordering::Acquire) as f64 / 1000.0
    }

    pub fn transition_phase(&self) -> TransitionPhase {
        TransitionPhase::from_u8(self.inner.transition_phase.load(Ordering::Acquire))
    }

    pub fn transition_id(&self) -> u64 {
        self.inner.transition_id.load(Ordering::Acquire)
    }

    pub fn transition_to_deck(&self) -> DeckId {
        match self.inner.transition_to_deck.load(Ordering::Acquire) {
            1 => DeckId::B,
            _ => DeckId::A,
        }
    }

    pub fn record_transition_timing(&self, planned_frame: u64, actual_frame: u64) {
        self.inner
            .last_transition_planned_frame
            .store(planned_frame, Ordering::Release);
        self.inner
            .last_transition_actual_frame
            .store(actual_frame, Ordering::Release);
    }

    pub fn transition_timing_error_ms(&self) -> f64 {
        let planned = self
            .inner
            .last_transition_planned_frame
            .load(Ordering::Acquire);
        let actual = self
            .inner
            .last_transition_actual_frame
            .load(Ordering::Acquire);
        let diff = actual.abs_diff(planned) as f64;
        (diff / self.sample_rate().max(1) as f64) * 1000.0
    }

    pub fn deck_position_sec(&self, deck: DeckId) -> f64 {
        let sr = self.sample_rate().max(1) as f64;
        self.deck(deck).total_frames() as f64 / sr
    }

    pub fn position_sec(&self) -> f64 {
        self.deck_position_sec(self.active_deck())
    }

    pub fn state(&self) -> EngineState {
        self.deck(self.active_deck()).state()
    }

    pub fn set_state(&self, state: EngineState) {
        self.deck(self.active_deck()).set_state(state);
    }

    pub fn generation(&self) -> u64 {
        self.deck(self.active_deck()).generation()
    }

    pub fn underruns(&self) -> u64 {
        self.inner.deck_a.underruns() + self.inner.deck_b.underruns()
    }

    pub fn reset_counters(&self) {
        self.inner.callback_count.store(0, Ordering::Release);
        self.inner.deck_a.reset_underruns();
        self.inner.deck_b.reset_underruns();
    }
}
