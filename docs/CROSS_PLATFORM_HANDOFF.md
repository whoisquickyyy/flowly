# Flowly — Cross-Platform Handoff (`desktop-native-audio` → `main` / `v0.2.0`)

**Updated:** 2026-12-28  
**Desktop Release:** `v0.2.0` (`main` merged from `desktop-native-audio`)  
**Scope:** Windows Desktop only (`ios-dev` and `android/` untouched)

---

## 1. Shared Rust Core (`crates/flowly-core/`)
- **`audio_analyzer/` (Schema v5)**: `effectiveAnalysisKey` isolation for UNCUT/UGC, lazy migration from v4/v3/v2, calibrated Parseval/Hann `vocal_rms`, BPM, Camelot key, beatgrid, phrases, and EBU R128 LUFS / True Peak hints.
- **`transition_planner/`**: `AutoMixTimelineMode` (`Classic`, `Intelligent`, `DjMix`), `TransitionRecipe` planner, adaptive cue points (including middle-to-middle), phrase/vocal-aware loop selection, shared `eval_dsp_frame` DSP curves, `fx_plan.rs`, and bounded `TransitionPreRenderCache` (16/48 MB LRU).
- **`smart_queue/`**: Tempo-First compatibility & `playlist_mix`.

---

## 2. Desktop Native Audio Engine (`crates/flowly-audio/` + `src-tauri/`)
- **Native Rust Audio (`flowly-audio`)**: Default Desktop backend (`WebAudio` kept as fallback). Dual-deck streaming (`DeckId::A/B`), CPAL/WASAPI output, Symphonia decoding + HTTP range header cache, `rubato` hardware resampling, continuous `DeckVarispeedReader` BeatSync & `TempoRampBack`, `DeckDspChain` (`BassSwap`, `BassCut`, `FilterSweep`, `VocalPocket`, tempo-synced `EchoOut`, `ReverbWash`, `VinylBrake`, `TapeWhoosh`, `CleanWhip`, `BeatLoop`), EBU R128 Normalization V2 with slewed gain updates, 10-band Master EQ + limiter.
- **Lifecycle & Diagnostics**: Engine-wide monotonic `seek_seq`, drained `playback_eof_flag`, unified `TransitionPhase` (`Idle`/`Scheduled`/`Mixing`/`Completed`/`Cancelled`) with `transition_id`, and `DiagnosticsRecorders`.
- **Optional Hybrid Pre-render**: Available behind Performance Lab toggle (OFF by default), with graceful fallback to Real-time Recipe.

---

## 3. Desktop UI, Tray & OTA (`src/` + `.github/workflows/release.yml`)
- **Mix & Settings UI**: `Classic / Intelligent / DJ Mix` and player AutoMix indicator integrated into `Настройки микса` (`SettingsView.svelte` & `EqualizerPanel.svelte`). Technical diagnostics and experimental toggles consolidated into collapsible `Для разработчиков` at the end of `Дополнительно` (closed by default, zero hidden diagnostic DOM).
- **Visual Transition Sync**: 60fps cover crossfade, dynamic palette interpolation, midpoint metadata swap, and incoming progress bar sync driven by Rust `AudioClock`.
- **Performance & Tray**: Offscreen tab unmounting, bounded artwork/palette caches, WebView2 `LOW` memory target in tray without suspending Native Rust audio, SMTC + autostart (`HKCU\...\Run\Flowly`).
- **CI & OTA**: `.github/workflows/release.yml` runs `publish-windows` first and sequential `publish-macos` (`needs: publish-windows`, `continue-on-error: true`), signing artifacts with `F41C9C02FEEAB90A` and publishing `latest.json`.
