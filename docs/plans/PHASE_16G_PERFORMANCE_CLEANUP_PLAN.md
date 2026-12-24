# Phase 16G — Performance & Architecture Cleanup Plan

> **Baseline:** Git HEAD `7d69299` + Phase 16D/16E uncommitted iOS changes (`ios-dev`).
> **Baseline Metrics (`flowly_perf_full 4.json`):** `cold_flac` TTFA `2146 ms` (`url=667`, `ttfb=563`, `probe=845`, `render=3`), `cached AAC` TTFA `2503 ms` (`render=411 ms`, `prep_wait`), `AutoMix` `handoffGapMs=55.8 ms`, `underrunCount=0`.
> **Baseline Tests:** `AutoMixTransitionCoordinatorTests` `4/4 passed`, `flowly-core` `120/120 passed`.

## Scope
- `ios-dev` only (`crates/flowly-core/`, `ios/Flowly/`). Do NOT modify Desktop (`src-tauri/`, `src/`) or Android.
- Preserve TimePitch, DSP quality, AutoMix algorithms, design, FLAC, UNCUT, auth, Together, background playback.

## Tasks
1. **P0 — Core & Startup (`crates/flowly-core/src/lib.rs`, `network/doh.rs`, `PlayerStore.swift`, `FlowlyApp.swift`, `PerformanceLabView.swift`):**
   - Add lock-free `cached_quality: AtomicU8` and `cached_scope: std::sync::RwLock<String>` on `FlowlyCore` synced on `set_yandex_token`, `set_yandex_credentials`, `set_audio_quality`, `logout`; `is_track_cached` and `set_audio_quality` never block on `tokio::sync::RwLock<YandexMusicProvider>`.
   - Release `self.yandex.write()` before network `.await` in `wave_report_play` (or use `prepare_play_report_request_full` + `send_prepared_post`).
   - Remove automatic `benchmarkDnsAb()` from `PlayerStore.setupCoreAsync`; make `benchmark_dns_ab()` use an isolated `Client` with custom `Resolve` per mode (no global `set_dns_order_mode` mutation) and expose manual trigger in `PerformanceLabView`.
   - Defer `warmCensorCache()` and `connectService.startBrowsing()` until after first home render (`markFirstHomeRendered`).
2. **P1 — Audio & Rendering (`AudioEngineManager.swift`, `PlayerStore.swift`, `AtmosphereEngine.swift`):**
   - Pre-warm `AudioEngineManager.ensureGraphConfigured()` safely on `@MainActor` after `isInitialRestoreReady`.
   - Open `AVAudioFile(forReading:)` + `AudioStreamDetails.inspect` off `@MainActor` (`Task.detached`) before `playLocalFile` when `preparedDeck` misses.
   - Optimize `AtmosphereLightWaves` (`AtmosphereEngine.swift`): use `drawingGroup(opaque: false)` / reduce redundant offscreen passes without visual degradation.
3. **P2 — Memory & Cleanup (`PlayerStore.swift`, `ContentView.swift`, `FullPlayerView.swift`, `crates/flowly-core/Cargo.toml`, `lib.rs`, `progressive_stream.rs`):**
   - Coalesce/debounce `saveState()` (450 ms) with `saveStateGeneration` stale-write protection and immediate flush on `scenePhase == .inactive` / `.background`.
   - Move `artistPhotoCache` and `cachedArtistInfos` to bounded LRU caches (`NSCache` / capped dict).
   - Remove unused `tokio-tungstenite` from `crates/flowly-core/Cargo.toml`, unused `track_cache: TrackCache` field from `FlowlyCore`, and unused `MetadataOptions` import / `last_ttfb_ms` / `last_dl_ms` assignments.
