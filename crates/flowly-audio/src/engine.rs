use std::path::{Path, PathBuf};

use flowly_core::transition_planner::TransitionRecipe;
use ringbuf::traits::Producer;

use crate::clock::{AudioClock, DeckId, EngineState, TransitionPhase};
use crate::decoder::{spawn_source_decoder, DecoderHandle, TrackMediaInfo};
use crate::dsp::{FxVolumeCurve, LegacyFxPreset, ManualSkipStyle, MasterEqSettings};
use crate::fx_hook::{NoopTransitionFxStage, TransitionFxStage};
use crate::output::{
    create_mixer_command_ring, open_dual_deck_stream, MixerCmdProducer, MixerCommand,
    OutputStreamHandle,
};
use crate::ring::{create_pcm_ring, PcmProducer};
use crate::source::AudioSourceKind;
use crate::supervisor::{list_output_devices, AudioDeviceInfo, DeviceSupervisor};
use crate::EngineError;

/// Default bounded ring capacity per deck: 4 seconds of stereo audio @ 48 kHz (~1.5 MB).
pub const DEFAULT_RING_CAPACITY_FRAMES: usize = 48_000 * 4;

#[derive(Debug, Clone)]
pub struct DeckSnapshot {
    pub deck: DeckId,
    pub state: EngineState,
    pub position_sec: f64,
    pub duration_sec: f64,
    pub generation: u64,
    pub underrun_count: u64,
    pub eof: bool,
}

#[derive(Debug, Clone)]
pub struct PlaybackSnapshot {
    pub active_deck: DeckId,
    pub state: EngineState,
    pub position_sec: f64,
    pub duration_sec: f64,
    pub sample_rate: u32,
    pub output_frames: u64,
    pub underrun_count: u64,
    pub callback_count: u64,
    pub generation: u64,
    pub seek_seq: u64,
    pub crossfade_active: bool,
    pub transition_id: u64,
    pub transition_phase: TransitionPhase,
    pub transition_progress: f32,
    pub transition_duration_sec: f64,
    pub transition_timing_error_ms: f64,
    pub reconnect_count: u64,
    pub buffer_fill_ratio: f32,
    pub device_lost: bool,
    pub device_name: Option<String>,
    pub eof: bool,
    pub deck_a: DeckSnapshot,
    pub deck_b: DeckSnapshot,
}

enum ReopenSource {
    LocalFile(PathBuf),
    Custom {
        extension_hint: Option<String>,
        prototype: Box<dyn crate::source::StreamingMediaSource>,
    },
}

impl ReopenSource {
    fn to_audio_source(&self) -> Option<AudioSourceKind> {
        match self {
            Self::LocalFile(p) => Some(AudioSourceKind::LocalFile(p.clone())),
            Self::Custom {
                extension_hint,
                prototype,
            } => prototype.reopen_source().map(|source| AudioSourceKind::Custom {
                extension_hint: extension_hint.clone(),
                source,
            }),
        }
    }
}

struct DeckSlot {
    decoder: Option<DecoderHandle>,
    media_info: Option<TrackMediaInfo>,
    ring_producer: Option<PcmProducer>,
    reopen_source: Option<ReopenSource>,
}

impl DeckSlot {
    fn new() -> Self {
        Self {
            decoder: None,
            media_info: None,
            ring_producer: None,
            reopen_source: None,
        }
    }
}

pub struct NativeAudioEngine {
    clock: AudioClock,
    supervisor: DeviceSupervisor,
    output: Option<OutputStreamHandle>,
    cmd_producer: Option<MixerCmdProducer>,
    deck_a: DeckSlot,
    deck_b: DeckSlot,
    ring_capacity_frames: usize,
    master_volume_lin: f32,
    norm_gain_a: f32,
    norm_gain_b: f32,
    master_eq: Option<MasterEqSettings>,
    // Keep control-thread strong refs so RT callback never frees large Vec allocations
    recent_prerender_handles: std::collections::VecDeque<std::sync::Arc<Vec<f32>>>,
}

