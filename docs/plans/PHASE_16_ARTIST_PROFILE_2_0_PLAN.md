# Phase 16 — Artist Profile 2.0 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Redesign Flowly iOS Artist Profile in Spotify + Apple Music + Flowly Atmosphere style with real Yandex subscription sync, shared personal stats, lazy `all_tracks`, ID-based collaborations, unified `ArtistProfileCache`, and Classic/Glass/Eco support.

**Architecture:** Extend `crates/flowly-core` (`ArtistYandexInfo`, `FfiArtistInfo`, `YandexMusicProvider`) to expose `latest_release`, `external_url`, `bio`, `appearances` (by artist ID / `alsoInAlbums`), separate `ep` vs `single`, lazy `fetch_artist_tracks`, and `fetch_liked_artist_ids` / `set_artist_like`. On iOS, add a unified `ArtistProfileCache` (LRU + TTL + in-flight deduplication) and shared `ArtistPersonalStats` in `PlayerStore`, then build `ArtistDetailView` (9-section `LazyVStack` with isolated playback-state leaf subviews) and `AllReleasesView`.

**Tech Stack:** Rust (`flowly-core`, `uniffi`, `reqwest`), SwiftUI (`iOS 18+`, `AtmosphereDesignTokens`, `FramedArtistImage`), `swiftc` + `cargo test` for TDD.

## Global Constraints
- Never modify Desktop (`src-tauri/`, `src/`) or Android.
- Never invent missing data (hide bio/listeners/appearances if API returns empty).
- Real Yandex subscription sync (`/users/{uid}/likes/artists`, `/add`, `/remove`); no fake local-only follow.
- Shared personal stats between Artist Profile and Extended Player (`FullPlayerView`); clearly mark history-derived listening time as an estimate (`Оценка по истории`).
- Unified `ArtistProfileCache` with LRU, TTL, and in-flight request deduplication.
- Lazy-load `all_tracks` via `fetch_artist_tracks`; do not transfer large track arrays on initial profile open.
- Determine collaborations/appearances by artist IDs and API data (`alsoInAlbums`, `artists` array), never by `feat.` or `&` string matching.
- Preserve `FramedArtistImage` face framing, lightweight parallax, Classic/Liquid Glass/Eco styles, AutoMix, and Phase 16G optimizations.
- One consolidated Rust rebuild (`./scripts/dev-ios.sh -j 2 --force-rust`), tests, checkpoint, `CURRENT_STATE.md`, install on `iPhone 812`.

---

### Task 1: Rust Core — Artist Model, ID-Based Collaborations, Bio, Lazy Tracks & Artist Likes

**Files:**
- Modify: `crates/flowly-core/src/models.rs:220-260`
- Modify: `crates/flowly-core/src/providers/yandex.rs` (`YandexMusicProvider`, `fetch_artist_info`, `fetch_artist_tracks`, `fetch_liked_artist_ids`, `set_artist_like`)
- Modify: `crates/flowly-core/src/lib.rs` (`FfiArtistInfo`, `FfiArtistRelease`, `FlowlyCore` methods)
- Test: `crates/flowly-core/src/providers/yandex.rs` (unit tests for JSON parsing & collaboration ID matching)

- [ ] **Step 1:** Write failing Rust unit tests in `crates/flowly-core/src/providers/yandex.rs` covering:
  - `parse_artist_release` distinguishing `album`, `single`, `ep`, and detecting collaboration by artist ID (`artists` array containing another artist ID or primary ID != target `artist_id`).
  - `parse_artist_bio` extracting `artist.description.text` (and returning `None` when empty).
- [ ] **Step 2:** Run `cargo test --manifest-path crates/flowly-core/Cargo.toml --lib` to verify new tests fail before implementation.
- [ ] **Step 3:** Update `ArtistYandexInfo` in `models.rs` and `FfiArtistInfo` in `lib.rs` to add `latest_release`, `external_url`, `bio`, `eps`, and `appearances` (while removing eager `all_tracks` fetching from `fetch_artist_info`).
- [ ] **Step 4:** Add `fetch_artist_tracks(artist_id, page, page_size)`, `fetch_liked_artist_ids()`, and `set_artist_like(artist_id, liked)` to `YandexMusicProvider` and `FlowlyCore`.
- [ ] **Step 5:** Run `cargo test --manifest-path crates/flowly-core/Cargo.toml --lib` and verify all tests pass.

---

### Task 2: One Consolidated Rust Rebuild (XCFramework + UniFFI Swift Bindings)

**Files:**
- Regenerated: `ios/Flowly/Flowly/Flowly/flowly_core.swift`, `ios/Flowly/Frameworks/FlowlyCore.xcframework`

