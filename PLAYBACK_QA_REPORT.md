# Flowly 0.2.3 — Autonomous Playback & AutoMix QA Report

**Ветка:** `hotfix/0.2.3`  
**Методология:** Параллельный аудит тремя независимыми исследовательскими субагентами (`Audio Engine QA`, `Frontend State QA`, `Queue & Network QA`), детерминированные seeded fuzz-тесты (Rust & JS), статическая проверка (`svelte-check`, `cargo check`) и оффлайн-симуляция аудиомикшера (`OfflineMixerHarness`).

> **Важно:** Прохождение unit-тестов, fuzz-тестов и статического анализа не приравнивается к успешному реальному воспроизведению. Все сценарии, требующие живого аудиодрайвера, сети, 60-минутного прогона или двух ПК, явно отмечены в разделе **Непроверенные сценарии**.

---

## 1. Обнаруженные баги (P0–P3)

### [P0] `set_playing(false)` (`pause()`) не ставит на паузу активный или запланированный AutoMix-переход
- **Файлы:** `crates/flowly-audio/src/engine.rs`, `crates/flowly-audio/src/output.rs`
- **Шаги воспроизведения:** Запустить трек в Native Audio, дождаться фазы `Scheduled`, `Mixing` или `Prerendered`, нажать Pause (`set_playing(false)`).
- **Ожидаемое поведение:** Обе деки, счётчик `output_frames` и `Prerendered` `cursor` замирают; выход выводит тишину до возобновления.
- **Фактическое поведение:** `pause()` ставил на паузу только `active_deck()` (`from`), `finish_master_chain()` продолжал увеличивать `output_frames`, а `Prerendered` продолжал копировать `prerender_pcm` и переводил входящую деку `to` в `Playing`.
- **Первопричина:** Отсутствие паузы входящей деки `to` в `NativeAudioEngine::pause()`, безусловный `advance_output_frames` в `finish_master_chain()` и отсутствие проверки `Paused` в ветках `PendingTransition`.
- **Исправление:** `pause()` и `resume()` синхронно ставят на паузу/возобновляют `to` во время перехода; `finish_master_chain()` увеличивает `output_frames` только при `active_deck.state() == Playing`; ветки `PendingTransition` выводят тишину при `from.state() == Paused`.
- **Регрессионный тест:** `crates/flowly-audio/src/lib.rs` -> `pause_freezes_prerender_and_output_frames_and_cancel_stops_incoming_deck`.
- **Статус проверки:** Подтверждено оффлайн-тестом `OfflineMixerHarness`; живое прослушивание не проводилось.

---

### [P1] Неинвалидированный preload / armed-переход AutoMix при изменении очереди или режима Shuffle/Repeat
- **Файлы:** `src/App.svelte` (`applyStatePreservingPosition`)
- **Шаги воспроизведения:** В окне предзагрузки (последние ~18 с трека) удалить следующий трек из очереди, изменить порядок очереди или переключить `Repeat` в `one` / `Shuffle`.
- **Ожидаемое поведение:** Устаревший preload и armed-переход отменяются, планируется актуальный следующий трек (или повтор текущего при `Repeat: One`).
- **Фактическое поведение:** `applyStatePreservingPosition` сбрасывал только WebAudio `HTMLAudioElement`, оставляя `hybridPreloadedNextTrack`, `nativePreloadedForTrackId`, `nativeArmed*` и `hybridTriggerTimer` на удалённый/старый трек.
- **Первопричина:** Отсутствие очистки Native/Hybrid preload и таймеров при смене `nextNextId` или `repeat`/`order_mode`/`shuffle`.
- **Исправление:** При изменении режима или следующего трека в `applyStatePreservingPosition` очищаются `hybridPreloadedNextTrack`, `nativePreloadedForTrackId`, `nativePreloadInFlightForId`, `hybridTriggerTimer`, `hybridPlanSlots`, `visualTransition` и вызывается `api.nativeAudioCancelTransition()`.
- **Регрессионный тест:** Покрыто `hybridTransitionAdapter.test.mjs` и `playbackFuzz.test.mjs` для state machine; интеграционный UI-сценарий требует ручного QA.
- **Статус проверки:** Проверено `svelte-check` (0 ошибок); ручное QA не проводилось.

---

