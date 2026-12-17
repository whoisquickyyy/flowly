# Flowly iOS — Current State (`ios-dev`)

- **Active Branch:** `ios-dev`
- **Desktop Sync Source:** `v0.1.22` (`95e4f66`), Agent Infrastructure (`facc7d0`), targeted fixes `095ad55`, `26f96c1`, `0079efc`, `f4a4ae9`
- **Wave Reliability Sync:** `0fc083c` (PC 5.2–5.4.3 + Wave Session Recorder)
- **Target Device:** Physical `iPhone 812` (iPhone 12, `arm64`, Wi-Fi). Simulator unused.

## Verified Baseline
- **Phase 13E Accepted (`b524d2d`):** Desktop Legacy DSP `v0.1.22` sync (`Muffle`, `Rise`, `Bass Swap`, `Bass Cut`, `Filter Cut`, `Smooth Fade`, `pow(..., 1.15)` equal-power curves, exponential filter sweeps, `resetDeckDsp`, Eco/Thermal protection). Rust tests: **108/108 passing**. Deferred Legacy FX: `Vinyl Brake`, `Tape Whoosh`, `Clean Whip`, `Echo Tail`.
- **Phase 14A Complete (`3f6ae53`):** `progressive_stream.rs` + `StreamCacheWriter` in `track_cache.rs` + updated [IOS_PROGRESSIVE_STREAMING_PLAN.md](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/docs/plans/IOS_PROGRESSIVE_STREAMING_PLAN.md). Rust tests: **110/110 passing**.
- **Phase 14B Accepted Preliminarily (`890ebba`):** Progressive Streaming Playback Integration — lock-free SPSC `Box<[AtomicU32]>` ring buffer + `flowly_stream_pull_pcm` C ABI connected to `AVAudioSourceNode` in `AudioEngineManager.swift`, `PlayerStore`, `AudioCacheV2` atomic commit observer, `AnalysisV2`, UNCUT, and `ProgressiveStreamDiagnosticsSnapshot` in `PerformanceLabView`.
- **Phase 14C Complete (`a51db58`):** Progressive seek before `cache_committed`, HTTP Range network recovery, adaptive buffering, early Lossless/Hi-Res metadata detection, progressive incoming deck for AutoMix. Rust tests: **112/112 passing**.
- **Phase 14D Complete (`00669f8`):** Performance Lab 2.0 (4 tabs, Basic/Advanced, 1 Hz sparklines, TXT/JSON export, Glass/Classic/Adaptive).
- **Phase 14E Complete (`cfce21e`):** Background Resume & Video Shots Reliability.
- **Phase 14G Complete (`1a6a975`):** Rotor 2.0 Feedback & Favorites Synchronization (iOS + Desktop).
- **Phase 14H Complete (`bbb2b67` — Consistent Cold Start Performance):**
  - **Cancellable Rust Preloads:** Added `resolve_and_cache_track_for_preload` (`tokio::select!` on `Notify`), `cancel_preload_download`, and `cancel_all_preload_downloads` so cancelled preloads immediately release `AudioCacheV2.key_lock` and network bandwidth.
  - **120 ms Preload Cap:** `PlayerStore.playTrack` bounds `in_flight_preload` wait to `120 ms` (when `progressiveStreamingEnabled && !useCrossfade`) before cancelling and starting `startProgressiveStream` immediately.
  - **Stage Breakdown & Launch History:** `FfiProgressiveStreamInfo` exposes `probe_ms`, `first_pcm_ms`, `buffer_ready_ms`; `PerformanceCoordinator` records `TrackLaunchRecord` (last 20 launches + median/p95/max by launch type) in `PerformanceLabView`.
  - **25-Track Benchmark:** `benchmark_25_tracks_cold_start_and_preload_cancellation` (`underruns = 0`): `cold_mp3` median `42.0ms`, `cold_flac` median `66.8ms`, `uncut` median `46.9ms`, `ugc` median `45.4ms`, `cancelled_preload` median `45.2ms`, `cached` median `0.3ms`.
  - Rust tests: **116/116 passing**; iOS build & deploy to `iPhone 812` succeeded (`2m 31s`).
