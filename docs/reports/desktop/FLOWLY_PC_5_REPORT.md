# Phase PC 5 — AudioAnalysis V2, Music Index & Manual Skip Handoff Report

## 1. Summary

Phase PC 5 integrated `flowly_core::audio_analyzer` (`AudioAnalyzerEngine`, `AudioAnalysisV2`, `AnalysisReliability`, `AnalysisCache`) and `TransitionPlannerEngine` (shadow mode) into Flowly Desktop (`main`), backed by streaming Symphonia decoding, a single-worker background `AnalysisCoordinator`, a persistent `MusicIndex` (`music_index_v1.json`), honest analysis metadata gating, and a fix for the manual-skip silence gap in dual-deck handoff.

Legacy AutoMix (`src/lib/audioEngine.ts` + `src/lib/transitionPlanner.ts`) remains the active transition and DSP engine without altering its DSP graph, `sin/cos^1.15` curves, `muffle`/`rise`, `bass-swap`/`bass-cut`, per-deck loudness normalization, master limiter, `preservesPitch`, or S-curve tempo recovery.

## 2. Implemented Changes

### A. Streaming Native Audio Analysis & Music Index (`src-tauri/src/analysis_v2.rs`)
- **Streaming Symphonia Decode (`decode_and_analyze_file`)**:
  - Opens local files (`local://` or filesystem path) and completed `AudioCacheV2` entries only.
  - Rejects incomplete `.tmp.` cache files, non-existent paths, and undecodable/corrupt files without triggering network re-downloads (`extra_downloads_count = 0`).
  - Feeds `AudioAnalyzerSession` packet-by-packet using a single reusable `SampleBuffer<f32>` (interleaved `f32`), tracking `peak_decoded_buffer_bytes` per packet rather than decoding an entire track into RAM.
- **Managed Scheduler (`AnalysisCoordinator`)**:
  - Enforces `max_concurrency = 1` via `tokio::sync::Semaphore` and executes CPU-bound Symphonia/FFT work on `tokio::task::spawn_blocking`.
  - Deduplicates queued/in-flight jobs per `track.id`, supports priority (`Current`, `Next`, `Background`), and supports task cancellation (`cancel_track`).
- **Persistent Music Index (`MusicIndex`)**:
  - Persists schema-versioned (`schema_version = 1`) records in `<app_data_dir>/music_index_v1.json`.
  - Distinguishes `ConfidenceTier`: `Confirmed`, `Estimated`, and `Unknown`.
  - Tracks coverage statistics (`indexed_tracks`, `confirmed_tracks`, `estimated_tracks`).
- **Diagnostics (`AnalysisDiagnostics`)**:
  - Exposes `queue_depth`, `active_workers`, `cache_hits`, `cache_misses`, `cancelled_tasks`, `analyzed_tracks`, `avg_duration_ms`, `last_duration_ms`, `peak_decoded_buffer_bytes`, and `extra_downloads_count`.
- **Tauri IPC & State (`src-tauri/src/player.rs`, `src-tauri/src/commands.rs`, `src-tauri/src/lib.rs`)**:
  - Added `analysis_v2: Arc<AnalysisCoordinator>` to `AppState`.
  - Registered `analyze_track_v2`, `get_music_index_stats`, and `shadow_compare_transition`.

### B. Frontend Integration, Shadow Mode & Honest Metadata
- **`src/lib/types.ts` & `src/lib/api.ts`**:
  - Added `ConfidenceTier`, `LegacyAnalysisSnapshot`, `AnalysisDiagnostics`, `MusicIndexStats`, `ShadowComparisonReport`, and IPC wrappers (`analyzeTrackV2`, `getMusicIndexStats`, `shadowCompareTransition`).
- **`src/lib/trackAnalyzer.ts`**:
  - Added `injectV2AnalysisSnapshot(snap)` so Rust V2 results populate the `trackAnalyzer` cache directly and skip redundant browser `fetch` + `decodeAudioData` analysis.
- **`src/App.svelte`**:
  - Schedules `api.analyzeTrackV2(curTr, 'current')` 2.0s after track start (only when `mixConfig.enabled && mixConfig.preset === 'auto'`), falling back to `analyzeTrackAudio` only if V2 returns `null`.
  - Fires `api.shadowCompareTransition(...)` alongside `planAutoTransition(...)` during automatic transitions without modifying Legacy AutoMix transition parameters.
- **`src/lib/components/DetailsView.svelte`**:
  - Updated `camelotTransition` to require `fA.analyzed && fB.analyzed`, preventing synthetic `track.id`-derived Camelot values from being shown as real analysis.

### C. Manual Skip Latency & Silence Gap Fix (`src/App.svelte`)
- **Root Cause**:
  1. Next-track preloading previously only triggered inside the last 14 seconds of playback, leaving the inactive deck unbuffered for skips earlier in a track.
  2. On manual skip, `canCrossfade` was `false` (`xfTargetSec = 0`), so `targetDeck` stayed equal to `activeDeck` and immediately overwrote `activeDeck.src` while `prepareManualSkipDuck` ducked the outgoing deck and `handoffManualSkip` was never invoked.
- **Fix**:
  - Added early next-track preloading (`1.5s` after track start) onto the inactive deck (`preload = 'auto'`).
  - Added `isManualSkipHandoff` in `App.svelte` so manual skips with `mixConfig.enabled` route to the opposite deck, hold incoming at 0 (`audioEngine.holdManualSkipIncoming`), keep outgoing un-muted until `incoming` fires `playing`, then run `audioEngine.handoffManualSkip(...)` synchronized with actual audio start and clean up outgoing afterward (or call `restoreDeck` on error/cancellation).
  - Added `skipTelemetry` (`window.__flowlySkipMetrics`: `skipToAudioMs`, `urlResolveMs`, `timeToFirstByteMs`, `deckReadyMs`, `preloadHits`, `preloadTotal`, `preloadHitRate`, `silenceGapMs`).

## 3. Verification Results

| Check | Result | Notes |
| --- | --- | --- |
| `cargo test --manifest-path crates/flowly-core/Cargo.toml` | **100 passed, 0 failed** | All `audio_analyzer`, `transition_planner`, `lyrics_v2`, `providers`, `track_cache`, `smart_queue` tests pass |
| `cargo test --manifest-path src-tauri/Cargo.toml` | **14 passed, 0 failed** | Includes `streaming_decode_and_rejects_tmp_or_corrupt` and `scheduler_dedup_concurrency_cancel_and_shadow_plan` |
| `npm run check` (`svelte-check`) | **0 errors** (24 pre-existing warnings) | Verified all TypeScript and Svelte templates |
| Disk space (`C:`) before build | **43.42 GB free** | Within safe margin |
| `cargo build --manifest-path src-tauri/Cargo.toml` | **Succeeded (3.20s)** | Incremental dev build |
| Desktop launch (`rudex_pc:desktop_windows`) | **Visible window on `WinSta0\Default`** | `aura-music.exe` launched with Vite dev server on `localhost:1420` |

## 4. Compatibility & Constraints

- `ios-dev` and Android were not modified.
- Legacy AutoMix DSP graph, curves, normalization, limiter, `preservesPitch`, and manual skip presets were preserved.
- Smart Mix (PC 6) and Hybrid AutoMix switchover (PC 7) were not started.
- No installer, version bump, or OTA release was created.