### [P1] Отключение AutoMix во время активного/запланированного перехода не отменяет переход
- **Файлы:** `src/App.svelte` (`updateMixConfig`, `fireAutoMixTrigger`)
- **Шаги воспроизведения:** Отключить AutoMix в настройках/плеере, когда переход уже в фазе `Scheduled`/`Mixing` или запущен `hybridTriggerTimer`.
- **Ожидаемое поведение:** Переход отменяется, текущий трек доигрывает до естественного конца.
- **Фактическое поведение:** В Native Audio переход продолжал выполняться в Rust; в WebAudio `fireAutoMixTrigger` срабатывал с `crossfade = 0` и резко обрывал трек раньше времени.
- **Первопричина:** `updateMixConfig` не отменял активные переходы при `enabled = false`, а `fireAutoMixTrigger` не проверял `mixConfig.enabled`.
- **Исправление:** `updateMixConfig` при `!next.enabled` отменяет таймеры, `hybridPlanSlots`, `visualTransition` и вызывает `api.nativeAudioCancelTransition()`; `fireAutoMixTrigger` проверяет `mixConfig.enabled`.
- **Регрессионный тест:** Требуется ручное QA.
- **Статус проверки:** Проверено `svelte-check`; ручное QA не проводилось.

---

### [P1] `seekSaveTimer` не отменяется при переключении трека
- **Файлы:** `src/App.svelte` (`handlePlayTrack`, `handleNext`, `handlePrev`)
- **Шаги воспроизведения:** Перемотать трек и в течение 60–120 мс нажать Next / Prev / выбрать другой трек.
- **Ожидаемое поведение:** Отложенный `seekSaveTimer` отменяется и не влияет на новый трек.
- **Фактическое поведение:** Таймер срабатывал уже на новом треке и отправлял `api.seekTo(val)` (и `api.nextTrack(false)` при перемотке в конце AutoMix).
- **Первопричина:** `handlePlayTrack`, `handleNext` и `handlePrev` не очищали `seekSaveTimer`.
- **Исправление:** Очистка `seekSaveTimer` добавлена во все три обработчика переключения.
- **Регрессионный тест:** Требуется ручное QA.
- **Статус проверки:** Проверено `svelte-check`; ручное QA не проводилось.

---

### [P1] Повторное быстрое нажатие `Next` в Моей волне могло воспроизвести один и тот же следующий трек
- **Файлы:** `src-tauri/src/commands.rs` (`next_track`)
- **Шаги воспроизведения:** В Моей волне быстро нажать `Next` дважды, пока первый `resolve_playback_url` ещё выполняется.
- **Ожидаемое поведение:** Очередь сдвигается на 2 трека (`curr_idx + 2`).
- **Фактическое поведение:** Оба вызова видели старый `player.current_track` до записи нового и оба выбирали `curr_idx + 1`.
- **Первопричина:** `player.current_track` обновлялся только после сетевого `resolve_playback_url` внутри `play_track_inner`.
- **Исправление:** При выборе `immediate_next` старый трек сразу фиксируется в `play_history`, а `player.current_track` атомарно обновляется под write-локом.
- **Регрессионный тест:** Требуется ручное QA на быстрых скипах в Моей волне.
- **Статус проверки:** Проверено `cargo check -p flowly --tests`; ручное QA не проводилось.

---

### [P1] `cancel_transition` оставлял входящую деку `to` в состоянии `EngineState::Playing`
- **Файлы:** `crates/flowly-audio/src/output.rs` (`MixerCommand::CancelTransition`)
- **Шаги воспроизведения:** Отменить переход в фазе `Mixing` (`Crossfade` / `RecipeCrossfade` / `ManualSkip`).
- **Ожидаемое поведение:** Входящая дека `to` останавливается, микшер играет только `from`.
- **Фактическое поведение:** `to` оставалась в `Playing`, продолжая декодировать аудио в свой ring buffer впустую.
- **Первопричина:** `MixerCommand::CancelTransition` не переводил `to` в `Stopped`.
- **Исправление:** В `MixerCommand::CancelTransition` добавлен перевод `to` в `EngineState::Stopped` и `intended_playing = false`.
- **Регрессионный тест:** `pause_freezes_prerender_and_output_frames_and_cancel_stops_incoming_deck`.
- **Статус проверки:** Подтверждено тестом `flowly-audio`.

---

