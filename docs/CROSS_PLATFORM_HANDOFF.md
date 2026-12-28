# Flowly — Cross-Platform Handoff (`ios-dev` → Windows & Android)

**Source Branch:** `ios-dev` (Mac)  
**Desktop / Android Base:** `main` (untouched on `ios-dev`)  
**Goal:** Give the Windows/Android agent full context and exact Rust Core + Swift reference paths without re-auditing the repository.

---

## 1. Architecture & Current State
Flowly uses a shared **Rust Core** (`crates/flowly-core/`) exposed to iOS via **UniFFI** (`flowly_core.swift` / `FlowlyCore.xcframework`) and a native **SwiftUI** client (`ios/Flowly/Flowly/Flowly/`).
- **Networking, Auth, Caching, Audio Analysis, Transition Planning, Smart Queue, Progressive Streaming, Lyrics V2, and Offline Pre-render** live in shared Rust Core (`crates/flowly-core/src/`).
- **UI, Dual-Deck Audio Playback, System Integration, and Performance Telemetry** live in Swift (`ios/Flowly/Flowly/Flowly/`).

---

## 2. Design System, OLED, Classic / Liquid Glass / Eco & Atmosphere
- **Tokens & Typography (`UI/DesignTokens.swift`, `UI/AtmosphereComponents.swift`):** Pure OLED black (`#000000`) canvas, dynamic accent color extracted from artwork, editorial serif headings (`AtmosphereTypography`), clean sans-serif body/metadata, 44×44 pt hit targets, Russian UI localization.
- **Visual Modes (`PerformanceCoordinator.swift`, `UI/AtmosphereEngine.swift`):**
  - `Liquid Glass` (translucent surfaces, dynamic atmosphere)
  - `Classic` (solid OLED cards, zero heavy blur)
  - `Eco` (reduced animations/visuals; **strictly decoupled** from audio/DSP/preload quality — see §7).

---

## 3. Home, Library, Player, Artist Profile 2.0, Albums & Playlists 2.0
- **Home (`UI/ContentView.swift`, `App/HomeSnapshotCache.swift`):** Fast cached snapshot startup, right-aligned artist photo backdrop (`HomeScrollBackdropHost`), personal sections (*«На репите»*, *«Твои артисты»*, *«Твой вайб»*, *«Новое от твоих артистов»*, *«Давно не слушал»*).
- **Player (`UI/FullPlayerView.swift`, `UI/LyricsView.swift`):** Isolated playback progress updates, SongDNA & transition timeline indicator, Lyrics V2 overlay, Videoshots animated artwork.
- **Artist Profile 2.0 (`UI/ArtistView.swift`, `App/ArtistProfileSupport.swift`):** Edge-to-edge hero with adaptive face framing, monthly listeners, Play/Shuffle/Subscribe (synced with Yandex API), latest release, popular tracks, shared personal listening history, filterable discography + All Releases, ID-based collaborations, bio, similar artists, bounded `ArtistProfileCache`.
- **Albums & Playlists 2.0 (`UI/LibraryView.swift`, `UI/ArtistView.swift`, `UI/CollectionComponents.swift`, `App/CollectionSupport.swift`):** Shared `CollectionHero`, `CollectionActionBar`, `CollectionTrackRow`, `CollectionTrackEntryBuilder` (stable `<trackId>#<occurrence>` IDs supporting duplicates), off-MainActor search & sort with LRU cache (`CollectionFilterResultCache`), multi-disc albums, Yandex playlist sync with revision conflict handling, and bespoke OLED Loved Tracks hero.
- **Track Availability (`models.rs`, `providers/yandex.rs`, `lib.rs`, `PlayerStore.swift`, `LibraryView.swift`, `ArtistView.swift`):** Hides unavailable/deleted tracks (`available == false` or `error` in Yandex JSON) in playlists, liked tracks, albums, search, queue, Shuffle, AutoMix, and preload without mutating server playlists and without extra per-track network requests; preserves local offline/cached copies and UNCUT versions; distinguishes permanent unavailability from transient network errors.

---

## 4. Lyrics V2, SongDNA & Videoshots
- **Lyrics V2 (`crates/flowly-core/src/lyrics_v2/`, `UI/LyricsView.swift`):** Multi-provider pipeline (Yandex, LRCLIB, KuGou, LrcRed, BiniLyrics, LyricsPlus, BetterLyrics) with LRC/TTML word-sync & line-sync, request deduplication, per-track user offset persistence, and explicit instrumental/not-found/temporary-failure states.
- **SongDNA & Videoshots (`Audio/TrackAnalyzer.swift`, `Audio/NowPlayingService.swift`, `UI/FullPlayerView.swift`):** BPM, Camelot key, energy curve, structure phrases displayed in player/Mix Studio; animated `backgroundVideoUri` artwork with memory-safe release.

---

