# Глубокий аудит интеграции Яндекс Музыки (`FLOWLY_YANDEX_API_AUDIT.md`)

**Дата:** 2026-12-15  
**Область:** `crates/flowly-core/src/providers/yandex.rs`, `crates/flowly-core/src/lib.rs`, `crates/flowly-core/src/network/proxy.rs`, `crates/flowly-core/src/network/doh.rs`  
**Примечание:** Все литералы секретов (`SIGN_KEY`, `client_id`, `client_secret`, токены) отредактированы как `[REDACTED]`. Недокументированные детали API помечены явно.

---

## 1. Матрица возможностей (API vs Flowly)

| Область API Яндекс Музыки | Поддержка в Flowly | Ссылки на код и выявленные дефекты |
| :--- | :---: | :--- |
| **OAuth Device Flow** | **Partial** | `yandex.rs:1771-1829`: `POST oauth.yandex.ru/device/code` + `/token`. Захардкожен `device_name="Flowly (PC)"`, нет `.error_for_status()` перед `.json()`. |
| **Статус аккаунта и подписки** | **Partial / Bug** | `yandex.rs:153-180` (`GET /account/status`): читаются только `uid`, `displayName`, `login`. Поля `result.plus`, `result.subscription`, `result.permissions` не проверяются. `lib.rs:510-516` (`verify_yandex_token`) **не обновляет `lyrics_token`** (в отличие от `set_yandex_credentials` L465-474). |
| **Заголовки устройства** | **Bug** | `yandex.rs:118-137`: `X-Yandex-Music-Device` хардкодит `os=win32`; `device_id` генерируется из `SystemTime::now()` при каждом старте (`yandex.rs:61-67`, `lib.rs:419`). |
| **Rotor / Моя волна** | **Broken / Partial** | `yandex.rs:558-936`: `/rotor/session/new`, `/rotor/session/{sid}/tracks`, `/feedback/`, `/rotor/wave/last`. Множественные баги сброса сессии, пустого `exclude_ids` и фидбэка (см. `FLOWLY_WAVE_ENGINE_V2_PLAN.md`). |
| **Поиск и подсказки** | **Partial** | `yandex.rs:1601-1617` (`GET /search?type=track&page=0`), `1179-1188` (`type=artist`). Нет пагинации, отсутствуют заголовки клиента в `search`, нет `/search/suggest`. |
| **Треки, альбомы, артисты** | **Implemented** | `yandex.rs:1154-1547`: `/albums/{id}/with-tracks`, `/artists/{id}/brief-info`, `/artists/{id}/tracks` (стр. `0..2`, `page-size=100`), фолбэк `music.yandex.ru/handlers/artist.jsx`. |
| **Лайки и дизлайки** | **Bug** | `yandex.rs:344-421, 938-1026`: **`fetch_liked_tracks` никогда не пишет в `liked_cache`**, а `fetch_liked_albums` (L507) перезаписывает его; ошибки чанков `POST /tracks` глотаются (`.ok()?`); `set_track_like` не инвалидирует кеш; `set_track_dislike` глотает ошибки. |
| **Плейлисты и медиатека** | **Partial** | `yandex.rs:1028-1152`: жёсткое ограничение `.take(25)` плейлистов и `.take(150)` треков в фолбэке `POST /tracks`; неограниченный параллелизм запросов плейлистов под `RwLock::write`. |
| **Чарты и лендинг** | **Implemented** | `lib.rs:582-647`: `/landing/skeleton/main` → URI чарта или фолбэк `/landing3/chart`. Запросы выполняются последовательно. |
| **История и `/plays`** | **Partial / Bug** | `yandex.rs:794-835`: `/plays` хардкодит `"context": "radio"`, `"contextItem": "user:onyourwave"` даже для альбомов и плейлистов; ошибки глотаются (`let _ = ...`). |
| **Качество звука (FLAC / MP3)** | **Bug** | `yandex.rs:1644-1768`: **При `quality == 1` ("320 kbps") `resolve_playback_url` (L1666-1671) выбирает `bitrateInKbps <= 192` вместо 320 kbps!** `quality == 0` берёт FLAC (`/get-file-info` с HMAC `[REDACTED]`) или макс. MP3. |
| **TTL стриминг-URL** | **Bug** | `yandex.rs:48, 1625-1640, 1710-1714`: `resolve_cache` (`Mutex<HashMap>`) не имеет TTL — просроченные CDN-ссылки отдают `403`/`410`. |
| **Тексты песен (Lyrics V2)** | **Implemented** | `crates/flowly-core/src/lyrics_v2/providers_impl.rs`: `/tracks/{id}/lyrics?format=LRC` (HMAC) → фолбэк `/supplement`. |
| **Видеошоты** | **Implemented** | `lib.rs:812-824`: `/tracks/{id}` → `backgroundVideoUri`. |
| **HTTP-пул, DoH, Retry, Rate Limits** | **Partial / Missing** | `network/proxy.rs:26-65`: общий `reqwest::Client` (`20s` timeout, `http1_only`, `shared_doh`), но `translate_lines` (`lib.rs:751`) и direct-URL в `resolve_and_cache_track` (`lib.rs:909`) создают новый `Client` каждый раз. **Retry/backoff и обработка `429 Retry-After` отсутствуют.** |
| **UniFFI и блокировки** | **Bottleneck** | `lib.rs:557-580`: `fetch_liked_tracks` и `fetch_playlists` держат `RwLock::write()` на время всех сетевых `.await`, блокируя старт треков и поиск. `.lock().unwrap()` в `yandex.rs:94,146,1625,1635,1710` несёт риск паники через FFI. |

---

## 2. Несоответствия и риски, требующие исправления (Phase 11C / 13A)

1. **Критично для Phase 11C (быстрые фиксы):**
   - Обновлять `self.lyrics_token` внутри `verify_yandex_token` (`lib.rs:510-516`).
   - Исправить выбор `320 kbps` при `quality == 1` (`yandex.rs:1666-1671`) или явно согласовать градацию (Lossless / 320 / 192).
   - Добавить TTL (5–10 мин) в `resolve_cache` и сброс при HTTP 403/410 (`yandex.rs:48, 1625-1640`).
   - Исправить `liked_cache` в `fetch_liked_tracks` (`yandex.rs:344-421`) и убрать перезапись из `fetch_liked_albums` (`507`).
   - Снять `tokio::sync::RwLock` с сетевых `.await` в `lib.rs` и заменить `.lock().unwrap()` на `unwrap_or_else(|e| e.into_inner())`.
2. **Для Phase 13A (Yandex Provider 2.0):**
   - Постоянный `device_id` (сохранённый в `data_dir`) и корректный `X-Yandex-Music-Device` (`os=iOS` для iOS-таргета).
   - Убрать жёсткие обрезки `.take(25)` плейлистов / `.take(150)` треков, добавить батч-запросы по 100 треков и семафор параллелизма (например, 4–6 запросов).
   - Добавить экспоненциальный backoff для `429` (`Retry-After`) и транзиентных `5xx` на идемпотентных `GET`-запросах.
   - Парсить статус Plus/подписки в `/account/status` для диагностики ограничений качества (FLAC).
   - Добавить `/search/suggest` и пагинацию поиска.
