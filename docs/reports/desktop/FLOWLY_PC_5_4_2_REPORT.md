# Phase PC 5.4.2 — Rotor Protocol, Queue Integrity & Playback Reliability

## 1. Подтверждённые первопричины

1. **Причина HTTP 400 (`invalid-timestamp`)**:
   - В тестовом журнале `flowly-wave-report-2026-12-16-02-38-02.json` (снятом на предыдущей сборке) все события `plays` получали `HTTP 400: {"name":"validate","message":"Parameters requirements are not met"}` из-за старого формата `timestamp` (f64) и отсутствия `playId` / `trackLengthSeconds`.
   - В [yandex.rs](file:///c:/Projects/music-zcode/crates/flowly-core/src/providers/yandex.rs) реализован строгий формат `YYYY-MM-DDThh:mm:ss.SSSZ` (UTC, 3 цифры мс, суффикс `Z`), жизненный цикл `playId` (один UUID v4 на воспроизведение трека в `state.current_play_id`), и добавлен тест `plays_and_rotor_timestamps_match_strict_rfc3339_millis_z`.
2. **Причина многократного нажатия `Next` (3–4 раза) и временного застывания**:
   - В `next_track` ([commands.rs](file:///c:/Projects/music-zcode/src-tauri/src/commands.rs)) перед переходом на следующий трек синхронно вызывался `refill_wave_if_needed`, который захватывал `wave_refill_lock` и ждал сетевой запрос (500–1000+ мс), даже когда в `player.queue` уже были готовые треки. Повторные клики по `Next` инкрементировали `switchToken` и отбрасывали предыдущие ответы.
   - В `App.svelte` `handleNext` дополнительно ждал `reportWaveFeedback` (до 120 мс).
3. **Причина фантомных / исчезающих треков и расхождения очередей**:
   - Отсутствовали `queue_revision`, `current_queue_entry_id` и `queue_entry_ids` для защиты от устаревших асинхронных снимков `topUpWave()` и отслеживания конкретного экземпляра трека в очереди.
   - `next_track` и `top_up_wave` могли конкурировать без проверки `queue_revision` во frontend (`isFreshSnapshot`).
4. **Причина расхождения счётчика батчей (HUD 17 vs экспорт 15)**:
   - `WaveSessionSummary.batchRefreshCount` брался из `RotorDiagnostics.batch_refresh_count` (который инкрементировался независимо от состояния записи), а не из `raw_batches.len()` в `WaveRecorder`.

## 2. Изменённые файлы

- [crates/flowly-core/src/models.rs](file:///c:/Projects/music-zcode/crates/flowly-core/src/models.rs): добавлены `queue_revision`, `current_queue_entry_id`, `queue_entry_ids` в `PlayerState`.
- [crates/flowly-core/src/providers/yandex.rs](file:///c:/Projects/music-zcode/crates/flowly-core/src/providers/yandex.rs): `new_play_id`, `prepare_play_report_request_full`, строгий тест формата `YYYY-MM-DDThh:mm:ss.SSSZ`.
- [src-tauri/src/player.rs](file:///c:/Projects/music-zcode/src-tauri/src/player.rs): раздельные счётчики `playsAccepted`/`playsFailed`, `rotorFeedbackQueued`/`Sent`/`Accepted`/`Failed`, `trackStartedOk`/`Err`, `skipQueued`, `trackFinishedQueued`, `dislikeQueued`, `httpStatusCounts`, а также `current_play_id` и `queue_entry_seq`.
- [src-tauri/src/wave_recorder.rs](file:///c:/Projects/music-zcode/src-tauri/src/wave_recorder.rs): добавлены `QueueMutationEvent`, `WaveRefillEvent`, синхронизирован `batch_refresh_count = raw_batches.len()`.
- [src-tauri/src/commands.rs](file:///c:/Projects/music-zcode/src-tauri/src/commands.rs): неблокирующий `next_track` при наличии следующего трека в очереди, `sync_queue_entries_and_bump_revision`, логирование мутаций очереди и refill, раздельный учёт HTTP-ответов `plays` и `trackStarted`.
- [src/lib/types.ts](file:///c:/Projects/music-zcode/src/lib/types.ts), [src/App.svelte](file:///c:/Projects/music-zcode/src/App.svelte): `isFreshSnapshot` (проверка `queue_generation` + `queue_revision`), неблокирующая отправка `reportWaveFeedback`, `pendingSkipIntent`.

## 3. Результаты тестов и сборки

- `cargo test --manifest-path crates/flowly-core/Cargo.toml rotor`: **9 passed, 0 failed**.
- `cargo test --manifest-path src-tauri/Cargo.toml`: **21 passed, 0 failed** (включая `queue_append_preserves_current_entry_and_bumps_revision`).
- `npm run check` (`svelte-check`): **0 errors**.
- `cargo build --manifest-path src-tauri/Cargo.toml`: одна инкрементальная сборка.
- **Ограничение**: реальный HTTP `2xx` от Яндекса на новой сборке требует ручной приёмки с живым аккаунтом в запущенном клиенте.
