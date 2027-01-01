use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{SampleFormat, Stream, StreamConfig};
use flowly_core::transition_planner::{
    TransitionEqPlanMode, TransitionFilterMode, TransitionFxStyle, TransitionLoopMode,
    TransitionVolumeProfile,
};
use ringbuf::traits::{Consumer, Split};
use ringbuf::HeapRb;

use crate::clock::{AudioClock, DeckId, EngineState, TransitionPhase};
use crate::dsp::{
    build_filter_lanes, sample_volume_curve, BiquadType, DualDeckDsp, FxFilterLaneSpec,
    FxVolumeCurve, LegacyFxPreset, ManualSkipStyle, MasterEqSettings, CONTROL_FRAMES,
};
use crate::fx_hook::TransitionFxStage;
use crate::ring::{drain_consumer, pop_interleaved_or_silence, PcmConsumer};
use crate::EngineError;

#[derive(Debug, Clone)]
pub enum MixerCommand {
    SetActiveDeck {
        deck: DeckId,
        generation: u64,
    },
    ScheduleCrossfade {
        from: DeckId,
        to: DeckId,
        start_output_frame: u64,
        duration_frames: u64,
        from_gen: u64,
        to_gen: u64,
        preset: LegacyFxPreset,
        curve: FxVolumeCurve,
    },
    ScheduleRecipeTransition {
        from: DeckId,
        to: DeckId,
        start_output_frame: u64,
        duration_frames: u64,
        from_gen: u64,
        to_gen: u64,
        fx_style: TransitionFxStyle,
        volume_profile: TransitionVolumeProfile,
        eq_mode: TransitionEqPlanMode,
        filter_mode: TransitionFilterMode,
        loop_mode: TransitionLoopMode,
        loop_duration_beats: u32,
        vocal_pocket_db: f64,
        echo_tail_wet: f64,
        reverb_wash_wet: f64,
        from_bpm: Option<f64>,
        target_tempo_ratio: f64,
    },
    SetDeckTempoRatio {
        deck: DeckId,
        ratio: f64,
    },
    ScheduleGapless {
        from: DeckId,
        to: DeckId,
        at_output_frame: u64,
        to_gen: u64,
    },
    TriggerManualSkip {
        from: DeckId,
        to: DeckId,
        style: ManualSkipStyle,
        start_output_frame: u64,
        to_gen: u64,
    },
    SetDeckNormalization {
        deck: DeckId,
        gain_linear: f32,
    },
    SetMasterVolume(f32),
    SetMasterEq(MasterEqSettings),
    CancelTransition,
    CompleteTransition,
    SchedulePrerenderTransition {
        from: DeckId,
        to: DeckId,
        start_output_frame: u64,
        from_gen: u64,
        to_gen: u64,
        pcm_stereo: std::sync::Arc<Vec<f32>>,
    },
}

pub type MixerCmdProducer = ringbuf::HeapProd<MixerCommand>;
pub type MixerCmdConsumer = ringbuf::HeapCons<MixerCommand>;

pub fn create_mixer_command_ring() -> (MixerCmdProducer, MixerCmdConsumer) {
    HeapRb::<MixerCommand>::new(64).split()
}

pub struct OutputStreamHandle {
    _stream: Stream,
    pub sample_rate: u32,
    pub channels: u16,
}

#[derive(Debug, Clone, Copy)]
enum PendingTransition {
    None,
    Gapless {
        from: DeckId,
        to: DeckId,
        at_output_frame: u64,
        to_gen: u64,
    },
    Crossfade {
        from: DeckId,
        to: DeckId,
        start_output_frame: u64,
        duration_frames: u64,
        from_gen: u64,
        to_gen: u64,
        curve: FxVolumeCurve,
        in_lane: FxFilterLaneSpec,
        out_lane: FxFilterLaneSpec,
        started: bool,
    },
    RecipeCrossfade {
        from: DeckId,
        to: DeckId,
        start_output_frame: u64,
        duration_frames: u64,
        from_gen: u64,
        to_gen: u64,
        fx_style: TransitionFxStyle,
        volume_profile: TransitionVolumeProfile,
        eq_mode: TransitionEqPlanMode,
        filter_mode: TransitionFilterMode,
        loop_mode: TransitionLoopMode,
        loop_duration_beats: u32,
        vocal_pocket_db: f64,
        echo_tail_wet: f64,
        reverb_wash_wet: f64,
        from_bpm: Option<f64>,
        target_tempo_ratio: f64,
        started: bool,
    },
    Prerendered {
        from: DeckId,
        to: DeckId,
        start_output_frame: u64,
        from_gen: u64,
        to_gen: u64,
        cursor: usize,
        total_samples: usize,
        started: bool,
    },
    ManualSkip {
        from: DeckId,
        to: DeckId,
        style: ManualSkipStyle,
        start_output_frame: u64,
        duration_frames: u64,
        to_gen: u64,
        started: bool,
    },
}

#[derive(Debug, Clone, Copy)]
struct DeckVarispeedReader {
    hist: [[f32; 2]; 4],
    phase: f64,
    active: bool,
}

impl DeckVarispeedReader {
    fn new() -> Self {
        Self {
            hist: [[0.0; 2]; 4],
            phase: 0.0,
            active: false,
        }
    }

    #[inline]
    fn reset(&mut self) {
        self.hist = [[0.0; 2]; 4];
        self.phase = 0.0;
        self.active = false;
    }

    #[inline]
    fn catmull_rom(y0: f32, y1: f32, y2: f32, y3: f32, t: f32) -> f32 {
        let t2 = t * t;
        let t3 = t2 * t;
        0.5 * ((2.0 * y1)
            + (-y0 + y2) * t
            + (2.0 * y0 - 5.0 * y1 + 4.0 * y2 - y3) * t2
            + (-y0 + 3.0 * y1 - 3.0 * y2 + y3) * t3)
    }

    #[inline]
    fn pop_one_frame(
        consumer: &mut PcmConsumer,
        dc: &crate::clock::DeckClock,
        source_consumed: &mut u64,
        underrun_seen: &mut bool,
    ) -> [f32; 2] {
        let mut tmp = [0.0f32; 2];
        let n = consumer.pop_slice(&mut tmp);
        if n < 2 {
            *underrun_seen = true;
            [0.0, 0.0]
        } else {
            *source_consumed += 1;
            let _ = dc;
            tmp
        }
    }

