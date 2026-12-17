# Flowly Phase 16C — Final Report: Now Playing Extended View

- **Branch:** `ios-dev` (preserving Phase 16B checkpoint `81e7247`; `main` untouched)
- **Target Device:** Physical `iPhone 812` (iPhone 12, `arm64`, Wi-Fi)

## 1. Implemented Changes ([FullPlayerView.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/UI/FullPlayerView.swift))
- **Vertically Scrollable Extended Player:**
  - Wrapped the non-lyrics player in `ScrollView(.vertical)` with `GeometryReader` ensuring the first screen preserves its exact height and visual layout.
  - Added a pinned top handle + `stickyPlaybackPill` (artwork, title, artist, play/pause, next track) appearing smoothly when scrolled past the main transport controls (`-scrollOffsetY > 360`).
  - **Gestures:** Preserved horizontal artwork swipes; vertical scroll inside the extended view does not dismiss the player — vertical dismiss is restricted to the top edge of scroll (`scrollOffsetY >= -4`), top handle, and close button.
- **Lazy-Loaded Extended Sections (`LazyVStack`, `cachedArtistInfos`):**
  - **«Об исполнителе»:** Large photo (`CachedAsyncImage`), name, monthly listeners, genres, and profile navigation (biography omitted as unavailable in `FfiArtistInfo`).
  - **«Твоя история с артистом»:** Real play count (`artistPlayCounts`), liked tracks count for the artist, and personal top rank (`historyBasedArtists`).
  - **«Ещё от артиста»:** Up to 4 popular tracks (tap to play) and horizontal releases strip (`albums + singles`).
  - **«О треке»:** Album/release, artist, duration, audio quality (`audioIdentityCategory` + `activeAudioFormatSummary`), and Flowly Uncut status when confirmed.
  - Artist info loading is triggered lazily on `.onAppear` of the extended container (never on initial player open), cached per artist, and guarded by `artistInfoGen`.
- **Unchanged:** Rust Core, API, audio engine, and playback logic were not modified.

## 2. Verification & Note on Screenshots
- **Build & Deploy:** `./scripts/dev-ios.sh -j 2` (Swift-only, Rust Core cached) → `** BUILD SUCCEEDED **`, installed and launched on `iPhone 812` in `34s` (`Xcode: 29s`, `Install: 4s`, `Launch: 0s`).
- **Screenshots:** Simulator is unavailable per project policy; visual screenshots are captured during interactive verification on physical `iPhone 812`.