- **Phase 14I Complete (`7f74f8a` — Seamless Handoff & Progressive Seek Reliability):**
  - `AudioEngineManager.playProgressiveStream` crossfade support + `seekBaseSec`/`seekGeneration`/`isBufferingSeek` + `HandoffAndSeekDiagnosticsSnapshot`.
- **Phase 14J Complete (FLAC Probe & Handoff Reliability):**
  - **FLAC Probe Fix (`progressive_stream.rs`):** Configured `MetadataOptions { limit_metadata_bytes: 64 KB, limit_visual_bytes: 0 }` and allowed `ProgressiveByteSource::read` to fetch a `256 KB` HTTP `Range` (`206 Partial Content`) window when skipping large metadata blocks (`read_pos >= downloaded_end + 32 KB` with `accept_ranges` + `recovery`), eliminating 615–2739 ms blocking waits on embedded FLAC `PICTURE` blocks during `probe()`.
  - **AutoMix `stateCodePtr` & `use_crossfade` Fix (`AudioEngineManager.swift`, `PlayerStore.swift`):** Fixed `makeProgressiveStream` initializing `stateCodePtr` to `0` (which caused all 4 progressive AutoMix transitions in `flowly_perf_full.json` to cancel with `state=0` while `pausedPtr == 1`), removed stale `use_crossfade` fallback assignment at `PlayerStore.swift:1882`, and added real `handoffGapMs` / `seekLatencyMs` measurements.
  - **Build Provenance (`build.rs`, `lib.rs`, `PerformanceLabView.swift`):** Added `core_build_id()` (`0.1.0-<git_sha>`) and updated `buildIdentifier` to `Phase 14J • rust:<coreBuildId>`.
  - **Verification:** Rust tests **118/118 passing** (`2.21s`, including `large_metadata_skip_uses_http_range_instead_of_blocking_probe`); consolidated `./scripts/dev-ios.sh -j 2` (`Rust Core: 41s`, `Xcode: 44s`, `Install: 7s`) succeeded and launched on `iPhone 812`.
- **Phase 16A Complete (Home UI Polish):**
  - **Artist Photo Backdrop (`ContentView.swift`):** Added a recognizable artist-photo backdrop in `HomeScrollBackdropHost` (`CachedAsyncImage`, soft OLED-black gradient fade, no excessive blur, `scrollAttenuation`), transitioning only when the primary artist changes (`activeBackdropArtistKey`, in-memory `artistPhotoCache` + `artistPhotoMissing`, generation guard `artistPhotoGeneration`), falling back seamlessly to `AtmosphereBackground` when unavailable, and adapting opacity/transitions for `Glass`, `Classic`, `Eco`, and `Reduce Motion`.
  - **Cleaner Header & Hero (`HomeView.headerBar`, `AtmospherePlaybackHero`):** Consolidated Connect + Equalizer into a compact `•••` `Menu` (preserving active Connect green indicator, no Settings duplication), and moved non-Wave collection pills (`Smart Mix` / `Shuffle` / `Original`, `Repeat`, `К источнику`) into a Hero `•••` `Menu` showing active states with checkmarks while preserving Hero composition, moods, typography, tab bar, and mini-player.
  - **Verification:** Swift-only `./scripts/dev-ios.sh -j 2` build & deploy to `iPhone 812` succeeded (`28s`: Xcode `14s`, Install `12s`, Launch `1s`, Rust Core cached).
- **Phase 16A.1 & 16A.2 Complete (Home Polish Refinements & Personal Sections):**
  - **Visual Refinements (`36fd84b`):** Right-aligned artist backdrop with left+bottom masks (no gray veil or seam), `#BEBFC2` secondary text, `slider.horizontal.3` header icon, and active tab bar tinted to `effectiveAccentColor`.
  - **Personal Home Sections (`PlayerStore.swift`, `ContentView.swift`):** Added account-scoped real play tracking (`trackPlayCounts`, `trackLastPlayedAt`, `artistPlayCounts`) powering **«На репите»** (hidden until ≥3 repeated tracks), **«Твои артисты»** (listening history + play counts), **«Твой вайб»** (real Rotor mood cards), **«Новое от твоих артистов»** (lazy 6h-cached releases from top 3 history artists), and **«Давно не слушал»** (older liked tracks unplayed >14 days). Verified `./scripts/dev-ios.sh -j 2` on `iPhone 812` (`1m 05s`, Rust Core cached).
