# Phase PC 5.2 — Rotor 2.0 / My Wave Audit & Independent Dev Launch

## 1. Аудит обратной связи (Feedback)

### Проверенные события
- **`radioStarted`**: отправляется синхронно внутри `execute_rotor_fetch` при создании новой Rotor-сессии (`POST /rotor/session/{sid}/feedback/`), HTTP-статус проверяется через `rotor_post_with_client` и фиксируется в `RotorBatchDiagnostics.radio_started_sent`.
- **`trackStarted`**:
  - **Найденный дефект**: в [App.svelte](file:///c:/Projects/music-zcode/src/App.svelte) `api.rotorTrackStarted(next.current_track)` вызывался только в `handleNext()`, но **не** вызывался в `handleStartWave()` при старте первого трека сессии.
  - **Исправление**: добавлен вызов `api.rotorTrackStarted(nextState.current_track)` в `handleStartWave()`.
- **`trackFinished` / `skip`**:
  - **Найденный дефект**: в `App.svelte` `api.reportWaveFeedback(...)` вызывался без `await` перед `await api.nextTrack(manual)`. В результате `next_track` -> `refill_wave_if_needed` мог выполнить `POST /rotor/session/{sid}/tracks` **до** того, как `queue_rotor_feedback("skip", ...)` помещал `skip` в `rotor_deferred`.
  - **Исправление**: `handleNext` ожидает `api.reportWaveFeedback(...)` (с таймаутом 120ms) до вызова `api.nextTrack(manual)`.
- **Проверка HTTP-ответов**:
  - **Найденный дефект**: `YandexMusicProvider::send_prepared_post` (`crates/flowly-core/src/providers/yandex.rs`) выполнял `let _ = ...send().await;` и не различал `2xx` и ошибки сервера.
  - **Исправление**: `send_prepared_post` теперь возвращает `Result<u16, String>`, а `report_wave_feedback` и `rotor_track_started` обновляют счётчики `feedbackSent`, `feedbackAccepted`, `feedbackFailed`.

## 2. Сессия, история и межсессионные повторы

- **Найденный дефект 1**: `wave_recent_history` хранился только в оперативной памяти `YandexMusicProvider` и не сохранялся в `VaultData` ([auth/mod.rs](file:///c:/Projects/music-zcode/src-tauri/src/auth/mod.rs)). После перезапуска приложения история была пустой, из-за чего новая Rotor-сессия выдавала треки из предыдущего запуска.
- **Найденный дефект 2**: `AppState::new` ([player.rs](file:///c:/Projects/music-zcode/src-tauri/src/player.rs)) сохранял, но никогда не восстанавливал `wave_session_id` / `wave_last_track_id` через существующий в `flowly-core` метод `restore_wave_session(...)` (через `/clone`).
- **Исправление**:
  - В `VaultData` добавлено поле `wave_recent_history: Vec<String>`, которое сохраняется в `start_my_wave`, `refill_wave_if_needed` и `report_wave_feedback`.
  - В `AppState::new` восстанавливаются `wave_recent_history` и (при актуальности < 24ч) `wave_session_id` через `restore_wave_session`.

## 3. Разнообразие рекомендаций и концентрация артиста

- **Найденный дефект 1**: `refill_wave_if_needed` ([commands.rs](file:///c:/Projects/music-zcode/src-tauri/src/commands.rs)) передавал в качестве `ym_seed` (`current_track_id` для `queue: [prev, current]`) **последний** трек очереди (`player.queue.iter().rev().find(...)`), т.е. ещё не проигранный трек в будущем хвосте, что смещало контекст следующего батча к артисту конца батча. Исправлено на `player.current_track`.
- **Найденный дефект 2**: при `skip` в Rotor `report_wave_feedback` возвращал треки пропущенного артиста обратно в ближайшую очередь, если `player.queue.len() < pos + 6`. Исправлено: треки пропущенного артиста (по основному исполнителю до `,`/`&`) убираются из хвоста и возвращаются только в крайнем случае при пустом остатке.
- Искусственный запрет на любимых исполнителей и подмена рекомендаций Яндекса медиатекой не добавлялись.

## 4. Диагностика (`RotorDiagnostics`)

Добавлена команда `get_rotor_diagnostics` и `window.__flowlyRotorDiagnostics`:
- `waveGeneration`, `feedbackSent`, `feedbackAccepted`, `feedbackFailed`, `deferredFeedbackCount`, `recentHistorySize`, `duplicateTracksCount`, `crossSessionRepeats`, `uniqueArtistsCount`, `maxArtistConcentration`, `batchRefreshCount`.
- Скользящие окна на последних **20, 50 и 100** треках (`rawBatchWindows` и `queueWindows`):
  - `trackCount`, `uniqueTracks`, `uniqueArtists`, `topArtistName`, `topArtistCount`, `topArtistConcentration`, `crossSessionRepeats`, `consecutiveArtistRepeats`, `previouslySkippedCount`.

### Оценка будущего опционального режима разнообразных рекомендаций
Если по данным `rawBatchWindows` (20/50/100) подтвердится, что сам сервер Яндекс Rotor возвращает высокую концентрацию одного исполнителя (например, >25–30% на окне 20 треков) при корректно доставленных `skip` / `trackFinished` / `trackStarted`:
- В будущем (вне PC 5.2) можно добавить **опциональный** режим «Разнообразная волна» (выключенный по умолчанию):
  1. На уровне запроса к Rotor: передавать seed `settingDiversity:diverse` (если пользователь явно выбрал этот режим, перекрывая `rotor_settings` по аналогии с `settingEnergy`/`settingMood`).
  2. На уровне пост-обработки очереди (мягкий rerank без запрета артиста и без подмены медиатекой): ограничивать подряд идущих треков одного исполнителя (spacing >= 3–4 трека) и переупорядочивать хвост батча так, чтобы сначала шли уникальные исполнители, сохраняя все треки от Яндекса.

## 5. Независимый запуск dev-окружения

Обновлён [scripts/dev-desktop.ps1](file:///c:/Projects/music-zcode/scripts/dev-desktop.ps1):
- Поддерживает `-Action start` (по умолчанию), `-Action start-vite`, `-Action stop`.
- Перед запуском `aura-music.exe` проверяет HTTP-готовность `http://127.0.0.1:1420/` (до 12с), предотвращает дублирование процессов и перенаправляет логи Vite в `logs/vite-dev.out.log` и `logs/vite-dev.err.log`.
- Сохраняет `EBWebView-dev` и авторизацию в `%APPDATA%\com.flowly.music`.

## 6. Верификация

- `cargo test --manifest-path crates/flowly-core/Cargo.toml rotor`: **8 passed, 0 failed**.
- `cargo test --manifest-path src-tauri/Cargo.toml`: **14 passed, 0 failed**.
- `npm run check` (`svelte-check`): **0 errors**.
- `cargo build --manifest-path src-tauri/Cargo.toml`: успешно.
- `Flowly` (`aura-music.exe`) запущен независимо на `WinSta0\Default`.
