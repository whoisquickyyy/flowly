# Flowly — Phase 14G Final Report: Rotor 2.0 Feedback & Favorites Synchronization

- **Branch:** `ios-dev`
- **Phase 14E Checkpoint SHA:** `cfce21e`
- **Target Device:** Physical `iPhone 812` (iPhone 12, `arm64`, Wi-Fi) + Desktop (`src-tauri` / `src/App.svelte`)

## Confirmed Root Causes & Implemented Fixes

1. **Disliked Tracks Re-appearing in My Wave (`crates/flowly-core/src/providers/yandex.rs`, `lib.rs`, `PlayerStore.swift`)**
   - `GET /users/{uid}/dislikes/tracks` was never fetched, and dislikes were not persisted per account (`wave_recent_history` could relax when `< 3` tracks remained).
   - Added `fetch_disliked_track_ids`, `remove_track_dislike` (`POST /dislikes/tracks/remove`), and atomic account-scoped `dislikes_<account_scope>.json` persistence.
   - `execute_rotor_fetch` now strictly excludes `disliked_ids` (never relaxed by `soft_history_relaxed`) with bounded refetch (max 2) and reports `filtered_disliked_count`.
   - `PlayerStore` maintains `dislikedTrackIds`, filters `queue` / `recentWaveExcludeIds` / `Smart Preload`, and sends Rotor `dislike` feedback immediately (`isWave: isWave`) without double `skip`.

2. **Liked Tracks Missing Active Like & Cross-Device Sync (`yandex.rs`, `PlayerStore.swift`)**
   - Switched `liked_cache` and `liked_ids_cache` TTLs to `SystemTime`, added `fetch_liked_track_ids_fresh()` + `liked_cache_age_secs()`, and synced `likedTrackIds` + `dislikedTrackIds` on startup, foreground resume, and library sync (`syncLikesAndDislikesFromServer`).
   - Added `canonical_yandex_track_id` (`ym:12345:67890 -> ym:12345` for digit-only pairs) without merging distinct recordings or UNCUT `cleanId`, plus optimistic `toggleLike` rollback guarded by `authGeneration`.

3. **Wave Cold-Start Latency (`yandex.rs`)**
   - `radioStarted` feedback after `/rotor/session/new` is now dispatched asynchronously via `tokio::spawn`, removing one blocking HTTP round-trip from cold Wave start.

4. **Desktop Targeted Port (`src-tauri/src/providers/yandex.rs`, `commands.rs`, `src/App.svelte`)**
   - Ported `fetch_disliked_track_ids`, session-scoped Rotor `dislike` feedback, server dislike sync in `get_disliked_ids`, and optimistic like rollback in `handleToggleLike`.

## Verification

- **Rust Core Tests (`cargo test --manifest-path crates/flowly-core/Cargo.toml -j 2 --lib`):** **115/115 passed** (including `canonical_track_id_handles_album_suffix_without_merging_distinct_ids` and `dislike_persists_per_account_filters_rotor_and_undislike_restores`).
- **iOS Build & Deploy (`./scripts/dev-ios.sh -j 2`):** `** BUILD SUCCEEDED **`, installed and launched on `iPhone 812` in `1m 28s` (`Rust Core: 37s`, `Xcode: 45s`, `Install: 4s`, `Launch: 1s`).
- **Desktop Compile Check (`cargo check --manifest-path src-tauri/Cargo.toml -j 2`):** Passed (`7.61s`).
