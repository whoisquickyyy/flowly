# Phase PC 5.4.1 — Yandex Rotor Protocol & Recommendation Recovery

## 1. Аудит диагностических JSON и протокола

### Сравнение двух журналов (`flowly-wave-report-2026-12-16-02-22-47.json` и `wave_session_recorder.json`)
- Оба файла содержат **31 батч** и **55 событий** (`53` уникальных `trackId`, совпадение `53/53`).
- Все 31 батч от Яндекса содержали по `rawCount = 5` треков; к концу сессии `acceptedCount` снизился до `1` из `5` (остальные уже были в `exclude_ids` или `skipped_ids`).
- В `flowly-wave-report` почти все события содержали `plays HTTP 400: {"name":"validate","message":"Parameters requirements are not met"}`.

### Первопричина HTTP 400 на `/plays` и `0 / 135` feedback
1. В `prepare_play_report_request` ([crates/flowly-core/src/providers/yandex.rs](file:///c:/Projects/music-zcode/crates/flowly-core/src/providers/yandex.rs)):
   - Отсутствовали обязательные поля `playId` (UUID v4) и `trackLengthSeconds`.
   - `timestamp` отправлялся как `f64` Unix epoch вместо строки **ISO-8601 UTC** (`YYYY-MM-DDTHH:MM:SS.sssZ`).
2. В `build_rotor_feedback_body` (`radioStarted`, `trackStarted`, `trackFinished`, `skip`, `dislike`):
   - `timestamp` также отправлялся как `f64` вместо ISO-8601 UTC; `batchId` передавался только внутри `event`, без верхнеуровневого `batchId`.
3. Ранее (PC 5.2.2) в `prepare_track_started_request` был перепутан порядок кортежа `(token, device_header, url)` с `(url, token, device_header)`.

## 2. Внесённые исправления

### [crates/flowly-core/src/providers/yandex.rs](file:///c:/Projects/music-zcode/crates/flowly-core/src/providers/yandex.rs) (коммит `84cc28e`)
- Добавлены `iso8601_utc_now()` (формат `YYYY-MM-DDTHH:MM:SS.sssZ`) и `new_play_id()` (UUID v4).
- Обновлены `prepare_play_report_request_with_duration` (добавлены `playId`, `trackLengthSeconds`, ISO-8601 `timestamp`) и `build_rotor_feedback_body` / `radioStarted` (ISO-8601 `timestamp` и `batchId` на верхнем уровне и в `event`).

### [src-tauri/src/commands.rs](file:///c:/Projects/music-zcode/src-tauri/src/commands.rs) & [src/App.svelte](file:///c:/Projects/music-zcode/src/App.svelte)
- В `report_wave_feedback` передаётся `track.duration` через `prepare_play_report_request_with_duration`.
- В `refill_wave_if_needed`:
  - `play_history` в `exclude_ids` ограничен последними 60 треками.
  - При `at_boundary && more.is_empty()` выполняется ограниченное восстановление (до 2 попыток с backoff 150/300 мс и контролируемым `reset_rotor()` при второй попытке с сохранением `wave_recent_history` и `disliked_ids` и проверкой `queue_generation` / `auth_epoch`).
- В `App.svelte` удалена дублирующая отправка `reportWaveFeedback(..., 'dislike')` из `handleDislikeTrack` (чтобы `dislike_track` не записывал событие дважды).

## 3. Верификация

- `cargo test --manifest-path crates/flowly-core/Cargo.toml rotor`: **8 passed, 0 failed**.
- `cargo test --manifest-path src-tauri/Cargo.toml`: **20 passed, 0 failed** (включая новый тест `wave_plays_payload_has_play_id_iso_timestamp_and_track_length`).
- `npm run check` (`svelte-check`): **0 errors**.
- `cargo build --manifest-path src-tauri/Cargo.toml`: одна инкрементальная сборка.
- Примечание: реальные HTTP-статусы `200 OK` на `/plays` и `/rotor/session/{sid}/feedback/` требуют ручной приёмки с живым аккаунтом в запущенном клиенте.
