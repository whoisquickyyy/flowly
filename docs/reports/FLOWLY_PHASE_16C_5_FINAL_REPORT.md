# Flowly Phase 16C.5 — Final Report: Player Architecture Recovery

- **Branch:** `ios-dev` (preserving Phase 16C.4 checkpoint `e2197f8`; `main` untouched)
- **Target Device:** Physical `iPhone 812` (iPhone 12, `arm64`, Wi-Fi)
- **Build Identifier:** `Phase 16C.5 • rust:<coreBuildId>` ([PerformanceLabView.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/UI/PerformanceLabView.swift))

## 1. Root Causes of 16C.4 Regressions & Fixes

1. **Extended View Clipped / Unable to Scroll Further:**
   - **Cause:** `UIHostingController` inside `PlayerVerticalScrollView` did not enable `sizingOptions = [.intrinsicContentSize]` or call `invalidateIntrinsicContentSize()` on `updateUIView`, so `UIScrollView.contentSize` failed to grow when `cachedArtistInfos` loaded asynchronously.
   - **Fix ([FullPlayerView.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/UI/FullPlayerView.swift)):** Enabled `hc.sizingOptions = [.intrinsicContentSize]`, invalidated intrinsic content size on updates, and added bottom safe-area clearance (`max(40, geo.safeAreaInsets.bottom + 24)`).

2. **Inherited Scroll Offset on Track Change / AutoMix:**
   - **Fix:** Added `resetScrollKey` (`playerStore.currentTrack?.id`) to `PlayerVerticalScrollView` so changing tracks (including AutoMix or horizontal swipes while scrolled) cleanly resets `UIScrollView` to `.zero` and hides `showStickyControls`.

3. **Videoshot Bleed & Early Sticky Controls:**
   - **Fix:** Moved `VideoshotBackgroundView` into the first screen's `.background` with a bottom fade mask into `AtmospherePalette.oledBlack`, leaving lower Extended View sections on a calm OLED background. Raised the sticky playback pill threshold to `contentOffset.y > 540` so it appears only after the main transport controls scroll offscreen.

## 2. Verification
- **Build & Deploy:** `./scripts/dev-ios.sh -j 2` (Swift-only, Rust Core cached) → `** BUILD SUCCEEDED **`, installed and launched on `iPhone 812` in `34s` (`Xcode: 28s`, `Install: 4s`, `Launch: 1s`).
- **Physical Testing:** Ready for interactive verification on `iPhone 812` (full Extended View scroll to bottom, track change / AutoMix scroll reset, cancelled dismiss, rapid swipes, and sticky bar timing).
