# FLOWLY PC 2 REPORT — Yandex API Reliability, Pagination & AudioCacheV2

> Ветка: `main`
> Атомарный коммит `flowly-core`: `6233329` (`feat(flowly-core): add StreamCacheWriter, public parse_track, and reliability tests`)
> Дата: 2026-12-16

---

## 1. Проверка завершения PC 1

- Подтверждено наличие отдельных коммитов PC 1 (`fe0916f`) и PC 1.1 (`4187ef8`) в `main`.
- В системе остаётся запущенным установленный экземпляр `aura-music.exe` (PID `26504` на момент проверки), поэтому интерактивный запуск `tauri dev` по-прежнему блокируется WebView2 user-data lock (`HRESULT 0x800700AA`). Полная dev-сборка Rust-бинарника (`cargo build`) выполнена успешно.

---

## 2. Миграция Yandex API и общих моделей на `flowly-core`

- **`src-tauri/src/models.rs`**: переключён на `pub use flowly_core::models::*;` (добавлено совместимое `#[serde(default)] background_video_url` в `Track`, обновлены инициализаторы в `local_library.rs` и `soundcloud.rs`).
- **`src-tauri/src/network/mod.rs`**: переключён на `pub use flowly_core::network::{doh, proxy};` (единый `DohResolver`, `shared_direct_client`, `parse_raw_retry_after_secs`, `send_with_idempotent_retry`). Удалены дубликаты `src-tauri/src/network/doh.rs` и `src-tauri/src/network/proxy.rs`.
- **`src-tauri/src/providers/mod.rs`**: переключён на `pub use flowly_core::providers::{yandex, MusicProvider, ProviderError};`, в `ProviderRegistry::from_secrets` сохранены прокси, токены, `device_id`, качество, восстановление `wave_session` и задаётся `yandex.set_device_os(std::env::consts::OS)`. Удалён дубликат `src-tauri/src/providers/yandex.rs` (1666 строк).
- **Перенесённые возможности `YandexMusicProvider`**:
  - Обработка HTTP 401/403/429/5xx (`ProviderError::Unauthorized`, `ProviderError::RateLimited { retry_after_secs }`).
  - `Retry-After` и backoff для идемпотентных запросов.
  - `RESOLVE_URL_TTL_SECS` (300 с) и инвалидация устаревших URL, изоляция по `auth_epoch` и качеству.
  - Персистентный `device_id` и корректный выбор качества (`0`/`1`/`2`).
  - Полная загрузка больших коллекций (`fetch_liked_track_ids` + батчевый `fetch_tracks_by_ids`), `fetch_playlists_with_completeness`, постраничный `search_page`.
- **Rotor и очередь воспроизведения** на этом этапе не изменялись (Tauri IPC контракты сохранены).

---

## 3. Интеграция `AudioCacheV2` с `proxy_server.rs` и совместимость со старым кешем

- **`crates/flowly-core/src/track_cache.rs`** (атомарный коммит `6233329`):
  - Добавлен `StreamCacheWriter` (`AudioCacheV2::begin_stream_write`, `write_chunk`, `commit`, `abort`, `Drop` cleanup `.tmp`) для потоковой tee-записи без буферизации всего трека в RAM и без задержки старта воспроизведения.
  - Добавлен `total_audio_files()`.
- **`src-tauri/src/track_cache.rs`**:
  - `TrackCache` переведён на обёртку над `Arc<AudioCacheV2>`.
  - Добавлен `TrackCache::scoped_key(source, account_scope, quality, url_or_id)` для изоляции кеша по провайдеру, аккаунту и качеству.
  - Добавлен `get_cached_scoped(scoped_key, legacy_key)`: сначала ищет в `AudioCacheV2` (`.mp3`/`.m4a`/`.flac`), затем безопасно читает существующий старый кеш Desktop (`.bin`/`.mime`).
  - Добавлен `try_begin_stream_write` с неблокирующей дедупликацией параллельных загрузок (`key_lock().try_lock()`).
- **`src-tauri/src/proxy_server.rs`**:
  - При попадании в кеш файл защищается через `cache.protect_path(...)` на время `serve_local_file` (защита от удаления/eviction и совместимость с Windows file locking) и снимается через `cache.unprotect_path(...)`.
  - При промахе сразу запускается upstream-стриминг с поддержкой HTTP `Range` (`206 Partial Content`, `Content-Range`, `Accept-Ranges: bytes`) и авто-возобновлением при обрывах (`bytes=<resume_from>-`).
  - При `200` (без Range) или полном `206` чанки параллельно отдаются плееру и пишутся в `StreamCacheWriter`; при ошибке сети или разрыве соединения `.tmp` удаляется через `abort()`.

---

## 4. Результаты тестов и проверок

| Проверка | Команда | Результат |
|---|---|---|
| `flowly-core` unit tests | `cargo test --manifest-path crates/flowly-core/Cargo.toml` | **99 passed; 0 failed** (включая новые тесты: `http_status_401_403_429_5xx_mapping`, `url_ttl_expiration_and_account_epoch_isolation`, `parallel_request_cancellation_leaves_provider_healthy`, `stream_cache_writer_commits_and_aborts_cleanly`, `stream_cache_writer_concurrent_read_and_write`, а также существующие тесты `Retry-After`, `CollectionLoadResult`, `AudioCacheV2` LRU/protection/account isolation/dedup) |
| `src-tauri` unit tests | `cargo test --manifest-path src-tauri/Cargo.toml` | **7 passed; 0 failed** (включая `preserves_legacy_bin_and_mime_cache_alongside_v2`, `cache_store_get_and_evict`, `range_parsing_clamps_and_validates`, `content_range_parses_full_and_partial`, `local_ext_allows_media_and_blocks_secrets`, `origin_allows_tauri_and_rejects_external`, `vault_round_trip_and_corrupt_backup`) |
| Frontend typecheck | `npm run check` (`svelte-check`) | **0 errors**, 24 pre-existing warnings |
| Desktop dev build | `cargo build --manifest-path src-tauri/Cargo.toml` | Успешно (`0.80s`, 0 ошибок) |

---

## 5. Следующий шаг

Ожидаю подтверждения для старта **Phase PC 3 (Rotor Session Engine 2.0 & PlaybackContext / Generations)**.
