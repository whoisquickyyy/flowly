# Flowly Lyrics Engine 2.0 — Architecture Audit & Implementation Plan

> **Phase 9A Deliverable** — Technical audit of the existing lyrics subsystem across the Flowly repository and architectural blueprint for Lyrics Engine 2.0. No source code was modified in this phase.

---

## 1. Existing Architecture Audit

### 1.1 Repository Map
- **Shared Rust Core (`crates/flowly-core`)**:
  - `crates/flowly-core/src/lyrics.rs` (363 lines): LRC/plain parser and concurrent provider fetcher (`lrclib_lyrics`, `kugou_lyrics`, `yandex_lyrics`).
  - `crates/flowly-core/src/lib.rs` (lines 483–504): UniFFI wrapper `FlowlyCore::fetch_lyrics(&self, track: FfiTrack) -> FfiLyricsResponse` blocking on `self.rt.block_on(...)` with hardcoded `"auto"` mode.
- **Desktop Tauri + Svelte (`src-tauri/`, `src/`)**:
  - `src-tauri/src/lyrics.rs` (363 lines): Byte-for-byte duplicate of `crates/flowly-core/src/lyrics.rs`.
  - `src-tauri/src/commands.rs` (lines 2370–2395): Tauri command `get_track_lyrics(state, track, mode)` with a 12-second `tokio::time::timeout`.
  - `src/lib/lyricsWordSync.ts` (358 lines): Client-side TTML/syllabus word-synced karaoke fetcher (`lrc.red`, `BiniLyrics`, `BetterLyrics`, `Portato`, `LyricsPlus` mirrors) with an in-memory `Map` cache.
  - `src/lib/components/LyricsPanel.svelte` (526 lines): 60fps `requestAnimationFrame` interpolation (`smoothMs`), Apple Music-style break dots (`DOTS_MIN_GAP = 4000`), and auto-scroll.
  - `src/App.svelte` (lines 186, 2863–2866, 2940, 2735–2763): Manual `lyricsOffsetMs` (`[-5000, +5000]` via `[` and `]` keys), `KineticTypography`, and mini-bar lyrics preview.
- **iOS SwiftUI (`ios/Flowly/Flowly/Flowly/`)**:
  - `App/PlayerStore.swift` (lines 754–768, 1191–1205): `loadLyricsForCurrentTrack()` calls `core.fetchLyrics(track:)` inside `Task.detached`; `toggleLyricsTranslation()` translates line texts.
  - `UI/LyricsView.swift` (343 lines): `ScrollViewReader` synced via `.onChange(of: audioEngine.progress.currentTimeSec)`, `VitrineKaraokeTiming` (synthetic proportional word timing when word timings are absent), `VitrineKaraokeLineView` (`TimelineView` at 30fps using `audioEngine.liveCurrentTimeSec()`), `VitrineBreakDots`, and tap-to-seek.
- **Backend / Relay (`relay/`)**:
  - No lyrics endpoints exist in `relay/` (`server.mjs`, `worker.js`, `soundcloud-oauth-worker.js`). All lyrics requests are made directly from the client / Rust Core.
- **Android Kotlin**:
  - Not present in this repository. The proposed architecture below keeps all shared provider/parsing/caching logic in `crates/flowly-core` so a future Android JNI/UniFFI client gets Lyrics Engine 2.0 out of the box.

---

## 2. Current Problems (Verified in Code)

1. **Duplicate Rust Implementations**:
   - `crates/flowly-core/src/lyrics.rs` and `src-tauri/src/lyrics.rs` are identical copies. Bug fixes or new providers must be applied twice.
2. **Per-Request `reqwest::Client` Construction**:
   - `crates/flowly-core/src/lyrics.rs:115-123` builds a brand-new `reqwest::Client` (with DoH resolver) on every single `fetch_lyrics()` call instead of reusing a shared client/connection pool.
3. **Zero Persistent Caching or Request Deduplication**:
   - Neither `crates/flowly-core/src/lyrics.rs` nor `PlayerStore.swift:754-768` caches lyrics responses. Navigating back/forward in a queue or replaying a track re-fetches from all 3 providers over the network.
