# Flowly Phase 16A — Final Report: Home UI Polish

- **Branch:** `ios-dev` (preserving Phase 14J checkpoint `5d937c8`; `main` untouched)
- **Target Device:** Physical `iPhone 812` (iPhone 12, `arm64`, Wi-Fi)

## 1. Implemented Changes ([ContentView.swift](file:///Users/dmitrij/.gemini/antigravity/scratch/flowly/ios/Flowly/Flowly/Flowly/UI/ContentView.swift))
- **Artist Photo Atmospheric Backdrop (`HomeScrollBackdropHost`, `HomeView`):**
  - Fetches the current primary artist's `artworkUrl` via `playerStore.loadArtistInfo(name:)` only when the normalized primary artist changes (`activeBackdropArtistKey`), with in-memory `artistPhotoCache`, `artistPhotoMissing`, task cancellation, and `artistPhotoGeneration` stale-request protection.
  - Renders `CachedAsyncImage` without heavy blur or excessive darkening so the artist remains recognizable, fading smoothly into `AtmospherePalette.oledBlack` and attenuating on scroll. Falls back cleanly to `AtmosphereBackground` when no artist photo exists.
  - Respects `Glass`, `Classic`, `Eco` opacity levels and `accessibilityReduceMotion`.
- **Reduced Button Clutter & Context Menus:**
  - **Header (`HomeView.headerBar`):** Combined Connect and Equalizer into one compact `•••` `Menu` next to the profile avatar (preserving the green active Connect indicator and without duplicating Settings).
  - **Hero (`AtmospherePlaybackHero`):** For non-Wave collections, moved `Smart Mix` / `Перемешивание` / `По порядку`, `Повтор`, and `К источнику` into a compact `•••` `Menu` beside «Моя волна» with active state indicators (`checkmark`). Preserved Hero composition, Wave mood chips, typography, color palette, sections, tab bar, and mini-player.
- **Unchanged:** Rust Core, API, audio engine, and playback logic were not modified.

## 2. Verification
- **Build & Deploy:** `./scripts/dev-ios.sh -j 2` (Swift-only, Rust Core cached) -> `** BUILD SUCCEEDED **`, installed and launched on `iPhone 812` in `28s` (`Xcode: 14s`, `Install: 12s`, `Launch: 1s`).
