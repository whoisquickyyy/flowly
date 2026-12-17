# Flowly Phase 16C.4 — Final Report: Native Player Gesture Architecture

- **Branch:** `ios-dev` (preserving Phase 16C.3 checkpoint `56ab718`; `main` untouched)
- **Target Device:** Physical `iPhone 812` (iPhone 12, `arm64`, Wi-Fi)
- **Build Identifier:** `Phase 16C.4 • rust:<coreBuildId>` ([PerformanceLabView.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/UI/PerformanceLabView.swift))

## 1. Root Causes & Architectural Changes

1. **Accidental Dismiss When Scrolling Up from Extended View:**
   - **Cause:** `isAtTopOfScroll` updated dynamically mid-gesture as SwiftUI's `ScrollView` reached `y = 0`, allowing `.simultaneousGesture(DragGesture)` to switch owners mid-drag and enter `.verticalDismissing`.
   - **Fix ([FullPlayerView.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/UI/FullPlayerView.swift)):** Replaced SwiftUI `ScrollView` + outer `DragGesture` with `PlayerVerticalScrollView` (`UIScrollView` + `UIHostingController` + `UIPanGestureRecognizer` `dismissPan`, with `scrollView.panGestureRecognizer.require(toFail: dismissPan)`). `gestureRecognizerShouldBegin` evaluates `scrollView.contentOffset.y <= 1.0` and downward velocity **once at gesture start**; gestures started inside Extended View belong exclusively to `UIScrollView` until touch end.

2. **Dismiss Lag & Competing Transforms:**
   - **Cause:** Every dismiss drag frame invoked `onDismissProgress` -> `ContentView` (`@State fullPlayerDismissProgress` opacity toggle), re-clipped `InteractiveDismissClipModifier(cornerRadius:)`, and mutated `scaleEffect` + `AtmosphereBackground(showWaves:)`.
   - **Fix ([ContentView.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/UI/ContentView.swift), [FullPlayerView.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/UI/FullPlayerView.swift)):** Removed per-frame `onDismissProgress` updates to `ContentView`, removed `InteractiveDismissClipModifier` and `scaleEffect`, kept `showWaves: true` constant, and retained a single `.offset(y: max(0, dismissDragY))` transform.

3. **Artwork-Scoped Horizontal Swipe:**
   - Removed the hardcoded `val.startLocation.y < 440` check and attached the horizontal `DragGesture(minimumDistance: 16)` directly to `artworkCard`'s container.

## 2. Verification Status
- **Build & Deploy:** `./scripts/dev-ios.sh -j 2` (Swift-only, Rust Core cached) → `** BUILD SUCCEEDED **`, installed and launched on `iPhone 812` in `55s` (`Xcode: 50s`, `Install: 4s`, `Launch: 0s`).
- **Physical Testing Required:** Successful compilation does not confirm gesture/dismiss feel; interactive verification on `iPhone 812` (scroll up from Extended View without closing, top-edge dismiss smoothness, and artwork horizontal swipes) is pending.