- **Phase 16B Complete (Library Editorial 2.0):**
  - **Redesigned Library Composition (`LibraryView.swift`):** Replaced the primary playlist grid with an editorial layout: Header («Медиатека», search, create local playlist `+`, section order/visibility customization `slider.horizontal.3`), Hero card **«Всё, что любишь»** (dynamic gradient, count, Play/Shuffle/Offline), compact **«История»** & **«Офлайн»** cards, and customizable sections (**«Недавно добавленные»**, **«Твои артисты»** via `historyBasedArtists`, **«Плейлисты»** collages, **«Альбомы»** hidden when empty).
  - **Full Section Views:** Added «Все» detail views (`LibraryHistoryDetailView`, `LibraryOfflineDetailView`, `LibraryArtistsDetailView`, `LibraryPlaylistsDetailView`, `LibraryAlbumsDetailView`) with search, sort, list/grid toggle, and context menus, plus `LibraryCustomizeSheet` persisted in `UserDefaults`.
  - **Verification:** Swift-only `./scripts/dev-ios.sh -j 2` build & deploy to `iPhone 812` succeeded (`53s`: Xcode `46s`, Install `4s`, Launch `1s`, Rust Core cached).
- **Phase 16C Complete (Now Playing Extended View):**
  - **Vertically Scrollable FullPlayer (`FullPlayerView.swift`):** Preserved the exact first screen (`minHeight: geo.size.height`), horizontal track swipe gestures, and vertical dismiss ONLY at top edge (`scrollOffsetY >= -4`) + top handle/close button.
  - **Sticky Playback Pill & Extended Sections:** Added compact sticky playback controls when scrolled below transport (`-scrollOffsetY > 360`), plus lazy-loaded lower sections with in-memory `cachedArtistInfos`: **«Об исполнителе»** (photo, name, monthly listeners, genres, profile button), **«Твоя история с артистом»** (real plays, liked count, personal top rank), **«Ещё от артиста»** (popular tracks + releases strip), and **«О треке»** (album, artist, duration, audio format, UNCUT). Unavailable fields (biography, credits, artist listening time) are cleanly hidden.
  - **Verification:** Swift-only `./scripts/dev-ios.sh -j 2` build & deploy to `iPhone 812` succeeded (`34s`: Xcode `29s`, Install `4s`, Rust Core cached).
- **Physical Device Acceptance (`iPhone 812`, iPhone 12):** **iOS Playback Reliability ACCEPTED (6/6 manual checks passed)** — includes **Silent Handoff Fix** (`13a0d8d`) and **Network Performance Fix** (`7ac6014`, `4c30cfd`).
- iOS consolidated build & install (`./scripts/dev-ios.sh -j 2`): `** BUILD SUCCEEDED **`, deployed to `iPhone 812` in 23s (`Xcode: 18s`, `Install: 4s`, Rust Core cached).
- **Silent Handoff After AutoMix Fix:**
  - `AudioEngineManager.swift`: uses `at: nil` immediate segment scheduling when lead time `<= 100ms` (prevents `AVAudioPlayerNode` silently dropping segments on tight `hostTime`), adds a 350ms post-handoff render watchdog (`sampleTime` progress check + automatic reschedule recovery), and adds a background-safe `DispatchSource`/GCD backup completion at `mixDur + 0.30s` so `incomingMixer.outputVolume` always reaches `inGain` even if `RunLoop.main` `Timer` is coalesced when locked.
