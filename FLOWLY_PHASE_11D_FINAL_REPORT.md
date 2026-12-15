# Итоговый отчёт: Phase 11D — Performance, Adaptive Atmosphere & Developer HUD (`FLOWLY_PHASE_11D_FINAL_REPORT.md`)

**Дата:** 2026-12-15  
**Статус:** Реализация завершена и зафиксирована в `ios/Flowly/Flowly` (коммиты `5d7b536`, `c41f2f3`). **Сборка `BUILD SUCCEEDED` (`28s`) и установка на `iPhone 812` выполнены успешно (`./scripts/dev-ios.sh -j 2`).**  
**Ограничения:** Swift-only изменения, без пересборки Rust Core и `FlowlyCore.xcframework`, без симулятора.

---

## 1. Доступные и недоступные возможности профилирования

- **Доступно:** `xcrun xctrace` (Instruments: Time Profiler, Allocations, Leaks, Core Animation FPS, Audio Client/Server, Points of Interest), `OSSignposter` (интервалы запуска и синхронизации), публичные API (`ProcessInfo.thermalState`, `isLowPowerModeEnabled`, `task_vm_info` для `phys_footprint`, `thread_basic_info` для оценки CPU, `CADisplayLink` для оценки частоты кадров).
- **Недоступно через публичные iOS API:** точный счётчик audio underruns `AVAudioEngine` и аппаратный GPU-rendered FPS (в HUD явно помечены как `Unavailable (no public API)` и `DisplayLink Cadence (est.)`).
- **Фактические замеры:** на момент завершения сборки интерактивное профилирование на физическом `iPhone 12` выполняется пользователем по чек-листу ниже; синтетические замеры в отчёт не добавлялись.

---

## 2. Подтверждённые узкие места и реализованные исправления

### 2.1. Real-Time безопасность аудио-потока (`AudioEngineManager.swift`)
- **Проблема:** в `installTap(onBus: 0)` (`AudioEngineManager.swift:640, 656`) на каждом интервале ~38 мс выполнялись аллокация массива `[CGFloat]` и создание `Task { @MainActor }` (actor hop из real-time аудио-коллбэка).
- **Исправление (`5d7b536`):**
  - Введён value-type `VisualizerTapSample` (6 полей `Float` без кучи) под `OSAllocatedUnfairLock`.
  - Аудио-tap пишет только примитивы `Float` без аллокаций и без `Task { @MainActor }`; сглаживание на `@MainActor` перенесено в существующий `updatePlaybackPosition()`.
  - Добавлены счётчик прерываний `interruptionCount`, `activeDeckLabel`, `hasInactiveDeckFile`, `activeAudioFormatSummary`.

### 2.2. Адаптивная производительность Atmosphere (`PerformanceCoordinator.swift`, `AtmosphereEngine.swift`, `FlowlyApp.swift`, `PlayerStore.swift`)
- **Реализация (`5d7b536`):**
  - Создан `PerformanceCoordinator` (`@MainActor @Observable`), реагирующий на уведомления `thermalStateDidChangeNotification`, `NSProcessInfoPowerStateDidChange`, `didReceiveMemoryWarningNotification`, `reduceMotionStatusDidChangeNotification` и `scenePhase` (без фонового поллинга).
  - Профили `Normal`, `Eco`, `Thermal` с немедленной деградацией и **15-секундным гистерезисом восстановления**.
  - В `AtmosphereBackground` проверка состояния переведена на `PerformanceCoordinator.shared.shouldPauseDecorativeAnimations`.
  - В `PlayerStore` предзагрузка `preloadNextTrack()` и загрузка `loadVideoshot()` учитывают `shouldAllowPrefetch` / `shouldPlayVideoArtwork`, не снижая качество звука, скорость, EQ или точность Lyrics V2.
  - В `PlayerStore` добавлена запись фактических длительностей `StartupTimingsSnapshot` (`cachedHomeRenderMs`, `snapshotLoadMs`, `coreInitMs`, `authValidationMs`) и удаление устаревших записей из `resolvedPathCache` при отсутствии файла на диске.

### 2.3. Follow-up ревью Phase 11C (зафиксировано без пересборки Rust)
- `resolvedPathCache` на стороне Swift теперь явно удаляет запись при отсутствии файла после LRU-вытеснения.
- Ограничение Rust-части (требующее будущей пересборки XCFramework в Phase 13A): отказ на `Retry-After`, превышающий локальный бюджет ожидания (вместо усечения до 5с), и учёт `uid` провайдера при конкурентном `set_credentials`.

### 2.4. Developer HUD — `Flowly Performance Lab` (`PerformanceLabView.swift`, `SettingsView.swift`, `CachedAsyncImage.swift`)
- **Реализация (`c41f2f3`):**
  - Скрытая активация: **7 тапов по версии** в `SettingsView` → «О приложении» (`AboutSettingsView`).
  - Доступен только при `#if DEBUG || FLOWLY_INTERNAL_HUD` (исключён из обычных release-сборок).
  - Сбор CPU/Memory/`CADisplayLink` включается **только при открытом HUD**.
  - Ограниченный кольцевой буфер на 200 событий, кнопки `Start Diagnostic Session` / `Stop Diagnostic Session` и экспорт TXT + JSON через нативный `ShareLink` без токенов, JWT, CDN URL, UID, истории прослушивания и поисковых запросов.

