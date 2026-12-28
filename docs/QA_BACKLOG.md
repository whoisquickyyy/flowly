# Flowly iOS — Autonomous QA Backlog (`ios-dev`)

Priority levels:
- **P0**: Crash, silent audio, data/auth loss, infinite hang, AutoMix failure/premature cut.
- **P1**: Major functional regression, NowPlaying/Remote desync, network recovery failure, severe UI hitch (>250ms).
- **P2**: Minor UI/UX glitch, non-fatal edge case, diagnostic inaccuracy.
- **P3**: Polish, minor log noise, non-critical optimization.

---

## Resolved in Quality Sprint

### [QA-001] [P1] Automated QA Runner, Invariant Checker & Accessibility Identifiers
- **Status:** Implemented (Unit suite verified; on-device suite ready pending device connection)
- **Files:** `scripts/qa-ios.sh`, `QAInvariantChecker.swift`, `FlowlyQAHarness.swift`, `QAHarnessInvariantTests.swift`, `ContentView.swift`, `PerformanceLabView.swift`
- **Details:** Added unified `./scripts/qa-ios.sh --unit` / `--device [suite]` runner, pure-Swift `QAInvariantChecker` with 6 unit tests, `#if DEBUG` `FlowlyQAHarness` (`smoke`, `playback_stress`, `automix_30`, `ui_stress`, `all`) with `--qa-suite=... --qa-auto-exit` support and Performance Lab UI controls, plus `.accessibilityIdentifier` tags on `FlowlyTabBar`.

### [QA-002] [P1] Mix Studio Preview Breaks Progressive Streaming Playback
- **Status:** Fixed (`AudioEngineManager.swift`)
- **Root Cause:** `beginIsolatedPreviewSession()` only paused `deckA`/`deckB` (`AVAudioPlayerNode`) without setting `stream.pausedPtr.pointee = 1`, allowing progressive streams to keep playing underneath Preview. `endIsolatedPreviewSession(restorePlayback:)` only resumed `deckA`/`deckB` without unpausing `streamA`/`streamB` or pausing `engine` when `previewSavedWasPlaying == false`.
- **Fix:** Pause/resume active `streamA`/`streamB` (`pausedPtr`), manage `startPositionTimer()`/`stopPositionTimer()`, and pause `engine` on exit if playback was originally paused.

### [QA-003] [P1] `AVAudioEngineConfigurationChange` Breaks Progressive Streams & `isBufferingSeek`
- **Status:** Fixed (`AudioEngineManager.swift`)
- **Root Cause:** `handleEngineConfigurationChange()` unconditionally called `node.play()` and set `isPlaying = true` on `shouldResume`, ignoring `streamA`/`streamB` (`pausedPtr`) and `isBufferingSeek`, and never notified `onPlaybackStateChanged`.
- **Fix:** Handle `streamA`/`streamB` resume gated by `!isBufferingSeek`, keep `node.play()` for file decks, and emit `onPlaybackStateChanged`.

### [QA-004] [P1] Rapid Skip Async Race on Placeholder Track Resolution
- **Status:** Fixed (`PlayerStore.swift`)
- **Root Cause:** `if Self.isPlaceholderTrack(activeTrack) { await core.fetchTracksByIds(...) }` executed before `trackLoadGeneration += 1`, allowing a superseded `playTrack` call to resume, mutate `queue`, increment `trackLoadGeneration`, and overwrite `currentTrack`.
- **Fix:** Captured `preResolveGen = trackLoadGeneration` before `await` and added `guard trackLoadGeneration == preResolveGen else { return }` after resolution.

### [QA-005] [P1] Stale `playTrack` Error Overwrites Newer Track Loading/Error State
- **Status:** Fixed (`PlayerStore.swift`)
- **Root Cause:** `playTrack`'s `catch` block set `isLoadingTrack = false` and `errorMessage` without checking `trackLoadGeneration == myGen`.
- **Fix:** Added `guard trackLoadGeneration == myGen else { return }` at the top of `catch`.

---

## Environment Blockers (Physical Device & Disk)
- **Mac SSD:** `df -h /` reports `5.1 GiB` available (below `8 GiB` rule threshold for heavy Xcode/Rust builds).
- **Physical Device (`iPhone 812`):** Currently `unavailable` in `xcrun devicectl list devices` (`tunnelState: unavailable`, `ddiServicesAvailable: false`). Physical-device runtime & stress execution (`./scripts/qa-ios.sh --device all`) requires USB/Wi-Fi connection + unlocked iPhone.
