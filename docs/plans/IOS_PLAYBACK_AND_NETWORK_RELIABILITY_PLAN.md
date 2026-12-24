# iOS Playback, AutoMix & Network Reliability Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans / TDD / verification-before-completion.

**Goal:** Eliminate iOS AutoMix/Crossfade transition failures caused by `prepareAndScheduleAutoMixV2` vs `onApproachingEnd` races, blocking FLAC preloads, and unretried transient CDN/network failures, without modifying Desktop (`src-tauri/`, `src/`).

**Architecture:**
1. **P0 (Swift State Machine):** Extract `AutoMixTransitionCoordinator` (`ios/Flowly/Flowly/Flowly/App/AutoMixTransitionCoordinator.swift`) as the single source of truth for AutoMix lifecycle (`idle -> preparing -> ready -> scheduled -> mixing -> completed | fallback | cancelled`), guarded by `trackLoadGeneration` and `transitionId`, with bounded wait deadlines and no conflicting fallback/duplicate `playNext` calls.
2. **P1 (Rust Core + iOS Network):** Reuse `network::proxy::send_idempotent_with_retry` in `start_progressive_stream` and `resolve_and_cache_track_inner` for transient transport errors and retryable `5xx`/`429` (plus `403`/`410` URL refresh), and extend `NWPathMonitor` in `PlayerStore.swift` to detect Wi-Fi <-> Cellular interface changes without interrupting active streams. Keep DNS & proxy policy unchanged.
3. **P2 (Smart Preload & Adaptive Buffer):** Prioritize `offset == 0` next track (`offset >= 1` only when idle/healthy), set adaptive `transitionPrepLeadSec` (14–16s when uncached), add adaptive incoming PCM prebuffer for AutoMix (`start_progressive_stream_with_prebuffer`), and eliminate blocking full-FLAC preload waits and premature 120ms preload cancellations by reusing in-flight/prewarmed `ProgressiveStreamSession`s.
4. **Diagnostics:** Expose `cancelReason`, `prepWaitMs`, `retryCount`, `deckReadiness`, and `duplicateLoadCount` in `PerformanceCoordinator.swift`.

## Global Constraints
- iOS only (`crates/flowly-core/`, `ios/Flowly/`). Do NOT modify Desktop (`src-tauri/`, `src/`).
- Preserve AutoMix DSP, auth, `AudioCacheV2`, UNCUT, UGC, and background playback.
- Do NOT change DNS or proxy policy (`Direct` / `DohResolver` / `.no_proxy()`).
- TDD first for every fix; no completion claims without fresh test/build output.
- Minimize builds; update `docs/CURRENT_STATE.md` and deploy to `iPhone 812` via `./scripts/dev-ios.sh -j 2`.

---

### Task 1 (P0): `AutoMixTransitionCoordinator` + Regression Tests (TDD)
- **Files:**
  - Create: `ios/Flowly/Tests/AutoMixTransitionCoordinatorTests.swift` (standalone Swift test runner executed with `swift` / `swiftc`)
  - Create: `ios/Flowly/Flowly/Flowly/App/AutoMixTransitionCoordinator.swift`
  - Modify: `ios/Flowly/Flowly/Flowly/App/PlayerStore.swift`, `ios/Flowly/Flowly/Flowly/Audio/AudioEngineManager.swift`
- **Tests:**
  - Race test: `onApproachingEnd` fires while `prepareAndScheduleAutoMixV2` is in-flight (`preparing`) -> must NOT cancel prep or trigger duplicate `playNext` for the same track.
  - Stale callback test: old `trackLoadGeneration` or `transitionId` async completion is ignored.
  - Bounded wait / deadline test: if incoming deck is not ready by deadline, transitions cleanly to `fallback` once without infinite wait.
  - Lifecycle transitions: `idle -> preparing -> ready -> scheduled -> mixing -> completed` and `cancelled(reason)`.

### Task 2 (P1): Bounded Network Retries + Wi-Fi/Cellular Interface Recovery (TDD)
- **Files:**
  - Modify: `crates/flowly-core/src/lib.rs` (`start_progressive_stream`, `resolve_and_cache_track_inner`, `start_progressive_stream_with_prebuffer`)
  - Modify: `ios/Flowly/Flowly/Flowly/App/PlayerStore.swift` (`NWPathMonitor` interface type tracking)
- **Tests (Rust `cargo test`):**
  - Transient `502`/`503` and connect/timeout retry test reusing `send_idempotent_with_retry`.
  - Interface change recovery (`prepare_network_for_resume`) preserves active `ProgressiveStreamSession` and auth.

### Task 3 (P2): Smart Preload, Adaptive Buffer & Diagnostics
- **Files:**
  - Modify: `ios/Flowly/Flowly/Flowly/App/PlayerStore.swift` (`adaptivePreloadDepth`, `preloadNextTrack`, `prepareAndScheduleAutoMixV2`, `playTrack`, `scheduleShadowTransitionPlanIfPossible`)
  - Modify: `ios/Flowly/Flowly/Flowly/App/PerformanceCoordinator.swift` (`AutoMixExecutionDiagnosticsSnapshot`, `SmartPreloadDiagnosticsSnapshot`)
- **Verification:**
  - Run Swift tests (`swiftc` + run) and Rust tests (`cargo test --manifest-path crates/flowly-core/Cargo.toml --lib`).
  - Run `./scripts/dev-ios.sh -j 2` (with `--force-rust` once after all Rust edits are complete) to build, install, and launch on `iPhone 812`.
  - Update `docs/CURRENT_STATE.md`.