## 5. Audio Engine, Progressive Streaming, Caching, UNCUT & UGC
- **Dual-Deck Engine (`Audio/AudioEngineManager.swift`):** `AVAudioEngine` with `deckA`/`deckB` (`AVAudioPlayerNode` + `AVAudioSourceNode`), per-deck `varispeedA/B`, `pitchA/B`, `delayA/B`, `eqA/eqB`, `mixerA/B` → `preamp` → `eq` → `reverb` → `limiter`.
- **Progressive Streaming (`crates/flowly-core/src/progressive_stream.rs`, `lib.rs`):** Lock-free SPSC ring buffer + Symphonia streaming decoder with HTTP `Range` (`206`) seek/metadata skip (`limit_metadata_bytes: 64 KB`, `limit_visual_bytes: 0`), network drop recovery, `90s` `pool_idle_timeout`, System DNS First, and `seek_and_prebuffer_progressive_cue` for mid-track progressive DJ entry.
- **Caching, UNCUT & UGC (`crates/flowly-core/src/track_cache.rs`, `lib.rs`, `PlayerStore.swift`):** `AudioCacheV2` with atomic `.tmp` writes, bounded LRU eviction, account/quality/UNCUT cache scope isolation (`effectiveAnalysisKey`), background `censor_map` resolution (`resolve_clean_track_id`), and Lossless FLAC priority.

---

## 6. AnalysisV2, TransitionRecipe, AutoMix 2.0, DSP, Pre-render & Mix Studio 2.0
- **AnalysisV2 (`crates/flowly-core/src/audio_analyzer/`):** Schema v4 with lazy cache migration; BPM, half/double disambiguation, beat grid, downbeats, Camelot key, EBU R128 LUFS, multi-LOD waveforms, energy curve, heuristic music structure phrases (intro/outro/verse/chorus/buildup/drop/vocal density/repetition + confidence).
- **Transition Planner & Adaptive DJ Timeline (`crates/flowly-core/src/transition_planner/`):**
  - 3 timeline modes: `Classic`, `Intelligent`, `DjMix` (supports middle-to-middle cue pairs: `ChorusSwap`, `MidTrackBlend`, `DropSwap`, `InstrumentalBridge`, `PhraseCut`, `EnergyLift`, `LoopBridge`).
  - `TransitionRecipe` layers: gain profile, bass swap/EQ, filter sweep, tempo sync/pitch lock, bounded `BeatLoop`, `VocalPocket`, `EchoOut`, `ReverbWash`, `VinylBrake`, `TapeWhoosh`, `CleanWhip`.
  - Recent-transition variety tie-breaking (`recent_fx` in `TransitionPlannerEngine`) and calibrated thresholds so `EchoTail` only triggers on real big energy drops (`< -0.22`) and confident key clashes (`key_confidence >= 0.55`) prefer clean `BassCut`/`CleanWhip`.
- **DSP Isolation & Quality (`offline_render.rs`, `AudioEngineManager.swift`):**
  - Per-deck `delayA`/`delayB` isolates `EchoOut` to the outgoing deck (incoming deck stays 100% dry) with BPM-adapted divisions (`1/4` / `dotted 1/8` / `1/8`), HP sweep (`140 -> 1400 Hz`), `28%` bell wet (`<= 34%` in Preview), `3400 Hz` feedback LP, and smooth post-handoff `outgoingMixer` tail decay.
  - Lighter `ReverbWash` (`<= 18%`), late-half `VinylBrake` (`1.0 -> 0.42` for `u >= 0.50`), shared baked DSP frames across Real-time, Pre-render, and Mix Studio Preview.
- **Hybrid Pre-render (`prerender_cache.rs`, `offline_render.rs`):** Experimental `render_composite_transition_stereo` + bounded LRU `TransitionPreRenderCache` (16 entries / 48 MB), generation-safe cancellation, zero-wait fallback to Real-time AutoMix.
- **Mix Studio 2.0 (`App/TransitionStore.swift`, `App/MixStudioSupport.swift`, `UI/MixStudioView.swift`):** Non-destructive isolated Preview & Loop Preview, dual waveforms + beat grid, manual cue/duration/preset/BeatSync editing, per-playlist-entry rule persistence (duplicate-safe).

---

## 7. Optimizations, Fixed Regressions & Performance Lab 2.0
- **Audio Independence (`PerformanceCoordinator.swift`, `PlayerStore.swift`, `AudioEngineManager.swift`):** `Eco`/`Thermal`/`LPM` only simplify UI visuals/secondary prefetch, never DSP, BeatSync, priority preload, or `AnalysisV2`.
- **Reliability Fixes:** Fixed `AutoMix` silent playback regression (`outgoingMixer` / `scheduleEchoTailDecay` / `stateCodePtr`), `SmoothFade` over-fallback (`effectiveAnalysisKey` + calibrated thresholds), `EchoTail` over-selection & master-bus smearing, `MainActor` hitches (moved `getCachedAudioAnalysis` & `planTransition` off `MainActor`, doubled `TrackAnalyzer` streaming buffer to `131_072`), stale `autoMixExecutionDiagnostics` snapshots, and `build.rs` `.git/refs/heads/...` tracking.
- **Performance Lab 2.0 (`UI/PerformanceLabView.swift`, `App/PerformanceCoordinator.swift`):** 4-tab live telemetry, 1 Hz sparklines, `transitionHistory` (last 30 transitions with `requestedRecipe`, `executedRecipe`, cue points, confidence, `fallbackReason`, `cancelReason`), `launchHistory`, TXT/JSON export.

