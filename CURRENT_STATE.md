# Flowly Desktop 2.0 — Silk (`desktop-silk`)

## Current State
- **Branch**: `desktop-silk` (local checkpoint; `main`, OTA, installer, and mobile branches untouched)
- **Phase**: Phase 1.6 + Recovery Sprint completed and verified; ready for Phase 2 upon user approval.

## Implemented & Verified
- **App Shell & Silk Composition**:
  - `SilkFloatingDock` centered at bottom with dynamic `--accent` / `--on-accent` / `--accent-text` synced to `document.documentElement.style`.
  - Wider centered search bar (`Ctrl+K` Spotlight `CommandPalette` with covers, tracks, artists, albums, playlists, history, and 220ms debounce).
  - Immersive Mode (`focusMode`) hiding side panels and `SilkFloatingDock`, exiting cleanly on `Escape`.
  - Wave Settings 2.0 (`flex: 0 1 auto`, CTA directly `16px` below filters, independent scroll).
  - `SilkContextMenu` portaled to `document.body` (`z-index: 160`) anchored above the `...` button with `transform-origin`.
  - Unified Silk motion tokens (`--dur-silk-fast`, `--dur-silk-base`, `--dur-silk-slow`, `--ease-silk`, `--ease-silk-out`) and clean `:focus-visible` without mouse click outlines.
- **AutoMix State Machine & Seamless Visual Handoff**:
  - `HybridPlanSlotState` (`idle` / `preliminary` / `confirmed` / `executing`), `lockedPlannedTriggerSec`, `shouldSkipHybridReplan`, and `seekReplanPending` prevent marker drift on playback ticks and duplicate replans.
  - Persistent artwork `<img>` (no `{#key track.id}` remount), preloaded/decoded incoming cover, `suppressCoverEnter` on AutoMix handoff, and Silk weave overlay.
- **Silk Lyrics**:
  - Single right-column `LyricsPanel` active by default; constant `font-family`/`font-size`/`font-weight` on `.l-line` / `.l-line.active` (no height jump); word-by-word spans strictly gated on `syncType === 'wordSynced'`; `KineticTypography` disabled behind 3-column Silk.
- **Artist & Track Version Metadata**:
  - `ArtistLinks` + `parseArtistTokens` split co-artists into independent clickable links across Now Playing, Next, Queue, History, and Library.
  - Rust `Track.version` parsed from Yandex Music `t["version"]` (`crates/flowly-core/src/models.rs`, `providers/yandex.rs`) and formatted via `src/lib/trackTitle.ts` (`splitTrackTitle` in Now Playing/Immersive, `formatTrackTitle` in compact player, mini-player, queue, library, playlists, search, context menu, and Windows SMTC/mediaSession).

## Checks
- `npm run check`: 0 errors
- `node --test src/lib/*.test.mjs`: 14/14 passed
- `cargo check` / `cargo build`: succeeded
