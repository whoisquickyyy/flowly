# Phase PC 5.2.2 — Rotor Feedback, Queue Loop & Recorder Accuracy Fix

## 1. Подтверждённые первопричины

### A. Feedback Failure (`0 / 135`)
- **Критическая ошибка кортежа в `prepare_track_started_request`** ([crates/flowly-core/src/providers/yandex.rs](file:///c:/Projects/music-zcode/crates/flowly-core/src/providers/yandex.rs)):
  - Метод возвращал `(client, token, device_header, url, body)`, тогда как `send_prepared_post` и `commands.rs` ожидали `(client, url, token, device_header, body)`. В результате `trackStarted` отправлял HTTP POST на строку токена вместо `/rotor/session/{sid}/feedback/`.
- **Смешение статусов `queued` и `failed`**:
  - В `report_wave_feedback` события `skip` / `trackFinished` ставятся в `rotor_deferred` (для отправки с `/tracks`), но статус записи в `WaveRecorder` брался исключительно из ответа `/plays`, из-за чего отложенный Rotor-фидбек помечался как `failed`.
- **Исправление**:
  - Исправлен порядок кортежа в `prepare_track_started_request`.
  - `send_prepared_post` возвращает `Result<u16, String>` с HTTP-статусом, безопасной выжимкой тела ошибки (до 160 символов, без токенов) или `"timeout"`.
  - Введён `classify_feedback_result` с различением `queued`, `accepted`, `queued (plays timeout)`, `queued (plays HTTP ...)`, `timeout`, `failed (...)` и `lastFeedbackError` в `RotorDiagnostics`.

### B. Critical Queue Loop (прыжок на позицию 1 после `dislike` и зацикливание очереди)
- **Первопричина 1 (`dislike_track`)**: `dislike_track` ([commands.rs](file:///c:/Projects/music-zcode/src-tauri/src/commands.rs)) удалял текущий трек из `player.queue` (`retain`), оставляя `player.current_track` прежним, и вызывал `next_track(state, None)`. В `next_track` поиск `curr_idx` возвращал `None`, и ветка `None => 0` сбрасывала очередь на позицию `1` (`queue[0]`), запуская повтор всей последовательности (`SCROLLING → Omen → Everlong → ...`).
- **Первопричина 2 (`next_track` при `RepeatMode::All`)**: при `wave_on == true` и достижении конца очереди (или при `curr_idx == None`) логика не блокировала перенос `(i + 1) % len` на `0`.
- **Исправление**:
  - `dislike_track` запоминает `removed_idx` до удаления и переходит напрямую к `queue[removed_idx]` (или останавливает воспроизведение, если в Волне это был последний трек).
  - Выделена функция `pick_next_index_no_shuffle`: в режиме Волны (`wave_on = true`) переход на `0` при исчерпании очереди или `curr_idx == None` полностью исключён.

### C. Recorder Accuracy & Raw Rotor Batches
- **`rawBatches` 1–2 трека**: `WaveRecorder` ранее получал уже отфильтрованный список `RotorBatch.tracks`. В `RotorBatch` и `fetch_wave_batch_lockfree_with_raw` ([providers/mod.rs](file:///c:/Projects/music-zcode/src-tauri/src/providers/mod.rs)) проброшен исходный `raw_tracks` до фильтрации `exclude_ids` и `soft_history`.
- **`inRecentHistory` / `isCrossSessionRepeat`**: проверялись после `commit_rotor_fetch` (который сам добавлял текущий батч в `wave_recent_history`), из-за чего первые прослушивания помечались как повторы. Теперь используется снимок истории до коммита (`prev_hist_set` / `session_start_history`).
- **`track_origin`**: заменён `insert` на `entry(...).or_insert(...)`, чтобы исходная привязка к первому батчу не перезаписывалась.
- **`listenedSec`**: в [App.svelte](file:///c:/Projects/music-zcode/src/App.svelte) передаётся фактическое время прослушивания `recapSession.listenedSec` без учёта seek и пауз.

## 2. Регрессионные тесты и верификация

- `cargo test --manifest-path crates/flowly-core/Cargo.toml rotor`: **8 passed, 0 failed**.
- `cargo test --manifest-path src-tauri/Cargo.toml`: **19 passed, 0 failed** (включая 5 новых тестов: `wave_skip_never_rewinds_queue_to_start`, `wave_dislike_never_rewinds_queue_to_start`, `wave_exhaustion_stops_instead_of_looping_old_tracks`, `wave_feedback_distinguishes_queued_accepted_timeout_and_failed`, `wave_recorder_does_not_mark_first_play_as_repeat_and_preserves_origin`).
- `npm run check` (`svelte-check`): **0 errors**.
- `cargo build --manifest-path src-tauri/Cargo.toml`: одна инкрементальная сборка.
- AutoMix, EQ и дизайн не изменялись; к PC 6 не переходим.