impl NativeAudioEngine {
    pub fn new() -> Self {
        Self {
            clock: AudioClock::new(48_000),
            supervisor: DeviceSupervisor::new(),
            output: None,
            cmd_producer: None,
            deck_a: DeckSlot::new(),
            deck_b: DeckSlot::new(),
            ring_capacity_frames: DEFAULT_RING_CAPACITY_FRAMES,
            master_volume_lin: 1.0,
            norm_gain_a: 1.0,
            norm_gain_b: 1.0,
            master_eq: None,
            recent_prerender_handles: std::collections::VecDeque::with_capacity(4),
        }
    }

    fn slot_mut(&mut self, deck: DeckId) -> &mut DeckSlot {
        match deck {
            DeckId::A => &mut self.deck_a,
            DeckId::B => &mut self.deck_b,
        }
    }

    fn slot(&self, deck: DeckId) -> &DeckSlot {
        match deck {
            DeckId::A => &self.deck_a,
            DeckId::B => &self.deck_b,
        }
    }

    pub fn list_devices(&self) -> Result<Vec<AudioDeviceInfo>, EngineError> {
        list_output_devices()
    }

    pub fn clock(&self) -> &AudioClock {
        &self.clock
    }

    fn ensure_output_open(&mut self) -> Result<u32, EngineError> {
        if let Some(out) = &self.output {
            return Ok(out.sample_rate);
        }
        self.open_or_reopen_output(Box::new(NoopTransitionFxStage))
    }

    fn open_or_reopen_output(
        &mut self,
        fx_stage: Box<dyn TransitionFxStage>,
    ) -> Result<u32, EngineError> {
        let (device, sample_rate) = self.supervisor.resolve_device()?;
        self.open_or_reopen_output_with_device(device, sample_rate, fx_stage)
    }

    fn open_or_reopen_output_with_device(
        &mut self,
        device: cpal::Device,
        sample_rate: u32,
        fx_stage: Box<dyn TransitionFxStage>,
    ) -> Result<u32, EngineError> {
        let (prod_a, cons_a) = create_pcm_ring(self.ring_capacity_frames, 2);
        let (prod_b, cons_b) = create_pcm_ring(self.ring_capacity_frames, 2);
        let (cmd_prod, cmd_cons) = create_mixer_command_ring();

        if self.clock.is_crossfade_active()
            || matches!(
                self.clock.transition_phase(),
                TransitionPhase::Scheduled | TransitionPhase::Mixing
            )
        {
            self.clock.set_crossfade_active(false);
            self.clock.set_transition_phase(TransitionPhase::Cancelled);
        }

        self.output.take();
        let stream = open_dual_deck_stream(
            &device,
            cons_a,
            cons_b,
            cmd_cons,
            self.clock.clone(),
            fx_stage,
            self.supervisor.device_lost_flag(),
        )?;

        self.supervisor.mark_device_recovered(stream.sample_rate);
        self.deck_a.ring_producer = Some(prod_a);
        self.deck_b.ring_producer = Some(prod_b);
        self.cmd_producer = Some(cmd_prod);
        self.output = Some(stream);
        self.send_cmd(MixerCommand::SetMasterVolume(self.master_volume_lin));
        self.send_cmd(MixerCommand::SetDeckNormalization {
            deck: DeckId::A,
            gain_linear: self.norm_gain_a,
        });
        self.send_cmd(MixerCommand::SetDeckNormalization {
            deck: DeckId::B,
            gain_linear: self.norm_gain_b,
        });
        if let Some(eq) = self.master_eq {
            self.send_cmd(MixerCommand::SetMasterEq(eq));
        }
        Ok(sample_rate)
    }

    /// Load (or preload) a file into a specific deck (`DeckId::A` or `DeckId::B`).
    /// When `start_playing` is false, the deck pre-buffers and transitions to `EngineState::Ready`.
    pub fn load_deck_file(
        &mut self,
        deck: DeckId,
        path: &Path,
        start_playing: bool,
    ) -> Result<TrackMediaInfo, EngineError> {
        self.load_deck_source(
            deck,
            AudioSourceKind::LocalFile(path.to_path_buf()),
            Some(path.to_path_buf()),
            start_playing,
        )
    }

