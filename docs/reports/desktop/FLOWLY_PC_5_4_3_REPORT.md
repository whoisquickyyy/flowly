# Phase PC 5.4.3 — Wave Continuation & Queue Exhaustion Fix

## 1. Точная первопричина прекращения refill

В журнале `wave_session_recorder(3).json` после `dislike` трека «Ангел» (`queueLength = 28`) при переходе через `remainingTracks = 4, 3, 2, 1, 0` следующие батчи Яндекса (`batch >= 12`) содержали 5 треков, которые уже присутствовали в `exclude_ids` (`play_history` + `queue` + `disliked_ids`).
- При `at_boundary == false` (`remaining = 4, 3, 2, 1`) `refill_wave_if_needed` получал `Err("Моя волна не вернула новых рекомендаций")`, возвращал `Ok(false)` **без повторной попытки** и **без записи `WaveRefillEvent`**.
- На границе (`remaining = 0`) `/rotor/session/new` при `reset_rotor()` также отфильтровывался текущей очередью, и плеер вставал на паузу.

## 2. Проверка скрытого лимита очереди и влияния `dislike`

- **Скрытый лимит очереди (20/30/50 треков)**: НЕ подтвердился. Единственное ограничение в [commands.rs](file:///c:/Projects/music-zcode/src-tauri/src/commands.rs) — очистка пройденной головы очереди при `len > 120` (`drain(0..len-90)`).
- **Влияние `dislike`**: сам `dislike` не блокировал `wave_refill_lock`; совпадение с ~28 треками произошло из-за того, что к ~28-му треку все 5 треков очередного батча оказались в `exclude_ids`, а `refill_wave_if_needed` при `!at_boundary` не делал retry и не логировал ошибку.
- **Неверный `remainingTracks` после `dislike`**: `dislike_track` передавал в `QueueMutationEvent` `player.queue.len()` (`28`) вместо `player.queue.len().saturating_sub(removed_idx)`. Исправлено.
- **Остаточная рассинхронизация (`trackOrigin`)**: `WaveRecorder` ([wave_recorder.rs](file:///c:/Projects/music-zcode/src-tauri/src/wave_recorder.rs)) записывал `trackOrigin` даже для отклонённых кандидатов (`accepted == false`), из-за чего принятый в Batch 5 трек ссылался на Batch 1. Исправлено: `trackOrigin` фиксируется только при `accepted == true`.

## 3. Почему `timestamp` оставался некорректным после PC 5.4.2 (`HTTP 400: invalid-timestamp`)

- В `prepare_play_report_request_full` ([crates/flowly-core/src/providers/yandex.rs](file:///c:/Projects/music-zcode/crates/flowly-core/src/providers/yandex.rs)) тело JSON уже содержало `YYYY-MM-DDThh:mm:ss.SSSZ`, но query-параметр URL `?clientNow={now_secs}` по-прежнему передавался как целое число Unix epoch.
- После замены на `?clientNow={ts_iso}` (`YYYY-MM-DDThh:mm:ss.SSSZ`) живой тест к `api.music.yandex.net/plays` вернул **`Ok(200)`**.

## 4. Изменённые файлы

- [crates/flowly-core/src/providers/yandex.rs](file:///c:/Projects/music-zcode/crates/flowly-core/src/providers/yandex.rs) (коммит `e965bb2`): `?clientNow={ts_iso}` в `/plays`.
- [src-tauri/src/wave_recorder.rs](file:///c:/Projects/music-zcode/src-tauri/src/wave_recorder.rs): `trackOrigin` только для `accepted == true`.
- [src-tauri/src/commands.rs](file:///c:/Projects/music-zcode/src-tauri/src/commands.rs):
  - `refill_wave_if_needed`: повторная попытка с ослаблением `play_history` и запись `WaveRefillEvent` при ошибке даже на неграничном `remaining`, плюс 2-ступенчатое восстановление на границе.
  - `dislike_track`: точный расчёт `remaining_tracks`.
  - Тест на **200 последовательных переключений** `long_running_wave_200_transitions_no_stall_or_rewind` (с проверкой границ 20, 30, 50, 100, 200 и симуляцией `dislike` на шаге 28).
- [src/App.svelte](file:///c:/Projects/music-zcode/src/App.svelte): предотвращена повторная запись `skip`, если плеер уже остановлен (`!player.is_playing`).

## 5. Результаты тестов и сборки

- `real_yandex_plays_and_rotor_smoke_test` (живой запрос с токеном из vault): **`REAL /plays result: Ok(200)`**.
- `cargo test --manifest-path crates/flowly-core/Cargo.toml rotor`: **9 passed, 0 failed**.
- `cargo test --manifest-path src-tauri/Cargo.toml`: **22 passed, 0 failed** (включая `long_running_wave_200_transitions_no_stall_or_rewind`).
- `npm run check` (`svelte-check`): **0 errors**.
- `cargo build --manifest-path src-tauri/Cargo.toml`: одна инкрементальная сборка.

## 6. Перенос в iOS и Android (Cross-Platform Core Sync)

- Исправление `?clientNow={ts_iso}` и `YYYY-MM-DDThh:mm:ss.SSSZ` + `playId` + `trackLengthSeconds` уже находится в общем `flowly-core` (`e965bb2`, `c5839a6`, `84cc28e`) и готово для обратной синхронизации в `ios-dev` и Android без дублирования.

## 7. Пользовательская приёмка и Regression Baseline

Пользовательская приёмка **PC 5.4.3** пройдена. Финальный тест зафиксирован в качестве regression baseline для Моей волны (базовые коммиты: Core `e965bb2`, Desktop `9c10d80`):

- **Воспроизведено треков:** 104 (успешно пройдены границы 30, 50 и 100 треков без остановки Волны)
- **Уникальных треков:** 103
- **Уникальных исполнителей (HUD):** 102
- **Получено батчей:** 47
- **Успешных feedback (HUD):** 201
- **Ошибок feedback:** 0

Пользовательские данные и диагностические JSON-журналы в репозиторий не включаются.
