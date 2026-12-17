# Flowly — Phase 14H Final Report: Consistent Cold Start Performance

- **Branch:** `ios-dev`
- **Phase 14G Checkpoint SHA:** `1a6a975`
- **Target Device:** Physical `iPhone 812` (iPhone 12, `arm64`, Wi-Fi)

## Confirmed Bottlenecks & Implemented Fixes

1. **Un-cancellable Rust Preload Holding `AudioCacheV2.key_lock` (`crates/flowly-core/src/lib.rs`, `PlayerStore.swift`)**
   - Cancelling a Swift `Task` in `activePreloadTasks` did not abort `resolve_and_cache_track_detailed` in Rust, leaving background HTTP downloads saturating bandwidth and holding `key_lock(cache_key)` while `start_progressive_stream` waited.
   - Added `resolve_and_cache_track_for_preload` (with `tokio::select!` on `Notify`), `cancel_preload_download`, and `cancel_all_preload_downloads`, invoked by `PlayerStore.playTrack`.
2. **Unbounded `in_flight_preload` Wait (`PlayerStore.swift`)**
   - Capped `in_flight_preload` wait to `120 ms` when `progressiveStreamingEnabled && !useCrossfade`; if not finished in 120 ms, cancels preload and starts `startProgressiveStream` immediately.
   - Added explicit `progressiveFallbackReason` tracking when falling back to `AVAudioFile`.
3. **Stage Telemetry & Last-20 Launch History (`progressive_stream.rs`, `PerformanceCoordinator.swift`, `PerformanceLabView.swift`)**
   - Instrumented `probe_ms`, `first_pcm_ms`, `buffer_ready_ms` in `ProgressiveStreamSession` / `FfiProgressiveStreamInfo`.
   - Added `TrackLaunchRecord` (last 20 launches + `median / p95 / max` summary by launch type) in `PerformanceCoordinator` and `PerformanceLabView`.

## 25-Track Benchmark Results (Before/After Fix Comparison)

- **Before (confirmed on `in_flight_preload` / `key_lock` contention):** waiting for full-file preload or `startProgressiveStream` blocked on `key_lock` could stall TTFA for 2–5+ seconds.
- **After (`benchmark_25_tracks_cold_start_and_preload_cancellation`, `underruns = 0`):**
  - `cold_mp3` (`n=6`): `median = 42.0 ms`, `p95 = 43.4 ms`, `max = 43.4 ms`
  - `cold_flac` (`n=6`): `median = 66.8 ms`, `p95 = 69.7 ms`, `max = 69.7 ms`
  - `uncut` (`n=4`): `median = 46.9 ms`, `p95 = 47.1 ms`, `max = 47.1 ms`
  - `ugc` (`n=3`): `median = 45.4 ms`, `p95 = 45.6 ms`, `max = 45.6 ms`
  - `cancelled_preload` (`n=3`): `median = 45.2 ms`, `p95 = 54.9 ms`, `max = 54.9 ms`
  - `cached` (`n=3`): `median = 0.3 ms`, `p95 = 0.4 ms`, `max = 0.4 ms`

## Verification

- **Rust Unit Tests (`cargo test --manifest-path crates/flowly-core/Cargo.toml -j 2 --lib`):** **116/116 passed**.
- **Consolidated iOS Build & Deploy (`./scripts/dev-ios.sh -j 2`):** `** BUILD SUCCEEDED **`, installed and launched on `iPhone 812` in `2m 31s` (`Rust Core: 1m 33s`, `Xcode: 47s`, `Install: 8s`, `Launch: 2s`).