    pub fn load_deck_source(
        &mut self,
        deck: DeckId,
        source: AudioSourceKind,
        local_path: Option<PathBuf>,
        start_playing: bool,
    ) -> Result<TrackMediaInfo, EngineError> {
        let device_rate = self.ensure_output_open()?;
        self.stop_deck(deck);

        // Wait briefly for the realtime callback to drain stale PCM before spawning.
        let dc_pre = self.clock.deck(deck);
        let clear_seq = dc_pre.clear_ring_seq();
        let ack_start = std::time::Instant::now();
        while dc_pre.clear_ack_seq() < clear_seq && ack_start.elapsed().as_millis() < 35 {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }

        // Recreate ring pair only if producer could not be reclaimed.
        if self.slot(deck).ring_producer.is_none() {
            self.reopen_output_preserving_other(deck)?;
        }
        let producer = self
            .slot_mut(deck)
            .ring_producer
            .take()
            .ok_or_else(|| EngineError::Output("Missing ring producer".to_string()))?;

        let dc = self.clock.deck(deck);
        dc.reset_position(0);
        dc.reset_underruns();
        dc.set_intended_playing(start_playing);
        let gen = dc.bump_generation();
        self.clock.bump_seek_seq();

        let reopen_source = match &source {
            AudioSourceKind::LocalFile(p) => Some(ReopenSource::LocalFile(p.clone())),
            AudioSourceKind::Custom {
                extension_hint,
                source: s,
            } => s
                .reopen_source()
                .map(|prototype| ReopenSource::Custom {
                    extension_hint: extension_hint.clone(),
                    prototype,
                })
                .or_else(|| local_path.clone().map(ReopenSource::LocalFile)),
        };

        let (info, decoder) = spawn_source_decoder(
            deck,
            source,
            device_rate,
            producer,
            self.clock.clone(),
            start_playing,
        )?;

        {
            let slot = self.slot_mut(deck);
            slot.decoder = Some(decoder);
            slot.media_info = Some(info.clone());
            slot.reopen_source = reopen_source;
        }

        if start_playing {
            self.clock.set_active_deck(deck);
            self.send_cmd(MixerCommand::SetActiveDeck {
                deck,
                generation: gen,
            });
            self.wait_until_deck_not_buffering(deck, 300);
        } else {
            self.wait_until_deck_not_buffering(deck, 300);
        }

        Ok(info)
    }