4. **Race Conditions & Stale Translation State on iOS**:
   - `PlayerStore.swift:754-768`: `loadLyricsForCurrentTrack()` uses `isLoadingLyrics = true` + `defer { isLoadingLyrics = false }` without a generation token or `Task` cancellation. Rapidly skipping tracks can let an earlier slow request overwrite `isLoadingLyrics` while the newer request is still in flight.
   - `PlayerStore.swift:754-768` does not reset `translatedLines` or `showLyricsTranslation` when `currentTrack?.id` changes, risking stale translations from the previous track if `showLyricsTranslation` was toggled on.
5. **Weak Track Matching & False Positives**:
   - `crates/flowly-core/src/lyrics.rs:285-296` (`lrclib_lyrics` search fallback) picks `arr.iter().find(...)` — the **first** result with non-empty `syncedLyrics` — without verifying duration delta, artist similarity, or title similarity (can match live versions, remixes, covers, or unrelated songs).
   - `crates/flowly-core/src/lyrics.rs:203` (`kugou_lyrics`) blindly takes `candidates.first()` without checking duration delta or artist/title match.
6. **Broken Instrumental Track Handling**:
   - `crates/flowly-core/src/lyrics.rs:247-282`: LRCLIB's `/api/get` response includes an `"instrumental": true` boolean field. Currently it is ignored: when `syncedLyrics` and `plainLyrics` are empty, `lrclib_lyrics` falls through to `/api/search`, potentially matching a wrong vocal track or returning `"Не найдено"` instead of recognizing the track as instrumental.
7. **Missing Synced Lyrics from Yandex Music**:
   - `crates/flowly-core/src/lyrics.rs:331-363` only queries `/tracks/{id}/supplement` (`fullLyrics`, always plain text). Yandex Music's `/tracks/{id}/lyrics` endpoint (when available) provides LRC-synced lyrics.
8. **iOS Missing Real Word-Sync & Manual Offset**:
   - Desktop (`src/lib/lyricsWordSync.ts`) fetches real word-level TTML/syllabus lyrics, while iOS only receives line-level `FfiLyricsLine` and estimates word timing via `VitrineKaraokeTiming` (`LyricsView.swift:154-190`).
   - Desktop supports manual `lyricsOffsetMs` (`src/App.svelte:186`), while iOS has no offset support.
9. **Sync & Lookahead Gaps on iOS**:
   - `LyricsView.swift:123-133` (`activeLineIndex`) uses strict `t <= currentMs` without a slight lookahead window (Desktop uses `+180ms` in `LyricsPanel.svelte:83`), making line transitions feel slightly late.
   - `LyricsView.swift:89` only checks active line changes when `audioEngine.progress.currentTimeSec` ticks (~100ms), whereas `VitrineKaraokeLineView` runs a 30fps `TimelineView`.

---

## 3. Lyrics Providers & Modular Fallback Architecture

### 3.1 Existing & Candidate Providers

| Provider | Format | Auth / Rate Limits | Quality & Notes |
| :--- | :--- | :--- | :--- |
| **LRCLIB** (`lrclib.net/api`) | LRC (line-synced) + Plain + `instrumental` flag | Public, no key, CC0 / community-contributed, generous rate limits | Best primary open source for synced LRC + instrumental detection. Needs strict duration (`±3s`) & title/artist confidence scoring on `/api/search`. |
| **Yandex Music** (`/tracks/{id}/lyrics` & `/supplement`) | LRC (when available) + Plain | Existing user OAuth token | Authoritative for Russian/CIS catalog; `/tracks/{id}/lyrics` should be tried before `/supplement` fallback. |
| **KuGou** (`lyrics.kugou.com`) | LRC (Base64) | Public search/download | Good fallback for CJK/pop/electronic, but requires strict duration (`±4s`) and normalized title/artist verification to prevent false matches. |
| **TTML / Syllabus Mirrors** (currently Desktop-only in `src/lib/lyricsWordSync.ts`: `lrc.red`, `BiniLyrics`, `BetterLyrics`, `LyricsPlus`) | TTML / Word-synced | Community mirrors, variable uptime | High-value optional provider tier for true word-level karaoke; must have short timeouts (3–4s) and never block line-synced fallback. |

### 3.2 Modular `LyricsProvider` Architecture
Define an async `LyricsProvider` trait in `crates/flowly-core`:
- `fn id(&self) -> &'static str`
- `fn priority(&self) -> u8`
- `async fn fetch(&self, ctx: &LyricsQueryContext) -> Result<Option<ProviderLyricsResult>, LyricsError>`