---

## 8. Shared Rust Modules vs Platform-Specific Code
| Layer | Location | Reusable on Windows / Android? |
|---|---|---|
| Rust Core (API, Cache, Streaming, AnalysisV2, Planner, SmartQueue, LyricsV2, Pre-render, WaveRecorder) | `crates/flowly-core/src/` | **Yes — 100% shared** |
| UniFFI Bindings | `crates/flowly-core/src/lib.rs` (Swift/Kotlin/etc.) | **Yes** (Tauri uses Rust directly; Android uses UniFFI Kotlin) |
| iOS Audio Engine & Analyzer Driver | `ios/Flowly/Flowly/Flowly/Audio/` | **Reference only** (Swift `AVAudioEngine` → port patterns to Windows WASAPI/cpal & Android Oboe/ExoPlayer) |
| iOS State & Diagnostics | `ios/Flowly/Flowly/Flowly/App/` | **Reference only** (architecture & rules to mirror in TS/Rust/Kotlin) |
| iOS UI | `ios/Flowly/Flowly/Flowly/UI/` | **Reference only** (design & UX spec for Desktop React/Tauri & Android Compose) |

---

## 9. Key Commits on `ios-dev` to Port (`7d69299..HEAD`)
- `db71f74`: Phase 18A–18C Advanced Audio DSP (`VinylBrake`, `TapeWhoosh`, `CleanWhip`, `EchoTail`).
- `d846c40`: Phase 18D–18E Music Structure Analysis v4 & Intelligent DJ AutoMix (`TransitionRecipe`).
- `273b9eb`: AutoMix silent/muffled handoff regression fix.
- `e4aa768`: Phase 18F Hybrid AutoMix Pre-render + LRU cache.
- `1bc53a1`: Phase 18F.1–18F.2 fast timeline planning & Adaptive DJ Timeline (`Classic`/`Intelligent`/`DjMix`).
- `a5fd32e`: Phase 18F.3 Progressive DJ Mixing (`seek_and_prebuffer_progressive_cue`).
- `4c9a500`: Performance Mode Audio Independence (`Eco`/`Thermal`/`LPM` decoupled from audio).
- `5816a4d`: `SmoothFade` over-fallback fix + `requestedRecipe`/`executedRecipe` diagnostics.
- `4ec8714` + `f4a52de`: `EchoTail` over-selection fix, per-deck `delayA`/`delayB` isolation, `recent_fx` variety tie-break.
- `9972ef1`: `build.rs` SHA fix, `AnalysisV2` buffering speedup, off-MainActor prep, 30-entry `transitionHistory`.
- `515d1ef` + `18d08cd`: Track Availability filtering (`is_available`, `is_track_playable`, `filter_available_tracks`) + UniFFI sync.

---

## 10. Pending Physical Acceptance / Remaining Work
- **Physical Acceptance on `iPhone 812`:**
  - Transition sound quality after per-deck `EchoOut` & recipe rebalancing (`4ec8714`/`f4a52de`).
  - Baseline `flowly_perf_full 6.json` follow-up verification (`analysis_missing`, `prepWaitMs`, UI hitches, `buildIdentifier` = `Phase 18F.3 • rust:<sha>`).
  - Track Availability end-to-end verification in playlists/liked/albums/search/queue (`515d1ef`/`18d08cd`).
- **Phase 18G.0 Rust Core Fixes (ACCEPTED on `iPhone 812`, `f80be4f`, applicable to Desktop/Android):**
  - `transition_planner/planner.rs`: `select_musical_exit_end` validates `raw_tail_skip` within `(4.0..=36.0)` seconds so early `tail_cue_sec` never triggers premature transitions while preserving `DjMix` middle-to-middle cues.
  - `network/doh.rs`, `network/proxy.rs`, `providers/yandex.rs`, `lib.rs`: non-blocking `prepare_network_for_resume`, `DohResolver.refresh_doh_client()`, `NETWORK_GENERATION` + bounded `ConnectionReset` retries, and `shared_direct_client()` in retry closures.
- **Next Milestone (after iPhone acceptance):** **Phase 18G** (multi-genre/BPM acceptance & final telemetry sign-off) and porting Rust Core integrations (`TransitionRecipe`, `DjMix`, `seek_and_prebuffer_progressive_cue`, `filter_available_tracks`) into Desktop (`src-tauri/`, `src/`) and Android.