### 2.5. Хотфиксы воспроизведения и жестов (коммит в `ios/Flowly/Flowly`)
- **Баг 1: «Моя волна» запускала треки медиатеки вместо рекомендаций Rotor**
  - **Корневая причина:** в `ContentView.swift` (`AtmosphereWaveHero`) кнопка «Слушать» проверяла только `playerStore.currentTrack != nil`, не учитывая `currentContextName == "Моя волна"`. При восстановленном или текущем треке из медиатеки кнопка вызывала `playerStore.togglePlayPause()` вместо `startWave()`, а `isWaveActive` показывал «В ЭФИРЕ» для любого трека. Кроме того, `PlayerStore.startWave` не имел generation-токенов (`waveGeneration`/`authGeneration`) и очищал очередь без явной ошибки при пустом ответе.
  - **Исправление (`ContentView.swift`, `PlayerStore.swift`):** `isWaveActive` и ветка `togglePlayPause()` теперь срабатывают только при `currentContextName == "Моя волна"`; во всех остальных случаях нажатие «Слушать» явно запускает `startWave()`. В `startWave()` добавлены `waveGeneration` и `authGeneration`, сохранение текущей сессии до получения непустого ответа Rotor, явное сообщение об ошибке при пустом/ошибочном ответе и событие в `PerformanceCoordinator` (`source=rotor`).
- **Баг 2: горизонтальный свайп в `FullPlayerView` также закрывал плеер**
  - **Корневая причина:** родительский `.simultaneousGesture(DragGesture)` в `FullPlayerView.swift` выполнялся одновременно с горизонтальным `DragGesture` обложки, а в `onEnded` проверял `val.predictedEndTranslation.height > 190` даже при `dismissDragY == 0`, из-за чего горизонтальный свайп с небольшим вертикальным ускорением вызывал `closePlayer()`.
  - **Исправление (`FullPlayerView.swift`):** добавлен явный арбитраж направления (`SwipeAxis`: `.horizontal` vs `.vertical`). После смещения ≥ 14 pt ось фиксируется (`abs(dx) > abs(dy) * 1.25` → `.horizontal`, `dy > 0 && dy > abs(dx) * 1.35` → `.vertical`). Горизонтальные жесты никогда не обновляют `dismissDragY` и не закрывают плеер; вертикальный `onEnded` срабатывает только при `activeSwipeAxis == .vertical && dismissDragY > 20`.
- **Статус верификации хотфиксов:** собрано и установлено на `iPhone 812` (`BUILD SUCCEEDED`, `27s`), **ожидает подтверждения пользователем на iPhone 12**.

### 2.6. Flowly Uncut UI Polish
- **Аудит и семантика (`PlayerStore.swift`):**
  - Заменён плоский флаг `isCurrentCleanReplaced` на явный `UncutPlaybackStatus` с 4 состояниями:
    - `.confirmedUncut` — подтверждённая версия без цензуры загружена и воспроизводится;
    - `.censoredBySetting` — запись найдена в `fckcensordata`, но обход отключён в настройках;
    - `.uncutUnavailable` — запись найдена, но источник без цензуры недоступен (играет оригинал);
    - `.unknownOriginal` — оригинальный трек каталога с неизвестным статусом цензуры.
- **Презентация (`FullPlayerView.swift`, `SongDNAView.swift`):**
  - В `proStatusRow` вместо обычного `Clean` отображается компактный бейдж **`UNCUT`** с иконкой `checkmark.seal.fill` и динамическим акцентом Atmosphere (`effectiveAccentColor`) **только** при подтверждённом `.confirmedUncut`.
  - По тапу открывается нативный компактный `.popover` с русским пояснением статуса.
  - Обновлено отображение статуса в `SongDNAView.swift`.

---

## 3. Сборка, диск и чек-лист ручной проверки

- **Сборка и установка (`./scripts/dev-ios.sh -j 2`):** **`BUILD SUCCEEDED`** (`27s` Xcode, `2s` установка на `iPhone 812`, `1s` запуск).
- **Дополнительный чек-лист регрессий (после хотфикса):**
  - Запуск «Моей волны» при играющем треке из медиатеки, после холодного старта и после восстановления очереди → запускается очередь Rotor (`Моя волна`), а не треки медиатеки.
  - Повторные нажатия «Моя волна» и отказ сети Rotor → при ошибке текущая сессия не ломается, отображается ошибка.
  - Горизонтальные свайпы влево/вправо, вертикальное закрытие вниз, диагональные и отменённые жесты, быстрые свайпы при AutoMix, скролл текстов и полоса перемотки → одно действие на один жест без ложного закрытия плеера.

### Чек-лист проверки на iPhone 12 (iOS 27)
1. **Холодный и тёплый старт:** проверка таймингов в `Flowly Performance Lab` (`Cached Home Render`, `Snapshot Load`, `Core Init`).
2. **Прокрутка большой медиатеки и быстрое переключение вкладок:** плавность 60 Hz без лагов.
3. **Многократное открытие/закрытие FullPlayerView:** отсутствие скачков и утечек памяти.
4. **FLAC с EQ и DSP + AutoMix + пословные Lyrics V2:** чистое воспроизведение без щелчков и рассинхронизации.
5. **Atmosphere Motion и быстрые скипы:** синхронная смена обложек и пауза фоновых видео при сворачивании.
6. **Фон, экран блокировки и Bluetooth:** стабильное управление и восстановление после прерываний.
7. **Low Power Mode:** переход профиля в `Eco`, упрощение декоративных эффектов без потери качества аудио.
8. **Flowly Performance Lab:** 7 тапов по версии → «О приложении», запуск/остановка диагностической сессии, экспорт отчёта через `ShareLink` (проверка отсутствия токенов и личных данных), проверка `Debug Profile Override` без перегрева устройства.
9. **Стресс-сессия 30–60 минут:** стабильное потребление памяти (`Memory Footprint`) и отсутствие аудио-сбоев.
