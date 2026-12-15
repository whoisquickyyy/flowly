# Технический план Flowly Wave Engine 2.0 (`FLOWLY_WAVE_ENGINE_V2_PLAN.md`)

**Дата:** 2026-12-15  
**Проблема пользователя:** Низкое качество рекомендаций «Моей волны» по сравнению с официальным приложением Яндекс Музыки.  
**Принцип:** Сохранить и корректно использовать серверный интеллект Rotor API Яндекса вместо подмены локальными случайными рекомендациями.

---

## 1. Аудит полного жизненного цикла Rotor (Подтверждённые дефекты)

Статический анализ `yandex.rs`, `lib.rs` и `PlayerStore.swift` выявил **6 прямых причин** деградации рекомендаций:

1. **Уничтожение живой Rotor-сессии при старте и исчерпании очереди:**
   - `PlayerStore.startWave` (`PlayerStore.swift:378-405`) каждый раз вызывает `core.setWaveSeeds(...)`, а `set_wave_tuned_seeds` (`yandex.rs:193-196`) безусловно вызывает `self.reset_rotor()`, стирая `rotor_session`, `rotor_batch_id` и `rotor_prev`.
   - `PlayerStore.playNext` (`PlayerStore.swift:627-632, 649-652`) при достижении конца очереди вызывает `await startWave(...)` вместо продолжения текущей сессии через `waveNext()` — в итоге при каждом новом батче открывается `/rotor/session/new` с нуля!
2. **Пустые `exclude_ids`, `rotor_prev` и `queue` в запросах к Rotor:**
   - `lib.rs:518-524` (`wave_next`) вызывает `ym.fetch_wave_tracks()` (`yandex.rs:933-936`), передавая `&HashSet::new()` и `seed_track_id = None`.
   - Из-за `seed_track_id == None` поле `self.rotor_prev` (`yandex.rs:865-867`) **никогда не заполняется**, поэтому `queue` в `/rotor/session/new` и `/rotor/session/{sid}/tracks` (`yandex.rs:854-863`) **всегда пустой (`[]`)**!
3. **Игнорирование `history` и дедупликации:**
   - `PlayerStore.history` не передаётся в `wave_next`, а `playNext` (`PlayerStore.swift:642-643`) и `startWave` (`396-397`) не фильтруют уже прослушанные недавно треки — возникают повторы.
4. **Отсутствие `trackStarted` и потеря/гонка `trackFinished` / `skip`:**
   - Событие `trackStarted` не отправляется **нигде**.
   - В `playNext` (`PlayerStore.swift:629-657`) `reportPlayInBackground` вызывается **после** `startWave` (уже сбросившего сессию!) или параллельно с `waveNext()` prefetch, поэтому `trackFinished` / `skip` не успевает попасть в `rotor_deferred` до запроса `/tracks`.
   - Ветка `clone` (`yandex.rs:607-632`) вообще игнорирует `rotor_deferred`.
5. **Загрязнение Rotor-сессии обычными плейлистами и альбомами:**
   - `playNext` отправляет `reportPlayInBackground` → `waveReportPlay` (`yandex.rs:794-839`) для **любого** контекста (альбом, поиск, чарт), хардкодя `"context": "radio"`, `"contextItem": "user:onyourwave"` и записывая события в `rotor_deferred`!
   - `dislikeAndSkipCurrent` (`PlayerStore.swift:764-770`) делает двойной отчёт: `dislike` на захардкоженную станцию `user:onyourwave` (`yandex.rs:957-969`) + `skip`.
   - `appendSimilarToQueue` (`PlayerStore.swift:1066-1081`) вызывает `core.waveNext()`, двигая сессию «Моей волны», вместо `/tracks/{id}/similar`.

---

## 2. Архитектура Wave Engine 2.0 (Phase 13B–13C)

1. **Явное разделение контекстов (`PlaybackContext`):**
   - `wave(stationSeeds)` vs `editorial(playlist/album/chart/search)`.
   - События `rotor/session/{sid}/feedback/` (`trackStarted`, `trackFinished`, `skip`, `dislike`) отправляются **только** в контексте `wave`; обычные треки отправляют только `/plays` с реальным `context` и `contextItem`.
2. **Непрерывная Rotor-сессия и `WaveEngine` в Rust:**
   - Не вызывать `reset_rotor()` при продолжении той же станции или при дозагрузке в конце очереди.
   - Передавать текущий `active_track_id` + последние `queue` / `history` IDs в `wave_next` (`exclude_ids`), чтобы `rotor_prev` и `queue` в `/rotor/session/{sid}/tracks` были заполнены корректно.
   - При старте воспроизведения трека из Волны немедленно ставить в буфер/отправлять `trackStarted`.
   - Отправлять `trackFinished` / `skip` с реальным `played_sec` **до** запроса следующего батча `/tracks` (строгая последовательность, чтобы `feedbacks` ушли вместе с запросом новой порции треков).
   - Поддержать `like`/`dislike` внутри активного `rotor_session/{sid}/feedback/` и использовать `/tracks/{id}/similar` для `appendSimilarToQueue`.
   - Восстановление сессии при обрыве сети / перезапуске через `/rotor/session/{sid}/clone` (`restore_wave_session`, уже частично заготовлено в `yandex.rs:106-116`).
   - Взаимодействие с AutoMix/crossfade: `played_sec` при переходе с кроссфейдом фиксируется в момент старта исходящего перехода, а `trackStarted` следующего трека — при активации входящей деки.

---

## 3. Обязательные критерии приёмки Phase 13B–13D (зафиксировано в Phase 13A)

На физическом устройстве зафиксированы следующие дефекты текущей Волны, которые **обязательно** должны быть устранены и проверены в Phase 13B–13D:

1. **Исключение зацикливания очереди по кругу:** при достижении конца буфера Волна должна бесшовно догружать новые рекомендации из активной Rotor-сессии (`rotor_session`), а не зацикливать уже проигранную локальную очередь.
2. **Исключение многочисленных повторов между настроениями:** при переключении настроений/характеров (`setWaveSeeds`) или дозагрузке батчей необходимо учитывать cross-mood историю прослушиваний и `exclude_ids`, не повторяя одни и те же треки между сессиями настроений.
3. **Достаточная догрузка рекомендаций:** заблаговременное пополнение очереди (low-water mark / prefetch следующего батча при остатке ≤ 3–4 треков) и корректная передача `feedbacks` (`trackStarted`, `trackFinished`, `skip`, `dislike`) до запроса следующего батча.

## 4. Тестирование и методика сравнения с официальным приложением

1. **Детерминированные Rust-тесты (mock HTTP):**
   - Проверка сериализации `feedbacks` (`radioStarted` → `trackStarted` → `skip`/`trackFinished`) в одном batch-запросе `/tracks`.
   - Проверка сохранения `session_id`/`batch_id` при дозагрузке очереди и смене `seed` только при явном выборе новой станции.
   - Проверка фильтрации `history` + `queue` и отсутствия Rotor-событий при воспроизведении альбома.
2. **Методика контролируемого сравнения с официальным приложением Яндекс Музыки:**
   - На одном и том же аккаунте и одинаковых стартовых настройках («Любое» / «Бодрое») зафиксировать 20 последовательных треков с 5 быстрыми скипами (на 5-й секунде) и 5 полными прослушиваниями + лайками, сравнив: скорость адаптации жанра/настроения, долю дублей и реакцию на дизлайк.