- **Network Baseline Verified (working network, no VPN issue):**
  - `api.music.yandex.net` (`h1`): `dns=4ms`, `connect=28ms`, `tls=69ms`, `ttfb=94ms`.
  - `storage.mds.yandex.net` (`h1`): `dns=54ms`, `connect=78ms`, `tls=102ms`, `ttfb=123ms`.
- Accepted iOS subsystems preserved: Atmosphere Glass/Classic/Adaptive, Eco Mode, Lyrics V2, UNCUT, My Wave / Rotor 2.0, Smart Preload 2.0, Loudness Normalization, Smart Mix 2.0, Playlist Mix, AutoMix Live, Performance Lab, Network Diagnostics.
- **Desktop Legacy DSP v0.1.22 Sync:**
  - `AudioEngineManager.swift` & `transition_planner/offline_render.rs`: synced `Muffle`, `Rise`, `Bass Swap`, `Bass Cut`, `Filter Cut`, `Smooth Fade` (`pow(..., 1.15)` equal-power gains + exponential frequency sweeps), `resetDeckDsp` on handoff/seek/skip/cancel, Eco/Thermal simplification (`Smooth Fade (Eco)`), and exact `executedDspPreset` diagnostics in `PerformanceLabView`.

## Completed in Desktop v0.1.22 Sync
- **Phase 0:** `.agents/rules/flowly-ios-efficiency.md` (`trigger: always_on`), `docs/PROJECT_MAP.md`, `docs/CURRENT_STATE.md`, `scripts/diag-summary.sh`.
- **Smart Queue / Timeline (`smart_queue/`):** `AccountRecentHistory` / `RecentPlayEntry`, `decaying_track_repeat_penalty`, decaying artist diversity penalty, `AdaptiveWindowQuota`, `pick_unexplored_candidate_index`, `plan_smart_queue_chain`, near-tie seeded randomization, `protect_next_entry`, `reconcile_queue_order`, `jump_to_track_id`, `append_paginated_tracks`, `remove_track_id` (preserving iOS `playlist_mix.rs` & `tempo_first`).
- **Yandex UGC & AudioCacheV2:** UUID UGC skips pointless lossless FLAC request, `direct: true` stream URL handling, 4 KB header scan (`detect_audio_ext` / `read_audio_header_ext`) for padded MP3/Ogg/WAV, ref-counted `protect_path` / `unprotect_path`.
- **UNCUT & AnalysisV2:** `effectiveAnalysisKey` isolates UNCUT vs original audio in `TrackAnalyzer.shared` without breaking canonical `trackId` MusicIndex coverage; `resolvedPathCache` cleared when `censorBypassEnabled` toggles; real `AnalysisV2DiagnosticsSnapshot` counters (`requested`, `pending`, `completed`, `failed`, `cacheHits`).
- **AutoMix Lifecycle & Stall Fix:** `onApproachingEnd` handles `.idle`/`.cancelled` alongside `.fallback`; `scheduleShadowTransitionPlanIfPossible` protects active `.mixing`/`.scheduled` plans and preserves valid `pending` cue; `AudioEngineManager` verifies `engine.isRunning` + `incomingNode.isPlaying` before stopping `outgoingNode`, restarts `positionTimer` at handoff, records `executedDspPreset` and `PlaybackStallDiagnosticsSnapshot`.

## Pending Physical-Device Verification (2–3 min)
1. Cold-start (uncached) track playback via Progressive Streaming (`AVAudioSourceNode (live)` in Performance Lab, TTFA ~400–700 ms on good network, `underrunCount = 0`), immediate Lossless/Hi-Res badge before download finishes.
2. Progressive seek BEFORE `cache_committed`: verify accurate jump & clock sync (and no false jump if server rejects `Range`).
3. Network drop / Wi-Fi ↔ LTE switch mid-stream: verify seamless recovery (`retriesCount`) and `cache_committed = Yes`.
4. AutoMix into an uncached progressive incoming track + cached/offline `AVAudioFile` fallback, Phase 13E DSP, UNCUT, background playback & Bluetooth.

## Backlog (Do Not Expand Scope)
- Desktop & Android ports are handled separately on `main`.
- Translation improvements and expanded word-sync deferred to a dedicated phase.
