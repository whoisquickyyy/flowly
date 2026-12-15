# Flowly — Phase 13D.1: Wave Feedback & CPU Hotfix — Final Report

**Статус:** Исправления реализованы, Rust-тесты (`37 passed`), пересборка `FlowlyCore.xcframework` и установка на физический `iPhone 812` завершены.

---

## 1. Подтверждённые причины из `flowly_perf_report 3.txt`

1. **`sessionPrefix: "-"`, `sid=` пустой, `feedbackSentCount=0`, `feedbackFailedCount=46`:**
   - При наличии реального `batchId` (`179734...`) и 5 треков от Rotor поле `sid` оставалось пустым, так как `yandex.rs` проверял только `v["result"]["radioSessionId"]`. Из-за пустого `rotor_session` все 23 догрузки вызывали `/rotor/session/new` вместо `/rotor/session/{sid}/tracks`, `prepare_track_started_request` возвращал `None` (`46` ошибок `trackStarted`), а `queue_rotor_feedback` отбрасывал все `48` событий.
   - **Исправлено:** в [`yandex.rs`](../../crates/flowly-core/src/providers/yandex.rs) добавлен `parse_rotor_session_id` (проверяющий `result.radioSessionId`, `radioSessionId`, `result.sessionId`, `sessionId`, `result.id`). В [`lib.rs`](../../crates/flowly-core/src/lib.rs) и [`PlayerStore.swift`](../../ios/Flowly/Flowly/Flowly/App/PlayerStore.swift) `wave_queue_feedback` теперь возвращает `Bool` (учитывается только реальная постановка в активную сессию), а `FfiWaveDiagnostics` передаёт `deferred_sent_count` и `radio_started_sent` в `feedbackSentCount`.
2. **Наследование настроек для «Спокойное» (`settingEnergy:calm`):**
   - В [`yandex.rs`](../../crates/flowly-core/src/providers/yandex.rs) при выборе `settingEnergy:*` / `settingMood:*` теперь наследуются неконфликтующие настройки аккаунта из `rotor/wave/last` (`settingLanguage:*`, `settingDiversity:*`).
3. **Пик CPU `103%–193%` на 53–81 с, хитчи (`maxUiDelayMs=454.5`) и `Thermal Fair -> Serious`:**
   - В [`NowPlayingService.swift`](../../ios/Flowly/Flowly/Flowly/Audio/NowPlayingService.swift) при каждом свайпе/смене трека немедленно запускался рендер/экспорт MP4 (`AVAssetExportSession` / `renderFullCoverClipAsync`) без debounce и без проверки `shouldPlayVideoArtwork`. **Исправлено:** добавлен `2.5s` settle-debounce перед рендером и проверка `shouldPlayVideoArtwork` (в `.eco` / `.thermal` / `ReduceMotion` остаётся статическая обложка без фонового кодирования видео).
   - В [`PlayerStore.swift`](../../ios/Flowly/Flowly/Flowly/App/PlayerStore.swift) `TrackAnalyzer.shared.analyze` в `preloadNextTrack()` ограничен профилем `.normal`.
4. **Полнота `activeTaskCount`:**
   - В [`NowPlayingService.swift`](../../ios/Flowly/Flowly/Flowly/Audio/NowPlayingService.swift), [`TrackAnalyzer.swift`](../../ios/Flowly/Flowly/Flowly/Audio/TrackAnalyzer.swift) и [`PlayerStore.swift`](../../ios/Flowly/Flowly/Flowly/App/PlayerStore.swift) (`wavePrefetchTask`, `preloadNextTrack`) добавлены вызовы `PerformanceCoordinator.shared.beginTrackedTask()` / `endTrackedTask()`.

---

## 2. Проверки и сборка

- **Rust unit tests (`cargo test --manifest-path crates/flowly-core/Cargo.toml -p flowly-core -j 2`):** `37 passed; 0 failed; 0 ignored`.
- **Сборка и установка (`./scripts/dev-ios.sh --force-rust -j 2` + фикс `@MainActor` в `NowPlayingService.swift` + `./scripts/dev-ios.sh -j 2`):** `** BUILD SUCCEEDED **` за `37s`, установлено и запущено на `iPhone 812` (`app.caracal657.orangutan8607`).
- **Свободно на диске (`/`):** `11–12 GiB`.

---

## 3. Что проверить на устройстве

1. Запустить «Мою волну» и прослушать/пролистать 10+ треков — в Performance Lab `sessionPrefix` не пустой (`!= "-"`), `sessionMode` после первого батча становится `continued`, а `feedbackSentCount` растёт.
2. Сделать серию из 5 быстрых горизонтальных свайпов — без пика CPU `190%` и просадки кадров; после остановки на треке 3+ сек появляется motion-обложка на экране блокировки (в профиле `Normal`).
3. Повторно экспортировать `flowly_perf_report.txt` и сравнить `cpuStats.max`, `hitchCount` и `activeTaskCount`.