    fn read_stereo(
        &mut self,
        consumer: &mut PcmConsumer,
        clock: &AudioClock,
        deck: DeckId,
        rates: Option<&[f64]>,
        out_stereo: &mut [f32],
    ) {
        let dc = clock.deck(deck);
        if dc.state() != EngineState::Playing {
            out_stereo.fill(0.0);
            return;
        }
        let frames = out_stereo.len() / 2;
        if frames == 0 {
            return;
        }
        let has_non_unity_rate = rates
            .map(|r| r.iter().take(frames).any(|&x| (x - 1.0).abs() >= 1e-4))
            .unwrap_or(false);
        if !self.active && !has_non_unity_rate {
            let is_eof = dc.is_eof();
            let (read_samples, had_underrun) = pop_interleaved_or_silence(consumer, out_stereo);
            let frames_read = (read_samples / 2) as u64;
            if frames_read > 0 {
                dc.record_source_and_played_frames(frames_read, frames_read);
            }
            if is_eof {
                if had_underrun && dc.state() == EngineState::Playing {
                    dc.set_playback_eof(true);
                }
            } else {
                dc.set_playback_eof(false);
                if had_underrun && dc.state() == EngineState::Playing {
                    dc.record_underrun();
                }
            }
            return;
        }

        let is_eof = dc.is_eof();
        let mut source_consumed = 0u64;
        let mut underrun_seen = false;
        if !self.active {
            self.active = true;
            self.phase = 0.0;
            let f1 = Self::pop_one_frame(consumer, &dc, &mut source_consumed, &mut underrun_seen);
            let f2 = Self::pop_one_frame(consumer, &dc, &mut source_consumed, &mut underrun_seen);
            let f3 = Self::pop_one_frame(consumer, &dc, &mut source_consumed, &mut underrun_seen);
            self.hist = [f1, f1, f2, f3];
        }

        for f in 0..frames {
            let t = self.phase as f32;
            out_stereo[f * 2] = Self::catmull_rom(
                self.hist[0][0],
                self.hist[1][0],
                self.hist[2][0],
                self.hist[3][0],
                t,
            );
            out_stereo[f * 2 + 1] = Self::catmull_rom(
                self.hist[0][1],
                self.hist[1][1],
                self.hist[2][1],
                self.hist[3][1],
                t,
            );

            let req_rate = rates
                .and_then(|r| r.get(f).copied())
                .unwrap_or(1.0)
                .clamp(0.20, 1.50);
            let step = if (req_rate - 1.0).abs() >= 1e-4 {
                req_rate
            } else if self.phase > 0.002 {
                // Settle residual fractional offset smoothly (-0.2% ~= -3.4 cents for <=10ms)
                0.998
            } else {
                self.phase = 0.0;
                1.0
            };

            self.phase += step;
            while self.phase >= 1.0 {
                self.phase -= 1.0;
                self.hist[0] = self.hist[1];
                self.hist[1] = self.hist[2];
                self.hist[2] = self.hist[3];
                self.hist[3] =
                    Self::pop_one_frame(consumer, &dc, &mut source_consumed, &mut underrun_seen);
            }
        }

        dc.record_source_and_played_frames(source_consumed, frames as u64);
        if is_eof {
            if underrun_seen && dc.state() == EngineState::Playing {
                dc.set_playback_eof(true);
            }
        } else {
            dc.set_playback_eof(false);
            if underrun_seen && dc.state() == EngineState::Playing {
                dc.record_underrun();
            }
        }
    }
}

struct DualDeckCallbackState {
    consumer_a: PcmConsumer,
    consumer_b: PcmConsumer,
    cmd_consumer: MixerCmdConsumer,
    clock: AudioClock,
    fx_stage: Box<dyn TransitionFxStage>,
    dsp: DualDeckDsp,
    master_volume: f32,
    last_clear_a: u64,
    last_clear_b: u64,
    transition: PendingTransition,
    prerender_pcm: Option<std::sync::Arc<Vec<f32>>>,
    outgoing_tail_deck: Option<DeckId>,
    varispeed_a: DeckVarispeedReader,
    varispeed_b: DeckVarispeedReader,
    rate_scratch_a: [f64; 4096],
    rate_scratch_b: [f64; 4096],
    scratch_a: [f32; 8192],
    scratch_b: [f32; 8192],
    mix_scratch: [f32; 8192],
}

