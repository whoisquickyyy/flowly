# Flowly Desktop 2.0 — Silk (`desktop-silk`)

## Current State
- **Branch**: `desktop-silk` (Phase 5.5 Final Polish & Release Candidate complete; **production Supabase migrations `202612310001_cloud_listening_stats.sql` and `202612310002_friends_activity.sql` prepared in `supabase/migrations/` and awaiting user confirmation before apply**; `main`, OTA, and mobile branches untouched)
- **Phase**: **Flowly 2.0 Silk — Phase 5.5 Release Candidate Ready (`0.2.0`)**

## Implemented & Verified
- **Phase 5.5 — Final Polish & Release Candidate (`DetailsView.svelte`, `WaveformProgressBar.svelte`, `PlaylistsView.svelte`, `ProfileView.svelte`, `friendsActivity.ts`, `202612310002_friends_activity.sql`, `App.svelte`, `CHANGELOG.md`, `README.md`)**:
  - **Now Playing & Friends Polish**: Enlarged like/dislike icons (`16px`/`15px`) and timecodes (`12px`), integrated `MIX` bracket inside `.silk-wave-track`, fixed `:global(.artist-link)` contrast & sizing, reduced background vibe blur (`30px`) & scrim darkness, enlarged Friends avatars (`34px`) / covers (`32px`) / text, and replaced «Все друзья» pill with a clean text link.
  - **Legacy Privacy & Rapid-Skip Fixes**: Synced `ProfileView` Friends privacy toggle with `friendsPrivacy`, cleared legacy `profiles.now_playing` when privacy is disabled (both client-side and in `set_friends_privacy_settings`), fixed rapid Next/Prev `pendingManualSkipAt` clobbering, added `nativeAudioCancelTransition()` on manual Next, and added missing `disc: None` in 5 `src-tauri` unit test `Track` initializers.
  - **Release Candidate Build**: Built `src-tauri\target\release\flowly.exe`, NSIS installer (`src-tauri\target\release\bundle\nsis\Flowly_0.2.0_x64-setup.exe`, 8.18 MiB), and MSI installer (`src-tauri\target\release\bundle\msi\Flowly_0.2.0_x64_en-US.msi`, 11.92 MiB).
- **Phase 5.4 — Friends Activity, Playlist Refinement & Waveform Alignment (`202612310002_friends_activity.sql`, `FRIENDS_ACTIVITY_CONTRACT.md`, `friendsActivity.ts`, `PlaylistsView.svelte`, `SettingsView.svelte`, `ProfileView.svelte`, `DetailsView.svelte`, `WaveformProgressBar.svelte`, `App.svelte`)**:
  - **Playlist Refinement**: Reduced whitespace between sidebar and playlist content, added `20px` left sidebar padding, vertically centered hero metadata/buttons with cover, compacted track table, and guaranteed full Dock clearance for last tracks.
  - **Friends Activity Backend & Privacy**: Prepared SQL migration (`user_privacy_settings`, `friends_activity`, `are_accepted_friends`, RLS with 180s live TTL, `get_my_friends_privacy`, `set_friends_privacy_settings`, `upsert_friend_activity` with multi-device stale-session protection & local path sanitization, `get_friends_activity`) + `FriendsActivityManager` (single managed Realtime WebSocket per account, 60s heartbeat while playing, zero 1s ticks) + cross-platform contract `docs/FRIENDS_ACTIVITY_CONTRACT.md`.
  - **Friends Activity UI & Privacy Settings**: Added «Друзья» section below «Медиатека» in `DetailsView.svelte` (up to 4 friends, live first, avatar -> friend profile, track -> play with source check, «Все друзья» -> Profile Friends tab) and opt-in privacy switches in `SettingsView.svelte` («Показывать друзьям, что я слушаю», «Показывать последний прослушанный трек»).
  - **Waveform Alignment Polish**: Replaced asymmetric flex layout on `.wave-pill-row` with a symmetric 3-column CSS Grid (`minmax(108px, 1fr) minmax(0, clamp(...)) minmax(108px, 1fr)`) and `hideTimecodes` on `WaveformProgressBar`, centering the waveform on the exact cover/Play axis regardless of timecode width or window size.
