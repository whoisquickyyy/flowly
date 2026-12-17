# Flowly — Phase 14E Final Report: Background Resume & Video Shots Reliability

- **Branch:** `ios-dev`
- **Phase 14D Checkpoint SHA:** `00669f8`
- **Target Device:** Physical `iPhone 812` (iPhone 12, `arm64`, Wi-Fi)

## Confirmed Root Causes & Fixes

1. **Background → Foreground Stale Pool & `Instant` Sleep Drift (`doh.rs`, `proxy.rs`, `yandex.rs`, `lib.rs`, `FlowlyApp.swift`, `PlayerStore.swift`)**
   - `std::time::Instant` pauses during iOS sleep, keeping expired CDN URLs (`resolve_cache`) and DNS entries (`DOH_CACHE`) valid after hours in background; switched both to `std::time::SystemTime`.
   - Added `prepare_network_for_resume(idle_secs, network_changed)` in `FlowlyCore` (clears DNS & CDN URL caches, rebuilds HTTP connection pools with `tcp_keepalive(15s)` without resetting user auth or `AVAudioEngine`), invoked on `scenePhase == .active` when `idle >= 60s` and on `NWPathMonitor` recovery.
   - Cancelled stale `activePreloadTasks` and background `AnalysisV2` tasks (except `currentTrack`) on long foreground resume.
2. **`Initial Buffer = 2082.7 ms` & Frozen `renderedFrames` (`lib.rs`, `PerformanceLabView.swift`)**
   - Replaced `14_700`-frame initial prebuffer jump on `ttfb_ms >= 300ms` with `6_144` frames (~139 ms at 44.1 kHz); `BoundedPcmRingBuffer` still doubles recovery prebuffer adaptively only if an underrun occurs.
   - Updated `PerformanceLabView.refreshMetrics()` (1 Hz) to read live `audioEngine.activeProgressiveRenderedFrames` so `renderedFrames` updates continuously after `cache_committed`.
   - Added `ResumeDiagnosticsSnapshot` (`lastIdleDurationSec`, `lastReconnectReason`, `staleConnectionRecoveries`, `lastTimeToReadyMs`, `lastResumeAt`).
3. **Video Shots Re-Buffering & Priority (`VideoshotBackgroundView.swift`, `PlayerStore.swift`, `PerformanceCoordinator.swift`)**
   - Added `VideoDiskCache` (60 MB LRU in `Caches/FlowlyVideoshotCache`, `.background` priority, skips during `isAutoMixCriticalWindow`).
   - Enabled `automaticallyWaitsToMinimizeStalling = true` + `preferredForwardBufferDuration = 3.0`, added `timeControlStatus` / `AVPlayerItemPlaybackStalled` / foreground recovery observers without flickering `isReady`, added `configureGen` race guard, deferred `loadVideoshot` while `isLoadingTrack` is active, and added `VideoShotDiagnosticsSnapshot`.

## Verification

- **Rust Unit Tests (`cargo test --manifest-path crates/flowly-core/Cargo.toml -j 2 --lib`):** **113/113 passed** (including `core_phase11c_tests::prepare_network_for_resume_preserves_auth_and_skips_short_idle`).
- **Consolidated iOS Build & Deploy (`./scripts/dev-ios.sh -j 2`):** `** BUILD SUCCEEDED **`, installed and launched on `iPhone 812` in `59s` (`Xcode: 43s`, `Install: 9s`, `Launch: 6s`; Rust Core cached from prior step).
