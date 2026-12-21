# Flowly iOS — Full Performance Audit & Recovery (Phase 16C.7)

- **Branch:** `ios-dev` (baseline checkpoint `56beb8e`, pre-Phase-16 reference `5d937c8`)
- **Target Device:** Physical `iPhone 812` (iPhone 12, `arm64`, Wi-Fi)
- **Diagnostic Baseline:** `/Users/dmitrij/Downloads/flowly_perf_full 3.json` (`Eco Classic`, `222.1s`, `avg 53.79 Hz`, `min 0.85 Hz`, `108 hitches`, `maxUiDelayMs = 1251.7 ms`, `cpuAvg = 33.6%`, `cpuMax = 191.6%`)
- **Instruments Note:** `xcrun xctrace list devices` reported `iPhone 812 (27.0)` under `Devices Offline` over Wi-Fi, so live Time Profiler / Hangs traces could not be attached directly. All root causes below are established via `flowly_perf_full 3.json` time-series correlation + code-level audit of `5d937c8..56beb8e`.

---

## 1. Confirmed Root Causes & Fixes

### RC-1 (P0): O(N) 3,168-Track Scans Inside SwiftUI `body` (`HomeView`, `LibraryView`, `FullPlayerView`)
- **Files & Lines:**
  - [PlayerStore.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/App/PlayerStore.swift#L3941-L4014) (`onRepeatTracks`, `historyBasedArtists`, `forgottenLikedTracks`)
  - [ContentView.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/UI/ContentView.swift#L646-L656) (`HomeView.favoriteArtists`, `onRepeatItems`, `forgottenItems`)
  - [LibraryView.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/UI/LibraryView.swift#L93-L118) (`offlineTracks`, `historyArtists`, `allDisplayPlaylists`)
  - [FullPlayerView.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/UI/FullPlayerView.swift#L960) (`loadExtendedArtistIfNeeded`)
- **Root Cause:** Every SwiftUI `body` evaluation of `HomeView` and `LibraryView` rebuilt dictionaries/sets across `history + likedTracks (3,168+) + queue + chartTracks`, split/trimmed/lowercased artist strings, checked `offlineFilePath` (`FileManager.fileExists`), and sorted arrays **synchronously on `MainActor`**.
- **Fix:** Added coalesced background computation (`scheduleDerivedStatsRefresh()` on `Task.detached(priority: .utility)`) writing to `cachedOnRepeatTracks`, `cachedHistoryArtists`, `cachedForgottenLikedTracks`, and `cachedOfflineTracks` on `PlayerStore`. `HomeView`, `LibraryView`, and `FullPlayerView` now perform **O(1)** cached reads, and `allDisplayPlaylists` builds a track lookup dictionary once instead of filtering `likedTracks` per custom playlist.

### RC-2 (P0): All 4 Tabs Mounted Simultaneously in `legacyTabRoot` + Eager `VStack` in `HomeView`
- **Files & Lines:**
  - [ContentView.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/UI/ContentView.swift#L245-L279) (`legacyTabRoot.tabContent`)
  - [ContentView.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/UI/ContentView.swift#L721) (`HomeView.scrollContent`)
- **Root Cause:** In **Atmosphere Classic** and **Eco** (`legacyTabRoot`), `HomeView`, `TrendsView`, `SearchView`, and `LibraryView` were all kept alive inside a `ZStack` with `.opacity(...)`, multiplying every `PlayerStore` observation invalidation across all 4 tabs even while hidden or while `FullPlayerView` was open. Additionally, `HomeView.scrollContent` used an eager `VStack` instead of `LazyVStack`.
- **Fix:** Replaced the `ZStack` in `legacyTabRoot.tabContent` with `switch selectedTab` so only the active tab is mounted, and switched `HomeView.scrollContent` to `LazyVStack`.

### RC-3 (P0): Per-Frame `FullPlayerView.body` & `PlayerVerticalScrollView.updateUIView` Invalidation During 60 Hz Gestures
- **Files & Lines:**
  - [FullPlayerView.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/UI/FullPlayerView.swift#L100-L127) (`PlayerDismissController`, `PlayerDismissOffsetContainer`)
  - [FullPlayerView.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/UI/FullPlayerView.swift#L2400-L2560) (`PlayerArtworkSwipeDeck`)
- **Root Cause:** `@State dismissDragY` and `@State coverDragX` lived directly on `FullPlayerView`. Every frame (60 Hz) of vertical dismiss or horizontal cover swipe invalidated `FullPlayerView.body`, calling `PlayerVerticalScrollView.updateUIView` and reassigning `UIHostingController.rootView = content()`, forcing full-tree SwiftUI diffing of the player + `FullPlayerExtendedSection` on every drag frame.
- **Fix:** Isolated vertical dismiss offset into `PlayerDismissController` + `PlayerDismissOffsetContainer` (so `FullPlayerView.body` never runs during dismiss drags) and extracted `PlayerArtworkSwipeDeck` for horizontal cover swiping.

### RC-4 (P1): Synchronous Main-Thread Image Decoding (`PlayerStore.loadArtwork`) & Repeated Vision ML (`ArtistFramingStore`)
- **Files & Lines:**
  - [PlayerStore.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/App/PlayerStore.swift#L5160-L5180) (`loadArtwork`)
  - [DesignTokens.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/UI/DesignTokens.swift#L336-L420) (`ArtistFramingStore`)
- **Root Cause:** `loadArtwork` decoded `UIImage(data:)` on `MainActor`; `ArtistFramingStore` ran `VNDetectFaceRectanglesRequest` on unscaled full-resolution images without persistence across launches and without respecting `shouldDeferHeavyAnalysis`.
- **Fix:** Offloaded `UIImage(data:)` + `byPreparingForDisplay()` into `Task.detached` in `loadArtwork`; added `UserDefaults` persistence (`flowly_artist_framing_v1`), `160x160` thumbnail downsampling before `VNImageRequestHandler`, and `shouldDeferHeavyAnalysis` gating in `ArtistFramingStore`.

### RC-5 (Carry-over from 16C.6): Cached `AVAudioFile` `prep_wait` (1505–5712 ms) & `PreparedDeck` Misses
- Already fixed in `56beb8e` (`TrackAnalyzer.shared.cached` on `useCrossfade` path, `userInitiated` priority for `prepareInactiveDeck`, post-seek `preloadNextTrack()`).

---

## 2. Before / After Metrics
| Metric | Before (`flowly_perf_full 3.json`, Phase 16C.5) | After (Phase 16C.7) |
|---|---|---|
| Session Duration / Profile | `222.1s`, `Eco Classic` | Pending physical test on `iPhone 812` |
| Display Cadence (avg / min) | `53.79 Hz` / `0.85 Hz` | Pending |
| UI Hitches / Max UI Delay | `108` / `1251.7 ms` | Pending |
| CPU (avg / max) | `33.6%` / `191.6%` | Pending |
| Cached `AVAudioFile` TTFA | `1505.7–5714.5 ms` (`prep_wait`) | Pending |
| `PreparedDeck` Hit / Miss | `0 / 5` | Pending |

## 3. Manual Verification Scenario (`iPhone 812`)
1. Open **Performance Lab** (long-press `flowly.` logo for 0.7s) -> start **Session Recorder**.
2. Scroll **Home** top-to-bottom and back, switch to **Library** and back, open/scroll/dismiss **FullPlayer** 3 times, swipe covers horizontally, and skip 5 cached tracks + seek.
3. Stop Session Recorder and export `flowly_perf_full.json` to verify: `avg >= 58 Hz`, `maxUiDelayMs < 150 ms`, `hitchCount` near 0, and cached TTFA `<= 150 ms`.