- **Phase 5.3 — Silk Final Visual Consistency (`TrendsView.svelte`, `App.svelte`, `PlaylistsView.svelte`, `AlbumPage.svelte`, `ArtistView.svelte`, `app.css`, `LibraryView.svelte`, `SilkWaveDial.svelte`, `WaveformProgressBar.svelte`, `ChangelogContent.svelte`)**:
  - **Trends Layout & Cards**: Fixed initial-render vertical card stretch on «Для вас» (`align-items: flex-start` on `.card-row` + explicit `168×124` dimensions and `contain-intrinsic-size` on `.l-card.vibe`), removed `card.bg` from outer `.l-card` (eliminating rectangular colored bars under covers), and redesigned AI-set / wave cards with Silk typography (`Unbounded`), subtle orbital ring geometry, and masked artwork while preserving `Новые релизы`.
  - **Unified Titlebar & Playlists**: Moved collection atmospheric glow to shared `.bg-collection-atmo` in `App.svelte` behind transparent `.topbar` and `.body-frame`, removing the horizontal Titlebar seam and the `.pl-sidebar` rectangular border/background, replacing the active playlist border with a soft accent fill, and removing `"Плейлист подключённого стримингового сервиса"`.
  - **Bottom Fade & Global Focus**: Eliminated nested `mask-image` double-fading between `.main-area.dock-pad` and `.pl-content` (short 28px edge fade only), and gated remaining `:focus-visible` `box-shadow`/`outline` rules (`LibraryView`, `SilkWaveDial`, `WaveformProgressBar`, `ChangelogContent`, `App.svelte`, `TrendsView`, plus `select`/control selectors in `app.css`) under `html[data-input-modality='keyboard']`.
- **Hotfix — Trends Null/Empty Safety (`TrendsView.svelte`)**:
  - Prevented caching `null` or empty `trendsSkeleton()` payloads and added a visible `{:else}` retry fallback so `Тренды` never renders a blank page.
- **Collection Polish & Titlebar Integration (`PlaylistsView.svelte`, `AlbumPage.svelte`, `ArtistView.svelte`, `App.svelte`)**:
  - Softened `.pl-sidebar` divider and surface gradient, enhanced `.pl-atmo` cover-derived glow, removed duplicate `· {track.album}` from `.pl-sub-row`, optimized track table column widths, improved secondary text readability, and added a soft bottom fade above the floating Dock on `.pl-content` and `.main-area.dock-pad`.
  - Integrated `.topbar` (`--tb-ambient`) with the active collection palette across Playlists, Albums, and Artist pages without modifying the playing track's global `--accent`.
- **Now Playing Final Polish (`DetailsView.svelte`)**:
  - Added 14–15px breathing room above and below «Продолжить слушать», increased Медиатека shortcut icons (`19px`) and labels (`13.5px` / `12px`) by ~18%, tightened `.np-version` under the track title, and eliminated residual mouse-click focus outlines on Wave Settings buttons while preserving `:focus-visible`.

- **Phase 4.1 Silk Settings (`SettingsView.svelte`)**:
  - Reorganized settings into 9 Silk categories (`Аккаунт и источники`, `Внешний вид`, `Воспроизведение`, `Звук и AutoMix`, `Производительность`, `Хранилище и кэш`, `Система и интеграции`, `О приложении`, `Расширенные настройки`) with `Unbounded` headings, Silk surfaces, collapsible Developer Tools, and 2-step confirmation for destructive cache clearing.
- **Left Column Refinement (`DetailsView.svelte`, `App.svelte`)**:
  - Centered «Моя волна» strictly on the dial/column axis with independent absolute-positioned reset & settings buttons.
  - Added «Продолжить слушать» block between Wave CTA and Медиатека showing 3 square real recent album/playlist covers in one row (deduplicated by canonical ID, hidden when history is empty, zero extra RAF/polling/network requests).
  - Replaced vertical Медиатека list with centered `Unbounded` heading and 3 horizontal icon-top shortcuts (`Любимые`, `Плейлисты`, `Случайный`) without background cards or mouse-click focus outlines.
  - Unified central axis, thin translucent dividers, and adaptive vertical spacing without bottom-pinning or shifting center/right columns when Wave Settings opens.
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

