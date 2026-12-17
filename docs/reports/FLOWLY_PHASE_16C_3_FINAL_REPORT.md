# Flowly Phase 16C.3 — Final Report: Player Interaction Stability

- **Branch:** `ios-dev` (preserving Phase 16C.1 checkpoint `25ccadc`; `main` untouched)
- **Target Device:** Physical `iPhone 812` (iPhone 12, `arm64`, Wi-Fi)
- **Build Identifier:** `Phase 16C.3 • rust:<coreBuildId>` ([PerformanceLabView.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/UI/PerformanceLabView.swift))

## 1. Root Causes & Fixes

### 1. Artwork Transition Jumps, Flicker & Duplication
- **Root Cause:** `MiniPlayerBar` and `FullPlayerView.artworkCard` both used `.matchedGeometryEffect(id: "playerArtwork")` while `FullPlayerView` simultaneously used `.transition(.move(edge: .bottom).combined(with: .opacity))`, `scaleEffect`, and `ScrollView` offset. During interactive dismiss or when collapsing from Extended View (where `artworkCard` is scrolled offscreen), SwiftUI morphed `MiniPlayerBar`'s 36×36 artwork toward `artworkCard`'s geometry, causing size jumps, flicker, and duplication.
- **Fix ([ContentView.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/UI/ContentView.swift), [FullPlayerView.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/UI/FullPlayerView.swift)):** Removed the conflicting `matchedGeometryEffect(id: "playerArtwork")` while preserving the clean `.move(edge: .bottom)` + `dismissDragY` interactive transition, and added `CachedAsyncImage` fallback in `MiniPlayerBar` when `playerStore.currentArtwork == nil`.

### 2. Gesture Coordination (Scroll vs Dismiss vs Track Swipe)
- **Root Cause:** `ScrollView(.vertical)` and `FullPlayerView`'s `DragGesture` could run simultaneously, and horizontal drags in lower sections or near the seekbar could lock into `.horizontalDragging`.
- **Fix ([FullPlayerView.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/UI/FullPlayerView.swift)):**
  - Added `.scrollDisabled(gesturePhase == .horizontalDragging || gesturePhase == .verticalDismissing)` so `ScrollView` immediately yields during track swipes and vertical dismisses.
  - Restricted horizontal track swipe initiation to the artwork region (`isAtTopOfScroll && !showStickyControls && val.startLocation.y < 440`), keeping seekbar and Extended View horizontal carousels conflict-free.
  - Kept vertical dismiss gated on `isAtTopOfScroll` (`dy > 0`) so downward drags inside Extended View scroll smoothly back to the top without closing the player.

### 3. Extended View Diffing Isolation
- Made `FullPlayerExtendedSection` conform to `Equatable` and applied `.equatable()` so SwiftUI skips diffing the entire lower Extended View subtree on scroll-threshold updates or unrelated state ticks.

## 2. Verification
- **Build & Deploy:** `./scripts/dev-ios.sh -j 2` (Swift-only, Rust Core cached) → `** BUILD SUCCEEDED **`, installed and launched on `iPhone 812` in `1m 03s` (`Xcode: 54s`, `Install: 7s`, `Launch: 1s`).
- **Unchanged:** Rust Core, API, and audio engine were not modified.
