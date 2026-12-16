# Flowly iOS — Project Map

Compact map of `ios-dev` (Rust Core + UniFFI + iOS SwiftUI). Do not overwrite with Desktop-only maps.

## 1. Shared Rust Core (`crates/flowly-core/src/`)
- `lib.rs`: `FlowlyCore` UniFFI object, `FfiTrack`, `FfiWaveBatch`, `FfiPostReportResult`, `FfiSmartQueue*`, `FfiAudioAnalysisV2`, `FfiTransitionPlan`, `wave_recorder_*`.
- `providers/yandex.rs`: `YandexMusicProvider`, Rotor session/batches, `iso8601_utc_now()`, `new_play_id()`, `prepare_play_report_request_full`, `send_prepared_post`, `export_wave_history` / `restore_wave_history`, UGC/download-info/stream URL resolution.
- `track_cache.rs`: `AudioCacheV2` (atomic writes, LRU eviction, format detection, account-scoped keys), `TrackCache`.
- `audio_analyzer.rs`: `AudioAnalyzerEngine` / `AudioAnalysisV2` (BPM, beat grid, downbeats, Camelot key, EBU R128 LUFS, sample peak, waveform, energy).
- `transition_planner.rs`: `TransitionPlannerEngine` / `TransitionPlan` (BeatBlend, PhraseMix, BassSwap, EnergyMatch, SmoothFade, Gapless, Manual).
- `smart_queue/`: `queue_engine.rs`, `timeline.rs`, `shuffle.rs`, `compatibility.rs`, `playlist_mix.rs`, `models.rs`.
- `lyrics_v2/`: `LyricsEngine`, LRCLIB / Yandex / KuGou / LrcRed / BiniLyrics / LyricsPlus / BetterLyrics.
- `wave_recorder.rs`: `WaveSessionRecorder` (disabled by default, 10 MB cap, secret scrubbing, JSON/TXT export).

## 2. iOS App (`ios/Flowly/Flowly/Flowly/`)
- `flowly_core.swift`: Auto-generated UniFFI Swift bindings (updated by `scripts/dev-ios.sh`).
- `App/PlayerStore.swift`: Playback orchestration, queue/Smart Mix/Shuffle/Playlist Mix, Wave Rotor continuation & `NWPathMonitor` recovery, UNCUT effective audio resolution, Lyrics V2, `/plays` & `/feedback` reporting.
- `App/PerformanceCoordinator.swift`: CPU/RAM/thermal/cadence/hitches, `WaveDiagnostics`, `SmartQueueDiagnostics`, `AutoMixExecutionDiagnostics`, diagnostic session export.
- `App/TransitionStore.swift`: Custom user transitions & overrides.
- `Audio/AudioEngineManager.swift`: Dual-deck `AVAudioEngine` (Deck A/B `AVAudioPlayerNode` + DSP EQ/Rate/Gain, sample-accurate scheduling, AutoMix 2.0 execution, loudness normalization, interruptions/routes).
- `Audio/TrackAnalyzer.swift`: Coordinates `AudioAnalyzerEngine` analysis, `AudioCacheV2` lookup, and `MusicIndex` / `TrackAnalysisStore`.
- `UI/`: `ContentView.swift`, `FullPlayerView.swift`, `LyricsView.swift`, `LibraryView.swift`, `SettingsView.swift`, `PerformanceLabView.swift`, `AtmosphereEngine.swift`, `AtmosphereComponents.swift`.

## 3. Scripts
- `scripts/dev-ios.sh -j 2`: Incremental `aarch64-apple-ios` Rust + UniFFI + Xcode Debug build, install & launch on `iPhone 812` over Wi-Fi.
- `scripts/diag-summary.sh`: Compact macOS summary of exported Flowly diagnostic JSONs, Wave Session Recorder logs, and SSD space.
