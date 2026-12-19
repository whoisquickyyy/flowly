use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{SampleFormat, Stream, StreamConfig};
use ringbuf::traits::{Consumer, Split};
use ringbuf::HeapRb;

use crate::clock::{AudioClock, DeckId, EngineState};
use crate::dsp::{
    build_filter_lanes, sample_volume_curve, DualDeckDsp, FxFilterLaneSpec, FxVolumeCurve,
    LegacyFxPreset, ManualSkipStyle, MasterEqSettings, CONTROL_FRAMES,
};
use crate::fx_hook::TransitionFxStage;
use crate::ring::{drain_consumer, pop_interleaved_or_silence, PcmConsumer};
use crate::EngineError;

#[derive(Debug, Clone, Copy)]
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
    scratch_a: [f32; 8192],
    scratch_b: [f32; 8192],
    mix_scratch: [f32; 8192],
}

#[inline]
fn read_deck_into(
    consumer: &mut PcmConsumer,
    clock: &AudioClock,
    deck: DeckId,
    out_stereo: &mut [f32],
) {
    let dc = clock.deck(deck);
    if dc.state() != EngineState::Playing {
        out_stereo.fill(0.0);
        return;
    }
    let is_eof = dc.is_eof();
    let (read_samples, had_underrun) = pop_interleaved_or_silence(consumer, out_stereo);
    let frames_read = (read_samples / 2) as u64;
    if frames_read > 0 {
        dc.record_frames_consumed(frames_read);
    }
    if had_underrun && !is_eof && dc.state() == EngineState::Playing {
        dc.record_underrun();
    }
}

impl DualDeckCallbackState {
    fn poll_commands(&mut self, sample_rate: u32) {
        while let Some(cmd) = self.cmd_consumer.try_pop() {
            match cmd {
                MixerCommand::SetActiveDeck { deck, generation } => {
                    if self.clock.deck(deck).generation() == generation {
                        self.transition = PendingTransition::None;
                        self.clock.set_crossfade_active(false);
                        self.clock.set_active_deck(deck);
                        self.dsp.reset_deck_dsp(false);
                        self.dsp.reset_deck_dsp(true);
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
                    let g = if gain_linear.is_finite() {
                        gain_linear.clamp(0.1, 4.0)
                    } else {
                        1.0
                    };
                    match deck {
                        DeckId::A => self.dsp.norm_gain_a = g,
                        DeckId::B => self.dsp.norm_gain_b = g,
                    }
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
                    self.transition = PendingTransition::None;
                    self.clock.set_crossfade_active(false);
                    self.dsp.reset_deck_dsp(false);
                    self.dsp.reset_deck_dsp(true);
                }
            }
        }
    }

    fn drain_if_requested(&mut self) {
        let clear_a = self.clock.deck(DeckId::A).clear_ring_seq();
        if clear_a != self.last_clear_a {
            drain_consumer(&mut self.consumer_a);
            self.dsp.reset_deck_dsp(false);
            self.last_clear_a = clear_a;
            self.clock.deck(DeckId::A).ack_ring_clear(clear_a);
        }
        let clear_b = self.clock.deck(DeckId::B).clear_ring_seq();
        if clear_b != self.last_clear_b {
            drain_consumer(&mut self.consumer_b);
            self.dsp.reset_deck_dsp(true);
            self.last_clear_b = clear_b;
            self.clock.deck(DeckId::B).ack_ring_clear(clear_b);
        }
    }

    fn read_deck_stereo(&mut self, deck: DeckId, use_b_scratch: bool, len: usize) {
        let out = if use_b_scratch {
            &mut self.scratch_b[..len]
        } else {
            &mut self.scratch_a[..len]
        };
        let consumer = match deck {
            DeckId::A => &mut self.consumer_a,
            DeckId::B => &mut self.consumer_b,
        };
        read_deck_into(consumer, &self.clock, deck, out);
        let norm = match deck {
            DeckId::A => self.dsp.norm_gain_a,
            DeckId::B => self.dsp.norm_gain_b,
        };
        if (norm - 1.0).abs() > 1e-5 {
            for s in out.iter_mut() {
                *s *= norm;
            }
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
                    self.dsp.reset_deck_dsp(false);
                    self.dsp.reset_deck_dsp(true);
                    self.finish_master_chain(samples, sample_rate, batch_frames);
                    return;
                } else {
                    self.transition = PendingTransition::None;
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

                    if completed {
                        self.clock.deck(from).set_state(EngineState::Stopped);
                        self.clock.set_active_deck(to);
                        self.clock.set_crossfade_active(false);
                        self.dsp.reset_deck_dsp(false);
                        self.dsp.reset_deck_dsp(true);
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
            if block_end_frame > start_output_frame {
                let valid_gens = self.clock.deck(from).generation() == from_gen
                    && self.clock.deck(to).generation() == to_gen;
                if !valid_gens {
                    self.transition = PendingTransition::None;
                    self.clock.set_crossfade_active(false);
                    self.dsp.reset_deck_dsp(false);
                    self.dsp.reset_deck_dsp(true);
                } else {
                    if !started {
                        let actual_start = block_start_frame.max(start_output_frame);
                        self.clock.deck(to).set_state(EngineState::Playing);
                        self.clock.set_crossfade_active(true);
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

                    if completed {
                        self.clock.deck(from).set_state(EngineState::Stopped);
                        self.clock.set_active_deck(to);
                        self.clock.set_crossfade_active(false);
                        self.dsp.reset_deck_dsp(false);
                        self.dsp.reset_deck_dsp(true);
                        self.transition = PendingTransition::None;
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
        self.clock.advance_output_frames(batch_frames as u64);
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