impl DualDeckCallbackState {
    fn poll_commands(&mut self, sample_rate: u32) {
        while let Some(cmd) = self.cmd_consumer.try_pop() {
            match cmd {
                MixerCommand::SetActiveDeck { deck, generation } => {
                    if self.clock.deck(deck).generation() == generation {
                        self.transition = PendingTransition::None;
                        self.prerender_pcm = None;
                        self.outgoing_tail_deck = None;
                        self.clock.set_crossfade_active(false);
                        self.clock.set_transition_phase(TransitionPhase::Cancelled);
                        self.clock.set_active_deck(deck);
                        self.dsp.reset_deck_dsp(false);
                        self.dsp.reset_deck_dsp(true);
                        self.dsp.lock_deck_normalization(false, false);
                        self.dsp.lock_deck_normalization(true, false);
                        self.varispeed_a.reset();
                        self.varispeed_b.reset();
                        self.clock.deck(DeckId::A).set_tempo_ratio(1.0);
                        self.clock.deck(DeckId::B).set_tempo_ratio(1.0);
                    }
                }
                MixerCommand::ScheduleCrossfade {
                    from,
                    to,
                    start_output_frame,
                    duration_frames,
                    from_gen,
                    to_gen,
                    preset,
                    curve,
                } => {
                    let (in_lane, out_lane) = build_filter_lanes(preset);
                    self.transition = PendingTransition::Crossfade {
                        from,
                        to,
                        start_output_frame,
                        duration_frames: duration_frames.max(1),
                        from_gen,
                        to_gen,
                        curve,
                        in_lane,
                        out_lane,
                        started: false,
                    };
                }
                MixerCommand::ScheduleRecipeTransition {
                    from,
                    to,
                    start_output_frame,
                    duration_frames,
                    from_gen,
                    to_gen,
                    fx_style,
                    volume_profile,
                    eq_mode,
                    filter_mode,
                    loop_mode,
                    loop_duration_beats,
                    vocal_pocket_db,
                    echo_tail_wet,
                    reverb_wash_wet,
                    from_bpm,
                    target_tempo_ratio,
                } => {
                    self.transition = PendingTransition::RecipeCrossfade {
                        from,
                        to,
                        start_output_frame,
                        duration_frames: duration_frames.max(1),
                        from_gen,
                        to_gen,
                        fx_style,
                        volume_profile,
                        eq_mode,
                        filter_mode,
                        loop_mode,
                        loop_duration_beats,
                        vocal_pocket_db,
                        echo_tail_wet,
                        reverb_wash_wet,
                        from_bpm,
                        target_tempo_ratio,
                        started: false,
                    };
                }
                MixerCommand::SetDeckTempoRatio { deck, ratio } => {
                    self.clock.deck(deck).set_tempo_ratio(ratio);
                }
                MixerCommand::ScheduleGapless {
                    from,
                    to,
                    at_output_frame,
                    to_gen,
                } => {
                    self.transition = PendingTransition::Gapless {
                        from,
                        to,
                        at_output_frame,
                        to_gen,
                    };
                }
                MixerCommand::TriggerManualSkip {
                    from,
                    to,
                    style,
                    start_output_frame,
                    to_gen,
                } => {
                    let dur_sec = match style {
                        ManualSkipStyle::VinylBrake => 0.26,
                        ManualSkipStyle::TapeWhoosh => 0.30,
                        ManualSkipStyle::CleanWhip => 0.16,
                        ManualSkipStyle::EchoTail => 0.42,
                        ManualSkipStyle::FilterCut => 0.38,
                    };
                    let duration_frames = ((dur_sec * sample_rate as f64).round() as u64).max(1);
                    self.transition = PendingTransition::ManualSkip {
                        from,
                        to,
                        style,
                        start_output_frame,
                        duration_frames,
                        to_gen,
                        started: false,
                    };
                }
                MixerCommand::SetDeckNormalization { deck, gain_linear } => {
                    self.dsp.set_deck_normalization(deck == DeckId::B, gain_linear);
                }
                MixerCommand::SetMasterVolume(vol) => {
                    self.master_volume = if vol.is_finite() {
                        vol.clamp(0.0, 1.0)
                    } else {
                        1.0
                    };
                }
                MixerCommand::SetMasterEq(settings) => {
                    self.dsp.apply_master_eq(&settings);
                }
                MixerCommand::CancelTransition => {
                    let to = self.clock.transition_to_deck();
                    if to != self.clock.active_deck() {
                        self.clock.deck(to).set_state(EngineState::Stopped);
                        self.clock.deck(to).set_intended_playing(false);
                    }
                    self.transition = PendingTransition::None;
                    self.prerender_pcm = None;
                    self.outgoing_tail_deck = None;
                    self.clock.set_crossfade_active(false);
                    self.clock.set_transition_phase(TransitionPhase::Cancelled);
                    self.dsp.reset_deck_dsp(false);
                    self.dsp.reset_deck_dsp(true);
                    self.dsp.lock_deck_normalization(false, false);
                    self.dsp.lock_deck_normalization(true, false);
                    self.varispeed_a.reset();
                    self.varispeed_b.reset();
                    self.clock.deck(DeckId::A).set_tempo_ratio(1.0);
                    self.clock.deck(DeckId::B).set_tempo_ratio(1.0);
                }
                MixerCommand::CompleteTransition => {
                    let (from, to) = match &self.transition {
                        PendingTransition::Crossfade { from, to, .. }
                        | PendingTransition::Gapless { from, to, .. }
                        | PendingTransition::RecipeCrossfade { from, to, .. }
                        | PendingTransition::Prerendered { from, to, .. }
                        | PendingTransition::ManualSkip { from, to, .. } => (*from, *to),
                        PendingTransition::None => (
                            self.clock.active_deck(),
                            self.clock.transition_to_deck(),
                        ),
                    };
                    self.transition = PendingTransition::None;
                    self.prerender_pcm = None;
                    self.outgoing_tail_deck = None;
                    let from_playing = self.clock.deck(from).state() == EngineState::Playing;
                    let to_dc = self.clock.deck(to);
                    let should_play = from_playing
                        || to_dc.state() == EngineState::Playing
                        || to_dc.is_intended_playing();
                    if from != to {
                        self.clock.deck(from).set_state(EngineState::Stopped);
                    }
                    if should_play {
                        if to_dc.state() != EngineState::Buffering {
                            to_dc.set_state(EngineState::Playing);
                        }
                    } else if to_dc.state() == EngineState::Playing {
                        to_dc.set_state(EngineState::Paused);
                    }
                    self.clock.set_active_deck(to);
                    self.clock.set_crossfade_active(false);
                    self.clock.set_transition_phase(TransitionPhase::Completed);
                    self.dsp.reset_deck_dsp(false);
                    self.dsp.reset_deck_dsp(true);
                    self.dsp.lock_deck_normalization(false, false);
                    self.dsp.lock_deck_normalization(true, false);
                    self.varispeed_a.reset();
                    self.varispeed_b.reset();
                    self.clock.deck(DeckId::A).set_tempo_ratio(1.0);
                    self.clock.deck(DeckId::B).set_tempo_ratio(1.0);
                }
                MixerCommand::SchedulePrerenderTransition {
                    from,
                    to,
                    start_output_frame,
                    from_gen,
                    to_gen,
                    pcm_stereo,
                } => {
                    let total_samples = pcm_stereo.len();
                    self.prerender_pcm = Some(pcm_stereo);
                    self.transition = PendingTransition::Prerendered {
                        from,
                        to,
                        start_output_frame,
                        from_gen,
                        to_gen,
                        cursor: 0,
                        total_samples,
                        started: false,
                    };
                }
            }
        }
    }

    fn drain_if_requested(&mut self) {
        let clear_a = self.clock.deck(DeckId::A).clear_ring_seq();
        if clear_a != self.last_clear_a {
            drain_consumer(&mut self.consumer_a);
            self.dsp.reset_deck_dsp(false);
            self.dsp.reset_norm_played(false);
            self.varispeed_a.reset();
            self.last_clear_a = clear_a;
            self.clock.deck(DeckId::A).ack_ring_clear(clear_a);
        }
        let clear_b = self.clock.deck(DeckId::B).clear_ring_seq();
        if clear_b != self.last_clear_b {
            drain_consumer(&mut self.consumer_b);
            self.dsp.reset_deck_dsp(true);
            self.dsp.reset_norm_played(true);
            self.varispeed_b.reset();
            self.last_clear_b = clear_b;
            self.clock.deck(DeckId::B).ack_ring_clear(clear_b);
        }
    }

    fn read_deck_stereo(&mut self, deck: DeckId, use_b_scratch: bool, len: usize) {
        self.read_deck_stereo_with_rates(deck, use_b_scratch, len, None);
    }

    fn read_deck_stereo_with_rates(
        &mut self,
        deck: DeckId,
        use_b_scratch: bool,
        len: usize,
        rates: Option<&[f64]>,
    ) {
        let out = if use_b_scratch {
            &mut self.scratch_b[..len]
        } else {
            &mut self.scratch_a[..len]
        };
        match deck {
            DeckId::A => {
                self.varispeed_a
                    .read_stereo(&mut self.consumer_a, &self.clock, deck, rates, out);
            }
            DeckId::B => {
                self.varispeed_b
                    .read_stereo(&mut self.consumer_b, &self.clock, deck, rates, out);
            }
        }
        if self.clock.deck(deck).state() == EngineState::Playing {
            self.dsp.apply_deck_norm_slewed(deck == DeckId::B, out);
        }
    }

