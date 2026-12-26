# Flowly Desktop — Current State

Updated: 2026-12-26

## Active Checkpoints (branch `main`)
- **`c763f86`**: Desktop `v0.1.21` release (Wave & Stability).
- **`26f96c1`**: Removed 8s/10s total `reqwest` timeout in `proxy_server.rs` and preserved `AudioCacheV2` stream writes on client disconnect.
- **`0079efc`**: Hybrid AutoMix lifecycle (`pendingPlan` vs immutable `executingPlan`, post-handoff `B->C` scheduling, bounded background proxy cache).
- **`f4a4ae9`**: `queue_revision` guard preserving `pendingPlan` when next track is unchanged (`Hybrid + Shuffle` and `Hybrid + Smart Mix` verified).
- **`095ad55`**: Unified effective audio version (`withEffectiveAudio`), `AnalysisV2` version isolation (`analyzed_audio_keys`), UGC MP3 header scan + `direct: true`, and `FckCensorData` proxy fallback order (**PC 6.6.5 accepted**).
- **`facc7d0`**: Workspace workflow rules, `PROJECT_MAP.md`, `CURRENT_STATE.md`, `dev-desktop.ps1` (`status` + dev-process isolation), and `diag-summary.ps1`.
- **`v0.1.22`**: Desktop release (PC 6 – PC 7.3: `PlaybackTimeline`, Smart Mix Diversity 2.0, Hybrid AutoMix, AutoMix/Queue Recorders, UGC MP3 & censored replacement unification).
- **Branch `desktop-native-audio` (PC 7.5)**: Typed `TransitionFxPlan` in `flowly-core`, WebAudio `executeFxPlan` contract adapter keeping Legacy FX parity, `HybridTransitionPlanDto.fx_plan` IPC integration, and contract tests.
- **Branch `desktop-native-audio` (PC 7.5.1)**: Prototype `crates/flowly-audio` (CPAL 0.17 + Symphonia 0.5 + bounded SPSC `ringbuf`, lock-free `AudioClock`, `TransitionFxStage` hook, play/pause/seek/stop, MP3/FLAC verified).
- **Branch `desktop-native-audio` (PC 7.5.2)**: Streaming Dual Deck (`DeckId::A/B`), sample-based `AudioClock`, sample-accurate equal-power crossfade & gapless handoff, seek prebuffer gate (`0` underruns), `rubato` 0.16 sinc resampler, `AudioSourceKind` streaming abstraction, and `DeviceSupervisor`.
- **Branch `desktop-native-audio` (PC 7.5.3)**: Legacy DSP migration in `crates/flowly-audio/src/dsp/` (RBJ `StereoBiquad`, 10-band `MasterEqChain` + 75 Hz bass boost with Unity Bypass, `MasterLimiter`, `LegacyFxPreset` `Fade`/`Rise`/`Muffle`/`BassSwap`/`BassCut`, `ManualSkipStyle` `VinylBrake`/`TapeWhoosh`/`CleanWhip`/`EchoTail`/`FilterCut`, per-deck normalization, pre-allocated zero-alloc callback).
- **Branch `desktop-native-audio` (PC 7.5.4.1 — Recovery)**: Fixed `RadixSlider` fractional-value `seek(2.00s)` loop (`Math.floor` + value-change guard), Vite `qrcode` pre-bundle reload on Settings open, single `audioBackend.svelte.ts` source of truth (WebAudio default, explicit user switch, safe rollback), `PcmProducer` reclamation in `DecoderHandle::stop()` (eliminating WASAPI stream reopen on track switch and preserving `DualDeckDsp`), and `I16` multi-channel chunk alignment. Pending live manual acceptance.
- **Branch `desktop-native-audio` (PC 7.6A — AutoMix 2.0 & iOS Parity, Core + IPC)**: Ported `AnalysisV2` Schema v4 (`audio_analyzer/` with lazy v3/v2 fallback), `TransitionRecipe` / `AutoMixTimelineMode` (`Classic`/`Intelligent`/`DjMix`) / `FfiDspFrame` / `prerender_cache` (`transition_planner/`, preserving `fx_plan.rs`), and Tempo-First `smart_queue` (`compatibility.rs`, `playlist_mix.rs`) from `origin/ios-dev` (`0dd6737`). Unified `effectiveAnalysisKey` across `analysis_v2.rs`, separated `requestedRecipe` vs `executedRecipe` (honest compatible fallback until 7.6B DSP), enforced Schema v4 lazy-migration check, and extended `transitionHistory` to 30 entries. DSP executor (`fx_executor.rs`), EQ, presets, UNCUT, UGC, and WebAudio fallback preserved untouched.
- **Branch `desktop-native-audio` (PC 7.6B — Native Audio `TransitionRecipe` DSP & Per-Deck FX)**: Added per-deck `DeckDspChain` (`BassShelf`, `VocalPocket`, `FxFilter`, tempo-synced `DeckEchoDelay` with 3400 Hz LP & dry incoming deck + post-handoff tail decay, `DeckReverbWash` <=18% wet, `DeckBeatLoop` 1/2/4-bar seamless PCM loop with 5ms crossfade) in `crates/flowly-audio/src/dsp/fx_executor.rs`. Added `PendingTransition::RecipeCrossfade` (`VinylBrake` late-half rate ramp, `TapeWhoosh`, `CleanWhip`, `eval_dsp_frame` shared curves) in `output.rs`, `BeatSync` source-frame tracking (`clock.rs`/`decoder.rs`), `schedule_recipe_transition` & `preload_prepared_at_cue` (`engine.rs`, `native_audio.rs`, `commands.rs`), and real executed DSP diagnostics (`executed_recipe`, `executed_fx_style`, `executed_loop_mode`, `beat_sync_ratio`, `timing_error_ms`). Master EQ, presets, normalization, limiter, and WebAudio fallback preserved.
- **Branch `desktop-native-audio` (PC 7.6B.2 — P0.1 Backend Persistence + P0.2 Native AutoMix Execution)**: Separated `preferredBackend` (`localStorage` key `flowly_audio_engine_backend`) from runtime `activeBackend` in `audioBackendStorage.ts` / `audioBackend.svelte.ts` so `rollbackToWebAudio` never overwrites user preference and startup hydrates `'native'` before track load. Fixed `NativeAudioEngine::snapshot()` during `crossfade_active` to report incoming deck's clock/EOF (preventing false EOF skip on outgoing deck), added `wait_deck_ready` in `preload_prepared_at_cue` & `schedule_recipe_transition`, safety-net Native preload + legacy/hybrid AutoMix trigger in `syncFromRustClock`, and separated `requestedRecipe`/`executedRecipe`/`requestedLoop`/`executedLoop`.
- **Branch `desktop-native-audio` (PC 7.6B.3 — Unified Transition Lifecycle & Multi-Skip Fix)**: Added lock-free `TransitionPhase` (`Idle`/`Scheduled`/`Mixing`/`Completed`/`Cancelled`), monotonic `transition_id`, and `transition_to_deck` on `AudioClock` (`clock.rs`, `output.rs`, `engine.rs`, `native_audio.rs`). `snapshot()` now switches to the incoming deck from the moment `Scheduled` begins (closing the 10–30ms pre-callback race where outgoing deck's near-EOF clock & `standby_deck_ready=true` triggered cascading skips), `standby_deck_ready` is `false` during `Scheduled`/`Mixing`, and `App.svelte` gates both new AutoMix triggers and next-track preload on `!inNativeTransition` with 1-to-1 `nativeLastAdvancedTransitionId` deduplication.
- **Branch `desktop-native-audio` (PC 7.7 — AutoMix Experience & Musicality)**:
  - **7.7A (Visual Transition Synchronization)**: Added lock-free `transition_progress` (`0.0..=1.0`) and `transition_duration_sec` to `AudioClock` (`clock.rs`, `output.rs`, `engine.rs`, `native_audio.rs`), `lerpCoverPalette` (`colorExtract.ts`), and 60fps `visualTransition` state in `App.svelte`/`DetailsView.svelte` (artwork crossfade, dynamic background palette interpolation, midpoint title/artist swap, incoming track progress bar sync, pause/seek/cancel/skip handling, zero per-frame IPC).
  - **7.7B (Musical Loop Engine)**: Audited & fixed `planner.rs`, `fx_executor.rs`, and `offline_render.rs` — added phrase/vocal-aware loop selection (`local_out_vocal < 0.45`, `bpm_confidence >= 0.65`, `loop_confidence >= 0.58`), adaptive 4/8/16-beat length, `DeckBeatLoop` 12s buffer with 15ms equal-power wrap crossfade and capped repeats (`2–3`) + musical exit, ±4ms zero-crossing boundary snap in `offline_render.rs`, and beat-aligned `EarlyBassSwap`.
  - **7.7C (Hybrid Pre-render Reliability)**: Fixed `handleSeekVal` in `App.svelte` to re-plan `scheduleHybridPlanForPair` after `nativeAudioSeek` resolves while preserving `readyPrerenderForPair` when seeking before `outStartSec - 1.0`.
  - **7.7D (Audio Quality Lab)**: Added `inspect_transition_quality_lab` (`analysis_v2.rs`, `commands.rs`, `lib.rs`, `api.ts`) + UI in `SettingsView.svelte` (`Force Recipe`, `Preview`/`Replay`/`Export WAV`, Loop start/end/length/repeats, Beatgrid/Vocal/BPM ratio/Confidence/Reason, Peak/RMS/LUFS/Clipping, SVG waveform + gain envelopes + beatgrid ticks), plus 10 diverse genre/BPM/vocal test WAVs (`render_10_diverse_transitions_and_loop_ab_wavs`).
- **Branch `desktop-native-audio` (PC 7.6C — Hybrid Pre-render)**: Added warm-cache lookup in `crates/flowly-core/src/transition_planner/prerender_cache.rs` (`TransitionPreRenderCache` 16/48 MB LRU), wired `prerender_cache` + `prerender_generation` + `prerender_transition_async` (`spawn_blocking`) + `ensure_cached_audio_for_prerender` in `src-tauri/src/analysis_v2.rs`/`commands.rs`, connected `PendingTransition::Prerendered` (`MixerCommand::SchedulePrerenderTransition`, `schedule_prerender_transition`, sample-accurate `Deck A -> Pre-render -> Deck B` handoff without double DSP/normalization, generation-safe cancellation, and `inResumeSec` preload) in `crates/flowly-audio` & `App.svelte`. Verified `17 passed, 0 failed` in `flowly-audio` (including `prerender_executor_plays_wav_hands_off_to_deck_b_and_cancels_on_gen_bump` and `prerender_parity_warm_cache_and_rtf_benchmark`) and live Desktop execution (`schedule_prerender_transition` -> `Mixing` -> `Completed` at `rtf=0.050–0.078`, `300–469 ms`, `underruns=0`, `RSS=105.8 MB`, and flag-OFF preservation of `schedule_recipe_transition`).

## Completed Phases
- **PC 0 – PC 5.4.3**: Shared `flowly-core`, Yandex reliability, `AudioCacheV2`, Rotor Session 2.0, `PlaybackContext`, Lyrics V2, `AudioAnalysisV2` + `MusicIndex`.
- **PC 6 / 6.1 – 6.6.5**: `PlaybackTimeline`, Smart Mix Diversity 2.0, AutoMix/Queue Recorders, UGC MP3 & censored replacement unification.
- **PC 7 / 7.1 – 7.3**: Hybrid Transition Planner integration, AudioContext clock sync, analysis priority & readiness.
- **PC 7.5 (`desktop-native-audio`)**: Shared `TransitionFxPlan` (`fx_plan.rs`) + WebAudio `executeFxPlan` contract executor without changing sound.
- **PC 7.5.1 (`desktop-native-audio`)**: `flowly-audio` native prototype (CPAL + Symphonia + SPSC `ringbuf`, `AudioClock`, `TransitionFxStage`).
- **PC 7.5.2 (`desktop-native-audio`)**: Dual Deck streaming, sample-accurate scheduling, seek buffering fix, `rubato` resampling, `DeviceSupervisor`, `StreamingMediaSource` abstraction.
- **PC 7.5.3 (`desktop-native-audio`)**: Portable Legacy DSP migration (`dsp/`), `TransitionFxPlan` FX curves, manual skip FX, 10-band EQ, limiter, Unity Bypass.
- **PC 7.5.4 (`desktop-native-audio`)**: Experimental Native Audio backend in `src-tauri` + Developer Settings A/B toggle (`WebAudio` default).
- **PC 7.6A (`desktop-native-audio`)**: Shared Rust Core AutoMix 2.0 parity (`AnalysisV2` v4, `TransitionRecipe`, `Classic`/`Intelligent`/`DjMix`, `SmartQueue` Tempo-First & `playlist_mix`), unified `effectiveAnalysisKey`, `requestedRecipe` vs `executedRecipe` fallback, 30-entry `transitionHistory`.
- **PC 7.6B (`desktop-native-audio`)**: Per-deck Native Audio `TransitionRecipe` DSP (`BassSwap`, `BassCut`, `FilterSweep`, `VocalPocket`, tempo-synced `EchoOut` with post-handoff tail, `ReverbWash`, `VinylBrake`, `TapeWhoosh`, `CleanWhip`, `BeatLoop`, `BeatSync`, adaptive cue preload, real executed DSP diagnostics).

- **PC 7.6C (`desktop-native-audio`)**: Hybrid Pre-render (`TransitionPreRenderCache` 16/48 MB LRU, warm-cache hit, `prerender_hybrid_transition` / `cancel_hybrid_prerender` / `get_hybrid_prerender_stats` / `clear_hybrid_prerender_cache` IPC, Performance Lab toggle OFF by default, graceful fallback to Real-time Recipe).

## Verified Checks
- `cargo test --manifest-path src-tauri/Cargo.toml -p flowly-core --lib`: **127 passed, 0 failed** (PC 7.7: added `render_10_diverse_transitions_and_loop_ab_wavs` exporting 10 diverse WAVs).
- `cargo test --manifest-path crates/flowly-audio/Cargo.toml`: **17 passed, 0 failed** (PC 7.7A/B).
- `npx svelte-check --tsconfig ./tsconfig.json --threshold error`: **0 errors** (25 warnings) (PC 7.7).
- `node --test src/lib/audioBackend.test.mjs src/lib/hybridTransitionAdapter.test.mjs src/lib/transitionFxPlan.test.mjs`: **6 passed, 0 failed** (PC 7.7).
- `cargo build --manifest-path src-tauri/Cargo.toml` + `npm run build`: **0 errors** (PC 7.7).
- `cargo test --manifest-path crates/flowly-audio/Cargo.toml`: **17 passed, 0 failed** (PC 7.6C: added `prerender_executor_plays_wav_hands_off_to_deck_b_and_cancels_on_gen_bump` + `prerender_parity_warm_cache_and_rtf_benchmark` + all 15 prior tests).
- `cargo test --manifest-path src-tauri/Cargo.toml -p flowly-core --lib`: **126 passed, 0 failed** (PC 7.6C).
- `node --test src/lib/audioBackend.test.mjs src/lib/hybridTransitionAdapter.test.mjs src/lib/transitionFxPlan.test.mjs`: **6 passed, 0 failed** (PC 7.6C).
- `npx svelte-check --tsconfig ./tsconfig.json --threshold error`: **0 errors** (24 warnings) (PC 7.6C).
- `cargo check --manifest-path src-tauri/Cargo.toml --tests` + `cargo build --manifest-path src-tauri/Cargo.toml`: **0 errors**, fresh `aura-music.exe` verified live (PC 7.6C).
- `cargo test --manifest-path src-tauri/Cargo.toml -p flowly-core --lib`: **126 passed, 0 failed** (PC 7.6A).
- `npx svelte-check --tsconfig ./tsconfig.json --threshold error`: **0 errors** (PC 7.6B).
- `cargo check --manifest-path src-tauri/Cargo.toml --tests` + `cargo build --manifest-path src-tauri/Cargo.toml`: **0 errors** (PC 7.6B).
- `node --test --experimental-strip-types src/lib/hybridTransitionAdapter.test.mjs src/lib/transitionFxPlan.test.mjs`: **5 passed, 0 failed**.
- `npm run check` (`svelte-check`): **0 errors**.
- `cargo check --manifest-path src-tauri/Cargo.toml --tests` + `npm run build` + `cargo build`: **0 errors**.
- `cargo test --manifest-path crates/flowly-audio/Cargo.toml`: **6 passed, 0 failed** (including `resampler_44100_to_48000_and_active_eq_have_no_glitches` & `PcmProducer` reclamation).
- `cargo test --manifest-path src-tauri/Cargo.toml -p flowly-core --lib`: **126 passed, 0 failed** (PC 7.6A).
- `cargo test --manifest-path crates/flowly-audio/Cargo.toml`: **11 passed, 0 failed** (PC 7.6B.3: `transition_lifecycle_prevents_multi_skip_across_5_transitions`, `A->B->C->D`, `EchoOut` tail, `ReverbWash`, `BeatLoop`, `VinylBrake`, `TapeWhoosh`, `CleanWhip`, `BeatSync`, A/B WAV render, 20-pair distribution).
- `node --test src/lib/audioBackend.test.mjs src/lib/hybridTransitionAdapter.test.mjs src/lib/transitionFxPlan.test.mjs`: **6 passed, 0 failed** (PC 7.6B.2).
- `npx svelte-check --tsconfig ./tsconfig.json --threshold error`: **0 errors** (PC 7.6B.2).
- `npx svelte-check --tsconfig ./tsconfig.json --threshold error`: **0 errors** (PC 7.6B).
- `cargo check --manifest-path src-tauri/Cargo.toml --tests` + `cargo build --manifest-path src-tauri/Cargo.toml`: **0 errors** (PC 7.6B).
- `npm run check` (`svelte-check`): **0 errors**.
- `cargo build --manifest-path src-tauri/Cargo.toml` (dev): **0 errors** (`3.49s`).
- `play_bench` (`MP3→FLAC` & `FLAC→MP3` `BassSwap` @ `48 kHz`): **`underruns=0`** (including after `seek`), **`timing_err=0.000ms`**, `WorkingSet=15.68–15.70 MB`, `PrivateMem=7.39–7.46 MB`.

## Known Notes
- `cargo test --manifest-path src-tauri/Cargo.toml --lib` exits with `0xc0000139` (`STATUS_ENTRYPOINT_NOT_FOUND` for `WebView2Loader.dll` in test output dir); use `cargo check --tests` + `cargo test -p flowly-core` + `cargo build` + live runtime.
- `scripts/dev-desktop.ps1` manages Vite (`localhost:1420`) and `src-tauri/target/debug/aura-music.exe` without touching release binaries.

## Roadmap Next
- **PC 7.5.5**: Tray Mode 2.0 + Spectrum Pipeline (`docs/roadmap/FLOWLY_NATIVE_AUDIO_ENGINE_PLAN.md`), plus live Desktop A/B acceptance of `Native Rust` backend on Yandex Music / UGC / censored replacements.
- **PC 7.6 – 7.9, PC 8 – 9**: Intelligent AutoMix FX & Mix Studio (`docs/roadmap/FLOWLY_INTELLIGENT_AUTOMIX_PLAN.md`).