- [ ] **Step 1:** Check `df -h /` (must be >= 8 GiB free).
- [ ] **Step 2:** Run `./scripts/build-rust-ios.sh` (or `./scripts/dev-ios.sh -j 2 --force-rust` after Swift changes — we can run `scripts/build-rust-ios.sh` now or do the single `--force-rust` build at Task 5 so Swift compiles against the new `flowly_core.swift` bindings).
  - *Decision:* Run `scripts/build-rust-ios.sh` once after Task 1 so `flowly_core.swift` has the updated `FfiArtistInfo` and `FlowlyCore` methods for Task 3–5, and then Swift-only `./scripts/dev-ios.sh -j 2` in Task 5 (still **only 1 Rust rebuild** total!).

---

### Task 3: Swift — `ArtistProfileCache`, Yandex Follow Sync & Shared `ArtistPersonalStats`

**Files:**
- Create: `ios/Flowly/Flowly/Flowly/App/ArtistProfileSupport.swift` (containing `ArtistProfileCache` with LRU + TTL + in-flight deduplication, `ArtistPersonalStats`, and `DiscographyFilter`)
- Modify: `ios/Flowly/Flowly/Flowly/App/PlayerStore.swift` (expose `artistCache`, `likedArtistIds`, `syncLikedArtists()`, `toggleArtistFollow(artistId:)`, `loadArtistInfo(name:)` using `ArtistProfileCache`, `loadArtistTracks(artistId:page:)`, `personalStats(forArtistName:)`)
- Modify: `ios/Flowly/Flowly/Flowly/UI/FullPlayerView.swift` (replace local `ExtendedArtistStats` calculation & local `cachedArtistInfos` with `PlayerStore`'s shared `personalStats(forArtistName:)` and `loadArtistInfo(name:)`)
- Test: `ios/Flowly/Tests/ArtistProfileTests.swift`

- [ ] **Step 1:** Write failing Swift unit tests in `ios/Flowly/Tests/ArtistProfileTests.swift` for `ArtistProfileCache` (LRU eviction, TTL expiry, concurrent request deduplication), `ArtistPersonalStats` (estimate flag, plays, liked count, rank), and `DiscographyFilter`.
- [ ] **Step 2:** Run `swiftc` test binary to confirm failure, then implement `ArtistProfileSupport.swift`.
- [ ] **Step 3:** Run `swiftc` test binary to confirm all tests pass.
- [ ] **Step 4:** Wire `ArtistProfileCache`, `likedArtistIds`, `toggleArtistFollow`, `loadArtistTracks`, and shared `personalStats` into `PlayerStore.swift` and `FullPlayerView.swift`.

---

### Task 4: SwiftUI — Artist Profile 2.0 & All Releases Screen

**Files:**
- Modify: `ios/Flowly/Flowly/Flowly/UI/ArtistView.swift` (rewrite `ArtistDetailView` with 9 sections in exact order, isolated playback-state leaf views, lightweight parallax, Classic/Glass/Eco support, lazy `all_tracks` action for Shuffle All, `AllReleasesView` with filter chips)

- [ ] **Step 1:** Implement `ArtistDetailView` with `LazyVStack` and exact 9-section order:
  1. Hero (`FramedArtistImage` + lightweight `GeometryReader` pull-down parallax + OLED gradient + `editorialSerif` name + `monthlyListeners` + sticky nav bar).
  2. Панель действий (isolated `ArtistPlayButton`, `Shuffle`, `Волна`, real `Подписка` button, `Menu` context menu).
  3. Последний релиз (`latestRelease` card with Play/Navigation).
  4. Популярные треки (isolated `ArtistTrackRow` leaf views, expandable 5 → 10).
  5. Твоя история с артистом (shared `ArtistPersonalStats` with explicit `~X мин (оценка по истории)`).
  6. Дискография (filter chips `Все / Альбомы / Синглы / EP` + horizontal carousel + `Все релизы` NavigationLink to `AllReleasesView`).
  7. Совместные релизы и участия (`appearances` from API/artist IDs).
  8. Об артисте (`bio` if present + localized `genres`).
  9. Похожие артисты (horizontal carousel).
- [ ] **Step 2:** Ensure `Classic`, `Liquid Glass`, and `Eco` modes are respected (`flowlySurface`, no heavy blur in Classic/Eco, no waves).

---

### Task 5: Verification, Build, Deploy to `iPhone 812` & Checkpoint

- [ ] **Step 1:** Run `cargo test --manifest-path crates/flowly-core/Cargo.toml --lib` and Swift unit tests (`AutoMixTransitionCoordinatorTests` + `ArtistProfileTests`).
- [ ] **Step 2:** Check `df -h /` and run `./scripts/dev-ios.sh -j 2` (Swift build + install + launch on `iPhone 812`).
- [ ] **Step 3:** Verify `git status` (no Desktop or Android changes), update `docs/CURRENT_STATE.md`, and report results.
