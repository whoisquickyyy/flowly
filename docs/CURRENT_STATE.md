# Flowly iOS — Current State (`ios-dev`)

- **Active Branch:** `ios-dev`
- **Desktop Sync Source:** `v0.1.22` (`95e4f66`), Agent Infrastructure (`facc7d0`), targeted fixes `095ad55`, `26f96c1`, `0079efc`, `f4a4ae9`
- **Wave Reliability Sync:** `0fc083c` (PC 5.2–5.4.3 + Wave Session Recorder)
- **Target Device:** Physical `iPhone 812` (iPhone 12, `arm64`, Wi-Fi). Simulator unused.

## Verified Baseline
- Rust unit & regression tests: **107/107 passing** (`cargo test --manifest-path crates/flowly-core/Cargo.toml -j 2 --lib`).
- iOS consolidated build & install (`./scripts/dev-ios.sh -j 2`): `** BUILD SUCCEEDED **`, deployed to `iPhone 812` in 1m 26s (`Rust Core: 35s`, `Xcode: 41s`, `Install: 8s`, `Launch: 1s`).
- **Network & Auth Regression Fix:**
  - `network/proxy.rs`: restored `.http1_only()`, `connect_timeout(10s)`, `pool_idle_timeout(15s)` with `read_timeout(20s)`.
  - `providers/yandex.rs` & `providers/mod.rs`: added system-DNS/proxy fallback client for `start_device_auth`, `poll_device_auth`, and `fetch_account_status_with_client`; mapped HTTP 401/403 explicitly to `ProviderError::Unauthorized` (never conflating transport errors with 401); exposed full `reqwest::Error` source chain in `ProviderError::Http`.
  - `lib.rs` & `PlayerStore.swift`: added `set_yandex_token` so Keychain token is set in Rust Core before `verifyAndSignIn` (preventing false `FlowlyError.Auth` when offline/transient network error occurs), localized `FlowlyError` messages, and auto-revalidation on `NWPathMonitor` recovery.
- Accepted iOS subsystems preserved: Atmosphere Glass/Classic/Adaptive, Eco Mode, Lyrics V2, UNCUT, My Wave / Rotor 2.0, Smart Preload 2.0, Loudness Normalization, Smart Mix 2.0, Playlist Mix, AutoMix Live, Performance Lab.

## Completed in Desktop v0.1.22 Sync
- **Phase 0:** `.agents/rules/flowly-ios-efficiency.md` (`trigger: always_on`), `docs/PROJECT_MAP.md`, `docs/CURRENT_STATE.md`, `scripts/diag-summary.sh`.
- **Smart Queue / Timeline (`smart_queue/`):** `AccountRecentHistory` / `RecentPlayEntry`, `decaying_track_repeat_penalty`, decaying artist diversity penalty, `AdaptiveWindowQuota`, `pick_unexplored_candidate_index`, `plan_smart_queue_chain`, near-tie seeded randomization, `protect_next_entry`, `reconcile_queue_order`, `jump_to_track_id`, `append_paginated_tracks`, `remove_track_id` (preserving iOS `playlist_mix.rs` & `tempo_first`).
- **Yandex UGC & AudioCacheV2:** UUID UGC skips pointless lossless FLAC request, `direct: true` stream URL handling, 4 KB header scan (`detect_audio_ext` / `read_audio_header_ext`) for padded MP3/Ogg/WAV, ref-counted `protect_path` / `unprotect_path`.
- **UNCUT & AnalysisV2:** `effectiveAnalysisKey` isolates UNCUT vs original audio in `TrackAnalyzer.shared` without breaking canonical `trackId` MusicIndex coverage; `resolvedPathCache` cleared when `censorBypassEnabled` toggles; real `AnalysisV2DiagnosticsSnapshot` counters (`requested`, `pending`, `completed`, `failed`, `cacheHits`).
- **AutoMix Lifecycle & Stall Fix:** `onApproachingEnd` handles `.idle`/`.cancelled` alongside `.fallback`; `scheduleShadowTransitionPlanIfPossible` protects active `.mixing`/`.scheduled` plans and preserves valid `pending` cue; `AudioEngineManager` verifies `engine.isRunning` + `incomingNode.isPlaying` before stopping `outgoingNode`, restarts `positionTimer` at handoff, records `executedDspPreset` and `PlaybackStallDiagnosticsSnapshot`.

## Pending Physical-Device Verification (2–3 min)
1. Normal track, UNCUT track, and user UGC MP3 playback.
2. Multiple natural AutoMix transitions (verify no post-handoff stall).
3. Original / Shuffle / Smart Mix mode switching without playback reset.
4. Seek / skip / pause, MusicIndex & AnalysisV2 counter growth in Performance Lab.
5. Classic / Eco Mode and brief network switch.

## Backlog (Do Not Expand Scope)
- Desktop & Android ports are handled separately on `main`.
- Translation improvements and expanded word-sync deferred to a dedicated phase.
