# Flowly iOS — Autonomous QA Backlog (`ios-dev`)

Priority levels:
- **P0**: Crash, silent audio, data/auth loss, infinite hang, AutoMix failure/premature cut.
- **P1**: Major functional regression, NowPlaying/Remote desync, network recovery failure, severe UI hitch (>250ms).
- **P2**: Minor UI/UX glitch, non-fatal edge case, diagnostic inaccuracy.
- **P3**: Polish, minor log noise, non-critical optimization.

---

## Resolved in Quality Sprint

### [QA-001] [P1] Automated QA Runner, Invariant Checker & Accessibility Identifiers
- **Status:** Implemented & Verified on `iPhone 812`
- **Files:** `scripts/qa-ios.sh`, `QAInvariantChecker.swift`, `FlowlyQAHarness.swift`, `QAHarnessInvariantTests.swift`, `ContentView.swift`, `PerformanceLabView.swift`
- **Details:** Added unified `./scripts/qa-ios.sh` (`--unit`, `--swift`, `--device [suite]`, `--check-env`), pure-Swift `QAInvariantChecker` (6 unit tests), `#if DEBUG` `FlowlyQAHarness` (`smoke`, `playback_stress`, `automix_30`, `ui_stress`, `all`) with `Documents/qa_report.json` export for Distribution profiles, `isQASessionActive` persistence isolation, `isIdleTimerDisabled` management, and `.accessibilityIdentifier` tags on `FlowlyTabBar`.

### [QA-002] [P1] Mix Studio Preview Breaks Progressive Streaming Playback
- **Status:** Fixed (`AudioEngineManager.swift`)
- **Root Cause:** `beginIsolatedPreviewSession()` only paused `deckA`/`deckB` without setting `stream.pausedPtr.pointee = 1`; `endIsolatedPreviewSession(restorePlayback:)` didn't unpause `streamA`/`streamB` or pause `engine` when `previewSavedWasPlaying == false`.

### [QA-003] [P1] `AVAudioEngineConfigurationChange` Breaks Progressive Streams & Engine Start Guard
- **Status:** Fixed (`AudioEngineManager.swift`)
- **Root Cause:** `handleEngineConfigurationChange()` ignored `streamA`/`streamB` (`pausedPtr`, `isBufferingSeek`) and set `isPlaying = true` even when `engine.start()` failed (`engine_stopped_while_playing` P0 caught on `iPhone 812`).
- **Fix:** Guard `engine.isRunning` before setting `isPlaying = true`, handle `streamA`/`streamB` resume cleanly with `isBufferingSeek`, and emit `onPlaybackStateChanged`.

### [QA-004] [P1] Rapid Skip Async Race on Placeholder Track Resolution
- **Status:** Fixed (`PlayerStore.swift`)
- **Root Cause:** `fetchTracksByIds` ran before `trackLoadGeneration += 1`, allowing a superseded `playTrack` to overwrite `currentTrack`.

### [QA-005] [P1] Stale `playTrack` Error Overwrites Newer Track Loading/Error State
- **Status:** Fixed (`PlayerStore.swift`)
- **Root Cause:** `playTrack` `catch` block wrote `isLoadingTrack = false` and `errorMessage` without checking `trackLoadGeneration == myGen`.

### [QA-006] [P1] Restored-Track Seek Desync & Progressive Seek Edge Cases
- **Status:** Fixed & Verified on `iPhone 812` (`AudioEngineManager.swift`)
- **Root Cause:** `seek(to:)` returned silently when `file == nil && stream == nil` (caught on `iPhone 812`: `Seek target=44.1s, actual=25.8s`), forced `node.play()` when switching a cached progressive stream while paused, left `isPlaying = true` when `remaining == 0`, and omitted `onPlaybackStateChanged?(false)` on file seek EOF.

### [QA-007] [P0] Stale `.dataPlayedBack` Completion Handlers Causing Double-Skips & Premature Stops
- **Status:** Fixed & Verified on `iPhone 812` (`AudioEngineManager.swift`)
- **Root Cause:** `scheduleAutoMixV2` / `schedulePreRenderedAutoMixTransition` bumped `playbackGeneration` at schedule time while `cancelScheduledTransition` stopped `sNode` without invalidating the segment token, causing `.dataPlayedBack` to fire `onTrackFinished?()` immediately; at handoff, `outgoingNode.stop()` also fired `.dataPlayedBack` causing `idx` to jump by 2 (`1 -> 3 -> 5`).
- **Fix:** Isolated `scheduledSegmentGeneration` from `playbackGeneration`, invalidated it in `cancelScheduledTransition`, `playLocalFile`, `playProgressiveStream`, and `markApproachingTransitionStarted()`, incremented `playbackGeneration` at actual handoff, and verified `self.activeDeck == deckForSegment` in segment completion handlers.

### [QA-008] [P0] Progressive EOF Double-Advance, `playNext` Pruning Order & `repeatMode == .off` End-of-Queue
- **Status:** Fixed (`AudioEngineManager.swift`, `PlayerStore.swift`)
- **Root Cause:** `onProgressiveStreamEnded` fired while `approachingEndFired`/`isCrossfading` was active; `playNext` read `resolvedCurrentQueueIndex` before `pruneUnavailableFromQueue()`; `onApproachingEnd` cut off the last track when `repeatMode == .off && !isWave`; `playNext`'s `else` branch didn't sync `NowPlaying` when `isPlaying` was already `false`.

### [QA-009] [P1] AutoMix Coordinator & `prepTransitionFired` Stale State After `seek(to:)`
- **Status:** Fixed (`PlayerStore.swift`, `AudioEngineManager.swift`)
- **Root Cause:** `PlayerStore.seek(to:)` never reset `autoMixCoordinator` after `cancelScheduledTransition`, and `AudioEngineManager.seek(to:)` skipped resetting `prepTransitionFired` when `(durationSec - clamped) <= transitionPrepLeadSec`.

---

## Remaining Limitations / Notes
- **Manual / Physical-Environment Checks:** Lock Screen / Control Center UI visual inspection, physical Bluetooth AirPods disconnect/reconnect, real VPN toggle, and Wi-Fi ↔ LTE handoff require physical interaction on `iPhone 812`.
- **Distribution Profile (`get-task-allow: false`):** `devicectl --console` is unavailable with the current signing profile; `scripts/qa-ios.sh` polls `Documents/qa_report.json` via `devicectl device copy from`.
