# Flowly — Phase 13B: Rotor Session Engine 2.0 — Final Report

**Статус:** Реализация, Rust-тестирование (`35 passed`), пересборка `FlowlyCore.xcframework` и установка на физический `iPhone 812` завершены. Ожидает ручной проверки на устройстве перед переходом к Phase 13C.

---

## 1. Shared Rust Core (`crates/flowly-core`)

### 1.1. Постоянная Rotor-сессия и неблокирующий конвейер (`providers/yandex.rs`)
- Введена архитектура `prepare_rotor_fetch` -> `execute_rotor_fetch` -> `commit_rotor_fetch` (`RotorFetchSnapshot`, `RotorFetchOutcome`), выполняющая сетевые запросы `/rotor/session/new`, `/rotor/session/{sid}/tracks` и `/rotor/session/{sid}/clone` **без удержания write-блокировки `YandexMusicProvider`**.
- Исправлена передача `queue` (`[prev, current]`) в запросах Rotor, а также сохранение `session_id` и `batch_id` между догрузками без пересоздания `/rotor/session/new`.
- `rotor_post_with_client` переведён на `Self::check_response(resp)` (закрыт пробел 13A для Rotor-запросов: явная обработка `401/403` -> `Unauthorized` и `429` -> `RateLimited { retry_after_secs }`).
- Ошибки сети, `401` и `429` больше не сбрасывают активную `rotor_session` и не теряют накопленные `rotor_deferred` фидбеки — повторный запрос продолжает ту же сессию и отправляет отложенные события. Подмена медиатекой полностью исключена.

### 1.2. Cross-mood история, защита от повторов и смена настроений
- Добавлены `wave_generation: u64` и ограниченная `wave_recent_history: VecDeque<String>` (до 200 треков).
- При смене настроения/seeds (`set_wave_tuned_seeds`) или `reset_rotor()` инкрементируется `wave_generation` (устаревшие ответы с прежним поколением или `auth_epoch` отбрасываются в `commit_rotor_fetch`), но `wave_recent_history` **сохраняется между сменами настроений** (очищается только при `set_credentials` / смене аккаунта).
- Любимые треки пользователя **не исключаются**, если они действительно рекомендованы Rotor и отсутствуют в текущей очереди и `wave_recent_history`.

### 1.3. Изоляция контекстов и обратная связь
- Добавлены `queue_rotor_feedback` (синхронная постановка `trackFinished`/`skip`/`dislike` с привязкой к `rotor_batch_id` до вызова следующего батча), `prepare_track_started_request` (`trackStarted`), `report_play_with_context` (передаёт реальные `context`/`contextItem`, добавляет `radioSessionId`/`batchId` и `rotor_deferred` **только** при `is_wave = true`), `set_track_dislike_with_context` и `fetch_similar_tracks` (`/tracks/{id}/similar`).

### 1.4. UniFFI-экспорты (`lib.rs`)
- Добавлены `FfiWaveBatch`, `wave_fetch_lock: Arc<tokio::sync::Mutex<()>>` (сериализация параллельных запросов батчей без блокировки аудио/библиотеки), `wave_start`, `wave_next_batch`, `wave_track_started`, `wave_queue_feedback`, `report_play`, `set_track_dislike_with_context`, `similar_tracks`.
- Сохранена обратная совместимость `set_wave_seeds`, `wave_next`, `wave_report_play`, `set_track_dislike` для Desktop.

---

## 2. Интеграция iOS (`PlayerStore.swift`)

- `startWave(seed:)` вызывает `core.waveStart(seeds:excludeIds:currentTrackId:)`, сохраняет `rustWaveGeneration`, фиксирует `trackStarted` и при сбое откатывает контекст/очередь без подмены медиатекой.
- При достижении конца очереди в режиме Волны `playNext` вызывает `continueWave(...)` (`core.waveNextBatch(...)` с сохранением текущей Rotor-сессии) вместо сброса через `startWave` и никогда не зацикливает старый буфер.
- Заблаговременная догрузка (prefetch) переведена на порог `<= 4` оставшихся треков с защитой от конкурентного дублирования (`isPrefetchingWave`) и синхронной постановкой `waveQueueFeedback` до запроса `waveNextBatch`.
- `reportPlayInBackground` передаёт фактический `PlaybackContext.apiContext`; обычные альбомы/плейлисты/чарт/поиск больше не отправляют `"context": "radio"` и не загрязняют `rotor_deferred`.
- `dislikeAndSkipCurrent` использует `setTrackDislikeWithContext`, а `appendSimilarToQueue` переведён с `waveNext()` на `core.similarTracks(trackId:)`.

---

## 3. Тестирование и сборка

- **Rust unit tests (`cargo test --manifest-path crates/flowly-core/Cargo.toml -p flowly-core -j 2`):**
  - `35 passed; 0 failed; 0 ignored` (включая 4 новых детерминированных mock-HTTP теста: `rotor_continuous_session_and_feedback_ordering`, `rotor_mood_change_discards_stale_response_and_preserves_history`, `rotor_network_error_preserves_session_and_deferred_feedbacks`, `rotor_context_isolation_non_wave_does_not_touch_deferred`).
- **Сборка и установка (`./scripts/dev-ios.sh --force-rust -j 2`):**
  - `** BUILD SUCCEEDED **` за `59s` (Rust Core: `21s`, Xcode: `28s`, Install: `8s`, Launch: `1s`).
  - Установлено и запущено на `iPhone 812` (`app.caracal657.orangutan8607`).
- **Свободное место на диске (`/`):** `8.3 GiB` до сборки, `8.2 GiB` после сборки.

---

## 4. Чек-лист ручной проверки на iPhone

1. Запустить «Мою волну» на Главной и прослушать/пролистать более одного батча треков (10+ треков подряд) — очередь плавно догружается до окончания буфера, без зацикливания старых треков по кругу.
2. Быстро переключить настроение («Любое» -> «Бодрое» -> «Спокойное») — воспроизведение переходит на новое настроение без наплыва устаревших ответов и без массовых повторов уже звучавших треков.
3. Поставить дизлайк треку в Волне — трек пропускается и больше не возвращается.
4. Запустить альбом/плейлист/чарт и нажать «Добавить похожие» (`appendSimilarToQueue`) — добавляются похожие треки без влияния на «Мою волну».
5. Кратковременно включить/выключить авиарежим при догрузке Волны — при обрыве связи Волна не подменяется медиатекой, а после восстановления сети корректно продолжает текущую сессию.