- **Phase 1.7 Performance Stabilization & Dynamic Palette**:
  - Fixed infinite Svelte 5 `$effect` loop in `DetailsView.svelte` (`stackCards` read+write without `untrack`, which caused +41 MB/s WebView2 RAM leak and 154% CPU) and keyed `stackCards` by unique `entryId` (`queueEntryId` occurrence IDs).
  - Fixed `colorExtract.ts` (`normalizeAccentHex` + second-pass grayscale extraction) so monochrome/B&W covers keep neutral silver/white contrast instead of falling back to `#ffb1a3`; unified palette source in `App.svelte` and throttled `:root` CSS var updates during transitions.
  - Isolated SMTC `update_smtc_state` from 1s `position_sec` ticks (`untrack`), cached `getBoundingClientRect()` on `WaveformProgressBar`/`ProgressBarMD3`/`SilkWaveDial`, moved `ProgressBarMD3` wave animation to GPU `translate`, gated `KineticTypography` rAF on `!document.hidden && S.playing`, removed heavy fullscreen `filter: blur(...)` on animated layers, fixed `AudioCacheV2.inflight` (`Weak`), capped `ai.rs` `track_cache` and `wordLyricsCache`, merged double `analysis_v2.schedule_or_get`, and made `seek_to`/`set_volume` lightweight (`u32`/`()`).
  - Removed dead components `MarqueeText.svelte` and `SnippetsView.svelte`.

- **Phase 2.1 Silk Library (`LibraryView.svelte`)**:
  - Updated top filter/tabs bar (`Все треки`, `Альбомы`, `Исполнители`, `Плейлисты`, `Любимые`, `Недавние`, `Локальные файлы`) with Silk accent-tinted active pills, `Умный поиск`, `Микс`, `Порядок`, grid/list toggle, and refresh matching `Library-Top.png`.
  - Refined 2×2 Hero Bento tile (`Unbounded` display title + smooth bottom scrim) and square grid tiles; upgraded Albums, Artists (circular photos), and Playlists cards with hover play pills and drill-down, plus search/sort support across all tabs.
  - Added `content-visibility: auto` on grid tiles/cards/rows and incremental `ensureAiTracks` slice checking for large collections.

- **Phase 2.3 Silk Album Page (`AlbumPage.svelte`)**:
  - Dedicated Silk Album Page integrated into both `ArtistView.svelte` and `LibraryView.svelte` (replacing the old `.album-drawer` and `.album-bar`), with `Unbounded` title, large rounded cover, clickable co-artists (`ArtistLinks`), year, genre, track count, total duration, Play, Shuffle, Collection Like toggle, External Link, and `SilkContextMenu`.
  - Isolated per-album dynamic palette (`--album-accent`, `--album-on-accent`, `--album-accent-text`, `--album-amb-1/2/3`) scoped to `.silk-album-page` without touching global `:root` `--accent`.
  - Added optional `Track.disc` (`crates/flowly-core/src/models.rs`, `providers/yandex.rs`, `src/lib/types.ts`) for multi-disc grouping (`Диск 1`, `Диск 2`, ...), track versions (`splitTrackTitle`), `Explicit` badges, and unified pause-aware CSS playing indicator without focus/active borders.

- **Phase 2.4 Silk Artist Profile (`ArtistView.svelte`)**:
  - Redesigned Artist Profile with large circular portrait, `Unbounded` heading, monthly listeners, Play, Shuffle, Artist Wave, local Subscribe toggle (`flowly_followed_artists`), and isolated per-artist dynamic palette (`--artist-accent`, `--artist-on-accent`, `--artist-accent-text`, `--artist-amb-1/2/3`).
  - Balanced 2-column centered layout (`max-width: 1220px`) with Popular Tracks (`splitTrackTitle`, `Explicit`, `ArtistLinks`, `SilkContextMenu`, pause-aware playing indicator), Discography with filters (`Все` / `Альбомы` / `Синглы и EP`), Collaborative Tracks, Similar Artists, and sticky right column (Latest Release, Personal Listening Stats from `RecapStore` + liked count, and Artist Facts).
  - Removed leftover `.album-drawer*` / `.t-row*` dead CSS, hid native horizontal scrollbars on `.ribbon`, added `content-visibility: auto` + `loading="lazy"` + `decoding="async"`, and suppressed mouse click focus outlines.
  - **Final & Subpage Polish**: Localized genre names (`formatGenre`), strengthened Hero atmospheric/ring contrast, lightened right-column `.aside-card`, fixed release metadata formatting (`formatReleaseMeta`), diversified `collabTracks`, labeled local artist bookmark honestly (`В закладки` / `В закладках`), and upgraded «Треки» tab to a compact tracklist with search, sort, lazy rendering, and Dock bottom clearance.

