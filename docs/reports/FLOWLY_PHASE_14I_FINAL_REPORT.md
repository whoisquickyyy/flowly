# Flowly Phase 14I — Final Report: Seamless Handoff & Progressive Seek Reliability

- **Branch:** `ios-dev` (preserving Phase 14H checkpoint `bbb2b67`; `main` untouched)
- **Target Device:** Physical `iPhone 812` (iPhone 12, `arm64`, Wi-Fi)

## 1. Root Causes & Implemented Fixes

### Bug #1 — AutoMix Gap / Premature Outgoing Silence
- **Root Cause:**
  1. `PlayerStore.playTrack` disabled progressive streaming whenever `useCrossfade == true` (`if progressiveStreamingEnabled && !useCrossfade`), causing `onApproachingEnd` fallbacks to block on full-file downloads while the outgoing track reached EOF and went silent.
  2. `AudioEngineManager.scheduleAutoMixTransition` unpaused an incoming progressive stream without verifying `stateCodePtr` (`Ready` or `Eof`), and `PlayerStore.prepareAndScheduleAutoMixV2` discarded an already-open `nextProgressiveStream` if the planned lead time was tight (`rawDeltaSec < 0.03`) and did not start `progressiveObserverTask` after a progressive AutoMix handoff.
- **Fixes:**
  - [AudioEngineManager.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/Audio/AudioEngineManager.swift): Added crossfade support (`crossfadeSec`, `volumeCurve`) to `playProgressiveStream` (fading out only the outgoing deck once the incoming `AVAudioSourceNode` is attached), added a `stateCodePtr` (`1` / `3`) PCM-readiness guard in `scheduleAutoMixTransition` so an unready incoming stream never silences the outgoing deck prematurely, and recorded `lastHandoffMode` (`File→Stream`, `Stream→Stream`, `Stream→File`, `File→File`) and `handoffGapMs`.
  - [PlayerStore.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/App/PlayerStore.swift): Enabled `progressiveStreamingEnabled` in `playTrack` even when `useCrossfade == true`, added an immediate `Smooth Fade` reschedule recovery in `prepareAndScheduleAutoMixV2` when an open `nextProgressiveStream` is available with tight lead time, and extracted `startProgressiveStreamObserver(...)` so post-AutoMix progressive streams commit to `AudioCacheV2` and update `cachedURL`.

### Bug #2 — Post-AutoMix Progressive Seek UI Timeline Desync
- **Root Cause:**
  1. `AudioEngineManager.seek(to:)` returned early for progressive streams before calling `cancelScheduledTransition(reason: "Seek")`.
  2. `updatePlaybackPosition()` overwrote `currentTimeSec` from the old `renderedFramesPtr` while the async `seekHandler` was still buffering, and `NowPlayingService` was updated before async seek completion.
  3. `ProgressiveDeckStream` lacked `seekBaseSec` + `seekGeneration` isolation against rapid repeated seeks.
- **Fixes:**
  - [AudioEngineManager.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/Audio/AudioEngineManager.swift): Moved `cancelScheduledTransition(reason: "Seek")` to the top of `seek(to:)`; added `seekBaseSec`, `seekGeneration`, `isBufferingSeek`, and `onProgressiveSeekCompleted` so `liveCurrentTimeSec()` / `updatePlaybackPosition()` compute `seekBaseSec + Double(renderedFramesPtr.pointee) / sampleRate`, freeze timeline updates while `isBufferingSeek == true`, discard stale seek completions (`seekGeneration` mismatch), and notify `PlayerStore` on completion.
  - [PlayerStore.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/App/PlayerStore.swift): Wired `audioEngine.onProgressiveSeekCompleted` to re-sync `NowPlayingService` elapsed time and `HandoffAndSeekDiagnosticsSnapshot.uiPositionSec`.

## 2. Diagnostics
- [PerformanceCoordinator.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/App/PerformanceCoordinator.swift) & [PerformanceLabView.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/UI/PerformanceLabView.swift): Added `HandoffAndSeekDiagnosticsSnapshot` (`handoffGapMs`, `lastHandoffMode`, `seekLatencyMs`, `requestedPositionSec`, `actualPositionSec`, `uiPositionSec`, `seekAccepted`, `seekFallbackReason`) to the **Аудио** tab and TXT/JSON `DiagnosticExportReport`.

## 3. Verification
- **Rust Unit Tests:** Added `rapid_repeated_seek_maintains_frame_continuity_and_zero_stale_frames` in [progressive_stream.rs](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/crates/flowly-core/src/progressive_stream.rs). Ran `cargo test --manifest-path crates/flowly-core/Cargo.toml -j 2 --lib`: **117 passed, 0 failed** (`2.37s`).
- **Consolidated iOS Build & Deploy:** `./scripts/dev-ios.sh -j 2` with `9.6Gi` free on `/`: `** BUILD SUCCEEDED **`, deployed and launched on `iPhone 812` in `59s` (`Xcode: 47s`, `Install: 11s`, `Launch: 1s`, Rust Core cached).

## 4. Physical Device Verification Checklist
1. Natural AutoMix into an uncached progressive track: verify no gap/premature silence on outgoing track (`Handoff Mode` in Performance Lab **Аудио**).
2. Rapid progressive seek right after AutoMix handoff: verify buffering settles cleanly and UI timeline + Lock Screen `NowPlaying` match the actual audio position (`Seek Latency`, `Req → Act / UI`).
3. Preserved features: Phase 13E DSP, Lossless/Hi-Res, UNCUT, VideoShots, and Phase 14H cold-start TTFA.
