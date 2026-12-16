# Flowly Project Map

## Platforms & Shared Core
- **Desktop (`main`)**: Tauri v2 + Svelte 5 + Rust (`src/`, `src-tauri/`).
- **Shared Rust Core (`crates/flowly-core/src/`)**: Portable business logic (no Tauri/Windows/WebView2 deps).
- **iOS (`origin/ios-dev` branch)**: `ios/` (SwiftUI + UniFFI bindings to `crates/flowly-core`). Not present on `main`.
- **Android**: Not in `main`; planned to share `crates/flowly-core`.

## Key Paths & Entry Points
| Domain | Core (`crates/flowly-core/src/`) | Desktop Backend (`src-tauri/src/`) | Desktop Frontend (`src/`) |
|---|---|---|---|
| **App Shell & State** | `models.rs`, `lib.rs` | `lib.rs`, `main.rs`, `player.rs`, `commands.rs` | `App.svelte`, `lib/api.ts`, `lib/types.ts` |
| **Playback & Audio** | `crates/flowly-audio/src/` (`NativeAudioEngine`, `AudioClock`, `TransitionFxStage`) | `proxy_server.rs` (HTTP Range, HLS, cache tee) | `lib/audioEngine.ts` (Dual-Deck WebAudio, DSP) |
| **Providers** | `providers/yandex.rs`, `providers/mod.rs` | `providers/mod.rs`, `providers/soundcloud.rs` | `lib/censor.svelte.ts`, `lib/censorOverrides.ts` |
| **Cache (`AudioCacheV2`)** | `track_cache.rs` (`AudioCacheV2`, `detect_audio_ext`) | `track_cache.rs`, `proxy_server.rs` | `App.svelte` (`setTrackCacheEnabled`) |
| **AnalysisV2 & Loudness** | `audio_analyzer/` (`AudioAnalyzerEngine`, `MusicIndex`) | `analysis_v2.rs` (`AnalysisCoordinator`), `loudness.rs` | `lib/trackAnalyzer.ts`, `App.svelte` (`withEffectiveAudio`) |
| **AutoMix (Hybrid/Legacy)** | `transition_planner/` (`TransitionPlannerEngine`) | `analysis_v2.rs` (`plan_hybrid`, `shadow_plan`) | `lib/hybridTransitionAdapter.ts`, `lib/transitionPlanner.ts`, `App.svelte` (`ExecutingTransitionPlan`) |
| **Smart Mix & Queue** | `smart_queue/` (`PlaybackTimeline`, `plan_smart_queue_chain`) | `smart_timeline.rs`, `commands.rs` | `App.svelte` (`cyclePlaybackMode`, `protectNextQueueEntry`) |
| **Rotor / My Wave** | `providers/yandex.rs` (Rotor Session 2.0, feedback) | `commands.rs`, `wave_recorder.rs` | `App.svelte` (`launchWave`, `reportWaveFeedback`) |
| **Lyrics V2** | `lyrics_v2/` (`engine.rs`, `providers_impl.rs`, `cache.rs`) | `lyrics.rs` (local LRC/tags + V2 bridge) | `lib/lyricsWordSync.ts`, `lib/components/Lyrics*.svelte` |
| **Together (Jam)** | — | `together/` (`host.rs`, `guest.rs`, `relay/`) | `lib/jamRoom.ts`, `lib/jamStore.svelte.ts`, `lib/jamSync.ts` |
| **Diagnostics & Dev** | — | `diagnostics_recorders.rs`, `wave_recorder.rs` | `scripts/dev-desktop.ps1`, `scripts/diag-summary.ps1` |