- **Phase 2.5 Silk Playlists (`PlaylistsView.svelte`)**:
  - Redesigned Playlists sidebar & detail view in Silk aesthetic with `Unbounded` playlist title, isolated per-playlist dynamic palette (`--pl-accent`, `--pl-accent-text`, `--pl-on-accent`, `--pl-amb-1/2/3`), lightweight radial atmospheric background, and `SilkFloatingDock` bottom clearance.
  - Reused `ArtistLinks`, `SilkContextMenu`, `splitTrackTitle` (track versions + `Explicit` badge), and pause-aware playing indicator.
  - Preserved local playlist creation, Yandex URL import, folder grouping (`' / '`), list/grid sidebar toggle, playlist search/source filters (including SoundCloud), track search & sort (`Порядок` / `А–Я` / `Исполнитель` / `Длительность`), and local track removal.
  - Optimized with `content-visibility: auto`, `loading="lazy"`, `decoding="async"`, lightweight sticky bar (no heavy fullscreen blur), and `:focus-visible`-only outlines.

- **Phase 2.6 Silk Search & Navigation (`CommandPalette.svelte`, `SearchView.svelte`, `App.svelte`, `PlaylistsView.svelte`)**:
  - Upgraded `Ctrl+K` / titlebar search trigger to a full Silk Spotlight modal with real covers (square tracks/albums/playlists, circular artists), track versions + `Explicit` badge, search history with individual/bulk clear, bounded 20-entry LRU cache, 220ms debounce, stale request cancellation, and `Arrow`/`Enter`/`Shift+Enter`/`Escape` keyboard navigation without stretching the titlebar or compact player.
  - Redesigned `SearchView.svelte` in Silk aesthetic with `Лучший результат` hero card, compact tracklist (`splitTrackTitle`, `Explicit`, `ArtistLinks`, `SilkContextMenu`, pause-aware playing indicator), circular artist portraits, square album & playlist cards, category/source filters, 260ms debounce + cache + lazy rendering (`content-visibility: auto`), and Dock bottom clearance.
  - Added `navBackStack` and preserved `SearchView` query, category tab, source filter, `PlaylistsView` `initialPlaylistId`, and scroll position across Artist/Album/Playlist/Search transitions without white flashes or mouse-click focus outlines.

- **Phase 2.6.1 Search Relevance & Final Polish (`yandex.rs`, `models.rs`, `providers/mod.rs`, `searchCore.ts`, `CommandPalette.svelte`, `SearchView.svelte`, `App.svelte`)**:
  - Upgraded Yandex Music search from `type=track` to `type=all`, parsing independent `best`, `artists`, `albums`, `playlists`, and `tracks` with regional availability flags (`available`).
  - Unified Spotlight and `SearchView` ranking, caching, and Cyrillic transliteration in `src/lib/searchCore.ts`; verified on `Daft Punk`, `Kai Angel`, `9mice`, `Ninajirachi`, and `Bushido Zho`.
  - Converted `Всё` category sections in `SearchView` to horizontal ribbons without native scrollbars, kept full grids in individual tabs, lightened the Top Result card, fixed `.top-search` width, and suppressed residual mouse focus on compact player buttons.

- **Phase 3.1 Silk Trends (`TrendsView.svelte`, `App.svelte`)**:
  - Redesigned `TrendsView.svelte` in Silk aesthetic with `Unbounded` headings, `ArtistLinks`, `splitTrackTitle` (track versions + `Explicit` badge), `SilkContextMenu` (right-click & `...`), pause-aware `.eq-bars` playing indicator, `content-visibility: auto`, `104px` Dock clearance, and `:focus-visible`-only outlines.

