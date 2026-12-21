# Flowly iOS — Phase 16C.6 Final Report (Targeted Performance Recovery)

- **Branch:** `ios-dev` (base checkpoint `5fb4494`)
- **Target Device:** Physical `iPhone 812` (`iPhone 12`, `arm64`, Wi-Fi)
- **Diagnostic Input:** `flowly_perf_full 3.json` (`Eco Classic`, `222.1s`, `108 hitches`, `maxUiDelayMs = 1251.7 ms`, `cpuMax = 191.6%`, `preparedDeckHit = 0 / Miss = 5`, `AVAudioFile (cache_hit)` `prep_wait = 1505–5712 ms`)

## Root Causes & Targeted Fixes

1. **P1 — `prep_wait` (1505–5712 ms) on Cached `AVAudioFile` & `Eco` CPU Spikes (`PlayerStore.swift`):**
   - `playTrack` awaited `TrackAnalyzer.shared.analyze(...)` synchronously on the `useCrossfade` path before `audioEngine.playLocalFile(...)`, bypassing `shouldDeferHeavyAnalysis` and stalling first audio for 1.5–5.7 seconds while spiking CPU.
   - Replaced both `useCrossfade` call sites (`customRule` and `smartAutoMixEnabled`) with instant `await TrackAnalyzer.shared.cached(track.id, effectiveKey: curEffKey)`, and deferred background analysis to `analysisTask` after `playLocalFile` starts (gated by `currentBpm == nil && !PerformanceCoordinator.shared.shouldDeferHeavyAnalysis`).

2. **P1 — `PreparedDeck` Misses (`0/5`) & Post-Seek Re-arm (`AudioEngineManager.swift`, `PlayerStore.swift`):**
   - Elevated `prepareInactiveDeck(url:)` from `.utility` to `.userInitiated` priority so pre-opening the next `AVAudioFile` is not starved.
   - Added `preloadNextTrack()` inside `PlayerStore.seek(to:)` when a scheduled transition is cancelled/idle, re-arming `preparedDeck` after `scheduleTransition` consumed it before seek.

3. **P0 — `FullPlayerView` Main-Thread Layout Hitches (`FullPlayerView.swift`, `PerformanceLabView.swift`):**
   - Removed unconditional `hostController.view.invalidateIntrinsicContentSize()` and `uiView.setNeedsLayout()` from `PlayerVerticalScrollView.updateUIView` (`UIHostingController.sizingOptions = [.intrinsicContentSize]` already invalidates only when SwiftUI content size actually changes).
   - Updated `buildIdentifier` in `PerformanceLabView.swift` to `Phase 16C.6`.

## Build & Deployment Verification

- **Command:** `./scripts/dev-ios.sh -j 2`
- **Result:** `BUILD SUCCEEDED` and launched on `iPhone 812` in **52s** (`Rust Core: skipped (cached)`, `Xcode: 37s`, `Install: 10s`, `Launch: 1s`).
- **Physical-Device Verification:** Pending user session on `iPhone 812`.