### [P1] Исправлено (архитектурные доработки по согласованию)
1. **Смена аудиоустройства (`reopen_output_preserving_other`, `select_device`, `crates/flowly-audio/src/engine.rs`, `source.rs`, `src-tauri/src/native_audio.rs`)**:
   - **Исправление:** Добавлен `StreamingMediaSource::reopen_source()` и `HttpRangeMediaSource::reopen_source()`; `DeckSlot` хранит `ReopenSource` (`LocalFile` | `Custom`) вместо `local_path`, благодаря чему HTTP-декодеры и `Buffering`-деки переоткрываются на сохранённой позиции при смене устройства. `select_device` валидирует устройство до остановки декодеров и при сбое открытия потока откатывает `prev_name` с повторным открытием предыдущего устройства; застрявшие переходы сбрасываются.
   - **Регрессионный тест:** `device_switch_resets_stuck_transition_and_preserves_custom_source_and_failed_select` (`flowly-audio`).
2. **Устранение удержания `registry` RwLock во время сетевого I/O (`crates/flowly-core/src/providers/yandex.rs`, `src-tauri/src/providers/`, `src-tauri/src/commands.rs`)**:
   - **Исправление:** Реализованы `resolve_playback_url_lockfree` (12 мест вызова в `commands.rs`) и lock-free SoundCloud wave fetch (`fetch_wave_batch_lockfree_with_raw`) со снятием lock до `.await` HTTP-вызовов и защитой от устаревших коммитов по `auth_epoch` / `wave_generation`.
   - **Регрессионный тест:** `lockfree_rotor_does_not_hold_write_lock_and_discards_stale_response` (`flowly`).
3. **Транзакционное изменение `PlaybackTimeline` с rollback (`src-tauri/src/commands.rs`)**:
   - **Исправление:** `next_track` и `prev_track` снимают снимок `(player, timeline, play_history, mutated_rev)` и выполняют откат при `Err` или preemption (`playback_request_seq`) если `queue_revision == mutated_rev`. `update_queue` корректно очищает `current_track` / `current_queue_entry_id` при удалении текущего трека или пустой очереди; `dislike_track` не подменяет `current_track` предыдущим треком на последнем треке в `RepeatMode::Off`.

### Security & Privacy Hardening
- **`supabase_http_proxy` (`src-tauri/src/commands.rs`, `src/lib/supabase.ts`)**: Включён `.redirect(Policy::none())`, строгий URL/path allowlist (`https`, `vgdypuwsofnunubthwhr.supabase.co`, `/auth/v1/` | `/rest/v1/`, без `..`, порта и userinfo), allowlist HTTP-методов и заголовков (`apikey`, `authorization`, `content-type`, `accept`, `prefer`, `range`, `x-client-info`), лимиты тела запроса (1 MiB) и ответа (4 MiB), а также `e.without_url()` в ошибках.
- **Realtime Presence (`src/lib/friendsActivity.ts`)**: Отправка `presence track` выполняется только при `shareNowPlaying || shareLastTrack`, а при выключении обоих флагов отправляется `presence untrack`. (Замечание: в `supabase/migrations/` маска `updated_at`/`last_played_at` в `get_friends_activity` остаётся на стороне БД-миграции.)

### [P2] Локальные исправленные и зафиксированные проблемы
- **[P2 — Исправлено] Сохранение паузы в `complete_transition_and_seek` (`engine.rs`, `output.rs`)**: Теперь проверяется `was_playing` до остановки `from` — на паузе входящая дека не запускается самопроизвольно (тест `complete_transition_and_seek_while_paused_does_not_autostart`).
- **[P2 — Исправлено] Качество аудиопереходов (`Crossfade`, `RecipeCrossfade`, `Prerendered`)**: Проверено тестом `transition_audio_quality_no_clicks_drops_or_silence_across_modes` на отсутствие щелчков, провалов громкости и тишины.
- **[P2 — Исправлено] `RepeatMode::One` игнорировался в Моей волне (`commands.rs`)**: в `next_track` (при `!manual`) и `preload_next_track` добавлена обработка `RepeatMode::One`.
- **[P2 — Исправлено] `handleNext(true)` и `restartCurrentTrackFromPrev()` (`App.svelte`)**: добавлена очистка `hybridTriggerTimer` / `visualTransition`, защита `switchToken` в `restoreDeck` и `restartCurrentTrackFromPrev()`, in-flight guard `webPreloadInFlightForId`, а также синхронизация `player` после `api.nextTrack(false)` при перемотке во второй половине AutoMix.
- **[P2 — Исправлено] SMTC (`update_smtc_state` & `mediaSession`, `App.svelte`)**: метаданные теперь очищаются при `current_track === null`.
- **[P2 — Зафиксировано] Ошибка загрузки входящей деки теряет `PcmProducer` (`engine.rs:215-240`)**, вызывая `reopen_output` при следующей загрузке; медленный `cue_sec` seek (>450 мс) может сдвинуть `to_gen` (`native_audio.rs:708-711`); `refill_wave_if_needed` на 2-й попытке вызывает `reset_rotor()` даже при 429/401 (`commands.rs:1257-1267`); `play_track_inner_with_order` маскирует `Unauthorized`/`RateLimited` (`commands.rs:475-491`).