- **Search Layout Hotfix & Recap/Jam Navigation Cleanup (`SearchView.svelte`, `SilkFloatingDock.svelte`, `CommandPalette.svelte`, `App.svelte`)**:
  - Fixed horizontal ribbon card geometry (`.ribbon-card`, `.ribbon-item`, explicit `148px × 148px` `.sc-art`, `contain-intrinsic-size` separated for grids vs ribbons) so all album and playlist covers stay uniform squares without vertical stretching or long-title distortion.
  - Restored compact `.top-search` width (`max-width: clamp(300px, 26vw, 400px)`) in titlebar.
  - Cancelled Phase 3.2 (Recap) and Phase 3.3 (Jam): removed `Recap` and `Jam` from `SilkFloatingDock`, `CommandPalette` (Spotlight), and `App.svelte` navigation/background init (`jam.bindListeners`, `jam.restoreSession`, `wrappedEventActive`), deleted unused `RecapView.svelte` and `WrappedStoryModal.svelte`, and kept `RecapStore` + `RoomView.svelte` intact for Artist stats and future server use. Re-centered `SilkFloatingDock` without changing button sizes or spacing.

- **Phase 4.1 Silk Settings (`SettingsView.svelte`)**:
  - Reorganized settings into 9 Silk categories (`Аккаунт и источники`, `Внешний вид`, `Воспроизведение`, `Звук и AutoMix`, `Производительность`, `Хранилище и кэш`, `Система и интеграции`, `О приложении`, `Расширенные настройки`) with `Unbounded` headings, Silk surfaces, `RadixSlider`/`RadixSelect` for cache limit & Quality Lab recipe, `:focus-visible` input rings, responsive `.doh-grid`, collapsible Developer Tools, and 2-step confirmation for destructive cache clearing.

- **Phase 4.2 Sound, EQ & AutoMix (`EqualizerPanel.svelte`, `SpectrumVisualizer.svelte`, `SettingsView.svelte`)**:
  - Migrated `EqualizerPanel.svelte` to warm Silk tokens, `Unbounded` heading, unified card surfaces, `104px` Dock bottom clearance, and Silk-styled `.eq-seg-group` / `.eq-seg-btn` for AutoMix Style (`Classic` / `Intelligent` / `DJ Mix`); aligned `mix.preset` (`Auto` / `Fade`) across `EqualizerPanel` and `SettingsView`.

- **Phase 4.3 Mini-player & Modals (`App.svelte`, `radix-ui.css`, `WhatsNewModal.svelte`, `OnboardingModal.svelte`, `AccountModal.svelte`)**:
  - Redesigned `.mini-player-shell` in warm Silk glass with cover-accent radial glow, interactive click-to-seek `.mini-progress`, and `:focus-visible` rings; updated `.tb-vol-popover`, `radix-ui.css` primitives, OTA Update Modal, `WhatsNewModal`, `OnboardingModal` (updated Silk Dock/Tools copy), and `AccountModal` to Silk tokens and `Unbounded`.

- **Phase 4.4 Performance Lab (`SettingsView.svelte`)**:
  - Added on-demand **Performance Lab** card in the `Производительность` tab (zero background polling): displays active audio engine (`Native Rust` / `WebAudio`), process RSS & buffer fill/underruns, audio cache & `Hybrid Pre-render` stats, engine switcher, and cache clear action.

- **Audio Regression — Manual Skip Smooth Fade-Out (`native_audio.rs`, `commands.rs`, `lib.rs`, `api.ts`, `App.svelte`)**:
  - Wired `ManualSkipStyle::FilterCut` (`crates/flowly-audio`) via `native_audio_manual_skip_load` for manual `handleNext`/`handlePrev` skips in Native Rust mode, holding the outgoing deck until incoming readiness and executing smooth lowpass/highpass + gain cross-handoff without hard cuts or volume lock.