**Fallback & Scoring Pipeline**:
1. Normalize query (`clean_title`, `primary_artist`, `album`, `duration_sec`).
2. Check **Memory Cache → Disk Cache** (unless `force_refresh`).
3. Query providers in tiered parallel/fallback order:
   - **Tier 1 (Authoritative / Exact)**: LRCLIB `/api/get` + Yandex (`/lyrics` then `/supplement`) + optional Word-Sync TTML (if enabled).
   - **Tier 2 (Search + Confidence Scoring)**: LRCLIB `/api/search` + KuGou search, scored by:
     - Duration delta (`<= 2s`: +0.45, `<= 5s`: +0.25, `> 8s`: reject)
     - Normalized title & artist token similarity (`>= 0.75` threshold)
4. Reject candidates below confidence threshold (`< 0.60`) rather than showing wrong lyrics.
5. Preserve all existing working providers (LRCLIB, Yandex, KuGou).

---

## 4. Unified Lyrics Model

```rust
pub enum LyricsSyncType {
    None,        // Plain text only
    LineSynced,  // Per-line timestamps (LRC)
    WordSynced,  // True per-word timestamps (TTML / Syllabus)
    Instrumental // Verified instrumental track
}

pub struct LyricsWord {
    pub start_ms: u64,
    pub end_ms: Option<u64>,
    pub text: String,
}

pub struct LyricsLine {
    pub start_ms: Option<u64>,
    pub end_ms: Option<u64>,
    pub text: String,
    pub words: Vec<LyricsWord>, // Empty unless sync_type == WordSynced (never faked!)
    pub is_instrumental_break: bool,
}

pub struct LyricsDocument {
    pub track_id: String,
    pub sync_type: LyricsSyncType,
    pub source: String,
    pub confidence: f32,        // 0.0 ... 1.0
    pub offset_ms: i32,         // User or provider sync offset
    pub language: Option<String>,
    pub lines: Vec<LyricsLine>,
    pub cached_at_epoch_ms: u64,
}
```
*Translation* remains a separate overlay (`Vec<String>` aligned by line index or stored alongside `track_id` in cache) so original lyrics remain immutable.

---

## 5. Cross-Platform Architecture (Hybrid)

**Recommended Split**:
- **Shared Rust Core (`crates/flowly-core`)**:
  - Owns `LyricsEngine` (shared `reqwest::Client` with DoH, `LyricsProvider` implementations, LRC & TTML parsers, confidence scorer, request coalescer, and SQLite/file disk cache).
  - Unifies `crates/flowly-core/src/lyrics.rs` and `src-tauri/src/lyrics.rs` into **one** module.
  - Exposes `fetch_lyrics_v2(track, options)` and `set_lyrics_offset(track_id, offset_ms)` via UniFFI (iOS / future Android) and Tauri commands (Desktop).
- **Client Platforms (SwiftUI / Svelte / future Compose)**:
  - Own only **UI rendering** and **real-time audio clock interpolation** (`AudioEngineManager.liveCurrentTimeSec()` on iOS, `requestAnimationFrame` on Desktop).
  - *Why Hybrid?* Fetching, parsing, scoring, and disk caching belong in Rust Core (write once, zero duplication across iOS/Desktop/Android), while 60/120fps frame-accurate sync with the local audio buffer must stay in the native UI/Audio layer to avoid FFI overhead per frame.

---

## 6. Synchronization Architecture