---

### [P3] Низкий приоритет
- **[P3 — Исправлено] `start_my_wave` не сбрасывал `order_mode` в `Original` (`commands.rs`)** — исправлено.
- **[P3 — Исправлено] Утечка `visibilitychange`, `setInterval` (JWT refresh) и `actTimer` при unmount (`App.svelte`)** — все таймеры и слушатели теперь очищаются в `onDestroy`.
- **[P3 — Зафиксировано] `ListeningTracker` во второй половине AutoMix (`App.svelte:934-954`)**: в течение 1–5 с второй половины перехода получает позицию входящей деки с ID исходящего трека; `decoder.rs:316-325` при фатальной ошибке пакета не ставит `EOF`; `WebRemote playIndex` (`App.svelte:2757`) сбрасывает контекст Моей волны.

---

## 2. Automated Fuzz Testing (воспроизводимые сценарии с фиксированным seed)

1. **Rust Audio Engine Fuzz (`crates/flowly-audio/src/lib.rs` -> `seeded_fuzz_playback_and_automix_invariants`)**
   - **Seed:** `0x5EED_0203` (120 случайных шагов: `Pause`, `Playing`, `ScheduleCrossfade`, `CancelTransition`, `CompleteTransition`, обработка PCM через `OfflineMixerHarness`).
   - **Инварианты:** все выходные PCM-сэмплы конечны и в пределах `[-4.0, 4.0]`; на паузе `output_frames` не растёт; при падении выводится `seed`, шаг и `trace` состояний.
   - **Результат:** `ok` (25/25 тестов `flowly-audio`).

2. **JS AutoMix State Machine Fuzz (`src/lib/playbackFuzz.test.mjs`)**
   - **Seed:** `20230203` (200 случайных операций: `setPendingHybridPlan`, `lockExecutingTransition`, `consumeExecutingTransition`, `cancelPendingTransition('pause' | 'skip')`).
   - **Инварианты:** `planPhase` всегда в `{'idle', 'preliminary', 'confirmed', 'executing'}`, длительность всегда конечна.
   - **Результат:** `ok` (45/45 JS-тестов).

---

## 3. Результаты проверок после финальных правок

- `node --test src\lib\*.test.mjs`: **45 passed, 0 failed**.
- `npm run check` (`svelte-check`): **0 errors, 0 warnings**.
- `cargo test -p flowly-core -p flowly-audio`: **132 passed (`flowly-core`) + 28 passed (`flowly-audio`), 0 failed**.
- `cargo test -p flowly --lib` (с `CARGO_ENCODED_RUSTFLAGS` для Windows Common Controls v6 manifest): **40 passed, 0 failed, 1 ignored** (`real_yandex_plays_and_rotor_smoke_test`).
- **Desktop MCP (`rudex_pc`)**: проверен живой UI-цикл Play/Pause на окне Flowly (`hwnd: 262208`).
- **Локальные установщики `0.2.3`**: `Flowly_0.2.3_x64-setup.exe` (8.21 MiB) и `Flowly_0.2.3_x64_en-US.msi` (12.02 MiB).

---

## 4. Непроверенные сценарии (требуют ручного QA)

- **Long Session Test (60+ минут непрерывного воспроизведения):** 60-минутный прогон в реальном времени не проводился в рамках интерактивной сессии; замер RAM, CPU, GPU, FPS, числа потоков и аудиобуферов на 60 мин требует ручного запуска.
- **Смена устройства вывода звука и сон/пробуждение ПК** на живом аудиодрайвере WASAPI/CPAL.
- **Системные медиаклавиши, SMTC и Discord Rich Presence** в реальном окружении Windows.
- **Сетевые сбои на реальных провайдерах** (потеря сети, 403/429/5xx, истечение токенов Yandex/Supabase, Zapret на двух ПК).
- **Реальные переходы AutoMix (10+)** с прослушиванием громкости, щелчков, BPM-разницы, коротких треков и перемотки в начале/середине/конце перехода.