- **Phase 5 Cleanup & Regression Verification**:
  - Resolved all 82 Svelte warnings down to **0 errors, 0 warnings** without formal suppressions (`untrack`, `$state`, `<svelte:window>` hotkey capture, `line-clamp`, ARIA roles, dead CSS cleanup).
  - Verified backward compatibility of `groupLyricsWordSegments` with old cached lyrics and confirmed Recap/Jam/Snippets exclusion from navigation and background init.

- **Phase 5.1 Final Refinement**:
  - **Silk Profile (`ProfileView.svelte`, `SilkFloatingDock.svelte`, `App.svelte`, `CommandPalette.svelte`)**: Split Profile (`profile` tab) and Settings (`settings` tab) with independent Dock routes and `Unbounded` Artist-inspired Profile page (large circular avatar, personal banner, status & role badges, listening stats, rank & achievements shelf, Overview / Friends / Friends Leaderboard, Track of the Day, Pinned Playlists, inline editor, and cloud sync).
  - **Settings & Typography (`SettingsView.svelte`, `index.html`, `app.css`, `App.svelte`)**: Collapsed Yandex Music instructions/token form under `"Управление подключением"` when connected; removed UI font switcher & Google Fonts loading (standardized on `Expressway`, `Manrope`, `Unbounded` with migration of `flowly_ui_font`); redesigned `Цензура` (`FckCensorData`) and `ИИ-музыка` (`Slopless`) cards so category icons sit on headers with consistent row hierarchy.
  - **Silk Titlebar & Floating Dock (`App.svelte`, `SilkFloatingDock.svelte`)**: Integrated borderless Titlebar into dynamic Now Playing background with subtle top readability gradient and accent-tinted Spotlight trigger; refined Floating Dock with higher-opacity accent-tinted surface, no outer border, pill active indicator, 20px icons, and `:focus-visible`-only outlines.
  - **Playback Previous (`prevDecision.ts`, `prevDecision.test.mjs`, `App.svelte`, `native_audio.rs`, `commands.rs`)**: Restored standard Previous behavior across all controls (`> 3s` restarts current track preserving play/pause state without `ManualSkip`, `<= 3s` or fast double-press switches to previous track, no previous track restarts current track) plus `native_audio_cancel_transition`.

- **Phase 5.2 Cloud Listening Stats**:
  - **SQL Migration & Contract (`supabase/migrations/202612310001_cloud_listening_stats.sql`, `docs/CLOUD_LISTENING_STATS.md`)**: Prepared idempotent `listening_events` + `user_listening_totals` tables with strict RLS (`auth.uid() = user_id`), `SECURITY DEFINER` RPCs (`ingest_listening_events`, `migrate_legacy_listening_stats`, `get_my_listening_stats`), and cross-platform iOS/Android contract. **Not yet applied to production.**
  - **Desktop Tracking & Sync (`src/lib/listeningTracker.ts`, `src/lib/cloudStatsSync.ts`, `src/lib/supabase.ts`, `src/App.svelte`)**: Unified actual playback tracking for both Native Rust and WebAudio backends (excluding pause, buffering, seek jumps, and AutoMix double-counting), persistent offline queue with 5-minute batching + graceful shutdown flush + exponential backoff, and safe one-time legacy migration preserving the 238h+ baseline.
  - **Silk Profile Integration (`src/lib/components/ProfileView.svelte`)**: Integrated cloud + pending + local period stats (`За день`, `За неделю`, `За месяц`, `За всё время`) and unobtrusive sync status pill.

## Checks
- `npm run check`: **0 errors, 0 warnings**
- `node --test src/lib/*.test.mjs`: **26/26 passed** (including `prevDecision.test.mjs` and `cloudListeningStats.test.mjs`)
- `cargo check` & `cargo test -p flowly-audio`: **22/22 passed**
- `cargo build`: **succeeded**
- Live acceptance (Dev, `desktop-silk`, Flowly-only processes): verified Silk Profile, collapsed Yandex auth, redesigned Censor/AI cards, borderless Titlebar, Floating Dock, `Previous` `>3s` restart, and runtime footprint (`flowly.exe` `93.2 MB WS`, Flowly+child WebView2 `225.2 MB WS`, `5.7%` of 1 core during playback).
