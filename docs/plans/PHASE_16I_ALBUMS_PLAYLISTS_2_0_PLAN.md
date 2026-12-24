# Phase 16I — Albums & Playlists 2.0 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Redesign Albums, Playlists, and Liked Tracks in Flowly iOS with shared `CollectionHero`, `CollectionActionBar`, `CollectionTrackRow`, multi-disc albums, off-MainActor search/sort, stable duplicate-safe `entryId`, pagination decoupled from playback queues, and real Yandex playlist/album sync.

**Architecture:** Extend `crates/flowly-core` (`Playlist`, `FfiPlaylist`, `FfiAlbumDetails`, `YandexMusicProvider`, `FlowlyCore`) while keeping `#[serde(default)]` compatibility for Desktop/Android. On iOS, add `CollectionSupport.swift` (stable `CollectionTrackEntry`, off-MainActor cached search/sort, pagination, `OfflineAvailabilityState`), `CollectionComponents.swift` (shared `CollectionHero`, `CollectionActionBar`, `CollectionTrackRow`), and rewrite `AlbumDetailView`, `PlaylistDetailView`, and `LikedTracksDetailView`.

**Tech Stack:** Rust (`flowly-core`, `uniffi`), SwiftUI (`iOS 18+`, `AtmosphereDesignTokens`), `cargo test` + `swiftc` unit tests.

## Global Constraints
- Never modify Desktop (`src-tauri/`, `src/`) or Android; keep `models::Playlist` serde backwards-compatible.
- Do not modify audio engine, AutoMix, or network layer (`proxy.rs`, `progressive_stream.rs`, `doh.rs`).
- Never retry non-idempotent playlist `POST /change` requests; handle `revision` conflicts and roll back on API error.
- Minimum 44×44 pt hit targets on all action buttons; zero text wrapping.
- Pagination (`pageSize = 80`) only limits rendered UI rows; `Play` and `Shuffle` pass the entire collection.
- Liked Tracks uses a minimalist OLED Hero, editorial serif, monochrome artwork/graphic, and soft dynamic accent.
- One consolidated Rust rebuild, tests (1, 100, 3000+ tracks), checkpoint, `CURRENT_STATE.md`, install on `iPhone 812`.

---

### Task 1: Rust Core — `FfiAlbumDetails`, `FfiPlaylist` Owner/Revision, Album & Playlist Likes, Playlist Sync

**Files:**
- Modify: `crates/flowly-core/src/models.rs` (`Playlist`, `AlbumDetails`)
- Modify: `crates/flowly-core/src/providers/yandex.rs` (`fetch_album_details`, `fetch_liked_album_ids`, `set_album_like`, `fetch_liked_playlist_ids`, `set_playlist_like`, `rename_playlist`, `change_playlist_tracks`, `fetch_playlists_with_completeness`)
- Modify: `crates/flowly-core/src/lib.rs` (`FfiPlaylist`, `FfiAlbumDetails`, `FlowlyCore` methods)
- Test: `crates/flowly-core/src/providers/yandex.rs` (unit tests for multi-disc `volumes`, `labels`, `Playlist` owner/revision, and `wrong-revision` conflict handling without POST retry)

### Task 2: Consolidated Rust Rebuild (`./scripts/build-ios-core.sh`)

**Files:**
- Regenerated: `ios/Flowly/Frameworks/FlowlyCore.xcframework`, `ios/Flowly/Flowly/Flowly/flowly_core.swift`

### Task 3: Swift Store & Off-MainActor Collection Engine (`CollectionSupport.swift` + `PlayerStore.swift`)

**Files:**
- Create: `ios/Flowly/Flowly/Flowly/App/CollectionSupport.swift` (`CollectionTrackEntry`, `CollectionSortKind`, `CollectionFilterEngine` off-MainActor with result caching, `CollectionPaginator`, `OfflineAvailabilityState`)
- Modify: `ios/Flowly/Flowly/Flowly/App/PlayerStore.swift` (`likedAlbumIds`, `likedPlaylistIds`, `toggleAlbumLike`, `togglePlaylistLike`, `renamePlaylist`, `removePlaylistTrack`, `cancelOfflineDownload`, `offlineAvailability`)
- Test: `ios/Flowly/Tests/CollectionSupportTests.swift` (1, 100, 3000+ tracks, duplicates, stable `entryId`, off-MainActor search/sort cache, pagination vs full queue)

### Task 4: Shared UI Components & Redesigned Views

**Files:**
- Create: `ios/Flowly/Flowly/Flowly/UI/CollectionComponents.swift` (`CollectionHero`, `CollectionActionBar`, `CollectionTrackRow`, `CollectionPlayButton`, `SwipeBackEnabler`)
- Modify: `ios/Flowly/Flowly/Flowly/UI/ArtistView.swift` (update `AlbumDetailView` to use `FfiAlbumDetails`, multi-disc sections, artist's other releases, label/edition info)
- Modify: `ios/Flowly/Flowly/Flowly/UI/LibraryView.swift` (update `PlaylistDetailView` with search/sort/pagination/editing/Mix preservation, add `LikedTracksDetailView` with minimalist OLED Hero)

### Task 5: Verification, Build, Deploy to `iPhone 812` & Checkpoint
