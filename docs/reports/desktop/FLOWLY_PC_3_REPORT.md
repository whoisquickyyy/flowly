# FLOWLY PC 3 REPORT — Rotor Session Engine 2.0 & PlaybackContext

> Ветка: `main`
> Атомарный коммит `flowly-core`: `f7197cd` (`feat(flowly-core): add PlaybackContext, queue_generation, and lock-free play report`)
> Дата: 2026-12-16

---

## 1. Rotor Session Engine 2.0 (lock-free)

- **`src-tauri/src/providers/mod.rs`**:
  - Добавлен `ProviderRegistry::fetch_wave_batch_lockfree`: использует схему `prepare_rotor_fetch` (короткий read lock) → `execute_rotor_fetch` (без каких-либо блокировок) → `commit_rotor_fetch` (проверка `wave_generation` и `auth_epoch`, отбрасывание устаревших ответов) → `finalize_rotor_batch`.
  - При ошибках или пустом ответе Rotor **никогда** не подменяет рекомендации любимыми треками или медиатекой.
- **`src-tauri/src/commands.rs`**:
  - `start_my_wave` и `refill_wave_if_needed` переведены на `fetch_wave_batch_lockfree` с проверкой `queue_generation` и `auth_epoch` перед записью в `player.queue`.
  - В `report_wave_feedback`, `rotor_track_started` и `dislike_track` убраны сетевые вызовы под глобальным `registry.write()` lock: используются `prepare_play_report_request` / `prepare_track_started_request` + `send_prepared_post` и `set_track_dislike_with_context(&self, ...)`.

---

## 2. Typed `PlaybackContext` & `queue_generation`

- **`crates/flowly-core/src/models.rs`** (атомарный коммит `f7197cd`):
  - Добавлен `PlaybackContext` (`Neutral`, `WavePersonal`, `WaveArtist`, `WaveTrack`, `WaveStation`, `LikedTracks`, `Playlist`, `Album`, `Artist`, `Search`, `Chart`, `LocalLibrary`, `Together`, `Custom`).
  - Реализованы `is_wave()`, `context_key()` (независимо от отображаемого заголовка) и `yandex_play_context()`.
  - В `PlayerState` добавлены `#[serde(default)] playback_context: PlaybackContext` и `#[serde(default)] queue_generation: u64` (полная обратная совместимость со старыми сохранёнными сессиями).
- **`src-tauri/src/player.rs`**:
  - При восстановлении сохранённой волновой сессии выставляется `PlaybackContext::WavePersonal`.
- **`src-tauri/src/commands.rs`**:
  - В `play_track` / `play_track_inner` добавлен опциональный параметр `context: Option<PlaybackContext>`; при передаче новой очереди увеличивается `queue_generation`, а не-волновой контекст сбрасывает Rotor-сессию.
  - В `next_track` удалён `need_autopilot`, который ранее автоматически превращал обычную очередь (плейлист, альбом, локальная библиотека, Together) в Мою волну по окончании треков.
  - В `disconnect_source` (logout/смена аккаунта) увеличивается `queue_generation`, сбрасываются `wave_active` и `playback_context`.
- **Frontend (`src/lib/types.ts`, `src/lib/api.ts`, `src/lib/jamStore.svelte.ts`)**:
  - Добавлены типы `PlaybackContext` и поля `PlayerState`; `jamStore.svelte.ts` передаёт `{ kind: 'together', room_id }`.
  - Сохранены Smart Mix / PlaybackTimeline на будущий PC 6; дизайн и стили Svelte не изменялись.

---

## 3. Wave Feedback & Context Isolation

- `rotor_track_started` отправляет `trackStarted` только при `wave_active && playback_context.is_wave()`.
- `report_wave_feedback` отправляет `/plays` с реальным контекстом (`playback_context.yandex_play_context()`), а `radioSessionId`, `batchId` и `rotor_deferred` (`trackFinished`/`skip`) добавляются **только** при `is_wave == true`.
- `dislike_track` передаёт `is_wave` в `set_track_dislike_with_context`, добавляет `"dislike"` в `rotor_deferred` только в волне и переключает трек строго в рамках текущего контекста.

---

## 4. PC 2 Follow-up (подтверждение)

- `device_os`: на Windows передаётся `"win32"` (исправлено в `fa96ef3`).
- `search_page` и `CollectionLoadResult`: экспонированы через `search_grouped_page` и `get_all_playlists_status` и подключены в `src/lib/api.ts` (`fa96ef3`).
- Изоляция legacy-кеша: `allow_legacy = (quality == 0 && auth_epoch <= 1)` (`fa96ef3`).
- Защита кешированного файла при HTTP-стриминге: ref-counted `protect_path`/`unprotect_path` в `flowly-core` (`5b236d2`) + RAII `ProtectedPathGuard` в `proxy_server.rs` (`fa96ef3`).

---

## 5. Тесты и проверки

| Проверка | Команда | Результат |
|---|---|---|
| `flowly-core` unit tests | `cargo test --manifest-path crates/flowly-core/Cargo.toml` | **100 passed; 0 failed** |
| `src-tauri` unit tests | `cargo test --manifest-path src-tauri/Cargo.toml` | **10 passed; 0 failed** (включая новые регрессионные тесты `playback_context_isolation_and_title_independence` и `lockfree_rotor_does_not_hold_write_lock_and_discards_stale_response`) |
| Frontend typecheck | `npm run check` (`svelte-check`) | **0 errors**, 24 pre-existing warnings |
| Dev-запуск Desktop | `npm run tauri dev` | Запущен для ручной приёмки |

---

Ожидаю подтверждения для старта **Phase PC 4 (Lyrics Engine V2)**.
