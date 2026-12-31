# Flowly 2.0 — Friends Activity & Privacy Cross-Platform Contract

Unified server contract for **Desktop**, **iOS**, and **Android** clients using Supabase (`public.friends_activity`, `public.user_privacy_settings`, and Supabase Realtime).

## 1. Server Schema & Privacy Model
- **Opt-in by default**: `public.user_privacy_settings` (`share_now_playing = false`, `share_last_track = false`).
- **Minimal payload** in `public.friends_activity`:
  - `user_id` (`uuid`)
  - `track_id` (`text`, local paths hashed as `local:<md5>`)
  - `source` (`'yandex' | 'soundcloud' | 'vk' | 'local' | null`)
  - `title`, `artist` (`text | null`)
  - `artwork` (`https?://` URL only; never local file paths)
  - `is_playing` (`boolean`)
  - `session_id` (`text`, per-app-run UUID)
  - `updated_at`, `last_played_at` (`timestamptz`)
- **No sensitive data**: never store or transmit Yandex Music tokens, audio stream URLs, or local file paths.
- **Immediate server-side hiding**: disabling either toggle via `set_friends_privacy_settings(p_share_now_playing, p_share_last_track)` immediately clears live playing state and/or track metadata on the server.
- **Live TTL**: `180 seconds` (`updated_at >= now() - interval '180 seconds'`). Clients send a heartbeat every `60 seconds` only while actively playing.

## 2. RPC Endpoints
1. `get_my_friends_privacy()` -> `{ share_now_playing: boolean, share_last_track: boolean, updated_at: string | null }`
2. `set_friends_privacy_settings(p_share_now_playing, p_share_last_track)` -> `{ share_now_playing: boolean, share_last_track: boolean }`
3. `upsert_friend_activity(p_session_id, p_track_id, p_source, p_title, p_artist, p_artwork, p_is_playing, p_client_ts)` -> `{ ok: true, is_playing?: boolean, skipped?: string }`
   - Send **only** on:
     1. Track change
     2. Actual AutoMix handoff
     3. Pause / Resume
     4. Playback stop
     5. 60s heartbeat while actively playing
   - **Never** send 1-second track position ticks.
   - Multi-device conflict protection: stale/paused sessions cannot overwrite a newer active playing session.
4. `get_friends_activity()` -> array of accepted friends ordered by active playing first, then `last_played_at` / `updated_at` descending.

## 3. Realtime Subscription
- Single managed WebSocket connection per signed-in account:
  - `wss://<project>.supabase.co/realtime/v1/websocket?apikey=<anon>&vsn=1.0.0`
  - Join topic `realtime:public:friends_activity` with `user_token` (`access_token`) and `postgres_changes` (`event: '*'`, `schema: 'public'`, `table: 'friends_activity'`).
  - Send Phoenix heartbeat every `25s`; reconnect with exponential backoff on drop; refresh via `get_friends_activity()` on reconnect.
  - RLS on `public.friends_activity` enforces that only the owner and accepted friends (when privacy permits) receive rows.
