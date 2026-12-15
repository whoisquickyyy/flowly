# Итоговый отчёт: Phase 11C — Rust Core Reliability & Networking Foundation (`FLOWLY_PHASE_11C_FINAL_REPORT.md`)

**Дата:** 2026-12-15  
**Статус:** Реализация завершена; **27/27** детерминированных unit-тестов `flowly-core` пройдены (`cargo test -p flowly-core -j 2`); пересборка `FlowlyCore.xcframework` и установка на `iPhone 812` выполнены успешно (`./scripts/dev-ios.sh --force-rust -j 2`, `BUILD SUCCEEDED`).  
**Коммиты:** `a811388`, `1e3ff10` (корневой репозиторий); `d22dbf9` (`ios/Flowly/Flowly`).

---

## 1. Подтверждённые корневые причины

1. **Сериализация запросов через `RwLock<YandexMusicProvider>` (`lib.rs`, `yandex.rs`):**
   - `fetch_liked_tracks`, `fetch_playlists`, `verify_yandex_token`, `set_track_like`, `set_track_dislike` брали эксклюзивный `self.yandex.write().await` на всё время многосекундных HTTP-запросов, блокируя `resolve_and_cache_track`, поиск и чарты.
   - В `yandex.rs` использовались `.lock().unwrap()` (риск паники через FFI при poisoned mutex).
2. **Отсутствие переиспользования `reqwest::Client` и политики retry (`ai.rs`, `lib.rs`, `network/proxy.rs`):**
   - `ai.rs`, `translate_lines` и direct-ветка `resolve_and_cache_track` создавали новый `reqwest::Client` на каждый вызов, теряя пул соединений и `shared_doh()`.
   - Отсутствовала обработка `429 Retry-After` и транзиентных `502`/`503`/`504` на идемпотентных GET-запросах.
3. **Неограниченный и небезопасный кеш `ios_audio/` (`lib.rs`, `track_cache.rs`):**
   - Отсутствовали лимит размера, LRU-вытеснение, атомарная запись через `.tmp`, дедупликация одновременных загрузок и защита файлов активной/предзагруженной дек.
   - При каждом cache hit вызывался `std::fs::read(&candidate)`, загружавший весь 30–80 МБ FLAC в RAM ради проверки 12-байтового заголовка; при загрузке весь ответ буферизовался через `resp.bytes().await`.
4. **Бессрочный кеш подписанных CDN URL (`yandex.rs`):**
   - `resolve_cache` хранил ссылки без TTL; после истечения подписи CDN возвращал `403`/`410` без инвалидации и повторного резолва.
5. **Ошибки `YandexMusicProvider` (`yandex.rs`, `lib.rs`):**
   - `fetch_liked_tracks` никогда не заполнял `liked_cache`, а `fetch_liked_albums` перезаписывал его треками альбомов; мутации `set_track_like` / `set_track_dislike` не сбрасывали кеш.
   - При `quality == 1` ("Оптимальное 320") выбирался битрейт `<= 192` kbps вместо `<= 320` kbps.
   - `verify_yandex_token` не обновлял `self.lyrics_token`.

---

## 2. Архитектурные изменения и модель блокировок

### 2.1. Конкурентность и изоляция аккаунтов
- **`YandexMusicProvider` (`crates/flowly-core/src/providers/yandex.rs`):**
  - Внутренние состояния `uid`, `liked_cache` и `resolve_cache` переведены на краткоживущие `std::sync::Mutex` (никогда не удерживаются через `.await`, все `.unwrap()` заменены на `.unwrap_or_else(|e| e.into_inner())`).
  - Добавлен монотонный `auth_epoch: AtomicU64`, увеличивающийся в `set_credentials(...)`, и `account_scope()` (`ym_uid_<uid>` / `ym_tok_<hash>` / `ym_anon`).
  - `fetch_liked_tracks`, `fetch_liked_albums`, `fetch_playlists`, `set_track_like`, `set_track_dislike` переведены на `&self`.
- **`FlowlyCore` (`crates/flowly-core/src/lib.rs`):**
  - `verify_yandex_token` клонирует `client` под `read().await`, выполняет `GET /account/status` **без блокировки**, затем на микросекунды берёт `write().await` для обновления учётных данных (при совпадении `auth_epoch`) и синхронизирует `self.lyrics_token`.
  - `fetch_liked_tracks`, `fetch_playlists`, `set_track_like`, `set_track_dislike` используют `self.yandex.read().await`, позволяя чартам, библиотеке, поиску и резолву треков выполняться параллельно.
  - При выходе или смене `uid` очищается кеш прежнего аккаунта (`ios_audio_cache.clear_account_scope`), не затрагивая публичные и чужие записи.

### 2.2. Единая сеть и политика retry
- **`crates/flowly-core/src/network/proxy.rs`:**
  - Добавлен `shared_direct_client()` (`OnceLock<Client>`) с `shared_doh()` и пулом соединений.
  - Добавлена функция `send_idempotent_with_retry`: ограниченные повторы (до 2) только для безопасных идемпотентных GET-запросов при `429` (с чтением `Retry-After`, зажатым в `[1..5]` с), `502`/`503`/`504` и транспортных timeout/connect ошибках. Мутации (`POST` лайков/дизлайков/ротора) не ретрятся автоматически.
- **`crates/flowly-core/src/ai.rs` и `lib.rs`:** переведены на переиспользуемые клиенты (`shared_ai_client()`, `shared_direct_client()`).

