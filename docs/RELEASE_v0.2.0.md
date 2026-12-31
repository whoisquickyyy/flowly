# Flowly Desktop v0.2.0 — Release Candidate Package

## 1. Windows Release Artifacts & SHA-256 Checksums
- `Flowly_0.2.0_x64-setup.exe` (NSIS Installer, 8.18 MiB)
  - SHA-256: `2849C0994B584EE56B90027564565E0D7B9DEFF6077A55FD9D530D50B0FAE6C0`
- `Flowly_0.2.0_x64_en-US.msi` (MSI Installer, 11.92 MiB)
  - SHA-256: `49D50322C7F9A63119EE1FD73B8A631199EE1FD73B8A50C6FAE2EEC9B4E06C9B025D5CC938C031A3`
- `flowly.exe` (Standalone Binary)
  - SHA-256: `7CBAEFEB4C51FB9B50F879114CA3DB7A0544FAB36E2E5705C473AAFE4D8D6479`

---

## 2. GitHub Release Notes

### Русский
**Flowly 2.0 Silk** — крупное обновление десктоп-плеера с переработанным интерфейсом Silk, нативным Rust-аудиодвижком и социальными функциями:

- **Flowly 2.0 Silk UI**: новый визуальный язык Silk (`Unbounded` + `Expressway`), динамические OKLCH-палитры по обложкам, центрированный `SilkFloatingDock`, интегрированная верхняя панель без жёстких границ и единая политика фокуса (`data-input-modality`).
- **Native Rust Audio Engine**: перенос основного аудиодвижка на нативный Rust (CPAL + Symphonia + `rubato`) с бесшовной работой в трее, 10-полосным эквалайзером, EBU R128 нормализацией (`-14 LUFS`) и плавным `FilterCut`-переходом при ручном переключении треков (WebAudio сохранён как резервный режим).
- **AutoMix 2.0 & AnalysisV2 v5**: режимы `Classic`, `Intelligent` и `DJ Mix` с синхронизированными визуальными переходами и изолированной обработкой UNCUT/UGC-треков.
- **Друзья и облачная статистика**: блок «Друзья» в Now Playing (Supabase Realtime, TTL 180с, настройки приватности), обновлённый профиль пользователя и персистентная облачная синхронизация времени прослушивания.
- **Коллекции, Тренды и Настройки**: переработанные экраны Плейлистов, Альбомов, Исполнителей, Библиотеки, Трендов, Настроек и Performance Lab.

### English
**Flowly 2.0 Silk** is a major release introducing the Silk design language, native Rust audio engine, and social listening features:

- **Flowly 2.0 Silk UI**: redesigned Silk interface (`Unbounded` + `Expressway`), dynamic OKLCH cover-derived palettes, centered `SilkFloatingDock`, integrated seamless titlebar, and unified focus policy (`data-input-modality`).
- **Native Rust Audio Engine**: native Rust playback pipeline (CPAL + Symphonia + `rubato`) with tray continuity, 10-band EQ, EBU R128 normalization (`-14 LUFS`), and smooth `FilterCut` manual skip transitions (WebAudio preserved as fallback).
- **AutoMix 2.0 & AnalysisV2 v5**: `Classic`, `Intelligent`, and `DJ Mix` modes with synchronized visual handoffs and strict UNCUT/UGC isolation.
- **Friends Activity & Cloud Stats**: Now Playing Friends section (Supabase Realtime, 180s TTL, opt-in privacy toggles), standalone Silk Profile, and persistent multi-device cloud listening stats.
- **Collections, Trends & Settings**: refined Playlists, Albums, Artists, Library, Trends, Settings, and Performance Lab.

### Известные ограничения / Known Limitations
- **Supabase migrations pending production apply**: `202612310001_cloud_listening_stats.sql` and `202612310002_friends_activity.sql` are verified in isolated PGlite SQL tests and must be applied to production Supabase before cloud stats & Realtime Friends Activity become active for end users (until then, the client gracefully falls back to local stats and `profiles.now_playing`).
- **OTA Signing Key**: local builds skip `.sig` artifact generation when `TAURI_SIGNING_PRIVATE_KEY` is unset; CI release workflow (`.github/workflows/release.yml`) generates signed OTA artifacts using GitHub Actions secret `TAURI_SIGNING_PRIVATE_KEY`.
- **`src-tauri` unit tests (`analysis_v2::tests`)**: 4 `analysis_v2` tests require `effective_analysis_key` alignment; running `src-tauri --lib` tests on Windows requires a Common Controls v6 manifest (`TaskDialogIndirect` in `comctl32.dll`).

---

## 3. Supabase Production Migration Order, iOS Compatibility & Rollback

### iOS / Cross-Platform Compatibility
- `profiles.total_minutes` and `profiles.total_seconds` remain intact and updated atomically, so existing iOS/Android clients reading `profiles` continue working without breaking changes.
- `profiles.now_playing` / `profiles.now_playing_at` remain present on `profiles` for legacy compatibility, while new privacy-gated clients use `public.friends_activity` + `public.user_privacy_settings` (`docs/FRIENDS_ACTIVITY_CONTRACT.md`).

### Apply Order (Requires Explicit User Confirmation)
1. Apply `supabase/migrations/202612310001_cloud_listening_stats.sql` (creates `listening_events`, `user_listening_totals`, RLS, and RPCs `ingest_listening_events`, `migrate_legacy_listening_stats`, `get_my_listening_stats`).
2. Apply `supabase/migrations/202612310002_friends_activity.sql` (creates `user_privacy_settings`, `friends_activity`, `are_accepted_friends`, RLS, Realtime publication entry, and RPCs `get_my_friends_privacy`, `set_friends_privacy_settings`, `upsert_friend_activity`, `get_friends_activity`).

### Non-Destructive Rollback Plan
- **Do NOT drop tables** (`listening_events`, `user_listening_totals`, `friends_activity`, `user_privacy_settings`) so accumulated user data is preserved.
- To disable RPC ingestion/Realtime without data loss:
  ```sql
  revoke execute on function public.ingest_listening_events(jsonb) from authenticated;
  revoke execute on function public.upsert_friend_activity(text, text, text, text, text, text, boolean, timestamptz) from authenticated;
  ```
- Client apps automatically queue listening events locally and fall back to local UI without crashing.

---

## 4. OTA Signing & Key Security
- Public key configured in `src-tauri/tauri.conf.json` (`plugins.updater.pubkey`).
- Private key (`TAURI_SIGNING_PRIVATE_KEY` + optional `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`) must **never** be committed to Git.
- Store the private key exclusively in:
  1. GitHub repository Secrets (`Settings -> Secrets and variables -> Actions -> TAURI_SIGNING_PRIVATE_KEY`) for `.github/workflows/release.yml`.
  2. An offline password manager / encrypted local vault for emergency manual builds.

---

## 5. Telegram Channel Announcement (RU)

**Flowly 2.0 Silk (v0.2.0) — Release Candidate**

Обновление **Flowly 2.0 Silk** уже почти готово к выходу:
- Новый интерфейс **Silk**: динамические палитры по обложкам, единая верхняя панель, `SilkFloatingDock` и обновлённые коллекции.
- **Нативный Rust-аудиодвижок**: плавный `FilterCut` при переключении, 10-полосный эквалайзер, EBU R128 нормализация и **AutoMix 2.0**.
- **Друзья и облачная статистика**: смотрите, что слушают друзья в реальном времени (с гибкими настройками приватности), и синхронизируйте историю прослушивания между устройствами.

Финализируем тестирование перед открытым релизом!