Effective playback time used by the Lyrics UI:
$$\text{effectiveMs} = (\text{audioClockSec} \times 1000) + \text{document.offsetMs} + \text{userOffsetMs} + \text{lookaheadMs}$$
where `lookaheadMs ≈ 150ms` for line activation (matching Desktop's feel).

- **Seek**: `audioClockSec` jumps immediately; active line index uses binary search (`partitionPoint`) over `lines` and triggers immediate `proxy.scrollTo(activeIndex, anchor: .center)`.
- **Pause / Resume**: `TimelineView(.animation(..., paused: !isPlaying))` / `RAF` pauses immediately when audio pauses, preserving exact `effectiveMs`.
- **Track Changes & AutoMix / Crossfade**:
  - `PlayerStore` tracks `lyricsLoadGeneration: Int` and cancels any previous in-flight `Task` when `currentTrack?.id` changes.
  - During crossfade, lyrics switch cleanly to the incoming track when `currentTrack` updates, with a smooth opacity fade.
- **Playback Speed**: `AudioEngineManager.liveCurrentTimeSec()` reads actual audio engine sample/node time, so `speedRate != 1.0` stays automatically synchronized.
- **Word-Level Karaoke**:
  - If `sync_type == .wordSynced` (real `words` present), render exact per-word `start_ms` / `end_ms`.
  - If `sync_type == .lineSynced`, render crisp line-level highlight (or optional smooth line progress without claiming fake word-by-word timestamps).
- **UI Performance**: Active line state is isolated inside `LyricsView` so `FullPlayerView` and `AtmosphereBackground` never re-render on line/word ticks.

---

## 7. Caching, Deduplication & Offline Strategy

1. **Two-Tier Cache (inside `LyricsEngine` in `crates/flowly-core`)**:
   - **L1 Memory Cache**: Bounded LRU (`100` `LyricsDocument`s) for instant track switching.
   - **L2 Disk Cache**: JSON/bincode files under `cache_dir/lyrics/<hash(track_id)>.json` (TTL: 30 days for hits, 24 hours for `"Not Found"` / instrumental). Enables full **Offline Mode** lyrics automatically for downloaded or previously played tracks!
   - **Per-Track Offset Store**: Persisted in `data_dir/lyrics_offsets.json` keyed by `track_id`.
2. **In-Flight Request Coalescing**:
   - `tokio::sync::Mutex<HashMap<String, Shared<...>>>` ensures concurrent callers for the same track share one network fetch.
3. **Cancellation**:
   - Client side (`PlayerStore.swift` / `LyricsPanel.svelte`) cancels stale tasks via `Task.cancel()` / `AbortController` and validates `currentTrack?.id == track.id` before committing UI state.

---

## 8. Migration Plan, Risks & Testing

### 8.1 Phased Implementation (Phase 9B)
- **9B-1 (Rust Core Foundation)**: Create `crates/flowly-core/src/lyrics_v2/` with `LyricsDocument`, shared `reqwest::Client`, `LyricsProvider` trait, L1/L2 cache, and confidence scorer.
- **9B-2 (Providers & Parsers)**: Migrate LRCLIB (with `instrumental` flag & strict matching), Yandex (`/lyrics` + `/supplement`), KuGou (strict matching), and TTML word-sync parser.
- **9B-3 (Unified Desktop + UniFFI Bindings)**: Point `src-tauri` to `flowly-core`'s lyrics engine (removing `src-tauri/src/lyrics.rs` duplication) and regenerate `FlowlyCore.xcframework` + `flowly_core.swift`.
- **9B-4 (iOS Integration & Sync Polish)**: Update `PlayerStore.loadLyricsForCurrentTrack()` (generation token, cancellation, translation reset), update `LyricsView.swift` (binary search active line, `offsetMs` control, instrumental state, true word-sync vs line-sync rendering).
- **9B-5 (Testing & Verification)**: Unit tests in `crates/flowly-core` + device testing on `iPhone 812`.

### 8.2 Key Risks & Mitigations
- **XCFramework Rebuild**: Updating UniFFI types requires running `./scripts/build-ios-core.sh` (Rust iOS targets). *Mitigation*: Keep `FfiLyricsLine` backwards-compatible or add `FfiLyricsDocument` alongside it before switching.
- **Provider Rate Limits / Downtime**: Community TTML mirrors can be slow or 5xx. *Mitigation*: Strict 3.5s per-provider timeout and non-blocking fallback to LRCLIB/Yandex.

### 8.3 Testing Plan
- **Rust Unit Tests (`cargo test -p flowly-core`)**:
  - LRC multi-timestamp parsing, `[mm:ss.xx]` & `[mm:ss.xxx]` precision, break dots.
  - TTML `<p>` / `<span begin>` parsing.
  - LRCLIB `instrumental: true` handling.
  - Confidence scorer rejecting duration mismatches (`> 5s`) and wrong artist/title matches.
  - L1/L2 cache hit/miss & TTL expiration.
- **iOS Manual / Device Tests (`iPhone 812`)**:
  - Rapid track skipping (verify no stale lyrics or stuck loading spinner).
  - Seek forward/backward, pause/resume, playback speed (`1.25x`), and AutoMix crossfade.
  - Offline playback of cached track lyrics.
  - Instrumental track display.
