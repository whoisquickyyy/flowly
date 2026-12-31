# Flowly 2.0 — Cloud Listening Stats (Phase 5.2)

## 1. Old Architecture (Pre-Phase 5.2)
- **Local storage**: `RecapStore` (`src-tauri/src/recap.rs`) stores up to `10,000` `ListenEvent` records in `%APPDATA%\com.flowly.music\listening_history.json`.
- **Native Audio gap**: `handleDeckTimeUpdate` in `src/App.svelte` exited early when `audioEngineBackend === 'native'`, so new plays were not recorded under the default Native Rust engine.
- **Total time calculation**: `src/lib/badges.ts` (`getRankProgress`) computed `totalMinutes = floor(recap.totalSec / 60) + collection.collectionMinutes` (combining `listening_history.json` with liked track durations — e.g. `238h 32m` / `14,312 min`).
- **Supabase**: `profiles.total_minutes` existed and was read for friend profiles and leaderboard, but Desktop never wrote `total_minutes` or synced listening events.

## 2. New Architecture (Multi-Device, Idempotent, Offline-First)
- **Actual Playback Tracker (`src/lib/listeningTracker.ts`)**:
  - Works identically for both **Native Rust** and **WebAudio** backends.
  - Accumulates actual played seconds only while `isPlaying === true`, excluding pause, buffering (`delta <= 0`), and seek jumps (`delta > 2.5s` or `< 0`).
  - Prevents AutoMix double-counting by tracking a single active `trackId` session and flushing on track switch.
  - Triggers local `recordListen` once per track session (when threshold is reached) and emits `QueuedListenEvent` segments (with unique `client_event_id`) on track switch, long pause, or 60s continuous playback.
- **Persistent Queue & Batch Sync (`src/lib/cloudStatsSync.ts`)**:
  - Persists unsynced events in `localStorage` (`flowly_cloud_stats_queue_v1:<userId>`).
  - Flushes in batches of up to 100 events **every 5 minutes** (`300_000 ms`), on `online`, and on graceful app shutdown (`beforeunload`).
  - Uses exponential backoff (`30s -> 60s -> 120s -> 300s -> 600s`) on network/server errors without audio-thread blocking or per-second polling.
- **Safe One-Time Legacy Migration**:
  - Saves a local backup (`flowly_legacy_stats_backup_v1:<userId>`) of the user's pre-migration baseline (`recap.totalSec + collectionMinutes * 60`).
  - Calls `migrate_legacy_listening_stats(p_migration_id, p_device_id, p_legacy_seconds, p_legacy_plays)` once.
  - Server-side `user_listening_totals.legacy_migration_id` + `GREATEST(...)` guarantees zero data loss and zero double-counting even if interrupted and retried.

## 3. Cross-Platform Contract (iOS & Android)
All platforms share the same Supabase RPCs and event payload:
```json
{
  "p_device_id": "ios-uuid | android-uuid | desktop-uuid",
  "p_events": [
    {
      "client_event_id": "deviceId:timestampMs:seq",
      "track_id": "123456",
      "track_title": "Track Title",
      "artist_name": "Artist",
      "source": "yandex",
      "listened_seconds": 184,
      "played_at": "2026-12-31T15:00:00.000Z"
    }
  ]
}
```
- **Ingestion**: `POST /rest/v1/rpc/ingest_listening_events`
- **Read**: `POST /rest/v1/rpc/get_my_listening_stats` with `{ "p_tz_offset_min": -240 }`
- **Legacy migration**: `POST /rest/v1/rpc/migrate_legacy_listening_stats`

## 4. Supabase Load & Request Estimate
- **Steady-state playback**: 1 RPC request (`ingest_listening_events`) every **5 minutes** (~12 requests/hour per active user).
- **Profile open**: 1 RPC request (`get_my_listening_stats`) on demand.
- **Idle / paused**: **0 requests**.

## 5. Safe Production Apply & Rollback Plan
- **Apply**: Run `supabase/migrations/202612310001_cloud_listening_stats.sql` in Supabase SQL Editor (or `supabase db push`) **only after user confirmation**. All DDL uses `if not exists` / `create or replace`.
- **Non-destructive Rollback** (preserves all accumulated `listening_events` and `user_listening_totals` data):
  ```sql
  revoke execute on function public.get_my_listening_stats(integer) from authenticated;
  revoke execute on function public.migrate_legacy_listening_stats(text, text, bigint, bigint) from authenticated;
  revoke execute on function public.ingest_listening_events(text, jsonb) from authenticated;
  drop function if exists public.get_my_listening_stats(integer);
  drop function if exists public.migrate_legacy_listening_stats(text, text, bigint, bigint);
  drop function if exists public.ingest_listening_events(text, jsonb);
  -- Keep listening_events, user_listening_totals, and profiles.total_minutes intact so zero events are lost.
  ```
