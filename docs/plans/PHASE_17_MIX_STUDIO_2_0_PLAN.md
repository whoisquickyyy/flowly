# Phase 17 — Mix Studio 2.0 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build Mix Studio 2.0 with dual Deck A/B waveforms + beat grid, zoomable timeline, non-destructive Preview & Loop Preview on the existing `AVAudioEngine`, full Graceful Fallback chain (`AutoMix -> EqualPowerCrossfade -> Gapless -> BufferingRecovery`), duplicate-safe stable `entryId` transition rules, and all DSP presets.

**Architecture:** Keep all audio on the single `AudioEngineManager` `AVAudioEngine` using isolated preview nodes (`previewDeckA`/`previewDeckB`) that pause and restore the main deck without altering `PlayerStore.queue`, `currentTrack`, or `AutoMixTransitionCoordinator`. Add `MixStudioSupport.swift` for `WaveformBinCache`, BPM/Camelot compatibility, snap-to-beat, and `AutoMixFallbackPlanner`. Update `TransitionStore.swift`, `PerformanceCoordinator.swift`, `PlayerStore.swift`, `LibraryView.swift`, and `TransitionEditorView.swift`.

**Tech Stack:** SwiftUI, AVFoundation (`AVAudioEngine`), `AnalysisV2`, `TransitionPlanner` (`flowly-core`), `swiftc` unit tests.

## Global Constraints
- Reuse existing Rust Core, `AnalysisV2`, and DSP; do not create a second audio engine.
- Never modify Desktop (`src-tauri/`, `src/`) or Android.
- Preview must preserve queue, position, deck state, and original Play/Pause (never auto-resume if paused before Preview).
- Never draw synthetic/fake waveform or beat grid data when analysis is missing.
- Log `requestedPreset`, `executedPreset`, `fallbackReason`, `incomingBufferMs`, and `handoffGapMs`.
- Preserve Phase 16G optimizations and 2.0 UI; minimum builds, checkpoint, `CURRENT_STATE.md`, deploy to `iPhone 812`.

---

### Task 1: `MixStudioSupport.swift`, `TransitionStore` Entry IDs & TDD Tests

**Files:**
- Create: `ios/Flowly/Flowly/Flowly/App/MixStudioSupport.swift` (`MixCompatibilityAnalyzer`, `WaveformBinCache`, `MixTimelineMath`, `AutoMixFallbackPlanner`, `AutoMixFallbackStage`)
- Modify: `ios/Flowly/Flowly/Flowly/App/TransitionStore.swift` (stable `entryId` support, `durationOverrideSec`, `isManualOverride`, `stemMixMode`, all DSP presets: `auto`, `fade`, `rise`, `blend`, `bassSwap`, `bassCut`, `filterCut`, `muffle`)
- Test: `ios/Flowly/Tests/MixStudioTests.swift` (BPM/Camelot compatibility, Beat Sync confidence gating, snap-to-beat, duplicate-safe `entryId` rules, Graceful Fallback stages + adaptive duration)

### Task 2: Non-Destructive Preview, Loop Preview & Fallback Diagnostics

**Files:**
- Modify: `ios/Flowly/Flowly/Flowly/App/PerformanceCoordinator.swift` (add `requestedPreset` and `incomingBufferMs` to `AutoMixExecutionDiagnosticsSnapshot`)
- Modify: `ios/Flowly/Flowly/Flowly/Audio/AudioEngineManager.swift` (isolated `previewDeckA/B` nodes on main `AVAudioEngine`, `beginIsolatedPreviewSession`, `startIsolatedTransitionPreview`, `endIsolatedPreviewSession`, `requestedPreset`/`incomingBufferMs` logging)
- Modify: `ios/Flowly/Flowly/Flowly/App/PlayerStore.swift` (use `AutoMixFallbackPlanner` for `AutoMix -> EqualPowerCrossfade -> Gapless -> BufferingRecovery`, lookup rules by `entryId` with fallback to track IDs)

### Task 3: Mix Studio 2.0 UI & Playlist `entryId` Wiring

**Files:**
- Modify: `ios/Flowly/Flowly/Flowly/UI/TransitionEditorView.swift` (Deck A/B headers with BPM + Camelot + compatibility badge, zoomable `1x/2x/4x` dual waveform + beat grid `Canvas` using real analysis only, Auto/Manual mode, bars/seconds duration, all DSP presets, Loop Preview, Reset to AutoMix, Cancel)
- Modify: `ios/Flowly/Flowly/Flowly/UI/LibraryView.swift` (pass stable `entryId` in `TransitionPair` and `MixTransitionPill`)

### Task 4: Verification, Build, Deploy to `iPhone 812` & Checkpoint