    fn reopen_output_preserving_other(&mut self, _reloading_deck: DeckId) -> Result<(), EngineError> {
        let (device, sample_rate) = self.supervisor.resolve_device()?;

        let pos_a = self.clock.deck_position_sec(DeckId::A);
        let state_a = self.clock.deck(DeckId::A).state();
        let intended_a = self.clock.deck(DeckId::A).is_intended_playing();

        let pos_b = self.clock.deck_position_sec(DeckId::B);
        let state_b = self.clock.deck(DeckId::B).state();
        let intended_b = self.clock.deck(DeckId::B).is_intended_playing();

        if let Some(mut d) = self.deck_a.decoder.take() {
            d.stop();
        }
        if let Some(mut d) = self.deck_b.decoder.take() {
            d.stop();
        }

        let rate = self.open_or_reopen_output_with_device(
            device,
            sample_rate,
            Box::new(NoopTransitionFxStage),
        )?;

        for (deck, pos, st, intended) in [
            (DeckId::A, pos_a, state_a, intended_a),
            (DeckId::B, pos_b, state_b, intended_b),
        ] {
            if matches!(
                st,
                EngineState::Playing | EngineState::Paused | EngineState::Ready | EngineState::Buffering
            ) {
                if let Some(src) = self
                    .slot(deck)
                    .reopen_source
                    .as_ref()
                    .and_then(|r| r.to_audio_source())
                {
                    if let Some(prod) = self.slot_mut(deck).ring_producer.take() {
                        let want_play = st == EngineState::Playing
                            || (st == EngineState::Buffering && intended);
                        self.clock.deck(deck).set_intended_playing(want_play);
                        if let Ok((info, dec)) = spawn_source_decoder(
                            deck,
                            src,
                            rate,
                            prod,
                            self.clock.clone(),
                            want_play,
                        ) {
                            if pos > 0.05 {
                                let target_frames =
                                    (pos * rate.max(1) as f64).round() as u64;
                                self.clock.deck(deck).reset_position(target_frames);
                                dec.request_seek(pos, want_play);
                            }
                            self.slot_mut(deck).decoder = Some(dec);
                            self.slot_mut(deck).media_info = Some(info);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn wait_until_deck_not_buffering(&self, deck: DeckId, timeout_ms: u64) {
        let start = std::time::Instant::now();
        while self.clock.deck(deck).state() == EngineState::Buffering
            && start.elapsed().as_millis() < timeout_ms as u128
        {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    fn send_cmd(&mut self, cmd: MixerCommand) {
        if let Some(prod) = self.cmd_producer.as_mut() {
            let _ = prod.try_push(cmd);
        }
    }

    pub fn wait_deck_ready(&self, deck: DeckId, timeout_ms: u64) -> bool {
        self.wait_until_deck_not_buffering(deck, timeout_ms);
        self.is_deck_ready(deck)
    }

    pub fn is_deck_ready(&self, deck: DeckId) -> bool {
        matches!(
            self.clock.deck(deck).state(),
            EngineState::Ready | EngineState::Playing | EngineState::Paused
        )
    }

    /// Convenience single-deck API (plays on `DeckId::A`).
    pub fn play_file(&mut self, path: &Path) -> Result<TrackMediaInfo, EngineError> {
        self.clock.reset_counters();
        self.load_deck_file(DeckId::A, path, true)
    }

    pub fn pause(&self) {
        let active = self.clock.active_deck();
        self.pause_deck(active);
        if self.clock.is_crossfade_active()
            || matches!(
                self.clock.transition_phase(),
                TransitionPhase::Scheduled | TransitionPhase::Mixing
            )
        {
            let to = self.clock.transition_to_deck();
            if to != active {
                self.pause_deck(to);
            }
        }
    }

    pub fn pause_deck(&self, deck: DeckId) {
        let dc = self.clock.deck(deck);
        dc.set_intended_playing(false);
        if dc.state() == EngineState::Playing {
            dc.set_state(EngineState::Paused);
        }
    }

    pub fn resume(&self) {
        let active = self.clock.active_deck();
        self.resume_deck(active);
        if self.clock.is_crossfade_active()
            || self.clock.transition_phase() == TransitionPhase::Mixing
        {
            let to = self.clock.transition_to_deck();
            if to != active && self.clock.deck(to).state() == EngineState::Paused {
                self.resume_deck(to);
            }
        }
    }

    pub fn resume_deck(&self, deck: DeckId) {
        let dc = self.clock.deck(deck);
        dc.set_intended_playing(true);
        if matches!(dc.state(), EngineState::Paused | EngineState::Ready) {
            dc.set_state(EngineState::Playing);
        }
    }

    pub fn seek(&mut self, position_sec: f64) -> Result<(), EngineError> {
        self.seek_deck(self.clock.active_deck(), position_sec)
    }

    pub fn seek_deck(&mut self, deck: DeckId, position_sec: f64) -> Result<(), EngineError> {
        let dc = self.clock.deck(deck);
        let cur_state = dc.state();
        let was_playing = cur_state == EngineState::Playing
            || (cur_state == EngineState::Buffering && dc.is_intended_playing());
        let duration = self
            .slot(deck)
            .media_info
            .as_ref()
            .map(|m| m.duration_sec)
            .unwrap_or(0.0);
        let Some(decoder) = self.slot(deck).decoder.as_ref() else {
            return Err(EngineError::NotPlaying);
        };
        let clamped = if duration > 0.0 {
            position_sec.clamp(0.0, duration)
        } else {
            position_sec.max(0.0)
        };
        let target_frames = (clamped * self.clock.sample_rate().max(1) as f64).round() as u64;
        let dc = self.clock.deck(deck);
        dc.set_intended_playing(was_playing);
        dc.set_state(EngineState::Buffering);
        dc.reset_position(target_frames);
        dc.bump_seek_seq();
        self.clock.bump_seek_seq();
        decoder.request_seek(clamped, was_playing);
        self.wait_until_deck_not_buffering(deck, 450);
        Ok(())
    }

    /// Schedule a sample-accurate equal-power crossfade from `from` deck to `to` deck.
    /// Returns the planned `start_output_frame`.
    pub fn schedule_crossfade(
        &mut self,
        from: DeckId,
        to: DeckId,
        delay_sec: f64,
        duration_sec: f64,
    ) -> Result<u64, EngineError> {
        self.schedule_fx_transition(
            from,
            to,
            delay_sec,
            duration_sec,
            LegacyFxPreset::Fade,
            FxVolumeCurve::EqualPower,
        )
    }

    /// Schedule a sample-accurate Legacy FX transition (`Muffle`, `Rise`, `BassSwap`, `BassCut`, `Fade`).
    pub fn schedule_fx_transition(
        &mut self,
        from: DeckId,
        to: DeckId,
        delay_sec: f64,
        duration_sec: f64,
        preset: LegacyFxPreset,
        curve: FxVolumeCurve,
    ) -> Result<u64, EngineError> {
        if !self.is_deck_ready(to) {
            return Err(EngineError::NotPlaying);
        }
        let sr = self.clock.sample_rate().max(1) as f64;
        let delay_frames = (delay_sec.max(0.0) * sr).round() as u64;
        let duration_frames = ((duration_sec.max(0.05)) * sr).round() as u64;
        let start_output_frame = self.clock.output_frames() + delay_frames;
        let from_gen = self.clock.deck(from).generation();
        let to_gen = self.clock.deck(to).generation();
        let _tid = self.clock.begin_transition_schedule(to);

        self.send_cmd(MixerCommand::ScheduleCrossfade {
            from,
            to,
            start_output_frame,
            duration_frames,
            from_gen,
            to_gen,
            preset,
            curve,
        });
        Ok(start_output_frame)
    }

    /// Schedule a sample-accurate AutoMix 2.0 `TransitionRecipe` transition
    /// (per-deck FX, BassSwap, VocalPocket, EchoOut, ReverbWash, BeatLoop, VinylBrake, BeatSync).
    #[allow(clippy::too_many_arguments)]
    pub fn schedule_recipe_transition(
        &mut self,
        from: DeckId,
        to: DeckId,
        delay_sec: f64,
        duration_sec: f64,
        recipe: &TransitionRecipe,
        from_bpm: Option<f64>,
        target_tempo_ratio: f64,
    ) -> Result<u64, EngineError> {
        if !self.is_deck_ready(to) {
            return Err(EngineError::NotPlaying);
        }
        let sr = self.clock.sample_rate().max(1) as f64;
        let delay_frames = (delay_sec.max(0.0) * sr).round() as u64;
        let duration_frames = ((duration_sec.max(0.05)) * sr).round() as u64;
        let start_output_frame = self.clock.output_frames() + delay_frames;
        let from_gen = self.clock.deck(from).generation();
        let to_gen = self.clock.deck(to).generation();
        let _tid = self.clock.begin_transition_schedule(to);

        self.send_cmd(MixerCommand::ScheduleRecipeTransition {
            from,
            to,
            start_output_frame,
            duration_frames,
            from_gen,
            to_gen,
            fx_style: recipe.fx_style,
            volume_profile: recipe.gain_profile,
            eq_mode: recipe.eq_mode,
            filter_mode: recipe.filter_mode,
            loop_mode: recipe.loop_mode,
            loop_duration_beats: recipe.loop_duration_beats,
            vocal_pocket_db: recipe.vocal_pocket_db,
            echo_tail_wet: recipe.echo_tail_wet,
            reverb_wash_wet: recipe.reverb_wash_wet,
            from_bpm,
            target_tempo_ratio: target_tempo_ratio.clamp(0.85, 1.18),
        });
        Ok(start_output_frame)
    }

    pub fn schedule_prerender_transition(
        &mut self,
        from: DeckId,
        to: DeckId,
        delay_sec: f64,
        wav_path: &Path,
    ) -> Result<u64, EngineError> {
        if !self.is_deck_ready(to) {
            return Err(EngineError::NotPlaying);
        }
        let bytes = std::fs::read(wav_path).map_err(|e| EngineError::Output(e.to_string()))?;
        if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
            return Err(EngineError::Output("Invalid prerender WAV header".to_string()));
        }
        let wav_sr = u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]).max(1);
        let data_bytes = &bytes[44..];
        let mut pcm_in = Vec::with_capacity(data_bytes.len() / 2);
        for chunk in data_bytes.chunks_exact(2) {
            let s = i16::from_le_bytes([chunk[0], chunk[1]]) as f32 / 32768.0;
            pcm_in.push(s);
        }
        let target_sr = self.clock.sample_rate().max(1);
        let pcm_stereo = if wav_sr == target_sr {
            pcm_in
        } else {
            let in_frames = pcm_in.len() / 2;
            let out_frames = ((in_frames as f64) * (target_sr as f64) / (wav_sr as f64)).round() as usize;
            let mut out = Vec::with_capacity(out_frames * 2);
            for i in 0..out_frames {
                let src_pos = (i as f64) * (wav_sr as f64) / (target_sr as f64);
                let i0 = (src_pos.floor() as usize).min(in_frames.saturating_sub(1));
                let i1 = (i0 + 1).min(in_frames.saturating_sub(1));
                let frac = (src_pos - i0 as f64) as f32;
                let l = pcm_in[i0 * 2] * (1.0 - frac) + pcm_in[i1 * 2] * frac;
                let r = pcm_in[i0 * 2 + 1] * (1.0 - frac) + pcm_in[i1 * 2 + 1] * frac;
                out.push(l);
                out.push(r);
            }
            out
        };
        if pcm_stereo.len() < 4 {
            return Err(EngineError::Output("Empty prerender PCM".to_string()));
        }
        let pcm_arc = std::sync::Arc::new(pcm_stereo);
        while self.recent_prerender_handles.len() >= 2 {
            self.recent_prerender_handles.pop_front();
        }
        self.recent_prerender_handles
            .push_back(std::sync::Arc::clone(&pcm_arc));
        let delay_frames = (delay_sec.max(0.0) * target_sr as f64).round() as u64;
        let start_output_frame = self.clock.output_frames() + delay_frames;
        let from_gen = self.clock.deck(from).generation();
        let to_gen = self.clock.deck(to).generation();
        let _tid = self.clock.begin_transition_schedule(to);
        self.send_cmd(MixerCommand::SchedulePrerenderTransition {
            from,
            to,
            start_output_frame,
            from_gen,
            to_gen,
            pcm_stereo: pcm_arc,
        });
        Ok(start_output_frame)
    }

    pub fn set_deck_tempo_ratio(&mut self, deck: DeckId, ratio: f64) {
        self.send_cmd(MixerCommand::SetDeckTempoRatio { deck, ratio });
    }

    pub fn trigger_manual_skip_fx(
        &mut self,
        from: DeckId,
        to: DeckId,
        style: ManualSkipStyle,
    ) -> Result<u64, EngineError> {
        if !self.is_deck_ready(to) {
            return Err(EngineError::NotPlaying);
        }
        let start_output_frame = self.clock.output_frames();
        let to_gen = self.clock.deck(to).generation();
        self.send_cmd(MixerCommand::TriggerManualSkip {
            from,
            to,
            style,
            start_output_frame,
            to_gen,
        });
        Ok(start_output_frame)
    }

    pub fn set_deck_normalization(&mut self, deck: DeckId, gain_linear: f32) {
        let g = if gain_linear.is_finite() {
            gain_linear.clamp(0.1, 4.0)
        } else {
            1.0
        };
        match deck {
            DeckId::A => self.norm_gain_a = g,
            DeckId::B => self.norm_gain_b = g,
        }
        self.send_cmd(MixerCommand::SetDeckNormalization { deck, gain_linear: g });
    }

    pub fn set_master_eq(&mut self, settings: MasterEqSettings) {
        self.master_eq = Some(settings);
        self.send_cmd(MixerCommand::SetMasterEq(settings));
    }

    pub fn set_master_volume(&mut self, gain_linear: f32) {
        let v = if gain_linear.is_finite() {
            gain_linear.clamp(0.0, 1.0)
        } else {
            1.0
        };
        self.master_volume_lin = v;
        self.send_cmd(MixerCommand::SetMasterVolume(v));
    }

    /// Schedule a sample-accurate gapless handoff from `from` deck to `to` deck.
    /// Returns the planned `at_output_frame`.
    pub fn schedule_gapless(
        &mut self,
        from: DeckId,
        to: DeckId,
        delay_sec: f64,
    ) -> Result<u64, EngineError> {
        if !self.is_deck_ready(to) {
            return Err(EngineError::NotPlaying);
        }
        let sr = self.clock.sample_rate().max(1) as f64;
        let delay_frames = (delay_sec.max(0.0) * sr).round() as u64;
        let at_output_frame = self.clock.output_frames() + delay_frames;
        let to_gen = self.clock.deck(to).generation();
        let _tid = self.clock.begin_transition_schedule(to);

        self.send_cmd(MixerCommand::ScheduleGapless {
            from,
            to,
            at_output_frame,
            to_gen,
        });
        Ok(at_output_frame)
    }

    /// Instant skip/handoff to an already preloaded deck.
    pub fn handoff_to_deck(&mut self, to: DeckId) -> Result<(), EngineError> {
        if !self.is_deck_ready(to) {
            return Err(EngineError::NotPlaying);
        }
        let from = to.other();
        self.clock.deck(from).set_state(EngineState::Stopped);
        self.clock.deck(to).set_state(EngineState::Playing);
        let to_gen = self.clock.deck(to).generation();
        self.send_cmd(MixerCommand::SetActiveDeck {
            deck: to,
            generation: to_gen,
        });
        Ok(())
    }

    pub fn set_active_deck(&mut self, deck: DeckId) {
        let gen = self.clock.deck(deck).generation();
        self.clock.set_active_deck(deck);
        self.send_cmd(MixerCommand::SetActiveDeck {
            deck,
            generation: gen,
        });
    }

    pub fn cancel_transition(&mut self) {
        self.clock.set_transition_phase(TransitionPhase::Cancelled);
        self.send_cmd(MixerCommand::CancelTransition);
    }

    pub fn complete_transition_and_seek(&mut self, position_sec: f64) -> Result<(), EngineError> {
        let from = self.clock.active_deck();
        let to = self.clock.transition_to_deck();
        let is_deck_playing = |deck: DeckId| {
            let dc = self.clock.deck(deck);
            let st = dc.state();
            st == EngineState::Playing
                || (st == EngineState::Buffering && dc.is_intended_playing())
        };
        let was_playing = is_deck_playing(from)
            || (from != to && is_deck_playing(to));

        self.clock.set_crossfade_active(false);
        self.clock.set_transition_phase(TransitionPhase::Completed);
        if from != to {
            self.stop_deck(from);
        }
        {
            let to_dc = self.clock.deck(to);
            to_dc.set_intended_playing(was_playing);
            if was_playing {
                to_dc.set_state(EngineState::Playing);
            } else if matches!(to_dc.state(), EngineState::Playing | EngineState::Ready) {
                to_dc.set_state(EngineState::Paused);
            }
        }
        self.clock.set_active_deck(to);
        self.send_cmd(MixerCommand::CompleteTransition);
        self.seek_deck(to, position_sec)
    }

    pub fn select_device(&mut self, name: Option<String>) -> Result<u32, EngineError> {
        let prev_name = self.supervisor.selected_device_name().map(str::to_owned);
        self.supervisor.set_selected_device(name);
        if let Err(e) = self.supervisor.resolve_device() {
            self.supervisor.set_selected_device(prev_name);
            return Err(e);
        }
        self.supervisor.record_reconnect();
        if let Err(e) = self.reopen_output_preserving_other(self.clock.active_deck()) {
            self.supervisor.set_selected_device(prev_name);
            let _ = self.reopen_output_preserving_other(self.clock.active_deck());
            return Err(e);
        }
        Ok(self.supervisor.active_sample_rate())
    }

    pub fn check_device_health(&mut self) -> Result<bool, EngineError> {
        if self.supervisor.is_device_lost() || self.supervisor.sample_rate_changed() {
            self.supervisor.record_reconnect();
            self.reopen_output_preserving_other(self.clock.active_deck())?;
            return Ok(true);
        }
        Ok(false)
    }

    pub fn stop_deck(&mut self, deck: DeckId) {
        let dc = self.clock.deck(deck);
        dc.set_state(EngineState::Stopped);
        dc.request_ring_clear();
        dc.bump_generation();
        dc.reset_position(0);
        if let Some(mut dec) = self.slot_mut(deck).decoder.take() {
            if let Some(prod) = dec.stop() {
                self.slot_mut(deck).ring_producer = Some(prod);
            }
        }
        self.slot_mut(deck).media_info = None;
        self.slot_mut(deck).reopen_source = None;
    }

    pub fn stop(&mut self) {
        self.send_cmd(MixerCommand::CancelTransition);
        self.stop_deck(DeckId::A);
        self.stop_deck(DeckId::B);
        self.output.take();
        self.cmd_producer.take();
    }

    fn deck_snapshot(&self, deck: DeckId) -> DeckSnapshot {
        let dc = self.clock.deck(deck);
        DeckSnapshot {
            deck,
            state: dc.state(),
            position_sec: self.clock.deck_position_sec(deck),
            duration_sec: self
                .slot(deck)
                .media_info
                .as_ref()
                .map(|m| m.duration_sec)
                .unwrap_or(0.0),
            generation: dc.generation(),
            underrun_count: dc.underruns(),
            eof: dc.is_playback_eof(),
        }
    }

    pub fn snapshot(&self) -> PlaybackSnapshot {
        let active = self.clock.active_deck();
        let deck_a = self.deck_snapshot(DeckId::A);
        let deck_b = self.deck_snapshot(DeckId::B);
        let crossfade_active = self.clock.is_crossfade_active();
        let transition_phase = self.clock.transition_phase();
        let transition_id = self.clock.transition_id();
        let display_deck = active;
        let active_snap = match display_deck {
            DeckId::A => &deck_a,
            DeckId::B => &deck_b,
        };
        PlaybackSnapshot {
            active_deck: active,
            state: active_snap.state,
            position_sec: active_snap.position_sec,
            duration_sec: active_snap.duration_sec,
            sample_rate: self.clock.sample_rate(),
            output_frames: self.clock.output_frames(),
            underrun_count: self.clock.underruns(),
            callback_count: self.clock.callbacks(),
            generation: active_snap.generation,
            seek_seq: self.clock.seek_seq(),
            crossfade_active,
            transition_id,
            transition_phase,
            transition_progress: self.clock.transition_progress(),
            transition_duration_sec: self.clock.transition_duration_sec(),
            transition_timing_error_ms: self.clock.transition_timing_error_ms(),
            reconnect_count: self.supervisor.reconnect_count(),
            buffer_fill_ratio: self.clock.deck(display_deck).buffer_fill_ratio(),
            device_lost: self.supervisor.is_device_lost(),
            device_name: self.supervisor.selected_device_name().map(str::to_string),
            eof: active_snap.eof,
            deck_a,
            deck_b,
        }
    }
}

impl Default for NativeAudioEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for NativeAudioEngine {
    fn drop(&mut self) {
        self.stop();
    }
}
