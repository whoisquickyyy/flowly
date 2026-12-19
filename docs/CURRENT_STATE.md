# Flowly Desktop — Current State

Updated: 2026-12-16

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
- **Branch `desktop-native-audio` (PC 7.5.4)**: Native Audio integration & acceptance-ready parity: `NativeAudioController` (`native_audio.rs`, `open_async` + `spawn_blocking`, 256 KB `HttpRangeMediaSource`), `preload` / `schedule_fx_transition` / `set_master_eq` / `set_deck_normalization` IPC, EQ + AutoEQ + Bass Boost (`(bass_boost / 100) * 10.5 dB`, independent of `eq_enabled`) + per-deck normalization parity, `intended_playing` rapid-seek guard, 60 ms seek coalesce + `seekSeq`, `sendNativePlaying` dedup, throttled 2s WASAPI health check, strict WebAudio/Native exclusivity, unified `PlaybackClock` + `rAF`, `PREBUFFER_FRAMES = 8192` + `clear_ack_seq` (**`underruns=0`**, **`timing_err=0.000ms`**), and **Показывать Debug HUD** toggle (default OFF).

## Completed Phases
- **PC 0 – PC 5.4.3**: Shared `flowly-core`, Yandex reliability, `AudioCacheV2`, Rotor Session 2.0, `PlaybackContext`, Lyrics V2, `AudioAnalysisV2` + `MusicIndex`.
- **PC 6 / 6.1 – 6.6.5**: `PlaybackTimeline`, Smart Mix Diversity 2.0, AutoMix/Queue Recorders, UGC MP3 & censored replacement unification.
- **PC 7 / 7.1 – 7.3**: Hybrid Transition Planner integration, AudioContext clock sync, analysis priority & readiness.
- **PC 7.5 (`desktop-native-audio`)**: Shared `TransitionFxPlan` (`fx_plan.rs`) + WebAudio `executeFxPlan` contract executor without changing sound.
- **PC 7.5.1 (`desktop-native-audio`)**: `flowly-audio` native prototype (CPAL + Symphonia + SPSC `ringbuf`, `AudioClock`, `TransitionFxStage`).
- **PC 7.5.2 (`desktop-native-audio`)**: Dual Deck streaming, sample-accurate scheduling, seek buffering fix, `rubato` resampling, `DeviceSupervisor`, `StreamingMediaSource` abstraction.
- **PC 7.5.3 (`desktop-native-audio`)**: Portable Legacy DSP migration (`dsp/`), `TransitionFxPlan` FX curves, manual skip FX, 10-band EQ, limiter, Unity Bypass.
- **PC 7.5.4 (`desktop-native-audio`)**: Experimental Native Audio backend in `src-tauri` + Developer Settings A/B toggle (`WebAudio` default).

## Verified Checks
- `cargo test --manifest-path src-tauri/Cargo.toml -p flowly-core -- --quiet`: **108 passed, 0 failed**.
- `node --test --experimental-strip-types src/lib/hybridTransitionAdapter.test.mjs src/lib/transitionFxPlan.test.mjs`: **5 passed, 0 failed**.
- `npm run check` (`svelte-check`): **0 errors**.
- `cargo check --manifest-path src-tauri/Cargo.toml --tests` + `npm run build` + `cargo build`: **0 errors**.
- `cargo test --manifest-path crates/flowly-audio/Cargo.toml`: **5 passed, 0 failed**.
- `cargo test --manifest-path src-tauri/Cargo.toml -p flowly-core -- --quiet`: **108 passed, 0 failed**.
- `npm run check` (`svelte-check`): **0 errors**.
- `cargo build --manifest-path src-tauri/Cargo.toml` (dev): **0 errors** (`31.33s`).
- `play_bench` (`MP3→FLAC` & `FLAC→MP3` `BassSwap` @ `48 kHz`): **`underruns=0`** (including after `seek`), **`timing_err=0.000ms`**, `WorkingSet=15.68–15.70 MB`, `PrivateMem=7.39–7.46 MB`.

## Known Notes
- `cargo test --manifest-path src-tauri/Cargo.toml --lib` exits with `0xc0000139` (`STATUS_ENTRYPOINT_NOT_FOUND` for `WebView2Loader.dll` in test output dir); use `cargo check --tests` + `cargo test -p flowly-core` + `cargo build` + live runtime.
- `scripts/dev-desktop.ps1` manages Vite (`localhost:1420`) and `src-tauri/target/debug/aura-music.exe` without touching release binaries.

## Roadmap Next
- **PC 7.5.5**: Tray Mode 2.0 + Spectrum Pipeline (`docs/roadmap/FLOWLY_NATIVE_AUDIO_ENGINE_PLAN.md`), plus live Desktop A/B acceptance of `Native Rust` backend on Yandex Music / UGC / censored replacements.
- **PC 7.6 – 7.9, PC 8 – 9**: Intelligent AutoMix FX & Mix Studio (`docs/roadmap/FLOWLY_INTELLIGENT_AUTOMIX_PLAN.md`).
