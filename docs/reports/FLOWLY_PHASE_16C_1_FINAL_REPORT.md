# Flowly Phase 16C.1 — Final Report: Performance & Visual Refinement

- **Branch:** `ios-dev` (preserving Phase 16C checkpoint `5df763b`; `main` untouched)
- **Target Device:** Physical `iPhone 812` (iPhone 12, `arm64`, Wi-Fi)
- **Build Identifier:** `Phase 16C.1 • rust:<coreBuildId>` ([PerformanceLabView.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/UI/PerformanceLabView.swift))

## 1. Root Causes of 16C Regression (38.1 Hz / 226 Hitches / 65.7% CPU)
1. **Per-frame `FullPlayerView.body` Invalidation:** `scrollOffsetY` (`@State CGFloat`) updated on every scroll frame via `atmosphereScrollTracking($scrollOffsetY)`, forcing SwiftUI to re-evaluate the entire `FullPlayerView.body` (including `GeometryReader`, `artworkCard`, `PlayerScrubberSection`, and `extendedNowPlayingContent`) up to 60 times/sec.
2. **Full-Library Scan Inside `body`:** `extendedNowPlayingContent` filtered all `playerStore.likedTracks` (3,000+ tracks with `splitArtists`) and recomputed `historyBasedArtists(limit: 50)` inside `body` on every scroll frame and playback tick.
3. **Gesture Conflict & Sticky Artwork Reset:** `UIScrollView`'s pan gesture intercepted downward dismiss drags on the first screen, and `stickyPlaybackPill` bypassed `playerStore.currentArtwork`.

## 2. Implemented Fixes
- **P0 Performance & Gestures ([FullPlayerView.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/UI/FullPlayerView.swift)):**
  - Replaced continuous `scrollOffsetY` `@State` with threshold booleans (`isAtTopOfScroll`, `showStickyControls`) updated inside `.onPreferenceChange(AtmosphereScrollOffsetKey.self)` only when crossing `y = -6` / `-360`.
  - Extracted `FullPlayerExtendedSection` (zero `AudioEngineManager` observation) consuming precomputed `ExtendedArtistStats` calculated once per artist on a `.utility` task.
  - Switched `FullPlayerView` dismiss drag to `.simultaneousGesture` gated on `isAtTopOfScroll`, preserving horizontal artwork swipes, `ScrollView` scrolling, and `playerStore.currentArtwork` in `stickyPlaybackPill`.
- **P1 Shared Polish ([DesignTokens.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/UI/DesignTokens.swift), [ArtistView.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/UI/ArtistView.swift)):**
  - Added `ArtistFramingStore` + `FramedArtistImage` (`Vision` `VNDetectFaceRectanglesRequest` async face-aware alignment) shared across Home, Extended Player, and `ArtistDetailView`.
  - Added `FlowlyFormatters` (space-grouped numbers, Russian pluralization, ungrouped year `2026`, localized genres), removed double padding on the artist card, and labeled personal stats `"По локальной истории Flowly"`.
- **P2 Home & Library ([ContentView.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/UI/ContentView.swift), [LibraryView.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/UI/LibraryView.swift)):**
  - Swapped Home Hero to show track title in large Flowly serif and `artist · source` below.
  - Replaced Library Hero collage/rainbow gradient with a restrained accent/monochrome Hero card.
  - Hid Library «Альбомы» because `FlowlyCoreProtocol` does not yet expose a user saved-albums API (not substituted with artist releases).

## 3. Verification Status
- **Build & Deploy:** `./scripts/dev-ios.sh -j 2` (Swift-only, Rust Core cached) → `** BUILD SUCCEEDED **`, installed and launched on `iPhone 812` in `56s` (`Xcode: 50s`, `Install: 4s`, `Launch: 1s`).
- **Physical Profiling:** Pending interactive test on `iPhone 812` (cadence ~60 Hz, hitches, dismiss gesture, sticky bar, and artwork stability); performance is **not** declared accepted until verified on device.
