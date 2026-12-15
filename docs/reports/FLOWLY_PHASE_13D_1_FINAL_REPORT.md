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

## 3. Atmosphere Visual Fix & Flowly Settings 2.0

1. **FullPlayer Visual Fix ([`FullPlayerView.swift`](../../ios/Flowly/Flowly/Flowly/UI/FullPlayerView.swift)):**
   - Исправлена прямоугольная подложка за обложкой: `RadialGradient` перенесён в `Circle().fill(...)` (`frame(width: 440, height: 440)`, `endRadius: 210`), чтобы свечение плавно растворялось в OLED Black без прямоугольного обрезания и без тяжёлых blur-проходов.
   - Устранено залипание остаточного смещения и наклона обложки: добавлен токен `swipeGeneration`, сбрасывающий устаревшие `150ms`-задачи свайпа и гарантирующий центрирование в `.idle`.
2. **Flowly Settings 2.0 ([`SettingsView.swift`](../../ios/Flowly/Flowly/Flowly/UI/SettingsView.swift)):**
   - Убраны три массивные плитки сверху, тяжёлые серые карточки и наложение кнопки «Готово» на обрезанный заголовок: использованы нативные `.navigationTitle("Настройки")`, `.searchable`, `.toolbar`, OLED Black, editorial serif-заголовки 6 секций (Аккаунт, Воспроизведение, Персонализация, Музыка и библиотека, Приложение, О Flowly), приглушённый бордовый акцент и footer `flowly. / Music is a feeling.`.
3. **Статистика, FLAC и Shuffle/Repeat в Волне ([`PlayerStore.swift`](../../ios/Flowly/Flowly/Flowly/App/PlayerStore.swift), [`ProfileDrawerView.swift`](../../ios/Flowly/Flowly/Flowly/UI/ProfileDrawerView.swift)):**
   - Добавлен локальный учёт реального времени прослушивания (`totalListeningSeconds` / `localListeningMinutes`), устраняющий `0 мин` при пустом `profile.totalMinutes`.
   - Пояснено поведение `Lossless (FLAC)` (фактический формат `AAC`/`MP3 320` отображается честно для ранее закешированных или не-FLAC треков).
   - В контексте Волны `Shuffle` заблокирован, а `Repeat` переключается только между `.off` и `.one`.

---

## 4. Flowly Audio Identity & Song DNA Atmosphere

1. **Индикатор качества под обложкой ([`FullPlayerView.swift`](../../ios/Flowly/Flowly/Flowly/UI/FullPlayerView.swift), [`AudioEngineManager.swift`](../../ios/Flowly/Flowly/Flowly/Audio/AudioEngineManager.swift)):**
   - Массивная плашка формата и дублирующая кнопка динамика убраны из-под кнопок воспроизведения (выбор аудиовыхода уже присутствует в нижней панели).
   - Под обложкой по центру размещён компактный монохромный индикатор `waveform` + категория (`Hi-Res Lossless`, `Lossless`, `High Quality`, `Standard`, `Data Saver`), определяемая строго по фактическому файлу (`AudioStreamDetails.inspect`) без маркировки AAC/MP3 как Lossless.
   - Убран общий `onTapGesture` с `proStatusRow`: нажатие на индикатор качества открывает `Song DNA`, нажатие на `UNCUT` — объяснение Flowly Uncut.
2. **Song DNA ([`SongDNAView.swift`](../../ios/Flowly/Flowly/Flowly/UI/SongDNAView.swift), [`TrackAnalyzer.swift`](../../ios/Flowly/Flowly/Flowly/Audio/TrackAnalyzer.swift)):**
   - Переведён на стиль Flowly Atmosphere (OLED Black, editorial serif, тонкие разделители без рамок и повторяющихся заголовков).
   - Отображает фактические параметры потока (категория, кодек, частота дискретизации, разрядность/битрейт при наличии) и 4 состояния анализа (`Не начат`, `Выполняется`, `Завершён`, `Недоступен`) без запуска тяжёлого анализа при открытии.

---

## 5. Что проверить на устройстве

1. Запустить «Мою волну» и прослушать/пролистать 10+ треков — в Performance Lab `sessionPrefix` не пустой (`!= "-"`), `sessionMode` после первого батча становится `continued`, а `feedbackSentCount` растёт.
2. Сделать серию из 5 быстрых горизонтальных свайпов — без пика CPU `190%` и просадки кадров; после остановки на треке 3+ сек появляется motion-обложка на экране блокировки (в профиле `Normal`).
3. Повторно экспортировать `flowly_perf_report.txt` и сравнить `cpuStats.max`, `hitchCount` и `activeTaskCount`.
