# Phase 18 — Advanced Audio DSP & Roadmap (18A–18F)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement Phases 18A–18C task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Port `Vinyl Brake`, `Tape Whoosh`, `Clean Whip`, and `Echo Tail` to iOS using pre-baked Rust DSP curves, smooth post-handoff tempo ramp-back, downbeat/phrase alignment, intelligent preset selection from `AnalysisV2`/Song DNA, and identical Preview/AutoMix execution without real-time UniFFI calls.

**Architecture:** Extend `crates/flowly-core/src/transition_planner/` with `TransitionFxStyle` (all 10 presets), `FfiDspFrame` + `bake_dsp_curve(style, steps)` (called **once** before transition start, never inside real-time callbacks), downbeat cue snapping, and intelligent preset recommendation. In `AudioEngineManager.swift`, add `AVAudioUnitDelay` (for `Echo Tail` natural post-handoff decay), pre-allocated `Tape Whoosh` `AVAudioPCMBuffer`, `Vinyl Brake` `AVAudioUnitVarispeed` with consumption-compensated duration, post-handoff `TimePitch` ramp-back, and clean DSP resets on `seek`/`skip`/`cancel`/mode switch.

**Tech Stack:** Rust (`flowly-core`, `transition_planner`, `uniffi`), Swift (`AVAudioEngine`, `AVAudioUnitDelay`, `AVAudioUnitVarispeed`, `AVAudioUnitTimePitch`), SwiftUI (`TransitionEditorView`), `cargo test` + `swiftc` unit tests.

## Global Constraints
- Never call UniFFI from real-time audio callbacks or 60 Hz timers; bake curves beforehand.
- Preserve priority preload (`depth = 1`) in all modes (`Normal`/`Eco`/`Thermal`/LPM/Background), `Graceful Fallback`, `Lossless`, `Gapless`, and checkpoint `fadfe5d` stability.
- In `Eco` / `Thermal` / LPM, simplify heavy DSP to `Smooth Fade (Eco)` while keeping next-track preload intact.
- Never modify Desktop (`src-tauri/`, `src/`) or Android.
- One consolidated Rust rebuild, tests, checkpoint, `CURRENT_STATE.md`, deploy to `iPhone 812`.

---

## Current Scope: Phases 18A–18C

### Task 1 (18A): Rust Core — `TransitionFxStyle`, Pre-Baked DSP Frames, Downbeat Snap & Smart Preset Selection
- **Files:** `crates/flowly-core/src/transition_planner/models.rs`, `offline_render.rs`, `planner.rs`, `lib.rs`
- **Deliverables:**
  - Add `TransitionFxStyle` (`SmoothFade`, `Rise`, `Muffle`, `BassSwap`, `BassCut`, `FilterCut`, `VinylBrake`, `TapeWhoosh`, `CleanWhip`, `EchoTail`).
  - Add `FfiDspFrame` (`out_gain`, `in_gain`, `out_bass_db`, `in_bass_db`, `out_filter_hz`, `out_filter_is_highpass`, `out_rate`, `delay_wet_pct`, `trigger_whoosh`) and `bake_dsp_curve(style, steps)` + `recommend_dsp_preset(from_analysis, to_analysis)`.
  - Update `planner.rs` to snap cue points to nearest `downbeats_sec` (`downbeat_confidence >= 0.5`) and recommend `TransitionFxStyle` based on energy delta, BPM/beatgrid confidence, and Camelot compatibility.
  - Rust unit tests for all 10 presets, NaN/clamp bounds, downbeat alignment, and smart preset selection.

### Task 2: Consolidated Rust Rebuild (`./scripts/build-ios-core.sh`)

### Task 3 (18B): iOS Audio Engine — 4 New Effects, Echo Tail Decay, Vinyl Brake Consumption & Tempo Ramp-Back
- **Files:** `ios/Flowly/Flowly/Flowly/Audio/AudioEngineManager.swift`
- **Deliverables:**
  - Pre-allocate `Tape Whoosh` bandpass noise `AVAudioPCMBuffer` once in `setupGraph()` (zero audio-thread allocations).
  - Attach `delayA`/`delayB` (or shared `transitionDelay` `AVAudioUnitDelay`) for `Echo Tail` natural post-handoff decay (`~1.1s` tail before bypass/reset).
  - Execute `Vinyl Brake` via `outgoingVarispeed.rate` (`1.0 -> 0.25`) + lowpass (`4000 -> 240 Hz`), compensating outgoing consumption speed.
  - Execute `Clean Whip` crisp cut & `Tape Whoosh` highpass + pre-allocated whoosh noise.
  - Add smooth post-handoff `TimePitch` ramp-back (`effectiveRatio -> 1.0` over `5s` cosine curve).
  - Use the exact same pre-baked `[FfiDspFrame]` evaluator in both `scheduleAutoMixTransition` and `playIsolatedTransitionPreview`.
  - Reset all DSP (`delay`, `varispeed`, `pitch`, `deckEq`, timers) cleanly on `seek`, `skip`, `cancel`, and mode switch.

### Task 4 (18C): Mix Studio 2.0 Integration (10 Presets + Smart Recommendation) & Verification
- **Files:** `ios/Flowly/Flowly/Flowly/App/TransitionStore.swift`, `ios/Flowly/Flowly/Flowly/UI/TransitionEditorView.swift`, `ios/Flowly/Tests/MixStudioTests.swift`
- **Deliverables:**
  - Add `vinylBrake`, `tapeWhoosh`, `cleanWhip`, `echoTail` to `TransitionPreset` and `Mix Studio 2.0`.
  - Display recommended preset badge from `AnalysisV2`/Song DNA.
  - Run Rust + Swift unit tests, build & deploy to `iPhone 812`, update `CURRENT_STATE.md`, and commit checkpoint.

---

## Future Roadmap (Not Implemented Yet)

### Phase 18D — DJ Mode (Extension of Mix Studio on Single `AVAudioEngine`)
- Two controllable decks (`Deck A` / `Deck B`) on `AudioEngineManager`.
- Independent Gain, 3-band EQ, LP/HP Filter per deck.
- Equal Power Crossfader (`pow(..., 1.15)`).
- Hot Cues, Beat Loop (`1/2/4/8` bars), Loop Roll.
- Manual Beat Sync & Key Lock (`AVAudioUnitTimePitch` vs `AVAudioUnitVarispeed`).
- Wet/Dry FX control (`Delay` / `Reverb` / `Filter`).

### Phase 18E — Transition Automation
- Editable automation curves for Volume, EQ, Filters, and FX on the Mix Studio Timeline.
- Interactive control points / keyframes persisted per playlist `entryId`.
- Live preview and AutoMix playback of custom automation curves.

### Phase 18F — Performance & Acceptance
- A14 (iPhone 12) CPU/memory/thermal profiling during active DJ Mode + Transition Automation.
- Final physical-device acceptance & regression suite.