### 2.3. `AudioCacheV2` и жизненный цикл URL
- **`crates/flowly-core/src/track_cache.rs`:**
  - Реализован `AudioCacheV2` (бюджет по умолчанию **1024 МБ**, цель вытеснения 85% от лимита):
    - Изоляция ключей: `<account_scope>_ym_q<quality>_<track_id>` (и `public_direct_<md5>` для прямых ссылок).
    - Потоковая запись `response.chunk().await` в `<key>.tmp.<pid>.<seq>` с валидацией магических байтов первых 16 байт, лимитом файла 200 МБ и атомарным `rename`.
    - Чтение заголовка при cache hit через `read_audio_header_ext` (только 16 байт, без `std::fs::read`).
    - Дедупликация одновременных загрузок через `key_lock(&cache_key)`.
    - Защита активных/предзагруженных файлов (`protected_recent` на 3 слота + `protect_path`/`unprotect_path`) от LRU-вытеснения и очистка брошенных `.tmp.*` файлов.
    - Пользовательские офлайн-загрузки в `Documents/flowly_offline/` полностью отделены от потокового кеша и никогда не вытесняются.
- **URL TTL и контроль истечения (`yandex.rs`, `lib.rs`):**
  - `resolve_cache` хранит `CachedResolvedUrl` с `TTL = 300s`, `quality` и `auth_epoch`.
  - В `resolve_and_cache_track` при ответе CDN `403 Forbidden` или `410 Gone` выполняется инвалидация кэшированного URL и **однократный** повторный резолв.

### 2.4. Исправления провайдера Яндекс Музыки
- Исправлен `fetch_liked_tracks`: при `failed_chunks == 0` и неизменном `auth_epoch` заполняет `liked_cache`; при отказе всех чанков возвращает ошибку вместо тихого пустого списка.
- Удалена перезапись `liked_cache` из `fetch_liked_albums`.
- `set_track_like` и `set_track_dislike` сбрасывают `liked_cache`.
- Выделена чистая функция `YandexMusicProvider::select_best_mp3_info`: при `quality == 1` выбирается максимальный MP3 до `320 kbps` (ранее `<= 192`).

---

## 3. Результаты автоматических тестов и сборки

- **Rust unit-тесты (`cargo test --manifest-path crates/flowly-core/Cargo.toml -p flowly-core -j 2`):**
  - **27 passed, 0 failed, 0 ignored** (все 17 тестов Lyrics Engine V2 + 10 тестов Phase 11C/TrackCache).
  - Новые детерминированные тесты (без зависимости от живых API): `bitrate_selection_quality_0_1_2`, `account_switching_increments_epoch_and_clears_caches`, `resolve_cache_invalidation_removes_entry`, `audio_cache_v2_format_detection_and_header_read`, `audio_cache_v2_atomic_write_lru_and_protection`, `audio_cache_v2_account_isolation_and_tmp_cleanup`, `audio_cache_v2_inflight_dedup`, `retry_after_parsing_and_clamping`, `idempotent_retry_handles_429_and_bounds_attempts`, `set_credentials_syncs_lyrics_token_and_clears_on_logout`.
- **Сборка XCFramework и установка на `iPhone 812` (`./scripts/dev-ios.sh --force-rust -j 2`):**
  - Rust Core (`aarch64-apple-ios` release): `1m 50s`.
  - Xcode Build (`Debug`, `arm64`): **`BUILD SUCCEEDED`** (`27s`).
  - Установка (`7s`) и запуск (`1s`) на `iPhone 812` (`00008101-001A15313E06001E`) выполнены успешно.
- **Дисковое пространство (`/`):** до тестов `10 GiB` → после `cargo test` `8.8 GiB` → после пересборки XCFramework и установки на iPhone свободно **8.7 GiB**.

---

## 4. Оставшиеся ограничения (для Phase 11D / 13A)

- Перенос параметров `device_id`, `os=iOS` в `X-Yandex-Music-Device`, снятие лимита `.take(25)` плейлистов и полный редизайн Rotor запланированы в **Phase 13A–13D**.
- Профилирование потребления RAM/CPU и замеры `OSSignposter` в Instruments запланированы на **Phase 11D**.

---

## 5. Чек-лист ручной проверки на iPhone 12 (iOS 27)

1. **Холодный и тёплый старт:** профиль, медиатека и обложки восстанавливаются без задержки и мигания гостевого экрана.
2. **Воспроизведение FLAC и MP3 + переключение качества:** при качестве «Оптимальное (320)» треки играют стабильно в 320 kbps, при «Превосходное» — FLAC (при наличии Plus), переключение качества срабатывает для следующих треков.
3. **Быстрые скипы, перемотка и AutoMix:** нет зависаний при быстром переключении треков; плавный кроссфейд между деками.
4. **Lyrics Engine V2:** после входа через Yandex token сразу подгружаются тексты (включая Яндекс/LRCLIB/пословное караоке) без необходимости перезапуска.
5. **Библиотека, лайки и поиск во время воспроизведения:** лайк/дизлайк сразу обновляют состояние и не ломают список «Мне нравится»; поиск работает параллельно загрузке библиотеки и воспроизведению.
6. **Временная потеря сети и офлайн-загрузки:** при кратковременном обрыве сети или Авиарежиме уже скачанные офлайн-треки и кеш продолжают играть; после возврата сети поток восстанавливается.
7. **Фоновое воспроизведение и смена/выход из аккаунта:** воспроизведение в фоне и управление с экрана блокировки работают штатно; при выходе/смене аккаунта приватные кеши очищаются.