    #[inline]
    fn process_stereo_batch(&mut self, batch_frames: usize, sample_rate: u32) {
        let samples = batch_frames * 2;
        let block_start_frame = self.clock.output_frames();
        let block_end_frame = block_start_frame + batch_frames as u64;

        // 1. Gapless handoff
        if let PendingTransition::Gapless {
            from,
            to,
            at_output_frame,
            to_gen,
        } = self.transition
        {
            if block_end_frame > at_output_frame {
                if self.clock.deck(to).generation() == to_gen {
                    let split = at_output_frame.saturating_sub(block_start_frame) as usize;
                    if split > 0 {
                        self.read_deck_stereo(from, false, split * 2);
                        self.mix_scratch[..split * 2].copy_from_slice(&self.scratch_a[..split * 2]);
                    }
                    self.clock.deck(from).set_state(EngineState::Stopped);
                    self.clock.deck(to).set_state(EngineState::Playing);
                    self.clock.set_active_deck(to);
                    self.clock
                        .record_transition_timing(at_output_frame, block_start_frame + split as u64);
                    if split < batch_frames {
                        let rem = (batch_frames - split) * 2;
                        self.read_deck_stereo(to, true, rem);
                        self.mix_scratch[split * 2..samples].copy_from_slice(&self.scratch_b[..rem]);
                    }
                    self.transition = PendingTransition::None;
                    self.clock.set_transition_phase(TransitionPhase::Completed);
                    self.dsp.reset_deck_dsp(false);
                    self.dsp.reset_deck_dsp(true);
                    self.finish_master_chain(samples, sample_rate, batch_frames);
                    return;
                } else {
                    self.transition = PendingTransition::None;
                    self.clock.set_transition_phase(TransitionPhase::Cancelled);
                }
            }
        }

        // 2. Manual skip FX handoff
        if let PendingTransition::ManualSkip {
            from,
            to,
            style,
            start_output_frame,
            duration_frames,
            to_gen,
            started,
        } = self.transition
        {
            if self.clock.deck(from).state() == EngineState::Paused {
                self.mix_scratch[..samples].fill(0.0);
                self.finish_master_chain(samples, sample_rate, batch_frames);
                return;
            }
            if block_end_frame > start_output_frame {
                if self.clock.deck(to).generation() != to_gen {
                    self.transition = PendingTransition::None;
                    self.clock.set_crossfade_active(false);
                } else {
                    if !started {
                        self.clock.deck(to).set_state(EngineState::Playing);
                        self.clock.set_crossfade_active(true);
                        self.dsp.trigger_manual_skip_fx(style);
                        self.clock
                            .record_transition_timing(start_output_frame, block_start_frame.max(start_output_frame));
                        self.transition = PendingTransition::ManualSkip {
                            from,
                            to,
                            style,
                            start_output_frame,
                            duration_frames,
                            to_gen,
                            started: true,
                        };
                    }

                    self.read_deck_stereo(from, false, samples);
                    self.read_deck_stereo(to, true, samples);

                    let mut completed = false;
                    let sr_f = sample_rate.max(1) as f64;
                    for f in 0..batch_frames {
                        let gf = block_start_frame + f as u64;
                        let elapsed = gf.saturating_sub(start_output_frame);
                        if elapsed >= duration_frames {
                            completed = true;
                        }
                        let elapsed_sec = elapsed as f64 / sr_f;
                        let (in_g, out_g, _rate, in_ty, in_f, in_q, out_ty, out_f, out_q) =
                            DualDeckDsp::evaluate_manual_skip(style, elapsed_sec);

                        if f % CONTROL_FRAMES == 0 {
                            let (in_filt, out_filt) = if to == DeckId::B {
                                (&mut self.dsp.filter_b, &mut self.dsp.filter_a)
                            } else {
                                (&mut self.dsp.filter_a, &mut self.dsp.filter_b)
                            };
                            in_filt.set_params(in_ty, in_f, in_q, 0.0);
                            out_filt.set_params(out_ty, out_f, out_q, 0.0);
                        }

                        let idx = f * 2;
                        let (fl, fr) = if from == DeckId::A {
                            self.dsp.filter_a.process_sample(self.scratch_a[idx], self.scratch_a[idx + 1])
                        } else {
                            self.dsp.filter_b.process_sample(self.scratch_a[idx], self.scratch_a[idx + 1])
                        };
                        let (tl, tr) = if to == DeckId::B {
                            self.dsp.filter_b.process_sample(self.scratch_b[idx], self.scratch_b[idx + 1])
                        } else {
                            self.dsp.filter_a.process_sample(self.scratch_b[idx], self.scratch_b[idx + 1])
                        };
                        self.mix_scratch[idx] = fl * out_g + tl * in_g;
                        self.mix_scratch[idx + 1] = fr * out_g + tr * in_g;
                    }

                    if !completed {
                        let last_gf = block_start_frame + batch_frames.saturating_sub(1) as u64;
                        let p = if last_gf < start_output_frame || duration_frames == 0 {
                            0.0f32
                        } else {
                            ((last_gf - start_output_frame) as f64 / duration_frames as f64) as f32
                        };
                        self.clock
                            .set_transition_progress(p, duration_frames as f32 / sample_rate.max(1) as f32);
                    }
                    if completed {
                        self.clock.deck(from).set_state(EngineState::Stopped);
                        self.clock.set_active_deck(to);
                        self.clock.set_crossfade_active(false);
                        self.clock.set_transition_phase(TransitionPhase::Completed);
                        self.dsp.reset_deck_dsp(false);
                        self.dsp.reset_deck_dsp(true);
                        self.dsp.lock_deck_normalization(false, false);
                        self.dsp.lock_deck_normalization(true, false);
                        self.transition = PendingTransition::None;
                    }
                    self.finish_master_chain(samples, sample_rate, batch_frames);
                    return;
                }
            }
        }

        // 3. AutoMix TransitionFxPlan crossfade
        if let PendingTransition::Crossfade {
            from,
            to,
            start_output_frame,
            duration_frames,
            from_gen,
            to_gen,
            curve,
            in_lane,
            out_lane,
            started,
        } = self.transition
        {
            if self.clock.deck(from).state() == EngineState::Paused {
                self.mix_scratch[..samples].fill(0.0);
                self.finish_master_chain(samples, sample_rate, batch_frames);
                return;
            }
            if block_end_frame > start_output_frame {
                let valid_gens = self.clock.deck(from).generation() == from_gen
                    && self.clock.deck(to).generation() == to_gen;
                if !valid_gens {
                    self.transition = PendingTransition::None;
                    self.clock.set_crossfade_active(false);
                    self.clock.set_transition_phase(TransitionPhase::Cancelled);
                    self.dsp.reset_deck_dsp(false);
                    self.dsp.reset_deck_dsp(true);
                    self.dsp.lock_deck_normalization(false, false);
                    self.dsp.lock_deck_normalization(true, false);
                    self.varispeed_a.reset();
                    self.varispeed_b.reset();
                    self.clock.deck(DeckId::A).set_tempo_ratio(1.0);
                    self.clock.deck(DeckId::B).set_tempo_ratio(1.0);
                } else {
                    if !started {
                        let actual_start = block_start_frame.max(start_output_frame);
                        self.clock.deck(to).set_state(EngineState::Playing);
                        self.clock.set_crossfade_active(true);
                        self.clock.set_transition_phase(TransitionPhase::Mixing);
                        self.dsp.reset_deck_dsp(false);
                        self.dsp.reset_deck_dsp(true);
                        self.clock
                            .record_transition_timing(start_output_frame, actual_start);
                        self.transition = PendingTransition::Crossfade {
                            from,
                            to,
                            start_output_frame,
                            duration_frames,
                            from_gen,
                            to_gen,
                            curve,
                            in_lane,
                            out_lane,
                            started: true,
                        };
                    }

                    self.read_deck_stereo(from, false, samples);
                    self.read_deck_stereo(to, true, samples);

                    let mut completed = false;
                    for f in 0..batch_frames {
                        let gf = block_start_frame + f as u64;
                        let (out_g, in_g, t_norm) = if gf < start_output_frame {
                            (1.0f32, 0.0f32, 0.0f64)
                        } else {
                            let elapsed = gf - start_output_frame;
                            if elapsed >= duration_frames {
                                completed = true;
                                (0.0f32, 1.0f32, 1.0f64)
                            } else {
                                let t = elapsed as f64 / duration_frames as f64;
                                let (in_v, out_v) = sample_volume_curve(curve, t);
                                (out_v, in_v, t)
                            }
                        };

                        if f % CONTROL_FRAMES == 0 {
                            let in_f = in_lane.evaluate_freq(t_norm);
                            let out_f = out_lane.evaluate_freq(t_norm);
                            let (in_filt, out_filt) = if to == DeckId::B {
                                (&mut self.dsp.filter_b, &mut self.dsp.filter_a)
                            } else {
                                (&mut self.dsp.filter_a, &mut self.dsp.filter_b)
                            };
                            in_filt.set_params(in_lane.filter_type, in_f, in_lane.q, 0.0);
                            out_filt.set_params(out_lane.filter_type, out_f, out_lane.q, 0.0);
                        }

                        let idx = f * 2;
                        let (fl, fr) = if from == DeckId::A {
                            self.dsp.filter_a.process_sample(self.scratch_a[idx], self.scratch_a[idx + 1])
                        } else {
                            self.dsp.filter_b.process_sample(self.scratch_a[idx], self.scratch_a[idx + 1])
                        };
                        let (tl, tr) = if to == DeckId::B {
                            self.dsp.filter_b.process_sample(self.scratch_b[idx], self.scratch_b[idx + 1])
                        } else {
                            self.dsp.filter_a.process_sample(self.scratch_b[idx], self.scratch_b[idx + 1])
                        };

                        self.mix_scratch[idx] = fl * out_g + tl * in_g;
                        self.mix_scratch[idx + 1] = fr * out_g + tr * in_g;
                    }

                    if !completed {
                        let last_gf = block_start_frame + batch_frames.saturating_sub(1) as u64;
                        let p = if last_gf < start_output_frame || duration_frames == 0 {
                            0.0f32
                        } else {
                            ((last_gf - start_output_frame) as f64 / duration_frames as f64) as f32
                        };
                        self.clock
                            .set_transition_progress(p, duration_frames as f32 / sample_rate.max(1) as f32);
                    }
                    if completed {
                        self.clock.deck(from).set_state(EngineState::Stopped);
                        self.clock.set_active_deck(to);
                        self.clock.set_crossfade_active(false);
                        self.clock.set_transition_phase(TransitionPhase::Completed);
                        self.dsp.reset_deck_dsp(false);
                        self.dsp.reset_deck_dsp(true);
                        self.dsp.lock_deck_normalization(false, false);
                        self.dsp.lock_deck_normalization(true, false);
                        self.transition = PendingTransition::None;
                    }
                    self.finish_master_chain(samples, sample_rate, batch_frames);
                    return;
                }
            }
        }

        // 3b. AutoMix 2.0 TransitionRecipe crossfade (independent per-deck FX, BeatLoop, EchoOut, ReverbWash, VocalPocket, VinylBrake)
        if let PendingTransition::RecipeCrossfade {
            from,
            to,
            start_output_frame,
            duration_frames,
            from_gen,
            to_gen,
            fx_style,
            volume_profile,
            eq_mode,
            filter_mode,
            loop_mode,
            loop_duration_beats,
            vocal_pocket_db,
            echo_tail_wet,
            reverb_wash_wet,
            from_bpm,
            target_tempo_ratio,
            started,
        } = self.transition
        {
            if self.clock.deck(from).state() == EngineState::Paused {
                self.mix_scratch[..samples].fill(0.0);
                self.finish_master_chain(samples, sample_rate, batch_frames);
                return;
            }
            if block_end_frame > start_output_frame {
                let valid_gens = self.clock.deck(from).generation() == from_gen
                    && self.clock.deck(to).generation() == to_gen;
                if !valid_gens {
                    self.transition = PendingTransition::None;
                    self.outgoing_tail_deck = None;
                    self.clock.set_crossfade_active(false);
                    self.clock.set_transition_phase(TransitionPhase::Cancelled);
                    self.dsp.reset_deck_dsp(false);
                    self.dsp.reset_deck_dsp(true);
                    self.dsp.lock_deck_normalization(false, false);
                    self.dsp.lock_deck_normalization(true, false);
                    self.varispeed_a.reset();
                    self.varispeed_b.reset();
                    self.clock.deck(DeckId::A).set_tempo_ratio(1.0);
                    self.clock.deck(DeckId::B).set_tempo_ratio(1.0);
                } else {
                    if !started {
                        let actual_start = block_start_frame.max(start_output_frame);
                        self.clock.deck(to).set_state(EngineState::Playing);
                        self.clock.deck(to).set_tempo_ratio(target_tempo_ratio);
                        self.clock.set_crossfade_active(true);
                        self.clock.set_transition_phase(TransitionPhase::Mixing);
                        self.dsp.lock_deck_normalization(false, true);
                        self.dsp.lock_deck_normalization(true, true);
                        self.dsp.reset_deck_dsp(false);
                        self.dsp.reset_deck_dsp(true);
                        let out_is_b = from == DeckId::B;
                        let out_chain = self.dsp.deck_chain_mut(out_is_b);
                        out_chain.echo_delay.configure_tempo(sample_rate, from_bpm);
                        if let Some(loop_frames) = DualDeckDsp::compute_beat_loop_frames(
                            loop_mode,
                            loop_duration_beats,
                            from_bpm,
                            sample_rate,
                        ) {
                            out_chain.beat_loop.arm(loop_frames, sample_rate);
                        }
                        if fx_style == TransitionFxStyle::TapeWhoosh {
                            self.dsp.trigger_recipe_whoosh();
                        }
                        self.clock
                            .record_transition_timing(start_output_frame, actual_start);
                        self.transition = PendingTransition::RecipeCrossfade {
                            from,
                            to,
                            start_output_frame,
                            duration_frames,
                            from_gen,
                            to_gen,
                            fx_style,
                            volume_profile,
                            eq_mode,
                            filter_mode,
                            loop_mode,
                            loop_duration_beats,
                            vocal_pocket_db,
                            echo_tail_wet,
                            reverb_wash_wet,
                            from_bpm,
                            target_tempo_ratio,
                            started: true,
                        };
                    }

                    let use_beatsync = (target_tempo_ratio - 1.0).abs() > 0.004;
                    let use_vinyl_brake = fx_style == TransitionFxStyle::VinylBrake;
                    let mut last_in_ratio = 1.0f64;
                    for f in 0..batch_frames {
                        let gf = block_start_frame + f as u64;
                        let t_norm = if gf < start_output_frame {
                            0.0f64
                        } else {
                            let elapsed = gf - start_output_frame;
                            if elapsed >= duration_frames {
                                1.0f64
                            } else {
                                elapsed as f64 / duration_frames as f64
                            }
                        };
                        let in_ratio = if use_beatsync {
                            if gf < start_output_frame {
                                target_tempo_ratio
                            } else {
                                // Smoothstep TempoRampBack: hold BeatSync for t in [0..0.5], glide cleanly to 1.0 over [0.5..1.0]
                                let u = ((t_norm - 0.50) / 0.50).clamp(0.0, 1.0);
                                let glide = u * u * (3.0 - 2.0 * u);
                                target_tempo_ratio + glide * (1.0 - target_tempo_ratio)
                            }
                        } else {
                            1.0
                        };
                        last_in_ratio = in_ratio;
                        self.rate_scratch_b[f] = in_ratio;
                        self.rate_scratch_a[f] = if use_vinyl_brake && gf >= start_output_frame {
                            let (_, _, _, _, _, _, _, out_rate) =
                                DualDeckDsp::evaluate_recipe_control(
                                    fx_style,
                                    volume_profile,
                                    eq_mode,
                                    filter_mode,
                                    vocal_pocket_db,
                                    t_norm,
                                );
                            out_rate.clamp(0.42, 1.0)
                        } else {
                            1.0
                        };
                    }
                    self.clock.deck(to).set_tempo_ratio(last_in_ratio);

                    let out_rates_opt = if use_vinyl_brake {
                        Some(&self.rate_scratch_a[..batch_frames] as &[f64])
                    } else {
                        None
                    };
                    let in_rates_opt = if use_beatsync {
                        Some(&self.rate_scratch_b[..batch_frames] as &[f64])
                    } else {
                        None
                    };
                    // Split borrow cleanly by copying scratch indices after call
                    match from {
                        DeckId::A => self.varispeed_a.read_stereo(
                            &mut self.consumer_a,
                            &self.clock,
                            DeckId::A,
                            out_rates_opt,
                            &mut self.scratch_a[..samples],
                        ),
                        DeckId::B => self.varispeed_b.read_stereo(
                            &mut self.consumer_b,
                            &self.clock,
                            DeckId::B,
                            out_rates_opt,
                            &mut self.scratch_a[..samples],
                        ),
                    }
                    if self.clock.deck(from).state() == EngineState::Playing {
                        self.dsp
                            .apply_deck_norm_slewed(from == DeckId::B, &mut self.scratch_a[..samples]);
                    }
                    match to {
                        DeckId::A => self.varispeed_a.read_stereo(
                            &mut self.consumer_a,
                            &self.clock,
                            DeckId::A,
                            in_rates_opt,
                            &mut self.scratch_b[..samples],
                        ),
                        DeckId::B => self.varispeed_b.read_stereo(
                            &mut self.consumer_b,
                            &self.clock,
                            DeckId::B,
                            in_rates_opt,
                            &mut self.scratch_b[..samples],
                        ),
                    }
                    if self.clock.deck(to).state() == EngineState::Playing {
                        self.dsp
                            .apply_deck_norm_slewed(to == DeckId::B, &mut self.scratch_b[..samples]);
                    }

                    let out_is_b = from == DeckId::B;
                    self.dsp
                        .deck_chain_mut(out_is_b)
                        .beat_loop
                        .process_in_place(&mut self.scratch_a[..samples]);

                    let t_block_mid = if block_start_frame >= start_output_frame {
                        ((block_start_frame - start_output_frame) as f64 / duration_frames as f64)
                            .clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let echo_wet = if echo_tail_wet > 1e-4 {
                        (echo_tail_wet as f32) * (0.25 + 0.75 * t_block_mid as f32)
                    } else {
                        0.0
                    };
                    let reverb_wet = if reverb_wash_wet > 1e-4 {
                        (reverb_wash_wet as f32) * (t_block_mid as f32)
                    } else {
                        0.0
                    };
                    {
                        let out_chain = self.dsp.deck_chain_mut(out_is_b);
                        out_chain
                            .echo_delay
                            .process_active(&mut self.scratch_a[..samples], echo_wet);
                        out_chain
                            .reverb_wash
                            .process_active(&mut self.scratch_a[..samples], reverb_wet);
                    }

                    let mut completed = false;
                    for f in 0..batch_frames {
                        let gf = block_start_frame + f as u64;
                        let (out_g, in_g, t_norm) = if gf < start_output_frame {
                            (1.0f32, 0.0f32, 0.0f64)
                        } else {
                            let elapsed = gf - start_output_frame;
                            if elapsed >= duration_frames {
                                completed = true;
                                (0.0f32, 1.0f32, 1.0f64)
                            } else {
                                (1.0f32, 0.0f32, elapsed as f64 / duration_frames as f64)
                            }
                        };

                        let (c_out_g, c_in_g, out_bass_db, in_bass_db, pocket_db, flt_ty, flt_hz, _out_rate) =
                            DualDeckDsp::evaluate_recipe_control(
                                fx_style,
                                volume_profile,
                                eq_mode,
                                filter_mode,
                                vocal_pocket_db,
                                t_norm,
                            );
                        let eff_out_g = if gf < start_output_frame { out_g } else { c_out_g };
                        let eff_in_g = if gf < start_output_frame { in_g } else { c_in_g };

                        if f % CONTROL_FRAMES == 0 {
                            let in_is_b = to == DeckId::B;
                            {
                                let out_chain = self.dsp.deck_chain_mut(out_is_b);
                                out_chain
                                    .bass_shelf
                                    .set_params(BiquadType::Lowshelf, 135.0, 0.707, out_bass_db);
                                out_chain
                                    .vocal_pocket
                                    .set_params(BiquadType::Peaking, 1200.0, 1.1, pocket_db);
                                out_chain.fx_filter.set_params(flt_ty, flt_hz, 0.85, 0.0);
                            }
                            {
                                let in_chain = self.dsp.deck_chain_mut(in_is_b);
                                in_chain
                                    .bass_shelf
                                    .set_params(BiquadType::Lowshelf, 135.0, 0.707, in_bass_db);
                                in_chain
                                    .vocal_pocket
                                    .set_params(BiquadType::Peaking, 1200.0, 1.1, 0.0);
                                in_chain.fx_filter.reset_to_allpass();
                            }
                        }

                        let idx = f * 2;
                        let raw_out_l = self.scratch_a[idx];
                        let raw_out_r = self.scratch_a[idx + 1];

                        let (fl, fr) = self.dsp.deck_chain_mut(out_is_b).process_sample(raw_out_l, raw_out_r);
                        let (tl, tr) = self
                            .dsp
                            .deck_chain_mut(to == DeckId::B)
                            .process_sample(self.scratch_b[idx], self.scratch_b[idx + 1]);

                        self.mix_scratch[idx] = fl * eff_out_g + tl * eff_in_g;
                        self.mix_scratch[idx + 1] = fr * eff_out_g + tr * eff_in_g;
                    }

                    if !completed {
                        let last_gf = block_start_frame + batch_frames.saturating_sub(1) as u64;
                        let p = if last_gf < start_output_frame || duration_frames == 0 {
                            0.0f32
                        } else {
                            ((last_gf - start_output_frame) as f64 / duration_frames as f64) as f32
                        };
                        self.clock
                            .set_transition_progress(p, duration_frames as f32 / sample_rate.max(1) as f32);
                    }
                    if completed {
                        self.clock.deck(from).set_state(EngineState::Stopped);
                        self.clock.set_active_deck(to);
                        self.clock.deck(to).set_tempo_ratio(1.0);
                        self.clock.deck(from).set_tempo_ratio(1.0);
                        self.dsp.lock_deck_normalization(false, false);
                        self.dsp.lock_deck_normalization(true, false);
                        self.clock.set_crossfade_active(false);
                        self.clock.set_transition_phase(TransitionPhase::Completed);
                        self.dsp.reset_deck_filters_preserve_tail(false);
                        self.dsp.reset_deck_filters_preserve_tail(true);
                        if echo_tail_wet > 0.01 || reverb_wash_wet > 0.01 {
                            let out_chain = self.dsp.deck_chain_mut(from == DeckId::B);
                            if echo_tail_wet > 0.01 {
                                out_chain
                                    .echo_delay
                                    .start_tail(sample_rate, 1.4, echo_tail_wet as f32);
                            }
                            if reverb_wash_wet > 0.01 {
                                out_chain
                                    .reverb_wash
                                    .start_tail(sample_rate, 1.2, reverb_wash_wet as f32);
                            }
                            self.outgoing_tail_deck = Some(from);
                        } else {
                            self.dsp.reset_deck_dsp(from == DeckId::B);
                        }
                        self.transition = PendingTransition::None;
                    }
                    self.finish_master_chain(samples, sample_rate, batch_frames);
                    return;
                }
            }
        }

        // 3c. Hybrid Pre-render WAV playback + sample-accurate handoff to incoming deck
        if let PendingTransition::Prerendered {
            from,
            to,
            start_output_frame,
            from_gen,
            to_gen,
            mut cursor,
            total_samples,
            mut started,
        } = self.transition
        {
            if self.clock.deck(from).state() == EngineState::Paused {
                self.mix_scratch[..samples].fill(0.0);
                self.finish_master_chain(samples, sample_rate, batch_frames);
                return;
            }
            if block_end_frame > start_output_frame {
                let valid_gens = self.clock.deck(from).generation() == from_gen
                    && self.clock.deck(to).generation() == to_gen;
                if !valid_gens || total_samples < 2 {
                    self.transition = PendingTransition::None;
                    self.prerender_pcm = None;
                    self.outgoing_tail_deck = None;
                    self.clock.set_crossfade_active(false);
                    self.clock.set_transition_phase(TransitionPhase::Cancelled);
                    self.dsp.reset_deck_dsp(false);
                    self.dsp.reset_deck_dsp(true);
                    self.dsp.lock_deck_normalization(false, false);
                    self.dsp.lock_deck_normalization(true, false);
                    self.varispeed_a.reset();
                    self.varispeed_b.reset();
                    self.clock.deck(DeckId::A).set_tempo_ratio(1.0);
                    self.clock.deck(DeckId::B).set_tempo_ratio(1.0);
                } else {
                    if !started {
                        let actual_start = block_start_frame.max(start_output_frame);
                        self.clock.set_crossfade_active(true);
                        self.clock.set_transition_phase(TransitionPhase::Mixing);
                        self.dsp.lock_deck_normalization(false, true);
                        self.dsp.lock_deck_normalization(true, true);
                        self.dsp.reset_deck_dsp(false);
                        self.dsp.reset_deck_dsp(true);
                        self.clock
                            .record_transition_timing(start_output_frame, actual_start);
                        started = true;
                    }

                    let pre_frames = if block_start_frame < start_output_frame {
                        (start_output_frame - block_start_frame) as usize
                    } else {
                        0
                    }
                    .min(batch_frames);
                    let pre_samples = pre_frames * 2;
                    if pre_samples > 0 {
                        self.read_deck_stereo(from, false, pre_samples);
                        self.mix_scratch[..pre_samples].copy_from_slice(&self.scratch_a[..pre_samples]);
                    }

                    let rem_samples = samples.saturating_sub(pre_samples);
                    let avail = total_samples.saturating_sub(cursor);
                    let copy_samples = rem_samples.min(avail);
                    if copy_samples > 0 {
                        if let Some(ref pre_pcm) = self.prerender_pcm {
                            self.mix_scratch[pre_samples..pre_samples + copy_samples]
                                .copy_from_slice(&pre_pcm[cursor..cursor + copy_samples]);
                        }
                        self.clock
                            .deck(to)
                            .record_frames_consumed((copy_samples / 2) as u64);
                        cursor += copy_samples;
                    }

                    let tail_samples = rem_samples.saturating_sub(copy_samples);
                    if cursor >= total_samples {
                        self.clock.deck(from).set_state(EngineState::Stopped);
                        self.clock.deck(to).set_state(EngineState::Playing);
                        self.clock.set_active_deck(to);
                        self.clock.set_crossfade_active(false);
                        self.clock.set_transition_phase(TransitionPhase::Completed);
                        self.dsp.reset_deck_dsp(false);
                        self.dsp.reset_deck_dsp(true);
                        self.dsp.lock_deck_normalization(false, false);
                        self.dsp.lock_deck_normalization(true, false);
                        self.transition = PendingTransition::None;
                        self.prerender_pcm = None;
                        if tail_samples > 0 {
                            self.read_deck_stereo(to, true, tail_samples);
                            let off = pre_samples + copy_samples;
                            self.mix_scratch[off..off + tail_samples]
                                .copy_from_slice(&self.scratch_b[..tail_samples]);
                        }
                    } else {
                        let p = if total_samples == 0 {
                            0.0f32
                        } else {
                            (cursor as f64 / total_samples as f64) as f32
                        };
                        self.clock.set_transition_progress(
                            p,
                            (total_samples / 2) as f32 / sample_rate.max(1) as f32,
                        );
                        self.transition = PendingTransition::Prerendered {
                            from,
                            to,
                            start_output_frame,
                            from_gen,
                            to_gen,
                            cursor,
                            total_samples,
                            started,
                        };
                    }
                    self.finish_master_chain(samples, sample_rate, batch_frames);
                    return;
                }
            }
        }

        // 4. Steady-state single active deck playback (Unity Bypass when filters/EQ inactive).
        let active = self.clock.active_deck();
        self.read_deck_stereo(active, false, samples);
        let active_filt = match active {
            DeckId::A => &mut self.dsp.filter_a,
            DeckId::B => &mut self.dsp.filter_b,
        };
        active_filt.process_interleaved(&mut self.scratch_a[..samples]);
        self.mix_scratch[..samples].copy_from_slice(&self.scratch_a[..samples]);
        if let Some(tail_deck) = self.outgoing_tail_deck {
            let tail_chain = self.dsp.deck_chain_mut(tail_deck == DeckId::B);
            tail_chain
                .echo_delay
                .process_tail_add(&mut self.mix_scratch[..samples]);
            tail_chain
                .reverb_wash
                .process_tail_add(&mut self.mix_scratch[..samples]);
            if !tail_chain.echo_delay.is_tail_active() && !tail_chain.reverb_wash.is_tail_active() {
                self.outgoing_tail_deck = None;
            }
        }
        self.finish_master_chain(samples, sample_rate, batch_frames);
    }

    #[inline]
    fn finish_master_chain(&mut self, samples: usize, sample_rate: u32, batch_frames: usize) {
        if (self.master_volume - 1.0).abs() > 1e-5 {
            for s in &mut self.mix_scratch[..samples] {
                *s *= self.master_volume;
            }
        }
        self.dsp.process_master_bus(&mut self.mix_scratch[..samples]);
        let pos = self.clock.position_sec();
        self.fx_stage
            .process_interleaved(&mut self.mix_scratch[..samples], sample_rate, 2, pos);
        if self.clock.deck(self.clock.active_deck()).state() == EngineState::Playing {
            self.clock.advance_output_frames(batch_frames as u64);
        }
    }

    fn process_output_f32(&mut self, output: &mut [f32], device_channels: u16, sample_rate: u32) {
        self.clock.record_callback();
        self.poll_commands(sample_rate);
        self.drain_if_requested();

        let ch = device_channels.max(1) as usize;
        let total_frames = output.len() / ch;
        let max_batch_frames = self.mix_scratch.len() / 2;
        let mut frame_offset = 0;

        while frame_offset < total_frames {
            let batch_frames = (total_frames - frame_offset).min(max_batch_frames);
            self.process_stereo_batch(batch_frames, sample_rate);

            if ch == 2 {
                let src = &self.mix_scratch[..batch_frames * 2];
                let dst = &mut output[frame_offset * 2..(frame_offset + batch_frames) * 2];
                dst.copy_from_slice(src);
            } else {
                for f in 0..batch_frames {
                    let l = self.mix_scratch[f * 2];
                    let r = self.mix_scratch[f * 2 + 1];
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
            }
            frame_offset += batch_frames;
        }
    }
}

/// Open a CPAL output stream for the Dual-Deck mixer + Legacy DSP.
/// The realtime callback is strictly allocation-free, lock-free, I/O-free, and IPC-free.
pub fn open_dual_deck_stream(
    device: &cpal::Device,
    consumer_a: PcmConsumer,
    consumer_b: PcmConsumer,
    cmd_consumer: MixerCmdConsumer,
    clock: AudioClock,
    fx_stage: Box<dyn TransitionFxStage>,
    device_lost_flag: Arc<AtomicBool>,
) -> Result<OutputStreamHandle, EngineError> {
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

    let last_clear_a = clock.deck(DeckId::A).clear_ring_seq();
    let last_clear_b = clock.deck(DeckId::B).clear_ring_seq();
    let mut state = DualDeckCallbackState {
        consumer_a,
        consumer_b,
        cmd_consumer,
        clock,
        fx_stage,
        dsp: DualDeckDsp::new(sample_rate),
        master_volume: 1.0,
        last_clear_a,
        last_clear_b,
        transition: PendingTransition::None,
        prerender_pcm: None,
        outgoing_tail_deck: None,
        varispeed_a: DeckVarispeedReader::new(),
        varispeed_b: DeckVarispeedReader::new(),
        rate_scratch_a: [1.0f64; 4096],
        rate_scratch_b: [1.0f64; 4096],
        scratch_a: [0.0f32; 8192],
        scratch_b: [0.0f32; 8192],
        mix_scratch: [0.0f32; 8192],
    };

    let err_fn = move |_err| {
        device_lost_flag.store(true, Ordering::Release);
    };

    let stream = match sample_format {
        SampleFormat::F32 => device.build_output_stream(
            &config,
            move |output: &mut [f32], _| {
                state.process_output_f32(output, device_channels, sample_rate);
            },
            err_fn,
            None,
        ),
        SampleFormat::I16 => device.build_output_stream(
            &config,
            move |output: &mut [i16], _| {
                let mut f32_tmp = [0.0f32; 8192];
                let mut offset = 0;
                let ch = device_channels.max(1) as usize;
                let max_chunk = (f32_tmp.len() / ch).max(1) * ch;
                while offset < output.len() {
                    let chunk = (output.len() - offset).min(max_chunk);
                    state.process_output_f32(&mut f32_tmp[..chunk], device_channels, sample_rate);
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

/// Deterministic offline harness for testing `DualDeckCallbackState` without an audio device.
pub struct OfflineMixerHarness {
    state: DualDeckCallbackState,
    sample_rate: u32,
}

impl OfflineMixerHarness {
    pub fn new(
        sample_rate: u32,
        consumer_a: PcmConsumer,
        consumer_b: PcmConsumer,
        cmd_consumer: MixerCmdConsumer,
        clock: AudioClock,
    ) -> Self {
        use crate::fx_hook::NoopTransitionFxStage;
        let last_clear_a = clock.deck(DeckId::A).clear_ring_seq();
        let last_clear_b = clock.deck(DeckId::B).clear_ring_seq();
        clock.set_sample_rate(sample_rate);
        Self {
            state: DualDeckCallbackState {
                consumer_a,
                consumer_b,
                cmd_consumer,
                clock,
                fx_stage: Box::new(NoopTransitionFxStage),
                dsp: DualDeckDsp::new(sample_rate),
                master_volume: 1.0,
                last_clear_a,
                last_clear_b,
                transition: PendingTransition::None,
                prerender_pcm: None,
                outgoing_tail_deck: None,
                varispeed_a: DeckVarispeedReader::new(),
                varispeed_b: DeckVarispeedReader::new(),
                rate_scratch_a: [1.0f64; 4096],
                rate_scratch_b: [1.0f64; 4096],
                scratch_a: [0.0f32; 8192],
                scratch_b: [0.0f32; 8192],
                mix_scratch: [0.0f32; 8192],
            },
            sample_rate,
        }
    }

    pub fn render_stereo_frames(&mut self, frames: usize, out_stereo: &mut Vec<f32>) {
        out_stereo.resize(frames * 2, 0.0);
        self.state
            .process_output_f32(out_stereo, 2, self.sample_rate);
    }

    pub fn is_outgoing_tail_active(&self) -> bool {
        self.state.outgoing_tail_deck.is_some()
    }
}
